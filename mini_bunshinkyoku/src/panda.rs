//! パンダ（中国語が混ざった行で、二人の間に ~2.5 秒出る）。絵のファイルは使わず、楕円で描く。
//!
//! 丸を積んだだけにはしない（P: 丸5つのパンダやと丸三つが怒る）: 白黒の頭・耳・たれ目の黒い目のまわり・
//! 鼻と口・ほっぺ・腕と足と肉球・笹を描く。下絵に一旦描いてから、`fade` で丸ごと重ねる
//! （部品ごとに半透明を重ねて黒が透けるのを避ける）。

use crate::stage::{blend_px, HEIGHT, WIDTH};

/// 表示の長さ（30 fps で 75 フレーム = 2.5 秒）と、出入りのフェード。
pub const PANDA_FRAMES: u32 = 75;
const FADE_IN: u32 = 6;
const FADE_OUT: u32 = 10;

const INK: [u8; 3] = [30, 30, 36];
const FUR: [u8; 3] = [248, 248, 244];
const SHADE: [u8; 3] = [214, 216, 222];
const PINK: [u8; 3] = [246, 160, 170];
const BAMBOO: [u8; 3] = [92, 168, 84];
const BAMBOO_DARK: [u8; 3] = [56, 118, 60];

/// 残りフレーム数 → 不透明度（0.0..=1.0）。
pub fn fade_for(frames_left: u32) -> f32 {
    if frames_left == 0 {
        return 0.0;
    }
    let shown = PANDA_FRAMES.saturating_sub(frames_left);
    let a_in = ((shown + 1) as f32 / FADE_IN as f32).min(1.0);
    let a_out = (frames_left as f32 / FADE_OUT as f32).min(1.0);
    a_in.min(a_out)
}

/// 回転つき楕円の塗りつぶし（`rot` はラジアン）。
fn ellipse(buf: &mut [u8], cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, c: [u8; 3]) {
    if rx <= 0.0 || ry <= 0.0 {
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
                blend_px(buf, cx.round() as i32 + dx, cy.round() as i32 + dy, c, 255);
            }
        }
    }
}

fn rect(buf: &mut [u8], x0: f32, y0: f32, w: f32, h: f32, c: [u8; 3]) {
    let (xs, ys) = (x0.round() as i32, y0.round() as i32);
    for y in ys..ys + h.round().max(1.0) as i32 {
        for x in xs..xs + w.round().max(1.0) as i32 {
            blend_px(buf, x, y, c, 255);
        }
    }
}

/// パンダの外接矩形（x0, y0, x1, y1）。`base_y` は足の裏（机の上の線）。
pub fn bounds(cx: i32, base_y: i32, scale: f32) -> (i32, i32, i32, i32) {
    let s = scale;
    (
        cx - (90.0 * s) as i32,
        base_y - (206.0 * s) as i32,
        cx + (96.0 * s) as i32,
        base_y + (8.0 * s) as i32,
    )
}

/// 不透明で下絵に描く。
fn draw_opaque(buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
    // ゆっくり左右に揺れる（座って体をゆらす）
    let sway = ((frame_idx as f32) * 0.21).sin() * 2.0 * s;
    let bx = cx + sway * 0.4;
    let hx = cx + sway;
    let body_cy = base_y - 46.0 * s;
    let head_cy = base_y - 128.0 * s;

    // 笹（後ろ手に持っている）
    rect(buf, bx + 50.0 * s, base_y - 150.0 * s, 7.0 * s, 150.0 * s, BAMBOO);
    for k in 0..4 {
        rect(buf, bx + 49.0 * s, base_y - (128.0 - 34.0 * k as f32) * s, 9.0 * s, 3.0 * s, BAMBOO_DARK);
    }
    ellipse(buf, bx + 70.0 * s, base_y - 150.0 * s, 18.0 * s, 6.0 * s, -0.5, BAMBOO);
    ellipse(buf, bx + 40.0 * s, base_y - 158.0 * s, 16.0 * s, 5.5 * s, 0.6, BAMBOO);
    ellipse(buf, bx + 66.0 * s, base_y - 172.0 * s, 14.0 * s, 5.0 * s, -0.9, BAMBOO_DARK);

    // 体（洋なし形: 下ぶくれの白に、肩をまたぐ黒い帯）
    ellipse(buf, bx, body_cy, 52.0 * s, 50.0 * s, 0.0, INK);
    ellipse(buf, bx, body_cy + 8.0 * s, 48.0 * s, 40.0 * s, 0.0, FUR);
    ellipse(buf, bx, body_cy + 14.0 * s, 30.0 * s, 26.0 * s, 0.0, SHADE);
    ellipse(buf, bx, body_cy + 12.0 * s, 27.0 * s, 24.0 * s, 0.0, FUR);
    // 腕（ななめの黒い長丸。右手は笹をつかむ）
    ellipse(buf, bx - 40.0 * s, body_cy + 2.0 * s, 15.0 * s, 30.0 * s, 0.45, INK);
    ellipse(buf, bx + 42.0 * s, body_cy - 6.0 * s, 15.0 * s, 28.0 * s, -0.75, INK);
    // 足（前に投げ出して座る）と肉球
    for side in [-1.0f32, 1.0] {
        let fx = bx + side * 30.0 * s;
        let fy = base_y - 12.0 * s;
        ellipse(buf, fx, fy, 22.0 * s, 15.0 * s, side * 0.25, INK);
        ellipse(buf, fx + side * 3.0 * s, fy, 9.0 * s, 7.0 * s, 0.0, PINK);
        for t in [-1.0f32, 0.0, 1.0] {
            ellipse(buf, fx + side * 3.0 * s + t * 7.0 * s, fy - 9.0 * s, 3.0 * s, 3.0 * s, 0.0, PINK);
        }
    }

    // 耳（頭の後ろ）
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 36.0 * s, head_cy - 34.0 * s, 17.0 * s, 15.0 * s, side * 0.3, INK);
    }
    // 頭（横長の楕円＋ほお骨のふくらみ）
    ellipse(buf, hx, head_cy, 50.0 * s, 42.0 * s, 0.0, SHADE);
    ellipse(buf, hx, head_cy - 1.0 * s, 48.0 * s, 40.0 * s, 0.0, FUR);
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 26.0 * s, head_cy + 12.0 * s, 24.0 * s, 20.0 * s, 0.0, FUR);
    }
    // 目のまわり（たれ目の涙形）
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 19.0 * s;
        let ey = head_cy - 2.0 * s;
        ellipse(buf, ex, ey, 11.0 * s, 16.0 * s, side * -0.6, INK);
        ellipse(buf, ex + side * 3.0 * s, ey + 8.0 * s, 8.0 * s, 9.0 * s, 0.0, INK);
        // 目玉とハイライト（たまにまばたき）
        let blink = frame_idx % 50 >= 47;
        if blink {
            rect(buf, ex - 4.0 * s, ey - 1.0 * s, 8.0 * s, 2.0 * s, FUR);
        } else {
            ellipse(buf, ex + side * 1.0 * s, ey - 1.0 * s, 4.5 * s, 5.0 * s, 0.0, FUR);
            ellipse(buf, ex + side * 1.5 * s, ey, 2.6 * s, 3.2 * s, 0.0, INK);
            ellipse(buf, ex + side * 0.5 * s - 1.0 * s, ey - 2.0 * s, 1.2 * s, 1.2 * s, 0.0, FUR);
        }
    }
    // 鼻・口（ω）・ほっぺ
    ellipse(buf, hx, head_cy + 13.0 * s, 7.5 * s, 5.0 * s, 0.0, INK);
    rect(buf, hx - 0.8 * s, head_cy + 16.0 * s, 1.8 * s, 6.0 * s, INK);
    for side in [-1.0f32, 1.0] {
        let mx = hx + side * 5.0 * s;
        let my = head_cy + 22.0 * s;
        ellipse(buf, mx, my, 5.5 * s, 4.0 * s, 0.0, INK);
        ellipse(buf, mx, my - 1.6 * s, 4.2 * s, 3.2 * s, 0.0, FUR);
        ellipse(buf, hx + side * 33.0 * s, head_cy + 14.0 * s, 7.0 * s, 4.5 * s, 0.0, PINK);
    }
}

/// 二人の間（`cx`）に、足の裏を `base_y` に置いて描く。`fade` 0..1 で丸ごと重ねる。
pub fn draw_panda(buf: &mut [u8], cx: i32, base_y: i32, scale: f32, frame_idx: u64, fade: f32) {
    let fade = fade.clamp(0.0, 1.0);
    if fade <= 0.0 || buf.len() < WIDTH * HEIGHT * 3 {
        return;
    }
    let (x0, y0, x1, y1) = bounds(cx, base_y, scale);
    let (x0, y0) = (x0.max(0) as usize, y0.max(0) as usize);
    let (x1, y1) = ((x1.max(0) as usize).min(WIDTH), (y1.max(0) as usize).min(HEIGHT));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    if fade >= 0.999 {
        draw_opaque(buf, cx as f32, base_y as f32, scale, frame_idx);
        return;
    }
    let mut layer = buf.to_vec();
    draw_opaque(&mut layer, cx as f32, base_y as f32, scale, frame_idx);
    let a = (fade * 256.0) as u32;
    for y in y0..y1 {
        let row = y * WIDTH * 3;
        for i in row + x0 * 3..row + x1 * 3 {
            let (b, l) = (buf[i] as u32, layer[i] as u32);
            buf[i] = ((b * (256 - a) + l * a) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Vec<u8> {
        vec![40u8; WIDTH * HEIGHT * 3]
    }

    #[test]
    fn fade_rises_holds_and_falls() {
        assert_eq!(fade_for(0), 0.0);
        assert!(fade_for(PANDA_FRAMES) < 0.3);
        assert_eq!(fade_for(PANDA_FRAMES / 2), 1.0);
        assert!(fade_for(2) < 0.3);
    }

    #[test]
    fn panda_is_black_and_white_and_stays_in_its_box() {
        let mut buf = frame();
        draw_panda(&mut buf, 640, 468, 1.0, 0, 1.0);
        let (x0, y0, x1, y1) = bounds(640, 468, 1.0);
        let (mut ink, mut fur, mut outside) = (0, 0, 0);
        for y in 0..HEIGHT as i32 {
            for x in 0..WIDTH as i32 {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                let px = [buf[i], buf[i + 1], buf[i + 2]];
                if px == [40, 40, 40] {
                    continue;
                }
                if x < x0 || x >= x1 || y < y0 || y >= y1 {
                    outside += 1;
                }
                if px == INK {
                    ink += 1;
                }
                if px == FUR {
                    fur += 1;
                }
            }
        }
        assert_eq!(outside, 0);
        assert!(ink > 3000, "ink {ink}");
        assert!(fur > 5000, "fur {fur}");
        // 目のまわりは黒、額は白、耳は黒
        let at = |x: i32, y: i32| {
            let i = ((y as usize) * WIDTH + x as usize) * 3;
            [buf[i], buf[i + 1], buf[i + 2]]
        };
        assert_eq!(at(640, 468 - 128 - 30), FUR); // 額
        assert_eq!(at(640 - 36, 468 - 128 - 38), INK); // 左耳
        assert_eq!(at(640 + 19 + 4, 468 - 128 + 6), INK); // 右目のまわり
    }

    #[test]
    fn half_fade_blends_without_touching_pixels_outside_the_box() {
        let mut full = frame();
        draw_panda(&mut full, 640, 468, 1.0, 0, 1.0);
        let mut half = frame();
        draw_panda(&mut half, 640, 468, 1.0, 0, 0.5);
        let i = ((468 - 128 - 30) as usize * WIDTH + 640) * 3;
        assert!(half[i] > 40 && half[i] < full[i]);
        let mut none = frame();
        draw_panda(&mut none, 640, 468, 1.0, 0, 0.0);
        assert_eq!(none, frame());
    }
}
