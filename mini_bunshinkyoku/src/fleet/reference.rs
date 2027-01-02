//! The two transparent costume layers share one photographic reference plane.
//! Position, scale, and camera motion are common to the whole plane.
use crate::stage::{MODEL_LABEL_Y, WIDTH};

pub(super) const SEA_W: usize = 1344;
pub(super) const SEA_H: usize = 756;

type Crop = [u16; 4];

struct Costume {
    crop: Crop,
    rgba: &'static [u8],
}

impl Costume {
    const fn new(packed: &'static [u8]) -> Self {
        let crop = [
            u16::from_le_bytes([packed[0], packed[1]]),
            u16::from_le_bytes([packed[2], packed[3]]),
            u16::from_le_bytes([packed[4], packed[5]]),
            u16::from_le_bytes([packed[6], packed[7]]),
        ];
        let (_, rgba) = packed.split_at(8);
        assert!(crop[2] > 0 && crop[3] > 0);
        assert!(rgba.len() == crop[2] as usize * crop[3] as usize * 4);
        Self { crop, rgba }
    }

    fn draw(&self, rgb: &mut [u8], frame: ReferenceFrame) {
        let [sx, sy, w, h] = self.crop.map(usize::from);
        let left = frame.x(sx as f32);
        let top = frame.y(sy as f32);
        let right = left + w as f32 * frame.scale;
        let bottom = top + h as f32 * frame.scale;
        let x0 = (left.floor() as i32).max(frame.left).max(0);
        let x1 = (right.ceil() as i32).min(frame.right).min(WIDTH as i32);
        let y0 = (top.floor() as i32).max(0);
        let y1 = (bottom.ceil() as i32).min(MODEL_LABEL_Y);
        let inv = frame.scale.recip();

        for y in y0..y1 {
            let ty = ((y as f32 + 0.5 - top) * inv - 0.5).clamp(0.0, (h - 1) as f32);
            let ly = ty as usize;
            let hy = (ly + 1).min(h - 1);
            let v = ty - ly as f32;
            for x in x0..x1 {
                let tx = ((x as f32 + 0.5 - left) * inv - 0.5).clamp(0.0, (w - 1) as f32);
                let lx = tx as usize;
                let hx = (lx + 1).min(w - 1);
                let u = tx - lx as f32;

                let offsets = [
                    (ly * w + lx) * 4,
                    (ly * w + hx) * 4,
                    (hy * w + lx) * 4,
                    (hy * w + hx) * 4,
                ];
                let alpha = offsets.map(|i| self.rgba[i + 3]);
                if alpha == [0; 4] {
                    continue;
                }
                // Weight in premultiplied color space so a transparent edge
                // cannot pick up the color of the original backdrop.
                let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
                let weights =
                    std::array::from_fn::<_, 4, _>(|i| weights[i] * (alpha[i] as f32 / 255.0));
                let keep = (1.0 - weights.iter().sum::<f32>()).max(0.0);
                let dst = (y as usize * WIDTH + x as usize) * 3;
                for c in 0..3 {
                    let color = (0..4).fold(rgb[dst + c] as f32 * keep, |sum, i| {
                        sum + self.rgba[offsets[i] + c] as f32 * weights[i]
                    });
                    rgb[dst + c] = color.round() as u8;
                }
            }
        }
    }
}

const MAC: Costume = Costume::new(include_bytes!("../../assets/fleet_costumes/mac.rgba"));
const PC: Costume = Costume::new(include_bytes!("../../assets/fleet_costumes/pc.rgba"));

#[derive(Clone, Copy)]
pub(crate) struct ReferenceFrame {
    pub(crate) scale: f32,
    left: i32,
    right: i32,
    origin_x: f32,
    origin_y: f32,
}

impl ReferenceFrame {
    pub(crate) fn new(
        center: i32,
        half_width: i32,
        reference_pan: f32,
        zoom: f32,
        bow_y: i32,
    ) -> Self {
        // At the ensemble cue, x=576 is the original photograph's center.
        // Crop both assets with one scale, never a per-costume fit.
        let scale = 0.4 * zoom;
        Self {
            scale,
            left: center - half_width,
            right: center + half_width,
            origin_x: center as f32 - reference_pan * scale,
            origin_y: (262 + bow_y) as f32 - 320.0 * scale,
        }
    }

    pub(crate) fn sea(center: i32, pan: f32, scale: f32) -> Self {
        let origin_x = center as f32 - (SEA_W as f32 * 0.5 + pan * 40.0) * scale;
        Self {
            scale,
            origin_x,
            origin_y: 268.0 - 356.0 * scale,
            left: (origin_x.ceil() as i32).max(0),
            right: ((origin_x + SEA_W as f32 * scale) as i32).min(WIDTH as i32),
        }
    }

    pub(crate) fn paint_sea(self, buf: &mut [u8], rgb: &[u8]) {
        let inv = self.scale.recip();
        let top = (self.origin_y.ceil() as i32).max(0);
        let bottom = (self.y((SEA_H - 1) as f32) as i32).min(crate::stage::HEIGHT as i32);
        // Matte beyond the proscenium. No seams with the old studio on a wide shot.
        let width = self.right - self.left;
        crate::stage::fill_rect(buf, self.left, 0, width, top, [33, 12, 20], 255);
        crate::stage::fill_rect(buf, self.left, bottom, width, crate::stage::HEIGHT as i32 - bottom, [20, 24, 38], 255);
        for y in top..bottom {
            let v = (y as f32 - self.origin_y) * inv;
            for x in self.left..self.right {
                let u = (x as f32 - self.origin_x) * inv;
                let pixel = crate::stage::sample_bilinear::<SEA_W, SEA_H>(rgb, u, v);
                let offset = (y as usize * WIDTH + x as usize) * 3;
                buf[offset..offset + 3].copy_from_slice(&pixel);
            }
        }
    }

    pub(crate) fn x(self, x: f32) -> f32 {
        self.origin_x + x * self.scale
    }

    pub(crate) fn y(self, y: f32) -> f32 {
        self.origin_y + y * self.scale
    }

    pub(crate) fn draw(self, buf: &mut [u8]) {
        MAC.draw(buf, self);
        PC.draw(buf, self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_fleet_has_one_aspect_preserving_reference_frame() {
        let frame = ReferenceFrame::new(1067, 203, 576.0, 1.0, 0);
        let [mac_x, mac_y, _, _] = MAC.crop;
        let [pc_x, pc_y, pc_w, pc_h] = PC.crop;
        let dx = frame.x(pc_x as f32) - frame.x(mac_x as f32);
        let dy = frame.y(pc_y as f32) - frame.y(mac_y as f32);
        assert!((dx - (pc_x - mac_x) as f32 * 0.4).abs() < 0.001);
        assert!((dy - (pc_y as f32 - mac_y as f32) * 0.4).abs() < 0.001);
        assert!(frame.x(mac_x as f32) > frame.left as f32);
        assert!(frame.x((pc_x + pc_w) as f32) < frame.right as f32);
        assert!(frame.y((pc_y + pc_h) as f32) < 410.0);
    }
}
