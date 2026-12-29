//! Opt-in fleet costumes. Drawn behind the existing cast, inside the studio crop.
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};

use crate::layout::CENTRE_W;
use crate::stage::{blend_px, fill_rect, FPS};

static SWITCHES: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
static ENV_ON: OnceLock<bool> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);

pub fn set_work_dir(dir: PathBuf) {
    let _ = SWITCHES.set((dir.join("fleet_decor.on"), dir.join("fleet_decor.off")));
}

pub(crate) fn enabled(frame_idx: u64) -> bool {
    let env_on = *ENV_ON.get_or_init(|| {
        std::env::var("FLEET_DECOR").is_ok_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "yes" | "true" | "on"
            )
        })
    });
    if frame_idx % FPS as u64 == 0 {
        let on = SWITCHES
            .get()
            .map_or(env_on, |(on, off)| !off.exists() && (env_on || on.exists()));
        ON.store(on, Ordering::Relaxed);
    }
    ON.load(Ordering::Relaxed)
}

fn line(
    buf: &mut [u8],
    from: (i32, i32),
    to: (i32, i32),
    color: [u8; 3],
    alpha: u8,
    studio_left: i32,
) {
    let (mut x, mut y) = from;
    let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
    let (sx, sy) = ((to.0 - x).signum(), (to.1 - y).signum());
    let mut error = dx + dy;
    loop {
        if (studio_left..studio_left + CENTRE_W).contains(&x) {
            blend_px(buf, x, y, color, alpha);
        }
        if (x, y) == to {
            break;
        }
        let step = 2 * error;
        if step >= dy {
            error += dy;
            x += sx;
        }
        if step <= dx {
            error += dx;
            y += sy;
        }
    }
}

/// A sparse plotting grid on the set wall. No frame-sized layers or animation loop.
pub(crate) fn star_chart(buf: &mut [u8], frame: u64, studio_left: i32) {
    let x0 = studio_left + 14;
    let width = CENTRE_W - 28;
    let ink = [91, 133, 180];
    for y in (125..441).step_by(24) {
        fill_rect(buf, x0, y, width, 1, ink, 37);
    }
    for x in (x0..x0 + width).step_by(24) {
        fill_rect(buf, x, 125, 1, 315, ink, 33);
    }
    for n in 0..85 {
        let x = x0 + (n * 113 + n * n * 7) % width;
        let y = 126 + (n * 41 + n * n * 3) % 313;
        let alpha = if (frame / 12 + n as u64) % 11 == 0 {
            220
        } else {
            100
        };
        blend_px(buf, x, y, [163, 191, 224], alpha);
    }
    const TRACKS: &[&[(i32, i32)]] = &[
        &[(23, 210), (76, 175), (133, 192), (190, 145), (243, 157)],
        &[(187, 357), (252, 377), (300, 332), (367, 350)],
    ];
    for (i, track) in TRACKS.iter().enumerate() {
        let color = if i == 0 {
            [236, 175, 76]
        } else {
            [113, 189, 242]
        };
        for edge in track.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            line(
                buf,
                (x0 + a.0, a.1),
                (x0 + b.0, b.1),
                color,
                145,
                studio_left,
            );
        }
        for &(x, y) in *track {
            fill_rect(buf, x0 + x - 2, y - 2, 5, 5, color, 220);
        }
    }
    for x in [x0, x0 + width - 1] {
        let d = if x == x0 { 1 } else { -1 };
        for y in [124, 440] {
            line(
                buf,
                (x, y),
                (x + 19 * d, y),
                [159, 197, 226],
                235,
                studio_left,
            );
            line(
                buf,
                (x, y),
                (x, y + if y == 124 { 15 } else { -15 }),
                [159, 197, 226],
                235,
                studio_left,
            );
        }
    }
}

// Faces and gestures are composited afterward. Coordinates share the actor's anchor and scale.
fn armor(
    buf: &mut [u8],
    x: i32,
    y: i32,
    scale: f32,
    points: &[(i32, i32)],
    color: [u8; 3],
    studio_left: i32,
) {
    let mut verts = [(0, 0); 8];
    let polygon = &mut verts[..points.len()];
    for ((px, py), &(u, v)) in polygon.iter_mut().zip(points) {
        *px = x + (u as f32 * scale).round() as i32;
        *py = y + (v as f32 * scale).round() as i32;
    }
    let top = polygon.iter().map(|p| p.1).min().unwrap_or(0);
    let bottom = polygon.iter().map(|p| p.1).max().unwrap_or(0);
    for row in top..bottom {
        let mut left = i32::MAX;
        let mut right = i32::MIN;
        for (&(ax, ay), &(bx, by)) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
            if (ay.min(by)..ay.max(by)).contains(&row) {
                let edge = ax + (row - ay) * (bx - ax) / (by - ay);
                left = left.min(edge);
                right = right.max(edge);
            }
        }
        let left = left.max(studio_left);
        let right = right.min(studio_left + CENTRE_W - 1);
        if left <= right {
            fill_rect(buf, left, row, right - left + 1, 1, color, 255);
        }
    }
}

pub(crate) fn mac(buf: &mut [u8], x: i32, y: i32, scale: f32, studio_left: i32) {
    // The pale side planes flare toward the near, right-hand bow.
    let panels: &[(&[(i32, i32)], [u8; 3])] = &[
        (
            &[
                (-167, 37),
                (-101, 32),
                (33, 64),
                (147, 136),
                (134, 186),
                (22, 190),
                (-161, 106),
            ],
            [56, 71, 85],
        ),
        (
            &[
                (-162, 40),
                (-104, 34),
                (31, 65),
                (144, 138),
                (29, 154),
                (-156, 89),
            ],
            [181, 192, 197],
        ),
        (
            &[(-150, 67), (-96, 61), (102, 132), (52, 145), (-148, 89)],
            [126, 146, 161],
        ),
        (
            &[(-148, 26), (-95, 23), (-64, 42), (-74, 60), (-148, 54)],
            [119, 141, 159],
        ),
        (
            &[(-145, 28), (-99, 24), (-74, 41), (-116, 45)],
            [216, 223, 226],
        ),
        (
            &[
                (-15, 112),
                (50, 80),
                (118, 114),
                (144, 138),
                (134, 181),
                (24, 181),
            ],
            [158, 175, 187],
        ),
        (
            &[
                (2, 108),
                (42, 87),
                (96, 105),
                (119, 127),
                (108, 165),
                (24, 165),
            ],
            [56, 71, 85],
        ),
        (
            &[(23, 169), (132, 166), (128, 181), (29, 180)],
            [193, 202, 203],
        ),
    ];
    for &(points, color) in panels {
        armor(buf, x, y, scale, points, color, studio_left);
    }
}

pub(crate) fn pc(buf: &mut [u8], x: i32, y: i32, scale: f32, studio_left: i32) {
    // Olive machinery blocks lead down toward a broad, squared near bow.
    let panels: &[(&[(i32, i32)], [u8; 3])] = &[
        (
            &[
                (170, 41),
                (101, 38),
                (20, 61),
                (-138, 130),
                (-139, 183),
                (-41, 199),
                (164, 109),
            ],
            [36, 47, 40],
        ),
        (
            &[
                (167, 43),
                (100, 39),
                (17, 64),
                (-136, 131),
                (-51, 148),
                (157, 92),
            ],
            [116, 131, 104],
        ),
        (
            &[
                (158, 70),
                (95, 66),
                (15, 87),
                (-83, 130),
                (-44, 140),
                (153, 93),
            ],
            [71, 91, 73],
        ),
        (
            &[(158, 27), (101, 27), (80, 43), (85, 70), (158, 64)],
            [118, 131, 106],
        ),
        (&[(150, 36), (105, 36), (98, 42), (150, 46)], [68, 84, 65]),
        (&[(150, 51), (100, 51), (100, 57), (150, 59)], [70, 88, 67]),
        (
            &[
                (-136, 116),
                (-89, 94),
                (-29, 96),
                (0, 119),
                (-5, 167),
                (-45, 187),
                (-136, 174),
            ],
            [102, 121, 94],
        ),
        (
            &[
                (-105, 119),
                (-85, 103),
                (-38, 103),
                (-16, 121),
                (-18, 166),
                (-100, 166),
            ],
            [39, 48, 42],
        ),
    ];
    for &(points, color) in panels {
        armor(buf, x, y, scale, points, color, studio_left);
    }
    // Antenna cluster rises from the aft machinery, clear of the bow face.
    let point = |u: i32, v: i32| {
        (
            x + (u as f32 * scale).round() as i32,
            y + (v as f32 * scale).round() as i32,
        )
    };
    for (base, tip) in [
        ((108, 31), (102, 1)),
        ((119, 29), (118, -10)),
        ((130, 30), (135, -3)),
        ((141, 32), (149, 10)),
    ] {
        let foot = point(base.0, base.1);
        let tip = point(tip.0, tip.1);
        line(buf, foot, tip, [206, 216, 204], 255, studio_left);
        if (studio_left..studio_left + CENTRE_W).contains(&tip.0) {
            blend_px(buf, tip.0, tip.1, [241, 245, 220], 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{STUDIO_X0, STUDIO_X1};
    use crate::{
        fuse::AirState,
        stage::{SceneCue, StageWorld, FRAME_BYTES, HEIGHT, OTHER_LINE_BRAIN, WIDTH},
    };

    // Run alone: the preview deliberately toggles the renderer's process-wide switch.
    #[test]
    #[ignore]
    fn dump_fleet_preview() {
        let dir = std::env::var("FLEET_PREVIEW_DIR").expect("set FLEET_PREVIEW_DIR");
        let render = |on, speaker, mouth| {
            let mut world = StageWorld::new();
            world.set_layout_on_for_test(true);
            let mut buf = vec![0; FRAME_BYTES];
            for frame in 1..=45 {
                ON.store(on, Ordering::Relaxed);
                world.step_and_render(
                    &mut buf,
                    AirState::Live,
                    frame,
                    speaker,
                    mouth,
                    &SceneCue::default(),
                    None,
                    OTHER_LINE_BRAIN,
                );
            }
            buf
        };
        for (cast, speaker) in [("mac", "Mac"), ("pc", "PC")] {
            let off = render(false, speaker, 0.7);
            let on = render(true, speaker, 0.7);
            let closed = render(true, speaker, 0.0);
            let face_band = 370 * WIDTH * 3..440 * WIDTH * 3;
            assert!(
                on[face_band.clone()] != closed[face_band],
                "bow mouth should animate"
            );
            ON.store(false, Ordering::Relaxed);
            for (before, after) in off.chunks_exact(WIDTH * 3).zip(on.chunks_exact(WIDTH * 3)) {
                assert!(before[..STUDIO_X0 as usize * 3] == after[..STUDIO_X0 as usize * 3]);
                assert!(before[STUDIO_X1 as usize * 3..] == after[STUDIO_X1 as usize * 3..]);
            }
            assert!(off != on, "fleet must change the studio pixels");
            for (mode, buf) in [("off", off), ("on", on)] {
                let mut bytes = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
                bytes.extend(buf);
                std::fs::write(format!("{dir}/fleet-{cast}-{mode}.ppm"), bytes).unwrap();
            }
        }
        let mut frame = vec![0; FRAME_BYTES];
        let start = std::time::Instant::now();
        for f in 0..600 {
            star_chart(&mut frame, f, STUDIO_X0);
            mac(&mut frame, 985, 265, 0.95, STUDIO_X0);
            pc(&mut frame, 1137, 265, 0.9, STUDIO_X0);
            std::hint::black_box(&frame);
        }
        println!(
            "fleet draw: {:.1} μs/frame",
            start.elapsed().as_secs_f64() * 1e6 / 600.0
        );
    }
}
