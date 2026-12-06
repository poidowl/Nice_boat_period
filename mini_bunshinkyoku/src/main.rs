//! ミニマル文心局 (`mini_bunshinkyoku`) minimal safe broadcast exit.
//!
//! Single-path Rust broadcast station (0 external crates):
//! - `manzai_spool` (written by external dual-LLM Python orchestrator) with `shelf` fallback
//! - `fuse.rs` "No Text, No Air" gate (`SilentDrop` / `Beep` / `NICE_BOAT` + auto-recover)
//! - Pure-Rust `kuda` vocal-tract TTS + `audio.rs` 1 kHz beep splicer + mouth RMS
//! - `stage.rs` safe blank `1280x720` RGB24 canvas (`<work>/canvas.json`) + Rust-fixed
//!   checkpoint overlays (`LIVE`/`BEEP` badge, subtitle card, un-overridable `NICE_BOAT`)
//! - `--from-obs` / `--doctor-obs` / `LocalRtmpRelay` zero-`ps`-leakage RTMPS output

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mini_bunshinkyoku::air::{AirEngine, AirTarget, Utterance};
use mini_bunshinkyoku::audio::{splice_beep_samples, SAMPLE_RATE};
use mini_bunshinkyoku::fuse::{inspect_event, AirState, GateOutcome, InputSource};
use mini_bunshinkyoku::jsonl_io::{cap_jsonl_keep_tail, read_jsonl_tail_with_backup};
use mini_bunshinkyoku::kuda::{apply_voice_override, synth_utterance_timed, VoiceBank};
use mini_bunshinkyoku::manzai::{with_talk_speed, ManzaiGate, VoiceOverride};
use mini_bunshinkyoku::obs_import::{
    ensure_obs_not_running, is_obs_process_running, load_obs_service, RtmpEndpoint,
};
use mini_bunshinkyoku::shelf::SkitShelf;
use mini_bunshinkyoku::stage::SubtitleOverlay;

const AIR_LOG_MAX_BYTES: u64 = 512 * 1024;
const AIR_LOG_KEEP_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawCli {
    help: bool,
    doctor_obs: bool,
    work_dir: PathBuf,
    scripts_dir: Option<PathBuf>,
    shelf_dir: Option<PathBuf>,
    shelf_history: Option<PathBuf>,
    out_mp4: PathBuf,
    from_obs: bool,
    plain_rtmp: bool,
    obs_config_dir: Option<PathBuf>,
    rtmp_url: Option<String>,
    rtmp_url2: Option<String>,
    explicit_duration: Option<u64>,
    auto_recover_sec: u64,
    sw_encode: bool,
    realtime: bool,
}

impl Default for RawCli {
    fn default() -> Self {
        Self {
            help: false,
            doctor_obs: false,
            work_dir: PathBuf::from("./work"),
            scripts_dir: None,
            shelf_dir: None,
            shelf_history: None,
            out_mp4: PathBuf::from("./work/air_preview.mp4"),
            from_obs: false,
            plain_rtmp: false,
            obs_config_dir: None,
            rtmp_url: None,
            rtmp_url2: None,
            explicit_duration: None,
            auto_recover_sec: 8,
            sw_encode: false,
            realtime: true,
        }
    }
}

struct Config {
    repo_dir: PathBuf,
    work_dir: PathBuf,
    scripts_dir: PathBuf,
    shelf_dir: PathBuf,
    shelf_dir_explicit: bool,
    shelf_history: Option<PathBuf>,
    target: AirTarget,
    duration_sec: Option<u64>,
    auto_recover_sec: u64,
    sw_encode: bool,
    realtime: bool,
}

enum CliAction {
    Help,
    DoctorObs {
        obs_config_dir: Option<PathBuf>,
        plain_rtmp: bool,
    },
    Run(Config),
}

struct PendingLine {
    speaker: String,
    raw_text: String,
    src_tag: &'static str,
    topic: String,
    manzai_seq: u64,
    manzai_model: String,
    voice: Option<VoiceOverride>,
}

struct InFlightLog {
    src_tag: &'static str,
    state: AirState,
    speaker: String,
    subtitle: String,
    topic: String,
    manzai_seq: u64,
    samples_len: usize,
    beep_labels: Vec<&'static str>,
}

fn resolve_repo_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        // `.../mini_bunshinkyoku/target/{release,debug}/mini_bunshinkyoku`
        if let Some(root) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            if root.join("Cargo.toml").is_file() {
                return root.to_path_buf();
            }
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if manifest.is_dir() {
        return manifest;
    }
    PathBuf::from(".")
}

fn parse_raw_args<I: IntoIterator<Item = String>>(args: I) -> Result<RawCli, String> {
    let mut raw = RawCli::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--work" => {
                let v = it.next().ok_or_else(|| "missing_value: --work".to_string())?;
                raw.work_dir = PathBuf::from(v);
            }
            "--scripts" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --scripts".to_string())?;
                raw.scripts_dir = Some(PathBuf::from(v));
            }
            "--shelf-dir" | "--shelf" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --shelf-dir".to_string())?;
                raw.shelf_dir = Some(PathBuf::from(v));
            }
            "--shelf-history" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --shelf-history".to_string())?;
                raw.shelf_history = Some(PathBuf::from(v));
            }
            "--out" => {
                let v = it.next().ok_or_else(|| "missing_value: --out".to_string())?;
                raw.out_mp4 = PathBuf::from(v);
            }
            "--from-obs" => raw.from_obs = true,
            "--doctor-obs" => raw.doctor_obs = true,
            "--plain-rtmp" => raw.plain_rtmp = true,
            "--obs-config-dir" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --obs-config-dir".to_string())?;
                raw.obs_config_dir = Some(PathBuf::from(v));
            }
            "--rtmp-url" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --rtmp-url".to_string())?;
                raw.rtmp_url = Some(v);
            }
            "--rtmp-url2" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --rtmp-url2".to_string())?;
                raw.rtmp_url2 = Some(v);
            }
            "--duration-sec" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --duration-sec".to_string())?;
                let sec = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid_duration_sec: {}", v))?;
                raw.explicit_duration = Some(sec);
            }
            "--auto-recover-sec" => {
                let v = it
                    .next()
                    .ok_or_else(|| "missing_value: --auto-recover-sec".to_string())?;
                raw.auto_recover_sec = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid_auto_recover_sec: {}", v))?;
            }
            "--sw-encode" => raw.sw_encode = true,
            "--offline-fast" => raw.realtime = false,
            "-h" | "--help" => {
                raw.help = true;
                return Ok(raw);
            }
            other => {
                return Err(format!("unknown_option: {}", other));
            }
        }
    }
    Ok(raw)
}

fn build_action(raw: RawCli, repo_dir: PathBuf) -> Result<CliAction, String> {
    if raw.help {
        return Ok(CliAction::Help);
    }
    if raw.doctor_obs {
        return Ok(CliAction::DoctorObs {
            obs_config_dir: raw.obs_config_dir,
            plain_rtmp: raw.plain_rtmp,
        });
    }

    let is_live_rtmp = raw.from_obs || raw.rtmp_url.is_some();
    let target = if raw.from_obs {
        ensure_obs_not_running()?;
        let svc = load_obs_service(raw.obs_config_dir.as_deref())?;
        let mut ep = svc.primary;
        if !raw.plain_rtmp {
            ep = ep.upgrade_youtube_tls();
        }
        let extra = match svc.extra {
            Ok(x) => x,
            Err(e) => {
                eprintln!("[mini_bunshinkyoku] X output disabled (YouTube only): {}", e);
                None
            }
        };
        air_target_with_extra(ep, extra, raw.rtmp_url2.as_deref())
    } else if let Some(url) = raw.rtmp_url {
        ensure_obs_not_running()?;
        let mut ep = RtmpEndpoint::from_full_url(&url)?;
        if !raw.plain_rtmp {
            ep = ep.upgrade_youtube_tls();
        }
        air_target_with_extra(ep, None, raw.rtmp_url2.as_deref())
    } else {
        AirTarget::LocalMp4(raw.out_mp4)
    };

    let duration_sec = match raw.explicit_duration {
        Some(0) => None,
        Some(sec) => Some(sec),
        None => {
            if is_live_rtmp {
                None
            } else {
                Some(20)
            }
        }
    };

    let scripts_dir = match raw.scripts_dir {
        Some(p) if p.join("render_sub_pgm.py").is_file() => p,
        Some(_) if repo_dir.join("scripts/render_sub_pgm.py").is_file() => {
            repo_dir.join("scripts")
        }
        Some(p) => p,
        None => {
            let local = PathBuf::from("./scripts");
            if local.join("render_sub_pgm.py").is_file() {
                local
            } else {
                repo_dir.join("scripts")
            }
        }
    };
    let shelf_dir_explicit = raw.shelf_dir.is_some();
    let shelf_dir = raw.shelf_dir.unwrap_or_else(|| raw.work_dir.join("shelf"));

    Ok(CliAction::Run(Config {
        repo_dir,
        work_dir: raw.work_dir,
        scripts_dir,
        shelf_dir,
        shelf_dir_explicit,
        shelf_history: raw.shelf_history,
        target,
        duration_sec,
        auto_recover_sec: raw.auto_recover_sec,
        sw_encode: raw.sw_encode,
        realtime: raw.realtime,
    }))
}

fn air_target_with_extra(
    primary: RtmpEndpoint,
    service_extra: Option<RtmpEndpoint>,
    cli_url2: Option<&str>,
) -> AirTarget {
    let mut extra = service_extra;
    if let Some(url) = cli_url2 {
        match RtmpEndpoint::from_full_url(url) {
            Ok(x) => extra = Some(x),
            Err(e) => eprintln!(
                "[mini_bunshinkyoku] --rtmp-url2 ignored (YouTube only): {}",
                e
            ),
        }
    }
    match extra {
        Some(extra) => {
            eprintln!(
                "[mini_bunshinkyoku] simulcast: second output {}://{}:{}/{} (key masked); one encode, tee to both",
                if extra.tls { "rtmps" } else { "rtmp" },
                extra.host,
                extra.port,
                extra.app
            );
            AirTarget::ZeroKeyRtmpTee { primary, extra }
        }
        None => AirTarget::ZeroKeyRtmp(primary),
    }
}

fn run_doctor_obs(obs_config_dir: Option<&Path>, plain_rtmp: bool) -> i32 {
    let obs_running = is_obs_process_running();
    match load_obs_service(obs_config_dir) {
        Ok(svc) => {
            let mut ep = svc.primary;
            if !plain_rtmp {
                ep = ep.upgrade_youtube_tls();
            }
            let x_json = match &svc.extra {
                Ok(Some(x)) => format!(
                    ",\"x_scheme\":\"{}\",\"x_host\":\"{}\",\"x_port\":{},\"x_app\":\"{}\",\"x_key_len\":{}",
                    if x.tls { "rtmps" } else { "rtmp" },
                    json_escape(&x.host),
                    x.port,
                    json_escape(&x.app),
                    x.key.len()
                ),
                Ok(None) => String::new(),
                Err(e) => format!(",\"x_error\":\"{}\"", json_escape(e)),
            };
            println!(
                "{{\"ok\":true,\"obs_running\":{},\"scheme\":\"{}\",\"host\":\"{}\",\"port\":{},\"app\":\"{}\",\"key_len\":{}{}}}",
                obs_running,
                if ep.tls { "rtmps" } else { "rtmp" },
                json_escape(&ep.host),
                ep.port,
                json_escape(&ep.app),
                ep.key.len(),
                x_json
            );
            0
        }
        Err(e) => {
            println!(
                "{{\"ok\":false,\"obs_running\":{},\"error\":\"{}\"}}",
                obs_running,
                json_escape(&e)
            );
            1
        }
    }
}

fn print_usage() {
    eprintln!(
        "Usage: mini_bunshinkyoku [OPTIONS]\n\
         \n\
         Default (no flags): writes 20s preview to ./work/air_preview.mp4 (never touches network).\n\
         \n\
         Options:\n\
           --from-obs               Read server+key from OBS service.json (aborts if OBS is running)\n\
           --doctor-obs             Inspect OBS service.json metadata safely (never prints key)\n\
           --rtmp-url <URL>         Direct RTMP(S) destination URL\n\
           --rtmp-url2 <URL>        Optional second output (X) as rtmp(s)://host/app/key\n\
           --plain-rtmp             Do not auto-upgrade YouTube rtmp://:1935 to rtmps://:443\n\
           --obs-config-dir <DIR>   Override OBS Studio config directory\n\
           --out <MP4>              Local preview MP4 output path (default: ./work/air_preview.mp4)\n\
           --work <DIR>             Working directory for manzai_spool, canvas.json, STOP, voices.json (default: ./work)\n\
           --scripts <DIR>          Scripts directory containing render_sub_pgm.py\n\
           --shelf-dir <DIR>        Skit shelf directory (alias: --shelf; default: <work>/shelf)\n\
           --shelf-history <PATH>   Path to persist played skit history\n\
           --duration-sec <SEC>     Stop after SEC seconds (0 = unlimited; default: 20 for MP4, unlimited for RTMP)\n\
           --auto-recover-sec <SEC> Cooldown before auto-recovering from NICE_BOAT (default: 8)\n\
           --sw-encode              Force software libx264 encoder\n\
           --offline-fast           Disable real-time frame pacing for fast local MP4 rendering\n\
           -h, --help               Show this help message"
    );
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn extract_json_u64_field(line: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{}\":", key);
    let idx = line.find(&pat)? + pat.len();
    let rest = line[idx..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse::<u64>().ok()
}

fn write_state_json(
    work_dir: &Path,
    state: AirState,
    scene_id: &str,
    speaker: &str,
    subtitle: &str,
    note: &str,
) {
    let body = format!(
        "{{\"state\":\"{}\",\"scene_id\":\"{}\",\"speaker\":\"{}\",\"subtitle\":\"{}\",\"note\":\"{}\"}}\n",
        state.as_str(),
        json_escape(scene_id),
        json_escape(speaker),
        json_escape(subtitle),
        json_escape(note)
    );
    let _ = fs::write(work_dir.join("state.json"), body);
}

fn format_scene_id(seq: u64) -> String {
    format!("sc_{:06}", seq)
}

fn load_last_scene_seq(work_dir: &Path) -> u64 {
    let lines = read_jsonl_tail_with_backup(&work_dir.join("air_log.jsonl"), 32 * 1024);
    let mut max_seq = 0u64;
    let mut line_count = 0u64;
    for line in &lines {
        line_count += 1;
        if let Some(seq) = extract_json_u64_field(line, "scene_seq") {
            if seq > max_seq {
                max_seq = seq;
            }
        }
    }
    max_seq.max(line_count)
}

#[allow(clippy::too_many_arguments)]
fn append_air_log(
    work_dir: &Path,
    scene_seq: u64,
    aired_ts_ms: u64,
    source: &str,
    state: AirState,
    speaker: &str,
    subtitle: &str,
    topic: &str,
    beep_labels: &[&str],
    motion_pct: f32,
) -> String {
    let now_ms_val = if aired_ts_ms > 0 {
        aired_ts_ms
    } else {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    };
    let ts = now_ms_val / 1000;
    let scene_id = format_scene_id(scene_seq);
    let bw_json: Vec<String> = beep_labels
        .iter()
        .map(|w| format!("\"{}\"", json_escape(w)))
        .collect();
    let line = format!(
        "{{\"ts\":{},\"ts_ms\":{},\"scene_seq\":{},\"scene_id\":\"{}\",\"source\":\"{}\",\"state\":\"{}\",\"speaker\":\"{}\",\"subtitle\":\"{}\",\"topic\":\"{}\",\"beep_words\":[{}],\"motion_pct\":{:.1}}}\n",
        ts,
        now_ms_val,
        scene_seq,
        json_escape(&scene_id),
        json_escape(source),
        state.as_str(),
        json_escape(speaker),
        json_escape(subtitle),
        json_escape(topic),
        bw_json.join(","),
        motion_pct
    );
    let path = work_dir.join("air_log.jsonl");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
    let _ = cap_jsonl_keep_tail(&path, AIR_LOG_MAX_BYTES, AIR_LOG_KEEP_BYTES);
    scene_id
}

fn push_sub_model(cmd: &mut Command, speaker: &str, model: &str) {
    let m = model.trim();
    if matches!(speaker, "Mac" | "PC") && !m.is_empty() {
        cmd.arg("--model").arg(m);
    }
}

fn render_static_subtitle(
    scripts_dir: &Path,
    work_dir: &Path,
    speaker: &str,
    subtitle: &str,
    state: AirState,
    sub_model: &str,
) -> Option<Arc<SubtitleOverlay>> {
    let script = scripts_dir.join("render_sub_pgm.py");
    if !script.is_file() {
        return None;
    }
    let ppm_path = work_dir.join("tmp_sub.ppm");
    let _ = fs::remove_file(&ppm_path);
    let mut cmd = Command::new("python3");
    cmd.arg(&script)
        .args([speaker, subtitle, state.as_str()])
        .arg(&ppm_path);
    push_sub_model(&mut cmd, speaker, sub_model);
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        return None;
    }
    fs::read(&ppm_path)
        .ok()
        .and_then(|b| SubtitleOverlay::from_pnm_bytes(&b))
        .map(Arc::new)
}

#[allow(clippy::too_many_arguments)]
fn synth_utterance(
    air_id: u64,
    scripts_dir: &Path,
    work_dir: &Path,
    voices: &VoiceBank,
    state: AirState,
    speaker: &str,
    subtitle: &str,
    spoken_kana: &str,
    beep_readings: &[&str],
    voice_override: Option<VoiceOverride>,
    sub_model: &str,
) -> Result<Utterance, String> {
    let mut opts = voices.options_for(speaker);
    if let Some(v) = voice_override {
        apply_voice_override(&mut opts, v.rate, v.hz_scale, v.breath_scale);
    }
    let timed = synth_utterance_timed(spoken_kana, &opts, beep_readings)?;
    let sr = timed.sr;
    let mut samples = timed.pcm;
    if state == AirState::Beep {
        if timed.beep_ranges.is_empty() {
            return Err("beep_splice_miss".into());
        }
        for (s_ms, e_ms) in timed.beep_ranges {
            if splice_beep_samples(&mut samples, sr, s_ms, e_ms, 1000.0, 0.38) == 0 {
                return Err("beep_splice_zero".into());
            }
        }
    }
    let overlay = render_static_subtitle(scripts_dir, work_dir, speaker, subtitle, state, sub_model);
    Ok(Utterance {
        air_id,
        state,
        speaker: speaker.to_string(),
        samples,
        overlay,
        flash: Vec::new(),
        post_pad_frames: 6,
        mouth: Arc::new(timed.mouth),
    })
}

fn drain_and_record_aired(
    engine: &AirEngine,
    in_flight_logs: &mut HashMap<u64, InFlightLog>,
    scene_seq: &mut u64,
    manzai_gate: &ManzaiGate,
    work_dir: &Path,
) {
    for (aired_id, aired_ts_ms, motion_pct) in engine.drain_aired() {
        if let Some(item) = in_flight_logs.remove(&aired_id) {
            *scene_seq = scene_seq.saturating_add(1);
            if item.manzai_seq > 0 {
                let dur_ms = item.samples_len as u64 * 1000 / SAMPLE_RATE as u64;
                manzai_gate.ack(item.manzai_seq, "aired", "", aired_ts_ms, dur_ms);
            }
            let sid = append_air_log(
                work_dir,
                *scene_seq,
                aired_ts_ms,
                item.src_tag,
                item.state,
                &item.speaker,
                &item.subtitle,
                &item.topic,
                &item.beep_labels,
                motion_pct,
            );
            write_state_json(
                work_dir,
                item.state,
                &sid,
                &item.speaker,
                &item.subtitle,
                "on_air",
            );
        }
    }
}

fn load_shelf(shelf_dirs: &[PathBuf], history: Option<&Path>) -> Option<SkitShelf> {
    let sh = SkitShelf::load_dirs(shelf_dirs).ok()?;
    Some(match history {
        Some(hp) => sh.with_history_file(hp.to_path_buf()),
        None => sh,
    })
}

fn main() {
    let raw = match parse_raw_args(std::env::args().skip(1)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[mini_bunshinkyoku] {}", e);
            process::exit(2);
        }
    };
    let repo_dir = resolve_repo_dir();
    let cfg = match build_action(raw, repo_dir) {
        Ok(CliAction::Help) => {
            print_usage();
            process::exit(0);
        }
        Ok(CliAction::DoctorObs {
            obs_config_dir,
            plain_rtmp,
        }) => {
            process::exit(run_doctor_obs(obs_config_dir.as_deref(), plain_rtmp));
        }
        Ok(CliAction::Run(cfg)) => cfg,
        Err(e) => {
            eprintln!("[mini_bunshinkyoku] {}", e);
            process::exit(2);
        }
    };

    let _ = fs::create_dir_all(&cfg.work_dir);
    let mut scene_seq = load_last_scene_seq(&cfg.work_dir);
    mini_bunshinkyoku::roles::set_mouth_split_off_file(cfg.work_dir.join("mouth_split.off"));

    let canvas_path = cfg.work_dir.join("canvas.json");
    let mut engine = match AirEngine::spawn_with_canvas(
        cfg.target.clone(),
        cfg.sw_encode,
        cfg.realtime,
        Some(canvas_path),
    ) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("[mini_bunshinkyoku] air engine spawn failed: {}", e);
            process::exit(1);
        }
    };

    let shelf_dirs: Vec<PathBuf> = if cfg.shelf_dir_explicit {
        vec![cfg.shelf_dir.clone()]
    } else {
        vec![cfg.shelf_dir.clone(), cfg.repo_dir.join("work/shelf")]
    };
    let mut shelf = load_shelf(&shelf_dirs, cfg.shelf_history.as_deref());
    let mut manzai_gate = ManzaiGate::new(&cfg.work_dir);

    let mut pending: VecDeque<PendingLine> = VecDeque::new();
    let mut in_flight_logs: HashMap<u64, InFlightLog> = HashMap::new();
    let mut next_air_id = 1u64;
    let started = Instant::now();
    let cooldown = Duration::from_secs(cfg.auto_recover_sec.max(2));
    let mut ffmpeg_failed = false;

    write_state_json(&cfg.work_dir, AirState::Live, "", "", "", "started");

    loop {
        // 1. Drain aired utterances and emit manzai_ack / air_log / state.json
        drain_and_record_aired(
            &engine,
            &mut in_flight_logs,
            &mut scene_seq,
            &manzai_gate,
            &cfg.work_dir,
        );

        // 2. Duration and ffmpeg health checks
        if let Some(limit_sec) = cfg.duration_sec {
            if started.elapsed().as_secs() >= limit_sec {
                break;
            }
        }
        if !engine.is_ffmpeg_alive() {
            eprintln!("[mini_bunshinkyoku] ffmpeg exited; shutting down.");
            ffmpeg_failed = true;
            break;
        }

        // 3. Manual <work>/STOP and auto-recover
        let stop_active =
            cfg.work_dir.join("STOP").exists() || cfg.repo_dir.join("work/STOP").exists();
        let (mode, reason) = engine.current_mode();
        if stop_active {
            if mode != AirState::NiceBoat || reason.as_deref() != Some("manual_stop_file") {
                manzai_gate.ack_cleared_for_nice_boat(
                    pending
                        .iter()
                        .map(|p| p.manzai_seq)
                        .chain(in_flight_logs.values().map(|i| i.manzai_seq)),
                    "manual_stop_file",
                );
                pending.clear();
                in_flight_logs.clear();
                engine.trigger_nice_boat("manual_stop_file");
                write_state_json(
                    &cfg.work_dir,
                    AirState::NiceBoat,
                    "",
                    "",
                    "",
                    "manual_stop_file",
                );
            }
        } else if engine.recover_if_reason("manual_stop_file") {
            write_state_json(
                &cfg.work_dir,
                AirState::Live,
                "",
                "",
                "",
                "resumed_after_stop",
            );
        } else if let Some(prev_reason) = engine.recover_after_cooldown(cooldown) {
            eprintln!(
                "[mini_bunshinkyoku] auto-recovered from NICE_BOAT ({})",
                prev_reason
            );
            write_state_json(&cfg.work_dir, AirState::Live, "", "", "", "auto_recovered");
        }

        // 4. Source selection -> fuse -> kuda + audio -> render_sub_pgm -> AirEngine
        if engine.current_mode().0 != AirState::NiceBoat && engine.queued_len() < 1 {
            let now = Instant::now();
            // Step A: manzai_spool
            if pending.is_empty() {
                if let Some(ml) = manzai_gate.take_next(now) {
                    let per_line = if manzai_gate.voice_map_on(now) {
                        ml.voice
                    } else {
                        None
                    };
                    let voice = with_talk_speed(per_line, manzai_gate.talk_speed());
                    pending.push_back(PendingLine {
                        speaker: ml.speaker,
                        raw_text: ml.text,
                        src_tag: ml.kind.src_tag(),
                        topic: ml.topic,
                        manzai_seq: ml.seq,
                        manzai_model: ml.model,
                        voice,
                    });
                }
            }

            // Step B: shelf fallback when spool is idle and not holding
            if pending.is_empty() && !manzai_gate.holding(now) {
                if let Some(ref mut sh) = shelf {
                    sh.refresh_new_files();
                    if let Some(skit) = sh.next_skit() {
                        let topic = skit.id.clone();
                        for (speaker, raw_text) in skit.lines {
                            pending.push_back(PendingLine {
                                speaker,
                                raw_text,
                                src_tag: "shelf",
                                topic: topic.clone(),
                                manzai_seq: 0,
                                manzai_model: String::new(),
                                voice: None,
                            });
                        }
                    }
                } else {
                    shelf = load_shelf(&shelf_dirs, cfg.shelf_history.as_deref());
                }
            }

            // Step C: fuse -> kuda -> audio -> subtitle -> enqueue
            if let Some(line) = pending.pop_front() {
                match inspect_event(&line.speaker, &line.raw_text, InputSource::Skit) {
                    GateOutcome::SilentDrop { reason } => {
                        eprintln!("[fuse] silent drop ({}): {}", reason, line.raw_text);
                        if line.manzai_seq > 0 {
                            manzai_gate.ack(line.manzai_seq, "dropped", &reason, 0, 0);
                        }
                    }
                    GateOutcome::TriggerNiceBoat { reason } => {
                        eprintln!("[fuse] NICE_BOAT triggered ({})", reason);
                        manzai_gate.ack_cleared_for_nice_boat(
                            std::iter::once(line.manzai_seq)
                                .chain(pending.iter().map(|p| p.manzai_seq))
                                .chain(in_flight_logs.values().map(|i| i.manzai_seq)),
                            &reason,
                        );
                        pending.clear();
                        in_flight_logs.clear();
                        engine.trigger_nice_boat(&reason);
                        scene_seq = scene_seq.saturating_add(1);
                        let sid = append_air_log(
                            &cfg.work_dir,
                            scene_seq,
                            0,
                            line.src_tag,
                            AirState::NiceBoat,
                            "",
                            &reason,
                            &line.topic,
                            &[],
                            engine.last_motion_pct(),
                        );
                        write_state_json(
                            &cfg.work_dir,
                            AirState::NiceBoat,
                            &sid,
                            "",
                            "",
                            &reason,
                        );
                    }
                    GateOutcome::Speak {
                        state,
                        speaker,
                        subtitle,
                        spoken_kana,
                        beep_readings,
                        beep_labels,
                    } => {
                        let voices = VoiceBank::load_layered(&[
                            &cfg.repo_dir.join("work/voices.json.example"),
                            &cfg.repo_dir.join("work/voices.json"),
                            &cfg.work_dir.join("voices.json"),
                        ]);
                        let air_id = next_air_id;
                        next_air_id = next_air_id.saturating_add(1);
                        match synth_utterance(
                            air_id,
                            &cfg.scripts_dir,
                            &cfg.work_dir,
                            &voices,
                            state,
                            &speaker,
                            &subtitle,
                            &spoken_kana,
                            &beep_readings,
                            line.voice,
                            &line.manzai_model,
                        ) {
                            Ok(utt) => {
                                let samples_len = utt.samples.len();
                                if line.manzai_seq > 0 {
                                    let dur_ms =
                                        samples_len as u64 * 1000 / SAMPLE_RATE as u64;
                                    manzai_gate.ack(
                                        line.manzai_seq,
                                        "queued",
                                        "",
                                        0,
                                        dur_ms,
                                    );
                                }
                                in_flight_logs.insert(
                                    air_id,
                                    InFlightLog {
                                        src_tag: line.src_tag,
                                        state,
                                        speaker,
                                        subtitle,
                                        topic: line.topic,
                                        manzai_seq: line.manzai_seq,
                                        samples_len,
                                        beep_labels,
                                    },
                                );
                                engine.enqueue(utt);
                            }
                            Err(err) => {
                                eprintln!(
                                    "[fuse] skipped unpronounceable/beep-miss line ({}): {}",
                                    err, subtitle
                                );
                                if line.manzai_seq > 0 {
                                    manzai_gate.ack(
                                        line.manzai_seq,
                                        "dropped",
                                        &format!("tts:{}", err),
                                        0,
                                        0,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        thread::sleep(Duration::from_millis(if cfg.realtime { 25 } else { 4 }));
    }

    // 5. Final drain and clean shutdown
    drain_and_record_aired(
        &engine,
        &mut in_flight_logs,
        &mut scene_seq,
        &manzai_gate,
        &cfg.work_dir,
    );
    engine.shutdown();
    if ffmpeg_failed {
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mini_main_test_{}_{}_{}",
            tag,
            std::process::id(),
            seq
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn cli_parses_all_required_flags_and_defaults() {
        let def = parse_raw_args(Vec::<String>::new()).expect("default args");
        assert_eq!(def.out_mp4, PathBuf::from("./work/air_preview.mp4"));
        assert_eq!(def.work_dir, PathBuf::from("./work"));
        assert_eq!(def.explicit_duration, None);
        assert!(def.realtime);
        assert!(!def.sw_encode);
        assert_eq!(def.auto_recover_sec, 8);
        assert!(!def.from_obs);
        assert!(!def.doctor_obs);
        assert!(!def.plain_rtmp);

        let full = parse_raw_args(s(&[
            "--out",
            "/tmp/a.mp4",
            "--work",
            "/tmp/w",
            "--duration-sec",
            "0",
            "--offline-fast",
            "--sw-encode",
            "--scripts",
            "/tmp/sc",
            "--shelf-dir",
            "/tmp/sh",
            "--shelf-history",
            "/tmp/hist.txt",
            "--auto-recover-sec",
            "15",
            "--plain-rtmp",
            "--obs-config-dir",
            "/tmp/obs",
            "--rtmp-url",
            "rtmp://a.example.com/live/k1",
            "--rtmp-url2",
            "rtmps://b.example.com/live/k2",
        ]))
        .expect("full args");
        assert_eq!(full.out_mp4, PathBuf::from("/tmp/a.mp4"));
        assert_eq!(full.work_dir, PathBuf::from("/tmp/w"));
        assert_eq!(full.explicit_duration, Some(0));
        assert!(!full.realtime);
        assert!(full.sw_encode);
        assert_eq!(full.scripts_dir, Some(PathBuf::from("/tmp/sc")));
        assert_eq!(full.shelf_dir, Some(PathBuf::from("/tmp/sh")));
        assert_eq!(full.shelf_history, Some(PathBuf::from("/tmp/hist.txt")));
        assert_eq!(full.auto_recover_sec, 15);
        assert!(full.plain_rtmp);
        assert_eq!(full.obs_config_dir, Some(PathBuf::from("/tmp/obs")));
        assert_eq!(
            full.rtmp_url.as_deref(),
            Some("rtmp://a.example.com/live/k1")
        );
        assert_eq!(
            full.rtmp_url2.as_deref(),
            Some("rtmps://b.example.com/live/k2")
        );

        let alias = parse_raw_args(s(&["--shelf", "/tmp/sh2"])).expect("--shelf alias");
        assert_eq!(alias.shelf_dir, Some(PathBuf::from("/tmp/sh2")));

        let help = parse_raw_args(s(&["-h"])).expect("-h");
        assert!(help.help);
        let help2 = parse_raw_args(s(&["--help"])).expect("--help");
        assert!(help2.help);

        let err = parse_raw_args(s(&["--bogus"])).unwrap_err();
        assert_eq!(err, "unknown_option: --bogus");

        // Verify duration_sec=0 resolves to None for LocalMp4
        let raw_zero = parse_raw_args(s(&["--duration-sec", "0"])).unwrap();
        match build_action(raw_zero, PathBuf::from(".")).unwrap() {
            CliAction::Run(cfg) => assert_eq!(cfg.duration_sec, None),
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn cli_doctor_obs_flag_produces_doctor_action() {
        let raw = parse_raw_args(s(&[
            "--doctor-obs",
            "--plain-rtmp",
            "--obs-config-dir",
            "/tmp/obs",
        ]))
        .expect("doctor args");
        match build_action(raw, PathBuf::from(".")).expect("doctor action") {
            CliAction::DoctorObs {
                obs_config_dir,
                plain_rtmp,
            } => {
                assert_eq!(obs_config_dir, Some(PathBuf::from("/tmp/obs")));
                assert!(plain_rtmp);
            }
            _ => panic!("expected DoctorObs"),
        }
    }

    #[test]
    fn air_target_with_extra_selects_single_or_tee() {
        let primary = RtmpEndpoint::from_full_url("rtmps://yt.example.com/live2/yt_key").unwrap();
        let svc_x = RtmpEndpoint::from_full_url("rtmps://svc-x.example.com/live/svc_key").unwrap();

        match air_target_with_extra(primary.clone(), None, None) {
            AirTarget::ZeroKeyRtmp(ep) => assert_eq!(ep.host, "yt.example.com"),
            _ => panic!("expected single ZeroKeyRtmp"),
        }

        match air_target_with_extra(primary.clone(), Some(svc_x.clone()), None) {
            AirTarget::ZeroKeyRtmpTee { extra, .. } => assert_eq!(extra.host, "svc-x.example.com"),
            _ => panic!("expected tee with service extra"),
        }

        match air_target_with_extra(
            primary.clone(),
            Some(svc_x),
            Some("rtmps://x.example.com/live/cli_key"),
        ) {
            AirTarget::ZeroKeyRtmpTee { extra, .. } => assert_eq!(extra.host, "x.example.com"),
            _ => panic!("expected tee with CLI extra winning"),
        }

        match air_target_with_extra(primary, None, Some("not-a-valid-url")) {
            AirTarget::ZeroKeyRtmp(ep) => assert_eq!(ep.host, "yt.example.com"),
            _ => panic!("expected fallback to single ZeroKeyRtmp on invalid --rtmp-url2"),
        }
    }

    #[test]
    fn air_log_writes_and_rotates_past_512kb_preserving_scene_seq() {
        let dir = temp_dir("air_log_rot");
        let log_path = dir.join("air_log.jsonl");
        let mut seed = String::new();
        for seq in 1..=7843u64 {
            seed.push_str(&format!(
                "{{\"ts\":1,\"ts_ms\":1000,\"scene_seq\":{},\"scene_id\":\"sc_{:06}\",\"source\":\"shelf\",\"state\":\"LIVE\",\"speaker\":\"Mac\",\"subtitle\":\"seed_payload_padding_0123456789\"}}\n",
                seq, seq
            ));
        }
        assert!(seed.len() as u64 > AIR_LOG_MAX_BYTES);
        fs::write(&log_path, &seed).unwrap();

        let sid = append_air_log(
            &dir,
            7844,
            1_700_000_000_000,
            "manzai_llm",
            AirState::Live,
            "Mac",
            "テスト",
            "demo",
            &[],
            12.3,
        );
        assert_eq!(sid, "sc_007844");
        let sz = fs::metadata(&log_path).unwrap().len();
        assert!(
            sz <= AIR_LOG_KEEP_BYTES + 1024,
            "expected rotated size <= {}, got {}",
            AIR_LOG_KEEP_BYTES + 1024,
            sz
        );
        assert!(dir.join("air_log.jsonl.1").is_file());
        assert_eq!(load_last_scene_seq(&dir), 7844);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fuse_kuda_audio_pipeline_handles_live_beep_drop_and_nice_boat() {
        let work = temp_dir("pipeline");
        let missing_scripts = work.join("no_scripts");
        let voices = VoiceBank::default();

        // Clean LIVE line
        match inspect_event(
            "ぬくみ",
            "テスト放送はじまるよ！｜てすとほうそうはじまるよ！",
            InputSource::Skit,
        ) {
            GateOutcome::Speak {
                state,
                speaker,
                subtitle,
                spoken_kana,
                beep_readings,
                ..
            } => {
                assert_eq!(state, AirState::Live);
                let utt = synth_utterance(
                    1,
                    &missing_scripts,
                    &work,
                    &voices,
                    state,
                    &speaker,
                    &subtitle,
                    &spoken_kana,
                    &beep_readings,
                    None,
                    "",
                )
                .expect("live synth");
                assert_eq!(utt.state, AirState::Live);
                assert!(!utt.samples.is_empty());
                assert!(!utt.mouth.is_empty());
                assert!(utt.overlay.is_none());
            }
            other => panic!("expected Live Speak, got {:?}", other),
        }

        // BEEP line
        match inspect_event(
            "ロボアンカ",
            "バグの落とし前つけるのだ！｜ばぐのおとしまえつけるのだ！",
            InputSource::Skit,
        ) {
            GateOutcome::Speak {
                state,
                speaker,
                subtitle,
                spoken_kana,
                beep_readings,
                ..
            } => {
                assert_eq!(state, AirState::Beep);
                let utt = synth_utterance(
                    2,
                    &missing_scripts,
                    &work,
                    &voices,
                    state,
                    &speaker,
                    &subtitle,
                    &spoken_kana,
                    &beep_readings,
                    None,
                    "",
                )
                .expect("beep synth");
                assert_eq!(utt.state, AirState::Beep);
                assert!(!utt.samples.is_empty());
            }
            other => panic!("expected Beep Speak, got {:?}", other),
        }

        // Hard-banned line -> NICE_BOAT
        match inspect_event(
            "ぬくみ",
            "首を絞める展開なのだ｜くびをしめるてんかいなのだ",
            InputSource::Skit,
        ) {
            GateOutcome::TriggerNiceBoat { .. } => {}
            other => panic!("expected TriggerNiceBoat, got {:?}", other),
        }

        // Empty line -> SilentDrop
        match inspect_event("ぬくみ", "   ", InputSource::Skit) {
            GateOutcome::SilentDrop { .. } => {}
            other => panic!("expected SilentDrop, got {:?}", other),
        }

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn render_static_subtitle_degrades_gracefully_and_ignores_stale_ppm() {
        let work = temp_dir("sub_stale");
        let ppm_path = work.join("tmp_sub.ppm");
        let mut stale_ppm = b"P6\n1 1\n255\n".to_vec();
        stale_ppm.extend_from_slice(&[255, 255, 255]);
        fs::write(&ppm_path, &stale_ppm).unwrap();

        // Missing scripts_dir -> None
        let missing = work.join("no_such_scripts");
        assert!(
            render_static_subtitle(&missing, &work, "Mac", "テスト", AirState::Live, "").is_none()
        );

        // Failing render_sub_pgm.py -> removes stale tmp_sub.ppm and returns None
        let scripts = work.join("scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::write(
            scripts.join("render_sub_pgm.py"),
            "import sys\nsys.exit(1)\n",
        )
        .unwrap();
        assert!(
            render_static_subtitle(&scripts, &work, "Mac", "テスト", AirState::Live, "").is_none()
        );
        assert!(!ppm_path.exists(), "stale tmp_sub.ppm must be removed");

        let _ = fs::remove_dir_all(&work);
    }
}
