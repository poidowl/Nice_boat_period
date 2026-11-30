use std::env;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use nice_boat_period::llm::LlmConfig;
use nice_boat_period::obs::ObsConfig;
use nice_boat_period::overlay::spawn_overlay_server;
use nice_boat_period::preferences::{evaluate_for_platform, InputKind, PlatformProfile};
use nice_boat_period::runner::{default_live_messages, run_doctor, BroadcastRunner, RunnerConfig};
use nice_boat_period::switcher::{AirEvent, BroadcastState, BroadcastSwitcher, SwitcherConfig};
use nice_boat_period::tts::VoicevoxConfig;

fn parse_kind(s: &str) -> InputKind {
    match s.to_ascii_lowercase().as_str() {
        "comment" | "viewer_comment" => InputKind::ViewerComment,
        "name" | "viewer_name" => InputKind::ViewerName,
        _ => InputKind::Skit,
    }
}

fn parse_platform(s: &str) -> PlatformProfile {
    match s.to_ascii_lowercase().as_str() {
        "twitch" => PlatformProfile::Twitch,
        "niconico" | "nico" => PlatformProfile::Niconico,
        _ => PlatformProfile::YouTube,
    }
}

fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let pos = line.find(&needle)?;
    let rest = &line[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => break,
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut air_mode = false;
    let mut doctor_mode = false;
    let mut jsonl_mode = false;
    let mut once = false;
    let mut interval_sec: u64 = 5;
    let mut kind = InputKind::Skit;
    let mut platform = PlatformProfile::YouTube;
    let mut speaker = "ロボ".to_string();
    let mut text_arg: Option<String> = None;
    let mut topic = "深夜のぬるい放送局".to_string();

    let mut llm_url = "http://127.0.0.1:8090/v1/chat/completions".to_string();
    let mut llm_model = "default_model".to_string();
    let mut voicevox_url: Option<String> = None;
    let mut speaker_id: u32 = 3;
    let mut obs_host: Option<String> = None;
    let mut obs_port: u16 = 4455;
    let mut obs_password: Option<String> = None;
    let mut live_scene = "LIVE".to_string();
    let mut nice_boat_scene = "NICE_BOAT".to_string();
    let mut subtitle_json: Option<PathBuf> = None;
    let mut wav_dir: Option<PathBuf> = None;
    let mut overlay_port: Option<u16> = None;
    let mut play_audio = true;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--air" => { air_mode = true; i += 1; }
            "--doctor" => { doctor_mode = true; i += 1; }
            "--jsonl" => { jsonl_mode = true; i += 1; }
            "--once" => { once = true; i += 1; }
            "--no-play" => { play_audio = false; i += 1; }
            "--interval-sec" if i + 1 < args.len() => { interval_sec = args[i + 1].parse().unwrap_or(5); i += 2; }
            "--overlay-port" if i + 1 < args.len() => { overlay_port = args[i + 1].parse().ok(); i += 2; }
            "--kind" if i + 1 < args.len() => { kind = parse_kind(&args[i + 1]); i += 2; }
            "--platform" if i + 1 < args.len() => { platform = parse_platform(&args[i + 1]); i += 2; }
            "--speaker" if i + 1 < args.len() => { speaker = args[i + 1].clone(); i += 2; }
            "--speaker-id" if i + 1 < args.len() => { speaker_id = args[i + 1].parse().unwrap_or(3); i += 2; }
            "--text" if i + 1 < args.len() => { text_arg = Some(args[i + 1].clone()); i += 2; }
            "--topic" if i + 1 < args.len() => { topic = args[i + 1].clone(); i += 2; }
            "--llm-url" if i + 1 < args.len() => { llm_url = args[i + 1].clone(); i += 2; }
            "--llm-model" if i + 1 < args.len() => { llm_model = args[i + 1].clone(); i += 2; }
            "--voicevox-url" if i + 1 < args.len() => { voicevox_url = Some(args[i + 1].clone()); i += 2; }
            "--obs-host" if i + 1 < args.len() => { obs_host = Some(args[i + 1].clone()); i += 2; }
            "--obs-port" if i + 1 < args.len() => { obs_port = args[i + 1].parse().unwrap_or(4455); i += 2; }
            "--obs-password" if i + 1 < args.len() => { obs_password = Some(args[i + 1].clone()); i += 2; }
            "--live-scene" if i + 1 < args.len() => { live_scene = args[i + 1].clone(); i += 2; }
            "--nice-boat-scene" if i + 1 < args.len() => { nice_boat_scene = args[i + 1].clone(); i += 2; }
            "--subtitle-json" if i + 1 < args.len() => { subtitle_json = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--wav-dir" if i + 1 < args.len() => { wav_dir = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "-h" | "--help" => {
                println!(
                    "Nice_boat_period\n\
                     Single-line check:\n  nice_boat_period [--kind skit|comment|name] [--platform youtube|twitch|niconico] [--speaker NAME] [--text TEXT | stdin]\n\
                     Persistent JSONL stream:\n  nice_boat_period --jsonl [--live-scene LIVE --nice-boat-scene NICE_BOAT]\n\
                     3-Point Doctor Check (LLM / VOICEVOX / OBS v5):\n  nice_boat_period --doctor --llm-url URL [--voicevox-url URL] [--obs-host HOST --obs-port 4455 --obs-password PW]\n\
                     Direct Local-LLM Air Loop:\n  nice_boat_period --air [--once] [--no-play] [--interval-sec 5] [--overlay-port 8765]\n    --llm-url http://127.0.0.1:8090/v1/chat/completions [--llm-model default_model]\n    [--voicevox-url http://127.0.0.1:50021] [--speaker-id 3]\n    [--obs-host 127.0.0.1 --obs-port 4455 --obs-password PW]\n    [--live-scene LIVE --nice-boat-scene NICE_BOAT] [--subtitle-json PATH] [--wav-dir DIR] [--topic TEXT]"
                );
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }

    if doctor_mode {
        let cfg = RunnerConfig {
            llm: LlmConfig {
                url: llm_url,
                model: llm_model,
                timeout_ms: 8_000,
            },
            voicevox: voicevox_url.map(|base_url| VoicevoxConfig {
                base_url,
                timeout_ms: 8_000,
            }),
            obs: obs_host.map(|host| ObsConfig {
                host,
                port: obs_port,
                password: obs_password,
                timeout_ms: 5_000,
            }),
            default_speaker_id: speaker_id,
            ..RunnerConfig::default()
        };
        let report = run_doctor(&cfg);
        println!("{}", report.to_json());
        return if report.all_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    if jsonl_mode {
        use std::io::{BufRead, Write};
        let mut switcher = BroadcastSwitcher::new(SwitcherConfig {
            live_scene,
            nice_boat_scene,
            cooldown_threshold: 3,
        });
        let stdin = io::stdin();
        let mut stdout = io::stdout();
        for line_res in stdin.lock().lines() {
            let Ok(line) = line_res else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == r#"{"cmd":"reset"}"# || extract_json_str(trimmed, "cmd").as_deref() == Some("reset") {
                switcher.reset_to_live();
                let _ = writeln!(stdout, r#"{{"state":"LIVE","action":"reset"}}"#);
                let _ = stdout.flush();
                continue;
            }
            let sp = extract_json_str(trimmed, "speaker").unwrap_or_else(|| speaker.clone());
            let tx = extract_json_str(trimmed, "text").unwrap_or_else(|| trimmed.to_string());
            let kd = extract_json_str(trimmed, "kind").map(|k| parse_kind(&k)).unwrap_or(kind);
            let out = switcher.process(&AirEvent { speaker: sp, text: tx, kind: kd });
            let _ = writeln!(stdout, "{}", out.to_json());
            let _ = stdout.flush();
        }
        return ExitCode::SUCCESS;
    }

    if air_mode {
        let shared_state = Arc::new(Mutex::new(
            r#"{"state":"LIVE","speaker":"","subtitle":""}"#.to_string(),
        ));
        if let Some(port) = overlay_port {
            match spawn_overlay_server(port, Arc::clone(&shared_state), subtitle_json.clone()) {
                Ok(bound) => {
                    eprintln!(r#"{{"overlay_url":"http://127.0.0.1:{}/"}}"#, bound);
                }
                Err(err) => {
                    eprintln!(r#"{{"overlay_error":"{}"}}"#, err.replace('"', "\\\""));
                }
            }
        }
        let mut runner = BroadcastRunner::new(RunnerConfig {
            llm: LlmConfig {
                url: llm_url,
                model: llm_model,
                timeout_ms: 15_000,
            },
            voicevox: voicevox_url.map(|base_url| VoicevoxConfig {
                base_url,
                timeout_ms: 15_000,
            }),
            obs: obs_host.map(|host| ObsConfig {
                host,
                port: obs_port,
                password: obs_password,
                timeout_ms: 5_000,
            }),
            switcher: SwitcherConfig {
                live_scene,
                nice_boat_scene,
                cooldown_threshold: 3,
            },
            default_speaker_id: speaker_id,
            subtitle_json_path: subtitle_json,
            wav_out_dir: wav_dir,
            play_audio,
        });

        let msgs = default_live_messages(&topic);
        loop {
            match runner.step_from_llm(&msgs, &speaker, 220, 0.7) {
                Ok(reports) => {
                    for r in reports {
                        let line_json = format!(
                            r#"{{"state":"{}","scene":"{}","speaker":"{}","subtitle":"{}","wav_bytes":{},"obs_switched":{},"reason":"{}"}}"#,
                            r.state.as_str(),
                            r.scene,
                            r.speaker.replace('"', "\\\""),
                            r.subtitle.replace('"', "\\\""),
                            r.wav_bytes,
                            r.obs_switched,
                            r.reason
                        );
                        if let Ok(mut g) = shared_state.lock() {
                            *g = line_json.clone();
                        }
                        println!("{}", line_json);
                    }
                }
                Err(err) => {
                    eprintln!(r#"{{"error":"{}"}}"#, err.replace('"', "\\\""));
                    if once {
                        return ExitCode::from(1);
                    }
                }
            }
            if once {
                return ExitCode::SUCCESS;
            }
            thread::sleep(Duration::from_secs(interval_sec.max(1)));
        }
    }

    let text = match text_arg {
        Some(t) => t,
        None => {
            let mut buf = String::new();
            let _ = io::stdin().read_to_string(&mut buf);
            buf
        }
    };

    if platform != PlatformProfile::YouTube {
        let dec = evaluate_for_platform(&text, kind, platform);
        println!("{}", dec.to_json());
        return if dec.is_allowed() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }

    let mut switcher = BroadcastSwitcher::new(SwitcherConfig::default());
    let out = switcher.process(&AirEvent { speaker, text, kind });
    println!("{}", out.to_json());
    if out.state == BroadcastState::NiceBoat {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
