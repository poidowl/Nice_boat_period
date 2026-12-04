//! Flash subtitles: split one utterance's display text into short phrases and time
//! each phrase to the mora onsets of the synthesized speech.

use crate::kuda::parse_moras;

/// Longest phrase in one flash frame. Matches the kai vertical flash cut (`tate_flash.html`).
pub const FLASH_MAX_CHARS: usize = 10;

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

fn is_kana_break(c: char) -> bool {
    matches!(c, '、' | '。' | '！' | '？' | '!' | '?' | '」')
}

fn is_hiragana(c: char) -> bool {
    ('\u{3041}'..='\u{309F}').contains(&c)
}

/// Cuts one clause into flash phrases with the kai vertical flash rule: a phrase ends at
/// punctuation once it has 3 characters, after a case particle once it has 5 (unless kana follows),
/// and at the last kana-to-kanji boundary once it reaches `FLASH_MAX_CHARS`.
fn kai_cut(clause: &str) -> Vec<String> {
    let s: Vec<char> = clause.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out: Vec<Vec<char>> = Vec::new();
    let mut cur: Vec<char> = Vec::new();
    for (ii, &ch) in s.iter().enumerate() {
        let nx = s.get(ii + 1).copied();
        if cur.is_empty() && !out.is_empty() && is_kana_break(ch) {
            out.last_mut().expect("checked non-empty").push(ch);
            continue;
        }
        cur.push(ch);
        let next_is_kana = nx.is_some_and(|n| is_hiragana(n) || n == '\u{30FC}');
        if is_kana_break(ch) && cur.len() >= 3 {
            out.push(std::mem::take(&mut cur));
        } else if cur.len() >= 5 && "はがをにでともへ".contains(ch) && !next_is_kana {
            out.push(std::mem::take(&mut cur));
        } else if cur.len() >= FLASH_MAX_CHARS {
            let k = (3..cur.len()).rev().find(|&j| is_hiragana(cur[j - 1]) && !is_hiragana(cur[j]));
            match k {
                Some(k) => {
                    let rest = cur.split_off(k);
                    out.push(std::mem::replace(&mut cur, rest));
                }
                None => out.push(std::mem::take(&mut cur)),
            }
        }
    }
    if !cur.is_empty() {
        match out.last_mut() {
            Some(last) if cur.len() < 3 => last.extend(cur),
            _ => out.push(cur),
        }
    }
    out.into_iter()
        .map(|p| p.into_iter().collect::<String>())
        .filter(|p| p.chars().any(|c| !matches!(c, '、' | '。' | '！' | '？' | '!' | '?' | '」')))
        .collect()
}

fn display_weight(clause: &str) -> usize {
    clause.chars().filter(|c| !c.is_whitespace() && !is_clause_break(*c)).count().max(1)
}

fn spoken_morae(clause: &str) -> usize {
    parse_moras(clause).iter().filter(|m| m.as_str() != "、").count()
}

pub fn time_at_fraction(frac: f64, mora_starts_ms: &[u32], total_ms: u32) -> u32 {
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
        let pieces = kai_cut(clause);
        let total: usize = pieces.iter().map(|p| p.chars().count()).sum::<usize>().max(1);
        let span = c_end - c_start;
        let mut from = 0usize;
        for text in pieces {
            let offset = (span as u64 * from as u64 / total as u64) as u32;
            let start = (c_start + offset).max(last_start);
            last_start = start;
            from += text.chars().count();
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
        assert_eq!(chunks.len(), 6);
        assert!(chunks.iter().all(|c| c.text.chars().count() <= FLASH_MAX_CHARS));
        assert!(chunks.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
    }

    #[test]
    fn kai_cut_breaks_after_particle_and_at_kana_kanji_boundary() {
        assert_eq!(kai_cut("東京都庁に行くのだ"), vec!["東京都庁に", "行くのだ"]);
        assert_eq!(kai_cut("あいうえおかきくけ漢字語句")[0], "あいうえおかきくけ");
        assert_eq!(kai_cut("まず、"), vec!["まず、"]);
        assert_eq!(kai_cut("。"), Vec::<String>::new());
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
