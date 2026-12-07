//! T-43 "avatar transform": when a comedian finishes drawing the partner, the partner's on-stage figure
//! becomes that drawing (P, 12/5: 「お互いの姿を書いたらそのとおりの姿に変わっちゃう」).
//!
//! * The drawing is rasterised ONCE into a premultiplied RGBA sprite (`selfportrait::raster_sprite`, the same
//!   whitelist shapes the panel already drew and the fuse already passed). Per frame there is only a row blit.
//! * The mouth is a kai-style overlay (see `puppets.js` in poidowl/kai, 「局のパペット劇場」): a vowel timetable
//!   (the line's `MouthSpan`s) read 45 ms ahead of the sound, an openness per vowel (あ 1, お .8, え .55, い/う .35,
//!   ん/無音 0), eased frame to frame, and a dark-red mouth interior with a tongue that opens under the lip.
//!   Only the character that is speaking moves its mouth.
//! * Revert: the figure goes back to the procedural one when its owner starts their next self-portrait, after
//!   `KEEP_TAKES` further take starts, or after `MAX_AGE`, whichever comes first.
//! * Off switch: file `<work>/avatar.off` or env `AVATAR_TRANSFORM=0|off|false|no` (checked once a second).
//!   Nothing here touches the fuse: only shapes the panel accepted are used, and an aborted take never installs.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::kuda::MouthSpan;
use crate::selfportrait::{raster_sprite, AvatarCmd, Elem, Who};
use crate::stage::{HEIGHT, WIDTH};

/// A transformed figure survives this many further take starts (a cycle is 12 takes, alternating drawers).
pub const KEEP_TAKES: u8 = 4;
/// Safety net if no new take ever starts.
pub const MAX_AGE: Duration = Duration::from_secs(15 * 60);
/// The mouth leads the sound a little (same lead as the Rust ぬくみ).
const LIP_AHEAD_MS: u32 = 45;
/// kai eases the jaw by 0.45 per 60 fps frame; the stage runs at 30 fps.
const JAW_EASE: f32 = 0.6;

/// kai's `OPEN` map (puppets.js): how far each vowel opens the jaw. Consonant shapes sit in between.
pub fn open_for(shape: &str) -> f32 {
    match shape {
        "a" => 1.0,
        "o" => 0.8,
        "e" => 0.55,
        "i" | "u" => 0.35,
        "f" | "w" | "s" | "sh" | "t" | "r" => 0.3,
        _ => 0.0, // "n" and "-" (closed)
    }
}

/// Target jaw opening 0..1 for this frame from the line on air (`spans`, `t_ms` into it) or, without a
/// timeline, from the audio level. Not speaking = closed.
pub fn mouth_target(speaking: bool, spans: &[MouthSpan], t_ms: Option<u32>, level: f32) -> f32 {
    if !speaking {
        return 0.0;
    }
    if let (Some(t0), false) = (t_ms, spans.is_empty()) {
        let t = t0 + LIP_AHEAD_MS;
        let n = spans.partition_point(|s| s.start_ms <= t);
        return match n.checked_sub(1).map(|i| &spans[i]) {
            Some(s) if t < s.end_ms + 120 => (open_for(s.shape) * s.depth.clamp(0.2, 1.15)).min(1.0),
            _ => 0.0,
        };
    }
    if level > 0.08 {
        (0.25 + level).min(1.0)
    } else {
        0.0
    }
}

/// Where a figure's canvas sits relative to the stage anchor the procedural figure is drawn from, in canvas
/// units, plus the drawn mouth's canonical box and colour (from the pipeline's SPEC for that body).
struct Geo {
    origin: (f32, f32),
    mouth: (f32, f32, f32, f32), // x, y, w, resting height
    lip: [u8; 3],
}

fn geo(who: Who) -> Geo {
    match who {
        // draw_nukumi: canvas 240x210 -> origin (nx-120k, ny-6k). Mouth = the lopsided smirk (MOUTH_BOX["maru3"]).
        Who::Mac => Geo { origin: (120.0, 6.0), mouth: (110.0, 102.0, 32.0, 6.0), lip: [0xEA, 0xF6, 0xFF] },
        // draw_robo_anka: canvas 200x330 -> origin (rx-100k, ry-126k). Mouth = the LED upper lip (MOUTH_BOX["robo"]).
        Who::Pc => Geo { origin: (100.0, 126.0), mouth: (80.0, 120.0, 40.0, 3.0), lip: [0x67, 0xE8, 0xF9] },
    }
}

const MOUTH_IN: [u8; 3] = [0x5a, 0x14, 0x20]; // kai's mouth interior #5a1420
const TONGUE: [u8; 3] = [0xd8, 0x50, 0x60]; // kai's tongue #d85060

struct Sprite {
    w: i32,
    h: i32,
    /// Pixels per canvas unit, in thousandths: a different scale rebuilds (never happens at a fixed stage scale).
    k_milli: i32,
    px: Vec<u8>, // premultiplied RGBA
}

struct Slot {
    elems: Vec<Elem>,
    vb: (i32, i32),
    takes_left: u8,
    since: Instant,
    sprite: Option<Sprite>,
    jaw: f32,
}

/// The two figures' transform state, owned by the `StageWorld`.
#[derive(Default)]
pub struct Avatars {
    slots: [Option<Slot>; 2],
    /// Times a sprite was rasterised (tests: must be 1 per install however many frames are drawn).
    pub rasterised: usize,
}

fn ix(who: Who) -> usize {
    match who {
        Who::Mac => 0,
        Who::Pc => 1,
    }
}

impl Avatars {
    pub fn any(&self) -> bool {
        self.slots.iter().any(|s| s.is_some())
    }

    pub fn has(&self, who: Who) -> bool {
        self.slots[ix(who)].is_some()
    }

    pub fn apply(&mut self, cmd: AvatarCmd) {
        match cmd {
            AvatarCmd::Install { figure, elems, vb } => {
                self.slots[ix(figure)] =
                    Some(Slot { elems, vb, takes_left: KEEP_TAKES, since: Instant::now(), sprite: None, jaw: 0.0 });
            }
            AvatarCmd::TakeStart { drawer, own_portrait } => {
                for who in [Who::Mac, Who::Pc] {
                    let slot = &mut self.slots[ix(who)];
                    let Some(s) = slot.as_mut() else { continue };
                    if own_portrait && who == drawer {
                        *slot = None; // their next self-portrait: the real look is back on screen
                    } else {
                        s.takes_left = s.takes_left.saturating_sub(1);
                        if s.takes_left == 0 {
                            *slot = None;
                        }
                    }
                }
            }
        }
    }

    /// Draw `who`'s sprite with the stage anchor (`ax`, `ay`) the procedural figure uses and `k` = its scale
    /// (pixels per canvas unit). `fade` 255 = opaque (the Mac is 215 while silent, like her procedural body).
    /// `target` is the jaw opening wanted this frame (0 when this figure is not the one speaking).
    /// Returns false when this figure has no (or an expired) transform: the caller draws the procedural one.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, buf: &mut [u8], who: Who, ax: i32, ay: i32, k: f32, fade: u32, target: f32) -> bool {
        let i = ix(who);
        let Some(slot) = self.slots[i].as_mut() else { return false };
        if slot.since.elapsed() > MAX_AGE {
            self.slots[i] = None;
            return false;
        }
        let k_milli = (k * 1000.0).round() as i32;
        if slot.sprite.as_ref().map(|s| s.k_milli) != Some(k_milli) {
            let w = (slot.vb.0 as f32 * k).ceil() as i32 + 1;
            let h = (slot.vb.1 as f32 * k).ceil() as i32 + 1;
            let mut px = vec![0u8; (w * h * 4) as usize];
            for e in &slot.elems {
                raster_sprite(&mut px, w, h, k, slot.vb, e);
            }
            slot.sprite = Some(Sprite { w, h, k_milli, px });
            self.rasterised += 1;
        }
        let g = geo(who);
        let ox = ax - (g.origin.0 * k).round() as i32;
        let oy = ay - (g.origin.1 * k).round() as i32;
        let sp = slot.sprite.as_ref().expect("sprite built above");
        blit(buf, sp, ox, oy, fade.min(255));

        slot.jaw += (target - slot.jaw) * JAW_EASE;
        if slot.jaw < 0.03 && target == 0.0 {
            slot.jaw = 0.0;
        }
        if slot.jaw > 0.0 {
            draw_mouth(buf, &g, ox, oy, k, slot.jaw);
        }
        true
    }
}

fn blit(buf: &mut [u8], sp: &Sprite, ox: i32, oy: i32, fade: u32) {
    let x0 = (-ox).max(0);
    let x1 = (WIDTH as i32 - ox).min(sp.w);
    if x1 <= x0 {
        return;
    }
    for sy in 0..sp.h {
        let y = oy + sy;
        if y < 0 || y >= HEIGHT as i32 {
            continue;
        }
        let src = &sp.px[(sy * sp.w * 4) as usize..((sy + 1) * sp.w * 4) as usize];
        let row = (y as usize * WIDTH + (ox + x0) as usize) * 3;
        for (n, sx) in (x0..x1).enumerate() {
            let p = &src[sx as usize * 4..sx as usize * 4 + 4];
            let a = p[3] as u32;
            if a == 0 {
                continue;
            }
            let d = &mut buf[row + n * 3..row + n * 3 + 3];
            if a == 255 && fade == 255 {
                d.copy_from_slice(&p[..3]);
            } else {
                let a2 = a * fade / 255;
                for c in 0..3 {
                    d[c] = (p[c] as u32 * fade / 255 + d[c] as u32 * (255 - a2) / 255).min(255) as u8;
                }
            }
        }
    }
}

/// kai's jaw split, as an overlay: the drawn mouth's box opens downward into a dark interior with a tongue,
/// under a lip bar in the figure's own mouth colour.
fn draw_mouth(buf: &mut [u8], g: &Geo, ox: i32, oy: i32, k: f32, jaw: f32) {
    let (mx, my, mw, mh0) = g.mouth;
    let x = ox + (mx * k).round() as i32;
    let y = oy + (my * k).round() as i32;
    let w = (mw * k).round() as i32;
    let h = ((mh0 + jaw * 22.0) * k).round() as i32;
    let r = (h / 2).min((4.0 * k).round() as i32).max(1);
    fill_rrect(buf, x, y, w, h, r, MOUTH_IN);
    if h as f32 > 9.0 * k {
        let th = (h as f32 * 0.38).round() as i32;
        let tw = (w as f32 * 0.5).round() as i32;
        fill_rrect(buf, x + (w - tw) / 2, y + h - th - (k.round() as i32), tw, th, (th / 2).max(1), TONGUE);
    }
    let lip = ((2.5 * k).round() as i32).max(2);
    fill_rrect(buf, x, y, w, lip, (lip / 2).max(1), g.lip);
}

fn fill_rrect(buf: &mut [u8], x: i32, y: i32, w: i32, h: i32, r: i32, c: [u8; 3]) {
    for yy in y.max(0)..(y + h).min(HEIGHT as i32) {
        // horizontal inset of the rounded corners on this row
        let yc = (yy - y) as f32 + 0.5;
        let rf = r as f32;
        let d = if yc < rf {
            rf - yc
        } else if yc > h as f32 - rf {
            yc - (h as f32 - rf)
        } else {
            0.0
        };
        let inset = if d > 0.0 { (rf - (rf * rf - d * d).max(0.0).sqrt()).round() as i32 } else { 0 };
        let xa = (x + inset).max(0);
        let xb = (x + w - inset).min(WIDTH as i32);
        for xx in xa..xb {
            let i = (yy as usize * WIDTH + xx as usize) * 3;
            buf[i..i + 3].copy_from_slice(&c);
        }
    }
}

// ------------------------------------------------------------------------------------------------ globals

/// `poll` (control thread) -> render thread. A flag keeps the per-frame cost of "nothing pending" to one load.
static PENDING: Mutex<Vec<AvatarCmd>> = Mutex::new(Vec::new());
static HAS_PENDING: AtomicBool = AtomicBool::new(false);

/// Queue commands from the panel (called by `selfportrait::poll`; empty batches cost nothing).
pub fn queue(cmds: Vec<AvatarCmd>) {
    if cmds.is_empty() {
        return;
    }
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(cmds);
    HAS_PENDING.store(true, Ordering::Release);
}

/// Render thread, once per frame: usually just one atomic load.
pub fn drain() -> Vec<AvatarCmd> {
    if !HAS_PENDING.swap(false, Ordering::AcqRel) {
        return Vec::new();
    }
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}

static OFF_FILE: OnceLock<PathBuf> = OnceLock::new();

/// Kill switch file (`<work>/avatar.off`), checked once a second by the stage.
pub fn set_off_file(path: PathBuf) {
    let _ = OFF_FILE.set(path);
}

/// `AVATAR_TRANSFORM=0` (or off/false/no) keeps the transform off.
pub fn env_allows() -> bool {
    env_value_allows(std::env::var("AVATAR_TRANSFORM").ok().as_deref())
}

fn env_value_allows(v: Option<&str>) -> bool {
    !v.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// The switch as it reads now: on unless the env var or the off file says otherwise.
pub fn switch_on_now() -> bool {
    env_allows() && !OFF_FILE.get().is_some_and(|p| p.exists())
}

#[cfg(test)]
#[path = "avatar_tests.rs"]
mod tests;
