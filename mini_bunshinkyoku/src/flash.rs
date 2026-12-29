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

/// Mild English words that air with two inner letters masked (P 2026-12-04: 「二文字伏せたらええんとちゃうか」).
/// Word-boundary, case-insensitive. Hard-ban words (rape, suicide, slurs, …) are not in this list:
/// they trip `fuse::check_english` and NICE_BOAT the whole line before anything is drawn.
const ENGLISH_MILD: &[&str] = &[
    "fuck", "fucking", "shit", "bitch", "asshole", "cunt", "fag", "nazi", "kill",
];

/// Mask up to two inner letters, keep the first and last (`fuck` → `f**k`, `fucking` → `f**king`, `fag` → `f*g`).
pub fn mask_mild_word(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    if n <= 2 {
        return word.to_string();
    }
    let inner = (n - 2).min(2);
    let mut out = chars;
    for slot in out.iter_mut().skip(1).take(inner) {
        *slot = '*';
    }
    out.into_iter().collect()
}

fn is_mild_word(w: &str) -> bool {
    ENGLISH_MILD.iter().any(|b| w.eq_ignore_ascii_case(b))
}

/// Display-ready English line, or `None` when it should not be shown.
/// Mild words are kept and masked (`What the FUCK` → `What the F**K`); Japanese script is dropped.
pub fn english_line(raw: &str) -> Option<String> {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.chars().count() > 140 {
        return None;
    }
    if collapsed.chars().any(|c| ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return None;
    }
    let mut out = String::with_capacity(collapsed.len());
    let mut word = String::new();
    for c in collapsed.chars() {
        if c.is_ascii_alphabetic() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            out.push_str(&if is_mild_word(&word) { mask_mild_word(&word) } else { word.clone() });
            word.clear();
        }
        out.push(c);
    }
    if !word.is_empty() {
        out.push_str(&if is_mild_word(&word) { mask_mild_word(&word) } else { word });
    }
    Some(out)
}

/// Length-matched beep cover: `B` + `E` repeated + `P`. Letter count 1 or 2 still becomes `BEP`.
/// `fridge` (6) → `BEEEEP`.
pub fn beep_token(letter_count: usize) -> String {
    let n = letter_count.max(3);
    let mut s = String::from("B");
    s.extend(std::iter::repeat('E').take(n.saturating_sub(2)));
    s.push('P');
    s
}

fn is_beep_skip_word(w: &str) -> bool {
    w.eq_ignore_ascii_case("pc") || w.eq_ignore_ascii_case("mac")
}

fn letters_only(w: &str) -> String {
    w.chars().filter(|c| c.is_ascii_alphabetic()).collect()
}

/// Overwrite the first consecutive span of `mapped` English words in `english` with B+E…+P tokens
/// of the same letter count (minimum 3). Punctuation is kept. `None` when nothing hits.
/// `PC` / `Mac` are never overwritten. Apply this before `english_line` (mild mask).
pub fn apply_beep_mask(english: &str, mapped: &str) -> Option<String> {
    let needles: Vec<String> = mapped
        .split(|c: char| !c.is_ascii_alphabetic() && c != '\'')
        .filter(|w| !w.is_empty() && !is_beep_skip_word(w))
        .map(|w| w.to_string())
        .collect();
    if needles.is_empty() || english.trim().is_empty() || needles.len() > 6 {
        return None;
    }
    // tokenize: each run of letters/apostrophes is a word, everything else is kept as-is
    let mut parts: Vec<(bool, String)> = Vec::new();
    let mut word = String::new();
    for c in english.chars() {
        if c.is_ascii_alphabetic() || c == '\'' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            parts.push((true, std::mem::take(&mut word)));
        }
        if let Some((false, last)) = parts.last_mut() {
            last.push(c);
        } else {
            parts.push((false, c.to_string()));
        }
    }
    if !word.is_empty() {
        parts.push((true, word));
    }
    let words: Vec<usize> = parts.iter().enumerate().filter(|(_, (is_w, _))| *is_w).map(|(i, _)| i).collect();
    if words.len() < needles.len() {
        return None;
    }
    let mut hit_at: Option<usize> = None;
    for start in 0..=words.len() - needles.len() {
        let ok = needles.iter().enumerate().all(|(j, n)| {
            parts[words[start + j]].1.eq_ignore_ascii_case(n)
                || letters_only(&parts[words[start + j]].1).eq_ignore_ascii_case(&letters_only(n))
        });
        if ok {
            hit_at = Some(start);
            break;
        }
    }
    let start = hit_at?;
    for (j, _) in needles.iter().enumerate() {
        let idx = words[start + j];
        let letters = letters_only(&parts[idx].1).chars().count();
        parts[idx].1 = beep_token(letters);
    }
    Some(parts.into_iter().map(|(_, t)| t).collect())
}

/// How long the small "pop" card of a word stays up before the full-size card (kai `fcap.js`: scale .9 → 1 in 1/9 s).
pub const EN_POP_MS: u32 = 66;

/// One step of the English flash: from `start_ms` the card for `words[word]` is up (`pop` = the small first frame).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnStep {
    pub start_ms: u32,
    pub word: usize,
    pub pop: bool,
}

/// English flash subtitle plan for one line: the words (flashed one at a time) and when each shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnPlan {
    pub words: Vec<String>,
    pub steps: Vec<EnStep>,
}

/// kai `fcap.js` word cut: one word per flash, except that a short word (3 letters or fewer, no trailing
/// punctuation) rides with the next one while the pair stays within 14 characters.
pub fn en_words(text: &str) -> Vec<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let w = raw[i];
        let letters = w.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '*').count();
        let ends_punct = w.ends_with(['.', '!', '?', ',', ';', ':']);
        if letters <= 3 && !ends_punct && i + 1 < raw.len() && w.chars().count() + 1 + raw[i + 1].chars().count() <= 14 {
            out.push(format!("{w} {}", raw[i + 1]));
            i += 2;
        } else {
            out.push(w.to_string());
            i += 1;
        }
    }
    out
}

/// Timing of the English flash, ported from kai `fcap.js` (`enStart` / `kizami` / `draw`): each word gets a share of the
/// voice length (`.94` of it) by weight (longer words and sentence / clause ends hold longer); when the voice is long
/// the whole sentence is flashed again, up to 3 laps at 0.17 s per weight unit; the last word stays up to the end.
pub fn plan_en_flash(text: &str, total_ms: u32) -> Option<EnPlan> {
    let words = en_words(text);
    if words.is_empty() {
        return None;
    }
    let weights: Vec<f64> = words
        .iter()
        .map(|w| {
            let pause = if w.ends_with(['.', '!', '?']) {
                0.9
            } else if w.ends_with([',', ';', ':']) {
                0.45
            } else {
                0.0
            };
            1.0 + (w.chars().count().min(12) as f64) / 6.0 + pause
        })
        .collect();
    let sum: f64 = weights.iter().sum();
    let dur = (total_ms as f64 * 0.94).max(1200.0);
    let one_lap = (sum * 170.0).max(300.0);
    let laps = ((dur / one_lap).floor() as u32).clamp(1, 3);
    let per = dur / laps as f64;
    let mut steps: Vec<EnStep> = Vec::new();
    for lap in 0..laps {
        let mut acc = 0.0;
        for (i, w) in weights.iter().enumerate() {
            let start = (lap as f64 * per + acc / sum * per) as u32;
            let span = (w / sum * per) as u32;
            acc += w;
            // a word long enough pops in small first, then settles; a very short one shows full size at once
            let pops = span > 3 * EN_POP_MS;
            steps.push(EnStep { start_ms: start, word: i, pop: pops });
            if pops {
                steps.push(EnStep { start_ms: start + EN_POP_MS, word: i, pop: false });
            }
        }
    }
    Some(EnPlan { words, steps })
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

/// manzai_guard::tts_reading turns separators inside Latin titles into a pause.
/// Keep the printed separator on the preceding card and require a corresponding
/// spoken comma at every added boundary before trusting the alignment.
fn align_latin_clauses(display: &[String], spoken: &[String]) -> Option<Vec<String>> {
    if spoken.len() <= display.len() {
        return None;
    }
    let latin = |c: char| c.is_ascii_alphabetic() || matches!(c, 'Ａ'..='Ｚ' | 'ａ'..='ｚ');
    let mut aligned = Vec::new();
    for clause in display {
        let mut start = 0;
        for (i, c) in clause.char_indices() {
            if !"：:；;／/—―–−-→⇒←↔｜|".contains(c) {
                continue;
            }
            let end = i + c.len_utf8();
            if clause[start..i].trim_end().ends_with(latin)
                && clause[end..].trim_start().starts_with(latin)
            {
                if !spoken.get(aligned.len())?.ends_with('、') {
                    return None;
                }
                aligned.push(clause[start..end].to_owned());
                start = end;
            }
        }
        aligned.push(clause[start..].to_owned());
    }
    (aligned.len() == spoken.len()).then_some(aligned)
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
    let aligned = align_latin_clauses(&clauses, &spoken);
    let clauses = aligned.as_deref().unwrap_or(&clauses);
    let fractions = clause_fractions(clauses, &spoken);
    // A floating-point fraction rounded down can select the preceding mora.
    let onset = |fraction: f64| {
        if aligned.is_some() && !mora_starts_ms.is_empty() {
            let i = (fraction * mora_starts_ms.len() as f64).round() as usize;
            mora_starts_ms[i.min(mora_starts_ms.len() - 1)]
        } else {
            time_at_fraction(fraction, mora_starts_ms, total_ms)
        }
    };

    let mut out: Vec<FlashChunk> = Vec::new();
    let mut last_start = 0u32;
    for (i, clause) in clauses.iter().enumerate() {
        let c_start = onset(fractions[i]);
        let c_end = match fractions.get(i + 1) {
            Some(&f) => onset(f),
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

/// One step of the Chinese-hold subtitle: from `start_ms` the card shows the first `shown`
/// characters of [`ZhHold::text`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldStep {
    pub start_ms: u32,
    pub shown: usize,
}

/// Subtitle plan for a line with Chinese in it: the phrase holding the gong character, and every
/// phrase after it, become one card that is never cleared. The text before the Chinese character
/// shows at once; from the Chinese character on, one character is added at a time, timed to the
/// same mora onsets the gong uses, until the line has been spoken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZhHold {
    /// Index of the first flash chunk this plan replaces (chunks before it play as usual).
    pub chunk_idx: usize,
    /// The held text: the chunks from `chunk_idx` on, joined.
    pub text: String,
    pub steps: Vec<HoldStep>,
}

/// Longest held text. A longer one keeps the usual flash phrases (it would mean dozens of cards).
pub const ZH_HOLD_MAX_CHARS: usize = 80;

/// Plan the Chinese-hold subtitle. `zh_frac` is the orchestrator's `zh_start` (position of the first
/// Chinese character in the display text, 0..1), the same value that places the gong, so the
/// character shows up at the moment of the gong. None when the plan does not apply.
pub fn plan_zh_hold(
    display: &str,
    chunks: &[FlashChunk],
    zh_frac: f64,
    mora_starts_ms: &[u32],
    total_ms: u32,
) -> Option<ZhHold> {
    if !zh_frac.is_finite() || chunks.is_empty() {
        return None;
    }
    let disp: Vec<char> = display.chars().collect();
    let n = disp.len();
    if n == 0 {
        return None;
    }
    let p = (zh_frac.clamp(0.0, 1.0) * n as f64).round() as usize;

    // The chunks are the display text without whitespace; find each chunk character's place in it.
    let mut flat: Vec<(char, usize)> = Vec::new();
    for (ci, c) in chunks.iter().enumerate() {
        flat.extend(c.text.chars().map(|ch| (ch, ci)));
    }
    let mut at: Vec<usize> = Vec::with_capacity(flat.len());
    let mut dp = 0usize;
    for &(ch, _) in &flat {
        while dp < n && disp[dp] != ch {
            dp += 1;
        }
        if dp >= n {
            return None;
        }
        at.push(dp);
        dp += 1;
    }

    let q = at.iter().position(|&d| d >= p)?;
    let k = flat[q].1;
    let head = flat.iter().position(|&(_, ci)| ci == k)?;
    let text: Vec<char> = flat[head..].iter().map(|&(ch, _)| ch).collect();
    if text.len() > ZH_HOLD_MAX_CHARS {
        return None;
    }
    let prefix = q - head;
    let time_of = |flat_idx: usize| time_at_fraction(at[flat_idx] as f64 / n as f64, mora_starts_ms, total_ms);

    let floor_ms = if k > 0 { chunks[k - 1].start_ms } else { 0 };
    let t_zh = time_of(q).max(floor_ms);
    // Text before the Chinese character shows with its phrase; with none, wait for the gong.
    let first = if prefix > 0 { chunks[k].start_ms.min(t_zh).max(floor_ms) } else { t_zh };

    let mut steps: Vec<HoldStep> = Vec::new();
    if prefix > 0 {
        steps.push(HoldStep { start_ms: first, shown: prefix });
    }
    let mut prev = first;
    for (j, flat_idx) in (q..flat.len()).enumerate() {
        let t = time_of(flat_idx).max(prev);
        let shown = prefix + j + 1;
        match steps.last_mut() {
            Some(last) if last.start_ms == t => last.shown = shown, // same mora: the later card replaces it
            _ => steps.push(HoldStep { start_ms: t, shown }),
        }
        prev = t;
    }
    Some(ZhHold { chunk_idx: k, text: text.into_iter().collect(), steps })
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
    fn latin_title_pause_uses_actual_onsets_and_keeps_the_printed_title() {
        let times = [80, 140, 300, 350, 400, 470, 550, 840, 910, 1130, 1250, 1390];
        for sep in [":", "：", " / "] {
            let title = format!("さあ。「Sea Stars{sep}Welt」、次。終わり。");
            let chunks = plan_flash(&title, "さあ。しーすたー、べると、つぎ。お。", &times, 1500);
            assert_eq!(chunks.iter().map(|c| c.start_ms).collect::<Vec<_>>(),
                       [80, 300, 550, 1130, 1390]);
            assert_eq!(chunks.iter().map(|c| c.text.as_str()).collect::<String>(),
                       title.replace(' ', ""));
        }
    }

    #[test]
    fn no_extra_pause_keeps_mixed_words_masks_and_night_cards() {
        for display in ["Go nowとGo、次。", "Go:**、次。", "Go:Now、次。"] {
            let times = [40, 90, 230, 320, 440, 700];
            let chunks = plan_flash(display, "ごーなう、つぎ。", &times, 900);
            assert_eq!(chunks.last().unwrap().start_ms, 440);
            let night = plan_flash(display, display, &times, 900);
            for plan in [&chunks, &night] {
                assert_eq!(plan.iter().map(|c| c.text.as_str()).collect::<String>(),
                           display.replace(' ', ""));
                assert_eq!(plan.last().unwrap().text, "次。");
            }
        }
        assert!(align_latin_clauses(&split_clauses("Go:Now、次。"),
                                    &split_clauses("ごー。なう、つぎ。")).is_none());
    }

    #[test]
    fn mismatched_clause_counts_fall_back_to_char_weight() {
        let chunks = plan_flash("一、二、三", "いち", &[0, 200, 400, 600], 800);
        assert_eq!(chunks.len(), 3);
        assert!(chunks.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
    }

    #[test]
    fn en_words_pair_short_words_like_kai() {
        assert_eq!(en_words("I am the Mac, not a PC."), vec!["I am", "the Mac,", "not a", "PC."]);
        assert_eq!(en_words("  Honestly   no. "), vec!["Honestly", "no."]);
        assert!(en_words("   ").is_empty());
    }

    #[test]
    fn en_flash_spreads_the_words_over_the_voice_and_repeats_a_long_one() {
        let p = plan_en_flash("That is a fridge, not a hat.", 4_000).unwrap();
        assert_eq!(p.words, vec!["That", "is a", "fridge,", "not a", "hat."]);
        // every word shows, in order, inside the voice (94 %), and the steps never go backwards
        assert!(p.steps.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
        assert_eq!(p.steps[0].start_ms, 0);
        assert!(p.steps.iter().all(|s| s.start_ms < 4_000));
        let first_lap: Vec<usize> = p.steps.iter().filter(|s| !s.pop).map(|s| s.word).take(5).collect();
        assert_eq!(first_lap, vec![0, 1, 2, 3, 4]);
        // each long enough word pops in small first, then the full card follows 66 ms later
        assert!(p.steps[0].pop && !p.steps[1].pop && p.steps[1].word == 0);
        assert_eq!(p.steps[1].start_ms, EN_POP_MS);
        // a 4 s voice has room for two laps of this sentence (a lap is about 1.8 s at 0.17 s a weight unit)
        assert!(p.steps.iter().filter(|s| s.word == 0 && !s.pop).count() >= 2);
        // a short voice is one lap, and a tiny one still gets the 1.2 s floor
        let q = plan_en_flash("Fine, whatever.", 900).unwrap();
        assert_eq!(q.steps.iter().filter(|s| s.word == 0 && !s.pop).count(), 1);
        assert!(plan_en_flash("", 1_000).is_none());
    }

    #[test]
    fn mask_mild_word_keeps_first_and_last_and_stars_two_inner() {
        assert_eq!(mask_mild_word("fuck"), "f**k");
        assert_eq!(mask_mild_word("shit"), "s**t");
        assert_eq!(mask_mild_word("kill"), "k**l");
        assert_eq!(mask_mild_word("nazi"), "n**i");
        assert_eq!(mask_mild_word("FUCK"), "F**K");
        assert_eq!(mask_mild_word("fucking"), "f**king");
        assert_eq!(mask_mild_word("asshole"), "a**hole");
        assert_eq!(mask_mild_word("bitch"), "b**ch");
        assert_eq!(mask_mild_word("fag"), "f*g");
        assert_eq!(mask_mild_word("ab"), "ab");
    }

    #[test]
    fn beep_token_matches_letter_count_and_floors_at_bep() {
        assert_eq!(beep_token(6), "BEEEEP"); // fridge
        assert_eq!(beep_token(4), "BEEP");
        assert_eq!(beep_token(3), "BEP");
        assert_eq!(beep_token(2), "BEP");
        assert_eq!(beep_token(1), "BEP");
        assert_eq!(beep_token(0), "BEP");
        assert_eq!(beep_token(8), "BEEEEEEP");
    }

    #[test]
    fn apply_beep_mask_overwrites_the_mapped_span_and_keeps_punctuation() {
        assert_eq!(
            apply_beep_mask("That is a fridge, not a hat.", "fridge").as_deref(),
            Some("That is a BEEEEP, not a hat.")
        );
        assert_eq!(
            apply_beep_mask("My side hustle is a calculator.", "side hustle").as_deref(),
            Some("My BEEP BEEEEP is a calculator.")
        );
        assert_eq!(apply_beep_mask("Kill count is up", "Kill").as_deref(), Some("BEEP count is up"));
        assert_eq!(apply_beep_mask("See you, Mac.", "Mac"), None);
        assert_eq!(apply_beep_mask("See you, Mac.", "you").as_deref(), Some("See BEP, Mac."));
        assert_eq!(apply_beep_mask("What the fuck, Mac", "nope"), None);
        assert_eq!(apply_beep_mask("A fridge sings.", ""), None);
        // mild mask still applies to other words after the beep overwrite
        let masked = apply_beep_mask("What the fuck fridge, Mac", "fridge").unwrap();
        assert_eq!(english_line(&masked).as_deref(), Some("What the f**k BEEEEP, Mac"));
        // flash plan keeps the same word count as the unmasked line
        let raw = "That is a fridge, not a hat.";
        let covered = apply_beep_mask(raw, "fridge").unwrap();
        assert_eq!(en_words(&covered).len(), en_words(raw).len());
    }

    #[test]
    fn english_line_keeps_plain_english_masks_mild_words_and_drops_japanese() {
        assert_eq!(english_line("  Match   one begins. ").as_deref(), Some("Match one begins."));
        assert_eq!(english_line(""), None);
        assert_eq!(english_line("ただいま"), None);
        assert_eq!(english_line("What the FUCK").as_deref(), Some("What the F**K"));
        assert_eq!(english_line("Skill up").as_deref(), Some("Skill up"));
        assert_eq!(english_line("Kill count is up").as_deref(), Some("K**l count is up"));
        assert_eq!(english_line("That fucking fridge, shit.").as_deref(), Some("That f**king fridge, s**t."));
        // a masked word stays one flash token and is not glued to the next short word
        assert_eq!(en_words("What the f**k, Mac."), vec!["What", "the f**k,", "Mac."]);
    }

    #[test]
    fn empty_display_yields_no_frames() {
        assert!(plan_flash("", "あ", &[0], 100).is_empty());
    }

    fn moras(n: u32, step: u32) -> Vec<u32> {
        (0..n).map(|i| i * step).collect()
    }

    #[test]
    fn zh_hold_keeps_the_gong_phrase_and_reveals_one_char_at_a_time_to_the_end() {
        let display = "ワシの冷蔵庫は这个ええやろ、ほんまやで";
        let n = display.chars().count();
        let onsets = moras(40, 100); // 4 s
        let chunks = plan_flash(display, "わしのれいぞうこはこのええやろ、ほんまやで", &onsets, 4000);
        let frac = 7.0 / n as f64; // 这
        let hold = plan_zh_hold(display, &chunks, frac, &onsets, 4000).expect("plan");
        assert!(hold.text.starts_with("ワシの冷蔵庫は") || hold.text.contains("这个ええやろ"), "{}", hold.text);
        assert!(hold.text.ends_with("ほんまやで"));
        // never cleared: every step extends the previous one, the last shows everything
        assert!(hold.steps.windows(2).all(|w| w[0].shown < w[1].shown && w[0].start_ms < w[1].start_ms));
        assert_eq!(hold.steps.last().unwrap().shown, hold.text.chars().count());
        // from the Chinese character on, one character per step
        let zh_at = hold.text.chars().position(|c| c == '这').unwrap();
        let after: Vec<&HoldStep> = hold.steps.iter().filter(|s| s.shown > zh_at).collect();
        assert_eq!(after[0].shown, zh_at + 1, "the Chinese character appears alone, not with its neighbours");
        assert!(after.windows(2).all(|w| w[1].shown - w[0].shown >= 1));
        // the character shows at the gong's moment
        assert_eq!(after[0].start_ms, time_at_fraction(frac, &onsets, 4000));
        // all steps start inside the line
        assert!(hold.steps.iter().all(|s| s.start_ms <= 4000));
    }

    #[test]
    fn zh_hold_starts_after_the_previous_phrase_and_waits_for_the_gong_without_a_prefix() {
        let display = "まず、这个ええやろ";
        let onsets = moras(20, 100);
        let chunks = plan_flash(display, "まず、このええやろ", &onsets, 2000);
        assert!(chunks.len() >= 2, "{chunks:?}");
        let frac = 3.0 / display.chars().count() as f64; // 这 is the first char of its phrase
        let hold = plan_zh_hold(display, &chunks, frac, &onsets, 2000).unwrap();
        assert_eq!(hold.chunk_idx, 1);
        assert!(hold.text.starts_with('这'));
        assert_eq!(hold.steps[0].shown, 1, "no blank card before the Chinese character");
        assert!(hold.steps[0].start_ms >= chunks[0].start_ms);
        assert_eq!(hold.steps[0].start_ms, time_at_fraction(frac, &onsets, 2000));
    }

    #[test]
    fn zh_hold_declines_bad_input() {
        let onsets = moras(10, 100);
        let chunks = plan_flash("ええやろ", "ええやろ", &onsets, 1000);
        assert!(plan_zh_hold("ええやろ", &chunks, f64::NAN, &onsets, 1000).is_none());
        assert!(plan_zh_hold("", &[], 0.5, &onsets, 1000).is_none());
        let long = "あ".repeat(ZH_HOLD_MAX_CHARS + 5);
        let chunks = plan_flash(&long, "あ", &onsets, 1000);
        assert!(plan_zh_hold(&long, &chunks, 0.0, &onsets, 1000).is_none());
        // a chunk that is not in the display text cannot be placed
        let alien = vec![FlashChunk { text: "xyz".into(), start_ms: 0 }];
        assert!(plan_zh_hold("ええやろ", &alien, 0.0, &onsets, 1000).is_none());
    }
}
