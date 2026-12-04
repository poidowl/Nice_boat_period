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

pub const SAMPLES_PER_FRAME: usize = (SAMPLE_RATE / FPS) as usize; // 800 samples @ 24 kHz / 30 fps
const FFMPEG_SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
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

pub struct Utterance {
    pub air_id: u64,
    pub state: AirState,
    pub speaker: String,
    pub samples: Vec<i16>,
    pub overlay: Option<Arc<SubtitleOverlay>>,
    pub flash: Vec<FlashFrame>,
    pub cue: SceneCue,
    pub brain: String,
    pub post_pad_frames: u32,
    /// Mora mouth shapes on the `samples` timeline (empty = volume-driven mouth).
    pub mouth: Arc<Vec<MouthSpan>>,
    /// On-air script identity (shelf:<id>, llm:<batch>, or empty). A change advances
    /// Rust ぬくみ's outfit when the clip starts playing.
    pub script_id: String,
}

impl Utterance {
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
}

struct ActiveClip {
    utt: Utterance,
    sample_cursor: usize,
    pad_left: u32,
}

struct SharedQueue {
    mode: AirState,
    nice_boat_reason: Option<String>,
    nice_boat_since: Option<Instant>,
    queue: VecDeque<Utterance>,
    current: Option<ActiveClip>,
    aired_events: VecDeque<(u64, u64, f32)>,
    last_motion_pct: f32,
    stop_stream: bool,
}

pub struct AirEngine {
    shared: Arc<Mutex<SharedQueue>>,
    stop_flag: Arc<AtomicBool>,
    abort_io: Arc<AtomicBool>,
    mixer_worker: Option<JoinHandle<()>>,
    video_worker: Option<JoinHandle<()>>,
    audio_worker: Option<JoinHandle<()>>,
    ffmpeg: Child,
    relay: Option<LocalRtmpRelay>,
    fifo_path: PathBuf,
}

impl AirEngine {
    pub fn spawn(target: AirTarget, sw_encode: bool, realtime: bool) -> Result<Self, String> {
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

        let mut relay: Option<LocalRtmpRelay> = None;

        let mut cmd = Command::new(resolve_ffmpeg().unwrap_or_else(|| PathBuf::from("ffmpeg")));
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

        match target {
            AirTarget::LocalMp4(path) => {
                cmd.args(["-movflags", "+faststart"]).arg(path);
            }
            AirTarget::ZeroKeyRtmp(endpoint) => {
                let tcurl = endpoint.public_tcurl();
                let r = LocalRtmpRelay::spawn(endpoint)?;
                cmd.args(["-rtmp_tcurl", &tcurl, "-f", "flv"])
                    .arg(r.local_ffmpeg_url());
                relay = Some(r);
            }
        }

        let mut ffmpeg = match cmd.stdin(Stdio::piped()).stderr(Stdio::inherit()).spawn() {
            Ok(child) => child,
            Err(e) => {
                if let Some(r) = relay {
                    r.shutdown();
                }
                let _ = std::fs::remove_file(&fifo_path);
                return Err(format!("ffmpeg_spawn_failed: {}", e));
            }
        };
        let mut video_in = ffmpeg.stdin.take().ok_or("missing_ffmpeg_stdin")?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let abort_io = Arc::new(AtomicBool::new(false));
        let (video_tx, video_rx) = mpsc::sync_channel::<Vec<u8>>(4);
        let (audio_tx, audio_rx) = mpsc::sync_channel::<Vec<u8>>(64);

        let video_worker = thread::spawn(move || {
            while let Ok(frame) = video_rx.recv() {
                if video_in.write_all(&frame).is_err() {
                    break;
                }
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
            mode: AirState::Live,
            nice_boat_reason: None,
            nice_boat_since: None,
            queue: VecDeque::new(),
            current: None,
            aired_events: VecDeque::new(),
            last_motion_pct: 0.0,
            stop_stream: false,
        }));

        let shared_bg = Arc::clone(&shared);
        let stop_mixer = Arc::clone(&stop_flag);
        let mixer_worker = thread::spawn(move || {
            let mut pcm_chunk = vec![0i16; SAMPLES_PER_FRAME];
            let mut frame_idx = 0u64;
            let mut stage_world = StageWorld::new();
            stage_world.enable_rust_nukumi();
            let start_clock = Instant::now();

            loop {
                let mut lip_now: Option<(Arc<Vec<MouthSpan>>, u32)> = None;
                let mut starting_script = String::new();
                let (state, speaker, mouth, cue, overlay, brain, should_stop) = {
                    let mut st = shared_bg.lock().unwrap();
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
                        if st.current.is_none() {
                            if let Some(next_utt) = st.queue.pop_front() {
                                let ts_ms = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0);
                                let motion_now = st.last_motion_pct;
                                if next_utt.air_id > 0 {
                                    st.aired_events
                                        .push_back((next_utt.air_id, ts_ms, motion_now));
                                }
                                starting_script = next_utt.script_id.clone();
                                let pad = next_utt.post_pad_frames;
                                st.current = Some(ActiveClip {
                                    utt: next_utt,
                                    sample_cursor: 0,
                                    pad_left: pad,
                                });
                            }
                        }
                        if let Some(active) = st.current.as_mut() {
                            pcm_chunk.fill(0);
                            let frame_cursor = active.sample_cursor;
                            if active.sample_cursor < active.utt.samples.len() {
                                let end = (active.sample_cursor + SAMPLES_PER_FRAME)
                                    .min(active.utt.samples.len());
                                let n = end - active.sample_cursor;
                                pcm_chunk[..n].copy_from_slice(
                                    &active.utt.samples[active.sample_cursor..end],
                                );
                                active.sample_cursor = end;
                            } else if active.pad_left > 0 {
                                active.pad_left -= 1;
                            }
                            let m = chunk_mouth_open(&pcm_chunk);
                            if frame_cursor < active.utt.samples.len() {
                                let t_ms = (frame_cursor as u64 * 1000 / SAMPLE_RATE as u64) as u32;
                                lip_now = Some((Arc::clone(&active.utt.mouth), t_ms));
                            }
                            let out_tup = (
                                active.utt.state,
                                active.utt.speaker.clone(),
                                m,
                                active.utt.cue.clone(),
                                active.utt.overlay_at(frame_cursor),
                                active.utt.brain.clone(),
                                false,
                            );
                            if active.sample_cursor >= active.utt.samples.len()
                                && active.pad_left == 0
                            {
                                st.current = None;
                            }
                            out_tup
                        } else {
                            pcm_chunk.fill(0);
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

                if !starting_script.is_empty() {
                    stage_world.note_script(&starting_script);
                }

                let mut frame_buf = vec![0u8; FRAME_BYTES];
                stage_world.set_lip(lip_now);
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
                crate::m1_meter::note_render(render_t0.elapsed());
                if crate::stage::left_status_on() {
                    crate::interview_status::draw(&mut frame_buf);
                }
                crate::m1_meter::draw(&mut frame_buf, frame_idx);
                if frame_idx % 8 == 0 {
                    if let Ok(mut st) = shared_bg.lock() {
                        st.last_motion_pct = stage_world.last_motion_pct;
                    }
                }
                let mut pcm_bytes = Vec::with_capacity(SAMPLES_PER_FRAME * 2);
                for &s in &pcm_chunk {
                    pcm_bytes.extend_from_slice(&s.to_le_bytes());
                }
                // Send audio first (tiny 1.6 KB packet), then video (2.76 MB frame) onto independent queues
                if !send_with_stop(&audio_tx, pcm_bytes, &stop_mixer)
                    || !send_with_stop(&video_tx, frame_buf, &stop_mixer)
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
            shared,
            stop_flag,
            abort_io,
            mixer_worker: Some(mixer_worker),
            video_worker: Some(video_worker),
            audio_worker: Some(audio_worker),
            ffmpeg,
            relay,
            fifo_path,
        })
    }

    pub fn enqueue(&self, utt: Utterance) {
        let mut st = self.shared.lock().unwrap();
        if st.mode != AirState::NiceBoat {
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

    pub fn queued_len(&self) -> usize {
        let st = self.shared.lock().unwrap();
        st.queue.len()
    }

    pub fn queued_or_playing(&self) -> bool {
        let st = self.shared.lock().unwrap();
        st.current.is_some() || !st.queue.is_empty()
    }

    pub fn is_ffmpeg_alive(&mut self) -> bool {
        matches!(self.ffmpeg.try_wait(), Ok(None))
    }

    pub fn current_mode(&self) -> (AirState, Option<String>) {
        let st = self.shared.lock().unwrap();
        (st.mode, st.nice_boat_reason.clone())
    }

    pub fn trigger_nice_boat(&self, reason: &str) {
        let mut st = self.shared.lock().unwrap();
        st.mode = AirState::NiceBoat;
        st.nice_boat_reason = Some(reason.to_string());
        st.nice_boat_since = Some(Instant::now());
        st.current = None;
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

    pub fn shutdown(mut self) {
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
        loop {
            match self.ffmpeg.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        self.abort_io.store(true, Ordering::Relaxed);
                        let _ = self.ffmpeg.kill();
                        let _ = self.ffmpeg.wait();
                        break;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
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
        let _ = std::fs::remove_file(&self.fifo_path);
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

    #[test]
    fn flash_overlay_follows_phrase_onsets() {
        let utt = Utterance {
            air_id: 0,
            state: AirState::Live,
            speaker: String::new(),
            samples: vec![0; 10_000],
            overlay: None,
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
            post_pad_frames: 0,
            mouth: Arc::new(Vec::new()),
            script_id: String::new(),
        };
        assert!(utt.overlay_at(0).is_none());
        assert_eq!(utt.overlay_at(2_000).unwrap().rgb[0], 1);
        assert_eq!(utt.overlay_at(4_999).unwrap().rgb[0], 1);
        assert_eq!(utt.overlay_at(9_999).unwrap().rgb[0], 2);
    }

    #[test]
    fn static_overlay_used_when_no_flash_frames() {
        let utt = Utterance {
            air_id: 0,
            state: AirState::Live,
            speaker: String::new(),
            samples: Vec::new(),
            overlay: Some(card(7)),
            flash: Vec::new(),
            cue: SceneCue::default(),
            brain: String::new(),
            post_pad_frames: 0,
            mouth: Arc::new(Vec::new()),
            script_id: String::new(),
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
        engine.shutdown();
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
}
