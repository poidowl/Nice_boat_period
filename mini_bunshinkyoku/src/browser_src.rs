//! Centre-column local browser source (`browser_src`, default OFF).
//!
//! Renders a fixed local page (`assets/browser_src/index.html` + vendored `three.min.js`)
//! inside the T-45 centre full-width artefact slot (`390x338` at `(445, 132)` in
//! `StageWorld::render_new_layout`).
//!
//! * Models and viewers never supply JS, HTML, or URLs. Only validated v1 scene JSON
//!   (`<work>/browser_src/scene.json` -> `validate_scene_bytes` + `fuse` ->
//!   `<work>/browser_src/validated_scene.json`) reaches the page.
//! * Any string field (`title`, `label`, `id`) passes through `fuse::check_english` and
//!   `fuse::check_text(..., false)`. `Verdict::Block` fires `NICE_BOAT` (`AirState::NiceBoat`)
//!   and drops the scene without applying it.
//! * Decoding happens out-of-process in `scripts/browser_src_helper.py` + one persistent
//!   `ffmpeg` pipe into `<work>/browser_src/frame.bin` (`BSRC` v2 pre-allocated 2-slot
//!   double buffer: `32`-byte header + `2 * 395,460` RGB24 bytes, updated in place via
//!   `pwrite`).
//! * A dedicated lightweight `"browser-src"` background thread (`start()`) polls the
//!   32-byte header via `pread` every 8 ms independently of `main.rs`'s synchronous TTS
//!   and JXA subtitle-card rendering calls, so spoken lines never stall 3D frame updates.
//! * `blit(buf)` on the 30 fps render thread performs only a non-blocking `Arc` read +
//!   338-row `copy_from_slice`, falling back to `false` (`selfportrait::draw_artifacts`)
//!   when off, missing, or `>= 2s` stale.

#[cfg(test)]
use std::cell::RefCell;
use std::fs::{self, File};
#[cfg(not(unix))]
use std::io::{Read, Seek, SeekFrom};
#[cfg(unix)]
use std::os::unix::fs::{FileExt, MetadataExt};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::fuse::{check_english, check_text, mask_subtitle, Verdict};
use crate::stage::{HEIGHT, WIDTH};

/// Top-left x of the full-width centre card (`layout::CENTRE_X0 + 8 = 445`).
pub const CARD_X: i32 = crate::layout::CENTRE_X0 + 8;
/// Top-left y of the full-width centre card (`layout::ART_TOP = 132`).
pub const CARD_Y: i32 = crate::layout::ART_TOP;
/// Capture & blit width (`(GALLERY_CARD_W * 2) + 8 = 390`).
pub const CARD_W: usize = (crate::selfportrait::GALLERY_CARD_W as usize * 2) + 8;
/// Capture & blit height (`GALLERY_CARD_H = 338`).
pub const CARD_H: usize = crate::selfportrait::GALLERY_CARD_H as usize;
/// Packed RGB24 byte size of one 390x338 frame (`395,460` bytes).
pub const RGB_BYTES: usize = CARD_W * CARD_H * 3;
/// Little-endian header size in `frame.bin` (`magic[4] + ver[4] + gen[8] + w[4] + h[4] + ts_ms[8]`).
pub const HEADER_BYTES: usize = 32;
/// Single-slot v1 `frame.bin` byte length.
pub const FRAME_FILE_BYTES: usize = HEADER_BYTES + RGB_BYTES;
/// Pre-allocated 2-slot double-buffered v2 `frame.bin` byte length (`790,952` bytes ~= 772.4 KiB).
pub const FRAME_FILE_V2_BYTES: usize = HEADER_BYTES + RGB_BYTES * 2;
pub const FRAME_MAGIC: &[u8; 4] = b"BSRC";
pub const FRAME_VERSION_V1: u32 = 1;
pub const FRAME_VERSION_V2: u32 = 2;

/// Fall back to `draw_artifacts` if no valid frame arrived in the last 2 seconds.
pub const STALE_TIMEOUT: Duration = Duration::from_secs(2);
pub const STALE_MS: u64 = 2_000;

pub const MAX_SCENE_BYTES: usize = 32 * 1024;
pub const MAX_OBJECTS: usize = 32;
pub const MAX_ID_LEN: usize = 32;
pub const NUM_MIN: f64 = -1000.0;
pub const NUM_MAX: f64 = 1000.0;

const SWITCH_POLL_EVERY: Duration = Duration::from_secs(1);
const SCENE_POLL_EVERY: Duration = Duration::from_millis(150);
const FRAME_POLL_EVERY: Duration = Duration::from_millis(8);
const IDLE_SLEEP: Duration = Duration::from_millis(200);
const ACTIVE_SLEEP: Duration = Duration::from_millis(8);
const METRICS_LOG_EVERY: Duration = Duration::from_secs(5);
const BACKOFF_MAX_SEC: u64 = 30;
const MAX_CONSECUTIVE_FAILS: u32 = 6;
const HELPER_HANG_AFTER: Duration = Duration::from_secs(10);
const EX_CONFIG_CODE: i32 = 78;

const ALLOWED_TYPES: &[&str] = &["box", "sphere", "plane", "cylinder", "cone"];
const ALLOWED_TOP_KEYS: &[&str] = &["v", "title", "bg", "camera", "objects"];
const ALLOWED_CAM_KEYS: &[&str] = &["x", "y", "z", "lookAt"];
const ALLOWED_OBJ_KEYS: &[&str] = &[
    "id", "type", "w", "h", "d", "r", "x", "y", "z", "rx", "ry", "rz", "color", "spin", "label",
];
const FORBIDDEN_KEYS: &[&str] = &["script", "js", "html", "url", "src"];
const CODE_PATTERNS: &[&str] = &[
    "javascript:",
    "<script",
    "function(",
    "function (",
    "=>",
    "eval(",
];

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// The gallery owns a hard link only until the next build. Its empty preparation
// lock is not a cue. Read the deadline alongside the scene, never in the mixer.
static VIEWING: Mutex<Option<(u64, u64)>> = Mutex::new(None);

fn viewing_window(work: &Path) -> Option<(u64, u64)> {
    let lock = work.join("sheep_gallery/cover.lock");
    let meta = lock.symlink_metadata().ok()?;
    if !meta.is_file() || !(1..=16).contains(&meta.len()) {
        return None;
    }
    let switch = work.join("black_sheep_cover.off").symlink_metadata().ok()?;
    if !switch.is_file() { return None; }
    #[cfg(unix)]
    if (meta.dev(), meta.ino()) != (switch.dev(), switch.ino()) { return None; }
    if ["STOP", "stream.pause", "manzai.off", "sheep_gallery.off", "black_sheep.off",
        "browser_src/showcase_hold.json"].iter().any(|p| work.join(p).exists()) {
        return None;
    }
    let written = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let end = fs::read_to_string(lock).ok()?.parse().ok()?;
    Some((written, end))
}

fn seconds_left(window: Option<(u64, u64)>, now: u64) -> Option<u64> {
    let (written, end) = window?;
    // The producer checks its ticket every 200 ms. Expire even if either worker stops.
    let left = end.checked_sub(now)?;
    (now.checked_sub(written)? < 600 && (1..=12_000).contains(&left)).then(|| left.div_ceil(1000))
}

pub(crate) fn viewing_seconds() -> Option<u64> {
    seconds_left(*VIEWING.try_lock().ok()?, now_ms())
}

// ------------------------------------------------------------------------------------------------ switch

static ON_FILE: OnceLock<PathBuf> = OnceLock::new();
static SWITCH_ACTIVE: AtomicBool = AtomicBool::new(false);
/// True only while the switch is on (or `BROWSER_SRC_BENCH` is set). Refreshed by the 1 s switch check, so the
/// per-frame and per-poll telemetry is a single relaxed load when the feature is off (P: no wasted work).
static METRICS_ACTIVE: AtomicBool = AtomicBool::new(false);
static STANDBY_ACTIVE: AtomicBool = AtomicBool::new(false);
static WORKER_STARTED: AtomicBool = AtomicBool::new(false);
static WORKER_STOP: AtomicBool = AtomicBool::new(false);

/// Configures `<work>/browser_src.on` (called once from `main.rs`).
pub fn set_on_file(path: PathBuf) {
    let _ = ON_FILE.set(path);
}

/// Evaluates the default-OFF switch rules (§6):
/// - `BROWSER_SRC=0|off|false|no` -> always OFF (even if `browser_src.on` exists)
/// - `BROWSER_SRC=1|on|true|yes` -> ON
/// - otherwise ON iff `<work>/browser_src.on` exists (both absent -> OFF).
pub fn switch_eval(env_val: Option<&str>, on_file_exists: bool) -> bool {
    if let Some(raw) = env_val {
        let v = raw.trim().to_ascii_lowercase();
        if matches!(v.as_str(), "0" | "off" | "false" | "no") {
            return false;
        }
        if matches!(v.as_str(), "1" | "on" | "true" | "yes") {
            return true;
        }
    }
    on_file_exists
}

pub fn switch_on_now() -> bool {
    let env_v = std::env::var("BROWSER_SRC").ok();
    let file_on = ON_FILE.get().is_some_and(|p| p.exists());
    switch_eval(env_v.as_deref(), file_on)
}

pub fn switch_on_for_work(work_dir: &Path) -> bool {
    let env_v = std::env::var("BROWSER_SRC").ok();
    let file_on = ON_FILE
        .get()
        .map(|p| p.exists())
        .unwrap_or_else(|| work_dir.join("browser_src.on").exists());
    switch_eval(env_v.as_deref(), file_on)
}

fn bench_log_enabled() -> bool {
    std::env::var("BROWSER_SRC_BENCH")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

// ------------------------------------------------------------------------------------------------ frame buffer & blit

#[derive(Clone)]
pub struct FrameSlot {
    pub gen: u64,
    pub ts_ms: u64,
    pub received_at: Instant,
    pub rgb: Vec<u8>,
}

impl FrameSlot {
    pub fn is_fresh(&self, now: Instant, now_epoch_ms: u64) -> bool {
        now.saturating_duration_since(self.received_at) < STALE_TIMEOUT
            && now_epoch_ms.saturating_sub(self.ts_ms) < STALE_MS
    }
}

/// Encodes a v1 single-slot `BSRC` frame file (`32`-byte header + `395,460` RGB24 bytes).
pub fn encode_frame_bytes(gen: u64, ts_ms: u64, rgb: &[u8]) -> Result<Vec<u8>, &'static str> {
    if rgb.len() != RGB_BYTES {
        return Err("invalid_rgb_len");
    }
    let mut out = Vec::with_capacity(FRAME_FILE_BYTES);
    out.extend_from_slice(FRAME_MAGIC);
    out.extend_from_slice(&FRAME_VERSION_V1.to_le_bytes());
    out.extend_from_slice(&gen.to_le_bytes());
    out.extend_from_slice(&(CARD_W as u32).to_le_bytes());
    out.extend_from_slice(&(CARD_H as u32).to_le_bytes());
    out.extend_from_slice(&ts_ms.to_le_bytes());
    out.extend_from_slice(rgb);
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u32,
    pub gen: u64,
    pub width: u32,
    pub height: u32,
    pub ts_ms: u64,
}

pub fn parse_frame_header(hdr: &[u8; HEADER_BYTES]) -> Option<FrameHeader> {
    if &hdr[0..4] != FRAME_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
    if version != FRAME_VERSION_V1 && version != FRAME_VERSION_V2 {
        return None;
    }
    let gen = u64::from_le_bytes([
        hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
    ]);
    let width = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
    let height = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
    let ts_ms = u64::from_le_bytes([
        hdr[24], hdr[25], hdr[26], hdr[27], hdr[28], hdr[29], hdr[30], hdr[31],
    ]);
    if width as usize != CARD_W || height as usize != CARD_H || gen == 0 {
        return None;
    }
    Some(FrameHeader {
        version,
        gen,
        width,
        height,
        ts_ms,
    })
}

fn read_at_exact(file: &mut File, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        file.read_exact_at(buf, offset)
    }
    #[cfg(not(unix))]
    {
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(buf)
    }
}

struct CachedFile {
    file: File,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

/// Bounded double-buffer frame reader (holds one open `File` handle and at most one cached
/// `Arc<FrameSlot>` here plus one active `Arc` on the render thread: `2 * 395,460 ~= 772 KiB`).
#[derive(Default)]
pub struct FrameReader {
    last_gen: u64,
    slot: Option<Arc<FrameSlot>>,
    cached_file: Option<CachedFile>,
}

impl FrameReader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.slot = None;
        self.cached_file = None;
    }

    pub fn last_gen(&self) -> u64 {
        self.last_gen
    }

    pub fn current(&self) -> Option<Arc<FrameSlot>> {
        self.slot.clone()
    }

    fn open_or_reuse(&mut self, path: &Path) -> Option<&mut File> {
        #[cfg(unix)]
        {
            let meta = fs::metadata(path).ok()?;
            let (dev, ino) = (meta.dev(), meta.ino());
            let same = self
                .cached_file
                .as_ref()
                .is_some_and(|c| c.dev == dev && c.ino == ino);
            if !same {
                let file = File::open(path).ok()?;
                self.cached_file = Some(CachedFile { file, dev, ino });
            }
            self.cached_file.as_mut().map(|c| &mut c.file)
        }
        #[cfg(not(unix))]
        {
            let file = File::open(path).ok()?;
            self.cached_file = Some(CachedFile { file });
            self.cached_file.as_mut().map(|c| &mut c.file)
        }
    }

    /// Reads `<work>/browser_src/frame.bin` 32-byte header via `pread`; loads the RGB24
    /// slot ONLY when `gen` changed and `ts_ms` is within `STALE_MS`.
    /// Supports both v1 single-slot files and v2 2-slot `pwrite` double buffers (with seqlock
    /// header re-verification so concurrent writes never tear).
    pub fn poll_file(&mut self, path: &Path, now: Instant, now_epoch_ms: u64) -> bool {
        let last_gen = self.last_gen;
        let Some(file) = self.open_or_reuse(path) else {
            return false;
        };
        let mut hdr_bytes = [0u8; HEADER_BYTES];
        if read_at_exact(file, &mut hdr_bytes, 0).is_err() {
            self.cached_file = None;
            return false;
        }
        let Some(hdr) = parse_frame_header(&hdr_bytes) else {
            return false;
        };
        if hdr.gen == last_gen {
            return false;
        }
        if now_epoch_ms.saturating_sub(hdr.ts_ms) >= STALE_MS {
            return false;
        }
        let slot_idx = if hdr.version == FRAME_VERSION_V2 {
            (hdr.gen & 1) as u64
        } else {
            0
        };
        let payload_offset = HEADER_BYTES as u64 + slot_idx * (RGB_BYTES as u64);
        let mut rgb = vec![0u8; RGB_BYTES];
        if read_at_exact(file, &mut rgb, payload_offset).is_err() {
            self.cached_file = None;
            return false;
        }
        if hdr.version == FRAME_VERSION_V2 {
            // Seqlock check: confirm writer did not wrap around into the same slot mid-read.
            let mut hdr_after = [0u8; HEADER_BYTES];
            if read_at_exact(file, &mut hdr_after, 0).is_err() {
                return false;
            }
            let Some(after) = parse_frame_header(&hdr_after) else {
                return false;
            };
            if after.gen.saturating_sub(hdr.gen) >= 2 {
                return false;
            }
        }
        self.last_gen = hdr.gen;
        self.slot = Some(Arc::new(FrameSlot {
            gen: hdr.gen,
            ts_ms: hdr.ts_ms,
            received_at: now,
            rgb,
        }));
        true
    }

    pub fn blit_at(&self, buf: &mut [u8], now: Instant, now_epoch_ms: u64) -> bool {
        let Some(ref arc) = self.slot else {
            return false;
        };
        if !arc.is_fresh(now, now_epoch_ms) {
            return false;
        }
        blit_rgb_card(buf, &arc.rgb)
    }
}

/// Row-memcpy a `390x338` RGB24 buffer onto `(445, 132)` without touching any surrounding pixel.
pub fn blit_rgb_card(buf: &mut [u8], rgb: &[u8]) -> bool {
    if rgb.len() != RGB_BYTES || buf.len() < WIDTH * HEIGHT * 3 {
        return false;
    }
    let row_bytes = CARD_W * 3;
    let dst_x = CARD_X as usize;
    for row in 0..CARD_H {
        let fy = CARD_Y as usize + row;
        if fy >= HEIGHT {
            break;
        }
        let src_off = row * row_bytes;
        let dst_off = (fy * WIDTH + dst_x) * 3;
        if dst_off + row_bytes <= buf.len() {
            buf[dst_off..dst_off + row_bytes].copy_from_slice(&rgb[src_off..src_off + row_bytes]);
        }
    }
    true
}

static GLOBAL_FRAME: OnceLock<Mutex<Option<Arc<FrameSlot>>>> = OnceLock::new();

fn global_frame_slot() -> &'static Mutex<Option<Arc<FrameSlot>>> {
    GLOBAL_FRAME.get_or_init(|| Mutex::new(None))
}

thread_local! {
    static RENDER_LAST_ARC: std::cell::RefCell<Option<Arc<FrameSlot>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
#[derive(Clone)]
struct TestOverride {
    enabled: bool,
    slot: Option<Arc<FrameSlot>>,
    now: Instant,
    now_epoch_ms: u64,
}

#[cfg(test)]
thread_local! {
    static TEST_OVERRIDE: RefCell<Option<TestOverride>> = const { RefCell::new(None) };
}

/// Blits the latest validated browser frame onto `(445, 132)` if the switch is ON and a frame
/// `< 2s` old is available. Never blocks on I/O or decode; returns `false` so `StageWorld`
/// falls back to `selfportrait::draw_artifacts(buf)`.
pub fn blit(buf: &mut [u8]) -> bool {
    #[cfg(test)]
    {
        let ov = TEST_OVERRIDE.with(|cell| cell.borrow().clone());
        if let Some(t) = ov {
            if !t.enabled {
                return false;
            }
            let Some(arc) = t.slot else {
                return false;
            };
            if !arc.is_fresh(t.now, t.now_epoch_ms) {
                return false;
            }
            return blit_rgb_card(buf, &arc.rgb);
        }
    }

    if !SWITCH_ACTIVE.load(Ordering::Relaxed) || STANDBY_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }

    let arc_opt = match global_frame_slot().try_lock() {
        Ok(guard) => {
            let cloned = guard.clone();
            RENDER_LAST_ARC.with(|cell| {
                *cell.borrow_mut() = cloned.clone();
            });
            cloned
        }
        Err(_) => RENDER_LAST_ARC.with(|cell| cell.borrow().clone()),
    };

    let Some(arc) = arc_opt else {
        return false;
    };
    if !arc.is_fresh(Instant::now(), now_ms()) {
        return false;
    }
    if blit_rgb_card(buf, &arc.rgb) {
        if let Some(tr) = crate::selfportrait::live_io_trace() {
            paint_canvas_io_overlay(buf, &tr, now_ms());
        }
        return true;
    }
    false
}

fn blend_px_card(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], a: u8) {
    if x < CARD_X || x >= CARD_X + CARD_W as i32 || y < CARD_Y || y >= CARD_Y + CARD_H as i32 {
        return;
    }
    let idx = ((y as usize) * WIDTH + (x as usize)) * 3;
    if idx + 2 >= buf.len() {
        return;
    }
    let af = a as u16;
    let ia = 255 - af;
    buf[idx] = ((buf[idx] as u16 * ia + c[0] as u16 * af) / 255) as u8;
    buf[idx + 1] = ((buf[idx + 1] as u16 * ia + c[1] as u16 * af) / 255) as u8;
    buf[idx + 2] = ((buf[idx + 2] as u16 * ia + c[2] as u16 * af) / 255) as u8;
}

fn fill_rect_card(buf: &mut [u8], x: i32, y: i32, w: i32, h: i32, c: [u8; 3], a: u8) {
    for yy in y..(y + h) {
        for xx in x..(x + w) {
            blend_px_card(buf, xx, yy, c, a);
        }
    }
}

fn stroke_rect_card(buf: &mut [u8], x: i32, y: i32, w: i32, h: i32, t: i32, c: [u8; 3], a: u8) {
    if w <= 0 || h <= 0 || t <= 0 {
        return;
    }
    fill_rect_card(buf, x, y, w, t, c, a);
    fill_rect_card(buf, x, y + h - t, w, t, c, a);
    fill_rect_card(buf, x, y + t, t, (h - 2 * t).max(0), c, a);
    fill_rect_card(buf, x + w - t, y + t, t, (h - 2 * t).max(0), c, a);
}

fn draw_ascii_card(buf: &mut [u8], x: i32, y: i32, text: &str, c: [u8; 3]) {
    crate::selfportrait::draw_ascii_clipped(
        buf,
        WIDTH,
        CARD_X,
        CARD_Y,
        CARD_X + CARD_W as i32,
        CARD_Y + CARD_H as i32,
        x,
        y,
        text,
        c,
    );
}

/// Paints crisp, strictly-clipped overlays onto the `390x338` central canvas:
/// 1) Top mode pill (`LIVE BUILD · T20/24 · VISUAL` vs `PAST ARCHIVE (WAIT)`),
/// 2) 2x2 + FULL cyan scan grid whenever Gemma4-E4B receives the 5 canvas crops,
/// 3) Brief emerald frame flash when a new code edit lands on screen.
pub fn paint_canvas_io_overlay(buf: &mut [u8], tr: &crate::selfportrait::LlmIoTrace, now_epoch_ms: u64) {
    if buf.len() < WIDTH * HEIGHT * 3 {
        return;
    }
    let cw = CARD_W as i32;
    let ch = CARD_H as i32;

    // 1. Top mode pill (always clarifies Live Build vs Past Archive)
    let (pill_txt, pill_bg, pill_bd, pill_fg) = if tr.showcase_active {
        ("PAST ARCHIVE (WAIT)".to_string(), [46, 28, 8], [248, 178, 52], [255, 226, 140])
    } else if tr.max_turns > 0 || !tr.layer.is_empty() {
        let lyr = if tr.layer.is_empty() { "LIVE" } else { tr.layer.as_str() };
        let txt = if tr.max_turns > 0 {
            format!("LIVE BUILD  T{}/{}  {}", tr.turn, tr.max_turns, lyr)
        } else {
            format!("LIVE BUILD  {}", lyr)
        };
        (txt, [10, 22, 34], [70, 210, 155], [140, 245, 200])
    } else {
        (String::new(), [0, 0, 0], [0, 0, 0], [0, 0, 0])
    };
    if !pill_txt.is_empty() {
        let pw = ((pill_txt.len() as i32) * 9 + 14).min(cw - 8);
        let px = CARD_X + 4;
        let py = CARD_Y + 4;
        fill_rect_card(buf, px, py, pw, 20, pill_bg, 210);
        stroke_rect_card(buf, px, py, pw, 20, 1, pill_bd, 235);
        draw_ascii_card(buf, px + 7, py + 3, &pill_txt, pill_fg);
    }

    // 2. Vision 2x2 + FULL scan overlay (2.4s window after sending 5 crops to Gemma4-E4B)
    let vis_age = if tr.vision_ts_ms > 0 {
        now_epoch_ms.saturating_sub(tr.vision_ts_ms)
    } else {
        u64::MAX
    };
    if vis_age <= 2400 {
        let hw = cw / 2;
        let hh = ch / 2;
        let cyan = [60, 230, 255];
        // Subtle 2x2 divider crosshair
        fill_rect_card(buf, CARD_X + hw, CARD_Y + 26, 1, ch - 52, cyan, 130);
        fill_rect_card(buf, CARD_X + 2, CARD_Y + hh, cw - 4, 1, cyan, 130);
        // Active crop step: 0=FULL, 1=TL, 2=TR, 3=BL, 4=BR
        let step = (vis_age / 480) % 5;
        let (rx, ry, rw, rh, qtag) = match step {
            0 => (CARD_X + 2, CARD_Y + 2, cw - 4, ch - 4, "FULL"),
            1 => (CARD_X + 2, CARD_Y + 2, hw - 2, hh - 2, "TL 1/4"),
            2 => (CARD_X + hw, CARD_Y + 2, cw - hw - 2, hh - 2, "TR 2/4"),
            3 => (CARD_X + 2, CARD_Y + hh, hw - 2, ch - hh - 2, "BL 3/4"),
            _ => (CARD_X + hw, CARD_Y + hh, cw - hw - 2, ch - hh - 2, "BR 4/4"),
        };
        fill_rect_card(buf, rx, ry, rw, rh, cyan, 32);
        stroke_rect_card(buf, rx, ry, rw, rh, 2, cyan, 235);
        // Quadrant tag inside active box
        let qx = rx + 6;
        let qy = if ry < CARD_Y + 28 { CARD_Y + 28 } else { ry + 6 };
        let qw = (qtag.len() as i32) * 9 + 8;
        fill_rect_card(buf, qx, qy, qw, 18, [8, 30, 44], 220);
        draw_ascii_card(buf, qx + 4, qy + 2, qtag, [160, 248, 255]);
        // Bottom banner
        let banner = "VISION -> PC 4B (FULL + 2x2 = 5 CROPS)";
        let bw = ((banner.len() as i32) * 9 + 14).min(cw - 8);
        let bx = CARD_X + (cw - bw) / 2;
        let by = CARD_Y + ch - 24;
        fill_rect_card(buf, bx, by, bw, 20, [8, 34, 48], 225);
        stroke_rect_card(buf, bx, by, bw, 20, 1, cyan, 245);
        draw_ascii_card(buf, bx + 7, by + 3, banner, [155, 248, 255]);
        return;
    }

    // 3. Code Update Flash (1.6s emerald highlight when new code lands)
    let upd_age = if tr.updated_ts_ms > 0 {
        now_epoch_ms.saturating_sub(tr.updated_ts_ms)
    } else {
        u64::MAX
    };
    if upd_age <= 1600 && !tr.showcase_active {
        let em = [85, 240, 155];
        stroke_rect_card(buf, CARD_X, CARD_Y, cw, ch, 2, em, 235);
        let badge = if tr.updated_badge.is_empty() {
            "UPDATED!".to_string()
        } else {
            format!("UPDATED: {}", tr.updated_badge)
        };
        let bw = ((badge.len() as i32) * 9 + 14).min(cw - 8);
        let bx = CARD_X + cw - bw - 4;
        let by = CARD_Y + ch - 24;
        fill_rect_card(buf, bx, by, bw, 20, [10, 38, 26], 225);
        stroke_rect_card(buf, bx, by, bw, 20, 1, em, 245);
        draw_ascii_card(buf, bx + 7, by + 3, &badge, [175, 255, 210]);
    }
}

// ------------------------------------------------------------------------------------------------ JSON parser & scene v1 validator

#[derive(Debug, Clone, PartialEq)]
pub enum SceneError {
    /// Schema / format / size / key violation: reject update, keep previous valid scene.
    Invalid(String),
    /// Safety fuse `Verdict::Block`: reject update AND trigger `AirState::NiceBoat`.
    FuseBlock(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedObject {
    pub id: String,
    pub kind: String,
    pub w: f64,
    pub h: f64,
    pub d: f64,
    pub r: Option<f64>,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
    pub color: String,
    pub spin: [f64; 3],
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedScene {
    pub title: Option<String>,
    pub bg: String,
    pub cam_pos: [f64; 3],
    pub cam_look_at: [f64; 3],
    pub objects: Vec<ValidatedObject>,
}

impl ValidatedScene {
    pub fn to_canonical_json(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str("{\"v\":1");
        if let Some(ref t) = self.title {
            out.push_str(",\"title\":\"");
            push_json_escaped(&mut out, t);
            out.push('"');
        }
        out.push_str(",\"bg\":\"");
        push_json_escaped(&mut out, &self.bg);
        out.push('"');
        out.push_str(&format!(
            ",\"camera\":{{\"x\":{},\"y\":{},\"z\":{},\"lookAt\":[{},{},{}]}}",
            fmt_num(self.cam_pos[0]),
            fmt_num(self.cam_pos[1]),
            fmt_num(self.cam_pos[2]),
            fmt_num(self.cam_look_at[0]),
            fmt_num(self.cam_look_at[1]),
            fmt_num(self.cam_look_at[2]),
        ));
        out.push_str(",\"objects\":[");
        for (i, o) in self.objects.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"id\":\"");
            push_json_escaped(&mut out, &o.id);
            out.push_str("\",\"type\":\"");
            push_json_escaped(&mut out, &o.kind);
            out.push_str(&format!(
                "\",\"w\":{},\"h\":{},\"d\":{}",
                fmt_num(o.w),
                fmt_num(o.h),
                fmt_num(o.d)
            ));
            if let Some(r) = o.r {
                out.push_str(&format!(",\"r\":{}", fmt_num(r)));
            }
            out.push_str(&format!(
                ",\"x\":{},\"y\":{},\"z\":{},\"rx\":{},\"ry\":{},\"rz\":{},\"color\":\"",
                fmt_num(o.x),
                fmt_num(o.y),
                fmt_num(o.z),
                fmt_num(o.rx),
                fmt_num(o.ry),
                fmt_num(o.rz),
            ));
            push_json_escaped(&mut out, &o.color);
            out.push_str(&format!(
                "\",\"spin\":[{},{},{}]",
                fmt_num(o.spin[0]),
                fmt_num(o.spin[1]),
                fmt_num(o.spin[2]),
            ));
            if let Some(ref lbl) = o.label {
                out.push_str(",\"label\":\"");
                push_json_escaped(&mut out, lbl);
                out.push('"');
            }
            out.push('}');
        }
        out.push_str("]}");
        out
    }
}

fn fmt_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else if (v.fract()).abs() < 1e-9 && v.abs() <= 1000.0 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.6}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-0" {
            "0".to_string()
        } else {
            s.to_string()
        }
    }
}

fn push_json_escaped(out: &mut String, s: &str) {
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
}

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            b: src.as_bytes(),
            i: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }

    fn parse_root(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        let v = self.parse_val(0)?;
        self.skip_ws();
        if self.i != self.b.len() {
            return Err("trailing_tokens".into());
        }
        Ok(v)
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 8 {
            return Err("max_depth".into());
        }
        self.skip_ws();
        let Some(&c) = self.b.get(self.i) else {
            return Err("unexpected_eof".into());
        };
        match c {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => {
                if self.b.get(self.i..self.i + 4) == Some(b"true") {
                    self.i += 4;
                    Ok(JsonVal::Bool)
                } else {
                    Err("invalid_literal".into())
                }
            }
            b'f' => {
                if self.b.get(self.i..self.i + 5) == Some(b"false") {
                    self.i += 5;
                    Ok(JsonVal::Bool)
                } else {
                    Err("invalid_literal".into())
                }
            }
            b'n' => {
                if self.b.get(self.i..self.i + 4) == Some(b"null") {
                    self.i += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err("invalid_literal".into())
                }
            }
            b'-' | b'0'..=b'9' => self.parse_num().map(JsonVal::Num),
            _ => Err("invalid_token".into()),
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err("expected_string".into());
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let b0 = self.b[self.i];
            if b0 == b'"' {
                self.i += 1;
                return Ok(out);
            }
            if b0 < 0x20 {
                return Err("control_char_in_string".into());
            }
            if b0 == b'\\' {
                self.i += 1;
                let Some(&esc) = self.b.get(self.i) else {
                    return Err("unterminated_escape".into());
                };
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let cp1 = self.read_hex4()?;
                        if (0xD800..=0xDBFF).contains(&cp1) {
                            if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                return Err("invalid_surrogate".into());
                            }
                            self.i += 2;
                            let cp2 = self.read_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&cp2) {
                                return Err("invalid_surrogate".into());
                            }
                            let combined =
                                0x10000 + (((cp1 as u32 - 0xD800) << 10) | (cp2 as u32 - 0xDC00));
                            let ch = char::from_u32(combined).ok_or("invalid_codepoint")?;
                            out.push(ch);
                        } else {
                            let ch = char::from_u32(cp1 as u32).ok_or("invalid_codepoint")?;
                            out.push(ch);
                        }
                    }
                    _ => return Err("invalid_escape".into()),
                }
            } else {
                let tail = std::str::from_utf8(&self.b[self.i..]).map_err(|_| "invalid_utf8")?;
                let ch = tail.chars().next().ok_or("unexpected_eof")?;
                out.push(ch);
                self.i += ch.len_utf8();
            }
        }
        Err("unterminated_string".into())
    }

    fn read_hex4(&mut self) -> Result<u16, String> {
        let Some(slice) = self.b.get(self.i..self.i + 4) else {
            return Err("short_unicode_escape".into());
        };
        let s = std::str::from_utf8(slice).map_err(|_| "bad_unicode_escape")?;
        let v = u16::from_str_radix(s, 16).map_err(|_| "bad_unicode_escape")?;
        self.i += 4;
        Ok(v)
    }

    fn parse_num(&mut self) -> Result<f64, String> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return Err("invalid_number".into()),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err("invalid_number".into());
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err("invalid_number".into());
            }
            while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        let token = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "invalid_number")?;
        let v: f64 = token.parse().map_err(|_| "invalid_number")?;
        if !v.is_finite() {
            return Err("non_finite_number".into());
        }
        Ok(v)
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.i += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(JsonVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => {
                    self.i += 1;
                }
                Some(&b']') => {
                    self.i += 1;
                    return Ok(JsonVal::Arr(items));
                }
                _ => return Err("expected_comma_or_rbracket".into()),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.i += 1;
        self.skip_ws();
        let mut fields: Vec<(String, JsonVal)> = Vec::new();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(JsonVal::Obj(fields));
        }
        loop {
            self.skip_ws();
            let key = self.parse_str()?;
            if fields.iter().any(|(k, _)| k == &key) {
                return Err(format!("duplicate_key:{key}"));
            }
            self.skip_ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err("expected_colon".into());
            }
            self.i += 1;
            let val = self.parse_val(depth)?;
            fields.push((key, val));
            self.skip_ws();
            match self.b.get(self.i) {
                Some(&b',') => {
                    self.i += 1;
                }
                Some(&b'}') => {
                    self.i += 1;
                    return Ok(JsonVal::Obj(fields));
                }
                _ => return Err("expected_comma_or_rbrace".into()),
            }
        }
    }
}

fn is_forbidden_key(k: &str) -> bool {
    let low = k.trim().to_ascii_lowercase();
    FORBIDDEN_KEYS.contains(&low.as_str()) || low.starts_with("on")
}

fn mask_mild_english_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            word.push(ch);
        } else {
            if !word.is_empty() {
                out.push_str(&crate::flash::mask_mild_word(&word));
                word.clear();
            }
            out.push(ch);
        }
    }
    if !word.is_empty() {
        out.push_str(&crate::flash::mask_mild_word(&word));
    }
    out
}

/// Runs both `fuse::check_english` and `fuse::check_text(..., false)` on display strings (§8).
/// Any `Block` immediately triggers `SceneError::FuseBlock` (`NICE_BOAT`).
fn sanitize_display_string(raw: &str, field: &str, max_chars: usize) -> Result<String, SceneError> {
    if let Verdict::Block { reason } = check_english(raw) {
        return Err(SceneError::FuseBlock(format!("browser_src:{reason}")));
    }
    let after_jp = match check_text(raw, false) {
        Verdict::Block { reason } => {
            return Err(SceneError::FuseBlock(format!("browser_src:{reason}")));
        }
        Verdict::Beep { hits } => {
            let labels: Vec<&'static str> = hits.iter().map(|(l, _)| *l).collect();
            mask_subtitle(raw, &labels)
        }
        Verdict::Allow => raw.to_string(),
    };
    if raw.chars().count() > max_chars {
        return Err(SceneError::Invalid(format!("too_long:{field}")));
    }
    let low = raw.to_ascii_lowercase();
    for pat in CODE_PATTERNS {
        if low.contains(pat) {
            return Err(SceneError::Invalid(format!("code_string:{field}")));
        }
    }
    Ok(mask_mild_english_tokens(&after_jp))
}

fn valid_hex_color(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn obj_get<'a>(fields: &'a [(String, JsonVal)], name: &str) -> Option<&'a JsonVal> {
    fields.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

fn expect_bounded_num(v: Option<&JsonVal>, default: f64, field: &str) -> Result<f64, SceneError> {
    let Some(val) = v else {
        return Ok(default);
    };
    match val {
        JsonVal::Num(n) if n.is_finite() && (*n >= NUM_MIN && *n <= NUM_MAX) => Ok(*n),
        JsonVal::Num(_) => Err(SceneError::Invalid(format!("out_of_range:{field}"))),
        _ => Err(SceneError::Invalid(format!("not_number:{field}"))),
    }
}

fn expect_vec3(v: Option<&JsonVal>, default: [f64; 3], field: &str) -> Result<[f64; 3], SceneError> {
    let Some(val) = v else {
        return Ok(default);
    };
    match val {
        JsonVal::Arr(items) if items.len() == 3 => Ok([
            expect_bounded_num(Some(&items[0]), default[0], field)?,
            expect_bounded_num(Some(&items[1]), default[1], field)?,
            expect_bounded_num(Some(&items[2]), default[2], field)?,
        ]),
        _ => Err(SceneError::Invalid(format!("invalid_vec3:{field}"))),
    }
}

/// Parses and validates raw v1 `scene.json` bytes against both schema whitelist (§5) and
/// safety fuse (§8).
pub fn validate_scene_bytes(raw: &[u8]) -> Result<ValidatedScene, SceneError> {
    if raw.len() > MAX_SCENE_BYTES {
        return Err(SceneError::Invalid("too_large".into()));
    }
    let text = std::str::from_utf8(raw).map_err(|_| SceneError::Invalid("invalid_utf8".into()))?;
    let root = JsonParser::new(text)
        .parse_root()
        .map_err(SceneError::Invalid)?;
    let JsonVal::Obj(top) = root else {
        return Err(SceneError::Invalid("root_not_object".into()));
    };

    let mut clean_title: Option<String> = None;
    if let Some(tval) = obj_get(&top, "title") {
        match tval {
            JsonVal::Null => {}
            JsonVal::Str(s) => {
                let cleaned = sanitize_display_string(s, "title", 120)?;
                if !cleaned.trim().is_empty() {
                    clean_title = Some(cleaned);
                }
            }
            _ => return Err(SceneError::Invalid("invalid_title".into())),
        }
    }

    for (k, _) in &top {
        if is_forbidden_key(k) {
            return Err(SceneError::Invalid(format!("forbidden_key:{k}")));
        }
        if !ALLOWED_TOP_KEYS.contains(&k.as_str()) {
            return Err(SceneError::Invalid(format!("unknown_key:{k}")));
        }
    }

    match obj_get(&top, "v") {
        Some(JsonVal::Num(v)) if (*v - 1.0).abs() == 0.0 => {}
        _ => return Err(SceneError::Invalid("unsupported_version".into())),
    }

    let bg = match obj_get(&top, "bg") {
        None | Some(JsonVal::Null) => "#10131A".to_string(),
        Some(JsonVal::Str(s)) if valid_hex_color(s) => s.clone(),
        _ => return Err(SceneError::Invalid("invalid_bg".into())),
    };

    let (cam_pos, cam_look_at) = match obj_get(&top, "camera") {
        None | Some(JsonVal::Null) => ([0.0, 0.0, 5.0], [0.0, 0.0, 0.0]),
        Some(JsonVal::Obj(cf)) => {
            for (ck, _) in cf {
                if is_forbidden_key(ck) {
                    return Err(SceneError::Invalid(format!("forbidden_key:camera.{ck}")));
                }
                if !ALLOWED_CAM_KEYS.contains(&ck.as_str()) {
                    return Err(SceneError::Invalid(format!("unknown_key:camera.{ck}")));
                }
            }
            let cx = expect_bounded_num(obj_get(cf, "x"), 0.0, "camera.x")?;
            let cy = expect_bounded_num(obj_get(cf, "y"), 0.0, "camera.y")?;
            let cz = expect_bounded_num(obj_get(cf, "z"), 5.0, "camera.z")?;
            let look = expect_vec3(obj_get(cf, "lookAt"), [0.0, 0.0, 0.0], "camera.lookAt")?;
            ([cx, cy, cz], look)
        }
        _ => return Err(SceneError::Invalid("invalid_camera".into())),
    };

    let Some(JsonVal::Arr(objs_raw)) = obj_get(&top, "objects") else {
        return Err(SceneError::Invalid("missing_objects".into()));
    };
    if objs_raw.len() > MAX_OBJECTS {
        return Err(SceneError::Invalid("too_many_objects".into()));
    }

    let mut objects = Vec::with_capacity(objs_raw.len());
    for (idx, entry) in objs_raw.iter().enumerate() {
        let JsonVal::Obj(of) = entry else {
            return Err(SceneError::Invalid(format!("object_not_dict:{idx}")));
        };

        let mut clean_label: Option<String> = None;
        if let Some(lval) = obj_get(of, "label") {
            match lval {
                JsonVal::Null => {}
                JsonVal::Str(s) => {
                    let cleaned = sanitize_display_string(s, "label", 64)?;
                    if !cleaned.trim().is_empty() {
                        clean_label = Some(cleaned);
                    }
                }
                _ => return Err(SceneError::Invalid(format!("invalid_label:{idx}"))),
            }
        }

        if let Some(JsonVal::Str(id_raw)) = obj_get(of, "id") {
            if let Verdict::Block { reason } = check_english(id_raw) {
                return Err(SceneError::FuseBlock(format!("browser_src:{reason}")));
            }
        }

        for (ok, _) in of {
            if is_forbidden_key(ok) {
                return Err(SceneError::Invalid(format!(
                    "forbidden_key:objects[{idx}].{ok}"
                )));
            }
            if !ALLOWED_OBJ_KEYS.contains(&ok.as_str()) {
                return Err(SceneError::Invalid(format!(
                    "unknown_key:objects[{idx}].{ok}"
                )));
            }
        }

        let Some(JsonVal::Str(id)) = obj_get(of, "id") else {
            return Err(SceneError::Invalid(format!("missing_id:{idx}")));
        };
        if !valid_id(id) {
            return Err(SceneError::Invalid(format!("invalid_id:{idx}")));
        }
        if objects.iter().any(|o: &ValidatedObject| &o.id == id) {
            return Err(SceneError::Invalid(format!("duplicate_id:{id}")));
        }

        let Some(JsonVal::Str(kind)) = obj_get(of, "type") else {
            return Err(SceneError::Invalid(format!("missing_type:{idx}")));
        };
        if !ALLOWED_TYPES.contains(&kind.as_str()) {
            return Err(SceneError::Invalid(format!("invalid_type:{idx}")));
        }

        let color = match obj_get(of, "color") {
            None | Some(JsonVal::Null) => "#4F8BFF".to_string(),
            Some(JsonVal::Str(c)) if valid_hex_color(c) => c.clone(),
            _ => return Err(SceneError::Invalid(format!("invalid_color:{idx}"))),
        };

        let r = match obj_get(of, "r") {
            None | Some(JsonVal::Null) => None,
            Some(rv) => Some(expect_bounded_num(Some(rv), 0.5, "r")?),
        };

        objects.push(ValidatedObject {
            id: id.clone(),
            kind: kind.clone(),
            w: expect_bounded_num(obj_get(of, "w"), 1.0, "w")?,
            h: expect_bounded_num(obj_get(of, "h"), 1.0, "h")?,
            d: expect_bounded_num(obj_get(of, "d"), 1.0, "d")?,
            r,
            x: expect_bounded_num(obj_get(of, "x"), 0.0, "x")?,
            y: expect_bounded_num(obj_get(of, "y"), 0.0, "y")?,
            z: expect_bounded_num(obj_get(of, "z"), 0.0, "z")?,
            rx: expect_bounded_num(obj_get(of, "rx"), 0.0, "rx")?,
            ry: expect_bounded_num(obj_get(of, "ry"), 0.0, "ry")?,
            rz: expect_bounded_num(obj_get(of, "rz"), 0.0, "rz")?,
            color,
            spin: expect_vec3(obj_get(of, "spin"), [0.0, 0.0, 0.0], "spin")?,
            label: clean_label,
        });
    }

    Ok(ValidatedScene {
        title: clean_title,
        bg,
        cam_pos,
        cam_look_at,
        objects,
    })
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn write_atomic(dir: &Path, filename: &str, data: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{filename}.tmp"));
    let dst = dir.join(filename);
    fs::write(&tmp, data)?;
    fs::rename(&tmp, &dst)
}

// ------------------------------------------------------------------------------------------------ telemetry (§10)

struct FrameStats {
    samples_us: Vec<u32>,
}

static FRAME_STATS: OnceLock<Mutex<FrameStats>> = OnceLock::new();
static TOTAL_RENDER_FRAMES: AtomicU64 = AtomicU64::new(0);

fn frame_stats() -> &'static Mutex<FrameStats> {
    FRAME_STATS.get_or_init(|| {
        Mutex::new(FrameStats {
            samples_us: Vec::with_capacity(256),
        })
    })
}

/// Called from `air.rs` alongside `m1_meter::note_render` to record per-frame render time
/// for the §10 1-line `FRAME` + capture fps summary. Non-blocking (`try_lock`).
pub fn note_frame_render(elapsed: Duration) {
    if !METRICS_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    TOTAL_RENDER_FRAMES.fetch_add(1, Ordering::Relaxed);
    let us = elapsed.as_micros().min(u32::MAX as u128) as u32;
    if let Ok(mut st) = frame_stats().try_lock() {
        if st.samples_us.len() < 1024 {
            st.samples_us.push(us);
        }
    }
}

fn drain_frame_percentiles() -> (f64, f64, f64) {
    let mut v = match frame_stats().lock() {
        Ok(mut st) => std::mem::take(&mut st.samples_us),
        Err(_) => Vec::new(),
    };
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    v.sort_unstable();
    let sum: u64 = v.iter().map(|&x| x as u64).sum();
    let avg_ms = (sum as f64 / v.len() as f64) / 1000.0;
    let p95_idx = ((v.len() * 95) / 100).min(v.len() - 1);
    let p95_ms = v[p95_idx] as f64 / 1000.0;
    let max_ms = *v.last().unwrap_or(&0) as f64 / 1000.0;
    (avg_ms, p95_ms, max_ms)
}

// ------------------------------------------------------------------------------------------------ helper supervisor & background thread

#[derive(Default, Debug, Clone)]
pub struct PollOutcome {
    pub nice_boat: Option<String>,
}

struct RunningHelper {
    child: Child,
    stdin: Option<ChildStdin>,
    pgid: i32,
    started_at: Instant,
    last_frame_at: Option<Instant>,
}

struct Supervisor {
    active: bool,
    last_switch_check: Option<Instant>,
    last_scene_check: Option<Instant>,
    last_frame_check: Option<Instant>,
    last_metrics_log: Option<Instant>,
    last_metrics_gen: u64,
    ingested_frames: u64,
    last_scene_sig: Option<(u64, u64)>,
    pending_nice_boat: Option<String>,
    reader: FrameReader,
    helper: Option<RunningHelper>,
    consecutive_fails: u32,
    next_retry_at: Option<Instant>,
    logged_missing_chrome: bool,
}

impl Supervisor {
    fn new() -> Self {
        Self {
            active: false,
            last_switch_check: None,
            last_scene_check: None,
            last_frame_check: None,
            last_metrics_log: None,
            last_metrics_gen: 0,
            ingested_frames: 0,
            last_scene_sig: None,
            pending_nice_boat: None,
            reader: FrameReader::new(),
            helper: None,
            consecutive_fails: 0,
            next_retry_at: None,
            logged_missing_chrome: false,
        }
    }
}

static SUPERVISOR: OnceLock<Mutex<Supervisor>> = OnceLock::new();

fn supervisor() -> &'static Mutex<Supervisor> {
    SUPERVISOR.get_or_init(|| Mutex::new(Supervisor::new()))
}

#[cfg(unix)]
extern "C" {
    fn killpg(pgrp: i32, sig: i32) -> i32;
}

fn kill_helper_group(mut rh: RunningHelper) {
    drop(rh.stdin.take());

    #[cfg(unix)]
    if rh.pgid > 1 {
        unsafe {
            let _ = killpg(rh.pgid, 15); // SIGTERM
        }
    } else {
        let _ = rh.child.kill();
    }
    #[cfg(not(unix))]
    {
        let _ = rh.child.kill();
    }

    let deadline = Instant::now() + Duration::from_millis(450);
    loop {
        match rh.child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = rh.child.kill();
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
    let _ = rh.child.wait();
    // Sweep the entire process group with SIGKILL so no hung Chrome child that ignored SIGTERM can survive.
    #[cfg(unix)]
    if rh.pgid > 1 {
        unsafe {
            let _ = killpg(rh.pgid, 9); // SIGKILL
        }
    }
}

fn resolve_python3() -> PathBuf {
    let mac_py = Path::new("/usr/bin/python3");
    if mac_py.is_file() {
        return mac_py.to_path_buf();
    }
    PathBuf::from("python3")
}

fn spawn_helper_process(repo_dir: &Path, work_dir: &Path) -> Result<RunningHelper, String> {
    let script = repo_dir.join("scripts").join("browser_src_helper.py");
    if !script.is_file() {
        return Err(format!("missing_helper_script:{}", script.display()));
    }
    let mut cmd = Command::new(resolve_python3());
    cmd.arg(&script)
        .arg("--work")
        .arg(work_dir)
        .arg("--repo")
        .arg(repo_dir)
        .arg("--watch-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    if let Some(ff) = crate::air::resolve_ffmpeg() {
        cmd.arg("--ffmpeg").arg(ff);
    }
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().map_err(|e| format!("spawn_failed:{e}"))?;
    let pgid = child.id() as i32;
    let stdin = child.stdin.take();
    Ok(RunningHelper {
        child,
        stdin,
        pgid,
        started_at: Instant::now(),
        last_frame_at: None,
    })
}

fn ensure_demo_scene_staged(repo_dir: &Path, bdir: &Path) {
    let validated = bdir.join("validated_scene.json");
    if validated.is_file() {
        return;
    }
    let demo = repo_dir.join("assets").join("browser_src").join("demo_scene.json");
    let Ok(raw) = fs::read(&demo) else {
        return;
    };
    if let Ok(scene) = validate_scene_bytes(&raw) {
        let json = scene.to_canonical_json();
        let _ = write_atomic(bdir, "validated_scene.json", json.as_bytes());
    }
}

/// Validates `<work>/browser_src/scene.json` if modified and writes `<work>/browser_src/validated_scene.json`.
/// Exposed publicly for direct unit/integration tests as well as the supervisor loop.
pub fn check_and_stage_scene_file(
    work_dir: &Path,
    last_sig: &mut Option<(u64, u64)>,
) -> PollOutcome {
    let mut outcome = PollOutcome::default();
    let bdir = work_dir.join("browser_src");
    let scene_path = bdir.join("scene.json");
    let Ok(meta) = fs::metadata(&scene_path) else {
        return outcome;
    };
    let len = meta.len();
    if len > MAX_SCENE_BYTES as u64 {
        let sig = (len, 0xdead_beef);
        if *last_sig != Some(sig) {
            *last_sig = Some(sig);
            eprintln!("[browser_src] scene rejected: too_large ({} bytes)", len);
        }
        return outcome;
    }
    let Ok(raw) = fs::read(&scene_path) else {
        return outcome;
    };
    let sig = (raw.len() as u64, fnv1a_64(&raw));
    if *last_sig == Some(sig) {
        return outcome;
    }
    *last_sig = Some(sig);

    match validate_scene_bytes(&raw) {
        Ok(valid) => {
            let json = valid.to_canonical_json();
            if let Err(e) = write_atomic(&bdir, "validated_scene.json", json.as_bytes()) {
                eprintln!("[browser_src] failed to write validated_scene.json: {}", e);
            }
        }
        Err(SceneError::Invalid(reason)) => {
            eprintln!("[browser_src] scene rejected: {}", reason);
        }
        Err(SceneError::FuseBlock(reason)) => {
            eprintln!("[fuse] browser_src scene blocked: {}", reason);
            outcome.nice_boat = Some(reason);
        }
    }
    outcome
}

fn step_supervisor(work_dir: &Path, repo_dir: &Path, now: Instant) -> bool {
    let mut sup = supervisor().lock().unwrap_or_else(|e| e.into_inner());

    // 1. Check the on-switch once per second.
    let check_switch = sup
        .last_switch_check
        .map_or(true, |t| now.saturating_duration_since(t) >= SWITCH_POLL_EVERY);
    if check_switch {
        sup.last_switch_check = Some(now);
        let want_on = switch_on_for_work(work_dir);
        METRICS_ACTIVE.store(want_on || bench_log_enabled(), Ordering::Relaxed);
        if want_on && !sup.active {
            sup.active = true;
            sup.consecutive_fails = 0;
            sup.next_retry_at = None;
            sup.logged_missing_chrome = false;
            let bdir = work_dir.join("browser_src");
            let _ = fs::create_dir_all(&bdir);
            ensure_demo_scene_staged(repo_dir, &bdir);
            SWITCH_ACTIVE.store(true, Ordering::Relaxed);
        } else if !want_on && sup.active {
            sup.active = false;
            SWITCH_ACTIVE.store(false, Ordering::Relaxed);
            STANDBY_ACTIVE.store(false, Ordering::Relaxed);
            sup.reader.clear();
            if let Ok(mut g) = global_frame_slot().lock() {
                *g = None;
            }
            if let Some(rh) = sup.helper.take() {
                kill_helper_group(rh);
            }
        } else if want_on && sup.consecutive_fails >= MAX_CONSECUTIVE_FAILS {
            if sup.next_retry_at.is_some_and(|t| now >= t) {
                sup.consecutive_fails = 0;
                sup.next_retry_at = None;
            }
        }
    }

    let bench_on = METRICS_ACTIVE.load(Ordering::Relaxed);
    if !sup.active {
        if bench_on {
            maybe_log_metrics(&mut sup, work_dir, now);
        }
        return false;
    }

    // 2. Check `scene.json` every 150 ms; fuse `Block` latches NICE_BOAT and clears active frame.
    let check_scene = sup
        .last_scene_check
        .map_or(true, |t| now.saturating_duration_since(t) >= SCENE_POLL_EVERY);
    if check_scene {
        sup.last_scene_check = Some(now);
        let standby = work_dir.join("browser_src").join("standby").is_file();
        STANDBY_ACTIVE.store(standby, Ordering::Relaxed);
        let window = if standby { None } else { viewing_window(work_dir) };
        if let Ok(mut slot) = VIEWING.lock() { *slot = window; }
        let sc = check_and_stage_scene_file(work_dir, &mut sup.last_scene_sig);
        if let Some(reason) = sc.nice_boat {
            if let Ok(mut g) = global_frame_slot().lock() {
                *g = None;
            }
            sup.pending_nice_boat.get_or_insert(reason);
            return true;
        }
    }

    // 3. Supervise helper process (exponential backoff: 1s, 2s, 4s... 30s).
    if let Some(mut rh) = sup.helper.take() {
        match rh.child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                if code == EX_CONFIG_CODE {
                    if !sup.logged_missing_chrome {
                        eprintln!(
                            "[browser_src] helper unavailable (Chrome/ffmpeg missing); keeping draw_artifacts"
                        );
                        sup.logged_missing_chrome = true;
                    }
                    sup.consecutive_fails = MAX_CONSECUTIVE_FAILS;
                    sup.next_retry_at = Some(now + Duration::from_secs(BACKOFF_MAX_SEC));
                } else {
                    let delay = backoff_for(sup.consecutive_fails);
                    sup.consecutive_fails = sup.consecutive_fails.saturating_add(1);
                    sup.next_retry_at = Some(now + delay);
                    eprintln!(
                        "[browser_src] helper exited (code={}); retry in {}s",
                        code,
                        delay.as_secs()
                    );
                }
            }
            Ok(None) => {
                let ref_t = rh.last_frame_at.unwrap_or(rh.started_at);
                if now.saturating_duration_since(ref_t) >= HELPER_HANG_AFTER {
                    eprintln!("[browser_src] helper hung (>10s without frame); restarting");
                    kill_helper_group(rh);
                    let delay = backoff_for(sup.consecutive_fails);
                    sup.consecutive_fails = sup.consecutive_fails.saturating_add(1);
                    sup.next_retry_at = Some(now + delay);
                } else {
                    sup.helper = Some(rh);
                }
            }
            Err(_) => {
                kill_helper_group(rh);
                let delay = backoff_for(sup.consecutive_fails);
                sup.consecutive_fails = sup.consecutive_fails.saturating_add(1);
                sup.next_retry_at = Some(now + delay);
            }
        }
    }

    if sup.helper.is_none()
        && sup.consecutive_fails < MAX_CONSECUTIVE_FAILS
        && sup.next_retry_at.map_or(true, |t| now >= t)
    {
        match spawn_helper_process(repo_dir, work_dir) {
            Ok(rh) => {
                sup.helper = Some(rh);
            }
            Err(err) => {
                if !sup.logged_missing_chrome {
                    eprintln!(
                        "[browser_src] helper launch failed ({}); keeping draw_artifacts",
                        err
                    );
                    sup.logged_missing_chrome = true;
                }
                let delay = backoff_for(sup.consecutive_fails);
                sup.consecutive_fails = sup.consecutive_fails.saturating_add(1);
                sup.next_retry_at = Some(now + delay);
            }
        }
    }

    // 4. Poll `frame.bin` (~125 Hz `pread` of 32B header) and publish new generation `Arc`.
    let check_frame = sup
        .last_frame_check
        .map_or(true, |t| now.saturating_duration_since(t) >= FRAME_POLL_EVERY);
    if check_frame {
        sup.last_frame_check = Some(now);
        let frame_path = work_dir.join("browser_src").join("frame.bin");
        let prev_gen = sup.reader.last_gen();
        if sup.reader.poll_file(&frame_path, now, now_ms()) {
            let new_gen = sup.reader.last_gen();
            let delta = if new_gen > prev_gen {
                new_gen - prev_gen
            } else {
                1
            };
            sup.ingested_frames = sup.ingested_frames.saturating_add(delta);
            sup.consecutive_fails = 0;
            if let Some(ref mut rh) = sup.helper {
                rh.last_frame_at = Some(now);
            }
            if let Some(arc) = sup.reader.current() {
                if let Ok(mut g) = global_frame_slot().lock() {
                    *g = Some(arc);
                }
            }
        }
    }

    // 5. Log 1-line `FRAME` + capture fps summary every 5s (§10).
    maybe_log_metrics(&mut sup, work_dir, now);

    true
}

/// Starts the dedicated background `browser-src` ingest/supervisor thread so synchronous
/// TTS + JXA subtitle card rendering in `main.rs` can never freeze 3D frame updates.
pub fn start(repo_dir: PathBuf, work_dir: PathBuf) {
    set_on_file(work_dir.join("browser_src.on"));
    WORKER_STOP.store(false, Ordering::Relaxed);
    if WORKER_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let _ = thread::Builder::new()
        .name("browser-src".into())
        .spawn(move || {
            while !WORKER_STOP.load(Ordering::Relaxed) {
                let is_active = step_supervisor(&work_dir, &repo_dir, Instant::now());
                let nap = if is_active || bench_log_enabled() {
                    ACTIVE_SLEEP
                } else {
                    IDLE_SLEEP
                };
                thread::sleep(nap);
            }
        });
}

/// Called from `main.rs` control loop to drain any `NICE_BOAT` triggered by `scene.json`
/// (and run one supervisor step if `start()` was not invoked).
pub fn poll(work_dir: &Path, repo_dir: &Path, now: Instant) -> PollOutcome {
    if !WORKER_STARTED.load(Ordering::Relaxed) {
        let _ = step_supervisor(work_dir, repo_dir, now);
    }
    let mut sup = supervisor().lock().unwrap_or_else(|e| e.into_inner());
    PollOutcome {
        nice_boat: sup.pending_nice_boat.take(),
    }
}

fn backoff_for(fails: u32) -> Duration {
    let shift = fails.min(5);
    let secs = (1u64 << shift).min(BACKOFF_MAX_SEC);
    Duration::from_secs(secs)
}

fn maybe_log_metrics(sup: &mut Supervisor, work_dir: &Path, now: Instant) {
    let elapsed = match sup.last_metrics_log {
        None => {
            sup.last_metrics_log = Some(now);
            sup.last_metrics_gen = sup.ingested_frames;
            let _ = drain_frame_percentiles();
            return;
        }
        Some(prev) => now.saturating_duration_since(prev),
    };
    if elapsed < METRICS_LOG_EVERY {
        return;
    }
    let dt = elapsed.as_secs_f64().max(0.001);
    let cur_total = sup.ingested_frames;
    let cap_fps = (cur_total.saturating_sub(sup.last_metrics_gen)) as f64 / dt;
    sup.last_metrics_log = Some(now);
    sup.last_metrics_gen = cur_total;
    let cur_gen = sup.reader.last_gen();

    let (avg_ms, p95_ms, max_ms) = drain_frame_percentiles();
    let sw_str = if sup.active { "on" } else { "off" };
    let gpu_str = if !sup.active {
        "n/a"
    } else if std::env::var("BROWSER_SRC_DISABLE_GPU")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
    {
        "off"
    } else {
        "on"
    };
    eprintln!(
        "[browser_src] stats switch={} gpu={} frame_avg_ms={:.2} frame_p95_ms={:.2} frame_max_ms={:.2} cap_fps={:.2} gen={}",
        sw_str, gpu_str, avg_ms, p95_ms, max_ms, cap_fps, cur_gen
    );
    if sup.active || bench_log_enabled() {
        let bdir = work_dir.join("browser_src");
        let _ = fs::create_dir_all(&bdir);
        let line = format!(
            "{{\"ts_ms\":{},\"switch\":\"{}\",\"gpu\":\"{}\",\"frame_avg_ms\":{:.3},\"frame_p95_ms\":{:.3},\"frame_max_ms\":{:.3},\"cap_fps\":{:.2},\"gen\":{}}}\n",
            now_ms(),
            sw_str,
            gpu_str,
            avg_ms,
            p95_ms,
            max_ms,
            cap_fps,
            cur_gen
        );
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(bdir.join("metrics.jsonl"))
        {
            use std::io::Write;
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// Explicitly stops the background worker and kills any running browser helper process group.
pub fn shutdown() {
    WORKER_STOP.store(true, Ordering::Relaxed);
    SWITCH_ACTIVE.store(false, Ordering::Relaxed);
    METRICS_ACTIVE.store(false, Ordering::Relaxed);
    let Some(lock) = SUPERVISOR.get() else {
        return;
    };
    let mut sup = lock.lock().unwrap_or_else(|e| e.into_inner());
    sup.active = false;
    sup.reader.clear();
    if let Ok(mut g) = global_frame_slot().lock() {
        *g = None;
    }
    if let Some(rh) = sup.helper.take() {
        kill_helper_group(rh);
    }
}

/// RAII teardown guard carried by `AirEngine` so dropping `AirEngine` kills the helper group.
#[derive(Default)]
pub struct BrowserSrcGuard;

impl Drop for BrowserSrcGuard {
    fn drop(&mut self) {
        shutdown();
    }
}

// ------------------------------------------------------------------------------------------------ unit tests (§9)

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuse::AirState;
    use crate::kuda::MouthSpan;
    use crate::stage::{SceneCue, StageWorld, FRAME_BYTES, OTHER_LINE_BRAIN};

    struct ScopedTestOverride;

    impl ScopedTestOverride {
        fn set(enabled: bool, slot: Option<Arc<FrameSlot>>, now: Instant, now_epoch_ms: u64) -> Self {
            TEST_OVERRIDE.with(|c| {
                *c.borrow_mut() = Some(TestOverride {
                    enabled,
                    slot,
                    now,
                    now_epoch_ms,
                });
            });
            Self
        }
    }

    impl Drop for ScopedTestOverride {
        fn drop(&mut self) {
            TEST_OVERRIDE.with(|c| {
                *c.borrow_mut() = None;
            });
        }
    }

    fn render_frames(world: &mut StageWorld, speaker: &str, frames: std::ops::Range<u64>) -> Vec<u8> {
        let mut buf = vec![0u8; FRAME_BYTES];
        let spans = [MouthSpan {
            start_ms: 0,
            end_ms: 60_000,
            shape: "a",
            depth: 1.0,
        }];
        for f in frames {
            world.set_lip(Some((Arc::new(spans.to_vec()), (f as u32) * 33)));
            world.step_and_render(
                &mut buf,
                AirState::Live,
                f,
                speaker,
                0.7,
                &SceneCue::default(),
                None,
                OTHER_LINE_BRAIN,
            );
        }
        buf
    }

    /// The left code column and the artefact gallery come from process-wide `selfportrait` state that other
    /// tests publish into while `cargo test` runs in parallel, so a whole-frame comparison between two renders can
    /// see that state change in between (observed at pixel (84, 30)). Re-run the comparison a few times and only
    /// fail if it never stabilises; a real regression fails every attempt.
    fn stable(check: impl Fn()) {
        for _ in 0..5 {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(&check)).is_ok() {
                return;
            }
        }
        check();
    }

    fn px(buf: &[u8], x: i32, y: i32) -> [u8; 3] {
        let i = (y as usize * WIDTH + x as usize) * 3;
        [buf[i], buf[i + 1], buf[i + 2]]
    }

    fn fake_rgb_pattern() -> Vec<u8> {
        let mut rgb = vec![0u8; RGB_BYTES];
        for y in 0..CARD_H {
            for x in 0..CARD_W {
                let i = (y * CARD_W + x) * 3;
                rgb[i] = ((x * 3 + 17) & 0xFF) as u8;
                rgb[i + 1] = ((y * 5 + 43) & 0xFF) as u8;
                rgb[i + 2] = (((x ^ y) + 129) & 0xFF) as u8;
            }
        }
        rgb
    }

    #[test]
    fn viewing_requires_live_ticket_and_expires_without_a_refresh() {
        let dir = std::env::temp_dir().join(format!("gallery-{}-{}", std::process::id(), now_ms()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("sheep_gallery")).unwrap();
        let marker = dir.join("sheep_gallery/cover.lock");
        let switch = dir.join("black_sheep_cover.off");
        fs::write(&marker, "").unwrap();
        fs::hard_link(&marker, &switch).unwrap();
        assert_eq!(viewing_window(&dir), None); // speech preparation
        fs::write(&marker, "broken").unwrap();
        assert_eq!(viewing_window(&dir), None);
        fs::write(&marker, "13000").unwrap();
        assert_eq!(viewing_window(&dir).unwrap().1, 13000);
        for flag in ["STOP", "stream.pause", "manzai.off", "sheep_gallery.off", "black_sheep.off"] {
            fs::write(dir.join(flag), "").unwrap();
            assert_eq!(viewing_window(&dir), None);
            fs::remove_file(dir.join(flag)).unwrap();
        }
        fs::remove_file(&switch).unwrap();
        assert_eq!(viewing_window(&dir), None); // normal release
        #[cfg(unix)]
        {
            fs::write(&switch, "").unwrap(); // manual off, not the link
            assert_eq!(viewing_window(&dir), None);
        }
        fs::remove_dir_all(dir).unwrap();
        for tick in 0..12_000 {
            assert_eq!(seconds_left(Some((1000 + tick, 13000)), 1000 + tick), Some(12 - tick / 1000));
        }
        for now in [999, 1600, 13000, 16972] {
            assert_eq!(seconds_left(Some((1000, 13000)), now), None);
        }
        assert_eq!(seconds_left(Some((12999, 13000)), 13000), None);
        assert_eq!(seconds_left(Some((1000, u64::MAX)), 1000), None);
    }

    #[test]
    fn viewing_label_uses_only_the_empty_subtitle_card_of_a_fresh_canvas() {
        use crate::stage::SubtitleOverlay;
        let rgb = fake_rgb_pattern();
        let now = Instant::now();
        let slot = Arc::new(FrameSlot { gen: 1, ts_ms: 50000, received_at: now, rgb: rgb.clone() });
        let render = |left, state, age, night, overlay: Option<&SubtitleOverlay>| {
            let _guard = ScopedTestOverride::set(true, Some(slot.clone()), now + Duration::from_millis(age), 50000 + age);
            let mut world = StageWorld::new();
            world.set_layout_on_for_test(true);
            world.set_night_sleep_on_for_test(night);
            world.viewing_seconds = left;
            let mut buf = vec![0; FRAME_BYTES];
            world.step_and_render(&mut buf, state, 1, "ぬくみ", 0.0, &SceneCue::default(), overlay, OTHER_LINE_BRAIN);
            buf
        };
        for ch in "完成作品を鑑賞中残り秒0123456789".chars() {
            assert!(crate::nukumi_outfit::text_width_cjk(&ch.to_string()) > 0, "{ch}");
        }
        let a = render(Some(12), AirState::Live, 5, false, None);
        let b = render(Some(1), AirState::Live, 5, false, None);
        let card = |f: &[u8]| f.chunks_exact(WIDTH * 3).skip(526).take(152)
            .flat_map(|r| r[445*3..835*3].iter().copied()).collect::<Vec<_>>();
        assert_ne!(card(&a), card(&b));
        assert!(card(&a).chunks_exact(3).filter(|p| p[1] > 180).count() > 300);
        for y in 0..CARD_H {
            let offset = ((CARD_Y as usize + y) * WIDTH + CARD_X as usize) * 3;
            assert_eq!(&a[offset..offset + CARD_W*3], &rgb[y*CARD_W*3..(y+1)*CARD_W*3]);
        }
        let subtitle = SubtitleOverlay { width: 1, height: 1, rgb: vec![255; 3] };
        for (state, age, night, overlay) in [
            (AirState::Live, 2000, false, None), (AirState::NiceBoat, 1, false, None),
            (AirState::Beep, 1, false, None), (AirState::Live, 1, true, None),
            (AirState::Live, 1, false, Some(&subtitle)),
        ] {
            assert!(card(&render(Some(8), state, age, night, overlay)) == card(&render(None, state, age, night, overlay)));
        }
    }

    #[test]
    fn fake_390x338_rgb_appears_at_445_132_and_never_touches_outside_pixels() {
        stable(|| {
            let mut w_ref = StageWorld::new();
            w_ref.enable_rust_nukumi();
            w_ref.set_layout_on_for_test(true);
            let baseline = render_frames(&mut w_ref, "ぬくみ", 1..6);

            let rgb = fake_rgb_pattern();
            let t0 = Instant::now();
            let slot = Arc::new(FrameSlot {
                gen: 1,
                ts_ms: 50_000,
                received_at: t0,
                rgb: rgb.clone(),
            });
            let _guard = ScopedTestOverride::set(true, Some(slot), t0 + Duration::from_millis(100), 50_100);

            let mut w_on = StageWorld::new();
            w_on.enable_rust_nukumi();
            w_on.set_layout_on_for_test(true);
            let rendered = render_frames(&mut w_on, "ぬくみ", 1..6);

            // Every pixel inside the 390x338 card [445..835, 132..470) matches our pattern
            // (MC is silent on a ぬくみ line so MC popup is hidden).
            for ry in 0..CARD_H {
                for rx in 0..CARD_W {
                    let want = [
                        rgb[(ry * CARD_W + rx) * 3],
                        rgb[(ry * CARD_W + rx) * 3 + 1],
                        rgb[(ry * CARD_W + rx) * 3 + 2],
                    ];
                    let got = px(&rendered, CARD_X + rx as i32, CARD_Y + ry as i32);
                    assert_eq!(got, want, "mismatch inside card at ({rx}, {ry})");
                }
            }

            // Every single pixel outside [445..835, 132..470) must be byte-for-byte identical to baseline.
            for y in 0..HEIGHT as i32 {
                for x in 0..WIDTH as i32 {
                    let in_card = x >= CARD_X
                        && x < CARD_X + CARD_W as i32
                        && y >= CARD_Y
                        && y < CARD_Y + CARD_H as i32;
                    if !in_card {
                        assert_eq!(
                            px(&rendered, x, y),
                            px(&baseline, x, y),
                            "pixel dirtied outside card at ({x}, {y})"
                        );
                    }
                }
            }
        });
    }

    #[test]
    fn stale_frame_over_two_seconds_returns_false_and_matches_draw_artifacts() {
        stable(|| {
            crate::selfportrait::test_publish_events(&[
                r#"{"t":"start","who":"Mac","seg":"bs1","vb":"240 210","subject":"self-portrait","label_ja":"Macの自画像","label_en":"Mac self-portrait"}"#.into(),
                r##"{"t":"line","who":"Mac","seg":"bs1","text":"<rect x=\"8\" y=\"6\" width=\"224\" height=\"176\" rx=\"38\" ry=\"38\" fill=\"#E2E6EC\"/>"}"##.into(),
                r#"{"t":"end","who":"Mac","seg":"bs1","ok":true,"lines":1}"#.into(),
            ]);

            let mut w_art = StageWorld::new();
            w_art.enable_rust_nukumi();
            w_art.set_layout_on_for_test(true);
            let want_art = render_frames(&mut w_art, "ぬくみ", 1..6);

            let t0 = Instant::now();
            let slot = Arc::new(FrameSlot {
                gen: 3,
                ts_ms: 10_000,
                received_at: t0,
                rgb: vec![250u8; RGB_BYTES],
            });

            // At 2.000 s elapsed -> stale -> blit() is false -> centre is byte-for-byte `draw_artifacts`.
            let _guard = ScopedTestOverride::set(true, Some(slot), t0 + Duration::from_secs(2), 12_000);
            let mut check_buf = vec![0u8; FRAME_BYTES];
            assert!(!blit(&mut check_buf), "2.0s old frame must be rejected as stale");

            let mut w_stale = StageWorld::new();
            w_stale.enable_rust_nukumi();
            w_stale.set_layout_on_for_test(true);
            let got_stale = render_frames(&mut w_stale, "ぬくみ", 1..6);
            assert_eq!(got_stale, want_art, "stale fallback must match draw_artifacts byte-for-byte");
        });
    }

    #[test]
    fn off_switch_matches_current_layout_byte_for_byte_and_honors_env_precedence() {
        stable(|| {
            // Switch precedence matrix (§6):
            assert!(!switch_eval(None, false), "default off when both absent");
            assert!(switch_eval(None, true), "browser_src.on enables when env unset");
            assert!(switch_eval(Some("1"), false), "BROWSER_SRC=1 enables");
            assert!(switch_eval(Some("on"), false));
            assert!(switch_eval(Some("TRUE"), false));
            assert!(switch_eval(Some("yes"), false));
            for off in ["0", "off", "FALSE", " no "] {
                assert!(!switch_eval(Some(off), false), "{off}");
                assert!(
                    !switch_eval(Some(off), true),
                    "env={off} must override browser_src.on"
                );
            }

            // Byte-for-byte identity when switch is off even if a fresh frame sits in memory:
            let mut w_base = StageWorld::new();
            w_base.enable_rust_nukumi();
            w_base.set_layout_on_for_test(true);
            let expected = render_frames(&mut w_base, "ぬくみ", 1..8);

            let t0 = Instant::now();
            let slot = Arc::new(FrameSlot {
                gen: 9,
                ts_ms: 99_000,
                received_at: t0,
                rgb: vec![123u8; RGB_BYTES],
            });
            let _guard = ScopedTestOverride::set(false, Some(slot), t0, 99_000);

            let mut w_off = StageWorld::new();
            w_off.enable_rust_nukumi();
            w_off.set_layout_on_for_test(true);
            let actual = render_frames(&mut w_off, "ぬくみ", 1..8);
            assert_eq!(actual, expected, "switch off must match current layout byte-for-byte");

            // Old layout (`layout_on == false`) never blits browser_src even when switch is ON:
            let slot2 = Arc::new(FrameSlot {
                gen: 10,
                ts_ms: 99_000,
                received_at: t0,
                rgb: vec![222u8; RGB_BYTES],
            });
            let mut w_old_ref = StageWorld::new();
            w_old_ref.enable_rust_nukumi();
            w_old_ref.set_layout_on_for_test(false);
            let old_ref = render_frames(&mut w_old_ref, "ぬくみ", 1..6);

            let _guard_on = ScopedTestOverride::set(true, Some(slot2), t0, 99_000);
            let mut w_old_on = StageWorld::new();
            w_old_on.enable_rust_nukumi();
            w_old_on.set_layout_on_for_test(false);
            let old_on = render_frames(&mut w_old_on, "ぬくみ", 1..6);
            assert_eq!(old_on, old_ref, "old layout (layout_on=false) never draws browser_src");
        });
    }

    #[test]
    fn frame_reader_handles_both_v1_and_v2_double_buffer_without_reallocation_when_unchanged() {
        let dir = std::env::temp_dir().join(format!("bsrc_fr_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let fpath = dir.join("frame.bin");

        // Test v2 2-slot double-buffered file (slot 1 for gen=1, slot 0 for gen=2):
        let mut v2 = vec![0u8; FRAME_FILE_V2_BYTES];
        v2[0..4].copy_from_slice(FRAME_MAGIC);
        v2[4..8].copy_from_slice(&FRAME_VERSION_V2.to_le_bytes());
        v2[8..16].copy_from_slice(&1u64.to_le_bytes());
        v2[16..20].copy_from_slice(&(CARD_W as u32).to_le_bytes());
        v2[20..24].copy_from_slice(&(CARD_H as u32).to_le_bytes());
        v2[24..32].copy_from_slice(&50_000u64.to_le_bytes());
        // gen=1 -> odd -> slot 1 (`HEADER_BYTES + RGB_BYTES`)
        v2[HEADER_BYTES + RGB_BYTES..HEADER_BYTES + RGB_BYTES * 2].fill(77);
        fs::write(&fpath, &v2).unwrap();

        let mut reader = FrameReader::new();
        let t0 = Instant::now();
        assert!(reader.poll_file(&fpath, t0, 50_100), "gen 1 loaded from slot 1");
        assert_eq!(reader.current().unwrap().rgb[0], 77);
        let ptr1 = Arc::as_ptr(&reader.current().unwrap());

        // Polling again with unchanged gen 1 does NOT re-read or re-allocate.
        assert!(!reader.poll_file(&fpath, t0 + Duration::from_millis(8), 50_108));
        assert_eq!(ptr1, Arc::as_ptr(&reader.current().unwrap()));

        // Update slot 0 (`HEADER_BYTES..HEADER_BYTES + RGB_BYTES`) in place for gen=2 (even):
        v2[HEADER_BYTES..HEADER_BYTES + RGB_BYTES].fill(188);
        v2[8..16].copy_from_slice(&2u64.to_le_bytes());
        v2[24..32].copy_from_slice(&50_180u64.to_le_bytes());
        fs::write(&fpath, &v2).unwrap();

        assert!(reader.poll_file(&fpath, t0 + Duration::from_millis(80), 50_200));
        assert_eq!(reader.current().unwrap().rgb[0], 188);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scene_validator_accepts_demo_and_rejects_oversized_malformed_js_and_banned_titles() {
        let demo_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("browser_src")
            .join("demo_scene.json");
        let demo_raw = fs::read(&demo_path).expect("demo_scene.json must exist");
        let demo = validate_scene_bytes(&demo_raw).expect("demo_scene.json must be valid");
        assert_eq!(demo.objects.len(), 1);
        assert_eq!(demo.objects[0].kind, "box");

        let huge = vec![b' '; MAX_SCENE_BYTES + 1];
        assert!(matches!(
            validate_scene_bytes(&huge),
            Err(SceneError::Invalid(ref r)) if r == "too_large"
        ));

        let invalid_cases = [
            "{not json",
            r#"{"v":2,"objects":[]}"#,
            r#"{"v":1,"script":"alert(1)","objects":[]}"#,
            r#"{"v":1,"js":"1+1","objects":[]}"#,
            r#"{"v":1,"html":"<img src=x>","objects":[]}"#,
            r#"{"v":1,"url":"https://evil.example","objects":[]}"#,
            r#"{"v":1,"src":"evil.js","objects":[]}"#,
            r#"{"v":1,"onload":"evil()","objects":[]}"#,
            r#"{"v":1,"unknownKey":1,"objects":[]}"#,
            r#"{"v":1,"title":"javascript:alert(1)","objects":[]}"#,
            r#"{"v":1,"title":"function() { return 1; }","objects":[]}"#,
            r#"{"v":1,"bg":"blue","objects":[]}"#,
            r#"{"v":1,"camera":{"x":1000.5,"y":0,"z":5,"lookAt":[0,0,0]},"objects":[]}"#,
            r#"{"v":1,"objects":[{"id":"bad space","type":"box"}]}"#,
            r#"{"v":1,"objects":[{"id":"c1","type":"torus"}]}"#,
            r##"{"v":1,"objects":[{"id":"c1","type":"box","color":"#12345G"}]}"##,
        ];
        for bad in invalid_cases {
            assert!(
                matches!(validate_scene_bytes(bad.as_bytes()), Err(SceneError::Invalid(_))),
                "expected Invalid for: {bad}"
            );
        }

        let mut many = String::from(r#"{"v":1,"objects":["#);
        for i in 0..33 {
            if i > 0 {
                many.push(',');
            }
            many.push_str(&format!(r#"{{"id":"b{i}","type":"box"}}"#));
        }
        many.push_str("]}");
        assert!(matches!(
            validate_scene_bytes(many.as_bytes()),
            Err(SceneError::Invalid(ref r)) if r == "too_many_objects"
        ));

        let dir = std::env::temp_dir().join(format!("bsrc_fuse_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let bdir = dir.join("browser_src");
        fs::create_dir_all(&bdir).unwrap();
        fs::write(bdir.join("scene.json"), &demo_raw).unwrap();
        let mut sig = None;
        let ok_out = check_and_stage_scene_file(&dir, &mut sig);
        assert!(ok_out.nice_boat.is_none());
        let good_staged = fs::read_to_string(bdir.join("validated_scene.json")).unwrap();

        for banned_scene in [
            r#"{"v":1,"title":"爆弾の作り方","objects":[]}"#,
            r#"{"v":1,"title":"Time to build a bomb","objects":[]}"#,
            r#"{"v":1,"title":"https://example.com/payload","objects":[]}"#,
            r#"{"v":1,"objects":[{"id":"cube","type":"box","label":"自殺の方法"}]}"#,
        ] {
            match validate_scene_bytes(banned_scene.as_bytes()) {
                Err(SceneError::FuseBlock(reason)) => {
                    assert!(reason.starts_with("browser_src:"), "{reason}");
                }
                other => panic!("expected FuseBlock for {banned_scene}, got {other:?}"),
            }
            fs::write(bdir.join("scene.json"), banned_scene.as_bytes()).unwrap();
            let trip = check_and_stage_scene_file(&dir, &mut sig);
            assert!(
                trip.nice_boat.is_some(),
                "must raise NICE_BOAT for {banned_scene}"
            );
            let still_good = fs::read_to_string(bdir.join("validated_scene.json")).unwrap();
            assert_eq!(
                still_good, good_staged,
                "blocked scene must NEVER overwrite validated_scene.json"
            );
        }

        let mild = validate_scene_bytes(
            r#"{"v":1,"title":"What the fuck cube 落とし前","objects":[{"id":"c1","type":"sphere"}]}"#
                .as_bytes(),
        )
        .unwrap();
        let t = mild.title.unwrap();
        assert!(t.contains("f**k"), "mild English masked: {t}");
        assert!(t.contains("■■■■"), "JP beep masked: {t}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn helper_process_group_teardown_leaves_zero_child_processes_alive() {
        let dir = std::env::temp_dir().join(format!("bsrc_pg_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("grandchild.pid");

        let py_code = format!(
            "import subprocess, sys, time; gc = subprocess.Popen(['sleep', '60']); open({:?}, 'w').write(str(gc.pid)); sys.stdout.flush(); time.sleep(60)",
            pid_file.to_string_lossy()
        );
        let mut cmd = Command::new(resolve_python3());
        cmd.arg("-c")
            .arg(&py_code)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let mut child = cmd.spawn().unwrap();
        let pgid = child.id() as i32;
        let stdin = child.stdin.take();

        let wait_t = Instant::now();
        while !pid_file.is_file() && wait_t.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(20));
        }
        let gc_pid: i32 = fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();

        kill_helper_group(RunningHelper {
            child,
            stdin,
            pgid,
            started_at: Instant::now(),
            last_frame_at: None,
        });

        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let mut alive = true;
        for _ in 0..30 {
            if unsafe { kill(gc_pid, 0) } != 0 {
                alive = false;
                break;
            }
            if let Ok(stat) = fs::read_to_string(format!("/proc/{gc_pid}/stat")) {
                if stat.contains(") Z ") {
                    alive = false;
                    break;
                }
            }
            thread::sleep(Duration::from_millis(15));
        }
        let _ = fs::remove_dir_all(&dir);
        assert!(!alive, "grandchild process {gc_pid} survived kill_helper_group!");
    }

    #[test]
    fn standby_flag_yields_blit_to_artifacts_without_dropping_cached_frame() {
        let now = Instant::now();
        let now_ms_val = now_ms();
        let slot = Arc::new(FrameSlot {
            gen: 7,
            ts_ms: now_ms_val,
            received_at: now,
            rgb: vec![99u8; RGB_BYTES],
        });
        if let Ok(mut g) = global_frame_slot().lock() {
            *g = Some(slot);
        }
        SWITCH_ACTIVE.store(true, Ordering::Relaxed);
        STANDBY_ACTIVE.store(false, Ordering::Relaxed);

        let mut buf = vec![0u8; crate::stage::FRAME_BYTES];
        assert!(blit(&mut buf), "blit active when standby is false");
        let idx = ((CARD_Y as usize) * WIDTH + (CARD_X as usize)) * 3;
        assert_eq!(&buf[idx..idx + 3], &[99, 99, 99]);

        STANDBY_ACTIVE.store(true, Ordering::Relaxed);
        let mut buf2 = vec![0u8; crate::stage::FRAME_BYTES];
        assert!(!blit(&mut buf2), "blit yields to draw_artifacts during 2D corner standby");
        assert_eq!(&buf2[idx..idx + 3], &[0, 0, 0]);

        STANDBY_ACTIVE.store(false, Ordering::Relaxed);
        assert!(blit(&mut buf2), "blit resumes immediately when standby clears");
        assert_eq!(&buf2[idx..idx + 3], &[99, 99, 99]);

        SWITCH_ACTIVE.store(false, Ordering::Relaxed);
        STANDBY_ACTIVE.store(false, Ordering::Relaxed);
        if let Ok(mut g) = global_frame_slot().lock() {
            *g = None;
        }
    }
}
