//! Live self-portrait in the left column (T-38, P 2026-12-05: 「二人には自分自身をコーディングで描いてもらおう」).
//!
//! Mac and PC take turns writing an SVG of their own body, and once per cycle a text-only bit (`fmt=text`, 確率占いの機械). `scripts/manzai_selfportrait.py` streams the model and
//! appends each *completed* line to `<work>/selfportrait/events.jsonl`. Here every line:
//! 1. goes through the fuse (`check_english`, which runs the full `check_text` first). A `Block` triggers NICE_BOAT
//!    like any other line and throws that drawing away. No exemption for code or comments.
//! 2. is parsed by a whitelist (rect / circle / ellipse, numeric and `#RRGGBB` attributes, `rotate/translate/scale`
//!    transforms). Nothing is executed and nothing is passed through; anything else is shown greyed and not drawn.
//! 3. if accepted, is rasterised ONCE into a cached 437x720 panel picture.
//!
//! Per frame the stage only copies the cached picture (`draw_panel`), plus a blinking cursor. No Python, no
//! osascript, no re-parse per frame (the #69 lesson). The file is looked at no more than every 200 ms, and only
//! read when its size changed.
use crate::fuse::{check_english, check_english_line, Verdict};
use crate::selfportrait_font as font;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const PANEL_W: i32 = 437;
pub const PANEL_H: i32 = 720;
/// T-45 centre-column artefact card (side by side, band y 132..478, 8 px gaps).
pub const GALLERY_CARD_W: i32 = 191;
pub const GALLERY_CARD_H: i32 = 338;
const FRAME_W: usize = 1280;
const SIDE: [u8; 3] = [8, 10, 18];
const ART_BG: [u8; 3] = [14, 18, 28];
const ART_EDGE: [u8; 3] = [40, 48, 64];
const ART_Y0: i32 = 48; // text-show / roulette-spin header band (portrait mode leaves it empty)
const ART_H: i32 = 300;
const CODE_X0: i32 = 8;
const CODE_Y0: i32 = ART_Y0 + ART_H + 8;
pub const CODE_COLS: usize = ((PANEL_W - 2 * CODE_X0) / font::CELL_W) as usize;
pub const CODE_ROWS: usize = ((PANEL_H - CODE_Y0 - 4) / font::CELL_H) as usize;
const MAX_LINE_CHARS: usize = 200;
const MAX_ELEMS: usize = 80;
/// Tallest picture in a slot (the name label sits above it).
const SLOT_H: i32 = ART_H - 10 - 40; // room for 2-line slot captions (が描いた + drawn by)
/// Accepted canvas sizes from a `start` event (anything else falls back to the drawer's own body).
const VB_MIN: i32 = 50;
const VB_MAX: i32 = 600;
const SUBJECT_MAX: usize = 32;
const POLL_EVERY: Duration = Duration::from_millis(200);

/// Which of the two is drawing. The canvas (viewBox) is fixed per body so the picture always fits its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Mac,
    Pc,
}

impl Who {
    pub fn parse(s: &str) -> Option<Who> {
        match s {
            "Mac" | "mac" | "maru3" => Some(Who::Mac),
            "PC" | "pc" | "robo" => Some(Who::Pc),
            _ => None,
        }
    }
    pub fn viewbox(self) -> (i32, i32) {
        match self {
            Who::Mac => (240, 210),
            Who::Pc => (200, 330),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Who::Mac => "Mac",
            Who::Pc => "PC",
        }
    }
    /// The slot's box on the panel `(x, width)`. Mac left, PC right; both stand on the same floor.
    fn slot_box(self) -> (f32, f32) {
        match self {
            Who::Mac => (12.0, 206.0),
            Who::Pc => (232.0, 193.0),
        }
    }
    /// (x, y, scale) of the canvas top-left for this drawer's own body.
    pub fn slot(self) -> (f32, f32, f32) {
        self.place(self.viewbox())
    }
    /// (x, y, scale) of a `vb` canvas in this drawer's slot: fit inside the box, centred, on the floor.
    /// T-39: the drawer may draw the partner (partner's canvas) or a free subject (240x240).
    pub fn place(self, vb: (i32, i32)) -> (f32, f32, f32) {
        let floor = (ART_Y0 + ART_H - 10) as f32;
        let (bx, bw) = self.slot_box();
        let bh = SLOT_H as f32;
        let (w, h) = (vb.0.max(1) as f32, vb.1.max(1) as f32);
        let s = (bw / w).min(bh / h);
        (bx + (bw - w * s) / 2.0, floor - h * s, s)
    }
    pub(crate) fn name_colour(self) -> [u8; 3] {
        match self {
            Who::Mac => [226, 230, 236],
            Who::Pc => [103, 232, 249],
        }
    }
}

// ------------------------------------------------------------------------------------------------ whitelist parser

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect { x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32 },
    Circle { cx: f32, cy: f32, r: f32 },
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Elem {
    pub shape: Shape,
    pub fill: [u8; 3],
    /// Affine `[a b c d e f]` (SVG order) from the element's own coordinates to the canvas.
    pub xf: [f32; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head,
    End,
    Remark(String),
    Elem(Elem),
    Reject,
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mul(m: [f32; 6], n: [f32; 6]) -> [f32; 6] {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn invert(m: [f32; 6]) -> Option<[f32; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-6 {
        return None;
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

/// Plain decimal: optional '-', 1..4 integer digits, optional '.' and 1..2 decimals. Nothing else (no exponent).
fn num(s: &str) -> Option<f32> {
    let t = s.trim();
    let body = t.strip_prefix('-').unwrap_or(t);
    let (ip, fp) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if ip.is_empty() || ip.len() > 4 || !ip.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if let Some(f) = fp {
        if f.is_empty() || f.len() > 2 || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    t.parse::<f32>().ok()
}

fn hex_colour(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

/// `rotate(a [cx cy])`, `translate(x [y])`, `scale(s [sy])`, at most three, applied left to right like SVG.
fn transform(s: &str) -> Option<[f32; 6]> {
    let mut m = IDENTITY;
    let mut rest = s.trim();
    let mut n = 0;
    while !rest.is_empty() {
        n += 1;
        if n > 3 {
            return None;
        }
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        if close < open {
            return None;
        }
        let name = rest[..open].trim();
        let args: Vec<f32> = rest[open + 1..close]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|a| !a.is_empty())
            .map(num)
            .collect::<Option<Vec<f32>>>()?;
        let t = match (name, args.as_slice()) {
            ("rotate", [a]) | ("rotate", [a, ..]) if args.len() == 1 || args.len() == 3 => {
                let (sn, cs) = a.to_radians().sin_cos();
                let r = [cs, sn, -sn, cs, 0.0, 0.0];
                if args.len() == 3 {
                    let (cx, cy) = (args[1], args[2]);
                    mul(mul([1.0, 0.0, 0.0, 1.0, cx, cy], r), [1.0, 0.0, 0.0, 1.0, -cx, -cy])
                } else {
                    r
                }
            }
            ("translate", [x]) => [1.0, 0.0, 0.0, 1.0, *x, 0.0],
            ("translate", [x, y]) => [1.0, 0.0, 0.0, 1.0, *x, *y],
            ("scale", [k]) if k.abs() <= 8.0 => [*k, 0.0, 0.0, *k, 0.0, 0.0],
            ("scale", [kx, ky]) if kx.abs() <= 8.0 && ky.abs() <= 8.0 => [*kx, 0.0, 0.0, *ky, 0.0, 0.0],
            _ => return None,
        };
        m = mul(m, t);
        rest = rest[close + 1..].trim_start_matches([' ', ',']);
    }
    Some(m)
}

/// Attributes of `<tag a="v" b="v"/>`. `None` on anything unexpected (duplicates, missing quotes, stray text).
fn attrs(s: &str) -> Option<Vec<(&str, &str)>> {
    let mut out: Vec<(&str, &str)> = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let eq = rest.find('=')?;
        let name = rest[..eq].trim();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return None;
        }
        let after = rest[eq + 1..].trim_start();
        let after = after.strip_prefix('"')?;
        let end = after.find('"')?;
        let val = &after[..end];
        if out.iter().any(|(k, _)| *k == name) {
            return None;
        }
        out.push((name, val));
        rest = after[end + 1..].trim_start();
    }
    Some(out)
}

/// Strip a leading empty think block some chat templates emit even with thinking off.
pub fn strip_think(line: &str) -> &str {
    let t = line.trim();
    match t.strip_prefix("<think>") {
        Some(r) => match r.find("</think>") {
            Some(i) => r[i + 8..].trim(),
            None => t,
        },
        None => t,
    }
}

/// Classify one completed line of the model's SVG for `who`.
pub fn parse_line(raw: &str, who: Who) -> Line {
    parse_line_vb(raw, who.viewbox())
}

/// Same whitelist; the header must match the take's canvas `vb` exactly.
pub fn parse_line_vb(raw: &str, vb: (i32, i32)) -> Line {
    let line = strip_think(raw);
    if line.chars().count() > MAX_LINE_CHARS {
        return Line::Reject;
    }
    let (w, h) = vb;
    if line == format!("<svg viewBox=\"0 0 {w} {h}\">") {
        return Line::Head;
    }
    if line == "</svg>" {
        return Line::End;
    }
    if let Some(inner) = line.strip_prefix("<!--").and_then(|r| r.strip_suffix("-->")) {
        let inner = inner.trim();
        let n = inner.chars().count();
        if (1..=60).contains(&n) && !inner.contains(['<', '>']) {
            return Line::Remark(inner.to_string());
        }
        return Line::Reject;
    }
    let Some(body) = line.strip_prefix('<').and_then(|r| r.strip_suffix("/>")) else {
        return Line::Reject;
    };
    let (tag, rest) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
    let allowed: &[&str] = match tag {
        "rect" => &["x", "y", "width", "height", "rx", "ry", "fill", "transform"],
        "circle" => &["cx", "cy", "r", "fill", "transform"],
        "ellipse" => &["cx", "cy", "rx", "ry", "fill", "transform"],
        _ => return Line::Reject,
    };
    let Some(av) = attrs(rest) else { return Line::Reject };
    let mut fill = None;
    let mut xf = IDENTITY;
    let mut nums: Vec<(&str, f32)> = Vec::new();
    for (k, v) in av {
        if !allowed.contains(&k) {
            return Line::Reject;
        }
        match k {
            "fill" => match hex_colour(v) {
                Some(c) => fill = Some(c),
                None => return Line::Reject,
            },
            "transform" => match transform(v) {
                Some(m) => xf = m,
                None => return Line::Reject,
            },
            _ => match num(v) {
                Some(f) if f.abs() <= 2000.0 => nums.push((k, f)),
                _ => return Line::Reject,
            },
        }
    }
    let g = |k: &str| nums.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
    let Some(fill) = fill else { return Line::Reject };
    let shape = match tag {
        "rect" => {
            let (x, y) = (g("x").unwrap_or(0.0), g("y").unwrap_or(0.0));
            let (Some(rw), Some(rh)) = (g("width"), g("height")) else { return Line::Reject };
            if rw <= 0.0 || rh <= 0.0 {
                return Line::Reject;
            }
            let (rx, ry) = match (g("rx"), g("ry")) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) | (None, Some(a)) => (a, a),
                _ => (0.0, 0.0),
            };
            Shape::Rect { x, y, w: rw, h: rh, rx: rx.clamp(0.0, rw / 2.0), ry: ry.clamp(0.0, rh / 2.0) }
        }
        "circle" => match g("r") {
            Some(r) if r > 0.0 && r <= 400.0 => Shape::Circle { cx: g("cx").unwrap_or(0.0), cy: g("cy").unwrap_or(0.0), r },
            _ => return Line::Reject,
        },
        _ => match (g("rx"), g("ry")) {
            (Some(rx), Some(ry)) if rx > 0.0 && ry > 0.0 && rx <= 400.0 && ry <= 400.0 => {
                Shape::Ellipse { cx: g("cx").unwrap_or(0.0), cy: g("cy").unwrap_or(0.0), rx, ry }
            }
            _ => return Line::Reject,
        },
    };
    Line::Elem(Elem { shape, fill, xf })
}

// ------------------------------------------------------------------------------------------------ raster

fn inside(shape: &Shape, x: f32, y: f32) -> bool {
    match *shape {
        Shape::Circle { cx, cy, r } => (x - cx).powi(2) + (y - cy).powi(2) <= r * r,
        Shape::Ellipse { cx, cy, rx, ry } => ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0,
        Shape::Rect { x: x0, y: y0, w, h, rx, ry } => {
            if x < x0 || y < y0 || x > x0 + w || y > y0 + h {
                return false;
            }
            if rx <= 0.0 || ry <= 0.0 {
                return true;
            }
            let qx = if x < x0 + rx { x0 + rx - x } else if x > x0 + w - rx { x - (x0 + w - rx) } else { 0.0 };
            let qy = if y < y0 + ry { y0 + ry - y } else if y > y0 + h - ry { y - (y0 + h - ry) } else { 0.0 };
            if qx == 0.0 || qy == 0.0 {
                return true;
            }
            (qx / rx).powi(2) + (qy / ry).powi(2) <= 1.0
        }
    }
}

fn local_bbox(shape: &Shape) -> (f32, f32, f32, f32) {
    match *shape {
        Shape::Circle { cx, cy, r } => (cx - r, cy - r, cx + r, cy + r),
        Shape::Ellipse { cx, cy, rx, ry } => (cx - rx, cy - ry, cx + rx, cy + ry),
        Shape::Rect { x, y, w, h, .. } => (x, y, x + w, y + h),
    }
}

/// Paint one element into `img` (PANEL_W x PANEL_H RGB) at the slot, 4 samples per pixel, clipped to the slot's
/// canvas so a runaway shape cannot cover the code.
pub fn raster(img: &mut [u8], who: Who, e: &Elem) {
    raster_vb(img, who, who.viewbox(), e)
}

/// Paint one element of a `vb` canvas into `who`'s slot.
pub fn raster_vb(img: &mut [u8], who: Who, vb: (i32, i32), e: &Elem) {
    let (ox, oy, s) = who.place(vb);
    raster_core(vb, ox, oy, s, PANEL_W, PANEL_H, e, |sx, sy, a| blend(img, sx, sy, e.fill, a));
}

/// Paint one element of a `vb` canvas into a premultiplied RGBA sprite of `w` x `h` pixels, canvas origin at
/// (0, 0), `k` pixels per canvas unit. Used once per transformed figure (`avatar`), never per frame.
pub fn raster_sprite(px: &mut [u8], w: i32, h: i32, k: f32, vb: (i32, i32), e: &Elem) {
    raster_core(vb, 0.0, 0.0, k, w, h, e, |sx, sy, a| {
        let i = ((sy * w + sx) * 4) as usize;
        if i + 4 > px.len() {
            return;
        }
        let sa = a as u32;
        for c in 0..3 {
            px[i + c] = ((e.fill[c] as u32 * sa + px[i + c] as u32 * (255 - sa)) / 255) as u8;
        }
        px[i + 3] = (sa + px[i + 3] as u32 * (255 - sa) / 255) as u8;
    });
}

/// The shared 4-sample rasteriser: calls `put(x, y, coverage)` for every covered pixel inside the `w` x `h`
/// target, clipped to the canvas `vb` so a runaway shape cannot cover its neighbours.
#[allow(clippy::too_many_arguments)]
fn raster_core(vb: (i32, i32), ox: f32, oy: f32, s: f32, w: i32, h: i32, e: &Elem, mut put: impl FnMut(i32, i32, u8)) {
    let (vw, vh) = vb;
    let Some(inv) = invert(e.xf) else { return };
    let (x0, y0, x1, y1) = local_bbox(&e.shape);
    let mut bx = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (px, py) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
        let cx = e.xf[0] * px + e.xf[2] * py + e.xf[4];
        let cy = e.xf[1] * px + e.xf[3] * py + e.xf[5];
        bx = (bx.0.min(cx), bx.1.min(cy), bx.2.max(cx), bx.3.max(cy));
    }
    let cx0 = bx.0.max(0.0);
    let cy0 = bx.1.max(0.0);
    let cx1 = bx.2.min(vw as f32);
    let cy1 = bx.3.min(vh as f32);
    if cx1 <= cx0 || cy1 <= cy0 {
        return;
    }
    let sx0 = (ox + cx0 * s).floor() as i32;
    let sy0 = (oy + cy0 * s).floor() as i32;
    let sx1 = (ox + cx1 * s).ceil() as i32;
    let sy1 = (oy + cy1 * s).ceil() as i32;
    const SUB: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
    for sy in sy0.max(0)..sy1.min(h) {
        for sx in sx0.max(0)..sx1.min(w) {
            let mut hits = 0u16;
            for (dx, dy) in SUB {
                let ux = (sx as f32 + dx - ox) / s;
                let uy = (sy as f32 + dy - oy) / s;
                if ux < 0.0 || uy < 0.0 || ux > vw as f32 || uy > vh as f32 {
                    continue;
                }
                let lx = inv[0] * ux + inv[2] * uy + inv[4];
                let ly = inv[1] * ux + inv[3] * uy + inv[5];
                if inside(&e.shape, lx, ly) {
                    hits += 1;
                }
            }
            if hits > 0 {
                put(sx, sy, (hits * 255 / 4) as u8);
            }
        }
    }
}

fn blend(img: &mut [u8], x: i32, y: i32, c: [u8; 3], a: u8) {
    if x < 0 || y < 0 || x >= PANEL_W || y >= PANEL_H || a == 0 {
        return;
    }
    let i = ((y * PANEL_W + x) * 3) as usize;
    let a = a as u16;
    for k in 0..3 {
        img[i + k] = ((c[k] as u16 * a + img[i + k] as u16 * (255 - a)) / 255) as u8;
    }
}

fn fill(img: &mut [u8], x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
    for yy in y.max(0)..(y + h).min(PANEL_H) {
        for xx in x.max(0)..(x + w).min(PANEL_W) {
            let i = ((yy * PANEL_W + xx) * 3) as usize;
            img[i..i + 3].copy_from_slice(&c);
        }
    }
}

fn glyph_alpha(ch: char, x: i32, y: i32) -> u8 {
    static ROWS: OnceLock<Vec<u8>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        font::ROWS
            .iter()
            .flat_map(|r| r.bytes().map(|b| (b as char).to_digit(16).unwrap_or(0) as u8 * 17))
            .collect()
    });
    let code = ch as u32;
    let code = if (font::FIRST..=font::LAST).contains(&code) { code } else { '?' as u32 };
    let base = ((code - font::FIRST) as i32 * font::CELL_H + y) * font::CELL_W + x;
    rows.get(base as usize).copied().unwrap_or(0)
}

pub fn draw_text(img: &mut [u8], x0: i32, y0: i32, text: &str, c: [u8; 3]) {
    for (i, ch) in text.chars().enumerate() {
        let cx = x0 + i as i32 * font::CELL_W;
        if cx + font::CELL_W > PANEL_W {
            break;
        }
        for y in 0..font::CELL_H {
            for x in 0..font::CELL_W {
                blend(img, cx + x, y0 + y, c, glyph_alpha(ch, x, y));
            }
        }
    }
}

/// Anti-aliased monospace ASCII text drawn onto an arbitrary RGB24 buffer, strictly clipped to `[clip_x0..clip_x1, clip_y0..clip_y1)`.
pub(crate) fn draw_ascii_clipped(
    buf: &mut [u8],
    buf_w: usize,
    clip_x0: i32,
    clip_y0: i32,
    clip_x1: i32,
    clip_y1: i32,
    x0: i32,
    y0: i32,
    text: &str,
    c: [u8; 3],
) {
    for (i, ch) in text.chars().enumerate() {
        let cx = x0 + i as i32 * font::CELL_W;
        if cx >= clip_x1 {
            break;
        }
        for y in 0..font::CELL_H {
            let py = y0 + y;
            if py < clip_y0 || py >= clip_y1 {
                continue;
            }
            for x in 0..font::CELL_W {
                let px = cx + x;
                if px < clip_x0 || px >= clip_x1 {
                    continue;
                }
                let a = glyph_alpha(ch, x, y);
                if a == 0 {
                    continue;
                }
                let idx = (py as usize * buf_w + px as usize) * 3;
                if idx + 2 >= buf.len() {
                    continue;
                }
                let af = a as u16;
                let ia = 255 - af;
                buf[idx] = ((buf[idx] as u16 * ia + c[0] as u16 * af) / 255) as u8;
                buf[idx + 1] = ((buf[idx + 1] as u16 * ia + c[1] as u16 * af) / 255) as u8;
                buf[idx + 2] = ((buf[idx + 2] as u16 * ia + c[2] as u16 * af) / 255) as u8;
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ code view

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Code,
    Remark,
    Reject,
}

/// ASCII-only display copy of a line, mild English masked (f**k) exactly like the English flash.
fn display_text(raw: &str) -> String {
    let ascii: String = strip_think(raw).chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '?' }).collect();
    crate::flash::english_line(&ascii).unwrap_or_else(|| ascii.chars().take(MAX_LINE_CHARS).collect())
}

/// Hard-wrap at `CODE_COLS`, continuation rows indented by two spaces.
pub fn wrap_rows(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= CODE_COLS {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut i = 0;
    let mut first = true;
    while i < chars.len() {
        let room = if first { CODE_COLS } else { CODE_COLS - 2 };
        let mut end = (i + room).min(chars.len());
        if end < chars.len() {
            if let Some(sp) = (i + 1..end).rev().find(|&k| chars[k] == ' ') {
                end = sp + 1;
            }
        }
        let piece: String = chars[i..end].iter().collect();
        out.push(if first { piece.trim_end().to_string() } else { format!("  {}", piece.trim_end()) });
        first = false;
        i = end;
    }
    out
}

fn draw_code_row(img: &mut [u8], y: i32, text: &str, kind: RowKind) {
    match kind {
        RowKind::Remark => return draw_text(img, CODE_X0, y, text, [110, 200, 120]),
        RowKind::Reject => return draw_text(img, CODE_X0, y, text, [90, 96, 110]),
        RowKind::Code => {}
    }
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let (len, col) = if c == '#' && i + 7 <= chars.len() && chars[i + 1..i + 7].iter().all(|h| h.is_ascii_hexdigit()) {
            let s: String = chars[i..i + 7].iter().collect();
            let rgb = hex_colour(&s).unwrap_or([200, 200, 200]);
            (7, [rgb[0].max(90), rgb[1].max(90), rgb[2].max(90)])
        } else if c == '<' || c == '/' || c == '>' {
            let mut n = 1;
            while i + n < chars.len() && chars[i + n].is_ascii_alphabetic() {
                n += 1;
            }
            (n, [125, 170, 255])
        } else if c.is_ascii_alphabetic() {
            let mut n = 1;
            while i + n < chars.len() && (chars[i + n].is_ascii_alphanumeric() || chars[i + n] == '-') {
                n += 1;
            }
            let attr = i + n < chars.len() && chars[i + n] == '=';
            (n, if attr { [230, 190, 120] } else { [150, 160, 175] })
        } else {
            (1, [150, 160, 175])
        };
        let s: String = chars[i..i + len].iter().collect();
        draw_text(img, CODE_X0 + i as i32 * font::CELL_W, y, &s, col);
        i += len;
    }
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TermKind {
    Code,
    Comment,
    Output,
    Punch,
}

fn term_display(raw: &str) -> String {
    strip_think(raw)
        .chars()
        .filter(|c| *c == '\t' || !c.is_control())
        .take(80)
        .collect()
}

fn term_kind(s: &str, await_punch: bool) -> (TermKind, bool) {
    let t = s.trim();
    if await_punch && !t.is_empty() {
        return (TermKind::Punch, false);
    }
    if t.starts_with("OUTPUT") {
        return (TermKind::Output, true);
    }
    // Comment Roulette: a pick line (">> 2. a snail") is gold, like the punchline.
    if t.starts_with(">>") {
        return (TermKind::Punch, false);
    }
    // Impossible Sum: a "!!" line (a fumble or a miscount) is amber; the verdict line starts with ">>" and is gold.
    if t.starts_with("!!") {
        return (TermKind::Output, false);
    }
    if t.starts_with('#') || t.starts_with("<!--") {
        return (TermKind::Comment, false);
    }
    if t.starts_with('「') || t.ends_with('」') {
        return (TermKind::Punch, false);
    }
    (TermKind::Code, false)
}

fn term_colour(k: TermKind) -> [u8; 3] {
    match k {
        TermKind::Comment => [110, 200, 120],
        TermKind::Code => [210, 220, 230],
        TermKind::Output => [240, 200, 90],
        TermKind::Punch => [255, 230, 140],
    }
}

fn code_row_for_text(raw: &str) -> (String, RowKind) {
    let t = strip_think(raw);
    let has_cjk = t.chars().any(|c| !c.is_ascii());
    if has_cjk {
        if t.trim().starts_with("OUTPUT") {
            return ("OUTPUT:".to_string(), RowKind::Remark);
        }
        // The art terminal shows the Japanese; the ASCII strip does not.
        return ("(ja)".to_string(), RowKind::Remark);
    }
    let ascii = display_text(raw);
    let kind = if ascii.trim_start().starts_with('#') || ascii.trim_start().starts_with("<!--") {
        RowKind::Remark
    } else {
        RowKind::Code
    };
    (ascii, kind)
}

// ------------------------------------------------------------------------------------------------ state

struct Slot {
    elems: Vec<Elem>,
    /// Canvas of the take in this slot (T-39: own body, partner's body, or a free 240x240).
    vb: (i32, i32),
    /// Bilingual caption for this slot, e.g. 「Macが描いたPC」 / "PC, drawn by Mac".
    label_ja: String,
    label_en: String,
}

impl Slot {
    fn new(who: Who) -> Slot {
        Slot { elems: Vec::new(), vb: who.viewbox(), label_ja: String::new(), label_en: String::new() }
    }
}

/// `"W H"` from a start event; out-of-range or malformed falls back to the drawer's own canvas.
pub fn parse_vb(s: Option<&str>, who: Who) -> (i32, i32) {
    let Some(s) = s else { return who.viewbox() };
    let mut it = s.split_whitespace().map(|n| n.parse::<i32>().ok());
    match (it.next().flatten(), it.next().flatten(), it.next()) {
        (Some(w), Some(h), None) if (VB_MIN..=VB_MAX).contains(&w) && (VB_MIN..=VB_MAX).contains(&h) => (w, h),
        _ => who.viewbox(),
    }
}

/// Header-safe subject: printable ASCII only (the font has nothing else), trimmed and capped.
pub fn subject_label(s: &str) -> String {
    let t: String = s.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(SUBJECT_MAX).collect()
}

/// What the centre column and the C.B. bar show about the running ライブコンビ漫才コーディング piece (P 12/6 9:44):
/// the お題 in Japanese and English (both already through the fuse) and a short English "now doing" for Mac and PC.
#[derive(Clone, Debug, PartialEq)]
pub struct CoopNow {
    /// Does not restart when either editor posts another cycle heading.
    pub topic_started: Instant,
    pub topic_ja: String,
    /// Empty while the お題 is still being chosen.
    pub topic_en: String,
    pub mac: &'static str,
    pub pc: &'static str,
    /// Active coder for the current build piece (`"maru3"` = Mac, `"robo"` = PC, `""` = goal/unknown).
    pub coder: String,
    pub at: Instant,
}

/// The coop info goes stale after this long without a coop event (a piece is capped at 15 minutes).
pub const COOP_NOW_STALE: Duration = Duration::from_secs(20 * 60);
pub const DOING_WAIT_MAC: &str = "Waiting for Mac";
pub const DOING_WAIT_PC: &str = "Waiting for PC";

/// `(mac, pc)` "now doing" for one coop code-column line, if the line starts a step. The lines are fixed text from
/// scripts/manzai_coop.py (`# cycle N: PC fixes rejected lines` and so on). Every label is at most 16 characters so the
/// C.B. bar shows it whole.
pub fn coop_doing(raw: &str) -> Option<(&'static str, &'static str)> {
    let t = raw.trim().trim_start_matches('#').trim();
    if t.starts_with(">> DONE") || t.starts_with("!! cycle cap") {
        return Some(("Finished", "Finished"));
    }
    let body = match t.strip_prefix("cycle ") {
        Some(rest) => rest.split_once(": ").map(|(_, b)| b)?,
        None => t,
    };
    let pairs: [(&str, (&'static str, &'static str)); 7] = [
        ("PC fixes rejected lines", (DOING_WAIT_PC, "Fixing NG lines")),
        ("PC reads the code", (DOING_WAIT_PC, "Reading the code")),
        ("Mac edits", ("Writing new code", DOING_WAIT_MAC)),
        ("Mac proposes the goal", ("Proposing a goal", DOING_WAIT_MAC)),
        ("PC proposes the goal", (DOING_WAIT_PC, "Proposing a goal")),
        ("Mac answers the goal", ("Editing the goal", DOING_WAIT_MAC)),
        ("PC answers the goal", (DOING_WAIT_PC, "Editing the goal")),
    ];
    pairs.iter().find(|(k, _)| body.starts_with(k)).map(|(_, v)| *v)
}

static COOP_NOW: Mutex<Option<CoopNow>> = Mutex::new(None);

/// Mac at the keyboard (P 12/10): the moments the old left column grew a bar, i.e. a live `code` event (`new=1`,
/// length > 0) while Mac (`maru3`) is the coder. Only shape and timing, never the code text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacTyping {
    /// When the last line arrived.
    pub at: Instant,
    /// Lines streamed by Mac so far (picks which key lights and where the hands sit).
    pub keys: u32,
}

/// Mac keeps typing this long after the last streamed line, then the keyboard goes away.
pub const MAC_TYPING_HOLD: Duration = Duration::from_millis(1800);

static MAC_TYPING: Mutex<Option<MacTyping>> = Mutex::new(None);

/// `Some` while Mac is writing code (a live line came in within [`MAC_TYPING_HOLD`]).
pub fn mac_typing(now: Instant) -> Option<MacTyping> {
    let g = MAC_TYPING.lock().unwrap_or_else(|e| e.into_inner());
    let t = (*g)?;
    (now.saturating_duration_since(t.at) < MAC_TYPING_HOLD).then_some(t)
}

/// The running piece's お題 and "now doing", or `None` when no coop take is on (or it went quiet).
pub fn coop_now(now: Instant) -> Option<CoopNow> {
    let g = COOP_NOW.lock().unwrap_or_else(|e| e.into_inner());
    let c = g.as_ref()?;
    if now.saturating_duration_since(c.at) >= COOP_NOW_STALE {
        return None;
    }
    Some(c.clone())
}

fn coop_topic_en(raw: Option<&str>) -> String {
    let Some(t) = raw.map(str::trim).filter(|t| !t.is_empty()) else { return String::new() };
    // Model text: through the fuse like every on-screen line; a hit shows BEEEP (the heading rule), never the words.
    match check_english(t) {
        Verdict::Allow => display_text(t).chars().take(120).collect(),
        _ => "BEEEP".to_string(),
    }
}

/// ライブコンビ漫才コーディング, left column (P 12/6 11:21): the whole code as thin bars (top two thirds) and a zoom
/// window on the lines written last (bottom third). Bars carry only shape (indent, length), never characters.
#[derive(Clone, Default, Debug)]
pub struct Desk {
    /// (indent, length, new in this edit) per code line.
    pub bars: Vec<(u8, u8, bool)>,
    /// Non-empty lines in the code the desk event carried.
    pub lines: usize,
    /// Lines changed or added by the last checked edit (from the desk event).
    pub added: usize,
    /// Non-empty lines streamed in so far (bars pushed by live `code` events).
    pub streamed: usize,
    /// (line index, text that passed the fuse) for the zoom window, oldest first.
    pub zoom: Vec<(usize, String)>,
}

pub const DESK_ZOOM_KEEP: usize = 40;

impl Desk {
    /// `shape` = "indent:length,..." and `mark` = "a-b,..." (0-based, end exclusive) from the desk event.
    pub fn parse(shape: &str, mark: &str, meta: &str) -> Desk {
        let num = |t: &str| t.trim().parse::<usize>().unwrap_or(0);
        let mut bars: Vec<(u8, u8, bool)> = shape
            .split(',')
            .filter(|t| !t.is_empty())
            .take(DESK_LINES_MAX)
            .map(|t| {
                let (a, b) = t.split_once(':').unwrap_or((t, "0"));
                (num(a).min(255) as u8, num(b).min(255) as u8, false)
            })
            .collect();
        for r in mark.split(',').filter(|t| !t.is_empty()) {
            if let Some((a, b)) = r.split_once('-') {
                let (a, b) = (num(a), num(b).min(bars.len()));
                for bar in bars.iter_mut().take(b).skip(a) {
                    bar.2 = true;
                }
            }
        }
        let mut m = meta.split(':');
        let lines = m.next().map(num).unwrap_or(0);
        let added = m.next().map(num).unwrap_or(0);
        Desk { bars, lines, added, streamed: 0, zoom: Vec::new() }
    }
    fn push_zoom(&mut self, i: usize, text: String) {
        self.zoom.push((i, text));
        if self.zoom.len() > DESK_ZOOM_KEEP {
            self.zoom.drain(..self.zoom.len() - DESK_ZOOM_KEEP);
        }
    }
    /// "+87 / 412 lines" while writing or after an edit, "412 lines" otherwise.
    pub fn count_text(&self) -> String {
        let total = self.lines + self.streamed;
        let added = if self.streamed > 0 { self.streamed } else { self.added };
        if added > 0 {
            format!("+{added} / {total} lines")
        } else {
            format!("{total} lines")
        }
    }
}

pub struct Panel {
    myna: crate::myna::Tap,
    img: Vec<u8>,
    visible: bool,
    drawing: Option<(Who, String)>,
    subject: Option<String>,
    aborted_seg: Option<String>,
    rows: Vec<(String, RowKind)>,
    mac: Slot,
    pc: Slot,
    /// `fmt=text` start: the art box is a terminal, not two portrait slots.
    text_mode: bool,
    /// `fmt=coop` (T-46): a text take whose lines are split — `card:true` lines go only to the centre card (`term_lines`),
    /// the rest only to the left code column (`rows`). `reset` events clear either side.
    coop_mode: bool,
    /// `left_style=big_scroll` (rowots): left column renders Japanese ASK/ANSWER in 2x big font with vertical scroll.
    big_scroll_mode: bool,
    big_scroll_lines: Vec<String>,
    /// Per-robot 64-char English registers (`r_reg` for PC/Reader, `w_reg` for Mac/Writer) shown above their heads.
    r_reg: String,
    w_reg: String,
    term_lines: Vec<(String, TermKind)>,
    await_punch: bool,
    caption_ja: String,
    caption_en: String,
    /// ライブコンビ漫才コーディング only: the current お題 and what Mac / PC are doing (P 12/6 9:44).
    coop_now: Option<CoopNow>,
    /// ライブコンビ漫才コーディング: whole-code bars and the zoom window (P 12/6 11:21).
    desk: Option<Desk>,
    /// Mac at the keyboard: when Mac (coder `maru3`) last streamed a code line, and how many so far.
    mac_typing: Option<MacTyping>,
    /// Partner take in progress: the figure this drawing is a portrait of (`avatar` transform on a clean end).
    take_target: Option<Who>,
    /// Commands for `avatar`, applied by `poll` after the event batch (the panel itself stays unaware of the stage).
    pending_avatar: Vec<AvatarCmd>,
    pub elems_drawn: usize,
    pub redraws: usize,
}

/// A finished partner portrait must have at least this many shapes to replace a figure (a stub is no portrait).
pub const AVATAR_MIN_ELEMS: usize = 12;

/// What the panel tells the stage's avatar transform (T-43).
#[derive(Debug, Clone)]
pub enum AvatarCmd {
    /// A take started. `own_portrait` = the drawer's self-portrait (it reverts that drawer's figure).
    TakeStart { drawer: Who, own_portrait: bool },
    /// A partner portrait finished cleanly: `figure` becomes this drawing.
    Install { figure: Who, elems: Vec<Elem>, vb: (i32, i32) },
}

/// `"portrait of Mac"` / `"portrait of PC"` drawn on that body's own canvas -> the figure it portrays.
pub fn partner_target(subject: Option<&str>, vb: (i32, i32)) -> Option<Who> {
    let target = match subject? {
        "portrait of Mac" => Who::Mac,
        "portrait of PC" => Who::Pc,
        _ => return None,
    };
    (target.viewbox() == vb).then_some(target)
}

/// What a poll saw. `nice_boat` = a line tripped the fuse (the caller fires NICE_BOAT, as for any line).
#[derive(Debug, Default, PartialEq)]
pub struct PollResult {
    pub lines: usize,
    pub nice_boat: Option<String>,
}

impl Default for Panel {
    fn default() -> Self {
        Panel::new()
    }
}

impl Panel {
    pub fn new() -> Panel {
        let mut p = Panel {
            myna: crate::myna::Tap::new(),
            img: vec![0; (PANEL_W * PANEL_H * 3) as usize],
            visible: false,
            drawing: None,
            subject: None,
            aborted_seg: None,
            rows: Vec::new(),
            mac: Slot::new(Who::Mac),
            pc: Slot::new(Who::Pc),
            text_mode: false,
            coop_mode: false,
            big_scroll_mode: false,
            big_scroll_lines: Vec::new(),
            r_reg: String::new(),
            w_reg: String::new(),
            term_lines: Vec::new(),
            await_punch: false,
            caption_ja: String::new(),
            caption_en: String::new(),
            coop_now: None,
            desk: None,
            mac_typing: None,
            take_target: None,
            pending_avatar: Vec::new(),
            elems_drawn: 0,
            redraws: 0,
        };
        p.redraw_all();
        p
    }

    fn slot_mut(&mut self, who: Who) -> &mut Slot {
        match who {
            Who::Mac => &mut self.mac,
            Who::Pc => &mut self.pc,
        }
    }

    fn header_pair(&self) -> (String, String) {
        if let Some((w, _)) = self.drawing {
            let sl = match w {
                Who::Mac => &self.mac,
                Who::Pc => &self.pc,
            };
            if !sl.label_en.is_empty() || !sl.label_ja.is_empty() {
                return (sl.label_ja.clone(), sl.label_en.clone());
            }
            let fallback = self.subject.clone().unwrap_or_else(|| format!("{} is drawing", w.label()));
            return (String::new(), fallback);
        }
        if self.text_mode && (!self.caption_ja.is_empty() || !self.caption_en.is_empty()) {
            return (self.caption_ja.clone(), self.caption_en.clone());
        }
        (String::new(), "Mac & PC live coding (SVG)".to_string())
    }

    #[cfg(test)]
    fn header(&self) -> String {
        let (ja, en) = self.header_pair();
        if ja.is_empty() { en } else if en.is_empty() { ja } else { format!("{ja}  {en}") }
    }

    /// Full repaint of the cached picture. Called on start/abort only; normal lines paint incrementally.
    fn wrap_term_line(t: &str, max_w: i32) -> Vec<String> {
        let mut out = Vec::new();
        let mut acc = String::new();
        for ch in t.chars() {
            let trial = format!("{acc}{ch}");
            if !acc.is_empty() && crate::nukumi_outfit::text_width(&trial) > max_w {
                out.push(std::mem::take(&mut acc));
            }
            acc.push(ch);
        }
        if !acc.is_empty() {
            out.push(acc);
        }
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    fn redraw_terminal(&mut self) {
        const TERM_X: i32 = 12;
        const TERM_Y0: i32 = ART_Y0 + 6;
        const TERM_LH: i32 = 22;
        let max_rows = ((ART_H - 12) / TERM_LH) as usize;
        let max_w = PANEL_W - 24;
        // Wrap first, then keep the last rows so a long box never eats the punchline.
        let mut rows: Vec<(String, TermKind)> = Vec::new();
        for (t, kind) in &self.term_lines {
            for piece in Self::wrap_term_line(t, max_w) {
                rows.push((piece, *kind));
            }
        }
        let start = rows.len().saturating_sub(max_rows);
        let mut y = TERM_Y0;
        for (piece, kind) in &rows[start..] {
            if y + 20 > ART_Y0 + ART_H {
                break;
            }
            crate::nukumi_outfit::draw_ui_text(
                &mut self.img, PANEL_W, PANEL_H, TERM_X, y, piece, term_colour(*kind), None,
            );
            y += TERM_LH;
        }
    }

    fn redraw_all(&mut self) {
        self.redraws += 1;
        let img = &mut self.img;
        fill(img, 0, 0, PANEL_W, PANEL_H, SIDE);
        fill(img, 6, ART_Y0, PANEL_W - 12, ART_H, ART_EDGE);
        fill(img, 7, ART_Y0 + 1, PANEL_W - 14, ART_H - 2, ART_BG);
        if self.text_mode {
            self.redraw_terminal();
            self.redraw_text();
            return;
        }
        for who in [Who::Mac, Who::Pc] {
            let (ox, _, s) = who.slot();
            let _ = s;
            let sl = match who {
                Who::Mac => &self.mac,
                Who::Pc => &self.pc,
            };
            let (ja, en) = if sl.label_ja.is_empty() && sl.label_en.is_empty() {
                (String::new(), who.label().to_string())
            } else {
                (sl.label_ja.clone(), sl.label_en.clone())
            };
            let col = who.name_colour();
            if !ja.is_empty() {
                crate::nukumi_outfit::draw_ui_text(
                    &mut self.img, PANEL_W, PANEL_H, ox as i32, ART_Y0 + 2, &ja, col, None,
                );
                if !en.is_empty() {
                    crate::nukumi_outfit::draw_ui_text(
                        &mut self.img, PANEL_W, PANEL_H, ox as i32, ART_Y0 + 22, &en, col, None,
                    );
                }
            } else {
                draw_text(&mut self.img, ox as i32, ART_Y0 + 6, &en, col);
            }
            let (elems, vb) = match who {
                Who::Mac => (self.mac.elems.clone(), self.mac.vb),
                Who::Pc => (self.pc.elems.clone(), self.pc.vb),
            };
            for e in &elems {
                raster_vb(&mut self.img, who, vb, e);
            }
        }
        self.redraw_text();
    }

    /// Header (text-show and roulette spin only) + code rows (cheap: ~22 rows of glyphs).
    /// Portrait mode keeps the top band empty: the bilingual slot captions already
    /// say who drew what, and repeating them at y=2 looked like a duplicate title.
    fn redraw_text(&mut self) {
        let mut head_bottom = ART_Y0 - 1;
        let mut head_lines: usize = 0;
        if self.text_mode {
            let (head_ja, head_en) = self.header_pair();
            let ja_n = if head_ja.is_empty() { 0 } else { crate::nukumi_outfit::wrap_ui_text(&head_ja, HEAD_MAX_W, 4).len().max(1) };
            let en_n = if head_en.is_empty() { 0 } else { crate::nukumi_outfit::wrap_ui_text(&head_en, HEAD_MAX_W, 4).len().max(1) };
            head_lines = ja_n + en_n;
            if ja_n > 0 {
                let en_y = 2 + ja_n as i32 * 20 + 2;
                head_bottom = en_y + en_n as i32 * 20 + 2;
            } else if en_n > 0 {
                head_bottom = 8 + en_n as i32 * 20 + 2;
            }
        }
        fill(&mut self.img, 0, 0, PANEL_W, head_bottom.max(ART_Y0 - 1), SIDE);
        if self.text_mode {
            let (head_ja, head_en) = self.header_pair();
            let hc = [160, 170, 190];
            if !head_ja.is_empty() {
                let drawn = crate::nukumi_outfit::draw_ui_text_wrap(
                    &mut self.img, PANEL_W, PANEL_H, 10, 2, &head_ja, hc, HEAD_MAX_W, 20, 4,
                );
                if !head_en.is_empty() {
                    let en_y = 2 + drawn.max(1) as i32 * 20 + 2;
                    crate::nukumi_outfit::draw_ui_text_wrap(
                        &mut self.img, PANEL_W, PANEL_H, 10, en_y, &head_en, hc, HEAD_MAX_W, 20, 4,
                    );
                }
            } else if !head_en.is_empty() {
                crate::nukumi_outfit::draw_ui_text_wrap(
                    &mut self.img, PANEL_W, PANEL_H, 10, 8, &head_en, hc, HEAD_MAX_W, 20, 4,
                );
            }
        }
        let code_y0 = if head_lines > 1 {
            CODE_Y0.max(head_bottom + 4)
        } else {
            CODE_Y0
        };
        fill(&mut self.img, 0, code_y0 - 2, PANEL_W, (PANEL_H - code_y0 + 2).max(0), SIDE);
        let max_rows = ((PANEL_H - code_y0) / font::CELL_H).max(1) as usize;
        let start = self.rows.len().saturating_sub(max_rows.min(CODE_ROWS));
        let rows: Vec<(String, RowKind)> = self.rows[start..].to_vec();
        for (k, (t, kind)) in rows.iter().enumerate() {
            draw_code_row(&mut self.img, code_y0 + k as i32 * font::CELL_H, t, *kind);
        }
    }

    fn push_rows(&mut self, text: &str, kind: RowKind) {
        for r in wrap_rows(text) {
            self.rows.push((r, kind));
        }
        let keep = CODE_ROWS * 4;
        if self.rows.len() > keep {
            self.rows.drain(..self.rows.len() - keep);
        }
    }

    /// Handle one event line from `events.jsonl`.
    pub fn apply_event(&mut self, ev: &str) -> Option<String> {
        let t = json_str(ev, "t")?;
        let who = json_str(ev, "who").and_then(|w| Who::parse(&w))?;
        let seg = json_str(ev, "seg").unwrap_or_default();
        match t.as_str() {
            "start" => {
                // T-39/T-40: subject and bilingual captions are shown on air, so they go through the fuse.
                let subject = json_str(ev, "subject").map(|s| subject_label(&s)).filter(|s| !s.is_empty());
                let mut label_ja_raw = json_str(ev, "label_ja").filter(|s| !s.is_empty());
                let is_coop_start = json_str(ev, "fmt").as_deref() == Some("coop");
                if is_coop_start {
                    // The coop heading is the piece's お題 (model text) and is re-sent at the start of every turn: a hard-ban
                    // hit must not abort every turn of the piece, so it is shown as BEEEP, never as the words themselves.
                    if let Some(t) = label_ja_raw.as_deref() {
                        if matches!(crate::fuse::check_text(t, false), Verdict::Block { .. }) {
                            label_ja_raw = Some("BEEEP".to_string());
                        }
                    }
                }
                let label_en_raw = json_str(ev, "label_en").map(|s| subject_label(&s)).filter(|s| !s.is_empty());
                let fuse_fail = |text: &str, english: bool| -> Option<String> {
                    let v = if english { check_english(text) } else { crate::fuse::check_text(text, false) };
                    match v {
                        Verdict::Block { reason } => Some(reason),
                        _ => None,
                    }
                };
                for (txt, eng) in [
                    (subject.as_deref(), true),
                    (label_en_raw.as_deref(), true),
                    (label_ja_raw.as_deref(), false),
                ] {
                    if let Some(t) = txt {
                        if let Some(reason) = fuse_fail(t, eng) {
                            self.aborted_seg = Some(seg);
                            self.drawing = None;
                            self.take_target = None;
                            self.subject = None;
                            self.text_mode = false;
                            self.coop_mode = false;
                            self.big_scroll_mode = false;
                            self.big_scroll_lines.clear();
                            self.term_lines.clear();
                            self.rows.clear();
                            self.redraw_all();
                            return Some(format!("selfportrait:{reason}"));
                        }
                    }
                }
                let label_en = match label_en_raw.as_deref() {
                    Some(t) => match check_english(t) {
                        Verdict::Beep { .. } => "BEEEP".to_string(),
                        _ => subject_label(&display_text(t)),
                    },
                    None => String::new(),
                };
                let label_ja = match label_ja_raw.as_deref() {
                    Some(t) => match crate::fuse::check_text(t, false) {
                        Verdict::Beep { .. } => "BEEEP".to_string(),
                        _ => t.to_string(),
                    },
                    None => String::new(),
                };
                if let Some(sub) = &subject {
                    match check_english(sub) {
                        Verdict::Beep { .. } => self.subject = Some("BEEEP".to_string()),
                        _ => self.subject = Some(subject_label(&display_text(sub))),
                    }
                } else {
                    self.subject = None;
                }
                let vb = parse_vb(json_str(ev, "vb").as_deref(), who);
                self.visible = true;
                self.drawing = Some((who, seg));
                self.aborted_seg = None;
                self.take_target = partner_target(self.subject.as_deref(), vb);
                self.pending_avatar.push(AvatarCmd::TakeStart {
                    drawer: who,
                    own_portrait: self.subject.as_deref() == Some("self-portrait"),
                });
                let fmt = json_str(ev, "fmt");
                self.text_mode = matches!(fmt.as_deref(), Some("text") | Some("coop"));
                self.coop_mode = fmt.as_deref() == Some("coop");
                self.big_scroll_mode =
                    self.coop_mode && json_str(ev, "left_style").as_deref() == Some("big_scroll");
                self.big_scroll_lines.clear();
                let parse_reg = |key: &str| -> String {
                    match json_str(ev, key) {
                        Some(raw) => match check_english(&raw) {
                            Verdict::Block { .. } => String::new(),
                            Verdict::Beep { .. } => "BEEEP".to_string(),
                            Verdict::Allow => term_display(&raw).chars().take(64).collect(),
                        },
                        None => String::new(),
                    }
                };
                self.myna.start(self.coop_mode && !self.big_scroll_mode, &json_str(ev, "coder").unwrap_or_default());
                self.r_reg = parse_reg("r_reg");
                self.w_reg = parse_reg("w_reg");
                self.term_lines.clear();
                self.await_punch = false;
                self.caption_ja = label_ja.clone();
                self.caption_en = label_en.clone();
                self.coop_now = if self.coop_mode {
                    let prev = self.coop_now.take();
                    let ev_coder = json_str(ev, "coder").unwrap_or_default();
                    let coder = if ev_coder == "maru3" || ev_coder == "robo" {
                        ev_coder
                    } else if ev_coder.is_empty() {
                        prev.as_ref().map(|c| c.coder.clone()).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let topic_en = coop_topic_en(json_str(ev, "topic_en").as_deref());
                    let topic_started = prev.as_ref()
                        .filter(|c| c.topic_en == topic_en && c.topic_ja == label_ja)
                        .map(|c| c.topic_started)
                        .unwrap_or_else(Instant::now);
                    Some(CoopNow {
                        topic_started,
                        topic_ja: label_ja.clone(),
                        topic_en,
                        mac: prev.as_ref().map(|c| c.mac).unwrap_or(""),
                        pc: prev.as_ref().map(|c| c.pc).unwrap_or(""),
                        coder,
                        at: Instant::now(),
                    })
                } else {
                    None
                };
                if !self.coop_mode {
                    self.desk = None;
                }
                let slot = self.slot_mut(who);
                slot.elems.clear();
                slot.vb = vb;
                slot.label_ja = label_ja;
                slot.label_en = label_en;
                self.rows.clear();
                // The pipeline supplies the namespace; the model starts with the viewBox line.
                let what = self.subject.clone().unwrap_or_else(|| "itself".to_string());
                if self.text_mode {
                    self.push_rows(&format!("<!-- {} writes {} -->", who.label(), what), RowKind::Remark);
                } else {
                    self.push_rows(&format!("<!-- {} draws {}, {}x{} -->", who.label(), what, vb.0, vb.1), RowKind::Remark);
                }
                self.redraw_all();
                None
            }
            "line" => {
                if self.aborted_seg.as_deref() == Some(seg.as_str()) {
                    return None;
                }
                if self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) != Some((who, seg.as_str())) {
                    return None;
                }
                let raw = json_str(ev, "text")?;
                if raw.trim().is_empty() {
                    return None;
                }
                // 1. Check the raw line before drawing. Cards use ordinary text rules.
                let coop_code = self.coop_mode && json_bool(ev, "card") != Some(true);
                match check_english_line(&raw, coop_code) {
                    Verdict::Block { reason } => {
                        self.aborted_seg = Some(seg);
                        self.drawing = None;
                        self.take_target = None;
                        self.slot_mut(who).elems.clear();
                        self.text_mode = false;
                        self.coop_mode = false;
                        self.big_scroll_mode = false;
                        self.big_scroll_lines.clear();
                        self.term_lines.clear();
                        self.rows.clear();
                        self.desk = None;
                        self.redraw_all();
                        return Some(format!("selfportrait:{reason}"));
                    }
                    Verdict::Beep { .. } => {
                        if self.big_scroll_mode && json_bool(ev, "card") != Some(true) {
                            self.big_scroll_lines.push("BEEEP".to_string());
                        } else {
                            self.push_rows("<!-- BEEEP -->", RowKind::Reject);
                        }
                        self.redraw_text();
                        return None;
                    }
                    Verdict::Allow => {}
                }
                // 2. Text-show lines skip the SVG whitelist and go to the terminal.
                if self.coop_mode {
                    if json_bool(ev, "card") != Some(true) {
                        self.myna.heading(&raw);
                        if let (Some((mac, pc)), Some(c)) = (coop_doing(&raw), self.coop_now.as_mut()) {
                            c.mac = mac;
                            c.pc = pc;
                            c.at = Instant::now();
                        }
                    }
                    // T-46: one line goes to ONE side. The fuse already ran above on the raw line.
                    if json_bool(ev, "card") == Some(true) {
                        let term = term_display(&raw);
                        let (tk, _) = term_kind(&term, false);
                        if !term.trim().is_empty() {
                            self.term_lines.push((term, tk));
                            if self.term_lines.len() > 40 {
                                self.term_lines.drain(..self.term_lines.len() - 40);
                            }
                        }
                    } else if self.big_scroll_mode {
                        let clean = term_display(&raw);
                        if !clean.trim().is_empty() {
                            self.big_scroll_lines.push(clean);
                            if self.big_scroll_lines.len() > 60 {
                                self.big_scroll_lines.drain(..self.big_scroll_lines.len() - 60);
                            }
                        }
                    } else {
                        let (shown, rk) = code_row_for_text(&raw);
                        self.push_rows(&shown, rk);
                    }
                    self.redraw_all();
                    return None;
                }
                if self.text_mode {
                    let term = term_display(&raw);
                    let (tk, next_punch) = term_kind(&term, self.await_punch);
                    self.await_punch = next_punch;
                    if !term.trim().is_empty() {
                        self.term_lines.push((term, tk));
                        if self.term_lines.len() > 40 {
                            self.term_lines.drain(..self.term_lines.len() - 40);
                        }
                    }
                    let (shown, rk) = code_row_for_text(&raw);
                    self.push_rows(&shown, rk);
                    self.redraw_all();
                    return None;
                }
                // 3. Whitelist.
                let shown = display_text(&raw);
                let vb = self.slot_mut(who).vb;
                match parse_line_vb(&raw, vb) {
                    Line::Elem(e) => {
                        if self.slot_mut(who).elems.len() < MAX_ELEMS {
                            raster_vb(&mut self.img, who, vb, &e);
                            self.slot_mut(who).elems.push(e);
                            self.elems_drawn += 1;
                            self.push_rows(&shown, RowKind::Code);
                        } else {
                            self.push_rows(&shown, RowKind::Reject);
                        }
                    }
                    Line::Head | Line::End => self.push_rows(&shown, RowKind::Code),
                    Line::Remark(_) => self.push_rows(&shown, RowKind::Remark),
                    Line::Reject => self.push_rows(&shown, RowKind::Reject),
                }
                self.redraw_text();
                None
            }
            "head" => {
                // Coop only: the piece's お題 is fixed (or changed) in the middle of a turn, so the heading follows now.
                if !self.coop_mode
                    || self.aborted_seg.as_deref() == Some(seg.as_str())
                    || self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) != Some((who, seg.as_str()))
                {
                    return None;
                }
                let raw = json_str(ev, "label_ja").filter(|s| !s.is_empty())?;
                // Same rule as the start event: model text, hard ban or beep shows BEEEP, never the words.
                let label_ja = match crate::fuse::check_text(&raw, false) {
                    Verdict::Allow => raw,
                    _ => "BEEEP".to_string(),
                };
                self.caption_ja = label_ja.clone();
                self.slot_mut(who).label_ja = label_ja;
                self.redraw_all();
                None
            }
            "desk" => {
                // P 12/6 11:21: the whole code as bars (shape only, no characters). Replaces the previous desk.
                if !self.coop_mode
                    || self.aborted_seg.as_deref() == Some(seg.as_str())
                    || self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) != Some((who, seg.as_str()))
                {
                    return None;
                }
                let shape = json_str(ev, "shape").unwrap_or_default();
                let mark = json_str(ev, "mark").unwrap_or_default();
                let meta = json_str(ev, "meta").unwrap_or_default();
                self.desk = Some(Desk::parse(&shape, &mark, &meta));
                None
            }
            "code" => {
                // One code line: m = "indent:length:index:new". new=1 -> a line being written now (adds a bar);
                // new=0 -> a line of the current code for the zoom window. The text goes through the fuse like a line.
                if !self.coop_mode
                    || self.aborted_seg.as_deref() == Some(seg.as_str())
                    || self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) != Some((who, seg.as_str()))
                {
                    return None;
                }
                let m = json_str(ev, "m").unwrap_or_default();
                let f: Vec<usize> = m.split(':').map(|t| t.trim().parse::<usize>().unwrap_or(0)).collect();
                let get = |k: usize| f.get(k).copied().unwrap_or(0);
                let raw = json_str(ev, "text").unwrap_or_default();
                let shown = if raw.trim().is_empty() {
                    None
                } else {
                    match check_english_line(&raw, true) {
                        Verdict::Block { reason } => {
                            self.aborted_seg = Some(seg);
                            self.drawing = None;
                            self.take_target = None;
                            self.slot_mut(who).elems.clear();
                            self.text_mode = false;
                            self.coop_mode = false;
                            self.term_lines.clear();
                            self.rows.clear();
                            self.desk = None;
                            self.redraw_all();
                            return Some(format!("selfportrait:{reason}"));
                        }
                        Verdict::Beep { .. } => Some("BEEEP".to_string()),
                        Verdict::Allow => Some(display_text(&raw).chars().take(CODE_COLS).collect::<String>()),
                    }
                };
                // New, allowed edit rows only. Never train on the old-code zoom, cards or "+ ..." echoes.
                if f.len() == 4 && get(3) == 1 && get(1) > 0 && get(2) == 0
                    && m.split(':').all(|v| v.parse::<usize>().is_ok())
                    && json_bool(ev, "card") != Some(true)
                {
                    if shown.as_deref() == Some("BEEEP") {
                        self.myna.reset();
                    } else if shown.is_some() {
                        self.myna.code(&raw);
                    }
                }
                // The zoom keeps the indent (spaces only; the text itself already passed the fuse).
                let shown = shown.map(|t| {
                    if t == "BEEEP" {
                        t
                    } else {
                        let pad = " ".repeat(get(0).min(DESK_ZOOM_IND_MAX));
                        format!("{pad}{t}").chars().take(CODE_COLS).collect()
                    }
                });
                let d = self.desk.get_or_insert_with(Desk::default);
                if get(3) == 1 {
                    if d.bars.len() < DESK_LINES_MAX {
                        d.bars.push((get(0).min(255) as u8, get(1).min(255) as u8, true));
                    }
                    if get(1) > 0 {
                        d.streamed += 1;
                        if self.coop_now.as_ref().is_some_and(|c| c.coder == "maru3") {
                            let keys = self.mac_typing.map_or(0, |t| t.keys).wrapping_add(1);
                            self.mac_typing = Some(MacTyping { at: Instant::now(), keys });
                        }
                    }
                    if let Some(t) = shown {
                        let i = d.bars.len().saturating_sub(1);
                        d.push_zoom(i, t);
                    }
                } else if let Some(t) = shown {
                    d.push_zoom(get(2), t);
                }
                None
            }
            "reset" => {
                // T-46 (coop only): clear the centre card and/or the left code column at the start of a turn.
                if !self.coop_mode
                    || self.aborted_seg.as_deref() == Some(seg.as_str())
                    || self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) != Some((who, seg.as_str()))
                {
                    return None;
                }
                if json_bool(ev, "card") == Some(true) {
                    self.term_lines.clear();
                }
                if json_bool(ev, "code") == Some(true) {
                    self.myna.reset();
                    self.rows.clear();
                    self.big_scroll_lines.clear();
                }
                self.redraw_all();
                None
            }
            "end" => {
                if self.drawing.as_ref().map(|(w, s)| (*w, s.as_str())) == Some((who, seg.as_str())) {
                    self.myna.end(json_bool(ev, "ok") == Some(true));
                    self.drawing = None;
                    self.redraw_text();
                    // T-43: a partner portrait that ended cleanly (the writer said ok, nothing aborted) becomes the figure.
                    if let (Some(figure), true) = (self.take_target.take(), json_bool(ev, "ok") == Some(true)) {
                        let slot = self.slot_mut(who);
                        if slot.elems.len() >= AVATAR_MIN_ELEMS {
                            let (elems, vb) = (slot.elems.clone(), slot.vb);
                            self.pending_avatar.push(AvatarCmd::Install { figure, elems, vb });
                        }
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn image(&self) -> &[u8] {
        &self.img
    }
    /// Commands for the avatar transform since the last call (empty most of the time, no allocation then).
    pub fn take_avatar_cmds(&mut self) -> Vec<AvatarCmd> {
        std::mem::take(&mut self.pending_avatar)
    }
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
    }
    fn cursor_pos(&self) -> (i32, i32) {
        let start = self.rows.len().saturating_sub(CODE_ROWS);
        let shown = self.rows.len() - start;
        if shown == 0 {
            return (CODE_X0, CODE_Y0);
        }
        let last = &self.rows[self.rows.len() - 1].0;
        let col = (last.chars().count() as i32).min(CODE_COLS as i32 - 1);
        (CODE_X0 + col * font::CELL_W, CODE_Y0 + (shown as i32 - 1) * font::CELL_H)
    }
}

/// `"key": true|false` for our own one-line events.
pub fn json_bool(line: &str, key: &str) -> Option<bool> {
    let pat = format!("\"{key}\"");
    let at = line.find(&pat)? + pat.len();
    let rest = line[at..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// Minimal JSON string field reader for our own one-line events (`ensure_ascii` output from Python).
pub fn json_str(line: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let at = line.find(&pat)? + pat.len();
    let rest = line[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut it = rest.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => {}
                'u' => {
                    let h: String = it.by_ref().take(4).collect();
                    let cp = u32::from_str_radix(&h, 16).ok()?;
                    out.push(char::from_u32(cp).unwrap_or('?'));
                }
                o => out.push(o),
            },
            o => out.push(o),
        }
    }
    None
}

fn json_u64(line: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let at = line.find(&pat)? + pat.len();
    let rest = line[at..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

#[path = "tts_live.rs"]
mod tts_live;

// ------------------------------------------------------------------------------------------------ mc_changelog & live LLM I/O tracer (left column)

#[derive(Clone, Default)]
pub struct LlmIoTrace {
    pub ts_ms: u64,
    pub actor: String,
    pub actor_label: String,
    pub state: String,
    pub layer: String,
    pub turn: u64,
    pub max_turns: u64,
    pub lines: u64,
    pub title_ja: String,
    pub in_ja: String,
    pub in_en: String,
    pub out_ja: String,
    pub out_en: String,
    pub vision_ts_ms: u64,
    pub updated_ts_ms: u64,
    pub updated_badge: String,
    pub showcase_active: bool,
    pub showcase_title: String,
}

#[derive(Clone)]
struct ChangelogEntry {
    ts: String,
    layer: String,
    lines: u64,
    delta: String,
    text_ja: String,
    text: String,
}

#[derive(Default)]
struct ChangelogWatch {
    sig: Option<(u64, std::time::SystemTime)>,
    trace_sig: Option<(u64, std::time::SystemTime)>,
    entries: Vec<ChangelogEntry>,
    off: bool,
}

static CHANGELOG_WATCH: Mutex<Option<ChangelogWatch>> = Mutex::new(None);
static CHANGELOG_SNAP: Mutex<Option<std::sync::Arc<Vec<u8>>>> = Mutex::new(None);
static LIVE_IO_TRACE: Mutex<Option<LlmIoTrace>> = Mutex::new(None);

/// Latest parsed `<work>/llm_io_trace.json` for zero-I/O canvas overlays in `browser_src.rs`.
pub fn live_io_trace() -> Option<LlmIoTrace> {
    LIVE_IO_TRACE.lock().ok().and_then(|g| g.clone())
}

fn left_changelog_off(work_dir: &Path) -> bool {
    if let Ok(v) = std::env::var("LEFT_CHANGELOG") {
        if matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no") {
            return true;
        }
    }
    work_dir.join("left_changelog.off").exists()
}

fn wrap_cols(text: &str, cols: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if word.chars().count() <= cols {
                cur.push_str(word);
            } else {
                for ch in word.chars() {
                    cur.push(ch);
                    if cur.chars().count() >= cols {
                        out.push(std::mem::take(&mut cur));
                    }
                }
            }
        } else if cur.chars().count() + 1 + word.chars().count() <= cols {
            cur.push(' ');
            cur.push_str(word);
        } else {
            out.push(std::mem::take(&mut cur));
            if word.chars().count() <= cols {
                cur.push_str(word);
            } else {
                for ch in word.chars() {
                    cur.push(ch);
                    if cur.chars().count() >= cols {
                        out.push(std::mem::take(&mut cur));
                    }
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn draw_box_border(img: &mut [u8], x: i32, y: i32, w: i32, h: i32, bg: [u8; 3], border: [u8; 3]) {
    fill(img, x, y, w, h, bg);
    fill(img, x, y, w, 1, border);
    fill(img, x, y + h - 1, w, 1, border);
    fill(img, x, y, 1, h, border);
    fill(img, x + w - 1, y, 1, h, border);
}

fn rasterize_changelog(entries: &[ChangelogEntry], trace: Option<&LlmIoTrace>) -> Vec<u8> {
    let mut img = vec![0u8; (PANEL_W * PANEL_H * 3) as usize];
    fill(&mut img, 0, 0, PANEL_W, PANEL_H, SIDE);
    if entries.is_empty() && trace.is_none() {
        return img;
    }
    const CARD_X: i32 = 12;
    const CARD_W: i32 = PANEL_W - 24; // 413

    // ---- Top section (y = 12..302): Live LLM IN -> OUT Pipeline Card ----
    if let Some(tr) = trace {
        const IO_Y: i32 = 12;
        const IO_H: i32 = 286;
        let actor_col = match tr.actor.as_str() {
            "PC_VLM" => [70, 225, 255],
            "PC_REV" => [110, 185, 255],
            "MAC_CODE" => [250, 195, 85],
            "MC" => [205, 145, 255],
            _ => [150, 215, 190],
        };
        draw_box_border(&mut img, CARD_X, IO_Y, CARD_W, IO_H, [13, 20, 36], actor_col);

        // Header: LIVE LLM I/O + Turn & lines
        draw_text(&mut img, CARD_X + 10, IO_Y + 9, "LIVE LLM I/O", [125, 215, 255]);
        let prog = if tr.max_turns > 0 {
            format!("T{}/{}  {}L", tr.turn, tr.max_turns, tr.lines)
        } else if tr.lines > 0 {
            format!("{}L", tr.lines)
        } else {
            String::new()
        };
        if !prog.is_empty() {
            let pw = (prog.len() as i32) * font::CELL_W;
            draw_text(&mut img, CARD_X + CARD_W - pw - 10, IO_Y + 9, &prog, [220, 232, 248]);
        }

        // Progress bar (y = IO_Y + 30)
        if tr.max_turns > 0 {
            let bar_x = CARD_X + 10;
            let bar_w = CARD_W - 20;
            fill(&mut img, bar_x, IO_Y + 30, bar_w, 5, [30, 42, 66]);
            let frac = (tr.turn.min(tr.max_turns) as f32) / (tr.max_turns as f32);
            let fw = ((bar_w as f32) * frac).round() as i32;
            if fw > 0 {
                fill(&mut img, bar_x, IO_Y + 30, fw.min(bar_w), 5, [90, 215, 165]);
            }
        }

        // 3-Layer lamps + Active Actor badge (y = IO_Y + 42)
        let mut lx = CARD_X + 10;
        for (tag, col) in [
            ("LOGIC", [110, 195, 255]),
            ("VISUAL", [110, 225, 160]),
            ("SHADER", [250, 190, 90]),
        ] {
            let active = tr.layer.eq_ignore_ascii_case(tag);
            let pw = (tag.len() as i32) * font::CELL_W + 12;
            let bg = if active { [28, 46, 76] } else { [18, 24, 38] };
            let bd = if active { col } else { [46, 56, 74] };
            let fg = if active { col } else { [110, 122, 142] };
            draw_box_border(&mut img, lx, IO_Y + 42, pw, 22, bg, bd);
            draw_text(&mut img, lx + 6, IO_Y + 46, tag, fg);
            lx += pw + 6;
        }

        // Active Actor + State line (y = IO_Y + 72)
        let actor_txt = if tr.actor_label.is_empty() {
            tr.actor.as_str()
        } else {
            tr.actor_label.as_str()
        };
        let state_col = match tr.state.as_str() {
            "WORKING" => [255, 215, 95],
            "RETRY" => [255, 120, 110],
            _ => [110, 235, 165],
        };
        let status_line = format!("{}  [{}]", actor_txt, if tr.state.is_empty() { "LIVE" } else { tr.state.as_str() });
        draw_text(&mut img, CARD_X + 10, IO_Y + 72, &display_text(&status_line), state_col);

        // IN -> Box (y = IO_Y + 96..182)
        draw_box_border(&mut img, CARD_X + 8, IO_Y + 96, CARD_W - 16, 86, [17, 29, 52], [65, 130, 210]);
        draw_text(&mut img, CARD_X + 16, IO_Y + 102, "IN -> INPUT SENT", [110, 205, 255]);
        if !tr.in_ja.is_empty() {
            crate::nukumi_outfit::draw_ui_text_fit(
                &mut img,
                PANEL_W,
                PANEL_H,
                CARD_X + 16,
                IO_Y + 122,
                &tr.in_ja,
                [242, 247, 255],
                CARD_W - 32,
            );
        }
        if !tr.in_en.is_empty() {
            draw_text(&mut img, CARD_X + 16, IO_Y + 154, &display_text(&tr.in_en), [168, 198, 235]);
        }

        // OUT <- Box (y = IO_Y + 190..276)
        let out_bd = if tr.state == "RETRY" { [220, 95, 90] } else { [75, 185, 135] };
        draw_box_border(&mut img, CARD_X + 8, IO_Y + 190, CARD_W - 16, 86, [15, 32, 34], out_bd);
        draw_text(&mut img, CARD_X + 16, IO_Y + 196, "OUT <- MODEL OUTPUT", [115, 235, 175]);
        if !tr.out_ja.is_empty() {
            crate::nukumi_outfit::draw_ui_text_fit(
                &mut img,
                PANEL_W,
                PANEL_H,
                CARD_X + 16,
                IO_Y + 216,
                &tr.out_ja,
                [242, 252, 245],
                CARD_W - 32,
            );
        }
        if !tr.out_en.is_empty() {
            draw_text(&mut img, CARD_X + 16, IO_Y + 248, &display_text(&tr.out_en), [172, 224, 195]);
        }
    }

    // ---- Bottom section (y = 312..706): Bilingual LIVE DIFFS (LATEST 3) ----
    if entries.is_empty() {
        return img;
    }
    const CARD_H: i32 = 112;
    const CARD_GAP: i32 = 10;
    const HEADER_H: i32 = 28;
    let shown = entries.len().min(3) as i32;
    let total_h = HEADER_H + shown * CARD_H + (shown - 1).max(0) * CARD_GAP;
    let y_start = (PANEL_H - total_h - 12).max(310);

    draw_text(&mut img, CARD_X, y_start, "LIVE DIFFS (LATEST 3)", [120, 210, 255]);
    fill(&mut img, CARD_X, y_start + 20, CARD_W, 1, [48, 66, 98]);

    for (idx, item) in entries.iter().take(3).enumerate() {
        let cy = y_start + HEADER_H + idx as i32 * (CARD_H + CARD_GAP);
        let (bg, border) = if idx == 0 {
            ([18, 28, 48], [72, 130, 210])
        } else {
            ([12, 16, 28], [40, 48, 64])
        };
        draw_box_border(&mut img, CARD_X, cy, CARD_W, CARD_H, bg, border);

        let layer_col = match item.layer.as_str() {
            "LOGIC" => [110, 195, 255],
            "VISUAL" => [110, 225, 160],
            "SHADER" => [250, 190, 90],
            _ => [180, 195, 220],
        };
        let delta_part = if item.delta.is_empty() {
            String::new()
        } else {
            format!(" {}", item.delta)
        };
        let meta = if item.lines > 0 {
            format!("[{}] {}{}  ({}L)", item.ts, item.layer, delta_part, item.lines)
        } else {
            format!("[{}] {}{}", item.ts, item.layer, delta_part)
        };
        draw_text(&mut img, CARD_X + 10, cy + 8, &meta, layer_col);

        let body_col = if idx == 0 { [238, 244, 252] } else { [196, 206, 222] };
        let en_y = if !item.text_ja.is_empty() {
            crate::nukumi_outfit::draw_ui_text_fit(
                &mut img,
                PANEL_W,
                PANEL_H,
                CARD_X + 10,
                cy + 28,
                &item.text_ja,
                if idx == 0 { [250, 252, 255] } else { [212, 222, 236] },
                CARD_W - 20,
            );
            cy + 58
        } else {
            cy + 32
        };
        let max_en_rows = if !item.text_ja.is_empty() { 2 } else { 3 };
        let rows = wrap_cols(&item.text, 42);
        for (r_idx, line) in rows.iter().take(max_en_rows).enumerate() {
            draw_text(&mut img, CARD_X + 10, en_y + r_idx as i32 * (font::CELL_H + 2), line, body_col);
        }
    }
    img
}

fn parse_io_trace(raw: &str, res: &mut PollResult) -> Option<LlmIoTrace> {
    let in_en_raw = json_str(raw, "in_en").unwrap_or_default();
    let out_en_raw = json_str(raw, "out_en").unwrap_or_default();
    for s in [&in_en_raw, &out_en_raw] {
        if !s.is_empty() {
            if let Verdict::Block { reason } = check_english(s) {
                res.nice_boat.get_or_insert(format!("llm_io_trace:{reason}"));
                return None;
            }
        }
    }
    Some(LlmIoTrace {
        ts_ms: json_u64(raw, "ts_ms").unwrap_or(0),
        actor: display_text(&json_str(raw, "actor").unwrap_or_default()),
        actor_label: display_text(&json_str(raw, "actor_label").unwrap_or_default()),
        state: display_text(&json_str(raw, "state").unwrap_or_default()),
        layer: display_text(&json_str(raw, "layer").unwrap_or_default()),
        turn: json_u64(raw, "turn").unwrap_or(0),
        max_turns: json_u64(raw, "max_turns").unwrap_or(0),
        lines: json_u64(raw, "lines").unwrap_or(0),
        title_ja: json_str(raw, "title_ja").unwrap_or_default(),
        in_ja: json_str(raw, "in_ja").unwrap_or_default(),
        in_en: display_text(&in_en_raw),
        out_ja: json_str(raw, "out_ja").unwrap_or_default(),
        out_en: display_text(&out_en_raw),
        vision_ts_ms: json_u64(raw, "vision_ts_ms").unwrap_or(0),
        updated_ts_ms: json_u64(raw, "updated_ts_ms").unwrap_or(0),
        updated_badge: display_text(&json_str(raw, "updated_badge").unwrap_or_default()),
        showcase_active: json_bool(raw, "showcase_active").unwrap_or(false),
        showcase_title: json_str(raw, "showcase_title").unwrap_or_default(),
    })
}

fn poll_changelog(work_dir: &Path, res: &mut PollResult) {
    let off = left_changelog_off(work_dir);
    let path = work_dir.join("mc_changelog.jsonl");
    let trace_path = work_dir.join("llm_io_trace.json");
    let meta = if off { None } else { std::fs::metadata(&path).ok() };
    let sig = meta.and_then(|m| m.modified().ok().map(|t| (m.len(), t)));
    let tmeta = if off { None } else { std::fs::metadata(&trace_path).ok() };
    let tsig = tmeta.and_then(|m| m.modified().ok().map(|t| (m.len(), t)));

    let mut cw = CHANGELOG_WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let st = cw.get_or_insert_with(ChangelogWatch::default);
    if off {
        if !st.off {
            st.off = true;
            st.sig = None;
            st.trace_sig = None;
            st.entries.clear();
            *CHANGELOG_SNAP.lock().unwrap_or_else(|e| e.into_inner()) = None;
            *LIVE_IO_TRACE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        return;
    }
    st.off = false;
    let cl_changed = sig != st.sig;
    let tr_changed = tsig != st.trace_sig;
    if !cl_changed && !tr_changed {
        return;
    }
    st.sig = sig;
    st.trace_sig = tsig;
    let prev_entries = st.entries.clone();
    drop(cw);

    let entries = if cl_changed {
        let mut parsed = Vec::new();
        if sig.is_some() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                for line in raw.lines().filter(|l| !l.trim().is_empty()).take(3) {
                    let text_raw = json_str(line, "text").unwrap_or_default();
                    let text_ja = json_str(line, "text_ja").unwrap_or_default();
                    if text_raw.is_empty() && text_ja.is_empty() {
                        continue;
                    }
                    if !text_raw.is_empty() {
                        if let Verdict::Block { reason } = check_english(&text_raw) {
                            res.nice_boat.get_or_insert(format!("mc_changelog:{reason}"));
                            continue;
                        }
                    }
                    let ts = display_text(&json_str(line, "ts").unwrap_or_else(|| "--:--".into()));
                    let layer = display_text(&json_str(line, "layer").unwrap_or_else(|| "PIECE".into()));
                    let delta = display_text(&json_str(line, "delta").unwrap_or_default());
                    let lines = json_u64(line, "lines").unwrap_or(0);
                    let text = display_text(&text_raw);
                    if !text.is_empty() || !text_ja.is_empty() {
                        parsed.push(ChangelogEntry { ts, layer, lines, delta, text_ja, text });
                    }
                }
            }
        }
        if let Ok(mut cw2) = CHANGELOG_WATCH.lock() {
            if let Some(st2) = cw2.as_mut() {
                st2.entries = parsed.clone();
            }
        }
        parsed
    } else {
        prev_entries
    };

    let trace_opt = if tr_changed {
        let parsed = if tsig.is_some() {
            std::fs::read_to_string(&trace_path)
                .ok()
                .and_then(|raw| parse_io_trace(&raw, res))
        } else {
            None
        };
        *LIVE_IO_TRACE.lock().unwrap_or_else(|e| e.into_inner()) = parsed.clone();
        parsed
    } else {
        live_io_trace()
    };

    let snap = if entries.is_empty() && trace_opt.is_none() {
        None
    } else {
        Some(std::sync::Arc::new(rasterize_changelog(&entries, trace_opt.as_ref())))
    };
    *CHANGELOG_SNAP.lock().unwrap_or_else(|e| e.into_inner()) = snap;
}

// ------------------------------------------------------------------------------------------------ globals

struct Watch {
    path: PathBuf,
    pos: u64,
    last_poll: Option<Instant>,
}

static PANEL: OnceLock<Mutex<Panel>> = OnceLock::new();

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

fn panel() -> &'static Mutex<Panel> {
    PANEL.get_or_init(|| Mutex::new(Panel::new()))
}

pub fn events_path(work_dir: &Path) -> PathBuf {
    work_dir.join("selfportrait").join("events.jsonl")
}

/// Called from the control loop. Cheap when idle: at most one `stat` per 200 ms.
pub fn poll(work_dir: &Path, now: Instant) -> PollResult {
    let mut g = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let w = g.get_or_insert_with(|| {
        let path = events_path(work_dir);
        // Start at the end: a restart does not replay an old drawing.
        let pos = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Watch { path, pos, last_poll: None }
    });
    if w.last_poll.is_some_and(|t| now.duration_since(t) < POLL_EVERY) {
        return PollResult::default();
    }
    w.last_poll = Some(now);
    let mut res = PollResult::default();
    poll_changelog(work_dir, &mut res);
    tts_live::poll(work_dir, &mut res);
    let Ok(meta) = std::fs::metadata(&w.path) else { return res };
    let len = meta.len();
    if len < w.pos {
        let mut p = panel().lock().unwrap_or_else(|e| e.into_inner());
        crate::myna::publish(&mut p.myna, true);
        w.pos = 0; // the writer started a fresh file
    }
    if len == w.pos {
        return res;
    }
    let Ok(bytes) = read_from(&w.path, w.pos, (len - w.pos).min(1 << 20)) else { return res };
    let Some(nl) = bytes.iter().rposition(|&b| b == b'\n') else { return res };
    w.pos += nl as u64 + 1;
    drop(g);
    let text = String::from_utf8_lossy(&bytes[..nl + 1]).into_owned();
    let mut p = panel().lock().unwrap_or_else(|e| e.into_inner());
    for ev in text.lines().filter(|l| !l.trim().is_empty()) {
        res.lines += 1;
        if let Some(reason) = p.apply_event(ev) {
            // T-46: tell the writer which take tripped the fuse, so it can roll its saved state back (no replay of the same text).
            if let Some(seg) = p.aborted_seg.as_deref() {
                append_blocked(work_dir, seg, &reason);
            }
            res.nice_boat.get_or_insert(reason);
        }
    }
    if res.lines > 0 {
        publish(&p);
    }
    crate::myna::publish(&mut p.myna, res.nice_boat.is_some());
    let cmds = p.take_avatar_cmds();
    drop(p);
    crate::avatar::queue(cmds);
    res
}

/// `<work>/selfportrait/blocked.jsonl`: one line per take the fuse stopped (`seg` + reason). Only ids and the fuse's own reason; never the text.
pub fn blocked_line(seg: &str, reason: &str) -> String {
    let clean = |t: &str| -> String { t.chars().filter(|c| c.is_ascii_alphanumeric() || "-_:. ".contains(*c)).take(80).collect() };
    format!("{{\"seg\": \"{}\", \"reason\": \"{}\"}}\n", clean(seg), clean(reason))
}

pub fn append_blocked(work_dir: &Path, seg: &str, reason: &str) {
    use std::io::Write;
    let path = work_dir.join("selfportrait").join("blocked.jsonl");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(blocked_line(seg, reason).as_bytes());
    }
}

fn read_from(path: &Path, pos: u64, n: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    f.seek(SeekFrom::Start(pos))?;
    let mut buf = vec![0u8; n as usize];
    let got = f.read(&mut buf)?;
    buf.truncate(got);
    Ok(buf)
}

/// What the render thread sees: the last finished picture (shared, never copied per frame except into the frame).
#[derive(Clone)]
struct Snap {
    img: std::sync::Arc<Vec<u8>>,
    drawing: bool,
    cursor: (i32, i32),
}

static SNAP: Mutex<Option<Snap>> = Mutex::new(None);

fn publish(p: &Panel) {
    let snap = if p.visible {
        Some(Snap { img: std::sync::Arc::new(p.img.clone()), drawing: p.is_drawing(), cursor: p.cursor_pos() })
    } else {
        None
    };
    *SNAP.lock().unwrap_or_else(|e| e.into_inner()) = snap;
    *GALLERY.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.gallery_snap());
    *COOP_NOW.lock().unwrap_or_else(|e| e.into_inner()) = p.coop_now.clone();
    *MAC_TYPING.lock().unwrap_or_else(|e| e.into_inner()) = p.mac_typing;
}

/// Per frame: copy the cached panel into the left column (row memcpy) and blink the cursor while drawing.
/// Nothing is parsed or rasterised here; the lock is held only to clone an `Arc`.
pub fn draw_panel(buf: &mut [u8], frame_idx: u64) {
    let snap = SNAP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(snap) = snap else { return };
    blit(buf, &snap.img);
    if snap.drawing && (frame_idx / 12) % 2 == 0 {
        let (cx, cy) = (snap.cursor.0 + font::CELL_W, snap.cursor.1);
        for y in cy + 2..cy + font::CELL_H - 2 {
            let row = y as usize * FRAME_W * 3;
            for x in cx + 1..(cx + font::CELL_W - 1).min(PANEL_W) {
                let i = row + x as usize * 3;
                if i + 3 <= buf.len() {
                    buf[i..i + 3].copy_from_slice(&[240, 240, 240]);
                }
            }
        }
    }
}

fn blit(buf: &mut [u8], img: &[u8]) {
    let rw = (PANEL_W * 3) as usize;
    for y in 0..PANEL_H as usize {
        let d = y * FRAME_W * 3;
        if d + rw <= buf.len() {
            buf[d..d + rw].copy_from_slice(&img[y * rw..y * rw + rw]);
        }
    }
}

// ------------------------------------------------------------------------------------------------ T-45 gallery (cached; rebuilt only when a take changes)

/// One artefact card (RGB), built once when the slot changes, then row-copied per frame.
#[derive(Clone)]
pub struct ArtifactCard {
    pub img: std::sync::Arc<Vec<u8>>,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone)]
struct Gallery {
    mac: Option<ArtifactCard>,
    pc: Option<ArtifactCard>,
    text: Option<ArtifactCard>,
    /// Full-height left column: live code or big-scroll dialogue. `PANEL_W` x `code_h` RGB.
    code: std::sync::Arc<Vec<u8>>,
    code_h: i32,
    big_scroll: bool,
    /// Target Y offset (in full 2x pixels) to focus on when `[ANSWER]` arrives.
    big_scroll_focus_y: i32,
    /// Content hash of `big_scroll_lines` so animations trigger only when dialogue text changes.
    big_scroll_sig: u64,
    r_reg: String,
    w_reg: String,
    drawing: bool,
    /// Cursor in the code column (already offset to the full-height layout).
    cursor: (i32, i32),
}

static GALLERY: Mutex<Option<Gallery>> = Mutex::new(None);
/// `(last_sig, start_frame, from_y, last_y)` for snappy ease-out glide on `big_scroll` updates.
static BIG_SCROLL_ANIM: Mutex<(u64, u64, i32, i32)> = Mutex::new((0, 0, 0, 0));

const CODE_TOP: i32 = 40; // room for a 2-line header above the live code (non-coop takes)
/// Widest the Japanese heading may be in the left column (10 px margin each side); longer is shrunk, then cut with "…".
const HEAD_MAX_W: i32 = PANEL_W - 20;
const CODE_BG: [u8; 3] = [8, 10, 18];
/// Coop left column starts at the very top (P 12/6 10:21: いっちゃん上から). No heading gap.
const COOP_CODE_TOP: i32 = 0;
/// Two-line "what this column is" caption at the bottom of the coop left column, drawn under the code.
pub const DESK_CAPTION_JA: &str = "二台の共通作業机：ゴール・進み・コード";
pub const DESK_CAPTION_EN: &str = "Shared desk: goal, progress and code";
pub const DESK_CAPTION_JA_Y: i32 = PANEL_H - 4 - (crate::nukumi_outfit::GLYPH_CELL as i32) * 2;
pub const DESK_CAPTION_EN_Y: i32 = PANEL_H - 4 - (crate::nukumi_outfit::GLYPH_CELL as i32);
const DESK_CAPTION_FG: [u8; 3] = [168, 176, 188];
// P 12/6 11:21: bottom third = zoom window on the lines written last, top two thirds = where that is in the whole code.
const DESK_SPLIT_Y: i32 = 480;
const DESK_ZOOM_Y0: i32 = DESK_SPLIT_Y + 4;
const DESK_ZOOM_ROWS: usize = ((PANEL_H - DESK_ZOOM_Y0 - 2) / font::CELL_H) as usize;
const DESK_COUNT_Y: i32 = DESK_SPLIT_Y - 28;
const DESK_HEAD_MAX: usize = 8;
const DESK_HEAD_FIRST: usize = 4;
const DESK_VIEW_GAP: i32 = 6;
const DESK_PITCH_MAX: f32 = 4.0;
const DESK_BAR_X0: i32 = 12;
const DESK_PX_PER_COL: i32 = 5;
/// Zoom rows keep the code's indent, up to this many spaces.
const DESK_ZOOM_IND_MAX: usize = 12;
pub const DESK_LINES_MAX: usize = 900;
const DESK_BAR_BASE: [u8; 3] = [74, 86, 112];
const DESK_BAR_NEW: [u8; 3] = [110, 214, 140];
const DESK_FRAME: [u8; 3] = [240, 196, 80];
const DESK_FRAME_DIM: [u8; 3] = [150, 122, 50];
const DESK_FRAME_BG: [u8; 3] = [34, 32, 26];
const DESK_COUNT_FG: [u8; 3] = [214, 220, 228];
const DESK_ZOOM_BG: [u8; 3] = [14, 18, 30];

impl Panel {
    fn gallery_snap(&self) -> Gallery {
        let text = if self.text_mode {
            self.build_text_card()
        } else {
            None
        };
        let (code, code_h, big_scroll_focus_y, big_scroll_sig) = if self.big_scroll_mode {
            self.build_big_scroll_column()
        } else {
            (self.build_code_column(), PANEL_H, 0, 0)
        };
        Gallery {
            mac: if self.text_mode { None } else { self.build_art_card(Who::Mac) },
            pc: if self.text_mode { None } else { self.build_art_card(Who::Pc) },
            text,
            code: std::sync::Arc::new(code),
            code_h,
            big_scroll: self.big_scroll_mode,
            big_scroll_focus_y,
            big_scroll_sig,
            r_reg: self.r_reg.clone(),
            w_reg: self.w_reg.clone(),
            drawing: self.is_drawing(),
            cursor: self.code_cursor_full(),
        }
    }

    fn build_art_card(&self, who: Who) -> Option<ArtifactCard> {
        let slot = match who {
            Who::Mac => &self.mac,
            Who::Pc => &self.pc,
        };
        if slot.elems.is_empty() {
            return None;
        }
        let (w, h) = (GALLERY_CARD_W, GALLERY_CARD_H);
        let mut img = vec![0u8; (w * h * 3) as usize];
        card_fill(&mut img, w, h, 0, 0, w, h, [16, 18, 28]);
        card_fill(&mut img, w, h, 2, 2, w - 4, h - 4, [20, 22, 34]);
        let ja_lines = if !slot.label_ja.is_empty() {
            crate::nukumi_outfit::wrap_ui_text(&slot.label_ja, w - 16, 4).len().max(1)
        } else {
            0
        };
        let en_lines = if !slot.label_en.is_empty() {
            crate::nukumi_outfit::wrap_ui_text(&slot.label_en, w - 16, 4).len().max(1)
        } else {
            0
        };
        let en_y = if ja_lines > 0 { 6 + ja_lines as i32 * 18 + 2 } else { 24 };
        let cap_h = (en_y + en_lines as i32 * 18 + 4).max(44);
        card_fill(&mut img, w, h, 2, 2, w - 4, cap_h, [12, 14, 22]);
        let col = who.name_colour();
        if !slot.label_ja.is_empty() {
            crate::nukumi_outfit::draw_ui_text_wrap(&mut img, w, h, 8, 6, &slot.label_ja, col, w - 16, 18, 4);
        }
        if !slot.label_en.is_empty() {
            crate::nukumi_outfit::draw_ui_text_wrap(&mut img, w, h, 8, en_y, &slot.label_en, col, w - 16, 18, 4);
        }
        let art_y = cap_h + 4;
        let art_h = h - art_y - 4;
        let art_w = w - 8;
        let (vw, vh) = slot.vb;
        let k = (art_w as f32 / vw.max(1) as f32).min(art_h as f32 / vh.max(1) as f32);
        let ox = 4.0 + (art_w as f32 - vw as f32 * k) / 2.0;
        let oy = art_y as f32 + (art_h as f32 - vh as f32 * k) / 2.0;
        // Raster into a tight RGBA sprite, then blit into the card (once per change, not per frame).
        let sw = (vw as f32 * k).ceil() as i32 + 1;
        let sh = (vh as f32 * k).ceil() as i32 + 1;
        let mut px = vec![0u8; (sw * sh * 4).max(0) as usize];
        for e in &slot.elems {
            raster_sprite(&mut px, sw, sh, k, slot.vb, e);
        }
        blit_rgba_into_rgb(&mut img, w, h, ox.round() as i32, oy.round() as i32, &px, sw, sh);
        Some(ArtifactCard { img: std::sync::Arc::new(img), w, h })
    }

    fn build_text_card(&self) -> Option<ArtifactCard> {
        if self.term_lines.is_empty() && self.caption_ja.is_empty() && self.caption_en.is_empty() {
            return None;
        }
        let w = (GALLERY_CARD_W * 2) + 8; // one full-width card
        let h = GALLERY_CARD_H;
        let mut img = vec![0u8; (w * h * 3) as usize];
        card_fill(&mut img, w, h, 0, 0, w, h, [16, 18, 28]);
        card_fill(&mut img, w, h, 2, 2, w - 4, h - 4, [12, 14, 20]);
        let col = [226, 232, 240];
        let mut en_y = 24;
        let mut body_y = 50;
        if !self.caption_ja.is_empty() {
            let drawn = crate::nukumi_outfit::draw_ui_text_wrap(&mut img, w, h, 8, 6, &self.caption_ja, col, w - 16, 18, 4);
            en_y = 6 + drawn.max(1) as i32 * 18 + 2;
            body_y = body_y.max(en_y + 6);
        }
        if !self.caption_en.is_empty() {
            let en_drawn = crate::nukumi_outfit::draw_ui_text_wrap(&mut img, w, h, 8, en_y, &self.caption_en, col, w - 16, 18, 4);
            body_y = body_y.max(en_y + en_drawn.max(1) as i32 * 18 + 6);
        }
        let mut y = body_y;
        for (line, kind) in self.term_lines.iter().rev().take(((h - 56) / 20) as usize).collect::<Vec<_>>().into_iter().rev() {
            let c = term_colour(*kind);
            // T-46: coop rows come from models; clip by pixel width so a wide line never spills out of the card.
            let shown = if self.coop_mode { clip_to_width(line, w - 16) } else { line.clone() };
            crate::nukumi_outfit::draw_ui_text(&mut img, w, h, 8, y, &shown, c, None);
            y += 20;
            if y + 18 > h - 4 {
                break;
            }
        }
        Some(ArtifactCard { img: std::sync::Arc::new(img), w, h })
    }

    /// Top of the live-code rows. Coop has no heading, so the first line starts at the top of the column
    /// (P 12/6 10:21). Other takes keep the 2-line heading above the rows.
    fn code_top(&self) -> i32 {
        if self.coop_mode { COOP_CODE_TOP } else { CODE_TOP }
    }

    fn code_row_count(&self) -> usize {
        ((PANEL_H - self.code_top()) / font::CELL_H) as usize
    }

    fn wrap_big_line(t: &str, max_w: i32) -> Vec<String> {
        let mut out = Vec::new();
        let mut acc = String::new();
        for ch in t.chars() {
            let trial = format!("{acc}{ch}");
            if !acc.is_empty() && crate::nukumi_outfit::text_width_cjk(&trial) > max_w {
                out.push(std::mem::take(&mut acc));
            }
            acc.push(ch);
        }
        if !acc.is_empty() {
            out.push(acc);
        }
        if out.is_empty() {
            out.push(String::new());
        }
        out
    }

    /// Render `big_scroll_lines` in 2x-scaled UI font onto a vertical strip (`PANEL_W` x `total_h`).
    /// Returns `(rgb, total_h, focus_y, sig)` where `focus_y` points to the `[ANSWER]` header once a real answer arrives.
    fn build_big_scroll_column(&self) -> (Vec<u8>, i32, i32, u64) {
        const HALF_W: i32 = PANEL_W / 2;
        const PAD_X: i32 = 6;
        const MAX_W: i32 = HALF_W - PAD_X * 2;
        const LINE_H: i32 = 22;
        const SECTION_GAP: i32 = 10;

        #[derive(Clone, Copy)]
        enum Item {
            Divider,
            Text([u8; 3]),
        }

        let mut layout: Vec<(Item, String)> = Vec::new();
        let mut body_col: [u8; 3] = [242, 246, 255];
        let mut sig: u64 = 0xcbf29ce484222325;
        let mut answer_item_idx: Option<usize> = None;

        for (raw_idx, raw) in self.big_scroll_lines.iter().enumerate() {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            for &b in trimmed.as_bytes() {
                sig ^= b as u64;
                sig = sig.wrapping_mul(0x100000001b3);
            }
            sig ^= 0xff;
            sig = sig.wrapping_mul(0x100000001b3);

            let header_col = if trimmed.starts_with("[ASK]") {
                body_col = [248, 250, 255];
                Some([255, 214, 102])
            } else if trimmed.starts_with("[ANSWER]") {
                body_col = [224, 246, 255];
                Some([103, 232, 249])
            } else if trimmed.starts_with("[REVIEW]") {
                body_col = [220, 248, 230];
                Some([110, 224, 148])
            } else if trimmed.starts_with("[TURN") {
                body_col = [232, 236, 244];
                Some([196, 181, 253])
            } else {
                None
            };
            if let Some(hc) = header_col {
                if !layout.is_empty() {
                    layout.push((Item::Divider, String::new()));
                }
                if trimmed.starts_with("[ANSWER]") {
                    let next_body = self
                        .big_scroll_lines
                        .get(raw_idx + 1)
                        .map(|s| s.trim())
                        .unwrap_or("");
                    if !next_body.is_empty() && !next_body.starts_with("(Searching") {
                        answer_item_idx = Some(layout.len());
                    }
                }
                for piece in Self::wrap_big_line(trimmed, MAX_W) {
                    layout.push((Item::Text(hc), piece));
                }
            } else {
                for piece in Self::wrap_big_line(trimmed, MAX_W) {
                    layout.push((Item::Text(body_col), piece));
                }
            }
        }

        let mut half_h: i32 = 10;
        for (item, _) in &layout {
            half_h += match item {
                Item::Divider => SECTION_GAP,
                Item::Text(_) => LINE_H,
            };
        }
        half_h = (half_h + 10).max(PANEL_H / 2);

        let mut small = vec![0u8; (HALF_W * half_h * 3) as usize];
        card_fill(&mut small, HALF_W, half_h, 0, 0, HALF_W, half_h, CODE_BG);

        let mut y: i32 = 8;
        let mut answer_y_half: Option<i32> = None;
        for (idx, (item, text)) in layout.iter().enumerate() {
            if answer_item_idx == Some(idx) {
                answer_y_half = Some(y);
            }
            match item {
                Item::Divider => {
                    card_fill(&mut small, HALF_W, half_h, PAD_X, y + 4, MAX_W, 1, [46, 56, 78]);
                    y += SECTION_GAP;
                }
                Item::Text(col) => {
                    crate::nukumi_outfit::draw_ui_text_cjk(
                        &mut small, HALF_W, half_h, PAD_X, y, text, *col, None,
                    );
                    y += LINE_H;
                }
            }
        }

        let total_h = (half_h * 2).max(PANEL_H);
        let max_scroll = (total_h - PANEL_H).max(0);
        let focus_y = answer_y_half
            .map(|ay| ((ay - 4).max(0) * 2).min(max_scroll))
            .unwrap_or(0);

        let mut out = vec![0u8; (PANEL_W * total_h * 3) as usize];
        card_fill(&mut out, PANEL_W, total_h, 0, 0, PANEL_W, total_h, CODE_BG);
        for sy in 0..half_h {
            let dy0 = sy * 2;
            for sx in 0..HALF_W {
                let si = ((sy * HALF_W + sx) * 3) as usize;
                let px = [small[si], small[si + 1], small[si + 2]];
                let dx0 = sx * 2;
                for oy in 0..2 {
                    let dy = dy0 + oy;
                    if dy >= total_h {
                        continue;
                    }
                    for ox in 0..2 {
                        let dx = dx0 + ox;
                        if dx >= PANEL_W {
                            continue;
                        }
                        let di = ((dy * PANEL_W + dx) * 3) as usize;
                        out[di..di + 3].copy_from_slice(&px);
                    }
                }
            }
        }
        (out, total_h, focus_y, sig)
    }

    fn build_code_column(&self) -> Vec<u8> {
        self.code_column_for(crate::air::blood_enabled())
    }

    fn code_column_for(&self, blood: bool) -> Vec<u8> {
        let mut img = vec![0u8; (PANEL_W * PANEL_H * 3) as usize];
        fill(&mut img, 0, 0, PANEL_W, PANEL_H, CODE_BG);
        if self.coop_mode {
            if let Some(d) = &self.desk {
                self.build_desk_column(&mut img, d);
                return img;
            }
        }
        // Coop: the お題 moved to the centre column (P 12/6 10:21). Draw what this column is at the
        // bottom first, with no backing box, so later rows of code paint over it and hide it.
        let mut extra_head_bottom: i32 = 0;
        if self.coop_mode {
            if !blood {
                crate::nukumi_outfit::draw_ui_text_fit(
                    &mut img, PANEL_W, PANEL_H, 10, DESK_CAPTION_JA_Y, DESK_CAPTION_JA, DESK_CAPTION_FG, HEAD_MAX_W,
                );
            }
            crate::nukumi_outfit::draw_ui_text(
                &mut img, PANEL_W, PANEL_H, 10, DESK_CAPTION_EN_Y, DESK_CAPTION_EN, DESK_CAPTION_FG, None,
            );
        } else {
            let (ja, en) = self.header_pair();
            let hc = [200, 206, 214];
            let mut en_y = 22;
            if !ja.is_empty() {
                let drawn = crate::nukumi_outfit::draw_ui_text_wrap(
                    &mut img, PANEL_W, PANEL_H, 10, 4, &ja, hc, HEAD_MAX_W, 20, 4,
                );
                en_y = 4 + drawn.max(1) as i32 * 20 + 2;
                extra_head_bottom = en_y + 2;
            }
            if !en.is_empty() {
                let en_drawn = crate::nukumi_outfit::draw_ui_text_wrap(
                    &mut img, PANEL_W, PANEL_H, 10, en_y, &en, hc, HEAD_MAX_W, 20, 4,
                );
                extra_head_bottom = extra_head_bottom.max(en_y + en_drawn.max(1) as i32 * 20 + 2);
            }
        }
        let top = self.code_top().max(extra_head_bottom);
        let rows = if extra_head_bottom > self.code_top() {
            ((PANEL_H - top) / font::CELL_H).max(1) as usize
        } else {
            self.code_row_count()
        };
        let start = self.rows.len().saturating_sub(rows);
        for (k, (text, kind)) in self.rows[start..].iter().enumerate() {
            let y = top + k as i32 * font::CELL_H;
            // A code row that reaches the caption band repaints its strip, so the caption sits behind the code.
            if self.coop_mode && y + font::CELL_H > DESK_CAPTION_JA_Y {
                fill(&mut img, 0, y, PANEL_W, font::CELL_H, CODE_BG);
            }
            // draw_code_row writes at CODE_X0, y with PANEL_W stride — that's our buffer too.
            draw_code_row(&mut img, y, text, *kind);
        }
        img
    }

    /// Head rows for the desk layout: goal, done condition, LINES, gaps/PICK, COMMENT… (no "+ " code rows,
    /// no separators, no remark). Too many -> the first DESK_HEAD_FIRST and the last ones.
    fn desk_head_rows(&self) -> Vec<&(String, RowKind)> {
        let keep: Vec<&(String, RowKind)> = self
            .rows
            .iter()
            .filter(|(t, _)| {
                let t = t.trim_start();
                !(t.starts_with("+ ") || t == "+" || t.starts_with("#---") || t.starts_with("# ---") || t.starts_with("<!--"))
            })
            .collect();
        if keep.len() <= DESK_HEAD_MAX {
            return keep;
        }
        let tail = DESK_HEAD_MAX - DESK_HEAD_FIRST;
        let mut out: Vec<&(String, RowKind)> = keep[..DESK_HEAD_FIRST].to_vec();
        out.extend_from_slice(&keep[keep.len() - tail..]);
        out
    }

    /// Bars area (y0, y1) for the desk layout, below the head rows.
    fn desk_view_y(&self) -> (i32, i32) {
        let head = self.desk_head_rows().len() as i32;
        (head * font::CELL_H + DESK_VIEW_GAP, DESK_COUNT_Y - DESK_VIEW_GAP)
    }

    fn desk_zoom_shown<'a>(d: &'a Desk) -> &'a [(usize, String)] {
        &d.zoom[d.zoom.len().saturating_sub(DESK_ZOOM_ROWS)..]
    }

    fn build_desk_column(&self, img: &mut [u8], d: &Desk) {
        // Caption first (no box): the zoom window covers it once it has lines.
        crate::nukumi_outfit::draw_ui_text_fit(
            img, PANEL_W, PANEL_H, 10, DESK_CAPTION_JA_Y, DESK_CAPTION_JA, DESK_CAPTION_FG, HEAD_MAX_W,
        );
        crate::nukumi_outfit::draw_ui_text(
            img, PANEL_W, PANEL_H, 10, DESK_CAPTION_EN_Y, DESK_CAPTION_EN, DESK_CAPTION_FG, None,
        );
        // 1. Head rows, compact, at the top.
        for (k, (text, kind)) in self.desk_head_rows().into_iter().enumerate() {
            draw_code_row(img, k as i32 * font::CELL_H, text, *kind);
        }
        // 2. The whole code as bars: one line = one bar, length = line length, left edge = indent.
        let (y0, y1) = self.desk_view_y();
        let n = d.bars.len();
        let zoom = Self::desk_zoom_shown(d);
        if n > 0 && y1 > y0 {
            let pitch = ((y1 - y0) as f32 / n as f32).min(DESK_PITCH_MAX);
            let bh = ((pitch * 0.6).round() as i32).max(1);
            let at = |i: usize| y0 + (i as f32 * pitch) as i32;
            if let (Some(lo), Some(hi)) = (zoom.iter().map(|z| z.0).min(), zoom.iter().map(|z| z.0).max()) {
                let (fy0, fy1) = (at(lo.min(n - 1)) - 2, at(hi.min(n - 1)) + bh + 2);
                fill(img, 4, fy0, PANEL_W - 8, fy1 - fy0, DESK_FRAME_BG);
            }
            for (i, &(ind, len, new)) in d.bars.iter().enumerate() {
                let x = DESK_BAR_X0 + ind as i32 * DESK_PX_PER_COL;
                let w = (len as i32 * DESK_PX_PER_COL).min(PANEL_W - 8 - x);
                if w > 0 {
                    fill(img, x, at(i), w, bh, if new { DESK_BAR_NEW } else { DESK_BAR_BASE });
                }
            }
            if let (Some(lo), Some(hi)) = (zoom.iter().map(|z| z.0).min(), zoom.iter().map(|z| z.0).max()) {
                let (fy0, fy1) = (at(lo.min(n - 1)) - 2, at(hi.min(n - 1)) + bh + 2);
                let (fx0, fx1) = (4, PANEL_W - 4);
                fill(img, fx0, fy0, fx1 - fx0, 2, DESK_FRAME);
                fill(img, fx0, fy1 - 2, fx1 - fx0, 2, DESK_FRAME);
                fill(img, fx0, fy0, 2, fy1 - fy0, DESK_FRAME);
                fill(img, fx1 - 2, fy0, 2, fy1 - fy0, DESK_FRAME);
                // A thin line from the frame down to the zoom window: this is what the window shows.
                fill(img, fx1 - 2, fy1, 2, DESK_SPLIT_Y - fy1, DESK_FRAME_DIM);
            }
        }
        // 3. Written-line count at the boundary.
        if n > 0 || d.lines > 0 {
            let col = if d.streamed > 0 { DESK_BAR_NEW } else { DESK_COUNT_FG };
            crate::nukumi_outfit::draw_ui_text(img, PANEL_W, PANEL_H, DESK_BAR_X0, DESK_COUNT_Y, &d.count_text(), col, None);
        }
        // 4. Zoom window: the last lines written (or the last changed lines), readable at the code font.
        if !zoom.is_empty() {
            fill(img, 0, DESK_SPLIT_Y, PANEL_W, PANEL_H - DESK_SPLIT_Y, DESK_ZOOM_BG);
            fill(img, 0, DESK_SPLIT_Y, PANEL_W, 2, DESK_FRAME_DIM);
            for (k, (_, text)) in zoom.iter().enumerate() {
                let kind = if text == "BEEEP" { RowKind::Reject } else { RowKind::Code };
                draw_code_row(img, DESK_ZOOM_Y0 + k as i32 * font::CELL_H, text, kind);
            }
        }
    }

    fn code_cursor_full(&self) -> (i32, i32) {
        if self.coop_mode {
            if let Some(d) = &self.desk {
                let zoom = Self::desk_zoom_shown(d);
                return match zoom.last() {
                    None => (CODE_X0, DESK_ZOOM_Y0),
                    Some((_, t)) => {
                        let col = (t.chars().count() as i32).min(CODE_COLS as i32 - 1);
                        (CODE_X0 + col * font::CELL_W, DESK_ZOOM_Y0 + (zoom.len() as i32 - 1) * font::CELL_H)
                    }
                };
            }
        }
        let top = self.code_top();
        let rows = self.code_row_count();
        let start = self.rows.len().saturating_sub(rows);
        let shown = self.rows.len() - start;
        if shown == 0 {
            return (CODE_X0, top);
        }
        let last = &self.rows[self.rows.len() - 1].0;
        let col = (last.chars().count() as i32).min(CODE_COLS as i32 - 1);
        (CODE_X0 + col * font::CELL_W, top + (shown as i32 - 1) * font::CELL_H)
    }
}

/// Longest prefix of `s` that is at most `max_w` px wide (the font is proportional).
fn clip_to_width(s: &str, max_w: i32) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        if crate::nukumi_outfit::text_width(&out) > max_w {
            out.pop();
            break;
        }
    }
    out
}

fn card_fill(img: &mut [u8], bw: i32, bh: i32, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
    for yy in y.max(0)..(y + h).min(bh) {
        for xx in x.max(0)..(x + w).min(bw) {
            let i = ((yy * bw + xx) * 3) as usize;
            if i + 3 <= img.len() {
                img[i..i + 3].copy_from_slice(&c);
            }
        }
    }
}

fn blit_rgba_into_rgb(img: &mut [u8], bw: i32, bh: i32, ox: i32, oy: i32, px: &[u8], w: i32, h: i32) {
    for sy in 0..h {
        let y = oy + sy;
        if y < 0 || y >= bh {
            continue;
        }
        for sx in 0..w {
            let x = ox + sx;
            if x < 0 || x >= bw {
                continue;
            }
            let s = ((sy * w + sx) * 4) as usize;
            if s + 3 >= px.len() {
                continue;
            }
            let a = px[s + 3] as u32;
            if a == 0 {
                continue;
            }
            let d = ((y * bw + x) * 3) as usize;
            if a == 255 {
                img[d..d + 3].copy_from_slice(&px[s..s + 3]);
            } else {
                for c in 0..3 {
                    img[d + c] = ((px[s + c] as u32 * a + img[d + c] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
}

/// Per frame, new layout: copy the cached code column (or big-scroll dialogue / latest 3 MC diffs) into the left of the frame.
pub fn draw_code_column(buf: &mut [u8], frame_idx: u64) {
    let g = GALLERY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let big_scroll = g.as_ref().is_some_and(|x| x.big_scroll);
    if !big_scroll {
        let cl = CHANGELOG_SNAP.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(img) = cl {
            let rw = (PANEL_W * 3) as usize;
            for y in 0..PANEL_H as usize {
                let s = y * rw;
                let d = y * crate::stage::WIDTH * 3;
                if s + rw <= img.len() && d + rw <= buf.len() {
                    buf[d..d + rw].copy_from_slice(&img[s..s + rw]);
                }
            }
            tts_live::draw(buf, frame_idx);
            return;
        }
    }
    let Some(g) = g else { return };
    let rw = (PANEL_W * 3) as usize;
    let y_off: usize = if g.big_scroll && g.code_h > PANEL_H {
        const GLIDE_FRAMES: u64 = 12; // ~0.4s snappy ease-out glide to [ANSWER]
        const HOLD_FOCUS: u64 = 24;   // ~0.8s pause on focus target
        const HOLD_BOT: u64 = 45;     // ~1.5s pause at bottom
        const SPEED_PX: u64 = 3;      // 3x faster scroll (~90 px/s at 30fps)

        let max_scroll = (g.code_h - PANEL_H).max(0);
        let focus = g.big_scroll_focus_y.clamp(0, max_scroll);
        let mut anim = BIG_SCROLL_ANIM.lock().unwrap_or_else(|e| e.into_inner());
        if anim.0 != g.big_scroll_sig {
            let from_y = anim.3.clamp(0, max_scroll);
            *anim = (g.big_scroll_sig, frame_idx, from_y, from_y);
        }
        let elapsed = frame_idx.saturating_sub(anim.1);
        let y_i32 = if elapsed < GLIDE_FRAMES && anim.2 != focus {
            // Snappy cubic ease-out glide ("しゃーっと") from previous scroll position to focus_y.
            let p = (elapsed + 1) as f32 / GLIDE_FRAMES as f32;
            let eased = 1.0 - (1.0 - p).powi(3);
            (anim.2 as f32 + (focus - anim.2) as f32 * eased).round() as i32
        } else {
            let after_glide = elapsed.saturating_sub(if anim.2 != focus { GLIDE_FRAMES } else { 0 });
            let span = (max_scroll - focus).max(0) as u64;
            if span == 0 {
                focus
            } else {
                let scroll_frames = (span + SPEED_PX - 1) / SPEED_PX;
                let period = HOLD_FOCUS + scroll_frames + HOLD_BOT;
                let t = after_glide % period;
                if t < HOLD_FOCUS {
                    focus
                } else if t < HOLD_FOCUS + scroll_frames {
                    let dy = ((t - HOLD_FOCUS) * SPEED_PX).min(span) as i32;
                    focus + dy
                } else {
                    max_scroll
                }
            }
        };
        let clamped = y_i32.clamp(0, max_scroll);
        anim.3 = clamped;
        clamped as usize
    } else {
        0
    };
    for y in 0..PANEL_H as usize {
        let src_y = y + y_off;
        let s = src_y * rw;
        let d = y * crate::stage::WIDTH * 3;
        if s + rw <= g.code.len() && d + rw <= buf.len() {
            buf[d..d + rw].copy_from_slice(&g.code[s..s + rw]);
        }
    }
    if !g.big_scroll && g.drawing && (frame_idx / 12) % 2 == 0 {
        let (cx, cy) = (g.cursor.0 + font::CELL_W, g.cursor.1);
        for y in cy + 2..cy + font::CELL_H - 2 {
            if y < 0 || y >= PANEL_H { continue; }
            let row = y as usize * crate::stage::WIDTH * 3;
            for x in cx + 1..(cx + font::CELL_W - 1).min(PANEL_W) {
                let i = row + x as usize * 3;
                if i + 3 <= buf.len() {
                    buf[i..i + 3].copy_from_slice(&[240, 240, 240]);
                }
            }
        }
    }
}

pub(crate) fn myna_notebook() -> bool {
    CHANGELOG_SNAP.try_lock().map(|g| g.is_some()).unwrap_or(true)
}

/// True while the active left column is in `big_scroll` mode (rowots: TTS handles Japanese audio, EN flash handles subtitles).
pub fn is_big_scroll() -> bool {
    GALLERY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|g| g.big_scroll)
}

/// Current 64-char English registers `(r_reg_pc, w_reg_mac)` for floating head bubbles.
pub fn registers() -> (String, String) {
    GALLERY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|g| (g.r_reg.clone(), g.w_reg.clone()))
        .unwrap_or_default()
}

/// Per frame, new layout: copy the cached artefact cards into the centre column (row memcpy).
pub fn draw_artifacts(buf: &mut [u8]) {
    let g = GALLERY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(g) = g else { return };
    if let Some(card) = g.text.as_ref() {
        let x = (crate::stage::CROP_CENTRE_X - crate::stage::CROP_HALF_W) + 8;
        blit_card(buf, card, x, 132);
        return;
    }
    if let Some(card) = g.mac.as_ref() {
        blit_card(buf, card, (crate::stage::CROP_CENTRE_X - crate::stage::CROP_HALF_W) + 8, 132);
    }
    if let Some(card) = g.pc.as_ref() {
        blit_card(buf, card, (crate::stage::CROP_CENTRE_X - crate::stage::CROP_HALF_W) + 8 + 191 + 8, 132);
    }
}

fn blit_card(buf: &mut [u8], card: &ArtifactCard, x: i32, y: i32) {
    let rw = (card.w * 3) as usize;
    for row in 0..card.h {
        let fy = y + row;
        if fy < 0 || fy >= crate::stage::HEIGHT as i32 {
            continue;
        }
        let dest_x = x.max(0) as usize;
        let src_off = (row * card.w * 3) as usize;
        let dst = (fy as usize * crate::stage::WIDTH + dest_x) * 3;
        let n = rw.min(buf.len().saturating_sub(dst)).min(card.img.len().saturating_sub(src_off));
        if n > 0 {
            buf[dst..dst + n].copy_from_slice(&card.img[src_off..src_off + n]);
        }
    }
}


/// Tests / previews: apply events to a fresh panel and publish the gallery (does not go through the file watch).
#[cfg(test)]
pub fn test_publish_events(events: &[String]) {
    let mut p = Panel::new();
    for ev in events {
        let _ = p.apply_event(ev);
    }
    // Gallery only: do not write the old left-column SNAP, or later old-layout tests see leftover ink.
    *SNAP.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *GALLERY.lock().unwrap_or_else(|e| e.into_inner()) = Some(p.gallery_snap());
    *COOP_NOW.lock().unwrap_or_else(|e| e.into_inner()) = p.coop_now.clone();
    *MAC_TYPING.lock().unwrap_or_else(|e| e.into_inner()) = p.mac_typing;
}

/// Like [`test_publish_events`], but also writes the old left-column SNAP (for before/after previews).
#[cfg(test)]
pub fn test_publish_events_with_snap(events: &[String]) {
    let mut p = Panel::new();
    for ev in events {
        let _ = p.apply_event(ev);
    }
    publish(&p);
}

#[cfg(test)]
#[path = "selfportrait_tests.rs"]
mod tests;

#[cfg(test)]
mod coop_now_tests {
    use super::*;

    #[test]
    fn coop_doing_reads_the_step_lines_and_every_label_fits_the_bar() {
        assert_eq!(coop_doing("# cycle 3: PC fixes rejected lines"), Some((DOING_WAIT_PC, "Fixing NG lines")));
        assert_eq!(coop_doing("# cycle 12: PC reads the code"), Some((DOING_WAIT_PC, "Reading the code")));
        assert_eq!(coop_doing("# cycle 1: Mac edits"), Some(("Writing new code", DOING_WAIT_MAC)));
        assert_eq!(coop_doing("# Mac proposes the goal (a three.js scene)"), Some(("Proposing a goal", DOING_WAIT_MAC)));
        assert_eq!(coop_doing("# PC answers the goal (a three.js scene)"), Some((DOING_WAIT_PC, "Editing the goal")));
        assert_eq!(coop_doing(">> DONE: time cap"), Some(("Finished", "Finished")));
        assert_eq!(coop_doing("# JAB: cycle 3: Mac edits"), None);
        assert_eq!(coop_doing("+ const a = 1;"), None);
        for l in ["# cycle 1: PC fixes rejected lines", "# cycle 1: PC reads the code", "# cycle 1: Mac edits",
                  "# Mac proposes the goal", "# PC answers the goal", ">> DONE"] {
            let (m, p) = coop_doing(l).unwrap();
            assert!(m.len() <= 16 && p.len() <= 16, "{m} / {p}");
        }
    }

    #[test]
    fn coop_published_topic_switch_preserves_complete_headings() {
        let mut p = Panel::new();
        let title = "「クラウス・フォン・リヒテンラーデ」の3Dモデル";
        let long = "Blue ".repeat(23) + "ocean";
        for (ja, en) in [("海", long.as_str()), (title, ""), ("空", "Sky"), ("星", "")] {
            let event = format!(r#"{{"t":"start","who":"Mac","seg":"a","vb":"240 240","fmt":"coop","label_ja":"{ja}","topic_en":"{en}"}}"#);
            assert!(p.apply_event(&event).is_none());
            let c = p.coop_now.as_ref().unwrap();
            assert_eq!(c.topic_ja, ja);
            assert_eq!(c.topic_en, en);
            let (primary, second) = crate::stage::coop_topic_lines(c);
            assert_eq!(primary, format!("お題：{ja}"));
            if en.is_empty() {
                assert!(second.is_empty());
                assert_eq!(crate::nukumi_outfit::wrap_ui_text(
                    &primary, crate::layout::CENTRE_W - 16, 4).concat(), primary);
            } else {
                assert_eq!(second, format!("Theme: {en}"));
            }
        }
    }

    #[test]
    fn coop_start_carries_the_topic_and_lines_set_what_each_is_doing() {
        let mut p = Panel::new();
        let start = r##"{"t": "start", "who": "PC", "seg": "s1", "vb": "240 240", "subject": "Coop Build", "label_ja": "\u96e8\u306e\u8def\u5730\u88cf\u706f\u308a", "label_en": "Mac & PC: build", "topic_en": "Rainy Cobblestone Alley", "fmt": "coop"}"##;
        assert!(p.apply_event(start).is_none());
        let c = p.coop_now.clone().unwrap();
        assert_eq!((c.topic_ja.as_str(), c.topic_en.as_str()), ("雨の路地裏灯り", "Rainy Cobblestone Alley"));
        p.apply_event(r##"{"t": "line", "who": "PC", "seg": "s1", "text": "# cycle 2: Mac edits"}"##);
        let c = p.coop_now.clone().unwrap();
        assert_eq!((c.mac, c.pc), ("Writing new code", DOING_WAIT_MAC));
        // Card lines never change the step.
        p.apply_event(r##"{"t": "line", "who": "PC", "seg": "s1", "text": "# cycle 2: PC reads the code", "card": true}"##);
        assert_eq!(p.coop_now.clone().unwrap().mac, "Writing new code");
        // A non-coop take clears it.
        p.apply_event(r##"{"t": "start", "who": "Mac", "seg": "s2", "vb": "240 210", "subject": "self-portrait", "label_ja": "x", "label_en": "Mac self-portrait"}"##);
        assert!(p.coop_now.is_none());
    }
}

#[cfg(test)]
mod desk_caption_tests {
    use super::*;
    use crate::stage::{HEIGHT, WIDTH};

    fn publish_coop(lines: &[&str]) {
        let mut evs = vec![
            r#"{"t":"start","who":"Mac","seg":"s1","vb":"240 240","subject":"Coop Build","label_ja":"雨の路地裏灯り","label_en":"Mac & PC: build","topic_en":"Rainy Cobblestone Alley","fmt":"coop"}"#.to_string(),
        ];
        for t in lines {
            evs.push(format!(r#"{{"t":"line","who":"Mac","seg":"s1","text":"{}"}}"#, t));
        }
        test_publish_events(&evs);
    }

    fn left_col() -> Vec<u8> {
        let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
        draw_code_column(&mut buf, 0);
        buf
    }

    fn region_ink(buf: &[u8], y0: i32, y1: i32) -> u32 {
        let mut n = 0u32;
        for y in y0.max(0)..y1.min(HEIGHT as i32) {
            for x in 0..PANEL_W {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                if i + 2 < buf.len() && (buf[i] > 20 || buf[i + 1] > 20 || buf[i + 2] > 20) {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn myna_has_no_permanent_japanese_desk_caption_before_the_first_edit() {
        let mut p = Panel::new();
        p.coop_mode = true;
        let img = p.code_column_for(true);
        let stride = PANEL_W as usize * 3;
        let start = DESK_CAPTION_JA_Y as usize * stride;
        let end = DESK_CAPTION_EN_Y as usize * stride;
        assert!(img[start..end].chunks_exact(3).all(|px| px == CODE_BG));
        assert!(img[end..].chunks_exact(3).any(|px| px != CODE_BG));
        assert_ne!(img, p.code_column_for(false));
    }

    #[test]
    fn desk_captions_fit_and_pass_the_fuse() {
        assert!(crate::nukumi_outfit::text_width_cjk(DESK_CAPTION_JA) <= HEAD_MAX_W, "ja {}", crate::nukumi_outfit::text_width_cjk(DESK_CAPTION_JA));
        assert!(crate::nukumi_outfit::text_width(DESK_CAPTION_EN) <= HEAD_MAX_W, "en {}", crate::nukumi_outfit::text_width(DESK_CAPTION_EN));
        assert!(matches!(crate::fuse::check_text(DESK_CAPTION_JA, false), Verdict::Allow));
        assert!(matches!(crate::fuse::check_english(DESK_CAPTION_EN), Verdict::Allow));
        assert!(!DESK_CAPTION_EN.to_ascii_lowercase().contains("ai"));
        assert!(DESK_CAPTION_JA_Y >= 0 && DESK_CAPTION_EN_Y + crate::nukumi_outfit::GLYPH_CELL as i32 <= PANEL_H);
    }

    #[test]
    fn coop_workspace_starts_at_the_top_and_the_caption_sits_behind_the_code() {
        // Few lines: first content is at the top of the column (not under a 40 px heading), caption visible at the bottom.
        publish_coop(&["# GOAL: a rainy alley at night"]);
        let short = left_col();
        let top_ink = region_ink(&short, 0, 18);
        let mid_gap = region_ink(&short, 40, 80);
        let cap_ink = region_ink(&short, DESK_CAPTION_JA_Y, PANEL_H);
        assert!(top_ink > 20, "first workspace line should start at the top, ink={top_ink}");
        assert_eq!(mid_gap, 0, "no leftover heading gap in the middle");
        assert!(cap_ink > 20, "caption should show when the code is short, ink={cap_ink}");

        // Enough lines to fill the column: the caption band is covered (code ink, not the caption).
        let many: Vec<String> = (0..50).map(|i| format!("const line{i} = {i};")).collect();
        let many_ref: Vec<&str> = many.iter().map(|s| s.as_str()).collect();
        publish_coop(&many_ref);
        let long = left_col();
        let cap_long = region_ink(&long, DESK_CAPTION_JA_Y, PANEL_H);
        assert!(cap_long > 20, "code that reaches the bottom still has ink");
        // Most lit caption pixels must be overwritten once the code reaches the bottom (the rest of the band is the same dark fill).
        let mut cap = 0u32;
        let mut kept = 0u32;
        for y in DESK_CAPTION_JA_Y..PANEL_H {
            for x in 0..PANEL_W {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                if short[i] > 20 || short[i + 1] > 20 || short[i + 2] > 20 {
                    cap += 1;
                    if short[i..i + 3] == long[i..i + 3] {
                        kept += 1;
                    }
                }
            }
        }
        assert!(cap > 20, "short column has a caption");
        assert!(kept * 100 < cap * 20, "code should hide the caption: kept={kept}/{cap}");
    }

    /// `DESK_PREVIEW_DIR=... cargo test --release --lib desk_caption -- --ignored dump_desk_caption_preview`
    #[test]
    #[ignore]
    fn dump_desk_caption_preview() {
        let Ok(dir) = std::env::var("DESK_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, buf: &[u8]| {
            let mut o = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
            o.extend_from_slice(buf);
            std::fs::write(format!("{dir}/{name}.ppm"), o).unwrap();
        };
        publish_coop(&["# GOAL: a rainy alley at night", "# DONE WHEN: puddles reflect the lanterns", "# LINES: 12 / 750", "+ const alley = new THREE.Group();"]);
        write("desk_short", &left_col());
        let many: Vec<String> = (0..50).map(|i| format!("const lantern{i} = glow({i});")).collect();
        let many_ref: Vec<&str> = many.iter().map(|s| s.as_str()).collect();
        publish_coop(&many_ref);
        write("desk_long", &left_col());
    }
}

#[cfg(test)]
mod desk_view_tests {
    //! P 12/6 11:21: zoom window (bottom third) + whole-code bars (top two thirds) + written-line count.
    use super::*;

    const START: &str = r#"{"t":"start","who":"Mac","seg":"s1","vb":"240 240","subject":"Coop Build","label_ja":"雨の路地裏灯り","label_en":"Mac & PC: build","topic_en":"Rainy Cobblestone Alley","fmt":"coop"}"#;

    fn js_line(i: usize) -> String {
        match i % 9 {
            0 => format!("function part{i}(scene) {{"),
            1 => format!("  const mesh{i} = new THREE.Mesh(geo, mat);"),
            2 => format!("  mesh{i}.position.set({i}, 0.5, -{i});"),
            3 => "  if (rain.enabled) {".to_string(),
            4 => format!("    drops.push(makeDrop({i}, 0.02));"),
            5 => "  }".to_string(),
            6 => format!("  scene.add(mesh{i});"),
            7 => "}".to_string(),
            _ => String::new(),
        }
    }

    fn shape(lines: &[String]) -> String {
        lines
            .iter()
            .map(|l| {
                let ind = l.len() - l.trim_start().len();
                format!("{}:{}", ind, l.trim().len())
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    fn head() -> Vec<String> {
        [
            "# GOAL: a rainy alley at night with lanterns",
            "# DONE WHEN: puddles reflect the lanterns",
            "# LINES: 412 / 750",
            "# MISSING: 1. wet cobbles 2. drip sound",
            "# PICK: 1. wet cobbles",
            "# cycle 5: Mac edits",
            "+ const alley = new THREE.Group();",
            "+ ...",
        ]
        .iter()
        .map(|t| format!(r#"{{"t":"line","who":"Mac","seg":"s1","text":"{t}"}}"#))
        .collect()
    }

    fn desk_ev(lines: &[String], mark: &str, added: usize) -> String {
        let n = lines.iter().filter(|l| !l.trim().is_empty()).count();
        format!(r#"{{"t":"desk","who":"Mac","seg":"s1","meta":"{n}:{added}","mark":"{mark}","shape":"{}"}}"#, shape(lines))
    }

    fn code_ev(l: &str, i: usize, new: bool) -> String {
        let ind = l.len() - l.trim_start().len();
        format!(
            r#"{{"t":"code","who":"Mac","seg":"s1","m":"{}:{}:{}:{}","text":"{}"}}"#,
            ind,
            l.trim().len(),
            i,
            new as u8,
            l.trim()
        )
    }

    /// Mid-stream: `base` lines of current code, then `streamed` new lines arriving.
    fn mid_stream(base: usize, streamed: usize) -> Panel {
        let mut p = Panel::new();
        p.apply_event(START);
        let code: Vec<String> = (0..base).map(js_line).collect();
        for e in head() {
            p.apply_event(&e);
        }
        p.apply_event(&desk_ev(&code, "", 0));
        for i in base..base + streamed {
            p.apply_event(&code_ev(&js_line(i), 0, true));
        }
        p
    }

    /// After the edit: the new code with the changed range tinted and the zoom on its last lines.
    fn after_edit(total: usize, a: usize, b: usize) -> Panel {
        let mut p = Panel::new();
        p.apply_event(START);
        let code: Vec<String> = (0..total).map(js_line).collect();
        for e in head() {
            p.apply_event(&e);
        }
        p.apply_event(&desk_ev(&code, &format!("{a}-{b}"), b - a));
        for i in b.saturating_sub(13)..b {
            if !code[i].trim().is_empty() {
                p.apply_event(&code_ev(&code[i], i, false));
            }
        }
        p
    }

    fn ink(img: &[u8], y0: i32, y1: i32, c: Option<[u8; 3]>) -> u32 {
        let mut n = 0;
        for y in y0.max(0)..y1.min(PANEL_H) {
            for x in 0..PANEL_W {
                let i = ((y * PANEL_W + x) * 3) as usize;
                let px = [img[i], img[i + 1], img[i + 2]];
                let hit = match c {
                    Some(c) => px == c,
                    None => px != CODE_BG && px != DESK_ZOOM_BG,
                };
                n += hit as u32;
            }
        }
        n
    }

    #[test]
    fn desk_parse_shape_marks_and_meta() {
        let d = Desk::parse("0:10,2:30,,4:999", "1-2,9-12", "3:1");
        assert_eq!(d.bars, vec![(0, 10, false), (2, 30, true), (4, 255, false)]);
        assert_eq!((d.lines, d.added), (3, 1));
        assert_eq!(d.count_text(), "+1 / 3 lines");
        let e = Desk::parse("", "", "0:0");
        assert!(e.bars.is_empty());
        assert_eq!(e.count_text(), "0 lines");
    }

    #[test]
    fn mid_stream_shows_bars_count_and_zoom() {
        let p = mid_stream(300, 87);
        let d = p.desk.as_ref().unwrap();
        assert_eq!(d.bars.len(), 387);
        assert_eq!(d.count_text(), format!("+{} / {} lines", d.streamed, d.lines + d.streamed));
        assert!(d.streamed > 60);
        let img = p.build_code_column();
        let (y0, y1) = p.desk_view_y();
        assert!(y0 <= 8 * font::CELL_H + DESK_VIEW_GAP, "head rows stay compact, view starts at {y0}");
        assert!(ink(&img, y0, y1, Some(DESK_BAR_BASE)) > 500, "base bars");
        assert!(ink(&img, y0, y1, Some(DESK_BAR_NEW)) > 200, "new bars tinted");
        assert!(ink(&img, y0, y1, Some(DESK_FRAME)) > 100, "frame shows where the zoom is");
        assert!(ink(&img, DESK_ZOOM_Y0, PANEL_H, None) > 500, "zoom window has readable code");
        // The zoom window covers the caption while it has lines.
        assert_eq!(ink(&img, DESK_CAPTION_EN_Y, DESK_CAPTION_EN_Y + 20, Some(DESK_CAPTION_FG)), 0);
        // Cursor at the end of the last zoom row.
        let (_, cy) = p.code_cursor_full();
        assert!(cy >= DESK_ZOOM_Y0 && cy + font::CELL_H <= PANEL_H);
    }

    #[test]
    fn eight_hundred_lines_fit_in_the_view() {
        let p = mid_stream(780, 40);
        let img = p.build_code_column();
        let (_, y1) = p.desk_view_y();
        // Nothing from the bars spills into the count line or the zoom window.
        assert_eq!(ink(&img, y1, DESK_SPLIT_Y, Some(DESK_BAR_BASE)), 0);
        assert_eq!(ink(&img, y1, DESK_COUNT_Y, Some(DESK_BAR_NEW)), 0);
        assert!(ink(&img, y1 - 30, y1, Some(DESK_BAR_NEW)) > 20, "the last bars reach the bottom of the view");
    }

    #[test]
    fn empty_zoom_keeps_the_caption_visible() {
        let mut p = Panel::new();
        p.apply_event(START);
        p.apply_event(r##"{"t":"line","who":"Mac","seg":"s1","text":"# GOAL: choosing"}"##);
        p.apply_event(r#"{"t":"desk","who":"Mac","seg":"s1","meta":"0:0","mark":"","shape":""}"#);
        let img = p.build_code_column();
        assert!(ink(&img, DESK_CAPTION_JA_Y, PANEL_H, Some(DESK_CAPTION_FG)) > 50);
    }

    #[test]
    fn coop_hex_alphabet_is_code_only_and_does_not_hide_other_bans() {
        let decl = "const hexChars = '0123456789ABCDEF';";
        let mut p = Panel::new();
        p.apply_event(START);
        assert_eq!(p.apply_event(r#"{"t":"line","who":"Mac","seg":"s1","text":"+ const hexChars = '0123456789ABCDEF';"}"#), None);
        assert!(!p.rows.is_empty());
        assert_eq!(p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:36:0:1","text":"const hexChars = '0123456789ABCDEF';"}"#), None);
        assert_eq!(p.desk.as_ref().unwrap().zoom.last().unwrap().1, decl);
        assert!(matches!(check_english(decl), Verdict::Block { .. }));
        assert_eq!(p.apply_event(r#"{"t":"line","who":"Mac","seg":"s1","card":true,"text":"'0123456789ABCDEF'"}"#).as_deref(), Some("selfportrait:hard_ban:pii:phone"));
        for bad in ["0123456789", "'0123456789'", "'0123456789ABCDE'", "'0123456789ABCDEF0'",
                    "'0123456789ABCDEF' 09012345678", "03-1234-5678 '0123456789ABCDEF'",
                    "'0123456789ABCDEF' 0123456789", "'0123456789ABCDEF' x@example.com",
                    "'0123456789ABCDEF' https://example.com"] {
            p.apply_event(START);
            let event = format!(r#"{{"t":"code","who":"Mac","seg":"s1","text":"{bad}"}}"#);
            assert!(p.apply_event(&event).is_some_and(|s| s.starts_with("selfportrait:hard_ban:")), "{bad}");
        }
    }

    #[test]
    fn myna_joins_only_the_allowed_edit_lane() {
        let mut p = Panel::new();
        p.myna = crate::myna::Tap::listening();
        p.apply_event(&START.replace(r#""fmt":"coop""#, r#""fmt":"coop","coder":"robo""#));
        p.apply_event(&desk_ev(&[], "", 0));
        p.apply_event(r##"{"t":"line","who":"Mac","seg":"s1","text":"# cycle 3: Mac edits"}"##);
        p.apply_event(&code_ev("c.position.y=1;", 0, true));
        p.apply_event(&code_ev("c.position.y=1;", 0, false));
        p.apply_event(&code_ev("c.position.y=1;", 0, true).replace("s1", "other"));
        p.apply_event(&code_ev("c.position.y=1;", 9, true));
        p.apply_event(&code_ev("c.position.y=1;", 0, true).replace("0:1", "x:1"));
        p.apply_event(r#"{"t":"line","who":"Mac","seg":"s1","text":"+ scene.add(c);"}"#);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","card":true,"m":"0:5:0:1","text":"c.rotation.z=1;"}"#);
        p.apply_event(&code_ev("scene.add(c);", 0, true));
        assert_eq!(p.myna.observed(), &[19, 22, 18, 4, 0x80 | 3]);
        p.apply_event(r#"{"t":"end","who":"Mac","seg":"s1","ok":true}"#);
        p.apply_event(&code_ev("c.rotation.z=0;", 0, true));
        assert_eq!(p.myna.observed(), &[19, 22, 18, 4, 0x80 | 3, 17]);
    }

    #[test]
    fn code_text_goes_through_the_fuse() {
        let mut p = mid_stream(10, 0);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:9:0:1","text":"const x = 1;"}"#);
        assert_eq!(p.desk.as_ref().unwrap().zoom.last().unwrap().1, "const x = 1;");
        // A line from another seg is ignored.
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"zz","m":"0:9:0:1","text":"let y = 2;"}"#);
        assert_eq!(p.desk.as_ref().unwrap().zoom.last().unwrap().1, "const x = 1;");
        // Every zoom text equals what the fuse allows (display_text of an allowed line) or BEEEP.
        for (_, t) in &p.desk.as_ref().unwrap().zoom {
            assert!(t == "BEEEP" || matches!(check_english(t), Verdict::Allow), "{t}");
        }
    }

    #[test]
    fn mac_types_only_while_she_is_the_coder_and_a_line_streams_in() {
        let start_as = |coder: &str| START.replace(r#""fmt":"coop""#, &format!(r#""fmt":"coop","coder":"{coder}""#));
        // Mac codes: every live line with some length is a keystroke; zoom-only (new=0) and empty lines are not.
        let mut p = Panel::new();
        p.apply_event(&start_as("maru3"));
        assert_eq!(p.mac_typing, None);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:9:0:1","text":"const x = 1;"}"#);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"2:5:0:1","text":"x++;"}"#);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:0:0:1","text":""}"#);
        p.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:9:3:0","text":"let y = 2;"}"#);
        let t = p.mac_typing.expect("Mac is typing");
        assert_eq!(t.keys, 2);
        assert!(t.at.elapsed() < MAC_TYPING_HOLD);
        // PC codes: Mac's hands stay off the keyboard.
        let mut q = Panel::new();
        q.apply_event(&start_as("robo"));
        q.apply_event(r#"{"t":"code","who":"Mac","seg":"s1","m":"0:9:0:1","text":"const x = 1;"}"#);
        assert_eq!(q.mac_typing, None);
    }

    #[test]
    #[ignore]
    fn dump_desk_view_preview() {
        let Ok(dir) = std::env::var("DESK_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, img: &[u8]| {
            let mut o = format!("P6\n{PANEL_W} {PANEL_H}\n255\n").into_bytes();
            o.extend_from_slice(img);
            std::fs::write(format!("{dir}/{name}.ppm"), o).unwrap();
        };
        write("desk_mid_stream", &mid_stream(325, 87).build_code_column());
        write("desk_after_edit", &after_edit(412, 325, 412).build_code_column());
        write("desk_long_600", &mid_stream(520, 110).build_code_column());
        write("desk_820", &mid_stream(780, 40).build_code_column());
        let mut p = Panel::new();
        p.apply_event(START);
        p.apply_event(r##"{"t":"line","who":"Mac","seg":"s1","text":"# GOAL: choosing the goal"}"##);
        p.apply_event(r#"{"t":"desk","who":"Mac","seg":"s1","meta":"0:0","mark":"","shape":""}"#);
        write("desk_goal_empty", &p.build_code_column());
    }
}

#[cfg(test)]
mod big_scroll_tests {
    use super::*;

    #[test]
    fn big_scroll_renders_japanese_ask_answer_and_scrolls_when_tall() {
        let start = r#"{"t":"start","who":"PC","seg":"r1","vb":"240 240","subject":"Rowots","label_ja":"記憶ロボ：TURN 42","label_en":"Rowots Turn 42","fmt":"coop","left_style":"big_scroll"}"#;
        let card = r##"{"t":"line","who":"PC","seg":"r1","card":true,"text":"# === TURN 42 [ターン完了] ==="}"##;
        let ask_h = r#"{"t":"line","who":"PC","seg":"r1","text":"[ASK] rowot write -> rowot read"}"#;
        let ask_b = r#"{"t":"line","who":"PC","seg":"r1","text":"今の記憶フォルダのファイル一覧と、各ファイルのターン番号、それに満杯で押し出されて消えた古いノートの傾向を全部教えてくれへん？"}"#;
        let ans_h = r#"{"t":"line","who":"PC","seg":"r1","text":"[ANSWER] rowot read (index_master.md)"}"#;
        let ans_b = r#"{"t":"line","who":"PC","seg":"r1","text":"今フォルダは32件で満杯やで。直下もmemoriesもlogsもギチギチで、新しいノートを書くたびに一番古いファイルが走馬灯になって消えていく仕組みや。そろそろ要点を1ファイルに凝縮したほうがええで！"}"#;
        let rev_h = r#"{"t":"line","who":"PC","seg":"r1","text":"[REVIEW] rowot read"}"#;
        let rev_b = r#"{"t":"line","who":"PC","seg":"r1","text":"構成はええねんけど、毎回計画だけ書いて実行せえへん病が再発しとるやんか。次こそ整理するんやで！"}"#;

        let mut p = Panel::new();
        for ev in [start, card, ask_h, ask_b, ans_h, ans_b, rev_h, rev_b] {
            assert!(p.apply_event(ev).is_none());
        }
        assert!(p.big_scroll_mode);
        assert_eq!(p.term_lines.len(), 1);
        assert_eq!(p.big_scroll_lines.len(), 6);

        let snap = p.gallery_snap();
        assert!(snap.big_scroll);
        assert!(snap.text.is_some());
        assert!(snap.code_h > PANEL_H, "expected tall strip > {PANEL_H}, got {}", snap.code_h);

        // Publish into GALLERY and verify draw_code_column scrolls between frame 0 and frame 100.
        *GALLERY.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
        let mut f0 = vec![0u8; crate::stage::WIDTH * crate::stage::HEIGHT * 3];
        let mut f1 = vec![0u8; crate::stage::WIDTH * crate::stage::HEIGHT * 3];
        draw_code_column(&mut f0, 0);
        draw_code_column(&mut f1, 100);
        assert_ne!(f0, f1, "big_scroll should advance vertically across frames");
        assert!(is_big_scroll());
        *GALLERY.lock().unwrap_or_else(|e| e.into_inner()) = None;
        assert!(!is_big_scroll());
    }
}

