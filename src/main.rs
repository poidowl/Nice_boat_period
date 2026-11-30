use std::collections::VecDeque;
use std::env;
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use nice_boat_period::llm::LlmConfig;
use nice_boat_period::obs::ObsConfig;
use nice_boat_period::overlay::{spawn_overlay_server_with_comments, CommentQueue};
use nice_boat_period::preferences::{evaluate_for_platform, InputKind, PlatformProfile};
use nice_boat_period::runner::{
    default_live_messages, default_speaker_map, parse_speaker_map, run_doctor, BroadcastRunner,
    CycleOutcome, LlmPrefetcher, RunnerConfig, StepReport,
};
use nice_boat_period::shelf::SkitShelf;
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

fn esc_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut air_mode = false;
    let mut doctor_mode = false;
    let mut jsonl_mode = false;
    let mut once = false;
    let mut interval_sec: u64 = 1;
    let mut kind = InputKind::Skit;
    let mut platform = PlatformProfile::YouTube;
    let mut speaker = "ロボ".to_string();
    let mut text_arg: Option<String> = None;
    let mut topic = "深夜のぬるい放送局".to_string();

    let mut llm_url = "http://127.0.0.1:8090/v1/chat/completions".to_string();
    let mut llm_model = "default_model".to_string();
    let mut voicevox_url: Option<String> = None;
    let mut speaker_id: u32 = 3;
    let mut speaker_map = default_speaker_map();
    let mut obs_host: Option<String> = None;
    let mut obs_port: u16 = 4455;
    let mut obs_password: Option<String> = None;
    let mut obs_voice_input: Option<String> = None;
    let mut live_scene = "LIVE".to_string();
    let mut nice_boat_scene = "NICE_BOAT".to_string();
    let mut subtitle_json: Option<PathBuf> = None;
    let mut wav_dir: Option<PathBuf> = None;
    let mut overlay_port: Option<u16> = None;
    let mut shelf_dir: Option<PathBuf> = None;
    let mut shelf_history: Option<PathBuf> = None;
    let mut shelf_only = false;
    let mut auto_recover = false;
    let mut no_comment_reply = false;
    let mut play_audio = true;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--air" => { air_mode = true; i += 1; }
            "--doctor" => { doctor_mode = true; i += 1; }
            "--jsonl" => { jsonl_mode = true; i += 1; }
            "--once" => { once = true; i += 1; }
            "--no-play" => { play_audio = false; i += 1; }
            "--no-comment-reply" => { no_comment_reply = true; i += 1; }
            "--shelf-only" => { shelf_only = true; i += 1; }
            "--auto-recover" => { auto_recover = true; i += 1; }
            "--shelf" if i + 1 < args.len() => { shelf_dir = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--shelf-history" if i + 1 < args.len() => { shelf_history = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--interval-sec" if i + 1 < args.len() => { interval_sec = args[i + 1].parse().unwrap_or(5); i += 2; }
            "--overlay-port" if i + 1 < args.len() => { overlay_port = args[i + 1].parse().ok(); i += 2; }
            "--kind" if i + 1 < args.len() => { kind = parse_kind(&args[i + 1]); i += 2; }
            "--platform" if i + 1 < args.len() => { platform = parse_platform(&args[i + 1]); i += 2; }
            "--speaker" if i + 1 < args.len() => { speaker = args[i + 1].clone(); i += 2; }
            "--speaker-id" if i + 1 < args.len() => { speaker_id = args[i + 1].parse().unwrap_or(3); i += 2; }
            "--speaker-map" if i + 1 < args.len() => { speaker_map.extend(parse_speaker_map(&args[i + 1])); i += 2; }
            "--text" if i + 1 < args.len() => { text_arg = Some(args[i + 1].clone()); i += 2; }
            "--topic" if i + 1 < args.len() => { topic = args[i + 1].clone(); i += 2; }
            "--llm-url" if i + 1 < args.len() => { llm_url = args[i + 1].clone(); i += 2; }
            "--llm-model" if i + 1 < args.len() => { llm_model = args[i + 1].clone(); i += 2; }
            "--voicevox-url" if i + 1 < args.len() => { voicevox_url = Some(args[i + 1].clone()); i += 2; }
            "--obs-host" if i + 1 < args.len() => { obs_host = Some(args[i + 1].clone()); i += 2; }
            "--obs-port" if i + 1 < args.len() => { obs_port = args[i + 1].parse().unwrap_or(4455); i += 2; }
            "--obs-password" if i + 1 < args.len() => { obs_password = Some(args[i + 1].clone()); i += 2; }
            "--obs-voice-input" if i + 1 < args.len() => { obs_voice_input = Some(args[i + 1].clone()); i += 2; }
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
                     Resilient Air Loop (LLM -> Shelf Fallback -> Shelter Scene + Auto-Recover):\n  nice_boat_period --air [--once] [--no-play] [--interval-sec 5] [--overlay-port 18765]\n    [--shelf DIR] [--shelf-history PATH] [--shelf-only] [--auto-recover]\n    [--llm-url http://127.0.0.1:8090/v1/chat/completions --llm-model default_model]\n    [--voicevox-url http://127.0.0.1:50021 --speaker-id 3 --speaker-map 'ぬくみ=69,ロボ=3,実況=13']\n    [--obs-host 127.0.0.1 --obs-port 4455 --obs-password PW --obs-voice-input voice]\n    [--live-scene LIVE --nice-boat-scene NICE_BOAT] [--subtitle-json PATH] [--wav-dir DIR] [--topic TEXT]"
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
        let mut shelf = match shelf_dir {
            Some(ref dir) => match SkitShelf::load_dir(dir) {
                Ok(mut sh) => {
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0x5eed_cafe);
                    sh.shuffle_with_seed(seed);
                    if let Some(hp) = shelf_history.clone() {
                        sh = sh.with_history_file(hp);
                    }
                    eprintln!(r#"{{"shelf_loaded":{},"dir":"{}"}}"#, sh.len(), esc_json(&dir.display().to_string()));
                    Some(sh)
                }
                Err(err) => {
                    eprintln!(r#"{{"shelf_error":"{}"}}"#, esc_json(&err));
                    if shelf_only {
                        return ExitCode::from(1);
                    }
                    None
                }
            },
            None => {
                if shelf_only {
                    eprintln!(r#"{{"error":"--shelf-only requires --shelf DIR"}}"#);
                    return ExitCode::from(1);
                }
                None
            }
        };

        let shared_state = Arc::new(Mutex::new(
            r#"{"state":"LIVE","speaker":"","subtitle":""}"#.to_string(),
        ));
        let comment_queue: CommentQueue = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(port) = overlay_port {
            match spawn_overlay_server_with_comments(
                port,
                Arc::clone(&shared_state),
                subtitle_json.clone(),
                Some(Arc::clone(&comment_queue)),
            ) {
                Ok(bound) => {
                    eprintln!(
                        r#"{{"overlay_url":"http://127.0.0.1:{}/","comment_post_url":"http://127.0.0.1:{}/comment"}}"#,
                        bound, bound
                    );
                }
                Err(err) => {
                    eprintln!(r#"{{"overlay_error":"{}"}}"#, esc_json(&err));
                }
            }
        }
        let llm_cfg = LlmConfig {
            url: llm_url,
            model: llm_model,
            timeout_ms: 15_000,
        };
        let mut runner = BroadcastRunner::new(RunnerConfig {
            llm: llm_cfg.clone(),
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
            obs_voice_input,
            switcher: SwitcherConfig {
                live_scene,
                nice_boat_scene,
                cooldown_threshold: 3,
            },
            default_speaker_id: speaker_id,
            speaker_map,
            subtitle_json_path: subtitle_json,
            wav_out_dir: wav_dir,
            play_audio,
            ..RunnerConfig::default()
        });

        let msgs = default_live_messages(&topic);
        let prefetcher = if !shelf_only && !once {
            Some(LlmPrefetcher::spawn(
                llm_cfg,
                msgs.clone(),
                speaker.clone(),
                220,
                0.7,
            ))
        } else {
            None
        };
        let emit_report = |r: &StepReport, source: &str| {
            use std::io::Write;
            let line_json = format!(
                r#"{{"source":"{}","state":"{}","scene":"{}","speaker":"{}","subtitle":"{}","wav_bytes":{},"obs_switched":{},"reason":"{}"}}"#,
                source,
                r.state.as_str(),
                esc_json(&r.scene),
                esc_json(&r.speaker),
                esc_json(&r.subtitle),
                r.wav_bytes,
                r.obs_switched,
                esc_json(&r.reason)
            );
            if let Ok(mut g) = shared_state.lock() {
                *g = line_json.clone();
            }
            println!("{}", line_json);
            let _ = io::stdout().flush();
        };

        loop {
            // Drain up to 4 queued viewer comments per cycle through Preferences + optional 1–2 line LLM reply
            let mut comment_hit_boat = false;
            let use_llm_reply = !shelf_only && !no_comment_reply;
            for _ in 0..4 {
                let next_c = comment_queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some((c_sp, c_tx)) = next_c else { break };
                let reps = runner.step_viewer_comment_with_reply(&c_sp, &c_tx, use_llm_reply);
                for (idx, rep) in reps.iter().enumerate() {
                    let src = if idx == 0 { "comment" } else { "comment_reply" };
                    emit_report(rep, src);
                    if rep.state == BroadcastState::NiceBoat {
                        comment_hit_boat = true;
                        break;
                    }
                }
                if comment_hit_boat {
                    break;
                }
            }
            // Hold shelter scene for at least 5 seconds before auto_recover probes
            if comment_hit_boat {
                if once {
                    return ExitCode::from(1);
                }
                thread::sleep(Duration::from_secs(interval_sec.max(5)));
                continue;
            }

            let outcome = if let Some(ref pf) = prefetcher {
                let batch = pf.next_batch();
                runner.step_cycle_with_prefetched(Some(batch), shelf.as_mut(), auto_recover)
            } else {
                let llm_msgs = if shelf_only { None } else { Some(msgs.as_slice()) };
                runner.step_cycle_resilient(
                    llm_msgs,
                    shelf.as_mut(),
                    &speaker,
                    220,
                    0.7,
                    auto_recover,
                )
            };
            let mut hold_shelter = false;
            match outcome {
                CycleOutcome::LlmLive(reports) => {
                    for r in &reports {
                        emit_report(r, "llm");
                    }
                }
                CycleOutcome::ShelfFallback {
                    llm_error,
                    skit_id,
                    reports,
                } => {
                    eprintln!(
                        r#"{{"fallback":"shelf","skit_id":"{}","llm_error":"{}"}}"#,
                        esc_json(&skit_id),
                        esc_json(&llm_error)
                    );
                    for r in &reports {
                        emit_report(r, "shelf_fallback");
                    }
                }
                CycleOutcome::ShelfOnly { skit_id, reports } => {
                    eprintln!(r#"{{"shelf_skit":"{}"}}"#, esc_json(&skit_id));
                    for r in &reports {
                        emit_report(r, "shelf");
                    }
                }
                CycleOutcome::NiceBoatShelter(rep) => {
                    emit_report(&rep, "shelter");
                    hold_shelter = true;
                    if once {
                        return ExitCode::from(1);
                    }
                }
                CycleOutcome::RecoveredToLive {
                    scene,
                    obs_switched,
                } => {
                    use std::io::Write;
                    let rec_json = format!(
                        r#"{{"source":"recover","state":"LIVE","scene":"{}","speaker":"","subtitle":"","obs_switched":{}}}"#,
                        esc_json(&scene),
                        obs_switched
                    );
                    if let Ok(mut g) = shared_state.lock() {
                        *g = rec_json.clone();
                    }
                    println!("{}", rec_json);
                    let _ = io::stdout().flush();
                }
            }
            if once {
                return ExitCode::SUCCESS;
            }
            let sleep_secs = if hold_shelter {
                interval_sec.max(5)
            } else {
                interval_sec
            };
            if sleep_secs > 0 {
                thread::sleep(Duration::from_secs(sleep_secs));
            }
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
