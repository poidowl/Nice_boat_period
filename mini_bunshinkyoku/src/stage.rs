//! Safe blank `1280x720 @ 30fps` RGB24 broadcast canvas + Rust-fixed checkpoint overlays.
//!
//! * Hot-reloads `<work>/canvas.json` (whitelisted primitives only: `bg`, `rect`, `circle`,
//!   `ellipse`, `line`; `<= 64 KiB`, `<= 256` shapes; optional `role` + `mouth_scale` lip-sync).
//! * Falls back cleanly to a solid standby canvas (`STANDBY_BG`) when `canvas.json` is missing,
//!   empty, oversized, or malformed — never panics and never executes external code.
//! * Always draws Rust-fixed, un-overridable checkpoint overlays AFTER the canvas:
//!   - Top-left `LIVE` / `BEEP` status badge
//!   - Bottom subtitle card (`SubtitleOverlay` black-keyed P6 PPM from `render_sub_pgm.py`)
//!   - Full-screen `AirState::NiceBoat` evacuation screen covering 100% of the frame.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use crate::fuse::AirState;
use crate::kuda::MouthSpan;
use crate::roles::{role_of, Role};

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const FPS: u32 = 30;
pub const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;

/// Contract limits from `PROJECT.md` § Interface Contracts #2.
pub const MAX_CANVAS_BYTES: usize = 65_536; // 64 KiB
pub const MAX_SHAPES: usize = 256;
pub const STANDBY_BG: [u8; 3] = [18, 24, 38];

/// Throttle filesystem metadata polls to ~5 Hz (every 6 frames @ 30 fps = 200 ms).
const CANVAS_POLL_INTERVAL_FRAMES: u64 = 6;
const MAX_JSON_DEPTH: usize = 16;
const MAX_COORD: f64 = 100_000.0;
const MAX_RADIUS: i32 = 4096;
const MAX_LINE_THICKNESS: i32 = 32;

static DEFAULT_CANVAS_PATH: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Configure the default `<work>/canvas.json` path used by [`StageWorld::new`].
pub fn set_canvas_path(path: PathBuf) {
    if let Ok(mut slot) = DEFAULT_CANVAS_PATH.write() {
        *slot = Some(path);
    }
}

#[derive(Clone, Default, Debug)]
pub struct SubtitleOverlay {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>, // P6 RGB on (0,0,0) black key
}

impl SubtitleOverlay {
    /// Load binary P6 PPM or P5 PGM (`maxv == 255`) into an RGB black-key buffer.
    pub fn from_pnm_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 11 || data[0] != b'P' || (data[1] != b'6' && data[1] != b'5') {
            return None;
        }
        let is_rgb = data[1] == b'6';
        let mut idx = 2usize;
        let mut nums = [0usize; 3];
        for slot in &mut nums {
            while idx < data.len() {
                if data[idx] == b'#' {
                    while idx < data.len() && data[idx] != b'\n' {
                        idx += 1;
                    }
                } else if data[idx].is_ascii_whitespace() {
                    idx += 1;
                } else {
                    break;
                }
            }
            let start = idx;
            while idx < data.len() && data[idx].is_ascii_digit() {
                idx += 1;
            }
            if start == idx {
                return None;
            }
            *slot = std::str::from_utf8(&data[start..idx]).ok()?.parse().ok()?;
        }
        if idx < data.len() && data[idx].is_ascii_whitespace() {
            idx += 1;
        }
        let (w, h, maxv) = (nums[0], nums[1], nums[2]);
        if w == 0 || h == 0 || maxv != 255 {
            return None;
        }
        let body = &data[idx..];
        let rgb = if is_rgb {
            let need = w.checked_mul(h)?.checked_mul(3)?;
            if body.len() < need {
                return None;
            }
            body[..need].to_vec()
        } else {
            let need = w.checked_mul(h)?;
            if body.len() < need {
                return None;
            }
            let out_len = need.checked_mul(3)?;
            let mut out = Vec::with_capacity(out_len);
            for &g in &body[..need] {
                out.extend_from_slice(&[g, g, g]);
            }
            out
        };
        Some(Self {
            width: w,
            height: h,
            rgb,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CanvasScene {
    pub bg: [u8; 3],
    pub shapes: Vec<CanvasShape>,
}

impl Default for CanvasScene {
    fn default() -> Self {
        Self {
            bg: STANDBY_BG,
            shapes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CanvasShape {
    Rect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: [u8; 3],
        role: Option<Role>,
        mouth_scale: f32,
    },
    Circle {
        cx: i32,
        cy: i32,
        r: i32,
        color: [u8; 3],
        role: Option<Role>,
        mouth_scale: f32,
    },
    Ellipse {
        cx: i32,
        cy: i32,
        rx: i32,
        ry: i32,
        color: [u8; 3],
        role: Option<Role>,
        mouth_scale: f32,
    },
    Line {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        thickness: i32,
        color: [u8; 3],
    },
}

// ---------------------------------------------------------------------------
// Hand-rolled recursive-descent JSON parser (0 external crates)
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum JsonValue {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<JsonValue>),
    Obj(Vec<(String, JsonValue)>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Option<JsonValue> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonValue::Str),
            b't' => self.parse_literal(b"true", JsonValue::Bool),
            b'f' => self.parse_literal(b"false", JsonValue::Bool),
            b'n' => self.parse_literal(b"null", JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonValue::Num),
            _ => None,
        }
    }

    fn parse_literal(&mut self, lit: &[u8], val: JsonValue) -> Option<JsonValue> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(val)
        } else {
            None
        }
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let slice = &self.bytes[self.pos..self.pos + 4];
        if !slice.iter().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let s = std::str::from_utf8(slice).ok()?;
        let val = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b < 0x20 {
                return None;
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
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
                        let hi = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&hi) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return None;
                            }
                            self.pos += 2;
                            let lo = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&lo) {
                                return None;
                            }
                            let cp = 0x10000
                                + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                            out.push(char::from_u32(cp)?);
                        } else if (0xDC00..=0xDFFF).contains(&hi) {
                            return None;
                        } else {
                            out.push(char::from_u32(hi as u32)?);
                        }
                    }
                    _ => return None,
                }
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos];
                    if c == b'"' || c == b'\\' || c < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                out.push_str(chunk);
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return None; // leading zero rejected
                }
            }
            b'1'..=b'9' => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let n = s.parse::<f64>().ok()?;
        if n.is_finite() {
            Some(n)
        } else {
            None
        }
    }

    fn parse_array(&mut self, depth: usize) -> Option<JsonValue> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonValue::Arr(items));
        }
        loop {
            let val = self.parse_value(depth)?;
            items.push(val);
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b']' => {
                    self.pos += 1;
                    return Some(JsonValue::Arr(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<JsonValue> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonValue::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    return Some(JsonValue::Obj(entries));
                }
                _ => return None,
            }
        }
    }
}

fn parse_json_root(bytes: &[u8]) -> Option<JsonValue> {
    if bytes.is_empty() || bytes.len() > MAX_CANVAS_BYTES {
        return None;
    }
    let mut parser = JsonParser::new(bytes);
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos == bytes.len() {
        Some(val)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Strict canvas.json schema validation
// ---------------------------------------------------------------------------

fn obj_get<'a>(entries: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn parse_rgb(val: &JsonValue) -> Option<[u8; 3]> {
    let JsonValue::Arr(items) = val else {
        return None;
    };
    if items.len() != 3 {
        return None;
    }
    let mut out = [0u8; 3];
    for (slot, item) in out.iter_mut().zip(items.iter()) {
        let JsonValue::Num(n) = item else {
            return None;
        };
        if !n.is_finite() || !(0.0..=255.0).contains(n) || n.fract() != 0.0 {
            return None;
        }
        *slot = *n as u8;
    }
    Some(out)
}

fn req_i32(entries: &[(String, JsonValue)], key: &str) -> Option<i32> {
    let JsonValue::Num(n) = obj_get(entries, key)? else {
        return None;
    };
    if !n.is_finite() || n.abs() > MAX_COORD {
        return None;
    }
    Some(n.round() as i32)
}

fn req_nonneg_i32(entries: &[(String, JsonValue)], key: &str) -> Option<i32> {
    let v = req_i32(entries, key)?;
    if v < 0 {
        None
    } else {
        Some(v)
    }
}

fn req_rgb(entries: &[(String, JsonValue)], key: &str) -> Option<[u8; 3]> {
    parse_rgb(obj_get(entries, key)?)
}

fn opt_role(entries: &[(String, JsonValue)]) -> Result<Option<Role>, ()> {
    match obj_get(entries, "role") {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Str(s)) => match s.as_str() {
            "maru3" => Ok(Some(Role::Maru3)),
            "robo" => Ok(Some(Role::Robo)),
            "mc" => Ok(Some(Role::Mc)),
            _ => Err(()),
        },
        _ => Err(()),
    }
}

fn opt_mouth_scale(entries: &[(String, JsonValue)]) -> Result<f32, ()> {
    match obj_get(entries, "mouth_scale") {
        None | Some(JsonValue::Null) => Ok(0.0),
        Some(JsonValue::Num(n)) if n.is_finite() && *n >= 0.0 && *n <= 2.0 => Ok(*n as f32),
        _ => Err(()),
    }
}

fn parse_shape(val: &JsonValue) -> Option<CanvasShape> {
    let JsonValue::Obj(entries) = val else {
        return None;
    };
    let JsonValue::Str(kind) = obj_get(entries, "kind")? else {
        return None;
    };
    match kind.as_str() {
        "rect" => {
            let x = req_i32(entries, "x")?;
            let y = req_i32(entries, "y")?;
            let w = req_nonneg_i32(entries, "w")?;
            let h = req_nonneg_i32(entries, "h")?;
            let color = req_rgb(entries, "color")?;
            let role = opt_role(entries).ok()?;
            let mouth_scale = opt_mouth_scale(entries).ok()?;
            Some(CanvasShape::Rect {
                x,
                y,
                w,
                h,
                color,
                role,
                mouth_scale,
            })
        }
        "circle" => {
            let cx = req_i32(entries, "cx")?;
            let cy = req_i32(entries, "cy")?;
            let r = req_nonneg_i32(entries, "r")?;
            if r > MAX_RADIUS {
                return None;
            }
            let color = req_rgb(entries, "color")?;
            let role = opt_role(entries).ok()?;
            let mouth_scale = opt_mouth_scale(entries).ok()?;
            Some(CanvasShape::Circle {
                cx,
                cy,
                r,
                color,
                role,
                mouth_scale,
            })
        }
        "ellipse" => {
            let cx = req_i32(entries, "cx")?;
            let cy = req_i32(entries, "cy")?;
            let rx = req_nonneg_i32(entries, "rx")?;
            let ry = req_nonneg_i32(entries, "ry")?;
            if rx > MAX_RADIUS || ry > MAX_RADIUS {
                return None;
            }
            let color = req_rgb(entries, "color")?;
            let role = opt_role(entries).ok()?;
            let mouth_scale = opt_mouth_scale(entries).ok()?;
            Some(CanvasShape::Ellipse {
                cx,
                cy,
                rx,
                ry,
                color,
                role,
                mouth_scale,
            })
        }
        "line" => {
            let x1 = req_i32(entries, "x1")?;
            let y1 = req_i32(entries, "y1")?;
            let x2 = req_i32(entries, "x2")?;
            let y2 = req_i32(entries, "y2")?;
            let thickness = match obj_get(entries, "thickness") {
                None | Some(JsonValue::Null) => 1,
                Some(JsonValue::Num(n)) if n.is_finite() && n.abs() <= MAX_COORD => {
                    let t = n.round() as i32;
                    if !(1..=MAX_LINE_THICKNESS).contains(&t) {
                        return None;
                    }
                    t
                }
                _ => return None,
            };
            let color = req_rgb(entries, "color")?;
            Some(CanvasShape::Line {
                x1,
                y1,
                x2,
                y2,
                thickness,
                color,
            })
        }
        _ => None,
    }
}

/// Strictly parse and validate a `<work>/canvas.json` payload.
/// Returns `None` on size overflow (`> 64 KiB`), shape overflow (`> 256`), malformed JSON,
/// unknown shape kinds, or invalid field values.
pub fn parse_canvas_json(bytes: &[u8]) -> Option<CanvasScene> {
    let root = parse_json_root(bytes)?;
    let JsonValue::Obj(entries) = root else {
        return None;
    };
    let bg_val = obj_get(&entries, "bg");
    let shapes_val = obj_get(&entries, "shapes");
    if bg_val.is_none() && shapes_val.is_none() {
        return None;
    }
    let bg = match bg_val {
        Some(v) => parse_rgb(v)?,
        None => STANDBY_BG,
    };
    let shapes = match shapes_val {
        None => Vec::new(),
        Some(JsonValue::Arr(items)) => {
            if items.len() > MAX_SHAPES {
                return None;
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(parse_shape(item)?);
            }
            out
        }
        Some(_) => return None,
    };
    Some(CanvasScene { bg, shapes })
}

// ---------------------------------------------------------------------------
// StageWorld: hot-reloadable safe blank canvas + Rust checkpoint overlays
// ---------------------------------------------------------------------------

#[cfg(unix)]
type FileStamp = (Option<SystemTime>, u64, u64, u64);
#[cfg(not(unix))]
type FileStamp = (Option<SystemTime>, u64);

pub struct StageWorld {
    canvas_path: Option<PathBuf>,
    last_stamp: Option<FileStamp>,
    scene: CanvasScene,
    prev_subsample: Vec<u8>,
    pub last_motion_pct: f32,
    lip: Option<(Arc<Vec<MouthSpan>>, u32)>,
}

impl Default for StageWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl StageWorld {
    /// Uses global [`set_canvas_path`] if configured, otherwise standby-only canvas.
    pub fn new() -> Self {
        let canvas_path = DEFAULT_CANVAS_PATH
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        Self::from_optional_canvas_path(canvas_path)
    }

    /// Explicit per-instance canvas path (used by `air.rs` and isolated unit tests).
    pub fn with_canvas_path(path: PathBuf) -> Self {
        Self::from_optional_canvas_path(Some(path))
    }

    fn from_optional_canvas_path(canvas_path: Option<PathBuf>) -> Self {
        let mut world = Self {
            canvas_path,
            last_stamp: None,
            scene: CanvasScene::default(),
            prev_subsample: Vec::new(),
            last_motion_pct: 0.0,
            lip: None,
        };
        world.reload_canvas_now();
        world
    }

    /// Mouth timeline of the clip on air this frame (`None` between lines).
    pub fn set_lip(&mut self, lip: Option<(Arc<Vec<MouthSpan>>, u32)>) {
        self.lip = lip;
    }

    fn maybe_reload_canvas(&mut self, frame_idx: u64) {
        if frame_idx != 0 && frame_idx % CANVAS_POLL_INTERVAL_FRAMES != 0 {
            return;
        }
        self.reload_canvas_now();
    }

    /// Force an immediate reload check of `canvas.json`.
    pub fn reload_canvas_now(&mut self) {
        let Some(path) = self.canvas_path.as_deref() else {
            return;
        };
        let Ok(file) = fs::File::open(path) else {
            self.last_stamp = None;
            self.scene = CanvasScene::default();
            return;
        };
        let Ok(meta) = file.metadata() else {
            self.last_stamp = None;
            self.scene = CanvasScene::default();
            return;
        };
        let len = meta.len();
        #[cfg(unix)]
        let stamp: FileStamp = {
            use std::os::unix::fs::MetadataExt;
            (meta.modified().ok(), len, meta.dev(), meta.ino())
        };
        #[cfg(not(unix))]
        let stamp: FileStamp = (meta.modified().ok(), len);
        if self.last_stamp.as_ref() == Some(&stamp) {
            return;
        }
        self.last_stamp = Some(stamp);
        if len == 0 || len > MAX_CANVAS_BYTES as u64 {
            self.scene = CanvasScene::default();
            return;
        }
        let mut bytes = Vec::with_capacity((len as usize).min(MAX_CANVAS_BYTES));
        match file.take((MAX_CANVAS_BYTES + 1) as u64).read_to_end(&mut bytes) {
            Ok(_) if !bytes.is_empty() && bytes.len() <= MAX_CANVAS_BYTES => {
                self.scene = parse_canvas_json(&bytes).unwrap_or_default();
            }
            _ => {
                self.scene = CanvasScene::default();
            }
        }
    }

    fn effective_mouth_open(&self, mouth_open: f32) -> f32 {
        let rms = if mouth_open.is_finite() {
            mouth_open.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let span_open = self
            .lip
            .as_ref()
            .and_then(|(spans, t_ms)| {
                spans
                    .iter()
                    .find(|s| s.start_ms <= *t_ms && *t_ms < s.end_ms)
                    .map(|s| {
                        let base = match s.shape {
                            "a" => 1.0,
                            "o" => 0.85,
                            "e" => 0.75,
                            "i" => 0.55,
                            "u" => 0.45,
                            "n" | "-" => 0.05,
                            _ => 0.35,
                        };
                        base * s.depth.clamp(0.0, 1.0)
                    })
            })
            .unwrap_or(0.0);
        rms.max(span_open)
    }

    /// Render one `1280x720` RGB24 frame (`buf.len() >= FRAME_BYTES`).
    pub fn step_and_render(
        &mut self,
        buf: &mut [u8],
        state: AirState,
        frame_idx: u64,
        active_speaker: &str,
        mouth_open: f32,
        overlay: Option<&SubtitleOverlay>,
    ) {
        if buf.len() < FRAME_BYTES {
            return;
        }
        // 1. Un-overridable full-screen NICE_BOAT evacuation screen (takes priority over everything).
        if state == AirState::NiceBoat {
            render_nice_boat(buf, frame_idx);
            self.update_motion_metric(buf);
            return;
        }

        // 2. Canvas pass (safe whitelisted primitives from `<work>/canvas.json`).
        self.maybe_reload_canvas(frame_idx);
        fill_bg(buf, self.scene.bg);
        let active_role = role_of(active_speaker.trim());
        let open = self.effective_mouth_open(mouth_open);
        render_canvas_shapes(buf, &self.scene.shapes, active_role, open);

        // 3. Rust-fixed top-left status badge (`LIVE` / `BEEP`).
        draw_status_badge(buf, state);

        // 4. Rust-fixed bottom subtitle card (`render_sub_pgm.py` compatible).
        draw_subtitle_card(buf, state, overlay);

        // 5. Visual motion telemetry.
        self.update_motion_metric(buf);
    }

    fn update_motion_metric(&mut self, buf: &[u8]) {
        let step = 64 * 3;
        let n_samples = buf.len() / step;
        if self.prev_subsample.len() != n_samples {
            self.prev_subsample.resize(n_samples, 0);
            for (i, slot) in self.prev_subsample.iter_mut().enumerate() {
                let idx = i * step;
                *slot = ((buf[idx] as u16 + buf[idx + 1] as u16 + buf[idx + 2] as u16) / 3) as u8;
            }
            self.last_motion_pct = 0.0;
            return;
        }
        let mut changed = 0usize;
        for (i, slot) in self.prev_subsample.iter_mut().enumerate() {
            let idx = i * step;
            let luma = ((buf[idx] as u16 + buf[idx + 1] as u16 + buf[idx + 2] as u16) / 3) as u8;
            if slot.abs_diff(luma) >= 6 {
                changed += 1;
            }
            *slot = luma;
        }
        self.last_motion_pct = (changed as f32 * 100.0) / (n_samples.max(1) as f32);
    }
}

/// Stateless one-shot render helper (uses standby canvas + checkpoint overlays).
pub fn render_frame(
    buf: &mut [u8],
    state: AirState,
    frame_idx: u64,
    active_speaker: &str,
    mouth_open: f32,
    overlay: Option<&SubtitleOverlay>,
) {
    let mut world = StageWorld::from_optional_canvas_path(None);
    world.step_and_render(buf, state, frame_idx, active_speaker, mouth_open, overlay);
}

// ---------------------------------------------------------------------------
// Overflow-safe, bounds-checked RGB24 rasterizers
// ---------------------------------------------------------------------------

fn fill_bg(buf: &mut [u8], color: [u8; 3]) {
    for px in buf[..FRAME_BYTES].chunks_exact_mut(3) {
        px.copy_from_slice(&color);
    }
}

#[inline]
fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 || alpha == 0 {
        return;
    }
    let idx = (y as usize * WIDTH + x as usize) * 3;
    if alpha == 255 {
        buf[idx] = c[0];
        buf[idx + 1] = c[1];
        buf[idx + 2] = c[2];
    } else {
        let a = alpha as u16;
        let inv = 255 - a;
        buf[idx] = ((buf[idx] as u16 * inv + c[0] as u16 * a) / 255) as u8;
        buf[idx + 1] = ((buf[idx + 1] as u16 * inv + c[1] as u16 * a) / 255) as u8;
        buf[idx + 2] = ((buf[idx + 2] as u16 * inv + c[2] as u16 * a) / 255) as u8;
    }
}

fn fill_rect(buf: &mut [u8], x: i32, y: i32, w: i32, h: i32, c: [u8; 3], alpha: u8) {
    if w <= 0 || h <= 0 || alpha == 0 {
        return;
    }
    let xs = x.max(0);
    let ys = y.max(0);
    let xe = x.saturating_add(w).min(WIDTH as i32);
    let ye = y.saturating_add(h).min(HEIGHT as i32);
    if xs >= xe || ys >= ye {
        return;
    }
    for py in ys..ye {
        for px in xs..xe {
            blend_px(buf, px, py, c, alpha);
        }
    }
}

fn fill_circle(buf: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 3], alpha: u8) {
    if r <= 0 || alpha == 0 {
        return;
    }
    let r = r.min(MAX_RADIUS);
    let xs = cx.saturating_sub(r).max(0);
    let xe = cx.saturating_add(r).min(WIDTH as i32 - 1);
    let ys = cy.saturating_sub(r).max(0);
    let ye = cy.saturating_add(r).min(HEIGHT as i32 - 1);
    if xs > xe || ys > ye {
        return;
    }
    let r2 = (r as i64) * (r as i64);
    for py in ys..=ye {
        let dy = (py - cy) as i64;
        let dy2 = dy * dy;
        for px in xs..=xe {
            let dx = (px - cx) as i64;
            if dx * dx + dy2 <= r2 {
                blend_px(buf, px, py, c, alpha);
            }
        }
    }
}

fn fill_ellipse(buf: &mut [u8], cx: i32, cy: i32, rx: i32, ry: i32, c: [u8; 3], alpha: u8) {
    if rx <= 0 || ry <= 0 || alpha == 0 {
        return;
    }
    let rx = rx.min(MAX_RADIUS);
    let ry = ry.min(MAX_RADIUS);
    let xs = cx.saturating_sub(rx).max(0);
    let xe = cx.saturating_add(rx).min(WIDTH as i32 - 1);
    let ys = cy.saturating_sub(ry).max(0);
    let ye = cy.saturating_add(ry).min(HEIGHT as i32 - 1);
    if xs > xe || ys > ye {
        return;
    }
    let rx2 = (rx as i64) * (rx as i64);
    let ry2 = (ry as i64) * (ry as i64);
    let rhs = rx2 * ry2;
    for py in ys..=ye {
        let dy = (py - cy) as i64;
        let dy2_rx2 = dy * dy * rx2;
        for px in xs..=xe {
            let dx = (px - cx) as i64;
            if dx * dx * ry2 + dy2_rx2 <= rhs {
                blend_px(buf, px, py, c, alpha);
            }
        }
    }
}

/// Liang-Barsky parametric segment clipping to `[xmin, xmax] x [ymin, ymax]`.
fn clip_segment(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    xmin: f64,
    ymin: f64,
    xmax: f64,
    ymax: f64,
) -> Option<(f64, f64, f64, f64)> {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let checks = [
        (-dx, x1 - xmin),
        (dx, xmax - x1),
        (-dy, y1 - ymin),
        (dy, ymax - y1),
    ];
    for (p, q) in checks {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return None;
                }
                if t > t0 {
                    t0 = t;
                }
            } else {
                if t < t0 {
                    return None;
                }
                if t < t1 {
                    t1 = t;
                }
            }
        }
    }
    Some((x1 + t0 * dx, y1 + t0 * dy, x1 + t1 * dx, y1 + t1 * dy))
}

fn draw_line(buf: &mut [u8], x1: i32, y1: i32, x2: i32, y2: i32, thickness: i32, c: [u8; 3]) {
    let t = thickness.clamp(1, MAX_LINE_THICKNESS);
    let pad = t as f64;
    let Some((cx1, cy1, cx2, cy2)) = clip_segment(
        x1 as f64,
        y1 as f64,
        x2 as f64,
        y2 as f64,
        -pad,
        -pad,
        WIDTH as f64 + pad,
        HEIGHT as f64 + pad,
    ) else {
        return;
    };

    if t == 1 {
        let steps = (cx2 - cx1).abs().max((cy2 - cy1).abs()).ceil() as i32;
        let steps = steps.clamp(0, (WIDTH + HEIGHT) as i32 + 4);
        if steps == 0 {
            blend_px(buf, cx1.round() as i32, cy1.round() as i32, c, 255);
            return;
        }
        let inv = 1.0 / (steps as f64);
        for i in 0..=steps {
            let u = (i as f64) * inv;
            let x = (cx1 + (cx2 - cx1) * u).round() as i32;
            let y = (cy1 + (cy2 - cy1) * u).round() as i32;
            blend_px(buf, x, y, c, 255);
        }
        return;
    }

    // Order endpoints so ay <= by for tight scanline interval clipping.
    let (ax, ay, bx, by) = if cy1 <= cy2 {
        (cx1, cy1, cx2, cy2)
    } else {
        (cx2, cy2, cx1, cy1)
    };
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let r = (t as f64) * 0.5;
    if len2 < 1e-6 {
        fill_circle(buf, ax.round() as i32, ay.round() as i32, t / 2, c, 255);
        return;
    }

    let inv_len2 = 1.0 / len2;
    let r2 = r * r;
    let y_min = ((ay - r).floor() as i32).max(0);
    let y_max = ((by + r).ceil() as i32).min(HEIGHT as i32 - 1);
    if y_min > y_max {
        return;
    }

    let horiz = dy < 1e-6;
    let x_min_all = (ax.min(bx) - r).floor() as i32;
    let x_max_all = (ax.max(bx) + r).ceil() as i32;

    for y in y_min..=y_max {
        let yf = y as f64;
        let (x_lo, x_hi) = if horiz {
            (x_min_all.max(0), x_max_all.min(WIDTH as i32 - 1))
        } else {
            let u0 = ((yf - r - ay) / dy).clamp(0.0, 1.0);
            let u1 = ((yf + r - ay) / dy).clamp(0.0, 1.0);
            let xa = ax + u0 * dx;
            let xb = ax + u1 * dx;
            (
                ((xa.min(xb) - r).floor() as i32).max(0),
                ((xa.max(xb) + r).ceil() as i32).min(WIDTH as i32 - 1),
            )
        };
        if x_lo > x_hi {
            continue;
        }
        let py = yf - ay;
        let row_off = (y as usize) * WIDTH * 3;
        for x in x_lo..=x_hi {
            let px = (x as f64) - ax;
            let u = ((px * dx + py * dy) * inv_len2).clamp(0.0, 1.0);
            let ex = px - u * dx;
            let ey = py - u * dy;
            if ex * ex + ey * ey <= r2 {
                let idx = row_off + (x as usize) * 3;
                buf[idx] = c[0];
                buf[idx + 1] = c[1];
                buf[idx + 2] = c[2];
            }
        }
    }
}

fn render_canvas_shapes(
    buf: &mut [u8],
    shapes: &[CanvasShape],
    active_role: Role,
    mouth_open: f32,
) {
    for shape in shapes {
        match *shape {
            CanvasShape::Rect {
                x,
                y,
                w,
                h,
                color,
                role,
                mouth_scale,
            } => {
                let factor = if role == Some(active_role) && mouth_scale > 0.0 {
                    1.0 + mouth_open * mouth_scale.clamp(0.0, 2.0)
                } else {
                    1.0
                };
                let h_eff = ((h as f32) * factor).round().max(0.0) as i32;
                let y_eff = y.saturating_sub((h_eff - h) / 2);
                fill_rect(buf, x, y_eff, w, h_eff, color, 255);
            }
            CanvasShape::Circle {
                cx,
                cy,
                r,
                color,
                role,
                mouth_scale,
            } => {
                let factor = if role == Some(active_role) && mouth_scale > 0.0 {
                    1.0 + mouth_open * mouth_scale.clamp(0.0, 2.0)
                } else {
                    1.0
                };
                let r_eff = ((r as f32) * factor).round().clamp(0.0, MAX_RADIUS as f32) as i32;
                fill_circle(buf, cx, cy, r_eff, color, 255);
            }
            CanvasShape::Ellipse {
                cx,
                cy,
                rx,
                ry,
                color,
                role,
                mouth_scale,
            } => {
                let factor = if role == Some(active_role) && mouth_scale > 0.0 {
                    1.0 + mouth_open * mouth_scale.clamp(0.0, 2.0)
                } else {
                    1.0
                };
                let ry_eff = ((ry as f32) * factor).round().clamp(0.0, MAX_RADIUS as f32) as i32;
                fill_ellipse(buf, cx, cy, rx, ry_eff, color, 255);
            }
            CanvasShape::Line {
                x1,
                y1,
                x2,
                y2,
                thickness,
                color,
            } => {
                draw_line(buf, x1, y1, x2, y2, thickness, color);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rust-fixed checkpoint overlays: badge, subtitle card, NICE_BOAT
// ---------------------------------------------------------------------------

fn draw_status_badge(buf: &mut [u8], state: AirState) {
    let (badge_bg, badge_txt) = match state {
        AirState::Beep => ([217, 119, 6], "BEEP"),
        AirState::Live | AirState::NiceBoat => ([220, 38, 38], "LIVE"),
    };
    fill_rect(buf, 20, 18, 88, 32, badge_bg, 240);
    draw_ascii(buf, 36, 26, 2, badge_txt, [255, 255, 255]);
}

fn draw_subtitle_card(buf: &mut [u8], state: AirState, overlay: Option<&SubtitleOverlay>) {
    let card_w = 406i32;
    let card_x = (WIDTH as i32 - card_w) / 2; // 437
    let card_y = 526i32;
    let card_h = 152i32;
    fill_rect(buf, card_x, card_y, card_w, card_h, [12, 16, 28], 232);
    let accent = if state == AirState::Beep {
        [251, 191, 36]
    } else {
        [56, 189, 248]
    };
    fill_rect(buf, card_x, card_y, 8, card_h, accent, 255);
    if let Some(ov) = overlay {
        let max_h = ov.height.min(148);
        let max_w = ov.width.min((card_w - 8) as usize);
        for oy in 0..max_h {
            for ox in 0..max_w {
                let s = (oy * ov.width + ox) * 3;
                if s + 2 >= ov.rgb.len() {
                    break;
                }
                let (r, g, b) = (ov.rgb[s], ov.rgb[s + 1], ov.rgb[s + 2]);
                let a = r.max(g).max(b);
                if a > 8 {
                    blend_px(buf, card_x + 8 + ox as i32, 528 + oy as i32, [r, g, b], a);
                }
            }
        }
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        _ => [0; 7],
    }
}

pub(crate) fn draw_ascii(buf: &mut [u8], x0: i32, y0: i32, scale: i32, text: &str, c: [u8; 3]) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    fill_rect(
                        buf,
                        cx + (rx as i32) * scale,
                        y0 + (ry as i32) * scale,
                        scale,
                        scale,
                        c,
                        255,
                    );
                }
            }
        }
        cx += 6 * scale;
    }
}

fn render_nice_boat(buf: &mut [u8], frame_idx: u64) {
    let t = (frame_idx as f32) / (FPS as f32);
    let horizon = 420usize;
    for y in 0..HEIGHT {
        let row = y * WIDTH * 3;
        if y < horizon {
            let fy = (y as f32) / (horizon as f32);
            let c = [
                (135.0 + 78.0 * fy) as u8,
                (186.0 + 44.0 * fy) as u8,
                (232.0 + 16.0 * fy) as u8,
            ];
            for x in 0..WIDTH {
                let p = row + x * 3;
                buf[p] = c[0];
                buf[p + 1] = c[1];
                buf[p + 2] = c[2];
            }
        } else {
            let dy = (y - horizon) as f32 / ((HEIGHT - horizon) as f32);
            for x in 0..WIDTH {
                let wave = ((x as f32 * 0.035) + t * 2.4 + dy * 9.0).sin() * 10.0;
                let p = row + x * 3;
                buf[p] = (28.0 + 18.0 * (1.0 - dy) + wave).clamp(15.0, 95.0) as u8;
                buf[p + 1] = (98.0 + 46.0 * (1.0 - dy) + wave).clamp(60.0, 175.0) as u8;
                buf[p + 2] = (156.0 + 52.0 * (1.0 - dy) + wave).clamp(110.0, 230.0) as u8;
            }
        }
    }
    for x in 0..WIDTH as i32 {
        let h1 = 48 + (((x as f32) * 0.006).sin() * 26.0) as i32;
        fill_rect(buf, x, (horizon as i32) - h1, 1, h1, [92, 126, 152], 210);
    }
    let bx = 520 + ((t * 14.0) as i32 % 240);
    let by = (horizon as i32) - 6 + ((t * 2.2).sin() * 5.0) as i32;
    for dy in 0..28 {
        let half = 78 - dy;
        fill_rect(buf, bx - half, by + dy, half * 2, 1, [242, 244, 248], 255);
    }
    fill_rect(buf, bx - 74, by + 6, 148, 5, [185, 56, 48], 255);
    fill_rect(buf, bx - 3, by - 142, 6, 142, [215, 220, 228], 255);
    for sy in 0..124 {
        let w = (sy * 68) / 124;
        fill_rect(buf, bx + 5, by - 136 + sy, w, 1, [252, 253, 255], 245);
        let lw = (sy * 46) / 124;
        fill_rect(buf, bx - 5 - lw, by - 126 + sy, lw, 1, [244, 247, 252], 235);
    }
    fill_rect(buf, 48, 42, 290, 54, [15, 23, 42], 190);
    draw_ascii(buf, 68, 55, 4, "NICE BOAT.", [255, 255, 255]);
    draw_ascii(buf, 52, 668, 2, "BUNSHINKYOKU STANDBY", [226, 232, 240]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_canvas_path(tag: &str) -> PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "mini_stage_test_{}_{}_{}.json",
            tag,
            std::process::id(),
            seq
        ))
    }

    fn px(buf: &[u8], x: usize, y: usize) -> [u8; 3] {
        let idx = (y * WIDTH + x) * 3;
        [buf[idx], buf[idx + 1], buf[idx + 2]]
    }

    #[test]
    fn pnm_subtitle_overlay_parses_p6_and_p5_and_rejects_invalid() {
        let mut p6 = b"P6\n# comment\n2 1\n255\n".to_vec();
        p6.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        let ov = SubtitleOverlay::from_pnm_bytes(&p6).expect("valid P6");
        assert_eq!(ov.width, 2);
        assert_eq!(ov.height, 1);
        assert_eq!(ov.rgb, vec![10, 20, 30, 40, 50, 60]);

        let mut p5 = b"P5\n2 1\n255\n".to_vec();
        p5.extend_from_slice(&[12, 200]);
        let ov5 = SubtitleOverlay::from_pnm_bytes(&p5).expect("valid P5");
        assert_eq!(ov5.rgb, vec![12, 12, 12, 200, 200, 200]);

        assert!(SubtitleOverlay::from_pnm_bytes(b"P6\n2 1\n255\n123").is_none());
        assert!(SubtitleOverlay::from_pnm_bytes(b"P6\n2 1\n65535\n123456").is_none());
        assert!(SubtitleOverlay::from_pnm_bytes(b"P3\n1 1\n255\n0 0 0").is_none());
        assert!(SubtitleOverlay::from_pnm_bytes(b"P6\n0 1\n255\n").is_none());
    }

    #[test]
    fn canvas_json_renders_all_four_primitives() {
        let path = temp_canvas_path("four_prims");
        let json = r#"{
            "bg": [10, 20, 30],
            "shapes": [
                {"kind": "rect", "x": 150, "y": 100, "w": 80, "h": 60, "color": [200, 10, 20]},
                {"kind": "circle", "cx": 400, "cy": 200, "r": 40, "color": [10, 210, 30]},
                {"kind": "ellipse", "cx": 650, "cy": 200, "rx": 50, "ry": 25, "color": [20, 30, 220]},
                {"kind": "line", "x1": 900, "y1": 100, "x2": 900, "y2": 300, "thickness": 3, "color": [240, 230, 40]}
            ]
        }"#;
        fs::write(&path, json).unwrap();

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);

        assert_eq!(px(&buf, 1100, 100), [10, 20, 30]); // bg
        assert_eq!(px(&buf, 180, 120), [200, 10, 20]); // rect
        assert_eq!(px(&buf, 400, 200), [10, 210, 30]); // circle
        assert_eq!(px(&buf, 650, 200), [20, 30, 220]); // ellipse
        assert_eq!(px(&buf, 900, 200), [240, 230, 40]); // line

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn canvas_json_lipsync_modulates_matching_role_only() {
        let path = temp_canvas_path("lipsync");
        let json = r#"{
            "bg": [10, 10, 10],
            "shapes": [
                {"kind": "ellipse", "cx": 300, "cy": 250, "rx": 20, "ry": 10, "color": [220, 50, 60], "role": "maru3", "mouth_scale": 1.5},
                {"kind": "rect", "x": 600, "y": 240, "w": 40, "h": 20, "color": [50, 220, 60], "role": "robo", "mouth_scale": 1.0},
                {"kind": "circle", "cx": 900, "cy": 250, "r": 10, "color": [60, 80, 220], "role": "mc", "mouth_scale": 1.0}
            ]
        }"#;
        fs::write(&path, json).unwrap();

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut closed = vec![0u8; FRAME_BYTES];
        let mut open = vec![0u8; FRAME_BYTES];

        // "Mac" maps to Role::Maru3
        world.step_and_render(&mut closed, AirState::Live, 0, "Mac", 0.0, None);
        world.step_and_render(&mut open, AirState::Live, 1, "Mac", 1.0, None);

        // At cy + ry + 5 = 265: closed is bg, open (ry_eff = 25) is mouth color
        assert_eq!(px(&closed, 300, 265), [10, 10, 10]);
        assert_eq!(px(&open, 300, 265), [220, 50, 60]);

        // Robo rect (y=240..260) and MC circle (cy=250, r=10) remain unmodulated
        assert_eq!(px(&open, 620, 265), [10, 10, 10]);
        assert_eq!(px(&open, 900, 265), [10, 10, 10]);

        // MouthSpan timeline drives modulation even when RMS mouth_open == 0.0
        let spans = Arc::new(vec![MouthSpan {
            start_ms: 0,
            end_ms: 200,
            shape: "a",
            depth: 1.0,
        }]);
        let mut span_buf = vec![0u8; FRAME_BYTES];
        world.set_lip(Some((spans, 50)));
        world.step_and_render(&mut span_buf, AirState::Live, 2, "Mac", 0.0, None);
        assert_eq!(px(&span_buf, 300, 265), [220, 50, 60]);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn canvas_json_rejects_more_than_256_shapes() {
        let make = |n: usize| -> String {
            let shapes: Vec<&str> = (0..n)
                .map(|_| r#"{"kind":"rect","x":10,"y":10,"w":2,"h":2,"color":[1,2,3]}"#)
                .collect();
            format!(r#"{{"bg":[1,2,3],"shapes":[{}]}}"#, shapes.join(","))
        };
        let ok = parse_canvas_json(make(MAX_SHAPES).as_bytes()).expect("256 shapes valid");
        assert_eq!(ok.shapes.len(), MAX_SHAPES);

        let too_many = make(MAX_SHAPES + 1);
        assert!(parse_canvas_json(too_many.as_bytes()).is_none());

        let path = temp_canvas_path("too_many");
        fs::write(&path, too_many).unwrap();
        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);
        assert_eq!(px(&buf, 1000, 200), STANDBY_BG);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn canvas_json_rejects_oversized_file_over_64kb() {
        let path = temp_canvas_path("oversized");
        let base = r#"{"bg":[255,0,0],"shapes":[]}"#;
        let mut bytes = base.as_bytes().to_vec();
        bytes.resize(MAX_CANVAS_BYTES + 1, b' ');
        fs::write(&path, &bytes).unwrap();

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);
        assert_eq!(px(&buf, 1000, 200), STANDBY_BG);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn canvas_json_fallbacks_on_missing_empty_malformed_and_invalid_values() {
        // Missing file -> STANDBY_BG
        let missing = temp_canvas_path("missing");
        let _ = fs::remove_file(&missing);
        let mut world = StageWorld::with_canvas_path(missing);
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);
        assert_eq!(px(&buf, 1000, 200), STANDBY_BG);

        // Invalid payloads
        let bad_cases = [
            "",
            "{}",
            r#"{"foo":1}"#,
            "{bad",
            r#"{"bg":[1,2,3]}[]"#,
            &format!("{}{}", "[".repeat(32), "]".repeat(32)),
            r#"{"bg":[256,0,0]}"#,
            r#"{"bg":[-1,0,0]}"#,
            r#"{"bg":[12.5,0,0]}"#,
            r#"{"shapes":[{"kind":"polygon","x":0,"y":0,"color":[1,2,3]}]}"#,
            r#"{"shapes":[{"kind":"script","code":"import os"}]}"#,
            r#"{"shapes":[{"kind":"rect","x":0,"y":0,"w":-5,"h":10,"color":[1,2,3]}]}"#,
            r#"{"shapes":[{"kind":"circle","cx":0,"cy":0,"r":-1,"color":[1,2,3]}]}"#,
            r#"{"shapes":[{"kind":"ellipse","cx":0,"cy":0,"rx":-2,"ry":5,"color":[1,2,3]}]}"#,
            r#"{"shapes":[{"kind":"line","x1":0,"y1":0,"x2":10,"y2":10,"thickness":0,"color":[1,2,3]}]}"#,
            r#"{"shapes":[{"kind":"rect","x":0,"y":0,"w":5,"h":5,"color":[1,2,3],"role":"hacker"}]}"#,
            r#"{"shapes":[{"kind":"rect","x":0,"y":0,"w":5,"h":5,"color":[1,2,3],"mouth_scale":-0.5}]}"#,
        ];
        for case in bad_cases {
            assert!(
                parse_canvas_json(case.as_bytes()).is_none(),
                "expected rejection for: {case}"
            );
        }
    }

    #[test]
    fn canvas_json_hot_reloads_on_file_update() {
        let path = temp_canvas_path("hot_reload");
        let tmp = path.with_extension("tmp");
        fs::write(&path, r#"{"bg":[10,20,30],"shapes":[]}"#).unwrap();

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);
        assert_eq!(px(&buf, 1000, 200), [10, 20, 30]);

        // Atomic replace with different length so stamp changes even within same mtime tick
        fs::write(&tmp, r#"{"bg":[80,90,100],"shapes":[]}   "#).unwrap();
        fs::rename(&tmp, &path).unwrap();
        world.step_and_render(&mut buf, AirState::Live, CANVAS_POLL_INTERVAL_FRAMES, "", 0.0, None);
        assert_eq!(px(&buf, 1000, 200), [80, 90, 100]);

        // Delete file -> clean standby fallback
        fs::remove_file(&path).unwrap();
        world.step_and_render(
            &mut buf,
            AirState::Live,
            CANVAS_POLL_INTERVAL_FRAMES * 2,
            "",
            0.0,
            None,
        );
        assert_eq!(px(&buf, 1000, 200), STANDBY_BG);
    }

    #[test]
    fn rust_checkpoint_badge_live_and_beep_cannot_be_overridden() {
        let path = temp_canvas_path("badge");
        let json = r#"{
            "bg": [0, 255, 0],
            "shapes": [
                {"kind": "rect", "x": 0, "y": 0, "w": 1280, "h": 720, "color": [0, 255, 0]}
            ]
        }"#;
        fs::write(&path, json).unwrap();

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];

        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, None);
        let [r, g, _b] = px(&buf, 22, 20);
        assert!(r > 180 && g < 80, "expected red LIVE badge, got [{r},{g}]");
        let mut white_glyph_px = 0usize;
        for y in 26..40 {
            for x in 36..84 {
                if px(&buf, x, y) == [255, 255, 255] {
                    white_glyph_px += 1;
                }
            }
        }
        assert!(white_glyph_px > 20, "expected white LIVE glyph pixels");

        world.step_and_render(&mut buf, AirState::Beep, 1, "", 0.0, None);
        let [br, bg, bb] = px(&buf, 22, 20);
        assert!(
            br > 180 && bg > 100 && bb < 50,
            "expected amber BEEP badge, got [{br},{bg},{bb}]"
        );

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn rust_checkpoint_subtitle_card_overlays_canvas() {
        let path = temp_canvas_path("subtitle");
        let json = r#"{
            "bg": [255, 255, 255],
            "shapes": [
                {"kind": "rect", "x": 0, "y": 0, "w": 1280, "h": 720, "color": [255, 255, 255]}
            ]
        }"#;
        fs::write(&path, json).unwrap();

        let mut rgb = vec![0u8; 386 * 148 * 3];
        for y in 20..30 {
            for x in 20..40 {
                let s = (y * 386 + x) * 3;
                rgb[s] = 255;
                rgb[s + 1] = 0;
                rgb[s + 2] = 255;
            }
        }
        let ov = SubtitleOverlay {
            width: 386,
            height: 148,
            rgb,
        };

        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "", 0.0, Some(&ov));

        let card_x = (WIDTH - 406) / 2; // 437
        let backing = px(&buf, card_x + 20, 540);
        assert!(
            backing[0] < 60 && backing[1] < 60 && backing[2] < 70,
            "expected dark subtitle backing, got {backing:?}"
        );
        assert_eq!(px(&buf, card_x + 2, 540), [56, 189, 248]); // accent stripe
        let keyed = px(&buf, card_x + 8 + 25, 528 + 25);
        assert_eq!(keyed, [255, 0, 255]); // black-keyed magenta subtitle pixel

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn nice_boat_completely_overwrites_canvas_and_updates_motion() {
        let path = temp_canvas_path("nice_boat");
        let json = r#"{
            "bg": [255, 0, 255],
            "shapes": [
                {"kind": "rect", "x": 0, "y": 0, "w": 1280, "h": 720, "color": [255, 0, 255]}
            ]
        }"#;
        fs::write(&path, json).unwrap();

        let ov = SubtitleOverlay {
            width: 4,
            height: 4,
            rgb: vec![255, 0, 255].repeat(16),
        };
        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];

        world.step_and_render(&mut buf, AirState::NiceBoat, 0, "Mac", 1.0, Some(&ov));
        assert!(
            !buf.chunks_exact(3).any(|c| c == [255, 0, 255]),
            "canvas magenta leaked through NICE_BOAT"
        );
        assert_eq!(px(&buf, 0, 0), [135, 186, 232]); // sky top

        world.step_and_render(&mut buf, AirState::NiceBoat, 10, "Mac", 1.0, Some(&ov));
        assert!(
            world.last_motion_pct > 0.0,
            "expected animated NICE_BOAT motion > 0, got {}",
            world.last_motion_pct
        );

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn draw_line_256_thick_diagonals_is_accurate_and_fast() {
        let mut shapes = String::from("{\"bg\":[18,24,38],\"shapes\":[");
        for i in 0..256 {
            if i > 0 {
                shapes.push(',');
            }
            shapes.push_str(
                "{\"kind\":\"line\",\"x1\":0,\"y1\":0,\"x2\":1280,\"y2\":720,\"thickness\":32,\"color\":[240,120,40]}",
            );
        }
        shapes.push_str("]}");
        let scene = parse_canvas_json(shapes.as_bytes()).expect("256 thick lines must parse");
        assert_eq!(scene.shapes.len(), 256);

        let mut buf = vec![0u8; FRAME_BYTES];
        let t0 = std::time::Instant::now();
        render_canvas_shapes(&mut buf, &scene.shapes, Role::Maru3, 0.0);
        let elapsed = t0.elapsed();
        // Diagonal midpoint (640, 360) must be painted with the line color.
        assert_eq!(px(&buf, 640, 360), [240, 120, 40]);
        // Far off-diagonal corner (1200, 40) must remain untouched.
        assert_eq!(px(&buf, 1200, 40), [0, 0, 0]);
        // Even in unoptimized debug builds, 256 thick diagonals must stay well bounded.
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "256 thick diagonal lines took too long: {elapsed:?}"
        );
    }

    #[test]
    fn canvas_json_rejects_empty_role_over_max_mouth_scale_thickness_over_32_and_signed_hex_escape() {
        for bad in [
            r#"{"bg":[0,0,0],"shapes":[{"kind":"rect","x":10,"y":10,"w":20,"h":20,"color":[1,2,3],"role":""}]}"#,
            r#"{"bg":[0,0,0],"shapes":[{"kind":"ellipse","cx":10,"cy":10,"rx":5,"ry":5,"color":[1,2,3],"mouth_scale":2.5}]}"#,
            r#"{"bg":[0,0,0],"shapes":[{"kind":"line","x1":0,"y1":0,"x2":10,"y2":10,"thickness":33,"color":[1,2,3]}]}"#,
            r#"{"bg":[0,0,0],"shapes":[{"kind":"\u+072ect","x":0,"y":0,"w":10,"h":10,"color":[1,2,3]}]}"#,
        ] {
            assert!(
                parse_canvas_json(bad.as_bytes()).is_none(),
                "expected rejection for: {bad}"
            );
        }
        // Boundary valid values: thickness=32 and mouth_scale=2.0 must succeed.
        let ok = r#"{"bg":[0,0,0],"shapes":[{"kind":"line","x1":0,"y1":0,"x2":10,"y2":10,"thickness":32,"color":[1,2,3]},{"kind":"ellipse","cx":10,"cy":10,"rx":5,"ry":5,"color":[1,2,3],"role":"maru3","mouth_scale":2.0}]}"#;
        assert!(parse_canvas_json(ok.as_bytes()).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn r2_mg5_reload_canvas_detects_same_tick_same_length_atomic_rename() {
        let dir = std::env::temp_dir().join(format!("nbk_stage_r2_mg5_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("canvas.json");
        let tmp = dir.join("canvas.json.tmp");

        fs::write(&path, r#"{"bg":[10,20,10],"shapes":[]}"#).unwrap();
        let mut world = StageWorld::with_canvas_path(path.clone());
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 0, "Mac", 0.0, None);
        assert_eq!(px(&buf, 640, 360), [10, 20, 10]);

        for i in 1..=10u8 {
            let r = 10 + i * 5;
            let g = 20 + i * 5;
            let body = format!("{{\"bg\":[{r:02},{g:02},10],\"shapes\":[]}}");
            assert_eq!(body.len(), r#"{"bg":[10,20,10],"shapes":[]}"#.len());
            fs::write(&tmp, &body).unwrap();
            fs::rename(&tmp, &path).unwrap();
            world.reload_canvas_now();
            world.step_and_render(&mut buf, AirState::Live, i as u64, "Mac", 0.0, None);
            assert_eq!(px(&buf, 640, 360), [r, g, 10], "missed same-tick same-len atomic rename at iter {i}");
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
