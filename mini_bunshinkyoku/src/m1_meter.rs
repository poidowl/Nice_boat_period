//! On-air HUD for the M1 Mac mini that runs the broadcast.
//!
//! * **M1 meter** (right column, y 580..692, over ぬくみ's lower torso and hands): memory pressure, free memory, CPU, swap and the
//!   render time of the last frames. Right-aligned with the JST clock. It overlaps the host
//!   character but stays below the face and mouth (face ends around y 430). A background thread
//!   samples macOS every few seconds with cheap read-only commands (`sysctl`,
//!   `memory_pressure -Q`, `top`); the render loop only copies a small struct, so it never
//!   blocks. A failed read shows `--`; off macOS nothing is sampled.
//! * **JST clock** (top right, y 2..34): `2026年12月4日（金）03:24 JST` from the system
//!   clock, drawn from baked glyph cells (`assets/clock_glyphs.hex`, see
//!   `scripts/bake_clock_glyphs.py`).
//! * **Build stamp** (bottom right, under the YouTube channel-icon watermark):
//!   `#36 · 5a9ee77 · 12/04 03:24 JST`, scaled to 12px. The outfit-name
//!   caption sits just under the clock, so the stamp no longer has to clear it
//!   vertically. Kill switch: `BUILD_STAMP=0` or `<work>/build_stamp.off`.
//!
//! The meter and clock stay outside the vertical crop (x 437..843). The stamp
//! sits in the bottom-right corner, over ぬくみ, clear of the caption, the
//! centre-bottom subtitle card, and the top blind zone (y 0..70). The C.B. roster
//! is a compact bar just above that subtitle card, inside the crop. The LLM
//! panel stays at its retired left-column slot (off by default).
//! Kill switches, each independent: `M1_METER=0` / `M1_CLOCK=0` / `BUILD_STAMP=0`
//! at start, or the file `<work>/m1_meter.off` / `<work>/m1_clock.off` /
//! `<work>/build_stamp.off` (checked about once a second, so a live stream can
//! be toggled without a restart). Nothing is drawn until [`start`] is called.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::stage::{blend_px, draw_ascii, fill_rect, FPS, HEIGHT, WIDTH};

/// Seconds between samples.
const SAMPLE_EVERY: Duration = Duration::from_secs(4);

/// What the sampler last read from the M1. `None` = unknown, drawn as `--`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct M1Snapshot {
    /// `kern.memorystatus_vm_pressure_level`: 1 normal, 2 warn, 4 critical.
    pub level: Option<u8>,
    pub free_pct: Option<u8>,
    pub cpu_pct: Option<u8>,
    pub swap_mb: Option<u32>,
}

static SNAPSHOT: Mutex<M1Snapshot> = Mutex::new(M1Snapshot {
    level: None,
    free_pct: None,
    cpu_pct: None,
    swap_mb: None,
});
static METER_ENV_ON: AtomicBool = AtomicBool::new(false);
static CLOCK_ENV_ON: AtomicBool = AtomicBool::new(false);
static STAMP_ENV_ON: AtomicBool = AtomicBool::new(false);
static METER_FILE_OFF: AtomicBool = AtomicBool::new(false);
static CLOCK_FILE_OFF: AtomicBool = AtomicBool::new(false);
static STAMP_FILE_OFF: AtomicBool = AtomicBool::new(false);
static WORK_DIR: OnceLock<PathBuf> = OnceLock::new();
/// Smoothed `step_and_render` time in microseconds (0 = not measured yet).
static RENDER_US: AtomicU32 = AtomicU32::new(0);

fn env_value_allows(val: Option<&str>) -> bool {
    match val {
        Some(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        None => true,
    }
}

fn env_allows(name: &str) -> bool {
    env_value_allows(std::env::var(name).ok().as_deref())
}

fn file_off(dir: &Path, name: &str) -> bool {
    dir.join(name).exists()
}

/// Turns the HUD on (unless the env switches say no) and starts the sampler thread on macOS.
pub fn start(work_dir: PathBuf) {
    if let Some(rev) = option_env!("BUILD_STAMP_REVISION").filter(|s| !s.is_empty()) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        match std::env::current_exe().and_then(|path| station_build_identity(rev, &path)) {
            Ok(build) => { let _ = STATION_AT.set(station_activation(&work_dir, &build, now)); }
            Err(err) => eprintln!("station binary identity unavailable: {err}"),
        }
    }
    let _ = WORK_DIR.set(work_dir);
    let meter = env_allows("M1_METER");
    METER_ENV_ON.store(meter, Ordering::Relaxed);
    CLOCK_ENV_ON.store(env_allows("M1_CLOCK"), Ordering::Relaxed);
    STAMP_ENV_ON.store(env_allows("BUILD_STAMP"), Ordering::Relaxed);
    refresh_file_switches();
    if meter && cfg!(target_os = "macos") {
        let _ = std::thread::Builder::new()
            .name("m1-meter".into())
            .spawn(sampler_loop);
    }
}

static STATION_AT: OnceLock<u64> = OnceLock::new();

// Same revision does not mean the same installed executable. Capture the
// executable identity once at startup; a staged replacement must not change
// the HUD of the still-running previous process. A restart of the same file
// preserves its activation time, including after an ordinary stream outage.
fn station_build_identity(rev: &str, executable: &Path) -> std::io::Result<String> {
    let metadata = std::fs::metadata(executable)?;
    let modified = metadata.modified()?.duration_since(UNIX_EPOCH)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    #[cfg(unix)]
    let file_id = {
        use std::os::unix::fs::MetadataExt;
        format!("{}:{}", metadata.dev(), metadata.ino())
    };
    #[cfg(not(unix))]
    let file_id = metadata.len().to_string();
    Ok(format!("{rev}:{file_id}:{}", modified.as_nanos()))
}

fn station_activation(dir: &Path, build: &str, now: u64) -> u64 {
    let file = dir.join("station-activation.txt");
    if let Ok(last) = std::fs::read_to_string(&file) {
        if let Some((old, at)) = last.split_once(' ') {
            if old == build {
                if let Ok(at) = at.parse::<u64>() {
                    if at > 0 && at <= now { return at; }
                }
            }
        }
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&tmp, format!("{build} {now}")).and_then(|_| std::fs::rename(tmp, file)) {
        eprintln!("station activation unavailable: {err}");
    }
    now
}

// Only report a packet from this activation, never a fetched revision or an
// earlier packet of the same release after rollback. The pair alone does not
// establish usage: the station verifier must also have checked the renderer.
fn mc_stamp(pointer: &str, packet: &str) -> Option<String> {
    use crate::manzai::{json_str, json_u64};
    let active = pointer.split_once("\"active\"")?.1.trim_start().strip_prefix(':')?
        .trim_start().strip_prefix('{')?.split_once('}')?.0;
    let commit = json_str(active, "commit")?;
    let id = json_str(active, "id")?;
    let at = json_u64(pointer, "time")?;
    if commit.len() != 40 || id.len() != 64 || !commit.bytes().chain(id.bytes()).all(|b| b.is_ascii_hexdigit())
        || id != json_str(packet, "id")? || commit != json_str(packet, "commit")?
        || json_str(packet, "state")? != "packet-produced"
        || json_str(packet, "renderer")? != "Kokoro"
        || !(1..=253402300799).contains(&at) || json_u64(packet, "time")? / 1000 < at {
        return None;
    }
    let rules = match json_str(active, "rules").as_deref() {
        Some("ON") => "ON",
        Some("OFF") => "OFF",
        _ => "--",
    };
    let j = jst_from_unix(at as i64);
    Some(format!("MC {} RULES {} {:02}:{:02}:{:02} JST", &commit[..7], rules, j.hour, j.minute, j.second))
}

fn live_labels(build: &str, station: u64, genesis: &str, neon: &str, packet: &str) -> (String, Option<String>) {
    use crate::manzai::json_u64;
    let at = [genesis, neon].iter().filter_map(|s| json_u64(s, "time"))
        .filter(|&n| n <= 253402268399).fold(station, u64::max);
    let base = build.rsplit_once(" · ").filter(|(_, d)| d.ends_with(" JST")).map_or(build, |(v, _)| v);
    let label = if at > 0 && !base.is_empty() {
        let t = jst_from_unix(at as i64);
        format!("{base} {:02}/{:02} {:02}:{:02}:{:02} JST", t.month,t.day,t.hour,t.minute,t.second)
    } else {
        build.to_owned()
    };
    (label, mc_stamp(genesis, packet))
}

// Sample the atomic pointers for the frame being painted. In particular,
// never wait for the next one-second HUD timer after a packet is produced.
fn current_labels() -> (String, Option<String>) {
    let root = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/nukumi-genesis/engines"));
    let read = |name: &str| root.as_ref().and_then(|dir| std::fs::read_to_string(dir.join(name)).ok()).unwrap_or_default();
    let packet = read("last-kokoro.json");
    live_labels(crate::build_stamp::compiled_text(), *STATION_AT.get().unwrap_or(&0),
        &read("Genesis.json"), &read("Neon.json"), &packet)
}

fn refresh_file_switches() {
    if let Some(dir) = WORK_DIR.get() {
        METER_FILE_OFF.store(file_off(dir, "m1_meter.off"), Ordering::Relaxed);
        CLOCK_FILE_OFF.store(file_off(dir, "m1_clock.off"), Ordering::Relaxed);
        STAMP_FILE_OFF.store(file_off(dir, "build_stamp.off"), Ordering::Relaxed);
    }
}

fn meter_on() -> bool {
    METER_ENV_ON.load(Ordering::Relaxed) && !METER_FILE_OFF.load(Ordering::Relaxed)
}

fn clock_on() -> bool {
    CLOCK_ENV_ON.load(Ordering::Relaxed) && !CLOCK_FILE_OFF.load(Ordering::Relaxed)
}

fn stamp_on() -> bool {
    STAMP_ENV_ON.load(Ordering::Relaxed) && !STAMP_FILE_OFF.load(Ordering::Relaxed)
}

/// Records how long the last frame took to render (smoothed). Called by the air loop.
pub fn note_render(elapsed: Duration) {
    let us = elapsed.as_micros().min(u32::MAX as u128) as u32;
    let old = RENDER_US.load(Ordering::Relaxed);
    let next = if old == 0 { us } else { (old * 7 + us) / 8 };
    RENDER_US.store(next.max(1), Ordering::Relaxed);
}

fn render_ms() -> Option<f32> {
    match RENDER_US.load(Ordering::Relaxed) {
        0 => None,
        us => Some(us as f32 / 1000.0),
    }
}

pub fn set_snapshot(s: M1Snapshot) {
    if let Ok(mut g) = SNAPSHOT.lock() {
        *g = s;
    }
}

fn snapshot() -> M1Snapshot {
    SNAPSHOT.try_lock().map(|g| *g).unwrap_or_default()
}

// ---------------------------------------------------------------- sampling

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn sampler_loop() {
    loop {
        refresh_file_switches();
        if meter_on() {
            set_snapshot(sample_once());
        }
        std::thread::sleep(SAMPLE_EVERY);
    }
}

fn sample_once() -> M1Snapshot {
    let sysctl = run(
        "/usr/sbin/sysctl",
        &["kern.memorystatus_vm_pressure_level", "vm.swapusage"],
    );
    let free = run("/usr/bin/memory_pressure", &["-Q"]);
    // The first `top` sample is the average since boot, so take the second one.
    let top = run("/usr/bin/top", &["-l", "2", "-s", "1", "-n", "0"]);
    M1Snapshot {
        level: sysctl.as_deref().and_then(parse_level),
        free_pct: free.as_deref().and_then(parse_free_pct),
        cpu_pct: top.as_deref().and_then(parse_cpu_pct),
        swap_mb: sysctl.as_deref().and_then(parse_swap_mb),
    }
}

/// `kern.memorystatus_vm_pressure_level: 1` -> `Some(1)`. Only 1, 2 and 4 are valid.
pub fn parse_level(text: &str) -> Option<u8> {
    let line = text.lines().find(|l| {
        l.trim_start()
            .starts_with("kern.memorystatus_vm_pressure_level")
    })?;
    match line.rsplit(':').next()?.trim().parse::<u8>().ok()? {
        v @ (1 | 2 | 4) => Some(v),
        _ => None,
    }
}

/// `vm.swapusage: total = 2048.00M  used = 12.50M  free = ...` -> used MB.
pub fn parse_swap_mb(text: &str) -> Option<u32> {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("vm.swapusage"))?;
    let after = line.split("used =").nth(1)?.trim_start();
    let token = after.split_whitespace().next()?;
    let (num, unit) = token.split_at(token.len().checked_sub(1)?);
    let v: f64 = num.parse().ok()?;
    let mb = match unit {
        "M" => v,
        "G" => v * 1024.0,
        "K" => v / 1024.0,
        _ => return None,
    };
    if !mb.is_finite() || mb < 0.0 {
        return None;
    }
    Some(mb.round() as u32)
}

/// `System-wide memory free percentage: 66%` -> 66.
pub fn parse_free_pct(text: &str) -> Option<u8> {
    let line = text.lines().find(|l| l.contains("free percentage"))?;
    let v: u32 = line
        .rsplit(':')
        .next()?
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse()
        .ok()?;
    (v <= 100).then_some(v as u8)
}

/// Last `CPU usage: 25.23% user, 6.39% sys, 68.37% idle` line -> busy % (100 - idle).
pub fn parse_cpu_pct(text: &str) -> Option<u8> {
    let line = text.lines().rev().find(|l| l.contains("CPU usage:"))?;
    let idle_part = line.split(',').find(|p| p.contains("idle"))?;
    let idle: f32 = idle_part.trim().split('%').next()?.trim().parse().ok()?;
    if !(0.0..=100.0).contains(&idle) {
        return None;
    }
    Some((100.0 - idle).round() as u8)
}

// ------------------------------------------------------------------- clock

/// Wall-clock fields in JST (UTC+9, no DST).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JstTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday .. 6 = Saturday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub fn jst_from_unix(secs: i64) -> JstTime {
    let t = secs + 9 * 3600;
    let days = t.div_euclid(86_400);
    let sod = t.rem_euclid(86_400) as u32;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    JstTime {
        year,
        month,
        day,
        weekday: (days + 4).rem_euclid(7) as u32, // 1970-01-01 was a Thursday
        hour: sod / 3600,
        minute: sod / 60 % 60,
        second: sod % 60,
    }
}

pub fn jst_now() -> JstTime {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    jst_from_unix(secs)
}

/// Returns `true` during the overnight bedside sleep broadcast window (`22:00:00..=05:59:59 JST`).
pub const fn is_night_sleep_hour_jst(hour: u32) -> bool {
    hour >= 22 || hour < 6
}

/// Pure env predicate for `NIGHT_SLEEP` (`1`/`on`/`true`/`force` forces on; `0`/`off`/`false`/`no` forces off).
pub fn night_sleep_env_override(val: Option<&str>) -> Option<bool> {
    match val.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "force" | "yes") => Some(true),
        Some("0" | "off" | "false" | "no") => Some(false),
        _ => None,
    }
}

/// Resolves overnight bedside sleep mode from marker files (`night_sleep.off` / `night_sleep.on`),
/// optional `NIGHT_SLEEP` env override, and the JST wall-clock hour (`22:00..06:00`).
pub fn night_sleep_mode_at_hour(
    work_dir: Option<&std::path::Path>,
    env_val: Option<&str>,
    jst_hour: u32,
    auto_clock: bool,
) -> bool {
    if let Some(dir) = work_dir {
        if dir.join("night_sleep.off").exists() {
            return false;
        }
        if dir.join("night_sleep.on").exists() {
            return true;
        }
    }
    if let Some(ov) = night_sleep_env_override(env_val) {
        return ov;
    }
    auto_clock && is_night_sleep_hour_jst(jst_hour)
}

/// Live check for the 22:00–06:00 JST bedside sleep mode (`<work>/night_sleep.on` / `.off` overrides).
/// Under `#[cfg(test)]`, wall-clock auto-activation stays off unless `night_sleep.on` is present so
/// daytime regression suites remain 100% deterministic at any time of night.
pub fn night_sleep_mode_active(work_dir: &std::path::Path) -> bool {
    night_sleep_mode_at_hour(
        Some(work_dir),
        std::env::var("NIGHT_SLEEP").ok().as_deref(),
        jst_now().hour,
        !cfg!(test),
    )
}

/// Resolves overnight English-audio + Japanese-flash-subtitle broadcast mode (`22:00..06:00 JST` default ON).
/// - `<work>/night_english.off` or `NIGHT_ENGLISH=0` forces Japanese audio even during night hours.
/// - `<work>/night_english.on` or `NIGHT_ENGLISH=1` forces English audio + Japanese flash subtitles anytime.
/// - Otherwise follows `night_sleep_mode_at_hour` (`22:00..06:00 JST` or `<work>/night_sleep.on`).
pub fn night_english_mode_at_hour(
    work_dir: Option<&std::path::Path>,
    night_en_env: Option<&str>,
    night_sleep_env: Option<&str>,
    jst_hour: u32,
    auto_clock: bool,
) -> bool {
    if let Some(dir) = work_dir {
        if dir.join("night_english.off").exists() {
            return false;
        }
        if dir.join("night_english.on").exists() {
            return true;
        }
    }
    if let Some(ov) = night_sleep_env_override(night_en_env) {
        return ov;
    }
    night_sleep_mode_at_hour(work_dir, night_sleep_env, jst_hour, auto_clock)
}

/// Live check for the 22:00–06:00 JST English-audio + Japanese-flash-subtitle mode.
pub fn night_english_mode_active(work_dir: &std::path::Path) -> bool {
    night_english_mode_at_hour(
        Some(work_dir),
        std::env::var("NIGHT_ENGLISH").ok().as_deref(),
        std::env::var("NIGHT_SLEEP").ok().as_deref(),
        jst_now().hour,
        !cfg!(test),
    )
}

const GLYPHS: &str = "0123456789:年月日火水木金土（）#·abcdef 機械学習素材提供　VOICEXあいえるたん";
const CELL: usize = 24;
const GLYPH_HEX: &str = include_str!("../assets/clock_glyphs.hex");

/// The baked glyph table, decoded once from its hex text.
fn glyph_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let h = GLYPH_HEX.trim().as_bytes();
        let nib = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
        h.chunks_exact(2)
            .map(|p| nib(p[0]) << 4 | nib(p[1]))
            .collect()
    })
}
/// Weekday (0 = Sunday) -> glyph index of 日月火水木金土.
const WEEKDAY_GLYPH: [usize; 7] = [13, 12, 14, 15, 16, 17, 18];

fn glyph_index(ch: char) -> usize {
    GLYPHS.chars().position(|c| c == ch).unwrap_or(0)
}

fn glyph_advance(i: usize) -> i32 {
    glyph_bytes().get(i).copied().unwrap_or(CELL as u8) as i32
}

fn glyph_cell(i: usize) -> Option<&'static [u8]> {
    let start = GLYPHS.chars().count() + i * CELL * CELL;
    glyph_bytes().get(start..start + CELL * CELL)
}

/// Glyph indices of `2026年12月4日（金）03:24`.
pub fn clock_glyphs(t: &JstTime) -> Vec<usize> {
    let mut out = Vec::with_capacity(24);
    let num = |out: &mut Vec<usize>, s: String| out.extend(s.chars().map(glyph_index));
    num(&mut out, t.year.to_string());
    out.push(glyph_index('年'));
    num(&mut out, t.month.to_string());
    out.push(glyph_index('月'));
    num(&mut out, t.day.to_string());
    out.push(glyph_index('日'));
    out.push(glyph_index('（'));
    out.push(WEEKDAY_GLYPH[(t.weekday % 7) as usize]);
    out.push(glyph_index('）'));
    out
}

pub fn clock_time_glyphs(t: &JstTime) -> Vec<usize> {
    format!("{:02}:{:02}", t.hour, t.minute)
        .chars()
        .map(glyph_index)
        .collect()
}

pub const CLOCK_Y: i32 = 2;
pub const CLOCK_H: i32 = 32;
pub const CLOCK_RIGHT: i32 = 1270;
const CLOCK_TEXT: [u8; 3] = [226, 232, 240];
const SIDE_GAP: i32 = 8;

fn draw_glyph(buf: &mut [u8], i: usize, x: i32, y: i32, c: [u8; 3]) {
    let Some(cell) = glyph_cell(i) else { return };
    for gy in 0..CELL {
        for gx in 0..CELL {
            let a = cell[gy * CELL + gx];
            if a > 6 {
                blend_px(buf, x + gx as i32, y + gy as i32, c, a);
            }
        }
    }
}

/// Draws the clock right-aligned to [`CLOCK_RIGHT`]; returns its pill rectangle `(x, y, w, h)`.
pub fn paint_clock(buf: &mut [u8], t: &JstTime) -> (i32, i32, i32, i32) {
    if crate::air::blood_enabled() {
        let stamp = format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute);
        let w = stamp.len() as i32 * 18 + SIDE_GAP + 36;
        let x = CLOCK_RIGHT - w;
        let pill = (x - 10, CLOCK_Y, w + 20, CLOCK_H);
        fill_rect(buf, pill.0, pill.1, pill.2, pill.3, [15, 23, 42], 205);
        draw_ascii(buf, x, CLOCK_Y + 5, 3, &stamp, CLOCK_TEXT);
        draw_ascii(buf, CLOCK_RIGHT - 36, CLOCK_Y + 10, 2, "JST", [148, 163, 184]);
        return pill;
    }
    let date = clock_glyphs(t);
    let time = clock_time_glyphs(t);
    let width_of = |g: &[usize]| g.iter().map(|&i| glyph_advance(i)).sum::<i32>();
    let jst_w = 3 * 12;
    let total = width_of(&date) + SIDE_GAP + width_of(&time) + SIDE_GAP + jst_w;
    let x0 = CLOCK_RIGHT - total;
    let pill = (x0 - 10, CLOCK_Y, total + 20, CLOCK_H);
    fill_rect(buf, pill.0, pill.1, pill.2, pill.3, [15, 23, 42], 205);
    let gy = CLOCK_Y + 4;
    let mut x = x0;
    for &i in &date {
        draw_glyph(buf, i, x, gy, CLOCK_TEXT);
        x += glyph_advance(i);
    }
    x += SIDE_GAP;
    for &i in &time {
        draw_glyph(buf, i, x, gy, [255, 255, 255]);
        x += glyph_advance(i);
    }
    x += SIDE_GAP;
    draw_ascii(buf, x, gy + 7, 2, "JST", [148, 163, 184]);
    pill
}

// ------------------------------------------------------------------- meter

pub const METER_W: i32 = 400;
/// Right-aligned with [`CLOCK_RIGHT`], over ぬくみ (box x 851..1271) but clear of the face.
pub const METER_X: i32 = CLOCK_RIGHT - METER_W; // 870
pub const METER_Y: i32 = 564;
pub const METER_H: i32 = 112;

const GREEN: [u8; 3] = [34, 197, 94];
const AMBER: [u8; 3] = [251, 191, 36];
const RED: [u8; 3] = [239, 68, 68];
const GREY: [u8; 3] = [100, 116, 139];
const TEXT: [u8; 3] = [226, 232, 240];

/// (label, colour) for a pressure level.
pub fn level_style(level: Option<u8>) -> (&'static str, [u8; 3]) {
    match level {
        Some(1) => ("NORMAL", GREEN),
        Some(2) => ("WARN", AMBER),
        Some(4) => ("CRIT", RED),
        _ => ("--", GREY),
    }
}

fn load_color(pct: f32, warn: f32, crit: f32) -> [u8; 3] {
    if pct >= crit {
        RED
    } else if pct >= warn {
        AMBER
    } else {
        GREEN
    }
}

/// Thin gauge under a text row.
fn bar(buf: &mut [u8], y: i32, frac: Option<f32>, c: [u8; 3]) {
    const BX: i32 = METER_X + 14;
    const BW: i32 = METER_W - 28;
    fill_rect(buf, BX, y, BW, 6, [51, 65, 85], 230);
    if let Some(f) = frac {
        let w = (f.clamp(0.0, 1.0) * BW as f32).round() as i32;
        fill_rect(buf, BX, y, w.max(2), 6, c, 255);
    }
}

fn pct_text(v: Option<u8>) -> String {
    v.map_or("--".to_string(), |v| format!("{v}%"))
}

/// Lines of the meter as plain text, for tests.
pub fn meter_lines(s: &M1Snapshot, render_ms: Option<f32>) -> [String; 3] {
    let swap = s
        .swap_mb
        .map_or("--".to_string(), |mb| format!("{:.1}G", mb as f32 / 1024.0));
    let frame = render_ms.map_or("--".to_string(), |ms| format!("{ms:.1}MS"));
    [
        format!(
            "M1 {} FREE {}",
            level_style(s.level).0,
            pct_text(s.free_pct)
        ),
        format!("CPU {} SWAP {}", pct_text(s.cpu_pct), swap),
        format!("FRAME {frame}"),
    ]
}

pub fn paint_meter(buf: &mut [u8], s: &M1Snapshot, render_ms: Option<f32>) {
    const SCALE: i32 = 3;
    const ROW: i32 = 33; // 21px of text, a 6px gauge and some air
    let (word, level_col) = level_style(s.level);
    fill_rect(buf, METER_X, METER_Y, METER_W, METER_H, [15, 23, 42], 215);
    fill_rect(buf, METER_X, METER_Y, 5, METER_H, level_col, 255);
    let lines = meter_lines(s, render_ms);
    let x = METER_X + 14;
    let y1 = METER_Y + 8;
    let y2 = y1 + ROW;
    let y3 = y2 + ROW;
    let gauge = |y: i32| y + 7 * SCALE + 3;
    // Row 1: "M1" in white, the level word in its colour, then free memory.
    draw_ascii(buf, x, y1, SCALE, "M1", TEXT);
    draw_ascii(buf, x + 18 * 3, y1, SCALE, word, level_col);
    let rest = format!(" FREE {}", pct_text(s.free_pct));
    draw_ascii(
        buf,
        x + 18 * (3 + word.len() as i32),
        y1,
        SCALE,
        &rest,
        TEXT,
    );
    bar(
        buf,
        gauge(y1),
        s.free_pct.map(|f| (100 - f.min(100)) as f32 / 100.0),
        level_col,
    );
    // Row 2.
    draw_ascii(buf, x, y2, SCALE, &lines[1], TEXT);
    bar(
        buf,
        gauge(y2),
        s.cpu_pct.map(|c| c as f32 / 100.0),
        s.cpu_pct.map_or(GREY, |c| load_color(c as f32, 60.0, 85.0)),
    );
    // Row 3: render time against the 33 ms frame budget, plus M1 wattage on the right if available.
    draw_ascii(buf, x, y3, SCALE, &lines[2], TEXT);
    if let Some(w) = crate::stage::m1_watts() {
        let wt = format!("{}W", w.round() as u32);
        let wx = (METER_X + METER_W - 14 - wt.len() as i32 * 18).max(x + (lines[2].len() as i32 + 1) * 18);
        draw_ascii(buf, wx, y3, SCALE, &wt, [253, 224, 71]);
    }
    let budget = 1000.0 / FPS as f32;
    bar(
        buf,
        gauge(y3),
        render_ms.map(|ms| ms / budget),
        render_ms.map_or(GREY, |ms| load_color(ms, budget * 0.6, budget * 0.9)),
    );
}

// ------------------------------------------------------------------- build stamp

/// Right edge of the stamp text (same column as the clock).
pub const STAMP_RIGHT: i32 = 1270;
/// Top of the stamp backing, in the bottom-right corner (~2x size for readability).
pub const STAMP_Y: i32 = 694;
pub const STAMP_H: i32 = 26;
/// Drawn size of each baked 24px glyph (22px, ~1.83x the original 12px stamp, fitting right of CROP_R).
const STAMP_CELL: i32 = 22;
const STAMP_PAD_X: i32 = 6;
const STAMP_TEXT: [u8; 3] = [226, 232, 240];
const STAMP_BACK: [u8; 3] = [15, 23, 42];

fn stamp_advance(i: usize) -> i32 {
    (glyph_advance(i) * STAMP_CELL + (CELL as i32) / 2) / CELL as i32
}

// The clock atlas lacks the date slash and JST. Measure and paint those
// four characters at 2x ASCII scale (12px advance) to match the 24px stamp glyphs.
fn stamp_width(text: &str) -> i32 {
    text.chars()
        .map(|ch| match ch {
            '/' | 'J' | 'S' | 'T' => 12,
            _ => GLYPHS
                .chars()
                .position(|c| c == ch)
                .map_or(0, stamp_advance),
        })
        .sum()
}

fn draw_glyph_scaled(buf: &mut [u8], i: usize, x: i32, y: i32, c: [u8; 3], dst: i32) {
    let Some(cell) = glyph_cell(i) else { return };
    let src = CELL as i32;
    for oy in 0..dst {
        let sy0 = oy * src / dst;
        let sy1 = ((oy + 1) * src / dst).max(sy0 + 1);
        for ox in 0..dst {
            let sx0 = ox * src / dst;
            let sx1 = ((ox + 1) * src / dst).max(sx0 + 1);
            let mut sum = 0u32;
            let mut n = 0u32;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    sum += cell[(sy * src + sx) as usize] as u32;
                    n += 1;
                }
            }
            let a = (sum / n.max(1)) as u8;
            if a > 6 {
                blend_px(buf, x + ox, y + oy, c, a);
            }
        }
    }
}

/// Draws the quiet build stamp in the bottom-right corner. Returns the backing
/// rectangle `(x, y, w, h)`, or `None` when `text` is empty (nothing is drawn).
pub fn paint_build_stamp(buf: &mut [u8], text: &str) -> Option<(i32, i32, i32, i32)> {
    if text.is_empty() {
        return None;
    }
    let tw = stamp_width(text);
    if tw <= 0 {
        return None;
    }
    let pad_x = STAMP_PAD_X;
    let pill_w = tw + pad_x * 2;
    let pill_x = (STAMP_RIGHT - tw - pad_x).max(0);
    let pill_y = STAMP_Y;
    let pill_h = STAMP_H;
    // Keep the backing inside the frame and to the right of the vertical crop.
    let pill_x1 = (pill_x + pill_w).min(WIDTH as i32);
    let pill_y1 = (pill_y + pill_h).min(HEIGHT as i32);
    let pill_w = (pill_x1 - pill_x).max(0);
    let pill_h = (pill_y1 - pill_y).max(0);
    if pill_w <= 0 || pill_h <= 0 {
        return None;
    }
    fill_rect(buf, pill_x, pill_y, pill_w, pill_h, STAMP_BACK, 220);
    let gy = pill_y + (pill_h - STAMP_CELL).max(0) / 2;
    let mut x = pill_x + pad_x;
    for ch in text.chars() {
        if ch == '/' {
            for dy in 0..18 {
                let sx = x + 9 - dy / 2;
                blend_px(buf, sx, gy + 3 + dy, STAMP_TEXT, 255);
                blend_px(buf, sx + 1, gy + 3 + dy, STAMP_TEXT, 255);
            }
            x += 12;
        } else if matches!(ch, 'J' | 'S' | 'T') {
            draw_ascii(buf, x, gy + 5, 2, ch.encode_utf8(&mut [0; 4]), STAMP_TEXT);
            x += 12;
        } else if let Some(i) = GLYPHS.chars().position(|c| c == ch) {
            draw_glyph_scaled(buf, i, x, gy, STAMP_TEXT, STAMP_CELL);
            x += stamp_advance(i);
        }
    }
    Some((pill_x, pill_y, pill_w, pill_h))
}

const AIERU_LABEL: &str = "機械学習素材提供　VOICEVOX:あいえるたん";

const CREDIT_CELL: i32 = 20;

fn credit_advance(i: usize) -> i32 {
    (glyph_advance(i) * CREDIT_CELL + CELL as i32 / 2) / CELL as i32
}

fn credit_width() -> i32 {
    AIERU_LABEL.chars().map(glyph_index).map(credit_advance).sum::<i32>() + STAMP_PAD_X * 2
}

pub(crate) fn draw_credit(buf: &mut [u8], voice: &str, visibility: f32) {
    if !matches!(voice, "Genesis / Kokoro / FS01 / Aieru" | "Genesis / Kokoro / FS01 / Aieru / EN"
        | "Genesis / Kokoro / FS01 / Aieru / EN+DE") || visibility <= 0.0 {
        return;
    }
    let width = credit_width();
    let left = ((visibility - 1.0) * width as f32).round() as i32;
    paint_credit(buf, left, STAMP_Y, width);
}

pub(crate) fn draw_sheep_credit(buf: &mut [u8], visibility: f32) {
    let rise = (visibility * STAMP_H as f32).round() as i32;
    if rise > 0 {
        paint_credit(buf, 0, HEIGHT as i32 - rise, credit_width());
    }
}

fn paint_credit(buf: &mut [u8], left: i32, top: i32, width: i32) {
    let mut x = left + STAMP_PAD_X;
    fill_rect(buf, left, top, width, STAMP_H, STAMP_BACK, 220);
    for i in AIERU_LABEL.chars().map(glyph_index) {
        draw_glyph_scaled(buf, i, x, top + (STAMP_H - CREDIT_CELL) / 2, STAMP_TEXT, CREDIT_CELL);
        x += credit_advance(i);
    }
}

/// Draws whatever is switched on. Cheap: one tiny struct copy, two small blits.
pub fn draw(buf: &mut [u8], frame_idx: u64) {
    if frame_idx % FPS as u64 == 0 {
        refresh_file_switches();
    }
    if meter_on() {
        paint_meter(buf, &snapshot(), render_ms());
    }
    if clock_on() {
        paint_clock(buf, &jst_now());
    }
    if stamp_on() {
        let (latest, _) = current_labels();
        paint_build_stamp(buf, latest.strip_suffix(" JST").unwrap_or(&latest));
    }
}

#[allow(dead_code)]
fn _frame_size_guard(buf: &[u8]) -> bool {
    buf.len() == WIDTH * HEIGHT * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP_L: i32 = 437;
    const CROP_R: i32 = 843;

    fn blank() -> Vec<u8> {
        vec![7u8; WIDTH * HEIGHT * 3]
    }

    fn changed_bounds(a: &[u8], b: &[u8]) -> Option<(i32, i32, i32, i32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let p = (y * WIDTH + x) * 3;
                if a[p..p + 3] != b[p..p + 3] {
                    x0 = x0.min(x as i32);
                    x1 = x1.max(x as i32);
                    y0 = y0.min(y as i32);
                    y1 = y1.max(y as i32);
                }
            }
        }
        (x1 >= 0).then_some((x0, y0, x1, y1))
    }

    #[test]
    fn parses_what_macos_prints() {
        let sysctl = "kern.memorystatus_vm_pressure_level: 1\nvm.swapusage: total = 0.00M  used = 0.00M  free = 0.00M  (encrypted)\n";
        assert_eq!(parse_level(sysctl), Some(1));
        assert_eq!(parse_swap_mb(sysctl), Some(0));
        assert_eq!(
            parse_level("kern.memorystatus_vm_pressure_level: 4"),
            Some(4)
        );
        assert_eq!(parse_level("kern.memorystatus_vm_pressure_level: 3"), None);
        assert_eq!(parse_level("garbage"), None);
        assert_eq!(
            parse_swap_mb(
                "vm.swapusage: total = 4096.00M  used = 1536.25M  free = 2559.75M  (encrypted)"
            ),
            Some(1536)
        );
        assert_eq!(
            parse_swap_mb("vm.swapusage: total = 4.00G  used = 1.50G  free = 2.50G"),
            Some(1536)
        );
        assert_eq!(parse_swap_mb("vm.swapusage: total"), None);
        let mp = "The system has 8589934592 (524288 pages with a page size of 16384).\nSystem-wide memory free percentage: 66%\n";
        assert_eq!(parse_free_pct(mp), Some(66));
        assert_eq!(
            parse_free_pct("System-wide memory free percentage: abc%"),
            None
        );
        assert_eq!(parse_free_pct(""), None);
        let top = "CPU usage: 37.82% user, 17.94% sys, 44.23% idle \nProcesses: 1\nCPU usage: 25.23% user, 6.39% sys, 68.37% idle \n";
        assert_eq!(
            parse_cpu_pct(top),
            Some(32),
            "uses the last (second) sample"
        );
        assert_eq!(parse_cpu_pct("nothing here"), None);
        assert_eq!(parse_cpu_pct("CPU usage: 1% user, 2% sys, 250% idle"), None);
    }

    #[test]
    fn night_sleep_jst_window_covers_22_to_06_and_obeys_marker_files() {
        assert!(!is_night_sleep_hour_jst(21));
        assert!(is_night_sleep_hour_jst(22));
        assert!(is_night_sleep_hour_jst(23));
        assert!(is_night_sleep_hour_jst(0));
        assert!(is_night_sleep_hour_jst(3));
        assert!(is_night_sleep_hour_jst(5));
        assert!(!is_night_sleep_hour_jst(6));
        assert!(!is_night_sleep_hour_jst(14));

        assert!(night_sleep_mode_at_hour(None, None, 22, true));
        assert!(night_sleep_mode_at_hour(None, None, 4, true));
        assert!(!night_sleep_mode_at_hour(None, None, 6, true));
        assert!(!night_sleep_mode_at_hour(None, Some("0"), 23, true));
        assert!(night_sleep_mode_at_hour(None, Some("1"), 12, true));

        let tmp = std::env::temp_dir().join(format!("night_sleep_ut_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("night_sleep.on"), b"").unwrap();
        assert!(night_sleep_mode_active(&tmp));
        assert!(night_english_mode_active(&tmp), "NightSleep automatically enables Night English broadcast");
        std::fs::write(tmp.join("night_english.off"), b"").unwrap();
        assert!(!night_english_mode_active(&tmp), "night_english.off opts back into Japanese voice");
        let _ = std::fs::remove_file(tmp.join("night_english.off"));
        std::fs::write(tmp.join("night_sleep.off"), b"").unwrap();
        assert!(!night_sleep_mode_active(&tmp), "night_sleep.off takes top kill-switch priority");
        std::fs::write(tmp.join("night_english.on"), b"").unwrap();
        assert!(night_english_mode_active(&tmp), "night_english.on allows daytime English testing");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn jst_conversion_matches_known_instants() {
        // 2026-12-03 18:24:05 UTC = 2026-12-04 03:24:05 JST, a Friday.
        let t = jst_from_unix(1_796_322_245);
        assert_eq!(
            (t.year, t.month, t.day, t.weekday, t.hour, t.minute, t.second),
            (2026, 12, 4, 5, 3, 24, 5)
        );
        // New Year rolls over in JST before UTC: 2026-12-31 15:30 UTC = 2027-01-01 00:30 JST (Friday).
        let t = jst_from_unix(1_798_731_000);
        assert_eq!(
            (t.year, t.month, t.day, t.weekday, t.hour, t.minute),
            (2027, 1, 1, 5, 0, 30)
        );
        // Epoch: 1970-01-01 09:00 JST, Thursday.
        let t = jst_from_unix(0);
        assert_eq!(
            (t.year, t.month, t.day, t.weekday, t.hour),
            (1970, 1, 1, 4, 9)
        );
        // Leap day.
        let t = jst_from_unix(1_709_164_800 - 9 * 3600 + 3600); // 2024-02-29 01:00 JST
        assert_eq!((t.year, t.month, t.day, t.weekday), (2024, 2, 29, 4));
    }

    #[test]
    fn clock_text_is_year_month_day_weekday_time() {
        let t = jst_from_unix(1_796_322_245);
        let text: String = clock_glyphs(&t)
            .iter()
            .map(|&i| GLYPHS.chars().nth(i).unwrap())
            .collect();
        assert_eq!(text, "2026年12月4日（金）");
        let time: String = clock_time_glyphs(&t)
            .iter()
            .map(|&i| GLYPHS.chars().nth(i).unwrap())
            .collect();
        assert_eq!(time, "03:24");
        for (wd, ch) in "日月火水木金土".chars().enumerate() {
            assert_eq!(GLYPHS.chars().nth(WEEKDAY_GLYPH[wd]), Some(ch));
        }
    }

    #[test]
    fn credit_tracks_popup_pixels_and_voice() {
        let blank = blank();
        let mut buf = blank.clone();
        let mut popup = crate::layout::McPopup::default();
        let route = "Genesis / Kokoro / FS01 / Aieru";
        for other in ["", "House Band", "MC / EN-KOE1 Night", "Genesis / Kokoro / FS01 / Tsumugi"] {
            draw_credit(&mut buf, other, 1.0);
            assert_eq!(buf, blank);
        }
        let mut widths = Vec::new();
        for frame in 0..80 {
            popup.tick(frame < 25, None, frame);
            buf.copy_from_slice(&blank);
            draw_credit(&mut buf, route, popup.visual());
            let row = &buf[STAMP_Y as usize * WIDTH*3..][..WIDTH*3];
            let width = row.chunks_exact(3).take_while(|p| *p != [7; 3]).count() as i32;
            assert_eq!(width, (popup.visual()*credit_width() as f32).round() as i32);
            widths.push(width);
        }
        assert!(widths[0] > 0 && widths[0] < widths[24]);
        assert_eq!(widths[24], credit_width());
        assert!(widths[55..].iter().any(|&w| w>0 && w<credit_width()));
        assert_eq!(buf, blank);
        draw_credit(&mut buf, route, 1.0);
        let mut title = blank.clone();
        draw_credit(&mut title, "Genesis / Kokoro / FS01 / Aieru / EN+DE", 1.0);
        assert_eq!(buf, title);
        let mut english = blank.clone();
        draw_credit(&mut english, "Genesis / Kokoro / FS01 / Aieru / EN", 1.0);
        assert_eq!(buf, english);
    }

    #[test]
    fn sheep_credit_slides_from_bottom_and_matches_mc_at_rest() {
        let mut mc = blank();
        draw_credit(&mut mc, "Genesis / Kokoro / FS01 / Aieru", 1.0);
        for rows in 0..=STAMP_H {
            let mut sheep = blank();
            draw_sheep_credit(&mut sheep, rows as f32 / STAMP_H as f32);
            let cut = (HEIGHT - rows as usize) * WIDTH * 3;
            assert!(sheep[..cut].iter().all(|&v| v == 7));
            assert_eq!(sheep[cut..], mc[STAMP_Y as usize * WIDTH * 3..][..sheep.len() - cut]);
        }
    }

    #[test]
    fn aieru_credit_fits_left_column() {
        assert!(AIERU_LABEL.chars().all(|c| GLYPHS.contains(c)));
        assert!(credit_width() < 437);
    }

    #[test]
    fn glyph_asset_has_every_glyph() {
        let n = GLYPHS.chars().count();
        assert_eq!(glyph_bytes().len(), n + n * CELL * CELL);
        for i in 0..n {
            if GLYPHS.chars().nth(i).unwrap().is_whitespace() {
                continue;
            }
            assert!(
                glyph_cell(i).unwrap().iter().any(|&a| a > 128),
                "glyph {i} is blank"
            );
        }
        // Stamp characters were appended after the clock set; clock indices stay put.
        assert_eq!(GLYPHS.chars().nth(21), Some('#'));
        assert_eq!(GLYPHS.chars().nth(22), Some('·'));
    }

    #[test]
    fn clock_stays_in_the_top_right_clear_of_everything() {
        for secs in [
            0i64,
            1_796_322_245,
            1_798_731_000,
            1_796_300_000 + 86_400 * 9,
            1_798_642_799,
            1_798_642_799 + 86_400 * 30,
        ] {
            let t = jst_from_unix(secs);
            let before = blank();
            let mut buf = before.clone();
            let pill = paint_clock(&mut buf, &t);
            let (x0, y0, x1, y1) = changed_bounds(&before, &buf).unwrap();
            assert!(
                x0 >= CROP_R + 4,
                "clock reaches into the vertical crop: x0={x0}"
            );
            assert!(x1 < WIDTH as i32 && y0 >= 0);
            assert!(y1 < 40, "clock stays in the top strip: y1={y1}");
            assert_eq!(pill.1 + pill.3 - 1, y1);
            assert!(y1 < 150, "above Rust ぬくみ (y150)");
        }
    }

    #[test]
    fn meter_sits_in_the_bottom_right_over_nukumi_below_the_face() {
        use crate::rust_nukumi::{BOX_X, BOX_Y};
        let before = blank();
        let mut buf = before.clone();
        paint_meter(&mut buf, &M1Snapshot::default(), None);
        let (x0, y0, x1, y1) = changed_bounds(&before, &buf).unwrap();
        assert!(x0 > CROP_R, "meter must stay right of the vertical crop: x {x0}..{x1}");
        assert!(x1 <= WIDTH as i32, "meter clipped the right edge: x1={x1}");
        assert!(x0 >= BOX_X, "meter should overlap ぬくみ, x0={x0}");
        assert!(x1 > BOX_X && x0 < BOX_X + 420, "meter must overlap the ぬくみ box");
        // Below the face/mouth (face ends around box y + 280) and clear of the stamp (y 706).
        assert!(y0 >= BOX_Y + 280, "meter covers the face/mouth: y0={y0}");
        assert!(y0 >= 500 && y1 <= 700, "meter y {y0}..{y1}");
        assert!(y1 < crate::m1_meter::STAMP_Y, "meter overlaps the build stamp");
    }

    #[test]
    fn cb_lineup_sits_above_the_subtitle_and_the_meter_is_on_the_right() {
        use crate::stage::{CB_LINEUP_H, CB_LINEUP_W, CB_LINEUP_X, CB_LINEUP_Y};
        // Compact bar lives in the crop, just above the subtitle (y 526), below the desk line.
        assert_eq!(CB_LINEUP_X, CROP_L);
        assert_eq!(CB_LINEUP_W, CROP_R - CROP_L);
        assert_eq!(CB_LINEUP_Y, 478);
        assert_eq!(CB_LINEUP_H, 48);
        assert_eq!(CB_LINEUP_Y + CB_LINEUP_H, 526, "bar must sit flush with the subtitle card");
        assert!(CB_LINEUP_Y >= 472, "bar covers the desk line");
        // Retired left widgets keep their old slots and stay out of the crop.
        assert_eq!(crate::stage::LLM_PANEL_Y, 222);
        assert!(crate::stage::LLM_PANEL_Y + crate::stage::LLM_PANEL_H <= crate::stage::BADGE_Y);
        assert!(crate::stage::BADGE_Y + crate::stage::BADGE_H + 8 <= 378);
        assert!(crate::stage::LLM_PANEL_X + crate::stage::LLM_PANEL_W < CROP_L);
        // Meter is in the right column, overlapping ぬくみ below the face, above the stamp.
        assert_eq!(METER_X, CLOCK_RIGHT - METER_W);
        assert!(METER_X > CROP_R);
        assert!(METER_Y >= 500 && METER_Y + METER_H <= 716);
        assert!(METER_Y + METER_H < STAMP_Y);
        // Bar must not cover the face, clock, outfit, or meter (those are all in the right column).
        assert!(CB_LINEUP_X + CB_LINEUP_W <= CROP_R);
        assert!(CB_LINEUP_Y + CB_LINEUP_H <= METER_Y);
    }

    #[test]
    fn meter_shows_dashes_when_nothing_could_be_read() {
        let lines = meter_lines(&M1Snapshot::default(), None);
        assert_eq!(lines[0], "M1 -- FREE --");
        assert_eq!(lines[1], "CPU -- SWAP --");
        assert_eq!(lines[2], "FRAME --");
        let s = M1Snapshot {
            level: Some(2),
            free_pct: Some(12),
            cpu_pct: Some(93),
            swap_mb: Some(2048),
        };
        let lines = meter_lines(&s, Some(3.14));
        assert_eq!(lines[0], "M1 WARN FREE 12%");
        assert_eq!(lines[1], "CPU 93% SWAP 2.0G");
        assert_eq!(lines[2], "FRAME 3.1MS");
    }

    #[test]
    fn colours_follow_the_level() {
        assert_eq!(level_style(Some(1)).1, GREEN);
        assert_eq!(level_style(Some(2)).1, AMBER);
        assert_eq!(level_style(Some(4)).1, RED);
        assert_eq!(level_style(None).1, GREY);
        assert_eq!(load_color(10.0, 60.0, 85.0), GREEN);
        assert_eq!(load_color(70.0, 60.0, 85.0), AMBER);
        assert_eq!(load_color(90.0, 60.0, 85.0), RED);
        // The accent bar on the left edge of the meter carries the level colour.
        for (lvl, col) in [(Some(1u8), GREEN), (Some(2), AMBER), (Some(4), RED)] {
            let mut buf = blank();
            paint_meter(
                &mut buf,
                &M1Snapshot {
                    level: lvl,
                    ..Default::default()
                },
                None,
            );
            let p = (((METER_Y + 50) as usize) * WIDTH + METER_X as usize + 1) * 3;
            assert_eq!(&buf[p..p + 3], &col);
        }
    }

    #[test]
    fn smoothed_render_time_tracks_the_frames() {
        RENDER_US.store(0, Ordering::Relaxed);
        assert_eq!(render_ms(), None);
        note_render(Duration::from_micros(4000));
        assert_eq!(render_ms(), Some(4.0));
        note_render(Duration::from_micros(12_000));
        assert_eq!(render_ms(), Some(5.0));
        RENDER_US.store(0, Ordering::Relaxed);
    }

    #[test]
    fn draw_is_silent_until_started_and_obeys_the_off_files() {
        // Not started: both switches are off by default, so the frame is untouched.
        METER_ENV_ON.store(false, Ordering::Relaxed);
        CLOCK_ENV_ON.store(false, Ordering::Relaxed);
        let before = blank();
        let mut buf = before.clone();
        draw(&mut buf, 1);
        assert_eq!(buf, before);
        // The off files are looked up by name in the work dir.
        let dir = std::env::temp_dir().join(format!("m1-meter-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!file_off(&dir, "m1_meter.off"));
        std::fs::write(dir.join("m1_meter.off"), b"").unwrap();
        assert!(file_off(&dir, "m1_meter.off"));
        assert!(!file_off(&dir, "m1_clock.off"));
        std::fs::remove_dir_all(&dir).unwrap();
        // Switch logic.
        METER_ENV_ON.store(true, Ordering::Relaxed);
        METER_FILE_OFF.store(true, Ordering::Relaxed);
        assert!(!meter_on());
        METER_FILE_OFF.store(false, Ordering::Relaxed);
        assert!(meter_on());
        METER_ENV_ON.store(false, Ordering::Relaxed);
        assert!(!meter_on());
    }

    #[test]
    fn env_switch_words() {
        assert!(!env_value_allows(Some("off")));
        assert!(!env_value_allows(Some("OFF")));
        assert!(!env_value_allows(Some("0")));
        assert!(!env_value_allows(Some("false")));
        assert!(!env_value_allows(Some("no")));
        assert!(env_value_allows(Some("1")));
        assert!(env_value_allows(None));
    }

    #[test]
    fn hud_cost_per_frame_is_tiny() {
        let mut buf = blank();
        let t = jst_from_unix(1_796_322_245);
        let s = M1Snapshot {
            level: Some(1),
            free_pct: Some(66),
            cpu_pct: Some(32),
            swap_mb: Some(0),
        };
        let n = 300;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            paint_meter(&mut buf, &s, Some(3.0));
            paint_clock(&mut buf, &t);
            paint_build_stamp(&mut buf, "#36 · 5a9ee77");
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("M1_HUD_FRAME_MS {ms:.3}");
        assert!(ms < 10.0, "HUD took {ms} ms a frame");
    }

    #[test]
    fn build_stamp_sits_under_the_youtube_watermark_clear_of_the_outfit_caption() {
        // Outfit caption sits just above ぬくみ; the stamp stays in the bottom-right
        // watermark corner and must not climb into the caption.
        assert!(crate::nukumi_outfit::LABEL_Y + crate::nukumi_outfit::LABEL_BAND_H <= crate::rust_nukumi::BOX_Y);
        assert!(STAMP_Y > crate::nukumi_outfit::LABEL_Y + crate::nukumi_outfit::LABEL_BAND_H);

        let before = blank();
        let mut buf = before.clone();
        // Outfit name first, as on air, then the stamp on top of ぬくみ.
        let caption = crate::nukumi_outfit::draw_outfit_name(
            &mut buf,
            crate::rust_nukumi::BOX_X,
            crate::rust_nukumi::BOX_Y,
            "ギンガムチェック",
            "Gingham",
        )
        .unwrap();
        let after_caption = buf.clone();
        let pill = paint_build_stamp(&mut buf, "#36 · 5a9ee77").unwrap();
        let (x0, y0, x1, y1) = changed_bounds(&after_caption, &buf).unwrap();

        assert!(y0 >= STAMP_Y, "stamp y0={y0}");
        assert!(y1 < HEIGHT as i32, "stamp clipped the bottom: y1={y1}");
        assert!(y1 >= STAMP_Y && y1 < STAMP_Y + STAMP_H, "stamp y1={y1}");
        assert!(y0 >= 70, "must stay out of the top blind zone");
        assert!(x1 < WIDTH as i32);
        assert!(
            x0 > CROP_R,
            "stamp must stay right of the vertical crop: x0={x0}"
        );
        assert!(
            x0 < CROP_L || x0 > CROP_R,
            "stamp entered the centre column"
        );
        // Right-aligned near x 1270, last ~100px.
        assert!(x1 >= 1260 && x1 <= 1279, "right edge x1={x1}");
        assert!(
            x1 - x0 <= 240,
            "stamp wider than expected: {}px",
            x1 - x0
        );
        assert_eq!(pill.1, STAMP_Y);
        assert!(pill.3 <= STAMP_H);

        // No overlap with the outfit caption band.
        let (cx, cy, cw, ch) = caption;
        let overlap =
            pill.0 < cx + cw && pill.0 + pill.2 > cx && pill.1 < cy + ch && pill.1 + pill.3 > cy;
        assert!(!overlap, "stamp {pill:?} overlaps caption {caption:?}");
        assert!(pill.1 >= cy + ch);

        // Empty text is a no-op; SHA-only still paints.
        let silent = after_caption.clone();
        let mut tmp = silent.clone();
        assert!(paint_build_stamp(&mut tmp, "").is_none());
        assert_eq!(tmp, silent);
        assert!(paint_build_stamp(&mut tmp, "5a9ee77").is_some());
        assert_ne!(tmp, silent);
    }

    #[test]
    fn same_revision_replacement_advances_stamp_but_restart_does_not() {
        let dir = std::env::temp_dir().join(format!("station-build-identity-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("station");
        let next = dir.join("station.new");
        let rev = "0456789abcdef0123456789abcdef0123456789a";
        std::fs::write(&bin, b"binary A").unwrap();
        let a = station_build_identity(rev, &bin).unwrap();
        assert_eq!(station_activation(&dir, &a, 1797995570), 1797995570);
        assert_eq!(station_activation(&dir, &a, 1797995575), 1797995570);
        // A deterministic rebuild can yield byte-identical executables.
        // A remote artifact can also have an older build mtime. Its actual
        // on-air replacement, not the historical mtime, advances the HUD.
        std::fs::write(&next, b"binary A").unwrap();
        std::fs::File::options().write(true).open(&next).unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1797995500)).unwrap();
        std::fs::rename(&next, &bin).unwrap();
        let b = station_build_identity(rev, &bin).unwrap();
        assert_ne!(a, b);
        let second = station_activation(&dir, &b, 1797995581);
        assert_eq!(second, 1797995581);
        assert_eq!(station_activation(&dir, &b, 1797995590), second);
        let build = "#228 · 0456789 · 12/13 09:48 JST";
        assert_eq!(live_labels(build, 1797995570, "", "", "").0,
                   "#228 · 0456789 12/23 12:12:50 JST");
        assert_eq!(live_labels(build, second, "", "", "").0,
                   "#228 · 0456789 12/23 12:13:01 JST");
        assert!(live_labels(build, second, r#"{"time":1797995582}"#, "", "").0.ends_with("12:13:02 JST"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mc_stamp_tracks_valid_packets_and_uses_activation_time() {
        let ptr = r#"{"active":{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","commit":"1234567890123456789012345678901234567890","rules":"ON"},"previous":{"rules":"OFF"},"time":1797995580}"#;
        let packet = ptr.replace("1797995580", "1797995748665").replace("previous", "unused").replace("\"active\"", "\"renderer\":\"Kokoro\",\"state\":\"packet-produced\",\"active\"");
        let build = "#228 · 065145c · 12/13 09:48 JST";
        let (new, mc) = live_labels(build, 1797995570, ptr, "", &packet);
        assert!(mc.is_some());
        assert_eq!(new, "#228 · 065145c 12/23 12:13:00 JST");
        assert!(STAMP_RIGHT - stamp_width(&new) - STAMP_PAD_X > CROP_R, "width {}", stamp_width(&new));
        assert_eq!(live_labels(build, 1797995570, ptr, "", "").0, new);
        assert!(live_labels(build, 1797995581, ptr, "", &packet).0.ends_with("12:13:01 JST"));
        assert!(live_labels(build, 1797995570, ptr, r#"{"time":1797995582}"#, &packet).0.ends_with("12:13:02 JST"));
        assert_eq!(mc_stamp(ptr, &packet).unwrap(), "MC 1234567 RULES ON 12:13:00 JST");
        for bad in ["aaaa", "1234567", "packet-produced", "Kokoro", "1797995748665"] {
            assert!(mc_stamp(ptr, &packet.replace(bad,"0")).is_none());
        }
        assert!(mc_stamp(&ptr.replace("rules","unknown"), &packet).unwrap().contains("RULES --"));
        let off = mc_stamp(&ptr.replace("ON","OFF"), &packet).unwrap();
        assert!(off.contains("RULES OFF"));
        let mut buf = blank();
        paint_build_stamp(&mut buf, &new);
        let top = STAMP_Y as usize * WIDTH * 3;
        assert!(buf[..top].iter().all(|&b| b == 7));
        assert!(buf[top..].iter().any(|&b| b > 100));
    }

    #[test]
    fn dated_stamp_fits_the_right_column_and_draws_the_suffix() {
        let mut buf = blank();
        let label = "#124 · 065145c · 12/13 09:48 JST";
        let (x, y, w, h) = paint_build_stamp(&mut buf, label).unwrap();
        assert!(x > CROP_R && x + w == STAMP_RIGHT + STAMP_PAD_X, "x={x} w={w}");
        assert!(y >= METER_Y + METER_H && y + h <= HEIGHT as i32);
        for (idx, ch) in label.char_indices() {
            if matches!(ch, '/' | 'J' | 'S' | 'T') {
                let left = x + STAMP_PAD_X + stamp_width(&label[..idx]);
                assert!(
                    (y..y + h).any(|row| (left..left + 12)
                        .any(|col| { buf[3 * (row as usize * WIDTH + col as usize)] > 180 })),
                    "missing {ch}"
                );
            }
        }
    }

    #[test]
    fn build_stamp_obeys_the_off_file_and_env() {
        STAMP_ENV_ON.store(true, Ordering::Relaxed);
        STAMP_FILE_OFF.store(true, Ordering::Relaxed);
        assert!(!stamp_on());
        STAMP_FILE_OFF.store(false, Ordering::Relaxed);
        assert!(stamp_on());
        STAMP_ENV_ON.store(false, Ordering::Relaxed);
        assert!(!stamp_on());
        let dir = std::env::temp_dir().join(format!("build-stamp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!file_off(&dir, "build_stamp.off"));
        std::fs::write(dir.join("build_stamp.off"), b"").unwrap();
        assert!(file_off(&dir, "build_stamp.off"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Full-stage sample: `M1_METER_DUMP=/path/stage_full.ppm cargo test --release dump_m1_hud -- --ignored`
    #[test]
    #[ignore]
    fn dump_m1_hud() {
        use crate::stage::{SceneCue, StageWorld, OTHER_LINE_BRAIN};
        let Some(path) = std::env::var_os("M1_METER_DUMP") else {
            return;
        };
        // A full thinking overlay, as on air, so the columns are checked against the new layout.
        let txt = std::env::temp_dir().join("m1_hud_think.txt");
        let ppm = std::env::temp_dir().join("m1_hud_think.ppm");
        std::fs::write(
            &txt,
            "まず、LLMの使い道を考える。\n業務の要約、下書き、翻訳。".repeat(40),
        )
        .unwrap();
        let ok = Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/scripts/render_thinking_pgm.py"
            ))
            .arg(&txt)
            .arg(&ppm)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            crate::stage::set_thinking_overlay(Some(&std::fs::read(&ppm).unwrap()));
        }
        // Optional card: `M1_HUD_SUBTITLE="line\n..."`.
        // `M1_HUD_SPEAKER` (default ぬくみ on the stage, ロボアンカ on the card) and
        // `M1_HUD_MODEL` (Mac/PC subtitle credit) are read once here, not per frame.
        // `M1_HUD_BADGE=0` skips the retired interview caption.
        let speaker = std::env::var("M1_HUD_SPEAKER").unwrap_or_else(|_| "ぬくみ".into());
        let card_speaker = if speaker == "ぬくみ" {
            "ロボアンカ".to_string()
        } else {
            speaker.clone()
        };
        let model = std::env::var("M1_HUD_MODEL").unwrap_or_default();
        let card = std::env::var("M1_HUD_SUBTITLE").ok().and_then(|sub| {
            let ppm = std::env::temp_dir().join("m1_hud_card.ppm");
            let mut cmd = Command::new("python3");
            cmd.arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/scripts/render_sub_pgm.py"
            ))
            .args([&card_speaker, &sub.replace("\\n", "\n"), "LIVE"])
            .arg(&ppm);
            if matches!(card_speaker.as_str(), "Mac" | "PC") && !model.trim().is_empty() {
                cmd.arg("--model").arg(&model);
            }
            cmd.status().ok()?;
            crate::stage::SubtitleOverlay::from_pnm_bytes(&std::fs::read(&ppm).ok()?)
        });
        // Preview-only: `M1_HUD_MANZAI=1` fills the compact C.B. bar with the manzai roster.
        if std::env::var("M1_HUD_MANZAI").ok().as_deref() == Some("1") {
            let now = std::time::Instant::now();
            crate::stage::cb_manzai_note("robo", "PC", crate::stage::CB_PC_MODEL, crate::stage::CB_PC_SPEC, now);
            crate::stage::cb_manzai_note(
                "maru3",
                "Mac",
                crate::stage::CB_MAC_MODEL,
                crate::stage::CB_MAC_SPEC,
                now,
            );
        }
        let mut world = StageWorld::new();
        world.enable_rust_nukumi();
        let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
        for f in 0..20u64 {
            world.step_and_render(
                &mut buf,
                crate::fuse::AirState::Live,
                f,
                &speaker,
                0.6,
                &SceneCue::default(),
                card.as_ref(),
                OTHER_LINE_BRAIN,
            );
        }
        if std::env::var("M1_HUD_BADGE").ok().as_deref() != Some("0") {
            crate::interview_status::set_caption_for_test(2);
            crate::interview_status::draw(&mut buf);
        }
        let s = M1Snapshot {
            level: Some(1),
            free_pct: Some(66),
            cpu_pct: Some(32),
            swap_mb: Some(0),
        };
        paint_meter(&mut buf, &s, Some(3.4));
        paint_clock(&mut buf, &jst_from_unix(1_796_322_245));
        paint_build_stamp(&mut buf, "#36 · 5a9ee77");
        let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
        out.extend_from_slice(&buf);
        std::fs::write(path, out).unwrap();
    }
}
