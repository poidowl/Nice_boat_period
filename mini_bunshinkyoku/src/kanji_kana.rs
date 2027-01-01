//! Zero-dependency Kanji & number -> Hiragana reading converter for `tokiko` (`kuda`).
//!
//! - Pre-normalizes station beep words (`落とし前` -> `おとしまえ`, `スジを通す` -> `すじをとおす`, etc.)
//!   so mora-span beep splicing never misses when kanji appears on the reading side.
//! - Converts ASCII/fullwidth numbers (`0..=99999`), thousands commas (`17,502`), and decimal
//!   points sandwiched between digits (`0.01W` -> `ぜろてんぜろいちわっと`, `3.14` -> `さんてんいちよん`)
//!   while preserving non-decimal periods (`37.`) as sentence pauses.
//! - On macOS, uses OS-native `CoreFoundation.framework` (`CFStringTokenizer` + `Latin-Hiragana`)
//!   selectively on tokens containing CJK ideographs, preserving particles (`は`/`を`/`へ`) and punctuation.

#[inline]
pub fn contains_kanji(s: &str) -> bool {
    s.chars().any(is_kanji_char)
}

#[inline]
pub fn is_kanji_char(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{F900}'..='\u{FAFF}'
            | '々'
            | '〆'
            | 'ヵ'
            | 'ヶ'
    )
}

/// Refuse known lost readings and unresolved ideographs before feeding a lossy mora parser.
pub fn validate_manzai_reading(subtitle: &str, reading: &str) -> Result<(), String> {
    if let Some(ch) = reading.chars().find(|&ch| is_kanji_char(ch)) {
        return Err(format!("manzai_reading_unresolved: U+{:04X}", ch as u32));
    }
    const TRACKED: &[(&str, &[&str])] = &[
        ("溶鉄", &["ヨ", "ー", "テ", "ツ"]),
        ("溶鋼", &["ヨ", "ー", "コ", "ー"]),
        ("溶銑", &["ヨ", "ー", "セ", "ン"]),
        ("溶銅", &["ヨ", "ー", "ド", "ー"]),
        ("鍛鉄", &["タ", "ン", "テ", "ツ"]),
    ];
    let mut moras_cache: Option<Vec<String>> = None;
    for &(word, needle) in TRACKED {
        let required = subtitle.matches(word).count();
        if required == 0 {
            continue;
        }
        let moras = moras_cache.get_or_insert_with(|| crate::kuda::parse_moras(reading));
        let read = moras
            .windows(needle.len())
            .filter(|w| w.iter().zip(needle.iter()).all(|(a, b)| a == b))
            .count();
        if read < required {
            return Err(format!("manzai_reading_missing: {word} ({read}/{required})"));
        }
    }
    Ok(())
}

/// Convert arbitrary Japanese text (including kanji, katakana, and numbers) into `kuda`-ready kana,
/// preserving punctuation (`、`, `。`, `！`, `？`, `ー`) and particle orthography.
pub fn to_spoken_hiragana(input: &str) -> String {
    to_spoken_core(input)
}

/// Marker for a topic particle は (rendered `わ`) / direction particle へ (rendered `え`).
/// Private-use code points: they survive the kanji tokenizer as ordinary non-kanji symbols.
const MARK_WA: char = '\u{E0F0}';
const MARK_E: char = '\u{E0F1}';

/// Same as [`to_spoken_hiragana`], but additionally rewrites *particle* は -> わ and へ -> え so the
/// TTS says "wa"/"e" (`ボケはまっく` -> `ぼけわまっく`). Intended ONLY for the audio path:
/// the fuse keeps inspecting the plain `to_spoken_hiragana` output, so ban detection and beep
/// readings never see the rewritten text.
///
/// The decision is made on the *original* text (before kanji/katakana are flattened to
/// hiragana) because the character in front of は is the best evidence of a particle:
/// kanji / katakana / Latin / closing quote + は is virtually always the topic particle.
/// After plain hiragana only a conservative whitelist applies (see [`mark_particles`]).
/// If the tokenizer swallows a marker (macOS CFStringTokenizer), fall back to the plain reading.
pub fn to_spoken_hiragana_tts(input: &str) -> String {
    let (marked, n) = mark_particles(input);
    if n == 0 {
        return to_spoken_core(input);
    }
    let out = to_spoken_core(&marked);
    let kept = out.chars().filter(|&c| c == MARK_WA || c == MARK_E).count();
    if kept != n {
        return to_spoken_core(input);
    }
    out.chars()
        .map(|c| match c {
            MARK_WA => 'わ',
            MARK_E => 'え',
            o => o,
        })
        .collect()
}

fn is_strong_particle_prev(c: char) -> bool {
    is_kanji_char(c)
        || ('ァ'..='ヶ').contains(&c)
        || c == 'ー'
        || c.is_ascii_alphanumeric()
        || ('Ａ'..='Ｚ').contains(&c)
        || ('ａ'..='ｚ').contains(&c)
        || ('０'..='９').contains(&c)
        || matches!(c, '」' | '』' | '）' | ')' | '】' | '］' | ']' | '"' | '”' | '〉' | '》')
}

fn is_pause_char(c: char) -> bool {
    matches!(
        c,
        '、' | '。' | '！' | '？' | '!' | '?' | '…' | ',' | '.' | '，' | '．' | ' ' | '　' | '\n' | '/' | '|' | '｜' | '〜' | '~' | '」' | '』' | '）' | ')'
    )
}

fn chars_end_with(prefix: &[char], suffixes: &[&str]) -> bool {
    suffixes.iter().any(|w| {
        let wc: Vec<char> = w.chars().collect();
        prefix.len() >= wc.len() && prefix[prefix.len() - wc.len()..] == wc[..]
    })
}

fn chars_start_with(rest: &[char], prefixes: &[&str]) -> bool {
    prefixes.iter().any(|w| {
        let wc: Vec<char> = w.chars().collect();
        rest.len() >= wc.len() && rest[..wc.len()] == wc[..]
    })
}

/// Hiragana words that are (almost) always followed by the topic particle は.
const WA_AFTER_WORDS: &[&str] = &[
    "これ", "それ", "あれ", "どれ", "ここ", "そこ", "あそこ", "どこ", "こっち", "そっち", "あっち", "どっち",
    "こちら", "そちら", "あちら", "どちら", "わし", "ぼく", "おれ", "うち", "わたし", "あたし", "あなた",
    "あんた", "きみ", "おまえ", "あいつ", "こいつ", "そいつ", "だれ", "なに", "いま", "きょう", "あした",
    "きのう", "けさ", "さっき", "じぶん", "みんな", "ぼくら", "おれら", "わたしら", "あんたら", "こと",
    "とき", "ところ", "わけ", "ほう", "まっく", "ぴーしー", "まるみっつ", "ぬくみ", "ろぼ",
    // adverbial / case-like endings that take は ("まずは", "それだけは", "ここからは")
    "から", "まで", "より", "だけ", "ほど", "なんか", "まず",
];

/// Words that may follow `のは` for it to read as nominalizer + topic は.
const WA_AFTER_NO_FOLLOW: &[&str] = &[
    "ええ", "いい", "よい", "あかん", "だめ", "ちゃう", "ちがう", "ほんま", "ほんと", "もう", "まだ", "ちょっと",
    "めっちゃ", "めちゃ", "なぜ", "なんで", "どう", "どない", "そう", "こう", "ああ", "そんな", "こんな",
    "あんな", "おまえ", "あんた", "きみ", "わし", "ぼく", "おれ", "これ", "それ", "あれ", "ここ", "そこ",
    "いつ", "だれ", "なに", "なん", "すご", "あほ", "ばか", "やっぱ", "さすが", "よく", "かなり", "おもろ",
    "おもし", "つら", "つまら", "ひど", "きつ", "むずかし", "むり", "たいへん", "だいじ", "たいせつ", "えらい",
];

/// Locative words that take direction へ.
const E_AFTER_WORDS: &[&str] = &[
    "ここ", "そこ", "あそこ", "どこ", "こっち", "そっち", "あっち", "どっち", "こちら", "そちら", "あちら",
    "どちら", "うち", "ほう", "みんな",
];

/// Lexical continuations that must NOT be treated as particle + word even after kanji/katakana.
const WA_LEXICAL_FOLLOW: &[&str] = &["はしゃぎ", "はしゃぐ", "はしゃい", "はじめ", "はじま", "はんぱ", "はんぶん", "はんたい", "はんめん"];
const E_LEXICAL_FOLLOW: &[&str] = &["へん", "へや", "へそ", "へび", "へた", "へこ", "へら", "へる", "へっ"];

/// Returns `(text with particle markers, marker count)`. Conservative by design: when unsure
/// the character is left alone (status quo: は stays "ha", へ stays "he").
fn mark_particles(input: &str) -> (String, usize) {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 8);
    let mut n = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let rest = &chars[i + 1..];
        let end_or_pause = rest.first().map_or(true, |&r| is_pause_char(r));
        let strong = prev.map_or(false, is_strong_particle_prev);
        let mark = match c {
            'は' => {
                let laugh = prev == Some('は')
                    || prev == Some('っ')
                    || prev == Some('ッ')
                    || rest.first() == Some(&'は');
                if laugh || prev.is_none() {
                    false
                } else if strong {
                    !chars_start_with(&chars[i..], WA_LEXICAL_FOLLOW)
                } else {
                    let pre = &chars[..i];
                    let pv = prev.unwrap_or(' ');
                    // こんにちは / こんばんは anywhere in the line
                    if chars_end_with(pre, &["こんにち", "こんばん"]) {
                        true
                    } else if end_or_pause {
                        // sentence/phrase-final は after kana: ほぼ助詞 (はな|は、 etc. is still は,
                        // lexical *ending* は like うは are covered by the laugh guard above)
                        true
                    } else if pv == 'の' {
                        chars_start_with(rest, WA_AFTER_NO_FOLLOW)
                    } else if matches!(pv, 'に' | 'で' | 'と' | 'て' | 'ず' | 'へ') {
                        // には / では / とは / ては ... but not a following 早い (ほんとにはやい)
                        // or 入る (部屋にはいる / ではいって), which are the usual lexical は-words.
                        !chars_start_with(
                            rest,
                            &["やい", "やく", "やっ", "やさ", "いる", "いっ", "いり", "いれ", "いら"],
                        )
                    } else {
                        chars_end_with(pre, WA_AFTER_WORDS)
                    }
                }
            }
            'へ' => {
                if prev.is_none() || prev == Some('へ') || rest.first() == Some(&'へ') {
                    false
                } else if strong {
                    !chars_start_with(&chars[i..], E_LEXICAL_FOLLOW)
                } else if end_or_pause {
                    true
                } else {
                    chars_end_with(&chars[..i], E_AFTER_WORDS)
                }
            }
            _ => false,
        };
        if mark {
            out.push(if c == 'は' { MARK_WA } else { MARK_E });
            n += 1;
        } else {
            out.push(c);
        }
    }
    (out, n)
}

fn to_spoken_core(input: &str) -> String {
    if input.trim().is_empty() {
        return String::new();
    }
    // 1. Deterministic pre-replacements for station beep phrases & common broadcast terms.
    //    Ordered longest-match-first so conjugated `スジを通す` (`通している`, `通した`, `通せ`,
    //    `通さん`, `通そう`, plus `筋`/`すじ` and quoted `「スジ」を通...`) always resolve to
    //    exact `kuda` hiragana readings on both macOS and Linux.
    let pre = input
        .replace("落とし前", "おとしまえ")
        .replace("おとし前", "おとしまえ")
        .replace("スジを通そう", "すじをとおそう")
        .replace("筋を通そう", "すじをとおそう")
        .replace("すじを通そう", "すじをとおそう")
        .replace("スジを通す", "すじをとおす")
        .replace("筋を通す", "すじをとおす")
        .replace("すじを通す", "すじをとおす")
        .replace("スジを通し", "すじをとおし")
        .replace("筋を通し", "すじをとおし")
        .replace("すじを通し", "すじをとおし")
        .replace("スジを通せ", "すじをとおせ")
        .replace("筋を通せ", "すじをとおせ")
        .replace("すじを通せ", "すじをとおせ")
        .replace("スジを通さ", "すじをとおさ")
        .replace("筋を通さ", "すじをとおさ")
        .replace("すじを通さ", "すじをとおさ")
        .replace("スジを通そ", "すじをとおそ")
        .replace("筋を通そ", "すじをとおそ")
        .replace("すじを通そ", "すじをとおそ")
        .replace("「筋」", "「すじ」")
        .replace("『筋』", "『すじ』")
        .replace("筋を", "すじを")
        .replace("」を通そう", "」をとおそう")
        .replace("」を通す", "」をとおす")
        .replace("」を通し", "」をとおし")
        .replace("」を通せ", "」をとおせ")
        .replace("」を通さ", "」をとおさ")
        .replace("」を通そ", "」をとおそ")
        .replace("を通そう", "をとおそう")
        .replace("を通す", "をとおす")
        .replace("を通し", "をとおし")
        .replace("を通せ", "をとおせ")
        .replace("を通さ", "をとおさ")
        .replace("を通そ", "をとおそ")
        .replace("カチコミ", "かちこみ")
        .replace("殴り込み", "かちこみ")
        .replace("シノギ", "しのぎ")
        .replace("ロボアンカ", "ろぼあんか")
        .replace("文心局", "ぶんしんきょく")
        .replace("赤馬紅羊劫", "せきばこうようごう")
        .replace("溶鉄", "ようてつ")
        .replace("溶鋼", "ようこう")
        .replace("溶銑", "ようせん")
        .replace("溶銅", "ようどう")
        .replace("鍛鉄", "たんてつ")
        .replace("画面運動率", "がめんうんどうりつ")
        .replace("運動率", "うんどうりつ")
        .replace("使用率", "しようりつ")
        .replace("使用量", "しようりょう")
        .replace("空き容量", "あきようりょう")
        .replace("稼働時間", "かどうじかん")
        .replace("同時視聴", "どうじしちょう")
        .replace("登録者数", "とうろくしゃすう")
        .replace("総再生数", "そうさいせいすう")
        .replace("累計発話数", "るいけいはつわすう")
        .replace("発話数", "はつわすう")
        .replace("負荷", "ふか")
        .replace("Wi-Fi", "わいふぁい")
        .replace("YouTube", "ゆーちゅーぶ")
        .replace("OBS", "おーびーえす")
        .replace("CPU", "しーぴーゆー")
        .replace("GPU", "じーぴーゆー")
        .replace("RAM", "らむ")
        .replace("M1", "えむわん")
        .replace("USB", "ゆーえすびー")
        .replace("SNS", "えすえぬえす")
        .replace("BGM", "びーじーえむ")
        .replace("LLM", "えるえるえむ")
        .replace("GHz", "ぎがへるつ")
        .replace("MHz", "めがへるつ")
        .replace("kHz", "きろへるつ")
        .replace("Hz", "へるつ")
        .replace("TB", "てらばいと")
        .replace("GB", "ぎがばいと")
        .replace("MB", "めがばいと")
        .replace("KB", "きろばいと")
        .replace("AI", "えーあい")
        .replace("MV", "えむぶい")
        .replace("TV", "てれび")
        .replace("PC", "ぴーしー")
        .replace("CM", "しーえむ")
        .replace("SE", "えすいー")
        .replace("OK", "おっけー")
        .replace("NG", "えぬじー")
        .replace("Rust", "らすと")
        .replace("ERRORS", "えらー")
        .replace("Errors", "えらー")
        .replace("errors", "えらー")
        .replace("ERROR", "えらー")
        .replace("Error", "えらー")
        .replace("error", "えらー")
        .replace('%', "ぱーせんと")
        .replace('％', "ぱーせんと")
        .replace('℃', "ど");

    // 2. Expand ASCII integer runs into Japanese hiragana readings
    let num_expanded = expand_ascii_numbers(&pre);

    // 3. Convert any remaining CJK kanji tokens via OS tokenizer (macOS CoreFoundation)
    let kanji_resolved = if contains_kanji(&num_expanded) {
        convert_kanji_tokens(&num_expanded)
    } else {
        num_expanded
    };

    // 4. Normalize fullwidth katakana -> hiragana (preserving `ー`)
    katakana_to_hiragana(&kanji_resolved)
}

fn katakana_to_hiragana(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if ('ァ'..='ヶ').contains(&c) {
            out.push(char::from_u32((c as u32) - 0x60).unwrap_or(c));
        } else if ('０'..='９').contains(&c) {
            let d = (c as u32) - ('０' as u32);
            out.push_str(digit_kana(d));
        } else {
            out.push(c);
        }
    }
    out
}

fn digit_kana(d: u32) -> &'static str {
    match d {
        0 => "ぜろ",
        1 => "いち",
        2 => "に",
        3 => "さん",
        4 => "よん",
        5 => "ご",
        6 => "ろく",
        7 => "なな",
        8 => "はち",
        9 => "きゅう",
        _ => "",
    }
}

fn small_int_to_kana(mut n: u64) -> String {
    if n == 0 {
        return String::from("ぜろ");
    }
    let mut out = String::new();
    if n >= 10_000 {
        let man = n / 10_000;
        n %= 10_000;
        if man == 1 {
            out.push_str("いちまん");
        } else {
            out.push_str(&small_int_to_kana(man));
            out.push_str("まん");
        }
    }
    if n >= 1_000 {
        let sen = n / 1_000;
        n %= 1_000;
        match sen {
            1 => out.push_str("せん"),
            3 => out.push_str("さんぜん"),
            8 => out.push_str("はっせん"),
            d => {
                out.push_str(digit_kana(d as u32));
                out.push_str("せん");
            }
        }
    }
    if n >= 100 {
        let hyaku = n / 100;
        n %= 100;
        match hyaku {
            1 => out.push_str("ひゃく"),
            3 => out.push_str("さんびゃく"),
            6 => out.push_str("ろっぴゃく"),
            8 => out.push_str("はっぴゃく"),
            d => {
                out.push_str(digit_kana(d as u32));
                out.push_str("ひゃく");
            }
        }
    }
    if n >= 10 {
        let ju = n / 10;
        n %= 10;
        if ju == 1 {
            out.push_str("じゅう");
        } else {
            out.push_str(digit_kana(ju as u32));
            out.push_str("じゅう");
        }
    }
    if n > 0 {
        out.push_str(digit_kana(n as u32));
    }
    out
}

fn is_thousands_comma(raw: &[char], idx: usize) -> bool {
    if raw[idx] != ',' || idx == 0 || idx + 3 >= raw.len() {
        return false;
    }
    if !(raw[idx + 1].is_ascii_digit()
        && raw[idx + 2].is_ascii_digit()
        && raw[idx + 3].is_ascii_digit())
    {
        return false;
    }
    if raw.get(idx + 4).map_or(false, |c| c.is_ascii_digit()) {
        return false;
    }
    let mut back = idx;
    let mut pre_digits = 0usize;
    while back > 0 && raw[back - 1].is_ascii_digit() {
        back -= 1;
        pre_digits += 1;
    }
    if !(1..=3).contains(&pre_digits) {
        return false;
    }
    if back > 0 && matches!(raw[back - 1], '.' | '．') {
        return false;
    }
    true
}

fn expand_ascii_numbers(s: &str) -> String {
    let norm_chars: Vec<char> = s
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();

    let mut chars = Vec::with_capacity(norm_chars.len());
    for idx in 0..norm_chars.len() {
        if !is_thousands_comma(&norm_chars, idx) {
            chars.push(norm_chars[idx]);
        }
    }

    let mut out = String::with_capacity(chars.len() * 2);
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            let slice: String = chars[start..i].iter().collect();
            let mut emitted_int = false;
            if len <= 5 && (len == 1 || !slice.starts_with('0')) {
                if let Ok(val) = slice.parse::<u64>() {
                    out.push_str(&small_int_to_kana(val));
                    emitted_int = true;
                }
            }
            if !emitted_int {
                for ch in slice.chars() {
                    out.push_str(digit_kana((ch as u32) - ('0' as u32)));
                }
            }

            // Period (`.` or `．`) sandwiched between digits is a decimal point (or version dot),
            // never a sentence pause (`。`). Read `"てん"` + fractional digits one-by-one.
            while i + 1 < chars.len()
                && matches!(chars[i], '.' | '．')
                && chars[i + 1].is_ascii_digit()
            {
                out.push_str("てん");
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    out.push_str(digit_kana((chars[i] as u32) - ('0' as u32)));
                    i += 1;
                }
            }

            // Trailing wattage unit immediately after a number (`0.01W`, `0.5kW`, `10mW`),
            // guarded so English words (`Wi-Fi`, `Web`) and lowercase slang (`100w`) are untouched.
            let is_word_cont = |c: &char| c.is_ascii_alphabetic() || matches!(c, 'Ｗ' | 'ｗ');
            if i + 1 < chars.len()
                && matches!(chars[i], 'k' | 'K')
                && matches!(chars[i + 1], 'W' | 'Ｗ')
                && !chars.get(i + 2).map_or(false, is_word_cont)
            {
                out.push_str("きろわっと");
                i += 2;
            } else if i + 1 < chars.len()
                && chars[i] == 'm'
                && matches!(chars[i + 1], 'W' | 'Ｗ')
                && !chars.get(i + 2).map_or(false, is_word_cont)
            {
                out.push_str("みりわっと");
                i += 2;
            } else if i < chars.len()
                && matches!(chars[i], 'W' | 'Ｗ')
                && !chars.get(i + 1).map_or(false, is_word_cont)
            {
                out.push_str("わっと");
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn convert_kanji_tokens(s: &str) -> String {
    use std::ffi::c_void;
    use std::ptr;

    type CFIndex = isize;
    type CFOptionFlags = usize;
    type CFStringEncoding = u32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CFRange {
        location: CFIndex,
        length: CFIndex,
    }

    const K_CF_STRING_ENCODING_UTF8: CFStringEncoding = 0x0800_0100;
    const K_TOKEN_ATTR_LATIN: CFOptionFlags = 1usize << 16;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            num_bytes: CFIndex,
            encoding: CFStringEncoding,
            is_external_representation: u8,
        ) -> *const c_void;
        fn CFStringGetLength(the_string: *const c_void) -> CFIndex;
        fn CFStringCreateMutableCopy(
            alloc: *const c_void,
            max_length: CFIndex,
            the_string: *const c_void,
        ) -> *mut c_void;
        fn CFStringTransform(
            string: *mut c_void,
            range: *mut CFRange,
            transform: *const c_void,
            reverse: u8,
        ) -> u8;
        fn CFStringGetMaximumSizeForEncoding(
            length: CFIndex,
            encoding: CFStringEncoding,
        ) -> CFIndex;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut u8,
            buffer_size: CFIndex,
            encoding: CFStringEncoding,
        ) -> u8;
        fn CFStringTokenizerCreate(
            alloc: *const c_void,
            string: *const c_void,
            range: CFRange,
            options: CFOptionFlags,
            locale: *const c_void,
        ) -> *mut c_void;
        fn CFStringTokenizerAdvanceToNextToken(tokenizer: *mut c_void) -> CFOptionFlags;
        fn CFStringTokenizerGetCurrentTokenRange(tokenizer: *mut c_void) -> CFRange;
        fn CFStringTokenizerCopyCurrentTokenAttribute(
            tokenizer: *mut c_void,
            attribute: CFOptionFlags,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    let u16_units: Vec<u16> = s.encode_utf16().collect();
    if u16_units.is_empty() {
        return String::new();
    }

    unsafe {
        let cf_str = CFStringCreateWithBytes(
            ptr::null(),
            s.as_ptr(),
            s.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
            0,
        );
        if cf_str.is_null() {
            return s.to_string();
        }

        let transform_id = b"Latin-Hiragana";
        let cf_transform = CFStringCreateWithBytes(
            ptr::null(),
            transform_id.as_ptr(),
            transform_id.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
            0,
        );
        if cf_transform.is_null() {
            CFRelease(cf_str);
            return s.to_string();
        }

        let n16 = CFStringGetLength(cf_str);
        let tok = CFStringTokenizerCreate(
            ptr::null(),
            cf_str,
            CFRange {
                location: 0,
                length: n16,
            },
            0,
            ptr::null(),
        );
        if tok.is_null() {
            CFRelease(cf_transform);
            CFRelease(cf_str);
            return s.to_string();
        }

        let mut out = String::with_capacity(s.len() * 2);
        let mut cursor: usize = 0;

        while CFStringTokenizerAdvanceToNextToken(tok) != 0 {
            let r = CFStringTokenizerGetCurrentTokenRange(tok);
            if r.location < 0 || r.length <= 0 {
                continue;
            }
            let start = (r.location as usize).min(u16_units.len());
            let end = (start + (r.length as usize)).min(u16_units.len());
            if start > cursor {
                out.push_str(&String::from_utf16_lossy(&u16_units[cursor..start]));
            }
            let orig_tok = String::from_utf16_lossy(&u16_units[start..end]);
            if contains_kanji(&orig_tok) {
                let latin = CFStringTokenizerCopyCurrentTokenAttribute(tok, K_TOKEN_ATTR_LATIN);
                if !latin.is_null() {
                    let mutable = CFStringCreateMutableCopy(ptr::null(), 0, latin);
                    let mut converted = None;
                    if !mutable.is_null() {
                        if CFStringTransform(mutable, ptr::null_mut(), cf_transform, 0) != 0 {
                            let mlen = CFStringGetLength(mutable);
                            let cap =
                                (CFStringGetMaximumSizeForEncoding(mlen, K_CF_STRING_ENCODING_UTF8)
                                    as usize)
                                    .saturating_add(4);
                            let mut buf = vec![0u8; cap];
                            if CFStringGetCString(
                                mutable,
                                buf.as_mut_ptr(),
                                cap as CFIndex,
                                K_CF_STRING_ENCODING_UTF8,
                            ) != 0
                            {
                                let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                                if let Ok(hira) = std::str::from_utf8(&buf[..nul]) {
                                    converted = Some(hira.to_string());
                                }
                            }
                        }
                        CFRelease(mutable);
                    }
                    CFRelease(latin);
                    // Keep unresolved text visible to the manzai reading check.
                    // Some successful OS transforms return an empty token (e.g. "溶鉄" -> "").
                    out.push_str(
                        converted
                            .as_deref()
                            .filter(|reading| !reading.trim().is_empty())
                            .unwrap_or(&orig_tok),
                    );
                } else {
                    out.push_str(&orig_tok);
                }
            } else {
                out.push_str(&orig_tok);
            }
            cursor = end;
        }

        if cursor < u16_units.len() {
            out.push_str(&String::from_utf16_lossy(&u16_units[cursor..]));
        }

        CFRelease(tok);
        CFRelease(cf_transform);
        CFRelease(cf_str);
        out
    }
}

#[cfg(not(target_os = "macos"))]
fn convert_kanji_tokens(s: &str) -> String {
    s.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_topic_reading_is_shared_and_preserves_the_caption() {
        for raw in ["赤馬紅羊劫", "赤馬紅羊劫｜赤馬紅羊劫"] {
            let (caption, kana, spoken) = crate::fuse::split_display_kana_tts(raw);
            assert_eq!(caption, "赤馬紅羊劫");
            assert_eq!(kana, "せきばこうようごう");
            assert_eq!(spoken, "せきばこうようごう");
        }
        assert_eq!(to_spoken_hiragana_tts("赤馬紅羊劫は、"), "せきばこうようごうわ、");
    }

    #[test]
    fn converts_numbers_beep_words_and_katakana() {
        let out = to_spoken_hiragana("ロボが37度で落とし前をつけるのだ！");
        assert!(out.contains("さんじゅうなな"));
        assert!(out.contains("おとしまえ"));
        assert!(!out.contains("ロボ"));
        assert!(out.contains("ろぼ"));
    }

    #[test]
    fn converts_conjugated_suji_wo_toosu_forms_without_leftover_beep_kanji() {
        let cases = [
            ("スジを通す", "すじをとおす", "すじをとおす"),
            ("スジを通している", "すじをとおしている", "すじをとおし"),
            ("スジを通した", "すじをとおした", "すじをとおし"),
            ("スジを通せ", "すじをとおせ", "すじをとおせ"),
            ("スジを通さん", "すじをとおさん", "すじをとおさ"),
            ("スジを通そう", "すじをとおそう", "すじをとおそう"),
            ("すじを通し", "すじをとおし", "すじをとおし"),
            ("すじをとおし", "すじをとおし", "すじをとおし"),
            ("筋を通す", "すじをとおす", "すじをとおす"),
            ("筋を通している", "すじをとおしている", "すじをとおし"),
            (
                "ワシが「スジ」を通している。",
                "わしが「すじ」をとおしている。",
                "すじをとおし",
            ),
            (
                "ワシが「筋」を通している。",
                "わしが「すじ」をとおしている。",
                "すじをとおし",
            ),
        ];
        let opts = crate::kuda::default_speaker_options("ぬくみ");
        for (raw, expected_kana, needle) in cases {
            let hira = to_spoken_hiragana(raw);
            assert_eq!(hira, expected_kana, "mismatch for {}", raw);
            let (sr, pcm, ranges) = crate::kuda::synth_utterance_pcm(&hira, &opts, &[needle])
                .unwrap_or_else(|e| panic!("kuda align failed for {} ({}): {}", raw, hira, e));
            assert_eq!(sr, 24_000);
            assert!(!pcm.is_empty());
            assert_eq!(ranges.len(), 1);
            assert!(ranges[0].1 > ranges[0].0);
        }

        let row4367 = to_spoken_hiragana("心の底でスジを通している。");
        assert!(
            row4367.ends_with("すじをとおしている。"),
            "unexpected kana for Row 4367: {}",
            row4367
        );
        let (_, _, ranges) = crate::kuda::synth_utterance_pcm(&row4367, &opts, &["すじをとおし"])
            .expect("Row 4367 should align cleanly in kuda");
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].1 > ranges[0].0);
    }

    #[test]
    fn converts_decimal_points_fractional_zeros_units_and_keeps_sentence_periods() {
        assert_eq!(to_spoken_hiragana("0.01W"), "ぜろてんぜろいちわっと");
        assert_eq!(to_spoken_hiragana("0.5kW"), "ぜろてんごきろわっと");
        assert_eq!(to_spoken_hiragana("3.14%"), "さんてんいちよんぱーせんと");
        assert_eq!(to_spoken_hiragana("18.2℃"), "じゅうはちてんにど");
        assert_eq!(to_spoken_hiragana("０．０５"), "ぜろてんぜろご");
        assert_eq!(to_spoken_hiragana("6.2.1"), "ろくてんにてんいち");
        assert_eq!(to_spoken_hiragana("17,502"), "いちまんななせんごひゃくに");
        assert_eq!(to_spoken_hiragana("1,200.5W"), "せんにひゃくてんごわっと");
        // Non-decimal periods (not sandwiched between digits) stay untouched as sentence pauses.
        assert_eq!(to_spoken_hiragana("37."), "さんじゅうなな.");
        assert_eq!(to_spoken_hiragana("...3"), "...さん");
        // Lowercase net-slang `w` after digits is not misread as Watt.
        assert_eq!(to_spoken_hiragana("100w"), "ひゃくw");

        let opts = crate::kuda::default_speaker_options("ロボアンカ");
        let hira = to_spoken_hiragana("0.01Wなのだ。");
        assert_eq!(hira, "ぜろてんぜろいちわっとなのだ。");
        let (sr, pcm, ranges) =
            crate::kuda::synth_utterance_pcm(&hira, &opts, &["ぜろてんぜろいちわっと"])
                .expect("decimal reading must synthesize without sentence-pause split in kuda");
        assert_eq!(sr, 24_000);
        assert!(!pcm.is_empty());
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].1 > ranges[0].0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_corefoundation_converts_kanji_and_preserves_particles() {
        let out = to_spoken_hiragana("初見です！さっきの影絵、二十七回やったのだ。");
        assert!(!contains_kanji(&out), "leftover kanji in: {}", out);
        assert!(out.contains("しょけんです！"));
        assert!(out.contains("さっきのかげえ、"));
        assert!(out.contains("やったのだ。"));
    }

    // ---- particle は/へ -> わ/え (audio path only) ----

    /// Platform-neutral view of the particle decision: markers rendered as わ / え.
    fn mk(s: &str) -> String {
        mark_particles(s)
            .0
            .chars()
            .map(|c| match c {
                MARK_WA => 'わ',
                MARK_E => 'え',
                o => o,
            })
            .collect()
    }

    #[test]
    fn particle_wa_mc_line_boke_mac_tsukkomi_pc() {
        // Exactly what scripts/manzai_mc.py + guard.tts_reading hand to Rust.
        assert_eq!(
            to_spoken_hiragana_tts("ボケはまっく、ツッコミはぴーしーです"),
            "ぼけわまっく、つっこみわぴーしーです"
        );
        // Without the Python reading (Latin still in the line) the Rust pre-replacement
        // turns PC into ぴーしー; は after Latin Mac is a particle too.
        assert_eq!(mk("ボケはMac、ツッコミはPCです"), "ボケわMac、ツッコミわPCです");
        // 第N回 form
        assert_eq!(
            mk("第3回、お題は「猫」。ボケはMac、ツッコミはPCです。"),
            "第3回、お題わ「猫」。ボケわMac、ツッコミわPCです。"
        );
        // Plain reading (what the fuse sees) is untouched.
        assert_eq!(
            to_spoken_hiragana("ボケはまっく、ツッコミはぴーしーです"),
            "ぼけはまっく、つっこみはぴーしーです"
        );
    }

    #[test]
    fn particle_wa_positive_cases() {
        let cases = [
            ("ワシの冷蔵庫はこの中や", "ワシの冷蔵庫わこの中や"),
            ("今日はええ天気や", "今日わええ天気や"),
            ("学校へ行く", "学校え行く"),
            ("家へ帰る", "家え帰る"),
            ("東京へは行かん", "東京えわ行かん"),
            ("彼は早いで", "彼わ早いで"),
            ("明日は雨や", "明日わ雨や"),
            ("ボクは歌いだすんです", "ボクわ歌いだすんです"),
            ("コーヒーは苦い", "コーヒーわ苦い"),
            ("Macはええで", "Macわええで"),
            ("PCは重い", "PCわ重い"),
            ("3人は仲良し", "3人わ仲良し"),
            ("「ボケ」は私や", "「ボケ」わ私や"),
            ("これはええな", "これわええな"),
            ("それは何やねん", "それわ何やねん"),
            ("わしはええで", "わしわええで"),
            ("ぼくはいかん", "ぼくわいかん"),
            ("ここへ来い", "ここえ来い"),
            ("こんにちはええ天気", "こんにちわええ天気"),
            ("こんばんは、どうも", "こんばんわ、どうも"),
            ("こんにちは", "こんにちわ"),
            ("まずはええとこ見せたる", "まずわええとこ見せたる"),
            ("それだけはあかん", "それだけわあかん"),
            ("ここからはワシの番や", "ここからわワシの番や"),
            ("それではどうぞ", "それでわどうぞ"),
            ("ワシにはわからん", "ワシにわわからん"),
            ("見てはいけません", "見てわいけません"),
            ("行くのはええけど", "行くのわええけど"),
            ("ワシは、ええで", "ワシわ、ええで"),
            ("はなしは、おわり", "はなしわ、おわり"),
        ];
        for (inp, want) in cases {
            assert_eq!(mk(inp), want, "input: {inp}");
        }
    }

    #[test]
    fn particle_wa_negative_cases_lexical_ha_and_he_stay() {
        // は / へ that are part of a word must be left exactly as they were.
        let cases = [
            "はじめまして",
            "はしを渡る",
            "はやいで",
            "はなしがある",
            "はなが咲く",
            "おはよう",
            "ごはんたべた",
            "はは、わらった",
            "ははは",
            "あはは",
            "わはははは",
            "ワハハ",
            "ハンバーグ",
            "はい、どうぞ",
            "はる",
            "のはらで遊ぶ",
            "へやに入る",
            "へんなやつ",
            "へそがかゆい",
            "へびがおる",
            "このへんや",
            "へたくそ",
            "大はしゃぎ",
            "初めはじめて",
            "ワシのはなしを聞け",
            "ほんとにはやい",
            "部屋にはいる",
            "はんぶんこ",
        ];
        for inp in cases {
            // `初めはじめて`: kanji + はじめ is excluded by the lexical-follow list.
            let got = mk(inp);
            assert_eq!(got, inp, "must stay untouched: {inp}");
        }
    }

    #[test]
    fn particle_wa_known_misreads_are_documented() {
        // Hiragana-only ambiguity the heuristic knowingly gets wrong (と/に/で + はXXX words).
        // Kanji spelling (人肌 / 庭 / 早い) avoids it. Kept as a test so a change is deliberate.
        assert_eq!(mk("ひとはだぬぐ"), "ひとわだぬぐ"); // 人肌
        assert_eq!(mk("おとはうるさい"), "おとわうるさい"); // 音は: correct
        assert_eq!(mk("ほんとにはやい"), "ほんとにはやい"); // guarded, stays ha
    }

    #[test]
    fn particle_wa_kana_only_end_to_end() {
        // kana/katakana-only lines run through the whole to_spoken_hiragana_tts pipeline.
        assert_eq!(to_spoken_hiragana_tts("ワシはええで"), "わしわええで");
        assert_eq!(to_spoken_hiragana_tts("ボクはうたう"), "ぼくわうたう");
        assert_eq!(to_spoken_hiragana_tts("はじめまして、ワシは、ぬくみや"), "はじめまして、わしわ、ぬくみや");
        assert_eq!(to_spoken_hiragana_tts("ここへきて"), "ここえきて");
        // nothing to do -> identical to the plain reading
        let plain = "ええ天気やなあ、おはよう";
        assert_eq!(to_spoken_hiragana_tts(plain), to_spoken_hiragana(plain));
    }

    #[test]
    fn particle_wa_tts_differs_from_plain_only_at_ha_he() {
        for line in [
            "ボケはMac、ツッコミはPCです",
            "今日は学校へ行くで",
            "ワシのはなしはおはようや",
            "こんにちは、はじめまして",
        ] {
            let a: Vec<char> = to_spoken_hiragana(line).chars().collect();
            let b: Vec<char> = to_spoken_hiragana_tts(line).chars().collect();
            assert_eq!(a.len(), b.len(), "{line}");
            for (x, y) in a.iter().zip(b.iter()) {
                if x != y {
                    assert!(
                        (*x == 'は' && *y == 'わ') || (*x == 'へ' && *y == 'え'),
                        "unexpected diff {x}->{y} in {line}"
                    );
                }
            }
        }
    }

    #[test]
    fn error_reads_as_eraa_not_eroru() {
        assert_eq!(to_spoken_hiragana("errorやで"), "えらーやで");
        assert_eq!(to_spoken_hiragana("ErrorとERRORとerrors"), "えらーとえらーとえらー");
    }
}
