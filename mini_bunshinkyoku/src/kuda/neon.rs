//! Live Japanese MC. Version follows the rendered packet into NOW and mc_ears.jsonl.
use super::{fusion, mouth_spans, MoraEvent, TimedUtterance};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const MAX_INPUT_BYTES: usize = 1024;
const PCM_BYTES: usize = 48000 * 4 * 30;
// Count, one onset per event (at most one per input byte), route, PCM.
const LIMIT: u64 = (8 + 4 * MAX_INPUT_BYTES + PCM_BYTES) as u64;
const HYBRID: &str = concat!(
    include_str!("sparkless_v2.cjs"),
    "\n",
    include_str!("neon_b.cjs"),
    "\n",
    include_str!("neon_dm02.cjs")
);
#[derive(Clone, Copy, Debug, PartialEq)]
enum Engine { GenesisThree, Genesis8519, LegacyB, LegacyA }

impl Engine {
    fn is_genesis(self) -> bool {
        matches!(self, Self::GenesisThree | Self::Genesis8519)
    }
}

fn packet(text: &str, engine: Engine) -> Result<Vec<u8>, String> {
    if text.len() > MAX_INPUT_BYTES {
        return Err("input_bytes".into());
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
            .args([
                "-e",
                match engine {
                    Engine::GenesisThree | Engine::Genesis8519 => include_str!("genesis_8519dac.cjs"),
                    Engine::LegacyB => HYBRID,
                    Engine::LegacyA => include_str!("neon_dm02.cjs"),
                },
                "--",
                text,
                match engine {
                    Engine::GenesisThree => "three",
                    Engine::LegacyB => "B",
                    _ => "A",
                },
            ])
            .env_remove("NODE_OPTIONS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    }).ok_or("node_spawn")?;
    let start = Instant::now();
    let result = (|| -> Result<Vec<u8>, String> {
        let mut pipe = child.stdout.take().ok_or("stdout")?.take(LIMIT + 1);
        let reader = thread::Builder::new().spawn(move || {
            let mut data = Vec::new();
            pipe.read_to_end(&mut data).map_err(|_| "read")?;
            (data.len() <= LIMIT as usize).then_some(data).ok_or("size")
        }).map_err(|_| "reader_spawn")?;
        while start.elapsed() < Duration::from_secs(4) {
            match child.try_wait().map_err(|_| "wait")? {
                Some(status) if status.success() => {
                    return Ok(reader.join().map_err(|_| "reader_panic")??);
                }
                Some(status) if engine.is_genesis() && status.code() == Some(42) =>
                    return Err("duration_over_30s".into()),
                Some(status) => return Err(format!("node_exit code={:?}", status.code())),
                None => thread::sleep(Duration::from_millis(10)),
            }
        }
        Err("timeout".into())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

pub(super) fn render(
    text: &str,
    events: Vec<MoraEvent>,
    work: &std::path::Path,
) -> Option<TimedUtterance> {
    // Preserve the explicit pure-A override. Check switches once per utterance.
    let pure_a = work.join("neon_b.off").exists();
    if !pure_a && !work.join("neon_8519dac.off").exists() {
        // Per-utterance rollback to the previous full S14 mix, without a restart.
        let engine = if work.join("neon_three.off").exists() {
            Engine::Genesis8519
        } else {
            Engine::GenesisThree
        };
        if let Some(voice) = take(text, events.clone(), engine) {
            return Some(voice);
        }
        eprintln!("[MC] Genesis Neon 8519dac unavailable or timing mismatch, retrying legacy B");
    }
    if !pure_a {
        if let Some(voice) = take(text, events.clone(), Engine::LegacyB) {
            return Some(voice);
        }
        eprintln!("[MC] Neon B failed, retrying pure DM02");
    }
    take(text, events, Engine::LegacyA)
}

fn take(text: &str, events: Vec<MoraEvent>, engine: Engine) -> Option<TimedUtterance> {
    let start = Instant::now();
    match synthesize(text, events, engine) {
        Ok(voice) => Some(voice),
        Err(reason) => {
            eprintln!("[MC] neon_reject engine={engine:?} elapsed_ms={} bytes={} stage={reason}",
                      start.elapsed().as_millis(), text.len());
            None
        }
    }
}

fn header(data: &[u8], expected: usize) -> Result<(), String> {
    if data.len() < 4 || data.len() % 4 != 0 {
        return Err("framing".into());
    }
    let observed = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    if observed != expected {
        return Err(format!("mora_count expected={expected} observed={observed}"));
    }
    if data.len() / 4 < expected + 2 {
        return Err("short_header".into());
    }
    Ok(())
}

fn synthesize(text: &str, mut events: Vec<MoraEvent>, engine: Engine) -> Result<TimedUtterance, String> {
    // Genesis checks the resolved duration before synthesis. Keep the
    // previous bound for the two legacy workers without that preflight.
    let max_events = if engine.is_genesis() { text.len() } else { 160 };
    if events.is_empty() || events.len() > max_events {
        return Err(format!("event_count observed={}", events.len()));
    }
    let data = packet(text, engine)?;
    header(&data, events.len())?;
    if data.len() - (8 + 4 * events.len()) > PCM_BYTES {
        return Err("duration_over_30s".into());
    }
    let mut words = data[4..].chunks_exact(4);
    let starts: Vec<_> = words
        .by_ref()
        .take(events.len())
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let route = match u32::from_le_bytes(words.next().unwrap().try_into().unwrap()) {
        0 if !engine.is_genesis() => "Neon / DM02",
        3 if engine == Engine::GenesisThree => "Genesis / Neon 8519dac S14T",
        2 if engine == Engine::Genesis8519 => "Genesis / Neon 8519dac S14",
        1 if engine == Engine::LegacyB => "Neon / DM02 + Genesis B",
        id => return Err(format!("route observed={id}")),
    };
    let wide: Vec<_> = words
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    if wide.is_empty()
        || wide.len() % 480 != 0
        || wide.iter().any(|x| !x.is_finite() || x.abs() > 1.)
    {
        return Err("pcm".into());
    }
    let ticks = (wide.len() / 480) as u32;
    for (i, e) in events.iter_mut().enumerate() {
        let start = starts[i];
        let end = starts
            .get(i + 1)
            .copied()
            .unwrap_or(ticks)
            .min(start.saturating_add(24));
        if start >= end || end > ticks || (i > 0 && start <= starts[i - 1]) {
            return Err(format!("timing index={i} start={start} end={end} ticks={ticks}"));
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
        return Err("low_rms".into());
    }
    // Match Summit MC's speech RMS where possible. Preserve dynamics with
    // one gain per line and reserve headroom for downstream mixing.
    let gain = (0.15 / rms).min(0.86 / peak);
    Ok(TimedUtterance {
        sr: 24000,
        voice_route: route,
        pcm: audio
            .iter()
            .map(|x| (x * gain * 32767.).round() as i16)
            .collect(),
        mouth: mouth_spans(&events, 0),
        beep_ranges: vec![],
        mora_starts_ms: starts.iter().map(|t| t * 10).collect(),
    })
}

#[cfg(test)]
#[test]
fn neon_b_keeps_clock_and_can_revert_per_line() {
    use crate::kuda::synth::solo::live_mc;
    if Command::new("node").arg("-v").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("neon-b-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("neon_8519dac.off"), "").unwrap();
    let b = live_mc("めがくりくりのこ", &[], &dir).unwrap();
    assert_eq!(b.voice_route, "Neon / DM02 + Genesis B");
    let vowel = live_mc("あいうえお", &[], &dir).unwrap();
    assert_eq!(vowel.voice_route, "Neon / DM02");
    std::fs::write(dir.join("neon_b.off"), "").unwrap();
    let a = live_mc("めがくりくりのこ", &[], &dir).unwrap();
    assert_eq!(a.voice_route, "Neon / DM02");
    assert_ne!(a.pcm, b.pcm);
    assert_eq!(a.pcm.len(), b.pcm.len());
    assert_eq!(a.mouth, b.mouth);
    assert_eq!(a.mora_starts_ms, b.mora_starts_ms);
    assert!(b.pcm.iter().all(|v| v.unsigned_abs() <= 28180));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn genesis_neon_live_mora_clock_and_route() {
    use crate::kuda::synth::solo::live_mc;
    if Command::new("node").arg("-v").output().is_err() { return; }
    let dir = std::env::temp_dir().join(format!("genesis-8519-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("maxi.off"), "").unwrap();
    for line in [
        "はいどうもしかいのぬくみです",
        "つづいてはつぎのおだいです",
        "めがくりくりのこ",
        "よーてつ",
        "ちょっとまってくださいきってからいきます",
        "それではつぎのおだいにまいりましょうきょうもとってもすてきなおたよりをありがとうございます",
        "あのねもうすぐはるだね",
        "すずしいかぜがふいてきた",
        "あのねきょうわはれです",
        "まるいおつきさまがみえます",
        "あのねつぎのきょくをきいてね",
        "まどのむこうですずがなった",
        "ねえねえ、きょうもいっしょにあそぼうよ？",
        "おはよー、よくねむれた？またあしたも、おしゃべりしようね。",
    ] {
        let voice = live_mc(line, &[], &dir).unwrap();
        assert_eq!(voice.voice_route, "Genesis / Neon 8519dac S14T", "{line}");
        assert!(voice.mora_starts_ms.windows(2).all(|t| t[0] < t[1]));
        assert!(*voice.mora_starts_ms.last().unwrap() < voice.pcm.len() as u32 / 24);
        let peak = voice.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap();
        let rms = (voice.pcm.iter().map(|&v| (v as f64).powi(2)).sum::<f64>()
            / voice.pcm.len() as f64).sqrt() / 32767.;
        assert!(peak <= 28180 && rms <= 0.1501, "{line}");
        assert!(peak >= 28179 || rms >= 0.1499, "{line}");
    }
    // Regressions: sentence/medial ellipses in live narration must not route to
    // legacy. Compare the whole packet as well as the route and mora clock.
    for (ellipsis, period) in [
        ("ちょうどいいあたたかさになってきたわねぇ…", "ちょうどいいあたたかさになってきたわねぇ。"),
        ("あのねぇ…つぎはなにをしようか？", "あのねぇ。つぎはなにをしようか？"),
        ("まだ…まって……いまいくわ…", "まだ。まって。。いまいくわ。"),
    ] {
        let voice = live_mc(ellipsis, &[], &dir).unwrap();
        let control = live_mc(period, &[], &dir).unwrap();
        assert_eq!(voice.voice_route, "Genesis / Neon 8519dac S14T", "{ellipsis}");
        assert_eq!(control.voice_route, "Genesis / Neon 8519dac S14T", "{period}");
        assert_eq!(voice.mora_starts_ms, control.mora_starts_ms);
        assert_eq!(voice.pcm, control.pcm);
    }
    assert!(packet("あ☃い", Engine::Genesis8519).is_err());
    let masked = live_mc("あいうえお", &["う"], &dir).unwrap();
    assert!(!masked.beep_ranges.is_empty());
    assert!(!masked.voice_route.starts_with("Genesis / Neon 8519dac"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn live_genesis_keeps_expressive_moras() {
    use crate::kuda::synth::solo::live_mc;
    if Command::new("node").arg("-v").output().is_err() { return; }
    let dir = std::env::temp_dir().join(format!("neon-expressive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("maxi.off"), "").unwrap();
    for (line, n) in [("あっ！",2),("えっ…うそっ",5),("ねーー",3),("あーーーい",5),
                      ("きょうー",3),("まってっ",4),("おっ、そっか",5)] {
        let v = live_mc(line, &[], &dir).unwrap();
        assert_eq!(v.voice_route, "Genesis / Neon 8519dac S14T", "{line}");
        assert_eq!(v.mora_starts_ms.len(), n, "{line}");
        assert!(v.mora_starts_ms.windows(2).all(|w| w[0]<w[1]));
        assert!(*v.mora_starts_ms.last().unwrap() < v.pcm.len() as u32/24);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn neon_header_distinguishes_missing_mora_from_truncation() {
    assert_eq!(header(&[1,0,0,0], 2).unwrap_err(), "mora_count expected=2 observed=1");
    assert_eq!(header(&[1,0,0,0], 1).unwrap_err(), "short_header");
    assert_eq!(header(&[1,0,0], 1).unwrap_err(), "framing");
}

#[cfg(test)]
#[test]
fn neon_host_budget_uses_duration_across_160_moras() {
    use crate::kuda::synth::solo::live_mc;
    if Command::new("node").arg("-v").output().is_err() { return; }
    let dir = std::env::temp_dir().join(format!("neon-long-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("maxi.off"), "").unwrap();
    let phrase = "それではつぎのてーま";
    let base = phrase.repeat(16);
    for (line, count) in [(base.clone(), 160), (base + "あ", 161)] {
        let v = live_mc(&line, &[], &dir).unwrap();
        assert_eq!(v.voice_route, "Genesis / Neon 8519dac S14T");
        assert_eq!(v.mora_starts_ms.len(), count);
        assert!(v.mora_starts_ms.windows(2).all(|w| w[0] < w[1]));
        assert!(*v.mora_starts_ms.last().unwrap() < v.pcm.len() as u32 / 24);
        assert!(v.pcm.len() <= 30 * 24000);
    }
    assert_eq!(packet(&phrase.repeat(24), Engine::Genesis8519).unwrap_err(), "duration_over_30s");
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn neon_keeps_every_repeated_closure_in_live_mc() {
    use crate::kuda::synth::solo::live_mc;
    assert!(Command::new("node").arg("-v").output().unwrap().status.success());
    let dir = std::env::temp_dir().join(format!("neon-repeated-closure-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("maxi.off"), "").unwrap();
    let current_route = live_mc("あ", &[], &dir).unwrap().voice_route;
    assert!(current_route.starts_with("Genesis / Neon 8519dac S"));
    for (line, count) in [
        ("がくって", 4), ("がくっって", 5), ("がくっっって", 6),
        ("あっっ！", 3), ("あっっ、そっか", 6),
        ("あっっさ", 4), ("あっっあ", 4), ("っって", 3), ("なぁ…", 2), ("わるなぁ…", 4),
        // Reconstructed from the 09:00:03 aired subtitle and ASR reading.
        ("いま、かんきょうとのせっしょくできゃらががくっってはねんねるようになっとるわ…", 34),
    ] {
        let v = live_mc(line, &[], &dir).unwrap();
        assert_eq!(v.voice_route, current_route, "{line}");
        if line == "がくっって" {
            // く includes a 20 ms singleton closure. The two written っ
            // retain independent 50 ms and 110 ms holds before て.
            assert_eq!(v.mora_starts_ms, [60, 200, 330, 380, 490]);
        }
        assert_eq!(v.mora_starts_ms.len(), count, "{line}");
        assert!(v.mora_starts_ms.windows(2).all(|w| w[0] < w[1]), "{line}");
        assert!(*v.mora_starts_ms.last().unwrap() < v.pcm.len() as u32 / 24);
    }
    // One continuous vowel gesture must accommodate both っ and a hold.
    for (line, starts) in [
        ("えっえー", &[60, 120, 170, 220][..]),
        ("おっおう", &[60, 120, 170, 220]),
        ("あっっあーー", &[60, 120, 170, 220, 280, 330]),
        ("あっ、あー", &[60, 120, 360, 430]),
        ("あっかー", &[60, 120, 230, 360]),
    ] {
        let v = live_mc(line, &[], &dir).unwrap();
        assert_eq!(v.voice_route, current_route, "{line}");
        assert_eq!(v.mora_starts_ms, starts, "{line}");
    }
    let spelling = live_mc("なぁ…", &[], &dir).unwrap();
    let hold = live_mc("なー。", &[], &dir).unwrap();
    assert_eq!(spelling.pcm, hold.pcm);
    assert_eq!(spelling.mora_starts_ms, hold.mora_starts_ms);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn three_stems_switch_keeps_s14_clock_and_restores_full_mix() {
    use crate::kuda::synth::solo::live_mc;
    let dir = std::env::temp_dir().join(format!("neon-three-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("maxi.off"), "").unwrap();
    let line = "ほしのひかり、すこしずつ、ちかづいてきたよ。";
    let render = || live_mc(line, &[], &dir).unwrap();
    let three = render();
    assert_eq!(three.voice_route, "Genesis / Neon 8519dac S14T");
    // The live NOW strip starts at x=44 and is cropped at x=288.
    assert!(44 + three.voice_route.len() as i32 * crate::selfportrait_font::CELL_W <= 288);
    let rollback = dir.join("neon_three.off");
    std::fs::write(&rollback, "").unwrap();
    let full = render();
    assert_eq!(full.voice_route, "Genesis / Neon 8519dac S14");
    assert_eq!(three.mora_starts_ms, full.mora_starts_ms);
    assert_eq!(three.mouth, full.mouth);
    assert_eq!(three.pcm.len(), full.pcm.len());
    assert_ne!(three.pcm, full.pcm);
    std::fs::remove_file(rollback).unwrap();
    assert_eq!(render().pcm, three.pcm);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn live_maxi_priority_and_explicit_neon_switches() {
    use super::{maxi_order, MaxiOrder};
    let dir = std::env::temp_dir().join(format!("mc-maxi-select-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(maxi_order(&dir), MaxiOrder::First);
    for name in ["neon_three.off", "neon_8519dac.off", "neon_b.off"] {
        let path = dir.join(name);
        std::fs::write(&path, "").unwrap();
        assert_eq!(maxi_order(&dir), MaxiOrder::Backup);
        std::fs::write(dir.join("maxi.off"), "").unwrap();
        assert_eq!(maxi_order(&dir), MaxiOrder::Off);
        std::fs::remove_file(path).unwrap();
        assert_eq!(maxi_order(&dir), MaxiOrder::Off);
        std::fs::remove_file(dir.join("maxi.off")).unwrap();
        assert_eq!(maxi_order(&dir), MaxiOrder::First);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
