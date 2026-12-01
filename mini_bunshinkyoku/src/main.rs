//! ミニマル文心局 (`mini_bunshinkyoku`) main loop.
//! Coordinates visible plain-text files in `work/` (`STOP`, `now.txt`, `shelf/*.txt`, `state.json`),
//! optional OpenAI-compatible local LLM HTTP fetch, `fuse.rs` safety gate, `kuda.mjs` TTS, and `AirEngine`.

use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use mini_bunshinkyoku::air::{AirEngine, AirTarget, Utterance};
use mini_bunshinkyoku::audio::{decode_wav_mono16, splice_beep_samples};
use mini_bunshinkyoku::fuse::{inspect_event, AirState, GateOutcome, InputSource};
use mini_bunshinkyoku::stage::SubtitleOverlay;

struct Config {
    work_dir: PathBuf,
    scripts_dir: PathBuf,
    target: AirTarget,
    llm_url: Option<String>,
    llm_model: String,
    duration_sec: u64,
    sw_encode: bool,
    realtime: bool,
}

fn parse_args() -> Config {
    let mut work_dir = PathBuf::from("./work");
    let mut scripts_dir = PathBuf::from("./scripts");
    let mut out_mp4 = PathBuf::from("./work/air_preview.mp4");
    let mut rtmp_url: Option<String> = None;
    let mut llm_url: Option<String> = None;
    let mut llm_model = String::from("default");
    let mut duration_sec = 20u64;
    let mut sw_encode = false;
    let mut realtime = true;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--work" => if let Some(v) = args.next() { work_dir = PathBuf::from(v); },
            "--scripts" => if let Some(v) = args.next() { scripts_dir = PathBuf::from(v); },
            "--out" => if let Some(v) = args.next() { out_mp4 = PathBuf::from(v); },
            "--rtmp-url" => rtmp_url = args.next(),
            "--llm-url" => llm_url = args.next(),
            "--llm-model" => if let Some(v) = args.next() { llm_model = v; },
            "--duration-sec" => if let Some(v) = args.next() { duration_sec = v.parse().unwrap_or(20); },
            "--sw-encode" => sw_encode = true,
            "--offline-fast" => realtime = false,
            _ => {}
        }
    }
    let target = match rtmp_url {
        Some(url) => AirTarget::Rtmp(url),
        None => AirTarget::LocalMp4(out_mp4),
    };
    Config { work_dir, scripts_dir, target, llm_url, llm_model, duration_sec, sw_encode, realtime }
}

fn write_state_json(work_dir: &Path, state: AirState, speaker: &str, subtitle: &str, note: &str) {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    let body = format!(
        "{{\"state\":\"{}\",\"speaker\":\"{}\",\"subtitle\":\"{}\",\"note\":\"{}\"}}\n",
        state.as_str(), esc(speaker), esc(subtitle), esc(note)
    );
    let _ = fs::write(work_dir.join("state.json"), body);
}

fn take_viewer_comment(work_dir: &Path) -> Option<String> {
    let p = work_dir.join("now.txt");
    let txt = fs::read_to_string(&p).ok()?;
    let trimmed = txt.trim().to_string();
    if trimmed.is_empty() { return None; }
    let _ = fs::write(&p, "");
    Some(trimmed)
}

fn load_shelf_lines(work_dir: &Path) -> Vec<(String, String)> {
    let shelf = work_dir.join("shelf");
    let mut files: Vec<PathBuf> = fs::read_dir(&shelf)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("txt"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        if let Ok(body) = fs::read_to_string(&f) {
            for line in body.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                if let Some((spk, rest)) = line.split_once('：').or_else(|| line.split_once(':')) {
                    out.push((spk.trim().to_string(), rest.trim().to_string()));
                }
            }
        }
    }
    out
}

/// Minimal zero-dependency HTTP/1.1 client for Strata / oMLX `/v1/chat/completions`.
fn fetch_llm_beat(url: &str, model: &str, comment_hint: Option<&str>) -> Option<Vec<(String, String)>> {
    let stripped = url.strip_prefix("http://")?;
    let (host_port, path) = stripped.split_once('/').unwrap_or((stripped, "v1/chat/completions"));
    let prompt = match comment_hint {
        Some(c) => format!("視聴者から「{}」と届いた。ぬくみとロボの2行掛け合いを『話者：漢字字幕｜ひらがなよみ』形式で出力せよ。", c),
        None => String::from("ぬくみとロボの短い掛け合い2行を『話者：漢字字幕｜ひらがなよみ』形式で出力せよ。"),
    };
    let payload = format!(
        "{{\"model\":\"{}\",\"temperature\":0.7,\"max_tokens\":180,\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
        model, prompt.replace('"', "\\\"")
    );
    let mut stream = TcpStream::connect(host_port).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(8))).ok()?;
    let req = format!(
        "POST /{} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        path, host_port, payload.len(), payload
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    let (_, json_body) = resp.split_once("\r\n\r\n")?;
    let content_idx = json_body.find("\"content\"")?;
    let after = &json_body[content_idx + 9..];
    let first_q = after.find('"')?;
    let mut text = String::new();
    let mut chars = after[first_q + 1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => text.push('\n'),
                Some(other) => text.push(other),
                None => break,
            }
        } else if c == '"' {
            break;
        } else {
            text.push(c);
        }
    }
    let mut beats = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some((s, r)) = l.split_once('：').or_else(|| l.split_once(':')) {
            beats.push((s.trim().to_string(), r.trim().to_string()));
        }
    }
    if beats.is_empty() { None } else { Some(beats) }
}

fn parse_beep_ranges_json(json_line: &str) -> Vec<(u32, u32)> {
    let Some(pos) = json_line.find("\"beep_ranges_ms\"") else { return Vec::new(); };
    let tail = &json_line[pos..];
    let Some(open) = tail.find("[[") else { return Vec::new(); };
    let Some(close) = tail[open..].find("]]") else { return Vec::new(); };
    let inner = &tail[open + 2..open + close];
    let mut out = Vec::new();
    for pair in inner.split("],[") {
        let mut it = pair.split(',').filter_map(|x| x.trim().parse::<u32>().ok());
        if let (Some(s), Some(e)) = (it.next(), it.next()) {
            out.push((s, e));
        }
    }
    out
}

fn synth_utterance(
    scripts_dir: &Path,
    work_dir: &Path,
    state: AirState,
    speaker: &str,
    subtitle: &str,
    spoken_kana: &str,
    beep_readings: &[&'static str],
) -> Result<Utterance, String> {
    let wav_path = work_dir.join("tmp_utt.wav");
    let ppm_path = work_dir.join("tmp_sub.ppm");
    let csv = beep_readings.join(",");

    let out = Command::new("node")
        .arg(scripts_dir.join("kuda_say.mjs"))
        .args([speaker, spoken_kana])
        .arg(&wav_path)
        .arg(&csv)
        .output()
        .map_err(|e| format!("kuda_exec_err:{}", e))?;
    if !out.status.success() {
        return Err("kuda_synth_failed".into());
    }
    let meta = String::from_utf8_lossy(&out.stdout);
    let wav_bytes = fs::read(&wav_path).map_err(|e| e.to_string())?;
    let (sr, mut samples) = decode_wav_mono16(&wav_bytes).map_err(String::from)?;

    if state == AirState::Beep {
        let ranges = parse_beep_ranges_json(&meta);
        if ranges.is_empty() {
            return Err("beep_splice_miss".into());
        }
        for (s_ms, e_ms) in ranges {
            if splice_beep_samples(&mut samples, sr, s_ms, e_ms, 1000.0, 0.38) == 0 {
                return Err("beep_splice_zero".into());
            }
        }
    }

    let _ = Command::new("python3")
        .arg(scripts_dir.join("render_sub_pgm.py"))
        .args([speaker, subtitle, state.as_str()])
        .arg(&ppm_path)
        .status();
    let overlay = fs::read(&ppm_path).ok().and_then(|b| SubtitleOverlay::from_pnm_bytes(&b));

    Ok(Utterance {
        state,
        speaker: speaker.to_string(),
        samples,
        overlay,
        post_pad_frames: 8,
    })
}

fn main() {
    let cfg = parse_args();
    let _ = fs::create_dir_all(&cfg.work_dir);
    let engine = AirEngine::spawn(cfg.target.clone(), cfg.sw_encode, cfg.realtime)
        .expect("Failed to start FFmpeg AirEngine");

    let shelf = load_shelf_lines(&cfg.work_dir);
    let mut shelf_idx = 0usize;
    let mut pending: VecDeque<(String, String, InputSource)> = VecDeque::new();
    let started = Instant::now();

    while started.elapsed().as_secs() < cfg.duration_sec {
        if cfg.work_dir.join("STOP").exists() {
            engine.trigger_nice_boat("manual_stop_file");
            write_state_json(&cfg.work_dir, AirState::NiceBoat, "", "", "manual_stop_file");
        }
        let (mode, _) = engine.current_mode();
        if mode != AirState::NiceBoat && !engine.queued_or_playing() {
            if pending.is_empty() {
                if let Some(raw_comment) = take_viewer_comment(&cfg.work_dir) {
                    match inspect_event("視聴者", &raw_comment, InputSource::ViewerComment) {
                        GateOutcome::SilentDrop { reason } => {
                            eprintln!("[fuse] viewer comment silently dropped: {}", reason);
                        }
                        GateOutcome::Speak { subtitle, spoken_kana, .. } => {
                            if let Some(url) = cfg.llm_url.as_deref() {
                                if let Some(lines) = fetch_llm_beat(url, &cfg.llm_model, Some(&subtitle)) {
                                    for (s, r) in lines { pending.push_back((s, r, InputSource::Skit)); }
                                }
                            }
                            if pending.is_empty() {
                                pending.push_back((
                                    "ぬくみ".into(),
                                    format!("お便り「{}」ありがとね！｜おたより、{}、ありがとね！", subtitle, spoken_kana),
                                    InputSource::Skit,
                                ));
                            }
                        }
                        GateOutcome::TriggerNiceBoat { .. } => {}
                    }
                }
                if pending.is_empty() {
                    if let Some(url) = cfg.llm_url.as_deref() {
                        if let Some(lines) = fetch_llm_beat(url, &cfg.llm_model, None) {
                            for (s, r) in lines { pending.push_back((s, r, InputSource::Skit)); }
                        }
                    }
                    if pending.is_empty() && !shelf.is_empty() {
                        let (s, r) = &shelf[shelf_idx % shelf.len()];
                        shelf_idx += 1;
                        pending.push_back((s.clone(), r.clone(), InputSource::Skit));
                    }
                }
            }

            if let Some((spk, raw_line, src)) = pending.pop_front() {
                match inspect_event(&spk, &raw_line, src) {
                    GateOutcome::SilentDrop { reason } => {
                        eprintln!("[fuse] dropped line: {}", reason);
                    }
                    GateOutcome::TriggerNiceBoat { reason } => {
                        eprintln!("[fuse] EMERGENCY NICE_BOAT: {}", reason);
                        engine.trigger_nice_boat(&reason);
                        write_state_json(&cfg.work_dir, AirState::NiceBoat, "", "", &reason);
                    }
                    GateOutcome::Speak { state, speaker, subtitle, spoken_kana, beep_readings } => {
                        match synth_utterance(&cfg.scripts_dir, &cfg.work_dir, state, &speaker, &subtitle, &spoken_kana, &beep_readings) {
                            Ok(utt) => {
                                write_state_json(&cfg.work_dir, state, &speaker, &subtitle, "on_air");
                                engine.enqueue(utt);
                            }
                            Err(err) => {
                                eprintln!("[fuse] fail-closed NICE_BOAT on synth/beep: {}", err);
                                engine.trigger_nice_boat(&err);
                                write_state_json(&cfg.work_dir, AirState::NiceBoat, "", "", &err);
                            }
                        }
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(40));
    }

    engine.shutdown();
}
