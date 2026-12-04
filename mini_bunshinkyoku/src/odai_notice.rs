//! On-screen guide for viewers: 「コメントで『お題：〇〇』と書くと、次の回はそのお題で即興漫才」.
//!
//! The guide is only shown while it is true: the manzai loop's comment pickup is alive
//! (`<work>/manzai_inject_alive` touched within the last 120 s, the same rule `scripts/yt_now_bridge.py`
//! uses to route comments to the manzai) and `<work>/manzai.off` is absent. Otherwise nothing is drawn.
//! The stage draws it bottom-left, under the M1 meter and below the subtitle card (see `stage.rs`), and
//! never during NICE_BOAT (that frame path returns before the guide is drawn).
//!
//! Japanese text cannot be drawn by the built-in 5x7 ASCII font, so the picture comes from
//! `scripts/render_odai_notice_pgm.py` (AppKit on the Mac, Pillow + Noto CJK elsewhere). It is rendered
//! once on a background thread, never on the 30 fps frame path; if the renderer is missing or fails the
//! guide stays hidden (never a half-drawn one).
//!
//! Switches: `ODAI_NOTICE=0` at start, or the file `<work>/odai_notice.off`, hides it for good.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use crate::stage::SubtitleOverlay;

/// What viewers read. Change the wording here (one line); every glyph must exist in the CJK font used
/// and be JIS X 0208 (`scripts/test_manzai.py` checks both). Keep it to one short line.
pub const NOTICE_TEXT: &str = "コメントで『お題：〇〇』と書くと、次の回はそのお題で即興漫才";

/// Top-left of the guide: under the M1 meter (y 570..682) and the subtitle card (y 526..678), left of
/// Rust ぬくみ (x 851..) and the build stamp (x ~1100.., y 706..).
pub const NOTICE_X: i32 = 12;
pub const NOTICE_Y: i32 = 686;
/// Picture height / widest picture; keep in step with `H` / `MAX_W` in `scripts/render_odai_notice_pgm.py`.
pub const NOTICE_H: i32 = 32;
pub const NOTICE_MAX_W: i32 = 820;

/// Same names `yt_now_bridge.py` and `manzai_loop.py` use.
pub const ALIVE_FILE: &str = "manzai_inject_alive";
pub const MANZAI_OFF_FILE: &str = "manzai.off";
pub const NOTICE_OFF_FILE: &str = "odai_notice.off";
/// Same window as `yt_now_bridge.manzai_active` (`-5 <= age <= 120` seconds).
pub const ALIVE_MAX_AGE: Duration = Duration::from_secs(120);
const ALIVE_FUTURE_SLACK: Duration = Duration::from_secs(5);

/// `ODAI_NOTICE=0` (or off/false/no) at start keeps the guide hidden for the whole run.
pub fn env_allows() -> bool {
    match std::env::var("ODAI_NOTICE") {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
        Err(_) => true,
    }
}

/// Is the manzai loop's comment pickup running right now? Mirrors `yt_now_bridge.manzai_active`.
pub fn pickup_alive(work_dir: &Path, now: SystemTime) -> bool {
    if work_dir.join(MANZAI_OFF_FILE).exists() {
        return false;
    }
    let Ok(mtime) = std::fs::metadata(work_dir.join(ALIVE_FILE)).and_then(|m| m.modified()) else {
        return false;
    };
    match now.duration_since(mtime) {
        Ok(age) => age <= ALIVE_MAX_AGE,
        Err(e) => e.duration() <= ALIVE_FUTURE_SLACK,
    }
}

/// Should the guide be on screen (ignoring NICE_BOAT, which the stage handles)?
pub fn should_show(work_dir: &Path, now: SystemTime, env_on: bool) -> bool {
    env_on && !work_dir.join(NOTICE_OFF_FILE).exists() && pickup_alive(work_dir, now)
}

/// The picture the air loop hands to the stage this frame (`None` = draw nothing).
static CURRENT: Mutex<Option<Arc<SubtitleOverlay>>> = Mutex::new(None);

pub fn current() -> Option<Arc<SubtitleOverlay>> {
    CURRENT.lock().ok().and_then(|g| g.clone())
}

fn publish(pic: Option<Arc<SubtitleOverlay>>) {
    if let Ok(mut g) = CURRENT.lock() {
        *g = pic;
    }
}

fn python() -> &'static str {
    if Path::new("/usr/bin/python3").exists() { "/usr/bin/python3" } else { "python3" }
}

/// Runs the renderer. `None` when it fails or prints something that is not a picture of the right height.
pub fn render_picture(script: &Path, text: &str) -> Option<SubtitleOverlay> {
    let out = std::process::Command::new(python())
        .arg(script)
        .arg(text)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let pic = SubtitleOverlay::from_pnm_bytes(&out.stdout)?;
    (pic.height as i32 == NOTICE_H && pic.width as i32 <= NOTICE_MAX_W && pic.width > 0).then_some(pic)
}

/// Starts the background watcher: renders the picture once (retrying every 60 s while that fails) and
/// publishes it only while `should_show`. Does nothing when `ODAI_NOTICE=0`.
pub fn start(work_dir: PathBuf, scripts_dir: PathBuf) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if !env_allows() || STARTED.set(()).is_err() {
        return;
    }
    let script = scripts_dir.join("render_odai_notice_pgm.py");
    let _ = std::thread::Builder::new().name("odai-notice".into()).spawn(move || {
        let mut picture: Option<Arc<SubtitleOverlay>> = None;
        let mut next_try = SystemTime::UNIX_EPOCH;
        let mut shown = false;
        loop {
            let now = SystemTime::now();
            if picture.is_none() && now >= next_try {
                picture = render_picture(&script, NOTICE_TEXT).map(Arc::new);
                if picture.is_none() {
                    eprintln!("[odai_notice] renderer unavailable; guide stays hidden (retry in 60 s)");
                    next_try = now + Duration::from_secs(60);
                }
            }
            let want = picture.is_some() && should_show(&work_dir, now, true);
            if want != shown {
                shown = want;
                publish(if want { picture.clone() } else { None });
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_work(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("odai_notice_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn shown_only_while_pickup_is_alive_and_manzai_not_off() {
        let work = tmp_work("alive");
        let now = SystemTime::now();
        assert!(!should_show(&work, now, true), "no alive file: hidden");
        std::fs::write(work.join(ALIVE_FILE), "").unwrap();
        assert!(should_show(&work, now, true), "fresh alive file: shown");
        assert!(!should_show(&work, now, false), "ODAI_NOTICE=0: hidden");
        // Same window as yt_now_bridge: stale after 120 s, fine at 119 s, a clock a little ahead is tolerated.
        assert!(pickup_alive(&work, now + Duration::from_secs(119)));
        assert!(!pickup_alive(&work, now + Duration::from_secs(125)), "stale alive file: hidden");
        assert!(pickup_alive(&work, now - Duration::from_secs(3)));
        assert!(!pickup_alive(&work, now - Duration::from_secs(30)), "mtime far in the future: hidden");
        // manzai.off wins even when the alive file is fresh.
        std::fs::write(work.join(MANZAI_OFF_FILE), "").unwrap();
        assert!(!should_show(&work, now, true), "manzai.off: hidden");
        std::fs::remove_file(work.join(MANZAI_OFF_FILE)).unwrap();
        assert!(should_show(&work, now, true));
        // The guide's own kill switch.
        std::fs::write(work.join(NOTICE_OFF_FILE), "").unwrap();
        assert!(!should_show(&work, now, true), "odai_notice.off: hidden");
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn text_is_one_short_line_that_fits_the_strip() {
        assert!(NOTICE_TEXT.contains("お題"));
        assert!(!NOTICE_TEXT.contains('\n'));
        // Full-width type at the smallest size the renderer uses (18 px) plus padding must fit.
        assert!(NOTICE_TEXT.chars().count() as i32 * 18 + 24 <= NOTICE_MAX_W);
        // Left of Rust ぬくみ (x 851): the strip never reaches her column.
        assert!(NOTICE_X + NOTICE_MAX_W <= crate::rust_nukumi::BOX_X);
        // Below the subtitle card (ends y 678) and the M1 meter, inside the frame.
        assert!(NOTICE_Y >= crate::m1_meter::METER_Y + crate::m1_meter::METER_H);
        assert!(NOTICE_Y >= 526 + 152);
        assert!(NOTICE_Y + NOTICE_H <= crate::stage::HEIGHT as i32);
    }
}
