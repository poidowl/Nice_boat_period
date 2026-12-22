//! Opt-in Kokoro adapter for eligible, unmasked MC lines only.
// The existing priority, disabled switches, timing and credit checks stay in force.
use super::{fusion, mouth_spans, MoraEvent, TimedMora, TimedUtterance};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: u64 = 12 + 360 * 24 + 3000 * 480 * 4;
const ROUTE: &str = "Genesis / Kokoro / FS01";

fn request(text: &str, events: &[MoraEvent]) -> Option<String> {
    use crate::manzai::json_escape;
    if events.is_empty() || events.len() > 360 || text.chars().count() > 360 {
        return None;
    }
    let names = events
        .iter()
        .map(|m| format!("\"{}\"", json_escape(&m.raw)))
        .collect::<Vec<_>>();
    // The caller supplies no intention and this entry must never infer one.
    Some(format!(
        "{{\"text\":\"{}\",\"moras\":[{}]}}",
        json_escape(text),
        names.join(",")
    ))
}

fn call(input: String) -> Option<Vec<u8>> {
    request_node(
        input,
        include_str!("kokoro_start.cjs"),
        Duration::from_millis(1500),
    )
}

fn request_node(input: String, program: &str, timeout: Duration) -> Option<Vec<u8>> {
    if input.len() > 16384 {
        return None;
    }
    let start = Instant::now();
    let mut child = [
        "node",
        "/opt/homebrew/bin/node",
        "/usr/local/bin/node",
        "/usr/bin/node",
    ]
    .iter()
    .find_map(|exe| {
        let mut cmd = Command::new(exe);
        // Do not pass broadcast credentials or Node preload hooks to the renderer.
        cmd.env_clear();
        for key in [
            "HOME",
            "PATH",
            "KOKORO_DIR",
            "KOKORO_LAWS_SHA256",
            "KOKORO_UNITS_SHA256",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.args(["-e", program])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })?;
    let body = (|| {
        let mut pipe = child.stdout.take()?.take(LIMIT + 1);
        let mut stdin = child.stdin.take()?;
        let read = thread::Builder::new()
            .spawn(move || {
                let mut b = Vec::new();
                pipe.read_to_end(&mut b).ok()?;
                (b.len() as u64 <= LIMIT).then_some(b)
            })
            .ok()?;
        let send = thread::Builder::new()
            .spawn(move || stdin.write_all(input.as_bytes()))
            .ok()?;
        while start.elapsed() < timeout {
            if let Some(status) = child.try_wait().ok()? {
                if !status.success() {
                    return None;
                }
                // The deadline covers both pipes too. Never join a blocked
                // reader if a descendant inherited the pipe.
                if !read.is_finished() || !send.is_finished() {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                send.join().ok()?.ok()?;
                let b = read.join().ok()??;
                return (start.elapsed() < timeout).then_some(b);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    })();
    if body.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    body
}

// Keep the original f32 station sum order and ties-to-even conversion.
fn sum32(x: &[f32]) -> f32 {
    if x.len() < 8 {
        return x.iter().copied().sum();
    }
    if x.len() > 128 {
        let split = (x.len() / 16) * 8;
        return sum32(&x[..split]) + sum32(&x[split..]);
    }
    let mut lanes = [0f32; 8];
    let mut rows = x.chunks_exact(8);
    for row in rows.by_ref() {
        for (a, b) in lanes.iter_mut().zip(row) {
            *a += *b;
        }
    }
    let p = |i: usize| (lanes[i] + lanes[i + 1]) + (lanes[i + 2] + lanes[i + 3]);
    rows.remainder().iter().fold(p(0) + p(4), |a, b| a + b)
}
fn normalise(x: Vec<f32>) -> Option<Vec<f32>> {
    let mut hi = f32::NEG_INFINITY;
    let mut lo = f32::INFINITY;
    for &y in &x {
        if !y.is_finite() || y.abs() >= 100. {
            return None;
        }
        hi = hi.max(y);
        lo = lo.min(y);
    }
    if hi - lo <= 1e-6 {
        return None;
    }
    let mean = sum32(&x) / x.len() as f32;
    let d = x.iter().map(|&v| (v - mean).powi(2)).collect::<Vec<_>>();
    let power = sum32(&d);
    if !(power.is_finite() && power > 0.) {
        return None;
    }
    let rms = ((power / x.len() as f32) as f64).sqrt() as f32;
    let gain = ((0.78f32 as f64 / hi.max(-lo) as f64).min(0.06f32 as f64 / rms as f64)) as f32;
    let wide = x
        .into_iter()
        .map(|y| (y * gain * 32767.).round_ties_even() / 32768.)
        .collect::<Vec<_>>();
    Some(wide)
}

fn to_24k(x: Vec<f32>) -> Option<Vec<i16>> {
    let wide = normalise(x)?;
    let samples = fusion::decimate(&wide, wide.len() / 2);
    let pcm = samples
        .iter()
        .map(|y| (y * 32767.).round() as i16)
        .collect::<Vec<_>>();
    if pcm.is_empty() || pcm.iter().all(|x| *x == 0) {
        return None;
    }
    Some(pcm)
}

fn decode(data: &[u8], timing: &[TimedMora], events: &[MoraEvent]) -> Option<TimedUtterance> {
    let word = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    if data.get(..4)? != b"KKR1" {
        return None;
    }
    let (n, ticks) = (word(4)?, word(8)?);
    if !(1..=360).contains(&n)
        || n != events.len()
        || n != timing.len()
        || !(1..=3000).contains(&ticks)
        || data.len() != 12 + n * 24 + ticks * 480 * 4
    {
        return None;
    }
    // Keep the caller's clock intact even if the last mark or sample fails.
    let mut events = events.to_vec();
    let mut starts = Vec::with_capacity(n);
    let mut prev = 0;
    for (i, (m, e)) in timing.iter().zip(events.iter_mut()).enumerate() {
        let a = 12 + i * 24;
        let (from, to) = (word(a)?, word(a + 4)?);
        let (left, c, mid, end) = (word(a + 8)?, word(a + 12)?, word(a + 16)?, word(a + 20)?);
        if from != m.source.start
            || to != m.source.end
            || !(prev <= left && left <= c && c < mid && mid < end && end <= ticks)
            || mid != c + (end - c) / 2
            || (i == 0 && left == 0)
            || (i + 1 == n && end == ticks)
            || (e.c == crate::kuda::text::Consonant::None) != (c == left)
        {
            return None;
        }
        if i > 0 && ((timing[i - 1].source.end == from) != (prev == left)) {
            return None;
        }
        prev = end;
        starts.push((left * 10) as u32);
        // mouth_spans floors milliseconds. Preserve the exact ten-ms grid.
        let sec = |frame: usize| (frame as f64 * 10. + 1e-7) / 1000.;
        e.a = sec(left);
        e.c_end = sec(c);
        e.e = sec(end);
        // This station score never requests pronunciation variants.
        e.devoiced = false;
    }
    let x = data[12 + n * 24..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    Some(TimedUtterance {
        pcm: to_24k(x)?,
        sr: 24000,
        voice_route: ROUTE,
        beep_ranges: vec![],
        mora_starts_ms: starts,
        mouth: mouth_spans(&events, 0),
    })
}

pub(super) fn render(
    text: &str,
    timing: &[TimedMora],
    events: &[MoraEvent],
) -> Option<TimedUtterance> {
    if std::env::var("NUKUMI_KOKORO").as_deref() != Ok("1")
        || std::env::var("NUKUMI_GENESIS").as_deref() == Ok("0")
    {
        return None;
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let root = home.join(".local/share/nukumi-genesis");
    if !home.is_absolute()
        || !PathBuf::from(std::env::var_os("KOKORO_DIR")?).is_absolute()
        || std::env::var_os("KOKORO_LAWS_SHA256").is_none()
        || std::env::var_os("KOKORO_UNITS_SHA256").is_none()
        || !root.join("current/credit.txt").is_file()
        || !root.join("current/join.ready").exists()
        || ["off", "join.off", "path.off", "engines/off", "kokoro.off"]
            .iter()
            .any(|n| root.join(n).exists())
    {
        return None;
    }
    let result = request(text, events)
        .and_then(call)
        .and_then(|data| decode(&data, timing, events));
    if result.is_none() {
        eprintln!("[MC] Kokoro rejected or exceeded the line deadline, using the existing full-line route");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuda::text::{Consonant, MoraKind, Vowel};

    fn vowel() -> MoraEvent {
        MoraEvent {
            raw: "ア".into(),
            kind: MoraKind::Cv,
            c: Consonant::None,
            v: Some(Vowel::A),
            pal: false,
            a: 0.,
            c_end: 0.,
            e: 0.,
            p_len: 0,
            next_place: None,
            n_place: None,
            devoiced: false,
            is_phrase_start: false,
            is_phrase_end: false,
            is_utt_end: false,
        }
    }

    #[test]
    fn kkr1_checks_source_clock_and_entire_pcm() {
        let timing = super::super::score("あ、あ", 1.).unwrap().timing;
        let events = [vowel(), vowel()];
        let mut packet = b"KKR1".to_vec();
        for n in [2u32, 9, 0, 3, 1, 1, 2, 4, 6, 9, 5, 5, 6, 8] {
            packet.extend_from_slice(&n.to_le_bytes());
        }
        packet.resize(60 + 9 * 480 * 4, 0);
        packet[60 + 480 * 4..64 + 480 * 4].copy_from_slice(&1f32.to_le_bytes());
        let read = |bytes: &[u8]| decode(bytes, &timing, &events);
        let v = read(&packet).unwrap();
        assert_eq!(v.mora_starts_ms, [10, 50]);
        assert_eq!(v.pcm.len(), 9 * 240);
        assert_eq!(v.mouth[1].end_ms, 80);
        assert!(read(&packet[..packet.len() - 1]).is_none());
        // Magic, count, duration, UTF-8, onset, vowel centre, gap, overlap, padding, last sample.
        for (at, value) in [
            (0, 0),
            (4, 1),
            (8, 3001),
            (12, 1),
            (16, 2),
            (20, 0),
            (24, 2),
            (28, 3),
            (32, 5),
            (36, 3),
            (40, 8),
            (44, 3),
            (56, 9),
            (packet.len() - 4, f32::NAN.to_bits()),
            (60, 100f32.to_bits()),
        ] {
            let mut bad = packet.clone();
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(read(&bad).is_none(), "bad packet offset {at}");
        }
        packet[60..].fill(0);
        assert!(read(&packet).is_none());
        packet.push(0);
        assert!(read(&packet).is_none());
        assert_eq!(events[1].a, 0.);
    }

    #[test]
    fn node_requires_complete_success_before_deadline() {
        let send = |program, ms| request_node("{}".into(), program, Duration::from_millis(ms));
        assert_eq!(
            send("process.stdin.resume();process.stdout.write('OK')", 2000).unwrap(),
            b"OK"
        );
        assert!(send("process.stdout.write('KKR1');process.exitCode=1", 2000).is_none());
        assert!(send("process.stdout.write('KKR1');setInterval(()=>{},2000)", 150).is_none());
        assert!(send("process.stdout.write(Buffer.alloc(6000000))", 2000).is_none());
    }

    #[test]
    fn only_station_reading_and_mora_spellings_reach_stdin() {
        assert!(request("あ", &[]).is_none());
        assert!(request(&"あ".repeat(361), &[vowel()]).is_none());
        assert!(request("あ", &vec![vowel(); 361]).is_none());
        assert_eq!(
            request("あ", &[vowel()]).unwrap(),
            r#"{"text":"あ","moras":["ア"]}"#
        );
    }
}
