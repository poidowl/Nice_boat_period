//! Opt-in Kokoro adapter for eligible, unmasked MC lines only.
// The existing priority, disabled switches, timing and credit checks stay in force.
use super::{fusion, mouth_spans, MoraEvent, TimedMora, TimedUtterance};
use crate::myna_reaction::Verdict;
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: u64 = 12 + 360 * 24 + 3000 * 480 * 4;
const ROUTE: &str = "Genesis / Kokoro / FS01";
const DM02_ROUTE: &str = "Genesis / AKINA / DM02";

pub(super) fn dm02_requested() -> bool {
    std::env::var("NUKUMI_KOKORO").as_deref() == Ok("1")
        && std::env::var("KOKORO_FORMAT").as_deref() == Ok("dm02")
}

fn request(text: &str, events: &[MoraEvent], myna: Option<Verdict>) -> Option<String> {
    use crate::manzai::json_escape;
    if events.is_empty() || events.len() > 360 || text.chars().count() > 360 {
        return None;
    }
    let names = events
        .iter()
        .map(|m| format!("\"{}\"", json_escape(&m.raw)))
        .collect::<Vec<_>>();
    // Never infer a result from the reading. Verdict::parse has checked
    // JS integer precision. The reveal frame stays in the station.
    let evidence = if let Some(v) = myna {
        format!(
            r#","myna":{{"guess":{},"actual":{},"count":{},"seen":{}}}"#,
            v.guess, v.actual, v.count, v.seen
        )
    } else {
        String::new()
    };
    Some(format!(
        "{{\"text\":\"{}\",\"moras\":[{}]{}}}",
        json_escape(text),
        names.join(","),
        evidence
    ))
}

// Only fixed codes cross the station boundary. runtime.mjs deliberately
// reports a stage (e.g. render covers missing phones), not its exception.
fn failure(code: Option<i32>, diagnostic: &[u8]) -> &'static str {
    match (code, diagnostic) {
        (Some(40), _) => "kokoro_release",
        (Some(41), _) => "kokoro_pair_mismatch",
        (Some(42), _) => "kokoro_runtime",
        (Some(1), b"Kokoro rejected: input\n") => "kokoro_request",
        (Some(1), b"Kokoro rejected: voice\n") => "kokoro_private_voice",
        (Some(1), b"Kokoro rejected: sieve\n") => "kokoro_sieve",
        (Some(1), b"Kokoro rejected: render\n") => "kokoro_render",
        (Some(1), b"Kokoro rejected: output\n") => "kokoro_output",
        _ => "kokoro_node",
    }
}

const HANAMARU: &str = "Genesis / Kokoro / FS01 / Hanamaru";
const AIERU: &str = "Genesis / Kokoro / FS01 / Aieru";
const TSUMUGI: &str = "Genesis / Kokoro / FS01 / Tsumugi";

fn spawn_node(program: &str) -> Result<std::process::Child, &'static str> {
    [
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
            "KOKORO_FORMAT",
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
            .stderr(Stdio::piped())
            .spawn()
            .ok()
    })
    .ok_or("kokoro_node")
}

// Keep one warm FS01 runtime on the sender thread. Each response is
// length-prefixed, and a timeout discards the entire pipe, never the next line.
thread_local! {
    static WARM: std::cell::RefCell<Option<std::process::Child>> = const { std::cell::RefCell::new(None) };
}

fn fs01(input: String, caption: Option<&str>) -> Result<(Vec<u8>, &'static str), &'static str> {
    let start = Instant::now();
    let timeout = crate::air::mc_budget();
    if input.len() > 16384 || input.contains('\n') { return Err("kokoro_request"); }
    WARM.with(|slot| {
        let mut child = match slot.take() {
            Some(c) => c,
            None => spawn_node(concat!("const warm = true;\n", include_str!("kokoro_start.cjs")))?,
        };
        let mut tx = child.stdin.take().unwrap();
        let mut rx = child.stdout.take().unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        // The one-shot fallback still receives the original kana-only request.
        let work = caption.filter(|s| s.len() <= 2048).map(|s|
            format!(r#"{{"caption":"{}","reading":{}}}"#, crate::manzai::json_escape(s), input)
        ).filter(|s| s.len() <= 16384 && !s.contains('\n')).unwrap_or_else(|| input.clone());
        let deadline = start + timeout;
        let job = thread::Builder::new().spawn(move || {
            let result = (|| -> std::io::Result<_> {
                for attempt in 0..2 {
                    tx.write_all(work.as_bytes())?;
                    tx.write_all(b"\n")?;
                    let mut header = [0; 4];
                    rx.read_exact(&mut header)?;
                    let n = u32::from_le_bytes(header);
                    if n as u64 > LIMIT { return Err(std::io::ErrorKind::InvalidData.into()); }
                    let mut bytes = vec![0; n as usize];
                    rx.read_exact(&mut bytes)?;
                    // Retry only a transient local reader failure within the original deadline.
                    if bytes == [2] && attempt == 0
                        && deadline.saturating_duration_since(Instant::now()) > Duration::from_millis(500) {
                        continue;
                    }
                    return Ok((tx, rx, bytes));
                }
                unreachable!()
            })();
            let _ = send.send(result);
        });
        let response = if job.is_ok() {
            recv.recv_timeout(timeout.saturating_sub(start.elapsed())).map_err(|_| "kokoro_timeout")
        } else { Err("kokoro_io") };
        let err = match response {
            Ok(Ok((tx, rx, bytes))) if !bytes.is_empty() => {
                child.stdin = Some(tx);
                child.stdout = Some(rx);
                slot.replace(Some(child));
                return match bytes.as_slice() {
                    [1] => Err("kokoro_render"),
                    [2] => Err("kokoro_reading_unavailable"),
                    _ => Ok((bytes, AIERU)),
                };
            }
            Ok(Ok(_)) => None, // another profile: use its original CLI
            Ok(Err(_)) => Some("kokoro_io"),
            Err(e) => Some(e),
        };
        let _ = child.kill();
        let code = child.wait().ok().and_then(|s| s.code());
        // The warm and one-shot launchers use the same reserved exit codes.
        if err == Some("kokoro_io") && matches!(code, Some(40..=42)) {
            return Err(failure(code, &[]));
        }
        if let Some(e) = err { return Err(e); }
        request_node(input, include_str!("kokoro_start.cjs"), timeout.saturating_sub(start.elapsed()))
    })
}

fn request_node(
    input: String, program: &str, timeout: Duration,
) -> Result<(Vec<u8>, &'static str), &'static str> {
    if input.len() > 16384 {
        return Err("kokoro_request");
    }
    let start = Instant::now();
    let mut child = spawn_node(program)?;
    let body = (|| {
        let io = "kokoro_io";
        let mut pipe = child.stdout.take().ok_or(io)?.take(LIMIT + 1);
        let mut diagnostic = child.stderr.take().ok_or(io)?.take(64);
        let mut stdin = child.stdin.take().ok_or(io)?;
        let read = thread::Builder::new()
            .spawn(move || {
                let mut b = Vec::new();
                pipe.read_to_end(&mut b).map_err(|_| io)?;
                if b.len() as u64 > LIMIT {
                    return Err("kokoro_packet");
                }
                // The CLI writes just one short, fixed status on failure.
                let mut reason = Vec::new();
                diagnostic.read_to_end(&mut reason).map_err(|_| io)?;
                Ok((b, reason))
            })
            .map_err(|_| io)?;
        let send = thread::Builder::new()
            .spawn(move || stdin.write_all(input.as_bytes()))
            .map_err(|_| io)?;
        while start.elapsed() < timeout {
            if let Some(status) = child.try_wait().map_err(|_| io)? {
                // The deadline covers the pipes too. Never join a blocked
                // reader if a descendant inherited the pipe.
                if !read.is_finished() || !send.is_finished() {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let (b, reason) = read.join().map_err(|_| io)??;
                let sent = send.join().map_err(|_| io)?;
                let (route, diagnostic) = if let Some(rest) = reason.strip_prefix(b"FS01-HANAMARU") {
                    (HANAMARU, rest)
                } else if let Some(rest) = reason.strip_prefix(b"FS01-TSUMUGI") {
                    (TSUMUGI, rest)
                } else if let Some(rest) = reason.strip_prefix(b"FS01-AIERU") {
                    (AIERU, rest)
                } else {
                    (ROUTE, reason.as_slice())
                };
                if !status.success() {
                    return Err(failure(status.code(), diagnostic));
                }
                if !diagnostic.is_empty() {
                    return Err("kokoro_node");
                }
                sent.map_err(|_| io)?;
                if start.elapsed() >= timeout {
                    return Err("kokoro_timeout");
                }
                return Ok((b, route));
            }
            thread::sleep(Duration::from_millis(5));
        }
        Err("kokoro_timeout")
    })();
    if body.is_err() {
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
    let words = data.get(..4)? == b"KKE1";
    let title = words || data.get(..4)? == b"KKT1";
    if !title && data.get(..4)? != b"KKR1" {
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
    let mut foreign = Vec::new();
    let mut last_foreign = None;
    for (i, (m, e)) in timing.iter().zip(events.iter_mut()).enumerate() {
        let a = 12 + i * 24;
        let (from, to) = (word(a)?, word(a + 4)?);
        let (left, c, mid, end) = (word(a + 8)?, word(a + 12)?, word(a + 16)?, word(a + 20)?);
        // A zero consonant boundary cannot occur in KKR1 (leading pad).
        // KKT1 is contiguous. KKE1 permits separate English words, each
        // still anchored to the approved input and monotonic clock.
        if title && c == 0 {
            if from != m.source.start || to != m.source.end || left == 0 || left < prev
                || end <= left || end >= ticks || last_foreign.is_some_and(|last| {
                    if words { last == i && timing[i - 1].source.end == from && left != prev }
                    else { last != i || left != prev }
                }) {
                return None;
            }
            let shape = *["-", "a", "i", "u", "e", "o", "n", "f", "w", "s", "sh", "t", "r"].get(mid)?;
            foreign.push(crate::kuda::MouthSpan {
                start_ms: (left * 10) as u32, end_ms: (end * 10) as u32, shape, depth: 1.0,
            });
            e.raw.clear();
            starts.push((left * 10) as u32);
            last_foreign = Some(i + 1);
            prev = end;
            continue;
        }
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
        if i > 0 && last_foreign != Some(i) && ((timing[i - 1].source.end == from) != (prev == left)) {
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
    if title && foreign.is_empty() { return None; }
    let mut mouth = mouth_spans(&events, 0);
    if title {
        mouth.extend(foreign);
        mouth.sort_by_key(|span| span.start_ms);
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
        mouth,
    })
}

// Selection depends only on operator intent, never on model readiness.
// Missing approval, an unreadable switch directory or a damaged install
// cannot turn an explicitly selected line into a different speaker.
pub(super) fn selected() -> Result<bool, String> {
    if std::env::var("NUKUMI_KOKORO").as_deref() != Ok("1")
        || std::env::var("NUKUMI_GENESIS").as_deref() == Ok("0")
    {
        return Ok(false);
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("kokoro_config")?);
    if !home.is_absolute() {
        return Err("kokoro_config".into());
    }
    let root = home.join(".local/share/nukumi-genesis");
    for name in ["kokoro.off", "off", "join.off", "path.off", "engines/off"] {
        if root.join(name).try_exists().map_err(|_| "kokoro_switch")? {
            return Ok(false);
        }
    }
    if !root.join("current/credit.txt").is_file() || !root.join("current/join.ready").is_file() {
        return Err("kokoro_not_ready".into());
    }
    Ok(true)
}

pub(super) fn render(
    text: &str,
    timing: &[TimedMora],
    events: &[MoraEvent],
    myna: Option<Verdict>,
    caption: Option<&str>,
) -> Result<TimedUtterance, String> {
    if !PathBuf::from(std::env::var_os("KOKORO_DIR").ok_or("kokoro_config")?).is_absolute()
        || std::env::var_os("KOKORO_LAWS_SHA256").is_none()
        || std::env::var_os("KOKORO_UNITS_SHA256").is_none()
    {
        return Err("kokoro_config".into());
    }
    let dm02 = dm02_requested();
    if dm02 {
        if myna.is_some() {
            return Err("kokoro_switch".into());
        }
        let root = PathBuf::from(std::env::var_os("HOME").ok_or("kokoro_config")?)
            .join(".local/share/nukumi-genesis");
        for name in ["kokoro.off", "engines/off"] {
            if root.join(name).try_exists().map_err(|_| "kokoro_switch")? {
                return Err("kokoro_switch".into());
            }
        }
    }
    let input = request(text, events, myna).ok_or("kokoro_request")?;
    let (packet, route) = if dm02 {
        let timeout = Duration::from_millis((2500 + events.len() as u64 * 100).min(20000));
        request_node(input, include_str!("kokoro_start.cjs"), timeout)?
    } else {
        fs01(input, caption)?
    };
    let words = packet.starts_with(b"KKE1");
    let title = words || packet.starts_with(b"KKT1");
    if title && (caption.is_none() || dm02 || route != AIERU || myna.is_some()) {
        return Err("kokoro_packet".into());
    }
    let mut decoded = decode(&packet, timing, events).ok_or("kokoro_packet")?;
    if dm02 {
        decoded.voice_route = DM02_ROUTE;
    } else {
        decoded.voice_route = if words { "Genesis / Kokoro / FS01 / Aieru / EN" }
            else if title { "Genesis / Kokoro / FS01 / Aieru / EN+DE" } else { route };
    }
    Ok(decoded)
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
    fn bilingual_packet_keeps_source_offsets_and_phone_mouth() {
        let timing = super::super::score("あ、あ", 1.).unwrap().timing;
        let events = [vowel(), vowel()];
        let mut packet = b"KKT1".to_vec();
        for n in [2u32, 9, 0, 3, 1, 0, 9, 4, 6, 9, 5, 5, 6, 8] {
            packet.extend_from_slice(&n.to_le_bytes());
        }
        packet.resize(60 + 9 * 480 * 4, 0);
        packet[60 + 480 * 4..64 + 480 * 4].copy_from_slice(&1f32.to_le_bytes());
        let read = |bytes: &[u8]| decode(bytes, &timing, &events);
        let v = read(&packet).unwrap();
        assert_eq!(v.mora_starts_ms, [10, 50]);
        assert_eq!(v.mouth[0].shape, "s");
        assert_eq!(v.mouth[1].shape, "a");
        for (i, bad) in [(12, 1), (28, 13), (32, 6), (2, b'R')] {
            let mut broken = packet.clone();
            broken[i] = bad;
            assert!(read(&broken).is_none());
        }
    }

    #[test]
    fn separated_english_spans_keep_japanese_clock() {
        let timing = super::super::score("あああ", 1.).unwrap().timing;
        let events = [vowel(), vowel(), vowel()];
        let mut packet = b"KKE1".to_vec();
        for n in [3u32, 14, 0, 3, 1, 0, 9, 4, 3, 6, 4, 4, 6, 8, 6, 9, 8, 0, 2, 13] {
            packet.extend_from_slice(&n.to_le_bytes());
        }
        packet.resize(84 + 14 * 480 * 4, 0);
        packet[84 + 480 * 4..88 + 480 * 4].copy_from_slice(&1f32.to_le_bytes());
        let read = |bytes: &[u8]| decode(bytes, &timing, &events);
        let v = read(&packet).unwrap();
        assert_eq!(v.mora_starts_ms, [10, 40, 80]);
        assert_eq!(v.mouth.iter().map(|m| m.shape).collect::<Vec<_>>(), ["s", "a", "i"]);
        for (at, bad) in [(2,b'T'),(60,5),(68,7),(76,13)] {
            let mut broken = packet.clone();
            broken[at] = bad;
            assert!(read(&broken).is_none());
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
    #[ignore = "requires the locally approved Aieru pair"]
    fn warm_aieru_matches_cli() {
        let input = r#"{"text":"こんにちは","moras":["コ","ン","ニ","チ","ハ"]}"#;
        let expected = request_node(input.into(), include_str!("kokoro_start.cjs"), Duration::from_secs(5)).unwrap();
        assert_eq!(expected.1, AIERU);
        for _ in 0..3 {
            let start = Instant::now();
            let got = fs01(input.into(), None).unwrap();
            eprintln!("FS01 {:?}", start.elapsed());
            assert!(got == expected);
        }
    }

    #[test]
    fn node_requires_complete_success_before_deadline() {
        let send = |program: &str, ms| request_node("{}".into(), program, Duration::from_millis(ms));
        assert_eq!(
            send("process.stdin.resume();process.stdout.write('OK')", 2000).unwrap(),
            (b"OK".to_vec(), ROUTE)
        );
        for (marker, route) in [("FS01-HANAMARU", HANAMARU), ("FS01-TSUMUGI", TSUMUGI), ("FS01-AIERU", AIERU)] {
            let program = format!("process.stderr.write('{marker}');process.stdout.write('OK')");
            assert_eq!(send(&program, 2000).unwrap(), (b"OK".to_vec(), route));
        }
        assert_eq!(
            send("process.stderr.write('FS01-TSUMUGI-extra');process.stdout.write('OK')", 2000)
                .unwrap_err(),
            "kokoro_node"
        );
        assert_eq!(
            send("process.stdout.write('KKR1');process.exitCode=1", 2000).unwrap_err(),
            "kokoro_node"
        );
        assert_eq!(
            send("process.stdout.write('KKR1');setInterval(()=>{},2000)", 150).unwrap_err(),
            "kokoro_timeout"
        );
        assert_eq!(
            send("process.stdout.write(Buffer.alloc(6000000))", 2000).unwrap_err(),
            "kokoro_packet"
        );
        assert_eq!(
            failure(Some(1), b"Kokoro rejected: render\nextra"),
            "kokoro_node"
        );
        assert_eq!(failure(None, b"Kokoro rejected: voice\n"), "kokoro_node");
    }

    #[test]
    fn ordinary_stdin_has_only_station_reading_and_mora_spellings() {
        assert!(request("あ", &[], None).is_none());
        assert!(request(&"あ".repeat(361), &[vowel()], None).is_none());
        assert!(request("あ", &vec![vowel(); 361], None).is_none());
        assert_eq!(
            request("あ", &[vowel()], None).unwrap(),
            r#"{"text":"あ","moras":["ア"]}"#
        );
    }

    #[test]
    fn reaction_stdin_adds_only_safe_prediction_evidence() {
        let result = Verdict::parse(b"MYR1 53 4 2 2 3").unwrap();
        assert_eq!(
            request("あ", &[vowel()], Some(result)).unwrap(),
            r#"{"text":"あ","moras":["ア"],"myna":{"guess":4,"actual":2,"count":2,"seen":3}}"#
        );
    }
}
