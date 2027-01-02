//! Opt-in fleet costumes. Drawn behind the existing cast, inside the studio crop.
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};

use crate::layout::CENTRE_W;
use crate::stage::{blend_px, fill_rect, FPS};

mod reference;
pub(crate) use reference::ReferenceFrame;

static SWITCHES: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
static ENV_ON: OnceLock<bool> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);
static SEA_SET: OnceLock<Vec<u8>> = OnceLock::new();

pub(crate) fn sea_set() -> Option<&'static [u8]> {
    SEA_SET.get().map(Vec::as_slice)
}

pub fn set_work_dir(dir: PathBuf) {
    // The photo stays in the operator's work directory, outside the public build.
    // Never read the large plane on the frame loop. A missing/partial file keeps the old fleet.
    let path = dir.join("fleet_stage.rgb24");
    const LEN: usize = reference::SEA_W * reference::SEA_H * 3;
    if path.metadata().is_ok_and(|m| m.is_file() && m.len() == LEN as u64) {
        if let Ok(photo) = std::fs::read(path) {
            if photo.len() == LEN {
                let _ = SEA_SET.set(photo);
            }
        }
    }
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
        let render = |on, speaker, mouth, blocking, flat| {
            crate::stage::set_flat_fleet_face_for_test(flat);
            let mut world = StageWorld::new();
            world.set_layout_on_for_test(true);
            let mut buf = vec![0; FRAME_BYTES];
            let cue = SceneCue {
                blocking,
                ..SceneCue::default()
            };
            for frame in 1..=65 {
                ON.store(on, Ordering::Relaxed);
                world.step_and_render(
                    &mut buf,
                    AirState::Live,
                    frame,
                    speaker,
                    mouth,
                    &cue,
                    None,
                    OTHER_LINE_BRAIN,
                );
            }
            buf
        };
        use crate::stage::StageBlocking;
        for (cast, speaker, blocking) in [
            ("mac", "Mac", StageBlocking::Standard),
            ("pc", "PC", StageBlocking::Standard),
            ("mac-close", "Mac", StageBlocking::Close),
            ("pc-close", "PC", StageBlocking::Close),
            ("wide", "Mac", StageBlocking::Wide),
        ] {
            let off = render(false, speaker, 0.7, blocking, false);
            let flat = render(true, speaker, 0.7, blocking, true);
            let on = render(true, speaker, 0.7, blocking, false);
            let closed = render(true, speaker, 0.0, blocking, false);
            let face_start = 165 * WIDTH * 3;
            let face_end = 400 * WIDTH * 3;
            assert_eq!(&flat[..face_start], &on[..face_start], "{cast} above faces");
            assert_eq!(&flat[face_end..], &on[face_end..], "{cast} below faces");
            let face_band = 235 * WIDTH * 3..370 * WIDTH * 3;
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
            for (mode, buf) in [("off", off), ("flat", flat), ("on", on)] {
                let mut bytes = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
                bytes.extend(buf);
                std::fs::write(format!("{dir}/fleet-{cast}-{mode}.ppm"), bytes).unwrap();
            }
        }
        crate::stage::set_flat_fleet_face_for_test(false);
        let mut frame = vec![0; FRAME_BYTES];
        let start = std::time::Instant::now();
        for f in 0..600 {
            star_chart(&mut frame, f, STUDIO_X0);
            ReferenceFrame::new(1067, 203, 576.0, 1.0, 0).draw(&mut frame);
            std::hint::black_box(&frame);
        }
        println!(
            "fleet draw: {:.1} μs/frame",
            start.elapsed().as_secs_f64() * 1e6 / 600.0
        );
    }
}
