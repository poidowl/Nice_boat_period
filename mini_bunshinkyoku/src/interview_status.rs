//! Four fixed Japanese captions. Only the selected caption index reaches the renderer.
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::{thread, time::Duration};

static CAPTION: AtomicU8 = AtomicU8::new(0);

// Packed monochrome rows, 240 x 32 each, in the order below.
const MASKS: &[u8; 4 * 30 * 32] = include_bytes!("../assets/interview_labels.bits");
const WIDTHS: [usize; 4] = [72, 240, 216, 168];

const READ_STAGE: &str = r#"
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    stage = json.load(f)["stage"]
if stage in ("asking", "asking_1", "asking_2", "asking_3"):
    print(1)  # 关亡婆が質問を考え中
elif stage in ("answering", "answering_1", "answering_2", "answering_3"):
    print(2)  # デ量が答えを考え中
elif stage == "translating":
    print(3)  # 台本にまとめ中
else:
    print(0)  # 休憩中
"#;

fn read_caption(path: &Path) -> u8 {
    let result = Command::new("python3")
        .args(["-I", "-c", READ_STAGE])
        .arg(path)
        .stderr(Stdio::null())
        .output();
    match result {
        Ok(out) if out.status.success() => match out.stdout.as_slice() {
            b"1\n" => 1,
            b"2\n" => 2,
            b"3\n" => 3,
            _ => 0,
        },
        _ => 0,
    }
}

/// Pick the caption without the watcher thread (stage tests and sample renders).
#[cfg(test)]
pub(crate) fn set_caption_for_test(index: u8) {
    CAPTION.store(index, Ordering::Relaxed);
}

pub fn watch(work_dir: PathBuf) {
    // A failed/missing observer leaves the default caption in place.
    let _ = thread::Builder::new()
        .name("interview-status".into())
        .spawn(move || {
            let path = work_dir.join(".deryou_interview_pipeline.json");
            let mut previous = None;
            loop {
                // The producer replaces this file atomically. ctime also catches chmod.
                let version = fs::metadata(&path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| (m.ino(), m.ctime(), m.ctime_nsec(), m.len()));
                if version != previous {
                    CAPTION.store(
                        if version.is_some() {
                            read_caption(&path)
                        } else {
                            0
                        },
                        Ordering::Relaxed,
                    );
                    previous = version;
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
}

pub(crate) fn draw(buf: &mut [u8]) {
    use crate::stage::{BADGE_X, BADGE_Y, WIDTH};
    let index = usize::from(CAPTION.load(Ordering::Relaxed));
    let width = WIDTHS[index];
    let mask = &MASKS[index * 960..][..960];
    // Left column, directly under the LLM panel (P: 「C.B.の下でいいね」). That is outside the
    // vertical crop and leaves the centre-bottom subtitle card, with its footnote, uncovered.
    let x0 = BADGE_X as usize;
    let y0 = BADGE_Y as usize;
    for y in 0..32 {
        for x in 0..width + 12 {
            let ink = x >= 6
                && x < width + 6
                && mask[y * 30 + (x - 6) / 8] & (0x80 >> ((x - 6) % 8)) != 0;
            let p = ((y0 + y) * WIDTH + x0 + x) * 3;
            let color = if ink { [241, 245, 249] } else { [15, 23, 42] };
            buf[p..p + 3].copy_from_slice(&color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_a_known_top_level_stage() {
        let path =
            std::env::temp_dir().join(format!("interview-status-{}.json", std::process::id()));
        for (input, expected) in [
            (
                r#"{"transcript":[{"stage":"asking_1"}],"stage":"answering_3"}"#,
                2,
            ),
            (r#"{"stage":"asking_2"}"#, 1),
            (r#"{"stage":"translating"}"#, 3),
            (r#"{"stage":"idle"}"#, 0),
            (r#"{"stage":"answering_99"}"#, 0),
            (r#"{"transcript":["asking_1"]}"#, 0),
            (r#"{"stage":"asking_1""#, 0),
        ] {
            fs::write(&path, input).unwrap();
            assert_eq!(read_caption(&path), expected);
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(read_caption(&path), 0);
    }

    #[test]
    fn progress_caption_sits_under_the_llm_panel_clear_of_crop_card_and_meter() {
        use crate::m1_meter::{METER_H, METER_W, METER_X, METER_Y};
        use crate::stage::{
            BADGE_H, BADGE_X, BADGE_Y, CROP_CENTRE_X, CROP_HALF_W, HEIGHT, LLM_PANEL_H,
            LLM_PANEL_W, LLM_PANEL_X, LLM_PANEL_Y, WIDTH,
        };
        let crop_left = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        for index in 0..4u8 {
            CAPTION.store(index, Ordering::Relaxed);
            let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
            draw(&mut buf);
            // Bounding box of everything the badge painted.
            let (mut x_min, mut y_min, mut x_max, mut y_max) = (usize::MAX, usize::MAX, 0, 0);
            for y in 0..HEIGHT {
                for x in 0..WIDTH {
                    if buf[(y * WIDTH + x) * 3..][..3] != [0, 0, 0] {
                        x_min = x_min.min(x);
                        x_max = x_max.max(x + 1);
                        y_min = y_min.min(y);
                        y_max = y_max.max(y + 1);
                    }
                }
            }
            let box_w = WIDTHS[index as usize] + 12;
            assert_eq!((x_min, y_min), (BADGE_X as usize, BADGE_Y as usize), "badge {index}");
            assert_eq!((x_max - x_min, y_max - y_min), (box_w, BADGE_H as usize));
            // Left column, entirely outside the vertical crop (and so outside the subtitle card
            // y 526..678 that holds the tsukkomi footnote).
            assert!(x_max <= crop_left, "badge {index} enters the crop: x_max={x_max}");
            // Directly under the LLM panel, not touching it.
            assert!(y_min >= (LLM_PANEL_Y + LLM_PANEL_H) as usize);
            assert!(y_min <= (LLM_PANEL_Y + LLM_PANEL_H) as usize + 12, "gap too big: {y_min}");
            assert!(x_min >= LLM_PANEL_X as usize && x_max <= (LLM_PANEL_X + LLM_PANEL_W) as usize + 12);
            // Clear of the M1 meter.
            let meter_hit = x_min < (METER_X + METER_W) as usize
                && x_max > METER_X as usize
                && y_min < (METER_Y + METER_H) as usize
                && y_max > METER_Y as usize;
            assert!(!meter_hit, "badge {index} overlaps the M1 meter");
            assert!(y_max < METER_Y as usize);
            // The ink is drawn: a solid box with light glyph pixels.
            assert_eq!(buf[(y_min * WIDTH + x_min) * 3..][..3], [15, 23, 42]);
        }
        CAPTION.store(0, Ordering::Relaxed);
    }
}
