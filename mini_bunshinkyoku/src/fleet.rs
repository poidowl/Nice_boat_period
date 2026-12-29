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
    // Long, pale bow to port; a stepped engine housing offsets the stern.
    let panels: &[(&[(i32, i32)], [u8; 3])] = &[
        (
            &[
                (-188, 140),
                (-157, 119),
                (112, 119),
                (162, 138),
                (148, 186),
                (-183, 178),
            ],
            [61, 73, 86],
        ),
        (
            &[
                (-184, 141),
                (-153, 126),
                (114, 124),
                (151, 138),
                (139, 169),
                (-177, 167),
            ],
            [169, 180, 183],
        ),
        (
            &[
                (-181, 141),
                (-150, 125),
                (112, 125),
                (136, 137),
                (-176, 149),
            ],
            [210, 216, 213],
        ),
        (
            &[(91, 93), (139, 91), (162, 116), (151, 140), (93, 139)],
            [113, 133, 151],
        ),
        (
            &[(104, 92), (137, 92), (150, 107), (112, 107)],
            [199, 208, 211],
        ),
        (
            &[(128, 154), (153, 153), (143, 175), (125, 175)],
            [64, 87, 107],
        ),
        (
            &[(-168, 149), (-135, 147), (-135, 150), (-168, 153)],
            [100, 117, 130],
        ),
    ];
    for &(points, color) in panels {
        armor(buf, x, y, scale, points, color, studio_left);
    }
}

pub(crate) fn pc(buf: &mut [u8], x: i32, y: i32, scale: f32, studio_left: i32) {
    // A flat ends-on bow and a broad stepped machinery block, in muted olive.
    let panels: &[(&[(i32, i32)], [u8; 3])] = &[
        (
            &[
                (-176, 101),
                (-108, 101),
                (-79, 121),
                (174, 121),
                (174, 175),
                (-165, 182),
            ],
            [39, 48, 42],
        ),
        (
            &[
                (-169, 106),
                (-108, 106),
                (-83, 130),
                (169, 127),
                (169, 167),
                (-158, 174),
            ],
            [103, 119, 93],
        ),
        (
            &[
                (-167, 107),
                (-112, 107),
                (-86, 128),
                (166, 128),
                (166, 137),
                (-162, 141),
            ],
            [133, 145, 115],
        ),
        (
            &[(-164, 117), (-114, 117), (-110, 122), (-164, 123)],
            [58, 72, 58],
        ),
        (
            &[(-162, 147), (-105, 147), (-102, 153), (-161, 154)],
            [56, 68, 55],
        ),
        (
            &[(-157, 158), (-104, 158), (-103, 164), (-155, 165)],
            [78, 96, 75],
        ),
        (
            &[(153, 128), (169, 127), (169, 167), (153, 167)],
            [44, 57, 45],
        ),
        (
            &[(102, 146), (131, 146), (131, 151), (102, 151)],
            [148, 157, 123],
        ),
    ];
    for &(points, color) in panels {
        armor(buf, x, y, scale, points, color, studio_left);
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
        let render = |on, speaker| {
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
                    0.7,
                    &SceneCue::default(),
                    None,
                    OTHER_LINE_BRAIN,
                );
            }
            buf
        };
        for (cast, speaker) in [("mac", "Mac"), ("pc", "PC")] {
            let off = render(false, speaker);
            let on = render(true, speaker);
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
