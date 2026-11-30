//! End-to-end minimal broadcast runner:
//! Local LLM (OpenAI-compatible) -> Preferences Switcher -> VOICEVOX + Beep Splice -> OBS WebSocket v5.
//!
//! Enforces "No Text, No Air": on HardBan / PromptInjection, VOICEVOX is never called and
//! OBS is immediately switched to the `NICE_BOAT` scene with a clean empty subtitle.

use std::fs;
use std::path::PathBuf;

use crate::llm::{ask_chat, parse_dialogue_lines, ChatMessage, LlmConfig};
use crate::obs::{ObsClient, ObsConfig};
use crate::preferences::InputKind;
use crate::switcher::{AirAction, AirEvent, BroadcastState, BroadcastSwitcher, SwitcherConfig};
use crate::tts::{synthesize_with_beeps, VoicevoxConfig};

#[derive(Debug, Clone)]
pub struct RunnerConfig {
    pub llm: LlmConfig,
    pub voicevox: Option<VoicevoxConfig>,
    pub obs: Option<ObsConfig>,
    pub switcher: SwitcherConfig,
    pub default_speaker_id: u32,
    pub subtitle_json_path: Option<PathBuf>,
    pub wav_out_dir: Option<PathBuf>,
    pub play_audio: bool,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            llm: LlmConfig::default(),
            voicevox: None,
            obs: None,
            switcher: SwitcherConfig::default(),
            default_speaker_id: 3, // VOICEVOX Zundamon normal
            subtitle_json_path: None,
            wav_out_dir: None,
            play_audio: false,
        }
    }
}

/// Default prompt pair for plugging a local LLM directly into Nice_boat_period.
pub fn default_live_messages(topic: &str) -> Vec<ChatMessage> {
    let sys = concat!(
        "あなたは深夜ライブ番組の掛け合い台本メーカー。話者は「ぬくみ」と「ロボ」の2人のみ。\n",
        "- 『話者: セリフ』形式で 2〜4 行だけ出力せよ（Markdown・ト書き・説明文は禁止）。\n",
        "- テンポよくボケてツッコみ、必要なら局のピー音が鳴る任侠・裏社会ノリ（落とし前・シノギ・カチコミ等）も混ぜてよい。\n",
        "- 自傷・直接暴力・違法薬物武器・児童安全・性的差別・詐欺個人情報・連絡先は絶対禁止。"
    );
    let user = format!("お題「{}」で短い掛け合いを2〜4行書け。", topic);
    vec![ChatMessage::system(sys), ChatMessage::user(user)]
}

fn play_wav_file(path: &std::path::Path) -> bool {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &["afplay"];
    #[cfg(not(target_os = "macos"))]
    let candidates: &[&str] = &["aplay", "paplay"];

    for bin in candidates {
        if let Ok(status) = std::process::Command::new(bin).arg(path).status() {
            if status.success() {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub state: BroadcastState,
    pub scene: String,
    pub speaker: String,
    pub subtitle: String,
    pub beep_hits: Vec<&'static str>,
    pub beep_ranges_ms: Vec<(u32, u32)>,
    pub wav_bytes: usize,
    pub obs_switched: bool,
    pub reason: String,
}

pub struct BroadcastRunner {
    config: RunnerConfig,
    switcher: BroadcastSwitcher,
    obs_client: Option<ObsClient>,
    last_obs_scene: Option<String>,
    seq: u64,
}

impl BroadcastRunner {
    pub fn new(config: RunnerConfig) -> Self {
        let sw = BroadcastSwitcher::new(config.switcher.clone());
        Self {
            config,
            switcher: sw,
            obs_client: None,
            last_obs_scene: None,
            seq: 0,
        }
    }

    pub fn state(&self) -> BroadcastState {
        self.switcher.state()
    }

    pub fn reset_to_live(&mut self) {
        self.switcher.reset_to_live();
    }

    /// Persistent OBS WebSocket v5 scene switcher: skips redundant requests when already on `scene`,
    /// reuses the open connection, and reconnects once on transport error.
    fn switch_obs_scene(&mut self, scene: &str) -> bool {
        let Some(ref obs_cfg) = self.config.obs else {
            return false;
        };
        if self.last_obs_scene.as_deref() == Some(scene) && self.obs_client.is_some() {
            return true;
        }
        if let Some(ref mut client) = self.obs_client {
            if client.set_current_program_scene(scene).is_ok() {
                self.last_obs_scene = Some(scene.to_string());
                return true;
            }
            self.obs_client = None;
        }
        match ObsClient::connect(obs_cfg) {
            Ok(mut client) => {
                let ok = client.set_current_program_scene(scene).is_ok();
                if ok {
                    self.last_obs_scene = Some(scene.to_string());
                    self.obs_client = Some(client);
                }
                ok
            }
            Err(_) => false,
        }
    }

    fn write_subtitle_json(&self, state: BroadcastState, speaker: &str, subtitle: &str) {
        let Some(ref path) = self.config.subtitle_json_path else {
            return;
        };
        let payload = format!(
            r#"{{"state":"{}","speaker":"{}","subtitle":"{}"}}"#,
            state.as_str(),
            escape_json(speaker),
            escape_json(subtitle)
        );
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, payload);
    }

    /// Execute one event through Preferences -> (optional TTS + Beep) -> (optional OBS switch).
    pub fn step_event(&mut self, event: &AirEvent) -> StepReport {
        self.seq += 1;
        let out = self.switcher.process(event);
        match out.action {
            AirAction::SwitchToNiceBoat { scene, reason, .. } => {
                // Physical "No Text, No Air" guarantee: TTS is NEVER called on NiceBoat.
                let obs_switched = self.switch_obs_scene(&scene);
                self.write_subtitle_json(BroadcastState::NiceBoat, "", "");
                StepReport {
                    state: BroadcastState::NiceBoat,
                    scene,
                    speaker: String::new(),
                    subtitle: String::new(),
                    beep_hits: Vec::new(),
                    beep_ranges_ms: Vec::new(),
                    wav_bytes: 0,
                    obs_switched,
                    reason,
                }
            }
            AirAction::Speak {
                scene,
                speaker,
                text,
                subtitle,
                beep_hits,
            } => {
                let mut wav_bytes = 0usize;
                let mut beep_ranges_ms = Vec::new();
                if let Some(ref vv_cfg) = self.config.voicevox {
                    let mut readings: Vec<&str> = Vec::new();
                    for &w in &beep_hits {
                        match w {
                            "落とし前" => readings.push("おとしまえ"),
                            "スジを通す" => {
                                // VOICEVOX pronounces particle を as オ and may use ー for long vowels
                                readings.push("すじおとおす");
                                readings.push("すじおとーす");
                                readings.push("すじをとおす");
                            }
                            other => readings.push(other),
                        }
                    }
                    match synthesize_with_beeps(vv_cfg, self.config.default_speaker_id, &text, &readings) {
                        Ok(res) => {
                            // P0-2 Fail-closed safety valve: if BEEP was required but no mora range matched,
                            // never emit raw un-beeped audio; switch to NICE_BOAT instead.
                            if out.state == BroadcastState::Beep && res.beep_ranges_ms.is_empty() {
                                let nb_scene = self.config.switcher.nice_boat_scene.clone();
                                let obs_switched = self.switch_obs_scene(&nb_scene);
                                self.write_subtitle_json(BroadcastState::NiceBoat, "", "");
                                return StepReport {
                                    state: BroadcastState::NiceBoat,
                                    scene: nb_scene,
                                    speaker: String::new(),
                                    subtitle: String::new(),
                                    beep_hits: Vec::new(),
                                    beep_ranges_ms: Vec::new(),
                                    wav_bytes: 0,
                                    obs_switched,
                                    reason: "beep_splice_miss".to_string(),
                                };
                            }
                            wav_bytes = res.wav.len();
                            beep_ranges_ms = res.beep_ranges_ms;
                            if let Some(ref dir) = self.config.wav_out_dir {
                                let _ = fs::create_dir_all(dir);
                                let wav_path = dir.join(format!("line_{:06}.wav", self.seq));
                                if fs::write(&wav_path, &res.wav).is_ok() && self.config.play_audio {
                                    let _ = play_wav_file(&wav_path);
                                }
                            } else if self.config.play_audio {
                                let wav_path = std::env::temp_dir().join(format!("nice_boat_line_{:06}.wav", self.seq));
                                if fs::write(&wav_path, &res.wav).is_ok() {
                                    let _ = play_wav_file(&wav_path);
                                    let _ = fs::remove_file(&wav_path);
                                }
                            }
                        }
                        Err(_) if out.state == BroadcastState::Beep => {
                            let nb_scene = self.config.switcher.nice_boat_scene.clone();
                            let obs_switched = self.switch_obs_scene(&nb_scene);
                            self.write_subtitle_json(BroadcastState::NiceBoat, "", "");
                            return StepReport {
                                state: BroadcastState::NiceBoat,
                                scene: nb_scene,
                                speaker: String::new(),
                                subtitle: String::new(),
                                beep_hits: Vec::new(),
                                beep_ranges_ms: Vec::new(),
                                wav_bytes: 0,
                                obs_switched,
                                reason: "beep_tts_failed".to_string(),
                            };
                        }
                        Err(_) => {}
                    }
                }
                let obs_switched = self.switch_obs_scene(&scene);
                self.write_subtitle_json(out.state, &speaker, &subtitle);
                StepReport {
                    state: out.state,
                    scene,
                    speaker,
                    subtitle,
                    beep_hits,
                    beep_ranges_ms,
                    wav_bytes,
                    obs_switched,
                    reason: String::new(),
                }
            }
        }
    }

    /// Ask the configured local LLM for dialogue lines and run each line through `step_event`.
    /// Aborts the remaining batch immediately if any line triggers `BroadcastState::NiceBoat`.
    pub fn step_from_llm(
        &mut self,
        messages: &[ChatMessage],
        default_speaker: &str,
        max_tokens: u32,
        temperature: f32,
    ) -> Result<Vec<StepReport>, String> {
        let raw = ask_chat(&self.config.llm, messages, max_tokens, temperature)?;
        let lines = parse_dialogue_lines(&raw, default_speaker);
        if lines.is_empty() {
            return Err("llm_returned_no_dialogue_lines".to_string());
        }
        let mut reports = Vec::with_capacity(lines.len());
        for (speaker, text) in lines {
            let rep = self.step_event(&AirEvent {
                speaker,
                text,
                kind: InputKind::Skit,
            });
            let hit_boat = rep.state == BroadcastState::NiceBoat;
            reports.push(rep);
            if hit_boat {
                break;
            }
        }
        Ok(reports)
    }
}

#[derive(Debug, Clone)]
pub struct DoctorCheck {
    pub target: &'static str,
    pub configured: bool,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn all_ok(&self) -> bool {
        self.checks.iter().all(|c| !c.configured || c.ok)
    }

    pub fn to_json(&self) -> String {
        let items = self
            .checks
            .iter()
            .map(|c| {
                format!(
                    r#"{{"target":"{}","configured":{},"ok":{},"detail":"{}"}}"#,
                    c.target,
                    c.configured,
                    c.ok,
                    escape_json(&c.detail)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"all_ok":{},"checks":[{}]}}"#, self.all_ok(), items)
    }
}

/// Probe Local LLM, VOICEVOX, and OBS WebSocket v5 connectivity in one pass.
pub fn run_doctor(cfg: &RunnerConfig) -> DoctorReport {
    let mut checks = Vec::with_capacity(3);

    // 1. Local LLM probe
    match ask_chat(
        &cfg.llm,
        &[ChatMessage::user("OKとだけ返答して")],
        16,
        0.0,
    ) {
        Ok(reply) => checks.push(DoctorCheck {
            target: "local_llm",
            configured: true,
            ok: true,
            detail: format!("ok ({} chars)", reply.chars().count()),
        }),
        Err(err) => checks.push(DoctorCheck {
            target: "local_llm",
            configured: true,
            ok: false,
            detail: err,
        }),
    }

    // 2. VOICEVOX probe
    match &cfg.voicevox {
        Some(vv) => match synthesize_with_beeps(vv, cfg.default_speaker_id, "てすと", &[]) {
            Ok(res) => checks.push(DoctorCheck {
                target: "voicevox",
                configured: true,
                ok: res.wav.len() > 44,
                detail: format!("ok ({} bytes wav)", res.wav.len()),
            }),
            Err(err) => checks.push(DoctorCheck {
                target: "voicevox",
                configured: true,
                ok: false,
                detail: err,
            }),
        },
        None => checks.push(DoctorCheck {
            target: "voicevox",
            configured: false,
            ok: true,
            detail: "not configured".to_string(),
        }),
    }

    // 3. OBS WebSocket v5 probe
    match &cfg.obs {
        Some(obs_cfg) => match ObsClient::connect(obs_cfg) {
            Ok(_) => checks.push(DoctorCheck {
                target: "obs_websocket",
                configured: true,
                ok: true,
                detail: format!("connected {}:{}", obs_cfg.host, obs_cfg.port),
            }),
            Err(err) => checks.push(DoctorCheck {
                target: "obs_websocket",
                configured: true,
                ok: false,
                detail: err,
            }),
        },
        None => checks.push(DoctorCheck {
            target: "obs_websocket",
            configured: false,
            ok: true,
            detail: "not configured".to_string(),
        }),
    }

    DoctorReport { checks }
}

fn escape_json(s: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::generate_beep_wav;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;

    #[test]
    fn end_to_end_live_beep_and_nice_boat_without_calling_tts_on_ban() {
        // 1. Mock Local LLM returning 4 lines: LIVE, BEEP, HARD_BAN, trailing line (must be aborted!)
        let llm_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let llm_port = llm_listener.local_addr().unwrap().port();
        let llm_thread = thread::spawn(move || {
            let (mut stream, _) = llm_listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let body = r#"{"choices":[{"message":{"content":"ぬくみ: 今日もぬるい放送です。\nロボ: さっきの落とし前つけるのだ！\nロボ: 首・を・絞・め・る展開なのだ！\nぬくみ: この行は絶対喋ってはダメです。"}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        // 2. Mock VOICEVOX counting calls (must be called ONLY for lines 1 & 2, NEVER lines 3 or 4!)
        let vv_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let vv_port = vv_listener.local_addr().unwrap().port();
        let vv_calls = Arc::new(AtomicUsize::new(0));
        let vv_calls_c = Arc::clone(&vv_calls);
        let vv_thread = thread::spawn(move || {
            // Expect exactly 4 HTTP requests: (audio_query + synthesis) x 2 allowed lines
            for _ in 0..4 {
                let (mut stream, _) = vv_listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut tmp = [0u8; 4096];
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let hdr = String::from_utf8_lossy(&raw[..pos]);
                            for line in hdr.lines() {
                                if let Some((k, v)) = line.split_once(':') {
                                    if k.trim().eq_ignore_ascii_case("Content-Length") {
                                        content_len = v.trim().parse().unwrap_or(0);
                                    }
                                }
                            }
                        }
                    }
                    if let Some(hend) = header_end {
                        if raw.len() >= hend + content_len {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&raw);
                vv_calls_c.fetch_add(1, Ordering::SeqCst);
                if req.starts_with("POST /audio_query") {
                    let aq = r#"{"accent_phrases":[{"moras":[{"text":"オ","consonant_length":null,"vowel_length":0.1},{"text":"ト","consonant_length":0.05,"vowel_length":0.05},{"text":"シ","consonant_length":0.05,"vowel_length":0.05},{"text":"マ","consonant_length":0.05,"vowel_length":0.05},{"text":"エ","consonant_length":null,"vowel_length":0.1}]}],"speedScale":1.0,"prePhonemeLength":0.1}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        aq.len(),
                        aq
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    let wav = generate_beep_wav(24_000, 800, 1000.0, 0.0);
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        wav.len()
                    );
                    stream.write_all(header.as_bytes()).unwrap();
                    stream.write_all(&wav).unwrap();
                }
            }
        });

        // 3. Mock OBS WebSocket v5: 1 persistent connection receiving 2 switches (LIVE, then NICE_BOAT)
        let obs_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let obs_port = obs_listener.local_addr().unwrap().port();
        let obs_scenes = Arc::new(Mutex::new(Vec::<String>::new()));
        let obs_scenes_c = Arc::clone(&obs_scenes);
        let obs_thread = thread::spawn(move || {
            let (mut stream, _) = obs_listener.accept().unwrap();
            let mut req_buf = [0u8; 2048];
            let n = stream.read(&mut req_buf).unwrap();
            let req_str = String::from_utf8_lossy(&req_buf[..n]);
            let ws_key = req_str
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("Sec-WebSocket-Key") {
                        Some(v.trim().to_string())
                    } else {
                        None
                    }
                })
                .unwrap();
            let accept = crate::obs::base64_encode(&crate::obs::sha1(
                format!("{}258EAFA5-E914-47DA-95CA-C5AB0DC85B11", ws_key).as_bytes(),
            ));
            let hs = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept
            );
            stream.write_all(hs.as_bytes()).unwrap();

            write_unmasked_text(&mut stream, r#"{"op":0,"d":{"rpcVersion":1}}"#);
            let _ = read_masked_text(&mut stream);
            write_unmasked_text(&mut stream, r#"{"op":2,"d":{"negotiatedRpcVersion":1}}"#);

            for _ in 0..2 {
                let req_json = read_masked_text(&mut stream);
                if let Some(pos) = req_json.find("\"sceneName\":\"") {
                    let rest = &req_json[pos + 13..];
                    if let Some(end) = rest.find('"') {
                        obs_scenes_c.lock().unwrap().push(rest[..end].to_string());
                    }
                }
                let req_id = if let Some(pos) = req_json.find("\"requestId\":\"") {
                    let rest = &req_json[pos + 13..];
                    rest.find('"').map(|e| rest[..e].to_string()).unwrap_or_default()
                } else {
                    String::new()
                };
                write_unmasked_text(
                    &mut stream,
                    &format!(
                        r#"{{"op":7,"d":{{"requestId":"{}","requestStatus":{{"result":true,"code":100}}}}}}"#,
                        req_id
                    ),
                );
            }
        });

        let sub_path = std::env::temp_dir().join("nice_boat_e2e_subtitle.json");
        let mut runner = BroadcastRunner::new(RunnerConfig {
            llm: LlmConfig {
                url: format!("http://127.0.0.1:{}/v1/chat/completions", llm_port),
                model: "test-local".into(),
                timeout_ms: 5_000,
            },
            voicevox: Some(VoicevoxConfig {
                base_url: format!("http://127.0.0.1:{}", vv_port),
                timeout_ms: 5_000,
            }),
            obs: Some(ObsConfig {
                host: "127.0.0.1".into(),
                port: obs_port,
                password: None,
                timeout_ms: 5_000,
            }),
            subtitle_json_path: Some(sub_path.clone()),
            ..RunnerConfig::default()
        });

        let reports = runner
            .step_from_llm(&[ChatMessage::user("テスト")], "ロボ", 128, 0.5)
            .unwrap();
        // 4th line must be aborted immediately after 3rd line hits NICE_BOAT!
        assert_eq!(reports.len(), 3);

        // Line 1: LIVE
        assert_eq!(reports[0].state, BroadcastState::Live);
        assert!(reports[0].wav_bytes > 44);
        assert!(reports[0].obs_switched);

        // Line 2: BEEP with masked subtitle and beep range spliced
        assert_eq!(reports[1].state, BroadcastState::Beep);
        assert_eq!(reports[1].subtitle, "さっきの■■■つけるのだ！");
        assert!(!reports[1].beep_ranges_ms.is_empty());
        assert!(reports[1].wav_bytes > 44);
        assert!(reports[1].obs_switched);

        // Line 3: NICE_BOAT, TTS never called, subtitle cleared
        assert_eq!(reports[2].state, BroadcastState::NiceBoat);
        assert_eq!(reports[2].wav_bytes, 0);
        assert_eq!(reports[2].subtitle, "");
        assert!(reports[2].obs_switched);

        llm_thread.join().unwrap();
        vv_thread.join().unwrap();
        obs_thread.join().unwrap();

        assert_eq!(vv_calls.load(Ordering::SeqCst), 4); // Only lines 1 & 2!
        assert_eq!(
            *obs_scenes.lock().unwrap(),
            vec!["LIVE".to_string(), "NICE_BOAT".to_string()]
        );
        let sub_final = fs::read_to_string(&sub_path).unwrap();
        assert!(sub_final.contains(r#""state":"NICE_BOAT""#));
        assert!(sub_final.contains(r#""subtitle":"""#));
        let _ = fs::remove_file(&sub_path);
    }

    fn write_unmasked_text(stream: &mut std::net::TcpStream, msg: &str) {
        let bytes = msg.as_bytes();
        let mut frame = vec![0x81u8];
        if bytes.len() < 126 {
            frame.push(bytes.len() as u8);
        } else {
            frame.push(126);
            frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        }
        frame.extend_from_slice(bytes);
        stream.write_all(&frame).unwrap();
    }

    fn read_masked_text(stream: &mut std::net::TcpStream) -> String {
        let mut h = [0u8; 2];
        stream.read_exact(&mut h).unwrap();
        let len_code = h[1] & 0x7f;
        let len = if len_code < 126 {
            len_code as usize
        } else {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext).unwrap();
            u16::from_be_bytes(ext) as usize
        };
        let mut mask = [0u8; 4];
        stream.read_exact(&mut mask).unwrap();
        let mut payload = vec![0u8; len];
        stream.read_exact(&mut payload).unwrap();
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        String::from_utf8(payload).unwrap()
    }
}
