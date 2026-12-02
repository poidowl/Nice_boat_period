//! 構図の予想屋 (`yosouya_kouzu`) — Small independent broadcast predictor binary.
//!
//! Strict information-barrier invariants:
//! 1. Reads **only** aired broadcast records from `--air-log <air_log.jsonl>`.
//!    Never reads `stage.json`, `deryou_zh.json`, `skits/`, or queued scripts.
//! 2. Seals pre-air predictions (`"kind":"predict"`) with `target_scene_id` and `predicted_ts_ms`
//!    into `--out <yosou_kouzu.jsonl>` **before** the target scene airs.
//! 3. Grades prior predictions (`"kind":"grade"`) once `target_scene_id` appears in `air_log.jsonl`,
//!    skipping (`"verdict":"skip"`) indeterminate scenes (`NICE_BOAT`, unknown blocking, or late start).
//! 4. Runs two predictors side-by-side:
//!    - `majority` (`最多張り屋`): always predicts the most frequent recent blocking.
//!    - `pattern` (`周期・流れ読み屋`): walk-forward backtests periodicity (`2/3/4拍周期`),
//!      2nd-order transitions (`markov2`), speaker-role transitions (`spk_trans`), and `markov1`.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mini_bunshinkyoku::jsonl_io::{cap_jsonl_keep_tail, read_jsonl_tail_with_backup};

const VALID_BLOCKINGS: [&str; 4] = ["std", "close", "wide", "swap"];
const AIR_TAIL_READ_BYTES: u64 = 128 * 1024;
const YOSOU_LOG_MAX_BYTES: u64 = 384 * 1024;
const YOSOU_LOG_KEEP_BYTES: u64 = 192 * 1024;

#[derive(Clone, Debug)]
struct AiredScene {
    scene_seq: u64,
    scene_id: String,
    ts_ms: u64,
    state: String,
    speaker: String,
    blocking: String,
    exp_id: String,
}

#[derive(Clone, Debug)]
struct SealedPrediction {
    based_on_scene_id: String,
    predicted_ts_ms: u64,
    majority_pred: String,
    pattern_pred: String,
    pattern_rule: String,
    pattern_desc: String,
    evidence_scenes: Vec<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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

fn extract_str(line: &str, field: &str) -> Option<String> {
    let pat = format!("\"{}\"", field);
    let mut from = 0usize;
    while let Some(rel) = line[from..].find(&pat) {
        let pos = from + rel;
        let after = line[pos + pat.len()..].trim_start();
        if let Some(after_colon) = after.strip_prefix(':') {
            let val = after_colon.trim_start();
            if let Some(stripped) = val.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = stripped.chars();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        match chars.next() {
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('u') => {
                                let hex: String = chars.by_ref().take(4).collect();
                                if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                }
                            }
                            Some(other) => out.push(other),
                            None => break,
                        }
                    } else if c == '"' {
                        return Some(out);
                    } else {
                        out.push(c);
                    }
                }
            }
        }
        from = pos + pat.len();
    }
    None
}

fn extract_u64(line: &str, field: &str) -> Option<u64> {
    let pat = format!("\"{}\"", field);
    let pos = line.find(&pat)?;
    let after = line[pos + pat.len()..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

fn extract_str_array(line: &str, field: &str) -> Vec<String> {
    let pat = format!("\"{}\"", field);
    let Some(pos) = line.find(&pat) else {
        return Vec::new();
    };
    let Some(after) = line[pos + pat.len()..].trim_start().strip_prefix(':') else {
        return Vec::new();
    };
    let Some(arr) = after.trim_start().strip_prefix('[') else {
        return Vec::new();
    };
    let Some(end) = arr.find(']') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut in_str = false;
    let mut cur = String::new();
    let mut chars = arr[..end].chars();
    while let Some(c) = chars.next() {
        if !in_str {
            if c == '"' {
                in_str = true;
                cur.clear();
            }
        } else if c == '\\' {
            if let Some(nx) = chars.next() {
                cur.push(nx);
            }
        } else if c == '"' {
            in_str = false;
            if !cur.is_empty() {
                out.push(cur.clone());
            }
        } else {
            cur.push(c);
        }
    }
    out
}

fn is_valid_blocking(b: &str) -> bool {
    VALID_BLOCKINGS.contains(&b)
}

fn speaker_role(spk: &str) -> &'static str {
    let t = spk.trim();
    if t.contains("ぬくみ") {
        "ぬくみ"
    } else if t.contains("ロボ") {
        "ロボ"
    } else if t.is_empty() || t == "局" {
        "局"
    } else {
        "ゲスト"
    }
}

fn format_scene_id(seq: u64) -> String {
    format!("sc_{:06}", seq)
}

fn load_aired_scenes(air_log_path: &Path) -> Vec<AiredScene> {
    let lines = read_jsonl_tail_with_backup(air_log_path, AIR_TAIL_READ_BYTES);
    let mut out = Vec::new();
    for line in &lines {
        let Some(seq) = extract_u64(line, "scene_seq") else {
            continue;
        };
        if seq == 0 {
            continue;
        }
        let scene_id = extract_str(line, "scene_id").unwrap_or_else(|| format_scene_id(seq));
        let ts_ms = extract_u64(line, "ts_ms")
            .unwrap_or_else(|| extract_u64(line, "ts").unwrap_or(0).saturating_mul(1000));
        let state = extract_str(line, "state").unwrap_or_else(|| "LIVE".into());
        let speaker = extract_str(line, "speaker").unwrap_or_default();
        let blocking = extract_str(line, "blocking").unwrap_or_default();
        let exp_id = extract_str(line, "exp_id").unwrap_or_default();
        out.push(AiredScene {
            scene_seq: seq,
            scene_id,
            ts_ms,
            state,
            speaker,
            blocking,
            exp_id,
        });
    }
    out
}

fn load_existing_ledger(
    out_path: &Path,
) -> (HashMap<String, SealedPrediction>, HashSet<String>) {
    let mut preds = HashMap::new();
    let mut graded = HashSet::new();
    let lines = read_jsonl_tail_with_backup(out_path, YOSOU_LOG_MAX_BYTES);
    for line in &lines {
        let kind = extract_str(line, "kind").unwrap_or_default();
        if kind == "predict" {
            let Some(tid) = extract_str(line, "target_scene_id") else {
                continue;
            };
            preds.insert(
                tid,
                SealedPrediction {
                    based_on_scene_id: extract_str(line, "based_on_scene_id").unwrap_or_default(),
                    predicted_ts_ms: extract_u64(line, "predicted_ts_ms").unwrap_or(0),
                    majority_pred: extract_str(line, "majority_pred").unwrap_or_else(|| "std".into()),
                    pattern_pred: extract_str(line, "pattern_pred").unwrap_or_else(|| "std".into()),
                    pattern_rule: extract_str(line, "pattern_rule").unwrap_or_default(),
                    pattern_desc: extract_str(line, "pattern_desc").unwrap_or_default(),
                    evidence_scenes: extract_str_array(line, "evidence_scenes"),
                },
            );
        } else if kind == "grade" {
            if let Some(tid) = extract_str(line, "target_scene_id") {
                graded.insert(tid);
            }
        }
    }
    (preds, graded)
}

/// Predictor 1 (`最多張り屋`): always picks the most frequent blocking in the recent 24 valid scenes.
fn predict_majority(valid: &[&AiredScene]) -> String {
    if valid.is_empty() {
        return "std".into();
    }
    let slice = &valid[valid.len().saturating_sub(24)..];
    let mut counts: [usize; 4] = [0; 4];
    let mut last_pos: [usize; 4] = [0; 4];
    for (idx, sc) in slice.iter().enumerate() {
        if let Some(bi) = VALID_BLOCKINGS.iter().position(|&b| b == sc.blocking) {
            counts[bi] += 1;
            last_pos[bi] = idx + 1;
        }
    }
    let mut best_i = 0usize;
    for i in 1..4 {
        if counts[i] > counts[best_i]
            || (counts[i] == counts[best_i] && last_pos[i] > last_pos[best_i])
        {
            best_i = i;
        }
    }
    VALID_BLOCKINGS[best_i].to_string()
}

/// Candidate structural rule evaluated on prefix `valid[..idx]` to predict `valid[idx].blocking`.
fn eval_candidate_on_prefix(rule: &str, prefix: &[&AiredScene]) -> Option<(String, String, Vec<String>)> {
    let n = prefix.len();
    match rule {
        "period_2" | "period_3" | "period_4" => {
            let k: usize = match rule {
                "period_2" => 2,
                "period_3" => 3,
                _ => 4,
            };
            if n < k * 2 {
                return None;
            }
            let pred = prefix[n - k].blocking.clone();
            // Require non-trivial cycle (not all identical) and recent phase consistency
            let tail = &prefix[n - k..];
            let all_same = tail.iter().all(|s| s.blocking == pred);
            if all_same {
                return None;
            }
            let mut matches = 0usize;
            let mut ev = Vec::new();
            let check_from = n.saturating_sub(k * 3).max(k);
            for i in check_from..n {
                if prefix[i].blocking == prefix[i - k].blocking {
                    matches += 1;
                    ev.push(prefix[i].scene_id.clone());
                }
            }
            if matches < 2 {
                return None;
            }
            let cycle_str = tail
                .iter()
                .map(|s| s.blocking.as_str())
                .collect::<Vec<_>>()
                .join("→");
            let desc = format!("{}拍周期({})", k, cycle_str);
            let ev_tail = ev[ev.len().saturating_sub(4)..].to_vec();
            Some((pred, desc, ev_tail))
        }
        "markov2" => {
            if n < 4 {
                return None;
            }
            let b2 = prefix[n - 2].blocking.as_str();
            let b1 = prefix[n - 1].blocking.as_str();
            let start = n.saturating_sub(24);
            let mut counts: HashMap<&str, (usize, Vec<String>)> = HashMap::new();
            for i in (start + 2)..n {
                if prefix[i - 2].blocking == b2 && prefix[i - 1].blocking == b1 {
                    let entry = counts
                        .entry(prefix[i].blocking.as_str())
                        .or_insert_with(|| (0, Vec::new()));
                    entry.0 += 1;
                    entry.1.push(prefix[i].scene_id.clone());
                }
            }
            let (&best_b, (cnt, scenes)) = counts.iter().max_by_key(|(_, (c, _))| *c)?;
            if *cnt < 2 || (b2 == b1 && b1 == best_b) {
                return None;
            }
            let desc = format!("2手遷移({}→{}⇒{})", b2, b1, best_b);
            let ev_tail = scenes[scenes.len().saturating_sub(4)..].to_vec();
            Some((best_b.to_string(), desc, ev_tail))
        }
        "spk_trans" => {
            if n < 4 {
                return None;
            }
            let role = speaker_role(&prefix[n - 1].speaker);
            let b1 = prefix[n - 1].blocking.as_str();
            let start = n.saturating_sub(24);
            let mut counts: HashMap<&str, (usize, Vec<String>)> = HashMap::new();
            for i in (start + 1)..n {
                if speaker_role(&prefix[i - 1].speaker) == role && prefix[i - 1].blocking == b1 {
                    let entry = counts
                        .entry(prefix[i].blocking.as_str())
                        .or_insert_with(|| (0, Vec::new()));
                    entry.0 += 1;
                    entry.1.push(prefix[i].scene_id.clone());
                }
            }
            let (&best_b, (cnt, scenes)) = counts.iter().max_by_key(|(_, (c, _))| *c)?;
            if *cnt < 2 || b1 == best_b {
                return None;
            }
            let desc = format!("話者連動({}{}⇒次{})", role, b1, best_b);
            let ev_tail = scenes[scenes.len().saturating_sub(4)..].to_vec();
            Some((best_b.to_string(), desc, ev_tail))
        }
        "markov1" => {
            if n < 3 {
                return None;
            }
            let b1 = prefix[n - 1].blocking.as_str();
            let start = n.saturating_sub(24);
            let mut counts: HashMap<&str, (usize, Vec<String>)> = HashMap::new();
            for i in (start + 1)..n {
                if prefix[i - 1].blocking == b1 {
                    let entry = counts
                        .entry(prefix[i].blocking.as_str())
                        .or_insert_with(|| (0, Vec::new()));
                    entry.0 += 1;
                    entry.1.push(prefix[i].scene_id.clone());
                }
            }
            let (&best_b, (cnt, scenes)) = counts.iter().max_by_key(|(_, (c, _))| *c)?;
            if *cnt < 2 || b1 == best_b {
                return None;
            }
            let desc = format!("交互遷移({}⇒{})", b1, best_b);
            let ev_tail = scenes[scenes.len().saturating_sub(4)..].to_vec();
            Some((best_b.to_string(), desc, ev_tail))
        }
        _ => None,
    }
}

/// Predictor 2 (`周期・流れ読み屋`): walk-forward backtests structural hypotheses on aired history.
fn predict_pattern(valid: &[&AiredScene], majority_fallback: &str) -> (String, String, String, Vec<String>) {
    let n = valid.len();
    if n < 3 {
        let ev: Vec<String> = valid.iter().map(|s| s.scene_id.clone()).collect();
        return (
            majority_fallback.to_string(),
            "warmup".into(),
            format!("{}初期観測", majority_fallback),
            ev,
        );
    }

    let recent_tail = &valid[n.saturating_sub(8)..];
    if recent_tail.iter().all(|s| s.blocking == majority_fallback) {
        let ev = recent_tail[recent_tail.len().saturating_sub(4)..]
            .iter()
            .map(|s| s.scene_id.clone())
            .collect();
        return (
            majority_fallback.to_string(),
            "flat_lock".into(),
            format!("{}ベタ張り固定", majority_fallback),
            ev,
        );
    }

    let rules = ["period_2", "period_3", "period_4", "markov2", "spk_trans", "markov1"];
    let eval_start = n.saturating_sub(10).max(3);
    let mut best_choice: Option<(usize, usize, &str, String, String, Vec<String>)> = None;

    for &rule in &rules {
        let Some((pred_now, desc_now, ev_now)) = eval_candidate_on_prefix(rule, valid) else {
            continue;
        };
        let mut hits = 0usize;
        let mut trials = 0usize;
        for t in eval_start..n {
            if let Some((p, _, _)) = eval_candidate_on_prefix(rule, &valid[..t]) {
                trials += 1;
                if p == valid[t].blocking {
                    hits += 1;
                }
            }
        }
        if trials >= 2 && hits * 2 >= trials {
            let better = match &best_choice {
                None => true,
                Some((bh, bt, _, _, _, _)) => {
                    hits * (*bt).max(1) > *bh * trials.max(1)
                        || (hits * (*bt).max(1) == *bh * trials.max(1) && hits > *bh)
                }
            };
            if better {
                best_choice = Some((hits, trials, rule, pred_now, desc_now, ev_now));
            }
        }
    }

    if let Some((_, _, rule, pred, desc, ev)) = best_choice {
        return (pred, rule.to_string(), desc, ev);
    }

    let ev = recent_tail
        .iter()
        .filter(|s| s.blocking == majority_fallback)
        .rev()
        .take(4)
        .map(|s| s.scene_id.clone())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    (
        majority_fallback.to_string(),
        "majority_fallback".into(),
        format!("{}優勢", majority_fallback),
        ev,
    )
}

struct FileLock {
    path: PathBuf,
}

impl FileLock {
    fn acquire(out_path: &Path) -> Option<Self> {
        let lock_path = out_path.with_extension("jsonl.lock");
        if let Some(parent) = lock_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(meta) = fs::metadata(&lock_path) {
            let stale = meta
                .modified()
                .ok()
                .and_then(|m| SystemTime::now().duration_since(m).ok())
                .map(|d| d.as_secs() > 15)
                .unwrap_or(false);
            if stale {
                let _ = fs::remove_dir_all(&lock_path);
            }
        }
        if fs::create_dir(&lock_path).is_ok() {
            Some(Self { path: lock_path })
        } else {
            None
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_pass(air_log_path: &Path, out_path: &Path) -> Result<(usize, bool), String> {
    let Some(_lock) = FileLock::acquire(out_path) else {
        return Ok((0, false));
    };
    let scenes = load_aired_scenes(air_log_path);
    if scenes.is_empty() {
        return Ok((0, false));
    }
    let (preds, graded) = load_existing_ledger(out_path);
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(out_path)
        .map_err(|e| e.to_string())?;

    let mut new_grades = 0usize;
    for sc in &scenes {
        if graded.contains(&sc.scene_id) {
            continue;
        }
        let Some(pred) = preds.get(&sc.scene_id) else {
            continue;
        };
        let graded_ts_ms = now_ms();
        let late_after_air = sc.ts_ms > 0 && pred.predicted_ts_ms > sc.ts_ms;
        let indeterminate = sc.state == "NICE_BOAT" || !is_valid_blocking(&sc.blocking);

        let line = if late_after_air || indeterminate {
            let reason = if late_after_air {
                "late_after_air"
            } else if sc.state == "NICE_BOAT" {
                "nice_boat_shelter"
            } else {
                "indeterminate_blocking"
            };
            format!(
                "{{\"kind\":\"grade\",\"graded_ts_ms\":{},\"target_scene_seq\":{},\"target_scene_id\":\"{}\",\"based_on_scene_id\":\"{}\",\"verdict\":\"skip\",\"reason\":\"{}\",\"exp_id\":\"{}\"}}\n",
                graded_ts_ms,
                sc.scene_seq,
                json_escape(&sc.scene_id),
                json_escape(&pred.based_on_scene_id),
                reason,
                json_escape(&sc.exp_id)
            )
        } else {
            let maj_hit = pred.majority_pred == sc.blocking;
            let pat_hit = pred.pattern_pred == sc.blocking;
            let ev_json: Vec<String> = pred
                .evidence_scenes
                .iter()
                .map(|e| format!("\"{}\"", json_escape(e)))
                .collect();
            format!(
                "{{\"kind\":\"grade\",\"graded_ts_ms\":{},\"predicted_ts_ms\":{},\"aired_ts_ms\":{},\"target_scene_seq\":{},\"target_scene_id\":\"{}\",\"based_on_scene_id\":\"{}\",\"verdict\":\"scored\",\"actual\":\"{}\",\"majority_pred\":\"{}\",\"majority_hit\":{},\"pattern_pred\":\"{}\",\"pattern_hit\":{},\"pattern_rule\":\"{}\",\"pattern_desc\":\"{}\",\"evidence_scenes\":[{}],\"exp_id\":\"{}\"}}\n",
                graded_ts_ms,
                pred.predicted_ts_ms,
                sc.ts_ms,
                sc.scene_seq,
                json_escape(&sc.scene_id),
                json_escape(&pred.based_on_scene_id),
                json_escape(&sc.blocking),
                json_escape(&pred.majority_pred),
                maj_hit,
                json_escape(&pred.pattern_pred),
                pat_hit,
                json_escape(&pred.pattern_rule),
                json_escape(&pred.pattern_desc),
                ev_json.join(","),
                json_escape(&sc.exp_id)
            )
        };
        f.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        new_grades += 1;
    }

    let last = scenes.last().unwrap();
    let next_seq = last.scene_seq + 1;
    let next_id = format_scene_id(next_seq);
    let mut sealed_new = false;
    if !preds.contains_key(&next_id) {
        let valid: Vec<&AiredScene> = scenes
            .iter()
            .filter(|s| s.state != "NICE_BOAT" && is_valid_blocking(&s.blocking))
            .collect();
        let maj = predict_majority(&valid);
        let (pat, rule, desc, ev) = predict_pattern(&valid, &maj);
        let ev_json: Vec<String> = ev
            .iter()
            .map(|e| format!("\"{}\"", json_escape(e)))
            .collect();
        let pred_ts = now_ms();
        let pred_line = format!(
            "{{\"kind\":\"predict\",\"predicted_ts_ms\":{},\"based_on_scene_id\":\"{}\",\"target_scene_seq\":{},\"target_scene_id\":\"{}\",\"majority_pred\":\"{}\",\"pattern_pred\":\"{}\",\"pattern_rule\":\"{}\",\"pattern_desc\":\"{}\",\"evidence_scenes\":[{}]}}\n",
            pred_ts,
            json_escape(&last.scene_id),
            next_seq,
            json_escape(&next_id),
            json_escape(&maj),
            json_escape(&pat),
            json_escape(&rule),
            json_escape(&desc),
            ev_json.join(",")
        );
        f.write_all(pred_line.as_bytes()).map_err(|e| e.to_string())?;
        sealed_new = true;
    }
    f.flush().map_err(|e| e.to_string())?;
    drop(f);
    let _ = cap_jsonl_keep_tail(out_path, YOSOU_LOG_MAX_BYTES, YOSOU_LOG_KEEP_BYTES);
    Ok((new_grades, sealed_new))
}

fn run_self_test() -> Result<(), String> {
    let tmp = env::temp_dir().join(format!("yosouya_kouzu_selftest_{}_{}", process::id(), now_ms()));
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let air = tmp.join("air_log.jsonl");
    let out = tmp.join("yosou_kouzu.jsonl");

    // Simulate 9 scenes with a 3-beat cycle: std, std, close, std, std, close, std, std, close
    // plus a NICE_BOAT shelter scene at seq 10 to verify indeterminate skip!
    let seq_blockings = [
        (1u64, "LIVE", "ぬくみ", "std"),
        (2, "LIVE", "ロボアンカ", "std"),
        (3, "LIVE", "ぬくみ", "close"),
        (4, "LIVE", "ロボアンカ", "std"),
        (5, "LIVE", "ぬくみ", "std"),
        (6, "LIVE", "ロボアンカ", "close"),
        (7, "LIVE", "ぬくみ", "std"),
        (8, "LIVE", "ロボアンカ", "std"),
        (9, "LIVE", "ぬくみ", "close"),
        (10, "NICE_BOAT", "", ""),
        (11, "LIVE", "ぬくみ", "std"),
    ];

    for &(seq, st, spk, blk) in &seq_blockings {
        let air_ts = now_ms().saturating_add(5);
        thread::sleep(Duration::from_millis(6));
        let entry = format!(
            "{{\"ts\":1700000000,\"ts_ms\":{},\"scene_seq\":{},\"scene_id\":\"{}\",\"state\":\"{}\",\"speaker\":\"{}\",\"blocking\":\"{}\",\"exp_id\":\"exp_test\"}}\n",
            air_ts,
            seq,
            format_scene_id(seq),
            st,
            spk,
            blk
        );
        let mut af = OpenOptions::new().create(true).append(true).open(&air).unwrap();
        af.write_all(entry.as_bytes()).unwrap();
        drop(af);

        // Idempotency check: calling run_pass twice must not duplicate predictions or grades
        let _ = run_pass(&air, &out)?;
        let (dup_g, dup_p) = run_pass(&air, &out)?;
        if dup_g != 0 || dup_p {
            let _ = fs::remove_dir_all(&tmp);
            return Err("idempotency violated on duplicate run_pass".into());
        }
    }

    let ledger = fs::read_to_string(&out).map_err(|e| e.to_string())?;
    let mut maj_hits = 0usize;
    let mut pat_hits = 0usize;
    let mut skips = 0usize;
    for l in ledger.lines() {
        if extract_str(l, "kind").as_deref() == Some("grade") {
            match extract_str(l, "verdict").as_deref() {
                Some("skip") => skips += 1,
                Some("scored") => {
                    let seq = extract_u64(l, "target_scene_seq").unwrap_or(0);
                    if seq >= 7 {
                        if l.contains("\"majority_hit\":true") {
                            maj_hits += 1;
                        }
                        if l.contains("\"pattern_hit\":true") {
                            pat_hits += 1;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp);

    if skips != 1 {
        return Err(format!("expected 1 NICE_BOAT skip, got {}", skips));
    }
    if pat_hits <= maj_hits {
        return Err(format!(
            "expected pattern predictor ({}) to beat majority predictor ({}) on 3-beat cycle",
            pat_hits, maj_hits
        ));
    }
    println!("yosouya_kouzu self-test: PASS");
    Ok(())
}

fn main() {
    let mut air_log: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut watch = false;
    let mut poll_ms = 120u64;
    let mut self_test = false;

    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--air-log" => air_log = args.next().map(PathBuf::from),
            "--out" => out_path = args.next().map(PathBuf::from),
            "--watch" => watch = true,
            "--once" => watch = false,
            "--poll-ms" => {
                if let Some(v) = args.next().and_then(|s| s.parse::<u64>().ok()) {
                    poll_ms = v.clamp(25, 5000);
                }
            }
            "--self-test" => self_test = true,
            _ => {}
        }
    }

    if self_test {
        if let Err(e) = run_self_test() {
            eprintln!("[yosouya_kouzu] self-test FAILED: {}", e);
            process::exit(1);
        }
        return;
    }

    let (Some(air_p), Some(out_p)) = (air_log, out_path) else {
        eprintln!(
            "Usage: yosouya_kouzu --air-log <air_log.jsonl> --out <yosou_kouzu.jsonl> [--once|--watch] [--self-test]"
        );
        process::exit(2);
    };

    if !watch {
        if let Err(e) = run_pass(&air_p, &out_p) {
            eprintln!("[yosouya_kouzu] pass error: {}", e);
            process::exit(1);
        }
        return;
    }

    let mut last_len = u64::MAX;
    loop {
        let cur_len = fs::metadata(&air_p).map(|m| m.len()).unwrap_or(0);
        if cur_len != last_len {
            let _ = run_pass(&air_p, &out_p);
            last_len = cur_len;
        }
        thread::sleep(Duration::from_millis(poll_ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_beats_majority_on_periodic_blocking_and_skips_nice_boat() {
        run_self_test().expect("yosouya_kouzu self-test must pass");
    }
}
