//! OBS-free 1280x720 RGB24 software stage renderer.
//! Renders the LIVE/BEEP cozy dual-avatar studio (with real-time lip-sync & P5/P6 subtitle card)
//! and the animated NICE_BOAT emergency sailboat shelter with zero external crates.

use crate::fuse::AirState;

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const FPS: u32 = 30;
pub const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;

#[derive(Clone, Default)]
pub struct SubtitleOverlay {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>, // P6 RGB on (0,0,0) black key
}

impl SubtitleOverlay {
    /// Load binary P6 PPM or P5 PGM into an RGB key buffer.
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
                    while idx < data.len() && data[idx] != b'\n' { idx += 1; }
                } else if data[idx].is_ascii_whitespace() {
                    idx += 1;
                } else {
                    break;
                }
            }
            let start = idx;
            while idx < data.len() && data[idx].is_ascii_digit() { idx += 1; }
            *slot = std::str::from_utf8(&data[start..idx]).ok()?.parse().ok()?;
        }
        if idx < data.len() && data[idx].is_ascii_whitespace() { idx += 1; }
        let (w, h, maxv) = (nums[0], nums[1], nums[2]);
        if w == 0 || h == 0 || maxv != 255 { return None; }
        let body = &data[idx..];
        let rgb = if is_rgb {
            let need = w * h * 3;
            if body.len() < need { return None; }
            body[..need].to_vec()
        } else {
            let need = w * h;
            if body.len() < need { return None; }
            let mut out = Vec::with_capacity(need * 3);
            for &g in &body[..need] { out.extend_from_slice(&[g, g, g]); }
            out
        };
        Some(Self { width: w, height: h, rgb })
    }
}

#[inline]
fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 || alpha == 0 {
        return;
    }
    let idx = ((y as usize) * WIDTH + (x as usize)) * 3;
    if alpha == 255 {
        buf[idx] = c[0]; buf[idx + 1] = c[1]; buf[idx + 2] = c[2];
    } else {
        let a = alpha as u16;
        let ia = 255 - a;
        buf[idx] = ((c[0] as u16 * a + buf[idx] as u16 * ia) / 255) as u8;
        buf[idx + 1] = ((c[1] as u16 * a + buf[idx + 1] as u16 * ia) / 255) as u8;
        buf[idx + 2] = ((c[2] as u16 * a + buf[idx + 2] as u16 * ia) / 255) as u8;
    }
}

fn fill_rect(buf: &mut [u8], x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3], alpha: u8) {
    let xs = x0.max(0);
    let ys = y0.max(0);
    let xe = (x0 + w).min(WIDTH as i32);
    let ye = (y0 + h).min(HEIGHT as i32);
    for y in ys..ye {
        for x in xs..xe { blend_px(buf, x, y, c, alpha); }
    }
}

fn fill_circle(buf: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 3], alpha: u8) {
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 { blend_px(buf, cx + dx, cy + dy, c, alpha); }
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
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        _ => [0; 7],
    }
}

fn draw_ascii(buf: &mut [u8], x0: i32, y0: i32, scale: i32, text: &str, c: [u8; 3]) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    fill_rect(buf, cx + (rx as i32) * scale, y0 + (ry as i32) * scale, scale, scale, c, 255);
                }
            }
        }
        cx += 6 * scale;
    }
}

pub fn render_frame(
    buf: &mut [u8],
    state: AirState,
    frame_idx: u64,
    active_speaker: &str,
    mouth_open: f32,
    overlay: Option<&SubtitleOverlay>,
) {
    if state == AirState::NiceBoat {
        render_nice_boat(buf, frame_idx);
        return;
    }

    for y in 0..HEIGHT {
        let fy = (y as f32) / (HEIGHT as f32);
        let base_r = (18.0 + 14.0 * fy) as u8;
        let base_g = (22.0 + 18.0 * fy) as u8;
        let base_b = (36.0 + 26.0 * fy) as u8;
        let row = y * WIDTH * 3;
        for x in 0..WIDTH {
            let p = row + x * 3;
            buf[p] = base_r; buf[p + 1] = base_g; buf[p + 2] = base_b;
        }
    }
    fill_circle(buf, 640, 340, 250, [92, 48, 38], 55);
    fill_rect(buf, 0, 470, WIDTH as i32, 250, [24, 28, 42], 220);
    fill_rect(buf, 0, 468, WIDTH as i32, 3, [76, 92, 130], 255);

    let blink = (frame_idx % 96) >= 92;
    let nukumi_active = !active_speaker.contains("ロボ");
    let robo_active = active_speaker.contains("ロボ");
    let bob_n = if nukumi_active && mouth_open > 0.1 { ((frame_idx as f32 * 0.45).sin() * 4.0) as i32 } else { 0 };
    let bob_r = if robo_active && mouth_open > 0.1 { ((frame_idx as f32 * 0.55).cos() * 4.0) as i32 } else { 0 };

    let (nx, ny) = (370, 310 + bob_n);
    fill_circle(buf, nx, ny + 125, 96, [224, 108, 98], 255);
    fill_circle(buf, nx, ny, 86, [235, 122, 110], 255);
    fill_circle(buf, nx, ny + 6, 68, [253, 234, 218], 255);
    fill_circle(buf, nx - 38, ny + 18, 12, [248, 158, 152], 180);
    fill_circle(buf, nx + 38, ny + 18, 12, [248, 158, 152], 180);
    if blink {
        fill_rect(buf, nx - 34, ny - 6, 18, 4, [45, 36, 42], 255);
        fill_rect(buf, nx + 16, ny - 6, 18, 4, [45, 36, 42], 255);
    } else {
        fill_circle(buf, nx - 25, ny - 6, 8, [42, 34, 40], 255);
        fill_circle(buf, nx + 25, ny - 6, 8, [42, 34, 40], 255);
    }
    let nm_h = if nukumi_active { 4 + (mouth_open * 22.0) as i32 } else { 4 };
    fill_rect(buf, nx - 14, ny + 24 - nm_h / 3, 28, nm_h, [196, 68, 76], 255);

    let (rx, ry) = (910, 305 + bob_r);
    fill_rect(buf, rx - 4, ry - 116, 8, 34, [148, 163, 184], 255);
    let ant_col = if state == AirState::Beep { [255, 191, 36] } else { [56, 189, 248] };
    fill_circle(buf, rx, ry - 122, 12, ant_col, 255);
    fill_rect(buf, rx - 88, ry + 86, 176, 95, [42, 96, 118], 255);
    fill_rect(buf, rx - 78, ry - 82, 156, 148, [56, 126, 152], 255);
    fill_rect(buf, rx - 62, ry - 58, 124, 54, [18, 28, 42], 255);
    let eye_h = if blink { 4 } else { 18 };
    fill_rect(buf, rx - 42, ry - 38, 26, eye_h, [103, 232, 249], 255);
    fill_rect(buf, rx + 16, ry - 38, 26, eye_h, [103, 232, 249], 255);
    let rm_h = if robo_active { 6 + (mouth_open * 24.0) as i32 } else { 6 };
    fill_rect(buf, rx - 38, ry + 18, 76, rm_h, [250, 204, 21], 255);

    let led_col = if state == AirState::Beep { [251, 191, 36] } else { [56, 189, 248] };
    fill_rect(buf, rx - 98, ry - 40, 12, 70, [36, 78, 96], 255);
    fill_rect(buf, rx + 86, ry - 40, 12, 70, [36, 78, 96], 255);
    for k in 0..3 {
        fill_circle(buf, rx - 92, ry - 26 + k * 20, 3, [103, 232, 249], 255);
        fill_circle(buf, rx + 92, ry - 26 + k * 20, 3, [103, 232, 249], 255);
    }
    fill_rect(buf, rx - 52, ry - 74, 104, 4, [18, 28, 42], 255);
    for k in 0..3 {
        fill_circle(buf, rx - 20 + k * 20, ry - 72, 3, led_col, 255);
    }
    fill_rect(buf, rx - 30, ry + 66, 60, 20, [30, 60, 78], 255);
    fill_rect(buf, rx - 46, ry + 100, 92, 40, [18, 28, 42], 255);
    for k in 0..4 {
        let h = if robo_active {
            6 + (((frame_idx / 4) as i32 + k * 7) % 14)
        } else {
            6
        };
        fill_rect(buf, rx - 36 + k * 22, ry + 132 - h, 12, h, led_col, 255);
    }
    fill_rect(buf, rx + 28, ry - 116, 4, 34, [148, 163, 184], 255);
    fill_circle(buf, rx + 30, ry - 122, 6, [250, 204, 21], 255);

    let (badge_bg, badge_txt) = if state == AirState::Beep {
        ([217, 119, 6], "BEEP")
    } else {
        ([220, 38, 38], "LIVE")
    };
    fill_rect(buf, 48, 36, 128, 42, badge_bg, 240);
    draw_ascii(buf, 68, 47, 3, badge_txt, [255, 255, 255]);

    let accent = if state == AirState::Beep { [251, 191, 36] } else { [56, 189, 248] };
    fill_rect(buf, 92, 526, 1096, 152, [12, 16, 28], 228);
    fill_rect(buf, 92, 526, 8, 152, accent, 255);
    if let Some(ov) = overlay {
        for oy in 0..ov.height.min(148) {
            for ox in 0..ov.width.min(1088) {
                let s = (oy * ov.width + ox) * 3;
                let (r, g, b) = (ov.rgb[s], ov.rgb[s + 1], ov.rgb[s + 2]);
                let a = r.max(g).max(b);
                if a > 8 {
                    blend_px(buf, 100 + ox as i32, 528 + oy as i32, [r, g, b], a);
                }
            }
        }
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
                buf[p] = c[0]; buf[p + 1] = c[1]; buf[p + 2] = c[2];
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
