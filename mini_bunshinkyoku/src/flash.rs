//! Flash subtitles: split one utterance's display text into short phrases and time
//! each phrase to the mora onsets of the synthesized speech.

use crate::kuda::parse_moras;

/// Widest phrase shown in one flash frame (two rows of 14 characters on the card).
pub const FLASH_MAX_CHARS: usize = 28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlashChunk {
    pub text: String,
    pub start_ms: u32,
}

/// Stopgap for English lines, which the Japanese fuse does not inspect. Matched per word, case-insensitively.
const ENGLISH_BLOCKLIST: &[&str] = &[
    "fuck", "fucking", "shit", "bitch", "asshole", "cunt", "dick", "nigger", "nigga", "faggot", "fag",
    "retard", "retarded", "nazi", "porn", "rape", "suicide", "kill",
];

/// Display-ready English line from a skit tail, or `None` when it should not be shown.
pub fn english_line(raw: &str) -> Option<String> {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.chars().count() > 120 {
        return None;
    }
    if collapsed.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return None;
    }
    let blocked = collapsed
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| ENGLISH_BLOCKLIST.iter().any(|b| w.eq_ignore_ascii_case(b)));
    if blocked {
        return None;
    }
    Some(collapsed)
}

fn is_clause_break(c: char) -> bool {
    matches!(c, '、' | '。' | '！' | '？' | '!' | '?' | '\n')
}

fn split_clauses(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    for c in text.chars() {
        if c == '\n' {
            flush_clause(&mut out, &mut buf);
            continue;
        }
        buf.push(c);
        if is_clause_break(c) {
            flush_clause(&mut out, &mut buf);
        }
    }
    flush_clause(&mut out, &mut buf);
    out
}

fn flush_clause(out: &mut Vec<String>, buf: &mut String) {
    let t = buf.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    buf.clear();
}

fn display_weight(clause: &str) -> usize {
    clause.chars().filter(|c| !c.is_whitespace() && !is_clause_break(*c)).count().max(1)
}

fn spoken_morae(clause: &str) -> usize {
    parse_moras(clause).iter().filter(|m| m.as_str() != "、").count()
}

fn time_at_fraction(frac: f64, mora_starts_ms: &[u32], total_ms: u32) -> u32 {
    if mora_starts_ms.is_empty() {
        return (frac.clamp(0.0, 1.0) * total_ms as f64) as u32;
    }
    let last = mora_starts_ms.len() - 1;
    let idx = ((frac.clamp(0.0, 1.0) * mora_starts_ms.len() as f64).floor() as usize).min(last);
    mora_starts_ms[idx]
}

/// Clause start times as fractions of the utterance. Uses the spoken mora count per clause
/// when the spoken and display texts break into the same number of clauses, and display
/// character weight otherwise.
fn clause_fractions(display: &[String], spoken: &[String]) -> Vec<f64> {
    let (weights, total): (Vec<usize>, usize) = if display.len() == spoken.len() {
        let w: Vec<usize> = spoken.iter().map(|k| spoken_morae(k)).collect();
        if w.iter().sum::<usize>() > 0 {
            let total = w.iter().sum();
            (w, total)
        } else {
            let w: Vec<usize> = display.iter().map(|d| display_weight(d)).collect();
            let total = w.iter().sum();
            (w, total)
        }
    } else {
        let w: Vec<usize> = display.iter().map(|d| display_weight(d)).collect();
        let total = w.iter().sum();
        (w, total)
    };
    let mut acc = 0usize;
    weights
        .iter()
        .map(|w| {
            let f = acc as f64 / total.max(1) as f64;
            acc += w;
            f
        })
        .collect()
}

/// Plan flash frames for one utterance. `mora_starts_ms` are the onsets of each spoken mora
/// on the same timeline as the PCM, and `total_ms` is the clip length.
pub fn plan_flash(
    display: &str,
    spoken_kana: &str,
    mora_starts_ms: &[u32],
    total_ms: u32,
) -> Vec<FlashChunk> {
    let clauses = split_clauses(display);
    if clauses.is_empty() {
        return Vec::new();
    }
    let spoken = split_clauses(spoken_kana);
    let fractions = clause_fractions(&clauses, &spoken);

    let mut out: Vec<FlashChunk> = Vec::new();
    let mut last_start = 0u32;
    for (i, clause) in clauses.iter().enumerate() {
        let c_start = time_at_fraction(fractions[i], mora_starts_ms, total_ms);
        let c_end = match fractions.get(i + 1) {
            Some(&f) => time_at_fraction(f, mora_starts_ms, total_ms),
            None => total_ms,
        }
        .max(c_start);
        let chars: Vec<char> = clause.chars().collect();
        let pieces = chars.len().div_ceil(FLASH_MAX_CHARS).max(1);
        let piece_len = chars.len().div_ceil(pieces).max(1);
        let span = c_end - c_start;
        for p in 0..pieces {
            let from = p * piece_len;
            if from >= chars.len() {
                break;
            }
            let to = (from + piece_len).min(chars.len());
            let text: String = chars[from..to].iter().collect();
            let offset = (span as u64 * from as u64 / chars.len() as u64) as u32;
            let start = (c_start + offset).max(last_start);
            last_start = start;
            out.push(FlashChunk { text, start_ms: start });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_clauses_and_drops_newlines() {
        assert_eq!(
            split_clauses("まず、確認するのだ。\n次は電力！"),
            vec!["まず、", "確認するのだ。", "次は電力！"]
        );
    }

    #[test]
    fn long_clause_is_cut_into_flash_sized_pieces() {
        let long = "あ".repeat(60);
        let chunks = plan_flash(&long, "あ", &[0, 100, 200], 1000);
        assert_eq!(chunks.len(), 3);
        assert!(chunks.iter().all(|c| c.text.chars().count() <= FLASH_MAX_CHARS));
        assert!(chunks.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
    }

    #[test]
    fn clause_starts_follow_mora_onsets_when_clause_counts_match() {
        let onsets: Vec<u32> = (0..13).map(|i| i * 100).collect();
        let chunks = plan_flash("まず、次は電力なのだ。", "まず、つぎはでんりょくなのだ。", &onsets, 1300);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].text, "まず、");
        assert_eq!(chunks[0].start_ms, 0);
        assert_eq!(chunks[1].text, "次は電力なのだ。");
        assert_eq!(chunks[1].start_ms, 200);
    }

    #[test]
    fn mismatched_clause_counts_fall_back_to_char_weight() {
        let chunks = plan_flash("一、二、三", "いち", &[0, 200, 400, 600], 800);
        assert_eq!(chunks.len(), 3);
        assert!(chunks.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
    }

    #[test]
    fn english_line_keeps_plain_english_and_drops_blocked_or_japanese() {
        assert_eq!(english_line("  Match   one begins. ").as_deref(), Some("Match one begins."));
        assert_eq!(english_line(""), None);
        assert_eq!(english_line("ただいま"), None);
        assert_eq!(english_line("What the FUCK"), None);
        assert_eq!(english_line("Skill up").as_deref(), Some("Skill up"));
        assert_eq!(english_line("Kill count is up"), None);
    }

    #[test]
    fn empty_display_yields_no_frames() {
        assert!(plan_flash("", "あ", &[0], 100).is_empty());
    }
}
