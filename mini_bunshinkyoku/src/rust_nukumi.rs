//! ハイスピードRustぬくみ (experiment): Canvasぬくみ's look, drawn by the std-only CPU stage.
//!
//! "決め打ち": `scripts/bake_rust_nukumi.py` renders each Canvasぬくみ look once, on a dev box.
//! Everything that does not move is baked into two RGBA layers (`under` behind the face parts,
//! `over` = front hair and headset). The eyes/brows and the mouth are recorded as flattened
//! polygons (fills, gradients, clips) for each key shape. Each frame this module blits the two
//! layers and rasterises only those small parts with an anti-aliased scanline fill, so the face
//! keeps Canvasぬくみ's detail while the cost stays a fraction of a millisecond.
//!
//! The mouth follows the mora timeline of the line ぬくみ is speaking (`kuda::MouthSpan`), and
//! falls back to the volume-driven opening when there is no timeline. The current outfit's
//! layers are loaded on demand (gingham is also compiled in as a fallback). Changing outfit
//! swaps the layer reference only; it adds no per-frame work. The look name is drawn over her
//! hands as a subtitle caption from baked glyphs (`nukumi_outfit`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::kuda::MouthSpan;
use crate::nukumi_outfit::{self, NukumiPaths, OutfitCursor};
use crate::stage::{HEIGHT, WIDTH};

static WARDROBE_PATHS: Mutex<Option<NukumiPaths>> = Mutex::new(None);
static NEXT_ASSET_ID: AtomicU64 = AtomicU64::new(1);

/// Air-loop paths for outfit rotation, persistence, and the name-label kill switch.
/// Call once before `StageWorld::enable_rust_nukumi`.
pub fn set_wardrobe_paths(paths: NukumiPaths) {
    *WARDROBE_PATHS.lock().unwrap() = Some(paths);
}

pub fn wardrobe_paths() -> Option<NukumiPaths> {
    WARDROBE_PATHS.lock().unwrap().clone()
}

/// Load one look's layers + face parts. Falls back to the compiled-in gingham assets
/// when the files are missing or fail to parse and `key == "gingham"`.
pub fn load_look(assets_dir: &Path, key: &str) -> Option<Arc<Assets>> {
    let layers = nukumi_outfit::outfit_file(assets_dir, &format!("{key}.rnk"))
        .and_then(|b| String::from_utf8(b).ok());
    let parts = nukumi_outfit::outfit_file(assets_dir, &format!("{key}_parts.txt"))
        .and_then(|b| String::from_utf8(b).ok());
    if let (Some(layers), Some(part_txt)) = (layers, parts) {
        if let Some(mut a) = parse_assets(&layers, &part_txt) {
            if STRAND_OFF_LOOKS.contains(&key) {
                a.strand_ok = false;
            }
            return Some(Arc::new(a));
        }
    }
    if key == "gingham" {
        return parse_assets(LAYERS_TXT, PARTS_TXT).map(Arc::new);
    }
    None
}

/// Looks whose headwear / veil / mask covers her side hair, so a loose strand makes no sense there.
/// The automatic check in [`strand_fit`] catches most of these; this names the ones it can't
/// tell apart from hair (e.g. a hair-coloured bonnet).
const STRAND_OFF_LOOKS: &[&str] = &["abaya", "luchador", "sparring", "dutch", "ginga_pilot", "press_west", "press_local"];

const LAYERS_TXT: &str = include_str!("../assets/rust_nukumi/gingham.rnk");
const PARTS_TXT: &str = include_str!("../assets/rust_nukumi/gingham_parts.txt");

/// Where the bust sits: the right-hand side column (x 843..1280), under the JST clock
/// and the short thinking strip (which ends at y 146), standing on the bottom of the frame.
pub const BOX_X: i32 = 851;
pub const BOX_Y: i32 = 150;
pub const SPRITE_W: i32 = 420;
pub const SPRITE_H: i32 = 570;

/// Mouth key shapes baked from Canvasぬくみ (`SH` vowels, `-` resting smile, `n` pressed lips,
/// and the `CS` consonant mouths that have their own shape).
pub const MOUTH_KEYS: [&str; 13] = [
    "-", "n", "a", "i", "u", "e", "o", "f", "w", "s", "sh", "t", "r",
];

const SUB: usize = 4; // vertical sub-scanlines per pixel row

// ---------------------------------------------------------------- data

pub struct Layer {
    pub w: usize,
    pub h: usize,
    /// Straight-alpha RGBA.
    pub rgba: Vec<u8>,
    /// Per row, the first and one-past-last x with alpha > 0 (empty row = (0, 0)).
    spans: Vec<(u16, u16)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Paint {
    Solid([f32; 4]),
    /// x0 y0 x1 y1, stops (offset, rgba with a in 0..1)
    Linear([f32; 4], Vec<(f32, [f32; 4])>),
    /// x0 y0 r0 x1 y1 r1, stops
    Radial([f32; 6], Vec<(f32, [f32; 4])>),
}

#[derive(Clone, Debug)]
enum Op {
    Fill {
        evenodd: bool,
        paint: Paint,
        polys: Vec<Vec<[f32; 2]>>,
    },
    Clip {
        evenodd: bool,
        polys: Vec<Vec<[f32; 2]>>,
    },
    Save,
    Restore,
}

#[derive(Clone, Debug)]
pub struct Shape {
    anchor: [f32; 2],
    ops: Vec<Op>,
}

pub struct Assets {
    id: u64,
    pub under: Layer,
    pub over: Layer,
    under_premul: Vec<u8>,
    over_premul: Vec<u8>,
    base_premul: Vec<u8>,
    base_mip2: Vec<u8>,
    base_spans: Vec<(u16, u16)>,
    /// Stage rim light (premultiplied RGB add per pixel): amber key from upper-right, rose kicker
    /// from the left, grown from the silhouette alpha so every baked look gets it for free.
    rim_add: Vec<u8>,
    /// Inner-edge mask (0..255) the slow hair sheen travels along, and its bounding rect.
    sheen_i: Vec<u8>,
    sheen_rect: (usize, usize, usize, usize),
    /// Her hair colour (straight RGB) sampled from the side hair, so the 後れ毛 matches every look.
    strand_rgb: [f32; 3],
    /// Whether this look gets the 後れ毛 at all (off under masks, veils and headgear).
    strand_ok: bool,
    eyes: HashMap<String, Shape>,
    mouth: HashMap<String, Shape>,
}

static ASSETS: OnceLock<Option<Arc<Assets>>> = OnceLock::new();

/// Parsed once per process. `None` when the compiled-in assets are unusable.
pub fn assets() -> Option<Arc<Assets>> {
    ASSETS
        .get_or_init(|| parse_assets(LAYERS_TXT, PARTS_TXT).map(Arc::new))
        .clone()
}

pub(crate) fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn rle_decode(data: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    let total = w * h;
    let mut out = Vec::with_capacity(total * 4);
    let mut i = 0usize;
    let varint = |i: &mut usize| -> Option<usize> {
        let mut n = 0usize;
        let mut shift = 0;
        loop {
            let b = *data.get(*i)?;
            *i += 1;
            n |= ((b & 0x7F) as usize) << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
            shift += 7;
            if shift > 35 {
                return None;
            }
        }
    };
    while i < data.len() {
        let tag = data[i];
        i += 1;
        let n = varint(&mut i)?;
        if out.len() / 4 + n > total {
            return None;
        }
        match tag {
            0 => out.resize(out.len() + n * 4, 0),
            1 => {
                let px = data.get(i..i + 4)?;
                for _ in 0..n {
                    out.extend_from_slice(px);
                }
                i += 4;
            }
            2 => {
                out.extend_from_slice(data.get(i..i + n * 4)?);
                i += n * 4;
            }
            _ => return None,
        }
    }
    (out.len() == total * 4).then_some(out)
}

fn make_layer(w: usize, h: usize, rgba: Vec<u8>) -> Layer {
    let spans = (0..h)
        .map(|y| {
            let row = &rgba[y * w * 4..(y + 1) * w * 4];
            let first = (0..w).find(|&x| row[x * 4 + 3] != 0);
            match first {
                Some(x0) => {
                    let x1 = (0..w).rev().find(|&x| row[x * 4 + 3] != 0).unwrap_or(x0) + 1;
                    (x0 as u16, x1 as u16)
                }
                None => (0, 0),
            }
        })
        .collect();
    Layer { w, h, rgba, spans }
}

fn parse_layers(txt: &str) -> Option<(Layer, Layer)> {
    let mut lines = txt.lines();
    if lines.next()?.trim() != "RNK1" {
        return None;
    }
    let mut got: HashMap<String, Layer> = HashMap::new();
    while let Some(line) = lines.next() {
        let mut it = line.split_whitespace();
        if it.next() != Some("layer") {
            continue;
        }
        let name = it.next()?.to_string();
        let w: usize = it.next()?.parse().ok()?;
        let h: usize = it.next()?.parse().ok()?;
        let mut b64 = String::new();
        for l in lines.by_ref() {
            if l.trim() == "end" {
                break;
            }
            b64.push_str(l.trim());
        }
        let rgba = rle_decode(&b64_decode(&b64)?, w, h)?;
        got.insert(name, make_layer(w, h, rgba));
    }
    Some((got.remove("under")?, got.remove("over")?))
}

fn nums(it: &mut std::str::SplitWhitespace<'_>, n: usize) -> Option<Vec<f32>> {
    (0..n).map(|_| it.next()?.parse::<f32>().ok()).collect()
}

fn parse_paint(it: &mut std::str::SplitWhitespace<'_>) -> Option<Paint> {
    let stops = |it: &mut std::str::SplitWhitespace<'_>| -> Option<Vec<(f32, [f32; 4])>> {
        let n: usize = it.next()?.parse().ok()?;
        (0..n)
            .map(|_| {
                let v = nums(it, 5)?;
                Some((v[0], [v[1], v[2], v[3], v[4]]))
            })
            .collect()
    };
    match it.next()? {
        "C" => {
            let v = nums(it, 4)?;
            Some(Paint::Solid([v[0], v[1], v[2], v[3]]))
        }
        "L" => {
            let v = nums(it, 4)?;
            Some(Paint::Linear([v[0], v[1], v[2], v[3]], stops(it)?))
        }
        "R" => {
            let v = nums(it, 6)?;
            Some(Paint::Radial(
                [v[0], v[1], v[2], v[3], v[4], v[5]],
                stops(it)?,
            ))
        }
        _ => None,
    }
}

fn paint_rgba0(p: &Paint) -> [f32; 4] {
    match p {
        Paint::Solid(c) => *c,
        Paint::Linear(_, s) | Paint::Radial(_, s) => s.first().map(|s| s.1).unwrap_or([0.0; 4]),
    }
}

/// 話す口: the Canvas mouths give her a single hanging canine (八重歯) at the left of the upper
/// teeth. Small and on a femme fatale it reads as a fang or a drip, so it is lifted back to the
/// tooth line: in each near-white teeth fill (alpha ≥ 0.5), a run of vertices hanging more than 1.2 px
/// under the scallops within a few px of width is the spike; those vertices, and the light outline
/// shading drawn over the same spot, are clamped to the scallop line. Lips and highlights below
/// the spike are untouched.
fn trim_yaeba(mut shape: Shape) -> Shape {
    let spikes = yaeba_spikes(&shape);
    if spikes.is_empty() {
        return shape;
    }
    for op in &mut shape.ops {
        let Op::Fill { paint, polys, .. } = op else { continue };
        let c = paint_rgba0(paint);
        if c[0] < 190.0 || c[1] < 150.0 {
            continue;
        }
        for v in polys.iter_mut().flatten() {
            for &(x0, x1, level, bottom) in &spikes {
                if v[0] >= x0 && v[0] <= x1 && v[1] > level && v[1] <= bottom {
                    v[1] = level;
                }
            }
        }
    }
    shape
}

/// The hanging-canine spikes in a mouth key's teeth fills: `(x0, x1, scallop line, spike bottom)`.
fn yaeba_spikes(shape: &Shape) -> Vec<(f32, f32, f32, f32)> {
    let is_teeth = |p: &Paint| {
        let c = paint_rgba0(p);
        c[0] >= 235.0 && c[1] >= 225.0 && c[2] >= 215.0 && c[3] >= 0.5
    };
    // (x0, x1, level, bottom) of each spike found.
    let mut spikes: Vec<(f32, f32, f32, f32)> = Vec::new();
    for op in &shape.ops {
        let Op::Fill { paint, polys, .. } = op else { continue };
        if !is_teeth(paint) {
            continue;
        }
        for poly in polys {
            let top = poly.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
            let x0 = poly.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
            let x1 = poly.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
            let mut bottom: Vec<f32> = poly.iter().map(|v| v[1]).filter(|y| *y > top + 2.0).collect();
            if bottom.len() < 8 || x1 - x0 < 20.0 {
                continue;
            }
            bottom.sort_by(f32::total_cmp);
            let level = bottom[bottom.len() / 2] + 0.2;
            let hang: Vec<&[f32; 2]> = poly.iter().filter(|v| v[1] > level + 1.2).collect();
            if hang.is_empty() {
                continue;
            }
            let hx0 = hang.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
            let hx1 = hang.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
            let hy = hang.iter().map(|v| v[1]).fold(f32::NEG_INFINITY, f32::max);
            if hx1 - hx0 <= 6.0 {
                spikes.push((hx0 - 0.8, hx1 + 0.8, level, hy + 0.6));
            }
        }
    }
    spikes
}

/// Separate 八重歯 layer over the morphed mouth. Every mouth key gets the same
/// operations, so the 13 keys remain vertex-compatible.
fn add_yaeba_layer(mut shape: Shape, key: &str) -> Shape {
    if !MOUTH_KEYS.contains(&key) {
        return shape;
    }
    let teeth: Vec<usize> = shape
        .ops
        .iter()
        .enumerate()
        .filter_map(|(i, op)| match op {
            Op::Fill {
                paint: Paint::Linear(_, stops),
                polys,
                ..
            } if stops.len() == 2
                && stops[0].1[0] == 255.0
                && stops[0].1[1] == 252.0
                && stops[0].1[2] == 247.0
                && stops[1].1[0] == 246.0
                && stops[1].1[1] == 238.0
                && stops[1].1[2] == 232.0
                && polys.len() == 1 =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect();
    // A newly baked asset may already contain the Canvas 八重歯 layer.
    if teeth.len() != 1 {
        return shape;
    }
    let i = teeth[0];
    let Op::Fill {
        paint: Paint::Linear(g, stops),
        polys,
        ..
    } = &shape.ops[i]
    else {
        return shape;
    };
    let p = &polys[0];
    if p.len() != 43 {
        return shape;
    }
    let x0 = p[0][0];
    let tw = p[1][0] - x0;
    let cw = tw / 4.0;
    let y1 = g[3] - cw * 0.4;
    let fx = x0 + cw * 0.55;
    let fw = (3.0 * 0.8f32).max(cw * 0.32);
    let visible = !matches!(key, "-" | "n" | "u" | "o" | "w") && stops[0].1[3] > 0.0;
    let fh = if visible { cw * 0.32 } else { 0.0 };
    let xr = fx + fw / 2.0;
    let xl = fx - fw / 2.0;
    let tip = [fx, y1 + fh + 0.8];
    let mut poly = vec![[xr, y1]];
    let quad = |a: [f32; 2], c: [f32; 2], b: [f32; 2], t: f32| -> [f32; 2] {
        let u = 1.0 - t;
        [
            u * u * a[0] + 2.0 * u * t * c[0] + t * t * b[0],
            u * u * a[1] + 2.0 * u * t * c[1] + t * t * b[1],
        ]
    };
    for j in 1..=10 {
        poly.push(quad([xr, y1], [xr, y1 + fh], tip, j as f32 / 10.0));
    }
    for j in 1..=10 {
        poly.push(quad(tip, [xl, y1 + fh], [xl, y1], j as f32 / 10.0));
    }
    let alpha = if visible { stops[0].1[3] } else { 0.0 };
    let fill = Paint::Linear(
        *g,
        stops
            .iter()
            .map(|(o, c)| (*o, [c[0], c[1], c[2], alpha]))
            .collect(),
    );
    // Outline only the hanging sides, leaving the connection to the teeth seamless.
    let mut edge: Vec<[f32; 2]> = Vec::with_capacity(poly.len() * 2);
    let hw = 0.4f32;
    for (j, v) in poly.iter().enumerate() {
        let a = poly[j.saturating_sub(1)];
        let b = poly[(j + 1).min(poly.len() - 1)];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(0.0001);
        edge.push([v[0] - dy / len * hw, v[1] + dx / len * hw]);
    }
    for j in (0..poly.len()).rev() {
        let v = poly[j];
        let a = poly[j.saturating_sub(1)];
        let b = poly[(j + 1).min(poly.len() - 1)];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(0.0001);
        edge.push([v[0] + dy / len * hw, v[1] - dx / len * hw]);
    }
    let Some(end) = (i + 1..shape.ops.len()).find(|&j| matches!(shape.ops[j], Op::Restore)) else {
        return shape;
    };
    shape.ops.splice(
        end..end,
        [
            Op::Fill {
                evenodd: false,
                paint: fill,
                polys: vec![poly],
            },
            Op::Fill {
                evenodd: false,
                paint: Paint::Solid([205.0, 170.0, 165.0, 0.35 * alpha]),
                polys: vec![edge],
            },
        ],
    );
    shape
}

fn parse_parts(txt: &str) -> Option<(HashMap<String, Shape>, HashMap<String, Shape>)> {
    let mut eyes = HashMap::new();
    let mut mouth = HashMap::new();
    let mut lines = txt.lines();
    if !lines.next()?.starts_with("RNKPARTS1") {
        return None;
    }
    let mut cur: Option<(String, String, Shape)> = None;
    let mut open_polys: Option<(bool, bool, Option<Paint>, Vec<Vec<[f32; 2]>>)> = None;
    for line in lines {
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        match tag {
            "#" => {}
            "S" => {
                let part = it.next()?.to_string();
                let key = it.next()?.to_string();
                let a = nums(&mut it, 2)?;
                cur = Some((
                    part,
                    key,
                    Shape {
                        anchor: [a[0], a[1]],
                        ops: Vec::new(),
                    },
                ));
            }
            "F" | "K" => {
                let evenodd = it.next()? == "E";
                let paint = if tag == "F" {
                    Some(parse_paint(&mut it)?)
                } else {
                    None
                };
                open_polys = Some((tag == "K", evenodd, paint, Vec::new()));
            }
            "P" => {
                let n: usize = it.next()?.parse().ok()?;
                let v = nums(&mut it, n * 2)?;
                let poly = v.chunks(2).map(|c| [c[0], c[1]]).collect();
                open_polys.as_mut()?.3.push(poly);
            }
            "Z" => {
                let (is_clip, evenodd, paint, polys) = open_polys.take()?;
                let op = if is_clip {
                    Op::Clip { evenodd, polys }
                } else {
                    Op::Fill {
                        evenodd,
                        paint: paint?,
                        polys,
                    }
                };
                cur.as_mut()?.2.ops.push(op);
            }
            "V" => cur.as_mut()?.2.ops.push(Op::Save),
            "R" => cur.as_mut()?.2.ops.push(Op::Restore),
            "end" => {
                let (part, key, shape) = cur.take()?;
                match part.as_str() {
                    "eyes" => eyes.insert(key, shape),
                    "mouth" => {
                        let shape = add_yaeba_layer(trim_yaeba(shape), &key);
                        mouth.insert(key, shape)
                    }
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    Some((eyes, mouth))
}

fn to_premul(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        let a = px[3] as u32;
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(px);
        } else {
            out.push(((px[0] as u32 * a + 127) / 255) as u8);
            out.push(((px[1] as u32 * a + 127) / 255) as u8);
            out.push(((px[2] as u32 * a + 127) / 255) as u8);
            out.push(px[3]);
        }
    }
    out
}

#[inline(always)]
fn blend_premul_px(dst: &mut [u8], src: &[u8]) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst[0..4].copy_from_slice(&src[0..4]);
        return;
    }
    let inv = 255 - sa;
    for c in 0..4 {
        dst[c] = (src[c] as u32 + (dst[c] as u32 * inv + 127) / 255).min(255) as u8;
    }
}

fn downsample_mip2_rect(
    full: &[u8],
    fw: usize,
    mip: &mut [u8],
    mw: usize,
    mx0: usize,
    my0: usize,
    mx1: usize,
    my1: usize,
) {
    for my in my0..my1 {
        let r0 = (my * 2) * fw * 4;
        let r1 = (my * 2 + 1) * fw * 4;
        let mr = my * mw * 4;
        for mx in mx0..mx1 {
            let c0 = mx * 2 * 4;
            let c1 = c0 + 4;
            let d = mr + mx * 4;
            for ch in 0..4 {
                let s = full[r0 + c0 + ch] as u32
                    + full[r0 + c1 + ch] as u32
                    + full[r1 + c0 + ch] as u32
                    + full[r1 + c1 + ch] as u32;
                mip[d + ch] = ((s + 2) >> 2) as u8;
            }
        }
    }
}

const RIM_AMBER: [f32; 3] = [255.0, 176.0, 104.0];
const RIM_ROSE: [f32; 3] = [214.0, 74.0, 108.0];
const SHEEN_RGB: [f32; 3] = [255.0, 236.0, 208.0];
/// Sheen only runs over the hair / head outline (above the shoulders).
const SHEEN_MAX_Y: usize = 380;

/// Silhouette rim light + sheen mask from the composited base alpha (one-off per look).
fn compute_rim(base: &[u8], w: usize, h: usize) -> (Vec<u8>, Vec<u8>, (usize, usize, usize, usize)) {
    let alpha = |x: i32, y: i32| -> f32 {
        if x < 0 || x >= w as i32 || y < 0 {
            return 0.0;
        }
        if y >= h as i32 {
            return 1.0; // body continues below the hem
        }
        base[((y as usize) * w + x as usize) * 4 + 3] as f32 / 255.0
    };
    let mut rim = vec![0u8; w * h * 3];
    let mut sheen = vec![0u8; w * h];
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (w, h, 0usize, 0usize);
    // Chamfer (3-4) distance to the nearest see-through pixel; sides/top of the canvas count as
    // see-through, the hem continues below. Only pixels within ~8 px of the outline do real work.
    const FAR: u16 = u16::MAX / 2;
    let mut dist = vec![FAR; w * h];
    for (i, d) in dist.iter_mut().enumerate() {
        if base[i * 4 + 3] < 128 {
            *d = 0;
        }
    }
    let at = |dist: &[u16], x: i32, y: i32| -> u16 {
        if x < 0 || x >= w as i32 || y < 0 {
            0
        } else if y >= h as i32 {
            FAR
        } else {
            dist[(y as usize) * w + x as usize]
        }
    };
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = (y as usize) * w + x as usize;
            if dist[i] == 0 {
                continue;
            }
            let m = (at(&dist, x - 1, y) + 3)
                .min(at(&dist, x, y - 1) + 3)
                .min(at(&dist, x - 1, y - 1) + 4)
                .min(at(&dist, x + 1, y - 1) + 4);
            dist[i] = dist[i].min(m);
        }
    }
    for y in (0..h as i32).rev() {
        for x in (0..w as i32).rev() {
            let i = (y as usize) * w + x as usize;
            if dist[i] == 0 {
                continue;
            }
            let m = (at(&dist, x + 1, y) + 3)
                .min(at(&dist, x, y + 1) + 3)
                .min(at(&dist, x + 1, y + 1) + 4)
                .min(at(&dist, x - 1, y + 1) + 4);
            dist[i] = dist[i].min(m);
        }
    }
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let a0 = base[i * 4 + 3] as f32 / 255.0;
            if a0 <= 0.02 || dist[i] > 3 * 9 {
                continue;
            }
            let (xf, yf) = (x as f32, y as f32);
            let ray = |dx: f32, dy: f32, n: usize| -> f32 {
                let mut best = 0.0f32;
                for k in 1..=n {
                    let kf = k as f32;
                    let open = 1.0
                        - alpha((xf + dx * kf).round() as i32, (yf + dy * kf).round() as i32);
                    best = best.max(open * (1.0 - (kf - 1.0) / n as f32));
                }
                best
            };
            if dist[i] <= 3 * 7 {
                let amber = ray(0.8, -0.6, 6) * a0;
                let rose = ray(-0.97, -0.24, 5) * a0 * 0.75;
                if amber > 0.0 || rose > 0.0 {
                    for c in 0..3 {
                        let add = amber * RIM_AMBER[c] * 0.50 + rose * RIM_ROSE[c] * 0.40;
                        rim[i * 3 + c] = (add * a0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            if y < SHEEN_MAX_Y {
                let dpx = dist[i] as f32 / 3.0;
                let e = (1.0 - (dpx - 1.0) / 8.0).clamp(0.0, 1.0);
                let v = (e * a0 * 255.0).round().clamp(0.0, 255.0) as u8;
                if v > 0 {
                    sheen[i] = v;
                    sx0 = sx0.min(x);
                    sy0 = sy0.min(y);
                    sx1 = sx1.max(x + 1);
                    sy1 = sy1.max(y + 1);
                }
            }
        }
    }
    let rect = if sx0 < sx1 {
        (sx0 & !1, sy0 & !1, ((sx1 + 1) & !1).min(w), ((sy1 + 1) & !1).min(h))
    } else {
        (0, 0, 0, 0)
    };
    (rim, sheen, rect)
}

#[inline(always)]
fn add_light_px(dst: &mut [u8], add: [f32; 3]) {
    let a = dst[3] as f32;
    for c in 0..3 {
        dst[c] = (dst[c] as f32 + add[c]).min(a).round() as u8;
    }
}

fn apply_rim_rect(full: &mut [u8], rim: &[u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y * w + x;
            let r = &rim[i * 3..i * 3 + 3];
            if (r[0] | r[1] | r[2]) != 0 {
                add_light_px(&mut full[i * 4..i * 4 + 4], [r[0] as f32, r[1] as f32, r[2] as f32]);
            }
        }
    }
}

/// Soft diagonal band of light gliding along the hair outline (`amp` 0..1, `pos` on s = 0.6x + 0.8y).
#[allow(clippy::too_many_arguments)]
fn apply_sheen_rect(
    full: &mut [u8],
    sheen: &[u8],
    w: usize,
    rect: (usize, usize, usize, usize),
    amp: f32,
    pos: f32,
) {
    let (x0, y0, x1, y1) = rect;
    let inv_w = 1.0 / 26.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y * w + x;
            let m = sheen[i];
            if m == 0 {
                continue;
            }
            let d = (0.6 * x as f32 + 0.8 * y as f32 - pos) * inv_w;
            if d.abs() > 3.0 {
                continue;
            }
            let k = amp * (m as f32 / 255.0) * (-d * d).exp() * 0.55;
            add_light_px(
                &mut full[i * 4..i * 4 + 4],
                [SHEEN_RGB[0] * k, SHEEN_RGB[1] * k, SHEEN_RGB[2] * k],
            );
        }
    }
}

/// Warm pool of stage light behind her (drawn before the sprite, so it only shows around her).
/// Elliptical, fades to zero inside her own box, so it never leaves the column.
#[allow(clippy::too_many_arguments)]
fn draw_back_glow(buf: &mut [u8], ox_f: f32, oy_f: f32, scale: f32, x_lo: i32, x_hi: i32, y_lo: i32, strength: f32) {
    if strength <= 0.001 {
        return;
    }
    let cx = ox_f + 210.0 * scale;
    let cy = oy_f + 262.0 * scale;
    let rx = 186.0 * scale;
    let ry = 250.0 * scale;
    let y0 = ((cy - ry).floor() as i32).max(y_lo).max(0);
    let y1 = ((cy + ry).ceil() as i32).min(HEIGHT as i32);
    let col = [255.0f32, 168.0, 112.0];
    // k[c][i] = (1 - r2)^1.5 * strength * col/255 in 0..256 fixed point, indexed by r2 * 256.
    let mut lut = [[0u16; 257]; 3];
    for i in 0..=256usize {
        let f = (1.0 - i as f32 / 256.0).max(0.0).powf(1.5) * strength;
        for c in 0..3 {
            lut[c][i] = (f * col[c] / 255.0 * 256.0).round() as u16;
        }
    }
    let inv_rx = 1.0 / rx;
    for y in y0..y1 {
        let ny = (y as f32 + 0.5 - cy) / ry;
        let ny2 = ny * ny;
        let half = (1.0 - ny2).max(0.0).sqrt() * rx;
        if half <= 0.0 {
            continue;
        }
        let xa = ((cx - half).floor() as i32).max(x_lo).max(0);
        let xb = ((cx + half).ceil() as i32).min(x_hi).min(WIDTH as i32);
        let row = (y as usize) * WIDTH;
        for x in xa..xb {
            let nx = (x as f32 + 0.5 - cx) * inv_rx;
            let r2 = nx * nx + ny2;
            if r2 >= 1.0 {
                continue;
            }
            let li = (r2 * 256.0) as usize;
            let d = (row + x as usize) * 3;
            for c in 0..3 {
                let v = buf[d + c] as u32;
                buf[d + c] = (v + (((255 - v) * lut[c][li] as u32 + 128) >> 8)).min(255) as u8;
            }
        }
    }
}

fn parse_assets(layers: &str, parts: &str) -> Option<Assets> {
    let (under, over) = parse_layers(layers)?;
    if under.w != over.w || under.h != over.h || under.w < 2 || under.h < 2 {
        return None;
    }
    let (eyes, mouth) = parse_parts(parts)?;
    for k in ["open", "half", "closed", "open_up", "half_up", "closed_up"] {
        eyes.get(k)?;
    }
    for k in MOUTH_KEYS {
        mouth.get(k)?;
    }
    let under_premul = to_premul(&under.rgba);
    let over_premul = to_premul(&over.rgba);
    let mut base_premul = under_premul.clone();
    for (d, s) in base_premul.chunks_exact_mut(4).zip(over_premul.chunks_exact(4)) {
        blend_premul_px(d, s);
    }
    let (rim_add, sheen_i, sheen_rect) = compute_rim(&base_premul, under.w, under.h);
    apply_rim_rect(&mut base_premul, &rim_add, under.w, 0, 0, under.w, under.h);
    let (mw, mh) = (under.w / 2, under.h / 2);
    let mut base_mip2 = vec![0u8; mw * mh * 4];
    downsample_mip2_rect(&base_premul, under.w, &mut base_mip2, mw, 0, 0, mw, mh);
    let base_spans = under
        .spans
        .iter()
        .zip(&over.spans)
        .map(|(&(u0, u1), &(v0, v1))| match (u0 < u1, v0 < v1) {
            (true, true) => (u0.min(v0), u1.max(v1)),
            (true, false) => (u0, u1),
            (false, true) => (v0, v1),
            (false, false) => (0, 0),
        })
        .collect();
    let (strand_rgb, strand_ok) = strand_fit(&base_premul, &over_premul, under.w, under.h);
    Some(Assets {
        id: NEXT_ASSET_ID.fetch_add(1, Ordering::Relaxed),
        under,
        over,
        under_premul,
        over_premul,
        base_premul,
        base_mip2,
        base_spans,
        rim_add,
        sheen_i,
        sheen_rect,
        strand_rgb,
        strand_ok,
        eyes,
        mouth,
    })
}

/// Hanging 後れ毛 centre-line control points (sprite space), shared by the drawing and the fit check.
/// The root sits high and left enough to tuck under both normal bangs and parted wanlen hairlines.
const STRAND_HANG: [[f32; 2]; 4] = [[133.0, 128.0], [129.0, 174.0], [151.0, 210.0], [137.0, 263.0]];

fn straight_px(premul: &[u8], w: usize, h: usize, x: usize, y: usize) -> Option<[f32; 4]> {
    if x >= w || y >= h {
        return None;
    }
    let i = (y * w + x) * 4;
    let a = premul[i + 3] as f32;
    if a < 1.0 {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    let k = 255.0 / a;
    Some([premul[i] as f32 * k, premul[i + 1] as f32 * k, premul[i + 2] as f32 * k, a])
}

fn median3(v: &mut [[f32; 3]]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for (c, o) in out.iter_mut().enumerate() {
        v.sort_by(|a, b| a[c].total_cmp(&b[c]));
        *o = v[v.len() / 2][c];
    }
    out
}

fn colour_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Brown / chestnut / blonde / black: warm-ordered channels (R ≥ G ≥ B, give or take) unless very dark,
/// and not a saturated fabric red. Rejects veils (lilac), headgear (red) and the like.
fn hair_like(c: [f32; 3]) -> bool {
    let mx = c[0].max(c[1]).max(c[2]);
    if mx < 70.0 {
        return true;
    }
    c[0] + 6.0 >= c[1] && c[1] + 6.0 >= c[2] && c[0] > c[2] + 18.0 && c[0] - c[1] < 110.0
}

/// Hair colour for the 後れ毛 and whether this look should get one at all.
///
/// The colour is the median of opaque, non-skin pixels in the side hair right beside the strand's
/// root (sprite x 100..122, y 150..205), so earrings and the neck no longer wash it out. The strand
/// is switched off when that colour is not hair-like (veil, headgear) or when the upper layer
/// (mask, hood) hides most of the strand's path over the cheek.
fn strand_fit(base: &[u8], over: &[u8], w: usize, h: usize) -> ([f32; 3], bool) {
    const FALLBACK: [f32; 3] = [168.0, 104.0, 64.0];
    // Her cheek skin, for telling skin from hair.
    let mut skin: Vec<[f32; 3]> = Vec::new();
    for y in (205..226).step_by(4) {
        for x in (150..176).step_by(4) {
            if let Some(p) = straight_px(base, w, h, x, y) {
                if p[3] > 230.0 {
                    skin.push([p[0], p[1], p[2]]);
                }
            }
        }
    }
    if skin.len() < 6 {
        return (FALLBACK, false);
    }
    let skin = median3(&mut skin);
    let mut hair: Vec<[f32; 3]> = Vec::new();
    for y in (150..205).step_by(3) {
        for x in (100..122).step_by(2) {
            if let Some(p) = straight_px(base, w, h, x, y) {
                let c = [p[0], p[1], p[2]];
                if p[3] > 230.0 && colour_dist(c, skin) > 48.0 {
                    hair.push(c);
                }
            }
        }
    }
    if hair.len() < 30 {
        return (FALLBACK, false);
    }
    let mut rgb = median3(&mut hair);
    // If a dark side accessory (e.g. wrestling earguard) sits over the side-hair sample, the side
    // median looks black even on brown hair. Check the bangs right above the root: genuine black
    // hair stays dark there (or is skin on wanlen), while brown hair under an earguard reads warm.
    if rgb[0].max(rgb[1]).max(rgb[2]) < 70.0 {
        let mut bangs: Vec<[f32; 3]> = Vec::new();
        for y in (128..144).step_by(2) {
            for x in (145..175).step_by(3) {
                if let Some(p) = straight_px(base, w, h, x, y) {
                    let c = [p[0], p[1], p[2]];
                    if p[3] > 230.0 && colour_dist(c, skin) > 48.0 {
                        bangs.push(c);
                    }
                }
            }
        }
        if bangs.len() >= 15 {
            let b = median3(&mut bangs);
            if hair_like(b) && b[0].max(b[1]).max(b[2]) > 90.0 {
                rgb = b;
            }
        }
    }
    // How much of the hanging strand's path (past the fringe) the upper layer covers.
    let mut covered = 0;
    let n = 16;
    for i in 0..n {
        let u = 0.25 + 0.75 * i as f32 / (n - 1) as f32;
        let v = 1.0 - u;
        let c = STRAND_HANG;
        let x = v * v * v * c[0][0] + 3.0 * v * v * u * c[1][0] + 3.0 * v * u * u * c[2][0] + u * u * u * c[3][0];
        let y = v * v * v * c[0][1] + 3.0 * v * v * u * c[1][1] + 3.0 * v * u * u * c[2][1] + u * u * u * c[3][1];
        let (xi, yi) = (x.round() as usize, y.round() as usize);
        if xi < w && yi < h && over[(yi * w + xi) * 4 + 3] > 128 {
            covered += 1;
        }
    }
    let ok = hair_like(rgb) && covered * 10 < n * 4;
    (rgb, ok)
}

/// The 後れ毛 as vector strokes in sprite space: a soft contact shadow on the skin, the main strand
/// (tapering to a fine tip), a finer companion wisp and a thin highlight. `loose` 0 = tucked away
/// along the hairline, 1 = hanging over her right cheek; `swing` moves the tip (px).
fn strand_shape(hair: [f32; 3], loose: f32, swing: f32) -> Option<Shape> {
    if loose <= 0.02 {
        return None;
    }
    let l = loose.clamp(0.0, 1.0);
    let vis = l * l * (3.0 - 2.0 * l);
    // Cubic Bézier control points: hanging (over the cheek) and tucked (folded up along the hairline).
    let hang = STRAND_HANG;
    let tuck = [[133.0f32, 128.0], [128.0, 148.0], [123.0, 166.0], [119.0, 182.0]];
    let ctrl: Vec<[f32; 2]> = (0..4)
        .map(|i| {
            [
                tuck[i][0] + (hang[i][0] - tuck[i][0]) * l,
                tuck[i][1] + (hang[i][1] - tuck[i][1]) * l,
            ]
        })
        .collect();
    let bez = |u: f32| {
        let v = 1.0 - u;
        let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
        [
            a * ctrl[0][0] + b * ctrl[1][0] + c * ctrl[2][0] + d * ctrl[3][0],
            a * ctrl[0][1] + b * ctrl[1][1] + c * ctrl[2][1] + d * ctrl[3][1],
        ]
    };
    const N: usize = 26;
    let centre: Vec<[f32; 2]> = (0..=N)
        .map(|i| {
            let u = i as f32 / N as f32;
            let p = bez(u);
            // The tip swings most; the root stays pinned under the fringe.
            let s = swing * l * u.powf(1.6);
            [p[0] + s, p[1] - 0.12 * s.abs() * u]
        })
        .collect();
    // Ribbon polygon around a centre line with width w(u), optionally offset sideways by side(u).
    let ribbon = |pts: &[[f32; 2]], u0: f32, u1: f32, width: &dyn Fn(f32) -> f32, side: &dyn Fn(f32) -> f32, d: [f32; 2]| {
        let m = pts.len() - 1;
        let mut left = Vec::with_capacity(m + 1);
        let mut right = Vec::with_capacity(m + 1);
        for i in 0..=m {
            let u = i as f32 / m as f32;
            if u < u0 - 1e-4 || u > u1 + 1e-4 {
                continue;
            }
            let a = pts[i.saturating_sub(1)];
            let b = pts[(i + 1).min(m)];
            let (tx, ty) = (b[0] - a[0], b[1] - a[1]);
            let len = (tx * tx + ty * ty).sqrt().max(1e-3);
            let (nx, ny) = (-ty / len, tx / len);
            let off = side(u);
            let hw = 0.5 * width(u);
            let c = [pts[i][0] + nx * off + d[0], pts[i][1] + ny * off + d[1]];
            left.push([c[0] + nx * hw, c[1] + ny * hw]);
            right.push([c[0] - nx * hw, c[1] - ny * hw]);
        }
        right.reverse();
        left.extend(right);
        left
    };
    let main_w = |u: f32| 0.5 + 5.2 * (1.0 - u).powf(0.9);
    let no_side = |_u: f32| 0.0;
    let deep = [hair[0] * 0.9, hair[1] * 0.88, hair[2] * 0.88];
    let lit = [
        hair[0] + (255.0 - hair[0]) * 0.42,
        hair[1] + (236.0 - hair[1]) * 0.42,
        hair[2] + (208.0 - hair[2]) * 0.42,
    ];
    let tip = centre[N];
    let root = centre[0];
    let along = |stops: Vec<(f32, [f32; 4])>| Paint::Linear([root[0], root[1], tip[0], tip[1]], stops);
    let mut ops = Vec::new();
    // Contact shadow: the strand lies on her skin, so it casts a soft, faint shadow down-right.
    let shadow_w = |u: f32| 2.0 + 6.5 * (1.0 - u).powf(0.9);
    ops.push(Op::Fill {
        evenodd: false,
        paint: along(vec![
            (0.0, [96.0, 52.0, 44.0, 0.0]),
            (0.15, [96.0, 52.0, 44.0, 0.13 * vis]),
            (1.0, [96.0, 52.0, 44.0, 0.05 * vis]),
        ]),
        polys: vec![ribbon(&centre, 0.0, 1.0, &shadow_w, &no_side, [1.5, 1.9])],
    });
    // Main strand: full hair colour at the root, thinning and fading into a fine tip.
    ops.push(Op::Fill {
        evenodd: false,
        paint: along(vec![
            (0.0, [deep[0], deep[1], deep[2], 0.97 * vis]),
            (0.7, [hair[0], hair[1], hair[2], 0.92 * vis]),
            (1.0, [hair[0], hair[1], hair[2], 0.45 * vis]),
        ]),
        polys: vec![ribbon(&centre, 0.0, 1.0, &main_w, &no_side, [0.0, 0.0])],
    });
    // Companion wisp: peels away from the main strand towards her cheek and ends sooner.
    let wisp_w = |u: f32| 0.3 + 2.2 * (1.0 - u).powf(0.9);
    let wisp_side = |u: f32| -6.5 * ((u - 0.22) / 0.6).clamp(0.0, 1.0).powf(1.3) * l;
    ops.push(Op::Fill {
        evenodd: false,
        paint: along(vec![
            (0.0, [deep[0], deep[1], deep[2], 0.85 * vis]),
            (0.8, [hair[0], hair[1], hair[2], 0.5 * vis]),
            (1.0, [hair[0], hair[1], hair[2], 0.0]),
        ]),
        polys: vec![ribbon(&centre[..=N * 4 / 5], 0.18, 1.0, &wisp_w, &wisp_side, [0.0, 0.0])],
    });
    // Thin highlight riding the upper curve (catches the same warm key as the rim light).
    let hi_w = |u: f32| 0.3 + 1.3 * (1.0 - u);
    let hi_side = |u: f32| 1.2 * (1.0 - u);
    ops.push(Op::Fill {
        evenodd: false,
        paint: along(vec![
            (0.0, [lit[0], lit[1], lit[2], 0.0]),
            (0.3, [lit[0], lit[1], lit[2], 0.42 * vis]),
            (0.75, [lit[0], lit[1], lit[2], 0.0]),
        ]),
        polys: vec![ribbon(&centre, 0.1, 0.8, &hi_w, &hi_side, [0.0, 0.0])],
    });
    Some(Shape { anchor: root, ops })
}

// ---------------------------------------------------------------- shape mixing

fn compatible(a: &Shape, b: &Shape) -> bool {
    a.ops.len() == b.ops.len()
        && a.ops.iter().zip(&b.ops).all(|(x, y)| match (x, y) {
            (Op::Save, Op::Save) | (Op::Restore, Op::Restore) => true,
            (
                Op::Fill {
                    evenodd: e1,
                    paint: p1,
                    polys: q1,
                },
                Op::Fill {
                    evenodd: e2,
                    paint: p2,
                    polys: q2,
                },
            ) => e1 == e2 && paint_compatible(p1, p2) && polys_compatible(q1, q2),
            (
                Op::Clip {
                    evenodd: e1,
                    polys: q1,
                },
                Op::Clip {
                    evenodd: e2,
                    polys: q2,
                },
            ) => e1 == e2 && polys_compatible(q1, q2),
            _ => false,
        })
}

fn polys_compatible(a: &[Vec<[f32; 2]>], b: &[Vec<[f32; 2]>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.len() == q.len())
}

fn paint_compatible(a: &Paint, b: &Paint) -> bool {
    match (a, b) {
        (Paint::Solid(_), Paint::Solid(_)) => true,
        (Paint::Linear(_, s1), Paint::Linear(_, s2))
        | (Paint::Radial(_, s1), Paint::Radial(_, s2)) => s1.len() == s2.len(),
        _ => false,
    }
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn lerp_stops(a: &[(f32, [f32; 4])], b: &[(f32, [f32; 4])], t: f32) -> Vec<(f32, [f32; 4])> {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x.0 + (y.0 - x.0) * t, lerp4(x.1, y.1, t)))
        .collect()
}

fn lerp_polys(a: &[Vec<[f32; 2]>], b: &[Vec<[f32; 2]>], t: f32) -> Vec<Vec<[f32; 2]>> {
    a.iter()
        .zip(b)
        .map(|(p, q)| {
            p.iter()
                .zip(q)
                .map(|(u, v)| [u[0] + (v[0] - u[0]) * t, u[1] + (v[1] - u[1]) * t])
                .collect()
        })
        .collect()
}

/// Vertex-interpolates two shapes that were drawn by the same Canvasぬくみ code path.
fn lerp_shape(a: &Shape, b: &Shape, t: f32) -> Shape {
    let ops = a
        .ops
        .iter()
        .zip(&b.ops)
        .map(|(x, y)| match (x, y) {
            (
                Op::Fill {
                    evenodd,
                    paint: p1,
                    polys: q1,
                },
                Op::Fill {
                    paint: p2,
                    polys: q2,
                    ..
                },
            ) => {
                let paint = match (p1, p2) {
                    (Paint::Solid(c1), Paint::Solid(c2)) => Paint::Solid(lerp4(*c1, *c2, t)),
                    (Paint::Linear(g1, s1), Paint::Linear(g2, s2)) => {
                        Paint::Linear(lerp4(*g1, *g2, t), lerp_stops(s1, s2, t))
                    }
                    (Paint::Radial(g1, s1), Paint::Radial(g2, s2)) => Paint::Radial(
                        [0, 1, 2, 3, 4, 5].map(|i| g1[i] + (g2[i] - g1[i]) * t),
                        lerp_stops(s1, s2, t),
                    ),
                    _ => p1.clone(),
                };
                Op::Fill {
                    evenodd: *evenodd,
                    paint,
                    polys: lerp_polys(q1, q2, t),
                }
            }
            (Op::Clip { evenodd, polys: q1 }, Op::Clip { polys: q2, .. }) => Op::Clip {
                evenodd: *evenodd,
                polys: lerp_polys(q1, q2, t),
            },
            _ => x.clone(),
        })
        .collect();
    Shape {
        anchor: [
            a.anchor[0] + (b.anchor[0] - a.anchor[0]) * t,
            a.anchor[1] + (b.anchor[1] - a.anchor[1]) * t,
        ],
        ops,
    }
}

/// Scales a mouth key around its anchor (`sy` vertically, plus gentle horizontal puckering on
/// rounded vowels `u`/`w`/`o`/`sh` so quiet speech keeps a round pucker instead of flattening).
fn scale_mouth(shape: &Shape, key: &str, sy: f32) -> Shape {
    let sx = match key {
        "u" | "w" => 0.72 + 0.28 * sy,
        "o" => 0.78 + 0.22 * sy,
        "sh" => 0.88 + 0.12 * sy,
        _ => 1.0,
    };
    let ax = shape.anchor[0];
    let ay = shape.anchor[1];
    let f = |p: &Vec<Vec<[f32; 2]>>| -> Vec<Vec<[f32; 2]>> {
        p.iter()
            .map(|q| {
                q.iter()
                    .map(|v| [ax + (v[0] - ax) * sx, ay + (v[1] - ay) * sy])
                    .collect()
            })
            .collect()
    };
    let ops = shape
        .ops
        .iter()
        .map(|op| match op {
            Op::Fill {
                evenodd,
                paint,
                polys,
            } => {
                let paint = match paint {
                    Paint::Linear(g, s) => Paint::Linear(
                        [
                            ax + (g[0] - ax) * sx,
                            ay + (g[1] - ay) * sy,
                            ax + (g[2] - ax) * sx,
                            ay + (g[3] - ay) * sy,
                        ],
                        s.clone(),
                    ),
                    Paint::Radial(g, s) => Paint::Radial(
                        [
                            ax + (g[0] - ax) * sx,
                            ay + (g[1] - ay) * sy,
                            g[2] * sx.min(sy),
                            ax + (g[3] - ax) * sx,
                            ay + (g[4] - ay) * sy,
                            g[5] * sx.max(sy),
                        ],
                        s.clone(),
                    ),
                    other => other.clone(),
                };
                Op::Fill {
                    evenodd: *evenodd,
                    paint,
                    polys: f(polys),
                }
            }
            Op::Clip { evenodd, polys } => Op::Clip {
                evenodd: *evenodd,
                polys: f(polys),
            },
            other => other.clone(),
        })
        .collect();
    Shape {
        anchor: shape.anchor,
        ops,
    }
}

/// Squashes the shape vertically around its anchor (mouth opening by loudness).
#[allow(dead_code)]
fn scale_y(shape: &Shape, sy: f32) -> Shape {
    scale_mouth(shape, "", sy)
}

// ---------------------------------------------------------------- raster

/// Premultiplied RGBA patch with a clip stack, covering a small box of the layer space.
struct Patch {
    x0: i32,
    y0: i32,
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
    clip: Vec<Vec<f32>>,
    cov: Vec<f32>,
    xs: Vec<(f32, i32)>,
}

impl Patch {
    fn new(x0: i32, y0: i32, w: usize, h: usize) -> Self {
        Self {
            x0,
            y0,
            w,
            h,
            px: vec![[0.0; 4]; w * h],
            clip: Vec::new(),
            cov: vec![0.0; w * h],
            xs: Vec::new(),
        }
    }

    /// Anti-aliased coverage (0..1) of the polygons: SUB sub-scanlines per row, exact span ends.
    fn coverage(&mut self, polys: &[Vec<[f32; 2]>], evenodd: bool) {
        self.cov.iter_mut().for_each(|c| *c = 0.0);
        let wsub = 1.0 / SUB as f32;
        let (pw, x0f) = (self.w as f32, self.x0 as f32);
        for py in 0..self.h {
            let row = &mut self.cov[py * self.w..(py + 1) * self.w];
            for s in 0..SUB {
                let y = self.y0 as f32 + py as f32 + (s as f32 + 0.5) * wsub;
                self.xs.clear();
                for poly in polys {
                    let n = poly.len();
                    for i in 0..n {
                        let a = poly[i];
                        let b = poly[(i + 1) % n];
                        if (a[1] <= y && b[1] > y) || (b[1] <= y && a[1] > y) {
                            let t = (y - a[1]) / (b[1] - a[1]);
                            self.xs.push((
                                a[0] + (b[0] - a[0]) * t - x0f,
                                if b[1] > a[1] { 1 } else { -1 },
                            ));
                        }
                    }
                }
                if self.xs.len() < 2 {
                    continue;
                }
                self.xs.sort_by(|p, q| p.0.total_cmp(&q.0));
                let mut wind = 0i32;
                for k in 0..self.xs.len() - 1 {
                    wind += self.xs[k].1;
                    let inside = if evenodd { wind % 2 != 0 } else { wind != 0 };
                    if !inside {
                        continue;
                    }
                    let (a, b) = (self.xs[k].0.clamp(0.0, pw), self.xs[k + 1].0.clamp(0.0, pw));
                    if b <= a {
                        continue;
                    }
                    let (ia, ib) = (a as usize, b as usize);
                    if ia == ib {
                        row[ia.min(self.w - 1)] += (b - a) * wsub;
                    } else {
                        row[ia] += (ia as f32 + 1.0 - a) * wsub;
                        for c in row.iter_mut().take(ib).skip(ia + 1) {
                            *c += wsub;
                        }
                        if ib < self.w {
                            row[ib] += (b - ib as f32) * wsub;
                        }
                    }
                }
            }
        }
    }

    fn fill(&mut self, polys: &[Vec<[f32; 2]>], evenodd: bool, paint: &Paint) {
        self.coverage(polys, evenodd);
        let clip = self.clip.last();
        for py in 0..self.h {
            for pxi in 0..self.w {
                let i = py * self.w + pxi;
                let mut c = self.cov[i].min(1.0);
                if let Some(m) = clip {
                    c *= m[i];
                }
                if c <= 0.0 {
                    continue;
                }
                let x = self.x0 as f32 + pxi as f32 + 0.5;
                let y = self.y0 as f32 + py as f32 + 0.5;
                let col = paint_at(paint, x, y);
                let a = col[3] * c;
                let d = &mut self.px[i];
                let k = 1.0 - a;
                d[0] = col[0] * a + d[0] * k;
                d[1] = col[1] * a + d[1] * k;
                d[2] = col[2] * a + d[2] * k;
                d[3] = a + d[3] * k;
            }
        }
    }

    fn push_clip(&mut self, polys: &[Vec<[f32; 2]>], evenodd: bool) {
        self.coverage(polys, evenodd);
        let mut m: Vec<f32> = self.cov.iter().map(|c| c.min(1.0)).collect();
        if let Some(prev) = self.clip.last() {
            m.iter_mut().zip(prev).for_each(|(a, b)| *a *= *b);
        }
        self.clip.push(m);
    }

    fn draw(&mut self, shape: &Shape) {
        // Save/Restore bracket clips; remember the clip depth at each save.
        let mut saves: Vec<usize> = Vec::new();
        for op in &shape.ops {
            match op {
                Op::Save => saves.push(self.clip.len()),
                Op::Restore => {
                    let depth = saves.pop().unwrap_or(0);
                    self.clip.truncate(depth);
                }
                Op::Clip { evenodd, polys } => self.push_clip(polys, *evenodd),
                Op::Fill {
                    evenodd,
                    paint,
                    polys,
                } => self.fill(polys, *evenodd, paint),
            }
        }
        self.clip.clear();
    }
}

fn stop_color(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let Some(first) = stops.first() else {
        return [0.0; 4];
    };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        if t <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-6);
            return lerp4(w[0].1, w[1].1, (t - w[0].0) / span);
        }
    }
    stops[stops.len() - 1].1
}

fn paint_at(p: &Paint, x: f32, y: f32) -> [f32; 4] {
    match p {
        Paint::Solid(c) => *c,
        Paint::Linear(g, stops) => {
            let (dx, dy) = (g[2] - g[0], g[3] - g[1]);
            let l2 = (dx * dx + dy * dy).max(1e-6);
            let t = (((x - g[0]) * dx + (y - g[1]) * dy) / l2).clamp(0.0, 1.0);
            stop_color(stops, t)
        }
        Paint::Radial(g, stops) => {
            // Exact for concentric gradients (how Canvasぬくみ uses them); centred on the end circle otherwise.
            let d = ((x - g[3]).powi(2) + (y - g[4]).powi(2)).sqrt();
            let t = ((d - g[2]) / (g[5] - g[2]).max(1e-6)).clamp(0.0, 1.0);
            stop_color(stops, t)
        }
    }
}

fn shape_bounds(shapes: &[&Shape], bounds: &mut [f32; 4]) {
    for s in shapes {
        for op in &s.ops {
            let polys = match op {
                Op::Fill { polys, .. } => polys,
                _ => continue,
            };
            for p in polys {
                for v in p {
                    bounds[0] = bounds[0].min(v[0]);
                    bounds[1] = bounds[1].min(v[1]);
                    bounds[2] = bounds[2].max(v[0]);
                    bounds[3] = bounds[3].max(v[1]);
                }
            }
        }
    }
}

/// Renders the weighted blend of up to two key shapes: one vertex-lerped raster when the shapes
/// came from the same drawing path, else a pixel crossfade of the two rasters.
fn render_mix(a: &Shape, b: &Shape, t: f32) -> Option<Patch> {
    let mut bd = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    shape_bounds(&[a, b], &mut bd);
    if bd[0] > bd[2] {
        return None;
    }
    let x0 = bd[0].floor() as i32 - 1;
    let y0 = bd[1].floor() as i32 - 1;
    let w = (bd[2].ceil() as i32 + 2 - x0).max(1) as usize;
    let h = (bd[3].ceil() as i32 + 2 - y0).max(1) as usize;
    let t = t.clamp(0.0, 1.0);
    let mut p = Patch::new(x0, y0, w, h);
    if t < 0.02 {
        p.draw(a);
    } else if t > 0.98 {
        p.draw(b);
    } else if compatible(a, b) {
        p.draw(&lerp_shape(a, b, t));
    } else {
        p.draw(a);
        let mut q = Patch::new(x0, y0, w, h);
        q.draw(b);
        for (d, s) in p.px.iter_mut().zip(&q.px) {
            *d = lerp4(*d, *s, t);
        }
    }
    Some(p)
}

struct FaceScratch {
    assets_id: u64,
    w: usize,
    h: usize,
    full: Vec<u8>,
    mip2: Vec<u8>,
    prev_dirty: (usize, usize, usize, usize),
}

impl FaceScratch {
    const fn new() -> Self {
        Self {
            assets_id: 0,
            w: 0,
            h: 0,
            full: Vec::new(),
            mip2: Vec::new(),
            prev_dirty: (0, 0, 0, 0),
        }
    }
}

thread_local! {
    static FACE_SCRATCH: RefCell<FaceScratch> = const { RefCell::new(FaceScratch::new()) };
}

fn composite_face_into_scratch(sc: &mut FaceScratch, a: &Assets, patches: &[&Patch], sheen: (f32, f32)) {
    let (w, h) = (a.under.w, a.under.h);
    if sc.assets_id != a.id || sc.w != w || sc.h != h {
        sc.assets_id = a.id;
        sc.w = w;
        sc.h = h;
        sc.full.clear();
        sc.full.extend_from_slice(&a.base_premul);
        sc.mip2.clear();
        sc.mip2.extend_from_slice(&a.base_mip2);
        sc.prev_dirty = (0, 0, 0, 0);
    }

    let mut cx0 = w;
    let mut cy0 = h;
    let mut cx1 = 0usize;
    let mut cy1 = 0usize;
    for p in patches {
        let px0 = p.x0.max(0) as usize;
        let py0 = p.y0.max(0) as usize;
        let px1 = ((p.x0 + p.w as i32).max(0) as usize).min(w);
        let py1 = ((p.y0 + p.h as i32).max(0) as usize).min(h);
        if px0 < px1 && py0 < py1 {
            cx0 = cx0.min(px0);
            cy0 = cy0.min(py0);
            cx1 = cx1.max(px1);
            cy1 = cy1.max(py1);
        }
    }
    let sheen_on = sheen.0 > 0.003 && a.sheen_rect.0 < a.sheen_rect.2;
    if sheen_on {
        let r = a.sheen_rect;
        cx0 = cx0.min(r.0);
        cy0 = cy0.min(r.1);
        cx1 = cx1.max(r.2);
        cy1 = cy1.max(r.3);
    }
    let cur = if cx0 < cx1 && cy0 < cy1 {
        (cx0 & !1, cy0 & !1, ((cx1 + 1) & !1).min(w), ((cy1 + 1) & !1).min(h))
    } else {
        (0, 0, 0, 0)
    };
    let prev = sc.prev_dirty;
    let upd = match (prev.0 < prev.2 && prev.1 < prev.3, cur.0 < cur.2 && cur.1 < cur.3) {
        (true, true) => (
            prev.0.min(cur.0),
            prev.1.min(cur.1),
            prev.2.max(cur.2),
            prev.3.max(cur.3),
        ),
        (true, false) => prev,
        (false, true) => cur,
        (false, false) => (0, 0, 0, 0),
    };
    sc.prev_dirty = cur;

    let (ux0, uy0, ux1, uy1) = upd;
    if ux0 >= ux1 || uy0 >= uy1 {
        return;
    }

    for y in uy0..uy1 {
        let r0 = (y * w + ux0) * 4;
        let r1 = (y * w + ux1) * 4;
        sc.full[r0..r1].copy_from_slice(&a.under_premul[r0..r1]);
    }
    for p in patches {
        let px0 = (p.x0.max(ux0 as i32)) as usize;
        let py0 = (p.y0.max(uy0 as i32)) as usize;
        let px1 = ((p.x0 + p.w as i32).min(ux1 as i32).max(0)) as usize;
        let py1 = ((p.y0 + p.h as i32).min(uy1 as i32).max(0)) as usize;
        if px0 >= px1 || py0 >= py1 {
            continue;
        }
        for y in py0..py1 {
            let sy = (y as i32 - p.y0) as usize;
            let dst_row = y * w;
            let src_row = sy * p.w;
            for x in px0..px1 {
                let sx = (x as i32 - p.x0) as usize;
                let s = p.px[src_row + sx];
                let alpha = s[3].clamp(0.0, 1.0);
                if alpha <= 0.002 {
                    continue;
                }
                let d = (dst_row + x) * 4;
                let k = 1.0 - alpha;
                sc.full[d] = (s[0] + sc.full[d] as f32 * k).round().clamp(0.0, 255.0) as u8;
                sc.full[d + 1] = (s[1] + sc.full[d + 1] as f32 * k).round().clamp(0.0, 255.0) as u8;
                sc.full[d + 2] = (s[2] + sc.full[d + 2] as f32 * k).round().clamp(0.0, 255.0) as u8;
                sc.full[d + 3] = (alpha * 255.0 + sc.full[d + 3] as f32 * k)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
    for y in uy0..uy1 {
        let row = y * w;
        for x in ux0..ux1 {
            let i = (row + x) * 4;
            blend_premul_px(&mut sc.full[i..i + 4], &a.over_premul[i..i + 4]);
        }
    }
    apply_rim_rect(&mut sc.full, &a.rim_add, w, ux0, uy0, ux1, uy1);
    if sheen_on {
        apply_sheen_rect(&mut sc.full, &a.sheen_i, w, a.sheen_rect, sheen.0, sheen.1);
    }
    downsample_mip2_rect(
        &sc.full,
        w,
        &mut sc.mip2,
        w / 2,
        ux0 / 2,
        uy0 / 2,
        ux1 / 2,
        uy1 / 2,
    );
}

#[inline(always)]
fn sample_border_texel(tex: &[u8], tw: i32, th: i32, ix: i32, iy: i32, clamp_hem: bool) -> [u8; 4] {
    if ix < 0 || ix >= tw || iy < 0 {
        return [0, 0, 0, 0];
    }
    let cy = if iy >= th {
        if clamp_hem && iy == th {
            th - 1
        } else {
            return [0, 0, 0, 0];
        }
    } else {
        iy
    };
    let s = ((cy as usize) * (tw as usize) + (ix as usize)) * 4;
    [tex[s], tex[s + 1], tex[s + 2], tex[s + 3]]
}

#[allow(clippy::too_many_arguments)]
fn blit_warped_bilinear(
    buf: &mut [u8],
    tex: &[u8],
    tw: usize,
    th: usize,
    tex_scale: f32,
    spans: &[(u16, u16)],
    fw: usize,
    fh: usize,
    ox: i32,
    oy: i32,
    scale: f32,
    pose: &NukumiPose,
    clip: Option<(i32, i32)>,
) {
    let ox_f = ox as f32 + pose.sub_x;
    let oy_f = oy as f32 + pose.sub_y;
    let (cx0, cx1) = clip.unwrap_or((0, WIDTH as i32));
    let left_guard = if clip.is_none() && ox >= 843 { 843 } else { 0 };
    let x_clip0 = cx0.max(left_guard).max(0);
    let x_clip1 = cx1.min(WIDTH as i32);
    if x_clip0 >= x_clip1 {
        return;
    }
    let top_guard = if clip.is_none() && oy == BOX_Y && (scale - 1.0).abs() < 0.02 {
        BOX_Y - 3
    } else {
        0
    };
    let y_min = ((oy_f - 4.0 * scale).floor() as i32).max(top_guard).max(0);
    let y_max = ((oy_f + (fh as f32 + 2.0) * scale).ceil() as i32).min(HEIGHT as i32);
    let (tw_i, th_i) = (tw as i32, th as i32);

    // Local chin/jaw-drop warp (horizontal mask LUT in texture x, works for full and mip2).
    // Strictly zero for sy <= 272 (protects headset mic tip at sy <= 268, nose, eyes),
    // |sx - 210| >= 74 (protects side hair/earrings), and sy >= 336 (protects collar/torso).
    let jaw_on = pose.jaw_drop > 0.015;
    let mut wx_lut = [0i32; 420];
    if jaw_on {
        for (x_tex, slot) in wx_lut.iter_mut().enumerate().take(tw.min(420)) {
            let sx = (x_tex as f32 + 0.5) / tex_scale;
            let d = (sx - 210.0).abs();
            let wx = if d <= 36.0 {
                1.0
            } else if d < 74.0 {
                let u = (d - 36.0) / 38.0;
                1.0 - u * u * (3.0 - 2.0 * u)
            } else {
                0.0
            };
            *slot = (wx * 256.0).round() as i32;
        }
    }

    for fy_scr in y_min..y_max {
        let qy = (fy_scr as f32 + 0.5 - oy_f) / scale;
        if qy < -6.0 || qy > fh as f32 + 0.5 {
            continue;
        }
        let clamp_hem = qy <= fh as f32;

        // Smooth spine/neck weights: waist hem stays planted at y=570, torso leans around (210, 566),
        // neck flexes over y=312..364 so the head tilts and nods cleanly around (210, 332).
        let ut = ((570.0 - qy) / 50.0).clamp(0.0, 1.0);
        let w_torso = ut * ut * (3.0 - 2.0 * ut);
        let uh = ((364.0 - qy) / 52.0).clamp(0.0, 1.0);
        let w_head = uh * uh * (3.0 - 2.0 * uh);
        let ub = ((570.0 - qy) / 180.0).clamp(0.0, 1.0);
        let swell = (1.0 - ((qy - 385.0) / 68.0).powi(2)).max(0.0);
        let w_breath = ub * ub * (3.0 - 2.0 * ub) + 0.22 * swell;

        let (sb, cb) = (pose.body_lean * w_torso).sin_cos();
        let (sh, ch) = (pose.head_tilt * w_head).sin_cos();
        let dy_shift = pose.breath_lift * w_breath - pose.head_nod * w_head;

        let inv_row = |qx: f32| -> (f32, f32) {
            let dx0 = qx - 210.0;
            let dy0 = qy - 566.0;
            let tx = 210.0 + dx0 * cb + dy0 * sb;
            let ty = 566.0 - dx0 * sb + dy0 * cb;
            let hdx = tx - 210.0;
            let hdy = ty - 332.0;
            let sx = 210.0 + hdx * ch + hdy * sh;
            let sy = 332.0 - hdx * sh + hdy * ch + dy_shift;
            (sx, sy)
        };

        let (_, sy_mid) = inv_row(210.0);
        let jaw_row_fp = if jaw_on && sy_mid > 272.0 && sy_mid < 336.0 {
            let wy = if sy_mid < 290.0 {
                let u = (sy_mid - 272.0) / 18.0;
                u * u * (3.0 - 2.0 * u)
            } else if sy_mid <= 308.0 {
                1.0
            } else {
                let u = (sy_mid - 308.0) / 28.0;
                1.0 - u * u * (3.0 - 2.0 * u)
            };
            (pose.jaw_drop * wy * tex_scale * 256.0).round() as i32
        } else {
            0
        };
        let r0 = (sy_mid.floor() as i32 - 8).clamp(0, fh as i32 - 1) as usize;
        let r1 = (sy_mid.ceil() as i32 + 8).clamp(0, fh as i32 - 1) as usize;
        let mut s_min = fw as u16;
        let mut s_max = 0u16;
        for &(a0, a1) in &spans[r0..=r1] {
            if a0 < a1 {
                s_min = s_min.min(a0);
                s_max = s_max.max(a1);
            }
        }
        if s_min >= s_max {
            continue;
        }

        let x_start = ((ox_f + (s_min as f32 - 18.0) * scale).floor() as i32).max(x_clip0);
        let x_end = ((ox_f + (s_max as f32 + 18.0) * scale).ceil() as i32).min(x_clip1);
        if x_start >= x_end {
            continue;
        }

        let (sx0, sy0) = inv_row(0.0);
        let (sx1, sy1) = inv_row(1.0);
        let dsx = sx1 - sx0;
        let dsy = sy1 - sy0;
        let qx_start = (x_start as f32 + 0.5 - ox_f) / scale;
        let mut u_fp = (((sx0 + qx_start * dsx) * tex_scale - 0.5) * 256.0).round() as i32;
        let mut v_fp = (((sy0 + qx_start * dsy) * tex_scale - 0.5) * 256.0).round() as i32;
        let du_fp = ((dsx * tex_scale / scale) * 256.0).round() as i32;
        let dv_fp = ((dsy * tex_scale / scale) * 256.0).round() as i32;

        let row_dst = (fy_scr as usize) * WIDTH;
        for fx_scr in x_start..x_end {
            let ix = u_fp >> 8;
            let v_eff = if jaw_row_fp > 0 {
                let ix_c = ix.clamp(0, (tw_i - 1).min(419)) as usize;
                v_fp - ((jaw_row_fp * wx_lut[ix_c]) >> 8)
            } else {
                v_fp
            };
            let iy = v_eff >> 8;
            let fx = (u_fp & 255) as u32;
            let fy = (v_eff & 255) as u32;
            u_fp += du_fp;
            v_fp += dv_fp;

            if ix < -1 || ix >= tw_i || iy < -1 || iy >= th_i {
                continue;
            }

            let (p00, p10, p01, p11) = if ix >= 0 && ix + 1 < tw_i && iy >= 0 && iy + 1 < th_i {
                let i00 = ((iy as usize) * tw + (ix as usize)) * 4;
                let i10 = i00 + 4;
                let i01 = i00 + tw * 4;
                let i11 = i01 + 4;
                if (tex[i00 + 3] | tex[i10 + 3] | tex[i01 + 3] | tex[i11 + 3]) == 0 {
                    continue;
                }
                (
                    [tex[i00], tex[i00 + 1], tex[i00 + 2], tex[i00 + 3]],
                    [tex[i10], tex[i10 + 1], tex[i10 + 2], tex[i10 + 3]],
                    [tex[i01], tex[i01 + 1], tex[i01 + 2], tex[i01 + 3]],
                    [tex[i11], tex[i11 + 1], tex[i11 + 2], tex[i11 + 3]],
                )
            } else {
                let q00 = sample_border_texel(tex, tw_i, th_i, ix, iy, clamp_hem);
                let q10 = sample_border_texel(tex, tw_i, th_i, ix + 1, iy, clamp_hem);
                let q01 = sample_border_texel(tex, tw_i, th_i, ix, iy + 1, clamp_hem);
                let q11 = sample_border_texel(tex, tw_i, th_i, ix + 1, iy + 1, clamp_hem);
                if (q00[3] | q10[3] | q01[3] | q11[3]) == 0 {
                    continue;
                }
                (q00, q10, q01, q11)
            };

            let w00 = (256 - fx) * (256 - fy);
            let w10 = fx * (256 - fy);
            let w01 = (256 - fx) * fy;
            let w11 = fx * fy;
            let sa = (p00[3] as u32 * w00
                + p10[3] as u32 * w10
                + p01[3] as u32 * w01
                + p11[3] as u32 * w11
                + 32768)
                >> 16;
            if sa == 0 {
                continue;
            }
            let sr = (p00[0] as u32 * w00
                + p10[0] as u32 * w10
                + p01[0] as u32 * w01
                + p11[0] as u32 * w11
                + 32768)
                >> 16;
            let sg = (p00[1] as u32 * w00
                + p10[1] as u32 * w10
                + p01[1] as u32 * w01
                + p11[1] as u32 * w11
                + 32768)
                >> 16;
            let sb_c = (p00[2] as u32 * w00
                + p10[2] as u32 * w10
                + p01[2] as u32 * w01
                + p11[2] as u32 * w11
                + 32768)
                >> 16;
            let d = (row_dst + fx_scr as usize) * 3;
            if sa >= 255 {
                buf[d] = sr.min(255) as u8;
                buf[d + 1] = sg.min(255) as u8;
                buf[d + 2] = sb_c.min(255) as u8;
            } else {
                let inv = 255 - sa;
                buf[d] = (sr + (buf[d] as u32 * inv + 127) / 255).min(255) as u8;
                buf[d + 1] = (sg + (buf[d + 1] as u32 * inv + 127) / 255).min(255) as u8;
                buf[d + 2] = (sb_c + (buf[d + 2] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }
    }
}

// ---------------------------------------------------------------- animation

/// Stage mood fed into Rust ぬくみ's facial expression and announcer micro-acting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NukumiMood {
    #[default]
    Calm,
    /// Bright / excited announcement (`！`, greeting, お便り, completed piece).
    Smile,
    /// BEEP fuse tripped or scolding / fumble on stage: 八の字 troubled brow.
    Trouble,
    /// Technical metrics / tok/s / data readout: steady gaze, slightly furrowed focus brow.
    Focus,
    /// Quiet / late-night / sleepy line: relaxed half-lids and gentle sway.
    Sleepy,
}

/// Smoothed facial expression and gaze offsets in 420x570 sprite space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NukumiFace {
    /// Pupil/iris offset inside the sclera clip (px; negative x = towards the centre stage).
    pub gaze: [f32; 2],
    /// Warm announcer smile (0..1): raised mouth corners, crescent lower lids, soft cheek warmth.
    pub smile: f32,
    /// Troubled 八の字 brows and softened mouth corners (0..1, on BEEP / fumble).
    pub trouble: f32,
    /// Focused inner-brow furrow (0..1, on data / technical readout).
    pub focus: f32,
    /// Sentence-end catchlight twinkle phase (0..1, 0 = off).
    pub kira: f32,
    /// Evening eye make-up (0..1): deeper, darker lash line with a small outer-corner wing.
    pub liner: f32,
    /// Moist-eye catchlight (0..1): slightly fuller main catchlight and lower-iris reflection.
    pub wet: f32,
    /// Slow catchlight shimmer phase in radians (only visible while `wet > 0`; never flashes).
    pub shimmer: f32,
    /// One-sided knowing smile (0..1): her left corner (screen right) lifts, the other barely moves.
    pub smirk: f32,
    /// Lip gloss & evening rouge (0..1): deeper berry tint and a wet lower-lip highlight.
    pub gloss: f32,
    /// 見開き (0..1): upper lids lift off the iris, lower lids drop a hair (surprise / interest).
    pub wide: f32,
    /// 伏し目 (0..1): inner brow ends rise softly (sorrow / apology); lids & gaze are lowered in `step`.
    pub downcast: f32,
    /// 考える目 (0..1): her left brow (screen right) arches up, the other settles, lower lids lift.
    pub think: f32,
    /// 固視微動: tiny fixational saccade added on top of `gaze` (px, |v| ≲ 0.3) while she holds a look.
    pub micro: [f32; 2],
    /// 頬の持ち上がり (0..1): the true (Duchenne) smile — cheeks rise and round, lower lids push up
    /// into a soft 涙袋, mouth corners widen. A mouth-only smile leaves this at 0.
    pub cheek: f32,
    /// 眼輪筋の締まり (0..1): orbicularis pull during a blink — dips the brows and gently lifts the cheeks.
    pub blink_squeeze: f32,
    /// ベル現象 (px, ≤ 0): upward iris roll during a closed/long blink, gliding down as the lids reopen.
    pub bell_y: f32,
    /// 視線停止直後の着地揺れ (px): brief post-saccadic iris overshoot & damped settle.
    pub wobble: [f32; 2],
    /// まつげ毛束の揺れ (px): `[mid, outer]` two-band inertia flutter driven by blink velocity.
    pub lash_flutter: [f32; 2],
}

/// 目の演技: artistic eye-acting targets (0..1 each, held until changed). Deciding *when* is the
/// caller's job; `RustNukumi` only eases into and out of them so the eyes never snap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeActing {
    /// 見開き: surprise / interest. Fast to open (~80 ms), slow to relax.
    pub wide: f32,
    /// 伏し目: gaze and lids sink unhurriedly, inner brows rise (sorrow / apology).
    pub down: f32,
    /// 考える目: eyes drift up and aside, one brow arches (thinking / recalling).
    pub think: f32,
}

/// 表情の和音: one emotion played on the whole face at once — brows and eyes first, then the
/// mouth, then the cheeks, and the head last. Deciding *when* is the caller's job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chord {
    /// No chord: the face is left to mood, lip-sync and eye acting.
    #[default]
    None,
    /// 本物の笑顔: smile with the cheeks and eyes (涙袋), a little head tilt and a catchlight twinkle.
    Joy,
    /// 驚き: eyes wide, brows up, lips part while silent.
    Surprise,
    /// しんみり: eyes down, inner brows up, mouth corners soften down, the head bows slightly.
    Sorrow,
    /// 得意げ: one-sided smile, lids a touch lowered, brows lifted, chin tilted.
    Proud,
    /// 困り笑い: smile under 八の字 brows, the head tilted away.
    WrySmile,
    /// 考え中: eyes up and aside, mouth pulled to one side, head cocked.
    Pondering,
    /// 言いかけ: the lips part as if to speak and the brows lift a little (a line that never came).
    Unsaid,
    /// 飲み込む: lips press to one side, lids lower and the head dips once (a line kept inside).
    Swallow,
    /// 問う（Kokoro トウ）: 眉が上がり目が開き、首を少し傾げて相手に投げる。
    Ask,
    /// つなぐ（Kokoro ツナグ）: 眉を少し残して、まだ続くと顔で示す。
    Carry,
    /// 置く（Kokoro オク）: 小さくうなずき、まぶたが少し下りて言い切る。
    Settle,
}

/// 九官鳥の答え合わせを、Kokoro の MIND（TTS-LABO Genesis `concepts/akina/neon/mind.mjs`
/// `appraise`）と同じ式で読む: `expected = count / seen`、驚き（覚醒）= |的中 − expected|、
/// 感情価 = 的中なら +1、外れなら −1。顔と声が同じ出来事から同じ値を得るための入口。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appraisal {
    /// 予想が当たる見積もり（0..1）。
    pub expected: f32,
    /// 予想が当たったか。
    pub won: bool,
}

impl Appraisal {
    pub fn from_counts(count: u64, seen: u64, won: bool) -> Self {
        let expected = if seen == 0 { 0.0 } else { (count as f64 / seen as f64) as f32 };
        Self { expected: expected.clamp(0.0, 1.0), won }
    }

    pub fn arousal(self) -> f32 {
        (f32::from(u8::from(self.won)) - self.expected).abs()
    }

    pub fn valence(self) -> f32 {
        if self.won { 1.0 } else { -1.0 }
    }
}

/// 答え合わせのあと、声がどうなったか（呼び出し側が分かった時点で切り替える）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Voicing {
    /// まだ決まってへん（返事の番を待っている）。
    Pending,
    /// 声が出た（出ている）。口は口パクに任せる。
    Spoken,
    /// 声を出す機会を逃した。`at` はそれが確定した、公開判定からの秒。
    Skipped { at: f32 },
}

/// 答え合わせを受けた顔の和音（`t` は公開判定を受けてからの秒）。驚きが先に跳ねて引き、
/// 一拍おいて気持ち（感情価）が満ちる。自信満々で当たれば得意げ、自信なしで当たれば驚いて
/// から本物の笑顔、自信満々で外れれば驚いてからしんみり、自信なしで外れれば困り笑い。
///
/// 声を出さなかったときの演技: 返事を待つ間（`Pending`）は言おうとして口がわずかに開く。
/// 声が出れば（`Spoken`）そのまま口パクへ渡す。逃したと確定したら（`Skipped`）口を閉じて
/// 言葉を飲み込み（小さくうなずき、まぶたが下がる）、外に出せなかった気持ちは声にした時より
/// 長く顔に残る。言いかけを先に決め打ちせず、確定した出来事だけで切り替える。
pub fn reaction_chords(a: Appraisal, t: f32, voice: Voicing) -> [(Chord, f32); 5] {
    if t < 0.0 {
        return [(Chord::None, 0.0); 5];
    }
    let ar = a.arousal().clamp(0.0, 1.0);
    let jolt = ar * if t < 0.45 { 1.0 } else { (-(t - 0.45) / 0.5).exp() };
    let x = ((t - 0.15) / 0.4).clamp(0.0, 1.0);
    // Spoken feelings settle ~3.2 s after the verdict. An unsaid one stays 3.2 s past the moment
    // it was swallowed and fades more slowly.
    let (hold, tau) = match voice {
        Voicing::Skipped { at } => (at.max(0.0) + 3.2, 1.4),
        _ => (3.2, 0.8),
    };
    let after = if t < hold { 1.0 } else { (-(t - hold) / tau).exp() };
    let feel = x * x * (3.0 - 2.0 * x) * after;
    let (main, side) = if a.won {
        ((Chord::Joy, (0.4 + 0.6 * ar) * feel), (Chord::Proud, 0.9 * (1.0 - ar) * feel))
    } else {
        ((Chord::Sorrow, (0.25 + 0.75 * ar) * feel), (Chord::WrySmile, 0.9 * (1.0 - ar) * feel))
    };
    let ready = ((t - 0.4) / 0.25).clamp(0.0, 1.0); // drawing breath to answer
    let (unsaid, swallow) = match voice {
        Voicing::Pending => (0.8 * ready, 0.0),
        Voicing::Spoken => (0.0, 0.0),
        Voicing::Skipped { at } => {
            let since = t - at;
            let close = if since < 0.0 { 1.0 } else { (1.0 - since / 0.25).max(0.0) };
            let gulp = if (0.0..0.9).contains(&since) {
                (std::f32::consts::PI * since / 0.9).sin()
            } else {
                0.0
            };
            (0.8 * ready * close, gulp)
        }
    };
    [(Chord::Surprise, jolt), main, side, (Chord::Unsaid, unsaid), (Chord::Swallow, swallow)]
}

/// 台詞の節末の芝居一つ: 声の時間軸での節末（ms）と、そこで顔が取る和音（問う・つなぐ・置く）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineBeat {
    pub at_ms: u32,
    pub chord: Chord,
}

fn ends_any(s: &str, tails: &[&str]) -> bool {
    tails.iter().any(|t| s.ends_with(t))
}

/// 節末の読み分けを Kokoro（TTS-LABO Genesis `concepts/genesis/kokoro/yamato-akina.mjs`
/// `readContrast` / `resolveContrast`）と同じ規則で行う。`kana` はカタカナの句、`boundary` は
/// 句の後ろの区切り（文末は空）。許された語幹だけが動き、それ以外（すいか。やんか。できたか？）は
/// 見送り（`None`）。声側はアクセント句で読むが、顔は句読点で切った句の末尾で読む。
pub fn kokoro_beat(kana: &str, boundary: &str) -> Option<Chord> {
    const SETTLED: &[&str] = &["デキタ", "デキマシタ", "キマリマシタ", "カンセイデス", "カンセーデス"];
    const PROMPT: &[&str] = &[
        "ドウデス", "ドーデス", "ドウデシタ", "ドーデシタ", "ドウナル", "ドーナル", "イケル", "デキル",
        "デショウ", "デショー", "ドウナルンヤロ", "ドーナルンヤロ", "ドウナルンヤロウ", "ドーナルンヤロウ",
        "ドウナルンヤロー", "ドーナルンヤロー",
    ];
    const TOPIC: &[&str] = &["ナニガデキタラカンセイ", "ナニガデキタラカンセー", "ナンガデキタラカンセイ", "ナンガデキタラカンセー"];
    let object = kana.ends_with("カヲ") || kana.ends_with("カオ");
    let ka = object || kana.ends_with('カ');
    let cut = if object { "カヲ".len() } else if ka { "カ".len() } else { 0 };
    let stem = &kana[..kana.len() - cut];
    let b = boundary.trim();
    let terminal = b.is_empty() || b == "。" || b == ".";
    let allowed = if object {
        matches!(b, "、" | "," | "，") && (ends_any(stem, TOPIC) || ends_any(stem, &["ドウナル", "ドーナル"]))
    } else {
        terminal && (ends_any(stem, SETTLED) || (ka && ends_any(stem, PROMPT)))
    };
    match (allowed, ka, object) {
        (true, true, false) => Some(Chord::Ask),
        (true, true, true) => Some(Chord::Carry),
        (true, false, false) => Some(Chord::Settle),
        _ => None,
    }
}

/// 読み上げる仮名（句読点つき）から、節末の芝居とその時刻を決める。時刻はその句の最後の
/// 口の形が閉じるところ（次の句の最初のモーラより前）。句のモーラ数は字幕の割り付けと同じ数え方。
pub fn plan_line_beats(spoken_kana: &str, mora_starts_ms: &[u32], mouth: &[MouthSpan], total_ms: u32) -> Vec<LineBeat> {
    let is_break = |c: char| matches!(c, '、' | '。' | '！' | '？' | '!' | '?' | '\n' | ',' | '，' | '.');
    let end_at = |cum: usize| -> u32 {
        let next = mora_starts_ms.get(cum).copied();
        mouth
            .iter()
            .filter(|s| s.shape != "-" && next.is_none_or(|n| s.start_ms < n))
            .map(|s| s.end_ms)
            .max()
            .or(next)
            .unwrap_or(total_ms)
            .min(total_ms.max(1))
    };
    let mut out = Vec::new();
    let (mut cum, mut clause) = (0usize, String::new());
    let mut chars = spoken_kana.chars().peekable();
    while let Some(c) = chars.next() {
        let last = chars.peek().is_none();
        if !is_break(c) {
            clause.push(c);
            if !last {
                continue;
            }
        }
        let boundary = if is_break(c) { c.to_string() } else { String::new() };
        let kana: String = clause
            .chars()
            .map(|h| if ('ぁ'..='ゖ').contains(&h) { char::from_u32(h as u32 + 0x60).unwrap_or(h) } else { h })
            .filter(|k| ('ァ'..='ヶ').contains(k) || *k == 'ー')
            .collect();
        if !kana.is_empty() {
            cum += crate::kuda::parse_moras(&clause).iter().filter(|m| m.as_str() != "、").count();
            if let Some(chord) = kokoro_beat(&kana, &boundary) {
                out.push(LineBeat { at_ms: end_at(cum), chord });
            }
        }
        clause.clear();
    }
    out
}

/// 今の節末の芝居（`t_ms` は台詞の時間軸）。節末の少し前から顔が向かい、言い終えて半拍保ち、ほどける。
pub fn beat_chord(beats: &[LineBeat], t_ms: u32) -> (Chord, f32) {
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let mut best = (Chord::None, 0.0f32);
    for b in beats {
        let d = (t_ms as f32 - b.at_ms as f32) / 1000.0;
        let s = if d < -0.22 {
            0.0
        } else if d < 0.0 {
            smooth((d + 0.22) / 0.22)
        } else if d < 0.45 {
            1.0
        } else {
            1.0 - smooth((d - 0.45) / 0.35)
        };
        if s > best.1 {
            best = (b.chord, s);
        }
    }
    best
}

/// 台詞の気分が顔に乗せる和音。明るい台詞は頬と目まで笑い、困った台詞は困り笑い、
/// データ読みは少し考える目。落ち着いた台詞と眠い台詞は気分の表情に任せる。
pub fn mood_chord(mood: NukumiMood) -> (Chord, f32) {
    match mood {
        NukumiMood::Smile => (Chord::Joy, 0.45),
        NukumiMood::Trouble => (Chord::WrySmile, 0.4),
        NukumiMood::Focus => (Chord::Pondering, 0.2),
        NukumiMood::Calm | NukumiMood::Sleepy => (Chord::None, 0.0),
    }
}

/// Per-part targets of a chord (all 0..1 except `tilt` in radians and `nod` in px).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ChordMix {
    wide: f32,
    down: f32,
    think: f32,
    brow: f32,
    lid: f32,
    smile: f32,
    cheek: f32,
    trouble: f32,
    smirk: f32,
    gape: f32,
    tilt: f32,
    nod: f32,
}

impl Chord {
    fn mix(self) -> ChordMix {
        let z = ChordMix::default();
        match self {
            Chord::None => z,
            Chord::Joy => ChordMix { smile: 0.9, cheek: 0.9, brow: 0.25, tilt: 0.010, ..z },
            Chord::Surprise => ChordMix { wide: 1.0, brow: 1.0, gape: 1.0, ..z },
            Chord::Sorrow => ChordMix { down: 1.0, trouble: 0.5, nod: 1.6, tilt: -0.008, ..z },
            Chord::Proud => ChordMix { smirk: 0.9, lid: 0.22, brow: 0.35, cheek: 0.35, tilt: 0.016, ..z },
            Chord::WrySmile => ChordMix { smile: 0.5, trouble: 0.65, cheek: 0.3, tilt: -0.014, ..z },
            Chord::Pondering => ChordMix { think: 1.0, smirk: 0.25, tilt: 0.020, ..z },
            Chord::Unsaid => ChordMix { gape: 0.6, brow: 0.15, wide: 0.1, ..z },
            Chord::Swallow => ChordMix { smirk: 0.35, lid: 0.18, nod: 1.4, ..z },
            Chord::Ask => ChordMix { brow: 0.7, wide: 0.3, tilt: 0.022, ..z },
            Chord::Carry => ChordMix { brow: 0.3, wide: 0.12, tilt: 0.008, ..z },
            Chord::Settle => ChordMix { nod: 1.5, lid: 0.16, smile: 0.12, ..z },
        }
    }
}

impl ChordMix {
    fn plus(self, o: Self) -> Self {
        Self {
            wide: self.wide + o.wide,
            down: self.down + o.down,
            think: self.think + o.think,
            brow: self.brow + o.brow,
            lid: self.lid + o.lid,
            smile: self.smile + o.smile,
            cheek: self.cheek + o.cheek,
            trouble: self.trouble + o.trouble,
            smirk: self.smirk + o.smirk,
            gape: self.gape + o.gape,
            tilt: self.tilt + o.tilt,
            nod: self.nod + o.nod,
        }
    }

    /// Keeps a blend of chords inside one chord's range so a mixed feeling never overdrives a part.
    fn limited(self) -> Self {
        let u = |v: f32| v.clamp(0.0, 1.0);
        Self {
            wide: u(self.wide),
            down: u(self.down),
            think: u(self.think),
            brow: u(self.brow),
            lid: self.lid.clamp(0.0, 0.3),
            smile: u(self.smile),
            cheek: u(self.cheek),
            trouble: u(self.trouble),
            smirk: u(self.smirk),
            gape: u(self.gape),
            tilt: self.tilt.clamp(-0.02, 0.024),
            nod: self.nod.clamp(0.0, 1.6),
        }
    }
    fn scaled(self, s: f32) -> Self {
        Self {
            wide: self.wide * s,
            down: self.down * s,
            think: self.think * s,
            brow: self.brow * s,
            lid: self.lid * s,
            smile: self.smile * s,
            cheek: self.cheek * s,
            trouble: self.trouble * s,
            smirk: self.smirk * s,
            gape: self.gape * s,
            tilt: self.tilt * s,
            nod: self.nod * s,
        }
    }

    /// Eases every part toward `to` with its own timing: brows and eyes lead, the mouth follows,
    /// the cheeks rise after the mouth, and the head answers last.
    fn ease_toward(&mut self, to: &ChordMix) {
        let e = |cur: &mut f32, to: f32, rise: f32, fall: f32| {
            let tau = if to.abs() > cur.abs() { rise } else { fall };
            *cur += (to - *cur) * (1.0 - (-DT / tau).exp());
        };
        e(&mut self.wide, to.wide, 0.07, 0.30);
        e(&mut self.brow, to.brow, 0.08, 0.30);
        e(&mut self.down, to.down, 0.40, 0.30);
        e(&mut self.think, to.think, 0.25, 0.40);
        e(&mut self.lid, to.lid, 0.20, 0.30);
        e(&mut self.gape, to.gape, 0.10, 0.25);
        e(&mut self.smile, to.smile, 0.16, 0.35);
        e(&mut self.trouble, to.trouble, 0.16, 0.35);
        e(&mut self.smirk, to.smirk, 0.18, 0.35);
        e(&mut self.cheek, to.cheek, 0.28, 0.45);
        e(&mut self.tilt, to.tilt, 0.45, 0.55);
        e(&mut self.nod, to.nod, 0.45, 0.55);
    }
}

impl NukumiFace {
    fn is_neutral(&self) -> bool {
        self.gaze[0].abs() < 0.02
            && self.gaze[1].abs() < 0.02
            && self.smile < 0.01
            && self.trouble < 0.01
            && self.focus < 0.01
            && self.liner < 0.01
            && self.wet < 0.01
            && self.smirk < 0.01
            && self.gloss < 0.01
            && self.wide < 0.01
            && self.downcast < 0.01
            && self.think < 0.01
            && self.micro[0].abs() < 0.02
            && self.micro[1].abs() < 0.02
            && self.cheek < 0.01
            && self.blink_squeeze < 0.01
            && self.bell_y.abs() < 0.01
            && self.wobble[0].abs() < 0.01
            && self.wobble[1].abs() < 0.01
            && self.lash_flutter[0].abs() < 0.01
            && self.lash_flutter[1].abs() < 0.01
            && !(0.001..0.999).contains(&self.kira)
    }
}


/// Lash line: dark opaque solid in the lid group (not a brow). Works across all baked looks.
fn is_lash_paint(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => c[3] >= 0.9 && (0.30 * c[0] + 0.59 * c[1] + 0.11 * c[2]) < 135.0,
        _ => false,
    }
}

/// Darkens the lash colour towards a deep plum-brown by `liner`.
fn deepen_lash(paint: &Paint, liner: f32) -> Paint {
    match paint {
        Paint::Solid(c) => {
            let k = 0.72 * liner.clamp(0.0, 1.0);
            let to = [46.0, 26.0, 28.0];
            Paint::Solid([
                c[0] + (to[0] - c[0]) * k,
                c[1] + (to[1] - c[1]) * k,
                c[2] + (to[2] - c[2]) * k,
                c[3],
            ])
        }
        p => p.clone(),
    }
}

/// Thin, tapered outer-corner wing (cat-eye flick) grown from a lash polygon.
/// `outer_sway` (px) bends the flick tip with the outer lash spring on blinks.
fn lash_wing(poly: &[[f32; 2]], liner: f32, outer_sway: f32) -> Option<Vec<[f32; 2]>> {
    if poly.len() < 3 || liner <= 0.01 {
        return None;
    }
    let cx = poly.iter().map(|v| v[0]).sum::<f32>() / poly.len() as f32;
    let left = cx < 210.0;
    let out = if left { -1.0 } else { 1.0 };
    // Outer corner = extreme vertex towards the temple.
    let corner = *poly
        .iter()
        .max_by(|a, b| (a[0] * out).total_cmp(&(b[0] * out)))?;
    // Upper lash edge a few px inwards from the corner.
    let upper = poly
        .iter()
        .filter(|v| {
            let d = (corner[0] - v[0]) * out;
            (3.5..9.0).contains(&d)
        })
        .min_by(|a, b| a[1].total_cmp(&b[1]))
        .copied()
        .unwrap_or([corner[0] - out * 6.0, corner[1] - 1.6]);
    let l = liner.clamp(0.0, 1.0);
    let tip = [
        corner[0] + out * (5.2 * l - 0.3 * outer_sway.abs()),
        corner[1] - 3.0 * l + 1.55 * outer_sway,
    ];
    let low = [corner[0] - out * 0.6, corner[1] + 0.1];
    // Pull the upper root down towards the corner so the flick tapers instead of a wedge.
    let upper = [
        upper[0] + (corner[0] - upper[0]) * 0.25,
        upper[1] + (corner[1] - upper[1]) * 0.35,
    ];
    Some(vec![upper, tip, low])
}

/// Delicate upper-outer lash tufts grown from a lash polygon; each clump bends with its own
/// stiffness/lag (`flutter = [mid, outer]`) so individual lash clusters sway unevenly on blinks.
fn lash_clumps(poly: &[[f32; 2]], liner: f32, flutter: [f32; 2]) -> Vec<Vec<[f32; 2]>> {
    if poly.len() < 3 || liner <= 0.01 {
        return Vec::new();
    }
    let cx = poly.iter().map(|v| v[0]).sum::<f32>() / poly.len() as f32;
    let out = if cx < 210.0 { -1.0 } else { 1.0 };
    let Some(&corner) = poly.iter().max_by(|a, b| (a[0] * out).total_cmp(&(b[0] * out))) else {
        return Vec::new();
    };
    let l = liner.clamp(0.0, 1.0);
    let mut tufts = Vec::with_capacity(2);
    // Two slender clumps: mid-outer (driven faster by flutter[0]) and outer (lags & swings deeper by flutter[1]).
    for &(d_lo, d_hi, len_out, len_up, sway) in &[
        (11.0f32, 18.0f32, 2.1f32, 2.5f32, 0.90 * flutter[0]),
        (4.5f32, 10.5f32, 3.2f32, 2.6f32, 1.35 * flutter[1]),
    ] {
        let Some(&anchor) = poly
            .iter()
            .filter(|v| {
                let d = (corner[0] - v[0]) * out;
                (d_lo..=d_hi).contains(&d) && v[1] >= 166.0
            })
            .min_by(|a, b| a[1].total_cmp(&b[1]))
        else {
            continue;
        };
        let b0 = [anchor[0] - out * 1.1, anchor[1] + 0.4];
        let b1 = [anchor[0] + out * 1.1, anchor[1] + 0.5];
        let tip = [
            anchor[0] + out * (len_out * l - 0.2 * sway.abs()),
            anchor[1] - len_up * l + sway,
        ];
        tufts.push(vec![b0, tip, b1]);
    }
    tufts
}

/// Subpixel upper-body & head pose in 420x570 sprite space (waist-anchored sway, neck tilt, breath, nod).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NukumiPose {
    /// Upper-body lean angle around waist `(210, 566)` in radians (positive = leans right).
    pub body_lean: f32,
    /// Additional head tilt around neck `(210, 332)` in radians (positive = tilts right).
    pub head_tilt: f32,
    /// Upward chest/shoulder/head lift from breathing in sprite pixels (waist hem stays planted).
    pub breath_lift: f32,
    /// Downward neck-pivoted head nod in sprite pixels (phrase rhythm + polite end-of-line nod).
    pub head_nod: f32,
    /// Subpixel screen-space offset `(dx, dy)` (e.g. fractional popup slide-in/out).
    pub sub_x: f32,
    pub sub_y: f32,
    /// Downward chin/jaw drop coupled to vowel opening in sprite pixels (EMA order: a > e > o > i > u).
    pub jaw_drop: f32,
}

/// What the stage knows about ぬくみ's voice and mood this frame.
#[derive(Clone, Copy, Default)]
pub struct LipInput<'a> {
    pub speaking: bool,
    /// Volume opening 0..1 from the audio chunk (the old square mouth's input).
    pub level: f32,
    /// Mora timeline of the line being spoken, and the time into it (ms).
    pub spans: &'a [MouthSpan],
    pub t_ms: Option<u32>,
    /// Expression cue from the stage (`AirState` + `ActingMood`).
    pub mood: NukumiMood,
}

/// Per-stage animation state for the Rust ぬくみ.
pub struct RustNukumi {
    assets: Arc<Assets>,
    outfit: Option<OutfitCursor>,
    calendar_look: Option<nukumi_outfit::Look>,
    label_off: bool,
    mouth_w: [f32; MOUTH_KEYS.len()],
    open: f32,
    jaw_cur: f32,
    level: f32,
    avg_level: f32,
    brow: f32,
    blink_t: f32,
    next_blink: f32,
    blink2_t: f32,
    nod_t: f32,
    kira_t: f32,
    after_smile: f32,
    lid_bias: f32,
    gaze_to: [f32; 2],
    gaze_hold_until: f32,
    was_speaking: bool,
    pause_seen_ms: Option<u32>,
    last_mora_start: Option<u32>,
    sway_pos: f32,
    sway_vel: f32,
    sway_to: f32,
    next_sway_t: f32,
    body_lean_lag: f32,
    head_tilt_cur: f32,
    spk_weight: f32,
    breath_phase: f32,
    breath_depth: f32,
    inhale: f32,
    talk_nod: f32,
    talk_nod_cur: f32,
    last_t: f32,
    /// 流し目 (sultry side glance) window end, and the weight easing in/out of it.
    nagashime_until: f32,
    sultry: f32,
    /// 待つ顔 weight (0..1): composed listening face between lines.
    wait: f32,
    /// 見つめ返し: steady camera hold after a side glance or at the start of a line.
    look_back_until: f32,
    /// Slow, deliberate blink (0.40 s) progress and its scheduled start.
    slow_blink_t: f32,
    slow_blink_at: f32,
    /// Head follows the eyes late (eyes lead, the neck answers ~0.5 s after).
    gaze_tilt_lag: f32,
    /// Rare slow light sweep over the hair: progress (-1 = idle), next start, and this frame's (amp, pos).
    sheen_t: f32,
    next_sheen_t: f32,
    sheen: (f32, f32),
    /// Post-line smirk hold (s) and 余韻 slow mouth close window (s).
    smirk_hold: f32,
    linger: f32,
    /// ④ 間: slow, deep head poses (target, next change) and the parting glance on exit.
    pose_tilt_to: f32,
    next_pose_t: f32,
    pose_tilt: f32,
    leaving: bool,
    was_leaving: bool,
    parting: f32,
    /// 目の演技: caller targets, eased weights (wide, down, think) and the one-shot brow flash clock.
    eye_to: EyeActing,
    eye_cur: EyeActing,
    /// 表情の和音: the chord as set, its per-part targets, and the staggered eased weights.
    chord: Chord,
    chord_to: ChordMix,
    chord_cur: ChordMix,
    joy_to: f32,
    flash_t: f32,
    flash_amp: f32,
    /// R2 生っぽさ: the head's late answer to vertical gaze, and the next fixational micro-saccade.
    gaze_nod_lag: f32,
    next_micro: f32,
    /// R3 まばたきと話: last blink start (s) and a blink booked into the current speech pause.
    last_blink_t: f32,
    pause_blink_at: f32,
    /// まばたき・視線の生理連動: Bell's phenomenon (closed dwell + upward iris roll), post-saccadic
    /// landing wobble spring, and two-band (mid / outer) eyelash flutter springs.
    closed_dur: f32,
    bell_lift: f32,
    saccade_peak: [f32; 2],
    wobble: [f32; 2],
    wobble_v: [f32; 2],
    prev_act_blink: f32,
    lash_mid: f32,
    lash_mid_v: f32,
    lash_out: f32,
    lash_out_v: f32,
    /// 後れ毛: one loose strand over her right cheek (screen left). Lifecycle state, progress of
    /// the current fall/tuck, the time the next change may start, how far it hangs (0 = tucked),
    /// its spring swing (px at the tip) and the head toss that puts it back.
    strand_state: StrandState,
    strand_p: f32,
    strand_next: f32,
    strand_loose: f32,
    strand_swing: f32,
    strand_swing_v: f32,
    strand_drive_prev: f32,
    toss_tilt: f32,
    face: NukumiFace,
    pose: NukumiPose,
    rng: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StrandState {
    Loose,
    Tucking,
    Tucked,
    Falling,
}

/// Seconds for the head toss that tucks the strand back, and for it to slip loose again.
const STRAND_TUCK_SECS: f32 = 1.25;
const STRAND_FALL_SECS: f32 = 0.95;

const DT: f32 = 1.0 / 30.0;
const SHEEN_SECS: f32 = 2.6;
/// Strength of the warm light pool behind her (screen blend, 0..1 at the centre).
const BACK_GLOW: f32 = 0.24;
const LIP_AHEAD_MS: u32 = 45;

/// 話す口: the widest her lips part while talking against the composed Canvas vowel keys.
pub const TALK_OPEN_MAX: f32 = 0.92;
/// 待つ顔: resting lid drop and faint closed smile while she waits between lines.
pub const WAIT_LID: f32 = 0.14;
pub const WAIT_SMILE: f32 = 0.22;
/// Least opening on a voiced mora, so lip-sync still reads at MC scale without flattening lips.
const TALK_OPEN_MIN: f32 = 0.48;

/// Maps a raw opening `x` in 0..1 (loudness × mora depth) into her composed talking range.
fn talk_open(x: f32) -> f32 {
    TALK_OPEN_MIN + (TALK_OPEN_MAX - TALK_OPEN_MIN) * x.clamp(0.0, 1.0)
}

fn key_index(k: &str) -> usize {
    MOUTH_KEYS.iter().position(|m| *m == k).unwrap_or(0)
}

/// Chin drop (sprite px at full opening) per mouth key, following Japanese EMA jaw measurements
/// (Kawahara, Erickson & Suemitsu 2017: a > e > o > i > u).
fn key_jaw(k: &str) -> f32 {
    match k {
        "a" => 3.0,
        "e" => 2.4,
        "o" => 2.1,
        "i" => 1.2,
        "u" => 0.9,
        "t" | "r" => 1.0,
        "f" | "s" | "sh" | "w" => 0.6,
        _ => 0.0,
    }
}

/// Linearly mixes plain vs raised-brow eye shapes (`0..1`) without snapping at `0.5`.
fn mix_brow(plain: &Shape, raised: Option<&Shape>, brow: f32) -> Shape {
    let b = brow.clamp(0.0, 1.0);
    if b <= 0.005 {
        return plain.clone();
    }
    if let Some(up) = raised {
        if b >= 0.995 {
            return up.clone();
        }
        if compatible(plain, up) {
            return lerp_shape(plain, up, b);
        }
    }
    plain.clone()
}

fn shift_paint(paint: &Paint, dx: f32, dy: f32) -> Paint {
    match paint {
        Paint::Solid(c) => Paint::Solid(*c),
        Paint::Linear(g, s) => Paint::Linear([g[0] + dx, g[1] + dy, g[2] + dx, g[3] + dy], s.clone()),
        Paint::Radial(g, s) => Paint::Radial(
            [g[0] + dx, g[1] + dy, g[2], g[3] + dx, g[4] + dy, g[5]],
            s.clone(),
        ),
    }
}

fn poly_max_y(polys: &[Vec<[f32; 2]>]) -> f32 {
    polys
        .iter()
        .flat_map(|p| p.iter().map(|v| v[1]))
        .fold(f32::MIN, f32::max)
}

/// Upper-lid lift for 見開き at sprite `x` (px): most at the eye centre, none at the corners.
fn wide_lift(x: f32, wide: f32) -> f32 {
    if wide <= 0.0 {
        return 0.0;
    }
    let ex = if x < 210.0 { 170.0 } else { 250.0 };
    2.3 * wide * (1.0 - ((x - ex) / 23.0).powi(2)).max(0.0)
}

/// Reshapes the sclera almond: `lower` lifts the lower lid (smile crescent / thinking squint,
/// negative drops it), `wide` raises the upper edge for 見開き. Corners stay put.
fn reshape_sclera(polys: &[Vec<[f32; 2]>], lower: f32, wide: f32) -> Vec<Vec<[f32; 2]>> {
    if lower.abs() <= 0.01 && wide <= 0.01 {
        return polys.to_vec();
    }
    polys
        .iter()
        .map(|p| {
            p.iter()
                .map(|&[x, y]| {
                    let ex = if x < 210.0 { 170.0 } else { 250.0 };
                    if y > 181.8 {
                        let arch = (1.0 - ((x - ex) / 21.0).powi(2)).max(0.0);
                        [x, y - 3.1 * lower * arch]
                    } else if y < 181.0 && wide > 0.01 {
                        let near_top = ((181.0 - y) / 9.4).clamp(0.0, 1.0);
                        [x, y - wide_lift(x, wide) * near_top]
                    } else {
                        [x, y]
                    }
                })
                .collect()
        })
        .collect()
}

/// Stateless 0..1 hash (murmur3 finaliser). R2/R3 draw from this instead of `RustNukumi::rand`
/// so the existing glance / smile / strand sequence stays exactly as before.
fn hash01(mut h: u32) -> f32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Applies gaze `(gx, gy)`, brow expressions (`trouble` 八の字 / `focus` furrow / `smile` arch),
/// smiling lower-lid crescent, and optional catchlight `kira` star to an eye key shape.
fn deform_eyes(shape: &Shape, face: &NukumiFace, is_closed: bool) -> Shape {
    if face.is_neutral() {
        return shape.clone();
    }
    let (gx, gy) = if is_closed {
        (0.0, 0.0)
    } else {
        (
            (face.gaze[0] + face.micro[0] + face.wobble[0]).clamp(-3.6, 3.6),
            (face.gaze[1] + face.micro[1] + face.wobble[1] + face.bell_y).clamp(-2.2, 2.4),
        )
    };
    let mut saves: Vec<usize> = Vec::new();
    let mut clip_depth = 0usize;
    let mut ops = Vec::with_capacity(shape.ops.len() + 1);
    // Lower-lid lift (smile crescent + cheek push + thinking squint − 見開き drop) and 見開き upper-lid raise.
    let cheek = face.cheek.clamp(0.0, 1.0);
    let lower = face.smile + 0.5 * cheek + 0.45 * face.think - 0.3 * face.wide;
    let wide = if is_closed { 0.0 } else { face.wide.clamp(0.0, 1.0) };

    for op in &shape.ops {
        match op {
            Op::Save => {
                saves.push(clip_depth);
                ops.push(Op::Save);
            }
            Op::Restore => {
                clip_depth = saves.pop().unwrap_or(0);
                ops.push(Op::Restore);
            }
            Op::Clip { evenodd, polys } => {
                let next_polys = if !is_closed && clip_depth == 0 {
                    reshape_sclera(polys, lower, wide)
                } else {
                    polys.clone()
                };
                clip_depth += 1;
                ops.push(Op::Clip {
                    evenodd: *evenodd,
                    polys: next_polys,
                });
            }
            Op::Fill {
                evenodd,
                paint,
                polys,
            } => {
                let save_depth = saves.len();
                let max_y = poly_max_y(polys);
                if max_y < 162.5 {
                    // Left / right eyebrow (`y` in ~136..156).
                    let next_polys = polys
                        .iter()
                        .map(|p| {
                            p.iter()
                                .map(|&[x, y]| {
                                    let t_out = (((x - 210.0).abs() - 20.8) / 41.6).clamp(0.0, 1.0);
                                    let t_in = 1.0 - t_out;
                                    let t_mid = 4.0 * t_in * t_out;
                                    let inward = if x < 210.0 { 1.0 } else { -1.0 };
                                    // 考える目: her left brow (screen right) arches; the other settles inward.
                                    let (think_dx, think_dy) = if x >= 210.0 {
                                        (0.0, -3.0 * face.think * (0.55 + 0.45 * t_mid))
                                    } else {
                                        (0.6 * face.think * t_in, 0.9 * face.think * t_in)
                                    };
                                    let dx = inward
                                        * ((1.5 * face.trouble + 1.6 * face.focus + 0.9 * face.downcast) * t_in
                                            + think_dx);
                                    let dy = face.trouble * (-4.2 * t_in - 0.6 * t_mid + 4.8 * t_out)
                                        + face.focus * (3.6 * t_in + 0.7 * t_mid - 1.5 * t_out)
                                        + face.smile * (-1.4 * t_mid - 0.3 * t_in + 1.1 * t_out)
                                        // 伏し目: inner ends rise softly (sorrow), outer ends relax.
                                        + face.downcast * (-4.2 * t_in - 0.3 * t_mid + 2.6 * t_out)
                                        // 眼輪筋: closing the eye pulls the brow softly down (deeper on a slow blink).
                                        + 2.4 * face.blink_squeeze.clamp(0.0, 1.0) * (0.45 + 0.55 * t_mid)
                                        + think_dy;
                                    [x + dx, y + dy]
                                })
                                .collect()
                        })
                        .collect();
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: paint.clone(),
                        polys: next_polys,
                    });
                } else if !is_closed && clip_depth == 0 && save_depth == 1 {
                    // Sclera almond fill (before clip).
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: paint.clone(),
                        polys: reshape_sclera(polys, lower, wide),
                    });
                } else if !is_closed && clip_depth == 1 && save_depth == 1 {
                    // Iris, rim, pupil, lower crescent, catchlights, sparkle (excludes save_depth==2 lid shadow).
                    let (mut dx, mut dy) = (gx, gy);
                    let mut paint = paint.clone();
                    let mut grow = 1.0f32;
                    if face.wet > 0.01 {
                        if let Paint::Solid(c) = paint.clone() {
                            let w = face.wet.clamp(0.0, 1.0);
                            let ph = face.shimmer;
                            if c[0] >= 250.0 && c[1] >= 250.0 && c[2] >= 250.0 && c[3] < 0.95 {
                                // Catchlight: tiny liquid drift + gentle breathing of its strength.
                                dx += 0.32 * w * ph.sin();
                                dy += 0.22 * w * (1.7 * ph + 1.0).sin();
                                let a = c[3] * (1.0 + 0.10 * w + 0.08 * w * (0.6 * ph).sin());
                                paint = Paint::Solid([c[0], c[1], c[2], a.min(0.95)]);
                                if c[3] > 0.6 {
                                    grow = 1.0 + 0.16 * w;
                                }
                            } else if c[0] >= 250.0 && c[3] < 0.2 {
                                // Lower-iris reflection: a moist sheen pooled at the bottom of the iris.
                                let a = c[3] + 0.16 * w * (0.85 + 0.15 * (0.45 * ph + 2.0).sin());
                                paint = Paint::Solid([c[0], c[1], c[2], a]);
                            }
                        }
                    }
                    let next_polys = polys
                        .iter()
                        .map(|p| {
                            if grow > 1.0 {
                                let n = p.len().max(1) as f32;
                                let (mx, my) = p
                                    .iter()
                                    .fold((0.0, 0.0), |(sx, sy), v| (sx + v[0] / n, sy + v[1] / n));
                                p.iter()
                                    .map(|&[x, y]| {
                                        [mx + (x - mx) * grow + dx, my + (y - my) * grow + dy]
                                    })
                                    .collect()
                            } else {
                                p.iter().map(|&[x, y]| [x + dx, y + dy]).collect()
                            }
                        })
                        .collect();
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: shift_paint(&paint, dx, dy),
                        polys: next_polys,
                    });
                } else if !is_closed && clip_depth == 1 && save_depth == 2 && wide > 0.01 {
                    // Upper-lid shadow on the eyeball rides up with the 見開き lid.
                    let next_polys = polys
                        .iter()
                        .map(|p| p.iter().map(|&[x, y]| [x, y - wide_lift(x, wide)]).collect())
                        .collect();
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: shift_paint(paint, 0.0, -1.6 * wide),
                        polys: next_polys,
                    });
                } else if !is_closed && clip_depth == 2 {
                    // Vintage overlay glint pass (`showa2` / `sepia` / `tv`).
                    let next_polys = if *evenodd {
                        polys
                            .iter()
                            .enumerate()
                            .map(|(idx, p)| {
                                if idx == 0 {
                                    p.clone()
                                } else {
                                    p.iter().map(|&[x, y]| [x + gx, y + gy]).collect()
                                }
                            })
                            .collect()
                    } else {
                        polys
                            .iter()
                            .map(|p| p.iter().map(|&[x, y]| [x + gx, y + gy]).collect())
                            .collect()
                    };
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: shift_paint(paint, gx, gy),
                        polys: next_polys,
                    });
                } else if clip_depth == 0
                    && save_depth == 0
                    && (face.smile > 0.01
                        || face.trouble > 0.01
                        || face.liner > 0.01
                        || wide > 0.01
                        || cheek > 0.01
                        || face.lash_flutter[0].abs() > 0.01
                        || face.lash_flutter[1].abs() > 0.01)
                {
                    let is_lash = is_lash_paint(paint);
                    // Upper-lid skin mask and lash line: keep mask ceiling (y < 166) anchored.
                    let next_polys: Vec<Vec<[f32; 2]>> = polys
                        .iter()
                        .map(|p| {
                            p.iter()
                                .map(|&[x, y]| {
                                    if y < 166.0 {
                                        [x, y]
                                    } else {
                                        let t_out =
                                            (((x - 210.0).abs() - 18.4) / 43.2).clamp(0.0, 1.0);
                                        let lash_dy = if is_lash {
                                            let [f0, f1] = face.lash_flutter;
                                            let mid_w = 4.0 * t_out * (1.0 - t_out);
                                            let out_w = t_out * t_out;
                                            let clump = 1.0
                                                + 0.28 * (t_out * 3.0 * std::f32::consts::PI).sin();
                                            (0.22 * (1.0 - t_out) * f0
                                                + 0.78 * mid_w * f0
                                                + 1.15 * out_w * f1)
                                                * clump
                                        } else {
                                            0.0
                                        };
                                        let dy = face.smile * (0.45 + 1.55 * t_out * t_out)
                                            + 0.6 * cheek * t_out * t_out
                                            + face.trouble * (2.0 * t_out - 0.5 * (1.0 - t_out))
                                            - wide_lift(x, wide)
                                            + lash_dy;
                                        [x, y + dy]
                                    }
                                })
                                .collect()
                        })
                        .collect();
                    if face.liner > 0.01 && is_lash {
                        // Evening liner: deeper lash colour, heavier lower edge, outer wing + per-clump tufts.
                        let lash = deepen_lash(paint, face.liner);
                        let drop = 0.8 * face.liner.clamp(0.0, 1.0);
                        let heavy: Vec<Vec<[f32; 2]>> = next_polys
                            .iter()
                            .map(|p| p.iter().map(|&[x, y]| [x, y + drop]).collect())
                            .collect();
                        ops.push(Op::Fill {
                            evenodd: *evenodd,
                            paint: lash.clone(),
                            polys: heavy,
                        });
                        let mut wings: Vec<Vec<[f32; 2]>> = next_polys
                            .iter()
                            .filter_map(|p| lash_wing(p, face.liner, face.lash_flutter[1]))
                            .collect();
                        if !is_closed {
                            for p in &next_polys {
                                wings.extend(lash_clumps(p, face.liner, face.lash_flutter));
                            }
                        }
                        ops.push(Op::Fill {
                            evenodd: *evenodd,
                            paint: lash.clone(),
                            polys: next_polys,
                        });
                        if !wings.is_empty() {
                            ops.push(Op::Fill {
                                evenodd: false,
                                paint: lash,
                                polys: wings,
                            });
                        }
                        continue;
                    }
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: paint.clone(),
                        polys: next_polys,
                    });
                } else {
                    ops.push(op.clone());
                }
            }
        }
    }

    if !is_closed && (0.001..0.999).contains(&face.kira) {
        let p = (std::f32::consts::PI * face.kira).sin();
        let r_out = 5.4 * p;
        let r_in = 1.1 * p;
        let rot = 0.25 + 0.5 * face.kira;
        let (cx, cy) = (253.6 + gx, 178.0 + gy);
        let star: Vec<[f32; 2]> = (0..8)
            .map(|i| {
                let r = if i % 2 == 0 { r_out } else { r_in };
                let a = rot + i as f32 * std::f32::consts::FRAC_PI_4;
                [cx + a.cos() * r, cy + a.sin() * r]
            })
            .collect();
        ops.push(Op::Fill {
            evenodd: false,
            paint: Paint::Solid([255.0, 253.0, 244.0, 0.82 * p]),
            polys: vec![star],
        });
    }

    // 涙袋: with a true smile the cheek pushes a soft roll up under each eye — a pale highlight
    // band riding just under the lifted lower lid, with a faint shadow crease beneath it.
    if cheek > 0.02 {
        for ex in [170.0f32, 250.0] {
            let n = 11;
            let xs: Vec<f32> = (0..n).map(|i| ex - 16.0 + 32.0 * i as f32 / (n - 1) as f32).collect();
            let top = |x: f32| {
                let arch21 = (1.0 - ((x - ex) / 21.0).powi(2)).max(0.0);
                190.2 - 3.1 * lower * arch21 + 0.9
            };
            let thick = |x: f32| (1.0 - ((x - ex) / 16.0).powi(2)).max(0.0);
            let band = |off0: f32, off1: f32| -> Vec<[f32; 2]> {
                let mut p: Vec<[f32; 2]> = xs.iter().map(|&x| [x, top(x) + off0 * thick(x)]).collect();
                p.extend(xs.iter().rev().map(|&x| [x, top(x) + off1 * thick(x)]));
                p
            };
            ops.push(Op::Fill {
                evenodd: false,
                paint: Paint::Solid([255.0, 238.0, 230.0, 0.30 * cheek]),
                polys: vec![band(0.0, 2.4)],
            });
            ops.push(Op::Fill {
                evenodd: false,
                paint: Paint::Solid([196.0, 128.0, 118.0, 0.26 * cheek]),
                polys: vec![band(2.4, 3.3)],
            });
        }
    }

    Shape {
        anchor: shape.anchor,
        ops,
    }
}

/// Gently curves mouth corners up for `smile` and down/inward for `trouble`.
fn deform_mouth(shape: &Shape, face: &NukumiFace) -> Shape {
    if face.smile <= 0.01 && face.trouble <= 0.01 && face.smirk <= 0.01 && face.gloss <= 0.01 && face.cheek <= 0.01 {
        return shape.clone();
    }
    let ax = shape.anchor[0];
    let ay = shape.anchor[1];
    let ck = face.cheek.clamp(0.0, 1.0);
    let curve = 2.6 * face.smile + 0.7 * ck - 2.1 * face.trouble;
    let spread = 1.0 + 0.055 * face.smile + 0.025 * ck - 0.035 * face.trouble;
    let sm = face.smirk.clamp(0.0, 1.0);
    let warp = |polys: &[Vec<[f32; 2]>]| -> Vec<Vec<[f32; 2]>> {
        polys
            .iter()
            .map(|p| {
                p.iter()
                    .map(|&[x, y]| {
                        let dx = x - ax;
                        let u = (dx.abs() / 17.6).min(1.3);
                        // Smirk: screen-right corner lifts and draws out a little; the left stays put.
                        let side = if dx > 0.0 { 4.4 } else { 0.0 };
                        let pull = if dx > 0.0 { 1.2 * sm * u * u } else { 0.0 };
                        [ax + dx * spread + pull, y - (curve + side * sm) * u * u]
                    })
                    .collect()
            })
            .collect()
    };
    let g = face.gloss.clamp(0.0, 1.0);
    let mut ops: Vec<Op> = Vec::with_capacity(shape.ops.len() + 1);
    let mut gloss_spot: Option<[f32; 4]> = None;
    for op in &shape.ops {
        match op {
            Op::Fill {
                evenodd,
                paint,
                polys,
            } => {
                let polys = warp(polys);
                let paint = match paint {
                    // Lip tint gradient: deepen towards an evening berry rouge.
                    Paint::Linear(gd, stops) if g > 0.01 && is_lip_tint(stops) => Paint::Linear(
                        *gd,
                        stops
                            .iter()
                            .map(|(o, c)| {
                                let k = 0.45 * g;
                                let to = [172.0, 58.0, 80.0];
                                (
                                    *o,
                                    [
                                        c[0] + (to[0] - c[0]) * k,
                                        c[1] + (to[1] - c[1]) * k,
                                        c[2] + (to[2] - c[2]) * k,
                                        (c[3] + 0.22 * g).min(0.9),
                                    ],
                                )
                            })
                            .collect(),
                    ),
                    // Lower-lip highlight: wetter, plus a tiny specular glint on top of it.
                    Paint::Solid(c)
                        if g > 0.01
                            && c[0] >= 250.0
                            && c[1] >= 215.0
                            && (0.2..0.6).contains(&c[3])
                            && poly_max_y(&polys) > ay + 0.5 =>
                    {
                        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
                        for v in polys.iter().flatten() {
                            x0 = x0.min(v[0]);
                            x1 = x1.max(v[0]);
                            y0 = y0.min(v[1]);
                            y1 = y1.max(v[1]);
                        }
                        gloss_spot = Some([x0, y0, x1, y1]);
                        Paint::Solid([c[0], c[1], c[2], (c[3] + 0.26 * g).min(0.85)])
                    }
                    p => p.clone(),
                };
                ops.push(Op::Fill {
                    evenodd: *evenodd,
                    paint,
                    polys,
                });
            }
            Op::Clip { evenodd, polys } => ops.push(Op::Clip {
                evenodd: *evenodd,
                polys: warp(polys),
            }),
            other => ops.push(other.clone()),
        }
    }
    if let Some([x0, y0, x1, y1]) = gloss_spot {
        let cx = x0 + (x1 - x0) * 0.62;
        let cy = (y0 + y1) * 0.5 - 0.1;
        let (rx, ry) = (((x1 - x0) * 0.20).max(1.8), ((y1 - y0) * 0.36).max(0.7));
        let spot: Vec<[f32; 2]> = (0..12)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 12.0;
                [cx + a.cos() * rx, cy + a.sin() * ry]
            })
            .collect();
        ops.push(Op::Fill {
            evenodd: false,
            paint: Paint::Solid([255.0, 252.0, 248.0, 0.78 * g]),
            polys: vec![spot],
        });
    }
    Shape {
        anchor: shape.anchor,
        ops,
    }
}

/// Lip colour gradient: a light, reddish linear fill (not the dark mouth interior).
fn is_lip_tint(stops: &[(f32, [f32; 4])]) -> bool {
    stops.first().is_some_and(|(_, c)| {
        let lum = 0.30 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        lum > 95.0 && c[0] - c[1] > 50.0 && c[0] < 240.0
    })
}

/// Soft radial cheek warmth patches layered between `under` and `over` while smiling. With a
/// true smile (`cheek`) the warmth rides up and rounds, and the apple of each cheek catches light.
fn make_cheek_patches(smile: f32, cheek: f32) -> [Option<Patch>; 2] {
    let ck = cheek.clamp(0.0, 1.0);
    if smile <= 0.06 && ck <= 0.04 {
        return [None, None];
    }
    let a = (0.115 * smile + 0.05 * ck).clamp(0.0, 0.17);
    let cy = 229.0 - 2.6 * smile - 3.4 * ck;
    let r = 21.0f32;
    let ry = r * (0.55 + 0.10 * ck);
    [154.0f32, 266.0].map(|cx| {
        let poly: Vec<[f32; 2]> = (0..18)
            .map(|i| {
                let ang = i as f32 * std::f32::consts::TAU / 18.0;
                [cx + ang.cos() * r, cy + ang.sin() * ry]
            })
            .collect();
        let mut ops = vec![Op::Fill {
            evenodd: false,
            paint: Paint::Radial(
                [cx, cy, 0.0, cx, cy, r],
                vec![
                    (0.0, [242.0, 184.0, 174.0, a]),
                    (0.5, [242.0, 184.0, 174.0, a * 0.65]),
                    (1.0, [242.0, 184.0, 174.0, 0.0]),
                ],
            ),
            polys: vec![poly],
        }];
        if ck > 0.04 {
            // Apple highlight: up and towards the nose, where the raised cheek is roundest.
            let (hx, hy, hr) = (cx + if cx < 210.0 { 4.0 } else { -4.0 }, cy - 4.5, 8.0f32);
            let glint: Vec<[f32; 2]> = (0..14)
                .map(|i| {
                    let ang = i as f32 * std::f32::consts::TAU / 14.0;
                    [hx + ang.cos() * hr, hy + ang.sin() * hr * 0.7]
                })
                .collect();
            ops.push(Op::Fill {
                evenodd: false,
                paint: Paint::Radial(
                    [hx, hy, 0.0, hx, hy, hr],
                    vec![(0.0, [255.0, 247.0, 240.0, 0.20 * ck]), (1.0, [255.0, 247.0, 240.0, 0.0])],
                ),
                polys: vec![glint],
            });
        }
        let s = Shape { anchor: [cx, cy], ops };
        render_mix(&s, &s, 0.0)
    })
}

impl RustNukumi {
    pub fn new(assets: Arc<Assets>) -> Self {
        Self::from_assets(assets, None)
    }

    /// Load the persisted (or first baked) look and take a wardrobe cursor.
    pub fn with_wardrobe(paths: NukumiPaths) -> Option<Self> {
        let cur = OutfitCursor::load(paths);
        let assets = load_look(&cur.paths.assets_dir, cur.key())?;
        Some(Self::from_assets(assets, Some(cur)))
    }

    fn from_assets(assets: Arc<Assets>, outfit: Option<OutfitCursor>) -> Self {
        let mut mouth_w = [0.0; MOUTH_KEYS.len()];
        mouth_w[0] = 1.0;
        let label_off = outfit
            .as_ref()
            .map(|c| c.paths.label_off_file.exists())
            .unwrap_or(false)
            || !nukumi_outfit::label_env_allows();
        Self {
            assets,
            outfit,
            calendar_look: None,
            label_off,
            mouth_w,
            open: 1.0,
            jaw_cur: 0.0,
            level: 0.0,
            avg_level: 0.25,
            brow: 0.0,
            blink_t: -1.0,
            next_blink: 1.5,
            blink2_t: -1.0,
            nod_t: -1.0,
            kira_t: -1.0,
            after_smile: 0.0,
            lid_bias: 0.0,
            gaze_to: [0.0, 0.0],
            gaze_hold_until: 0.0,
            was_speaking: false,
            pause_seen_ms: None,
            last_mora_start: None,
            sway_pos: 0.0,
            sway_vel: 0.0,
            sway_to: 0.38,
            next_sway_t: 2.2,
            body_lean_lag: 0.0,
            head_tilt_cur: 0.0,
            spk_weight: 0.0,
            breath_phase: 0.0,
            breath_depth: 1.0,
            inhale: 0.0,
            talk_nod: 0.0,
            talk_nod_cur: 0.0,
            last_t: -1.0,
            nagashime_until: -1.0,
            sultry: 0.0,
            wait: 0.0,
            look_back_until: -1.0,
            slow_blink_t: -1.0,
            slow_blink_at: -1.0,
            gaze_tilt_lag: 0.0,
            sheen_t: -1.0,
            next_sheen_t: 14.0,
            sheen: (0.0, 0.0),
            smirk_hold: 0.0,
            linger: 0.0,
            pose_tilt_to: 0.0,
            next_pose_t: 3.0,
            pose_tilt: 0.0,
            leaving: false,
            was_leaving: false,
            parting: 0.0,
            eye_to: EyeActing::default(),
            eye_cur: EyeActing::default(),
            chord: Chord::None,
            chord_to: ChordMix::default(),
            chord_cur: ChordMix::default(),
            joy_to: 0.0,
            flash_t: -1.0,
            flash_amp: 0.0,
            gaze_nod_lag: 0.0,
            next_micro: 0.0,
            last_blink_t: -10.0,
            pause_blink_at: -1.0,
            closed_dur: 0.0,
            bell_lift: 0.0,
            saccade_peak: [0.0; 2],
            wobble: [0.0; 2],
            wobble_v: [0.0; 2],
            prev_act_blink: 0.0,
            lash_mid: 0.0,
            lash_mid_v: 0.0,
            lash_out: 0.0,
            lash_out_v: 0.0,
            strand_state: StrandState::Loose,
            strand_p: 0.0,
            strand_next: 18.0,
            strand_loose: 1.0,
            strand_swing: 0.0,
            strand_swing_v: 0.0,
            strand_drive_prev: 0.0,
            toss_tilt: 0.0,
            face: NukumiFace::default(),
            pose: NukumiPose::default(),
            rng: 0x9E37_79B9,
        }
    }

    pub fn brow(&self) -> f32 {
        self.brow
    }

    pub fn face(&self) -> NukumiFace {
        self.face
    }

    pub fn set_face(&mut self, face: NukumiFace) {
        self.face = face;
    }

    /// 目の演技: sets the eye-acting targets (each clamped to 0..1). They stay until changed;
    /// the eyes ease in/out with their own timing (見開き quick, 伏し目 unhurried).
    pub fn set_eye_acting(&mut self, e: EyeActing) {
        self.eye_to = EyeActing {
            wide: e.wide.clamp(0.0, 1.0),
            down: e.down.clamp(0.0, 1.0),
            think: e.think.clamp(0.0, 1.0),
        };
    }

    /// Current eye-acting targets (as last set).
    pub fn eye_acting(&self) -> EyeActing {
        self.eye_to
    }

    /// 眉クイ: one quick eyebrow flash for an emphasised word (`strength` 0..1). Rises in ~90 ms,
    /// holds ~140 ms and relaxes over ~300 ms; the eyes open a touch with it.
    pub fn brow_flash(&mut self, strength: f32) {
        self.flash_t = 0.0;
        self.flash_amp = strength.clamp(0.0, 1.0);
    }

    /// 表情の和音: play one emotion on the whole face (`strength` 0..1, held until changed;
    /// `Chord::None` lets it go). Brows and eyes move first, the mouth next, the cheeks after it and
    /// the head last, so it reads as one feeling rather than parts switching. Mood, lip-sync and
    /// `set_eye_acting` keep working underneath; each part takes the stronger of the two.
    pub fn set_chord(&mut self, chord: Chord, strength: f32) {
        self.set_chords(&[(chord, strength)]);
    }

    /// 和音を混ぜて鳴らす（例: 驚き 0.7 ＋ 本物の笑顔 0.4）。各部位は足し合わせて一つの和音の
    /// 範囲に収める。`chord()` は一番強い和音を返す。時間の運びは `set_chord` と同じ。
    pub fn set_chords(&mut self, chords: &[(Chord, f32)]) {
        let mut to = ChordMix::default();
        let (mut top, mut top_s, mut joy) = (Chord::None, 0.0f32, 0.0f32);
        for &(c, s) in chords {
            let s = s.clamp(0.0, 1.0);
            to = to.plus(c.mix().scaled(s));
            if c == Chord::Joy {
                joy = joy.max(s);
            }
            if c != Chord::None && s > top_s {
                (top, top_s) = (c, s);
            }
        }
        if joy > 0.5 && self.joy_to <= 0.5 && self.kira_t <= -1.0 {
            self.kira_t = -0.18; // a catchlight twinkle as the smile reaches the eyes
        }
        self.joy_to = joy;
        self.chord = top;
        self.chord_to = to.limited();
    }

    /// Current chord and its strength target (as last set).
    pub fn chord(&self) -> Chord {
        self.chord
    }

    pub fn pose(&self) -> NukumiPose {
        self.pose
    }

    pub fn set_pose(&mut self, pose: NukumiPose) {
        self.pose = pose;
    }

    /// The stage tells her when the popup starts sliding out, so she can give one parting glance.
    pub fn set_leaving(&mut self, leaving: bool) {
        self.leaving = leaving;
    }

    /// Forces the 後れ毛 pose (`loose` 0 = tucked .. 1 = hanging; `swing` px at the tip). For sheets/tests.
    pub fn set_strand(&mut self, loose: f32, swing: f32) {
        self.strand_loose = loose.clamp(0.0, 1.0);
        self.strand_swing = swing;
    }

    /// Sets fractional screen-space subpixel offset `(sub_x, sub_y)` for smooth popup sliding.
    pub fn set_subpixel_offset(&mut self, sub_x: f32, sub_y: f32) {
        self.pose.sub_x = sub_x;
        self.pose.sub_y = sub_y;
    }

    // Keep the rotating cursor and its saved position intact during the two dates.
    pub(crate) fn set_calendar_look(&mut self, key: Option<&'static str>) {
        if self.calendar_look.map(|l| l.key) == key {
            return;
        }
        let Some(cur) = self.outfit.as_ref() else { return };
        let requested = key.and_then(nukumi_outfit::look_by_key);
        let next = requested.unwrap_or_else(|| cur.look());
        if let Some(assets) = load_look(&cur.paths.assets_dir, next.key) {
            self.assets = assets;
            self.calendar_look = requested;
            eprintln!("[mini_bunshinkyoku] nukumi calendar: {}", next.key);
        }
    }

    pub fn look(&self) -> nukumi_outfit::Look {
        if let Some(look) = self.calendar_look {
            return look;
        }
        self.outfit
            .as_ref()
            .map(|c| c.look())
            .unwrap_or(nukumi_outfit::Look {
                key: "gingham",
                name: "ギンガムチェック",
                name_en: "Gingham",
            })
    }

    /// Match the active set without overriding an ongoing calendar costume.
    pub(crate) fn set_reporter_look(&mut self, enabled: bool) {
        let Some(cur) = self.outfit.as_mut() else { return };
        if self.calendar_look.is_some() { return; }
        let mut next = cur.clone();
        if next.set_reporter(enabled) {
            if let Some(a) = load_look(&next.paths.assets_dir, next.key()) {
                self.assets = a;
                *cur = next;
            }
        }
    }

    /// When a new on-air script starts, advance the outfit (one step, wrap) and swap
    /// the baked layer reference. No extra work on subsequent frames.
    pub fn note_script(&mut self, script_id: &str) {
        let Some(cur) = self.outfit.as_mut() else {
            return;
        };
        if self.calendar_look.is_some() || script_id.is_empty() || cur.last_script() == script_id { return; }
        let mut next = cur.clone();
        if next.select_script(script_id) {
            let Some(a) = load_look(&next.paths.assets_dir, next.key()) else { return };
            self.assets = a;
        }
        next.save();
        *cur = next;
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Returns `(start_ms, end_ms, has_voiced_after)` when `t_ms` falls inside a rest/pause —
    /// either an explicit `"-"` span or an inter-span gap emitted by `kuda::mouth_spans`.
    fn pause_window_at(spans: &[MouthSpan], t_ms: u32) -> Option<(u32, u32, bool)> {
        if spans.is_empty() {
            return None;
        }
        if let Some(sp) = spans.iter().rfind(|s| s.start_ms <= t_ms && t_ms < s.end_ms) {
            return (sp.shape == "-").then(|| {
                (
                    sp.start_ms,
                    sp.end_ms,
                    spans.iter().any(|n| n.start_ms >= sp.end_ms && n.shape != "-"),
                )
            });
        }
        if t_ms < spans[0].start_ms {
            return (spans[0].shape != "-").then_some((0, spans[0].start_ms, true));
        }
        let prev = spans.iter().rfind(|s| s.end_ms <= t_ms)?;
        let next = spans.iter().find(|s| t_ms < s.start_ms)?;
        (next.start_ms > prev.end_ms).then_some((prev.end_ms, next.start_ms, next.shape != "-"))
    }

    /// Target mouth key and opening depth for this frame, like Canvasぬくみ's `shapeInfo` +
    /// `blendTarget`: the mouth leads the sound by 45 ms and starts into the next shape 60 ms early.
    fn mouth_target(&self, lip: &LipInput<'_>) -> ([f32; MOUTH_KEYS.len()], f32) {
        let mut w = [0.0; MOUTH_KEYS.len()];
        let rest_or_inhale = |w: &mut [f32; MOUTH_KEYS.len()]| -> f32 {
            // 驚き (chord `gape`): at rest the lips part into a small, rounded "o".
            let gape = (0.42 * self.chord_cur.gape).clamp(0.0, 0.42);
            if self.inhale > 0.05 || gape > 0.03 {
                let k = (0.30 * self.inhale).clamp(0.0, 0.30);
                w[0] = 1.0 - k - gape;
                w[key_index("a")] = k;
                w[key_index("o")] += gape;
                TALK_OPEN_MIN
            } else {
                w[0] = 1.0;
                1.0
            }
        };
        let pre_open = |w: &mut [f32; MOUTH_KEYS.len()], n: &MouthSpan, until: u32| -> Option<f32> {
            if until < 60 && n.shape != "-" && n.shape != "n" {
                let mix = (1.0 - until as f32 / 60.0) * 0.45;
                w[0] = 1.0 - mix;
                w[key_index(n.shape)] = mix;
                Some(talk_open(n.depth.clamp(0.2, 1.15) / 1.15))
            } else {
                None
            }
        };
        if let (true, Some(t0)) = (lip.speaking, lip.t_ms) {
            if !lip.spans.is_empty() {
                let t = t0 + LIP_AHEAD_MS;
                let Some(idx) = lip.spans.iter().rposition(|s| s.start_ms <= t) else {
                    let first = &lip.spans[0];
                    let until = first.start_ms.saturating_sub(t);
                    let open = pre_open(&mut w, first, until).unwrap_or_else(|| rest_or_inhale(&mut w));
                    return (w, open);
                };
                let s = &lip.spans[idx];
                let next = lip.spans.get(idx + 1);
                if s.shape == "-" {
                    if let Some(n) = next {
                        let until = n.start_ms.saturating_sub(t);
                        if let Some(open) = pre_open(&mut w, n, until) {
                            return (w, open);
                        }
                    }
                    let open = rest_or_inhale(&mut w);
                    return (w, open);
                }
                let gap_to_next = next.map(|n| n.start_ms.saturating_sub(s.end_ms));
                let continuous_next = gap_to_next.is_some_and(|g| g <= 45);
                let in_voiced = t < s.end_ms;
                let in_micro_bridge = !in_voiced && continuous_next && t < s.end_ms + 45;
                let in_tail = !in_voiced && next.is_none() && t < s.end_ms + 35;
                if in_voiced || in_micro_bridge || in_tail {
                    let until = next
                        .map(|n| n.start_ms.saturating_sub(t))
                        .unwrap_or(u32::MAX);
                    let is_bilabial = s.shape == "n";
                    let is_shallow_cv = s.depth <= 0.60
                        && next.is_some_and(|n| n.shape == s.shape && n.depth > s.depth + 0.2);
                    let mix = if !continuous_next {
                        0.0
                    } else if is_bilabial {
                        if until < 18 {
                            (1.0 - until as f32 / 18.0) * 0.35
                        } else {
                            0.0
                        }
                    } else if is_shallow_cv {
                        if until < 20 {
                            (1.0 - until as f32 / 20.0) * 0.45
                        } else {
                            0.0
                        }
                    } else if until < 60 {
                        (1.0 - until as f32 / 60.0) * 0.6
                    } else {
                        0.0
                    };
                    let since = t.saturating_sub(s.start_ms) as f32;
                    let sus = if since > 280.0 {
                        0.85 + 0.15 * (-(since - 280.0) / 300.0).exp()
                    } else {
                        1.0
                    };
                    let s_depth = if is_shallow_cv {
                        s.depth * 0.55
                    } else {
                        s.depth
                    };
                    w[key_index(s.shape)] += 1.0 - mix;
                    let mut depth = s_depth * (1.0 - mix);
                    if let Some(n) = next {
                        if mix > 0.0 {
                            w[key_index(n.shape)] += mix;
                            depth += n.depth * mix;
                        }
                    }
                    let amp = 0.8 + 0.35 * (self.level * 1.4).min(1.0);
                    return (w, talk_open((depth * sus * amp).clamp(0.2, 1.15) / 1.15));
                }
                // Real comma/phrase gap (>= 45 ms) or utterance tail past 35 ms: close promptly,
                // breathe lightly when `inhale` rises, and pre-open into the next phrase.
                if let Some(n) = next {
                    let until = n.start_ms.saturating_sub(t);
                    if let Some(open) = pre_open(&mut w, n, until) {
                        return (w, open);
                    }
                }
                let open = rest_or_inhale(&mut w);
                return (w, open);
            }
        }
        if lip.speaking && lip.level > 0.08 {
            // No timeline: the volume opens an あ mouth, like the old square mouth.
            w[key_index("a")] = 1.0;
            return (w, talk_open((0.25 + lip.level).min(1.0)));
        }
        if self.chord_cur.gape > 0.07 {
            // 驚き between lines: the lips stay softly parted.
            let open = rest_or_inhale(&mut w);
            return (w, open);
        }
        w[0] = 1.0;
        (w, 1.0)
    }

    /// Advances mouth, blink, brow, gaze, facial expressions and natural sway/pose (30 fps).
    /// Returns the un-shifted box anchor `(x, y)` (subpixel pose is applied inside `draw_ex`)
    /// and the blink amount. Does not draw, so a hidden MC can keep lip-sync without a blit (T-45).
    pub fn step(&mut self, frame_idx: u64, lip: &LipInput<'_>, x: i32, y: i32) -> (i32, i32, f32) {
        self.level += (lip.level - self.level) * 0.35;
        if lip.speaking {
            self.avg_level += (self.level - self.avg_level) * 0.04;
        }
        let (target, depth) = self.mouth_target(lip);
        // Open fast (30 ms), close bilabials (m/b/p/n/q) fast (20 ms), close rest slower (65 ms).
        let n_idx = key_index("n");
        let closing_bilabial = target[n_idx] > self.mouth_w[n_idx] + 0.05;
        let opening = target[0] < self.mouth_w[0];
        // 余韻: right after a line her lips close unhurriedly instead of snapping shut.
        let close_tau = if (self.linger > 0.0 || self.was_speaking) && !lip.speaking { 0.17 } else { 0.065 };
        let tau = if closing_bilabial {
            0.020
        } else if opening {
            0.030
        } else {
            close_tau
        };
        let k = 1.0 - (-DT / tau).exp();
        for (w, t) in self.mouth_w.iter_mut().zip(target) {
            *w += (t - *w) * k;
        }
        let open_tau = if lip.speaking { 0.024 } else { 0.045 };
        self.open += (depth - self.open) * (1.0 - (-DT / open_tau).exp());

        let t = frame_idx as f32 * DT;
        if self.last_t < 0.0 || t < self.last_t || t > self.last_t + 5.0 {
            self.next_sway_t = t + 1.8;
        }
        self.last_t = t;
        if self.gaze_hold_until > t + 20.0 || self.gaze_hold_until + 20.0 < t {
            self.gaze_hold_until = t;
        }

        // Utterance start -> brief cue-card glance; utterance end -> polite nod, warm smile, occasional double-blink & twinkle.
        if lip.speaking && !self.was_speaking {
            self.pause_seen_ms = None;
            self.last_mora_start = None;
            // 見つめ返し: she opens every line holding the camera, eyes first (no darting).
            self.nagashime_until = -1.0;
            self.gaze_to = [0.0, 0.0];
            self.gaze_hold_until = t + if lip.mood == NukumiMood::Focus { 0.9 } else { 1.2 };
            self.look_back_until = self.gaze_hold_until;
        } else if !lip.speaking && self.was_speaking {
            self.nod_t = 0.0;
            self.last_mora_start = None;
            self.gaze_to = [0.0, 0.0];
            self.gaze_hold_until = t + 1.1;
            self.linger = 0.6;
            if lip.mood != NukumiMood::Trouble {
                if self.rand() < 0.45 {
                    // A knowing one-sided smile instead of the broad warm one.
                    self.smirk_hold = 1.6 + 0.8 * self.rand();
                    self.after_smile = 0.2;
                } else {
                    self.after_smile = 0.45;
                }
            }
            let r = self.rand();
            if r < 0.40 && lip.mood != NukumiMood::Trouble {
                // A slow, knowing blink lets the line settle.
                self.slow_blink_at = t + 0.30;
            } else if r < 0.70 {
                self.blink2_t = -0.16;
            }
            if self.kira_t < 0.0 && self.rand() < 0.35 && lip.mood != NukumiMood::Trouble {
                self.kira_t = -0.12;
            }
        }
        self.was_speaking = lip.speaking;

        // Parting glance: as she starts to leave, eyes return to the lens, a knowing half-smile,
        // one slow blink, and a small farewell tilt of the head.
        if self.leaving && !self.was_leaving && !lip.speaking {
            self.nagashime_until = -1.0;
            self.gaze_to = [0.0, 0.0];
            self.gaze_hold_until = t + 1.0;
            self.look_back_until = t + 0.9;
            if lip.mood != NukumiMood::Trouble {
                self.smirk_hold = self.smirk_hold.max(0.9);
            }
            self.slow_blink_at = t + 0.22;
            self.parting = 1.0;
        }
        self.was_leaving = self.leaving;
        self.parting = (self.parting - DT / 0.9).max(0.0);

        // 後れ毛: a strand hangs loose over her cheek for a while; between lines she puts it back
        // with one slow toss of the head and a lowered side glance (then looks straight back into
        // the lens), and a later end-of-line nod lets it slip loose again.
        if self.strand_next > t + 120.0 || self.strand_next + 120.0 < t {
            self.strand_next = t + 18.0;
        }
        let smooth = |u: f32| {
            let u = u.clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        match self.strand_state {
            _ if !self.assets.strand_ok => {
                // Mask / veil / headgear look: no loose strand and no toss to put it back.
                self.strand_loose = 0.0;
                self.toss_tilt = 0.0;
                self.strand_state = StrandState::Loose;
            }
            StrandState::Loose => {
                self.strand_loose = 1.0;
                if t >= self.strand_next
                    && !lip.speaking
                    && !self.leaving
                    && lip.mood != NukumiMood::Trouble
                    && self.nod_t < 0.0
                    && self.slow_blink_t < 0.0
                    && self.parting <= 0.0
                {
                    self.strand_state = StrandState::Tucking;
                    self.strand_p = 0.0;
                    // Eyes drop and slide aside under lowered lids; 見つめ返し follows when the hold ends.
                    self.gaze_to = [-1.7, 0.85];
                    self.gaze_hold_until = t + 0.95;
                    self.nagashime_until = self.gaze_hold_until;
                }
            }
            StrandState::Tucking => {
                self.strand_p += DT / STRAND_TUCK_SECS;
                let p = self.strand_p.min(1.0);
                self.strand_loose = 1.0 - smooth((p - 0.18) / 0.62);
                self.toss_tilt = 0.026 * (std::f32::consts::PI * p).sin().powf(1.3);
                if self.strand_p >= 1.0 {
                    self.strand_state = StrandState::Tucked;
                    self.strand_loose = 0.0;
                    self.toss_tilt = 0.0;
                    self.strand_next = t + 30.0 + 30.0 * self.rand();
                }
            }
            StrandState::Tucked => {
                self.strand_loose = 0.0;
                // Slips loose with an end-of-line nod (or eventually by itself).
                let nod_now = self.nod_t >= 0.0 && self.nod_t < 0.1;
                if (t >= self.strand_next && nod_now) || t >= self.strand_next + 25.0 {
                    self.strand_state = StrandState::Falling;
                    self.strand_p = 0.0;
                }
            }
            StrandState::Falling => {
                self.strand_p += DT / STRAND_FALL_SECS;
                let p = self.strand_p.min(1.0);
                // Gravity-like: slow to start, then it drops into place and the spring takes the bounce.
                self.strand_loose = p * p * (3.0 - 2.0 * p) * (0.6 + 0.4 * p);
                if self.strand_p >= 1.0 {
                    self.strand_state = StrandState::Loose;
                    self.strand_loose = 1.0;
                    self.strand_swing_v += 9.0;
                    self.strand_next = t + 25.0 + 20.0 * self.rand();
                }
            }
        }

        // Mid-utterance gaze, pause breath-in (`inhale`), and phrase-onset beat (`talk_nod`).
        let mut inhale_to = 0.0f32;
        if lip.speaking {
            if let Some(t_ms) = lip.t_ms {
                if let Some((p_start, p_end, has_after)) = Self::pause_window_at(lip.spans, t_ms) {
                    let gap = p_end.saturating_sub(p_start);
                    let rem = p_end.saturating_sub(t_ms);
                    if gap >= 240 && rem <= 320 && has_after {
                        inhale_to = (1.0 - rem as f32 / 320.0).clamp(0.0, 1.0);
                    }
                    if gap >= 220 && self.pause_seen_ms != Some(p_start) {
                        self.pause_seen_ms = Some(p_start);
                        // R3: blinks gather in the breath between phrases (not mid-word).
                        if t - self.last_blink_t > 1.0 && hash01(p_start ^ (frame_idx as u32).wrapping_mul(0x9E37_79B9)) < 0.75 {
                            self.pause_blink_at = t + 0.03;
                        }
                        if lip.mood != NukumiMood::Focus && self.rand() < 0.5 {
                            self.gaze_to = if self.rand() < 0.55 {
                                [-0.3, 1.45] // quick glance down at cue card
                            } else {
                                [-2.3, 0.12] // quick glance left towards stage / comedians
                            };
                            self.gaze_hold_until = t + 0.34;
                        }
                    }
                } else if let Some(sp) = lip
                    .spans
                    .iter()
                    .rfind(|s| s.start_ms <= t_ms && t_ms < s.end_ms && s.shape != "-")
                {
                    if self.last_mora_start != Some(sp.start_ms) {
                        let prev_end = lip
                            .spans
                            .iter()
                            .filter(|p| p.end_ms <= sp.start_ms)
                            .max_by_key(|p| p.end_ms);
                        let after_pause = sp.start_ms <= 80
                            || prev_end.is_none_or(|p| {
                                if p.shape == "-" {
                                    p.end_ms.saturating_sub(p.start_ms) >= 180
                                        && sp.start_ms.saturating_sub(p.end_ms) <= 40
                                } else {
                                    sp.start_ms.saturating_sub(p.end_ms) >= 180
                                }
                            });
                        if after_pause {
                            self.talk_nod = self.talk_nod.max(1.4);
                        }
                        self.last_mora_start = Some(sp.start_ms);
                    }
                }
            }
            if t >= self.gaze_hold_until {
                if lip.mood != NukumiMood::Focus && self.rand() < 0.16 {
                    self.gaze_to = [-2.4, 0.1];
                    self.gaze_hold_until = t + 0.42;
                } else {
                    self.gaze_to = [0.0, 0.0];
                    self.gaze_hold_until = t + 0.85 + 0.9 * self.rand();
                }
            }
        } else if t >= self.gaze_hold_until {
            let r = self.rand();
            if self.nagashime_until > 0.0 {
                // 見つめ返し: return from the side glance straight into the lens and hold it.
                self.nagashime_until = -1.0;
                self.gaze_to = [0.0, 0.0];
                self.gaze_hold_until = t + 1.8 + 1.2 * self.rand();
                self.look_back_until = self.gaze_hold_until;
                if self.rand() < 0.6 {
                    self.slow_blink_at = t + 0.75;
                }
            } else if lip.mood != NukumiMood::Focus && (0.50..0.70).contains(&r) {
                // 流し目: lids lowered, iris slides to the side; the head follows late.
                let side = if self.rand() < 0.7 { -2.7 } else { 2.3 };
                self.gaze_to = [side, 0.35];
                self.gaze_hold_until = t + 1.4 + 1.0 * self.rand();
                self.nagashime_until = self.gaze_hold_until;
            } else {
                self.gaze_to = if lip.mood == NukumiMood::Focus || r < 0.50 {
                    [0.0, 0.0]
                } else if r < 0.86 {
                    [-1.8, 0.1] // listening glance towards centre/stage
                } else {
                    [-0.25, 1.1] // brief script check
                };
                self.gaze_hold_until = t + 1.6 + 2.0 * self.rand();
            }
        }
        if self.nagashime_until > t + 20.0 || (self.nagashime_until > 0.0 && lip.speaking) {
            self.nagashime_until = -1.0;
        }
        if self.look_back_until > t + 20.0 {
            self.look_back_until = -1.0;
        }
        if self.slow_blink_at > t + 20.0 {
            self.slow_blink_at = -1.0;
        }

        // 目の演技: ease toward the caller's targets (見開き quick in / slow out, 伏し目 unhurried).
        let ease_to = |cur: f32, to: f32, rise: f32, fall: f32| {
            cur + (to - cur) * (1.0 - (-DT / if to > cur { rise } else { fall }).exp())
        };
        self.eye_cur.wide = ease_to(self.eye_cur.wide, self.eye_to.wide, 0.08, 0.35);
        self.eye_cur.down = ease_to(self.eye_cur.down, self.eye_to.down, 0.45, 0.30);
        self.eye_cur.think = ease_to(self.eye_cur.think, self.eye_to.think, 0.28, 0.40);
        let mut flash = 0.0f32;
        if self.flash_t >= 0.0 {
            let p = self.flash_t;
            let smooth = |u: f32| {
                let u = u.clamp(0.0, 1.0);
                u * u * (3.0 - 2.0 * u)
            };
            flash = self.flash_amp
                * if p < 0.09 {
                    smooth(p / 0.09)
                } else if p < 0.23 {
                    1.0
                } else {
                    1.0 - smooth((p - 0.23) / 0.30)
                };
            self.flash_t += DT;
            if self.flash_t > 0.53 {
                self.flash_t = -1.0;
            }
        }
        // 表情の和音: each part eases on its own clock (eyes lead, head last).
        let chord_to = self.chord_to;
        self.chord_cur.ease_toward(&chord_to);
        let cc = self.chord_cur;
        let (ew, ed, ek) = (
            self.eye_cur.wide.max(cc.wide),
            self.eye_cur.down.max(cc.down),
            self.eye_cur.think.max(cc.think),
        );
        // The acted look overrides the idle cue-card / stage glances (eyes lead; lids follow below).
        let acted = ew.max(ed).max(ek).min(1.0);

        let drift_scale = if lip.mood == NukumiMood::Focus { 0.3 } else { 1.0 } * (1.0 - 0.7 * acted);
        let gx_target = self.gaze_to[0] * (1.0 - acted) - 1.9 * ek + 0.22 * drift_scale * (t * 0.43).sin();
        let gy_target =
            self.gaze_to[1] * (1.0 - acted) - 1.45 * ek + 2.1 * ed + 0.14 * drift_scale * (t * 0.31).cos();
        let unhurried = self.nagashime_until > t || self.look_back_until > t;
        let kg = 1.0 - (-DT * if unhurried { 5.0 } else { 9.0 }).exp();
        let prev_gx = self.face.gaze[0];
        let prev_gy = self.face.gaze[1];
        self.face.gaze[0] += (gx_target - self.face.gaze[0]) * kg;
        self.face.gaze[1] += (gy_target - self.face.gaze[1]) * kg;

        // 視線停止直後の着地揺れ: when a saccade decelerates to a stop, kick a brief underdamped
        // iris spring (~0.22 s settle, slightly lengthened from real life's <0.1 s so it reads clearly).
        let (dgx, dgy) = (self.face.gaze[0] - prev_gx, self.face.gaze[1] - prev_gy);
        let spd = dgx.hypot(dgy);
        let peak_mag = self.saccade_peak[0].hypot(self.saccade_peak[1]);
        if spd > 0.075 {
            if spd > peak_mag {
                self.saccade_peak = [dgx, dgy];
            }
        } else {
            if peak_mag > 0.11 {
                let gain = (peak_mag * 18.0).min(11.0);
                self.wobble_v[0] += (self.saccade_peak[0] / peak_mag) * gain;
                self.wobble_v[1] += (self.saccade_peak[1] / peak_mag) * gain * 0.65;
            }
            self.saccade_peak = [0.0, 0.0];
        }
        let h = DT * 0.5;
        let (w_om, w_z) = (26.0f32, 0.28f32);
        for _ in 0..2 {
            for k in 0..2 {
                let a = -w_om * w_om * self.wobble[k] - 2.0 * w_z * w_om * self.wobble_v[k];
                self.wobble_v[k] += a * h;
                self.wobble[k] += self.wobble_v[k] * h;
            }
        }
        self.face.wobble = [self.wobble[0].clamp(-0.55, 0.55), self.wobble[1].clamp(-0.35, 0.35)];

        // R2 固視微動: while the eyes hold a look they hop by a few tenths of a pixel every
        // 0.35..1.25 s (an instant hop, then stillness), so a held gaze reads alive, not frozen.
        let fixating = (gx_target - self.face.gaze[0]).abs() < 0.2 && (gy_target - self.face.gaze[1]).abs() < 0.2;
        if self.next_micro > t + 5.0 || self.next_micro + 5.0 < t {
            self.next_micro = t + 0.5;
        }
        if fixating && t >= self.next_micro {
            let seed = (frame_idx as u32).wrapping_mul(0x85EB_CA6B);
            let (rx, ry) = (hash01(seed ^ 0x27D4_EB2F) * 2.0 - 1.0, hash01(seed ^ 0x1656_67B1) * 2.0 - 1.0);
            self.face.micro = [-0.35 * self.face.micro[0] + 0.26 * rx, -0.35 * self.face.micro[1] + 0.16 * ry];
            self.next_micro = t + 0.35 + 0.9 * hash01(seed ^ 0x9E37_79B9);
        } else if !fixating {
            self.face.micro[0] *= 0.6;
            self.face.micro[1] *= 0.6;
        }

        // R3: a regular blink that comes due mid-word (or during a brow flash) waits for the next
        // pause, up to 1.6 s; a blink booked into a phrase pause fires there. Quick double-blink
        // follow-ups are never held.
        let mid_word = lip.speaking && lip.t_ms.is_some_and(|ms| Self::pause_window_at(lip.spans, ms).is_none());
        let flashing = self.flash_t >= 0.0;
        if self.last_blink_t > t {
            self.last_blink_t = t - 10.0;
        }
        if self.pause_blink_at > t + 5.0 || (self.pause_blink_at >= 0.0 && (flashing || self.blink_t >= 0.0)) {
            self.pause_blink_at = -1.0;
        }
        // Blink: one 0.14 s lid sweep every 2.5..5.5 s (slightly steadier in Focus), plus post-line double-blink.
        let hold_off = (mid_word || flashing) && t - self.last_blink_t > 0.5 && t < self.next_blink + 1.6;
        let due = t >= self.next_blink && !hold_off;
        let pause_due = self.pause_blink_at >= 0.0 && t >= self.pause_blink_at;
        if self.blink_t < 0.0 && (due || pause_due) {
            self.blink_t = 0.0;
            self.pause_blink_at = -1.0;
            self.last_blink_t = t;
        }
        let mut blink = 0.0f32;
        if self.blink_t >= 0.0 {
            self.blink_t += DT;
            let d = 0.14;
            if self.blink_t < d {
                blink = (std::f32::consts::PI * self.blink_t / d).sin();
            } else {
                self.blink_t = -1.0;
                let r = self.rand();
                let base_wait = if lip.mood == NukumiMood::Focus { 3.4 } else { 2.5 };
                self.next_blink = t + if r < 0.15 && lip.mood != NukumiMood::Focus {
                    0.18
                } else {
                    base_wait + 3.0 * self.rand()
                };
            }
        }
        if self.next_blink > t + 10.0 || self.next_blink + 10.0 < t {
            self.next_blink = t + 1.0; // frame counter jumped (new stage); re-arm
        }

        let mut b2 = 0.0f32;
        if self.blink2_t > -1.0 {
            self.blink2_t += DT;
            let p = self.blink2_t;
            if p > 0.34 {
                self.blink2_t = -1.0;
            } else if (0.0..0.11).contains(&p) {
                b2 = (std::f32::consts::PI * p / 0.11).sin();
            } else if (0.19..0.30).contains(&p) {
                b2 = (std::f32::consts::PI * (p - 0.19) / 0.11).sin();
            }
        }

        // Slow blink: 0.16 s close (eased), 0.06 s rest, 0.18 s unhurried open.
        let slow_held = (mid_word || flashing) && t < self.slow_blink_at + 1.6;
        if self.slow_blink_at >= 0.0 && t >= self.slow_blink_at && self.slow_blink_t < 0.0 && !slow_held {
            self.slow_blink_at = -1.0;
            self.slow_blink_t = 0.0;
            self.next_blink = self.next_blink.max(t + 2.4);
            self.last_blink_t = t;
        }
        let mut b3 = 0.0f32;
        if self.slow_blink_t >= 0.0 {
            let p = self.slow_blink_t;
            let ease = |u: f32| {
                let u = u.clamp(0.0, 1.0);
                u * u * (3.0 - 2.0 * u)
            };
            b3 = if p < 0.16 {
                ease(p / 0.16)
            } else if p < 0.22 {
                1.0
            } else {
                1.0 - ease((p - 0.22) / 0.18)
            };
            self.slow_blink_t += DT;
            if self.slow_blink_t > 0.40 {
                self.slow_blink_t = -1.0;
            }
        }

        // 流し目 weight: lids settle half-lowered while the eyes rest at the side.
        let sultry_to = if self.nagashime_until > t { 1.0 } else { 0.0 };
        let ks = 1.0 - (-DT * if sultry_to > self.sultry { 3.2 } else { 2.2 }).exp();
        self.sultry += (sultry_to - self.sultry) * ks;

        // 待つ顔: between lines (Calm, not leaving) she settles into a composed listening face —
        // lids a touch lowered and a faint closed smile — instead of staring wide-eyed.
        let wait_to = if !lip.speaking && !self.leaving && lip.mood == NukumiMood::Calm && self.linger <= 0.0 {
            1.0
        } else {
            0.0
        };
        let kw = 1.0 - (-DT * if wait_to > self.wait { 1.6 } else { 9.0 }).exp();
        self.wait += (wait_to - self.wait) * kw;

        // Lid bias: drops slightly when looking down at cue card, in a side glance, or in Sleepy mood.
        let script_look = (self.face.gaze[1] - 0.6).max(0.0) * 0.08;
        let lid_to = match lip.mood {
            NukumiMood::Sleepy => 0.30f32.max(0.30 * self.sultry),
            _ => script_look.max(0.30 * self.sultry).max(WAIT_LID * self.wait),
        };
        // 見開き lifts every resting lid droop away; 伏し目 lowers the lids to just above half.
        let lid_to = (lid_to * (1.0 - ew)).max(0.42 * ed).max(cc.lid);
        self.lid_bias += (lid_to - self.lid_bias) * (1.0 - (-DT * 6.0).exp());
        // R2: the upper lid rides with the iris, frame for frame — looking down it covers a little
        // more of the eye (looking up it lifts; see `face.wide` below).
        let lid_follow = self.face.gaze[1].max(0.0) * 0.10 * (1.0 - ew);
        let act_blink = blink.max(b2).max(b3).clamp(0.0, 1.0);
        // 1. 眼輪筋: closing the lids pulls the brows softly down and lifts the cheeks (stronger on slow blinks).
        let squeeze_to = (0.55 * blink.max(b2)).max(b3).clamp(0.0, 1.0);
        self.face.blink_squeeze +=
            (squeeze_to - self.face.blink_squeeze) * (1.0 - (-DT / 0.025).exp());
        // 2. ベル現象: while closed (especially longer slow blinks) the iris rolls slightly up, then
        // glides back down from above as the lids reopen.
        if act_blink > 0.65 {
            self.closed_dur = (self.closed_dur + DT).min(0.6);
            let bell_to = -(0.35 + 1.05 * (self.closed_dur / 0.16).clamp(0.0, 1.0));
            self.bell_lift += (bell_to - self.bell_lift) * (1.0 - (-DT / 0.04).exp());
        } else {
            self.closed_dur = 0.0;
            self.bell_lift += (0.0 - self.bell_lift) * (1.0 - (-DT / 0.11).exp());
        }
        self.face.bell_y = self.bell_lift;
        // 5. まつげ毛束の揺れ: two coupled underdamped springs driven by lid velocity (mid leads,
        // longer outer lashes lag behind and swing wider on each blink rebound).
        let blink_vel = ((act_blink - self.prev_act_blink) / DT).clamp(-12.0, 12.0);
        self.prev_act_blink = act_blink;
        for _ in 0..2 {
            let a_mid = -30.0 * 30.0 * self.lash_mid
                - 2.0 * 0.30 * 30.0 * self.lash_mid_v
                - 14.0 * blink_vel;
            self.lash_mid_v += a_mid * h;
            self.lash_mid += self.lash_mid_v * h;
            let a_out = -23.0 * 23.0 * (self.lash_out - 0.35 * self.lash_mid)
                - 2.0 * 0.25 * 23.0 * self.lash_out_v
                - 18.0 * blink_vel;
            self.lash_out_v += a_out * h;
            self.lash_out += self.lash_out_v * h;
        }
        self.face.lash_flutter = [
            self.lash_mid.clamp(-1.4, 1.4),
            self.lash_out.clamp(-1.8, 1.8),
        ];
        blink = act_blink.max(self.lid_bias).max(lid_follow).clamp(0.0, 1.0);

        // Evening liner & rouge (static make-up), moist catchlight that deepens while she holds a look.
        self.face.liner = 0.85;
        self.face.gloss = 0.8;
        self.linger = (self.linger - DT).max(0.0);
        self.smirk_hold = (self.smirk_hold - DT).max(0.0);
        let smirk_to = if lip.speaking || lip.mood == NukumiMood::Trouble {
            0.0
        } else {
            let hold: f32 = if self.smirk_hold > 0.0 { 0.8 } else { 0.0 };
            let look = if self.look_back_until > t { 0.4 } else { 0.0 };
            hold.max(0.7 * self.sultry).max(look)
        };
        let kq = 1.0 - (-DT * if smirk_to > self.face.smirk { 2.6 } else { 3.4 }).exp();
        self.face.smirk += (smirk_to - self.face.smirk) * kq;
        self.face.smirk = self.face.smirk.max(cc.smirk);
        let holding = self.sultry.max(if self.look_back_until > t { 1.0 } else { 0.0 });
        let wet_to = 0.55 + 0.45 * holding;
        self.face.wet += (wet_to - self.face.wet) * (1.0 - (-DT * 1.5).exp());
        self.face.shimmer = (t * 1.3) % (std::f32::consts::TAU * 100.0);

        // Brow lift: continuous 0..1 on emphatic moras + subtle lift in Smile.
        let accent = if lip.speaking {
            ((self.level - self.avg_level - 0.06) * 2.4).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let loud = if lip.speaking && self.level > 0.62 { 1.0 } else { 0.0 };
        let mood_brow = match lip.mood {
            NukumiMood::Smile => 0.22,
            _ => 0.0,
        };
        let brow_to = accent
            .max(loud)
            .max(mood_brow)
            .max(0.85 * ew)
            .max(flash)
            .max(cc.brow)
            .clamp(0.0, 1.0)
            * (1.0 - 0.7 * ed);
        self.brow += (brow_to - self.brow) * if brow_to > self.brow { 0.25 } else { 0.07 };

        // Emphatic mora adds a gentle conversational head beat.
        if accent > 0.35 {
            self.talk_nod = self.talk_nod.max(1.7 * accent);
        }
        self.talk_nod *= (-DT * 6.5).exp();
        self.talk_nod_cur += (self.talk_nod - self.talk_nod_cur) * (1.0 - (-DT * 12.0).exp());

        // Expression weights (smoothly blended so faces never snap).
        self.after_smile = (self.after_smile - DT * 0.32).max(0.0);
        let (sm_to, tr_to, fo_to) = match lip.mood {
            NukumiMood::Smile => (0.85f32, 0.0f32, 0.0f32),
            NukumiMood::Trouble => (0.0, 0.90, 0.0),
            NukumiMood::Focus => (0.0, 0.0, 0.85),
            NukumiMood::Sleepy => (0.12, 0.0, 0.0),
            NukumiMood::Calm => (self.after_smile.max(WAIT_SMILE * self.wait), 0.0, 0.0),
        };
        let ke = 1.0 - (-DT * 5.5).exp();
        self.face.smile += (sm_to.max(self.after_smile * (1.0 - tr_to)) - self.face.smile) * ke;
        self.face.trouble += (tr_to - self.face.trouble) * ke;
        // 和音 parts take the stronger of mood and chord; 崩しの品: never past an announcer's limit.
        self.face.smile = self.face.smile.max(cc.smile).min(0.95);
        self.face.trouble = self.face.trouble.max(cc.trouble).min(0.9);
        // A broad smile always brings the cheeks a little; Joy brings them fully; a blink squeezes them softly up.
        self.face.cheek = (cc.cheek
            + 0.35 * (self.face.smile - 0.5).max(0.0)
            + 0.24 * self.face.blink_squeeze)
            .clamp(0.0, 0.9);
        self.face.focus += (fo_to - self.face.focus) * ke;
        let up_lift = (-self.face.gaze[1] - 0.3).max(0.0) / 1.3 * 0.22;
        self.face.wide = (ew + 0.35 * flash + up_lift).min(1.0);
        self.face.downcast = ed;
        self.face.think = ek;

        // Catchlight twinkle (`kira`).
        if self.kira_t > -1.0 {
            self.kira_t += DT;
            if self.kira_t > 0.45 {
                self.kira_t = -1.0;
                self.face.kira = 0.0;
            } else if self.kira_t >= 0.0 {
                self.face.kira = (self.kira_t / 0.45).clamp(0.0, 1.0);
            } else {
                self.face.kira = 0.0;
            }
        } else {
            self.face.kira = 0.0;
        }

        // End-of-utterance polite nod (neck-pivoted, so her shoulders/waist stay grounded).
        let mut end_nod = 0.0f32;
        if self.nod_t >= 0.0 {
            self.nod_t += DT;
            if self.nod_t < 0.44 {
                end_nod = 3.8 * (std::f32::consts::PI * self.nod_t / 0.44).sin();
            } else {
                self.nod_t = -1.0;
            }
        }

        // Rare, unhurried light sweep along the hair outline (2.6 s, every ~22..40 s). No flashes.
        if self.next_sheen_t > t + 60.0 || self.next_sheen_t + 60.0 < t {
            self.next_sheen_t = t + 14.0;
        }
        if self.sheen_t < 0.0 && t >= self.next_sheen_t {
            self.sheen_t = 0.0;
        }
        self.sheen = (0.0, 0.0);
        if self.sheen_t >= 0.0 {
            let p = (self.sheen_t / SHEEN_SECS).clamp(0.0, 1.0);
            let e = p * p * (3.0 - 2.0 * p);
            let env = (std::f32::consts::PI * p).sin().powf(1.5);
            self.sheen = (env, -60.0 + 480.0 * e);
            self.sheen_t += DT;
            if self.sheen_t > SHEEN_SECS {
                self.sheen_t = -1.0;
                self.next_sheen_t = t + 22.0 + 18.0 * self.rand();
            }
        }

        if frame_idx % 30 == 0 {
            if let Some(cur) = self.outfit.as_ref() {
                self.label_off =
                    cur.paths.label_off_file.exists() || !nukumi_outfit::label_env_allows();
            }
        }

        // Organic breathing: deeper when silent, shallower while speaking, with pre-phrase inhale lift.
        let ki = 1.0 - (-DT * if inhale_to > self.inhale { 9.0 } else { 3.0 }).exp();
        self.inhale += (inhale_to - self.inhale) * ki;
        let spk_to = if lip.speaking { 1.0 } else { 0.0 };
        self.spk_weight += (spk_to - self.spk_weight) * (1.0 - (-DT * 3.4).exp());
        let depth_to = if lip.speaking { 0.52 } else { 1.0 };
        self.breath_depth += (depth_to - self.breath_depth) * (1.0 - (-DT * 3.0).exp());
        let breath_period = if lip.mood == NukumiMood::Sleepy { 7.4 } else { 6.2 };
        self.breath_phase =
            (self.breath_phase + DT * std::f32::consts::TAU / breath_period) % std::f32::consts::TAU;
        let bw = (0.5 - 0.5 * self.breath_phase.cos()).powf(1.25) - 0.44;
        let breath_lift = 2.6 * self.breath_depth * bw + 1.9 * self.inhale;

        // Critically-damped 2nd-order random-walk weight shift + two slow incommensurate postural waves.
        if t >= self.next_sway_t {
            let mag = 0.25 + 0.75 * self.rand();
            let dir = if self.rand() < 0.68 {
                if self.sway_to >= 0.0 { -1.0 } else { 1.0 }
            } else if self.rand() < 0.5 {
                1.0
            } else {
                -1.0
            };
            self.sway_to = dir * mag;
            self.next_sway_t = t + 2.6 + 2.8 * self.rand();
        }
        let omega = if lip.mood == NukumiMood::Sleepy { 0.85 } else { 1.15 };
        let sway_acc =
            (self.sway_to - self.sway_pos) * (omega * omega) - self.sway_vel * (2.0 * omega);
        self.sway_vel += sway_acc * DT;
        self.sway_pos = (self.sway_pos + self.sway_vel * DT).clamp(-1.2, 1.2);

        let mood_sway = match lip.mood {
            NukumiMood::Focus => 0.58,
            NukumiMood::Sleepy => 0.85,
            _ => 1.0,
        };
        let wave_body = 0.55 * (t * 0.43).sin() + 0.35 * (t * 0.71 + 1.3).sin();
        // ④ 間: a quieter body — less sway, so the few deliberate moves read.
        let body_lean =
            (mood_sway * (0.0058 * self.sway_pos + 0.0034 * wave_body)).clamp(-0.016, 0.016);
        self.body_lean_lag += (body_lean - self.body_lean_lag) * (1.0 - (-DT * 2.2).exp());
        let neck_follow = (self.body_lean_lag - body_lean) * 0.75;

        // Supple head tilt: calm idle poise + conversational phrasing sway + gaze & expression coupling.
        // Fewer, deeper, slower head poses: hold one for 5..9 s, then glide (critically damped) to the next.
        if self.next_pose_t > t + 30.0 || self.next_pose_t + 30.0 < t {
            self.next_pose_t = t + 3.0;
        }
        if t >= self.next_pose_t {
            let r = self.rand();
            let mag = 0.016 + 0.016 * self.rand();
            self.pose_tilt_to = if r < 0.22 {
                0.0
            } else if self.pose_tilt_to > 0.0 {
                -mag
            } else if self.pose_tilt_to < 0.0 || r < 0.6 {
                mag
            } else {
                -mag
            };
            self.next_pose_t = t + 5.0 + 4.0 * self.rand();
        }
        self.pose_tilt += (self.pose_tilt_to - self.pose_tilt) * (1.0 - (-DT * 0.9).exp());
        let idle_tilt = self.pose_tilt + 0.004 * (t * 0.37 + 0.6).sin();
        let talk_tilt =
            self.spk_weight * (0.007 * (t * 1.55 + 0.3).sin() + 0.0035 * (t * 2.65 + 1.7).sin());
        // Farewell: a small tilt that rises and settles over the 0.9 s parting glance.
        let farewell_tilt = 0.016 * (std::f32::consts::PI * self.parting).sin();
        // Eyes lead; the head answers late and a touch deeper (流し目 → 見つめ返し reads as one gesture).
        self.gaze_tilt_lag += (self.face.gaze[0] - self.gaze_tilt_lag) * (1.0 - (-DT * 1.8).exp());
        let gaze_tilt = self.gaze_tilt_lag * 0.0052;
        let expr_tilt = 0.009 * self.face.smile - 0.015 * self.face.trouble + self.chord_cur.tilt;
        let tilt_target = (mood_sway * (idle_tilt + talk_tilt + neck_follow)
            + gaze_tilt
            + expr_tilt
            + farewell_tilt
            + self.toss_tilt)
            .clamp(-0.042, 0.042);
        self.head_tilt_cur += (tilt_target - self.head_tilt_cur) * (1.0 - (-DT * 4.0).exp());

        // R2: eyes drop first, the head answers ~0.45 s later (same as the sideways lag above).
        self.gaze_nod_lag += (self.face.gaze[1] - self.gaze_nod_lag) * (1.0 - (-DT * 2.2).exp());
        let script_dip = self.gaze_nod_lag.max(0.0) * 0.85;
        let head_nod = (end_nod + self.talk_nod_cur + script_dip + self.chord_cur.nod).clamp(0.0, 6.0);

        // 後れ毛 swing: a soft damped spring (≈1 Hz) pushed against the way the head moves, plus a
        // faint drift of air. Never fast: a few px at most, settling in about a second.
        let drive = body_lean + self.head_tilt_cur;
        let mut omega_head = (drive - self.strand_drive_prev) / DT;
        if !omega_head.is_finite() || omega_head.abs() > 1.0 {
            omega_head = 0.0; // first frame / frame jump
        }
        self.strand_drive_prev = drive;
        let swing_to = (-46.0 * omega_head).clamp(-4.5, 4.5) + 0.35 * (t * 0.9 + 0.4).sin();
        let acc = (swing_to - self.strand_swing) * 36.0 - self.strand_swing_v * 4.6;
        self.strand_swing_v += acc * DT;
        self.strand_swing = (self.strand_swing + self.strand_swing_v * DT).clamp(-6.0, 6.0);

        let raw_jaw: f32 = self
            .mouth_w
            .iter()
            .enumerate()
            .map(|(i, &w)| w * key_jaw(MOUTH_KEYS[i]))
            .sum::<f32>()
            * self.open;
        self.jaw_cur += (raw_jaw - self.jaw_cur) * (1.0 - (-DT / 0.040f32).exp());

        self.pose = NukumiPose {
            body_lean,
            head_tilt: self.head_tilt_cur,
            breath_lift,
            head_nod,
            sub_x: 0.0,
            sub_y: 0.0,
            jaw_drop: self.jaw_cur,
        };
        (x, y, blink)
    }

    pub fn step_and_draw(
        &mut self,
        buf: &mut [u8],
        x: i32,
        y: i32,
        frame_idx: u64,
        lip: &LipInput<'_>,
    ) {
        let (ox, oy, blink) = self.step(frame_idx, lip, x, y);
        self.draw(buf, ox, oy, blink, self.brow);
    }

    /// Stateless draw with an explicit face (used by tests and the contact sheet).
    pub fn draw(&self, buf: &mut [u8], ox: i32, oy: i32, blink: f32, brow: f32) {
        self.draw_ex(buf, ox, oy, 1.0, blink, brow, !self.label_off, None);
    }

    /// Draw at `scale` (1 = the compiled 420x570 sprite). `clip` is an optional [x0, x1) horizontal
    /// clip (the centre-column popup must not spill onto the code or the figures). When `label` is
    /// false the outfit caption is left to the caller (so it can follow a moving box).
    pub fn draw_ex(
        &self,
        buf: &mut [u8],
        ox: i32,
        oy: i32,
        scale: f32,
        blink: f32,
        brow: f32,
        label: bool,
        clip: Option<(i32, i32)>,
    ) {
        let a = &self.assets;
        let cheeks = make_cheek_patches(self.face.smile, self.face.cheek);

        // Eyes + brows: blink picks open→half→closed, brow smoothly interpolates 0..1 into `*_up`,
        // then gaze and facial expressions deform the vector polygons before rasterisation.
        let (e0, e1, et) = if blink <= 0.5 {
            ("open", "half", blink / 0.5)
        } else {
            ("half", "closed", (blink - 0.5) / 0.5)
        };
        let eye_patch = match (a.eyes.get(e0), a.eyes.get(e1)) {
            (Some(sa0), Some(sb0)) => {
                let sa = mix_brow(sa0, a.eyes.get(&format!("{e0}_up")), brow);
                let sb = mix_brow(sb0, a.eyes.get(&format!("{e1}_up")), brow);
                let sa = deform_eyes(&sa, &self.face, e0 == "closed");
                let sb = deform_eyes(&sb, &self.face, e1 == "closed");
                render_mix(&sa, &sb, et)
            }
            _ => None,
        };

        // Mouth: the two heaviest key shapes, opened by the smoothed depth and curved by smile/trouble.
        let mut order: Vec<usize> = (0..MOUTH_KEYS.len()).collect();
        order.sort_by(|&i, &j| self.mouth_w[j].total_cmp(&self.mouth_w[i]));
        let (i0, i1) = (order[0], order[1]);
        let (w0, w1) = (self.mouth_w[i0], self.mouth_w[i1]);
        let mt = if w0 + w1 > 1e-4 { w1 / (w0 + w1) } else { 0.0 };
        let mouth_patch = match (a.mouth.get(MOUTH_KEYS[i0]), a.mouth.get(MOUTH_KEYS[i1])) {
            (Some(ma), Some(mb)) => {
                let sy = self.open;
                let (ma, mb) = if (sy - 1.0).abs() > 0.02 {
                    (
                        scale_mouth(ma, MOUTH_KEYS[i0], if i0 == 0 { 1.0 } else { sy }),
                        scale_mouth(mb, MOUTH_KEYS[i1], if i1 == 0 { 1.0 } else { sy }),
                    )
                } else {
                    (ma.clone(), mb.clone())
                };
                let ma = deform_mouth(&ma, &self.face);
                let mb = deform_mouth(&mb, &self.face);
                render_mix(&ma, &mb, mt)
            }
            _ => None,
        };

        let loose = if a.strand_ok { self.strand_loose } else { 0.0 };
        let strand_patch = strand_shape(a.strand_rgb, loose, self.strand_swing)
            .and_then(|s| render_mix(&s, &s, 0.0));

        let mut patches: Vec<&Patch> = Vec::with_capacity(5);
        for c in cheeks.iter().flatten() {
            patches.push(c);
        }
        if let Some(ep) = eye_patch.as_ref() {
            patches.push(ep);
        }
        if let Some(mp) = mouth_patch.as_ref() {
            patches.push(mp);
        }
        if let Some(sp) = strand_patch.as_ref() {
            patches.push(sp);
        }

        // Warm stage light pool behind her, in the same bounds the sprite blit respects.
        {
            let (cx0, cx1) = clip.unwrap_or((0, WIDTH as i32));
            let left_guard = if clip.is_none() && ox >= 843 { 843 } else { 0 };
            let top_guard = if clip.is_none() && oy == BOX_Y && (scale - 1.0).abs() < 0.02 {
                BOX_Y - 3
            } else {
                0
            };
            draw_back_glow(
                buf,
                ox as f32 + self.pose.sub_x,
                oy as f32 + self.pose.sub_y,
                scale,
                cx0.max(left_guard),
                cx1,
                top_guard,
                BACK_GLOW,
            );
        }

        let use_mip2 = scale <= 0.65;
        FACE_SCRATCH.with(|cell| {
            let mut sc = cell.borrow_mut();
            composite_face_into_scratch(&mut sc, a, &patches, self.sheen);
            let (tex, tw, th, ts) = if use_mip2 {
                (sc.mip2.as_slice(), a.under.w / 2, a.under.h / 2, 0.5)
            } else {
                (sc.full.as_slice(), a.under.w, a.under.h, 1.0)
            };
            blit_warped_bilinear(
                buf,
                tex,
                tw,
                th,
                ts,
                &a.base_spans,
                a.under.w,
                a.under.h,
                ox,
                oy,
                scale,
                &self.pose,
                clip,
            );
        });

        if label {
            nukumi_outfit::draw_outfit_name(buf, ox, oy, self.look().name, self.look().name_en);
        }
    }

    /// Draws one mouth key at a fixed face and pose (for tests / contact sheets).
    pub fn draw_key(&self, buf: &mut [u8], ox: i32, oy: i32, key: &str, blink: f32, brow: f32) {
        let mut me = Self::from_assets(Arc::clone(&self.assets), self.outfit.clone());
        me.label_off = self.label_off;
        me.mouth_w = [0.0; MOUTH_KEYS.len()];
        me.mouth_w[key_index(key)] = 1.0;
        me.open = 1.0;
        me.face = self.face;
        me.pose = self.pose;
        me.sheen = self.sheen;
        me.draw(buf, ox, oy, blink, brow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::FRAME_BYTES;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn region_sum(buf: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> u64 {
        let mut s = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((y as usize) * WIDTH + x as usize) * 3;
                s += buf[d] as u64 + buf[d + 1] as u64 + buf[d + 2] as u64;
            }
        }
        s
    }

    #[test]
    fn compiled_in_assets_parse_with_every_key_shape() {
        let a = assets().expect("Rust ぬくみ assets parse");
        assert_eq!((a.under.w, a.under.h), (420, 570));
        assert_eq!((a.over.w, a.over.h), (420, 570));
        for k in MOUTH_KEYS {
            assert!(a.mouth.contains_key(k), "mouth {k}");
        }
        assert!(BOX_X + a.under.w as i32 <= WIDTH as i32);
        assert!(BOX_Y + a.under.h as i32 <= HEIGHT as i32);
        assert!(BOX_X >= 843, "stays out of the vertical crop");
    }

    #[test]
    fn every_mouth_key_pair_is_vertex_compatible_before_and_after_deform() {
        let a = assets().unwrap();
        let face = NukumiFace {
            smile: 0.7,
            smirk: 0.6,
            gloss: 0.8,
            ..Default::default()
        };
        let mut checked = 0usize;
        for i in 0..MOUTH_KEYS.len() {
            let k1 = MOUTH_KEYS[i];
            let m1 = a.mouth.get(k1).unwrap();
            let d1 = deform_mouth(&scale_mouth(m1, k1, if i == 0 { 1.0 } else { 0.45 }), &face);
            for j in (i + 1)..MOUTH_KEYS.len() {
                let k2 = MOUTH_KEYS[j];
                let m2 = a.mouth.get(k2).unwrap();
                let d2 = deform_mouth(&scale_mouth(m2, k2, 0.45), &face);
                assert!(compatible(m1, m2), "raw mouth pair ({k1}, {k2}) must be vertex-compatible");
                assert!(
                    compatible(&d1, &d2),
                    "deformed mouth pair ({k1}, {k2}) must remain vertex-compatible (ops {} vs {})",
                    d1.ops.len(),
                    d2.ops.len()
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 78);
    }

    #[test]
    fn base64_and_rle_round_trip() {
        assert_eq!(b64_decode("TWFu").unwrap(), b"Man");
        // 2 transparent, run of 3 red, literal 1 green
        let data = [0u8, 2, 1, 3, 255, 0, 0, 255, 2, 1, 0, 255, 0, 255];
        let px = rle_decode(&data, 3, 2).unwrap();
        assert_eq!(&px[..8], &[0; 8]);
        assert_eq!(&px[8..12], &[255, 0, 0, 255]);
        assert_eq!(&px[20..24], &[0, 255, 0, 255]);
        assert!(rle_decode(&data, 2, 2).is_none());
    }

    #[test]
    fn mouth_shapes_and_blink_change_only_the_face() {
        let rn = RustNukumi::new(assets().unwrap());
        let mut closed = vec![0u8; FRAME_BYTES];
        let mut open_a = vec![0u8; FRAME_BYTES];
        let mut blink = vec![0u8; FRAME_BYTES];
        rn.draw_key(&mut closed, BOX_X, BOX_Y, "-", 0.0, 0.0);
        rn.draw_key(&mut open_a, BOX_X, BOX_Y, "a", 0.0, 0.0);
        rn.draw_key(&mut blink, BOX_X, BOX_Y, "-", 1.0, 0.0);
        assert!(region_sum(&closed, BOX_X, BOX_Y, BOX_X + 420, HEIGHT as i32) > 0);
        let mut mouth_diff = 0;
        let mut eye_diff = 0;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let d = (y * WIDTH + x) * 3;
                if closed[d..d + 3] != open_a[d..d + 3] {
                    mouth_diff += 1;
                    assert!(
                        x as i32 >= BOX_X && (y as i32) > BOX_Y + 200,
                        "mouth change at {x},{y}"
                    );
                }
                if closed[d..d + 3] != blink[d..d + 3] {
                    eye_diff += 1;
                }
            }
        }
        assert!(mouth_diff > 100, "あ opens the mouth ({mouth_diff} px)");
        assert!(eye_diff > 100, "blink closes the eyes ({eye_diff} px)");
        // Nothing outside the box.
        assert_eq!(region_sum(&open_a, 0, 0, BOX_X, HEIGHT as i32), 0);
    }

    #[test]
    fn mouth_follows_the_mora_timeline() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans = vec![
            MouthSpan {
                start_ms: 0,
                end_ms: 200,
                shape: "a",
                depth: 1.0,
            },
            MouthSpan {
                start_ms: 200,
                end_ms: 400,
                shape: "u",
                depth: 1.0,
            },
        ];
        let mut buf = vec![0u8; FRAME_BYTES];
        for f in 0..4u32 {
            let lip = LipInput {
                speaking: true,
                level: 0.5,
                spans: &spans,
                t_ms: Some(f * 33),
                ..Default::default()
            };
            rn.step_and_draw(&mut buf, BOX_X, BOX_Y, f as u64, &lip);
        }
        let top = (0..MOUTH_KEYS.len())
            .max_by(|&i, &j| rn.mouth_w[i].total_cmp(&rn.mouth_w[j]))
            .unwrap();
        assert_eq!(MOUTH_KEYS[top], "a");
        for f in 8..12u32 {
            let lip = LipInput {
                speaking: true,
                level: 0.5,
                spans: &spans,
                t_ms: Some(f * 33),
                ..Default::default()
            };
            rn.step_and_draw(&mut buf, BOX_X, BOX_Y, f as u64, &lip);
        }
        let top = (0..MOUTH_KEYS.len())
            .max_by(|&i, &j| rn.mouth_w[i].total_cmp(&rn.mouth_w[j]))
            .unwrap();
        assert_eq!(MOUTH_KEYS[top], "u");
    }

    #[test]
    fn bilabials_close_lips_and_repeated_cv_syllables_articulate_without_pumping_long_vowels() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let n_idx = key_index("n");
        let bilabial = vec![
            MouthSpan { start_ms: 0, end_ms: 150, shape: "a", depth: 1.0 },
            MouthSpan { start_ms: 150, end_ms: 205, shape: "n", depth: 1.0 },
            MouthSpan { start_ms: 205, end_ms: 350, shape: "a", depth: 1.0 },
            MouthSpan { start_ms: 350, end_ms: 405, shape: "n", depth: 1.0 },
            MouthSpan { start_ms: 405, end_ms: 560, shape: "a", depth: 1.0 },
        ];
        let mut max_n1 = 0.0f32;
        let mut max_n2 = 0.0f32;
        for f in 0..17u32 {
            let t_ms = f * 33;
            let lip = LipInput {
                speaking: true,
                level: 0.6,
                spans: &bilabial,
                t_ms: Some(t_ms),
                ..Default::default()
            };
            let _ = rn.step(f as u64, &lip, BOX_X, BOX_Y);
            let t_lead = t_ms + LIP_AHEAD_MS;
            if (150..205).contains(&t_lead) {
                max_n1 = max_n1.max(rn.mouth_w[n_idx]);
            }
            if (350..405).contains(&t_lead) {
                max_n2 = max_n2.max(rn.mouth_w[n_idx]);
            }
        }
        assert!(max_n1 > 0.72, "first m/b/p closure reaches tight lip press ({max_n1})");
        assert!(max_n2 > 0.72, "second m/b/p closure reaches tight lip press ({max_n2})");

        let mut rn2 = RustNukumi::new(assets().unwrap());
        let koko = vec![
            MouthSpan { start_ms: 0, end_ms: 45, shape: "o", depth: 0.55 },
            MouthSpan { start_ms: 45, end_ms: 155, shape: "o", depth: 1.0 },
            MouthSpan { start_ms: 155, end_ms: 200, shape: "o", depth: 0.55 },
            MouthSpan { start_ms: 200, end_ms: 310, shape: "o", depth: 1.0 },
        ];
        let mut peak1 = 0.0f32;
        let mut dip2 = f32::INFINITY;
        for f in 0..10u32 {
            let t_ms = f * 33;
            let lip = LipInput {
                speaking: true,
                level: 0.6,
                spans: &koko,
                t_ms: Some(t_ms),
                ..Default::default()
            };
            let _ = rn2.step(f as u64, &lip, BOX_X, BOX_Y);
            let t_lead = t_ms + LIP_AHEAD_MS;
            if (45..155).contains(&t_lead) {
                peak1 = peak1.max(rn2.open);
            }
            if (155..200).contains(&t_lead) {
                dip2 = dip2.min(rn2.open);
            }
        }
        assert!(
            peak1 - dip2 >= 0.08,
            "repeated CV syllable dips cleanly at consonant onset (peak1={peak1}, dip2={dip2})"
        );
    }

    #[test]
    fn inter_span_comma_gaps_close_promptly_inhale_pre_open_and_nod_on_resume() {
        let mut rn = RustNukumi::new(assets().unwrap());
        // No explicit "-" spans, matching `kuda::mouth_spans` output across a 360 ms comma pause.
        let spans = vec![
            MouthSpan { start_ms: 0, end_ms: 600, shape: "a", depth: 1.0 },
            MouthSpan { start_ms: 960, end_ms: 1500, shape: "o", depth: 1.0 },
        ];
        // At t_ms = 620 (t = 665, 65 ms past "a" end) the target is already closed "-", not lingering on "a".
        let lip_gap = LipInput {
            speaking: true,
            level: 0.4,
            spans: &spans,
            t_ms: Some(620),
            ..Default::default()
        };
        let (w_gap, _) = rn.mouth_target(&lip_gap);
        assert!(w_gap[0] > 0.95, "comma gap targets closed '-' promptly (w0={})", w_gap[0]);
        assert_eq!(w_gap[key_index("a")], 0.0, "comma gap does not leave 'a' open");

        let mut max_inhale = 0.0f32;
        let mut pre_open_o = 0.0f32;
        let mut nod_on_resume = 0.0f32;
        for f in 0..35u32 {
            let t_ms = f * 33;
            let lip = LipInput {
                speaking: true,
                level: 0.5,
                spans: &spans,
                t_ms: Some(t_ms),
                ..Default::default()
            };
            let _ = rn.step(f as u64, &lip, BOX_X, BOX_Y);
            if (700..=890).contains(&t_ms) {
                max_inhale = max_inhale.max(rn.inhale);
            }
            if t_ms == 891 {
                // t = 891 + 45 = 936 ms, 24 ms before "o" at 960 ms -> pre-open blends "o".
                let (w_pre, _) = rn.mouth_target(&lip);
                pre_open_o = w_pre[key_index("o")];
            }
            if (960..1030).contains(&t_ms) {
                nod_on_resume = nod_on_resume.max(rn.talk_nod);
            }
        }
        assert!(max_inhale > 0.2, "inhale rises in inter-span comma gap ({max_inhale})");
        assert!(pre_open_o > 0.15, "mouth pre-opens into 'o' before phrase resumes ({pre_open_o})");
        assert!(nod_on_resume > 0.9, "talk_nod fires when resuming after comma gap ({nod_on_resume})");
    }

    #[test]
    fn talking_lips_stay_small_and_the_hanging_canine_is_restored() {
        // 八重歯: loaded open-mouth keys have a separate layer; closed and rounded keys do not.
        let raw = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi/gingham_parts.txt"),
        )
        .unwrap();
        let a = assets().unwrap();
        for k in MOUTH_KEYS {
            if let Some(sh) = a.mouth.get(k) {
                let layers: Vec<f32> = sh.ops.iter().filter_map(|op| match op {
                    Op::Fill { paint: Paint::Linear(_, stops), polys, .. }
                        if stops.len() == 2 && stops[0].1[0] == 255.0
                            && stops[0].1[1] == 252.0 && stops[0].1[2] == 247.0
                            && polys.len() == 1 && polys[0].len() == 21 => Some(stops[0].1[3]),
                    _ => None,
                }).collect();
                assert_eq!(layers.len(), 1, "mouth {k}: expected one 八重歯 layer");
                let expected = !matches!(k, "-" | "n" | "u" | "o" | "w");
                assert_eq!(layers[0] > 0.0, expected, "mouth {k}: unexpected 八重歯 visibility");
            }
        }
        // Raw baked `e` key itself has no canine spike now.
        let e_start = raw.find("S mouth e ").unwrap();
        let e_end = e_start + raw[e_start..].find("\nend").unwrap();
        let mut e_shape = Shape { anchor: [210.0, 260.0], ops: Vec::new() };
        let mut open: Option<(Paint, Vec<Vec<[f32; 2]>>)> = None;
        for line in raw[e_start..e_end].lines() {
            let mut it = line.split_whitespace();
            match it.next() {
                Some("F") => {
                    let rest: Vec<&str> = it.collect();
                    if rest.len() >= 6 && rest[1] == "L" {
                        let n: Vec<f32> = rest[2..].iter().filter_map(|t| t.parse().ok()).collect();
                        open = Some((Paint::Linear([n[0], n[1], n[2], n[3]], vec![(n[5], [n[6], n[7], n[8], n[9]])]), Vec::new()));
                    } else {
                        open = Some((Paint::Solid([0.0; 4]), Vec::new()));
                    }
                }
                Some("P") => {
                    let v: Vec<f32> = it.skip(1).filter_map(|t| t.parse().ok()).collect();
                    if let Some(o) = open.as_mut() {
                        o.1.push(v.chunks(2).map(|c| [c[0], c[1]]).collect());
                    }
                }
                Some("Z") => {
                    if let Some((paint, polys)) = open.take() {
                        e_shape.ops.push(Op::Fill { evenodd: false, paint, polys });
                    }
                }
                _ => {}
            }
        }
        assert!(yaeba_spikes(&e_shape).is_empty(), "raw baked `e` key has uniform teeth");

        // `trim_yaeba` itself still strips a synthetic hanging canine spike if any legacy asset has one.
        let synthetic_spike = Shape {
            anchor: [210.0, 260.0],
            ops: vec![Op::Fill {
                evenodd: false,
                paint: Paint::Solid([250.0, 245.0, 240.0, 1.0]),
                polys: vec![vec![
                    [196.0, 250.0], [224.0, 250.0], [224.0, 255.0],
                    [220.0, 255.0], [216.0, 255.0], [212.0, 255.0],
                    [208.0, 255.0], [204.0, 255.0], [201.0, 255.0],
                    [199.5, 258.5], [198.0, 255.0], [196.0, 255.0],
                ]],
            }],
        };
        assert!(!yaeba_spikes(&synthetic_spike).is_empty(), "synthetic spike detected");
        assert!(yaeba_spikes(&trim_yaeba(synthetic_spike)).is_empty(), "trim_yaeba removes spike");

        // Rounded vowels `u` and `o` stay narrower than `a` and `e` even at TALK_OPEN_MIN.
        let mouth_width = |key: &str, sy: f32| -> f32 {
            let s = scale_mouth(a.mouth.get(key).unwrap(), key, sy);
            let mut bd = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            shape_bounds(&[&s], &mut bd);
            bd[2] - bd[0]
        };
        let w_u = mouth_width("u", TALK_OPEN_MIN);
        let w_o = mouth_width("o", TALK_OPEN_MIN);
        let w_a = mouth_width("a", TALK_OPEN_MIN);
        let w_e = mouth_width("e", TALK_OPEN_MIN);
        assert!(w_u < w_o && w_o < w_a && w_a < w_e, "vowel width order u({w_u}) < o({w_o}) < a({w_a}) < e({w_e})");

        // Lips: a loud, deep line never parts them past TALK_OPEN_MAX, and they still move.
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans: Vec<MouthSpan> = (0..40)
            .map(|i| MouthSpan {
                start_ms: i * 150,
                end_ms: i * 150 + 150,
                shape: ["a", "o", "e", "i", "u"][i as usize % 5],
                depth: if i % 2 == 0 { 1.0 } else { 0.3 },
            })
            .collect();
        let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
        for f in 0..170u32 {
            let lip = LipInput {
                speaking: true,
                level: 1.0,
                spans: &spans,
                t_ms: Some(f * 33),
                ..Default::default()
            };
            let _ = rn.step(f as u64, &lip, BOX_X, BOX_Y);
            if f > 10 {
                lo = lo.min(rn.open);
                hi = hi.max(rn.open);
            }
        }
        assert!(hi <= TALK_OPEN_MAX + 1e-3, "widest {hi}");
        assert!(hi - lo > 0.12, "lips still move: {lo}..{hi}");
        assert!(lo >= 0.40, "voiced morae still part the lips: {lo}");
    }

    /// 話す口 preview: `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_talk_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_talk_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = assets().unwrap();
        for key in ["a", "o", "e", "i", "u"] {
            for (tag, op) in [("max", TALK_OPEN_MAX), ("min", TALK_OPEN_MIN)] {
                let mut me = RustNukumi::new(Arc::clone(&a));
                me.label_off = true;
                me.mouth_w = [0.0; MOUTH_KEYS.len()];
                me.mouth_w[key_index(key)] = 1.0;
                me.open = op;
                let mut buf = vec![0u8; FRAME_BYTES];
                for px in buf.chunks_mut(3) {
                    px.copy_from_slice(&[26, 30, 42]);
                }
                me.draw_ex(&mut buf, BOX_X, BOX_Y, 1.0, 0.0, 0.0, false, None);
                let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
                out.extend_from_slice(&buf);
                std::fs::write(dir.join(format!("talk_{key}_{tag}.ppm")), out).unwrap();
            }
        }
    }

    #[test]
    fn waiting_face_settles_composed_and_lets_go_when_she_speaks() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        for f in 0..180u64 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
        }
        assert!(rn.wait > 0.95, "wait {}", rn.wait);
        assert!((rn.lid_bias - WAIT_LID).abs() < 0.03, "lids rest a touch lowered: {}", rn.lid_bias);
        assert!(rn.face.smile > 0.8 * WAIT_SMILE, "faint closed smile: {}", rn.face.smile);
        let spans = [MouthSpan { start_ms: 0, end_ms: 2000, shape: "a", depth: 1.0 }];
        for f in 180..190u64 {
            let lip = LipInput {
                speaking: true,
                level: 0.6,
                spans: &spans,
                t_ms: Some(((f - 180) * 33) as u32),
                ..Default::default()
            };
            let _ = rn.step(f, &lip, BOX_X, BOX_Y);
        }
        assert!(rn.wait < 0.1, "eyes open up as soon as she talks: {}", rn.wait);
    }

    /// 待つ顔 preview: `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_wait_face -- --ignored`
    /// Runs her idle (not speaking, Calm) for 12 s and writes the open-eyed frames every 2 s.
    #[test]
    #[ignore]
    fn dump_nukumi_wait_face() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut rn = RustNukumi::new(assets().unwrap());
        rn.label_off = true;
        let mut n = 0;
        let mut want = 60u64;
        for f in 0..600u64 {
            let lip = LipInput { t_ms: Some(f as u32 * 33), ..Default::default() };
            let (ox, oy, blink) = rn.step(f, &lip, BOX_X, BOX_Y);
            if f < want || blink > 0.35 || n >= 6 {
                continue;
            }
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            rn.draw(&mut buf, ox, oy, blink, rn.brow);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("wait_{n}.ppm")), out).unwrap();
            n += 1;
            want = f + 60;
        }
    }

    #[test]
    fn proof_long_vowel_sets_avatar_target() {
        use crate::kuda::synth::solo::summit_voice_checked;
        let rn = RustNukumi::new(assets().unwrap());
        for (reading, expected) in [("ねー", "e"), ("のー", "o")] {
            let utterance = summit_voice_checked(reading, &[]).unwrap();
            let start = utterance.mora_starts_ms[1];
            let lip = LipInput {
                speaking: true,
                level: 0.5,
                spans: &utterance.mouth,
                t_ms: Some(start + 60 - LIP_AHEAD_MS),
                ..Default::default()
            };
            let (weights, _) = rn.mouth_target(&lip);
            assert_eq!(weights[key_index("-")], 0.0, "{reading} rest weight");
            assert_eq!(weights[key_index(expected)], 1.0, "{reading} {expected} weight");
        }
        let kyo = summit_voice_checked("きょう", &[]).unwrap();
        if kyo.voice_route == "AKINA / FS01 / Sparkless" {
            let start = kyo.mora_starts_ms[1];
            let lip = LipInput {
                speaking: true,
                level: 0.5,
                spans: &kyo.mouth,
                t_ms: Some(start + 60 - LIP_AHEAD_MS),
                ..Default::default()
            };
            let (weights, _) = rn.mouth_target(&lip);
            assert_eq!(weights[key_index("u")], 0.0, "きょう must not pucker to u on AKINA long o");
            assert_eq!(weights[key_index("o")], 1.0, "きょう must sustain o on AKINA long o");
        }
    }

    /// `cargo test --release rust_nukumi_frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn rust_nukumi_frame_cost() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans: Vec<MouthSpan> = (0..400)
            .map(|i| MouthSpan {
                start_ms: i * 110,
                end_ms: i * 110 + 110,
                shape: ["a", "i", "u", "e", "o", "n", "s", "t"][i as usize % 8],
                depth: 1.0,
            })
            .collect();
        let mut buf = vec![30u8; FRAME_BYTES];
        let n = 900u32;
        let t0 = std::time::Instant::now();
        for f in 0..n {
            let lip = LipInput {
                speaking: true,
                level: 0.6,
                spans: &spans,
                t_ms: Some(f * 33),
                mood: NukumiMood::Smile,
            };
            rn.step_and_draw(&mut buf, BOX_X, BOX_Y, f as u64, &lip);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("RUST_NUKUMI_FRAME_MS {ms:.3} (budget 33.3 ms per frame at 30 fps)");
    }

    /// Writes PPM frames for a contact sheet: `RUST_NUKUMI_DUMP=/dir cargo test --release dump_rust_nukumi -- --ignored`
    #[test]
    #[ignore]
    fn dump_rust_nukumi_frames() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rn = RustNukumi::new(assets().unwrap());
        let mut shots: Vec<(String, &str, f32, f32)> = MOUTH_KEYS
            .iter()
            .map(|k| (format!("mouth_{k}"), *k, 0.0, 0.0))
            .collect();
        shots.push(("blink_half".into(), "-", 0.5, 0.0));
        shots.push(("blink_closed".into(), "-", 1.0, 0.0));
        shots.push(("brow_up".into(), "a", 0.0, 1.0));
        for (name, key, blink, brow) in shots {
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[8, 10, 18]);
            }
            rn.draw_key(&mut buf, BOX_X, BOX_Y, key, blink, brow);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
        let mut world = crate::stage::StageWorld::new();
        world.enable_rust_nukumi();
        let spans = vec![MouthSpan {
            start_ms: 0,
            end_ms: 5_000,
            shape: "a",
            depth: 1.0,
        }];
        let mut buf = vec![0u8; FRAME_BYTES];
        for f in 0..20u64 {
            world.set_lip(Some((Arc::new(spans.clone()), (f * 33) as u32)));
            world.step_and_render(
                &mut buf,
                crate::fuse::AirState::Live,
                f,
                "ぬくみ",
                0.6,
                &crate::stage::SceneCue::default(),
                None,
                crate::stage::OTHER_LINE_BRAIN,
            );
        }
        let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
        out.extend_from_slice(&buf);
        std::fs::write(dir.join("stage_full.ppm"), out).unwrap();
    }

    #[test]
    fn stage_draws_her_only_in_the_right_column_when_enabled() {
        use crate::stage::{SceneCue, StageWorld, OTHER_LINE_BRAIN};
        let mut plain = StageWorld::new();
        let mut with = StageWorld::new();
        with.enable_rust_nukumi();
        assert!(with.rust_nukumi_enabled());
        assert!(
            !plain.rust_nukumi_enabled(),
            "off unless the air loop enables it"
        );
        let mut a = vec![0u8; FRAME_BYTES];
        let mut b = vec![0u8; FRAME_BYTES];
        for f in 0..3u64 {
            let cue = SceneCue::default();
            plain.step_and_render(
                &mut a,
                crate::fuse::AirState::Live,
                f,
                "ぬくみ",
                0.0,
                &cue,
                None,
                OTHER_LINE_BRAIN,
            );
            with.step_and_render(
                &mut b,
                crate::fuse::AirState::Live,
                f,
                "ぬくみ",
                0.0,
                &cue,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        let mut changed = 0;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let d = (y * WIDTH + x) * 3;
                if a[d..d + 3] != b[d..d + 3] {
                    changed += 1;
                    let in_caption = (y as i32) >= nukumi_outfit::LABEL_Y
                        && (y as i32) < nukumi_outfit::LABEL_Y + nukumi_outfit::LABEL_BAND_H
                        && (x as i32) >= BOX_X;
                    assert!(
                        x >= 843 && (y >= BOX_Y as usize - 4 || in_caption),
                        "changed pixel outside the right column at {x},{y}"
                    );
                }
            }
        }
        assert!(changed > 50_000, "she is visible ({changed} px)");
    }

    #[test]
    fn reporter_pair_tracks_scripts_and_yields_to_calendar_and_switches() {
        let work = nukumi_outfit::test_work_dir("press");
        let paths = NukumiPaths::for_tests(&work);
        let mut rn = RustNukumi::with_wardrobe(paths.clone()).unwrap();
        let saved = rn.look();
        rn.set_reporter_look(true);
        rn.note_script("shelf:a");
        assert_eq!(rn.look().key, "press_west");
        let first = rn.assets.id;
        rn.set_reporter_look(true);
        rn.note_script("shelf:a");
        assert_eq!(rn.assets.id, first);
        rn.note_script("shelf:b");
        assert_eq!(rn.look().key, "press_local");
        assert_ne!(rn.assets.id, first);
        rn.set_calendar_look(Some("furisode"));
        rn.note_script("shelf:c");
        rn.set_reporter_look(true);
        assert_eq!(rn.look().key, "furisode");
        rn.set_calendar_look(None);
        assert_eq!(rn.look().key, "press_local");
        rn.note_script("shelf:c");
        assert_eq!(rn.look().key, "press_west");
        std::fs::write(&paths.rotate_off_file, b"").unwrap();
        rn.note_script("shelf:d");
        assert_eq!(rn.look().key, "press_west");
        std::fs::remove_file(&paths.rotate_off_file).unwrap();
        rn.set_reporter_look(false);
        assert_eq!(rn.look(), saved);
        rn.set_reporter_look(true);
        assert_eq!(rn.look().key, "press_west");
        std::fs::write(work.join("rust_nukumi_special.off"), b"").unwrap();
        rn.set_reporter_look(true);
        assert_eq!(rn.look(), saved);
        let _ = std::fs::remove_dir_all(work);
    }

    #[test]
    fn script_change_swaps_outfit_layers_without_touching_the_centre_band() {
        let baked = nukumi_outfit::baked_looks(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi"),
        );
        if baked.len() < 2 {
            return;
        }
        let work = nukumi_outfit::test_work_dir("swap");
        let mut rn = RustNukumi::with_wardrobe(nukumi_outfit::NukumiPaths::for_tests(&work))
            .expect("wardrobe");
        let first = rn.look();
        rn.note_script("shelf:script_one");
        assert_eq!(rn.look().key, first.key);
        let mut a = vec![8u8; FRAME_BYTES];
        rn.draw_key(&mut a, BOX_X, BOX_Y, "-", 0.0, 0.0);
        rn.note_script("shelf:script_two");
        let second = rn.look();
        assert_ne!(second.key, first.key, "second script must change the look");
        assert_ne!(second.name, first.name);
        let mut b = vec![8u8; FRAME_BYTES];
        rn.draw_key(&mut b, BOX_X, BOX_Y, "-", 0.0, 0.0);
        let mut body = 0u32;
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let d = (y * WIDTH + x) * 3;
                if a[d..d + 3] != b[d..d + 3] {
                    assert!(
                        x >= 843,
                        "outfit change spilled into the centre/left at {x},{y}"
                    );
                    // Chest and clothes live in the lower half of the box.
                    if (y as i32) > BOX_Y + 300 {
                        body += 1;
                    }
                }
            }
        }
        assert!(
            body > 1_000,
            "clothes should change ({body} px below the chest line)"
        );
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn label_kill_switch_file_hides_the_name() {
        let work = nukumi_outfit::test_work_dir("label_off");
        let paths = nukumi_outfit::NukumiPaths::for_tests(&work);
        std::fs::write(&paths.label_off_file, b"").unwrap();
        let rn = RustNukumi::with_wardrobe(paths).expect("wardrobe");
        assert!(rn.label_off);
        let mut buf = vec![8u8; FRAME_BYTES];
        rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
        // The outfit caption band should stay at the clear-buffer value if the name is hidden.
        let work2 = nukumi_outfit::test_work_dir("label_on");
        let rn_on = RustNukumi::with_wardrobe(nukumi_outfit::NukumiPaths::for_tests(&work2))
            .expect("wardrobe");
        assert!(!rn_on.label_off);
        let mut on = vec![8u8; FRAME_BYTES];
        rn_on.draw_key(&mut on, BOX_X, BOX_Y, "-", 0.0, 0.0);
        let y0 = nukumi_outfit::LABEL_Y;
        let y1 = y0 + nukumi_outfit::LABEL_BAND_H;
        let mut diff = 0u32;
        for y in y0..y1 {
            for x in BOX_X..BOX_X + 420 {
                let d = ((y as usize) * WIDTH + x as usize) * 3;
                if buf[d..d + 3] != on[d..d + 3] {
                    diff += 1;
                }
            }
        }
        assert!(
            diff > 20,
            "turning the label off should change the outfit caption band ({diff})"
        );
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::remove_dir_all(&work2);
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_two_script_outfits -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_two_script_outfits() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let work = nukumi_outfit::test_work_dir("dump_scripts");
        let mut world = crate::stage::StageWorld::new();
        let rn = RustNukumi::with_wardrobe(nukumi_outfit::NukumiPaths::for_tests(&work))
            .expect("wardrobe");
        world.set_rust_nukumi_for_test(rn);

        let render = |world: &mut crate::stage::StageWorld, script: &str| {
            world.note_script(script);
            let spans = vec![MouthSpan {
                start_ms: 0,
                end_ms: 5_000,
                shape: "-",
                depth: 1.0,
            }];
            let mut buf = vec![0u8; FRAME_BYTES];
            for f in 0..8u64 {
                world.set_lip(Some((Arc::new(spans.clone()), (f * 33) as u32)));
                world.step_and_render(
                    &mut buf,
                    crate::fuse::AirState::Live,
                    f,
                    "ぬくみ",
                    0.0,
                    &crate::stage::SceneCue::default(),
                    None,
                    crate::stage::OTHER_LINE_BRAIN,
                );
            }
            (buf, world.rust_nukumi_look().expect("enabled"))
        };

        let (a, look_a) = render(&mut world, "shelf:script_one");
        let (b, look_b) = render(&mut world, "shelf:script_two");
        println!("DUMP_LOOK_A {} {}", look_a.key, look_a.name);
        println!("DUMP_LOOK_B {} {}", look_b.key, look_b.name);
        for (name, buf) in [("script_a", a), ("script_b", b)] {
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
        let _ = std::fs::remove_dir_all(&work);
    }

    fn px_diff(a: &[u8], b: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
        let mut n = 0usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                if a[i..i + 3] != b[i..i + 3] {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn continuous_brow_interpolates_smoothly_instead_of_snapping_at_half() {
        let rn = RustNukumi::new(assets().unwrap());
        let render_b = |b: f32| {
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, b);
            buf
        };
        let b0 = render_b(0.0);
        let b25 = render_b(0.25);
        let b45 = render_b(0.45);
        let b75 = render_b(0.75);
        let b100 = render_b(1.0);
        let (x0, y0, x1, y1) = (BOX_X + 130, BOX_Y + 125, BOX_X + 290, BOX_Y + 195);
        assert!(px_diff(&b0, &b25, x0, y0, x1, y1) > 20, "0.25 already lifts brows smoothly");
        assert!(px_diff(&b25, &b45, x0, y0, x1, y1) > 20, "0.25 -> 0.45 continues smoothly");
        assert!(px_diff(&b45, &b75, x0, y0, x1, y1) > 20, "0.45 -> 0.75 continues smoothly");
        assert!(px_diff(&b75, &b100, x0, y0, x1, y1) > 20, "0.75 -> 1.0 reaches full lift");
    }

    #[test]
    fn expressions_and_gaze_change_face_parts_cleanly_within_sprite_bounds() {
        let draw_face = |face: NukumiFace| {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let base = draw_face(NukumiFace::default());
        let smile = draw_face(NukumiFace {
            smile: 0.9,
            ..Default::default()
        });
        let trouble = draw_face(NukumiFace {
            trouble: 0.9,
            ..Default::default()
        });
        let focus = draw_face(NukumiFace {
            focus: 0.9,
            ..Default::default()
        });
        let gaze_left = draw_face(NukumiFace {
            gaze: [-2.8, 0.0],
            ..Default::default()
        });
        let kira = draw_face(NukumiFace {
            kira: 0.5,
            ..Default::default()
        });

        // Smile changes brows/eyes, cheeks and mouth corners.
        assert!(px_diff(&base, &smile, BOX_X + 130, BOX_Y + 135, BOX_X + 290, BOX_Y + 200) > 40);
        assert!(px_diff(&base, &smile, BOX_X + 180, BOX_Y + 245, BOX_X + 240, BOX_Y + 275) > 20);
        // Trouble and Focus produce distinct eyebrow shapes.
        assert!(px_diff(&base, &trouble, BOX_X + 135, BOX_Y + 135, BOX_X + 285, BOX_Y + 165) > 40);
        assert!(px_diff(&base, &focus, BOX_X + 135, BOX_Y + 135, BOX_X + 285, BOX_Y + 165) > 30);
        assert!(px_diff(&trouble, &focus, BOX_X + 135, BOX_Y + 135, BOX_X + 285, BOX_Y + 165) > 40);
        // Gaze moves irises inside the eyes without touching the mouth or outside the sprite.
        assert!(px_diff(&base, &gaze_left, BOX_X + 145, BOX_Y + 168, BOX_X + 275, BOX_Y + 195) > 60);
        assert_eq!(px_diff(&base, &gaze_left, BOX_X + 175, BOX_Y + 245, BOX_X + 245, BOX_Y + 290), 0);
        // Kira lights the right catchlight star.
        assert!(px_diff(&base, &kira, BOX_X + 240, BOX_Y + 168, BOX_X + 270, BOX_Y + 190) > 15);
        for img in [&smile, &trouble, &focus, &gaze_left, &kira] {
            assert_eq!(region_sum(img, 0, 0, BOX_X, HEIGHT as i32), 0);
        }
    }

    /// Dark-pixel centroid (luma < `thr`) in a box: follows lash lines / brows, not skin.
    fn dark_centroid_y(buf: &[u8], x0: i32, y0: i32, x1: i32, y1: i32, thr: f64) -> f64 {
        let (mut wy, mut w) = (0.0f64, 0.0f64);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                let l = 0.299 * buf[i] as f64 + 0.587 * buf[i + 1] as f64 + 0.114 * buf[i + 2] as f64;
                if l < thr {
                    let k = thr - l;
                    wy += y as f64 * k;
                    w += k;
                }
            }
        }
        wy / w.max(1e-6)
    }

    #[test]
    fn eye_acting_shapes_lids_and_brows_only_and_keeps_open_half_morphable() {
        let draw_face = |face: NukumiFace| {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let base = draw_face(NukumiFace::default());
        let wide = draw_face(NukumiFace { wide: 1.0, ..Default::default() });
        let down = draw_face(NukumiFace { downcast: 1.0, ..Default::default() });
        let think = draw_face(NukumiFace { think: 1.0, ..Default::default() });

        // 見開き: both upper lash lines lift off the iris.
        for ex in [170, 250] {
            let y0 = dark_centroid_y(&base, BOX_X + ex - 20, BOX_Y + 162, BOX_X + ex + 20, BOX_Y + 178, 120.0);
            let y1 = dark_centroid_y(&wide, BOX_X + ex - 20, BOX_Y + 162, BOX_X + ex + 20, BOX_Y + 178, 120.0);
            assert!(y1 < y0 - 0.4, "wide lifts the lash at eye {ex}: {y0:.2} -> {y1:.2}");
        }
        // 伏し目: inner brow ends rise (sorrow).
        for (bx0, bx1) in [(176, 192), (228, 244)] {
            let y0 = dark_centroid_y(&base, BOX_X + bx0, BOX_Y + 136, BOX_X + bx1, BOX_Y + 160, 150.0);
            let y1 = dark_centroid_y(&down, BOX_X + bx0, BOX_Y + 136, BOX_X + bx1, BOX_Y + 160, 150.0);
            assert!(y1 < y0 - 0.6, "inner brow rises {bx0}: {y0:.2} -> {y1:.2}");
        }
        // 考える目: her left brow (screen right) arches up; the other does not.
        let r0 = dark_centroid_y(&base, BOX_X + 228, BOX_Y + 132, BOX_X + 274, BOX_Y + 160, 150.0);
        let r1 = dark_centroid_y(&think, BOX_X + 228, BOX_Y + 132, BOX_X + 274, BOX_Y + 160, 150.0);
        let l0 = dark_centroid_y(&base, BOX_X + 146, BOX_Y + 132, BOX_X + 192, BOX_Y + 160, 150.0);
        let l1 = dark_centroid_y(&think, BOX_X + 146, BOX_Y + 132, BOX_X + 192, BOX_Y + 160, 150.0);
        assert!(r1 < r0 - 1.2, "arched brow: {r0:.2} -> {r1:.2}");
        assert!(l1 > l0 - 0.2, "other brow stays: {l0:.2} -> {l1:.2}");

        // Only the eye/brow band changes: hair, mouth, collar and everything outside stay put.
        for img in [&wide, &down, &think] {
            assert!(px_diff(&base, img, BOX_X + 140, BOX_Y + 130, BOX_X + 280, BOX_Y + 200) > 30);
            assert_eq!(px_diff(&base, img, BOX_X, BOX_Y + 205, BOX_X + 420, BOX_Y + 570), 0);
            assert_eq!(px_diff(&base, img, BOX_X, BOX_Y, BOX_X + 420, BOX_Y + 120), 0);
            assert_eq!(region_sum(img, 0, 0, BOX_X, HEIGHT as i32), 0);
        }

        // Blink sweeps open -> half must stay a vertex morph (no ghosted double lids).
        let a = assets().unwrap();
        for face in [
            NukumiFace { wide: 1.0, ..Default::default() },
            NukumiFace { downcast: 1.0, ..Default::default() },
            NukumiFace { think: 1.0, smile: 0.6, ..Default::default() },
        ] {
            let o = deform_eyes(a.eyes.get("open").unwrap(), &face, false);
            let h = deform_eyes(a.eyes.get("half").unwrap(), &face, false);
            assert!(compatible(&o, &h), "open/half stay morphable under {face:?}");
        }
    }

    #[test]
    fn eye_acting_eases_in_and_out_with_its_own_timing_and_brow_flash_returns() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let mut f = 0u64;
        let mut run = |rn: &mut RustNukumi, frames: u64| {
            for _ in 0..frames {
                let lip = LipInput { speaking: true, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
                let _ = rn.step(f, &lip, BOX_X, BOX_Y);
                f += 1;
            }
        };
        run(&mut rn, 30);
        // 見開き: quick in (~80 ms), slower out.
        rn.set_eye_acting(EyeActing { wide: 1.0, ..Default::default() });
        run(&mut rn, 3);
        assert!(rn.face().wide > 0.6, "wide opens fast: {}", rn.face().wide);
        run(&mut rn, 20);
        assert!(rn.lid_bias < 0.05, "no resting lid droop while wide: {}", rn.lid_bias);
        assert!(rn.brow() > 0.6, "brows go up with it: {}", rn.brow());
        rn.set_eye_acting(EyeActing::default());
        run(&mut rn, 3);
        assert!(rn.face().wide > 0.4, "relaxes unhurriedly: {}", rn.face().wide);
        run(&mut rn, 60);
        assert!(rn.face().wide < 0.02);

        // 伏し目: sinks slowly; gaze goes down and the lids lower.
        rn.set_eye_acting(EyeActing { down: 1.0, ..Default::default() });
        run(&mut rn, 3);
        assert!(rn.face().downcast < 0.4, "unhurried: {}", rn.face().downcast);
        run(&mut rn, 60);
        assert!(rn.face().downcast > 0.95);
        assert!(rn.face().gaze[1] > 1.5, "looks down: {:?}", rn.face().gaze);
        assert!(rn.lid_bias > 0.35, "lids lowered: {}", rn.lid_bias);

        // 考える目: eyes drift up and aside.
        rn.set_eye_acting(EyeActing { think: 1.0, ..Default::default() });
        run(&mut rn, 60);
        let g = rn.face().gaze;
        assert!(g[0] < -1.2 && g[1] < -0.9, "up and aside: {g:?}");
        assert!(rn.face().think > 0.95 && rn.face().downcast < 0.05);

        // 眉クイ: one quick flash that comes back down by itself.
        rn.set_eye_acting(EyeActing::default());
        run(&mut rn, 60);
        let rest = rn.brow();
        rn.brow_flash(1.0);
        run(&mut rn, 6);
        assert!(rn.brow() > rest + 0.4, "flash up: {rest} -> {}", rn.brow());
        run(&mut rn, 45);
        assert!(rn.brow() < rest + 0.1, "back down: {}", rn.brow());
    }

    #[test]
    fn r2_lids_ride_with_the_iris_head_follows_late_and_a_held_look_micro_hops() {
        let mut rn = RustNukumi::new(assets().unwrap());
        rn.next_blink = 1e9;
        let lip = LipInput { speaking: false, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Smile };
        let mut f = 300u64;
        let mut look = |rn: &mut RustNukumi, gy: f32, frames: u64| -> f32 {
            let mut b = 0.0;
            for _ in 0..frames {
                rn.next_blink = f as f32 * DT + 8.0;
                rn.gaze_to = [0.0, gy];
                rn.gaze_hold_until = f as f32 * DT + 1.0;
                b = rn.step(f, &lip, BOX_X, BOX_Y).2;
                f += 1;
            }
            b
        };
        let b_level = look(&mut rn, 0.0, 60);
        let nod_level = rn.pose().head_nod;
        // Down: the lid comes with the eye at once, the head dips after.
        let b_quick = look(&mut rn, 2.0, 6);
        let nod_quick = rn.pose().head_nod - nod_level;
        let b_down = look(&mut rn, 2.0, 60);
        let nod_down = rn.pose().head_nod - nod_level;
        assert!(b_down > b_level + 0.15, "lid lowers with a downward look: {b_level} -> {b_down}");
        assert!(b_quick > b_level + 0.6 * (b_down - b_level), "lid keeps up with the eye: {b_quick} vs {b_down}");
        assert!(nod_down > 0.8 && nod_quick < 0.5 * nod_down, "head answers late: {nod_quick} then {nod_down}");
        // Up: the upper lid lifts a touch.
        look(&mut rn, -1.5, 60);
        assert!(rn.face().wide > 0.12, "lid lifts looking up: {}", rn.face().wide);

        // Held look: a handful of tiny instant hops, never a drift off the lens.
        look(&mut rn, 0.0, 60);
        let mut prev = rn.face().micro;
        let (mut hops, mut max_abs) = (0, 0.0f32);
        for _ in 0..300 {
            look(&mut rn, 0.0, 1);
            let m = rn.face().micro;
            if (m[0] - prev[0]).abs() + (m[1] - prev[1]).abs() > 0.02 {
                hops += 1;
            }
            max_abs = max_abs.max(m[0].abs()).max(m[1].abs());
            prev = m;
        }
        assert!((6..=30).contains(&hops), "micro-saccades every ~0.4..1.3 s: {hops} in 10 s");
        assert!(max_abs > 0.05 && max_abs < 0.4, "tenths of a pixel: {max_abs}");
    }

    #[test]
    fn r3_blinks_wait_for_the_pause_and_never_cut_a_brow_flash() {
        let spans = [
            MouthSpan { start_ms: 0, end_ms: 1500, shape: "a", depth: 0.8 },
            MouthSpan { start_ms: 1500, end_ms: 1950, shape: "-", depth: 0.0 },
            MouthSpan { start_ms: 1950, end_ms: 3600, shape: "o", depth: 0.8 },
        ];
        for start in [300u64, 1300, 2600] {
            let mut rn = RustNukumi::new(assets().unwrap());
            let idle = LipInput { speaking: false, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
            for f in start - 30..start {
                rn.next_blink = f as f32 * DT + 8.0;
                let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            }
            // A regular blink falls due 0.3 s into a word.
            rn.next_blink = start as f32 * DT + 0.3;
            let mut first: Option<u32> = None;
            for i in 0..108u64 {
                let ms = (i * 1000 / 30) as u32;
                let lip = LipInput { speaking: true, level: 0.5, spans: &spans, t_ms: Some(ms), mood: NukumiMood::Calm };
                let before = rn.last_blink_t;
                let _ = rn.step(start + i, &lip, BOX_X, BOX_Y);
                if first.is_none() && rn.last_blink_t != before {
                    first = Some(ms);
                }
            }
            let ms = first.expect("she still blinks");
            assert!((1500..1950).contains(&ms), "blink lands in the phrase pause, not mid-word: {ms} ms");
        }

        // A brow flash is never cut by a blink; the blink follows right after.
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput { speaking: false, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
        for f in 270..300u64 {
            rn.next_blink = f as f32 * DT + 8.0;
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
        }
        rn.next_blink = 300.0 * DT + 0.05;
        rn.brow_flash(1.0);
        let mut first = None;
        for i in 0..60u64 {
            let before = rn.last_blink_t;
            let _ = rn.step(300 + i, &idle, BOX_X, BOX_Y);
            if first.is_none() && rn.last_blink_t != before {
                first = Some(i as f32 * DT);
            }
        }
        let s = first.expect("blink comes after the flash");
        assert!((0.48..0.75).contains(&s), "blink waits out the flash (envelope ends ~0.5 s): {s}");
    }

    #[test]
    fn eye_anatomy_blinks_dip_brows_lift_cheeks_roll_iris_wobble_on_stop_and_flutter_lashes() {
        let idle = LipInput {
            speaking: false,
            level: 0.0,
            spans: &[],
            t_ms: None,
            mood: NukumiMood::Calm,
        };
        // 1 + 2 + 5: A slow blink squeezes brows down & cheeks up, rolls the iris up (Bell's
        // phenomenon) so it descends on reopen, and excites two-band lash flutter with outer lag.
        let mut rn = RustNukumi::new(assets().unwrap());
        rn.next_blink = 5.0;
        let _ = rn.step(0, &idle, BOX_X, BOX_Y);
        let base_cheek = rn.face().cheek;
        rn.slow_blink_t = 0.0;
        let (mut max_sq, mut max_ck, mut min_bell_closed, mut reopen_bell) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut max_mid, mut max_out, mut diff_bands) = (0.0f32, 0.0f32, 0.0f32);
        let mut saw_closed = false;
        for f in 1..40u64 {
            let (_, _, blink) = rn.step(f, &idle, BOX_X, BOX_Y);
            let face = rn.face();
            max_sq = max_sq.max(face.blink_squeeze);
            max_ck = max_ck.max(face.cheek);
            if blink > 0.65 {
                saw_closed = true;
                min_bell_closed = min_bell_closed.min(face.bell_y);
            } else if saw_closed && reopen_bell == 0.0 {
                reopen_bell = face.bell_y;
            }
            max_mid = max_mid.max(face.lash_flutter[0].abs());
            max_out = max_out.max(face.lash_flutter[1].abs());
            diff_bands = diff_bands.max((face.lash_flutter[1] - face.lash_flutter[0]).abs());
        }
        assert!(max_sq > 0.85, "slow blink squeezes orbicularis: {max_sq}");
        assert!(max_ck > base_cheek + 0.15, "blink lifts cheeks: {base_cheek} -> {max_ck}");
        assert!(min_bell_closed < -0.5, "Bell's phenomenon rolls iris up while closed: {min_bell_closed}");
        assert!(reopen_bell < -0.15, "iris starts above and descends as lids reopen: {reopen_bell}");
        assert!(rn.face().bell_y.abs() < 0.08, "iris finishes descending: {}", rn.face().bell_y);
        assert!(max_mid > 0.15 && max_out > max_mid, "outer lash swings wider than mid: mid={max_mid} out={max_out}");
        assert!(diff_bands > 0.10, "mid and outer clumps move with distinct strength/phase: {diff_bands}");

        // 4: Sharp saccade stopping triggers a brief iris wobble that then damps to rest.
        let mut rn = RustNukumi::new(assets().unwrap());
        rn.next_blink = 5.0;
        rn.gaze_hold_until = 5.0;
        rn.gaze_to = [2.6, 0.0];
        let mut peak_wobble = 0.0f32;
        for f in 0..45u64 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            peak_wobble = peak_wobble.max(rn.face().wobble[0].abs());
        }
        assert!(peak_wobble > 0.08, "post-saccadic landing wobble should trigger: {peak_wobble}");
        assert!(rn.face().wobble[0].abs() < 0.03, "wobble damps cleanly: {}", rn.face().wobble[0]);

        // Pixel verification: blink_squeeze visibly moves brows, and lash_flutter visibly moves lashes
        // inside the eye band without leaking into brows or mouth.
        let draw_face = |face: NukumiFace| {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let rest = draw_face(NukumiFace { liner: 0.85, ..Default::default() });
        let sq = draw_face(NukumiFace { liner: 0.85, blink_squeeze: 1.0, ..Default::default() });
        let lash = draw_face(NukumiFace { liner: 0.85, lash_flutter: [0.6, 1.4], ..Default::default() });
        assert!(px_diff(&rest, &sq, BOX_X + 140, BOX_Y + 135, BOX_X + 280, BOX_Y + 162) > 40);
        assert!(px_diff(&rest, &lash, BOX_X + 136, BOX_Y + 166, BOX_X + 284, BOX_Y + 194) > 30);
        assert_eq!(px_diff(&rest, &lash, BOX_X + 140, BOX_Y + 135, BOX_X + 280, BOX_Y + 158), 0);
        assert_eq!(px_diff(&rest, &lash, BOX_X + 160, BOX_Y + 230, BOX_X + 260, BOX_Y + 280), 0);
    }

    #[test]
    fn true_smile_lifts_cheeks_and_lower_lids_and_keeps_eye_keys_morphable() {
        let draw_face = |face: NukumiFace| {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let mouth_only = draw_face(NukumiFace { smile: 0.9, ..Default::default() });
        let true_smile = draw_face(NukumiFace { smile: 0.9, cheek: 0.9, ..Default::default() });
        // Under the eyes (lower lid + 涙袋) and the mouth corners change ...
        assert!(px_diff(&mouth_only, &true_smile, BOX_X + 145, BOX_Y + 178, BOX_X + 275, BOX_Y + 200) > 40);
        // ... while brows, hair and everything below the chin stay exactly as they were.
        assert_eq!(px_diff(&mouth_only, &true_smile, BOX_X, BOX_Y, BOX_X + 420, BOX_Y + 162), 0);
        assert_eq!(px_diff(&mouth_only, &true_smile, BOX_X, BOX_Y + 300, BOX_X + 420, BOX_Y + 570), 0);
        assert_eq!(region_sum(&true_smile, 0, 0, BOX_X, HEIGHT as i32), 0);
        // The lower lid rises: less white sclera visible in the lower half of each eye.
        let white = |buf: &[u8], ex: i32| {
            let mut n = 0;
            for y in BOX_Y + 182..BOX_Y + 192 {
                for x in BOX_X + ex - 18..BOX_X + ex + 18 {
                    let o = ((y as usize) * WIDTH + x as usize) * 3;
                    if buf[o] > 235 && buf[o + 1] > 235 && buf[o + 2] > 228 {
                        n += 1;
                    }
                }
            }
            n
        };
        for ex in [170, 250] {
            assert!(white(&true_smile, ex) < white(&mouth_only, ex), "lower lid pushes up at eye {ex}");
        }
        // Every chord's face stays a vertex morph across the blink keys.
        let a = assets().unwrap();
        for c in [Chord::Joy, Chord::Surprise, Chord::Sorrow, Chord::Proud, Chord::WrySmile, Chord::Pondering] {
            let m = c.mix();
            let face = NukumiFace {
                smile: m.smile,
                cheek: m.cheek,
                trouble: m.trouble,
                smirk: m.smirk,
                wide: m.wide,
                downcast: m.down,
                think: m.think,
                ..Default::default()
            };
            let o = deform_eyes(a.eyes.get("open").unwrap(), &face, false);
            let h = deform_eyes(a.eyes.get("half").unwrap(), &face, false);
            assert!(compatible(&o, &h), "open/half stay morphable under {c:?}");
        }
    }

    #[test]
    fn chords_move_eyes_first_then_mouth_then_cheeks_and_head_and_let_go() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let mut f = 300u64;
        let mut run = |rn: &mut RustNukumi, frames: u64| {
            for _ in 0..frames {
                rn.next_blink = f as f32 * DT + 8.0;
                let lip = LipInput { speaking: true, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
                let _ = rn.step(f, &lip, BOX_X, BOX_Y);
                f += 1;
            }
        };
        run(&mut rn, 30);
        // 驚き: brows and eyes snap open before the lips finish parting.
        rn.set_chord(Chord::Surprise, 1.0);
        run(&mut rn, 3);
        assert!(rn.face().wide > 0.6, "eyes lead: {}", rn.face().wide);
        assert!(rn.chord_cur.gape < rn.chord_cur.wide, "lips follow: {:?}", rn.chord_cur);
        run(&mut rn, 30);
        assert!(rn.brow() > 0.8 && rn.chord_cur.gape > 0.9);
        assert!(rn.mouth_w[key_index("o")] > 0.3, "lips part into a small o: {:?}", rn.mouth_w);
        rn.set_chord(Chord::None, 0.0);
        run(&mut rn, 60);
        assert!(rn.face().wide < 0.03 && rn.chord_cur.gape < 0.02);

        // 本物の笑顔: the mouth smiles first, the cheeks rise after it, the head tilts last.
        let tilt0 = rn.chord_cur.tilt;
        rn.set_chord(Chord::Joy, 1.0);
        run(&mut rn, 5);
        assert!(rn.face().smile > rn.face().cheek + 0.1, "mouth before cheeks: {:?}", rn.face());
        assert!(rn.chord_cur.tilt - tilt0 < 0.5 * 0.010, "head answers late");
        run(&mut rn, 45);
        assert!(rn.face().smile > 0.85 && rn.face().cheek > 0.8, "full true smile: {:?}", rn.face());
        rn.set_chord(Chord::None, 0.0);
        run(&mut rn, 75);
        assert!(rn.face().smile < 0.05 && rn.face().cheek < 0.05, "lets go: {:?}", rn.face());

        // しんみり: eyes down, inner brows up, corners soften, the head bows a little.
        let nod0 = rn.pose().head_nod;
        rn.set_chord(Chord::Sorrow, 1.0);
        run(&mut rn, 75);
        assert!(rn.face().downcast > 0.9 && rn.face().trouble > 0.45, "{:?}", rn.face());
        assert!(rn.pose().head_nod > nod0 + 1.0, "bows: {nod0} -> {}", rn.pose().head_nod);
        // Strength scales the whole chord.
        rn.set_chord(Chord::Joy, 0.4);
        run(&mut rn, 75);
        assert!((0.3..0.45).contains(&rn.face().smile), "40% smile: {}", rn.face().smile);
        assert_eq!(rn.chord(), Chord::Joy);
    }

    #[test]
    fn myna_appraisal_matches_kokoro_mind_and_plays_four_different_faces() {
        // mind.mjs appraise: expected = count/seen, arousal = |won - expected|, valence = ±1.
        let sure_hit = Appraisal::from_counts(6, 8, true);
        let unsure_hit = Appraisal::from_counts(2, 8, true);
        let sure_miss = Appraisal::from_counts(6, 8, false);
        let unsure_miss = Appraisal::from_counts(2, 8, false);
        assert!((sure_hit.arousal() - 0.25).abs() < 1e-6 && sure_hit.valence() == 1.0);
        assert!((unsure_hit.arousal() - 0.75).abs() < 1e-6);
        assert!((sure_miss.arousal() - 0.75).abs() < 1e-6 && sure_miss.valence() == -1.0);
        assert!((unsure_miss.arousal() - 0.25).abs() < 1e-6);
        let get = |a: Appraisal, t: f32, c: Chord| {
            reaction_chords(a, t, Voicing::Spoken).iter().filter(|x| x.0 == c).map(|x| x.1).sum::<f32>()
        };
        // The jolt comes first and is bigger when the result was unexpected.
        assert!(get(unsure_hit, 0.1, Chord::Surprise) > 0.7 && get(unsure_hit, 0.1, Chord::Joy) < 0.05);
        assert!(get(sure_hit, 0.1, Chord::Surprise) < 0.3);
        // A beat later the feeling fills in and the jolt has faded.
        assert!(get(unsure_hit, 1.5, Chord::Joy) > 0.8 && get(unsure_hit, 1.5, Chord::Surprise) < 0.1);
        assert!(get(sure_hit, 1.5, Chord::Proud) > get(sure_hit, 1.5, Chord::Joy) * 0.9);
        assert!(get(sure_miss, 1.5, Chord::Sorrow) > get(sure_miss, 1.5, Chord::WrySmile));
        assert!(get(unsure_miss, 1.5, Chord::WrySmile) > get(unsure_miss, 1.5, Chord::Sorrow));
        // The afterglow lets go once the line is spoken.
        assert!(get(unsure_hit, 7.0, Chord::Joy) < 0.05);
        // Silence: waiting for a turn parts the lips a little; nothing is decided in advance.
        let at = |v: Voicing, t: f32, c: Chord| {
            reaction_chords(unsure_hit, t, v).iter().filter(|x| x.0 == c).map(|x| x.1).sum::<f32>()
        };
        assert!(at(Voicing::Pending, 0.2, Chord::Unsaid) == 0.0);
        assert!(at(Voicing::Pending, 1.0, Chord::Unsaid) > 0.7);
        assert!(at(Voicing::Spoken, 1.0, Chord::Unsaid) == 0.0);
        // A confirmed skip closes the mouth, swallows once, and the unsaid feeling lingers.
        let skip = Voicing::Skipped { at: 2.2 };
        assert!(at(skip, 2.0, Chord::Unsaid) > 0.7 && at(skip, 2.0, Chord::Swallow) == 0.0);
        assert!(at(skip, 2.6, Chord::Unsaid) == 0.0 && at(skip, 2.6, Chord::Swallow) > 0.6);
        assert!(at(skip, 4.5, Chord::Joy) > 0.8, "kept inside, it stays on the face");
        assert!(at(skip, 4.5, Chord::Joy) > at(Voicing::Spoken, 4.5, Chord::Joy) + 0.3);
        // Blends add up per part but stay inside one chord's range.
        let mut rn = RustNukumi::new(assets().unwrap());
        rn.set_chords(&[(Chord::Surprise, 0.7), (Chord::Joy, 0.6), (Chord::Unsaid, 1.0)]);
        assert_eq!(rn.chord(), Chord::Unsaid);
        assert!(rn.chord_to.wide > 0.7 && rn.chord_to.smile > 0.5 && rn.chord_to.gape <= 1.0);
        assert!(rn.kira_t > -1.0, "a joyful blend twinkles too");
    }

    #[test]
    fn line_acting_follows_kokoro_contrast_timing_and_mood() {
        // Kokoro (yamato-akina.mjs readContrast): only licensed stems move; others stay untouched.
        assert_eq!(kokoro_beat("デキタカ", "。"), Some(Chord::Ask));
        assert_eq!(kokoro_beat("ドウナルカヲ", "、"), Some(Chord::Carry));
        assert_eq!(kokoro_beat("デキタ", "。"), Some(Chord::Settle));
        assert_eq!(kokoro_beat("ドウデスカ", ""), Some(Chord::Ask));
        assert_eq!(kokoro_beat("ナニガデキタラカンセイカヲ", "、"), Some(Chord::Carry));
        assert_eq!(kokoro_beat("スイカ", "。"), None);
        assert_eq!(kokoro_beat("ヤンカ", "。"), None);
        assert_eq!(kokoro_beat("デキタカ", "？"), None);
        assert_eq!(kokoro_beat("カオ", "、"), None);

        // Two-clause line: clause 1 ends before clause 2 starts, clause 2 ends at the last mouth span.
        let starts = vec![0, 100, 200, 300, 400, 500, 900, 1000, 1100];
        let mouth = vec![
            MouthSpan { start_ms: 0, end_ms: 580, shape: "o", depth: 1.0 },
            MouthSpan { start_ms: 580, end_ms: 900, shape: "-", depth: 0.0 },
            MouthSpan { start_ms: 900, end_ms: 1220, shape: "a", depth: 1.0 },
        ];
        let beats = plan_line_beats("どうなるかを、できた。", &starts, &mouth, 1400);
        assert_eq!(
            beats,
            vec![
                LineBeat { at_ms: 580, chord: Chord::Carry },
                LineBeat { at_ms: 1220, chord: Chord::Settle },
            ]
        );

        // Beat envelope ramps in just before the boundary, holds for half a beat, then eases off.
        assert_eq!(beat_chord(&beats, 100).1, 0.0);
        let pre = beat_chord(&beats, 500);
        assert!(pre.0 == Chord::Carry && pre.1 > 0.2 && pre.1 < 1.0, "{pre:?}");
        assert_eq!(beat_chord(&beats, 600), (Chord::Carry, 1.0));
        assert_eq!(beat_chord(&beats, 1300), (Chord::Settle, 1.0));
        assert!(beat_chord(&beats, 1900).1 < 0.5);
        assert_eq!(beat_chord(&beats, 2200).1, 0.0);

        // Mood chords lift bright/trouble/focus lines and leave calm/sleepy lines alone.
        assert_eq!(mood_chord(NukumiMood::Smile).0, Chord::Joy);
        assert_eq!(mood_chord(NukumiMood::Trouble).0, Chord::WrySmile);
        assert_eq!(mood_chord(NukumiMood::Focus).0, Chord::Pondering);
        assert_eq!(mood_chord(NukumiMood::Calm), (Chord::None, 0.0));
        assert_eq!(mood_chord(NukumiMood::Sleepy), (Chord::None, 0.0));
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_chord_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_chord_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cases = [
            ("none", Chord::None),
            ("joy", Chord::Joy),
            ("surprise", Chord::Surprise),
            ("sorrow", Chord::Sorrow),
            ("proud", Chord::Proud),
            ("wry", Chord::WrySmile),
            ("ponder", Chord::Pondering),
        ];
        for (tag, c) in cases {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_chord(c, 1.0);
            let lip = LipInput { speaking: false, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
            let mut buf = vec![0u8; FRAME_BYTES];
            for f in 300..375u64 {
                rn.gaze_to = [0.0, 0.0]; // hold the lens so only the chord differs
                rn.gaze_hold_until = f as f32 * DT + 1.0;
                for px in buf.chunks_mut(3) {
                    px.copy_from_slice(&[34, 38, 52]);
                }
                rn.next_blink = f as f32 * DT + 8.0; // keep the sheet free of random blinks
                rn.step_and_draw(&mut buf, BOX_X, BOX_Y, f, &lip);
            }
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("chord_{tag}.ppm")), out).unwrap();
        }
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_eye_acting_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_eye_acting_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cases: [(&str, EyeActing, bool); 5] = [
            ("rest", EyeActing::default(), false),
            ("wide", EyeActing { wide: 1.0, ..Default::default() }, false),
            ("down", EyeActing { down: 1.0, ..Default::default() }, false),
            ("think", EyeActing { think: 1.0, ..Default::default() }, false),
            ("flash", EyeActing::default(), true),
        ];
        for (tag, e, flash) in cases {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_eye_acting(e);
            let lip = LipInput { speaking: true, level: 0.0, spans: &[], t_ms: None, mood: NukumiMood::Calm };
            let frames = 60u64;
            let mut buf = vec![0u8; FRAME_BYTES];
            for f in 0..frames {
                if flash && f == frames - 5 {
                    rn.brow_flash(1.0);
                }
                for px in buf.chunks_mut(3) {
                    px.copy_from_slice(&[34, 38, 52]);
                }
                rn.next_blink = 1e9; // keep the sheet free of random blinks
                rn.step_and_draw(&mut buf, BOX_X, BOX_Y, f, &lip);
            }
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("eye_{tag}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn utterance_lifecycle_holds_camera_nods_at_end_and_reacts_to_moods() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans = vec![MouthSpan {
            start_ms: 0,
            end_ms: 600,
            shape: "a",
            depth: 0.9,
        }];
        // Start of an utterance: 見つめ返し — she opens the line holding the lens (no darting).
        for f in 0..5u64 {
            let lip = LipInput {
                speaking: true,
                level: 0.55,
                spans: &spans,
                t_ms: Some((f * 33) as u32),
                mood: NukumiMood::Smile,
            };
            let _ = rn.step(f, &lip, BOX_X, BOX_Y);
        }
        let g = rn.face().gaze;
        assert!(g[0].abs() < 0.5 && g[1].abs() < 0.5, "opens holding the camera: {g:?}");
        assert!(rn.look_back_until > 1.0, "holds the look ~1.2 s: {}", rn.look_back_until);
        assert!(rn.face().wet > 0.15, "eyes start to moisten: {}", rn.face().wet);
        assert!(rn.face().smile > 0.4, "smile mood blends in: {}", rn.face().smile);

        // End of utterance: triggers polite downward neck-pivoted nod and warm after-smile.
        let _ = rn.step(
            6,
            &LipInput {
                speaking: false,
                ..Default::default()
            },
            BOX_X,
            BOX_Y,
        );
        let nod_end = rn.pose().head_nod;
        for f in 7..=12u64 {
            let _ = rn.step(
                f,
                &LipInput {
                    speaking: false,
                    ..Default::default()
                },
                BOX_X,
                BOX_Y,
            );
        }
        let nod_mid = rn.pose().head_nod;
        assert!(
            nod_mid > nod_end + 1.2,
            "nod dips head downwards ({nod_end:.2} -> {nod_mid:.2})"
        );

        // Trouble mood (BEEP) smoothly brings in 八の字 trouble brows and suppresses smile.
        for f in 13..31u64 {
            let _ = rn.step(
                f,
                &LipInput {
                    speaking: true,
                    level: 0.4,
                    mood: NukumiMood::Trouble,
                    ..Default::default()
                },
                BOX_X,
                BOX_Y,
            );
        }
        assert!(rn.face().trouble > 0.75, "trouble weight: {}", rn.face().trouble);
        assert!(rn.face().smile < 0.15, "trouble clears smile: {}", rn.face().smile);
    }

    #[test]
    fn nagashime_lowers_lids_eyes_lead_head_follows_then_looks_back_with_slow_blink() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        let mut saw_side = false;
        let mut lead_checked = false;
        let mut max_side_lid = 0.0f32;
        let mut looked_back_wet = false;
        let mut slow_run = 0u32;
        let mut longest_closed_run = 0u32;
        let mut prev_gx = 0.0f32;
        for f in 0..30 * 120u64 {
            let (_, _, blink) = rn.step(f, &idle, BOX_X, BOX_Y);
            let gx = rn.face().gaze[0];
            if rn.nagashime_until > f as f32 * DT {
                saw_side = true;
                // Eyes lead: when the iris first passes 1.6 px sideways, the neck has barely begun.
                if !lead_checked && gx.abs() > 1.6 && prev_gx.abs() <= 1.6 {
                    assert!(
                        rn.gaze_tilt_lag.abs() < 0.6 * gx.abs(),
                        "head follows late (lag {:.2} vs gaze {gx:.2})",
                        rn.gaze_tilt_lag
                    );
                    lead_checked = true;
                }
                if rn.sultry > 0.85 {
                    max_side_lid = max_side_lid.max(rn.lid_bias);
                }
            }
            if saw_side && rn.look_back_until > f as f32 * DT && gx.abs() < 0.4 && rn.face().wet > 0.8 {
                looked_back_wet = true;
            }
            if rn.slow_blink_t >= 0.0 && blink > 0.3 {
                slow_run += 1;
                longest_closed_run = longest_closed_run.max(slow_run);
            } else {
                slow_run = 0;
            }
            prev_gx = gx;
        }
        assert!(saw_side, "she gives a 流し目 within two idle minutes");
        assert!(lead_checked, "eye-lead moment was observed");
        assert!(
            (0.22..=0.34).contains(&max_side_lid),
            "half-lowered lids in the side glance: {max_side_lid:.2}"
        );
        assert!(looked_back_wet, "returns to the lens (見つめ返し) with moist eyes");
        assert!(
            longest_closed_run >= 7,
            "slow blink stays shut-ish for >= 0.23 s (got {longest_closed_run} frames)"
        );
    }

    #[test]
    fn evening_liner_and_wet_catchlights_touch_only_the_eyes() {
        let a = assets().unwrap();
        let draw_face = |face: NukumiFace| {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let base = draw_face(NukumiFace::default());
        let liner = draw_face(NukumiFace {
            liner: 1.0,
            ..Default::default()
        });
        let wet = draw_face(NukumiFace {
            wet: 1.0,
            shimmer: 1.1,
            ..Default::default()
        });
        let wet2 = draw_face(NukumiFace {
            wet: 1.0,
            shimmer: 2.9,
            ..Default::default()
        });
        // Liner: lash line + outer-corner wings (both temples).
        assert!(px_diff(&base, &liner, BOX_X + 138, BOX_Y + 166, BOX_X + 168, BOX_Y + 190) > 25);
        assert!(px_diff(&base, &liner, BOX_X + 252, BOX_Y + 166, BOX_X + 282, BOX_Y + 190) > 25);
        // Wet: catchlights / lower-iris sheen move inside the iris; shimmer phase changes them slowly.
        assert!(px_diff(&base, &wet, BOX_X + 158, BOX_Y + 170, BOX_X + 262, BOX_Y + 192) > 6);
        assert!(px_diff(&wet, &wet2, BOX_X + 158, BOX_Y + 170, BOX_X + 262, BOX_Y + 192) > 0);
        // Nothing outside the eye band changes (mouth, brows' top, body).
        for img in [&liner, &wet] {
            assert_eq!(px_diff(&base, img, BOX_X, BOX_Y + 200, BOX_X + 420, BOX_Y + 570), 0);
            assert_eq!(px_diff(&base, img, BOX_X, BOX_Y, BOX_X + 420, BOX_Y + 140), 0);
        }
    }

    fn region_centroid(buf: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> (f64, f64) {
        let mut wx = 0.0f64;
        let mut wy = 0.0f64;
        let mut wsum = 0.0f64;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y as usize) * WIDTH + (x as usize)) * 3;
                let lum = buf[i] as f64 + buf[i + 1] as f64 + buf[i + 2] as f64;
                if lum > 1.0 {
                    wx += (x as f64 + 0.5) * lum;
                    wy += (y as f64 + 0.5) * lum;
                    wsum += lum;
                }
            }
        }
        (wx / wsum.max(1.0), wy / wsum.max(1.0))
    }

    #[test]
    fn sway_glides_subpixel_smoothly_at_mc_scale_with_grounded_waist() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let (bx, by) = crate::layout::mc_park();
        let scale = crate::layout::MC_SCALE;
        let mc_w = (SPRITE_W as f32 * scale).round() as i32;
        let mc_h = (SPRITE_H as f32 * scale).round() as i32;
        let spans = vec![
            MouthSpan { start_ms: 0, end_ms: 900, shape: "a", depth: 0.85 },
            MouthSpan { start_ms: 900, end_ms: 1260, shape: "-", depth: 0.0 },
            MouthSpan { start_ms: 1260, end_ms: 2400, shape: "o", depth: 0.8 },
            MouthSpan { start_ms: 2400, end_ms: 2740, shape: "-", depth: 0.0 },
            MouthSpan { start_ms: 2740, end_ms: 5200, shape: "e", depth: 0.9 },
        ];

        let mut head_xs = Vec::with_capacity(150);
        let mut head_ys = Vec::with_capacity(150);
        let mut hem_xs = Vec::with_capacity(150);
        let mut buf = vec![0u8; FRAME_BYTES];
        for f in 0..150u64 {
            buf.fill(0);
            let lip = LipInput {
                speaking: true,
                level: 0.45 + 0.2 * ((f as f32) * 0.27).sin(),
                spans: &spans,
                t_ms: Some((f * 33) as u32),
                mood: NukumiMood::Calm,
            };
            let (ox, oy, _blink) = rn.step(f, &lip, bx, by);
            // Fix blink=0 so centroid measures pure postural sway/tilt/breath without eyelid sweeps.
            rn.draw_ex(&mut buf, ox, oy, scale, 0.0, 0.0, false, Some(crate::layout::mc_clip()));
            let (hx, hy) = region_centroid(&buf, bx - 8, by + 16, bx + mc_w + 8, by + 155);
            let (wx, _) = region_centroid(&buf, bx - 8, by + mc_h - 22, bx + mc_w + 8, by + mc_h);
            head_xs.push(hx);
            head_ys.push(hy);
            hem_xs.push(wx);
        }

        let mut moving_frames = 0usize;
        let mut max_step = 0.0f64;
        for i in 1..head_xs.len() {
            let dx = (head_xs[i] - head_xs[i - 1]).abs();
            let dy = (head_ys[i] - head_ys[i - 1]).abs();
            let step = (dx * dx + dy * dy).sqrt();
            if step > 0.0015 {
                moving_frames += 1;
            }
            max_step = max_step.max(step);
        }
        let head_span = head_xs.iter().copied().fold(f64::MIN, f64::max)
            - head_xs.iter().copied().fold(f64::MAX, f64::min);
        let hem_span = hem_xs.iter().copied().fold(f64::MIN, f64::max)
            - hem_xs.iter().copied().fold(f64::MAX, f64::min);

        assert!(
            moving_frames > 125,
            "subpixel sway updates smoothly almost every frame instead of freezing and snapping ({moving_frames}/149)"
        );
        assert!(
            max_step < 0.35,
            "no 1-pixel staircase snap on any single frame (max_step={max_step:.4} px)"
        );
        assert!(
            head_span > 0.8 && head_span > hem_span * 6.0,
            "head sways organically ({head_span:.3} px) while waist hem stays planted ({hem_span:.4} px)"
        );
    }

    #[test]
    fn neck_tilt_and_nod_move_head_cleanly_without_shifting_lower_torso() {
        let render_pose = |pose: NukumiPose| {
            let mut rn = RustNukumi::new(assets().unwrap());
            rn.label_off = true;
            rn.set_pose(pose);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let base = render_pose(NukumiPose::default());
        let tilted = render_pose(NukumiPose {
            head_tilt: 0.030,
            ..Default::default()
        });
        let nodded = render_pose(NukumiPose {
            head_nod: 3.8,
            ..Default::default()
        });

        // Head moves clearly, while lower torso & folded hands (y > BOX_Y + 370) stay completely untouched.
        assert!(px_diff(&base, &tilted, BOX_X + 40, BOX_Y + 10, BOX_X + 380, BOX_Y + 315) > 2_000);
        assert_eq!(px_diff(&base, &tilted, BOX_X, BOX_Y + 370, BOX_X + 420, BOX_Y + 570), 0);
        assert!(px_diff(&base, &nodded, BOX_X + 40, BOX_Y + 10, BOX_X + 380, BOX_Y + 315) > 2_000);
        assert_eq!(px_diff(&base, &nodded, BOX_X, BOX_Y + 370, BOX_X + 420, BOX_Y + 570), 0);
    }

    #[test]
    fn jaw_drops_chin_smoothly_on_open_vowels_without_moving_headset_mic_hair_or_torso() {
        // EMA Japanese vowel jaw-drop order (Kawahara, Erickson & Suemitsu 2017): a > e > o > i > u > n/rest.
        assert!(key_jaw("a") > key_jaw("e"));
        assert!(key_jaw("e") > key_jaw("o"));
        assert!(key_jaw("o") > key_jaw("i"));
        assert!(key_jaw("i") > key_jaw("u"));
        assert!(key_jaw("u") > key_jaw("n"));
        assert_eq!(key_jaw("n"), 0.0);
        assert_eq!(key_jaw("-"), 0.0);

        let a = assets().unwrap();
        let draw = |jaw_drop: f32, scale: f32, ox: i32, oy: i32| {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.mouth_w = [0.0; MOUTH_KEYS.len()];
            rn.mouth_w[key_index("a")] = 1.0;
            rn.open = TALK_OPEN_MAX;
            rn.set_pose(NukumiPose {
                jaw_drop,
                ..Default::default()
            });
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_ex(&mut buf, ox, oy, scale, 0.0, 0.0, false, None);
            buf
        };

        // Measure subpixel y of the chin bottom contour (bright face skin -> darker neck shadow).
        let chin_edge_y = |buf: &[u8], x0: i32, x1: i32, y0: i32, y1: i32| -> f64 {
            let row_luma = |y: i32| -> f64 {
                let mut sum = 0.0;
                for x in x0..x1 {
                    let i = ((y as usize) * WIDTH + (x as usize)) * 3;
                    sum += 0.299 * buf[i] as f64 + 0.587 * buf[i + 1] as f64 + 0.114 * buf[i + 2] as f64;
                }
                sum / (x1 - x0).max(1) as f64
            };
            let mut wy = 0.0;
            let mut w = 0.0;
            for y in (y0 + 1)..(y1 - 1) {
                let drop = (row_luma(y - 1) - row_luma(y + 1)).max(0.0);
                wy += y as f64 * drop;
                w += drop;
            }
            wy / w.max(1e-6)
        };

        let still = draw(0.0, 1.0, BOX_X, BOX_Y);
        let dropped = draw(3.0, 1.0, BOX_X, BOX_Y);
        let chin_diff = px_diff(&still, &dropped, BOX_X + 180, BOX_Y + 286, BOX_X + 240, BOX_Y + 322);
        assert!(chin_diff > 150, "chin/jaw shadow moves visibly ({chin_diff} px)");
        let y0 = chin_edge_y(&still, BOX_X + 202, BOX_X + 218, BOX_Y + 292, BOX_Y + 314);
        let y1 = chin_edge_y(&dropped, BOX_X + 202, BOX_X + 218, BOX_Y + 292, BOX_Y + 314);
        assert!(y1 > y0 + 1.5, "chin edge moves downward ({y0:.3} -> {y1:.3})");

        // Strictly untouched: headset mic tip, eyes/nose above y=270, outer side hair, lower torso.
        assert_eq!(px_diff(&still, &dropped, BOX_X + 242, BOX_Y + 255, BOX_X + 260, BOX_Y + 269), 0, "headset mic tip untouched");
        assert_eq!(px_diff(&still, &dropped, BOX_X, BOX_Y, BOX_X + 420, BOX_Y + 270), 0, "eyes and nose untouched");
        assert_eq!(px_diff(&still, &dropped, BOX_X, BOX_Y, BOX_X + 130, BOX_Y + 570), 0, "left outer hair untouched");
        assert_eq!(px_diff(&still, &dropped, BOX_X + 290, BOX_Y, BOX_X + 420, BOX_Y + 570), 0, "right outer hair untouched");
        assert_eq!(px_diff(&still, &dropped, BOX_X, BOX_Y + 370, BOX_X + 420, BOX_Y + 570), 0, "lower torso untouched");

        // MC_SCALE (0.52, mip2 path) also drops the chin smoothly downward.
        let (mx, my) = crate::layout::mc_park();
        let sc = crate::layout::MC_SCALE;
        let mc_still = draw(0.0, sc, mx, my);
        let mc_drop = draw(3.0, sc, mx, my);
        let cx0 = mx + (180.0 * sc).floor() as i32;
        let cx1 = mx + (240.0 * sc).ceil() as i32;
        let cy0 = my + (286.0 * sc).floor() as i32;
        let cy1 = my + (322.0 * sc).ceil() as i32;
        assert!(px_diff(&mc_still, &mc_drop, cx0, cy0, cx1, cy1) > 40, "mip2 chin moves");
        let ex0 = mx + (202.0 * sc).floor() as i32;
        let ex1 = mx + (218.0 * sc).ceil() as i32;
        let ey0 = my + (292.0 * sc).floor() as i32;
        let ey1 = my + (314.0 * sc).ceil() as i32;
        let my0 = chin_edge_y(&mc_still, ex0, ex1, ey0, ey1);
        let my1 = chin_edge_y(&mc_drop, ex0, ex1, ey0, ey1);
        assert!(my1 > my0 + 0.7, "mip2 chin edge moves down ({my0:.3} -> {my1:.3})");
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_jaw_drop_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_jaw_drop_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = assets().unwrap();
        for (tag, key, open, jaw) in [
            ("rest", "-", 1.0f32, 0.0f32),
            ("a_still", "a", TALK_OPEN_MAX, 0.0),
            ("a_jaw", "a", TALK_OPEN_MAX, key_jaw("a") * TALK_OPEN_MAX),
            ("e_jaw", "e", TALK_OPEN_MAX, key_jaw("e") * TALK_OPEN_MAX),
            ("o_jaw", "o", TALK_OPEN_MAX, key_jaw("o") * TALK_OPEN_MAX),
            ("u_jaw", "u", TALK_OPEN_MAX, key_jaw("u") * TALK_OPEN_MAX),
        ] {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.mouth_w = [0.0; MOUTH_KEYS.len()];
            rn.mouth_w[key_index(key)] = 1.0;
            rn.open = open;
            rn.set_pose(NukumiPose { jaw_drop: jaw, ..Default::default() });
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) { px.copy_from_slice(&[34, 38, 52]); }
            rn.draw_ex(&mut buf, BOX_X, BOX_Y, 1.0, 0.0, 0.0, false, None);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("jaw_{tag}.ppm")), out).unwrap();
        }
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_expression_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_expression_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let a = load_look(&assets_dir, "itsumo").unwrap_or_else(|| assets().unwrap());
        let cases: [(&str, &str, f32, f32, NukumiFace); 6] = [
            ("expr_0_calm", "-", 0.0, 0.0, NukumiFace::default()),
            (
                "expr_1_smile",
                "-",
                0.10,
                0.22,
                NukumiFace {
                    smile: 0.90,
                    kira: 0.48,
                    ..Default::default()
                },
            ),
            (
                "expr_2_smile_talk",
                "e",
                0.08,
                0.35,
                NukumiFace {
                    smile: 0.85,
                    gaze: [-1.8, 0.0],
                    ..Default::default()
                },
            ),
            (
                "expr_3_trouble",
                "-",
                0.08,
                0.0,
                NukumiFace {
                    trouble: 0.92,
                    gaze: [-2.2, 0.3],
                    ..Default::default()
                },
            ),
            (
                "expr_4_focus",
                "o",
                0.0,
                0.0,
                NukumiFace {
                    focus: 0.90,
                    ..Default::default()
                },
            ),
            (
                "expr_5_script",
                "-",
                0.24,
                0.0,
                NukumiFace {
                    gaze: [-0.4, 2.0],
                    ..Default::default()
                },
            ),
        ];
        for (name, key, blink, brow, face) in cases {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[36, 40, 52]);
            }
            rn.draw_key(&mut buf, BOX_X, BOX_Y, key, blink, brow);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_sway_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_sway_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = assets().unwrap();

        let poses: [(&str, &str, NukumiFace, NukumiPose); 5] = [
            ("sway_0_neutral", "-", NukumiFace::default(), NukumiPose::default()),
            (
                "sway_1_stage_glance",
                "a",
                NukumiFace {
                    gaze: [-2.2, 0.1],
                    smile: 0.45,
                    ..Default::default()
                },
                NukumiPose {
                    body_lean: -0.013,
                    head_tilt: -0.026,
                    breath_lift: 1.4,
                    ..Default::default()
                },
            ),
            (
                "sway_2_warm_tilt",
                "e",
                NukumiFace {
                    smile: 0.85,
                    ..Default::default()
                },
                NukumiPose {
                    body_lean: 0.012,
                    head_tilt: 0.028,
                    breath_lift: 2.1,
                    ..Default::default()
                },
            ),
            (
                "sway_3_inhale_poise",
                "o",
                NukumiFace::default(),
                NukumiPose {
                    body_lean: 0.005,
                    head_tilt: -0.014,
                    breath_lift: 2.8,
                    ..Default::default()
                },
            ),
            (
                "sway_4_polite_nod",
                "-",
                NukumiFace {
                    smile: 0.55,
                    ..Default::default()
                },
                NukumiPose {
                    body_lean: -0.004,
                    head_tilt: 0.010,
                    breath_lift: -0.6,
                    head_nod: 4.0,
                    ..Default::default()
                },
            ),
        ];

        for (name, key, face, pose) in poses {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            rn.set_pose(pose);
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            let (bx, by) = crate::layout::mc_park();
            rn.draw_key(&mut buf, BOX_X, BOX_Y, key, 0.0, 0.0);
            // Also draw MC_SCALE=0.52 version on the left half of the test canvas for direct 0.52x check!
            rn.draw_ex(&mut buf, bx - 640, by, crate::layout::MC_SCALE, 0.0, 0.0, false, None);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_gaze_allure_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_gaze_allure_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let a = load_look(&assets_dir, "itsumo").unwrap_or_else(|| assets().unwrap());
        let eve = |gaze: [f32; 2], wet: f32, shimmer: f32| NukumiFace {
            gaze,
            liner: 0.85,
            wet,
            shimmer,
            ..Default::default()
        };
        let cases: [(&str, f32, NukumiFace, NukumiPose); 5] = [
            ("allure_0_before", 0.0, NukumiFace::default(), NukumiPose::default()),
            ("allure_1_hold", 0.0, eve([0.0, 0.1], 1.0, 0.8), NukumiPose::default()),
            (
                "allure_2_nagashime",
                0.30,
                eve([-2.7, 0.35], 0.95, 2.0),
                NukumiPose {
                    head_tilt: -0.006,
                    ..Default::default()
                },
            ),
            (
                "allure_3_lookback",
                0.06,
                eve([-0.3, 0.15], 1.0, 3.1),
                NukumiPose {
                    head_tilt: -0.013,
                    ..Default::default()
                },
            ),
            ("allure_4_slowblink", 0.78, eve([0.0, 0.1], 1.0, 4.0), NukumiPose::default()),
        ];
        for (name, blink, face, pose) in cases {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            rn.set_pose(pose);
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            let (bx, by) = crate::layout::mc_park();
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", blink, 0.0);
            rn.draw_ex(&mut buf, bx - 640, by, crate::layout::MC_SCALE, blink, 0.0, false, None);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn rim_light_hugs_the_silhouette_edges_and_leaves_the_interior_alone() {
        let a = assets().unwrap();
        let (w, h) = (a.under.w, a.under.h);
        let rim_at = |x: usize, y: usize| {
            let i = (y * w + x) * 3;
            [a.rim_add[i], a.rim_add[i + 1], a.rim_add[i + 2]]
        };
        // Deep interior (face centre, chest) receives no rim light.
        assert_eq!(rim_at(210, 210), [0, 0, 0]);
        assert_eq!(rim_at(210, 470), [0, 0, 0]);
        // Rightmost opaque pixel of the head row is lit warm amber (key from the upper right).
        let y = 200;
        let xr = (0..w).rev().find(|&x| a.base_premul[(y * w + x) * 4 + 3] > 200).unwrap();
        let r = rim_at(xr, y);
        assert!(r[0] > 40 && r[0] > r[2], "warm right rim {r:?} at x={xr}");
        // Leftmost edge gets the rose kicker.
        let xl = (0..w).find(|&x| a.base_premul[(y * w + x) * 4 + 3] > 200).unwrap();
        let l = rim_at(xl, y);
        assert!(l[0] > 25 && l[2] > l[1], "rose left rim {l:?} at x={xl}");
        // Premultiplied colour never exceeds alpha (no fringe glow outside her).
        for px in a.base_premul.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
        let lit = a.rim_add.chunks_exact(3).filter(|c| c[0] > 0).count();
        assert!(lit > 1500 && lit < w * h / 8, "rim is an outline, not a wash ({lit} px)");
        assert!(a.sheen_rect.3 <= SHEEN_MAX_Y && a.sheen_rect.0 < a.sheen_rect.2);
    }

    #[test]
    fn hair_sheen_is_rare_slow_and_stays_on_the_hair_outline() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        let mut prev = 0.0f32;
        let mut sweeps = 0;
        let mut peak = 0.0f32;
        let mut mid: Option<(f32, f32)> = None;
        for f in 0..30 * 90u64 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            let amp = rn.sheen.0;
            assert!((amp - prev).abs() < 0.06, "sheen eases, never flashes ({prev:.3} -> {amp:.3})");
            if prev <= 0.0 && amp > 0.0 {
                sweeps += 1;
            }
            if amp > peak {
                peak = amp;
                mid = Some(rn.sheen);
            }
            prev = amp;
        }
        assert!((2..=4).contains(&sweeps), "rare sweeps in 90 s: {sweeps}");
        assert!(peak > 0.9);
        let a = assets().unwrap();
        let draw = |sheen: (f32, f32)| {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.sheen = sheen;
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            buf
        };
        let off = draw((0.0, 0.0));
        let on = draw(mid.unwrap());
        let changed = px_diff(&off, &on, BOX_X, BOX_Y, BOX_X + 420, BOX_Y + 570);
        assert!(changed > 150, "sheen visibly lights the hair edge ({changed} px)");
        assert_eq!(
            px_diff(&off, &on, 0, BOX_Y + SHEEN_MAX_Y as i32 + 2, WIDTH as i32, HEIGHT as i32),
            0,
            "sheen stays above the shoulders"
        );
        // After a sweep the scratch is fully restored.
        let again = draw((0.0, 0.0));
        assert_eq!(px_diff(&off, &again, 0, 0, WIDTH as i32, HEIGHT as i32), 0);
    }

    #[test]
    fn back_glow_lights_around_her_but_never_leaves_her_box() {
        let a = assets().unwrap();
        let mut rn = RustNukumi::new(Arc::clone(&a));
        rn.label_off = true;
        let bg = [26u8, 30, 42];
        let mut buf = vec![0u8; FRAME_BYTES];
        for px in buf.chunks_mut(3) {
            px.copy_from_slice(&bg);
        }
        rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
        let at = |x: i32, y: i32| {
            let d = ((y as usize) * WIDTH + x as usize) * 3;
            [buf[d], buf[d + 1], buf[d + 2]]
        };
        // Beside her head (transparent sprite area) the backdrop is warmed.
        let y = BOX_Y + 230;
        let xr = (0..420i32)
            .rev()
            .find(|&x| a.base_premul[((230 * 420 + x) * 4 + 3) as usize] > 0)
            .unwrap();
        let p = at(BOX_X + xr + 14, y);
        assert!(p[0] > bg[0] + 6 && p[0] > p[2].saturating_sub(10), "warm glow {p:?}");
        // Nothing outside her 420x570 box (column guard, top guard) changes.
        for (x, y) in [(842, 400), (BOX_X - 1, 300), (BOX_X + 421, 400), (1100, BOX_Y - 4)] {
            if (0..WIDTH as i32).contains(&x) {
                assert_eq!(at(x, y), bg, "outside box at ({x},{y})");
            }
        }
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_light_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_light_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let face = NukumiFace {
            liner: 0.85,
            wet: 1.0,
            shimmer: 0.8,
            ..Default::default()
        };
        let cases: [(&str, &str, (f32, f32)); 5] = [
            ("light_1_itsumo", "itsumo", (0.0, 0.0)),
            ("light_2_sheen_a", "itsumo", (1.0, 150.0)),
            ("light_3_sheen_b", "itsumo", (0.9, 300.0)),
            ("light_4_gingham", "gingham", (0.0, 0.0)),
            ("light_5_look7", "", (0.0, 0.0)),
        ];
        let keys: Vec<&str> = crate::nukumi_outfit::looks().iter().map(|l| l.key).collect();
        for (name, key, sheen) in cases {
            let key = if key.is_empty() { keys.get(7).copied().unwrap_or("itsumo") } else { key };
            let a = load_look(&assets_dir, key).unwrap_or_else(|| assets().unwrap());
            let mut rn = RustNukumi::new(a);
            rn.label_off = true;
            rn.set_face(face);
            rn.sheen = sheen;
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            let (bx, by) = crate::layout::mc_park();
            rn.draw_key(&mut buf, BOX_X, BOX_Y, "-", 0.0, 0.0);
            rn.draw_ex(&mut buf, bx - 640, by, crate::layout::MC_SCALE, 0.0, 0.0, false, None);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn smirk_is_one_sided_and_gloss_touches_only_the_lips() {
        let a = assets().unwrap();
        let draw = |face: NukumiFace, key: &str| {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            rn.draw_key(&mut buf, BOX_X, BOX_Y, key, 0.0, 0.0);
            buf
        };
        let base = draw(NukumiFace::default(), "-");
        let smirk = draw(
            NukumiFace {
                smirk: 1.0,
                ..Default::default()
            },
            "-",
        );
        // Screen-right corner (x 214..234) moves much more than the left one (186..206).
        let right = px_diff(&base, &smirk, BOX_X + 214, BOX_Y + 244, BOX_X + 236, BOX_Y + 268);
        let left = px_diff(&base, &smirk, BOX_X + 184, BOX_Y + 244, BOX_X + 206, BOX_Y + 268);
        assert!(right > 12 && right > 2 * left, "one-sided smirk (right {right}, left {left})");
        for key in ["-", "a"] {
            let plain = draw(NukumiFace::default(), key);
            let glossy = draw(
                NukumiFace {
                    gloss: 1.0,
                    ..Default::default()
                },
                key,
            );
            let lips = px_diff(&plain, &glossy, BOX_X + 180, BOX_Y + 240, BOX_X + 240, BOX_Y + 295);
            assert!(lips > 25, "gloss / rouge visible on '{key}' ({lips} px)");
            let total = px_diff(&plain, &glossy, 0, 0, WIDTH as i32, HEIGHT as i32);
            assert_eq!(total, lips, "gloss stays on the lips for '{key}'");
        }
    }

    #[test]
    fn lips_close_unhurriedly_after_a_line_and_smirk_only_between_lines() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans = vec![MouthSpan {
            start_ms: 0,
            end_ms: 2000,
            shape: "a",
            depth: 1.0,
        }];
        let mut f = 0u64;
        let mut saw_smirk = false;
        for line in 0..12 {
            for i in 0..30u32 {
                let lip = LipInput {
                    speaking: true,
                    level: 0.6,
                    spans: &spans,
                    t_ms: Some(i * 33),
                    mood: NukumiMood::Calm,
                };
                let _ = rn.step(f, &lip, BOX_X, BOX_Y);
                f += 1;
            }
            assert!(rn.face().smirk < 0.05, "no smirk while talking: {}", rn.face().smirk);
            assert!(rn.mouth_w[0] < 0.1, "mouth open mid-line");
            let idle = LipInput::default();
            for k in 0..75 {
                let _ = rn.step(f, &idle, BOX_X, BOX_Y);
                f += 1;
                if line == 0 && k == 1 {
                    assert!(rn.mouth_w[0] < 0.45, "余韻: lips still parted after 66 ms ({})", rn.mouth_w[0]);
                }
                if rn.face().smirk > 0.6 {
                    saw_smirk = true;
                }
            }
            assert!(rn.mouth_w[0] > 0.95, "lips settle closed");
        }
        assert!(saw_smirk, "a knowing smirk shows between some lines");
    }

    /// `RUST_NUKUMI_DUMP=/dir cargo test --release dump_nukumi_mouth_sheet -- --ignored`
    #[test]
    #[ignore]
    fn dump_nukumi_mouth_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let a = load_look(&assets_dir, "itsumo").unwrap_or_else(|| assets().unwrap());
        let eve = NukumiFace {
            liner: 0.85,
            wet: 0.9,
            shimmer: 0.8,
            gloss: 0.8,
            ..Default::default()
        };
        let cases: [(&str, &str, f32, NukumiFace); 5] = [
            ("mouth_0_before", "-", 0.0, NukumiFace::default()),
            (
                "mouth_1_warm",
                "-",
                0.0,
                NukumiFace {
                    smile: 0.6,
                    ..eve
                },
            ),
            (
                "mouth_2_smirk",
                "-",
                0.0,
                NukumiFace {
                    smirk: 0.8,
                    ..eve
                },
            ),
            (
                "mouth_3_nagashime_smirk",
                "-",
                0.30,
                NukumiFace {
                    smirk: 0.7,
                    gaze: [-2.7, 0.35],
                    ..eve
                },
            ),
            ("mouth_4_talk_gloss", "a", 0.0, eve),
        ];
        for (name, key, blink, face) in cases {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_face(face);
            let mut buf = vec![0u8; FRAME_BYTES];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            let (bx, by) = crate::layout::mc_park();
            rn.draw_key(&mut buf, BOX_X, BOX_Y, key, blink, 0.0);
            let mut me = RustNukumi::new(Arc::clone(&a));
            me.label_off = true;
            me.set_face(face);
            me.mouth_w = [0.0; MOUTH_KEYS.len()];
            me.mouth_w[key_index(key)] = 1.0;
            me.draw_ex(&mut buf, bx - 640, by, crate::layout::MC_SCALE, blink, 0.0, false, None);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn head_poses_are_few_deep_and_slow() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        let mut tilts = Vec::new();
        for f in 0..30 * 60u64 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            tilts.push(rn.pose().head_tilt);
        }
        let max_step = tilts.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        let lo = tilts.iter().copied().fold(f32::MAX, f32::min);
        let hi = tilts.iter().copied().fold(f32::MIN, f32::max);
        // Direction changes of the tilt (ignoring sub-0.002 rad wobble): a handful per minute, not constant swaying.
        let mut turns = 0;
        let mut dir = 0i32;
        let mut anchor = tilts[0];
        for &v in &tilts {
            let d = v - anchor;
            if d.abs() > 0.002 {
                let nd = d.signum() as i32;
                if dir != 0 && nd != dir {
                    turns += 1;
                }
                dir = nd;
                anchor = v;
            }
        }
        assert!(max_step < 0.0016, "slow: max per-frame tilt change {max_step:.5} rad");
        assert!(hi - lo > 0.025, "deep: tilt range {:.4} rad", hi - lo);
        assert!(turns <= 30, "few deliberate poses per minute (turns={turns})");
    }

    #[test]
    fn parting_glance_looks_back_smirks_and_blinks_slowly_as_she_leaves() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        let mut f = 0u64;
        for _ in 0..90 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            f += 1;
        }
        // She is glancing aside when the popup starts to slide out.
        rn.gaze_to = [-2.6, 0.3];
        rn.gaze_hold_until = f as f32 * DT + 5.0;
        for _ in 0..20 {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            f += 1;
        }
        assert!(rn.face().gaze[0] < -1.8);
        rn.set_leaving(true);
        let mut slow_blink_seen = false;
        let mut max_smirk = 0.0f32;
        for k in 0..27 {
            let (_, _, blink) = rn.step(f, &idle, BOX_X, BOX_Y);
            f += 1;
            if rn.slow_blink_t >= 0.0 && blink > 0.9 {
                slow_blink_seen = true;
            }
            max_smirk = max_smirk.max(rn.face().smirk);
            if k == 12 {
                assert!(rn.face().gaze[0].abs() < 0.6, "eyes back on the lens: {:?}", rn.face().gaze);
            }
        }
        assert!(slow_blink_seen, "one slow blink on the way out");
        assert!(max_smirk > 0.45, "knowing half-smile as she leaves ({max_smirk:.2})");
        // Only once per exit.
        let before = rn.parting;
        let _ = rn.step(f, &idle, BOX_X, BOX_Y);
        assert!(rn.parting <= before);
    }

    #[test]
    fn stray_strand_hangs_on_her_right_cheek_only_and_vanishes_when_tucked() {
        let a = assets().unwrap();
        let draw = |loose: f32, swing: f32| {
            let mut rn = RustNukumi::new(Arc::clone(&a));
            rn.label_off = true;
            rn.set_strand(loose, swing);
            let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
            rn.draw(&mut buf, BOX_X, BOX_Y, 0.0, 0.0);
            buf
        };
        let tucked = draw(0.0, 0.0);
        let hang = draw(1.0, 0.0);
        let swung = draw(1.0, 4.0);
        // Hanging: a visible strand on the cheek, and nothing changes outside the strand's area.
        let (sx0, sy0, sx1, sy1) = (BOX_X + 110, BOX_Y + 138, BOX_X + 160, BOX_Y + 270);
        let inside = px_diff(&tucked, &hang, sx0, sy0, sx1, sy1);
        let all = px_diff(&tucked, &hang, 0, 0, WIDTH as i32, HEIGHT as i32);
        assert!(inside > 120, "strand visible on the cheek ({inside} px)");
        assert_eq!(all, inside, "strand stays on her right cheek");
        // It is darker than the skin it crosses (hair over skin), at the mid cheek.
        let lum_at = |b: &[u8], x: i32| {
            let i = (((BOX_Y + 200) as usize) * WIDTH + (BOX_X + x) as usize) * 3;
            b[i] as u32 + b[i + 1] as u32 + b[i + 2] as u32
        };
        let dark = (130..=145).any(|x| lum_at(&hang, x) + 60 < lum_at(&tucked, x));
        assert!(dark, "hair darker than skin at the cheek");
        // Swing moves the tip, not the root.
        let tip = px_diff(&hang, &swung, sx0, BOX_Y + 230, sx1, sy1);
        let root = px_diff(&hang, &swung, sx0, sy0, sx1, BOX_Y + 160);
        assert!(tip > 20 && root < tip / 4, "tip {tip} vs root {root}");
    }

    #[test]
    fn strand_is_tucked_back_only_between_lines_with_a_slow_toss_and_slips_loose_later() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let idle = LipInput::default();
        let talk = LipInput {
            speaking: true,
            level: 0.4,
            ..Default::default()
        };
        let mut f = 0u64;
        // Talking straight through the first tuck window: it stays loose.
        for _ in 0..(30 * 25) {
            let _ = rn.step(f, &talk, BOX_X, BOX_Y);
            f += 1;
            assert_eq!(rn.strand_loose, 1.0, "never tucked mid-line");
        }
        // Silence: she tucks it within a few seconds, unhurried, with a head toss and a lowered glance.
        let mut moving = 0;
        let mut max_step = 0.0f32;
        let mut prev = rn.strand_loose;
        let mut max_toss = 0.0f32;
        let mut low_glance = false;
        for _ in 0..(30 * 6) {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            f += 1;
            let l = rn.strand_loose;
            if l > 0.03 && l < 0.97 {
                moving += 1;
            }
            max_step = max_step.max((l - prev).abs());
            prev = l;
            max_toss = max_toss.max(rn.toss_tilt);
            if rn.strand_state == StrandState::Tucking && rn.face().gaze[1] > 0.4 {
                low_glance = true;
            }
        }
        assert_eq!(rn.strand_state, StrandState::Tucked);
        assert!(moving >= 18, "unhurried tuck ({moving} frames)");
        assert!(max_step < 0.12, "no snapping ({max_step:.3}/frame)");
        assert!(max_toss > 0.02, "head toss ({max_toss:.3})");
        assert!(low_glance, "eyes drop aside while she tucks it");
        // Lines with end nods: some time later it slips loose again and settles hanging.
        let mut fell = false;
        let mut max_swing_step = 0.0f32;
        let mut prev_swing = rn.strand_swing;
        for k in 0..(30 * 120) {
            let lip = if (k / 90) % 2 == 0 { &talk } else { &idle };
            let _ = rn.step(f, lip, BOX_X, BOX_Y);
            f += 1;
            max_swing_step = max_swing_step.max((rn.strand_swing - prev_swing).abs());
            prev_swing = rn.strand_swing;
            if rn.strand_state == StrandState::Falling {
                fell = true;
            }
        }
        assert!(fell, "slips loose again within two minutes");
        assert!(max_swing_step < 1.0, "the strand never whips ({max_swing_step:.2} px/frame)");
    }

    #[test]
    #[ignore]
    fn dump_nukumi_strand_sheet() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let a = load_look(&assets_dir, "itsumo").unwrap_or_else(|| assets().unwrap());
        let eve = NukumiFace {
            liner: 0.85,
            wet: 0.8,
            shimmer: 0.8,
            gloss: 0.8,
            ..Default::default()
        };
        // (name, loose, swing, head tilt, blink, face)
        let cases: [(&str, f32, f32, f32, f32, NukumiFace); 6] = [
            ("strand_0_tucked", 0.0, 0.0, 0.0, 0.0, eve),
            ("strand_1_hanging", 1.0, 0.0, 0.0, 0.0, eve),
            ("strand_2_swing_l", 1.0, -4.0, -0.012, 0.0, eve),
            ("strand_3_swing_r", 1.0, 4.0, 0.012, 0.0, eve),
            (
                "strand_4_tossing",
                0.45,
                2.5,
                0.024,
                0.30,
                NukumiFace {
                    gaze: [-1.7, 0.85],
                    smirk: 0.4,
                    ..eve
                },
            ),
            (
                "strand_5_nagashime",
                1.0,
                0.0,
                -0.01,
                0.30,
                NukumiFace {
                    gaze: [-2.7, 0.35],
                    smirk: 0.75,
                    wet: 1.0,
                    ..eve
                },
            ),
        ];
        for (name, loose, swing, tilt, blink, face) in cases {
            let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            for (x, y, s) in [(BOX_X, BOX_Y, 1.0f32), {
                let (bx, by) = crate::layout::mc_park();
                (bx - 640, by, crate::layout::MC_SCALE)
            }] {
                let mut rn = RustNukumi::new(Arc::clone(&a));
                rn.label_off = true;
                rn.set_face(face);
                rn.set_strand(loose, swing);
                rn.set_pose(NukumiPose {
                    head_tilt: tilt,
                    ..Default::default()
                });
                rn.draw_ex(&mut buf, x, y, s, blink, 0.0, false, None);
            }
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    fn wardrobe_looks() -> Vec<(String, Arc<Assets>)> {
        let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let txt = std::fs::read_to_string(assets_dir.join("looks.txt")).unwrap_or_default();
        txt.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let key = l.split('\t').next()?.to_string();
                load_look(&assets_dir, &key).map(|a| (key, a))
            })
            .collect()
    }

    #[test]
    fn strand_fits_each_look_hair_coloured_and_off_under_masks_veils_and_headgear() {
        let looks = wardrobe_looks();
        if looks.len() < 20 {
            return; // wardrobe not checked out; the compiled-in gingham is covered elsewhere
        }
        let skin = [255.0, 230.0, 214.0];
        let mut on = 0;
        let mut auto_off = Vec::new();
        for (key, a) in &looks {
            let (_, auto_ok) = strand_fit(&a.base_premul, &a.over_premul, a.under.w, a.under.h);
            if !auto_ok {
                auto_off.push(key.as_str());
            }
            if STRAND_OFF_LOOKS.contains(&key.as_str()) {
                assert!(!a.strand_ok, "{key}: listed as no-strand");
                continue;
            }
            if a.strand_ok {
                on += 1;
                assert!(hair_like(a.strand_rgb), "{key}: strand colour {:?} is not hair-like", a.strand_rgb);
                assert!(
                    colour_dist(a.strand_rgb, skin) > 90.0,
                    "{key}: strand colour {:?} too close to skin (reads as a scar)",
                    a.strand_rgb
                );
                // Root must sit inside hair (never floating on bare forehead skin, even on wanlen).
                // A yellow-gold hair ornament (e.g. ginga_lady tiara, G-B > 40) sits over hair, not skin.
                let (rx, ry) = (STRAND_HANG[0][0].round() as usize, STRAND_HANG[0][1].round() as usize);
                if let Some(p) = straight_px(&a.base_premul, a.under.w, a.under.h, rx, ry) {
                    let is_gold_ornament = p[1] - p[2] > 40.0;
                    assert!(
                        colour_dist([p[0], p[1], p[2]], skin) > 48.0 || is_gold_ornament,
                        "{key}: strand root ({rx},{ry}) sits on bare skin {:?}",
                        p
                    );
                }
                if key == "wrestling" {
                    assert!(
                        a.strand_rgb[0] > 120.0,
                        "wrestling should pick auburn bangs, not black earguard: {:?}",
                        a.strand_rgb
                    );
                }
            }
        }
        for key in ["abaya", "luchador", "sparring"] {
            assert!(auto_off.contains(&key), "{key} should be caught without the list: {auto_off:?}");
        }
        eprintln!("strand on {on}/{}, auto off: {auto_off:?}", looks.len());
        assert!(on >= 100, "most looks keep their strand ({on}/{}; auto off: {auto_off:?})", looks.len());
        // Off looks draw nothing and never toss the head for it.
        let (_, luchador) = looks.iter().find(|(k, _)| k == "luchador").unwrap();
        let mut rn = RustNukumi::new(Arc::clone(luchador));
        let idle = LipInput::default();
        for f in 0..(30 * 40) {
            let _ = rn.step(f, &idle, BOX_X, BOX_Y);
            assert_eq!(rn.strand_loose, 0.0);
            assert_eq!(rn.toss_tilt, 0.0);
        }
    }

    #[test]
    #[ignore]
    fn dump_nukumi_strand_looks() {
        let Some(dir) = std::env::var_os("RUST_NUKUMI_DUMP") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (n, (key, a)) in wardrobe_looks().into_iter().enumerate() {
            let mut rn = RustNukumi::new(a);
            rn.label_off = true;
            rn.set_strand(1.0, 0.0);
            let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
            for px in buf.chunks_mut(3) {
                px.copy_from_slice(&[26, 30, 42]);
            }
            rn.draw(&mut buf, BOX_X, BOX_Y, 0.0, 0.0);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{:03}_{key}.ppm", n + 1)), out).unwrap();
        }
    }
}
