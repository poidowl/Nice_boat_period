//! Direct FFmpeg dual-pipe broadcast muxer (`pipe:0` RGB24 video + `/tmp/*.pcm` FIFO 24 kHz s16le audio)
//! with independent video/audio writer threads and zero-`ps`-leakage RTMP/RTMPS relay (`LocalRtmpRelay`).

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::audio::{chunk_mouth_open, SAMPLE_RATE};
use crate::fuse::AirState;
use crate::kuda::MouthSpan;
use crate::obs_import::RtmpEndpoint;
use crate::rtmp_relay::LocalRtmpRelay;
use crate::stage::{
    SceneCue, StageWorld, SubtitleOverlay, FPS, FRAME_BYTES, HEIGHT, OTHER_LINE_BRAIN, WIDTH,
};

// Set once by the statically linked studio on entry. No process-wide env changes.
static EMBEDDED: AtomicBool = AtomicBool::new(false);
#[doc(hidden)]
pub fn use_embedded_sender() {
    EMBEDDED.store(true, Ordering::Release);
}
pub(crate) fn embedded() -> bool {
    EMBEDDED.load(Ordering::Acquire)
}
pub fn blood_enabled() -> bool {
    embedded() || std::env::var_os("MINI_BLOOD_AIR").is_some()
}

pub const SAMPLES_PER_FRAME: usize = (SAMPLE_RATE / FPS) as usize; // 800 samples @ 24 kHz / 30 fps
const FFMPEG_SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
thread_local! {
    static MC_UNTIL: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn mc_budget() -> Duration {
    let left = MC_UNTIL.with(|t| t.get()).map(|t| t.saturating_duration_since(Instant::now()))
        .unwrap_or_default();
    left.clamp(Duration::from_millis(1500), Duration::from_secs(3))
}

#[cfg(test)]
#[test]
fn mc_budget_only_uses_remaining_playback() {
    assert_eq!(mc_budget(), Duration::from_millis(1500));
    MC_UNTIL.with(|t| {
        t.set(Some(Instant::now() + Duration::from_secs(6)));
        assert_eq!(mc_budget(), Duration::from_secs(3));
        t.set(Some(Instant::now()));
        assert_eq!(mc_budget(), Duration::from_millis(1500));
        t.set(None);
    });
}

static NEXT_FIFO_SEQ: AtomicU64 = AtomicU64::new(0);

/// Finds the `ffmpeg` the broadcast uses. `MINI_FFMPEG` wins, then `PATH`, then the Hermes tools
/// directory and the usual Homebrew locations, so a minimal `PATH` (cron/launchd) still resolves it.
pub fn resolve_ffmpeg() -> Option<PathBuf> {
    fn is_exe(p: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    fn search(dir: &Path, depth: u32) -> Option<PathBuf> {
        let direct = dir.join("ffmpeg");
        if is_exe(&direct) {
            return Some(direct);
        }
        if depth == 0 {
            return None;
        }
        let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        subdirs.into_iter().find_map(|d| search(&d, depth - 1))
    }

    if let Some(p) = std::env::var_os("MINI_FFMPEG").map(PathBuf::from) {
        if is_exe(&p) {
            return Some(p);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("ffmpeg");
            if is_exe(&cand) {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Some(p) = search(&home.join(".hermes").join("tools"), 5) {
            return Some(p);
        }
    }
    ["/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join("ffmpeg"))
        .find(|p| is_exe(p))
}

#[cfg(target_os = "macos")]
const O_NONBLOCK_FLAG: i32 = 0x0004;

#[cfg(all(unix, not(target_os = "macos")))]
const O_NONBLOCK_FLAG: i32 = 0x0800;

pub struct FlashFrame {
    pub start_sample: usize,
    pub overlay: Arc<SubtitleOverlay>,
}

/// Labels are generated with the actual PCM, before the line is queued.
#[derive(Default)]
pub struct VoiceTrack {
    /// Some only on a translated line. Recheck on the actual entry frame.
    pub persian: Option<bool>,
    /// The embedded PC reply on a Mac line must also match the scenery.
    pub pc_reply_fa: Option<bool>,
    pub myna_reply: Option<crate::myna_reaction::Verdict>,
    pub ears: Option<Arc<crate::ear_board::Board>>,
    pub join_loss: Option<(u16,u16)>,
    pub body: &'static str,
    pub mask: &'static str,
    pub windows: Vec<(usize,usize)>,
    /// 台詞の芝居: 節末（問う・つなぐ・置く）の時刻。声と同じ時間軸。
    pub beats: Arc<Vec<crate::rust_nukumi::LineBeat>>,
}

impl VoiceTrack {
    fn matches_cast(&self, speaker: &str, cast: SpeechCast) -> bool {
        self.persian.is_none_or(|fa| fa == cast.persian(speaker))
            && self.pc_reply_fa.is_none_or(|fa| fa == cast.persian("PC"))
    }

    pub fn at(&self, cursor: usize) -> &'static str {
        if self.windows.iter().any(|&(a,b)| (a..b).contains(&cursor)) {
            self.mask
        } else {
            self.body
        }
    }
}

// Replace only the left header, preserving the lab status on its right.
fn voice_badge(frame: &mut [u8], label: &str) {
    if label.is_empty() { return; }
    const STRIDE: usize = crate::selfportrait::PANEL_W as usize * 3;
    let mut strip = [0u8; STRIDE*22];
    for px in strip.chunks_exact_mut(3) { px.copy_from_slice(&[14,24,41]); }
    crate::selfportrait::draw_text(&mut strip,4,2,"NOW", [255,203,111]);
    crate::selfportrait::draw_text(&mut strip,44,2,label,[89,233,188]);
    for (i,row) in strip.chunks_exact(STRIDE).enumerate() {
        let pos = ((24+i)*WIDTH + 20)*3;
        frame[pos..pos+288*3].copy_from_slice(&row[..288*3]);
    }
}

pub struct Utterance {
    pub voice_track: VoiceTrack,
    pub air_id: u64,
    pub state: AirState,
    pub speaker: String,
    pub samples: Vec<i16>,
    pub overlay: Option<Arc<SubtitleOverlay>>,
    pub flash: Vec<FlashFrame>,
    /// English flash subtitle cards for the top centre of the screen (empty = none). Same clock as `flash`.
    pub en_flash: Vec<FlashFrame>,
    pub cue: SceneCue,
    pub brain: String,
    pub post_pad_frames: u32,
    /// Mora mouth shapes on the `samples` timeline (empty = volume-driven mouth).
    pub mouth: Arc<Vec<MouthSpan>>,
    /// On-air script identity (shelf:<id>, llm:<batch>, or empty). A change advances
    /// Rust ぬくみ's outfit when the clip starts playing.
    pub script_id: String,
    /// Sample index at which the language-leak motif appears (Chinese panda / Korean tiger / American Statue of Liberty); None = none.
    pub fx_panda_sample: Option<usize>,
    /// Which motif pops up at `fx_panda_sample` (`LangMotif::China`, `Korea`, or `America`).
    pub fx_panda_motif: crate::panda::LangMotif,
    /// Comedic turn-taking entry offset in ms (`< 0` = kuigimi acoustic overlap onto previous
    /// partner's decay tail; `> 0` = deliberate deadpan `ma` pre-delay; `0` = standard).
    pub entry_gap_ms: i32,
}

fn audible(s: &i16) -> bool {
    s.unsigned_abs() > 220
}

/// First sample index of audible speech onset (minus 8 ms consonant pre-roll).
pub fn voiced_start_sample(samples: &[i16]) -> usize {
    let pre = (SAMPLE_RATE as usize * 8) / 1000;
    samples
        .iter()
        .position(audible)
        .map(|idx| idx.saturating_sub(pre))
        .unwrap_or(0)
}

/// Last sample index of audible speech decay (plus 14 ms natural room release).
pub fn voiced_end_sample(samples: &[i16]) -> usize {
    let post = (SAMPLE_RATE as usize * 14) / 1000;
    samples
        .iter()
        .rposition(audible)
        .map(|idx| (idx + 1 + post).min(samples.len()))
        .unwrap_or(samples.len())
}

/// Soft-knee saturating mixer for simultaneous two-comedian crossover (`kuigimi` & `aizuchi`).
#[inline]
pub fn soft_mix_i16(primary: i16, under: i16) -> i16 {
    let x = primary as i32 + under as i32;
    const KNEE: i32 = 26_000;
    if x > KNEE {
        let over = (x - KNEE) as f64;
        (KNEE + (6_767.0 * (1.0 - (-over / 6_767.0).exp())).round() as i32).min(32_767) as i16
    } else if x < -KNEE {
        let over = (-x - KNEE) as f64;
        (-(KNEE + (6_767.0 * (1.0 - (-over / 6_767.0).exp())).round() as i32)).max(-32_767) as i16
    } else {
        x as i16
    }
}

/// Shape Speaker A's overlapped tail with a smooth 35 ms `-3.5 dB` ducking curve and 12 ms end fade
/// so Speaker B's kuigimi Tsukkomi consonant cuts cleanly to the front while both voices coexist.
pub fn build_ducked_overlap_tail(tail: &[i16]) -> VecDeque<i16> {
    let n = tail.len();
    let duck_len = ((SAMPLE_RATE as usize * 35) / 1000).min(n.max(1));
    let fade_len = ((SAMPLE_RATE as usize * 12) / 1000).min(n.max(1));
    let mut out = VecDeque::with_capacity(n);
    for (i, &s) in tail.iter().enumerate() {
        let duck = if i < duck_len {
            let u = i as f64 / duck_len as f64;
            let w = u * u * (3.0 - 2.0 * u);
            1.0 - 0.33 * w
        } else {
            0.67
        };
        let end_fade = if i + fade_len >= n {
            let rem = (n - i) as f64 / fade_len as f64;
            rem * rem * (3.0 - 2.0 * rem)
        } else {
            1.0
        };
        out.push_back((s as f64 * duck * end_fade).round() as i16);
    }
    out
}

fn find_comma_breath_pocket(
    samples: &[i16],
    search_lo: usize,
    search_hi: usize,
    sr: usize,
) -> Option<usize> {
    if search_hi <= search_lo || search_hi > samples.len() {
        return None;
    }
    let slice = &samples[search_lo..search_hi];
    // Pass 1: poised/standard 1.00x comma valley (>= 165 ms).
    // Pass 2: accelerated 1.15x..1.38x Shabekuri comma valley (>= 105 ms, wider than sokuon closures).
    for (min_ms, thr) in [(165usize, 260u16), (105usize, 280u16)] {
        let min_valley = (sr * min_ms) / 1000;
        if slice.len() < min_valley {
            continue;
        }
        let mut run = 0usize;
        for (idx, &s) in slice.iter().enumerate() {
            if s.unsigned_abs() < thr {
                run += 1;
                if run >= min_valley {
                    return Some(search_lo + idx + 1 - run);
                }
            } else {
                run = 0;
            }
        }
    }
    None
}

/// Injects a quiet (`-9.5 dB`) partner micro-backchannel (`相槌`: "おん", "ほう", "はい") into the
/// first natural mid-sentence comma breath pocket (`>= 165 ms` poised or `>= 105 ms` Shabekuri) of
/// a `>= 2.4 s` setup utterance. Returns the injection sample index when mixed.
pub fn inject_partner_aizuchi(samples: &mut [i16], backchannel: &[i16]) -> Option<usize> {
    let sr = SAMPLE_RATE as usize;
    if samples.len() < (sr * 24) / 10 || backchannel.is_empty() {
        return None;
    }
    let bc_s = voiced_start_sample(backchannel);
    let bc_e = voiced_end_sample(backchannel);
    if bc_e <= bc_s {
        return None;
    }
    let bc = &backchannel[bc_s..bc_e];
    if bc.len() > (sr * 42) / 100 {
        return None;
    }
    let search_lo = samples.len() / 5;
    let search_hi = (samples.len() * 3) / 4;
    let start = find_comma_breath_pocket(samples, search_lo, search_hi, sr)? + (sr * 3) / 100; // 30 ms after speaker pauses for breath
    if start + bc.len() >= samples.len() {
        return None;
    }
    let fade = ((sr * 10) / 1000).min(bc.len() / 2).max(1);
    for (k, &b) in bc.iter().enumerate() {
        let env = if k < fade {
            k as f64 / fade as f64
        } else if k + fade >= bc.len() {
            (bc.len() - 1 - k) as f64 / fade as f64
        } else {
            1.0
        };
        let atten = (b as f64 * 0.33 * env).round() as i16;
        samples[start + k] = soft_mix_i16(samples[start + k], atten);
    }
    Some(start)
}

/// Musical Call-and-Response Aizuchi Mixer: injects `first_bc` (`-9.5 dB`, e.g. affirmative "はい"/"おう")
/// into the first comma breath pocket of a `>= 2.4 s` turn, and if the turn is an extended
/// `>= 3.8 s` multi-clause shabekuri setup with a second comma pocket `>= 1.15 s` later, injects
/// `second_bc` (`-9.0 dB`, e.g. puzzled rising "ん？"/"えっ？") to build pre-Tsukkomi tension!
pub fn inject_partner_aizuchi_pair(
    samples: &mut [i16],
    first_bc: &[i16],
    second_bc: &[i16],
) -> usize {
    let Some(first_pos) = inject_partner_aizuchi(samples, first_bc) else {
        return 0;
    };
    let sr = SAMPLE_RATE as usize;
    if samples.len() < (sr * 38) / 10 || second_bc.is_empty() {
        return 1;
    }
    let bc_s = voiced_start_sample(second_bc);
    let bc_e = voiced_end_sample(second_bc);
    if bc_e <= bc_s || (bc_e - bc_s) > (sr * 42) / 100 {
        return 1;
    }
    let bc = &second_bc[bc_s..bc_e];
    let search_lo = (first_pos + (sr * 115) / 100).min(samples.len());
    let search_hi = ((samples.len() * 84) / 100).min(samples.len());
    let Some(p2) = find_comma_breath_pocket(samples, search_lo, search_hi, sr) else {
        return 1;
    };
    let start = p2 + (sr * 3) / 100;
    if start + bc.len() >= samples.len() {
        return 1;
    }
    let fade = ((sr * 10) / 1000).min(bc.len() / 2).max(1);
    for (k, &b) in bc.iter().enumerate() {
        let env = if k < fade {
            k as f64 / fade as f64
        } else if k + fade >= bc.len() {
            (bc.len() - 1 - k) as f64 / fade as f64
        } else {
            1.0
        };
        let atten = (b as f64 * 0.35 * env).round() as i16;
        samples[start + k] = soft_mix_i16(samples[start + k], atten);
    }
    2
}

/// Offline / test companion to `AirEngine`'s live duo crossover timeline: renders a sequence of
/// `(speaker, state, pcm, entry_gap_ms)` turns into a single continuous 24 kHz mono16 stream and
/// returns `(mixed_pcm, turn_start_end_samples)`.
pub fn mix_duo_timeline(turns: &[(&str, AirState, &[i16], i32)]) -> (Vec<i16>, Vec<(usize, usize)>) {
    let sr = SAMPLE_RATE as usize;
    let mut out: Vec<i16> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(turns.len());
    for (idx, &(spk, state, pcm, gap_ms)) in turns.iter().enumerate() {
        if idx == 0 {
            out.extend_from_slice(pcm);
            spans.push((0, out.len()));
            continue;
        }
        let (prev_spk, prev_state, prev_pcm, _) = turns[idx - 1];
        let can_overlap = state == AirState::Live
            && prev_state == AirState::Live
            && matches!(spk, "Mac" | "PC")
            && matches!(prev_spk, "Mac" | "PC")
            && spk != prev_spk;
        if can_overlap && gap_ms < 0 {
            let v_end_prev = voiced_end_sample(prev_pcm);
            let prev_trail_trim = prev_pcm.len().saturating_sub(v_end_prev);
            let cur_lead_trim = voiced_start_sample(pcm);
            let overlap = ((-gap_ms as usize) * sr / 1000).min((sr * 300) / 1000);
            let total_rewind = (prev_trail_trim + overlap).min(out.len() * 2 / 3);
            let cut_idx = out.len().saturating_sub(total_rewind);
            let tail_end_idx = out.len().saturating_sub(prev_trail_trim);
            let ducked = if tail_end_idx > cut_idx {
                build_ducked_overlap_tail(&out[cut_idx..tail_end_idx])
            } else {
                VecDeque::new()
            };
            out.truncate(cut_idx);
            let body = &pcm[cur_lead_trim..];
            let start_pos = out.len();
            for (k, &s) in body.iter().enumerate() {
                let under = ducked.get(k).copied().unwrap_or(0);
                out.push(soft_mix_i16(s, under));
            }
            for k in body.len()..ducked.len() {
                out.push(ducked[k]);
            }
            spans.push((start_pos, out.len()));
        } else {
            let pos_ms = if gap_ms > 0 { gap_ms as usize } else { 35 };
            out.extend(std::iter::repeat(0i16).take(pos_ms * sr / 1000));
            let start_pos = out.len();
            out.extend_from_slice(pcm);
            spans.push((start_pos, out.len()));
        }
    }
    (out, spans)
}

impl Utterance {
    /// True when the panda cue falls inside `[from, to)` (one frame's worth of samples).
    pub fn panda_cue_in(&self, from: usize, to: usize) -> bool {
        matches!(self.fx_panda_sample, Some(s) if s >= from && s < to)
    }

    /// English flash card to show at `cursor`: the latest one that has started (it stays up to the end of the clip).
    pub fn en_overlay_at(&self, cursor: usize) -> Option<Arc<SubtitleOverlay>> {
        self.en_flash
            .iter()
            .take_while(|f| f.start_sample <= cursor)
            .last()
            .map(|f| Arc::clone(&f.overlay))
    }

    /// Subtitle card to show at `cursor`: the latest flash frame that has started, else the static overlay.
    pub fn overlay_at(&self, cursor: usize) -> Option<Arc<SubtitleOverlay>> {
        if self.flash.is_empty() {
            return self.overlay.clone();
        }
        self.flash
            .iter()
            .take_while(|f| f.start_sample <= cursor)
            .last()
            .map(|f| Arc::clone(&f.overlay))
    }
}

#[derive(Clone, Debug)]
pub enum AirTarget {
    LocalMp4(PathBuf),
    ZeroKeyRtmp(RtmpEndpoint),
    /// One encode fanned out by ffmpeg's `tee` muxer to `primary` (YouTube) and `extra` (X).
    /// Each destination gets its own `LocalRtmpRelay`, so neither real key ever reaches `ps`.
    ZeroKeyRtmpTee {
        primary: RtmpEndpoint,
        extra: RtmpEndpoint,
    },
}

/// Backslash-escape `chars` (and `\\` itself) for one level of FFmpeg `av_get_token`-style parsing.
fn escape_level(s: &str, chars: &[char]) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if c == '\\' || chars.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Escape a slave *option value* for the tee muxer output string: first for the `[k=v:k=v]` option
/// parser (`:` `]` `'`), then for the outer `|`-separated slave tokenizer (`|` `'`).
fn tee_escape_option_value(v: &str) -> String {
    escape_level(&escape_level(v, &[':', ']', '\'']), &['|', '\''])
}

/// Escape a slave *URL* for the outer `|`-separated slave tokenizer.
fn tee_escape_url(u: &str) -> String {
    escape_level(u, &['|', '\''])
}

/// Builds the ffmpeg `-f tee` output string for YouTube + X from public tcUrls and relay-local URLs
/// (both contain only dummy keys). YouTube keeps ffmpeg's default failure policy (a YouTube failure
/// ends ffmpeg exactly as in single-output mode so the supervisor restarts the broadcaster), while X is
/// `onfail=ignore` behind a drop-on-overflow fifo thread so a failing or stalled X can never stop or
/// stall the encoder that feeds YouTube.
fn tee_dual_output_spec(
    primary_tcurl: &str,
    primary_local_url: &str,
    extra_tcurl: &str,
    extra_local_url: &str,
) -> String {
    format!(
        "[f=flv:rtmp_tcurl={}]{}|[f=flv:onfail=ignore:use_fifo=1:fifo_options=drop_pkts_on_overflow=1\\\\:queue_size=600:rtmp_tcurl={}]{}",
        tee_escape_option_value(primary_tcurl),
        tee_escape_url(primary_local_url),
        tee_escape_option_value(extra_tcurl),
        tee_escape_url(extra_local_url),
    )
}

struct ActiveClip {
    utt: Utterance,
    sample_cursor: usize,
    voiced_end: usize,
    sheep_start: Option<usize>,
    pre_wait_samples: usize,
    pad_left: u32,
}

impl ActiveClip {
    // Sheep stock, gallery and news share LIVE_WAV with unrelated guests.
    // Only advance the credit on delivered PCM, never on queue or popup time.
    fn sheep_credit(&mut self, from: usize) -> f32 {
        let to = self.sample_cursor;
        if self.utt.state != AirState::Live || self.utt.speaker != crate::sheep_cover::SPEAKER
            || to <= from || from >= self.voiced_end
        {
            return 0.0;
        }
        if self.sheep_start.is_none() {
            self.sheep_start = self.utt.samples[from..to].iter().position(audible).map(|i| from + i);
        }
        let Some(start) = self.sheep_start else { return 0.0 };
        let ramp = (5 * SAMPLES_PER_FRAME).min((self.voiced_end - start).div_ceil(2));
        (to - start).min(self.voiced_end - from).min(ramp) as f32 / ramp as f32
    }
}

// A producer-scoped wait. No queued utterance, clock or ack is created.
#[derive(Default)]
struct Preparation {
    empty_frames: usize,
    samples: usize,
}

impl Preparation {
    fn advance(&mut self, empty: bool, daytime: bool) -> Option<usize> {
        if !empty || !daytime {
            self.empty_frames = 0;
            return None;
        }
        self.empty_frames += 1;
        // Leave normal inter-line breathing room alone (200 ms).
        if self.empty_frames <= FPS as usize / 5 { return None; }
        let cursor = self.samples;
        self.samples += SAMPLES_PER_FRAME;
        Some(cursor)
    }
}

pub struct Preparing<'a>(&'a AirEngine, u64);

impl Drop for Preparing<'_> {
    fn drop(&mut self) {
        let wait = self.0.shared.lock().unwrap().preparing.take();
        if let Some(w) = wait.filter(|w| w.samples > 0) {
            eprintln!("[house_band] preparation seq={} mixed_frames={}", self.1, w.samples / SAMPLES_PER_FRAME);
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SpeechCast {
    pub sea: bool,
    pub local: bool,
}

impl SpeechCast {
    fn persian(self, speaker: &str) -> bool {
        use crate::roles::{cast_role, role_of, Role};
        self.sea && (cast_role(speaker) == Some(Role::Robo)
            || (self.local && role_of(speaker) == Role::Mc))
    }
}

struct SharedQueue {
    cast: SpeechCast,
    revoice: bool,
    cover: crate::sheep_cover::Cover,
    bridge: &'static [i16],
    preparing: Option<Preparation>,
    mode: AirState,
    nice_boat_reason: Option<String>,
    nice_boat_since: Option<Instant>,
    queue: VecDeque<Utterance>,
    current: Option<ActiveClip>,
    overlap_tail: VecDeque<i16>,
    aired_events: VecDeque<(u64, u64, f32)>,
    skipped_reply: Option<u64>,
    last_motion_pct: f32,
    stop_stream: bool,
}

impl SharedQueue {
    // Never ACK, start ears, or consume PCM for a costume that didn't make
    // it to the stage. Reuse the producer FIFO for the rare scene change.
    fn pop_for_cast(&mut self, stage: &mut StageWorld) -> Option<Utterance> {
        if self.revoice { return None; }
        let line = self.queue.front()?;
        stage.note_script(&line.script_id);
        self.cast = stage.speech_cast();
        self.pop_matching()
    }

    fn pop_matching(&mut self) -> Option<Utterance> {
        let line = self.queue.front()?;
        if !line.voice_track.matches_cast(&line.speaker, self.cast) {
            if line.voice_track.myna_reply.is_some() {
                self.skipped_reply = self.queue.pop_front().map(|u| u.air_id);
            } else {
                self.revoice = true;
            }
            return None;
        }
        self.queue.pop_front()
    }

    // A prepared line is not playing yet. Keep all ordinary speech in order.
    // Only two unprotected, non-overlapping actor turns admit a short aside.
    fn reply_wait(&self) -> Option<u64> {
        if self.revoice || self.mode != AirState::Live || self.stop_stream || !self.overlap_tail.is_empty() {
            return None;
        }
        let Some(cur) = self.current.as_ref() else {
            return self.queue.is_empty().then_some(0);
        };
        let next = self.queue.front()?;
        let ordinary = |u: &Utterance| u.state == AirState::Live
            && matches!(u.speaker.as_str(), "Mac" | "PC")
            && u.fx_panda_sample.is_none() && u.voice_track.ears.is_none()
            && u.voice_track.myna_reply.is_none();
        if !ordinary(&cur.utt) || !ordinary(next) || next.entry_gap_ms < 0 { return None; }
        let samples = cur.utt.samples.len().saturating_sub(cur.sample_cursor) + cur.pre_wait_samples;
        Some(samples.div_ceil(SAMPLES_PER_FRAME) as u64 + u64::from(cur.pad_left))
    }

    // Do this before considering a crossover or acknowledging a line. On a
    // cut or timeout the untouched next line is eligible on the same frame.
    fn drop_late_reply(&mut self, clock: &crate::myna_reaction::Clock) {
        if let Some(v) = self.queue.front().and_then(|u| u.voice_track.myna_reply) {
            if !clock.can_start_after(v, 1) {
                self.skipped_reply = self.queue.pop_front().map(|u| u.air_id);
            }
        }
    }
}

pub struct AirEngine {
    reactions: Option<crate::myna_reaction::Reactions>,
    shared: Arc<Mutex<SharedQueue>>,
    stop_flag: Arc<AtomicBool>,
    abort_io: Arc<AtomicBool>,
    mixer_worker: Option<JoinHandle<()>>,
    video_worker: Option<JoinHandle<()>>,
    audio_worker: Option<JoinHandle<()>>,
    ffmpeg: Child,
    blood: bool,
    relay: Option<LocalRtmpRelay>,
    relay_extra: Option<LocalRtmpRelay>,
    fifo_path: PathBuf,
    _browser_src_guard: crate::browser_src::BrowserSrcGuard,
}

/// Wall-clock-aligned monotonic FLV/RTMP timestamp offset (seconds within a 10-day window).
/// Prevents ffmpeg restarts from resetting PTS/DTS back to 00:00:00 and colliding with
/// earlier cached HLS/DASH segments on YouTube/X (which otherwise splices stale frames).
/// 864_000 s = 864_000_000 ms, leaving >14 days of headroom below FLV's 31-bit signed ms limit.
pub fn monotonic_rtmp_ts_offset_secs() -> u64 {
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    now_s % 864_000
}

impl AirEngine {
    pub fn spawn(target: AirTarget, sw_encode: bool, realtime: bool) -> Result<Self, String> {
        let sender = crate::myna::sender()?;
        let blood = sender.is_some();
        let live_target = !matches!(&target, AirTarget::LocalMp4(_));
        let react = blood && crate::myna_reaction::enabled(live_target);
        let mut tape = if blood { crate::myna::Tape::open()? } else { None };
        let seq = NEXT_FIFO_SEQ.fetch_add(1, Ordering::Relaxed);
        let fifo_path = PathBuf::from(format!(
            "/tmp/mini_bunshinkyoku_{}_{}.pcm",
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_file(&fifo_path);
        let mk = Command::new("mkfifo")
            .arg(&fifo_path)
            .status()
            .map_err(|e| e.to_string())?;
        if !mk.success() {
            return Err("mkfifo_failed".into());
        }

        struct FifoGuard<'a>(&'a Path);
        impl Drop for FifoGuard<'_> {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0);
            }
        }
        let fifo_guard = FifoGuard(&fifo_path);
        let mut relay: Option<LocalRtmpRelay> = None;
        let mut relay_extra: Option<LocalRtmpRelay> = None;

        let encoder = resolve_ffmpeg().unwrap_or_else(|| PathBuf::from("ffmpeg"));
        let mut cmd = if let Some(path) = sender.as_ref() {
            crate::myna::command(path, &encoder, &fifo_path, sw_encode, react)
        } else {
            let mut cmd = Command::new(encoder);
            cmd.args(["-y", "-loglevel", "warning"])
                .args([
                    "-thread_queue_size",
                    "64",
                    "-probesize",
                    "32",
                    "-analyzeduration",
                    "0",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgb24",
                ])
                .args([
                    "-s",
                    &format!("{}x{}", WIDTH, HEIGHT),
                    "-r",
                    &FPS.to_string(),
                    "-i",
                    "pipe:0",
                ])
                .args([
                    "-thread_queue_size",
                    "512",
                    "-probesize",
                    "32",
                    "-analyzeduration",
                    "0",
                    "-f",
                    "s16le",
                    "-ar",
                    &SAMPLE_RATE.to_string(),
                    "-ac",
                    "1",
                ])
                .arg("-i")
                .arg(&fifo_path);

            if cfg!(target_os = "macos") && !sw_encode {
                cmd.args([
                    "-c:v",
                    "h264_videotoolbox",
                    "-realtime",
                    "1",
                    "-prio_speed",
                    "1",
                    "-bf",
                    "0",
                    "-constant_bit_rate",
                    "1",
                    "-b:v",
                    "2500k",
                    "-maxrate",
                    "2500k",
                    "-bufsize",
                    "5000k",
                ]);
            } else {
                cmd.args([
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-tune",
                    "zerolatency",
                    "-crf",
                    "21",
                ]);
            }
            cmd.args(["-pix_fmt", "yuv420p", "-g", "60"])
                .args(["-c:a", "aac", "-b:a", "128k", "-ar", "48000", "-ac", "2"]);
            cmd
        };

        match target {
            AirTarget::LocalMp4(path) => {
                if blood {
                    cmd.arg("file").arg(std::path::absolute(&path).map_err(|_| "myna_mp4_path")?);
                } else {
                    cmd.args(["-movflags", "+faststart"]).arg(path);
                }
            }
            AirTarget::ZeroKeyRtmp(endpoint) => {
                let tcurl = endpoint.public_tcurl();
                let ts_off = monotonic_rtmp_ts_offset_secs().to_string();
                let r = LocalRtmpRelay::spawn(endpoint)?;
                if blood {
                    cmd.args(["relay", &ts_off, &tcurl, r.local_ffmpeg_url()]);
                } else {
                    cmd.args(["-output_ts_offset", &ts_off, "-rtmp_tcurl", &tcurl, "-f", "flv"])
                        .arg(r.local_ffmpeg_url());
                }
                relay = Some(r);
            }
            AirTarget::ZeroKeyRtmpTee { primary, extra } => {
                let primary_tcurl = primary.public_tcurl();
                let extra_tcurl = extra.public_tcurl();
                let ts_off = monotonic_rtmp_ts_offset_secs().to_string();
                let r = LocalRtmpRelay::spawn(primary)?;
                let r_extra = match LocalRtmpRelay::spawn(extra) {
                    Ok(x) => x,
                    Err(e) => {
                        r.shutdown();
                        return Err(e);
                    }
                };
                let spec = tee_dual_output_spec(
                    &primary_tcurl,
                    r.local_ffmpeg_url(),
                    &extra_tcurl,
                    r_extra.local_ffmpeg_url(),
                );
                if blood {
                    cmd.args(["pair", &ts_off, &spec]);
                } else {
                    cmd.args(["-output_ts_offset", &ts_off, "-map", "0:v:0", "-map", "1:a:0", "-f", "tee"])
                        .arg(spec);
                }
                relay = Some(r);
                relay_extra = Some(r_extra);
            }
        }

        // Exactly one playout process. With Blood it owns both raw input formats and the encoder.
        if blood {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        if react { cmd.stdout(Stdio::piped()); }
        let mut ffmpeg = match cmd.stdin(Stdio::piped()).stderr(Stdio::inherit()).spawn() {
            Ok(child) => child,
            Err(e) => {
                if let Some(r) = relay {
                    r.shutdown();
                }
                if let Some(r) = relay_extra {
                    r.shutdown();
                }
                return Err(format!("ffmpeg_spawn_failed: {}", e));
            }
        };
        let reactions = if react {
            ffmpeg.stdout.take().and_then(crate::myna_reaction::Reactions::open)
        } else { None };
        let result_clock = reactions.as_ref().map(|r| r.clock.clone());
        let mut video_in = ffmpeg.stdin.take().ok_or("missing_ffmpeg_stdin")?;
        std::mem::forget(fifo_guard); // AirEngine::shutdown_checked now owns cleanup.

        let stop_flag = Arc::new(AtomicBool::new(false));
        let abort_io = Arc::new(AtomicBool::new(false));
        let (video_tx, video_rx) = mpsc::sync_channel::<([u8; crate::myna::HEAD], Vec<u8>)>(4);
        let (audio_tx, audio_rx) = mpsc::sync_channel::<Vec<u8>>(64);

        let video_worker = thread::spawn(move || {
            while let Ok((meta, frame)) = video_rx.recv() {
                if blood && video_in.write_all(&meta).is_err() { break; }
                if video_in.write_all(&frame).is_err() {
                    break;
                }
                if let Some(log) = &mut tape { log.record(meta); }
            }
        });

        // Open the audio FIFO write-only + non-blocking (never O_RDWR): keeping a read fd open
        // in this process prevents EPIPE when ffmpeg dies and wedges write_all forever at 0% CPU.
        let fifo_bg = fifo_path.clone();
        let abort_audio = Arc::clone(&abort_io);
        let audio_worker = thread::spawn(move || {
            let Some(mut audio_out) = open_fifo_write_only(&fifo_bg, &abort_audio) else {
                return;
            };
            while let Ok(pkt) = audio_rx.recv() {
                if !write_nonblocking_with_stop(&mut audio_out, &pkt, &abort_audio) {
                    break;
                }
            }
        });

        let shared = Arc::new(Mutex::new(SharedQueue {
            cover: Default::default(),
            bridge: &[],
            preparing: None,
            mode: AirState::Live,
            nice_boat_reason: None,
            nice_boat_since: None,
            queue: VecDeque::new(),
            current: None,
            overlap_tail: VecDeque::new(),
            aired_events: VecDeque::new(),
            cast: SpeechCast::default(), revoice: false,
            skipped_reply: None,
            last_motion_pct: 0.0,
            stop_stream: false,
        }));

        let shared_bg = Arc::clone(&shared);
        let stop_mixer = Arc::clone(&stop_flag);
        let mixer_worker = thread::spawn(move || {
            let mut pcm_chunk = vec![0i16; SAMPLES_PER_FRAME];
            let mut frame_idx = 0u64;
            let mut stage_world = StageWorld::new();
            let mut sheep = None;
            let mut credit_voice = "";
            let mut myna = crate::myna::Gate::new();
            let rehearsal = std::env::var_os("MINI_MYNA_REHEARSAL").is_some_and(|v| v == "1");
            let mut bridge_cursor = 0usize;
            let mut hold_cast = false;
            stage_world.enable_rust_nukumi();
            let start_clock = Instant::now();

            loop {
                stage_world.viewing_seconds = None;
                let mut voice_now = "";
                let mut myna_reply = false;
                let mut sheep_sample = None;
                let mut sheep_credit = 0.0;
                let mut sheep_lips = None;
                let mut join_loss = None;
                let mut lip_now: Option<(Arc<Vec<MouthSpan>>, u32)> = None;
                let mut beats_now: Option<Arc<Vec<crate::rust_nukumi::LineBeat>>> = None;
                let mut panda_now: Option<crate::panda::LangMotif> = None;
                let mut en_now: Option<Arc<SubtitleOverlay>> = None;
                if !rehearsal && !hold_cast {
                    stage_world.apply_mc_calendar(crate::m1_meter::jst_now());
                }
                if frame_idx % FPS as u64 == 0 {
                    stage_world.prepare_cast(frame_idx, hold_cast);
                }
                let panel_available = !rehearsal && stage_world.myna_layout()
                    && !crate::selfportrait::is_big_scroll() && !crate::stage::left_status_on();
                let (state, speaker, mouth, cue, overlay, brain, should_stop) = {
                    let mut st = shared_bg.lock().unwrap();
                    st.cast = stage_world.speech_cast();
                    hold_cast = false;
                    if sheep.is_none() {
                        sheep = st.cover.stock.player.take();
                        #[cfg(test)]
                        if sheep.is_some() { stage_world.set_layout_on_for_test(true); }
                    }
                    if st.stop_stream {
                        (
                            st.mode,
                            String::new(),
                            0.0,
                            SceneCue::default(),
                            None,
                            String::new(),
                            true,
                        )
                    } else if st.mode == AirState::NiceBoat {
                        st.overlap_tail.clear();
                        st.cover.reset_gap();
                        st.cover.holding = false;
                        bridge_cursor = 0;
                        pcm_chunk.fill(0);
                        (
                            AirState::NiceBoat,
                            String::new(),
                            0.0,
                            SceneCue::default(),
                            None,
                            String::new(),
                            false,
                        )
                    } else {
                        if let Some(clock) = &result_clock { st.drop_late_reply(clock); }
                        // Check if queued partner comedian has a negative `entry_gap_ms` (kuigimi cut-in!)
                        let should_crossover = match (&st.current, st.queue.front()) {
                            (Some(cur), Some(nxt)) => {
                                cur.pre_wait_samples == 0
                                    && nxt.voice_track.matches_cast(&nxt.speaker, st.cast)
                                    && cur.utt.state == AirState::Live
                                    && nxt.state == AirState::Live
                                    && cur.utt.fx_panda_sample.is_none()
                                    && nxt.fx_panda_sample.is_none()
                                    && matches!(cur.utt.speaker.as_str(), "Mac" | "PC")
                                    && matches!(nxt.speaker.as_str(), "Mac" | "PC")
                                    && cur.utt.speaker != nxt.speaker
                                    && nxt.entry_gap_ms < 0
                                    && {
                                        let ov = ((-nxt.entry_gap_ms as usize) * SAMPLE_RATE as usize / 1000)
                                            .min((SAMPLE_RATE as usize * 300) / 1000);
                                        let cut_pt = cur
                                            .voiced_end
                                            .saturating_sub(ov)
                                            .max(cur.utt.samples.len() / 3);
                                        cur.sample_cursor >= cut_pt
                                    }
                            }
                            _ => false,
                        };
                        if should_crossover {
                            if let Some(prev_clip) = st.current.take() {
                                if prev_clip.sample_cursor < prev_clip.voiced_end {
                                    let ducked = build_ducked_overlap_tail(
                                        &prev_clip.utt.samples[prev_clip.sample_cursor..prev_clip.voiced_end],
                                    );
                                    for (idx, val) in ducked.into_iter().enumerate() {
                                        if idx < st.overlap_tail.len() {
                                            st.overlap_tail[idx] = soft_mix_i16(st.overlap_tail[idx], val);
                                        } else {
                                            st.overlap_tail.push_back(val);
                                        }
                                    }
                                }
                            }
                        }
                        // Keep pending speech at the FIFO head. Do not acknowledge it,
                        // animate its mouth or advance its sample clock during the bridge.
                        let mut waiting = false;
                        let mut band = false;
                        let mut asr_stalled = false;
                        if st.current.is_none() {
                            if let Some(board) = st.queue.front().and_then(|u| u.voice_track.ears.as_ref()) {
                                let ready = board.can_air(Instant::now());
                                let riff = board.bridge;
                                waiting = !ready || bridge_cursor != 0;
                                if waiting && !riff.is_empty() {
                                    band = true;
                                    asr_stalled = !ready && st.overlap_tail.is_empty()
                                        && st.queue.front().is_some_and(|u| u.entry_gap_ms <= 0);
                                    band_frame(&mut pcm_chunk, riff, bridge_cursor, ready);
                                    bridge_cursor += SAMPLES_PER_FRAME;
                                }
                                if ready { bridge_cursor = 0; }
                            } else {
                                bridge_cursor = 0;
                            }
                        }
                        // Never extend a wait into the first frame of a ready line.
                        let empty = st.current.is_none() && st.queue.is_empty() && st.overlap_tail.is_empty();
                        let mut covering = false;
                        let preparing = st.preparing.is_some();
                        let day = (6..22).contains(&crate::m1_meter::jst_now().hour);
                        use crate::sheep_cover::Action;
                        let decision = if st.current.is_none() {
                            let can_cover = day && sheep.is_some() && crate::sheep_cover::visible()
                                && crate::sheep_cover::enabled() && panel_available;
                            st.cover.decide(empty, asr_stalled, preparing, can_cover)
                        } else { Action::Original };
                        if !matches!(decision, Action::Original) {
                            // Hold the ASR head in place. No band tail over the first returning word.
                            band = false;
                            bridge_cursor = 0;
                            if let Action::Play(clip) = decision {
                                st.queue.push_front(clip);
                                waiting = false;
                            }
                        } else if !st.bridge.is_empty() {
                            if let Some(w) = st.preparing.as_mut() {
                                if let Some(cursor) = w.advance(empty, day) {
                                    band_frame(&mut pcm_chunk, st.bridge, cursor, false);
                                    band = true;
                                    covering = true;
                                }
                            }
                        }
                        if st.current.is_none() && !waiting {
                            if let Some(next_utt) = st.pop_for_cast(&mut stage_world) {
                                if st.cover.stock.get(next_utt.air_id).is_none() {
                                    st.cover.reset_gap();
                                }
                                if let Some(b) = &next_utt.voice_track.ears { b.mark_air_start(); }
                                let ts_ms = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0);
                                if let Some(fa) = next_utt.voice_track.persian {
                                    eprintln!("[cast_air] id={} ts_ms={} speaker={} sea={} local={} fa={} route={}",
                                        next_utt.air_id, ts_ms, next_utt.speaker, st.cast.sea, st.cast.local,
                                        fa, next_utt.voice_track.body);
                                }
                                let motion_now = st.last_motion_pct;
                                if next_utt.air_id > 0 {
                                    st.aired_events
                                        .push_back((next_utt.air_id, ts_ms, motion_now));
                                }
                                let pad = next_utt.post_pad_frames;
                                let v_end = voiced_end_sample(&next_utt.samples);
                                let lead_cursor = if should_crossover {
                                    voiced_start_sample(&next_utt.samples)
                                } else {
                                    0
                                };
                                let pre_wait = if !should_crossover && next_utt.entry_gap_ms > 0 {
                                    (next_utt.entry_gap_ms as usize * SAMPLE_RATE as usize) / 1000
                                } else {
                                    0
                                };
                                st.current = Some(ActiveClip {
                                    utt: next_utt,
                                    sample_cursor: lead_cursor,
                                    voiced_end: v_end,
                                    sheep_start: None,
                                    pre_wait_samples: pre_wait,
                                    pad_left: pad,
                                });
                            }
                        }
                        if let Some(current) = st.current.as_ref() {
                            pcm_chunk.fill(0);
                            sheep_lips = st.cover.stock.lips(current.utt.air_id);
                            let (frame_cursor, out_tup, done) = {
                                let active = st.current.as_mut().unwrap();
                                let mut filled = 0usize;
                                if active.pre_wait_samples > 0 {
                                    let wait_n = active.pre_wait_samples.min(SAMPLES_PER_FRAME);
                                    active.pre_wait_samples -= wait_n;
                                    filled = wait_n;
                                }
                                let fc = active.sample_cursor;
                                // Follow the same line as the popup, including its entrance lead.
                                // Keep the last route through an idle exit, never over another line.
                                credit_voice = if crate::roles::role_of(&active.utt.speaker) == crate::roles::Role::Mc {
                                    active.utt.voice_track.at(fc)
                                } else { "" };
                                if filled < SAMPLES_PER_FRAME && active.sample_cursor < active.utt.samples.len() {
                                    let room = SAMPLES_PER_FRAME - filled;
                                    let end = (active.sample_cursor + room).min(active.utt.samples.len());
                                    let n = end - active.sample_cursor;
                                    pcm_chunk[filled..filled + n]
                                        .copy_from_slice(&active.utt.samples[active.sample_cursor..end]);
                                    active.sample_cursor = end;
                                    sheep_credit = active.sheep_credit(fc);
                                    if active.utt.panda_cue_in(fc, end) {
                                        panda_now = Some(active.utt.fx_panda_motif);
                                    }
                                } else if filled == 0 && active.pad_left > 0 {
                                    active.pad_left -= 1;
                                }
                                let primary_mouth = chunk_mouth_open(&pcm_chunk);
                                if fc < active.utt.samples.len() && active.pre_wait_samples == 0 {
                                    let t_ms = (fc as u64 * 1000 / SAMPLE_RATE as u64) as u32;
                                    if active.utt.speaker == crate::sheep_cover::SPEAKER {
                                        sheep_sample = Some(fc);
                                    }
                                    voice_now = active.utt.voice_track.at(fc);
                                    myna_reply = active.utt.voice_track.myna_reply.is_some();
                                    join_loss = active.utt.voice_track.join_loss;
                                    if fc == 0 && active.sample_cursor > 0 && matches!(voice_now, "Genesis / MAXI / FS01" | "Genesis / MAXI + CLAUSE") {
                                        static FIRST: std::sync::Once = std::sync::Once::new();
                                        FIRST.call_once(|| {
                                            let _ = std::thread::Builder::new().spawn(|| {
                                                if let Some(home) = std::env::var_os("HOME") {
                                                    let marker = std::path::PathBuf::from(home)
                                                        .join(".local/share/nukumi-genesis/air.stamp");
                                                    let _ = std::fs::write(marker, b"Genesis01");
                                                }
                                            });
                                        });
                                    }
                                    lip_now = Some((Arc::clone(&active.utt.mouth), t_ms));
                                    beats_now = Some(Arc::clone(&active.utt.voice_track.beats));
                                    en_now = active.utt.en_overlay_at(fc);
                                }
                                let tup = (
                                    active.utt.state,
                                    active.utt.speaker.clone(),
                                    primary_mouth,
                                    active.utt.cue.clone(),
                                    active.utt.overlay_at(fc),
                                    active.utt.brain.clone(),
                                    false,
                                );
                                let finished = active.pre_wait_samples == 0
                                    && active.sample_cursor >= active.utt.samples.len()
                                    && active.pad_left == 0;
                                (fc, tup, finished)
                            };
                            let _ = frame_cursor;
                            for slot in pcm_chunk.iter_mut() {
                                if let Some(under) = st.overlap_tail.pop_front() {
                                    *slot = soft_mix_i16(*slot, under);
                                } else {
                                    break;
                                }
                            }
                            if done {
                                st.current = None;
                            }
                            hold_cast = st.current.as_ref().is_some_and(|c| {
                                let track = &c.utt.voice_track;
                                track.persian.is_some() || track.pc_reply_fa.is_some()
                            });
                            out_tup
                        } else if band {
                            voice_now = if covering { "House Band" } else { "ASR / House Band" };
                            (
                                AirState::Live,
                                crate::house_band::HOUSE_BAND_SPEAKER.to_string(),
                                chunk_mouth_open(&pcm_chunk),
                                SceneCue::default(),
                                None,
                                crate::house_band::HOUSE_BAND_BRAIN.to_string(),
                                false,
                            )
                        } else {
                            if empty && !preparing && day && !rehearsal {
                                stage_world.viewing_seconds = crate::browser_src::viewing_seconds();
                            }
                            pcm_chunk.fill(0);
                            for slot in pcm_chunk.iter_mut() {
                                if let Some(under) = st.overlap_tail.pop_front() {
                                    *slot = under;
                                } else {
                                    break;
                                }
                            }
                            (
                                AirState::Live,
                                String::from("ぬくみ"),
                                0.0,
                                SceneCue::default(),
                                None,
                                OTHER_LINE_BRAIN.to_string(),
                                false,
                            )
                        }
                    }
                };

                if should_stop {
                    break;
                }

                let mut frame_buf = vec![0u8; FRAME_BYTES];
                let panel_on = panel_available && state == AirState::Live;
                let t = lip_now.as_ref().map_or(0, |(_, t)| *t);
                let shape = lip_now.as_ref().and_then(|(spans, _)| spans.iter()
                    .find(|s| s.start_ms <= t && t < s.end_ms)).map_or("-", |s| s.shape);
                let face = beats_now.as_ref().and_then(|beats| beats.iter().rev()
                    .find(|b| b.at_ms <= t && t-b.at_ms < 450)).map(|b| b.chord);
                stage_world.set_lip(lip_now);
                stage_world.set_line_beats(beats_now);
                if let Some(motif) = panda_now {
                    stage_world.trigger_motif(motif);
                }
                // ドラマ編: the face reacts from the public verdict, not from the reply's playback.
                if let Some(clock) = &result_clock {
                    let seen = clock.seen();
                    let over = seen.is_some_and(|(f, _, _)| clock.reveal_over(f));
                    stage_world.note_myna(frame_idx + 1, seen, myna_reply, over);
                }
                let render_t0 = Instant::now();
                stage_world.step_and_render(
                    &mut frame_buf,
                    state,
                    frame_idx,
                    &speaker,
                    mouth,
                    &cue,
                    overlay.as_deref(),
                    &brain,
                );
                if panel_on {
                    let pip = if !crate::sheep_cover::visible() || join_loss.is_some() || myna_reply
                        || en_now.as_ref().is_some_and(|card| card.width > crate::layout::CENTRE_W as usize)
                    { None } else { sheep.as_mut() };
                    let slot = pip.and_then(|player| match (&sheep_lips, sheep_sample) {
                        (Some(lips),Some(fc)) => player.stock_frame(fc, lips.as_slice()),
                        _ => player.next(sheep_sample),
                    });
                    crate::drama_panel::draw(&mut frame_buf, &speaker, shape, face, slot);
                }
                if state != AirState::NiceBoat {
                    if let Some(en) = en_now.as_deref() {
                        crate::stage::draw_en_flash(&mut frame_buf, en);
                    }
                }
                if matches!(state, AirState::Live | AirState::Beep) {
                    if let Some((a,b)) = join_loss {
                        static FIRST_JOIN: std::sync::Once = std::sync::Once::new();
                        FIRST_JOIN.call_once(|| {
                            let _ = std::thread::Builder::new().spawn(move || {
                                if let Some(home) = std::env::var_os("HOME") {
                                    let p = std::path::PathBuf::from(home).join(".local/share/nukumi-genesis/join.stamp");
                                    let _ = std::fs::write(p, format!("{a} {b}"));
                                }
                            });
                        });
                        voice_badge(&mut frame_buf,&format!("SPK2 JOIN LOSS {a}->{b}"));
                    } else {
                        if !panel_on { voice_badge(&mut frame_buf,voice_now); }
                    }
                }
                let render_dt = render_t0.elapsed();
                crate::m1_meter::note_render(render_dt);
                crate::browser_src::note_frame_render(render_dt);
                if crate::stage::left_status_on() {
                    crate::interview_status::draw(&mut frame_buf);
                }
                if state == AirState::NiceBoat || !voice_now.is_empty() && voice_now != credit_voice {
                    credit_voice = "";
                }
                let popup = &stage_world.mc_popup;
                if popup.hidden() && voice_now.is_empty() {
                    credit_voice = "";
                }
                let visibility = if popup.hidden() { 1.0 } else { popup.visual() };
                if sheep_credit > 0.0 {
                    crate::m1_meter::draw_sheep_credit(&mut frame_buf, sheep_credit);
                } else {
                    crate::m1_meter::draw_credit(&mut frame_buf, credit_voice, visibility);
                }
                crate::m1_meter::draw(&mut frame_buf, frame_idx);
                if state != AirState::NiceBoat && !crate::fleet::enabled(frame_idx) {
                    crate::christmas::draw(&mut frame_buf, frame_idx);
                }
                if frame_idx % 8 == 0 {
                    if let Ok(mut st) = shared_bg.lock() {
                        st.last_motion_pct = stage_world.last_motion_pct;
                    }
                }
                let mut pcm_bytes = Vec::with_capacity(SAMPLES_PER_FRAME * 2);
                for &s in &pcm_chunk {
                    pcm_bytes.extend_from_slice(&s.to_le_bytes());
                }
                let meta = if blood {
                    let shield = crate::stage::left_status_on()
                        || (!myna_reply && crate::roles::role_of(&speaker) == crate::roles::Role::Mc)
                        || en_now.as_ref().is_some_and(|card| card.width > crate::layout::CENTRE_W as usize);
                    myna.frame(state == AirState::Live && !panel_on, stage_world.myna_layout(), shield)
                } else { [0; crate::myna::HEAD] };
                if let Some(clock) = &result_clock { clock.advance(frame_idx + 1, &meta); }
                // Send audio first (tiny 1.6 KB packet), then video (2.76 MB frame) onto independent queues
                if !send_with_stop(&audio_tx, pcm_bytes, &stop_mixer)
                    || !send_with_stop(&video_tx, (meta, frame_buf), &stop_mixer)
                {
                    break;
                }
                frame_idx += 1;
                if realtime {
                    let target_t = Duration::from_nanos(frame_idx * 1_000_000_000 / (FPS as u64));
                    if let Some(rem) = target_t.checked_sub(start_clock.elapsed()) {
                        thread::sleep(rem);
                    }
                }
            }
        });

        Ok(Self {
            reactions,
            shared,
            stop_flag,
            abort_io,
            mixer_worker: Some(mixer_worker),
            video_worker: Some(video_worker),
            audio_worker: Some(audio_worker),
            ffmpeg,
            blood,
            relay,
            relay_extra,
            fifo_path,
            _browser_src_guard: crate::browser_src::BrowserSrcGuard,
        })
    }

    pub fn install_sheep_stock(&self, stock: crate::sheep_cover::Stock) {
        self.shared.lock().unwrap().cover.stock = stock;
    }

    pub fn awaiting_manzai(&self, yes: bool) {
        self.shared.lock().unwrap().cover.holding = yes;
    }

    pub fn missed_manzai(&self) {
        let mut s = self.shared.lock().unwrap();
        if s.mode == AirState::Live && s.queue.is_empty() && s.overlap_tail.is_empty() {
            s.cover.missed = true;
        }
    }

    // Reuse only preloaded audio. Never synthesize from the mixer.
    pub fn preparing_line(&self, seq: u64, actor: bool) -> Option<Preparing<'_>> {
        let mut st = self.shared.lock().unwrap();
        if st.mode == AirState::NiceBoat || (st.bridge.is_empty() && (!actor || st.cover.stock.duration_ms() == 0)) { return None; }
        st.cover.preparing_actor = actor;
        st.preparing = Some(Preparation::default());
        Some(Preparing(self, seq))
    }

    pub fn enqueue(&self, utt: Utterance) {
        let mut st = self.shared.lock().unwrap();
        if st.mode != AirState::NiceBoat {
            if let Some(board) = &utt.voice_track.ears {
                st.bridge = board.bridge;
            }
            st.queue.push_back(utt);
        }
    }

    pub fn drain_aired(&self) -> Vec<(u64, u64, f32)> {
        let mut st = self.shared.lock().unwrap();
        st.aired_events.drain(..).collect()
    }

    pub fn last_motion_pct(&self) -> f32 {
        self.shared.lock().map(|s| s.last_motion_pct).unwrap_or(0.0)
    }

    // Use only playback already committed to the audio thread. Reserve time
    // for overlap, captions and the existing opening bridge. Never hold its lock during synthesis.
    pub fn with_mc_headroom<T>(&self, mc: bool, render: impl FnOnce() -> T) -> T {
        if !mc { return render(); }
        let until = {
            let st = self.shared.lock().unwrap();
            let playing = st.current.as_ref().map_or(0, |c| c.voiced_end.saturating_sub(c.sample_cursor));
            let queued = st.queue.front().map_or(0, |u| u.samples.len());
            let ms = (playing + queued) as u64 * 1000 / SAMPLE_RATE as u64;
            Instant::now() + Duration::from_millis(ms.saturating_sub(2000))
        };
        let old = MC_UNTIL.with(|t| t.replace(Some(until)));
        let result = render();
        MC_UNTIL.with(|t| t.set(old));
        result
    }

    pub fn persian_for(&self, speaker: &str) -> bool {
        self.shared.lock().unwrap().cast.persian(speaker)
    }

    pub fn take_revoice(&self) -> Vec<u64> {
        let mut st = self.shared.lock().unwrap();
        if !std::mem::take(&mut st.revoice) { return Vec::new(); }
        st.queue.drain(..).map(|u| u.air_id).collect()
    }

    pub fn queued_len(&self) -> usize {
        let st = self.shared.lock().unwrap();
        st.queue.len()
    }

    pub fn queued_or_playing(&self) -> bool {
        let st = self.shared.lock().unwrap();
        st.current.is_some() || !st.queue.is_empty()
    }

    pub fn take_myna_reaction(&mut self) -> Option<crate::myna_reaction::Verdict> {
        let r = self.reactions.as_mut()?;
        let wait = self.shared.lock().unwrap().reply_wait();
        r.take(wait.map(|n| n + 1))
    }

    pub fn enqueue_myna(&self, utt: Utterance) -> bool {
        let Some(r) = &self.reactions else { return false; };
        let Some(v) = utt.voice_track.myna_reply else { return false; };
        let mut st = self.shared.lock().unwrap();
        let Some(wait) = st.reply_wait() else { return false; };
        if !r.clock.can_start_after(v, wait + 1) { return false; }
        st.queue.push_front(utt);
        true
    }

    pub fn skipped_myna(&self) -> Option<u64> {
        self.reactions.as_ref()?;
        self.shared.lock().unwrap().skipped_reply.take()
    }

    pub fn cancel_myna(&self) {
        if let Some(r) = &self.reactions { r.clock.cancel(); }
    }

    pub fn is_ffmpeg_alive(&mut self) -> bool {
        matches!(self.ffmpeg.try_wait(), Ok(None))
    }

    pub fn current_mode(&self) -> (AirState, Option<String>) {
        let st = self.shared.lock().unwrap();
        (st.mode, st.nice_boat_reason.clone())
    }

    pub fn trigger_nice_boat(&self, reason: &str) {
        if let Some(r) = &self.reactions { r.clock.cancel(); }
        let mut st = self.shared.lock().unwrap();
        st.cover.reset_gap();
        st.cover.holding = false;
        st.mode = AirState::NiceBoat;
        st.nice_boat_reason = Some(reason.to_string());
        st.nice_boat_since = Some(Instant::now());
        st.current = None;
        st.revoice = false;
        st.queue.clear();
    }

    /// Resume `LIVE` if `NICE_BOAT` was held exclusively for `expected_reason` (e.g. `manual_stop_file`).
    pub fn recover_if_reason(&self, expected_reason: &str) -> bool {
        let mut st = self.shared.lock().unwrap();
        if st.mode == AirState::NiceBoat && st.nice_boat_reason.as_deref() == Some(expected_reason)
        {
            st.mode = AirState::Live;
            st.nice_boat_reason = None;
            st.nice_boat_since = None;
            return true;
        }
        false
    }

    /// Auto-recover to `LIVE` once `cooldown` has elapsed for non-manual `NICE_BOAT` triggers.
    pub fn recover_after_cooldown(&self, cooldown: Duration) -> Option<String> {
        let mut st = self.shared.lock().unwrap();
        if st.mode != AirState::NiceBoat {
            return None;
        }
        if st.nice_boat_reason.as_deref() == Some("manual_stop_file") {
            return None;
        }
        if let Some(since) = st.nice_boat_since {
            if since.elapsed() >= cooldown {
                let prev = st.nice_boat_reason.take().unwrap_or_default();
                st.mode = AirState::Live;
                st.nice_boat_since = None;
                return Some(prev);
            }
        }
        None
    }

    pub fn shutdown(self) {
        let _ = self.shutdown_checked();
    }

    /// Include errors that occur while the sender writes the trailer.
    pub fn shutdown_checked(mut self) -> bool {
        let ffmpeg_dead = !matches!(self.ffmpeg.try_wait(), Ok(None));
        self.stop_flag.store(true, Ordering::Relaxed);
        if ffmpeg_dead {
            self.abort_io.store(true, Ordering::Relaxed);
        }
        if let Ok(mut st) = self.shared.lock() {
            st.stop_stream = true;
        }
        if let Some(h) = self.mixer_worker.take() {
            let _ = h.join();
        }
        // Let ffmpeg finish flushing once mixer drops both channel senders; force-kill after grace
        // so wedged ffmpeg cannot keep video_worker/audio_worker blocked in pipe writes.
        let deadline = Instant::now() + FFMPEG_SHUTDOWN_GRACE;
        let clean = loop {
            match self.ffmpeg.try_wait() {
                Ok(Some(status)) => break status.success(),
                Err(_) => break false,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        self.abort_io.store(true, Ordering::Relaxed);
                        if self.blood {
                            // Both the blocked Blood sender and its encoder belong
                            // to this dedicated group, never to the MC or launcher.
                            unsafe extern "C" { fn killpg(pgrp: i32, sig: i32) -> i32; }
                            if let Ok(group) = i32::try_from(self.ffmpeg.id()) {
                                if group > 1 { unsafe { killpg(group, 9); } }
                            }
                        }
                        let _ = self.ffmpeg.kill();
                        let _ = self.ffmpeg.wait();
                        break false;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        };
        self.abort_io.store(true, Ordering::Relaxed);
        if let Some(h) = self.video_worker.take() {
            let _ = h.join();
        }
        if let Some(h) = self.audio_worker.take() {
            let _ = h.join();
        }
        if let Some(r) = self.relay.take() {
            r.shutdown();
        }
        if let Some(r) = self.relay_extra.take() {
            r.shutdown();
        }
        crate::browser_src::shutdown();
        let _ = std::fs::remove_file(&self.fifo_path);
        clean
    }
}

fn open_fifo_write_only(path: &Path, abort_io: &AtomicBool) -> Option<File> {
    loop {
        if abort_io.load(Ordering::Relaxed) {
            return None;
        }
        let mut opts = OpenOptions::new();
        opts.write(true);
        #[cfg(unix)]
        opts.custom_flags(O_NONBLOCK_FLAG);
        match opts.open(path) {
            Ok(f) => return Some(f),
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(ref e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                return None;
            }
            Err(_) => thread::sleep(Duration::from_millis(10)),
        }
    }
}

fn write_nonblocking_with_stop(out: &mut File, buf: &[u8], abort_io: &AtomicBool) -> bool {
    let mut written = 0usize;
    while written < buf.len() {
        if abort_io.load(Ordering::Relaxed) {
            return false;
        }
        match out.write(&buf[written..]) {
            Ok(0) => return false,
            Ok(n) => written += n,
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(2));
            }
            Err(_) => return false,
        }
    }
    true
}

fn send_with_stop<T>(tx: &mpsc::SyncSender<T>, mut item: T, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        match tx.try_send(item) {
            Ok(()) => return true,
            Err(mpsc::TrySendError::Full(returned)) => {
                item = returned;
                thread::sleep(Duration::from_millis(2));
            }
            Err(mpsc::TrySendError::Disconnected(_)) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(tag: u8) -> Arc<SubtitleOverlay> {
        Arc::new(SubtitleOverlay {
            width: 1,
            height: 1,
            rgb: vec![tag, tag, tag],
        })
    }

    fn line(id: u64, who: &str) -> Utterance {
        Utterance {
            air_id: id, state: AirState::Live, speaker: who.into(),
            samples: vec![0; 3 * SAMPLES_PER_FRAME], overlay: None,
            en_flash: vec![], flash: vec![], cue: SceneCue::default(),
            brain: String::new(), voice_track: VoiceTrack::default(),
            post_pad_frames: 0, fx_panda_sample: None,
            fx_panda_motif: crate::panda::LangMotif::China,
            mouth: Arc::new(vec![]), script_id: String::new(), entry_gap_ms: 0,
        }
    }

    #[test]
    fn sheep_credit_tracks_speech_not_wait_silence_or_other_guests() {
        let n = SAMPLES_PER_FRAME;
        let mut utt = line(1, crate::sheep_cover::SPEAKER);
        utt.voice_track.body = "LIVE_WAV";
        utt.samples = vec![0; 20 * n];
        utt.samples[n..16 * n].fill(500);
        let mut clip = ActiveClip {
            voiced_end: voiced_end_sample(&utt.samples), utt, sample_cursor: 0,
            pre_wait_samples: 0, sheep_start: None, pad_left: 4,
        };
        assert_eq!(clip.sheep_credit(0), 0.0); // last full frame of entry gap
        let levels: Vec<_> = (0..20).map(|i| {
            clip.sample_cursor += n;
            clip.sheep_credit(i * n)
        }).collect();
        assert_eq!(levels[0], 0.0);
        assert!(levels[..6].windows(2).all(|w| w[0] < w[1]));
        assert!(levels[5..12].iter().all(|&v| v == 1.0));
        assert!(levels[11..18].windows(2).all(|w| w[0] > w[1]));
        assert_eq!(levels[17..], [0.0; 3]);
        clip.sample_cursor = 7 * n;
        for state in [AirState::NiceBoat, AirState::Beep] {
            clip.utt.state = state;
            assert_eq!(clip.sheep_credit(6 * n), 0.0);
        }
        clip.utt.state = AirState::Live;
        clip.utt.speaker = "Mac".into();
        assert_eq!(clip.sheep_credit(6 * n), 0.0);
    }

    #[test]
    fn persian_is_bound_to_the_painted_cast_before_any_ack() {
        for sea in [false, true] {
            for local in [false, true] {
                for (speaker, selected) in [(crate::roles::MC_NAME, sea && local), ("PC", sea),
                    ("Mac", false), ("guest", false)] {
                    for prepared in [None, Some(false), Some(true)] {
                        let mut head = line(1, speaker);
                        head.voice_track.persian = prepared;
                        let mut st = SharedQueue {
                            cast: SpeechCast { sea, local }, revoice: false,
                            cover: Default::default(), bridge: &[], preparing: None, mode: AirState::Live,
                            nice_boat_reason: None, nice_boat_since: None, current: None,
                            queue: VecDeque::from([head, line(2, "Mac")]),
                            overlap_tail: VecDeque::new(), aired_events: VecDeque::new(),
                            skipped_reply: None, last_motion_pct: 0., stop_stream: false,
                        };
                        let stale = prepared.is_some_and(|p| p != selected);
                        assert_eq!(st.pop_matching().is_none(), stale);
                        assert_eq!(st.revoice, stale);
                        assert!(st.aired_events.is_empty());
                        let mut reply = VoiceTrack::default();
                        reply.pc_reply_fa = prepared;
                        assert_eq!(reply.matches_cast("Mac", st.cast), prepared.is_none_or(|p| p == sea));
                        assert_eq!(st.queue[0].air_id, if stale {1} else {2});
                    }
                }
            }
        }
    }

    #[test]
    fn myna_waits_for_the_actor_and_discards_a_cut_reply_without_losing_the_queue() {
        let mut st = SharedQueue {
            cover: Default::default(),
            bridge: &[], preparing: None, mode: AirState::Live,
            nice_boat_reason: None, nice_boat_since: None,
            current: Some(ActiveClip {
                utt: line(1, "Mac"), sample_cursor: SAMPLES_PER_FRAME + 1,
                pre_wait_samples: 0, voiced_end: 0, sheep_start: None, pad_left: 2,
            }),
            queue: VecDeque::from([line(2, "PC"), line(3, "Mac")]),
            overlap_tail: VecDeque::new(), aired_events: VecDeque::new(),
            cast: SpeechCast::default(), revoice: false,
            skipped_reply: None, last_motion_pct: 0., stop_stream: false,
        };
        assert_eq!(st.reply_wait(), Some(4));
        st.queue[0].entry_gap_ms = -20;
        assert_eq!(st.reply_wait(), None);
        st.queue[0].entry_gap_ms = 0;
        st.queue[0].state = AirState::Beep;
        assert_eq!(st.reply_wait(), None);
        st.queue[0].state = AirState::Live;
        let mut reply = line(4, crate::roles::MC_NAME);
        reply.voice_track.myna_reply = crate::myna_reaction::Verdict::parse(b"MYR1 10 4 4 2 2");
        st.queue.push_front(reply);
        assert_eq!(st.reply_wait(), None);
        let clock = crate::myna_reaction::Clock::default();
        let mut header = [0; crate::myna::HEAD];
        header[4] = 1;
        clock.advance(10, &header);
        st.drop_late_reply(&clock);
        assert_eq!(st.queue[0].air_id, 4);
        clock.cancel();
        st.drop_late_reply(&clock);
        assert_eq!(st.skipped_reply, Some(4));
        assert_eq!(st.current.as_ref().unwrap().utt.air_id, 1);
        assert_eq!(st.queue.iter().map(|u| u.air_id).collect::<Vec<_>>(), [2,3]);
    }

    #[test]
    fn flash_overlay_follows_phrase_onsets() {
        let utt = Utterance {
            air_id: 0,
            state: AirState::Live,
            speaker: String::new(),
            samples: vec![0; 10_000],
            overlay: None,
            en_flash: Vec::new(),
            flash: vec![
                FlashFrame {
                    start_sample: 2_000,
                    overlay: card(1),
                },
                FlashFrame {
                    start_sample: 5_000,
                    overlay: card(2),
                },
            ],
            cue: SceneCue::default(),
            brain: String::new(),
            voice_track: VoiceTrack::default(),
            post_pad_frames: 0,
            fx_panda_sample: None,
            fx_panda_motif: crate::panda::LangMotif::China,
            mouth: Arc::new(Vec::new()),
            script_id: String::new(),
            entry_gap_ms: 0,
        };
        assert!(utt.overlay_at(0).is_none());
        assert_eq!(utt.overlay_at(2_000).unwrap().rgb[0], 1);
        assert_eq!(utt.overlay_at(4_999).unwrap().rgb[0], 1);
        assert_eq!(utt.overlay_at(9_999).unwrap().rgb[0], 2);
    }

    #[test]
    fn duo_kuigimi_overlap_mixes_two_voices_and_preserves_beep_isolation() {
        // Two 1-second active clips (18,000 active samples + 2,400 trailing zeros)
        let mut a = vec![6_000i16; 18_000];
        a.extend(std::iter::repeat(0i16).take(2_400));
        let mut b = vec![0i16; 1_200];
        b.extend(std::iter::repeat(8_000i16).take(16_000));

        let (seq_pcm, _) = mix_duo_timeline(&[
            ("PC", AirState::Live, &a, 0),
            ("Mac", AirState::Live, &b, 35),
        ]);
        let (ov_pcm, spans) = mix_duo_timeline(&[
            ("PC", AirState::Live, &a, 0),
            ("Mac", AirState::Live, &b, -130),
        ]);
        // Kuigimi overlap must shorten total timeline by > 3,500 samples (trims silent pads + 130ms voice overlap)
        assert!(
            ov_pcm.len() + 3_500 < seq_pcm.len(),
            "kuigimi must tighten timeline: ov={} vs seq={}",
            ov_pcm.len(),
            seq_pcm.len()
        );
        // At Mac's entry `spans[1].0`, both Mac (8000) and ducked PC (~4000-6000) coexist -> > 11,000!
        let entry_val = ov_pcm[spans[1].0 + 300];
        assert!(
            entry_val > 11_000,
            "both voices must coexist acoustically during kuigimi crossover, got {entry_val}"
        );
        // Beep lines must NEVER overlap even if negative gap_ms is passed
        let (beep_pcm, _) = mix_duo_timeline(&[
            ("PC", AirState::Live, &a, 0),
            ("Mac", AirState::Beep, &b, -130),
        ]);
        assert!(beep_pcm.len() > a.len() + b.len());

        // Deep -280ms kuigimi overlap tightens timeline strictly more than -130ms and -220ms
        let (ov220_pcm, _) = mix_duo_timeline(&[
            ("PC", AirState::Live, &a, 0),
            ("Mac", AirState::Live, &b, -220),
        ]);
        let (ov280_pcm, _) = mix_duo_timeline(&[
            ("PC", AirState::Live, &a, 0),
            ("Mac", AirState::Live, &b, -280),
        ]);
        assert!(ov220_pcm.len() < ov_pcm.len(), "-220ms must shorten beyond -130ms");
        assert!(ov280_pcm.len() < ov220_pcm.len(), "-280ms must shorten beyond -220ms");

        // Long 3.2s setup with 240ms comma valley gets quiet partner aizuchi injected cleanly
        let mut long_setup = vec![5_000i16; 24_000 * 32 / 10];
        for s in &mut long_setup[24_000..24_000 + 6_000] {
            *s = 0;
        }
        let backchannel = vec![9_000i16; 3_600]; // 150 ms "おん"
        let pos = inject_partner_aizuchi(&mut long_setup, &backchannel);
        assert!(pos.is_some(), "must find mid-utterance comma breath pocket");
        let p0 = pos.unwrap();
        assert!(long_setup[p0 + 500] > 2_000 && long_setup[p0 + 500] < 4_000);

        // Accelerated Shabekuri 2.6s setup with 120ms comma valley passes via pass-2 fallback
        let mut fast_setup = vec![5_000i16; 24_000 * 26 / 10];
        for s in &mut fast_setup[20_000..20_000 + 2_880] {
            *s = 0;
        }
        assert!(inject_partner_aizuchi(&mut fast_setup, &backchannel).is_some());
        // Single-clause 2.6s clip with only an 80ms sokuon closure must NOT trigger pass-2 aizuchi
        let mut sokuon_only = vec![5_000i16; 24_000 * 26 / 10];
        for s in &mut sokuon_only[20_000..20_000 + 1_920] {
            *s = 0;
        }
        assert!(inject_partner_aizuchi(&mut sokuon_only, &backchannel).is_none());
    }

    #[test]
    fn static_overlay_used_when_no_flash_frames() {
        let utt = Utterance {
            air_id: 0,
            state: AirState::Live,
            speaker: String::new(),
            samples: Vec::new(),
            overlay: Some(card(7)),
            en_flash: Vec::new(),
            flash: Vec::new(),
            cue: SceneCue::default(),
            brain: String::new(),
            voice_track: VoiceTrack::default(),
            post_pad_frames: 0,
            fx_panda_sample: None,
            fx_panda_motif: crate::panda::LangMotif::China,
            mouth: Arc::new(Vec::new()),
            script_id: String::new(),
            entry_gap_ms: 0,
        };
        assert_eq!(utt.overlay_at(123).unwrap().rgb[0], 7);
    }

    fn temp_mp4_path(tag: &str) -> PathBuf {
        let seq = NEXT_FIFO_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "mini_bunshinkyoku_test_{}_{}_{}.mp4",
            tag,
            std::process::id(),
            seq
        ))
    }

    const FAKE_YT_KEY: &str = "fake-yt-key-1111-2222-3333";
    const FAKE_X_KEY: &str = "fake_x_key_AbCdEf123456";

    fn fake_endpoint(tls: bool, host: &str, port: u16, app: &str, key: &str) -> RtmpEndpoint {
        RtmpEndpoint {
            tls,
            host: host.into(),
            port,
            app: app.into(),
            key: key.into(),
        }
    }

    #[test]
    fn tee_escape_handles_colons_pipes_quotes_and_backslashes() {
        assert_eq!(
            tee_escape_option_value("rtmps://x.example.com:443/x"),
            "rtmps\\\\://x.example.com\\\\:443/x"
        );
        assert_eq!(tee_escape_url("rtmp://127.0.0.1:1935/a|b'c"), "rtmp://127.0.0.1:1935/a\\|b\\'c");
        // option value level: `]` is escaped for the option parser, `|` only for the outer tokenizer.
        assert_eq!(tee_escape_option_value("a]b|c"), "a\\\\]b\\|c");
    }

    #[test]
    fn tee_dual_spec_has_both_slaves_x_ignores_failure_and_youtube_aborts() {
        let yt = fake_endpoint(true, "a.rtmp.youtube.com", 443, "live2", FAKE_YT_KEY);
        let x = fake_endpoint(true, "x-ingest.example.com", 443, "x", FAKE_X_KEY);
        // Local URLs only ever carry same-length dummy keys, never the real ones.
        let yt_local = format!("rtmp://127.0.0.1:41001/live2/{}", "D".repeat(FAKE_YT_KEY.len()));
        let x_local = format!("rtmp://127.0.0.1:41002/x/{}", "E".repeat(FAKE_X_KEY.len()));
        let spec = tee_dual_output_spec(&yt.public_tcurl(), &yt_local, &x.public_tcurl(), &x_local);

        let slaves: Vec<&str> = spec.split('|').collect();
        assert_eq!(slaves.len(), 2, "{}", spec);
        assert!(slaves[0].starts_with("[f=flv:rtmp_tcurl=rtmps\\\\://a.rtmp.youtube.com\\\\:443/live2]rtmp://127.0.0.1:41001/live2/DDD"));
        assert!(!slaves[0].contains("onfail"), "YouTube must keep the default (abort) policy");
        assert!(slaves[1].starts_with("[f=flv:onfail=ignore:use_fifo=1:fifo_options=drop_pkts_on_overflow=1\\\\:queue_size=600:rtmp_tcurl=rtmps\\\\://x-ingest.example.com\\\\:443/x]rtmp://127.0.0.1:41002/x/EEE"));
        assert!(!spec.contains(FAKE_YT_KEY));
        assert!(!spec.contains(FAKE_X_KEY));
    }

    #[test]
    fn tee_dual_spec_uses_the_extra_scheme_as_is_for_plain_rtmp() {
        let x = fake_endpoint(false, "x-ingest.example.com", 80, "live", FAKE_X_KEY);
        let spec = tee_dual_output_spec("rtmps://a.rtmp.youtube.com:443/live2", "rtmp://127.0.0.1:1/live2/k", &x.public_tcurl(), "rtmp://127.0.0.1:2/live/k2");
        assert!(spec.contains("rtmp_tcurl=rtmp\\\\://x-ingest.example.com\\\\:80/live]"), "{}", spec);
    }

    #[test]
    fn air_target_debug_masks_both_keys() {
        let t = AirTarget::ZeroKeyRtmpTee {
            primary: fake_endpoint(true, "a.rtmp.youtube.com", 443, "live2", FAKE_YT_KEY),
            extra: fake_endpoint(true, "x-ingest.example.com", 443, "x", FAKE_X_KEY),
        };
        let dbg = format!("{:?}", t);
        assert!(!dbg.contains(FAKE_YT_KEY) && !dbg.contains(FAKE_X_KEY), "{}", dbg);
        assert!(dbg.contains("REDACTED"));
    }

    fn free_local_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn process_args(pid: u32) -> String {
        let out = Command::new("ps")
            .args(["-o", "args=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// End to end with fake local RTMP ingests: one encode is tee'd to two relays; killing the X
    /// ingest mid-stream must leave the primary output streaming, and `ps` must show no real key.
    #[test]
    fn dual_output_primary_keeps_streaming_when_x_ingest_dies() {
        let Some(ffmpeg_bin) = resolve_ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let (p_port, x_port) = (free_local_port(), free_local_port());
        let p_out = temp_mp4_path("dual_primary").with_extension("flv");
        let x_out = temp_mp4_path("dual_x").with_extension("flv");
        let listen = |port: u16, out: &Path| {
            Command::new(&ffmpeg_bin)
                .args(["-y", "-loglevel", "error", "-analyzeduration", "1000000", "-listen", "1", "-i"])
                .arg(format!("rtmp://127.0.0.1:{}/live2/ingest", port))
                .args(["-c", "copy", "-f", "flv"])
                .arg(out)
                .stdin(Stdio::null())
                .spawn()
                .unwrap()
        };
        let mut p_srv = listen(p_port, &p_out);
        let mut x_srv = listen(x_port, &x_out);
        thread::sleep(Duration::from_millis(600));

        let target = AirTarget::ZeroKeyRtmpTee {
            primary: fake_endpoint(false, "127.0.0.1", p_port, "live2", FAKE_YT_KEY),
            extra: fake_endpoint(false, "127.0.0.1", x_port, "live2", FAKE_X_KEY),
        };
        let mut engine = AirEngine::spawn(target, true, true).unwrap();
        let args = process_args(engine.ffmpeg.id());
        let mut args = args;
        if std::env::var_os("MINI_BLOOD_AIR").is_some() {
            assert!(args.contains("--myna-v1") && args.contains(" pair "));
            // When the sender runs, the encoder is its child. Check both process command lines.
            let mut child = String::new();
            for _ in 0..100 {
                let list = Command::new("ps").args(["-axo", "ppid=,args="]).output().unwrap();
                child = String::from_utf8_lossy(&list.stdout).lines()
                    .find(|l| l.split_whitespace().next() == Some(&engine.ffmpeg.id().to_string())
                        && l.contains("-f tee")).unwrap_or_default().to_owned();
                if !child.is_empty() { break; }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(!child.is_empty(), "Blood did not launch a tee encoder");
            args.push_str(&child);
        }
        assert!(args.contains("-f tee"));
        assert!(!args.contains(FAKE_YT_KEY) && !args.contains(FAKE_X_KEY), "key leaked in ps: {}", args);

        // The fake ingests analyze ~1 s of stream before they start writing their file.
        thread::sleep(Duration::from_millis(4500));
        let x_size_before = std::fs::metadata(&x_out).map(|m| m.len()).unwrap_or(0);
        assert!(x_size_before > 0, "X ingest never received data");
        let p_size_mid = std::fs::metadata(&p_out).map(|m| m.len()).unwrap_or(0);
        assert!(p_size_mid > 0, "primary ingest never received data");

        let _ = x_srv.kill();
        let _ = x_srv.wait();
        // Static test frames encode to little data and the fake ingest buffers its file writes, so poll.
        let waited = Instant::now();
        let mut p_size_after = p_size_mid;
        while p_size_after <= p_size_mid && waited.elapsed() < Duration::from_secs(12) {
            thread::sleep(Duration::from_millis(250));
            p_size_after = std::fs::metadata(&p_out).map(|m| m.len()).unwrap_or(0);
        }
        assert!(engine.is_ffmpeg_alive(), "ffmpeg must survive an X ingest failure");
        assert!(p_size_after > p_size_mid, "primary stopped growing after X died");

        let t0 = Instant::now();
        engine.shutdown();
        assert!(t0.elapsed() < Duration::from_secs(8), "shutdown too slow: {:?}", t0.elapsed());
        let _ = p_srv.kill();
        let _ = p_srv.wait();
        let _ = std::fs::remove_file(&p_out);
        let _ = std::fs::remove_file(&x_out);
    }

    /// X ingest unreachable from the very start (wrong host/port): YouTube still goes live.
    #[test]
    fn dual_output_primary_streams_when_x_ingest_is_down_from_the_start() {
        let Some(ffmpeg_bin) = resolve_ffmpeg() else {
            eprintln!("skipped: ffmpeg not found");
            return;
        };
        let (p_port, x_port) = (free_local_port(), free_local_port()); // nothing ever listens on x_port
        let p_out = temp_mp4_path("dual_down_primary").with_extension("flv");
        let mut p_srv = Command::new(&ffmpeg_bin)
            .args(["-y", "-loglevel", "error", "-analyzeduration", "1000000", "-listen", "1", "-i"])
            .arg(format!("rtmp://127.0.0.1:{}/live2/ingest", p_port))
            .args(["-c", "copy", "-f", "flv"])
            .arg(&p_out)
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        thread::sleep(Duration::from_millis(600));

        let target = AirTarget::ZeroKeyRtmpTee {
            primary: fake_endpoint(false, "127.0.0.1", p_port, "live2", FAKE_YT_KEY),
            extra: fake_endpoint(false, "127.0.0.1", x_port, "live2", FAKE_X_KEY),
        };
        let mut engine = AirEngine::spawn(target, true, true).unwrap();
        let waited = Instant::now();
        let mut size = 0;
        while size == 0 && waited.elapsed() < Duration::from_secs(12) {
            thread::sleep(Duration::from_millis(250));
            size = std::fs::metadata(&p_out).map(|m| m.len()).unwrap_or(0);
        }
        assert!(engine.is_ffmpeg_alive(), "ffmpeg must survive an unreachable X ingest");
        assert!(size > 0, "primary ingest received nothing while X was down");

        engine.shutdown();
        let _ = p_srv.kill();
        let _ = p_srv.wait();
        let _ = std::fs::remove_file(&p_out);
    }

    #[test]
    fn shutdown_returns_promptly_when_ffmpeg_dies_mid_stream() {
        if resolve_ffmpeg().is_none() {
            eprintln!("skipped: ffmpeg not found");
            return;
        }
        let out = temp_mp4_path("dead_ffmpeg");
        let mut engine = AirEngine::spawn(AirTarget::LocalMp4(out.clone()), true, false).unwrap();

        // Let ffmpeg open both pipes and consume enough frames to fill the FIFO if wedged.
        thread::sleep(Duration::from_millis(400));
        let _ = engine.ffmpeg.kill();
        let wait_dead = Instant::now();
        while engine.is_ffmpeg_alive() && wait_dead.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!engine.is_ffmpeg_alive());
        // Give mixer/audio worker time to attempt writing after ffmpeg is gone (reproduces FIFO hang).
        thread::sleep(Duration::from_millis(200));

        let t0 = Instant::now();
        assert!(!engine.shutdown_checked());
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "shutdown hung after ffmpeg exited: {:?}",
            t0.elapsed()
        );
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn shutdown_completes_cleanly_on_normal_mp4_run() {
        if resolve_ffmpeg().is_none() {
            eprintln!("skipped: ffmpeg not found");
            return;
        }
        let out = temp_mp4_path("normal_mp4");
        let engine = AirEngine::spawn(AirTarget::LocalMp4(out.clone()), true, false).unwrap();
        thread::sleep(Duration::from_millis(400));

        let t0 = Instant::now();
        engine.shutdown();
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "normal shutdown took too long: {:?}",
            t0.elapsed()
        );
        let meta = std::fs::metadata(&out).expect("mp4 written");
        assert!(meta.len() > 0);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn monotonic_rtmp_ts_offset_stays_inside_flv_31bit_ms_budget() {
        let off = monotonic_rtmp_ts_offset_secs();
        assert!(off < 864_000);
        assert!(off * 1000 < i32::MAX as u64);
    }
}


// Finish on a single 30 fps fade frame before the MC, with no overlap.
fn band_frame(dst: &mut [i16], riff: &[i16], cursor: usize, release: bool) {
    let n = dst.len() as i32;
    for (i, sample) in dst.iter_mut().enumerate() {
        let v = riff[(cursor + i) % riff.len()];
        *sample = if release { (v as i32 * (n - 1 - i as i32) / n) as i16 } else { v };
    }
}

#[test]
fn preparation_only_covers_an_empty_daytime_queue() {
    let mut w = Preparation::default();
    for _ in 0..FPS {
        assert_eq!(w.advance(true, false), None);
        assert_eq!(w.advance(false, true), None);
    }
    for _ in 0..FPS / 5 { assert_eq!(w.advance(true, true), None); }
    assert_eq!(w.advance(true, true), Some(0));
    assert_eq!(w.advance(true, true), Some(SAMPLES_PER_FRAME));
    assert_eq!(w.advance(false, true), None);
    assert_eq!(w.advance(true, false), None);
}

#[test]
fn band_frame_wraps_and_releases_to_zero() {
    let mut frame = [0; 4];
    band_frame(&mut frame, &[100, 200, 300], 2, false);
    assert_eq!(frame, [300, 100, 200, 300]);
    band_frame(&mut frame, &[400], 0, true);
    assert_eq!(frame, [300, 200, 100, 0]);
}
