//! Unmasked Japanese MC only. Keep the C audition's resolver, seed and body together.
use super::{fusion, mouth_spans, MoraEvent, TimedUtterance};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LIMIT: u64 = 48000 * 4 * 30 + 1024;
fn packet(text: &str) -> Option<Vec<u8>> {
    if text.len() > 1024 {
        return None;
    }
    let mut child = [
        "node",
        "/opt/homebrew/bin/node",
        "/usr/local/bin/node",
        "/usr/bin/node",
    ]
    .iter()
    .find_map(|exe| {
        Command::new(exe)
            .args(["-e", include_str!("neon_dm02.cjs"), "--", text])
            .env_remove("NODE_OPTIONS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })?;
    let start = Instant::now();
    let mut pipe = child.stdout.take()?.take(LIMIT + 1);
    // Drain concurrently: a typical line is much larger than the pipe.
    let reader = thread::Builder::new().spawn(move || {
        let mut data = Vec::new();
        pipe.read_to_end(&mut data).ok()?;
        (data.len() <= LIMIT as usize).then_some(data)
    });
    if let Ok(reader) = reader {
        while start.elapsed() < Duration::from_secs(4) {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return reader.join().ok()?,
                Ok(Some(_)) => return None,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub(super) fn render(text: &str, mut events: Vec<MoraEvent>) -> Option<TimedUtterance> {
    if events.is_empty() || events.len() > 160 {
        return None;
    }
    let data = packet(text)?;
    let mut words = data.chunks_exact(4);
    if !words.remainder().is_empty()
        || u32::from_le_bytes(words.next()?.try_into().ok()?) as usize != events.len()
    {
        return None;
    }
    let starts: Vec<_> = words
        .by_ref()
        .take(events.len())
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let wide: Vec<_> = words
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    if wide.is_empty()
        || wide.len() % 480 != 0
        || wide.iter().any(|x| !x.is_finite() || x.abs() > 1.)
    {
        return None;
    }
    let ticks = (wide.len() / 480) as u32;
    for (i, e) in events.iter_mut().enumerate() {
        let start = starts[i];
        let end = starts
            .get(i + 1)
            .copied()
            .unwrap_or(ticks)
            .min(start.saturating_add(24));
        if start >= end || end > ticks {
            return None;
        }
        let fraction = ((e.c_end - e.a) / (e.e - e.a).max(0.01)).clamp(0., 1.);
        e.a = start as f64 / 100.;
        e.e = end as f64 / 100.;
        e.c_end = e.a + fraction * (e.e - e.a);
    }
    let audio = fusion::decimate(&wide, wide.len() / 2);
    let peak = audio.iter().fold(0f32, |p, x| p.max(x.abs()));
    let rms = (audio.iter().map(|x| x * x).sum::<f32>() / audio.len() as f32).sqrt();
    if rms < 0.001 {
        return None;
    }
    let gain = (0.06 / rms).min(0.78 / peak);
    Some(TimedUtterance {
        sr: 24000,
        voice_route: "Neon / DM02",
        pcm: audio
            .iter()
            .map(|x| (x * gain * 32767.).round() as i16)
            .collect(),
        mouth: mouth_spans(&events, 0),
        beep_ranges: vec![],
        mora_starts_ms: starts.iter().map(|t| t * 10).collect(),
    })
}
