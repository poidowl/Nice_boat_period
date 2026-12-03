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
    use crate::stage::{HEIGHT, WIDTH};
    let index = usize::from(CAPTION.load(Ordering::Relaxed));
    let width = WIDTHS[index];
    let mask = &MASKS[index * 960..][..960];
    // Vertical crop is x in 437..843 (stage CROP_CENTRE_X ± CROP_HALF_W).
    // Sit on the bottom of that window instead of the full frame's bottom-right.
    let box_w = width + 12;
    let x0 = 843 - box_w;
    let y0 = HEIGHT - 48;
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
    fn progress_caption_sits_inside_the_vertical_crop() {
        use crate::stage::{HEIGHT, WIDTH};
        const CROP_LEFT: usize = 437;
        const CROP_RIGHT: usize = 843;
        for index in 0..4u8 {
            CAPTION.store(index, Ordering::Relaxed);
            let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
            draw(&mut buf);
            let box_w = WIDTHS[index as usize] + 12;
            let x0 = CROP_RIGHT - box_w;
            let y0 = HEIGHT - 48;
            assert!(x0 >= CROP_LEFT, "badge {index} starts at {x0}");
            assert!(x0 + box_w <= CROP_RIGHT);
            let at = |x: usize| -> [u8; 3] {
                let p = (y0 * WIDTH + x) * 3;
                [buf[p], buf[p + 1], buf[p + 2]]
            };
            assert_eq!(at(x0), [15, 23, 42]);
            let right = at(x0 + box_w - 1);
            assert!(right == [15, 23, 42] || right == [241, 245, 249], "{right:?}");
            assert_eq!(at(x0 + box_w), [0, 0, 0]);
            assert_eq!(at(x0 - 1), [0, 0, 0]);
        }
        CAPTION.store(0, Ordering::Relaxed);
    }
}
