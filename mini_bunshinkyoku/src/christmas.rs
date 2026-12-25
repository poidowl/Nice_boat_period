//! Christmas edge-to-edge festive overlay + live handmade ornament gallery for the 1280x720 frame.
//!
//! 1. Base festive trim: evergreen garlands, twinkling fairy lights, corner holly clusters,
//!    candy-cane outer edges, snow caps on UI cards, a snowy bottom diorama under the subtitle
//!    card, and gently drifting edge snowflakes.
//! 2. Live duo ornaments (`<work>/christmas_ornaments/manifest.json`): every artwork finished
//!    by the Mac & PC coding comedy duo is captured as a lightweight RGB24 thumbnail and hung
//!    around the screen edges as a framed Christmas ornament!
//!    - New / distinct themes take prominent `featured` slots around the studio ceiling, left
//!      margin, and bottom strip ("ごっちゃごちゃに飾ってく").
//!    - When a new piece duplicates an existing theme, the older piece is automatically demoted
//!      to `tier = "mini"` and tucked away tiny & discreetly in the outer margins.
//!
//! Toggleable without restart: `CHRISTMAS_DECOR=0|off|false|no` or `<work>/christmas_decor.off`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use crate::layout::{CENTRE_W, CENTRE_X0, STUDIO_X0, STUDIO_X1};
use crate::m1_meter::{METER_X, METER_Y};
use crate::stage::{blend_px, fill_rect, FPS, HEIGHT, WIDTH};

static WORK_DIR: OnceLock<PathBuf> = OnceLock::new();
static ENV_ON: OnceLock<bool> = OnceLock::new();
static FILE_OFF: AtomicBool = AtomicBool::new(false);
static ORNAMENTS: OnceLock<Mutex<OrnamentCache>> = OnceLock::new();

const PINE_DARK: [u8; 3] = [18, 66, 40];
const PINE_MID: [u8; 3] = [30, 108, 60];
const PINE_LIGHT: [u8; 3] = [60, 152, 86];
const HOLLY_RED: [u8; 3] = [232, 34, 52];
const HOLLY_BRIGHT: [u8; 3] = [255, 96, 108];
const GOLD: [u8; 3] = [250, 206, 76];
const GOLD_BRIGHT: [u8; 3] = [255, 238, 156];
const SNOW: [u8; 3] = [242, 248, 255];
const SNOW_SHADE: [u8; 3] = [186, 210, 236];
const TRUNK: [u8; 3] = [112, 68, 38];
const CARROT: [u8; 3] = [248, 132, 36];
const INK: [u8; 3] = [24, 28, 38];
const WIRE: [u8; 3] = [34, 56, 42];
const CANDY_WHITE: [u8; 3] = [248, 246, 242];

const BULB_PALETTE: [[u8; 3]; 4] = [
    [255, 58, 72],   // Ruby red
    [255, 214, 78],  // Warm gold
    [62, 232, 132],  // Emerald green
    [92, 208, 255],  // Ice cyan
];

const FRAME_PALETTE: [[u8; 3]; 3] = [HOLLY_RED, GOLD, PINE_LIGHT];

/// One captured duo artwork hung on the broadcast screen.
#[derive(Clone, Debug)]
pub struct Ornament {
    pub theme: String,
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    pub featured: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OrnamentSnap {
    pub featured: Vec<Ornament>,
    pub mini: Vec<Ornament>,
}

#[derive(Default)]
struct OrnamentCache {
    sig: Option<(u64, SystemTime)>,
    snap: Arc<OrnamentSnap>,
}

#[derive(Clone, Copy)]
struct Slot {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    string_top_y: i32,
}

/// 14 prominent "cluttered festive" spots around the edges, studio ceiling, and bottom strip.
/// Every slot strictly avoids the M1 meter (870..1270, 564..676), JST clock (890..1270, 2..34),
/// build stamp (870..1270, 694..720), and Japanese subtitle text (445..835, 528..676).
const FEATURED_SLOTS: &[Slot] = &[
    Slot { x: 872, y: 52, w: 76, h: 66, string_top_y: 36 },     // Studio ceiling left
    Slot { x: 1188, y: 52, w: 76, h: 66, string_top_y: 36 },    // Studio ceiling right
    Slot { x: 354, y: 598, w: 76, h: 66, string_top_y: 582 },   // Left col bottom-right (beside subtitle)
    Slot { x: 358, y: 14, w: 70, h: 60, string_top_y: 2 },      // Left col top-right
    Slot { x: 1028, y: 50, w: 74, h: 64, string_top_y: 36 },    // Studio ceiling centre
    Slot { x: 270, y: 636, w: 74, h: 64, string_top_y: 622 },   // Left col bottom
    Slot { x: 10, y: 624, w: 74, h: 64, string_top_y: 610 },    // Left col bottom-left
    Slot { x: 186, y: 642, w: 74, h: 64, string_top_y: 628 },   // Left col bottom mid-right
    Slot { x: 96, y: 634, w: 74, h: 64, string_top_y: 620 },    // Left col bottom mid-left
    Slot { x: 356, y: 520, w: 74, h: 64, string_top_y: 506 },   // Left col right lower-mid
    Slot { x: 358, y: 444, w: 72, h: 62, string_top_y: 430 },   // Left col right mid
    Slot { x: 1190, y: 484, w: 74, h: 64, string_top_y: 472 },  // Studio right above M1 meter
    Slot { x: 874, y: 484, w: 74, h: 64, string_top_y: 472 },   // Studio left above M1 meter
    Slot { x: 614, y: 682, w: 50, h: 36, string_top_y: 682 },   // Centre bottom diorama showcase
];

/// 24 tiny discreet spots for older duplicate-theme pieces ("どっかちっこくして目立たんとこうつす").
const MINI_SLOTS: &[Slot] = &[
    // Thin vertical gutter between centre & right studio (x=845..863)
    Slot { x: 844, y: 62, w: 20, h: 18, string_top_y: 56 },
    Slot { x: 844, y: 112, w: 20, h: 18, string_top_y: 106 },
    Slot { x: 844, y: 162, w: 20, h: 18, string_top_y: 156 },
    Slot { x: 844, y: 212, w: 20, h: 18, string_top_y: 206 },
    Slot { x: 844, y: 262, w: 20, h: 18, string_top_y: 256 },
    Slot { x: 844, y: 312, w: 20, h: 18, string_top_y: 306 },
    Slot { x: 844, y: 362, w: 20, h: 18, string_top_y: 356 },
    Slot { x: 844, y: 412, w: 20, h: 18, string_top_y: 406 },
    Slot { x: 844, y: 462, w: 20, h: 18, string_top_y: 456 },
    Slot { x: 844, y: 512, w: 20, h: 18, string_top_y: 506 },
    Slot { x: 844, y: 562, w: 20, h: 18, string_top_y: 556 },
    Slot { x: 844, y: 612, w: 20, h: 18, string_top_y: 606 },
    Slot { x: 844, y: 662, w: 20, h: 18, string_top_y: 656 },
    // Far-left quiet strip tucked near the edge (x=6..34)
    Slot { x: 6, y: 578, w: 28, h: 24, string_top_y: 572 },
    Slot { x: 6, y: 544, w: 28, h: 24, string_top_y: 538 },
    Slot { x: 6, y: 510, w: 28, h: 24, string_top_y: 504 },
    Slot { x: 6, y: 476, w: 28, h: 24, string_top_y: 470 },
    Slot { x: 6, y: 442, w: 28, h: 24, string_top_y: 436 },
    // Quiet tucked corners along the centre bottom snow edge
    Slot { x: 526, y: 690, w: 28, h: 24, string_top_y: 686 },
    Slot { x: 560, y: 692, w: 28, h: 24, string_top_y: 688 },
    Slot { x: 676, y: 692, w: 28, h: 24, string_top_y: 688 },
    Slot { x: 710, y: 690, w: 28, h: 24, string_top_y: 686 },
    // Very bottom left corners
    Slot { x: 40, y: 692, w: 26, h: 22, string_top_y: 688 },
    Slot { x: 398, y: 692, w: 26, h: 22, string_top_y: 688 },
];

fn env_value_allows(val: Option<&str>) -> bool {
    !val.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        )
    })
}

/// Registers the broadcast work directory for `<work>/christmas_decor.off` and `<work>/christmas_ornaments/`.
pub fn set_work_dir(dir: PathBuf) {
    let _ = WORK_DIR.set(dir);
}

/// Returns true when Christmas decorations should be drawn.
pub fn is_on(frame_idx: u64) -> bool {
    let env_ok = *ENV_ON.get_or_init(|| env_value_allows(std::env::var("CHRISTMAS_DECOR").ok().as_deref()));
    if !env_ok {
        return false;
    }
    if frame_idx % (FPS as u64) == 0 {
        let off = WORK_DIR
            .get()
            .is_some_and(|d| d.join("christmas_decor.off").exists());
        FILE_OFF.store(off, Ordering::Relaxed);
    }
    !FILE_OFF.load(Ordering::Relaxed)
}

/// Draws the Christmas edge overlay + live duo ornaments if enabled.
pub fn draw(buf: &mut [u8], frame_idx: u64) {
    if !is_on(frame_idx) {
        return;
    }
    let snap = poll_ornaments(frame_idx);
    draw_with_ornaments(buf, frame_idx, &snap);
}

/// Unconditionally paints the base Christmas overlay (no external ornaments).
pub fn draw_always(buf: &mut [u8], frame_idx: u64) {
    draw_with_ornaments(buf, frame_idx, &OrnamentSnap::default());
}

/// Unconditionally paints the base Christmas overlay + the given ornament snapshot.
pub fn draw_with_ornaments(buf: &mut [u8], frame_idx: u64, snap: &OrnamentSnap) {
    if buf.len() < WIDTH * HEIGHT * 3 {
        return;
    }
    let t = frame_idx as f32 / (FPS as f32);

    // 1. Subtle falling snow & crystalline snowflakes along the edges and top studio area.
    draw_edge_snowfall(buf, frame_idx, t);

    // 2. Outer candy-cane edge stripes (left x=0..4, right x=1276..1280) and column dividers.
    draw_candy_cane_edges(buf, t);
    draw_center_right_garland_pillar(buf, t);

    // 3. Soft snow caps resting atop the gallery, Japanese subtitle card, and M1 meter frame.
    draw_snow_cap(buf, CENTRE_X0 + 4, 125, CENTRE_W - 8, 4);
    draw_snow_cap(buf, CENTRE_X0 + 8, 525, CENTRE_W - 12, 4);
    draw_snow_cap(buf, METER_X + 2, METER_Y - 1, 396, 4);

    // 4. Top-edge pine garlands + twinkling fairy lights across left/centre top and studio ceiling.
    draw_top_micro_garland(buf, 6, CENTRE_X0 - 6, 0, t, 0);
    draw_top_micro_garland(buf, CENTRE_X0 + 6, CENTRE_X0 + CENTRE_W - 6, 0, t, 7);
    draw_studio_ceiling_swag(buf, STUDIO_X0 + 4, STUDIO_X1 - 4, 38, t);

    // 5. Festive ribbon & twinkle line in the gap between the M1 meter (y=676) and build stamp (y=694).
    draw_meter_stamp_garland(buf, STUDIO_X0 + 6, STUDIO_X1 - 4, 685, t);

    // 6. Bottom snow drifts & central Christmas diorama (x=437..843, y=678..720 — visible in vertical crop!).
    draw_left_bottom_snow_edge(buf, t);
    draw_centre_bottom_diorama(buf, frame_idx, t);

    // 7. Discreet tiny demoted duplicate-theme ornaments tucked into the margins.
    for (idx, orn) in snap.mini.iter().take(MINI_SLOTS.len()).enumerate() {
        draw_ornament_badge(buf, orn, MINI_SLOTS[idx], idx, t, true);
    }

    // 8. Prominent handmade ornaments coded by Mac & PC hung around the screen edges!
    for (idx, orn) in snap.featured.iter().take(FEATURED_SLOTS.len()).enumerate() {
        draw_ornament_badge(buf, orn, FEATURED_SLOTS[idx], idx, t, false);
    }

    // 9. Corner holly clusters (leaves + 3 red berries) framing the screen corners and studio ceiling.
    draw_holly_cluster(buf, 15, 13, 1.0, false);
    draw_holly_cluster(buf, CENTRE_X0 + 11, 10, 0.85, false);
    draw_holly_cluster(buf, CENTRE_X0 + CENTRE_W - 11, 10, 0.85, true);
    draw_holly_cluster(buf, 855, 17, 0.82, false);
    draw_holly_cluster(buf, STUDIO_X0 + 12, 47, 1.05, false);
    draw_holly_cluster(buf, STUDIO_X1 - 12, 47, 1.05, true);
    draw_holly_cluster(buf, CENTRE_X0 + 13, 687, 0.88, false);
    draw_holly_cluster(buf, CENTRE_X0 + CENTRE_W - 13, 687, 0.88, true);
}

// --------------------------------------------------------------------------- ornament manifest loader

fn poll_ornaments(frame_idx: u64) -> Arc<OrnamentSnap> {
    let cache = ORNAMENTS.get_or_init(|| Mutex::new(OrnamentCache::default()));
    let should_poll = frame_idx % ((FPS as u64) * 2) == 0;
    if !should_poll {
        return cache
            .lock()
            .map(|g| g.snap.clone())
            .unwrap_or_default();
    }
    let Some(work) = WORK_DIR.get() else {
        return Arc::new(OrnamentSnap::default());
    };
    let dir = work.join("christmas_ornaments");
    let mpath = dir.join("manifest.json");
    let sig = std::fs::metadata(&mpath)
        .ok()
        .and_then(|m| Some((m.len(), m.modified().ok()?)));
    let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
    if g.sig == sig {
        return g.snap.clone();
    }
    g.sig = sig;
    g.snap = Arc::new(load_ornaments_from_dir(&dir));
    g.snap.clone()
}

/// Loads `manifest.json` and its RGB24 thumbnails from `dir` without external JSON crates.
pub fn load_ornaments_from_dir(dir: &Path) -> OrnamentSnap {
    let mpath = dir.join("manifest.json");
    let Ok(raw) = std::fs::read_to_string(&mpath) else {
        return OrnamentSnap::default();
    };
    let mut snap = OrnamentSnap::default();
    // Each item in manifest.json is a flat JSON object `{ ... }` inside `"items": [ ... ]`.
    let Some(items_pos) = raw.find("\"items\"") else {
        return snap;
    };
    let rest = &raw[items_pos..];
    let Some(arr_start) = rest.find('[') else {
        return snap;
    };
    let mut pos = arr_start + 1;
    let bytes = rest.as_bytes();
    while pos < bytes.len() {
        if bytes[pos] == b']' {
            break;
        }
        if bytes[pos] == b'{' {
            let start = pos;
            let mut depth = 0i32;
            let mut in_str = false;
            let mut esc = false;
            while pos < bytes.len() {
                let c = bytes[pos];
                if in_str {
                    if esc {
                        esc = false;
                    } else if c == b'\\' {
                        esc = true;
                    } else if c == b'"' {
                        in_str = false;
                    }
                } else if c == b'"' {
                    in_str = true;
                } else if c == b'{' {
                    depth += 1;
                } else if c == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        pos += 1;
                        break;
                    }
                }
                pos += 1;
            }
            let obj = &rest[start..pos.min(rest.len())];
            if let Some(orn) = parse_ornament_item(dir, obj) {
                if orn.featured {
                    snap.featured.push(orn);
                } else {
                    snap.mini.push(orn);
                }
            }
        } else {
            pos += 1;
        }
    }
    snap
}

fn json_str_field(obj: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let kpos = obj.find(&pat)?;
    let after = &obj[kpos + pat.len()..];
    let colon = after.find(':')?;
    let val = after[colon + 1..].trim_start();
    if !val.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for ch in val[1..].chars() {
        if esc {
            out.push(ch);
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn json_usize_field(obj: &str, key: &str) -> Option<usize> {
    let pat = format!("\"{key}\"");
    let kpos = obj.find(&pat)?;
    let after = &obj[kpos + pat.len()..];
    let colon = after.find(':')?;
    let val = after[colon + 1..].trim_start();
    let digits: String = val.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn parse_ornament_item(dir: &Path, obj: &str) -> Option<Ornament> {
    let file = json_str_field(obj, "file")?;
    // Prevent path traversal
    if file.is_empty() || file.contains('/') || file.contains('\\') || file.contains("..") {
        return None;
    }
    let w = json_usize_field(obj, "w").unwrap_or(96);
    let h = json_usize_field(obj, "h").unwrap_or(84);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }
    let rgb = std::fs::read(dir.join(&file)).ok()?;
    if rgb.len() != w * h * 3 {
        return None;
    }
    let tier = json_str_field(obj, "tier").unwrap_or_else(|| "featured".into());
    let theme = json_str_field(obj, "theme").unwrap_or_default();
    Some(Ornament {
        theme,
        w,
        h,
        rgb,
        featured: tier != "mini",
    })
}

fn draw_ornament_badge(buf: &mut [u8], orn: &Ornament, slot: Slot, idx: usize, t: f32, mini: bool) {
    let sway = if mini {
        0
    } else {
        ((t * 1.65 + idx as f32 * 1.13).sin() * 2.0).round() as i32
    };
    let x0 = slot.x + sway;
    let y0 = slot.y;
    let w = slot.w;
    let h = slot.h;
    let cx = x0 + w / 2;

    // Hanging golden string & top ornament cap
    if slot.string_top_y < y0 {
        let str_alpha = if mini { 120 } else { 195 };
        for sy in slot.string_top_y..y0 {
            blend_px(buf, cx, sy, GOLD, str_alpha);
        }
        if !mini {
            fill_rect(buf, cx - 4, y0 - 4, 9, 4, GOLD, 240);
            fill_rect(buf, cx - 2, y0 - 6, 5, 2, GOLD_BRIGHT, 230);
        }
    }

    // Soft drop shadow
    let corner = if mini { 3 } else { 8 };
    let border = if mini { 1 } else { 2 };
    let frame_col = FRAME_PALETTE[idx % FRAME_PALETTE.len()];
    let max_alpha: u8 = if mini { 188 } else { 246 };
    let dark_alpha: u8 = if mini { 135 } else { 185 };

    for dy in 0..h {
        for dx in 0..w {
            // Rounded rectangle mask
            let rx = if dx < corner {
                corner - dx
            } else if dx >= w - corner {
                dx - (w - corner - 1)
            } else {
                0
            };
            let ry = if dy < corner {
                corner - dy
            } else if dy >= h - corner {
                dy - (h - corner - 1)
            } else {
                0
            };
            if rx * rx + ry * ry > corner * corner {
                continue;
            }
            let on_outer = dx < border
                || dx >= w - border
                || dy < border
                || dy >= h - border
                || (rx > 0 && ry > 0 && rx * rx + ry * ry > (corner - border).max(0).pow(2));
            if on_outer {
                blend_px(buf, x0 + dx, y0 + dy, frame_col, if mini { 175 } else { 242 });
                continue;
            }
            if !mini
                && (dx == border || dx == w - border - 1 || dy == border || dy == h - border - 1)
            {
                blend_px(buf, x0 + dx, y0 + dy, GOLD_BRIGHT, 200);
                continue;
            }

            // Bilinear sample from the captured duo artwork
            let sx = ((dx - border) as f32) * (orn.w.saturating_sub(1) as f32)
                / ((w - 2 * border).max(1) as f32);
            let sy = ((dy - border) as f32) * (orn.h.saturating_sub(1) as f32)
                / ((h - 2 * border).max(1) as f32);
            let ix0 = (sx.floor() as usize).min(orn.w - 1);
            let iy0 = (sy.floor() as usize).min(orn.h - 1);
            let ix1 = (ix0 + 1).min(orn.w - 1);
            let iy1 = (iy0 + 1).min(orn.h - 1);
            let fx = sx - ix0 as f32;
            let fy = sy - iy0 as f32;
            let sample = |x: usize, y: usize| -> [f32; 3] {
                let i = (y * orn.w + x) * 3;
                [orn.rgb[i] as f32, orn.rgb[i + 1] as f32, orn.rgb[i + 2] as f32]
            };
            let c00 = sample(ix0, iy0);
            let c10 = sample(ix1, iy0);
            let c01 = sample(ix0, iy1);
            let c11 = sample(ix1, iy1);
            let mut rgb = [0u8; 3];
            for ch in 0..3 {
                let top = c00[ch] * (1.0 - fx) + c10[ch] * fx;
                let bot = c01[ch] * (1.0 - fx) + c11[ch] * fx;
                rgb[ch] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
            }
            let luma = rgb[0].max(rgb[1]).max(rgb[2]);
            let a = if luma < 20 { dark_alpha } else { max_alpha };
            blend_px(buf, x0 + dx, y0 + dy, rgb, a);
        }
    }

    // Tiny twinkling star accent on top-right corner of featured ornaments
    if !mini {
        let tw = 0.55 + 0.45 * (t * 3.0 + idx as f32 * 1.4).sin();
        draw_star(buf, x0 + w - 4, y0 + 4, 3, GOLD_BRIGHT, (235.0 * tw) as u8);
    }
}

// --------------------------------------------------------------------------- base festive primitives

fn circle(buf: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 3], a: u8) {
    if r <= 0 || a == 0 {
        return;
    }
    let rr = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= rr {
                blend_px(buf, cx + dx, cy + dy, c, a);
            }
        }
    }
}

fn ellipse_a(buf: &mut [u8], cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, c: [u8; 3], a: u8) {
    if rx <= 0.0 || ry <= 0.0 || a == 0 {
        return;
    }
    let r = rx.max(ry).ceil() as i32 + 1;
    let (s, co) = rot.sin_cos();
    for dy in -r..=r {
        for dx in -r..=r {
            let x = dx as f32;
            let y = dy as f32;
            let u = (x * co + y * s) / rx;
            let v = (-x * s + y * co) / ry;
            if u * u + v * v <= 1.0 {
                blend_px(buf, cx.round() as i32 + dx, cy.round() as i32 + dy, c, a);
            }
        }
    }
}

fn glow_bulb(buf: &mut [u8], cx: i32, cy: i32, r: i32, col: [u8; 3], brightness: f32) {
    let b = brightness.clamp(0.25, 1.0);
    let halo_r = r + 4;
    let halo_rr = (halo_r * halo_r) as f32;
    for dy in -halo_r..=halo_r {
        for dx in -halo_r..=halo_r {
            let d2 = (dx * dx + dy * dy) as f32;
            if d2 <= halo_rr {
                let fall = 1.0 - (d2 / halo_rr).sqrt();
                let a = (fall * fall * 115.0 * b) as u8;
                if a > 2 {
                    blend_px(buf, cx + dx, cy + dy, col, a);
                }
            }
        }
    }
    circle(buf, cx, cy, r, col, (220.0 * b + 35.0).min(255.0) as u8);
    blend_px(buf, cx - 1.min(r), cy - 1.min(r), [255, 255, 250], (210.0 * b) as u8);
}

fn draw_star(buf: &mut [u8], cx: i32, cy: i32, r: i32, col: [u8; 3], a: u8) {
    for d in -r..=r {
        let fade = 1.0 - (d.abs() as f32 / (r as f32 + 1.0)) * 0.45;
        let aa = (a as f32 * fade) as u8;
        blend_px(buf, cx + d, cy, col, aa);
        blend_px(buf, cx, cy + d, col, aa);
    }
    let dr = (r * 2) / 3;
    for d in -dr..=dr {
        let aa = (a as f32 * 0.72) as u8;
        blend_px(buf, cx + d, cy + d, col, aa);
        blend_px(buf, cx + d, cy - d, col, aa);
    }
    blend_px(buf, cx, cy, GOLD_BRIGHT, a);
}

fn draw_snowflake(buf: &mut [u8], cx: i32, cy: i32, r: i32, a: u8) {
    if r <= 1 {
        blend_px(buf, cx, cy, SNOW, a);
        return;
    }
    for d in -r..=r {
        blend_px(buf, cx + d, cy, SNOW, a);
        blend_px(buf, cx, cy + d, SNOW, a);
    }
    let diag = (r * 7) / 10;
    for d in -diag..=diag {
        let da = (a as u16 * 80 / 100) as u8;
        blend_px(buf, cx + d, cy + d, SNOW, da);
        blend_px(buf, cx + d, cy - d, SNOW, da);
    }
    if r >= 4 {
        let b = r - 1;
        for (ox, oy) in [(b, 0), (-b, 0), (0, b), (0, -b)] {
            blend_px(buf, cx + ox, cy + oy, SNOW_SHADE, (a as u16 * 75 / 100) as u8);
        }
    }
}

fn draw_holly_cluster(buf: &mut [u8], cx: i32, cy: i32, s: f32, mirror: bool) {
    let dir = if mirror { -1.0f32 } else { 1.0f32 };
    let fx = cx as f32;
    let fy = cy as f32;
    ellipse_a(buf, fx - 7.5 * s * dir, fy + 1.5 * s, 8.0 * s, 3.8 * s, -0.42 * dir, PINE_DARK, 240);
    ellipse_a(buf, fx - 7.0 * s * dir, fy + 1.0 * s, 6.2 * s, 2.5 * s, -0.42 * dir, PINE_LIGHT, 220);
    ellipse_a(buf, fx + 7.0 * s * dir, fy + 2.5 * s, 7.6 * s, 3.6 * s, 0.48 * dir, PINE_DARK, 240);
    ellipse_a(buf, fx + 6.5 * s * dir, fy + 2.0 * s, 5.8 * s, 2.3 * s, 0.48 * dir, PINE_MID, 220);
    ellipse_a(buf, fx, fy - 4.5 * s, 3.6 * s, 6.2 * s, 0.0, PINE_MID, 220);
    let br = (2.6 * s).round().max(2.0) as i32;
    for (bx, by) in [(-2.6 * s, 2.0 * s), (2.6 * s, 2.0 * s), (0.0, -1.6 * s)] {
        let px = (fx + bx).round() as i32;
        let py = (fy + by).round() as i32;
        circle(buf, px, py, br, HOLLY_RED, 255);
        blend_px(buf, px - 1, py - 1, HOLLY_BRIGHT, 240);
        blend_px(buf, px - 1, py - 1, [255, 236, 236], 160);
    }
}

// --------------------------------------------------------------------------- base edge decorations

fn draw_candy_cane_edges(buf: &mut [u8], t: f32) {
    for y in 0..HEIGHT as i32 {
        let stripe = ((y / 8) % 2) == 0;
        let col = if stripe { HOLLY_RED } else { CANDY_WHITE };
        let a = if stripe { 195 } else { 150 };
        for dx in 0..4 {
            let fade = if dx == 3 { a / 2 } else { a };
            blend_px(buf, dx, y, col, fade);
            blend_px(buf, WIDTH as i32 - 1 - dx, y, col, fade);
        }
    }
    for y in 0..HEIGHT as i32 {
        let m = (y / 10) % 3;
        let col = match m {
            0 => PINE_MID,
            1 => HOLLY_RED,
            _ => GOLD,
        };
        blend_px(buf, CENTRE_X0 - 3, y, col, 90);
        blend_px(buf, CENTRE_X0 - 2, y, col, 145);
        blend_px(buf, CENTRE_X0 - 1, y, col, 90);
    }
    for k in 0..16i32 {
        let y = 26 + k * 44;
        if y >= HEIGHT as i32 - 12 {
            break;
        }
        let col = BULB_PALETTE[(k as usize) % BULB_PALETTE.len()];
        let tw = 0.55 + 0.45 * (t * 2.6 + k as f32 * 0.9).sin();
        glow_bulb(buf, 5, y, 2, col, tw * 0.85);
        glow_bulb(buf, WIDTH as i32 - 6, y, 2, BULB_PALETTE[(k as usize + 2) % 4], tw * 0.85);
    }
}

fn draw_center_right_garland_pillar(buf: &mut [u8], t: f32) {
    let cx = 853;
    for y in 36..HEIGHT as i32 - 8 {
        let wave = ((y as f32 * 0.14).sin() * 2.5).round() as i32;
        let gx = cx + wave;
        blend_px(buf, gx - 3, y, PINE_DARK, 180);
        blend_px(buf, gx - 2, y, PINE_MID, 210);
        blend_px(buf, gx - 1, y, PINE_LIGHT, 210);
        blend_px(buf, gx, y, PINE_MID, 220);
        blend_px(buf, gx + 1, y, PINE_DARK, 185);
        if y % 9 < 2 {
            blend_px(buf, gx + 2, y, PINE_LIGHT, 175);
            blend_px(buf, gx - 4, y, PINE_MID, 165);
        }
    }
    for k in 0..13i32 {
        let y = 58 + k * 50;
        let side = if k % 2 == 0 { -2 } else { 2 };
        let col = BULB_PALETTE[(k as usize) % BULB_PALETTE.len()];
        let tw = 0.55 + 0.45 * (t * 2.4 + k as f32 * 1.15).sin();
        glow_bulb(buf, cx + side, y, 3, col, tw);
    }
}

fn draw_top_micro_garland(buf: &mut [u8], x0: i32, x1: i32, y0: i32, t: f32, phase_off: usize) {
    if x1 <= x0 {
        return;
    }
    for x in x0..=x1 {
        let tuft = ((x * 7) % 11) as i32;
        let h = 3 + if tuft < 3 { 2 } else if tuft < 7 { 1 } else { 0 };
        for dy in 0..h {
            let col = if dy == 0 { PINE_DARK } else if dy < h - 1 { PINE_MID } else { PINE_LIGHT };
            blend_px(buf, x, y0 + dy, col, 215);
        }
    }
    let step = 34;
    let mut i = 0usize;
    let mut x = x0 + 22;
    while x <= x1 - 20 {
        let sag = ((i as f32 * 1.7).sin().abs() * 2.5).round() as i32;
        let col = BULB_PALETTE[(i + phase_off) % BULB_PALETTE.len()];
        let tw = 0.55 + 0.45 * (t * 2.8 + (i + phase_off) as f32 * 0.85).sin();
        glow_bulb(buf, x, y0 + 5 + sag, 2, col, tw);
        x += step;
        i += 1;
    }
}

fn draw_studio_ceiling_swag(buf: &mut [u8], x0: i32, x1: i32, y0: i32, t: f32) {
    let mid = (x0 + x1) / 2;
    for (ax, bx) in [(x0, mid), (mid, x1)] {
        let span = (bx - ax).max(1) as f32;
        for x in ax..=bx {
            let u = (x - ax) as f32 / span;
            let sag = (std::f32::consts::PI * u).sin() * 14.0;
            let cy = y0 as f32 + 3.0 + sag;
            let yi = cy.round() as i32;
            blend_px(buf, x, yi - 2, WIRE, 220);
            for dy in -3..=4 {
                let col = if dy < 0 {
                    PINE_DARK
                } else if dy < 2 {
                    PINE_MID
                } else {
                    PINE_LIGHT
                };
                if ((x + dy * 3) & 3) != 0 || dy.abs() <= 1 {
                    blend_px(buf, x, yi + dy, col, 225);
                }
            }
        }
        for b in 1..=5 {
            let u = b as f32 / 6.0;
            let bx_i = ax + ((bx - ax) as f32 * u).round() as i32;
            let sag = (std::f32::consts::PI * u).sin() * 14.0;
            let by_i = (y0 as f32 + 9.0 + sag).round() as i32;
            let idx = (b as usize) + if ax == mid { 2 } else { 0 };
            let col = BULB_PALETTE[idx % BULB_PALETTE.len()];
            let tw = 0.52 + 0.48 * (t * 3.0 + idx as f32 * 1.1).sin();
            blend_px(buf, bx_i, by_i - 3, GOLD, 220);
            glow_bulb(buf, bx_i, by_i, 3, col, tw);
        }
    }
    let by = y0 + 8;
    ellipse_a(buf, (mid - 7) as f32, by as f32, 7.0, 3.8, -0.35, HOLLY_RED, 245);
    ellipse_a(buf, (mid + 7) as f32, by as f32, 7.0, 3.8, 0.35, HOLLY_RED, 245);
    circle(buf, mid, by, 3, HOLLY_BRIGHT, 255);
    for side in [-4, 4] {
        let bx = mid + side;
        circle(buf, bx, by + 7, 4, GOLD, 245);
        fill_rect(buf, bx - 4, by + 8, 9, 3, GOLD, 245);
        blend_px(buf, bx, by + 11, GOLD_BRIGHT, 255);
        blend_px(buf, bx - 1, by + 5, GOLD_BRIGHT, 220);
    }
}

fn draw_meter_stamp_garland(buf: &mut [u8], x0: i32, x1: i32, y: i32, t: f32) {
    for x in x0..=x1 {
        let col = if ((x / 6) % 2) == 0 { PINE_MID } else { PINE_DARK };
        blend_px(buf, x, y, col, 190);
        blend_px(buf, x, y + 1, PINE_LIGHT, 140);
    }
    let mut x = x0 + 18;
    let mut i = 0usize;
    while x <= x1 - 14 {
        let col = BULB_PALETTE[i % BULB_PALETTE.len()];
        let tw = 0.55 + 0.45 * (t * 2.5 + i as f32 * 0.95).sin();
        glow_bulb(buf, x, y, 2, col, tw * 0.9);
        x += 32;
        i += 1;
    }
}

fn draw_snow_cap(buf: &mut [u8], x0: i32, y_base: i32, w: i32, max_h: i32) {
    for dx in 0..w {
        let f = dx as f32;
        let bump = ((f * 0.11).sin() * 0.5 + 0.5) * (max_h as f32 - 1.2) + 1.2;
        let h = bump.round() as i32;
        for dy in 0..h {
            let y = y_base - dy;
            let col = if dy == 0 { SNOW_SHADE } else { SNOW };
            let a = if dy == h - 1 { 175 } else { 225 };
            blend_px(buf, x0 + dx, y, col, a);
        }
    }
}

fn draw_left_bottom_snow_edge(buf: &mut [u8], t: f32) {
    for x in 4..CENTRE_X0 - 4 {
        let h = 5.0 + (x as f32 * 0.035).sin() * 2.5 + (x as f32 * 0.09).cos() * 1.2;
        let top_y = HEIGHT as i32 - h.round() as i32;
        for y in top_y..HEIGHT as i32 {
            let col = if y == top_y { SNOW } else if y < top_y + 3 { SNOW } else { SNOW_SHADE };
            let a = if y == top_y { 185 } else { 220 };
            blend_px(buf, x, y, col, a);
        }
    }
    let tw = 0.6 + 0.4 * (t * 3.2).sin();
    draw_star(buf, 22, HEIGHT as i32 - 12, 4, GOLD, (215.0 * tw) as u8);
}

fn draw_mini_tree(buf: &mut [u8], cx: i32, base_y: i32, t: f32, seed: usize) {
    fill_rect(buf, cx - 3, base_y - 5, 7, 6, TRUNK, 255);
    let tiers = [(base_y - 5, 15, 10), (base_y - 13, 12, 9), (base_y - 20, 8, 8)];
    for (tier_idx, (ty, half_w, h)) in tiers.into_iter().enumerate() {
        for row in 0..h {
            let frac = row as f32 / (h as f32);
            let hw = ((half_w as f32) * (1.0 - frac)).round() as i32;
            let y = ty - row;
            for dx in -hw..=hw {
                let col = if dx.abs() >= hw - 1 {
                    PINE_DARK
                } else if row % 3 == 0 && (dx + tier_idx as i32) % 2 == 0 {
                    PINE_LIGHT
                } else {
                    PINE_MID
                };
                blend_px(buf, cx + dx, y, col, 250);
            }
        }
    }
    let star_tw = 0.7 + 0.3 * (t * 3.5 + seed as f32).sin();
    draw_star(buf, cx, base_y - 29, 3, GOLD, (255.0 * star_tw) as u8);
    let ornaments = [(-5, -9, 0), (4, -11, 1), (-3, -16, 3), (3, -19, 2), (0, -23, 0)];
    for (idx, (ox, oy, ci)) in ornaments.into_iter().enumerate() {
        let col = BULB_PALETTE[(ci + seed) % BULB_PALETTE.len()];
        let tw = 0.6 + 0.4 * (t * 2.9 + (idx + seed) as f32 * 1.2).sin();
        glow_bulb(buf, cx + ox, base_y + oy, 1, col, tw);
    }
}

fn draw_gift_box(buf: &mut [u8], x0: i32, base_y: i32, w: i32, h: i32, box_col: [u8; 3], ribbon_col: [u8; 3]) {
    let y0 = base_y - h;
    fill_rect(buf, x0, y0, w, h, box_col, 250);
    fill_rect(buf, x0 + w / 2 - 1, y0, 3, h, ribbon_col, 255);
    fill_rect(buf, x0, y0 + h / 2 - 1, w, 2, ribbon_col, 255);
    circle(buf, x0 + w / 2 - 2, y0 - 1, 2, ribbon_col, 245);
    circle(buf, x0 + w / 2 + 2, y0 - 1, 2, ribbon_col, 245);
}

fn draw_mini_snowman(buf: &mut [u8], cx: i32, base_y: i32, frame_idx: u64) {
    let sway = (((frame_idx as f32) * 0.08).sin() * 1.0).round() as i32;
    circle(buf, cx, base_y - 8, 9, SNOW_SHADE, 255);
    circle(buf, cx, base_y - 9, 8, SNOW, 255);
    let hx = cx + sway;
    let hy = base_y - 21;
    circle(buf, hx, hy, 6, SNOW_SHADE, 255);
    circle(buf, hx, hy - 1, 5, SNOW, 255);
    fill_rect(buf, hx - 5, hy - 7, 11, 2, SNOW, 255);
    fill_rect(buf, hx - 4, hy - 11, 8, 4, HOLLY_RED, 255);
    circle(buf, hx + 4, hy - 11, 2, SNOW, 255);
    fill_rect(buf, cx - 6, base_y - 16, 13, 3, HOLLY_RED, 255);
    fill_rect(buf, cx + 3, base_y - 14, 3, 6, HOLLY_RED, 255);
    blend_px(buf, hx - 2, hy - 2, INK, 255);
    blend_px(buf, hx + 2, hy - 2, INK, 255);
    fill_rect(buf, hx, hy, 4, 2, CARROT, 255);
    blend_px(buf, cx, base_y - 10, INK, 255);
    blend_px(buf, cx, base_y - 6, INK, 255);
}

fn draw_centre_bottom_diorama(buf: &mut [u8], frame_idx: u64, t: f32) {
    let x0 = CENTRE_X0;
    let x1 = CENTRE_X0 + CENTRE_W;
    for x in x0..x1 {
        let fx = (x - x0) as f32;
        let h = 11.0 + (fx * 0.025).sin() * 3.5 + (fx * 0.06).cos() * 1.5;
        let top_y = HEIGHT as i32 - h.round() as i32;
        for y in top_y..HEIGHT as i32 {
            let col = if y < top_y + 4 { SNOW } else { SNOW_SHADE };
            let a = if y == top_y { 210 } else { 245 };
            blend_px(buf, x, y, col, a);
        }
    }
    draw_mini_tree(buf, x0 + 36, HEIGHT as i32 - 8, t, 0);
    draw_mini_tree(buf, x1 - 36, HEIGHT as i32 - 8, t, 2);
    draw_gift_box(buf, x0 + 57, HEIGHT as i32 - 8, 14, 12, HOLLY_RED, GOLD);
    draw_gift_box(buf, x0 + 74, HEIGHT as i32 - 8, 11, 9, [42, 134, 214], GOLD_BRIGHT);
    draw_mini_snowman(buf, x1 - 68, HEIGHT as i32 - 7, frame_idx);
    let mid_x0 = x0 + 102;
    let mid_x1 = x1 - 96;
    for k in 0..7i32 {
        let gx = mid_x0 + k * ((mid_x1 - mid_x0) / 6);
        let gy = HEIGHT as i32 - 14 - ((k % 2) * 4);
        let col = BULB_PALETTE[(k as usize) % BULB_PALETTE.len()];
        let tw = 0.55 + 0.45 * (t * 2.7 + k as f32 * 0.9).sin();
        glow_bulb(buf, gx, gy, 2, col, tw);
    }
    for (sx, sy, ph) in [(x0 + 148, 691, 0.4f32), (x0 + 203, 687, 1.8), (x0 + 260, 692, 3.1)] {
        let tw = 0.5 + 0.5 * (t * 3.1 + ph).sin();
        draw_star(buf, sx, sy, 4, GOLD, (230.0 * tw) as u8);
    }
}

fn draw_edge_snowfall(buf: &mut [u8], frame_idx: u64, t: f32) {
    const COUNT: usize = 44;
    for i in 0..COUNT {
        let h = ((i as u64).wrapping_mul(2654435761) ^ 0x9E37_79B9) as u32;
        let zone = i % 5;
        let base_x: i32 = match zone {
            0 => 6 + (h % 36) as i32,
            1 => 1236 + (h % 38) as i32,
            2 => 844 + (h % 26) as i32,
            3 => STUDIO_X0 + 8 + (h % 390) as i32,
            _ => CENTRE_X0 + 8 + (h % 390) as i32,
        };
        let speed = 16.0 + ((h >> 8) % 24) as f32;
        let sway_amp = 4.0 + ((h >> 13) % 8) as f32;
        let phase = ((h >> 17) % 628) as f32 / 100.0;

        let (y_min, y_span) = match zone {
            3 => (42, 124),
            4 => (682, 36),
            _ => (10, 700),
        };
        let y_off = ((frame_idx as f32 * speed / (FPS as f32)) + ((h >> 5) % y_span as u32) as f32) % (y_span as f32);
        let x = base_x + (t * 1.1 + phase).sin().mul_add(sway_amp, 0.0).round() as i32;
        let y = y_min + y_off as i32;

        if (x >= 860 && y < 35) || (x >= 868 && (562..=678).contains(&y)) || (x >= 860 && y >= 692) {
            continue;
        }
        let r = if i % 4 == 0 { 4 } else if i % 2 == 0 { 2 } else { 1 };
        let alpha = if r >= 4 { 155 } else { 130 };
        draw_snowflake(buf, x, y, r, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m1_meter::{CLOCK_H, CLOCK_Y, METER_H, METER_W, METER_X, METER_Y, STAMP_H, STAMP_Y};
    use crate::stage::FRAME_BYTES;

    fn make_mock_ornament(theme: &str, col: [u8; 3], featured: bool) -> Ornament {
        let (w, h) = (96usize, 84usize);
        let mut rgb = vec![10u8; w * h * 3];
        for y in 12..h - 12 {
            for x in 16..w - 16 {
                let dx = x as i32 - (w / 2) as i32;
                let dy = y as i32 - (h / 2) as i32;
                if dx * dx + dy * dy <= 28 * 28 {
                    let i = (y * w + x) * 3;
                    rgb[i] = col[0];
                    rgb[i + 1] = col[1];
                    rgb[i + 2] = col[2];
                }
            }
        }
        Ornament { theme: theme.into(), w, h, rgb, featured }
    }

    #[test]
    fn env_toggle_parses_off_values() {
        assert!(env_value_allows(None));
        assert!(env_value_allows(Some("1")));
        for v in ["0", "off", "FALSE", " no "] {
            assert!(!env_value_allows(Some(v)), "{v}");
        }
    }

    #[test]
    fn christmas_decor_and_ornaments_spare_m1_hud_and_subtitle_text() {
        let mut buf = vec![0u8; FRAME_BYTES];
        let snap = OrnamentSnap {
            featured: (0..FEATURED_SLOTS.len())
                .map(|i| make_mock_ornament(&format!("f{i}"), BULB_PALETTE[i % 4], true))
                .collect(),
            mini: (0..MINI_SLOTS.len())
                .map(|i| make_mock_ornament(&format!("m{i}"), BULB_PALETTE[(i + 1) % 4], false))
                .collect(),
        };
        draw_with_ornaments(&mut buf, 42, &snap);

        // Left candy-cane edge has visible pixels
        let mut edge_lit = 0usize;
        for y in 0..HEIGHT {
            let i = (y * WIDTH + 1) * 3;
            if buf[i] > 100 {
                edge_lit += 1;
            }
        }
        assert!(edge_lit > 600, "left edge candy-cane should span frame height: {edge_lit}");

        // Centre bottom diorama has evergreen, snow, and red/gold decor
        let (mut green, mut snow, mut red_gold) = (0usize, 0usize, 0usize);
        for y in 678..HEIGHT {
            for x in CENTRE_X0 as usize..(CENTRE_X0 + CENTRE_W) as usize {
                let i = (y * WIDTH + x) * 3;
                let (r, g, b) = (buf[i] as i16, buf[i + 1] as i16, buf[i + 2] as i16);
                if g > r + 20 && g > 50 {
                    green += 1;
                }
                if r > 170 && g > 190 && b > 210 {
                    snow += 1;
                }
                if r > 180 && b < 110 {
                    red_gold += 1;
                }
            }
        }
        assert!(green > 250, "mini Christmas trees in centre diorama: {green}");
        assert!(snow > 2000, "snow hills in centre diorama: {snow}");
        assert!(red_gold > 120, "gifts/ornaments/stars in centre diorama: {red_gold}");

        let count_lit = |x0: usize, x1: usize, y0: usize, y1: usize| -> usize {
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * WIDTH + x) * 3;
                    if buf[i] > 0 || buf[i + 1] > 0 || buf[i + 2] > 0 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert_eq!(
            count_lit(METER_X as usize, (METER_X + METER_W) as usize, METER_Y as usize, (METER_Y + METER_H) as usize),
            0,
            "M1 meter interior must stay completely clean"
        );
        assert_eq!(
            count_lit(890, 1270, CLOCK_Y as usize, (CLOCK_Y + CLOCK_H) as usize),
            0,
            "JST clock text area must stay clean"
        );
        assert_eq!(
            count_lit(870, 1270, STAMP_Y as usize, (STAMP_Y + STAMP_H) as usize),
            0,
            "build stamp text area must stay clean"
        );
        assert_eq!(
            count_lit(445, 835, 528, 675),
            0,
            "Japanese subtitle text interior must stay completely clean"
        );
    }

    #[test]
    fn loads_manifest_and_separates_featured_and_mini_ornaments() {
        let tmp = std::env::temp_dir().join(format!("xmas_orn_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let rgb = vec![200u8; 96 * 84 * 3];
        std::fs::write(tmp.join("a.rgb"), &rgb).unwrap();
        std::fs::write(tmp.join("b.rgb"), &rgb).unwrap();
        std::fs::write(
            tmp.join("manifest.json"),
            r#"{"version":1,"items":[{"id":"1","theme":"santa","file":"a.rgb","w":96,"h":84,"tier":"mini"},{"id":"2","theme":"santa","file":"b.rgb","w":96,"h":84,"tier":"featured"}]}"#,
        )
        .unwrap();
        let snap = load_ornaments_from_dir(&tmp);
        assert_eq!(snap.featured.len(), 1);
        assert_eq!(snap.mini.len(), 1);
        assert_eq!(snap.featured[0].theme, "santa");
        assert_eq!(snap.mini[0].theme, "santa");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Dumps a full 1280x720 Christmas-decorated broadcast preview with mock duo ornaments when `XMAS_PREVIEW_DIR` is set.
    #[test]
    #[ignore]
    fn dump_christmas_preview() {
        let Ok(dir) = std::env::var("XMAS_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let mut world = crate::stage::StageWorld::new();
        world.enable_rust_nukumi();
        world.set_layout_on_for_test(true);
        let mut buf = vec![0u8; FRAME_BYTES];
        for f in 1..20u64 {
            world.step_and_render(
                &mut buf,
                crate::fuse::AirState::Live,
                f,
                crate::roles::MC_NAME,
                0.6,
                &crate::stage::SceneCue::default(),
                None,
                crate::stage::OTHER_LINE_BRAIN,
            );
        }
        use crate::m1_meter::{paint_build_stamp, paint_clock, paint_meter, JstTime, M1Snapshot};
        let snap_m1 = M1Snapshot { level: Some(1), free_pct: Some(58), cpu_pct: Some(42), swap_mb: Some(512) };
        paint_meter(&mut buf, &snap_m1, Some(18.4));
        paint_clock(&mut buf, &JstTime { year: 2026, month: 12, day: 25, weekday: 5, hour: 10, minute: 25, second: 0 });
        paint_build_stamp(&mut buf, "XMAS 2026-12-25");

        let orn_snap = OrnamentSnap {
            featured: vec![
                make_mock_ornament("santa", [236, 46, 60], true),
                make_mock_ornament("tree", [48, 178, 92], true),
                make_mock_ornament("bell", [250, 206, 76], true),
                make_mock_ornament("snowglobe", [92, 208, 255], true),
                make_mock_ornament("wreath", [62, 192, 110], true),
                make_mock_ornament("gift", [242, 74, 134], true),
            ],
            mini: vec![
                make_mock_ornament("santa", [210, 60, 70], false),
                make_mock_ornament("tree", [56, 150, 82], false),
                make_mock_ornament("bell", [230, 190, 68], false),
            ],
        };
        draw_with_ornaments(&mut buf, 20, &orn_snap);
        let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
        out.extend_from_slice(&buf);
        std::fs::write(format!("{dir}/xmas_stage.ppm"), out).unwrap();
    }
}
