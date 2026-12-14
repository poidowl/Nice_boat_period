//! T-45 stage layout (P, 12/5):
//! * left column: the live code as it is written
//! * centre column: the two comedians' finished (and in-progress) artefacts, with their bilingual captions
//! * right column: today's whole studio (desk, camera pan and zoom, guest, prop, panda, Mac and PC or their drawings),
//!   drawn by the same code slid right (P, 12/5); the M1 status display stays as it is, over a flat strip
//! * the MC slides in from the right edge of the frame into the *right* column (P, 12/5 20:14: 司会がでる位置を右のカラムに;
//!   12/5 21:52: 上下でなく右ハケ、右からの入り) only while speaking and leaves the same way, to the right, with no vertical
//!   motion; her outfit caption travels with her at the same offset as today (78 px above the box)
//!
//! Japanese subtitle stays at centre-bottom (y 526..678), English flash at centre-top (y 56); both are drawn
//! on top. The C.B. roster stays flush above the Japanese card (y 478).
//!
//! One off switch restores the previous always-visible layout byte-identically: file `<work>/mc_popup.off`
//! or env `MC_POPUP=0|off|false|no`. Checked once a second.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::nukumi_outfit::{self, LABEL_BAND_H, LABEL_Y};
use crate::rust_nukumi::{BOX_Y, SPRITE_H, SPRITE_W};
use crate::selfportrait::Who;
use crate::stage::{CROP_CENTRE_X, CROP_HALF_W, HEIGHT, WIDTH, CB_LINEUP_Y};

/// Slide-in / slide-out duration (ms). Ease-out on the way in, ease-in on the way out (the names are from the old rise).
/// Unhurried on purpose (④ 間): she glides in and settles, and leaves without hurrying.
pub const RISE_MS: u32 = 520;
pub const FALL_MS: u32 = 600;
/// Stay fully up this long after the line ends (includes a 300 ms hold) so a follow-up MC line
/// inside a 1 s gap does not bob.
pub const STAY_MS: u32 = 1_000;
pub const HOLD_MS: u32 = 300;
/// How far the MC leads the first audible samples, if `t_ms` already shows we are into the line.
pub const LEAD_MS: u32 = 45;

/// Current distance from the MC box top to the outfit-caption band (LABEL_Y 72, BOX_Y 150).
pub const CAPTION_ABOVE: i32 = BOX_Y - LABEL_Y; // 78

/// Scale of the popup MC, chosen so the artefacts stay mostly readable around and above her.
pub const MC_SCALE: f32 = 0.52;

/// Top of the artefact band: under the English-flash plate (y 56 plus a typical word-card) and the LIVE pill.
pub const ART_TOP: i32 = 132;
/// Bottom of the artefact band: flush with the C.B. roster (which sits on the Japanese subtitle card).
pub const ART_BOTTOM: i32 = CB_LINEUP_Y; // 478

pub const LEFT_W: i32 = CROP_CENTRE_X - CROP_HALF_W; // 437
pub const CENTRE_X0: i32 = LEFT_W;
pub const CENTRE_W: i32 = CROP_HALF_W * 2; // 406
pub const RIGHT_X0: i32 = CENTRE_X0 + CENTRE_W; // 843

const CARD_GAP: i32 = 8;
/// One side-by-side artefact card in the centre column.
pub const CARD_W: i32 = (CENTRE_W - CARD_GAP * 3) / 2; // 191
pub const CARD_H: i32 = ART_BOTTOM - ART_TOP - CARD_GAP; // 338

/// The right column carries today's whole studio (P, 12/5: with the camera pan and zoom). It is the old
/// centre band (406 px wide, x 437..843) slid right so its right edge lines up with the M1 clock and meter
/// (x 1270). Everything that draws the band takes this as a plain x offset.
pub const STUDIO_X1: i32 = 1270;
pub const STUDIO_DX: i32 = STUDIO_X1 - (CROP_CENTRE_X + CROP_HALF_W); // 427
pub const STUDIO_X0: i32 = CENTRE_X0 + STUDIO_DX; // 864
/// First column the studio's full-width backdrop paints: the zoomed-out lens samples about 330 px either
/// side of the band centre (1067), so a little under that.
pub const BACKDROP_COL0: i32 = 720;

/// Gap between the MC and the right edge of the right column.
pub const MC_RIGHT_MARGIN: i32 = 8;
/// Top of the parked MC box in the right column (same height as when she stood in the centre).
pub const MC_PARK_Y: i32 = ART_BOTTOM - 220;

/// Parked MC box (top-left) in the RIGHT column, flush to its right edge so the figure in the middle of the
/// studio picture (whoever the camera is on) stays mostly clear. She stands behind the M1 status display.
pub fn mc_park() -> (i32, i32) {
    let w = (SPRITE_W as f32 * MC_SCALE).round() as i32;
    let _h = (SPRITE_H as f32 * MC_SCALE).round() as i32;
    (STUDIO_X1 - MC_RIGHT_MARGIN - w, MC_PARK_Y)
}

/// Fully hidden: the box starts at the right edge of the frame, so she and her caption (centred over her) are
/// beyond it. Hide / show is a pure sideways move: her height never changes.
pub fn mc_hidden_x() -> i32 {
    WIDTH as i32
}

/// Ease-out (up) / ease-in (down) mapping of a linear 0..1 progress to a visual 0..1.
pub fn eased(progress: f32, rising: bool) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    if rising {
        // Quartic ease-out: most of the glide early, then a long soft settle into place.
        1.0 - (1.0 - t).powi(4)
    } else {
        // progress is still "how far up"; going down, ease-in means the visual stays near 1 and then drops.
        // We apply this when `rising` is false by treating (1-t) as the fall parameter: visual = 1 - (1-t)^3? 
        // No: fall elapsed u = 1-t (0 at the top, 1 at hidden). ease-in: visual = 1 - u^3 = 1 - (1-t)^3.
        // That is the same cubic as ease-out-up. Use u^3 for "ease-in downward": visual = t^3 would drop fast.
        // ease-in for leaving: slow to start (visual stays near 1), then accelerates off: visual = 1 - u^3.
        1.0 - (1.0 - t).powi(3)
    }
}

/// Subpixel horizontal origin of the MC box for a given visual 0..1 (0 = hidden beyond right edge, 1 = parked).
pub fn mc_box_x_f32(visual: f32) -> f32 {
    let (park_x, _) = mc_park();
    let hid = mc_hidden_x();
    hid as f32 + (park_x - hid) as f32 * visual.clamp(0.0, 1.0)
}

/// Box top-left for a given visual 0..1 (0 = hidden beyond the right edge, 1 = parked). y never changes.
pub fn mc_box_at(visual: f32) -> (i32, i32) {
    let (_, y) = mc_park();
    (mc_box_x_f32(visual).round() as i32, y)
}

/// Caption band top for a given MC box top (same 78 px gap as today).
pub fn caption_y(box_y: i32) -> i32 {
    box_y - CAPTION_ABOVE
}

// ------------------------------------------------------------------------------------------------ motion

/// Per-stage MC popup state. Cheap: a few floats and a frame index; no allocations.
#[derive(Debug, Clone)]
pub struct McPopup {
    /// Linear 0..1 (0 = hidden, 1 = up). The draw path applies [`eased`].
    pub progress: f32,
    /// `true` while the current motion (or rest) is toward or at the up position.
    pub rising: bool,
    last_speak_at: Option<u64>,
}

impl Default for McPopup {
    fn default() -> Self {
        Self { progress: 0.0, rising: true, last_speak_at: None }
    }
}

impl McPopup {
    pub fn hidden(&self) -> bool {
        self.progress <= 0.0 && self.last_speak_at.is_none()
    }

    pub fn visual(&self) -> f32 {
        eased(self.progress, self.rising)
    }

    /// `true` while she is on her way out (the slide-out has begun but she is still visible).
    pub fn leaving(&self) -> bool {
        !self.rising && self.progress > 0.0
    }

    /// Advance one 30 fps frame. `is_mc` = a 司会 line is on air this frame; `t_ms` is the time into
    /// that line when a MouthSpan timeline is available (used to skip the rise if we joined late).
    pub fn tick(&mut self, is_mc: bool, t_ms: Option<u32>, frame_idx: u64) {
        const DT: f32 = 1.0 / 30.0;
        let rise = RISE_MS as f32 / 1000.0;
        let fall = FALL_MS as f32 / 1000.0;
        if is_mc {
            self.last_speak_at = Some(frame_idx);
            self.rising = true;
            if t_ms.is_some_and(|t| t + LEAD_MS >= RISE_MS) && self.progress < 1.0 {
                // Already well into the line: she should already be in place.
                self.progress = 1.0;
                return;
            }
            self.progress = (self.progress + DT / rise).min(1.0);
            return;
        }
        let Some(t0) = self.last_speak_at else {
            self.progress = 0.0;
            return;
        };
        let quiet_ms = frame_idx.saturating_sub(t0).saturating_mul(1000) / 30;
        if quiet_ms < STAY_MS as u64 {
            // Hold (300 ms) plus the rest of the 1 s window: stay fully up.
            self.rising = true;
            self.progress = 1.0;
            return;
        }
        self.rising = false;
        self.progress = (self.progress - DT / fall).max(0.0);
        if self.progress == 0.0 {
            self.last_speak_at = None;
        }
    }
}

// ------------------------------------------------------------------------------------------------ switch

static OFF_FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn set_off_file(path: PathBuf) {
    let _ = OFF_FILE.set(path);
}

pub fn env_allows() -> bool {
    env_value_allows(std::env::var("MC_POPUP").ok().as_deref())
}

pub fn env_value_allows(v: Option<&str>) -> bool {
    !v.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub fn switch_on_now() -> bool {
    env_allows() && !OFF_FILE.get().is_some_and(|p| p.exists())
}

// ------------------------------------------------------------------------------------------------ draw helpers

const GALLERY_BG: [u8; 3] = [14, 16, 26];
const GALLERY_EDGE: [u8; 3] = [36, 42, 58];

fn fill(buf: &mut [u8], x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3], a: u8) {
    crate::stage::fill_rect(buf, x0, y0, w, h, c, a);
}

/// The dark gallery behind the two artefact cards (centre band between the flash and the roster).
pub fn fill_gallery(buf: &mut [u8]) {
    fill(buf, CENTRE_X0, ART_TOP - 6, CENTRE_W, ART_BOTTOM - (ART_TOP - 6), GALLERY_BG, 255);
    fill(buf, CENTRE_X0, ART_TOP - 6, CENTRE_W, 3, GALLERY_EDGE, 255);
}

/// Under the M1 status display: the meter box, the clock row and the build-stamp row, back to the flat side
/// colour (what the old right column had there). `m1_meter::draw` paints over them afterwards, unchanged.
pub fn flatten_under_m1_status(buf: &mut [u8]) {
    use crate::m1_meter::{CLOCK_H, CLOCK_Y, METER_H, METER_W, METER_X, METER_Y, STAMP_H, STAMP_Y};
    let side = crate::stage::SIDE_FILL;
    fill(buf, METER_X, METER_Y, METER_W, METER_H, side, 255);
    fill(buf, RIGHT_X0, 0, WIDTH as i32 - RIGHT_X0, CLOCK_Y + CLOCK_H, side, 255);
    fill(buf, RIGHT_X0, STAMP_Y, WIDTH as i32 - RIGHT_X0, STAMP_H, side, 255);
}

/// Card origin (top-left) for `who`'s artefact. Text-show uses the full band (`text_mode`).
pub fn card_origin(who: Who, text_mode: bool) -> (i32, i32, i32, i32) {
    if text_mode {
        return (CENTRE_X0 + CARD_GAP, ART_TOP, CENTRE_W - CARD_GAP * 2, CARD_H);
    }
    let x = match who {
        Who::Mac => CENTRE_X0 + CARD_GAP,
        Who::Pc => CENTRE_X0 + CARD_GAP * 2 + CARD_W,
    };
    (x, ART_TOP, CARD_W, CARD_H)
}

/// Draw the outfit caption in a column of `[col0, col1)`, with the band 78 px above `box_y`.
pub fn draw_caption_for(buf: &mut [u8], box_x: i32, box_y: i32, col0: i32, col1: i32, name: &str, name_en: &str) {
    nukumi_outfit::draw_outfit_name_in(buf, box_x, box_y, col0, col1, name, name_en);
}

/// Clip a subsequent MC blit to the centre column so she does not spill onto the code or the figures.
pub fn centre_clip() -> (i32, i32) {
    (CENTRE_X0, CENTRE_X0 + CENTRE_W)
}

/// Clip for the MC blit and her caption: from the left edge of the right column (the studio picture) to the right
/// edge of the frame, so she does not spill over the centre gallery and slides in from the very edge.
pub fn mc_clip() -> (i32, i32) {
    (STUDIO_X0, WIDTH as i32)
}

/// Clip for her outfit caption: the right column proper (the band is as wide as the column).
pub fn caption_clip() -> (i32, i32) {
    (STUDIO_X0, STUDIO_X1)
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
