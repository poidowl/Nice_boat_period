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

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use crate::kuda::MouthSpan;
use crate::nukumi_outfit::{self, NukumiPaths, OutfitCursor};
use crate::stage::{HEIGHT, WIDTH};

static WARDROBE_PATHS: Mutex<Option<NukumiPaths>> = Mutex::new(None);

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
        if let Some(a) = parse_assets(&layers, &part_txt) {
            return Some(Arc::new(a));
        }
    }
    if key == "gingham" {
        return parse_assets(LAYERS_TXT, PARTS_TXT).map(Arc::new);
    }
    None
}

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
    pub under: Layer,
    pub over: Layer,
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
                    "mouth" => mouth.insert(key, shape),
                    _ => None,
                };
            }
            _ => return None,
        }
    }
    Some((eyes, mouth))
}

fn parse_assets(layers: &str, parts: &str) -> Option<Assets> {
    let (under, over) = parse_layers(layers)?;
    let (eyes, mouth) = parse_parts(parts)?;
    for k in ["open", "half", "closed", "open_up", "half_up", "closed_up"] {
        eyes.get(k)?;
    }
    for k in MOUTH_KEYS {
        mouth.get(k)?;
    }
    Some(Assets {
        under,
        over,
        eyes,
        mouth,
    })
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

/// Squashes the shape vertically around its anchor (mouth opening by loudness).
fn scale_y(shape: &Shape, sy: f32) -> Shape {
    let ay = shape.anchor[1];
    let f = |p: &Vec<Vec<[f32; 2]>>| -> Vec<Vec<[f32; 2]>> {
        p.iter()
            .map(|q| q.iter().map(|v| [v[0], ay + (v[1] - ay) * sy]).collect())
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
                        [g[0], ay + (g[1] - ay) * sy, g[2], ay + (g[3] - ay) * sy],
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

fn blit_layer(buf: &mut [u8], layer: &Layer, ox: i32, oy: i32) {
    for y in 0..layer.h {
        let fy = oy + y as i32;
        if fy < 0 || fy >= HEIGHT as i32 {
            continue;
        }
        let (s0, s1) = layer.spans[y];
        for x in s0 as usize..s1 as usize {
            let fx = ox + x as i32;
            if fx < 0 || fx >= WIDTH as i32 {
                continue;
            }
            let s = (y * layer.w + x) * 4;
            let a = layer.rgba[s + 3] as u32;
            if a == 0 {
                continue;
            }
            let d = ((fy as usize) * WIDTH + fx as usize) * 3;
            if a == 255 {
                buf[d..d + 3].copy_from_slice(&layer.rgba[s..s + 3]);
            } else {
                for c in 0..3 {
                    let v = layer.rgba[s + c] as u32 * a + buf[d + c] as u32 * (255 - a);
                    buf[d + c] = ((v + 127) / 255) as u8;
                }
            }
        }
    }
}

fn blit_patch(buf: &mut [u8], p: &Patch, ox: i32, oy: i32) {
    for y in 0..p.h {
        let fy = oy + p.y0 + y as i32;
        if fy < 0 || fy >= HEIGHT as i32 {
            continue;
        }
        for x in 0..p.w {
            let fx = ox + p.x0 + x as i32;
            if fx < 0 || fx >= WIDTH as i32 {
                continue;
            }
            let s = p.px[y * p.w + x];
            if s[3] <= 0.002 {
                continue;
            }
            let d = ((fy as usize) * WIDTH + fx as usize) * 3;
            let k = 1.0 - s[3].min(1.0);
            for c in 0..3 {
                buf[d + c] = (s[c] + buf[d + c] as f32 * k).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}


fn blit_layer_scaled(buf: &mut [u8], layer: &Layer, ox: i32, oy: i32, scale: f32, clip: Option<(i32, i32)>) {
    if (scale - 1.0).abs() < 0.001 && clip.is_none() {
        blit_layer(buf, layer, ox, oy);
        return;
    }
    let dw = (layer.w as f32 * scale).round() as i32;
    let dh = (layer.h as f32 * scale).round() as i32;
    let (cx0, cx1) = clip.unwrap_or((0, WIDTH as i32));
    for dy in 0..dh {
        let fy = oy + dy;
        if fy < 0 || fy >= HEIGHT as i32 { continue; }
        let sy = ((dy as f32 + 0.5) / scale).floor() as usize;
        if sy >= layer.h { continue; }
        let (s0, s1) = layer.spans[sy];
        let x0 = ((s0 as f32) * scale).floor() as i32;
        let x1 = ((s1 as f32) * scale).ceil() as i32;
        for dx in x0.max(0)..x1.min(dw) {
            let fx = ox + dx;
            if fx < cx0 || fx >= cx1 || fx < 0 || fx >= WIDTH as i32 { continue; }
            let sx = ((dx as f32 + 0.5) / scale).floor() as usize;
            if sx < s0 as usize || sx >= s1 as usize || sx >= layer.w { continue; }
            let s = (sy * layer.w + sx) * 4;
            let a = layer.rgba[s + 3] as u32;
            if a == 0 { continue; }
            let d = ((fy as usize) * WIDTH + fx as usize) * 3;
            if a == 255 {
                buf[d..d + 3].copy_from_slice(&layer.rgba[s..s + 3]);
            } else {
                for c in 0..3 {
                    let v = layer.rgba[s + c] as u32 * a + buf[d + c] as u32 * (255 - a);
                    buf[d + c] = ((v + 127) / 255) as u8;
                }
            }
        }
    }
}

fn blit_patch_scaled(buf: &mut [u8], p: &Patch, ox: i32, oy: i32, scale: f32, clip: Option<(i32, i32)>) {
    if (scale - 1.0).abs() < 0.001 && clip.is_none() {
        blit_patch(buf, p, ox, oy);
        return;
    }
    let dw = (p.w as f32 * scale).round() as i32;
    let dh = (p.h as f32 * scale).round() as i32;
    let (cx0, cx1) = clip.unwrap_or((0, WIDTH as i32));
    let oy2 = oy + (p.y0 as f32 * scale).round() as i32;
    let ox2 = ox + (p.x0 as f32 * scale).round() as i32;
    for dy in 0..dh {
        let fy = oy2 + dy;
        if fy < 0 || fy >= HEIGHT as i32 { continue; }
        let sy = ((dy as f32 + 0.5) / scale).floor() as usize;
        if sy >= p.h { continue; }
        for dx in 0..dw {
            let fx = ox2 + dx;
            if fx < cx0 || fx >= cx1 || fx < 0 || fx >= WIDTH as i32 { continue; }
            let sx = ((dx as f32 + 0.5) / scale).floor() as usize;
            if sx >= p.w { continue; }
            let s = p.px[sy * p.w + sx];
            if s[3] <= 0.002 { continue; }
            let d = ((fy as usize) * WIDTH + fx as usize) * 3;
            let k = 1.0 - s[3].min(1.0);
            for c in 0..3 {
                buf[d + c] = (s[c] + buf[d + c] as f32 * k).round().clamp(0.0, 255.0) as u8;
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
}

impl NukumiFace {
    fn is_neutral(&self) -> bool {
        self.gaze[0].abs() < 0.02
            && self.gaze[1].abs() < 0.02
            && self.smile < 0.01
            && self.trouble < 0.01
            && self.focus < 0.01
            && !(0.001..0.999).contains(&self.kira)
    }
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
    label_off: bool,
    mouth_w: [f32; MOUTH_KEYS.len()],
    open: f32,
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
    face: NukumiFace,
    rng: u32,
}

const DT: f32 = 1.0 / 30.0;
const LIP_AHEAD_MS: u32 = 45;

fn key_index(k: &str) -> usize {
    MOUTH_KEYS.iter().position(|m| *m == k).unwrap_or(0)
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

fn lift_lower_sclera(polys: &[Vec<[f32; 2]>], smile: f32) -> Vec<Vec<[f32; 2]>> {
    if smile <= 0.01 {
        return polys.to_vec();
    }
    polys
        .iter()
        .map(|p| {
            p.iter()
                .map(|&[x, y]| {
                    if y > 181.8 {
                        let ex = if x < 210.0 { 170.0 } else { 250.0 };
                        let arch = (1.0 - ((x - ex) / 21.0).powi(2)).max(0.0);
                        [x, y - 3.1 * smile * arch]
                    } else {
                        [x, y]
                    }
                })
                .collect()
        })
        .collect()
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
            face.gaze[0].clamp(-3.4, 3.4),
            face.gaze[1].clamp(-1.6, 2.4),
        )
    };
    let mut saves: Vec<usize> = Vec::new();
    let mut clip_depth = 0usize;
    let mut ops = Vec::with_capacity(shape.ops.len() + 1);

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
                    lift_lower_sclera(polys, face.smile)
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
                                    let dx = inward * (1.5 * face.trouble + 1.6 * face.focus) * t_in;
                                    let dy = face.trouble * (-4.2 * t_in - 0.6 * t_mid + 4.8 * t_out)
                                        + face.focus * (3.6 * t_in + 0.7 * t_mid - 1.5 * t_out)
                                        + face.smile * (-1.4 * t_mid - 0.3 * t_in + 1.1 * t_out);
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
                        polys: lift_lower_sclera(polys, face.smile),
                    });
                } else if !is_closed && clip_depth == 1 && save_depth == 1 {
                    // Iris, rim, pupil, lower crescent, catchlights, sparkle (excludes save_depth==2 lid shadow).
                    let next_polys = polys
                        .iter()
                        .map(|p| p.iter().map(|&[x, y]| [x + gx, y + gy]).collect())
                        .collect();
                    ops.push(Op::Fill {
                        evenodd: *evenodd,
                        paint: shift_paint(paint, gx, gy),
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
                } else if clip_depth == 0 && save_depth == 0 && (face.smile > 0.01 || face.trouble > 0.01) {
                    // Upper-lid skin mask and lash line: keep mask ceiling (y < 166) anchored.
                    let next_polys = polys
                        .iter()
                        .map(|p| {
                            p.iter()
                                .map(|&[x, y]| {
                                    if y < 166.0 {
                                        [x, y]
                                    } else {
                                        let t_out =
                                            (((x - 210.0).abs() - 18.4) / 43.2).clamp(0.0, 1.0);
                                        let dy = face.smile * (0.45 + 1.55 * t_out * t_out)
                                            + face.trouble * (2.0 * t_out - 0.5 * (1.0 - t_out));
                                        [x, y + dy]
                                    }
                                })
                                .collect()
                        })
                        .collect();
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

    Shape {
        anchor: shape.anchor,
        ops,
    }
}

/// Gently curves mouth corners up for `smile` and down/inward for `trouble`.
fn deform_mouth(shape: &Shape, face: &NukumiFace) -> Shape {
    if face.smile <= 0.01 && face.trouble <= 0.01 {
        return shape.clone();
    }
    let ax = shape.anchor[0];
    let curve = 2.6 * face.smile - 2.1 * face.trouble;
    let spread = 1.0 + 0.055 * face.smile - 0.035 * face.trouble;
    let warp = |polys: &[Vec<[f32; 2]>]| -> Vec<Vec<[f32; 2]>> {
        polys
            .iter()
            .map(|p| {
                p.iter()
                    .map(|&[x, y]| {
                        let dx = x - ax;
                        let u = (dx.abs() / 17.6).min(1.3);
                        [ax + dx * spread, y - curve * u * u]
                    })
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
            } => Op::Fill {
                evenodd: *evenodd,
                paint: paint.clone(),
                polys: warp(polys),
            },
            Op::Clip { evenodd, polys } => Op::Clip {
                evenodd: *evenodd,
                polys: warp(polys),
            },
            other => other.clone(),
        })
        .collect();
    Shape {
        anchor: shape.anchor,
        ops,
    }
}

/// Soft radial cheek warmth layered between `under` and `over` while smiling (two compact patches).
fn blit_cheek_warmth(
    buf: &mut [u8],
    smile: f32,
    ox: i32,
    oy: i32,
    scale: f32,
    clip: Option<(i32, i32)>,
) {
    if smile <= 0.06 {
        return;
    }
    let a = (0.115 * smile).clamp(0.0, 0.14);
    let cy = 229.0 - 2.6 * smile;
    let r = 21.0f32;
    for cx in [154.0f32, 266.0] {
        let poly: Vec<[f32; 2]> = (0..18)
            .map(|i| {
                let ang = i as f32 * std::f32::consts::TAU / 18.0;
                [cx + ang.cos() * r, cy + ang.sin() * (r * 0.55)]
            })
            .collect();
        let s = Shape {
            anchor: [cx, cy],
            ops: vec![Op::Fill {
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
            }],
        };
        if let Some(p) = render_mix(&s, &s, 0.0) {
            blit_patch_scaled(buf, &p, ox, oy, scale, clip);
        }
    }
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
            label_off,
            mouth_w,
            open: 1.0,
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
            face: NukumiFace::default(),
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

    pub fn look(&self) -> nukumi_outfit::Look {
        self.outfit
            .as_ref()
            .map(|c| c.look())
            .unwrap_or(nukumi_outfit::Look {
                key: "gingham",
                name: "ギンガムチェック",
                name_en: "Gingham",
            })
    }

    /// When a new on-air script starts, advance the outfit (one step, wrap) and swap
    /// the baked layer reference. No extra work on subsequent frames.
    pub fn note_script(&mut self, script_id: &str) {
        let Some(cur) = self.outfit.as_mut() else {
            return;
        };
        if cur.note_script(script_id) {
            if let Some(a) = load_look(&cur.paths.assets_dir, cur.key()) {
                self.assets = a;
            }
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Target mouth key and opening depth for this frame, like Canvasぬくみ's `shapeInfo` +
    /// `blendTarget`: the mouth leads the sound by 45 ms and starts into the next shape 60 ms early.
    fn mouth_target(&self, lip: &LipInput<'_>) -> ([f32; MOUTH_KEYS.len()], f32) {
        let mut w = [0.0; MOUTH_KEYS.len()];
        if let (true, Some(t0)) = (lip.speaking, lip.t_ms) {
            if !lip.spans.is_empty() {
                let t = t0 + LIP_AHEAD_MS;
                let i = lip.spans.iter().rposition(|s| s.start_ms <= t);
                let cur = i.map(|i| &lip.spans[i]);
                match cur {
                    Some(s) if t < s.end_ms + 120 => {
                        let next = lip.spans.get(i.unwrap() + 1);
                        let until = next
                            .map(|n| n.start_ms.saturating_sub(t))
                            .unwrap_or(u32::MAX);
                        let mix = if until < 60 {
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
                        w[key_index(s.shape)] += 1.0 - mix;
                        let mut depth = s.depth * (1.0 - mix);
                        if let Some(n) = next {
                            w[key_index(n.shape)] += mix;
                            depth += n.depth * mix;
                        }
                        let amp = 0.8 + 0.35 * (self.level * 1.4).min(1.0);
                        return (w, (depth * sus * amp).clamp(0.2, 1.15));
                    }
                    _ => {
                        w[0] = 1.0;
                        return (w, 1.0);
                    }
                }
            }
        }
        if lip.speaking && lip.level > 0.08 {
            // No timeline: the volume opens an あ mouth, like the old square mouth.
            w[key_index("a")] = 1.0;
            return (w, (0.25 + lip.level).min(1.0));
        }
        w[0] = 1.0;
        (w, 1.0)
    }

    /// Advances mouth, blink, brow, gaze and facial expressions (30 fps).
    /// Returns the breath/sway/nod origin and the blink amount.
    /// Does not draw, so a hidden MC can keep lip-sync without a blit (T-45).
    pub fn step(&mut self, frame_idx: u64, lip: &LipInput<'_>, x: i32, y: i32) -> (i32, i32, f32) {
        self.level += (lip.level - self.level) * 0.35;
        if lip.speaking {
            self.avg_level += (self.level - self.avg_level) * 0.04;
        }
        let (target, depth) = self.mouth_target(lip);
        // Open fast (30 ms), close slower (65 ms), as in Canvasぬくみ.
        let opening = target[0] < self.mouth_w[0];
        let k = 1.0 - (-DT / if opening { 0.030 } else { 0.065 }).exp();
        for (w, t) in self.mouth_w.iter_mut().zip(target) {
            *w += (t - *w) * k;
        }
        self.open += (depth - self.open) * (1.0 - (-DT / 0.045f32).exp());

        let t = frame_idx as f32 * DT;
        if self.gaze_hold_until > t + 20.0 || self.gaze_hold_until + 20.0 < t {
            self.gaze_hold_until = t;
        }

        // Utterance start -> brief cue-card glance; utterance end -> polite nod, warm smile, occasional double-blink & twinkle.
        if lip.speaking && !self.was_speaking {
            self.pause_seen_ms = None;
            if lip.mood != NukumiMood::Focus {
                self.gaze_to = [-0.35, 1.75];
                self.gaze_hold_until = t + 0.36;
            } else {
                self.gaze_to = [0.0, 0.0];
                self.gaze_hold_until = t + 0.9;
            }
        } else if !lip.speaking && self.was_speaking {
            self.nod_t = 0.0;
            self.gaze_to = [0.0, 0.0];
            self.gaze_hold_until = t + 1.1;
            if lip.mood != NukumiMood::Trouble {
                self.after_smile = 0.45;
            }
            if self.rand() < 0.55 {
                self.blink2_t = -0.16;
            }
            if self.kira_t < 0.0 && self.rand() < 0.35 && lip.mood != NukumiMood::Trouble {
                self.kira_t = -0.12;
            }
        }
        self.was_speaking = lip.speaking;

        // Mid-utterance gaze: camera by default, occasional brief script check on a pause or leftward glance at Mac & PC.
        if lip.speaking {
            if let Some(t_ms) = lip.t_ms {
                if let Some(sp) = lip
                    .spans
                    .iter()
                    .rfind(|s| s.start_ms <= t_ms && t_ms < s.end_ms)
                {
                    if sp.shape == "-"
                        && sp.end_ms.saturating_sub(sp.start_ms) >= 220
                        && self.pause_seen_ms != Some(sp.start_ms)
                    {
                        self.pause_seen_ms = Some(sp.start_ms);
                        if lip.mood != NukumiMood::Focus && self.rand() < 0.5 {
                            self.gaze_to = if self.rand() < 0.55 {
                                [-0.3, 1.45] // quick glance down at cue card
                            } else {
                                [-2.3, 0.12] // quick glance left towards stage / comedians
                            };
                            self.gaze_hold_until = t + 0.34;
                        }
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
            self.gaze_to = if lip.mood == NukumiMood::Focus || r < 0.68 {
                [0.0, 0.0]
            } else if r < 0.86 {
                [-1.8, 0.1] // listening glance towards centre/stage
            } else {
                [-0.25, 1.1] // brief script check
            };
            self.gaze_hold_until = t + 1.6 + 2.0 * self.rand();
        }

        let drift_scale = if lip.mood == NukumiMood::Focus { 0.3 } else { 1.0 };
        let gx_target = self.gaze_to[0] + 0.22 * drift_scale * (t * 0.43).sin();
        let gy_target = self.gaze_to[1] + 0.14 * drift_scale * (t * 0.31).cos();
        let kg = 1.0 - (-DT * 9.0).exp();
        self.face.gaze[0] += (gx_target - self.face.gaze[0]) * kg;
        self.face.gaze[1] += (gy_target - self.face.gaze[1]) * kg;

        // Blink: one 0.14 s lid sweep every 2.5..5.5 s (slightly steadier in Focus), plus post-line double-blink.
        if self.blink_t < 0.0 && t >= self.next_blink {
            self.blink_t = 0.0;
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

        // Lid bias: drops slightly when looking down at cue card or in Sleepy mood.
        let script_look = (self.face.gaze[1] - 0.6).max(0.0) * 0.08;
        let lid_to = match lip.mood {
            NukumiMood::Sleepy => 0.30,
            _ => script_look,
        };
        self.lid_bias += (lid_to - self.lid_bias) * (1.0 - (-DT * 6.0).exp());
        blink = blink.max(b2).max(self.lid_bias).clamp(0.0, 1.0);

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
        let brow_to = accent.max(loud).max(mood_brow).clamp(0.0, 1.0);
        self.brow += (brow_to - self.brow) * if brow_to > self.brow { 0.25 } else { 0.07 };

        // Expression weights (smoothly blended so faces never snap).
        self.after_smile = (self.after_smile - DT * 0.32).max(0.0);
        let (sm_to, tr_to, fo_to) = match lip.mood {
            NukumiMood::Smile => (0.85f32, 0.0f32, 0.0f32),
            NukumiMood::Trouble => (0.0, 0.90, 0.0),
            NukumiMood::Focus => (0.0, 0.0, 0.85),
            NukumiMood::Sleepy => (0.12, 0.0, 0.0),
            NukumiMood::Calm => (self.after_smile, 0.0, 0.0),
        };
        let ke = 1.0 - (-DT * 5.5).exp();
        self.face.smile += (sm_to.max(self.after_smile * (1.0 - tr_to)) - self.face.smile) * ke;
        self.face.trouble += (tr_to - self.face.trouble) * ke;
        self.face.focus += (fo_to - self.face.focus) * ke;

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

        // End-of-utterance polite nod (+0..+3 px downward, never above BOX_Y - 2).
        let mut nod_px = 0.0f32;
        if self.nod_t >= 0.0 {
            self.nod_t += DT;
            if self.nod_t < 0.42 {
                nod_px = 2.6 * (std::f32::consts::PI * self.nod_t / 0.42).sin();
            } else {
                self.nod_t = -1.0;
            }
        }

        // Breath and a slow sway move the whole bust; parts ride the same offset.
        if frame_idx % 30 == 0 {
            if let Some(cur) = self.outfit.as_ref() {
                self.label_off =
                    cur.paths.label_off_file.exists() || !nukumi_outfit::label_env_allows();
            }
        }
        let sway_k = if lip.mood == NukumiMood::Focus { 0.65 } else { 1.0 };
        let ox = x + (1.6 * sway_k * (t * 0.9).sin()).round() as i32;
        let dy = (1.2 * (t * std::f32::consts::TAU / 7.0).sin() + nod_px)
            .round()
            .clamp(-2.0, 4.0) as i32;
        let oy = y + dy;
        (ox, oy, blink)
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
        blit_layer_scaled(buf, &a.under, ox, oy, scale, clip);
        blit_cheek_warmth(buf, self.face.smile, ox, oy, scale, clip);

        // Eyes + brows: blink picks open→half→closed, brow smoothly interpolates 0..1 into `*_up`,
        // then gaze and facial expressions deform the vector polygons before rasterisation.
        let (e0, e1, et) = if blink <= 0.5 {
            ("open", "half", blink / 0.5)
        } else {
            ("half", "closed", (blink - 0.5) / 0.5)
        };
        if let (Some(sa0), Some(sb0)) = (a.eyes.get(e0), a.eyes.get(e1)) {
            let sa = mix_brow(sa0, a.eyes.get(&format!("{e0}_up")), brow);
            let sb = mix_brow(sb0, a.eyes.get(&format!("{e1}_up")), brow);
            let sa = deform_eyes(&sa, &self.face, e0 == "closed");
            let sb = deform_eyes(&sb, &self.face, e1 == "closed");
            if let Some(p) = render_mix(&sa, &sb, et) {
                blit_patch_scaled(buf, &p, ox, oy, scale, clip);
            }
        }

        // Mouth: the two heaviest key shapes, opened by the smoothed depth and curved by smile/trouble.
        let mut order: Vec<usize> = (0..MOUTH_KEYS.len()).collect();
        order.sort_by(|&i, &j| self.mouth_w[j].total_cmp(&self.mouth_w[i]));
        let (i0, i1) = (order[0], order[1]);
        let (w0, w1) = (self.mouth_w[i0], self.mouth_w[i1]);
        let mt = if w0 + w1 > 1e-4 { w1 / (w0 + w1) } else { 0.0 };
        if let (Some(ma), Some(mb)) = (a.mouth.get(MOUTH_KEYS[i0]), a.mouth.get(MOUTH_KEYS[i1])) {
            let sy = self.open;
            let (ma, mb) = if (sy - 1.0).abs() > 0.02 {
                (
                    scale_y(ma, if i0 == 0 { 1.0 } else { sy }),
                    scale_y(mb, if i1 == 0 { 1.0 } else { sy }),
                )
            } else {
                (ma.clone(), mb.clone())
            };
            let ma = deform_mouth(&ma, &self.face);
            let mb = deform_mouth(&mb, &self.face);
            if let Some(p) = render_mix(&ma, &mb, mt) {
                blit_patch_scaled(buf, &p, ox, oy, scale, clip);
            }
        }

        blit_layer_scaled(buf, &a.over, ox, oy, scale, clip);

        if label {
            nukumi_outfit::draw_outfit_name(buf, ox, oy, self.look().name, self.look().name_en);
        }
    }

    /// Draws one mouth key at a fixed face (for tests / contact sheets).
    pub fn draw_key(&self, buf: &mut [u8], ox: i32, oy: i32, key: &str, blink: f32, brow: f32) {
        let mut me = Self::from_assets(Arc::clone(&self.assets), self.outfit.clone());
        me.label_off = self.label_off;
        me.mouth_w = [0.0; MOUTH_KEYS.len()];
        me.mouth_w[key_index(key)] = 1.0;
        me.open = 1.0;
        me.face = self.face;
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

    #[test]
    fn utterance_lifecycle_glances_at_script_nods_at_end_and_reacts_to_moods() {
        let mut rn = RustNukumi::new(assets().unwrap());
        let spans = vec![MouthSpan {
            start_ms: 0,
            end_ms: 600,
            shape: "a",
            depth: 0.9,
        }];
        // Start of an utterance: glances down towards the cue card.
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
        assert!(rn.face().gaze[1] > 0.6, "initial script glance: {:?}", rn.face().gaze);
        assert!(rn.face().smile > 0.4, "smile mood blends in: {}", rn.face().smile);

        // End of utterance: triggers polite downward nod and warm after-smile.
        let (_, oy_end, _) = rn.step(
            6,
            &LipInput {
                speaking: false,
                ..Default::default()
            },
            BOX_X,
            BOX_Y,
        );
        let (_, oy_mid_nod, _) = rn.step(
            11,
            &LipInput {
                speaking: false,
                ..Default::default()
            },
            BOX_X,
            BOX_Y,
        );
        assert!(oy_mid_nod > oy_end, "nod dips head downwards ({oy_end} -> {oy_mid_nod})");

        // Trouble mood (BEEP) smoothly brings in 八の字 trouble brows and suppresses smile.
        for f in 12..30u64 {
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
}
