//! 言語混入モチーフ（中国語・韓国語・一般英単語・ロシア語キリル文字が混ざった行で、二人の間に ~2.5 秒出る）。絵のファイルは使わず、幾何図形で描く。
//!
//! - `LangMotif::China`: 白黒パンダ＋笹（丸を積んだだけにはしない: 白黒の頭・耳・たれ目の黒い目のまわり・鼻と口・ほっぺ・腕と足と肉球・笹）。
//! - `LangMotif::Korea`: 伝統の黒笠「カッ（갓）」をかぶり、赤青の「太極扇（태극선）」を仰ぐ韓国民画風の虎「ホランイ（호랑이）」。
//! - `LangMotif::America`: 七つの光芒の冠をかぶり、右手に揺れる黄金の松明・左手に独立宣言の銘板を掲げ、星条旗の台座に立つ緑青銅の「自由の女神（Statue of Liberty）」。
//! - `LangMotif::Russia`: ふわふわ耳当て帽「ウシャンカ（Ушанка）」と刺繍入りルバシカを着て三角胴の「バラライカ（Балалайка）」を抱えるヒグマ「ミーシカ（Мишка）」＋足元の赤頭巾「マトリョーシカ（Матрёшка）」。
//!
//! いずれも下絵に一旦不透明で描いてから、`fade` で丸ごと重ねる（部品ごとに半透明を重ねて黒が透けるのを避ける）。

use crate::stage::{blend_px, HEIGHT, WIDTH};

/// 言語混入で飛び出すモチーフの種類。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LangMotif {
    #[default]
    China,
    Korea,
    America,
    Russia,
}

impl LangMotif {
    pub fn from_leak_lang(tag: &str) -> Self {
        let t = tag.trim();
        if t.eq_ignore_ascii_case("ko") {
            Self::Korea
        } else if t.eq_ignore_ascii_case("en") {
            Self::America
        } else if t.eq_ignore_ascii_case("ru") {
            Self::Russia
        } else {
            Self::China
        }
    }
}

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

// 韓国モチーフ（民画の虎 호랑이 ＋ 黒笠 갓 ＋ 太極扇 태극선）の色パレット
const TIGER_ORANGE: [u8; 3] = [242, 152, 42];
const TIGER_SHADE: [u8; 3] = [202, 112, 24];
const TIGER_CREAM: [u8; 3] = [250, 244, 232];
const GAT_BLACK: [u8; 3] = [24, 24, 32];
const GAT_MESH: [u8; 3] = [54, 56, 68];
const TAEGEUK_RED: [u8; 3] = [226, 42, 58];
const TAEGEUK_BLUE: [u8; 3] = [22, 92, 208];
const GOLD: [u8; 3] = [245, 202, 68];
const WOOD: [u8; 3] = [176, 124, 62];
const JADE: [u8; 3] = [110, 208, 176];

// アメリカ・英語漏れモチーフ（自由の女神 Statue of Liberty ＋ 黄金の松明 ＋ 星条旗台座）の色パレット
const LIBERTY_MINT: [u8; 3] = [116, 206, 178];
const LIBERTY_SHADE: [u8; 3] = [68, 146, 124];
const LIBERTY_LIGHT: [u8; 3] = [176, 236, 214];
const TORCH_COPPER: [u8; 3] = [184, 122, 64];
const FLAME_ORANGE: [u8; 3] = [255, 128, 32];
const FLAME_CORE: [u8; 3] = [255, 246, 172];
const STONE_BASE: [u8; 3] = [188, 184, 174];
const STONE_SHADE: [u8; 3] = [136, 132, 124];

// ロシア・キリル文字漏れモチーフ（ウシャンカ帽のヒグマ Мишка ＋ 三角胴バラライカ ＋ マトリョーシカ）の色パレット
const BEAR_BROWN: [u8; 3] = [142, 84, 44];
const BEAR_SHADE: [u8; 3] = [102, 56, 28];
const BEAR_MUZZLE: [u8; 3] = [236, 206, 168];
const USHANKA_FUR: [u8; 3] = [172, 178, 190];
const USHANKA_LIGHT: [u8; 3] = [214, 220, 230];
const USHANKA_CROWN: [u8; 3] = [78, 92, 76];
const RUS_RED: [u8; 3] = [216, 38, 52];
const RUS_BLUE: [u8; 3] = [28, 88, 198];
const SPRUCE_LIGHT: [u8; 3] = [230, 178, 102];
const USA_NAVY: [u8; 3] = [28, 64, 152];
const USA_RED: [u8; 3] = [218, 44, 62];
const USA_WHITE: [u8; 3] = [248, 248, 250];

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

/// 任意の三角形の塗りつぶし（王冠の7光芒・トーガのドレープ・松明の炎用）。
fn tri(buf: &mut [u8], p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), c: [u8; 3]) {
    let min_x = p0.0.min(p1.0).min(p2.0).floor() as i32;
    let max_x = p0.0.max(p1.0).max(p2.0).ceil() as i32;
    let min_y = p0.1.min(p1.1).min(p2.1).floor() as i32;
    let max_y = p0.1.max(p1.1).max(p2.1).ceil() as i32;
    let edge = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| -> f32 {
        (p.0 - a.0) * (b.1 - a.1) - (p.1 - a.1) * (b.0 - a.0)
    };
    let area = edge(p0, p1, p2);
    if area.abs() < 0.01 {
        return;
    }
    let sign = area.signum();
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = edge(p1, p2, p) * sign;
            let w1 = edge(p2, p0, p) * sign;
            let w2 = edge(p0, p1, p) * sign;
            if w0 >= -0.001 && w1 >= -0.001 && w2 >= -0.001 {
                blend_px(buf, x, y, c, 255);
            }
        }
    }
}

/// モチーフの外接矩形（x0, y0, x1, y1）。`base_y` は足の裏（机の上の線）。
pub fn bounds(cx: i32, base_y: i32, scale: f32) -> (i32, i32, i32, i32) {
    let s = scale;
    (
        cx - (90.0 * s) as i32,
        base_y - (206.0 * s) as i32,
        cx + (96.0 * s) as i32,
        base_y + (8.0 * s) as i32,
    )
}

/// パンダを不透明で下絵に描く。
fn draw_panda_opaque(buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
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

/// 赤青が噛み合う太極扇（태극선 / Taegeuk Buchae）を描く。
fn draw_taegeuk_fan(buf: &mut [u8], fx: f32, fy: f32, r: f32, tilt: f32, s: f32) {
    if r <= 1.0 {
        return;
    }
    // 竹の持ち手と赤いノリゲ風房飾り（扇の後ろ）
    let (ts, tc) = tilt.sin_cos();
    for step in 0..34 {
        let d = r * 0.75 + (step as f32) * 1.35 * s;
        let px = fx - ts * d;
        let py = fy + tc * d;
        ellipse(buf, px, py, 3.0 * s, 3.0 * s, 0.0, WOOD);
    }
    let tassel_x = fx - ts * (r * 0.75 + 47.0 * s);
    let tassel_y = fy + tc * (r * 0.75 + 47.0 * s);
    ellipse(buf, tassel_x, tassel_y, 3.6 * s, 3.6 * s, 0.0, GOLD);
    ellipse(buf, tassel_x, tassel_y + 6.5 * s, 3.0 * s, 6.5 * s, 0.15, TAEGEUK_RED);

    // 金縁＋墨の外枠つきの丸扇に、S字の太極紋（上＝紅、下＝青、左半円＝紅、右半円＝青）
    let r_ink = r + 3.4 * s;
    let r_gold = r + 2.2 * s;
    let half = r * 0.5;
    let bound = r_ink.ceil() as i32 + 1;
    let (sn, cs) = (-tilt).sin_cos();
    for dy in -bound..=bound {
        for dx in -bound..=bound {
            let x = dx as f32;
            let y = dy as f32;
            let dist2 = x * x + y * y;
            if dist2 > r_ink * r_ink {
                continue;
            }
            let col = if dist2 > r_gold * r_gold {
                INK
            } else if dist2 > r * r {
                GOLD
            } else {
                let u = x * cs - y * sn;
                let v = x * sn + y * cs;
                let d_left2 = (u + half) * (u + half) + v * v;
                let d_right2 = (u - half) * (u - half) + v * v;
                if d_left2 <= half * half {
                    TAEGEUK_RED
                } else if d_right2 <= half * half {
                    TAEGEUK_BLUE
                } else if v < 0.0 {
                    TAEGEUK_RED
                } else {
                    TAEGEUK_BLUE
                }
            };
            blend_px(buf, fx.round() as i32 + dx, fy.round() as i32 + dy, col, 255);
        }
    }
}

/// 韓国モチーフ（黒笠「カッ」をかぶり「太極扇」を仰ぐ民画の虎「ホランイ」）を不透明で下絵に描く。
fn draw_korea_opaque(buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
    let phase = (frame_idx as f32) * 0.24;
    let sway = phase.sin() * 2.0 * s;
    let bx = cx + sway * 0.4;
    let hx = cx + sway;
    let body_cy = base_y - 46.0 * s;
    let head_cy = base_y - 122.0 * s;

    // 1. 左へくるんと伸びて揺れる縞々の虎しっぽ
    let wag = (phase * 1.4).cos() * 3.0 * s;
    for idx in 0..9 {
        let t = idx as f32 / 8.0;
        let tx = bx - (38.0 + 28.0 * t) * s;
        let ty = base_y - (22.0 + 48.0 * t * t) * s + wag * t;
        let col = if idx == 8 {
            TIGER_CREAM
        } else if idx % 2 == 1 {
            INK
        } else {
            TIGER_ORANGE
        };
        ellipse(buf, tx, ty, (8.5 - 1.2 * t) * s, (8.5 - 1.2 * t) * s, 0.0, col);
    }

    // 2. 右手に掲げてパタパタ仰ぐ太極扇（태극선 — 顔の横に丸ごと太極紋が見える位置）
    let fan_tilt = -0.20 + 0.10 * (phase * 1.3).sin();
    draw_taegeuk_fan(buf, bx + 64.0 * s, base_y - 134.0 * s, 23.0 * s, fan_tilt, s);

    // 3. 座った虎の胴体（琥珀オレンジ＋クリーム色の胸当て＋脇の黒縞）
    ellipse(buf, bx, body_cy, 51.0 * s, 49.0 * s, 0.0, TIGER_SHADE);
    ellipse(buf, bx, body_cy - 1.0 * s, 49.0 * s, 47.0 * s, 0.0, TIGER_ORANGE);
    for side in [-1.0f32, 1.0] {
        ellipse(buf, bx + side * 34.0 * s, body_cy - 12.0 * s, 12.0 * s, 3.2 * s, side * 0.25, INK);
        ellipse(buf, bx + side * 36.0 * s, body_cy + 1.0 * s, 13.0 * s, 3.2 * s, side * 0.18, INK);
    }
    ellipse(buf, bx, body_cy + 8.0 * s, 31.0 * s, 32.0 * s, 0.0, TIGER_CREAM);

    // 腕（左腕は膝へ、右腕は太極扇の柄を握る）＋縞模様
    ellipse(buf, bx - 40.0 * s, body_cy + 2.0 * s, 14.5 * s, 29.0 * s, 0.45, TIGER_ORANGE);
    ellipse(buf, bx - 42.0 * s, body_cy - 2.0 * s, 9.5 * s, 2.8 * s, 0.45, INK);
    ellipse(buf, bx - 38.0 * s, body_cy + 8.0 * s, 9.5 * s, 2.8 * s, 0.45, INK);
    ellipse(buf, bx + 43.0 * s, body_cy - 12.0 * s, 14.5 * s, 28.0 * s, -0.78, TIGER_ORANGE);
    ellipse(buf, bx + 43.0 * s, body_cy - 16.0 * s, 9.5 * s, 2.8 * s, -0.78, INK);

    // 足とピンクの肉球
    for side in [-1.0f32, 1.0] {
        let fx = bx + side * 30.0 * s;
        let fy = base_y - 12.0 * s;
        ellipse(buf, fx, fy, 22.0 * s, 14.5 * s, side * 0.22, TIGER_SHADE);
        ellipse(buf, fx, fy - 1.0 * s, 20.0 * s, 13.0 * s, side * 0.22, TIGER_CREAM);
        ellipse(buf, fx + side * 2.5 * s, fy + 1.0 * s, 8.5 * s, 6.5 * s, 0.0, PINK);
        for t in [-1.0f32, 0.0, 1.0] {
            ellipse(buf, fx + side * 2.5 * s + t * 6.8 * s, fy - 8.0 * s, 2.8 * s, 2.8 * s, 0.0, PINK);
        }
    }

    // 4. 丸い虎耳（カッの鍔の下から左右にのぞく）
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 38.0 * s;
        let ey = head_cy - 26.0 * s;
        ellipse(buf, ex, ey, 15.0 * s, 14.0 * s, side * 0.25, INK);
        ellipse(buf, ex - side * 1.0 * s, ey + 1.0 * s, 12.5 * s, 11.5 * s, side * 0.25, TIGER_ORANGE);
        ellipse(buf, ex - side * 1.5 * s, ey + 2.0 * s, 7.0 * s, 6.5 * s, side * 0.25, TIGER_CREAM);
    }

    // 5. 民画風の虎の顔（ふさふさの白い頬毛＋額の「王」縞＋金色の大きな目＋八重歯）
    ellipse(buf, hx, head_cy, 50.0 * s, 40.0 * s, 0.0, TIGER_SHADE);
    ellipse(buf, hx, head_cy - 1.0 * s, 48.0 * s, 38.0 * s, 0.0, TIGER_ORANGE);
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 31.0 * s, head_cy + 11.0 * s, 21.0 * s, 17.0 * s, side * 0.15, TIGER_CREAM);
        // 頬の黒縞（左右2本ずつ）
        ellipse(buf, hx + side * 37.0 * s, head_cy + 6.0 * s, 9.5 * s, 2.5 * s, side * -0.18, INK);
        ellipse(buf, hx + side * 35.0 * s, head_cy + 14.0 * s, 8.5 * s, 2.4 * s, side * 0.12, INK);
    }
    // 額の「王」の虎縞
    rect(buf, hx - 12.0 * s, head_cy - 26.0 * s, 24.0 * s, 3.0 * s, INK);
    rect(buf, hx - 9.0 * s, head_cy - 20.0 * s, 18.0 * s, 2.8 * s, INK);
    rect(buf, hx - 11.0 * s, head_cy - 14.0 * s, 22.0 * s, 2.8 * s, INK);
    rect(buf, hx - 1.8 * s, head_cy - 26.0 * s, 3.6 * s, 14.5 * s, INK);

    // 民画ホランイの大きな金色の目（まばたき付き）
    let blink = frame_idx % 50 >= 47;
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 19.0 * s;
        let ey = head_cy - 1.0 * s;
        ellipse(buf, ex, ey, 10.5 * s, 9.5 * s, 0.0, INK);
        if blink {
            ellipse(buf, ex, ey, 8.5 * s, 7.5 * s, 0.0, TIGER_ORANGE);
            rect(buf, ex - 6.0 * s, ey - 1.0 * s, 12.0 * s, 2.4 * s, INK);
        } else {
            ellipse(buf, ex, ey, 8.6 * s, 7.6 * s, 0.0, GOLD);
            ellipse(buf, ex + side * 0.8 * s, ey, 4.2 * s, 4.8 * s, 0.0, INK);
            ellipse(buf, ex - 2.0 * s, ey - 2.2 * s, 1.8 * s, 1.8 * s, 0.0, TIGER_CREAM);
        }
    }

    // 白い口元（マズル）・鼻・にっこり牙・ほっぺ
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 9.0 * s, head_cy + 16.0 * s, 11.0 * s, 8.5 * s, 0.0, TIGER_CREAM);
        ellipse(buf, hx + side * 32.0 * s, head_cy + 18.0 * s, 6.5 * s, 4.2 * s, 0.0, PINK);
    }
    ellipse(buf, hx, head_cy + 11.0 * s, 7.2 * s, 4.8 * s, 0.0, INK);
    ellipse(buf, hx, head_cy + 10.5 * s, 4.2 * s, 2.5 * s, 0.0, PINK);
    rect(buf, hx - 0.9 * s, head_cy + 14.0 * s, 1.8 * s, 6.0 * s, INK);
    for side in [-1.0f32, 1.0] {
        let mx = hx + side * 6.0 * s;
        let my = head_cy + 20.5 * s;
        ellipse(buf, mx, my, 6.0 * s, 3.8 * s, 0.0, INK);
        ellipse(buf, mx, my - 1.6 * s, 4.6 * s, 3.0 * s, 0.0, TIGER_CREAM);
        // ちょこんと覗く小さな白い虎の牙
        ellipse(buf, hx + side * 9.5 * s, head_cy + 22.5 * s, 2.2 * s, 3.4 * s, 0.0, FUR);
    }

    // 6. 頭上の韓国伝統黒笠「カッ（갓）」（水平に広い馬毛の黒鍔「ヤンテ」・上へわずかに窄まる「チョンモジャ」・顎下で結ぶ琥珀と翡翠の笠紐「カックン」）
    let brim_y = head_cy - 34.0 * s;
    let crown_h = 34.0 * s;
    let crown_y = brim_y - crown_h;
    // 頬の外側から顎下の中央翡翠玉へループする笠紐（갓끈）
    for b in 0..=10 {
        let u = (b as f32 / 5.0) - 1.0; // -1.0 .. +1.0
        let bx_b = hx + u * 44.0 * s;
        let by_b = head_cy + 40.0 * s - (1.0 - u * u) * 0.0 + (u * u - 1.0) * -2.0 * s;
        // U字カテナリー: 端（u=±1）で brim_y + 12*s、中央（u=0）で顎下 head_cy + 42*s
        let arch_y = (brim_y + 12.0 * s) * (u * u) + (head_cy + 42.0 * s) * (1.0 - u * u);
        let _ = by_b;
        let (r_bead, bcol) = if b == 5 {
            (3.6 * s, JADE)
        } else if b % 2 == 0 {
            (2.4 * s, GOLD)
        } else {
            (2.1 * s, TIGER_CREAM)
        };
        ellipse(buf, bx_b, arch_y, r_bead, r_bead, 0.0, bcol);
    }
    ellipse(buf, hx, head_cy + 49.0 * s, 2.2 * s, 4.8 * s, 0.0, TAEGEUK_RED);

    // 水平に大きく張り出した馬毛の黒鍔（양태）
    ellipse(buf, hx, brim_y, 64.0 * s, 7.6 * s, 0.0, GAT_BLACK);
    ellipse(buf, hx, brim_y - 0.3 * s, 57.0 * s, 5.4 * s, 0.0, GAT_MESH);
    ellipse(buf, hx, brim_y, 24.0 * s, 3.6 * s, 0.0, GAT_BLACK);
    // 上に向かってほんのり窄まる韓国伝統の台形山（총모자: 下幅34 -> 上幅27）
    let rows_n = crown_h.round().max(1.0) as i32;
    for ry in 0..rows_n {
        let t = ry as f32 / rows_n as f32; // 0 = top, 1 = bottom
        let hw = (13.5 + 3.5 * t) * s;
        let y = crown_y + ry as f32;
        rect(buf, hx - hw, y, hw * 2.0, 1.4, GAT_BLACK);
        if ry > 3 && ry < rows_n - 5 {
            let mw = (hw - 3.6 * s).max(2.0);
            rect(buf, hx - mw, y, mw * 2.0, 1.4, GAT_MESH);
        }
    }
    ellipse(buf, hx, crown_y, 13.5 * s, 3.6 * s, 0.0, GAT_BLACK);
    ellipse(buf, hx, crown_y, 10.0 * s, 2.4 * s, 0.0, GAT_MESH);
    rect(buf, hx - 17.2 * s, brim_y - 4.8 * s, 34.4 * s, 3.2 * s, TAEGEUK_RED);
    ellipse(buf, hx - 10.0 * s, brim_y - 3.2 * s, 2.6 * s, 2.6 * s, 0.0, GOLD);
}

/// アメリカ・一般英単語漏れモチーフ（七光芒の冠と黄金の松明を掲げる緑青銅の「自由の女神」）を不透明で下絵に描く。
fn draw_america_opaque(buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
    let phase = (frame_idx as f32) * 0.22;
    let sway = phase.sin() * 1.6 * s;
    let bx = cx + sway * 0.35;
    let hx = cx + sway * 0.75;
    let head_cy = base_y - 116.0 * s;

    // 1. 右腕を高く掲げて灯す「自由の松明（Torch of Liberty）」（肩の後ろ側から立ち上げる）
    let tx = bx + 48.0 * s;
    let arm_bob = (phase * 1.2).sin() * 1.2 * s;
    ellipse(buf, bx + 35.0 * s, base_y - 108.0 * s + arm_bob * 0.5, 11.5 * s, 26.0 * s, -0.34, LIBERTY_SHADE);
    ellipse(buf, bx + 36.0 * s, base_y - 109.0 * s + arm_bob * 0.5, 9.5 * s, 24.0 * s, -0.34, LIBERTY_MINT);
    // 袖口のドレープと松明を握る右手
    ellipse(buf, bx + 44.0 * s, base_y - 132.0 * s + arm_bob, 11.5 * s, 6.0 * s, -0.18, LIBERTY_SHADE);
    ellipse(buf, bx + 44.0 * s, base_y - 133.0 * s + arm_bob, 10.0 * s, 5.0 * s, -0.18, LIBERTY_LIGHT);
    rect(buf, tx - 3.0 * s, base_y - 160.0 * s + arm_bob, 6.0 * s, 28.0 * s, TORCH_COPPER);
    ellipse(buf, tx - 1.5 * s, base_y - 142.0 * s + arm_bob, 7.2 * s, 6.2 * s, 0.0, LIBERTY_MINT);
    // 黄金の展望バルコニー（ギャラリー）と火皿
    rect(buf, tx - 11.0 * s, base_y - 164.0 * s + arm_bob, 22.0 * s, 4.2 * s, GOLD);
    rect(buf, tx - 9.0 * s, base_y - 168.5 * s + arm_bob, 18.0 * s, 4.5 * s, TORCH_COPPER);
    for rail in [-6.0f32, -2.0, 2.0, 6.0] {
        rect(buf, tx + rail * s - 0.8 * s, base_y - 168.5 * s + arm_bob, 1.6 * s, 4.5 * s, GOLD);
    }
    // ゆらめく三層の松明の炎（上限 base_y - 199*s で bounds 内に余裕をもって収める）
    let flick = (phase * 2.3).sin() * 2.4 * s;
    let flame_y = base_y - 170.0 * s + arm_bob;
    ellipse(buf, tx, flame_y - 5.5 * s, 9.0 * s, 8.0 * s, 0.0, FLAME_ORANGE);
    tri(
        buf,
        (tx - 9.0 * s, flame_y - 4.0 * s),
        (tx + 9.0 * s, flame_y - 4.0 * s),
        (tx + flick, flame_y - 26.0 * s),
        FLAME_ORANGE,
    );
    ellipse(buf, tx + flick * 0.2, flame_y - 5.0 * s, 6.6 * s, 6.2 * s, 0.0, GOLD);
    tri(
        buf,
        (tx - 6.4 * s, flame_y - 4.0 * s),
        (tx + 6.4 * s, flame_y - 4.0 * s),
        (tx + flick * 0.7, flame_y - 21.0 * s),
        GOLD,
    );
    ellipse(buf, tx + flick * 0.25, flame_y - 4.5 * s, 4.0 * s, 4.2 * s, 0.0, FLAME_CORE);
    tri(
        buf,
        (tx - 3.8 * s, flame_y - 4.0 * s),
        (tx + 3.8 * s, flame_y - 4.0 * s),
        (tx + flick * 0.45, flame_y - 14.5 * s),
        FLAME_CORE,
    );
    // 松明の周りにきらめく金の星粒
    let twinkle = if frame_idx % 12 < 6 { FLAME_CORE } else { GOLD };
    ellipse(buf, tx - 14.0 * s, flame_y - 14.0 * s, 2.2 * s, 2.2 * s, 0.0, twinkle);
    ellipse(buf, tx + 13.5 * s, flame_y - 18.0 * s, 2.0 * s, 2.0 * s, 0.0, GOLD);

    // 2. 古典ローマ風の緑青銅ローブ（トーガ）と斜めサッシュの彫刻ひだ
    tri(
        buf,
        (bx - 33.0 * s, base_y - 96.0 * s),
        (bx + 33.0 * s, base_y - 96.0 * s),
        (bx - 45.0 * s, base_y - 21.0 * s),
        LIBERTY_SHADE,
    );
    tri(
        buf,
        (bx + 33.0 * s, base_y - 96.0 * s),
        (bx + 45.0 * s, base_y - 21.0 * s),
        (bx - 45.0 * s, base_y - 21.0 * s),
        LIBERTY_SHADE,
    );
    tri(
        buf,
        (bx - 30.0 * s, base_y - 95.0 * s),
        (bx + 30.0 * s, base_y - 95.0 * s),
        (bx - 41.0 * s, base_y - 22.0 * s),
        LIBERTY_MINT,
    );
    tri(
        buf,
        (bx + 30.0 * s, base_y - 95.0 * s),
        (bx + 41.0 * s, base_y - 22.0 * s),
        (bx - 41.0 * s, base_y - 22.0 * s),
        LIBERTY_MINT,
    );
    ellipse(buf, bx, base_y - 91.0 * s, 32.0 * s, 14.0 * s, 0.0, LIBERTY_MINT);
    // 縦のドレープひだ（陰影とハイライト）
    for fold in [-22.0f32, -8.0, 7.0, 21.0] {
        rect(buf, bx + fold * s, base_y - 84.0 * s, 3.2 * s, 61.0 * s, LIBERTY_SHADE);
        rect(buf, bx + (fold + 3.4) * s, base_y - 82.0 * s, 2.4 * s, 58.0 * s, LIBERTY_LIGHT);
    }
    // 左肩から右腰へ斜めに掛かるトーガの帯（ストーラ）
    for step in 0..18 {
        let t = step as f32 / 17.0;
        let sx = bx + (-27.0 + 54.0 * t) * s;
        let sy = base_y - (94.0 - 54.0 * t) * s;
        ellipse(buf, sx, sy, 10.5 * s, 6.5 * s, 0.62, LIBERTY_SHADE);
        ellipse(buf, sx, sy - 1.2 * s, 9.2 * s, 5.0 * s, 0.62, LIBERTY_LIGHT);
    }

    // 3. 左腕に抱える独立宣言の銘板（Tabula Ansata: JULY IV の金刻印つき）
    ellipse(buf, bx - 34.0 * s, base_y - 68.0 * s, 13.0 * s, 24.0 * s, 0.32, LIBERTY_SHADE);
    ellipse(buf, bx - 33.0 * s, base_y - 68.0 * s, 11.0 * s, 22.0 * s, 0.32, LIBERTY_MINT);
    // 銘板本体（少し傾いた石板＋金のローマ数字刻印バー）
    let tab_x = bx - 32.0 * s;
    let tab_y = base_y - 60.0 * s;
    ellipse(buf, tab_x, tab_y, 17.0 * s, 23.0 * s, -0.24, INK);
    ellipse(buf, tab_x, tab_y, 15.2 * s, 21.2 * s, -0.24, LIBERTY_SHADE);
    ellipse(buf, tab_x + 0.5 * s, tab_y - 0.5 * s, 13.0 * s, 18.8 * s, -0.24, LIBERTY_LIGHT);
    rect(buf, tab_x - 7.5 * s, tab_y - 7.0 * s, 15.0 * s, 2.6 * s, GOLD);
    rect(buf, tab_x - 6.0 * s, tab_y - 1.5 * s, 12.0 * s, 2.4 * s, GOLD);
    rect(buf, tab_x - 5.0 * s, tab_y + 4.0 * s, 10.0 * s, 2.2 * s, LIBERTY_SHADE);
    // 銘板の外縁をそっと支える左手の指
    ellipse(buf, tab_x - 12.5 * s, tab_y + 2.0 * s, 6.2 * s, 4.8 * s, 0.15, LIBERTY_MINT);

    // 4. 七つの光芒が放射する太陽冠（7-Spiked Sunburst Crown）と彫刻の髪
    let hub_x = hx;
    let hub_y = head_cy - 18.0 * s;
    for k in -3..=3i32 {
        let ang = (k as f32) * 0.235;
        let (sn, cs) = ang.sin_cos();
        let tip_r = (61.0 - (k.abs() as f32) * 2.8) * s;
        let base_r = 31.0 * s;
        let half_w = 5.8 * s;
        let tip = (hub_x + sn * tip_r, hub_y - cs * tip_r);
        let b_left = (hub_x + sn * base_r - cs * half_w, hub_y - cs * base_r - sn * half_w);
        let b_right = (hub_x + sn * base_r + cs * half_w, hub_y - cs * base_r + sn * half_w);
        let b_mid = (hub_x + sn * base_r, hub_y - cs * base_r);
        tri(buf, b_left, b_right, tip, LIBERTY_SHADE);
        tri(buf, b_left, b_mid, tip, LIBERTY_LIGHT);
    }

    // 首元と左右のウェーブした銅の巻き毛
    rect(buf, hx - 10.0 * s, head_cy + 24.0 * s, 20.0 * s, 14.0 * s, LIBERTY_SHADE);
    rect(buf, hx - 8.0 * s, head_cy + 24.0 * s, 16.0 * s, 12.0 * s, LIBERTY_MINT);
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 32.0 * s, head_cy - 4.0 * s, 11.0 * s, 15.0 * s, side * 0.2, LIBERTY_SHADE);
        ellipse(buf, hx + side * 30.0 * s, head_cy + 10.0 * s, 9.5 * s, 12.0 * s, side * -0.15, LIBERTY_SHADE);
    }

    // 5. 端正で愛嬌のある緑青銅の顔立ち（まばたき・通った鼻筋・微笑み）
    ellipse(buf, hx, head_cy, 34.5 * s, 31.5 * s, 0.0, LIBERTY_SHADE);
    ellipse(buf, hx, head_cy - 0.8 * s, 32.5 * s, 29.5 * s, 0.0, LIBERTY_MINT);
    // 額の上を縁取る銅のウェーブ前髪と冠の展望窓アーチ帯（Diadem）
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 18.0 * s, head_cy - 21.0 * s, 16.0 * s, 7.5 * s, side * 0.22, LIBERTY_SHADE);
    }
    ellipse(buf, hx, head_cy - 25.0 * s, 33.5 * s, 9.5 * s, 0.0, LIBERTY_SHADE);
    ellipse(buf, hx, head_cy - 25.5 * s, 31.5 * s, 7.8 * s, 0.0, LIBERTY_LIGHT);
    rect(buf, hx - 29.0 * s, head_cy - 21.0 * s, 58.0 * s, 2.4 * s, GOLD);
    // 冠に並ぶ展望窓のアーチ（5窓）
    for w_idx in -2..=2i32 {
        let wx = hx + (w_idx as f32) * 10.2 * s;
        let wy = head_cy - 25.5 * s;
        ellipse(buf, wx, wy, 3.0 * s, 3.8 * s, 0.0, INK);
        rect(buf, wx - 2.6 * s, wy + 1.5 * s, 5.2 * s, 1.5 * s, GOLD);
    }

    // 目・眉・彫刻の鼻筋・ほっぺ・微笑み
    let blink = frame_idx % 50 >= 47;
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 13.5 * s;
        let ey = head_cy - 3.0 * s;
        rect(buf, ex - 6.5 * s, ey - 8.2 * s, 13.0 * s, 2.2 * s, LIBERTY_SHADE);
        if blink {
            rect(buf, ex - 5.5 * s, ey - 0.8 * s, 11.0 * s, 2.2 * s, INK);
        } else {
            ellipse(buf, ex, ey, 6.2 * s, 5.4 * s, 0.0, USA_WHITE);
            ellipse(buf, ex + side * 0.6 * s, ey, 3.5 * s, 4.0 * s, 0.0, INK);
            ellipse(buf, ex - 1.4 * s, ey - 1.5 * s, 1.4 * s, 1.4 * s, 0.0, USA_WHITE);
        }
        ellipse(buf, hx + side * 21.5 * s, head_cy + 9.5 * s, 5.2 * s, 3.2 * s, 0.0, PINK);
    }
    // 鼻筋のハイライトと影
    rect(buf, hx - 1.6 * s, head_cy - 4.0 * s, 2.4 * s, 12.0 * s, LIBERTY_LIGHT);
    rect(buf, hx + 0.8 * s, head_cy - 3.0 * s, 1.8 * s, 11.0 * s, LIBERTY_SHADE);
    ellipse(buf, hx, head_cy + 8.2 * s, 3.6 * s, 2.2 * s, 0.0, LIBERTY_SHADE);
    // 穏やかな微笑み
    ellipse(buf, hx, head_cy + 16.0 * s, 8.2 * s, 4.2 * s, 0.0, INK);
    ellipse(buf, hx, head_cy + 14.5 * s, 8.4 * s, 3.8 * s, 0.0, LIBERTY_MINT);

    // 6. 花崗岩の二段ペデスタル（台座）＋ 星条旗エンブレム（Stars & Stripes Shield）
    rect(buf, bx - 44.0 * s, base_y - 22.0 * s, 88.0 * s, 13.0 * s, STONE_SHADE);
    rect(buf, bx - 42.0 * s, base_y - 21.0 * s, 84.0 * s, 11.0 * s, STONE_BASE);
    rect(buf, bx - 54.0 * s, base_y - 10.0 * s, 108.0 * s, 10.0 * s, STONE_SHADE);
    rect(buf, bx - 52.0 * s, base_y - 9.0 * s, 104.0 * s, 8.0 * s, STONE_BASE);

    // 台座正面の星条旗シールド（金縁＋紺地カントンの白星＋赤白ストライプ）
    rect(buf, bx - 17.5 * s, base_y - 21.5 * s, 35.0 * s, 19.5 * s, GOLD);
    for st_i in 0..7i32 {
        let sx = bx - 15.4 * s + (st_i as f32) * 4.4 * s;
        let col = if st_i % 2 == 0 { USA_RED } else { USA_WHITE };
        rect(buf, sx, base_y - 12.5 * s, 4.4 * s, 8.8 * s, col);
    }
    rect(buf, bx - 15.4 * s, base_y - 19.8 * s, 30.8 * s, 7.6 * s, USA_NAVY);
    for star_x in [-10.5f32, -5.2, 0.0, 5.2, 10.5] {
        ellipse(buf, bx + star_x * s, base_y - 16.0 * s, 1.3 * s, 1.3 * s, 0.0, USA_WHITE);
    }
}

/// 三角胴の木製ロシア民族楽器「バラライカ（Балалайка）」を描く。
fn draw_balalaika(buf: &mut [u8], bx: f32, by: f32, tilt: f32, s: f32) {
    let (sn, cs) = tilt.sin_cos();
    let rot_pt = |u: f32, v: f32| -> (f32, f32) { (bx + u * cs - v * sn, by + u * sn + v * cs) };

    // 細長いネックと角度のついた3ペグのヘッド（上へ伸びる）
    for step in 0..42 {
        let v = -(16.0 + step as f32 * 1.55) * s;
        let (px, py) = rot_pt(0.0, v);
        ellipse(buf, px, py, 2.7 * s, 2.2 * s, tilt, BEAR_SHADE);
        if step % 7 == 3 && step < 34 {
            ellipse(buf, px, py, 2.9 * s, 1.1 * s, tilt, GOLD);
        }
    }
    for (du, dv) in [(-4.2f32, -80.0f32), (4.2, -82.5), (-4.0, -86.0)] {
        let (px, py) = rot_pt(du * s, dv * s);
        ellipse(buf, px, py, 2.0 * s, 2.0 * s, 0.0, GOLD);
    }
    let (hx, hy) = rot_pt(0.0, -83.5 * s);
    ellipse(buf, hx, hy, 3.8 * s, 6.2 * s, tilt + 0.12, BEAR_SHADE);

    // 正三角形のバラライカ胴（外縁 BEAR_SHADE → トウヒ材 SPRUCE_LIGHT → 右半分のべっ甲ピックガード WOOD）
    tri(
        buf,
        rot_pt(0.0, -29.0 * s),
        rot_pt(-26.0 * s, 21.5 * s),
        rot_pt(26.0 * s, 21.5 * s),
        BEAR_SHADE,
    );
    tri(
        buf,
        rot_pt(0.0, -24.5 * s),
        rot_pt(-22.2 * s, 18.5 * s),
        rot_pt(22.2 * s, 18.5 * s),
        SPRUCE_LIGHT,
    );
    tri(
        buf,
        rot_pt(1.2 * s, -21.5 * s),
        rot_pt(1.2 * s, 5.5 * s),
        rot_pt(14.5 * s, 5.5 * s),
        WOOD,
    );

    // 丸いサウンドホール・ロゼッタ飾り・ブリッジ・滑らかな3本の弦
    let (shx, shy) = rot_pt(0.0, 3.0 * s);
    ellipse(buf, shx, shy, 5.6 * s, 5.6 * s, 0.0, RUS_RED);
    ellipse(buf, shx, shy, 4.2 * s, 4.2 * s, 0.0, INK);
    let (brx, bry) = rot_pt(0.0, 13.0 * s);
    ellipse(buf, brx, bry, 9.2 * s, 1.8 * s, tilt, BEAR_SHADE);
    for su in [-1.5f32, 0.0, 1.5] {
        for st in 0..108 {
            let v = (13.0 - st as f32 * 0.9) * s;
            let (sx, sy) = rot_pt(su * s * 0.78, v);
            blend_px(buf, sx.round() as i32, sy.round() as i32, GOLD, 185);
        }
    }
}

/// 左手そばでちょこんと揺れる赤頭巾のミニ「マトリョーシカ（Матрёшка）」を描く。
fn draw_matryoshka(buf: &mut [u8], mx: f32, base_y: f32, rock: f32, frame_idx: u64, s: f32) {
    // くびれのある木製だるま型シルエット（下胴＋上頭、真っ赤なバブーシュカ頭巾）
    let lower_y = base_y - 18.0 * s;
    let upper_y = base_y - 40.0 * s + rock * 0.3;
    let ux = mx + rock;
    ellipse(buf, mx, lower_y, 17.5 * s, 19.5 * s, 0.0, INK);
    ellipse(buf, mx, lower_y, 16.0 * s, 18.0 * s, 0.0, RUS_RED);
    ellipse(buf, ux, upper_y, 14.5 * s, 15.5 * s, 0.0, INK);
    ellipse(buf, ux, upper_y, 13.0 * s, 14.0 * s, 0.0, RUS_RED);

    // 頭巾の白い水玉模様と顎元の結びリボン
    for (dx, dy) in [(-9.5f32, -5.0f32), (9.5, -5.0), (-11.0, 3.0), (11.0, 3.0), (0.0, -11.2)] {
        ellipse(buf, ux + dx * s, upper_y + dy * s, 1.5 * s, 1.5 * s, 0.0, FUR);
    }
    ellipse(buf, ux - 3.5 * s, upper_y + 12.2 * s, 3.2 * s, 2.0 * s, -0.35, GOLD);
    ellipse(buf, ux + 3.5 * s, upper_y + 12.2 * s, 3.2 * s, 2.0 * s, 0.35, GOLD);

    // 丸いクリーム色の顔・金色の前髪・ぱっちり目・赤いほっぺ
    ellipse(buf, ux, upper_y + 1.0 * s, 9.2 * s, 8.8 * s, 0.0, TIGER_CREAM);
    ellipse(buf, ux - 3.2 * s, upper_y - 5.2 * s, 4.8 * s, 2.4 * s, -0.25, GOLD);
    ellipse(buf, ux + 3.2 * s, upper_y - 5.2 * s, 4.8 * s, 2.4 * s, 0.25, GOLD);
    let blink = (frame_idx + 19) % 55 >= 52;
    for side in [-1.0f32, 1.0] {
        let ex = ux + side * 3.6 * s;
        let ey = upper_y + 0.8 * s;
        if blink {
            rect(buf, ex - 1.8 * s, ey, 3.6 * s, 1.2 * s, INK);
        } else {
            ellipse(buf, ex, ey, 1.7 * s, 2.0 * s, 0.0, INK);
            ellipse(buf, ex - 0.5 * s, ey - 0.6 * s, 0.7 * s, 0.7 * s, 0.0, FUR);
        }
        ellipse(buf, ux + side * 5.8 * s, upper_y + 3.8 * s, 2.2 * s, 1.5 * s, 0.0, PINK);
    }
    ellipse(buf, ux, upper_y + 4.6 * s, 2.0 * s, 1.2 * s, 0.0, RUS_RED);

    // お腹のホフロマ塗り風・金色前掛けと赤い花＋緑の葉
    ellipse(buf, mx, lower_y + 2.0 * s, 10.5 * s, 11.5 * s, 0.0, GOLD);
    ellipse(buf, mx - 4.5 * s, lower_y + 3.5 * s, 4.0 * s, 2.0 * s, -0.45, BAMBOO);
    ellipse(buf, mx + 4.5 * s, lower_y + 3.5 * s, 4.0 * s, 2.0 * s, 0.45, BAMBOO);
    for a in 0..5 {
        let ang = (a as f32) * std::f32::consts::TAU / 5.0;
        ellipse(
            buf,
            mx + ang.cos() * 3.2 * s,
            lower_y + 1.5 * s + ang.sin() * 3.2 * s,
            2.4 * s,
            2.4 * s,
            0.0,
            RUS_RED,
        );
    }
    ellipse(buf, mx, lower_y + 1.5 * s, 2.0 * s, 2.0 * s, 0.0, FUR);
}

/// ロシアモチーフ（耳当て毛皮帽ウシャンカ＋刺繍ルバシカ＋バラライカのヒグマ「ミーシカ」＋ミニマトリョーシカ）を不透明で下絵に描く。
fn draw_russia_opaque(buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
    let phase = (frame_idx as f32) * 0.22;
    let sway = phase.sin() * 2.2 * s;
    let bx = cx + sway * 0.45;
    let hx = cx + sway;
    let body_cy = base_y - 46.0 * s;
    let head_cy = base_y - 120.0 * s;

    // 1. 座ったヒグマの胴体（深紅のロシア民族衣装ルバシカ／コソヴォロートカ＋金刺繍帯）
    ellipse(buf, bx, body_cy, 51.0 * s, 48.0 * s, 0.0, BEAR_SHADE);
    ellipse(buf, bx, body_cy - 1.0 * s, 49.0 * s, 46.0 * s, 0.0, RUS_RED);
    // コソヴォロートカ特有の左寄り縦前立てとスラヴ金刺繍＋腰の金帯
    rect(buf, bx - 13.0 * s, body_cy - 34.0 * s, 7.5 * s, 44.0 * s, GOLD);
    for k in 0..5 {
        let dy = body_cy - (29.0 - k as f32 * 8.0) * s;
        ellipse(buf, bx - 9.2 * s, dy, 2.0 * s, 2.0 * s, 0.0, RUS_BLUE);
        ellipse(buf, bx - 9.2 * s, dy + 4.0 * s, 1.6 * s, 1.6 * s, 0.0, FUR);
    }
    rect(buf, bx - 44.0 * s, body_cy + 10.0 * s, 88.0 * s, 6.5 * s, GOLD);
    rect(buf, bx - 44.0 * s, body_cy + 12.2 * s, 88.0 * s, 2.0 * s, RUS_BLUE);
    // 胸元の白・青・赤ロシア三色旗リボンバッジ
    rect(buf, bx + 9.0 * s, body_cy - 17.0 * s, 15.0 * s, 3.4 * s, FUR);
    rect(buf, bx + 9.0 * s, body_cy - 13.6 * s, 15.0 * s, 3.4 * s, RUS_BLUE);
    rect(buf, bx + 9.0 * s, body_cy - 10.2 * s, 15.0 * s, 3.4 * s, RUS_RED);
    rect(buf, bx + 8.2 * s, body_cy - 17.8 * s, 16.6 * s, 1.0 * s, GOLD);

    // どっしり座った熊の足とベージュの肉球
    for side in [-1.0f32, 1.0] {
        let fx = bx + side * 29.0 * s;
        let fy = base_y - 12.0 * s;
        ellipse(buf, fx, fy, 22.0 * s, 14.5 * s, side * 0.22, BEAR_SHADE);
        ellipse(buf, fx, fy - 1.0 * s, 20.0 * s, 13.0 * s, side * 0.22, BEAR_BROWN);
        ellipse(buf, fx + side * 2.5 * s, fy + 1.2 * s, 8.8 * s, 6.5 * s, 0.0, BEAR_MUZZLE);
        for t in [-1.0f32, 0.0, 1.0] {
            ellipse(buf, fx + side * 2.5 * s + t * 6.6 * s, fy - 7.8 * s, 2.8 * s, 2.8 * s, 0.0, BEAR_MUZZLE);
        }
    }

    // 2. 左手そば（下部ステータス帯より上で全身くっきり見える高さ）に抱えた赤頭巾マトリョーシカ
    ellipse(buf, bx - 39.0 * s, body_cy - 2.0 * s, 14.0 * s, 25.0 * s, 0.45, RUS_RED);
    let m_rock = (phase * 1.35).cos() * 1.6 * s;
    draw_matryoshka(buf, bx - 54.0 * s, base_y - 26.0 * s, m_rock, frame_idx, s);
    ellipse(buf, bx - 40.0 * s, body_cy + 14.0 * s, 10.5 * s, 9.0 * s, 0.20, BEAR_BROWN);

    // 3. 右手前に構えた三角胴のバラライカ（Балалайка）＋弦をかき鳴らす右手
    let b_tilt = 0.20 + 0.05 * (phase * 1.4).sin();
    let strum = (phase * 2.6).sin() * 2.0 * s;
    draw_balalaika(buf, bx + 48.0 * s, base_y - 68.0 * s, b_tilt, s);
    ellipse(buf, bx + 33.0 * s, body_cy - 7.0 * s, 13.0 * s, 22.0 * s, -0.78, RUS_RED);
    ellipse(buf, bx + 41.0 * s, body_cy - 14.0 * s + strum, 10.0 * s, 8.5 * s, -0.35, BEAR_SHADE);
    ellipse(buf, bx + 41.0 * s, body_cy - 14.5 * s + strum, 8.8 * s, 7.4 * s, -0.35, BEAR_BROWN);

    // 4. 丸いヒグマの耳（ウシャンカの両脇からのぞく）
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 39.0 * s;
        let ey = head_cy - 30.0 * s;
        ellipse(buf, ex, ey, 14.0 * s, 14.0 * s, 0.0, BEAR_SHADE);
        ellipse(buf, ex, ey, 11.8 * s, 11.8 * s, 0.0, BEAR_BROWN);
        ellipse(buf, ex, ey + 1.0 * s, 6.2 * s, 6.2 * s, 0.0, BEAR_MUZZLE);
    }

    // 5. ミーシカの丸くて優しいヒグマ顔
    ellipse(buf, hx, head_cy, 48.0 * s, 40.0 * s, 0.0, BEAR_SHADE);
    ellipse(buf, hx, head_cy - 1.0 * s, 46.0 * s, 38.0 * s, 0.0, BEAR_BROWN);
    for side in [-1.0f32, 1.0] {
        ellipse(buf, hx + side * 24.0 * s, head_cy + 11.0 * s, 21.0 * s, 17.0 * s, 0.0, BEAR_BROWN);
    }
    // ぷっくりしたベージュの口周り（マズル）・黒い鼻・にっこり口・ほっぺ
    ellipse(buf, hx, head_cy + 14.5 * s, 20.0 * s, 14.5 * s, 0.0, BEAR_MUZZLE);
    ellipse(buf, hx, head_cy + 8.5 * s, 8.2 * s, 5.6 * s, 0.0, INK);
    ellipse(buf, hx - 2.0 * s, head_cy + 7.2 * s, 2.5 * s, 1.4 * s, -0.2, SHADE);
    rect(buf, hx - 1.0 * s, head_cy + 13.0 * s, 2.0 * s, 6.5 * s, INK);
    for side in [-1.0f32, 1.0] {
        let mx = hx + side * 5.8 * s;
        let my = head_cy + 19.5 * s;
        ellipse(buf, mx, my, 5.8 * s, 3.8 * s, 0.0, INK);
        ellipse(buf, mx, my - 1.6 * s, 4.4 * s, 3.0 * s, 0.0, BEAR_MUZZLE);
        ellipse(buf, hx + side * 31.0 * s, head_cy + 13.5 * s, 6.8 * s, 4.4 * s, 0.0, PINK);
    }
    // つぶらな瞳（まばたき付き）
    let blink = frame_idx % 50 >= 47;
    for side in [-1.0f32, 1.0] {
        let ex = hx + side * 17.5 * s;
        let ey = head_cy - 2.0 * s;
        if blink {
            rect(buf, ex - 5.0 * s, ey - 1.0 * s, 10.0 * s, 2.4 * s, INK);
        } else {
            ellipse(buf, ex, ey, 6.2 * s, 6.8 * s, 0.0, INK);
            ellipse(buf, ex - 1.8 * s, ey - 2.0 * s, 2.0 * s, 2.0 * s, 0.0, FUR);
            ellipse(buf, ex + 1.4 * s, ey + 1.8 * s, 1.0 * s, 1.0 * s, 0.0, FUR);
        }
    }

    // 6. ロシアの冬帽「ウシャンカ（Ушанка）」（両頬の横に垂れるふわふわ耳当て＋もこもこ前庇＋金縁の赤い星章）
    let hat_y = head_cy - 32.0 * s;
    // オリーブ色のキルティング頭頂部
    ellipse(buf, hx, hat_y - 10.0 * s, 40.0 * s, 19.0 * s, 0.0, INK);
    ellipse(buf, hx, hat_y - 10.0 * s, 38.0 * s, 17.5 * s, 0.0, USHANKA_CROWN);
    // 両脇に垂れ下がるもこもこ毛皮の耳当てフラップ（揺れに追従）
    let flap_sway = (phase * 1.2).sin() * 1.5 * s;
    for side in [-1.0f32, 1.0] {
        let fx = hx + side * 44.5 * s + flap_sway * 0.4;
        let fy = hat_y + 21.0 * s;
        ellipse(buf, fx, fy, 10.5 * s, 22.0 * s, side * -0.10, INK);
        ellipse(buf, fx, fy, 9.0 * s, 20.5 * s, side * -0.10, USHANKA_FUR);
        ellipse(buf, fx - side * 1.5 * s, fy - 3.0 * s, 6.0 * s, 14.5 * s, side * -0.10, USHANKA_LIGHT);
        // 耳当て先端の結び紐
        rect(buf, fx - 1.0 * s, fy + 19.5 * s, 2.0 * s, 7.5 * s, INK);
    }
    // 分厚くもこもこした銀灰色の羊毛フロントバイザー（丸い毛束を重ねて毛皮感を出す）
    ellipse(buf, hx, hat_y - 1.0 * s, 45.0 * s, 14.5 * s, 0.0, INK);
    ellipse(buf, hx, hat_y - 1.0 * s, 43.2 * s, 12.8 * s, 0.0, USHANKA_FUR);
    for p in -3i32..=3 {
        let px = hx + (p as f32) * 11.0 * s;
        let py = hat_y - 1.5 * s + ((p.abs() % 2) as f32) * 1.2 * s;
        ellipse(buf, px, py, 9.5 * s, 9.8 * s, 0.0, USHANKA_LIGHT);
    }
    // 正面の金縁・赤い五芒星コカルダ（帽章）
    let star_y = hat_y - 2.0 * s;
    ellipse(buf, hx, star_y, 8.2 * s, 8.2 * s, 0.0, GOLD);
    ellipse(buf, hx, star_y, 6.6 * s, 6.6 * s, 0.0, USHANKA_FUR);
    for k in 0..5 {
        let ang = -std::f32::consts::FRAC_PI_2 + (k as f32) * std::f32::consts::TAU / 5.0;
        ellipse(
            buf,
            hx + ang.cos() * 3.0 * s,
            star_y + ang.sin() * 3.0 * s,
            2.4 * s,
            4.2 * s,
            ang + std::f32::consts::FRAC_PI_2,
            RUS_RED,
        );
    }
    ellipse(buf, hx, star_y, 2.8 * s, 2.8 * s, 0.0, RUS_RED);
}

fn draw_opaque_for(motif: LangMotif, buf: &mut [u8], cx: f32, base_y: f32, s: f32, frame_idx: u64) {
    match motif {
        LangMotif::China => draw_panda_opaque(buf, cx, base_y, s, frame_idx),
        LangMotif::Korea => draw_korea_opaque(buf, cx, base_y, s, frame_idx),
        LangMotif::America => draw_america_opaque(buf, cx, base_y, s, frame_idx),
        LangMotif::Russia => draw_russia_opaque(buf, cx, base_y, s, frame_idx),
    }
}

/// 二人の間（`cx`）に、足の裏を `base_y` に置いて指定モチーフを描く。`fade` 0..1 で丸ごと重ねる。
pub fn draw_motif(
    buf: &mut [u8],
    cx: i32,
    base_y: i32,
    scale: f32,
    frame_idx: u64,
    fade: f32,
    motif: LangMotif,
) {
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
        draw_opaque_for(motif, buf, cx as f32, base_y as f32, scale, frame_idx);
        return;
    }
    let mut layer = buf.to_vec();
    draw_opaque_for(motif, &mut layer, cx as f32, base_y as f32, scale, frame_idx);
    let a = (fade * 256.0) as u32;
    for y in y0..y1 {
        let row = y * WIDTH * 3;
        for i in row + x0 * 3..row + x1 * 3 {
            let (b, l) = (buf[i] as u32, layer[i] as u32);
            buf[i] = ((b * (256 - a) + l * a) >> 8) as u8;
        }
    }
}

/// 二人の間（`cx`）に、足の裏を `base_y` に置いてパンダを描く。`fade` 0..1 で丸ごと重ねる。
pub fn draw_panda(buf: &mut [u8], cx: i32, base_y: i32, scale: f32, frame_idx: u64, fade: f32) {
    draw_motif(buf, cx, base_y, scale, frame_idx, fade, LangMotif::China);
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
    fn korean_tiger_wears_gat_holds_taegeuk_fan_and_stays_in_bounds() {
        assert_eq!(LangMotif::from_leak_lang("ko"), LangMotif::Korea);
        assert_eq!(LangMotif::from_leak_lang("zh"), LangMotif::China);
        assert_eq!(LangMotif::from_leak_lang(""), LangMotif::China);

        let mut buf = frame();
        draw_motif(&mut buf, 640, 468, 1.0, 0, 1.0, LangMotif::Korea);
        let (x0, y0, x1, y1) = bounds(640, 468, 1.0);
        let (mut orange, mut gat, mut red, mut blue, mut outside) = (0, 0, 0, 0, 0);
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
                if px == TIGER_ORANGE {
                    orange += 1;
                } else if px == GAT_BLACK || px == GAT_MESH {
                    gat += 1;
                } else if px == TAEGEUK_RED {
                    red += 1;
                } else if px == TAEGEUK_BLUE {
                    blue += 1;
                }
            }
        }
        assert_eq!(outside, 0, "Korean motif must fit strictly inside bounds()");
        assert!(orange > 3500, "tiger fur {orange}");
        assert!(gat > 1500, "gat horsehair hat {gat}");
        assert!(red > 500, "taegeuk crimson {red}");
        assert!(blue > 500, "taegeuk cobalt blue {blue}");
    }

    #[test]
    fn statue_of_liberty_wears_seven_spike_crown_raises_torch_and_stays_in_bounds() {
        assert_eq!(LangMotif::from_leak_lang("en"), LangMotif::America);
        assert_eq!(LangMotif::from_leak_lang("EN"), LangMotif::America);

        for f_idx in [0u64, 15, 37, 48] {
            let mut buf = frame();
            draw_motif(&mut buf, 640, 468, 1.0, f_idx, 1.0, LangMotif::America);
            let (x0, y0, x1, y1) = bounds(640, 468, 1.0);
            let (mut verdigris, mut flame, mut navy, mut usa_red, mut outside) = (0, 0, 0, 0, 0);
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
                    if px == LIBERTY_MINT || px == LIBERTY_SHADE || px == LIBERTY_LIGHT {
                        verdigris += 1;
                    } else if px == FLAME_ORANGE || px == FLAME_CORE || px == GOLD {
                        flame += 1;
                    } else if px == USA_NAVY {
                        navy += 1;
                    } else if px == USA_RED {
                        usa_red += 1;
                    }
                }
            }
            assert_eq!(outside, 0, "Statue of Liberty must fit strictly inside bounds() at frame {f_idx}");
            assert!(verdigris > 4500, "verdigris copper {verdigris}");
            assert!(flame > 350, "torch flame & gold {flame}");
            assert!(navy > 120, "stars & stripes navy canton {navy}");
            assert!(usa_red > 100, "stars & stripes crimson stripes {usa_red}");
        }
    }

    #[test]
    fn russian_mishka_wears_ushanka_holds_balalaika_with_matryoshka_and_stays_in_bounds() {
        assert_eq!(LangMotif::from_leak_lang("ru"), LangMotif::Russia);
        assert_eq!(LangMotif::from_leak_lang("RU"), LangMotif::Russia);

        for f_idx in [0u64, 14, 33, 48] {
            let mut buf = frame();
            draw_motif(&mut buf, 640, 468, 1.0, f_idx, 1.0, LangMotif::Russia);
            let (x0, y0, x1, y1) = bounds(640, 468, 1.0);
            let (mut bear, mut ushanka, mut tunic_red, mut spruce, mut outside) = (0, 0, 0, 0, 0);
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
                    if px == BEAR_BROWN || px == BEAR_SHADE || px == BEAR_MUZZLE {
                        bear += 1;
                    } else if px == USHANKA_FUR || px == USHANKA_LIGHT || px == USHANKA_CROWN {
                        ushanka += 1;
                    } else if px == RUS_RED {
                        tunic_red += 1;
                    } else if px == SPRUCE_LIGHT {
                        spruce += 1;
                    }
                }
            }
            assert_eq!(outside, 0, "Russian motif must fit strictly inside bounds() at frame {f_idx}");
            assert!(bear > 3000, "mishka bear fur {bear}");
            assert!(ushanka > 1800, "ushanka fur hat {ushanka}");
            assert!(tunic_red > 3000, "kosovorotka tunic & matryoshka scarf {tunic_red}");
            assert!(spruce > 280, "triangular balalaika spruce body {spruce}");
        }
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
