//! Rust English G2P & stress-timed phonetic `KOE1` (`52 Bytes / 10 ms`)
//! voice synthesizer for the 22:00–06:00 JST Overnight English Broadcast (`おやすみ英語深夜便`).
//!
//! Renders true English vowels (including `/æ/`, `/ʌ/`, `/ə/` schwa reduction, rhotic `/ɜɹ/`
//! with low `F3 = 1720 Hz`, and gliding diphthongs `/eɪ, aɪ, ɔɪ, aʊ, oʊ/`) plus epenthesis-free
//! onset and coda consonants (`/ɹ, l, θ, ð, f, v, s, z, ʃ, ʒ, tʃ, dʒ, p, t, k, b, d, g, m, n, ŋ/`)
//! directly onto 52-byte `KOE1` frames for `PC`, `Mac`, and `司会` (`MC`), played through the
//! shared Genesis FS01 renderer at 48 kHz, downsampled to 24 kHz with synchronized `MouthSpan` lip-sync.

use std::f64::consts::PI;
use std::path::Path;

use super::{
    astra_fit, bell, db, energy, erb, grid, hz, interp, level, pow, q, set, smooth, val, Frame, H,
};
use crate::kuda::{MouthSpan, TimedUtterance};
use crate::manzai::VoiceOverride;
use crate::roles::{cast_role, role_of, Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnSpeaker {
    Pc,
    Mac,
    Mc,
}

impl EnSpeaker {
    pub fn from_name(speaker: &str) -> Self {
        if role_of(speaker) == Role::Mc {
            return Self::Mc;
        }
        match cast_role(speaker) {
            Some(Role::Robo) => Self::Pc,
            Some(Role::Maru3) => Self::Mac,
            _ => Self::Mc,
        }
    }

    pub const fn route_label(self) -> &'static str {
        match self {
            Self::Pc => "PC / EN-KOE1 Night",
            Self::Mac => "Mac / EN-KOE1 Night",
            Self::Mc => "MC / EN-KOE1 Night",
        }
    }

    fn vocal_params(self) -> (f64, [f64; 3], f64) {
        // (base_f0_hz, [f1_scale, f2_scale, f3_scale], extra_husky_chink)
        match self {
            Self::Pc => (154.0, [0.91, 0.88, 0.89], 0.008),
            Self::Mac => (236.0, [1.00, 1.00, 1.00], 0.010),
            Self::Mc => (202.0, [0.97, 0.98, 0.98], 0.026),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ph {
    // Vowels & diphthongs
    Iy,
    Ih,
    Eh,
    Ae,
    Aa,
    Ao,
    Uh,
    Uw,
    Ah,
    Ax,
    Er,
    Ey,
    Ay,
    Oy,
    Aw,
    Ow,
    // Consonants
    P,
    B,
    T,
    D,
    K,
    G,
    Ch,
    Jh,
    F,
    V,
    Th,
    Dh,
    S,
    Z,
    Sh,
    Zh,
    Hh,
    M,
    N,
    Ng,
    L,
    R,
    W,
    Y,
    // Prosodic pause
    Pau(u16),
}

impl Ph {
    pub const fn is_vowel(self) -> bool {
        matches!(
            self,
            Self::Iy
                | Self::Ih
                | Self::Eh
                | Self::Ae
                | Self::Aa
                | Self::Ao
                | Self::Uh
                | Self::Uw
                | Self::Ah
                | Self::Ax
                | Self::Er
                | Self::Ey
                | Self::Ay
                | Self::Oy
                | Self::Aw
                | Self::Ow
        )
    }

    fn mouth_shape(self) -> (&'static str, f32) {
        match self {
            Self::Aa | Self::Ae | Self::Ah | Self::Ay | Self::Aw => ("a", 0.92),
            Self::Iy | Self::Ih | Self::Ey => ("i", 0.78),
            Self::Uw | Self::Uh => ("u", 0.72),
            Self::Eh | Self::Er => ("e", 0.80),
            Self::Ao | Self::Ow | Self::Oy => ("o", 0.84),
            Self::Ax => ("e", 0.45),
            Self::M | Self::B | Self::P => ("n", 0.95),
            Self::F | Self::V => ("f", 0.90),
            Self::W => ("w", 0.85),
            Self::S | Self::Z | Self::Th | Self::Dh => ("s", 0.80),
            Self::Sh | Self::Zh | Self::Ch | Self::Jh => ("sh", 0.85),
            Self::T | Self::D | Self::N | Self::Ng | Self::L => ("t", 0.75),
            Self::R => ("r", 0.80),
            Self::K | Self::G | Self::Hh | Self::Y => ("e", 0.38),
            Self::Pau(_) => ("-", 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnPhone {
    pub ph: Ph,
    pub stress: u8,
    pub in_coda: bool,
    pub word_start: bool,
}

struct LocalRng(u64);

impl LocalRng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / 9_007_199_254_740_992.0
    }

    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

const OPEN_BODY: [f64; 28] = [
    0., 0., 0., 0., 0., -1., -3., -5., -7., -7., -7., -10., -16., -18., -21., -32., -42., -47.,
    -45., -38., -42., -45., -50., -58., -64., -64., -63., -68.,
];

fn tract_envelope(h: f64, [a, b, c, _]: [f64; 4]) -> f64 {
    db(pow(-20.0 * (h.max(370.0) / 370.0).log2())
        + pow(-4.0 - 12.0 * bell(a, 320.0, 135.0) - 14.0 * (1.0 + ((h - a) / 185.0).powi(2)).log2())
        + pow(-11.0 - 4.0 * bell(b, 3000.0, 370.0) - 13.0 * (1.0 + ((h - b) / 230.0).powi(2)).log2())
        + pow(-22.0 - 7.0 * bell(b, 1150.0, 500.0) - 12.0 * (1.0 + ((h - c) / 320.0).powi(2)).log2())
        + pow(-33.0 - 12.0 * (1.0 + ((h - 4580.0) / 550.0).powi(2)).log2()))
}

fn add_warmth(m: &mut Frame, grid_h: &[f64; 28], vowel_w: f64) {
    let f = hz(m);
    if f <= 0.0 || vowel_w <= 0.0 {
        return;
    }
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let at = |freq: f64| interp(&body, erb(freq, 28, 10800.0));
    let gap = at(f) - at(2.0 * f);
    let support = (2.8 + 0.24 * gap).clamp(1.0, 5.8);
    for (j, &freq) in grid_h.iter().enumerate() {
        let k = freq / f;
        let lift = 0.55 * bell(k, 1.0, 0.28)
            + support * bell(k, 2.0, 0.34)
            + 2.4 * bell(k, 3.0, 0.38) * bell(freq, 720.0, 205.0);
        let taper = ((1250.0 - freq) / 300.0).clamp(0.0, 1.0);
        m[4 + j] = q(body[j] + vowel_w * lift * taper);
    }
}

fn vowel_targets(ph: Ph) -> ([f64; 4], [f64; 4]) {
    match ph {
        Ph::Iy => ([320., 2840., 3520., -1.4], [310., 2890., 3550., -1.4]),
        Ph::Ih => ([430., 2260., 3160., -1.1], [440., 2210., 3140., -1.2]),
        Ph::Eh => ([595., 2080., 3060., -0.7], [600., 2040., 3040., -0.8]),
        Ph::Ae => ([775., 1890., 2960., 0.0], [760., 1840., 2940., -0.2]),
        Ph::Aa => ([835., 1260., 2880., 0.0], [820., 1250., 2880., -0.2]),
        Ph::Ao => ([610., 960., 2860., -0.6], [595., 940., 2850., -0.8]),
        Ph::Uh => ([465., 1160., 2780., -1.3], [470., 1140., 2760., -1.4]),
        Ph::Uw => ([348., 1040., 2720., -1.5], [338., 930., 2690., -1.6]),
        Ph::Ah => ([665., 1420., 2920., -0.5], [655., 1400., 2900., -0.6]),
        Ph::Ax => ([510., 1520., 2860., -2.4], [505., 1500., 2850., -2.6]),
        // True American English rhotic vowel: deep F3 dip around 1700 Hz!
        Ph::Er => ([505., 1440., 1730., -0.9], [485., 1380., 1670., -1.1]),
        // Gliding diphthongs
        Ph::Ey => ([545., 2160., 3120., -0.6], [355., 2750., 3440., -1.3]),
        Ph::Ay => ([825., 1380., 2920., 0.0], [380., 2620., 3350., -1.2]),
        Ph::Oy => ([590., 960., 2840., -0.5], [380., 2560., 3320., -1.2]),
        Ph::Aw => ([820., 1420., 2900., 0.0], [425., 980., 2740., -1.2]),
        Ph::Ow => ([545., 1040., 2860., -0.6], [375., 870., 2680., -1.4]),
        _ => ([500., 1500., 2850., -2.5], [500., 1500., 2850., -2.5]),
    }
}

fn parse_arpabet_token(tok: &str) -> Option<(Ph, u8)> {
    let bytes = tok.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let last = bytes[bytes.len() - 1];
    let (base, stress) = if last.is_ascii_digit() {
        (&tok[..tok.len() - 1], last - b'0')
    } else {
        (tok, 0)
    };
    let ph = match base {
        "IY" => Ph::Iy,
        "IH" => Ph::Ih,
        "EH" => Ph::Eh,
        "AE" => Ph::Ae,
        "AA" => Ph::Aa,
        "AO" => Ph::Ao,
        "UH" => Ph::Uh,
        "UW" => Ph::Uw,
        "AH" => Ph::Ah,
        "AX" => Ph::Ax,
        "ER" => Ph::Er,
        "EY" => Ph::Ey,
        "AY" => Ph::Ay,
        "OY" => Ph::Oy,
        "AW" => Ph::Aw,
        "OW" => Ph::Ow,
        "P" => Ph::P,
        "B" => Ph::B,
        "T" => Ph::T,
        "D" => Ph::D,
        "K" => Ph::K,
        "G" => Ph::G,
        "CH" => Ph::Ch,
        "JH" => Ph::Jh,
        "F" => Ph::F,
        "V" => Ph::V,
        "TH" => Ph::Th,
        "DH" => Ph::Dh,
        "S" => Ph::S,
        "Z" => Ph::Z,
        "SH" => Ph::Sh,
        "ZH" => Ph::Zh,
        "HH" => Ph::Hh,
        "M" => Ph::M,
        "N" => Ph::N,
        "NG" => Ph::Ng,
        "L" => Ph::L,
        "R" => Ph::R,
        "W" => Ph::W,
        "Y" => Ph::Y,
        _ => return None,
    };
    Some((ph, stress))
}

fn decode_arpabet(spec: &str) -> Vec<(Ph, u8)> {
    spec.split_whitespace()
        .filter_map(parse_arpabet_token)
        .collect()
}

fn lexicon_lookup(w: &str) -> Option<&'static str> {
    Some(match w {
        // Unstressed function words & pronouns (stress-timed rhythm backbone)
        "a" => "AX0",
        "an" => "AX0 N",
        "the" => "DH AX0",
        "to" => "T AX0",
        "of" => "AX0 V",
        "in" => "IH0 N",
        "on" => "AA0 N",
        "at" => "AE0 T",
        "for" => "F ER0",
        "from" => "F R AH0 M",
        "with" => "W IH0 DH",
        "by" => "B AY0",
        "as" => "AE0 Z",
        "and" => "AE0 N D",
        "or" => "AO0 R",
        "but" => "B AH0 T",
        "so" => "S OW0",
        "if" => "IH0 F",
        "than" => "DH AE0 N",
        "that" => "DH AE0 T",
        "this" => "DH IH1 S",
        "these" => "DH IY1 Z",
        "those" => "DH OW1 Z",
        "is" => "IH0 Z",
        "am" => "AE0 M",
        "are" => "AA0 R",
        "was" => "W AH0 Z",
        "were" => "W ER0",
        "be" => "B IY0",
        "been" => "B IH0 N",
        "being" => "B IY1 IH0 NG",
        "do" => "D UW0",
        "does" => "D AH0 Z",
        "did" => "D IH0 D",
        "done" => "D AH1 N",
        "have" => "HH AE0 V",
        "has" => "HH AE0 Z",
        "had" => "HH AE0 D",
        "can" => "K AX0 N",
        "could" => "K UH0 D",
        "will" => "W IH0 L",
        "would" => "W UH0 D",
        "should" => "SH UH0 D",
        "may" => "M EY1",
        "might" => "M AY1 T",
        "must" => "M AH1 S T",
        "not" => "N AA1 T",
        "no" => "N OW1",
        "yes" => "Y EH1 S",
        "yeah" => "Y AE1",
        "yep" => "Y EH1 P",
        "nope" => "N OW1 P",
        "i" => "AY1",
        "me" => "M IY0",
        "my" => "M AY0",
        "mine" => "M AY1 N",
        "you" => "Y UW0",
        "your" => "Y AO0 R",
        "yours" => "Y AO1 R Z",
        "we" => "W IY0",
        "us" => "AH0 S",
        "our" => "AW0 ER0",
        "they" => "DH EY0",
        "them" => "DH EH0 M",
        "their" => "DH EH0 R",
        "he" => "HH IY0",
        "him" => "HH IH0 M",
        "his" => "HH IH0 Z",
        "she" => "SH IY0",
        "her" => "HH ER0",
        "it" => "IH0 T",
        "its" => "IH0 T S",
        "who" => "HH UW1",
        "what" => "W AH1 T",
        "where" => "W EH1 R",
        "when" => "W EH1 N",
        "why" => "W AY1",
        "how" => "HH AW1",
        "which" => "W IH1 CH",
        "all" => "AO1 L",
        "any" => "EH1 N IY0",
        "some" => "S AH1 M",
        "one" => "W AH1 N",
        "two" => "T UW1",
        "three" => "TH R IY1",
        "four" => "F AO1 R",
        "five" => "F AY1 V",
        "six" => "S IH1 K S",
        "seven" => "S EH1 V AX0 N",
        "eight" => "EY1 T",
        "nine" => "N AY1 N",
        "ten" => "T EH1 N",
        "eleven" => "IH0 L EH1 V AX0 N",
        "twelve" => "T W EH1 L V",
        "thirteen" => "TH ER1 T IY1 N",
        "fourteen" => "F AO1 R T IY1 N",
        "fifteen" => "F IH1 F T IY1 N",
        "sixteen" => "S IH1 K S T IY1 N",
        "seventeen" => "S EH1 V AX0 N T IY1 N",
        "eighteen" => "EY1 T IY1 N",
        "nineteen" => "N AY1 N T IY1 N",
        "twenty" => "T W EH1 N T IY0",
        "thirty" => "TH ER1 T IY0",
        "forty" => "F AO1 R T IY0",
        "fifty" => "F IH1 F T IY0",
        "sixty" => "S IH1 K S T IY0",
        "seventy" => "S EH1 V AX0 N T IY0",
        "eighty" => "EY1 T IY0",
        "ninety" => "N AY1 N T IY0",
        "hundred" => "HH AH1 N D R AX0 D",
        "thousand" => "TH AW1 Z AX0 N D",
        "zero" => "Z IH1 R OW0",
        "point" => "P OY1 N T",
        "percent" => "P ER0 S EH1 N T",
        "plus" => "P L AH1 S",

        // Station cast, tech & late-night sleep vocabulary
        "mac" => "M AE1 K",
        "pc" => "P IY1 S IY1",
        "nukumi" => "N UW1 K UW0 M IY0",
        "bunshin" => "B UW1 N SH IH0 N",
        "manzai" => "M AA1 N Z AY0",
        "slop" => "S L AA1 P",
        "quark" => "K W AO1 R K",
        "qwen" => "K W EH1 N",
        "gemma" => "JH EH1 M AX0",
        "carbon" => "K AA1 R B AX0 N",
        "neon" => "N IY1 AA0 N",
        "astra" => "AE1 S T R AX0",
        "koe" => "K OW1 EY0",
        "good" => "G UH1 D",
        "night" => "N AY1 T",
        "goodnight" => "G UH0 D N AY1 T",
        "tonight" => "T AX0 N AY1 T",
        "midnight" => "M IH1 D N AY2 T",
        "evening" => "IY1 V N IH0 NG",
        "morning" => "M AO1 R N IH0 NG",
        "late" => "L EY1 T",
        "early" => "ER1 L IY0",
        "hour" => "AW1 ER0",
        "hours" => "AW1 ER0 Z",
        "time" => "T AY1 M",
        "sleep" => "S L IY1 P",
        "sleepy" => "S L IY1 P IY0",
        "sleeping" => "S L IY1 P IH0 NG",
        "asleep" => "AX0 S L IY1 P",
        "drowsy" => "D R AW1 Z IY0",
        "dream" => "D R IY1 M",
        "dreams" => "D R IY1 M Z",
        "dreaming" => "D R IY1 M IH0 NG",
        "sweet" => "S W IY1 T",
        "bed" => "B EH1 D",
        "bedside" => "B EH1 D S AY2 D",
        "pillow" => "P IH1 L OW0",
        "blanket" => "B L AE1 NG K AX0 T",
        "warm" => "W AO1 R M",
        "cozy" => "K OW1 Z IY0",
        "quiet" => "K W AY1 AX0 T",
        "quietly" => "K W AY1 AX0 T L IY0",
        "calm" => "K AA1 M",
        "soft" => "S AO1 F T",
        "softly" => "S AO1 F T L IY0",
        "gentle" => "JH EH1 N T AX0 L",
        "gently" => "JH EH1 N T L IY0",
        "slow" => "S L OW1",
        "slowly" => "S L OW1 L IY0",
        "easy" => "IY1 Z IY0",
        "rest" => "R EH1 S T",
        "relax" => "R IH0 L AE1 K S",
        "hush" => "HH AH1 SH",
        "whisper" => "W IH1 S P ER0",
        "murmur" => "M ER1 M ER0",
        "yawn" => "Y AO1 N",
        "yawning" => "Y AO1 N IH0 NG",
        "sigh" => "S AY1",
        "breath" => "B R EH1 TH",
        "breathe" => "B R IY1 DH",
        "breathing" => "B R IY1 DH IH0 NG",
        "eye" => "AY1",
        "eyes" => "AY1 Z",
        "eyelid" => "AY1 L IH0 D",
        "eyelids" => "AY1 L IH0 D Z",
        "heavy" => "HH EH1 V IY0",
        "light" => "L AY1 T",
        "lights" => "L AY1 T S",
        "right" => "R AY1 T",
        "dim" => "D IH1 M",
        "dark" => "D AA1 R K",
        "moon" => "M UW1 N",
        "moonlight" => "M UW1 N L AY2 T",
        "star" => "S T AA1 R",
        "stars" => "S T AA1 R Z",
        "sky" => "S K AY1",
        "cloud" => "K L AW1 D",
        "clouds" => "K L AW1 D Z",
        "rain" => "R EY1 N",
        "wind" => "W IH1 N D",
        "wave" => "W EY1 V",
        "waves" => "W EY1 V Z",
        "drift" => "D R IH1 F T",
        "drifting" => "D R IH1 F T IH0 NG",
        "float" => "F L OW1 T",
        "floating" => "F L OW1 T IH0 NG",
        "fade" => "F EY1 D",
        "fading" => "F EY1 D IH0 NG",
        "glow" => "G L OW1",
        "glowing" => "G L OW1 IH0 NG",
        "mmm" | "mm" => "M AH1 M",
        "hmm" | "hm" => "HH AH1 M",
        "uh" => "AH1",
        "oh" => "OW1",
        "ah" => "AA1",
        "aw" => "AO1",
        "shh" => "SH",

        // Common conversational verbs, adjectives & nouns
        "about" => "AX0 B AW1 T",
        "after" => "AE1 F T ER0",
        "again" => "AX0 G EH1 N",
        "air" => "EH1 R",
        "almost" => "AO1 L M OW2 S T",
        "already" => "AO0 L R EH1 D IY0",
        "also" => "AO1 L S OW0",
        "always" => "AO1 L W EY2 Z",
        "alright" => "AO0 L R AY1 T",
        "another" => "AX0 N AH1 DH ER0",
        "around" => "ER0 AW1 N D",
        "away" => "AX0 W EY1",
        "back" => "B AE1 K",
        "because" => "B IH0 K AO1 Z",
        "before" => "B IH0 F AO1 R",
        "behind" => "B IH0 HH AY1 N D",
        "between" => "B IH0 T W IY1 N",
        "big" => "B IH1 G",
        "bit" => "B IH1 T",
        "blue" => "B L UW1",
        "both" => "B OW1 TH",
        "brain" => "B R EY1 N",
        "broadcast" => "B R AO1 D K AE2 S T",
        "browser" => "B R AW1 Z ER0",
        "build" => "B IH1 L D",
        "call" => "K AO1 L",
        "canvas" => "K AE1 N V AX0 S",
        "change" => "CH EY1 N JH",
        "chat" => "CH AE1 T",
        "check" => "CH EH1 K",
        "clear" => "K L IH1 R",
        "close" => "K L OW1 Z",
        "closed" => "K L OW1 Z D",
        "code" => "K OW1 D",
        "coding" => "K OW1 D IH0 NG",
        "color" | "colour" => "K AH1 L ER0",
        "colors" | "colours" => "K AH1 L ER0 Z",
        "come" => "K AH1 M",
        "coming" => "K AH1 M IH0 NG",
        "comment" => "K AA1 M EH0 N T",
        "cool" => "K UW1 L",
        "corner" => "K AO1 R N ER0",
        "day" => "D EY1",
        "deep" => "D IY1 P",
        "down" => "D AW1 N",
        "draw" => "D R AO1",
        "drawing" => "D R AO1 IH0 NG",
        "each" => "IY1 CH",
        "ear" => "IH1 R",
        "ears" => "IH1 R Z",
        "end" => "EH1 N D",
        "enough" => "IH0 N AH1 F",
        "even" => "IY1 V AX0 N",
        "ever" => "EH1 V ER0",
        "every" => "EH1 V R IY0",
        "everyone" => "EH1 V R IY0 W AH2 N",
        "everything" => "EH1 V R IY0 TH IH2 NG",
        "far" => "F AA1 R",
        "fast" => "F AE1 S T",
        "feel" => "F IY1 L",
        "feeling" => "F IY1 L IH0 NG",
        "few" => "F Y UW1",
        "find" => "F AY1 N D",
        "fine" => "F AY1 N",
        "first" => "F ER1 S T",
        "frame" => "F R EY1 M",
        "frames" => "F R EY1 M Z",
        "friend" => "F R EH1 N D",
        "friends" => "F R EH1 N D Z",
        "full" => "F UH1 L",
        "fun" => "F AH1 N",
        "get" => "G EH1 T",
        "getting" => "G EH1 T IH0 NG",
        "give" => "G IH1 V",
        "go" => "G OW1",
        "going" => "G OW1 IH0 NG",
        "gone" => "G AO1 N",
        "got" => "G AA1 T",
        "great" => "G R EY1 T",
        "guess" => "G EH1 S",
        "half" => "HH AE1 F",
        "hand" => "HH AE1 N D",
        "hard" => "HH AA1 R D",
        "head" => "HH EH1 D",
        "hear" => "HH IH1 R",
        "heart" => "HH AA1 R T",
        "help" => "HH EH1 L P",
        "here" => "HH IH1 R",
        "hey" => "HH EY1",
        "hi" => "HH AY1",
        "hello" => "HH AX0 L OW1",
        "high" => "HH AY1",
        "hold" => "HH OW1 L D",
        "home" => "HH OW1 M",
        "hope" => "HH OW1 P",
        "host" => "HH OW1 S T",
        "into" => "IH0 N T AX0",
        "just" => "JH AH1 S T",
        "keep" => "K IY1 P",
        "kind" => "K AY1 N D",
        "know" => "N OW1",
        "last" => "L AE1 S T",
        "laugh" => "L AE1 F",
        "leave" => "L IY1 V",
        "left" => "L EH1 F T",
        "let" => "L EH1 T",
        "life" => "L AY1 F",
        "like" => "L AY1 K",
        "line" => "L AY1 N",
        "lines" => "L AY1 N Z",
        "listen" => "L IH1 S AX0 N",
        "listening" => "L IH1 S AX0 N IH0 NG",
        "listeners" => "L IH1 S AX0 N ER0 Z",
        "little" => "L IH1 T AX0 L",
        "live" => "L AY1 V",
        "long" => "L AO1 NG",
        "look" => "L UH1 K",
        "looking" => "L UH1 K IH0 NG",
        "looks" => "L UH1 K S",
        "love" => "L AH1 V",
        "low" => "L OW1",
        "made" => "M EY1 D",
        "make" => "M EY1 K",
        "making" => "M EY1 K IH0 NG",
        "many" => "M EH1 N IY0",
        "maybe" => "M EY1 B IY0",
        "mean" => "M IY1 N",
        "memory" => "M EH1 M ER0 IY0",
        "mind" => "M AY1 N D",
        "minute" => "M IH1 N AX0 T",
        "minutes" => "M IH1 N AX0 T S",
        "mode" => "M OW1 D",
        "model" => "M AA1 D AX0 L",
        "moment" => "M OW1 M AX0 N T",
        "more" => "M AO1 R",
        "most" => "M OW1 S T",
        "move" => "M UW1 V",
        "moving" => "M UW1 V IH0 NG",
        "much" => "M AH1 CH",
        "music" => "M Y UW1 Z IH0 K",
        "name" => "N EY1 M",
        "near" => "N IH1 R",
        "need" => "N IY1 D",
        "never" => "N EH1 V ER0",
        "new" => "N UW1",
        "next" => "N EH1 K S T",
        "nice" => "N AY1 S",
        "noise" => "N OY1 Z",
        "nothing" => "N AH1 TH IH0 NG",
        "now" => "N AW1",
        "off" => "AO1 F",
        "okay" | "ok" => "OW0 K EY1",
        "old" => "OW1 L D",
        "once" => "W AH1 N S",
        "only" => "OW1 N L IY0",
        "open" => "OW1 P AX0 N",
        "other" => "AH1 DH ER0",
        "out" => "AW1 T",
        "over" => "OW1 V ER0",
        "own" => "OW1 N",
        "paint" => "P EY1 N T",
        "painting" => "P EY1 N T IH0 NG",
        "part" => "P AA1 R T",
        "partner" => "P AA1 R T N ER0",
        "peace" => "P IY1 S",
        "peaceful" => "P IY1 S F AX0 L",
        "people" => "P IY1 P AX0 L",
        "picture" => "P IH1 K CH ER0",
        "piece" => "P IY1 S",
        "place" => "P L EY1 S",
        "play" => "P L EY1",
        "playing" => "P L EY1 IH0 NG",
        "please" => "P L IY1 Z",
        "pretty" => "P R IH1 T IY0",
        "put" => "P UH1 T",
        "quite" => "K W AY1 T",
        "radio" => "R EY1 D IY0 OW0",
        "read" => "R IY1 D",
        "ready" => "R EH1 D IY0",
        "real" => "R IY1 L",
        "really" => "R IH1 L IY0",
        "render" => "R EH1 N D ER0",
        "room" => "R UW1 M",
        "round" => "R AW1 N D",
        "run" => "R AH1 N",
        "running" => "R AH1 N IH0 NG",
        "same" => "S EY1 M",
        "say" => "S EY1",
        "saying" => "S EY1 IH0 NG",
        "scene" => "S IY1 N",
        "screen" => "S K R IY1 N",
        "see" => "S IY1",
        "seem" => "S IY1 M",
        "seems" => "S IY1 M Z",
        "set" => "S EH1 T",
        "shader" => "SH EY1 D ER0",
        "shadow" => "SH AE1 D OW0",
        "show" => "SH OW1",
        "side" => "S AY1 D",
        "silence" => "S AY1 L AX0 N S",
        "silent" => "S AY1 L AX0 N T",
        "small" => "S M AO1 L",
        "smile" => "S M AY1 L",
        "smooth" => "S M UW1 DH",
        "snooze" => "S N UW1 Z",
        "something" => "S AH1 M TH IH0 NG",
        "soon" => "S UW1 N",
        "sound" => "S AW1 N D",
        "sounds" => "S AW1 N D Z",
        "speak" => "S P IY1 K",
        "speaking" => "S P IY1 K IH0 NG",
        "stage" => "S T EY1 JH",
        "start" => "S T AA1 R T",
        "station" => "S T EY1 SH AX0 N",
        "stay" => "S T EY1",
        "still" => "S T IH1 L",
        "stop" => "S T AA1 P",
        "story" => "S T AO1 R IY0",
        "stream" => "S T R IY1 M",
        "streaming" => "S T R IY1 M IH0 NG",
        "studio" => "S T UW1 D IY0 OW0",
        "subtitle" => "S AH1 B T AY2 T AX0 L",
        "subtitles" => "S AH1 B T AY2 T AX0 L Z",
        "sure" => "SH UH1 R",
        "take" => "T EY1 K",
        "talk" => "T AO1 K",
        "talking" => "T AO1 K IH0 NG",
        "tell" => "T EH1 L",
        "thank" => "TH AE1 NG K",
        "thanks" => "TH AE1 NG K S",
        "there" => "DH EH1 R",
        "thing" => "TH IH1 NG",
        "things" => "TH IH1 NG Z",
        "think" => "TH IH1 NG K",
        "thinking" => "TH IH1 NG K IH0 NG",
        "thought" => "TH AO1 T",
        "through" => "TH R UW1",
        "tired" => "T AY1 ER0 D",
        "today" => "T AX0 D EY1",
        "together" => "T AX0 G EH1 DH ER0",
        "tomorrow" => "T AX0 M AA1 R OW0",
        "too" => "T UW1",
        "top" => "T AA1 P",
        "topic" => "T AA1 P IH0 K",
        "try" => "T R AY1",
        "turn" => "T ER1 N",
        "turns" => "T ER1 N Z",
        "under" => "AH1 N D ER0",
        "until" => "AX0 N T IH1 L",
        "up" => "AH1 P",
        "use" => "Y UW1 Z",
        "very" => "V EH1 R IY0",
        "viewer" => "V Y UW1 ER0",
        "viewers" => "V Y UW1 ER0 Z",
        "voice" => "V OY1 S",
        "voices" => "V OY1 S AX0 Z",
        "wait" => "W EY1 T",
        "waiting" => "W EY1 T IH0 NG",
        "wake" => "W EY1 K",
        "walk" => "W AO1 K",
        "want" => "W AA1 N T",
        "watch" => "W AA1 CH",
        "watching" => "W AA1 CH IH0 NG",
        "water" => "W AO1 T ER0",
        "watt" => "W AA1 T",
        "watts" => "W AA1 T S",
        "way" => "W EY1",
        "well" => "W EH1 L",
        "while" => "W AY1 L",
        "whole" => "HH OW1 L",
        "without" => "W IH0 DH AW1 T",
        "word" => "W ER1 D",
        "words" => "W ER1 D Z",
        "work" => "W ER1 K",
        "working" => "W ER1 K IH0 NG",
        "world" => "W ER1 L D",
        "write" => "R AY1 T",
        "writing" => "R AY1 T IH0 NG",
        _ => return None,
    })
}

fn letter_arpabet(ch: char) -> &'static str {
    match ch.to_ascii_lowercase() {
        'a' => "EY1",
        'b' => "B IY1",
        'c' => "S IY1",
        'd' => "D IY1",
        'e' => "IY1",
        'f' => "EH1 F",
        'g' => "JH IY1",
        'h' => "EY1 CH",
        'i' => "AY1",
        'j' => "JH EY1",
        'k' => "K EY1",
        'l' => "EH1 L",
        'm' => "EH1 M",
        'n' => "EH1 N",
        'o' => "OW1",
        'p' => "P IY1",
        'q' => "K Y UW1",
        'r' => "AA1 R",
        's' => "EH1 S",
        't' => "T IY1",
        'u' => "Y UW1",
        'v' => "V IY1",
        'w' => "D AH1 B AX0 L Y UW0",
        'x' => "EH1 K S",
        'y' => "W AY1",
        'z' => "Z IY1",
        _ => "AX0",
    }
}

fn is_known_acronym(raw: &str) -> bool {
    matches!(
        raw,
        "PC" | "AI"
            | "LLM"
            | "LLMs"
            | "SVG"
            | "JS"
            | "CSS"
            | "HTML"
            | "FPS"
            | "CPU"
            | "GPU"
            | "TV"
            | "FM"
            | "AM"
            | "JST"
            | "UTC"
            | "KO"
            | "ID"
            | "UI"
            | "API"
            | "URL"
            | "RGB"
    )
}

fn expand_contraction(w: &str) -> Option<&'static [&'static str]> {
    Some(match w {
        "i'm" => &["i", "am"],
        "i'll" => &["i", "will"],
        "i've" => &["i", "have"],
        "i'd" => &["i", "would"],
        "you're" => &["you", "are"],
        "you'll" => &["you", "will"],
        "you've" => &["you", "have"],
        "you'd" => &["you", "would"],
        "we're" => &["we", "are"],
        "we'll" => &["we", "will"],
        "we've" => &["we", "have"],
        "they're" => &["they", "are"],
        "they'll" => &["they", "will"],
        "they've" => &["they", "have"],
        "he's" => &["he", "is"],
        "she's" => &["she", "is"],
        "it's" => &["it", "is"],
        "that's" => &["that", "is"],
        "there's" => &["there", "is"],
        "here's" => &["here", "is"],
        "what's" => &["what", "is"],
        "who's" => &["who", "is"],
        "how's" => &["how", "is"],
        "let's" => &["let", "us"],
        "don't" => &["do", "not"],
        "doesn't" => &["does", "not"],
        "didn't" => &["did", "not"],
        "can't" | "cannot" => &["can", "not"],
        "won't" => &["will", "not"],
        "isn't" => &["is", "not"],
        "aren't" => &["are", "not"],
        "wasn't" => &["was", "not"],
        "weren't" => &["were", "not"],
        "couldn't" => &["could", "not"],
        "wouldn't" => &["would", "not"],
        "shouldn't" => &["should", "not"],
        "haven't" => &["have", "not"],
        "hasn't" => &["has", "not"],
        "'cause" | "cuz" => &["because"],
        "gonna" => &["going", "to"],
        "wanna" => &["want", "to"],
        "kinda" => &["kind", "of"],
        _ => return None,
    })
}

fn number_to_words(mut n: u32) -> Vec<&'static str> {
    const ONES: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 10] = [
        "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if n < 20 {
        return vec![ONES[n as usize]];
    }
    let mut out = Vec::new();
    if n >= 1000 {
        let th = (n / 1000).min(999);
        out.extend(number_to_words(th));
        out.push("thousand");
        n %= 1000;
    }
    if n >= 100 {
        out.push(ONES[(n / 100) as usize]);
        out.push("hundred");
        n %= 100;
    }
    if n >= 20 {
        out.push(TENS[(n / 10) as usize]);
        n %= 10;
        if n > 0 {
            out.push(ONES[n as usize]);
        }
    } else if n > 0 {
        out.push(ONES[n as usize]);
    }
    out
}

/// Orthographic rule-based English G2P fallback for unseen vocabulary.
/// Emits true English ARPAbet phones WITHOUT Japanese katakana epenthetic vowels.
fn rule_g2p_word(w: &str) -> Vec<(Ph, u8)> {
    let bytes = w.as_bytes();
    let len = bytes.len();
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return decode_arpabet(letter_arpabet(bytes[0] as char));
    }

    let is_v = |b: u8| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y');
    let magic_e = len >= 4
        && bytes[len - 1] == b'e'
        && !is_v(bytes[len - 2])
        && is_v(bytes[len - 3])
        && !w.ends_with("le")
        && !w.ends_with("the");
    let end_limit = if magic_e { len - 1 } else { len };

    let mut out: Vec<(Ph, u8)> = Vec::new();
    let mut stressed_assigned = false;
    let mut i = 0usize;

    while i < end_limit {
        let rem = &w[i..end_limit];
        let full_rem = &w[i..];

        // Multi-letter suffixes at end of word
        if full_rem == "tion" || full_rem == "sion" {
            let sib = if full_rem.starts_with('s') && i > 0 && is_v(bytes[i - 1]) {
                Ph::Zh
            } else {
                Ph::Sh
            };
            out.extend([(sib, 0), (Ph::Ax, 0), (Ph::N, 0)]);
            return out;
        }
        if full_rem == "ture" {
            out.extend([(Ph::Ch, 0), (Ph::Er, 0)]);
            return out;
        }
        if full_rem == "ous" {
            out.extend([(Ph::Ax, 0), (Ph::S, 0)]);
            return out;
        }
        if full_rem == "ing" {
            out.extend([(Ph::Ih, 0), (Ph::Ng, 0)]);
            return out;
        }
        if full_rem == "le" && i > 0 && !is_v(bytes[i - 1]) {
            out.extend([(Ph::Ax, 0), (Ph::L, 0)]);
            return out;
        }

        // Silent onset clusters
        if i == 0 && (rem.starts_with("kn") || rem.starts_with("gn") || rem.starts_with("pn")) {
            out.push((Ph::N, 0));
            i += 2;
            continue;
        }
        if i == 0 && rem.starts_with("wr") {
            out.push((Ph::R, 0));
            i += 2;
            continue;
        }

        // Trigraphs & digraphs (vowels + rhotics)
        macro_rules! take_v {
            ($ph:expr, $adv:expr) => {{
                let st = if !stressed_assigned {
                    stressed_assigned = true;
                    1
                } else {
                    0
                };
                out.push(($ph, st));
                i += $adv;
            }};
        }

        if rem.starts_with("igh") {
            take_v!(Ph::Ay, 3);
            continue;
        }
        if rem.starts_with("ough") {
            take_v!(Ph::Ow, 4);
            continue;
        }
        if rem.starts_with("augh") {
            take_v!(Ph::Ao, 4);
            continue;
        }
        if rem.starts_with("eer") || rem.starts_with("ear") {
            take_v!(Ph::Ih, 3);
            out.push((Ph::R, 0));
            continue;
        }
        if rem.starts_with("air") || rem.starts_with("are") {
            take_v!(Ph::Eh, 3);
            out.push((Ph::R, 0));
            continue;
        }
        if rem.starts_with("ee") || rem.starts_with("ea") {
            take_v!(Ph::Iy, 2);
            continue;
        }
        if rem.starts_with("oo") {
            let next_k = bytes.get(i + 2).copied() == Some(b'k') || bytes.get(i + 2).copied() == Some(b'd');
            take_v!(if next_k { Ph::Uh } else { Ph::Uw }, 2);
            continue;
        }
        if rem.starts_with("ai") || rem.starts_with("ay") || rem.starts_with("ei") || rem.starts_with("ey") {
            take_v!(Ph::Ey, 2);
            continue;
        }
        if rem.starts_with("oa") || rem.starts_with("oe") {
            take_v!(Ph::Ow, 2);
            continue;
        }
        if rem.starts_with("oi") || rem.starts_with("oy") {
            take_v!(Ph::Oy, 2);
            continue;
        }
        if rem.starts_with("ou") || rem.starts_with("ow") {
            let ow_end = rem == "ow" || rem.starts_with("ow") && rem.len() == 2;
            take_v!(if ow_end { Ph::Ow } else { Ph::Aw }, 2);
            continue;
        }
        if rem.starts_with("au") || rem.starts_with("aw") {
            take_v!(Ph::Ao, 2);
            continue;
        }
        if (rem.starts_with("er") || rem.starts_with("ir") || rem.starts_with("ur"))
            && !rem.as_bytes().get(2).copied().is_some_and(is_v)
        {
            take_v!(Ph::Er, 2);
            continue;
        }
        if rem.starts_with("ar") && !rem.as_bytes().get(2).copied().is_some_and(is_v) {
            take_v!(Ph::Aa, 2);
            out.push((Ph::R, 0));
            continue;
        }
        if rem.starts_with("or") && !rem.as_bytes().get(2).copied().is_some_and(is_v) {
            take_v!(Ph::Ao, 2);
            out.push((Ph::R, 0));
            continue;
        }

        // Consonant trigraphs & digraphs
        if rem.starts_with("tch") {
            out.push((Ph::Ch, 0));
            i += 3;
            continue;
        }
        if rem.starts_with("dge") {
            out.push((Ph::Jh, 0));
            i += 3;
            continue;
        }
        if rem.starts_with("sh") {
            out.push((Ph::Sh, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("ch") {
            out.push((Ph::Ch, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("th") {
            let voiced_th = i == 0 && matches!(w, "than" | "then" | "thus" | "though");
            out.push((if voiced_th { Ph::Dh } else { Ph::Th }, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("ph") {
            out.push((Ph::F, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("wh") {
            out.push((Ph::W, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("ck") {
            out.push((Ph::K, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("ng") {
            out.push((Ph::Ng, 0));
            i += 2;
            continue;
        }
        if rem.starts_with("nk") {
            out.extend([(Ph::Ng, 0), (Ph::K, 0)]);
            i += 2;
            continue;
        }
        if rem.starts_with("qu") {
            out.extend([(Ph::K, 0), (Ph::W, 0)]);
            i += 2;
            continue;
        }

        // Doubled consonant collapse (`ll`, `ss`, `tt`, `pp`, `mm`, `nn`, `dd`, `bb`, `ff`, `gg`, `zz`)
        let b = bytes[i];
        if !is_v(b) && i + 1 < end_limit && bytes[i + 1] == b && b != b'c' {
            i += 1;
            continue;
        }

        // Single vowels (honoring Magic-e tense vowel lengthening on the final vowel)
        let is_magic_target = magic_e && i + 2 == end_limit;
        match b {
            b'a' => {
                let ph = if is_magic_target {
                    Ph::Ey
                } else if stressed_assigned && i + 1 == end_limit {
                    Ph::Ax
                } else {
                    Ph::Ae
                };
                take_v!(ph, 1);
            }
            b'e' => {
                let ph = if is_magic_target { Ph::Iy } else { Ph::Eh };
                take_v!(ph, 1);
            }
            b'i' => {
                let ph = if is_magic_target { Ph::Ay } else { Ph::Ih };
                take_v!(ph, 1);
            }
            b'o' => {
                let ph = if is_magic_target { Ph::Ow } else { Ph::Aa };
                take_v!(ph, 1);
            }
            b'u' => {
                let ph = if is_magic_target { Ph::Uw } else { Ph::Ah };
                take_v!(ph, 1);
            }
            b'y' => {
                if i == 0 && i + 1 < end_limit && is_v(bytes[i + 1]) {
                    out.push((Ph::Y, 0));
                    i += 1;
                } else if i + 1 == end_limit && len <= 3 {
                    take_v!(Ph::Ay, 1);
                } else {
                    out.push((Ph::Iy, 0));
                    i += 1;
                }
            }
            b'b' => {
                out.push((Ph::B, 0));
                i += 1;
            }
            b'c' => {
                let soft_c = bytes.get(i + 1).is_some_and(|&n| matches!(n, b'e' | b'i' | b'y'));
                out.push((if soft_c { Ph::S } else { Ph::K }, 0));
                i += 1;
            }
            b'd' => {
                out.push((Ph::D, 0));
                i += 1;
            }
            b'f' => {
                out.push((Ph::F, 0));
                i += 1;
            }
            b'g' => {
                let soft_g = bytes.get(i + 1).is_some_and(|&n| matches!(n, b'e' | b'i' | b'y'));
                out.push((if soft_g { Ph::Jh } else { Ph::G }, 0));
                i += 1;
            }
            b'h' => {
                out.push((Ph::Hh, 0));
                i += 1;
            }
            b'j' => {
                out.push((Ph::Jh, 0));
                i += 1;
            }
            b'k' => {
                out.push((Ph::K, 0));
                i += 1;
            }
            b'l' => {
                out.push((Ph::L, 0));
                i += 1;
            }
            b'm' => {
                out.push((Ph::M, 0));
                i += 1;
            }
            b'n' => {
                out.push((Ph::N, 0));
                i += 1;
            }
            b'p' => {
                out.push((Ph::P, 0));
                i += 1;
            }
            b'r' => {
                out.push((Ph::R, 0));
                i += 1;
            }
            b's' => {
                let between_v = i > 0 && is_v(bytes[i - 1]) && bytes.get(i + 1).copied().is_some_and(is_v);
                out.push((if between_v { Ph::Z } else { Ph::S }, 0));
                i += 1;
            }
            b't' => {
                out.push((Ph::T, 0));
                i += 1;
            }
            b'v' => {
                out.push((Ph::V, 0));
                i += 1;
            }
            b'w' => {
                out.push((Ph::W, 0));
                i += 1;
            }
            b'x' => {
                out.extend([(Ph::K, 0), (Ph::S, 0)]);
                i += 1;
            }
            b'z' => {
                out.push((Ph::Z, 0));
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    if !out.iter().any(|(p, _)| p.is_vowel()) {
        out.push((Ph::Ax, 0));
    }
    out
}

fn word_to_phones(raw_word: &str) -> Vec<(Ph, u8)> {
    let trimmed = raw_word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if trimmed.is_empty() {
        return Vec::new();
    }
    // Mild-masked words like `f**k` or `BEEEEP` -> soft bedside `"hush"`
    if raw_word.contains('*')
        || (trimmed.starts_with('B') && trimmed.ends_with('P') && trimmed.chars().all(|c| matches!(c, 'B' | 'E' | 'P')))
    {
        return decode_arpabet("HH AH1 SH");
    }
    if is_known_acronym(trimmed) {
        let mut ac = Vec::new();
        for ch in trimmed.chars() {
            if ch.is_ascii_alphabetic() {
                ac.extend(decode_arpabet(letter_arpabet(ch)));
            }
        }
        return ac;
    }
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "fuck" | "fucking" | "shit" | "bitch" | "asshole" | "cunt" | "fag" | "nazi" | "kill"
    ) {
        return decode_arpabet("HH AH1 SH");
    }
    if let Some(spec) = lexicon_lookup(&low) {
        return decode_arpabet(spec);
    }

    // Morphological inflection stripping onto lexicon stems (`-ing`, `-ed`, `-s`, `-es`, `-ly`, `-er`)
    if let Some(stem) = low.strip_suffix("ing") {
        if stem.len() >= 2 {
            let e_stem = format!("{stem}e");
            let base = lexicon_lookup(stem)
                .or_else(|| lexicon_lookup(&e_stem))
                .or_else(|| {
                    let b = stem.as_bytes();
                    if b.len() >= 3 && b[b.len() - 1] == b[b.len() - 2] {
                        lexicon_lookup(&stem[..stem.len() - 1])
                    } else {
                        None
                    }
                });
            if let Some(spec) = base {
                let mut p = decode_arpabet(spec);
                p.extend([(Ph::Ih, 0), (Ph::Ng, 0)]);
                return p;
            }
        }
    }
    if let Some(stem) = low.strip_suffix("ed") {
        if stem.len() >= 2 {
            let e_stem = format!("{stem}e");
            if let Some(spec) = lexicon_lookup(stem).or_else(|| lexicon_lookup(&e_stem)) {
                let mut p = decode_arpabet(spec);
                match p.last().map(|(ph, _)| *ph) {
                    Some(Ph::T | Ph::D) => p.extend([(Ph::Ih, 0), (Ph::D, 0)]),
                    Some(Ph::P | Ph::K | Ph::F | Ph::Th | Ph::S | Ph::Sh | Ph::Ch) => p.push((Ph::T, 0)),
                    _ => p.push((Ph::D, 0)),
                }
                return p;
            }
        }
    }
    if let Some(stem) = low.strip_suffix("ly") {
        if let Some(spec) = lexicon_lookup(stem) {
            let mut p = decode_arpabet(spec);
            p.extend([(Ph::L, 0), (Ph::Iy, 0)]);
            return p;
        }
    }
    if let Some(stem) = low.strip_suffix('s') {
        if stem.len() >= 2 {
            let es_stem = stem.strip_suffix('e').unwrap_or("");
            if let Some(spec) = lexicon_lookup(stem).or_else(|| (!es_stem.is_empty()).then(|| lexicon_lookup(es_stem)).flatten()) {
                let mut p = decode_arpabet(spec);
                match p.last().map(|(ph, _)| *ph) {
                    Some(Ph::S | Ph::Z | Ph::Sh | Ph::Zh | Ph::Ch | Ph::Jh) => {
                        p.extend([(Ph::Ih, 0), (Ph::Z, 0)]);
                    }
                    Some(Ph::P | Ph::T | Ph::K | Ph::F | Ph::Th) => p.push((Ph::S, 0)),
                    _ => p.push((Ph::Z, 0)),
                }
                return p;
            }
        }
    }

    rule_g2p_word(&low)
}

/// Converts an English sentence into a stress-marked, coda-annotated `Vec<EnPhone>` sequence.
pub fn english_to_phones(sentence: &str) -> Vec<EnPhone> {
    let cleaned = sentence
        .replace("[House Band]", " ")
        .replace("…", "... ")
        .replace('’', "'")
        .replace('—', ", ")
        .replace(" - ", ", ")
        .replace('&', " and ")
        .replace('%', " percent ")
        .replace('+', " plus ");

    let mut seq: Vec<EnPhone> = Vec::new();
    for raw_tok in cleaned.split_whitespace() {
        let has_ellipsis = raw_tok.contains("..");
        let pause_ms: u16 = if has_ellipsis {
            300
        } else if raw_tok.ends_with(['.', '!', '?']) {
            250
        } else if raw_tok.ends_with([',', ';', ':']) {
            160
        } else {
            0
        };

        let core = raw_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '*' && c != '\'');
        if !core.is_empty() {
            let low_core = core.to_ascii_lowercase();
            let mut sub_words: Vec<String> = Vec::new();
            if let Some(expanded) = expand_contraction(&low_core) {
                for &ew in expanded {
                    sub_words.push(ew.to_string());
                }
            } else if let Some(poss_stem) = low_core.strip_suffix("'s") {
                if !poss_stem.is_empty() {
                    sub_words.push(format!("{poss_stem}s"));
                }
            } else if core.chars().all(|c| c.is_ascii_digit() || c == '.') && core.chars().any(|c| c.is_ascii_digit()) {
                if let Some((lhs, rhs)) = core.split_once('.') {
                    if let Ok(n) = lhs.parse::<u32>() {
                        for w in number_to_words(n.min(999_999)) {
                            sub_words.push(w.to_string());
                        }
                    }
                    if !rhs.is_empty() {
                        sub_words.push("point".to_string());
                        for d in rhs.chars().filter(|c| c.is_ascii_digit()) {
                            let dw = number_to_words((d as u8 - b'0') as u32);
                            for w in dw {
                                sub_words.push(w.to_string());
                            }
                        }
                    }
                } else if let Ok(n) = core.parse::<u32>() {
                    for w in number_to_words(n.min(999_999)) {
                        sub_words.push(w.to_string());
                    }
                }
            } else {
                for part in core.split(|c: char| !c.is_ascii_alphanumeric() && c != '*') {
                    if !part.is_empty() {
                        sub_words.push(part.to_string());
                    }
                }
            }

            for sw in sub_words {
                let phones = word_to_phones(&sw);
                if phones.is_empty() {
                    continue;
                }
                // Identify which consonants stand in syllable coda (after the last vowel, or before another consonant)
                let n_p = phones.len();
                for (idx, &(ph, st)) in phones.iter().enumerate() {
                    let next_is_vowel = phones.get(idx + 1).is_some_and(|(np, _)| np.is_vowel());
                    let prev_had_vowel = phones[..idx].iter().any(|(pp, _)| pp.is_vowel());
                    let in_coda = !ph.is_vowel() && prev_had_vowel && !next_is_vowel && idx + 1 <= n_p;
                    seq.push(EnPhone {
                        ph,
                        stress: st,
                        in_coda,
                        word_start: idx == 0,
                    });
                }
            }
        }

        if pause_ms > 0 && !seq.is_empty() && !matches!(seq.last().map(|p| p.ph), Some(Ph::Pau(_))) {
            seq.push(EnPhone {
                ph: Ph::Pau(pause_ms),
                stress: 0,
                in_coda: false,
                word_start: false,
            });
        }
    }

    while matches!(seq.last().map(|p| p.ph), Some(Ph::Pau(_))) {
        seq.pop();
    }
    seq
}

fn base_phone_frames(ep: EnPhone, is_phrase_final: bool) -> usize {
    let base: f64 = match ep.ph {
        Ph::Pau(ms) => return ((ms as usize) / 10).clamp(6, 40),
        // Tense vowels & diphthongs
        Ph::Ay | Ph::Oy | Ph::Aw => 13.5,
        Ph::Ey | Ph::Ow => 12.5,
        Ph::Iy | Ph::Aa | Ph::Ao | Ph::Uw | Ph::Er => 11.0,
        Ph::Ae => 10.5,
        // Lax vowels
        Ph::Eh | Ph::Ah => 8.2,
        Ph::Ih | Ph::Uh => 6.8,
        // Unstressed schwa: crisp short reduction!
        Ph::Ax => 4.8,
        // Consonants (coda consonants stay compact without vowel epenthesis!)
        Ph::S | Ph::Sh => if ep.in_coda { 6.5 } else { 8.0 },
        Ph::Z | Ph::Zh => if ep.in_coda { 5.5 } else { 7.0 },
        Ph::Ch | Ph::Jh => if ep.in_coda { 6.5 } else { 8.0 },
        Ph::F | Ph::Th => if ep.in_coda { 5.5 } else { 7.0 },
        Ph::V | Ph::Dh => if ep.in_coda { 4.5 } else { 5.5 },
        Ph::P | Ph::T | Ph::K => if ep.in_coda { 3.5 } else { 6.0 },
        Ph::B | Ph::D | Ph::G => if ep.in_coda { 3.2 } else { 5.2 },
        Ph::M | Ph::N | Ph::Ng => if ep.in_coda { 5.2 } else { 5.8 },
        Ph::L | Ph::R => if ep.in_coda { 5.0 } else { 5.5 },
        Ph::W | Ph::Y => 4.8,
        Ph::Hh => 5.2,
    };

    let mut mult = 1.0;
    if ep.ph.is_vowel() {
        mult *= match ep.stress {
            1 => 1.24,
            2 => 1.08,
            _ => 0.78,
        };
        if is_phrase_final {
            mult *= 1.28;
        }
    }
    (base * mult).round().clamp(2.0, 26.0) as usize
}

/// Synthesizes an English line directly into 24 kHz PCM + syllable `mora_starts_ms` + `MouthSpan`
/// using the pure-Rust `KOE1` (`52 Bytes / 10 ms`) vocal-tract renderer.
pub fn synth_english(
    speaker: &str,
    english_text: &str,
    voice: Option<VoiceOverride>,
    work: &Path,
) -> Option<TimedUtterance> {
    let phones = english_to_phones(english_text);
    if !phones.iter().any(|p| p.ph.is_vowel()) {
        return None;
    }

    let persona = EnSpeaker::from_name(speaker);
    let (base_f0, tract_scale, persona_chink) = persona.vocal_params();
    let v = voice.unwrap_or(VoiceOverride {
        rate: 0.84,
        hz_scale: 0.96,
        breath_scale: 1.20,
    });
    let speed = v.rate.clamp(0.68, 1.45);
    let f0_center = (base_f0 * v.hz_scale.clamp(0.88, 1.12)).clamp(95.0, 340.0);
    let breath_mult = v.breath_scale.clamp(0.80, 1.40);
    let is_question = english_text.trim_end().ends_with('?');

    // 1) Schedule 10 ms frame spans for every phone (with lead-in & tail silence)
    struct Span {
        ep: EnPhone,
        a: usize,
        b: usize,
        next_v: [f64; 4],
    }

    let mut next_vowel_form = [520.0, 1520.0, 2860.0, -1.5];
    let mut upcoming_v = vec![next_vowel_form; phones.len()];
    for (idx, ep) in phones.iter().enumerate().rev() {
        if ep.ph.is_vowel() {
            next_vowel_form = vowel_targets(ep.ph).0;
        }
        upcoming_v[idx] = next_vowel_form;
    }

    let mut spans: Vec<Span> = Vec::with_capacity(phones.len());
    let mut cur_fr = 4usize; // 40 ms quiet lead-in
    for (idx, &ep) in phones.iter().enumerate() {
        let phrase_final = phones[idx + 1..]
            .iter()
            .take_while(|n| !matches!(n.ph, Ph::Pau(_)))
            .all(|n| !n.ph.is_vowel());
        let raw_len = base_phone_frames(ep, phrase_final);
        let dur_fr = if matches!(ep.ph, Ph::Pau(_)) {
            ((raw_len as f64) / speed.sqrt()).round().clamp(6.0, 48.0) as usize
        } else {
            ((raw_len as f64) / speed).round().clamp(2.0, 34.0) as usize
        };
        spans.push(Span {
            ep,
            a: cur_fr,
            b: cur_fr + dur_fr,
            next_v: upcoming_v[idx],
        });
        cur_fr += dur_fr;
    }
    let total_fr = (cur_fr + 8).min(3600); // +80 ms gentle tail
    if total_fr < 12 {
        return None;
    }

    // 2) Build continuous 10 ms trajectories: F0, voicing, formants [F1,F2,F3,off], air [12], nasal, plosive
    let h_grid = grid::<28>(10800.0);
    let g_grid = grid::<12>(11000.0);
    let mut form = vec![[500.0, 1480.0, 2840.0, -3.0]; total_fr];
    let mut vo = vec![0.0f64; total_fr];
    let mut f0_st = vec![0.0f64; total_fr];
    let mut air = vec![[-95.0f64; 12]; total_fr];
    let mut nasal_kind = vec![0u8; total_fr];
    let mut vstop_mask = vec![false; total_fr];
    let mut plosive_flag = vec![0.0f64; total_fr];
    let mut vowel_w = vec![0.0f64; total_fr];

    // Identify intonational phrases (split by Ph::Pau) for smooth Pierrehumbert stress contours
    let speech_start = spans.first().map(|s| s.a).unwrap_or(0);
    let speech_end = spans.last().map(|s| s.b).unwrap_or(total_fr).max(speech_start + 1);
    for i in 0..total_fr {
        let u = ((i.saturating_sub(speech_start)) as f64 / (speech_end - speech_start) as f64).clamp(0.0, 1.0);
        // Calm late-night bedtime declination (-2.6 st across utterance; gentle +2.4 st tail lift on '?')
        let tail = if is_question && u > 0.78 {
            2.6 * ((u - 0.78) / 0.22).powi(2)
        } else if u > 0.80 {
            -1.3 * ((u - 0.80) / 0.20)
        } else {
            0.0
        };
        f0_st[i] = 0.9 - 2.5 * u + tail;
    }

    let mut mora_starts_ms: Vec<u32> = Vec::new();
    let mut mouth: Vec<MouthSpan> = Vec::new();

    for sp in &spans {
        let len = (sp.b - sp.a).max(1);
        let (m_shape, m_depth) = sp.ep.ph.mouth_shape();
        if !matches!(sp.ep.ph, Ph::Pau(_)) {
            mouth.push(MouthSpan {
                start_ms: (sp.a * 10) as u32,
                end_ms: (sp.b * 10) as u32,
                shape: m_shape,
                depth: m_depth,
            });
        }
        if sp.ep.ph.is_vowel() {
            mora_starts_ms.push((sp.a * 10) as u32);
        }

        // Pitch accent bump on primary/secondary stressed vowels
        if sp.ep.ph.is_vowel() && sp.ep.stress > 0 {
            let bump = if sp.ep.stress == 1 { 2.05 } else { 0.95 };
            let center_i = sp.a as f64 + 0.42 * len as f64;
            let width_i = (0.65 * len as f64).max(3.5);
            let lo = sp.a.saturating_sub(4);
            let hi = (sp.b + 5).min(total_fr);
            for idx_f in lo..hi {
                f0_st[idx_f] += bump * bell(idx_f as f64, center_i, width_i);
            }
        }

        for k in 0..len {
            let i = sp.a + k;
            if i >= total_fr {
                break;
            }
            let u = (k as f64 + 0.5) / len as f64;
            match sp.ep.ph {
                Ph::Pau(_) => {
                    vo[i] = 0.0;
                }
                ph if ph.is_vowel() => {
                    let (t0, t1) = vowel_targets(ph);
                    let s = (u * u * (3.0 - 2.0 * u)).clamp(0.0, 1.0);
                    form[i] = [
                        (t0[0] + s * (t1[0] - t0[0])) * tract_scale[0],
                        (t0[1] + s * (t1[1] - t0[1])) * tract_scale[1],
                        (t0[2] + s * (t1[2] - t0[2])) * tract_scale[2],
                        t0[3] + s * (t1[3] - t0[3]),
                    ];
                    vo[i] = if ph == Ph::Ax { 0.78 } else { 0.94 };
                    vowel_w[i] = 1.0;
                }
                Ph::R => {
                    // True American English /ɹ/: deep F3 = 1650 Hz dip!
                    form[i] = [
                        395.0 * tract_scale[0],
                        1280.0 * tract_scale[1],
                        1650.0 * tract_scale[2],
                        -2.0,
                    ];
                    vo[i] = 0.86;
                    vowel_w[i] = 0.55;
                }
                Ph::L => {
                    let f2_l = if sp.ep.in_coda { 960.0 } else { 1160.0 };
                    form[i] = [
                        375.0 * tract_scale[0],
                        f2_l * tract_scale[1],
                        2960.0 * tract_scale[2],
                        -1.8,
                    ];
                    vo[i] = 0.86;
                    vowel_w[i] = 0.55;
                }
                Ph::W => {
                    form[i] = [
                        355.0 * tract_scale[0],
                        810.0 * tract_scale[1],
                        2620.0 * tract_scale[2],
                        -2.2,
                    ];
                    vo[i] = 0.88;
                    vowel_w[i] = 0.50;
                }
                Ph::Y => {
                    form[i] = [
                        320.0 * tract_scale[0],
                        2860.0 * tract_scale[1],
                        3620.0 * tract_scale[2],
                        -2.2,
                    ];
                    vo[i] = 0.88;
                    vowel_w[i] = 0.50;
                }
                Ph::M => {
                    form[i] = [
                        255.0 * tract_scale[0],
                        720.0 * tract_scale[1],
                        2360.0 * tract_scale[2],
                        -1.6,
                    ];
                    vo[i] = 0.82;
                    nasal_kind[i] = 1;
                }
                Ph::N => {
                    form[i] = [
                        275.0 * tract_scale[0],
                        1740.0 * tract_scale[1],
                        2720.0 * tract_scale[2],
                        -2.0,
                    ];
                    vo[i] = 0.82;
                    nasal_kind[i] = 2;
                }
                Ph::Ng => {
                    form[i] = [
                        280.0 * tract_scale[0],
                        1980.0 * tract_scale[1],
                        2600.0 * tract_scale[2],
                        -2.2,
                    ];
                    vo[i] = 0.82;
                    nasal_kind[i] = 2;
                }
                Ph::B | Ph::D | Ph::G => {
                    let loc = match sp.ep.ph {
                        Ph::B => [235.0, 760.0, 2320.0, -4.8],
                        Ph::D => [240.0, 1800.0, 2760.0, -4.6],
                        _ => [245.0, (0.55 * sp.next_v[1] + 620.0).clamp(1150.0, 2480.0), 2420.0, -4.6],
                    };
                    form[i] = [
                        loc[0] * tract_scale[0],
                        loc[1] * tract_scale[1],
                        loc[2] * tract_scale[2],
                        loc[3],
                    ];
                    let in_closure = k + 1 < len;
                    vo[i] = if sp.ep.in_coda { 0.45 } else { 0.58 };
                    vstop_mask[i] = in_closure;
                    if !in_closure {
                        let c_hz = match sp.ep.ph {
                            Ph::B => 1050.0,
                            Ph::D => 3150.0,
                            _ => 1850.0,
                        };
                        fill_cons_air(&mut air[i], &g_grid, c_hz, 0.58, -45.5);
                    }
                }
                Ph::P | Ph::T | Ph::K => {
                    let loc = match sp.ep.ph {
                        Ph::P => [250.0, 760.0, 2380.0, -3.5],
                        Ph::T => [265.0, 1840.0, 2820.0, -3.5],
                        _ => [265.0, (0.58 * sp.next_v[1] + 640.0).clamp(1180.0, 2540.0), 2460.0, -3.5],
                    };
                    form[i] = [
                        loc[0] * tract_scale[0],
                        loc[1] * tract_scale[1],
                        loc[2] * tract_scale[2],
                        loc[3],
                    ];
                    vo[i] = 0.0;
                    plosive_flag[i] = 0.85;
                    let burst_frames = if sp.ep.in_coda { 1 } else { 2.min(len) };
                    if k + burst_frames >= len {
                        let (c_hz, w_oct, lvl) = match sp.ep.ph {
                            Ph::P => (1120.0, 0.72, if sp.ep.in_coda { -48.0 } else { -42.5 }),
                            Ph::T => (3720.0, 0.52, if sp.ep.in_coda { -47.0 } else { -41.0 }),
                            _ => (1960.0, 0.42, if sp.ep.in_coda { -47.5 } else { -41.5 }),
                        };
                        fill_cons_air(&mut air[i], &g_grid, c_hz, w_oct, lvl);
                    }
                }
                Ph::F | Ph::V | Ph::Th | Ph::Dh | Ph::S | Ph::Z | Ph::Sh | Ph::Zh => {
                    let is_voiced = matches!(sp.ep.ph, Ph::V | Ph::Dh | Ph::Z | Ph::Zh);
                    let (loc, c_hz, w_oct, base_lvl) = match sp.ep.ph {
                        Ph::F | Ph::V => ([310.0, 1280.0, 2580.0, -3.0], 1880.0, 0.78, -45.5),
                        Ph::Th | Ph::Dh => ([330.0, 1680.0, 2780.0, -3.0], 4150.0, 0.92, -47.0),
                        Ph::S | Ph::Z => ([315.0, 1820.0, 2840.0, -2.8], 5250.0, 0.40, -40.8),
                        _ => ([305.0, 2280.0, 2980.0, -2.8], 3340.0, 0.46, -40.8),
                    };
                    form[i] = [
                        loc[0] * tract_scale[0],
                        loc[1] * tract_scale[1],
                        loc[2] * tract_scale[2],
                        loc[3],
                    ];
                    vo[i] = if is_voiced { 0.68 } else { 0.0 };
                    let env_db = 2.5 * (PI * u).sin();
                    let coda_trim = if sp.ep.in_coda {
                        -2.2
                    } else if sp.ep.word_start {
                        0.8
                    } else {
                        0.0
                    };
                    fill_cons_air(
                        &mut air[i],
                        &g_grid,
                        c_hz,
                        w_oct,
                        base_lvl + env_db + coda_trim - if is_voiced { 2.5 } else { 0.0 },
                    );
                }
                Ph::Ch | Ph::Jh => {
                    let is_voiced = sp.ep.ph == Ph::Jh;
                    form[i] = [
                        308.0 * tract_scale[0],
                        2320.0 * tract_scale[1],
                        3020.0 * tract_scale[2],
                        -3.0,
                    ];
                    let closed = u < 0.36 && len >= 3;
                    vo[i] = if is_voiced {
                        if closed { 0.42 } else { 0.66 }
                    } else {
                        0.0
                    };
                    vstop_mask[i] = is_voiced && closed;
                    plosive_flag[i] = if closed { 0.85 } else { 0.0 };
                    if !closed {
                        let rel_u = ((u - 0.36) / 0.64).clamp(0.0, 1.0);
                        fill_cons_air(
                            &mut air[i],
                            &g_grid,
                            3380.0,
                            0.46,
                            -40.5 + 2.2 * (PI * rel_u).sin() - if is_voiced { 2.5 } else { 0.0 },
                        );
                    }
                }
                Ph::Hh => {
                    form[i] = [
                        sp.next_v[0] * tract_scale[0],
                        sp.next_v[1] * tract_scale[1],
                        sp.next_v[2] * tract_scale[2],
                        -3.2,
                    ];
                    vo[i] = 0.0;
                    let c_hz = (sp.next_v[1] * tract_scale[1]).clamp(1050.0, 3100.0);
                    fill_cons_air(&mut air[i], &g_grid, c_hz, 0.75, -45.5 + 2.0 * (PI * u).sin());
                }
                _ => {}
            }
        }
    }

    // Smooth formant & F0 trajectories for legato English coarticulation
    for j in 0..4 {
        let col: Vec<f64> = form.iter().map(|z| z[j]).collect();
        let sm = smooth(&col, 0.92);
        for i in 0..total_fr {
            form[i][j] = sm[i];
        }
    }
    let f0_sm = smooth(&f0_st, 1.85);
    let edge = smooth(
        &vo.iter()
            .map(|&x| if x > 0.105 { 1.0 } else { 0.0 })
            .collect::<Vec<_>>(),
        0.85,
    );

    // 3) Compile 52-byte KOE1 frames (`rows`)
    let mut rows = vec![[0u8; 52]; total_fr];
    let mut rng = LocalRng::new(719);
    let (mut pos, mut vel) = (0.0f64, 0.0f64);
    let breath_db = 3.2 * (breath_mult - 1.0);

    for i in 0..total_fr {
        let drive = rng.uniform(-1.0, 1.0) + rng.uniform(-1.0, 1.0) + rng.uniform(-1.0, 1.0);
        vel += 0.01 * (930.0 * (drive - pos) - 30.0 * vel);
        pos += 0.01 * vel;

        let m = &mut rows[i];
        m[2] = if vo[i] <= 0.105 && plosive_flag[i] > 0.35 {
            40
        } else {
            128
        };
        m[3] = if vo[i] > 0.105 { 12 } else { 0 };
        m[32..40].copy_from_slice(&[128, 239, 36, 63, 175, 200, 15, 52]);

        if vo[i] > 0.105 {
            let wob = pos.tanh();
            let f = (f0_center * 2f64.powf(f0_sm[i] / 12.0 + wob * 36.0 / 1200.0)).clamp(85.0, 480.0);
            set(m, f);
            let [a, b, c, offset] = form[i];
            let amp = -16.8 + offset + 2.0 * db(vo[i]) + 0.9 * wob - 2.6 * (1.0 - edge[i]);
            let mut body = h_grid.map(|z| tract_envelope(z, form[i]));
            let base = interp(&body, erb(f, 28, 10800.0));
            let opened = 0.62 * bell(a, 830.0, 160.0) * bell(b, 1540.0, 340.0);
            for j in 0..28 {
                let mut z = body[j] - base;
                if vstop_mask[i] {
                    z -= 16.0 * ((h_grid[j] - 350.0) / 240.0).clamp(0.0, 1.0);
                } else if nasal_kind[i] > 0 {
                    if nasal_kind[i] == 1 {
                        z += 9.0 * bell(h_grid[j], 235.0, 115.0)
                            - 14.0 * bell(h_grid[j], 880.0, 230.0)
                            - 12.0 * bell(h_grid[j], 1680.0, 340.0)
                            - 11.0 * ((h_grid[j] - 480.0) / 340.0).clamp(0.0, 1.0);
                    } else {
                        z += 6.5 * bell(h_grid[j], 265.0, 110.0)
                            + 3.2 * bell(h_grid[j], 1060.0, 190.0)
                            - 12.0 * bell(h_grid[j], 1440.0, 230.0)
                            - 9.0 * bell(h_grid[j], 2460.0, 300.0)
                            - 6.0 * ((h_grid[j] - 1650.0) / 520.0).clamp(0.0, 1.0);
                    }
                } else if a < 330.0 {
                    z -= 9.0 * ((h_grid[j] - 420.0) / 320.0).clamp(0.0, 1.0);
                }
                // Soft drowsy high-end spectral tilt so voices sound warm & velvety at night
                let sleepy_tilt = 2.8 * (h_grid[j] / 2800.0).min(1.2);
                body[j] = (if h_grid[j] < 280.0 && nasal_kind[i] == 0 {
                    0.0
                } else {
                    z.max(-63.0)
                }) * (1.0 - opened)
                    + opened * OPEN_BODY[j]
                    - sleepy_tilt;
            }
            let norm = energy(&body, f);
            for j in 0..28 {
                m[4 + j] = q(amp + body[j] - norm);
            }
            add_warmth(m, &h_grid, vowel_w[i]);
            for j in 0..12 {
                air[i][j] = air[i][j].max(
                    amp - 50.0
                        + breath_db
                        + 24.0 * persona_chink
                        + 5.5 * bell(g_grid[j], b, 480.0)
                        + 2.8 * bell(g_grid[j], c, 730.0)
                        - (g_grid[j] - 3900.0).max(0.0) / 520.0,
                );
            }
        }
        for j in 0..12 {
            m[40 + j] = q(air[i][j]);
        }
    }

    let n = rows.len() * H;
    let use_fs01 = !work.join("duo_fs01.off").exists()
        && std::env::var("KOE_DUO_FS01").as_deref() != Ok("0");
    let y = if use_fs01 {
        night_fs01(&rows)?
    } else {
        astra_fit::render_duo_line_dance_fs01(&rows, n, false)?
    };
    let peak = y.iter().map(|z| z.abs()).fold(0.0f32, f32::max);
    if peak < 1e-6 || !y.iter().all(|z| z.is_finite()) {
        return None;
    }
    let live = y.chunks(H).filter(|c| level(c) > -46.0).count().max(1);
    let target_db = -19.5 + 10.0 * (live as f64).log10();
    let scale = 10f32
        .powf(((target_db - level(&y)) / 20.0) as f32)
        .min(0.86 / peak);
    let pcm: Vec<i16> = y
        .iter()
        .map(|s| (s * scale * 32767.0).round() as i16)
        .collect();

    if mora_starts_ms.is_empty() {
        mora_starts_ms.push(0);
    }

    Some(TimedUtterance {
        voice_route: persona.route_label(),
        sr: 24000,
        pcm,
        beep_ranges: Vec::new(),
        mora_starts_ms,
        mouth,
    })
}

// Convert the 10 ms KOE1 envelope, phases and noise density directly to
// Genesis atoms. No intermediate waveform or pitch estimation.
fn night_fs01(rows: &[Frame]) -> Option<Vec<f32>> {
    use astra_fit::duo_astra_stage::{finish, minimum_phase_24k};
    use std::fmt::Write;
    let mut packet = Vec::with_capacity(16 + rows.len() * 132);
    packet.extend_from_slice(b"FS01");
    for v in [48000, rows.len() * 480, rows.len()] {
        packet.extend_from_slice(&(v as u32).to_le_bytes());
    }
    let code = |v: f64| (210. + 40. * v.log10()).round().clamp(0., 255.) as u8;
    let edge = |i: usize| ((400. * 30f64.powf(i as f64 / 36.) - 200.) / 50.).ceil() as usize;
    let edges: [usize; 37] = std::array::from_fn(edge);
    let (mut angle, mut prev) = (0., 0.);
    for m in rows {
        let mut row = [0u8; 132];
        let f = hz(m);
        // KOE1 advances before sample zero. FS01 stores phase at the
        // hop centre, 120 samples into the voiced run at 24 kHz.
        angle = if f == 0. { 0. } else { (angle + 0.005 * (prev + f)) % 1. };
        prev = f;
        let air: [f64; 12] = std::array::from_fn(|i| val(m[40 + i]));
        let mut noise = [0.; 36];
        // 50 Hz FS01 bins versus 24 kHz / 512 in the KOE1 noise density.
        for (b, p) in noise.iter_mut().enumerate() {
            for j in edges[b]..edges[b + 1] {
                *p += (pow(interp(&air, erb(j as f64 * 50., 12, 11000.))) - pow(-95.)).max(0.) * 512. / 480.;
            }
        }
        if f > 0. {
            let env: [f64; 28] = std::array::from_fn(|i| val(m[4 + i]));
            let phase = minimum_phase_24k(&env);
            for k in 1..=(11000. / f) as usize {
                let freq = f * k as f64;
                let amp = pow(interp(&env, erb(freq, 28, 10800.)) / 2.) * ((11000. - freq) / 600.).min(1.);
                // As in Genesis encode132, carry the energy above atom 24 in the residual.
                if k > 24 {
                    let b = (((freq + 200.) / 400.).ln() * 36. / 30f64.ln()) as usize;
                    noise[b.min(35)] += amp * amp * 0.5;
                    continue;
                }
                let off = 4 * (k - 1);
                let phi = interp(&phase, freq * 512. / 24000.)
                    + if k <= 8 { (m[31 + k] as f64 / 128. - 1.) * PI } else { -PI / 2. };
                row[off..off + 2].copy_from_slice(&((freq * 4.).round() as u16).to_le_bytes());
                row[off + 2] = code(amp);
                row[off + 3] = (((angle + f / 24000.) * k as f64 + phi / (2. * PI)) * 256.).round() as i32 as u8;
            }
        }
        for (b, p) in noise.iter().enumerate() { row[96 + b] = code(p.sqrt()); }
        packet.extend_from_slice(&row);
    }
    let mut request = String::with_capacity(3 + 2 * packet.len());
    request.push_str("FS:");
    for byte in packet { write!(request, "{byte:02x}").ok()?; }
    let body = super::solo::genesis_duo::call_worker(&request)?;
    if body.len() != 9 + rows.len() * 480 * 4 || body[..5] != [1, 0, 0, 0, 0]
        || u32::from_le_bytes(body[5..9].try_into().ok()?) as usize != rows.len()
    {
        return None;
    }
    let y: Vec<_> = body[9..].chunks_exact(8)
        .map(|x| f32::from_le_bytes(x[..4].try_into().unwrap()))
        .collect();
    if !y.iter().all(|v| v.is_finite()) { return None; }
    finish(rows, y)
}

fn fill_cons_air(dst: &mut [f64; 12], g_grid: &[f64; 12], center_hz: f64, width_oct: f64, peak_db: f64) {
    for j in 0..12 {
        let roll_hi = ((g_grid[j] - 5650.0).max(0.0) / 330.0).min(18.0);
        let z = peak_db - 10.0 * ((g_grid[j] / center_hz).log2() / width_oct).powi(2) - roll_hi;
        if z > dst[j] {
            dst[j] = z;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_g2p_avoids_katakana_epenthesis_and_separates_r_from_l() {
        // "good night" must have exactly 2 vowel nuclei (/UH/ and /AY/), NOT 5 katakana moras ("グッドナイト")!
        let gn = english_to_phones("Good night...");
        let vowels: Vec<Ph> = gn.iter().filter(|p| p.ph.is_vowel()).map(|p| p.ph).collect();
        assert_eq!(vowels, vec![Ph::Uh, Ph::Ay], "good night must stay 2 crisp English syllables");
        assert!(gn.iter().any(|p| p.ph == Ph::D && p.in_coda));
        assert!(gn.iter().any(|p| p.ph == Ph::T && p.in_coda));

        // Verify rhotic /ER/ vs non-rhotic /EH/ F3 separation (> 1100 Hz)
        let f3_er = vowel_targets(Ph::Er).0[2];
        let f3_eh = vowel_targets(Ph::Eh).0[2];
        assert!(
            f3_eh - f3_er > 1100.0,
            "English rhotic /ER/ must have deep low F3 ({f3_er} vs {f3_eh})"
        );

        // Contractions, numbers, and unseen words all produce valid vowel-bearing syllables
        let mixed = english_to_phones("We're drifting softly through 24 dreamy shaders tonight.");
        assert!(mixed.iter().filter(|p| p.ph.is_vowel()).count() >= 10);
    }

    #[test]
    fn english_koe1_renders_distinct_pc_mac_and_mc_voices_with_lipsync() {
        let tmp = std::env::temp_dir().join(format!("en_koe1_ut_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);
        let line = "Yawn... sweet dreams everyone, let's drift along quietly tonight...";

        let u_pc = synth_english("PC", line, None, &tmp).expect("PC English KOE1");
        let u_mc = synth_english("司会", line, None, &tmp).expect("MC English KOE1");
        let u_mac = synth_english("Mac", line, None, &tmp).expect("Mac English KOE1");

        assert_eq!(u_pc.voice_route, "PC / EN-KOE1 Night");
        assert_eq!(u_mc.voice_route, "MC / EN-KOE1 Night");
        assert_eq!(u_mac.voice_route, "Mac / EN-KOE1 Night");
        assert_ne!(u_pc.pcm, u_mac.pcm);
        assert_ne!(u_mc.pcm, u_mac.pcm);
        assert_ne!(u_pc.pcm, u_mc.pcm);
        for u in [&u_pc, &u_mc, &u_mac] {
            assert_eq!(u.pcm.len(), 110_160); // pre-migration night clock
            assert_eq!(u.mora_starts_ms, u_pc.mora_starts_ms);
            assert_eq!(u.mouth, u_pc.mouth);
            assert_eq!(u.sr, 24000);
            assert!(u.pcm.len() > 24000, "utterance should span > 1 second");
            assert!(!u.mora_starts_ms.is_empty());
            assert!(!u.mouth.is_empty());
            assert!(u.pcm.iter().any(|&s| s.unsigned_abs() > 800));
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
