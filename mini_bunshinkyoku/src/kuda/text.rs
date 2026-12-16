//! Japanese text frontend: Romaji-to-Katakana conversion, mora parsing,
//! phonological rules (particle は→ワ, long vowels おう/えい→ー), and accent phrase annotation.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Vowel {
    A,
    I,
    U,
    E,
    O,
}

impl Vowel {
    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Vowel::A => 0,
            Vowel::I => 1,
            Vowel::U => 2,
            Vowel::E => 3,
            Vowel::O => 4,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Vowel::A => "a",
            Vowel::I => "i",
            Vowel::U => "u",
            Vowel::E => "e",
            Vowel::O => "o",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Consonant {
    None,
    K,
    G,
    S,
    Z,
    Sh,
    J,
    T,
    D,
    Ch,
    Ts,
    N,
    H,
    F,
    M,
    Y,
    R,
    W,
    B,
    P,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Lab,
    Alv,
    Pal,
    Vel,
    VelA,
    VelF,
    Uvl,
    Glot,
}

impl Place {
    /// Index into `CONS_LOC` / `cons_amt` (0..7) for articulatory constrictions (excludes `Glot`).
    #[inline]
    pub const fn cons_loc_index(self) -> Option<usize> {
        match self {
            Place::Lab => Some(0),
            Place::Alv => Some(1),
            Place::Pal => Some(2),
            Place::VelF => Some(3),
            Place::VelA => Some(4),
            Place::Vel => Some(5),
            Place::Uvl => Some(6),
            Place::Glot => None,
        }
    }

    /// Index into `CPOST` (0..7: lab, alv, pal, vel, velA, velF, r).
    #[inline]
    pub const fn cpost_index(self) -> Option<usize> {
        match self {
            Place::Lab => Some(0),
            Place::Alv => Some(1),
            Place::Pal => Some(2),
            Place::Vel => Some(3),
            Place::VelA => Some(4),
            Place::VelF => Some(5),
            Place::Uvl | Place::Glot => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Manner {
    Stop,
    Nas,
    Fric,
    Affr,
    H,
    Tap,
    Glide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoraKind {
    Pau,
    Q,
    N,
    Long,
    Cv,
}

#[derive(Clone, Debug)]
pub struct DecodedMora {
    pub raw: String,
    pub kind: MoraKind,
    pub c: Consonant,
    pub v: Option<Vowel>,
    pub pal: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccentPhrase {
    pub start: usize,
    pub len: usize,
    pub accent: Option<usize>,
    pub question: bool,
}

impl Consonant {
    #[inline]
    pub const fn place(self) -> Option<Place> {
        match self {
            Consonant::P | Consonant::B | Consonant::M | Consonant::F | Consonant::W => {
                Some(Place::Lab)
            }
            Consonant::T
            | Consonant::D
            | Consonant::N
            | Consonant::S
            | Consonant::Z
            | Consonant::Ts
            | Consonant::R => Some(Place::Alv),
            Consonant::Sh | Consonant::Ch | Consonant::J | Consonant::Y => Some(Place::Pal),
            Consonant::K | Consonant::G => Some(Place::Vel),
            Consonant::H => Some(Place::Glot),
            Consonant::None => None,
        }
    }

    #[inline]
    pub const fn manner(self) -> Option<Manner> {
        match self {
            Consonant::P
            | Consonant::B
            | Consonant::T
            | Consonant::D
            | Consonant::K
            | Consonant::G => Some(Manner::Stop),
            Consonant::M | Consonant::N => Some(Manner::Nas),
            Consonant::S | Consonant::Z | Consonant::Sh | Consonant::J | Consonant::F => {
                Some(Manner::Fric)
            }
            Consonant::Ch | Consonant::Ts => Some(Manner::Affr),
            Consonant::H => Some(Manner::H),
            Consonant::R => Some(Manner::Tap),
            Consonant::Y | Consonant::W => Some(Manner::Glide),
            Consonant::None => None,
        }
    }

    #[inline]
    pub const fn is_voiceless(self) -> bool {
        matches!(
            self,
            Consonant::K
                | Consonant::S
                | Consonant::Sh
                | Consonant::T
                | Consonant::Ch
                | Consonant::Ts
                | Consonant::H
                | Consonant::F
                | Consonant::P
        )
    }

    #[inline]
    pub const fn is_voiced_obs(self) -> bool {
        matches!(
            self,
            Consonant::G | Consonant::D | Consonant::B | Consonant::Z | Consonant::J
        )
    }

    #[inline]
    pub const fn is_alv_sib(self) -> bool {
        matches!(self, Consonant::S | Consonant::Z | Consonant::Ts)
    }

    #[inline]
    pub const fn is_pal_sib(self) -> bool {
        matches!(self, Consonant::Sh | Consonant::J | Consonant::Ch)
    }

    #[inline]
    pub const fn duration_s(self) -> f64 {
        match self {
            Consonant::None => 0.0,
            Consonant::K => 0.072,
            Consonant::G => 0.054,
            Consonant::S => 0.106,
            Consonant::Z => 0.092,
            Consonant::Sh => 0.106,
            Consonant::J => 0.094,
            Consonant::T => 0.061,
            Consonant::D => 0.055,
            Consonant::Ch => 0.104,
            Consonant::Ts => 0.098,
            Consonant::N => 0.056,
            Consonant::H => 0.074,
            Consonant::F => 0.072,
            Consonant::M => 0.058,
            Consonant::Y => 0.038,
            Consonant::R => 0.032,
            Consonant::W => 0.048,
            Consonant::B => 0.048,
            Consonant::P => 0.070,
        }
    }
}

#[inline]
pub const fn eff_place(c: Consonant, v: Option<Vowel>, pal: bool) -> Option<Place> {
    let pl = c.place();
    if matches!(pl, Some(Place::Vel))
        && (matches!(v, Some(Vowel::I) | Some(Vowel::E)) || pal)
    {
        return Some(Place::VelF);
    }
    if matches!(pl, Some(Place::Vel)) && matches!(v, Some(Vowel::A)) {
        return Some(Place::VelA);
    }
    if matches!(c, Consonant::H) && (matches!(v, Some(Vowel::I)) || pal) {
        return Some(Place::Pal);
    }
    pl
}

fn roma3(s: &str) -> Option<&'static str> {
    Some(match s {
        "sha" => "シャ", "shi" => "シ", "shu" => "シュ", "she" => "シェ", "sho" => "ショ",
        "cha" => "チャ", "chi" => "チ", "chu" => "チュ", "che" => "チェ", "cho" => "チョ",
        "tsu" => "ツ", "tsa" => "ツァ", "tsi" => "ツィ", "tse" => "ツェ", "tso" => "ツォ",
        "kya" => "キャ", "kyi" => "キ", "kyu" => "キュ", "kye" => "キェ", "kyo" => "キョ",
        "gya" => "ギャ", "gyi" => "ギ", "gyu" => "ギュ", "gye" => "ギェ", "gyo" => "ギョ",
        "sya" => "シャ", "syi" => "シ", "syu" => "シュ", "sye" => "シェ", "syo" => "ショ",
        "zya" => "ジャ", "zyi" => "ジ", "zyu" => "ジュ", "zye" => "ジェ", "zyo" => "ジョ",
        "jya" => "ジャ", "jyi" => "ジ", "jyu" => "ジュ", "jye" => "ジェ", "jyo" => "ジョ",
        "tya" => "チャ", "tyi" => "チ", "tyu" => "チュ", "tye" => "チェ", "tyo" => "チョ",
        "cya" => "チャ", "cyi" => "チ", "cyu" => "チュ", "cye" => "チェ", "cyo" => "チョ",
        "dya" => "ヂャ", "dyi" => "ヂ", "dyu" => "ヂュ", "dye" => "ヂェ", "dyo" => "ヂョ",
        "nya" => "ニャ", "nyi" => "ニ", "nyu" => "ニュ", "nye" => "ニェ", "nyo" => "ニョ",
        "hya" => "ヒャ", "hyi" => "ヒ", "hyu" => "ヒュ", "hye" => "ヒェ", "hyo" => "ヒョ",
        "bya" => "ビャ", "byi" => "ビ", "byu" => "ビュ", "bye" => "ビェ", "byo" => "ビョ",
        "pya" => "ピャ", "pyi" => "ピ", "pyu" => "ピュ", "pye" => "ピェ", "pyo" => "ピョ",
        "mya" => "ミャ", "myi" => "ミ", "myu" => "ミュ", "mye" => "ミェ", "myo" => "ミョ",
        "rya" => "リャ", "ryi" => "リ", "ryu" => "リュ", "rye" => "リェ", "ryo" => "リョ",
        "fya" => "フャ", "fyu" => "フュ", "fyo" => "フョ",
        "vya" => "ヴャ", "vyu" => "ヴュ", "vyo" => "ヴョ",
        "pha" => "ファ", "phi" => "フィ", "phu" => "フ", "phe" => "フェ", "pho" => "フォ", "phy" => "フィ",
        "thi" => "ティ", "dhi" => "ディ", "twu" => "トゥ", "dwu" => "ドゥ", "dzu" => "ヅ", "dzi" => "ヂ",
        "tha" => "サ", "thu" => "ス", "the" => "ゼ", "tho" => "ソ",
        "wha" => "ワ", "whi" => "ウィ", "whu" => "ウ", "whe" => "ウェ", "who" => "ウォ",
        "kwa" => "クァ", "gwa" => "グァ", "xtu" => "ッ", "xya" => "ャ", "xyu" => "ュ", "xyo" => "ョ",
        _ => return None,
    })
}

fn roma2(s: &str) -> Option<&'static str> {
    Some(match s {
        "ka" => "カ", "ki" => "キ", "ku" => "ク", "ke" => "ケ", "ko" => "コ",
        "sa" => "サ", "si" => "シ", "su" => "ス", "se" => "セ", "so" => "ソ",
        "ta" => "タ", "ti" => "チ", "tu" => "ツ", "te" => "テ", "to" => "ト",
        "na" => "ナ", "ni" => "ニ", "nu" => "ヌ", "ne" => "ネ", "no" => "ノ",
        "ha" => "ハ", "hi" => "ヒ", "hu" => "フ", "he" => "ヘ", "ho" => "ホ",
        "ma" => "マ", "mi" => "ミ", "mu" => "ム", "me" => "メ", "mo" => "モ",
        "ya" => "ヤ", "yi" => "イ", "yu" => "ユ", "ye" => "イェ", "yo" => "ヨ",
        "ra" => "ラ", "ri" => "リ", "ru" => "ル", "re" => "レ", "ro" => "ロ",
        "wa" => "ワ", "wi" => "ウィ", "wu" => "ウ", "we" => "ウェ", "wo" => "ヲ",
        "ga" => "ガ", "gi" => "ギ", "gu" => "グ", "ge" => "ゲ", "go" => "ゴ",
        "za" => "ザ", "zi" => "ジ", "zu" => "ズ", "ze" => "ゼ", "zo" => "ゾ",
        "da" => "ダ", "di" => "ヂ", "du" => "ヅ", "de" => "デ", "do" => "ド",
        "ba" => "バ", "bi" => "ビ", "bu" => "ブ", "be" => "ベ", "bo" => "ボ",
        "pa" => "パ", "pi" => "ピ", "pu" => "プ", "pe" => "ペ", "po" => "ポ",
        "ja" => "ジャ", "ji" => "ジ", "ju" => "ジュ", "je" => "ジェ", "jo" => "ジョ",
        "fa" => "ファ", "fi" => "フィ", "fu" => "フ", "fe" => "フェ", "fo" => "フォ",
        "va" => "ヴァ", "vi" => "ヴィ", "vu" => "ヴ", "ve" => "ヴェ", "vo" => "ヴォ",
        "ca" => "カ", "ci" => "シ", "cu" => "ク", "ce" => "セ", "co" => "コ",
        "qa" => "クァ", "qi" => "クィ", "qu" => "ク", "qe" => "クェ", "qo" => "クォ",
        "xa" => "ァ", "xi" => "ィ", "xu" => "ゥ", "xe" => "ェ", "xo" => "ォ",
        _ => return None,
    })
}

fn roma1(c: char) -> Option<&'static str> {
    Some(match c {
        'a' => "ア",
        'i' => "イ",
        'u' => "ウ",
        'e' => "エ",
        'o' => "オ",
        _ => return None,
    })
}

fn cons_fb(c: char) -> Option<&'static str> {
    Some(match c {
        't' => "ト", 'd' => "ド", 'k' => "ク", 'c' => "ク", 'g' => "グ",
        's' => "ス", 'z' => "ズ", 'p' => "プ", 'b' => "ブ", 'v' => "ブ",
        'f' => "フ", 'm' => "ム", 'r' => "ル", 'j' => "ジ", 'w' => "ウ",
        'y' => "イ", 'q' => "ク", 'x' => "クス",
        _ => return None,
    })
}

fn expand_macron(c: char) -> Option<&'static str> {
    Some(match c {
        'ā' | 'Ā' | 'â' | 'Â' => "a-",
        'ī' | 'Ī' | 'î' | 'Î' => "i-",
        'ū' | 'Ū' | 'û' | 'Û' => "u-",
        'ē' | 'Ē' | 'ê' | 'Ê' => "e-",
        'ō' | 'Ō' | 'ô' | 'Ô' => "o-",
        _ => return None,
    })
}

#[inline]
fn is_aiueoy(c: Option<char>) -> bool {
    matches!(c, Some('a' | 'i' | 'u' | 'e' | 'o' | 'y'))
}

#[inline]
fn is_aiueon(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o' | 'n')
}

#[inline]
fn is_pause_or_sep(c: char) -> bool {
    matches!(
        c,
        '、' | '。' | '，' | '．' | ',' | '.' | '!' | '！' | '?' | '？' | '…' | ' ' | '\u{3000}' | '/' | '|'
    )
}

#[inline]
pub fn is_pause(c: char) -> bool {
    matches!(
        c,
        '、' | '。' | '，' | '．' | ',' | '.' | '!' | '！' | '?' | '？' | '…' | ' ' | '\u{3000}'
    )
}

/// Convert Romaji (with optional macrons/circumflexes) to Katakana.
pub fn romaji_to_kata(s: &str) -> String {
    let has_romaji = s.chars().any(|c| {
        c.is_ascii_alphabetic() || c == '-' || expand_macron(c).is_some()
    });
    if !has_romaji {
        return s.to_string();
    }

    let mut expanded = String::with_capacity(s.len());
    for c in s.chars() {
        if let Some(m) = expand_macron(c) {
            expanded.push_str(m);
        } else {
            expanded.push(c);
        }
    }

    let orig: Vec<char> = expanded.chars().collect();
    let low: Vec<char> = orig
        .iter()
        .map(|&c| {
            let lc = c.to_ascii_lowercase();
            if lc == 'l' { 'r' } else { lc }
        })
        .collect();

    let n = orig.len();
    let mut out = String::with_capacity(expanded.len() * 2);
    let mut i = 0;

    while i < n {
        let ch = low[i];
        if !('a'..='z').contains(&ch) {
            if ch == '-' {
                if let Some(last) = out.chars().last() {
                    if !is_pause_or_sep(last) {
                        out.push('ー');
                    } else {
                        out.push(orig[i]);
                    }
                } else {
                    out.push(orig[i]);
                }
            } else {
                out.push(orig[i]);
            }
            i += 1;
            continue;
        }

        if i + 4 <= n && low[i..i + 4] == ['x', 't', 's', 'u'] {
            out.push('ッ');
            i += 4;
            continue;
        }

        if ch == 'n' {
            let nx = low.get(i + 1).copied();
            let nx2 = low.get(i + 2).copied();
            if nx == Some('n') {
                out.push('ン');
                i += if is_aiueoy(nx2) { 1 } else { 2 };
                continue;
            }
            if matches!(nx, Some('\'') | Some('’')) && is_aiueoy(nx2) {
                out.push('ン');
                i += 2;
                continue;
            }
            if !is_aiueoy(nx) {
                out.push('ン');
                i += 1;
                continue;
            }
        }

        if ch == 'm' && matches!(low.get(i + 1), Some('b') | Some('p')) {
            out.push('ン');
            i += 1;
            continue;
        }

        if (i + 3 <= n && low[i..i + 3] == ['t', 'c', 'h'])
            || (i + 2 <= n && low[i..i + 2] == ['c', 'k'])
        {
            out.push('ッ');
            i += 1;
            continue;
        }

        if low.get(i + 1) == Some(&ch) && !is_aiueon(ch) {
            if matches!(ch, 'r' | 'h' | 'w' | 'y') {
                i += 1;
                continue;
            }
            out.push('ッ');
            i += 1;
            continue;
        }

        if i + 3 <= n {
            let mut buf = [0u8; 3];
            if low[i].is_ascii() && low[i + 1].is_ascii() && low[i + 2].is_ascii() {
                buf[0] = low[i] as u8;
                buf[1] = low[i + 1] as u8;
                buf[2] = low[i + 2] as u8;
                if let Ok(s3) = std::str::from_utf8(&buf) {
                    if let Some(k) = roma3(s3) {
                        out.push_str(k);
                        i += 3;
                        continue;
                    }
                }
            }
        }

        if i + 2 <= n {
            let mut buf = [0u8; 2];
            if low[i].is_ascii() && low[i + 1].is_ascii() {
                buf[0] = low[i] as u8;
                buf[1] = low[i + 1] as u8;
                if let Ok(s2) = std::str::from_utf8(&buf) {
                    if let Some(k) = roma2(s2) {
                        out.push_str(k);
                        i += 2;
                        continue;
                    }
                }
            }
        }

        if let Some(k) = roma1(ch) {
            out.push_str(k);
            i += 1;
            continue;
        }

        if i + 2 <= n {
            let pair = (low[i], low[i + 1]);
            let special2 = match pair {
                ('c', 'h') => Some("チ"),
                ('s', 'h') => Some("シュ"),
                ('t', 's') => Some("ツ"),
                ('t', 'h') => Some("ス"),
                ('p', 'h') => Some("フ"),
                _ => None,
            };
            if let Some(k) = special2 {
                out.push_str(k);
                i += 2;
                continue;
            }
        }

        if ch == 'h' {
            let prev_kata = out
                .chars()
                .last()
                .map(|c| ('ァ'..='ヶ').contains(&c))
                .unwrap_or(false);
            out.push(if prev_kata { 'ー' } else { 'フ' });
            i += 1;
            continue;
        }

        if let Some(k) = cons_fb(ch) {
            out.push_str(k);
            i += 1;
            continue;
        }

        i += 1;
    }

    out
}

/// Convert Romaji/Hiragana/Katakana text to Katakana.
pub fn to_kata(s: &str) -> String {
    let src = romaji_to_kata(s);
    let mut out = String::with_capacity(src.len());
    for ch in src.chars() {
        let code = ch as u32;
        if (0x3041..=0x3096).contains(&code) {
            if let Some(k) = char::from_u32(code + 0x60) {
                out.push(k);
                continue;
            }
        }
        out.push(ch);
    }
    out
}

pub fn k2v(ch: char) -> Option<(Consonant, Vowel)> {
    use Consonant as C;
    use Vowel as V;
    Some(match ch {
        'ア' => (C::None, V::A), 'イ' => (C::None, V::I), 'ウ' => (C::None, V::U), 'エ' => (C::None, V::E), 'オ' => (C::None, V::O),
        'カ' => (C::K, V::A), 'キ' => (C::K, V::I), 'ク' => (C::K, V::U), 'ケ' => (C::K, V::E), 'コ' => (C::K, V::O),
        'サ' => (C::S, V::A), 'シ' => (C::Sh, V::I), 'ス' => (C::S, V::U), 'セ' => (C::S, V::E), 'ソ' => (C::S, V::O),
        'タ' => (C::T, V::A), 'チ' => (C::Ch, V::I), 'ツ' => (C::Ts, V::U), 'テ' => (C::T, V::E), 'ト' => (C::T, V::O),
        'ナ' => (C::N, V::A), 'ニ' => (C::N, V::I), 'ヌ' => (C::N, V::U), 'ネ' => (C::N, V::E), 'ノ' => (C::N, V::O),
        'ハ' => (C::H, V::A), 'ヒ' => (C::H, V::I), 'フ' => (C::F, V::U), 'ヘ' => (C::H, V::E), 'ホ' => (C::H, V::O),
        'マ' => (C::M, V::A), 'ミ' => (C::M, V::I), 'ム' => (C::M, V::U), 'メ' => (C::M, V::E), 'モ' => (C::M, V::O),
        'ヤ' => (C::Y, V::A), 'ユ' => (C::Y, V::U), 'ヨ' => (C::Y, V::O),
        'ラ' => (C::R, V::A), 'リ' => (C::R, V::I), 'ル' => (C::R, V::U), 'レ' => (C::R, V::E), 'ロ' => (C::R, V::O),
        'ワ' => (C::W, V::A), 'ヲ' => (C::None, V::O),
        'ガ' => (C::G, V::A), 'ギ' => (C::G, V::I), 'グ' => (C::G, V::U), 'ゲ' => (C::G, V::E), 'ゴ' => (C::G, V::O),
        'ザ' => (C::Z, V::A), 'ジ' => (C::J, V::I), 'ズ' => (C::Z, V::U), 'ゼ' => (C::Z, V::E), 'ゾ' => (C::Z, V::O),
        'ダ' => (C::D, V::A), 'ヂ' => (C::J, V::I), 'ヅ' => (C::Z, V::U), 'デ' => (C::D, V::E), 'ド' => (C::D, V::O),
        'バ' => (C::B, V::A), 'ビ' => (C::B, V::I), 'ブ' => (C::B, V::U), 'ベ' => (C::B, V::E), 'ボ' => (C::B, V::O),
        'パ' => (C::P, V::A), 'ピ' => (C::P, V::I), 'プ' => (C::P, V::U), 'ペ' => (C::P, V::E), 'ポ' => (C::P, V::O),
        'ヴ' => (C::B, V::U),
        _ => return None,
    })
}

pub fn small_vowel(ch: char) -> Option<Vowel> {
    Some(match ch {
        'ャ' | 'ァ' => Vowel::A,
        'ィ' => Vowel::I,
        'ュ' | 'ゥ' => Vowel::U,
        'ェ' => Vowel::E,
        'ョ' | 'ォ' => Vowel::O,
        _ => return None,
    })
}

#[inline]
pub fn is_special_mora(s: &str) -> bool {
    matches!(s, "ン" | "ッ" | "ー")
}

#[inline]
pub fn is_particle_mora(s: &str) -> bool {
    matches!(s, "モ" | "ニ" | "ガ" | "ヲ" | "デ" | "ヘ" | "テ")
}

fn is_ha_lexical_end(s: &str) -> bool {
    matches!(
        s,
        "ハハ" | "チチハハ" | "コノハ" | "ソノハ" | "アノハ" | "ドノハ" | "イロハ" | "アロハ" | "ヤマハ" | "ナハ"
    )
}

fn matches_no_to_mo_u(tail: &str) -> bool {
    if let Some(rest) = tail.strip_prefix("ウエ") {
        if !rest.starts_with('ン') && !rest.starts_with('イ') {
            return true;
        }
    }
    if let Some(rest) = tail.strip_prefix("ウタ") {
        if !rest.starts_with('ン') && !rest.starts_with('イ') {
            return true;
        }
    }
    const PREFIXES: &[&str] = &[
        "ウチ", "ウシロ", "ウラ", "ウミ", "ウン", "ウワサ", "ウワギ", "ウゴキ", "ウサギ", "ウナギ",
    ];
    PREFIXES.iter().any(|p| tail.starts_with(p))
}

fn matches_no_only_u(tail: &str) -> bool {
    const PREFIXES: &[&str] = &["ウデ", "ウソ", "ウマ", "ウシ"];
    PREFIXES.iter().any(|p| tail.starts_with(p))
}

fn split_marked(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ch in to_kata(text).chars() {
        if ch == '\'' || ch == '’' {
            out.push("'".to_string());
        } else if ch == ' ' || ch == '/' || ch == '|' {
            if let Some(last) = out.last() {
                if last != "/" && last != "、" {
                    out.push("/".to_string());
                }
            }
        } else if ch == '?' || ch == '？' {
            if let Some(last) = out.last_mut() {
                if last == "/" || last == "、" {
                    *last = "?".to_string();
                } else {
                    out.push("?".to_string());
                }
            }
        } else if is_pause(ch) {
            if let Some(last) = out.last_mut() {
                if last == "/" {
                    *last = "、".to_string();
                } else if last != "、" && last != "?" {
                    out.push("、".to_string());
                }
            }
        } else if small_vowel(ch).is_some()
            && !out.is_empty()
            && !matches!(
                out.last().map(|s| s.as_str()),
                Some("、" | "ッ" | "ン" | "ー" | "'" | "/")
            )
        {
            if let Some(last) = out.last_mut() {
                last.push(ch);
            }
        } else if k2v(ch).is_some() || matches!(ch, 'ッ' | 'ン' | 'ー' | '#') {
            out.push(ch.to_string());
        }
    }
    while matches!(out.last().map(|s| s.as_str()), Some("、" | "/")) {
        out.pop();
    }
    out
}

/// Extract clean katakana text and accent phrase specifications from marked input.
pub fn annotate(text: &str) -> (String, Vec<AccentPhrase>) {
    let replaced = text.replace('0', "#");
    let toks = split_marked(&replaced);
    let mut clean = String::new();
    let mut phr: Vec<AccentPhrase> = Vec::new();
    let mut cur: Option<usize> = None;
    let mut k: usize = 0;

    for (i, t) in toks.iter().enumerate() {
        if t == "、" || t == "/" || t == "?" {
            if t == "?" {
                if let Some(ci) = cur {
                    phr[ci].question = true;
                }
            }
            if t == "、" || (t == "?" && i + 1 < toks.len()) {
                clean.push('、');
            }
            cur = None;
            continue;
        }
        if t == "#" {
            if let Some(ci) = cur {
                if phr[ci].accent.is_none() {
                    phr[ci].accent = Some(0);
                }
            }
            continue;
        }
        if t == "'" {
            if let Some(ci) = cur {
                phr[ci].accent = Some(k - phr[ci].start);
            }
            continue;
        }
        let ci = match cur {
            Some(ci) => ci,
            None => {
                let ci = phr.len();
                phr.push(AccentPhrase {
                    start: k,
                    len: 0,
                    accent: None,
                    question: false,
                });
                cur = Some(ci);
                ci
            }
        };
        phr[ci].len += 1;
        clean.push_str(t);
        k += 1;
    }

    (clean, phr)
}

fn collapse_small_long_vowels(s: &str) -> String {
    normalize_small_long_vowels(s, false)
}

pub(crate) fn summit_mora_text(s: &str) -> String {
    normalize_small_long_vowels(s, true)
}

fn normalize_small_long_vowels(s: &str, keep_repeated_holds: bool) -> String {
    fn as_katakana(c: char) -> char {
        if ('ぁ'..='ゖ').contains(&c) {
            char::from_u32(c as u32 + 0x60).unwrap()
        } else {
            c
        }
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        out.push(c);
        if i + 1 < chars.len() {
            let nx = chars[i + 1];
            let is_long = matches!(
                (as_katakana(c), as_katakana(nx)),
                ('ア' | 'カ' | 'サ' | 'タ' | 'ナ' | 'ハ' | 'マ' | 'ヤ' | 'ラ' | 'ワ' | 'ガ' | 'ザ' | 'ダ' | 'バ' | 'パ', 'ァ')
                | ('イ' | 'キ' | 'シ' | 'チ' | 'ニ' | 'ヒ' | 'ミ' | 'リ' | 'ギ' | 'ジ' | 'ヂ' | 'ビ' | 'ピ', 'ィ')
                | ('ウ' | 'ク' | 'ス' | 'ツ' | 'ヌ' | 'フ' | 'ム' | 'ユ' | 'ル' | 'グ' | 'ズ' | 'ヅ' | 'ブ' | 'プ', 'ゥ')
                | ('エ' | 'ケ' | 'セ' | 'テ' | 'ネ' | 'ヘ' | 'メ' | 'レ' | 'ゲ' | 'ゼ' | 'デ' | 'ベ' | 'ペ', 'ェ')
                | ('オ' | 'コ' | 'ソ' | 'ト' | 'ノ' | 'ホ' | 'モ' | 'ヨ' | 'ロ' | 'ゴ' | 'ゾ' | 'ド' | 'ボ' | 'ポ', 'ォ')
            );
            if is_long {
                out.push('ー');
                i += 2;
                if keep_repeated_holds {
                    while i < chars.len() && as_katakana(chars[i]) == as_katakana(nx) {
                        out.push('ー');
                        i += 1;
                    }
                }
                continue;
            }
        }
        i += 1;
    }
    out
}

pub fn decode_mora(m: &str) -> DecodedMora {
    if m == "、" {
        return DecodedMora { raw: m.to_string(), kind: MoraKind::Pau, c: Consonant::None, v: None, pal: false };
    }
    if m == "ッ" {
        return DecodedMora { raw: m.to_string(), kind: MoraKind::Q, c: Consonant::None, v: None, pal: false };
    }
    if m == "ン" {
        return DecodedMora { raw: m.to_string(), kind: MoraKind::N, c: Consonant::None, v: None, pal: false };
    }
    if m == "ー" {
        return DecodedMora { raw: m.to_string(), kind: MoraKind::Long, c: Consonant::None, v: None, pal: false };
    }
    let mut chars = m.chars();
    let c0_ch = chars.next();
    let c1_ch = chars.next();
    let c2_ch = chars.next();

    if let (Some(m0), Some(m1), None) = (c0_ch, c1_ch, c2_ch) {
        if let (Some(v), Some((c0, _))) = (small_vowel(m1), k2v(m0)) {
            if matches!(c0, Consonant::Sh | Consonant::Ch | Consonant::J) {
                return DecodedMora { raw: m.to_string(), kind: MoraKind::Cv, c: c0, v: Some(v), pal: false };
            }
            if matches!(m1, 'ャ' | 'ュ' | 'ョ') {
                let palc = match c0 {
                    Consonant::S => Some(Consonant::Sh),
                    Consonant::Z => Some(Consonant::J),
                    Consonant::T => Some(Consonant::Ch),
                    Consonant::D => Some(Consonant::J),
                    _ => None,
                };
                if let Some(pc) = palc {
                    return DecodedMora { raw: m.to_string(), kind: MoraKind::Cv, c: pc, v: Some(v), pal: false };
                }
                return DecodedMora { raw: m.to_string(), kind: MoraKind::Cv, c: c0, v: Some(v), pal: true };
            }
            let c_eff = if c0 != Consonant::None {
                c0
            } else if m0 == 'イ' {
                Consonant::Y
            } else {
                Consonant::W
            };
            return DecodedMora { raw: m.to_string(), kind: MoraKind::Cv, c: c_eff, v: Some(v), pal: false };
        }
    }

    let (c, v) = c0_ch.and_then(k2v).unwrap_or((Consonant::None, Vowel::A));
    DecodedMora { raw: m.to_string(), kind: MoraKind::Cv, c, v: Some(v), pal: false }
}

/// Parse text into mora tokens with Japanese phonological rules applied.
pub fn parse_moras(text: &str) -> Vec<String> {
    let s = collapse_small_long_vowels(&to_kata(text));
    let mut ms: Vec<String> = Vec::new();
    let mut cuts: HashSet<usize> = HashSet::new();
    let mut m_ord: usize = 0;

    for ch in s.chars() {
        if matches!(ch, '\'' | '’' | '0' | '#') {
            continue;
        }
        if ch == '/' || ch == '|' {
            if m_ord > 0 {
                cuts.insert(m_ord);
            }
            continue;
        }
        if is_pause(ch) {
            if !ms.is_empty() && ms.last().map(|x| x.as_str()) != Some("、") {
                ms.push("、".to_string());
            }
        } else if small_vowel(ch).is_some()
            && !ms.is_empty()
            && !matches!(ms.last().map(|x| x.as_str()), Some("、" | "ッ" | "ン" | "ー"))
        {
            if let Some(last) = ms.last_mut() {
                last.push(ch);
            }
        } else if k2v(ch).is_some() || matches!(ch, 'ッ' | 'ン' | 'ー') {
            ms.push(ch.to_string());
            m_ord += 1;
        }
    }

    while ms.first().map(|x| x.as_str()) == Some("、") {
        ms.remove(0);
    }
    while ms.last().map(|x| x.as_str()) == Some("、") {
        ms.pop();
    }

    let mut chunks: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut ord: usize = 0;
    for (i, tok) in ms.iter().enumerate() {
        if tok == "、" {
            if !cur.is_empty() {
                chunks.push(cur);
                cur = Vec::new();
            }
            continue;
        }
        if cuts.contains(&ord) && !cur.is_empty() {
            chunks.push(cur);
            cur = Vec::new();
        }
        cur.push(i);
        ord += 1;
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }

    for idxs in chunks {
        if idxs.len() >= 2 && ms[*idxs.last().unwrap()] == "ハ" {
            let prev = &ms[idxs[idxs.len() - 2]];
            let chunk_str: String = idxs.iter().map(|&i| ms[i].as_str()).collect();
            if prev != "ッ" && !is_ha_lexical_end(&chunk_str) {
                ms[*idxs.last().unwrap()] = "ワ".to_string();
            }
        }
        let mut pv: Option<Vowel> = None;
        for k in 0..idxs.len() {
            let idx = idxs[k];
            let t = ms[idx].as_str();
            if t == "ウ" && pv == Some(Vowel::O) {
                let prev = if k > 0 { ms[idxs[k - 1]].as_str() } else { "" };
                let prev2 = if k > 1 { ms[idxs[k - 2]].as_str() } else { "" };
                let tail: String = idxs[k..].iter().map(|&i| ms[i].as_str()).collect();
                let blocked = prev == "ヲ"
                    || (k >= 2
                        && ((prev == "ノ"
                            && (matches_no_to_mo_u(&tail) || matches_no_only_u(&tail)))
                            || (prev2 != "ン"
                                && (prev == "ト" || prev == "モ")
                                && matches_no_to_mo_u(&tail))));
                if !blocked {
                    ms[idx] = "ー".to_string();
                }
            } else if t == "イ" && pv == Some(Vowel::E) {
                ms[idx] = "ー".to_string();
            }
            let d = decode_mora(&ms[idx]);
            pv = if matches!(d.kind, MoraKind::Q | MoraKind::N) {
                None
            } else {
                d.v.or(pv)
            };
        }
    }

    ms
}
