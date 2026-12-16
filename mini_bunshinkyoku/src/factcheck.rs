//! Deterministic broadcast number fact-checker & sensor slot injector (`factcheck`).
//!
//! Enforces strict provenance on every number spoken by the LLM:
//! 1. **Measured (`FactStatus::Measured`)**: Only produced when the LLM uses a known `{タグ}` slot
//!    backed by a real sampled entry in `MeasurementBank`. The program (never the LLM) injects
//!    both the measured value and the exact **measurement timestamp** (`measured_ts`, in JST,
//!    never the broadcast timestamp): `◯年◯月◯日◯時◯分時点の実測値です`.
//! 2. **Fabricated (`FactStatus::Fabricated`)**: Any LLM-authored number not backed by a measured
//!    slot is never aired unmarked; the program attaches `LLMあるある、数値の捏造です`.
//! 3. **Unfilled Slot & Forged Timestamp Gate**: Any line with an unresolved placeholder such as
//!    `{電力}` / `｛電力｝` / unclosed braces / `〇〇`, or an LLM-authored date/time or `"実測値"`
//!    self-claim, or mixed `{slot}` + raw LLM number, is dropped before air.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FABRICATED_NOTE: &str = "LLMあるある、数値の捏造です";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FactStatus {
    #[default]
    None,
    Measured,
    Fabricated,
}

impl FactStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Measured => "measured",
            Self::Fabricated => "fabricated",
        }
    }

    pub fn from_tag(s: &str) -> Self {
        match s.trim() {
            "measured" => Self::Measured,
            "fabricated" => Self::Fabricated,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasuredEntry {
    pub canonical_key: String,
    pub value: String,
    pub measured_ts: u64,
}

#[derive(Clone, Debug, Default)]
pub struct MeasurementBank {
    entries: HashMap<String, MeasuredEntry>,
    prompt_keys: Vec<String>,
}

impl MeasurementBank {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, canonical_key: &str, aliases: &[&str], value: String, measured_ts: u64) {
        let val = value.trim().to_string();
        if val.is_empty() || measured_ts == 0 || has_unfilled_placeholder(&val) {
            return;
        }
        let entry = MeasuredEntry {
            canonical_key: canonical_key.to_string(),
            value: val,
            measured_ts,
        };
        if !self.prompt_keys.iter().any(|k| k == canonical_key) {
            self.prompt_keys.push(canonical_key.to_string());
        }
        self.entries
            .insert(normalize_slot_key(canonical_key), entry.clone());
        for &al in aliases {
            self.entries.insert(normalize_slot_key(al), entry.clone());
        }
    }

    pub fn get(&self, raw_key: &str) -> Option<&MeasuredEntry> {
        self.entries.get(&normalize_slot_key(raw_key))
    }

    pub fn available_slot_tags(&self) -> Vec<String> {
        self.prompt_keys
            .iter()
            .map(|k| format!("{{{}}}", k))
            .collect()
    }

    /// Update just the live stage motion metric with its exact measurement timestamp.
    pub fn update_motion(&mut self, motion_pct: f32, measured_ts: u64) {
        if measured_ts > 0 && motion_pct.is_finite() && motion_pct >= 0.0 {
            self.insert(
                "画面運動率",
                &["運動率", "映像運動率"],
                format!("{:.1}%", motion_pct),
                measured_ts,
            );
        }
    }

    /// Sample real host & broadcast metrics on M1 Mac / Linux, stamping each metric with the
    /// exact UNIX timestamp at which that measurement was taken.
    pub fn sample_host_and_work(
        work_dir: &Path,
        uptime_sec: u64,
        scene_seq: u64,
        motion_pct: f32,
        motion_measured_ts: u64,
    ) -> Self {
        let mut bank = Self::new();
        let snap_ts = now_unix_sec();

        bank.insert(
            "稼働時間",
            &["配信時間", "配信分数", "稼働分"],
            format!("{}分", uptime_sec / 60),
            snap_ts,
        );
        if scene_seq > 0 {
            bank.insert(
                "累計発話数",
                &["発話数", "場面数", "累計場面数"],
                format!("{}回", scene_seq),
                snap_ts,
            );
        }
        if motion_measured_ts > 0 {
            bank.update_motion(motion_pct, motion_measured_ts);
        }

        // Sample process CPU% and RSS via POSIX `ps`
        let pid_str = std::process::id().to_string();
        if let Ok(out) = Command::new("ps")
            .args(["-o", "%cpu=,rss=", "-p", &pid_str])
            .output()
        {
            let ps_ts = now_unix_sec();
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout);
                let mut parts = txt.split_whitespace();
                if let Some(cpu_raw) = parts.next() {
                    if let Ok(cpu) = cpu_raw.replace(',', ".").parse::<f32>() {
                        if cpu.is_finite() && cpu >= 0.0 {
                            bank.insert(
                                "CPU使用率",
                                &["CPU", "CPU負荷"],
                                format!("{:.1}%", cpu),
                                ps_ts,
                            );
                        }
                    }
                }
                if let Some(rss_raw) = parts.next() {
                    if let Ok(rss_kb) = rss_raw.parse::<u64>() {
                        if rss_kb > 0 {
                            let mb = (rss_kb as f64) / 1024.0;
                            bank.insert(
                                "メモリ使用量",
                                &["メモリ", "RAM使用量"],
                                format!("{:.1}MB", mb),
                                ps_ts,
                            );
                        }
                    }
                }
            }
        }

        // Sample free disk space on `work_dir` via POSIX `df -Pk`
        if let Ok(out) = Command::new("df").arg("-Pk").arg(work_dir).output() {
            let df_ts = now_unix_sec();
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout);
                if let Some(data_line) = txt.lines().nth(1) {
                    let cols: Vec<&str> = data_line.split_whitespace().collect();
                    if let Some(avail_kb_str) = cols.get(3) {
                        if let Ok(avail_kb) = avail_kb_str.parse::<u64>() {
                            let gb = (avail_kb as f64) / (1024.0 * 1024.0);
                            bank.insert(
                                "空き容量",
                                &["ディスク空き", "ストレージ空き"],
                                format!("{:.1}GB", gb),
                                df_ts,
                            );
                        }
                    }
                }
            }
        }

        // Load optional external verified measurements (`work/measured_metrics.json`)
        bank.merge_external_json(&work_dir.join("measured_metrics.json"));
        bank
    }

    /// Reads flat JSON array or `"metrics":[...]` entries of shape:
    /// `{"key":"同時視聴","value":"5人","measured_ts":1796148600}`
    pub fn merge_external_json(&mut self, path: &Path) {
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            let Some(key) = extract_json_str(trimmed, "key") else {
                continue;
            };
            let Some(val) = extract_json_str(trimmed, "value") else {
                continue;
            };
            let Some(mts) = extract_json_u64(trimmed, "measured_ts") else {
                continue;
            };
            if mts == 0 {
                continue;
            }
            let aliases: &[&str] = match key.as_str() {
                "同時視聴" => &["視聴者数", "同時視聴者数"],
                "登録者数" => &["チャンネル登録者数", "登録者"],
                "総再生数" => &["再生回数", "累計再生数"],
                _ => &[],
            };
            self.insert(&key, aliases, val, mts);
        }
    }
}

fn now_unix_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1)
}

fn normalize_slot_key(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| {
            if ('Ａ'..='Ｚ').contains(&c) || ('ａ'..='ｚ').contains(&c) || ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - 0xFEE0).unwrap_or(c)
            } else {
                c
            }
        })
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":", key);
    let idx = line.find(&needle)?;
    let rest = line[idx + needle.len()..].trim_start();
    let stripped = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = stripped.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(nx) = chars.next() {
                out.push(nx);
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_u64(line: &str, key: &str) -> Option<u64> {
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

/// Convert UNIX epoch seconds to exact JST (`UTC+9`) calendar components and format:
/// `"◯年◯月◯日◯時◯分時点の実測値です"`.
pub fn format_jst_measured_note(measured_ts_sec: u64) -> String {
    let jst_sec = measured_ts_sec.saturating_add(9 * 3600);
    let days = (jst_sec / 86_400) as i64;
    let rem = jst_sec % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;

    // Howard Hinnant's exact civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{}年{}月{}日{}時{}分時点の実測値です", year, m, d, hour, minute)
}

/// Strip the program-appended `\n...時点の実測値です` or `\nLLMあるある、数値の捏造です` footnote
/// when computing 3-gram dialogue similarity or feeding `<recent_air>` back to the LLM.
pub fn strip_factcheck_note(subtitle: &str) -> &str {
    if let Some((head, tail)) = subtitle.rsplit_once('\n') {
        let t = tail.trim();
        if t == FABRICATED_NOTE || t.ends_with("時点の実測値です") {
            return head.trim_end();
        }
    }
    subtitle
}

/// Infer `FactStatus` from an annotated subtitle when reading historical JSONL lines.
pub fn infer_fact_status_from_subtitle(subtitle: &str) -> FactStatus {
    if subtitle.contains("時点の実測値です") {
        FactStatus::Measured
    } else if subtitle.contains(FABRICATED_NOTE) {
        FactStatus::Fabricated
    } else {
        FactStatus::None
    }
}

/// Returns `true` if `s` contains any unfilled template placeholder (`{電力}`, `｛電力｝`,
/// unclosed braces, `<数値>`, `〇〇`, `◯◯`, etc.) that must never go on air.
pub fn has_unfilled_placeholder(s: &str) -> bool {
    if s.chars().any(|c| matches!(c, '{' | '}' | '｛' | '｝')) {
        return true;
    }
    if s.contains("〇〇") || s.contains("◯◯") {
        return true;
    }
    for (open, close) in [('<', '>'), ('＜', '＞')] {
        if let Some(i) = s.find(open) {
            if let Some(j) = s[i + open.len_utf8()..].find(close) {
                let inner = s[i + open.len_utf8()..i + open.len_utf8() + j].trim();
                if !inner.is_empty() && inner.chars().count() <= 12 {
                    return true;
                }
            }
        }
    }
    false
}

/// Detects whether an LLM wrote a date/time stamp (`2026年`, `12月2日`, `16時35分`, `10時時点`) or
/// self-claimed `"実測値"` in its raw output (violating rule #2: timestamps & measured labels belong
/// solely to the program).
fn has_llm_authored_datetime_or_measured_claim(s: &str) -> bool {
    if s.contains("実測値") || s.contains("時点の実測") {
        return true;
    }
    let norm: Vec<char> = s
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();
    // Catch 4-digit calendar years like `2026年` or `<num>(年|月|日|時|分)時点`
    for i in 1..norm.len() {
        if norm[i] == '年' && i >= 4 && norm[i - 4..i].iter().all(|c| c.is_ascii_digit()) {
            return true;
        }
        if matches!(norm[i], '年' | '月' | '日' | '時' | '分') && is_num_char(norm[i - 1]) {
            let tail: String = norm[i + 1..norm.len().min(i + 4)].iter().collect();
            if tail.starts_with("時点") {
                return true;
            }
        }
    }
    // Look for `<digit>年<digit>月`, `<digit>月<digit>日`, or `<digit>時<digit>分`
    for i in 1..norm.len() {
        if matches!(norm[i], '年' | '月' | '時') && is_num_char(norm[i - 1]) {
            let tail: String = norm[i + 1..norm.len().min(i + 6)].iter().collect();
            let expected_next = match norm[i] {
                '年' => '月',
                '月' => '日',
                '時' => '分',
                _ => unreachable!(),
            };
            let mut saw_num = false;
            for tc in tail.chars() {
                if is_num_char(tc) {
                    saw_num = true;
                } else if tc == expected_next && saw_num {
                    return true;
                } else {
                    break;
                }
            }
        }
    }
    false
}

#[inline]
fn is_num_char(c: char) -> bool {
    c.is_ascii_digit()
        || ('０'..='９').contains(&c)
        || matches!(
            c,
            '零' | '〇' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '百' | '千' | '万'
        )
}

/// Everyday non-quantitative Japanese idioms/names containing Kanji number glyphs (`一`, `七`, `十`, `万`, etc.).
const NON_NUMERIC_IDIOMS: &[&str] = &[
    // Interview skits (LLM-written) use these as plain words, not quantities.
    "統一",
    "兆候",
    "前兆",
    "七味唐辛子",
    "七味",
    "三味線",
    "八百長",
    "四苦八苦",
    "千鳥足",
    "千載一遇",
    "十人十色",
    "十中八九",
    "百発百中",
    "百も承知",
    "一期一会",
    "一石二鳥",
    "ワシら二人",
    "万が一",
    "万歳",
    "万全",
    "万能",
    "万年",
    "十二分",
    "十分",
    "一番",
    "一緒",
    "一人",
    "一言",
    "一つ",
    "一旦",
    "一瞬",
    "一杯",
    "一気",
    "一生",
    "一応",
    "一歩",
    "一発",
    "一息",
    "一晩",
    "一筋",
    "一面",
    "一変",
    "一斉",
    "一択",
    "一途",
    "一流",
    "一般",
    "一環",
    "一礼",
    "一蹴",
    "一掃",
    "一新",
    "一転",
    "一線",
    "一目",
    "一直線",
    "一休み",
    "一段落",
    "一安心",
    "二の次",
    "二言目",
    "三言目",
    "一丁目",
];

/// Hardware / tech proper nouns containing digits that are names, not quantitative claims.
const NON_NUMERIC_TECH_TERMS: &[&str] = &[
    "Gefo4060",
    "RTX4060",
    "RTX4090",
    "WebGL2",
    "Q4_K_XL",
    "Q3_K_XL",
    "Qwen4",
    "Qwen3",
    "35B",
    "30B",
    "A3B",
    "4060",
    "M1",
    "M2",
    "M3",
    "M4",
    "M5",
    "M6",
    "3D",
    "2D",
    "4K",
    "8K",
];

fn scrub_non_numeric_tech_terms(s: &str) -> String {
    let mut out = s.to_string();
    for &term in NON_NUMERIC_TECH_TERMS {
        let lower_term = term.to_ascii_lowercase();
        let tlen = lower_term.len();
        let mut res = String::with_capacity(out.len());
        let bytes = out.as_bytes();
        let lower_out = out.to_ascii_lowercase();
        let lbytes = lower_out.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if i + tlen <= bytes.len() && &lbytes[i..i + tlen] == lower_term.as_bytes() {
                let prev_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
                let next_alnum = i + tlen < bytes.len() && bytes[i + tlen].is_ascii_alphanumeric();
                if !prev_alnum && !next_alnum {
                    res.push('◇');
                    i += tlen;
                    continue;
                }
            }
            if let Some(ch) = out[i..].chars().next() {
                res.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        out = res;
    }
    scrub_identifier_and_hex_digits(&out)
}

/// Strict matching (2026-12-17): digits that belong to an identifier or a hex literal are not
/// numeric claims. Examples: `canvas2d`, `2D`, `H264`, `GPT-4`, `v1.3`, `utf8`, `0xd4c4a8`, `#d4c4a8`.
/// A maximal ASCII run of letters/digits/`_` (dots and hyphens join only between two run chars) is
/// blanked when it mixes letters and digits, or when it is a hex colour `#` + 3/4/6/8 hex chars.
fn scrub_identifier_and_hex_digits(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let run_ch = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < n {
        if !run_ch(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < n {
            if run_ch(chars[j]) {
                j += 1;
            } else if (chars[j] == '.' || chars[j] == '-')
                && j + 1 < n
                && run_ch(chars[j + 1])
                && run_ch(chars[j - 1])
            {
                j += 2;
            } else {
                break;
            }
        }
        let run = &chars[start..j];
        let has_alpha = run.iter().any(|c| c.is_ascii_alphabetic());
        let has_digit = run.iter().any(|c| c.is_ascii_digit());
        let hash_colour = start > 0
            && chars[start - 1] == '#'
            && matches!(run.len(), 3 | 4 | 6 | 8)
            && run.iter().all(|c| c.is_ascii_hexdigit());
        // Identifier: a letter comes before a digit (canvas2d, H264, utf8, v1.3), or a bare
        // dimension like `2D` / `3D`. A unit after a number (`0.01W`, `30fps`, `5GB`) stays a number.
        let first_alpha = run.iter().position(|c| c.is_ascii_alphabetic());
        let last_digit = run.iter().rposition(|c| c.is_ascii_digit());
        let letter_before_digit = matches!((first_alpha, last_digit), (Some(a), Some(d)) if a < d);
        let lead_digits = run.iter().take_while(|c| c.is_ascii_digit()).count();
        let dimension = lead_digits > 0
            && lead_digits < run.len()
            && matches!(run[lead_digits], 'D' | 'd')
            && (lead_digits + 1 == run.len() || !run[lead_digits + 1].is_ascii_alphanumeric());
        let _ = (has_alpha, has_digit);
        if letter_before_digit || dimension || hash_colour {
            out.push('◇');
        } else {
            out.extend(run.iter());
        }
        i = j;
    }
    out
}

/// Extract numeric claim values from a scrubbed line.
/// Returns `(parsed_numbers, has_unparsed_kanji_numeral)`.
fn extract_claim_numbers(scrubbed: &str) -> (Vec<f64>, bool) {
    let mut nums = Vec::new();
    let chars: Vec<char> = scrubbed
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else if c == '．' {
                '.'
            } else {
                c
            }
        })
        .collect();

    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut saw_dot = false;
            i += 1;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !saw_dot && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
                    saw_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let tok: String = chars[start..i].iter().collect();
            if let Ok(v) = tok.parse::<f64>() {
                if v.is_finite() {
                    nums.push(v);
                }
            }
        } else {
            i += 1;
        }
    }

    // 「ゼロ」 is not counted as a numeric claim (strict matching, 2026-12-17).
    let rest = scrubbed.to_string();

    // Strip ASCII/fullwidth digits from `rest` and check if any quantitative Kanji numeral remains.
    let no_digits: String = rest
        .chars()
        .map(|c| if c.is_ascii_digit() || ('０'..='９').contains(&c) { '◇' } else { c })
        .collect();
    let has_unparsed_kanji = contains_claim_number(&no_digits);
    (nums, has_unparsed_kanji)
}

fn number_matches_measured(val: f64, measured_facts: &[f64]) -> bool {
    // Strict: equal to a fact as-is. No tolerance, and no floor/ceil/round of any fact.
    measured_facts
        .iter()
        .any(|&f| f.is_finite() && (val - f).abs() <= 1e-9 * val.abs().max(f.abs()).max(1.0))
}

/// Returns `true` if `s` contains any quantitative number (ASCII/fullwidth digits,
/// or quantitative Kanji numerals).
pub fn contains_claim_number(s: &str) -> bool {
    let s = scrub_non_numeric_tech_terms(s);
    if s.chars()
        .any(|c| c.is_ascii_digit() || ('０'..='９').contains(&c))
    {
        return true;
    }

    let mut scrubbed = s;
    for &idiom in NON_NUMERIC_IDIOMS {
        if scrubbed.contains(idiom) {
            scrubbed = scrubbed.replace(idiom, "◇");
        }
    }

    let chars: Vec<char> = scrubbed.chars().collect();
    let is_kanji_num = |c: char| {
        matches!(
            c,
            '零' | '〇' | '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十' | '百' | '千' | '万' | '億' | '兆'
        )
    };
    let is_unit_start = |c: char| {
        matches!(
            c,
            '秒' | '分' | '時' | '日' | '週' | '月' | '年' | '回' | '度' | '人' | '円' | '割'
                | '個' | '本' | '枚' | '件' | '台' | '倍' | '点' | '歳' | '匹' | '杯' | '%'
                | '％' | 'ワ' | 'パ' | 'キ' | 'メ' | 'ギ' | 'デ'
        )
    };

    for i in 0..chars.len() {
        let c = chars[i];
        if !is_kanji_num(c) {
            continue;
        }
        if matches!(c, '零' | '〇' | '百' | '千' | '億' | '兆') {
            return true;
        }
        if let Some(&nx) = chars.get(i + 1) {
            // Multi-character Kanji numeral (`二十`, `三十五`, `一万`, etc.)
            if is_kanji_num(nx) {
                return true;
            }
            // Kanji numeral immediately followed by a quantitative unit/counter (`三時間`, `五秒`, `十回`)
            if is_unit_start(nx) {
                return true;
            }
        }
    }
    false
}

fn strip_llm_fact_markers(raw: &str) -> (String, bool) {
    let mut s = raw.trim().to_string();
    let mut marked_fab = false;
    for marker in [
        "[捏造]",
        "【捏造】",
        "（捏造）",
        "(捏造)",
        FABRICATED_NOTE,
        "（LLMあるある、数値の捏造です）",
        "(LLMあるある、数値の捏造です)",
    ] {
        if s.contains(marker) {
            s = s.replace(marker, "");
            marked_fab = true;
        }
    }
    for marker in ["[実測]", "【実測】", "（実測）", "(実測)"] {
        if s.contains(marker) {
            s = s.replace(marker, "");
        }
    }
    (s.trim().to_string(), marked_fab)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactCheckOutcome {
    Pass {
        dialogue: String,
        subtitle: String,
        fact_status: FactStatus,
        fact_note: String,
        measured_ts: u64,
    },
    Drop {
        reason: &'static str,
    },
}

/// Deterministically validate & annotate an LLM-generated line:
/// - Drops lines where the LLM wrote its own timestamp or `"実測値"` claim.
/// - Substitutes `{TAG}` / `｛TAG｝` slots from `MeasurementBank`; drops if ANY slot (e.g. `{電力}`)
///   cannot be filled or if any placeholder/brace remains.
/// - Drops if a line mixes a `{TAG}` measured slot with extra raw LLM numbers.
/// - Appends `"◯年◯月◯日◯時◯分時点の実測値です"` (using `entry.measured_ts`) for measured lines.
/// - Appends `"LLMあるある、数値の捏造です"` for any LLM number not from `MeasurementBank`.
pub fn factcheck_llm_line(raw_dialogue: &str, bank: &MeasurementBank) -> FactCheckOutcome {
    factcheck_llm_line_with_facts(raw_dialogue, bank, &[], 0)
}

/// Like [`factcheck_llm_line`], additionally accepting a list of program-measured numeric facts
/// (`measured_facts`, stamped at `measured_ts_sec`) supplied by an external orchestrator such as
/// `manzai_loop.py`. If every numeric claim in the line matches `measured_facts` (within rounding),
/// the line is marked [`FactStatus::Measured`]; if any number is invented, [`FactStatus::Fabricated`].
pub fn factcheck_llm_line_with_facts(
    raw_dialogue: &str,
    bank: &MeasurementBank,
    measured_facts: &[f64],
    measured_ts_sec: u64,
) -> FactCheckOutcome {
    let (cleaned, marked_fab) = strip_llm_fact_markers(raw_dialogue);
    if cleaned.is_empty() {
        return FactCheckOutcome::Drop {
            reason: "empty_after_strip",
        };
    }

    if has_llm_authored_datetime_or_measured_claim(&cleaned) {
        return FactCheckOutcome::Drop {
            reason: "llm_wrote_datetime_or_fake_measured",
        };
    }

    // Parse `{...}` and `｛...｝` slots
    let chars: Vec<char> = cleaned.chars().collect();
    let mut substituted = String::with_capacity(cleaned.len() + 16);
    let mut template_without_slots = String::with_capacity(cleaned.len());
    let mut earliest_measured_ts: Option<u64> = None;
    let mut resolved_count = 0usize;
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '{' || ch == '｛' {
            let close_ch = if ch == '{' { '}' } else { '｝' };
            let start_inner = i + 1;
            let mut close_idx = None;
            for (offset, &cand) in chars[start_inner..].iter().enumerate() {
                if cand == close_ch || cand == '}' || cand == '｝' {
                    close_idx = Some(start_inner + offset);
                    break;
                }
                if cand == '{' || cand == '｛' {
                    // Nested `{` -> malformed placeholder
                    return FactCheckOutcome::Drop {
                        reason: "unfilled_placeholder",
                    };
                }
            }
            let Some(end_inner) = close_idx else {
                return FactCheckOutcome::Drop {
                    reason: "unfilled_placeholder",
                };
            };
            let key: String = chars[start_inner..end_inner].iter().collect();
            let Some(entry) = bank.get(&key) else {
                // Unfilled slot (e.g. `{電力}`) -> MUST NOT AIR!
                return FactCheckOutcome::Drop {
                    reason: "unfilled_placeholder",
                };
            };
            substituted.push_str(&entry.value);
            template_without_slots.push('◇');
            earliest_measured_ts = Some(match earliest_measured_ts {
                Some(prev) => prev.min(entry.measured_ts),
                None => entry.measured_ts,
            });
            resolved_count += 1;
            i = end_inner + 1;
        } else if ch == '}' || ch == '｝' {
            return FactCheckOutcome::Drop {
                reason: "unfilled_placeholder",
            };
        } else {
            substituted.push(ch);
            template_without_slots.push(ch);
            i += 1;
        }
    }

    if has_unfilled_placeholder(&substituted) {
        return FactCheckOutcome::Drop {
            reason: "unfilled_placeholder",
        };
    }

    if resolved_count > 0 {
        // Reject mixing a real measured slot with an unverified LLM-authored number or `[捏造]`
        if marked_fab || contains_claim_number(&template_without_slots) {
            return FactCheckOutcome::Drop {
                reason: "mixed_measured_and_fabricated_number",
            };
        }
        let mts = earliest_measured_ts.unwrap_or(1);
        let note = format_jst_measured_note(mts);
        let subtitle = format!("{}\n{}", substituted, note);
        return FactCheckOutcome::Pass {
            dialogue: substituted,
            subtitle,
            fact_status: FactStatus::Measured,
            fact_note: note,
            measured_ts: mts,
        };
    }

    if marked_fab {
        let note = FABRICATED_NOTE.to_string();
        let subtitle = format!("{}\n{}", substituted, note);
        return FactCheckOutcome::Pass {
            dialogue: substituted,
            subtitle,
            fact_status: FactStatus::Fabricated,
            fact_note: note,
            measured_ts: 0,
        };
    }

    let scrubbed = scrub_non_numeric_tech_terms(&substituted);
    if contains_claim_number(&scrubbed) {
        if !measured_facts.is_empty() && measured_ts_sec > 0 {
            let (nums, has_unparsed_kanji) = extract_claim_numbers(&scrubbed);
            if !has_unparsed_kanji
                && !nums.is_empty()
                && nums.iter().all(|&n| number_matches_measured(n, measured_facts))
            {
                let note = format_jst_measured_note(measured_ts_sec);
                let subtitle = format!("{}\n{}", substituted, note);
                return FactCheckOutcome::Pass {
                    dialogue: substituted,
                    subtitle,
                    fact_status: FactStatus::Measured,
                    fact_note: note,
                    measured_ts: measured_ts_sec,
                };
            }
        }
        let note = FABRICATED_NOTE.to_string();
        let subtitle = format!("{}\n{}", substituted, note);
        return FactCheckOutcome::Pass {
            dialogue: substituted,
            subtitle,
            fact_status: FactStatus::Fabricated,
            fact_note: note,
            measured_ts: 0,
        };
    }

    FactCheckOutcome::Pass {
        dialogue: substituted.clone(),
        subtitle: substituted,
        fact_status: FactStatus::None,
        fact_note: String::new(),
        measured_ts: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bank() -> MeasurementBank {
        let mut b = MeasurementBank::new();
        // 2026-12-02 10:29:00 JST == 2026-12-02 01:29:00 UTC == 1796174940
        b.insert("CPU使用率", &["CPU"], "14.2%".into(), 1_796_174_940);
        b.insert("画面運動率", &["運動率"], "3.1%".into(), 1_796_174_940);
        b
    }

    #[test]
    fn injects_measured_value_and_exact_measured_timestamp_not_broadcast_time() {
        let bank = sample_bank();
        let out = factcheck_llm_line("現在のスタジオのCPU負荷は{CPU使用率}なのだ。", &bank);
        match out {
            FactCheckOutcome::Pass {
                dialogue,
                subtitle,
                fact_status,
                fact_note,
                measured_ts,
            } => {
                assert_eq!(fact_status, FactStatus::Measured);
                assert_eq!(measured_ts, 1_796_174_940);
                assert_eq!(dialogue, "現在のスタジオのCPU負荷は14.2%なのだ。");
                assert_eq!(fact_note, "2026年12月2日10時29分時点の実測値です");
                assert_eq!(
                    subtitle,
                    "現在のスタジオのCPU負荷は14.2%なのだ。\n2026年12月2日10時29分時点の実測値です"
                );
            }
            other => panic!("expected Measured Pass, got {:?}", other),
        }
    }

    #[test]
    fn marks_unmarked_llm_numbers_as_fabricated_and_preserves_everyday_idioms() {
        let bank = sample_bank();
        // Unmarked ASCII decimal
        let fab1 = factcheck_llm_line("待機電力は0.01Wしか食っとらんぞ！", &bank);
        match fab1 {
            FactCheckOutcome::Pass {
                dialogue,
                subtitle,
                fact_status,
                ..
            } => {
                assert_eq!(fact_status, FactStatus::Fabricated);
                assert_eq!(dialogue, "待機電力は0.01Wしか食っとらんぞ！");
                assert!(subtitle.ends_with("\nLLMあるある、数値の捏造です"));
            }
            other => panic!("expected Fabricated Pass, got {:?}", other),
        }

        // Unmarked Kanji quantitative number (`三時間`) & `"ゼロ"`
        for line in ["自らの意思で三時間の睡眠を奪ったぞ！"] {
            match factcheck_llm_line(line, &bank) {
                FactCheckOutcome::Pass { fact_status, .. } => {
                    assert_eq!(fact_status, FactStatus::Fabricated, "failed on {}", line);
                }
                other => panic!("expected Fabricated on {}, got {:?}", line, other),
            }
        }

        // Everyday non-numeric idioms (`一番`, `一歩`, `七味唐辛子`, `十分`) stay `FactStatus::None`
        for line in [
            "今夜のおでんが一番うまいんや。",
            "七味唐辛子を一振りで十分ぬるい夜やな。",
            "あと一歩で夜が明けるぞ。",
            "病歴を統一本体にマッピングする。",
            "防御の兆候を、言語で発見する。",
        ] {
            match factcheck_llm_line(line, &bank) {
                FactCheckOutcome::Pass { fact_status, .. } => {
                    assert_eq!(fact_status, FactStatus::None, "false positive on {}", line);
                }
                other => panic!("expected None on {}, got {:?}", line, other),
            }
        }
    }

    #[test]
    fn drops_unfilled_denryoku_placeholder_forged_timestamps_and_mixed_numbers() {
        let bank = sample_bank();

        // Requirement 4: `{電力}` / `｛電力｝` / `<電力>` / `〇〇` must NEVER air
        for bad_slot in [
            "待機電力は{電力}なのだ。",
            "待機電力は｛電力｝なのだ。",
            "消費電力は{未計測データ}です。",
            "今の室温は<室温>度なのだ。",
            "負荷率は〇〇%なのだ。",
            "壊れたカッコ{CPU使用率なのだ。",
        ] {
            assert_eq!(
                factcheck_llm_line(bad_slot, &bank),
                FactCheckOutcome::Drop {
                    reason: "unfilled_placeholder"
                },
                "must drop {}",
                bad_slot
            );
        }

        // Requirement 2: LLM writing its own date/time or `"実測値"` is dropped
        for forged in [
            "2026年12月2日10時30分時点の実測値です。",
            "12月2日のCPU負荷は{CPU使用率}なのだ。",
            "これは14.2%の実測値なのだ。",
        ] {
            assert_eq!(
                factcheck_llm_line(forged, &bank),
                FactCheckOutcome::Drop {
                    reason: "llm_wrote_datetime_or_fake_measured"
                },
                "must drop forged {}",
                forged
            );
        }

        // Mixing measured `{CPU使用率}` with fabricated `99%` is dropped
        assert_eq!(
            factcheck_llm_line("CPUは{CPU使用率}だが魂は99%燃えとる！", &bank),
            FactCheckOutcome::Drop {
                reason: "mixed_measured_and_fabricated_number"
            }
        );
    }

    #[test]
    fn tech_terms_and_external_measured_facts_distinguish_measured_from_fabricated() {
        let bank = MeasurementBank::new();
        let ts = 1_796_174_940;

        // Hardware/tech proper nouns (M1, M6, 3D, 4060) are NOT numeric claims.
        let out_m1 = factcheck_llm_line_with_facts("ワシのM1で3D描いとるんやで", &bank, &[], 0);
        assert!(matches!(
            out_m1,
            FactCheckOutcome::Pass {
                fact_status: FactStatus::None,
                ..
            }
        ));

        // All numbers present in external measured facts -> Measured!
        // 「ゼロ」 is not a numeric claim; 19.8 is spoken at its own precision.
        let out_meas = factcheck_llm_line_with_facts(
            "116行やのに触手ゼロやん、秒速19.8トークンで頑張っとるで",
            &bank,
            &[116.0, 0.0, 19.8],
            ts,
        );
        assert!(matches!(
            out_meas,
            FactCheckOutcome::Pass {
                fact_status: FactStatus::Measured,
                measured_ts,
                ..
            } if measured_ts == ts
        ));

        // Any invented number not in facts -> Fabricated!
        let out_fab = factcheck_llm_line_with_facts(
            "116行書いたけど電気代5000円かかったわ",
            &bank,
            &[116.0, 19.8],
            ts,
        );
        assert!(matches!(
            out_fab,
            FactCheckOutcome::Pass {
                fact_status: FactStatus::Fabricated,
                ..
            }
        ));
    }

    fn status_of(line: &str, facts: &[f64]) -> FactStatus {
        match factcheck_llm_line_with_facts(line, &MeasurementBank::new(), facts, 1_796_174_940) {
            FactCheckOutcome::Pass { fact_status, .. } => fact_status,
            other => panic!("unexpected {:?} for {}", other, line),
        }
    }

    #[test]
    fn strict_digits_in_identifiers_and_hex_are_not_numbers() {
        for line in [
            "canvas2dが紫になっとるで",
            "Canvas2Dの描画やな",
            "2D-styleの線やな",
            "背景は0xd4c4a8やで",
            "背景は#d4c4a8やで",
            "H264で出しとるで",
            "GPT-4みたいやな",
        ] {
            assert_eq!(status_of(line, &[2.0, 4.0, 212.0]), FactStatus::None, "{}", line);
            assert!(!contains_claim_number(line), "{}", line);
        }
        // A real number next to Japanese still counts, and must match a fact.
        assert_eq!(status_of("canvas2dで16進コード言うとるで", &[2.0]), FactStatus::Fabricated);
        assert_eq!(status_of("canvas2dで16進コード言うとるで", &[16.0]), FactStatus::Measured);
        assert_eq!(status_of("3-2で勝ったで", &[]), FactStatus::Fabricated);
    }

    #[test]
    fn strict_zero_word_is_not_a_number() {
        assert!(!contains_claim_number("視聴者数ゼロの夜だな。"));
        assert_eq!(status_of("視聴者数ゼロの夜だな。", &[]), FactStatus::None);
        assert_eq!(status_of("触手ゼロやん", &[0.0]), FactStatus::None);
    }

    #[test]
    fn strict_fact_match_only_at_its_own_precision() {
        assert_eq!(status_of("秒速20トークンやで", &[19.8]), FactStatus::Fabricated);
        assert_eq!(status_of("秒速19トークンやで", &[19.8]), FactStatus::Fabricated);
        assert_eq!(status_of("秒速19.8トークンやで", &[19.8]), FactStatus::Measured);
        assert_eq!(status_of("動きは0.3やで", &[0.34]), FactStatus::Fabricated);
        assert_eq!(status_of("0.35秒やで", &[0.3]), FactStatus::Fabricated);
        assert_eq!(status_of("31.4トークンやで", &[31.4]), FactStatus::Measured);
        assert_eq!(status_of("116行やで", &[116.0]), FactStatus::Measured);
    }
}
