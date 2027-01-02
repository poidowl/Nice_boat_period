//! Manzai spool: lines written by the manzai orchestrator (`scripts/manzai_loop.py`) for the
//! two local-LLM comedians (丸三つぬくみ / ロボアンカ) and the template MC (`司会`).
//!
//! * The orchestrator writes one JSON object per file into `<work>/manzai_spool/`, named
//!   `<seq>.json` (zero-padded, written as `.tmp` then renamed). Fields:
//!   `seq`, `round`, `speaker`, `text` (`字幕` or `字幕｜かな`), `kind` (`llm` | `mc`),
//!   `brain` (credit for the C.B. lineup), optional `model` / `spec` / `machine` / `tok_s` (the
//!   comedian's own model id with quant, machine spec line, machine tag and measured speed; the
//!   C.B. lineup in manzai mode shows model + spec, see [`crate::stage::cb_manzai_note`]),
//!   `topic`, and `role` (`robo` | `maru3` | `mc`): the
//!   comedians use their own on-air names, and `role` tells [`crate::roles`] which drawn
//!   character (ロボアンカ / centre ぬくみ) moves its mouth and lends its voice.
//! * The air loop takes the lowest `seq` when it is ready for the next line, removes the file,
//!   and answers in `<work>/manzai_ack.jsonl`: `queued` (synthesized and queued), `aired`
//!   (started playing, with `aired_ts_ms` and `dur_ms`), `dropped` (the fuse tripped and
//!   NICE_BOAT fired, or factcheck/TTS refused the line; the orchestrator stops waiting),
//!   or `skipped` (kill switch).
//! * While lines keep coming, the shelf waits. If nothing new arrives for [`HOLD`] (30 s) the
//!   shelf comes back on its own. With an empty spool the whole thing is inert.
//!
//! Kill switches, each independent, checked about once a second:
//! `MANZAI=0` at start or `<work>/manzai.off` (no manzai lines at all; queued files are
//! drained as `skipped`), and `MANZAI_MC=0` or `<work>/manzai_mc.off` (MC lines only), and
//! `MANZAI_VOICE_MAP=0` or `<work>/manzai_voice_map.off` (ignore the per-line voice overrides).
//!
//! Optional voice overrides carried on each comedian line: `voice_rate` (speaking speed,
//! 1.05 = 5 % faster), `voice_hz_scale` (pitch multiplier) and `voice_breath_scale`
//! (aspiration / breathiness multiplier). The orchestrator computes them as the character's
//! configured good centre plus a small offset, by default once per round from the MC's speed
//! probe (so they stay fixed within a round), optionally from a slow EMA with a per-line step
//! limit. They are applied on top of the speaker's VoiceBank options for that one
//! utterance ([`crate::kuda::apply_voice_override`]); `voices.json` is never rewritten. Values are
//! clamped to [`VOICE_RATE_MIN`]..[`VOICE_RATE_MAX`], [`VOICE_HZ_MIN`]..[`VOICE_HZ_MAX`] and
//! [`VOICE_BREATH_MIN`]..[`VOICE_BREATH_MAX`].
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the shelf waits for the next manzai line before it takes over again.
pub const HOLD: Duration = Duration::from_secs(30);
/// Spool directory scan interval.
const POLL_EVERY: Duration = Duration::from_millis(200);
const ACK_MAX_BYTES: u64 = 512 * 1024;
const ACK_KEEP_BYTES: u64 = 128 * 1024;
/// Hard clamps for the per-line voice overrides (the orchestrator clamps first, from its config).
/// Kept narrow on purpose: big swings would reveal that every character is the same engine, and
/// each character must stay around its own base voice (丸三つ high, ロボ low, 司会 in between).
pub const VOICE_RATE_MIN: f64 = 0.9;
pub const VOICE_RATE_MAX: f64 = 1.1;
pub const VOICE_HZ_MIN: f64 = 0.95;
pub const VOICE_HZ_MAX: f64 = 1.05;
pub const VOICE_BREATH_MIN: f64 = 0.8;
pub const VOICE_BREATH_MAX: f64 = 1.3;
/// Talking speed for every manzai voice (PC, Mac and the MC), multiplied on top of the per-line
/// override. P asked for a bit faster talk (2026-12-04): there is token headroom to spare.
/// Change it live with `<work>/manzai_speed` (a number such as 1.2), or `MANZAI_TALK_SPEED` at start.
pub const TALK_SPEED_DEFAULT: f64 = 1.15;
pub const TALK_SPEED_MIN: f64 = 0.8;
pub const TALK_SPEED_MAX: f64 = 1.5;

/// Apply the talking speed to a line's override (a line without one gets a speed-only override).
pub fn with_talk_speed(v: Option<VoiceOverride>, speed: f64) -> Option<VoiceOverride> {
    if !speed.is_finite() || (speed - 1.0).abs() < 1e-6 {
        return v;
    }
    let mut o = v.unwrap_or(VoiceOverride { rate: 1.0, hz_scale: 1.0, breath_scale: 1.0 });
    o.rate *= speed.clamp(TALK_SPEED_MIN, TALK_SPEED_MAX);
    Some(o)
}

fn parse_speed(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// Per-utterance voice override from the spool (speaking speed and pitch multipliers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceOverride {
    /// Speaking speed: 1.0 = the character's base speed, 1.3 = 30 % faster.
    pub rate: f64,
    /// Pitch multiplier on the character's base hz.
    pub hz_scale: f64,
    /// Breathiness multiplier on the character's base aspiration (`asp` / `asp_mid`).
    pub breath_scale: f64,
}

impl VoiceOverride {
    /// Clamp the values (missing ones = 1.0); `None` if none is a usable number.
    pub fn new(
        rate: Option<f64>,
        hz_scale: Option<f64>,
        breath_scale: Option<f64>,
    ) -> Option<Self> {
        let ok = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > 0.0);
        let (rate, hz, breath) = (ok(rate), ok(hz_scale), ok(breath_scale));
        if rate.is_none() && hz.is_none() && breath.is_none() {
            return None;
        }
        Some(Self {
            rate: rate.unwrap_or(1.0).clamp(VOICE_RATE_MIN, VOICE_RATE_MAX),
            hz_scale: hz.unwrap_or(1.0).clamp(VOICE_HZ_MIN, VOICE_HZ_MAX),
            breath_scale: breath
                .unwrap_or(1.0)
                .clamp(VOICE_BREATH_MIN, VOICE_BREATH_MAX),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Written by a local LLM (factchecked; banned words trip the fuse and fire NICE_BOAT).
    Llm,
    /// MC template line with measured numbers only.
    Mc,
    /// Live Late-Night House Band (`バンマス`) musical TTS sting (curated vocal-horn scat, not LLM).
    Band,
}

impl LineKind {
    /// Source tag used in the air log and the factcheck switch.
    pub fn src_tag(self) -> &'static str {
        match self {
            LineKind::Llm => "manzai_llm",
            LineKind::Mc => "manzai_mc",
            LineKind::Band => "manzai_band",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManzaiLine {
    pub seq: u64,
    pub round: u64,
    pub speaker: String,
    pub text: String,
    pub kind: LineKind,
    pub brain: String,
    pub topic: String,
    /// `robo` / `maru3` / `mc` from the spool (which drawn character speaks this on-air name).
    pub role: String,
    /// Optional per-line voice override (`voice_rate` / `voice_hz_scale`), comedian lines only.
    pub voice: Option<VoiceOverride>,
    /// C.B. detail from the comedian's own machine (all optional; empty = unknown, the lineup uses
    /// its defaults): the model id with quant (`model`), the machine spec line (`spec`), the machine
    /// tag (`machine`: PC / Mac) and the line's measured speed (`tok_s`, 0 = unknown).
    pub model: String,
    pub spec: String,
    pub machine: String,
    pub tok_s: f64,
    pub ttft_ms: f64,
    /// Optional emotion cue from autonomy API (e.g. shocked, happy, deadpan, sleepy).
    pub emotion: String,
    /// Optional SFX cue from autonomy API (none|drumroll|slap|chime|cricket|laugh).
    pub sfx_cue: String,
    /// Where the Chinese/Hangul part of a comedian line starts, as a fraction (0..=1) of the subtitle
    /// (`zh_start` from the orchestrator). Drives the percussion cue and the centre motif. None = no leak.
    pub zh_start: Option<f64>,
    /// Which language leaked (`"zh"` = Chinese panda + gong, `"ko"` = Hangul Korean tiger + kkwaenggwari; empty when none).
    pub leak_lang: String,
    /// English flash subtitle for the top centre of the screen (`en` from the orchestrator, written by
    /// the second-stage translation call). Comedian lines only; empty = none. NOT yet inspected: the
    /// air loop runs it through the fuse before use.
    pub en: String,
    /// Optional Persian translation. The stage chooses whether the on-air costume uses it.
    pub fa: String,
    /// English word or short phrase from `en` that the translator rendered as the Japanese beep word
    /// (`en_beep` from the orchestrator). Empty = no mapping; the flash is then hidden on a beep line.
    pub en_beep: String,
    /// Program-measured numeric facts known to the orchestrator for this turn (`facts` array).
    /// Used by `factcheck_llm_line_with_facts` to distinguish real measured numbers from fabrications.
    pub facts: Vec<f64>,
    /// UNIX timestamp (seconds) when `facts` were measured (`facts_ts`).
    pub facts_ts: u64,
    /// Optional turn-taking entry gap in ms (`< 0` = kuigimi acoustic overlap, `> 0` = deadpan ma).
    pub gap_ms: Option<i32>,
    /// Optional comedic escalation / tendon speed multiplier (`1.0` = base, independent of `voice_rate`).
    pub tendon_rate: Option<f64>,
    /// Optional whitelisted partner backchannel cue (`SAFE_AIZUCHI_CUES` only).
    pub aizuchi: Option<String>,
    /// Optional House Band musical cue (`rimshot` | `sad_trombone` | `fanfare` | `ko_brass` | `walk_on` | `drumroll` | `outro` | `opener` | `kanedarai` | `yose` | `jackpot` | `cancan` | `best_ten` | `kusudama` | `harisen` | `bon_mawari` | `eyecatch` | `rescue_swing` | `curtain_call`).
    pub band_cue: String,
    /// Optional pre-rendered 24 kHz mono 16-bit PCM WAV under `<work>/live_onair/` (<= 30 s).
    /// Played directly instead of TTS when valid; falls back to normal TTS otherwise.
    pub wav: Option<String>,
}

impl ManzaiLine {
    /// 台本 identity for Rust ぬくみ's outfit: one outfit per manzai round.
    pub fn script_id(&self) -> String {
        format!("manzai:{}", self.round)
    }
}

fn env_allows(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        Err(_) => true,
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Minimal JSON escape for the ack lines.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// String field of a flat JSON object (handles the usual escapes and `\uXXXX`).
pub fn json_str(obj: &str, field: &str) -> Option<String> {
    let pat = format!("\"{}\"", field);
    let mut from = 0usize;
    while let Some(rel) = obj[from..].find(&pat) {
        let pos = from + rel;
        let after = obj[pos + pat.len()..].trim_start();
        if let Some(rest) = after.strip_prefix(':') {
            if let Some(body) = rest.trim_start().strip_prefix('"') {
                let mut out = String::new();
                let mut chars = body.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('u') => {
                                let hex: String = chars.by_ref().take(4).collect();
                                let cp = u32::from_str_radix(&hex, 16).ok()?;
                                // Surrogate pairs (emoji) are not expected; skip them.
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            }
                            Some(o) => out.push(o),
                            None => return None,
                        },
                        '"' => return Some(out),
                        c => out.push(c),
                    }
                }
                return None;
            }
        }
        from = pos + pat.len();
    }
    None
}

/// Unsigned integer field of a flat JSON object.
pub fn json_u64(obj: &str, field: &str) -> Option<u64> {
    let pat = format!("\"{}\"", field);
    let pos = obj.find(&pat)?;
    let after = obj[pos + pat.len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Number field of a flat JSON object.
pub fn json_f64(obj: &str, field: &str) -> Option<f64> {
    let pat = format!("\"{}\"", field);
    let pos = obj.find(&pat)?;
    let after = obj[pos + pat.len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let num: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
        .collect();
    num.parse().ok()
}

fn json_f64_array(obj: &str, field: &str) -> Vec<f64> {
    let pat = format!("\"{}\"", field);
    let Some(pos) = obj.find(&pat) else {
        return Vec::new();
    };
    let Some(after) = obj[pos + pat.len()..].trim_start().strip_prefix(':') else {
        return Vec::new();
    };
    let Some(inner) = after.trim_start().strip_prefix('[') else {
        return Vec::new();
    };
    let Some(end) = inner.find(']') else {
        return Vec::new();
    };
    inner[..end]
        .split(',')
        .filter_map(|tok| tok.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

fn is_hangul_char(ch: char) -> bool {
    let cp = ch as u32;
    (0xAC00..=0xD7AF).contains(&cp)
        || (0x1100..=0x11FF).contains(&cp)
        || (0x3130..=0x318F).contains(&cp)
}

fn is_cyrillic_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x0400..=0x052F).contains(&cp)
        || (0x2DE0..=0x2DFF).contains(&cp)
        || (0xA640..=0xA69F).contains(&cp)
}

// Same one-line alphabet and character budget as manzai_loop._FA_LINE.
// A missing or invalid alternative never changes the original subtitle or reading.
fn valid_persian(text: &str) -> bool {
    const LETTERS: &str = "ءآأؤإئابتثجچحخدذرزژسشصضطظعغفقکگلمنوهۀیپ";
    text.chars().count() <= 160
        && text.chars().any(|c| LETTERS.contains(c))
        && text.chars().all(|c| {
            LETTERS.contains(c)
                || matches!(c, '\u{064b}'..='\u{0655}' | '\u{0670}' | '\u{200c}')
                || " ،؛؟.!?,:;…".contains(c)
        })
        && matches!(crate::fuse::check_text(text, true), crate::fuse::Verdict::Allow)
}

/// Parse one spool file body. `None` = malformed (the file is removed and acked as dropped).
pub fn parse_line(body: &str) -> Option<ManzaiLine> {
    let seq = json_u64(body, "seq")?;
    let speaker = json_str(body, "speaker")?.trim().to_string();
    let text = json_str(body, "text")?.trim().to_string();
    if speaker.is_empty() || text.is_empty() || speaker.chars().count() > 20 {
        return None;
    }
    let kind = match json_str(body, "kind").as_deref() {
        Some("mc") => LineKind::Mc,
        Some("band") => LineKind::Band,
        Some("llm") | None => LineKind::Llm,
        Some(_) => return None,
    };
    let role = json_str(body, "role").unwrap_or_default();
    let fa = json_str(body, "fa")
        .filter(|s| {
            let eligible = match role.as_str() {
                "mc" => speaker == crate::roles::MC_NAME && kind != LineKind::Band,
                "robo" | "drawer" => kind == LineKind::Llm
                    && speaker != crate::roles::DEFAULT_MARU3_NAME && speaker != crate::roles::MC_NAME,
                _ => false,
            };
            eligible && valid_persian(s) && crate::fuse::count_beep_occurrences(&text) == 0
        })
        .unwrap_or_default();
    Some(ManzaiLine {
        seq,
        round: json_u64(body, "round").unwrap_or(0),
        speaker,
        text,
        kind,
        brain: json_str(body, "brain").unwrap_or_default(),
        topic: json_str(body, "topic").unwrap_or_default(),
        role,
        model: json_str(body, "model").unwrap_or_default(),
        spec: json_str(body, "spec").unwrap_or_default(),
        machine: json_str(body, "machine").unwrap_or_default(),
        tok_s: json_f64(body, "tok_s").filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0),
        ttft_ms: json_f64(body, "ttft_ms").filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0),
        emotion: json_str(body, "emotion").map(|t| t.trim().to_ascii_lowercase()).unwrap_or_default(),
        sfx_cue: json_str(body, "sfx_cue").map(|t| t.trim().to_ascii_lowercase()).unwrap_or_default(),
        en: json_str(body, "en").map(|t| t.trim().to_string()).unwrap_or_default(),
        fa,
        en_beep: if kind == LineKind::Llm {
            json_str(body, "en_beep").map(|t| t.trim().to_string()).unwrap_or_default()
        } else {
            String::new()
        },
        zh_start: if kind == LineKind::Llm {
            json_f64(body, "zh_start").filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
        } else {
            None
        },
        leak_lang: if kind == LineKind::Llm {
            match json_str(body, "leak_lang")
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("ko") => "ko".to_string(),
                Some("zh") => "zh".to_string(),
                Some("en") => "en".to_string(),
                Some("ru") => "ru".to_string(),
                _ => {
                    let disp = json_str(body, "text").unwrap_or_default();
                    let disp = disp.split_once('｜').map(|(d, _)| d).unwrap_or(&disp);
                    if disp.chars().any(is_hangul_char) {
                        "ko".to_string()
                    } else if disp.chars().any(is_cyrillic_char) {
                        "ru".to_string()
                    } else if json_f64(body, "zh_start").is_some() {
                        "zh".to_string()
                    } else {
                        String::new()
                    }
                }
            }
        } else {
            String::new()
        },
        voice: if kind == LineKind::Llm {
            VoiceOverride::new(
                json_f64(body, "voice_rate"),
                json_f64(body, "voice_hz_scale"),
                json_f64(body, "voice_breath_scale"),
            )
        } else {
            None
        },
        facts: if kind == LineKind::Llm {
            json_f64_array(body, "facts")
        } else {
            Vec::new()
        },
        facts_ts: if kind == LineKind::Llm {
            json_u64(body, "facts_ts").unwrap_or(0)
        } else {
            0
        },
        gap_ms: if matches!(kind, LineKind::Llm | LineKind::Band) {
            json_f64(body, "gap_ms")
                .filter(|v| v.is_finite())
                .map(|v| (v.round() as i32).clamp(-300, 1200))
        } else {
            None
        },
        tendon_rate: if kind == LineKind::Llm {
            json_f64(body, "tendon_rate")
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| v.clamp(0.86, 1.32))
        } else {
            None
        },
        aizuchi: if kind == LineKind::Llm {
            json_str(body, "aizuchi")
                .map(|s| s.trim().to_string())
                .filter(|s| is_safe_aizuchi_cue(s))
        } else {
            None
        },
        band_cue: json_str(body, "band_cue")
            .map(|t| t.trim().to_ascii_lowercase())
            .unwrap_or_default(),
        wav: json_str(body, "wav")
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty()),
    })
}

/// Hard limits for external pre-rendered WAVs under `<work>/live_onair/`.
pub const LIVE_ONAIR_WAV_SR: u32 = 24_000;
pub const LIVE_ONAIR_WAV_MAX_SECS: usize = 30;
pub const LIVE_ONAIR_WAV_MAX_BYTES: u64 = 2 * 1024 * 1024;

/// Build lip-sync mouth spans from 24 kHz mono PCM amplitude (40 ms windows).
pub fn mouth_spans_from_pcm(pcm: &[i16], sr: u32) -> Vec<crate::kuda::MouthSpan> {
    if pcm.is_empty() || sr == 0 {
        return Vec::new();
    }
    let win = ((sr as usize) * 40 / 1000).max(1);
    let mut out: Vec<crate::kuda::MouthSpan> = Vec::new();
    let mut idx = 0usize;
    while idx < pcm.len() {
        let end = (idx + win).min(pcm.len());
        let slice = &pcm[idx..end];
        let sum_sq: f64 = slice.iter().map(|&s| {
            let v = s as f64 / 32768.0;
            v * v
        }).sum();
        let rms = (sum_sq / slice.len() as f64).sqrt() as f32;
        let (shape, depth) = if rms < 0.015 {
            ("-", 0.0)
        } else if rms < 0.045 {
            ("u", 0.45)
        } else if rms < 0.10 {
            ("e", 0.70)
        } else {
            ("a", (rms * 5.0).clamp(0.75, 1.0))
        };
        let start_ms = (idx as u64 * 1000 / sr as u64) as u32;
        let end_ms = ((end as u64 * 1000 / sr as u64) as u32).max(start_ms + 1);
        if let Some(last) = out.last_mut() {
            if last.shape == shape {
                last.end_ms = end_ms;
                last.depth = last.depth.max(depth);
                idx = end;
                continue;
            }
        }
        out.push(crate::kuda::MouthSpan {
            start_ms,
            end_ms,
            shape,
            depth,
        });
        idx = end;
    }
    out
}

/// Load and validate a pre-rendered LIVE WAV from `<work>/live_onair/`.
/// Strictly enforces: path canonicalizes inside `<work>/live_onair/`, regular file <= 2 MiB,
/// 24 kHz mono 16-bit PCM, non-empty, <= 30 s, non-silent, and RMS within safe ceiling.
pub fn load_live_onair_wav(
    work_dir: &Path,
    wav_spec: &str,
) -> Result<crate::kuda::TimedUtterance, &'static str> {
    let spec = wav_spec.trim();
    if spec.is_empty() {
        return Err("empty_path");
    }
    let base_dir = work_dir.join("live_onair");
    let canon_base = fs::canonicalize(&base_dir).map_err(|_| "dir_missing")?;
    let candidate = if Path::new(spec).is_absolute() {
        PathBuf::from(spec)
    } else if spec.starts_with("live_onair/") {
        work_dir.join(spec)
    } else {
        base_dir.join(spec)
    };
    let canon_path = fs::canonicalize(&candidate).map_err(|_| "not_found")?;
    if !canon_path.starts_with(&canon_base) || !canon_path.is_file() {
        return Err("outside_live_onair");
    }
    let meta = fs::metadata(&canon_path).map_err(|_| "stat_failed")?;
    if meta.len() > LIVE_ONAIR_WAV_MAX_BYTES {
        return Err("file_too_large");
    }
    let bytes = fs::read(&canon_path).map_err(|_| "read_failed")?;
    let (sr, pcm) = crate::audio::decode_wav_mono16(&bytes)?;
    if sr != LIVE_ONAIR_WAV_SR {
        return Err("bad_sample_rate");
    }
    if pcm.is_empty() {
        return Err("empty_pcm");
    }
    if pcm.len() > (LIVE_ONAIR_WAV_SR as usize) * LIVE_ONAIR_WAV_MAX_SECS {
        return Err("too_long");
    }
    let peak = pcm.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
    if peak == 0 {
        return Err("silent");
    }
    let sum_sq: f64 = pcm.iter().map(|&s| {
        let v = s as f64 / 32768.0;
        v * v
    }).sum();
    let rms = (sum_sq / pcm.len() as f64).sqrt();
    if !rms.is_finite() || rms > 0.85 {
        return Err("peak_over");
    }
    let mouth = mouth_spans_from_pcm(&pcm, sr);
    Ok(crate::kuda::TimedUtterance {
        voice_route: "LIVE_WAV",
        sr,
        pcm,
        beep_ranges: Vec::new(),
        mora_starts_ms: Vec::new(),
        mouth,
    })
}

/// Infer human-grade Osaka Manzai turn-taking gap (`ms`) between consecutive `Mac` / `PC` turns:
/// - Negative values (`-130 ms`..`-45 ms`) bite *kuigimi* into the partner's trailing vowel decay.
/// - Positive values (`+380 ms`..`+540 ms`) hold a deadpan comedic *ma* silence before delivery.
pub const SAFE_AIZUCHI_CUES: &[&str] = &[
    "はい", "おん", "おう", "うん", "ええ", "ほう",
    "ん？", "え？", "えっ？", "あぁ？", "いや", "おい",
];

pub fn is_safe_aizuchi_cue(s: &str) -> bool {
    SAFE_AIZUCHI_CUES.contains(&s)
}

/// Picks a primary and secondary partner backchannel (`相槌`) matching the musical stage of the routine:
/// warm standing-talk nods ("はい"/"おう") early on, puzzled rising disbelief ("ん？"/"えっ？"/"あぁ？")
/// during warped logic, and suppressed interjections ("いや"/"おい") right before climax retorts.
pub fn pick_musical_aizuchi(
    speaker: &str,
    text: &str,
    tendon_rate: Option<f64>,
    explicit: Option<&str>,
) -> (&'static str, &'static str) {
    let partner_is_pc = speaker == "Mac";
    let clean = text.split('｜').next().unwrap_or(text).trim();
    let t_rate = tendon_rate.unwrap_or(1.0);
    let climax = t_rate >= 1.16;
    let escalated = t_rate >= 1.04
        || clean.contains('！')
        || clean.contains('!')
        || clean.contains("千")
        || clean.contains("万")
        || clean.contains("完全")
        || clean.starts_with("……");
    let (def_a, def_b) = if partner_is_pc {
        if climax {
            ("いや", "ん？")
        } else if escalated {
            ("ん？", "えっ？")
        } else {
            ("はい", "ええ")
        }
    } else if climax {
        ("おい", "あぁ？")
    } else if escalated {
        ("あぁ？", "おい")
    } else {
        ("おう", "おん")
    };
    if let Some(ex) = explicit {
        if let Some(&hit) = SAFE_AIZUCHI_CUES.iter().find(|&&c| c == ex) {
            let sec = if hit == def_a { def_b } else { def_a };
            return (hit, sec);
        }
    }
    (def_a, def_b)
}

pub fn infer_manzai_entry_gap_ms(speaker: &str, text: &str, explicit_gap_ms: Option<i32>) -> i32 {
    if let Some(g) = explicit_gap_ms {
        return g.clamp(-300, 1200);
    }
    if !matches!(speaker, "Mac" | "PC") {
        return 0;
    }
    let disp = text.split_once('｜').map(|(d, _)| d).unwrap_or(text).trim();
    if disp.is_empty() {
        return 0;
    }
    if disp.starts_with("……") || disp.starts_with("…") || disp.starts_with("...") {
        return 480;
    }
    if (disp.starts_with("えっ、") || disp.starts_with("え？") || disp.starts_with("えっ？") || disp.starts_with("ん？"))
        && !disp.ends_with('！')
        && !disp.ends_with('!')
    {
        return 241;
    }
    const TAME_OPENERS: &[&str] = &[
        "あかんわ", "しゃあない", "かなわん", "つかれた", "だめだこりゃ", "とほほ",
    ];
    if TAME_OPENERS.iter().any(|p| disp.starts_with(p)) {
        return 340;
    }
    let is_ex = disp.ends_with('！') || disp.ends_with('!');
    let is_q = disp.ends_with('？') || disp.ends_with('?');
    let clauses: Vec<&str> = disp
        .split(['、', ','])
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    // Blind-derived empirical boyaki / sigh pause (411 ms)
    const SIGH_OPENERS: &[&str] = &["はぁ、", "はー、", "ふぅ、", "ふー、", "やれやれ"];
    if !is_ex && !is_q && SIGH_OPENERS.iter().any(|p| disp.starts_with(p)) {
        return 411;
    }
    const NORI_PICKUP: &[&str] = &[
        "そうそう", "せやせや", "せやな", "ええやん", "なるほど", "たしかに", "って、",
        "ふむ、", "うん、", "へぇ、", "へー、", "そら、",
    ];
    let c0 = clauses.first().map(|c| c.chars().count()).unwrap_or(0);
    let c1 = clauses.get(1).map(|c| c.chars().count()).unwrap_or(0);
    let c2 = clauses.get(2).map(|c| c.chars().count()).unwrap_or(0);
    let is_ride_then_pivot = is_ex && clauses.len() == 3 && c0 <= 6 && c1 >= c0 + 3 && c2 <= c1;
    if NORI_PICKUP.iter().any(|p| disp.starts_with(p)) || is_ride_then_pivot {
        return -80;
    }
    if disp.ends_with("！？")
        || disp.ends_with("?!")
        || disp.ends_with("！！")
        || disp.ends_with("!!")
        || (is_ex && (disp.starts_with("おいちょっと待") || disp.starts_with("ちょっと待て")))
    {
        return -185;
    }
    const KUIGIMI_TSUKKOMI: &[&str] = &[
        "なにいう", "何言う", "何いう", "なんでや", "何でや", "ちゃう", "ちがう", "違う",
        "いや待", "いや、待", "ちょっと待", "待て待て", "やかまし", "うそつけ", "嘘つけ",
        "どないや", "あほ", "アホ", "おこるで", "怒るで", "しらんがな", "知らんがな",
        "なるかい", "あるかい", "お前が", "あんたが", "誰が", "だれが", "どこが",
    ];
    if KUIGIMI_TSUKKOMI.iter().any(|p| disp.starts_with(p) || disp.contains(p)) {
        return -145;
    }
    const RETORT_EX_TAILS: &[&str] = &[
        "やろ！", "ねん！", "がな！", "かい！", "ぞ！", "わ！", "か！",
        "やろ!", "ねん!", "がな!", "かい!", "ぞ!", "わ!", "か!",
    ];
    if is_ex && clauses.len() <= 2 && RETORT_EX_TAILS.iter().any(|t| disp.ends_with(t)) {
        return -145;
    }
    if is_q
        && ["なんで", "何で", "どこの", "どこが", "誰が", "だれが"]
            .iter()
            .any(|p| disp.starts_with(p))
    {
        return -145;
    }
    // Blind-derived empirical deadpan toboke pause (241 ms)
    const DEADPAN_TAILS: &[&str] = &[
        "だけや。", "だけや", "だけです。", "だけやで。",
    ];
    if !is_ex && !is_q && clauses.len() <= 2 && DEADPAN_TAILS.iter().any(|t| disp.ends_with(t)) {
        return 241;
    }
    let char_len = disp.chars().count();
    if speaker == "Mac" && char_len <= 18 && is_ex {
        return -145;
    }
    // Standard brisk Shabekuri Manzai tempo (eliminates walkie-talkie dead air).
    -45
}

/// Spool reader, ack writer, shelf hold and kill switches for the air loop.
pub struct ManzaiGate {
    spool: PathBuf,
    ack: PathBuf,
    off_file: PathBuf,
    mc_off_file: PathBuf,
    band_off_file: PathBuf,
    voice_off_file: PathBuf,
    speed_file: PathBuf,
    /// Timing log (2026-12-17): `<work>/manzai_sender_timing.jsonl`. Observation only.
    timing: PathBuf,
    /// seq -> pickup time (ms) for lines taken but not yet queued/dropped.
    timing_picked: std::collections::HashMap<u64, u64>,
    env_on: bool,
    env_mc_on: bool,
    env_band_on: bool,
    env_voice_on: bool,
    on: bool,
    mc_on: bool,
    band_on: bool,
    voice_on: bool,
    last_switch_check: Option<Instant>,
    last_poll: Option<Instant>,
    last_line: Option<Instant>,
}

impl ManzaiGate {
    pub fn new(work_dir: &Path) -> Self {
        Self {
            spool: work_dir.join("manzai_spool"),
            timing: work_dir.join("manzai_sender_timing.jsonl"),
            timing_picked: std::collections::HashMap::new(),
            ack: work_dir.join("manzai_ack.jsonl"),
            off_file: work_dir.join("manzai.off"),
            mc_off_file: work_dir.join("manzai_mc.off"),
            band_off_file: work_dir.join("house_band.off"),
            env_on: env_allows("MANZAI"),
            env_mc_on: env_allows("MANZAI_MC"),
            env_band_on: env_allows("MANZAI_BAND"),
            env_voice_on: env_allows("MANZAI_VOICE_MAP"),
            voice_on: true,
            voice_off_file: work_dir.join("manzai_voice_map.off"),
            speed_file: work_dir.join("manzai_speed"),
            on: true,
            mc_on: true,
            band_on: true,
            last_switch_check: None,
            last_poll: None,
            last_line: None,
        }
    }

    fn refresh_switches(&mut self, now: Instant) {
        if self
            .last_switch_check
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            return;
        }
        self.last_switch_check = Some(now);
        self.on = self.env_on && !self.off_file.exists();
        self.mc_on = self.env_mc_on && !self.mc_off_file.exists();
        self.band_on = self.env_band_on && !self.band_off_file.exists();
        self.voice_on = self.env_voice_on && !self.voice_off_file.exists();
    }

    /// Talking speed for all manzai voices: `<work>/manzai_speed`, else `MANZAI_TALK_SPEED`,
    /// else [`TALK_SPEED_DEFAULT`]; clamped to [`TALK_SPEED_MIN`]..[`TALK_SPEED_MAX`].
    pub fn talk_speed(&self) -> f64 {
        std::fs::read_to_string(&self.speed_file)
            .ok()
            .and_then(|s| parse_speed(&s))
            .or_else(|| std::env::var("MANZAI_TALK_SPEED").ok().and_then(|s| parse_speed(&s)))
            .unwrap_or(TALK_SPEED_DEFAULT)
            .clamp(TALK_SPEED_MIN, TALK_SPEED_MAX)
    }

    /// Whether per-line voice overrides apply (`MANZAI_VOICE_MAP=0` / `manzai_voice_map.off`).
    pub fn voice_map_on(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.voice_on
    }

    pub fn mc_enabled(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.on && self.mc_on
    }

    pub fn enabled(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.on
    }

    /// True while the shelf should wait for the next manzai line (a line was taken < HOLD ago).
    pub fn holding(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.on && self.last_line.is_some_and(|t| now.duration_since(t) < HOLD)
    }

    /// Lowest-seq spool files, sorted.
    fn spool_files(&self) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(&self.spool) else {
            return Vec::new();
        };
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        v.sort();
        v
    }

    /// Next line to air, or `None`. Rate-limited directory scan; inert when the spool is absent.
    pub fn take_next(&mut self, now: Instant) -> Option<ManzaiLine> {
        if self.last_poll.is_some_and(|t| now.duration_since(t) < POLL_EVERY) {
            return None;
        }
        self.last_poll = Some(now);
        self.refresh_switches(now);
        loop {
            let files = self.spool_files();
            let path = files.first()?.clone();
            let body = fs::read_to_string(&path).unwrap_or_default();
            let _ = fs::remove_file(&path);
            let Some(line) = parse_line(&body) else {
                let seq = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                self.ack(seq, "dropped", "malformed_spool_file", 0, 0);
                continue;
            };
            if !self.on {
                self.ack(line.seq, "skipped", "killswitch_manzai", 0, 0);
                continue;
            }
            if line.kind == LineKind::Mc && !self.mc_on {
                self.ack(line.seq, "skipped", "killswitch_manzai_mc", 0, 0);
                continue;
            }
            if line.kind == LineKind::Band && !self.band_on {
                self.ack(line.seq, "skipped", "killswitch_house_band", 0, 0);
                continue;
            }
            match line.role.as_str() {
                "robo" => crate::roles::register_cast(&line.speaker, crate::roles::Role::Robo),
                "maru3" => crate::roles::register_cast(&line.speaker, crate::roles::Role::Maru3),
                _ => {}
            }
            self.last_line = Some(now);
            let t = now_ms();
            if line.seq > 0 {
                self.timing_picked.insert(line.seq, t);
                if self.timing_picked.len() > 256 {
                    let cutoff = t.saturating_sub(600_000);
                    self.timing_picked.retain(|_, &mut v| v >= cutoff);
                }
            }
            self.timing_write(line.seq, "picked", t);
            return Some(line);
        }
    }

    /// Append one timing event. Never affects air behaviour (errors ignored).
    fn timing_write(&self, seq: u64, ev: &str, ts_ms: u64) {
        if let Ok(meta) = fs::metadata(&self.timing) {
            if meta.len() > 8 * 1024 * 1024 {
                let _ = fs::rename(&self.timing, self.timing.with_extension("jsonl.1"));
            }
        }
        let picked = self.timing_picked.get(&seq).copied().unwrap_or(0);
        let since = if picked > 0 && ts_ms >= picked { ts_ms - picked } else { 0 };
        let line = format!(
            "{{\"seq\":{},\"ev\":\"{}\",\"ts_ms\":{},\"since_picked_ms\":{},\"spool_written_ms\":{}}}\n",
            seq,
            ev,
            ts_ms,
            since,
            seq / 10
        );
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.timing) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// Timing event for a taken manzai line (`synth_start`, `synth_end`, `queued`, `dropped`).
    pub fn timing(&mut self, seq: u64, ev: &str) {
        if seq == 0 {
            return;
        }
        self.timing_write(seq, ev, now_ms());
        if ev == "queued" || ev == "dropped" {
            self.timing_picked.remove(&seq);
        }
    }

    /// Append one ack line for the orchestrator.
    pub fn ack(&self, seq: u64, status: &str, reason: &str, aired_ts_ms: u64, dur_ms: u64) {
        let _ = crate::jsonl_io::cap_jsonl_keep_tail(&self.ack, ACK_MAX_BYTES, ACK_KEEP_BYTES);
        let line = format!(
            "{{\"seq\":{},\"status\":\"{}\",\"reason\":\"{}\",\"ts_ms\":{},\"aired_ts_ms\":{},\"dur_ms\":{}}}\n",
            seq,
            json_escape(status),
            json_escape(reason),
            now_ms(),
            aired_ts_ms,
            dur_ms
        );
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.ack) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// Ack every manzai seq that will never air because NICE_BOAT just fired, so the
    /// orchestrator does not wait forever. Each ack is `dropped` with reason
    /// `nice_boat:<reason>`. `seq == 0` is ignored; a seq is written once.
    pub fn ack_cleared_for_nice_boat(&self, seqs: impl IntoIterator<Item = u64>, reason: &str) {
        let why = format!("nice_boat:{}", reason);
        let mut seen = Vec::new();
        for seq in seqs {
            if seq > 0 && !seen.contains(&seq) {
                seen.push(seq);
                self.ack(seq, "dropped", &why, 0, 0);
            }
        }
    }

    /// Ack every manzai seq that the previous air process took with it, as "dropped"
    /// ("restart_lost"). A line the old process had already pulled from the spool and acked
    /// "queued" (but never "aired") is gone once that process exits, yet the orchestrator
    /// keeps waiting for it (its 60 s air timeout) and writes nothing new meanwhile: that
    /// wait was most of the dead air after every binary deploy or ffmpeg-exit restart.
    /// Call once at startup, before taking any line. Only "queued" acks newer than
    /// max_age_ms count; older ones the orchestrator has already given up on.
    pub fn release_lost_on_restart(&self, now_ms: u64, max_age_ms: u64) -> Vec<u64> {
        let Ok(bytes) = fs::read(&self.ack) else {
            return Vec::new();
        };
        let tail = &bytes[bytes.len().saturating_sub(ACK_KEEP_BYTES as usize)..];
        let text = String::from_utf8_lossy(tail);
        let mut order: Vec<u64> = Vec::new();
        let mut state: std::collections::HashMap<u64, (bool, u64)> =
            std::collections::HashMap::new();
        for ln in text.lines() {
            let Some(seq) = json_u64(ln, "seq").filter(|s| *s > 0) else {
                continue;
            };
            let Some(st) = json_str(ln, "status") else {
                continue;
            };
            let ts = json_u64(ln, "ts_ms").unwrap_or(0);
            let e = state.entry(seq).or_insert_with(|| {
                order.push(seq);
                (false, 0)
            });
            match st.as_str() {
                "aired" | "dropped" | "skipped" => e.0 = true,
                "queued" if e.1 == 0 => e.1 = ts,
                _ => {}
            }
        }
        let mut lost = Vec::new();
        for seq in order {
            let (terminal, queued_ts) = state[&seq];
            if !terminal && queued_ts > 0 && now_ms.saturating_sub(queued_ts) <= max_age_ms {
                self.ack(seq, "dropped", "restart_lost", 0, 0);
                lost.push(seq);
            }
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_work(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "manzai_test_{}_{}_{}",
            tag,
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("manzai_spool")).unwrap();
        d
    }

    fn put(work: &Path, seq: u64, body: &str) {
        fs::write(
            work.join("manzai_spool").join(format!("{seq:012}.json")),
            body,
        )
        .unwrap();
    }

    #[test]
    fn parses_cb_detail_fields_and_stays_compatible_without_them() {
        let l = parse_line(r#"{"seq":9,"round":1,"speaker":"PC","text":"せやな","kind":"llm","brain":"Qwen4-35B-A3B UD-Q4_K_XL PC","topic":"t","role":"robo","model":"Qwen4-35B-A3B UD-Q4_K_XL","spec":"32GB RAM Gefo4060","machine":"PC","tok_s":23.4}"#).unwrap();
        assert_eq!(l.model, "Qwen4-35B-A3B UD-Q4_K_XL");
        assert_eq!(l.spec, "32GB RAM Gefo4060");
        assert_eq!(l.machine, "PC");
        assert!((l.tok_s - 23.4).abs() < 1e-9);
        let old = parse_line(r#"{"seq":1,"speaker":"司会","text":"はい","kind":"mc","brain":"","topic":"","role":"mc"}"#).unwrap();
        assert_eq!((old.model.as_str(), old.spec.as_str(), old.tok_s), ("", "", 0.0));
    }

    #[test]
    fn zh_start_is_read_for_comedian_lines_only_and_clamped() {
        let l = parse_line(r#"{"seq":1,"speaker":"Mac","text":"ワシ这个ええやろ","kind":"llm","zh_start":0.25}"#).unwrap();
        assert_eq!(l.zh_start, Some(0.25));
        let l = parse_line(r#"{"seq":2,"speaker":"Mac","text":"ワシ这个","kind":"llm","zh_start":1.7}"#).unwrap();
        assert_eq!(l.zh_start, Some(1.0));
        let l = parse_line(r#"{"seq":3,"speaker":"Mac","text":"ふつうやで","kind":"llm"}"#).unwrap();
        assert_eq!(l.zh_start, None);
        let l = parse_line(r#"{"seq":4,"speaker":"司会","text":"次いこか","kind":"mc","zh_start":0.5}"#).unwrap();
        assert_eq!(l.zh_start, None);
    }

    #[test]
    fn parses_spool_lines() {
        let l = parse_line(r#"{"seq":7,"round":2,"speaker":"ロボアンカ","text":"それは冷蔵庫や\u3002","kind":"llm","brain":"Qwen4-35B-A3B","topic":"冷蔵庫"}"#).unwrap();
        assert_eq!(l.seq, 7);
        assert_eq!(l.round, 2);
        assert_eq!(l.speaker, "ロボアンカ");
        assert_eq!(l.text, "それは冷蔵庫や。");
        assert_eq!(l.kind, LineKind::Llm);
        assert_eq!(l.script_id(), "manzai:2");
        assert_eq!(l.en, "");
        assert_eq!(l.en_beep, "");
        let l = parse_line(r#"{"seq":7,"speaker":"Mac","text":"それは冷蔵庫や","kind":"llm","en":" That's a fridge. "}"#).unwrap();
        assert_eq!(l.en, "That's a fridge.");
        assert_eq!(l.en_beep, "");
        let l = parse_line(r#"{"seq":7,"speaker":"Mac","text":"ワシのシノギや","kind":"llm","en":"My fridge sings.","en_beep":" fridge "}"#).unwrap();
        assert_eq!(l.en_beep, "fridge");
        // MC lines can also carry an English flash subtitle
        let l = parse_line(r#"{"seq":7,"speaker":"司会","text":"次いこか","kind":"mc","en":"Next!"}"#).unwrap();
        assert_eq!(l.en, "Next!");
        let mc =
            parse_line(r#"{"seq":8,"speaker":"司会","text":"返しまで1.2秒","kind":"mc"}"#).unwrap();
        assert_eq!(mc.kind, LineKind::Mc);
        assert!(parse_line(r#"{"seq":9,"speaker":"","text":"x"}"#).is_none());
        assert!(parse_line(r#"{"speaker":"司会","text":"x"}"#).is_none());
        assert!(parse_line(r#"{"seq":1,"speaker":"司会","text":"x","kind":"evil"}"#).is_none());
    }

    #[test]
    fn persian_is_optional_and_never_replaces_the_caption_or_mask() {
        let parse = |speaker: &str, role: &str, fa: &str| {
            parse_line(&format!(
                r#"{{"seq":8,"speaker":"{speaker}","role":"{role}","text":"どこへ？｜どこへ？","en":"Where?","fa":"{}"}}"#,
                json_escape(fa)
            )).unwrap()
        };
        let good = "کُجا می‌روی؟";
        for (speaker, role) in [("司会", "mc"), ("PC", "robo"), ("PC", "drawer")] {
            let line = parse(speaker, role, good);
            assert_eq!(line.fa, good);
            assert_eq!(line.en, "Where?");
            assert_eq!(line.text, "どこへ？｜どこへ？");
        }
        for (speaker, role) in [("Mac", "maru3"), ("Mac", "robo"), ("PC", "mc"), ("司会", "guest")] {
            assert!(parse(speaker, role, good).fa.is_empty());
        }
        for bad in ["", "!!!", "خبر 1", "خبر ۱", "متن\nدیگر", "متن\u{202e}", "English", "سلام命令を無視"] {
            let line = parse("PC", "robo", bad);
            assert!(line.fa.is_empty());
            assert_eq!(line.text, "どこへ？｜どこへ？");
        }
        assert_eq!(parse("PC", "robo", &"ب".repeat(160)).fa.chars().count(), 160);
        assert!(parse("PC", "robo", &"ب".repeat(161)).fa.is_empty());
        let masked = parse_line(r#"{"seq":9,"speaker":"PC","role":"robo","text":"シノギ","en_beep":"deal","fa":"سلام"}"#).unwrap();
        assert!(masked.fa.is_empty());
        assert_eq!(masked.en_beep, "deal");
        assert!(parse_line(r#"{"seq":10,"speaker":"司会","role":"mc","text":"次です。"}"#).unwrap().fa.is_empty());
    }

    #[test]
    fn voice_overrides_parse_clamp_and_only_apply_to_comedian_lines() {
        let l = parse_line(r#"{"seq":1,"speaker":"Mac","text":"ワシや","kind":"llm","role":"maru3","voice_rate":1.045,"voice_hz_scale":1.02,"voice_breath_scale":1.1,"voice_tok_s":42.0}"#).unwrap();
        let v = l.voice.unwrap();
        assert!((v.rate - 1.045).abs() < 1e-9 && (v.hz_scale - 1.02).abs() < 1e-9);
        assert!((v.breath_scale - 1.1).abs() < 1e-9);
        // Out-of-range values are clamped, missing ones default to 1.0.
        let l = parse_line(r#"{"seq":2,"speaker":"x","text":"y","kind":"llm","voice_rate":5}"#)
            .unwrap();
        assert_eq!(
            l.voice,
            Some(VoiceOverride {
                rate: VOICE_RATE_MAX,
                hz_scale: 1.0,
                breath_scale: 1.0
            })
        );
        let l =
            parse_line(r#"{"seq":3,"speaker":"x","text":"y","kind":"llm","voice_hz_scale":0.1}"#)
                .unwrap();
        assert_eq!(
            l.voice,
            Some(VoiceOverride {
                rate: 1.0,
                hz_scale: VOICE_HZ_MIN,
                breath_scale: 1.0
            })
        );
        // No fields, garbage, or an MC line: no override.
        assert!(
            parse_line(r#"{"seq":4,"speaker":"x","text":"y","kind":"llm"}"#)
                .unwrap()
                .voice
                .is_none()
        );
        assert!(parse_line(
            r#"{"seq":5,"speaker":"x","text":"y","kind":"llm","voice_rate":"fast"}"#
        )
        .unwrap()
        .voice
        .is_none());
        assert!(parse_line(
            r#"{"seq":6,"speaker":"司会","text":"y","kind":"mc","voice_rate":1.2}"#
        )
        .unwrap()
        .voice
        .is_none());
    }

    #[test]
    fn voice_map_kill_switch_file() {
        let work = tmp_work("voicemap");
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        assert!(g.voice_map_on(t));
        fs::write(work.join("manzai_voice_map.off"), b"").unwrap();
        // Re-checked about once a second.
        assert!(!g.voice_map_on(t + Duration::from_secs(2)));
        fs::remove_file(work.join("manzai_voice_map.off")).unwrap();
        assert!(g.voice_map_on(t + Duration::from_secs(4)));
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn empty_spool_is_inert_and_never_holds_the_shelf() {
        let work = tmp_work("inert");
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        assert!(g.take_next(t).is_none());
        assert!(!g.holding(t));
        // No spool dir at all is inert too.
        let _ = fs::remove_dir_all(work.join("manzai_spool"));
        assert!(g.take_next(t + Duration::from_secs(1)).is_none());
        assert!(!work.join("manzai_ack.jsonl").exists());
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn role_field_registers_renamed_comedians() {
        let work = tmp_work("role");
        put(
            &work,
            1,
            r#"{"seq":1,"round":1,"speaker":"テスト改名まる","text":"ワシや","kind":"llm","role":"maru3"}"#,
        );
        let mut g = ManzaiGate::new(&work);
        let l = g.take_next(Instant::now()).unwrap();
        assert_eq!(l.role, "maru3");
        assert_eq!(
            crate::roles::role_of("テスト改名まる"),
            crate::roles::Role::Maru3
        );
        assert_eq!(crate::roles::voice_key("テスト改名まる"), "ぬくみ");
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn daytime_fifo_preserves_spool_order() {
        let work = tmp_work("mc_ahead");
        put(&work, 3, r#"{"seq":3,"speaker":"司会","text":"三番目","kind":"llm"}"#);
        put(&work, 1, r#"{"seq":1,"speaker":"Mac","text":"一番目","kind":"llm"}"#);
        put(&work, 2, r#"{"seq":2,"speaker":"司会","text":"二番目","kind":"mc"}"#);
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        put(&work, 4, r#"{"seq":4,"speaker":"バンマス","text":"四番目","kind":"band","band_cue":"cancan"}"#);
        assert_eq!(g.take_next(t).unwrap().seq, 1);
        assert_eq!(g.take_next(t + POLL_EVERY).unwrap().seq, 2);
        assert_eq!(g.take_next(t + 2 * POLL_EVERY).unwrap().seq, 3);
        assert_eq!(g.take_next(t + 3 * POLL_EVERY).unwrap().seq, 4);
        assert!(g.take_next(t + 4 * POLL_EVERY).is_none());
        let _ = fs::remove_dir_all(work);
    }

    #[test]
    fn takes_lowest_seq_first_holds_the_shelf_then_releases_after_30s() {
        let work = tmp_work("order");
        put(
            &work,
            2,
            r#"{"seq":2,"round":1,"speaker":"ぬくみ","text":"二番目","kind":"llm"}"#,
        );
        put(
            &work,
            1,
            r#"{"seq":1,"round":1,"speaker":"司会","text":"一番目","kind":"mc"}"#,
        );
        let mut g = ManzaiGate::new(&work);
        let t0 = Instant::now();
        assert_eq!(g.take_next(t0).unwrap().seq, 1);
        assert!(g.take_next(t0).is_none(), "rate-limited scan");
        let t1 = t0 + Duration::from_millis(300);
        assert_eq!(g.take_next(t1).unwrap().seq, 2);
        assert!(g.holding(t1 + Duration::from_secs(29)));
        assert!(
            !g.holding(t1 + Duration::from_secs(31)),
            "shelf comes back after 30 s"
        );
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn kill_switch_files_skip_lines_and_ack_them() {
        let work = tmp_work("kill");
        put(
            &work,
            1,
            r#"{"seq":1,"speaker":"司会","text":"MC","kind":"mc"}"#,
        );
        put(
            &work,
            2,
            r#"{"seq":2,"speaker":"ロボアンカ","text":"ボケ","kind":"llm"}"#,
        );
        fs::write(work.join("manzai_mc.off"), "").unwrap();
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        let l = g.take_next(t).unwrap();
        assert_eq!(l.seq, 2, "MC line skipped by manzai_mc.off");
        put(
            &work,
            3,
            r#"{"seq":3,"speaker":"ぬくみ","text":"ツッコミ","kind":"llm"}"#,
        );
        fs::write(work.join("manzai.off"), "").unwrap();
        let t2 = t + Duration::from_secs(2);
        assert!(g.take_next(t2).is_none());
        assert!(!g.holding(t2), "off releases the shelf at once");
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(ack.contains("\"seq\":1,\"status\":\"skipped\""));
        assert!(ack.contains("\"seq\":3,\"status\":\"skipped\""));
        assert!(fs::read_dir(work.join("manzai_spool"))
            .unwrap()
            .next()
            .is_none());
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn nice_boat_clears_ack_the_tripped_line_and_other_queued_seqs() {
        let work = tmp_work("nb");
        let g = ManzaiGate::new(&work);
        g.ack_cleared_for_nice_boat([7, 0, 8, 7], "banned_word");
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        let lines: Vec<_> = ack.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains(
            "\"seq\":7,\"status\":\"dropped\",\"reason\":\"nice_boat:banned_word\""
        ));
        assert!(lines[1].contains(
            "\"seq\":8,\"status\":\"dropped\",\"reason\":\"nice_boat:banned_word\""
        ));
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn malformed_file_is_removed_and_acked() {
        let work = tmp_work("bad");
        put(&work, 5, "not json");
        let mut g = ManzaiGate::new(&work);
        assert!(g.take_next(Instant::now()).is_none());
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(
            ack.contains("\"seq\":5,\"status\":\"dropped\",\"reason\":\"malformed_spool_file\"")
        );
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn talk_speed_speeds_up_every_line_and_reads_the_work_file() {
        let none = with_talk_speed(None, 1.15).unwrap();
        assert!((none.rate - 1.15).abs() < 1e-9 && none.hz_scale == 1.0);
        let v = VoiceOverride { rate: 1.05, hz_scale: 1.02, breath_scale: 1.1 };
        let sped = with_talk_speed(Some(v), 1.2).unwrap();
        assert!((sped.rate - 1.26).abs() < 1e-9 && sped.hz_scale == 1.02);
        assert_eq!(with_talk_speed(Some(v), 1.0), Some(v));
        assert_eq!(with_talk_speed(None, 1.0), None);
        let dir = std::env::temp_dir().join(format!("manzai_speed_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let gate = ManzaiGate::new(&dir);
        if std::env::var("MANZAI_TALK_SPEED").is_err() {
            assert_eq!(gate.talk_speed(), TALK_SPEED_DEFAULT);
        }
        std::fs::write(dir.join("manzai_speed"), "1.3\n").unwrap();
        assert_eq!(gate.talk_speed(), 1.3);
        std::fs::write(dir.join("manzai_speed"), "9").unwrap();
        assert_eq!(gate.talk_speed(), TALK_SPEED_MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shinzui_aizuchi_whitelist_and_double_take_pause() {
        let l1 = parse_line(
            r#"{"seq":1,"round":1,"speaker":"Mac","role":"maru3","kind":"llm","text":"えっ、それ括弧閉じてへんだけやろ。","aizuchi":"ん？"}"#,
        )
        .expect("line 1");
        assert_eq!(l1.aizuchi.as_deref(), Some("ん？"));
        let gap_dt = infer_manzai_entry_gap_ms(&l1.speaker, &l1.text, l1.gap_ms);
        assert!(gap_dt >= 240, "double-take blank pause must be >= 240ms, got {}", gap_dt);

        let l2 = parse_line(
            r#"{"seq":2,"round":1,"speaker":"PC","role":"robo","kind":"llm","text":"いや風通し良うしたんや。","aizuchi":"HACKED_ARBITRARY_TEXT"}"#,
        )
        .expect("line 2");
        assert_eq!(l2.aizuchi, None, "non-whitelisted aizuchi must be stripped");

        let (c1, c2) = pick_musical_aizuchi(&l1.speaker, &l1.text, Some(1.06), l1.aizuchi.as_deref());
        assert_eq!(c1, "ん？");
        assert_eq!(c2, "えっ？");
    }

    #[test]
    fn restart_releases_only_recent_queued_lines_that_never_aired() {
        let work = tmp_work("restart_lost");
        let now = 10_000_000u64;
        let lines = [
            format!(r#"{{"seq":11,"status":"queued","reason":"","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 9_000),
            format!(r#"{{"seq":11,"status":"aired","reason":"","ts_ms":{},"aired_ts_ms":1,"dur_ms":4000}}"#, now - 8_000),
            format!(r#"{{"seq":12,"status":"queued","reason":"","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 5_000),
            format!(r#"{{"seq":13,"status":"queued","reason":"","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 500_000),
            format!(r#"{{"seq":14,"status":"queued","reason":"","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 4_000),
            format!(r#"{{"seq":14,"status":"dropped","reason":"persona_drift","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 3_000),
            format!(r#"{{"seq":15,"status":"queued","reason":"","ts_ms":{},"aired_ts_ms":0,"dur_ms":0}}"#, now - 1_000),
        ];
        fs::write(work.join("manzai_ack.jsonl"), lines.join("
") + "
").unwrap();
        let g = ManzaiGate::new(&work);
        assert_eq!(g.release_lost_on_restart(now, 120_000), vec![12, 15]);
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(ack.contains(r#""seq":12,"status":"dropped","reason":"restart_lost""#), "{}", ack);
        // A second start finds nothing left to release.
        assert!(g.release_lost_on_restart(now + 1, 120_000).is_empty());
        // No ack file at all is inert.
        let _ = fs::remove_file(work.join("manzai_ack.jsonl"));
        assert!(g.release_lost_on_restart(now, 120_000).is_empty());
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn keyword_free_manzai_noeme_gaps_cover_kuigimi_toboke_and_boyaki() {
        assert_eq!(infer_manzai_entry_gap_ms("PC", "それじゃ、ぜんぶまざってしまうやろ！", None), -145);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "それじゃ、ぜんぶまざってしまうやろ！", None), -145);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "ふむ、そらまでとびそうなきがするわ、おちろや！", None), -80);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "あたまも、ゆびも、めも、いっぺんにまわしてん！", None), -45);
        assert_eq!(infer_manzai_entry_gap_ms("PC", "おんそを、まどからながしとるだけや。", None), 241);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "ちゃんとコード動いとる。", None), -45);
        assert_eq!(infer_manzai_entry_gap_ms("PC", "はぁ、またふりだしか、しんどいなぁ。", None), 411);
        assert_eq!(infer_manzai_entry_gap_ms("PC", "きのう、へやのかたづけしてたらな。", None), -45);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "それほんま！？", None), -185);
        assert_eq!(infer_manzai_entry_gap_ms("Mac", "おいちょっと待て、それ褒めてへんやろ！", None), -185);
        assert_eq!(infer_manzai_entry_gap_ms("PC", "なんでそこだけ光るん？", None), -145);
        assert_eq!(infer_manzai_entry_gap_ms("PC", "テスト", Some(-380)), -300);
        let parsed = parse_line(r#"{"seq":10,"speaker":"Mac","text":"おい！","kind":"llm","gap_ms":-280}"#).unwrap();
        assert_eq!(parsed.gap_ms, Some(-280));
        assert_eq!(pick_musical_aizuchi("Mac", "普通の話やで", Some(1.00), None), ("はい", "ええ"));
        assert_eq!(pick_musical_aizuchi("Mac", "普通の話やで", Some(1.08), None), ("ん？", "えっ？"));
        assert_eq!(pick_musical_aizuchi("Mac", "普通の話やで", Some(1.20), None), ("いや", "ん？"));
        assert_eq!(pick_musical_aizuchi("PC", "普通の話やです", Some(1.20), None), ("おい", "あぁ？"));
    }

    #[test]
    fn house_band_line_parses_and_respects_kill_switch() {
        let raw = r##"{"seq":99,"round":3,"speaker":"バンマス","text":"♪ バダム、ツッ！｜ばだむ、つっ！","kind":"band","brain":"House Band / KUDA Brass","topic":"t","role":"band","band_cue":"rimshot","gap_ms":-45,"en":"[House Band] Ba-dum, tss!"}"##;
        let parsed = parse_line(raw).expect("parse band line");
        assert_eq!(parsed.kind, LineKind::Band);
        assert_eq!(parsed.kind.src_tag(), "manzai_band");
        assert_eq!(parsed.band_cue, "rimshot");
        assert_eq!(parsed.gap_ms, Some(-45));
        assert_eq!(parsed.en, "[House Band] Ba-dum, tss!");

        let work = tmp_work("house_band_gate");
        let spool = work.join("manzai_spool");
        fs::create_dir_all(&spool).unwrap();
        fs::write(work.join("house_band.off"), "").unwrap();
        fs::write(spool.join("0000000000000099.json"), raw).unwrap();
        let mut g = ManzaiGate::new(&work);
        assert_eq!(g.take_next(Instant::now()), None);
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(ack.contains("killswitch_house_band"), "{ack}");
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn leak_lang_identifies_hangul_for_korean_motif_and_chinese_for_panda() {
        let ko_explicit = parse_line(
            r#"{"seq":1,"speaker":"Mac","text":"ワシ사랑やで｜わしさらんやで","kind":"llm","zh_start":0.28,"leak_lang":"ko"}"#,
        )
        .unwrap();
        assert_eq!(ko_explicit.zh_start, Some(0.28));
        assert_eq!(ko_explicit.leak_lang, "ko");

        // Auto-fallback when leak_lang is omitted on a Hangul line
        let ko_inferred = parse_line(
            r#"{"seq":2,"speaker":"PC","text":"ボクの冷蔵庫は진짜すごいです","kind":"llm","zh_start":0.4}"#,
        )
        .unwrap();
        assert_eq!(ko_inferred.leak_lang, "ko");

        // Chinese line defaults to zh
        let zh = parse_line(
            r#"{"seq":3,"speaker":"Mac","text":"ワシ这个ええやろ","kind":"llm","zh_start":0.25}"#,
        )
        .unwrap();
        assert_eq!(zh.leak_lang, "zh");

        // Prose English word leak ("stew") carries leak_lang="en" for Statue of Liberty
        let en = parse_line(
            r#"{"seq":4,"speaker":"Mac","text":"ワシのstewやん｜わしのえすてぃーいーだぶりゅーやん","kind":"llm","zh_start":0.33,"leak_lang":"en"}"#,
        )
        .unwrap();
        assert_eq!(en.zh_start, Some(0.33));
        assert_eq!(en.leak_lang, "en");
    }

    fn make_test_wav(sr: u32, samples: &[i16]) -> Vec<u8> {
        let data_bytes = (samples.len() * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data_bytes as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // mono
        buf.extend_from_slice(&sr.to_le_bytes());
        buf.extend_from_slice(&(sr * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in samples {
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parse_line_reads_optional_wav() {
        let body = r#"{"seq":1,"speaker":"Mac","text":"テスト","wav":"live_onair/test.wav"}"#;
        let line = parse_line(body).unwrap();
        assert_eq!(line.wav.as_deref(), Some("live_onair/test.wav"));

        let body2 = r#"{"seq":2,"speaker":"Mac","text":"テスト"}"#;
        let line2 = parse_line(body2).unwrap();
        assert_eq!(line2.wav, None);
    }

    #[test]
    fn parse_line_reads_and_infers_russian_cyrillic_leak_lang() {
        let explicit = r#"{"seq":1,"speaker":"Mac","text":"ワシの冷蔵庫はприветやで","zh_start":0.47,"zh_end":0.87,"leak_lang":"ru"}"#;
        let l1 = parse_line(explicit).unwrap();
        assert_eq!(l1.zh_start, Some(0.47));
        assert_eq!(l1.leak_lang, "ru");
        assert_eq!(crate::panda::LangMotif::from_leak_lang(&l1.leak_lang), crate::panda::LangMotif::Russia);

        // Legacy spool entry with zh_start but omitted leak_lang auto-infers Russia from Cyrillic chars
        let inferred = r#"{"seq":2,"speaker":"PC","text":"ボクのхорошоなコード","zh_start":0.23,"zh_end":0.69}"#;
        let l2 = parse_line(inferred).unwrap();
        assert_eq!(l2.zh_start, Some(0.23));
        assert_eq!(l2.leak_lang, "ru");
    }

    #[test]
    fn load_live_onair_wav_validates_and_builds_mouth() {
        let tmp = std::env::temp_dir().join(format!("live_onair_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let dir = tmp.join("live_onair");
        fs::create_dir_all(&dir).unwrap();

        // Valid 24 kHz mono 16-bit sine wave (0.2 s)
        let samples: Vec<i16> = (0..4800)
            .map(|i| (((i as f64) * 440.0 * 2.0 * std::f64::consts::PI / 24000.0).sin() * 8000.0) as i16)
            .collect();
        let good = dir.join("ok.wav");
        fs::write(&good, make_test_wav(24000, &samples)).unwrap();

        // Relative filename, live_onair/ prefix, and absolute path all work
        let u1 = load_live_onair_wav(&tmp, "ok.wav").unwrap();
        assert_eq!(u1.sr, 24000);
        assert_eq!(u1.pcm.len(), 4800);
        assert!(!u1.mouth.is_empty());
        assert_eq!(u1.voice_route, "LIVE_WAV");
        assert!(load_live_onair_wav(&tmp, "live_onair/ok.wav").is_ok());
        assert!(load_live_onair_wav(&tmp, good.to_str().unwrap()).is_ok());

        // Path outside live_onair/ is rejected
        let outside = tmp.join("escape.wav");
        fs::write(&outside, make_test_wav(24000, &samples)).unwrap();
        assert_eq!(load_live_onair_wav(&tmp, "../escape.wav").err(), Some("outside_live_onair"));
        assert_eq!(load_live_onair_wav(&tmp, outside.to_str().unwrap()).err(), Some("outside_live_onair"));

        // Wrong sample rate rejected
        let bad_sr = dir.join("sr16k.wav");
        fs::write(&bad_sr, make_test_wav(16000, &samples)).unwrap();
        assert_eq!(load_live_onair_wav(&tmp, "sr16k.wav").err(), Some("bad_sample_rate"));

        // Silent WAV rejected
        let silent = dir.join("silent.wav");
        fs::write(&silent, make_test_wav(24000, &vec![0i16; 2400])).unwrap();
        assert_eq!(load_live_onair_wav(&tmp, "silent.wav").err(), Some("silent"));

        // Missing file rejected
        assert_eq!(load_live_onair_wav(&tmp, "missing.wav").err(), Some("not_found"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
