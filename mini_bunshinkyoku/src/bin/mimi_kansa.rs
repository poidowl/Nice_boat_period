//! Standalone compact ear auditor (`耳の監査係` — `mimi_kansa`).
//!
//! Runs in a fault-isolated child process outside `mini_bunshinkyoku`'s 30fps RTMPS loop:
//! 1. **Deterministic Phoneme & Waveform-Mora Audit (<1 ms, 0 MB)**:
//!    - Catches unconverted CJK kanji or ASCII digits/units left in `spoken_kana` (which `kuda`
//!      silently skips or mispronounces).
//!    - Catches pause-delimiter splits inside numeric/symbol tokens (e.g. `0.01` -> `ぜろ.いち`
//!      inserting a sentence `Pau` instead of `てん`, or `1/2` / `3:15` pause splits).
//!    - Verifies actual 24 kHz WAV acoustic energy (`voiced_ms`, `rms_dbfs`, `peak_dbfs`) against
//!      expected mora count to detect silent dropouts, severe truncation, or clipping.
//! 2. **Compact On-Device ASR Round-Trip (`Speech.framework` `SFSpeechRecognizer` `ja-JP` on M1 Mac)**:
//!    - Zero extra model downloads or Python dependencies; compiles a ~40 KB native Objective-C
//!      helper (`Speech.framework` + `CoreFoundation` Hiragana normalizer + embedded Info.plist)
//!      once into `<spool>/mimi_sfspeech_<hash>` and transcribes aired WAVs asynchronously.
//!    - Also supports custom `MIMI_ASR_CMD` override (e.g. `whisper-cli`).
//!    - Cross-checks decimal/number survival (`てん` in `heard_kana`) and Hiragana CER.

use std::collections::HashSet;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mini_bunshinkyoku::audio::decode_wav_mono16;
use mini_bunshinkyoku::factcheck::{
    contains_claim_number, has_unfilled_placeholder, infer_fact_status_from_subtitle,
    strip_factcheck_note, FactStatus,
};
use mini_bunshinkyoku::jsonl_io::{cap_jsonl_keep_tail, read_jsonl_tail_with_backup};
use mini_bunshinkyoku::kanji_kana::{contains_kanji, to_spoken_hiragana};

const MIMI_LOG_MAX_BYTES: u64 = 256 * 1024;
const MIMI_LOG_KEEP_BYTES: u64 = 128 * 1024;

#[derive(Clone, Debug)]
enum AsrBackend<'a> {
    LiveAuto,
    Disabled,
    #[cfg(test)]
    MockText(&'a str),
    #[cfg(not(test))]
    #[allow(dead_code)]
    Unused(&'a ()),
}

#[derive(Clone, Debug, Default)]
struct SpoolSlot {
    scene_seq: u64,
    scene_id: String,
    aired_ts_ms: u64,
    source: String,
    state: String,
    speaker: String,
    subtitle: String,
    spoken_kana: String,
    fact_status: String,
    measured_ts: u64,
    wav_file: String,
}

#[derive(Clone, Debug, Default)]
struct WaveMetrics {
    dur_ms: u32,
    voiced_ms: u32,
    rms_dbfs: f32,
    clipped_pct: f32,
}

#[derive(Clone, Debug)]
struct AuditReport {
    audited_ts_ms: u64,
    scene_seq: u64,
    scene_id: String,
    source: String,
    state: String,
    speaker: String,
    subtitle: String,
    spoken_kana: String,
    fact_status: String,
    measured_ts: u64,
    verdict: &'static str, // "ok" | "fault" | "skip"
    faults: Vec<String>,
    asr_warnings: Vec<String>,
    expected_moras: usize,
    dur_ms: u32,
    voiced_ms: u32,
    rms_dbfs: f32,
    asr_mode: String,
    heard_text: String,
    heard_kana: String,
    cer_pct: i32, // -1 when ASR did not run / empty
}

include!("../ear_helpers.rs");

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn extract_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":", key);
    let idx = line.find(&needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_u64(line: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{}\":", key);
    let idx = line.find(&needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u64>().ok()
    }
}

fn count_expected_moras(spoken_kana: &str) -> usize {
    let mut count = 0usize;
    for c in spoken_kana.chars() {
        let is_small = matches!(
            c,
            'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'ゃ' | 'ゅ' | 'ょ' | 'ゎ'
                | 'ァ' | 'ィ' | 'ゥ' | 'ェ' | 'ォ' | 'ャ' | 'ュ' | 'ョ' | 'ヮ'
        );
        if is_small {
            continue;
        }
        if ('\u{3041}'..='\u{3096}').contains(&c)
            || ('\u{30A1}'..='\u{30FA}').contains(&c)
            || c == 'ー'
        {
            count += 1;
        }
    }
    count
}

fn normalize_kana_for_cer(s: &str) -> Vec<char> {
    let hira = to_spoken_hiragana(s);
    hira.chars()
        .filter(|&c| ('\u{3041}'..='\u{3096}').contains(&c) || c == 'ー')
        .collect()
}

fn hiragana_cer(expected: &[char], heard: &[char]) -> f32 {
    if expected.is_empty() {
        return if heard.is_empty() { 0.0 } else { 1.0 };
    }
    if heard.is_empty() {
        return 1.0;
    }
    let m = expected.len();
    let n = heard.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(expected[i - 1] != heard[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    (prev[n] as f32) / (m as f32)
}

fn has_subtitle_decimal(subtitle: &str) -> bool {
    let chars: Vec<char> = subtitle
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();
    for i in 1..chars.len().saturating_sub(1) {
        if matches!(chars[i], '.' | '．')
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            return true;
        }
    }
    false
}

fn detect_phoneme_faults(subtitle: &str, spoken_kana: &str) -> Vec<String> {
    let mut faults = Vec::new();
    let main_sub = strip_factcheck_note(subtitle);
    if has_unfilled_placeholder(main_sub) || has_unfilled_placeholder(spoken_kana) {
        faults.push("unfilled_placeholder_leak".to_string());
    }
    if contains_kanji(spoken_kana) {
        faults.push("unconverted_kanji".to_string());
    }
    let has_ascii_digit = spoken_kana.chars().any(|c| c.is_ascii_digit());
    let has_ascii_alpha = {
        let sk_chars: Vec<char> = spoken_kana.chars().collect();
        let mut found = false;
        for idx in 0..sk_chars.len() {
            let c = sk_chars[idx];
            if c.is_ascii_alphabetic() {
                // Allow trailing net-slang lowercase `w` right after hiragana (e.g. `ひゃくw`),
                // flag any uppercase unit (`W`, `V`, `A`) or multi-letter English word!
                let next_alpha = sk_chars.get(idx + 1).map_or(false, |n| n.is_ascii_alphabetic());
                let prev_alpha = idx > 0 && sk_chars[idx - 1].is_ascii_alphabetic();
                if c != 'w' || next_alpha || prev_alpha {
                    found = true;
                    break;
                }
            }
        }
        found
    };
    if has_ascii_digit || has_ascii_alpha {
        faults.push("unconverted_ascii".to_string());
    }

    // Check if main subtitle had `<digit><sep><digit>` (decimal, ratio `1/2`, time `3:15`) and
    // `spoken_kana` still kept a pause/separator character inside the reading!
    let sub_norm: Vec<char> = main_sub
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();
    let mut sub_seps = Vec::new();
    for i in 1..sub_norm.len().saturating_sub(1) {
        if matches!(sub_norm[i], '.' | '．' | '/' | ':')
            && sub_norm[i - 1].is_ascii_digit()
            && sub_norm[i + 1].is_ascii_digit()
        {
            sub_seps.push(sub_norm[i]);
        }
    }
    if !sub_seps.is_empty() {
        let kana_chars: Vec<char> = spoken_kana.chars().collect();
        for i in 1..kana_chars.len().saturating_sub(1) {
            if matches!(kana_chars[i], '.' | '．' | '/' | ':') {
                let prev_k = ('\u{3041}'..='\u{3096}').contains(&kana_chars[i - 1]);
                let next_k = ('\u{3041}'..='\u{3096}').contains(&kana_chars[i + 1]);
                if prev_k && next_k {
                    faults.push("numeric_pause_split".to_string());
                    break;
                }
            }
        }
    }
    if has_subtitle_decimal(main_sub) && !spoken_kana.contains("てん") {
        faults.push("kana_decimal_missing".to_string());
    }
    faults
}

fn analyze_wav(wav_path: &Path) -> Result<WaveMetrics, String> {
    let bytes = fs::read(wav_path).map_err(|e| format!("wav_read_err:{}", e))?;
    let (sr, samples) = decode_wav_mono16(&bytes).map_err(String::from)?;
    if samples.is_empty() || sr == 0 {
        return Ok(WaveMetrics {
            dur_ms: 0,
            voiced_ms: 0,
            rms_dbfs: -96.0,
            clipped_pct: 0.0,
        });
    }
    let dur_ms = ((samples.len() as u64) * 1000 / (sr as u64)) as u32;
    let mut sum_sq = 0.0f64;
    let mut clipped = 0usize;
    for &s in &samples {
        let a = (s as i32).abs();
        if a >= 32_700 {
            clipped += 1;
        }
        let norm = (s as f64) / 32768.0;
        sum_sq += norm * norm;
    }
    let rms = (sum_sq / (samples.len() as f64)).sqrt();
    let rms_dbfs = if rms > 1e-5 {
        (20.0 * rms.log10()) as f32
    } else {
        -96.0
    };

    let win = ((sr as usize) * 20 / 1000).max(1); // 20ms frame
    let mut voiced_frames = 0u32;
    for chunk in samples.chunks(win) {
        let mut c_sq = 0.0f64;
        for &s in chunk {
            let v = s as f64;
            c_sq += v * v;
        }
        let c_rms = (c_sq / (chunk.len() as f64)).sqrt();
        if c_rms >= 180.0 {
            voiced_frames += 1;
        }
    }
    let voiced_ms = voiced_frames * 20;
    let clipped_pct = (clipped as f32) * 100.0 / (samples.len() as f32);

    Ok(WaveMetrics {
        dur_ms,
        voiced_ms,
        rms_dbfs,
        clipped_pct,
    })
}

fn parse_speech_helper_output(out: &str) -> (String, String, String) {
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("STATUS\t") {
            let parts: Vec<&str> = rest.splitn(3, '\t').collect();
            let st = parts.first().copied().unwrap_or("err").trim();
            let txt = parts.get(1).copied().unwrap_or("").trim();
            let kana = parts.get(2).copied().unwrap_or("").trim();
            let resolved_kana = if !kana.is_empty() {
                to_spoken_hiragana(kana)
            } else if !txt.is_empty() {
                to_spoken_hiragana(txt)
            } else {
                String::new()
            };
            let mode = if st.contains(':') {
                st.to_string()
            } else {
                format!("sfspeech:{}", st)
            };
            return (mode, txt.to_string(), resolved_kana);
        }
    }
    ("speech:parse_err".into(), String::new(), String::new())
}

fn run_compact_asr(spool_dir: &Path, wav_path: &Path, backend: &AsrBackend<'_>) -> (String, String, String) {
    match backend {
        AsrBackend::Disabled => {
            return ("self_test_wave_only".into(), String::new(), String::new());
        }
        #[cfg(test)]
        AsrBackend::MockText(mock) => {
            let text = mock.trim().replace(['\r', '\n', '\t'], " ");
            let hira = to_spoken_hiragana(&text);
            return ("mock_ok".into(), text, hira);
        }
        #[cfg(not(test))]
        AsrBackend::Unused(_) => {
            return ("wave_only".into(), String::new(), String::new());
        }
        AsrBackend::LiveAuto => {}
    }

    if let Ok(custom_cmd) = env::var("MIMI_ASR_CMD") {
        let trimmed = custom_cmd.trim();
        if !trimmed.is_empty() {
            let mut c = Command::new("sh");
            c.arg("-c")
                .arg(format!("{} \"$1\"", trimmed))
                .arg("--")
                .arg(wav_path);
            if let Some(raw_out) = run_command_with_timeout(c, Duration::from_millis(4500)) {
                let text = raw_out.trim().replace(['\r', '\n', '\t'], " ");
                if !text.is_empty() {
                    let hira = to_spoken_hiragana(&text);
                    return ("cmd_ok".into(), text, hira);
                }
                return ("cmd_empty".into(), String::new(), String::new());
            }
            return ("cmd_timeout".into(), String::new(), String::new());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let asset_flag = spool_dir.join("speech_asset_ready.flag");
        // 1. Prefer macOS 26+ `SpeechTranscriber` (`SpeechAnalyzer` on Apple Silicon Neural Engine;
        //    zero TCC dialog required, auto-installs `ja-JP` asset via `AssetInventory` on first run).
        if let Some(st_helper) = ensure_macos_speech_transcriber_helper(spool_dir) {
            let wait_ms = if asset_flag.is_file() { 5000 } else { 42_000 };
            let mut c = Command::new(&st_helper);
            c.arg(wav_path);
            if let Some(out) = run_command_with_timeout(c, Duration::from_millis(wait_ms)) {
                let parsed = parse_speech_helper_output(&out);
                if parsed.0.ends_with(":ok") || parsed.0.ends_with(":empty") {
                    let _ = fs::write(&asset_flag, b"1\n");
                    return parsed;
                }
                if !parsed.0.ends_with(":unsupported") {
                    return parsed;
                }
            } else {
                return ("speech_transcriber:timeout".into(), String::new(), String::new());
            }
        }

        // 2. Automatic fallback to legacy `SFSpeechRecognizer` when SDK < 26 or unsupported
        let _ = fs::write(&asset_flag, b"sfspeech_fallback\n");
        if let Some(helper) = ensure_macos_sfspeech_helper(spool_dir) {
            let flag = spool_dir.join("sfspeech_auth_asked.flag");
            let mut c = Command::new(&helper);
            c.arg(wav_path).arg(&flag);
            if let Some(out) = run_command_with_timeout(c, Duration::from_millis(5000)) {
                return parse_speech_helper_output(&out);
            }
            return ("sfspeech:timeout".into(), String::new(), String::new());
        }
        return ("sfspeech:compile_err".into(), String::new(), String::new());
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (spool_dir, wav_path);
        let _ = parse_speech_helper_output;
        ("wave_only".into(), String::new(), String::new())
    }
}

fn resolve_slot_fact_status(slot: &SpoolSlot) -> FactStatus {
    let tagged = FactStatus::from_tag(&slot.fact_status);
    if tagged != FactStatus::None {
        return tagged;
    }
    infer_fact_status_from_subtitle(&slot.subtitle)
}

fn audit_slot_with_asr(spool_dir: &Path, slot: &SpoolSlot, backend: &AsrBackend<'_>) -> AuditReport {
    let ts_ms = now_ms();
    if slot.state == "NICE_BOAT" {
        return AuditReport {
            audited_ts_ms: ts_ms,
            scene_seq: slot.scene_seq,
            scene_id: slot.scene_id.clone(),
            source: slot.source.clone(),
            state: slot.state.clone(),
            speaker: slot.speaker.clone(),
            subtitle: slot.subtitle.clone(),
            spoken_kana: slot.spoken_kana.clone(),
            fact_status: "none".into(),
            measured_ts: 0,
            verdict: "skip",
            faults: Vec::new(),
            asr_warnings: Vec::new(),
            expected_moras: 0,
            dur_ms: 0,
            voiced_ms: 0,
            rms_dbfs: -96.0,
            asr_mode: "skip".into(),
            heard_text: String::new(),
            heard_kana: String::new(),
            cer_pct: -1,
        };
    }

    let eff_fact = resolve_slot_fact_status(slot);
    let main_sub = strip_factcheck_note(&slot.subtitle);
    let mut faults = detect_phoneme_faults(&slot.subtitle, &slot.spoken_kana);
    if (slot.source == "llm" || slot.source == "comment_reply")
        && eff_fact == FactStatus::None
        && contains_claim_number(main_sub)
    {
        faults.push("unmarked_llm_number".into());
    }
    if eff_fact == FactStatus::Measured
        && slot.measured_ts == 0
        && !slot.subtitle.contains("時点の実測値です")
    {
        faults.push("missing_measured_timestamp".into());
    }

    let mut asr_warnings = Vec::new();
    let expected_moras = count_expected_moras(&slot.spoken_kana);

    let wav_path = spool_dir.join(&slot.wav_file);
    let wave = match analyze_wav(&wav_path) {
        Ok(w) => w,
        Err(e) => {
            faults.push(e);
            WaveMetrics::default()
        }
    };

    if expected_moras >= 2 && wave.voiced_ms == 0 {
        faults.push("dead_silence".into());
    } else if expected_moras >= 5 && (wave.voiced_ms as usize) < expected_moras * 25 {
        faults.push("mora_truncation".into());
    }
    if wave.clipped_pct > 8.0 {
        faults.push("audio_clipping".into());
    }

    let (asr_mode, heard_text, heard_kana) = if wave.dur_ms >= 240 && wave.voiced_ms > 0 {
        run_compact_asr(spool_dir, &wav_path, backend)
    } else {
        ("short_skip".into(), String::new(), String::new())
    };

    let mut cer_pct: i32 = -1;
    if !heard_kana.is_empty() && expected_moras >= 3 {
        let exp_vec = normalize_kana_for_cer(&slot.spoken_kana);
        let hrd_vec = normalize_kana_for_cer(&heard_kana);
        if !exp_vec.is_empty() && !hrd_vec.is_empty() {
            let cer = hiragana_cer(&exp_vec, &hrd_vec);
            cer_pct = (cer * 100.0).round().clamp(0.0, 200.0) as i32;

            // `kuda` is a synthetic formant voice (especially 95Hz robotic `ロボアンカ`), so human-trained
            // ASR (`SFSpeechRecognizer`) may mishear `てん` even when `spoken_kana` & waveform are intact.
            // Hard decimal regressions are caught deterministically by `kana_decimal_missing` / `numeric_pause_split`;
            // ASR hearing differences are recorded in `asr_warnings` without flipping `verdict` to `fault`.
            if has_subtitle_decimal(main_sub)
                && cer < 0.65
                && !heard_text.contains('.')
                && !heard_text.contains('．')
                && !heard_text.contains("点")
                && !heard_kana.contains("てん")
            {
                asr_warnings.push("asr_decimal_unheard".into());
            } else if slot.state == "LIVE"
                && expected_moras >= 8
                && cer >= 0.80
                && hrd_vec.len() * 3 < exp_vec.len()
            {
                asr_warnings.push("asr_severe_dropout".into());
            }
        }
    }

    let verdict = if faults.is_empty() { "ok" } else { "fault" };
    AuditReport {
        audited_ts_ms: ts_ms,
        scene_seq: slot.scene_seq,
        scene_id: slot.scene_id.clone(),
        source: slot.source.clone(),
        state: slot.state.clone(),
        speaker: slot.speaker.clone(),
        subtitle: slot.subtitle.clone(),
        spoken_kana: slot.spoken_kana.clone(),
        fact_status: eff_fact.as_str().to_string(),
        measured_ts: slot.measured_ts,
        verdict,
        faults,
        asr_warnings,
        expected_moras,
        dur_ms: wave.dur_ms,
        voiced_ms: wave.voiced_ms,
        rms_dbfs: wave.rms_dbfs,
        asr_mode,
        heard_text,
        heard_kana,
        cer_pct,
    }
}

fn load_audited_seqs(out_path: &Path) -> HashSet<u64> {
    let mut set = HashSet::new();
    for line in read_jsonl_tail_with_backup(out_path, MIMI_LOG_KEEP_BYTES) {
        if let Some(seq) = extract_u64(&line, "scene_seq") {
            set.insert(seq);
        }
    }
    set
}

fn load_spool_slots(spool_dir: &Path) -> Vec<SpoolSlot> {
    let mut slots = Vec::new();
    let Ok(entries) = fs::read_dir(spool_dir) else {
        return slots;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !name.starts_with("slot_") || !name.ends_with(".json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let Some(seq) = extract_u64(&raw, "scene_seq") else {
            continue;
        };
        if seq == 0 {
            continue;
        }
        slots.push(SpoolSlot {
            scene_seq: seq,
            scene_id: extract_str(&raw, "scene_id").unwrap_or_else(|| format!("sc_{:06}", seq)),
            aired_ts_ms: extract_u64(&raw, "aired_ts_ms").unwrap_or(0),
            source: extract_str(&raw, "source").unwrap_or_default(),
            state: extract_str(&raw, "state").unwrap_or_else(|| "LIVE".into()),
            speaker: extract_str(&raw, "speaker").unwrap_or_default(),
            subtitle: extract_str(&raw, "subtitle").unwrap_or_default(),
            spoken_kana: extract_str(&raw, "spoken_kana").unwrap_or_default(),
            fact_status: extract_str(&raw, "fact_status").unwrap_or_default(),
            measured_ts: extract_u64(&raw, "measured_ts").unwrap_or(0),
            wav_file: extract_str(&raw, "wav_file").unwrap_or_default(),
        });
    }
    slots.sort_by_key(|s| s.scene_seq);
    slots
}

fn append_report(out_path: &Path, rep: &AuditReport) {
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let faults_json: Vec<String> = rep
        .faults
        .iter()
        .map(|f| format!("\"{}\"", json_escape(f)))
        .collect();
    let warns_json: Vec<String> = rep
        .asr_warnings
        .iter()
        .map(|w| format!("\"{}\"", json_escape(w)))
        .collect();
    let line = format!(
        "{{\"ts\":{},\"audited_ts_ms\":{},\"scene_seq\":{},\"scene_id\":\"{}\",\"source\":\"{}\",\"state\":\"{}\",\"speaker\":\"{}\",\"fact_status\":\"{}\",\"measured_ts\":{},\"verdict\":\"{}\",\"faults\":[{}],\"asr_warnings\":[{}],\"expected_moras\":{},\"dur_ms\":{},\"voiced_ms\":{},\"rms_dbfs\":{:.1},\"asr_mode\":\"{}\",\"cer_pct\":{},\"subtitle\":\"{}\",\"spoken_kana\":\"{}\",\"heard_text\":\"{}\",\"heard_kana\":\"{}\"}}\n",
        rep.audited_ts_ms / 1000,
        rep.audited_ts_ms,
        rep.scene_seq,
        json_escape(&rep.scene_id),
        json_escape(&rep.source),
        json_escape(&rep.state),
        json_escape(&rep.speaker),
        json_escape(&rep.fact_status),
        rep.measured_ts,
        rep.verdict,
        faults_json.join(","),
        warns_json.join(","),
        rep.expected_moras,
        rep.dur_ms,
        rep.voiced_ms,
        rep.rms_dbfs,
        json_escape(&rep.asr_mode),
        rep.cer_pct,
        json_escape(&rep.subtitle),
        json_escape(&rep.spoken_kana),
        json_escape(&rep.heard_text),
        json_escape(&rep.heard_kana),
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(out_path) {
        let _ = f.write_all(line.as_bytes());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FactCounts {
    measured: usize,
    fabricated: usize,
    none: usize,
    skip: usize,
}

/// Counts audited lines by `fact_status` (`"measured"` vs `"fabricated"` vs `"none"`, plus `"skip"`)
/// across both `<out>.1` rotated backup and `<out>`, deduplicated by `scene_seq`.
fn count_fact_statuses_in_log(out_path: &Path) -> FactCounts {
    let mut counts = FactCounts::default();
    let mut seen_seqs = HashSet::new();
    let backup = PathBuf::from(format!("{}.1", out_path.display()));
    for p in [&backup, out_path] {
        let Ok(raw) = fs::read_to_string(p) else {
            continue;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(seq) = extract_u64(trimmed, "scene_seq") {
                if seq > 0 && !seen_seqs.insert(seq) {
                    continue;
                }
            }
            let verdict = extract_str(trimmed, "verdict").unwrap_or_default();
            if verdict == "skip" {
                counts.skip += 1;
                continue;
            }
            let fs_tag = extract_str(trimmed, "fact_status").unwrap_or_default();
            let status = if !fs_tag.is_empty() {
                FactStatus::from_tag(&fs_tag)
            } else {
                let sub = extract_str(trimmed, "subtitle").unwrap_or_default();
                infer_fact_status_from_subtitle(&sub)
            };
            match status {
                FactStatus::Measured => counts.measured += 1,
                FactStatus::Fabricated => counts.fabricated += 1,
                FactStatus::None => counts.none += 1,
            }
        }
    }
    counts
}

fn process_once_with_asr(spool_dir: &Path, out_path: &Path, backend: &AsrBackend<'_>) -> usize {
    let done = load_audited_seqs(out_path);
    let slots = load_spool_slots(spool_dir);
    let mut count = 0usize;
    for slot in slots {
        if done.contains(&slot.scene_seq) {
            continue;
        }
        let _ = slot.aired_ts_ms;
        let rep = audit_slot_with_asr(spool_dir, &slot, backend);
        append_report(out_path, &rep);
        count += 1;
    }
    let _ = cap_jsonl_keep_tail(out_path, MIMI_LOG_MAX_BYTES, MIMI_LOG_KEEP_BYTES);
    count
}

fn process_once(spool_dir: &Path, out_path: &Path) -> usize {
    process_once_with_asr(spool_dir, out_path, &AsrBackend::LiveAuto)
}

fn unique_test_dir(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!("{}_{}_{}_{}", prefix, std::process::id(), now_ms(), n))
}

fn run_self_test() -> Result<(), String> {
    use mini_bunshinkyoku::audio::{encode_wav_mono16, SAMPLE_RATE};
    use mini_bunshinkyoku::kuda::{default_speaker_options, synth_utterance_pcm};

    assert!(SPEECH_TRANSCRIBER_SWIFT_SRC.contains("SpeechTranscriber"));
    assert!(SPEECH_TRANSCRIBER_SWIFT_SRC.contains("SpeechAnalyzer"));
    assert!(SPEECH_TRANSCRIBER_SWIFT_SRC.contains("AssetInventory.assetInstallationRequest"));
    assert!(SFSPEECH_INFO_PLIST.contains("NSSpeechRecognitionUsageDescription"));
    assert!(SFSPEECH_OBJC_SRC.contains("SFSpeechURLRecognitionRequest"));
    let _ = fnv1a_32(SPEECH_TRANSCRIBER_SWIFT_SRC.as_bytes());
    let _ = fnv1a_32(SFSPEECH_OBJC_SRC.as_bytes());

    let parsed_st = parse_speech_helper_output("STATUS\tspeech_transcriber:ok\t0.01ワットなのだ\t\n");
    if parsed_st.0 != "speech_transcriber:ok" || !parsed_st.2.contains("ぜろてんぜろいち") {
        return Err(format!("unexpected speech_transcriber parse: {:?}", parsed_st));
    }
    let parsed = parse_speech_helper_output("STATUS\ton_device_ok\t0.01ワットなのだ\tぜろてんぜろいちわっとなのだ\n");
    if parsed.0 != "sfspeech:on_device_ok" || !parsed.2.contains("てん") {
        return Err(format!("unexpected sfspeech parse: {:?}", parsed));
    }

    let tmp = unique_test_dir("mimi_kansa_selftest");
    let _ = fs::remove_dir_all(&tmp);
    let spool = tmp.join("mimi_spool");
    fs::create_dir_all(&spool).map_err(|e| e.to_string())?;
    let out_jsonl = tmp.join("mimi_kansa.jsonl");

    // 1. Clean `c1dab06` synthesized LLM fabricated-number utterance (`0.01Wなのだ。` + fabricated note)
    let opts = default_speaker_options("ロボアンカ");
    let clean_kana = to_spoken_hiragana("0.01Wなのだ。");
    let (sr, pcm, ten_ranges) = synth_utterance_pcm(&clean_kana, &opts, &["てん"])?;
    if ten_ranges.len() != 1 || ten_ranges[0].1 <= ten_ranges[0].0 {
        return Err("kuda failed to synthesize contiguous てん span".into());
    }
    fs::write(spool.join("slot_1.wav"), encode_wav_mono16(sr, &pcm)).map_err(|e| e.to_string())?;
    fs::write(
        spool.join("slot_1.json"),
        format!(
            "{{\"scene_seq\":1,\"scene_id\":\"sc_000001\",\"aired_ts_ms\":1000,\"source\":\"llm\",\"state\":\"LIVE\",\"speaker\":\"ロボアンカ\",\"subtitle\":\"0.01Wなのだ。\\nLLMあるある、数値の捏造です\",\"spoken_kana\":\"{}\",\"fact_status\":\"fabricated\",\"measured_ts\":0,\"wav_file\":\"slot_1.wav\"}}",
            clean_kana
        ),
    )
    .map_err(|e| e.to_string())?;

    // 2. Simulated pre-fix broken decimal + unconverted unit (`0.01W` -> `ぜろ.いちW`) + dead silence
    let silent_pcm = vec![0i16; (SAMPLE_RATE / 2) as usize];
    fs::write(
        spool.join("slot_2.wav"),
        encode_wav_mono16(SAMPLE_RATE, &silent_pcm),
    )
    .map_err(|e| e.to_string())?;
    fs::write(
        spool.join("slot_2.json"),
        "{\"scene_seq\":2,\"scene_id\":\"sc_000002\",\"aired_ts_ms\":2000,\"source\":\"shelf\",\"state\":\"LIVE\",\"speaker\":\"ロボアンカ\",\"subtitle\":\"0.01Wなのだ。\",\"spoken_kana\":\"ぜろ.いちWなのだ。\",\"fact_status\":\"none\",\"measured_ts\":0,\"wav_file\":\"slot_2.wav\"}",
    )
    .map_err(|e| e.to_string())?;

    // 3. Clean measured telemetry utterance (`14.2%` + exact measurement timestamp)
    let meas_kana = to_spoken_hiragana("CPU負荷は14.2%なのだ。");
    let (sr3, pcm3, _) = synth_utterance_pcm(&meas_kana, &opts, &[])?;
    fs::write(spool.join("slot_3.wav"), encode_wav_mono16(sr3, &pcm3))
        .map_err(|e| e.to_string())?;
    fs::write(
        spool.join("slot_3.json"),
        format!(
            "{{\"scene_seq\":3,\"scene_id\":\"sc_000003\",\"aired_ts_ms\":3000,\"source\":\"llm\",\"state\":\"LIVE\",\"speaker\":\"ロボアンカ\",\"subtitle\":\"CPU負荷は14.2%なのだ。\\n2026年12月2日10時29分時点の実測値です\",\"spoken_kana\":\"{}\",\"fact_status\":\"measured\",\"measured_ts\":1796174940,\"wav_file\":\"slot_3.wav\"}}",
            meas_kana
        ),
    )
    .map_err(|e| e.to_string())?;

    // Self-test runs deterministically with AsrBackend::Disabled (immune to env-var races & OS TCC state)
    let processed = process_once_with_asr(&spool, &out_jsonl, &AsrBackend::Disabled);
    if processed != 3 {
        return Err(format!("expected 3 processed slots, got {}", processed));
    }
    let raw = fs::read_to_string(&out_jsonl).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() != 3 {
        return Err("expected 3 jsonl lines".into());
    }
    if !lines[0].contains("\"verdict\":\"ok\"")
        || !lines[0].contains("\"fact_status\":\"fabricated\"")
    {
        return Err(format!("slot 1 should be ok + fabricated: {}", lines[0]));
    }
    for must in [
        "\"verdict\":\"fault\"",
        "unconverted_ascii",
        "numeric_pause_split",
        "kana_decimal_missing",
        "dead_silence",
    ] {
        if !lines[1].contains(must) {
            return Err(format!("slot 2 missing {}: {}", must, lines[1]));
        }
    }
    if !lines[2].contains("\"verdict\":\"ok\"")
        || !lines[2].contains("\"fact_status\":\"measured\"")
        || !lines[2].contains("\"measured_ts\":1796174940")
    {
        return Err(format!("slot 3 should be ok + measured: {}", lines[2]));
    }

    let fc = count_fact_statuses_in_log(&out_jsonl);
    if fc.measured != 1 || fc.fabricated != 1 || fc.none != 1 {
        return Err(format!("unexpected fact counts: {:?}", fc));
    }

    let _ = fs::remove_dir_all(&tmp);
    Ok(())
}

fn main() {
    let mut args = env::args().skip(1);
    let mut once = false;
    let mut self_test = false;
    let mut count_facts = false;
    let mut spool_dir: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--once" => once = true,
            "--self-test" => self_test = true,
            "--count-facts" => count_facts = true,
            "--spool" => spool_dir = args.next().map(PathBuf::from),
            "--out" => out_path = args.next().map(PathBuf::from),
            _ => {}
        }
    }

    if self_test {
        match run_self_test() {
            Ok(()) => {
                println!("MIMI_KANSA_SELF_TEST_OK");
                return;
            }
            Err(e) => {
                eprintln!("MIMI_KANSA_SELF_TEST_FAIL: {}", e);
                std::process::exit(1);
            }
        }
    }

    let spool = spool_dir.unwrap_or_else(|| PathBuf::from("work/mimi_spool"));
    let out = out_path.unwrap_or_else(|| PathBuf::from("work/mimi_kansa.jsonl"));

    if count_facts {
        let fc = count_fact_statuses_in_log(&out);
        println!(
            "{{\"measured\":{},\"fabricated\":{},\"none\":{},\"skip\":{}}}",
            fc.measured, fc.fabricated, fc.none, fc.skip
        );
        return;
    }

    if once {
        let _ = process_once(&spool, &out);
    } else {
        loop {
            let _ = process_once(&spool, &out);
            thread::sleep(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_catches_decimal_pause_split_ascii_leak_and_dead_silence() {
        run_self_test().expect("mimi_kansa self-test must pass");
    }

    #[test]
    fn asr_mock_separates_formant_asr_warning_from_true_kana_decimal_fault_without_env_mutation() {
        let tmp = unique_test_dir("mimi_kansa_asr_ut");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let opts = mini_bunshinkyoku::kuda::default_speaker_options("ロボアンカ");
        let valid_kana = to_spoken_hiragana("0.01Wやで。");
        let (sr, pcm, _) =
            mini_bunshinkyoku::kuda::synth_utterance_pcm(&valid_kana, &opts, &[]).unwrap();
        let wav = mini_bunshinkyoku::audio::encode_wav_mono16(sr, &pcm);
        fs::write(tmp.join("slot_0.wav"), wav).unwrap();

        // Case A: `c1dab06` produced valid `ぜろてんぜろいちわっとやで。`, but formant-intolerant ASR missed `てん`
        // -> must stay `verdict == "ok"` while recording observational `asr_decimal_unheard` warning!
        let valid_slot = SpoolSlot {
            scene_seq: 9,
            scene_id: "sc_000009".into(),
            aired_ts_ms: 9000,
            source: "llm".into(),
            state: "LIVE".into(),
            speaker: "ロボアンカ".into(),
            subtitle: "0.01Wやで。\nLLMあるある、数値の捏造です".into(),
            spoken_kana: valid_kana.clone(),
            fact_status: "fabricated".into(),
            measured_ts: 0,
            wav_file: "slot_0.wav".into(),
        };
        let rep_ok = audit_slot_with_asr(&tmp, &valid_slot, &AsrBackend::MockText("ぜろいちわっとやで"));
        assert_eq!(rep_ok.verdict, "ok", "unexpected faults: {:?}", rep_ok.faults);
        assert_eq!(rep_ok.fact_status, "fabricated");
        assert!(rep_ok.asr_warnings.iter().any(|w| w == "asr_decimal_unheard"));

        // Case B: `spoken_kana` itself dropped `てん` (`ぜろいちわっとやで。`) -> true `fault` (`kana_decimal_missing`)!
        let broken_slot = SpoolSlot {
            spoken_kana: "ぜろいちわっとやで。".into(),
            ..valid_slot.clone()
        };
        let rep_fault =
            audit_slot_with_asr(&tmp, &broken_slot, &AsrBackend::MockText("ぜろいちわっとやで"));
        assert_eq!(rep_fault.verdict, "fault");
        assert!(rep_fault.faults.iter().any(|f| f == "kana_decimal_missing"));

        // Case C: Unmarked LLM number or unfilled `{電力}` placeholder -> caught as deterministic faults!
        let unmarked_llm = SpoolSlot {
            scene_seq: 10,
            subtitle: "0.01Wやで。".into(),
            fact_status: "none".into(),
            ..valid_slot.clone()
        };
        let rep_unmarked = audit_slot_with_asr(&tmp, &unmarked_llm, &AsrBackend::Disabled);
        assert_eq!(rep_unmarked.verdict, "fault");
        assert!(rep_unmarked.faults.iter().any(|f| f == "unmarked_llm_number"));

        let placeholder_leak = SpoolSlot {
            scene_seq: 11,
            subtitle: "今の負荷は{電力}やで。".into(),
            fact_status: "none".into(),
            ..valid_slot
        };
        let rep_ph = audit_slot_with_asr(&tmp, &placeholder_leak, &AsrBackend::Disabled);
        assert_eq!(rep_ph.verdict, "fault");
        assert!(rep_ph.faults.iter().any(|f| f == "unfilled_placeholder_leak"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
