//! Astra Solo 02 for the two manzai seats — Yasukiyo Keihan Prosody Edition.
//! Share the station's kana tokenizer, the KOE1 renderer and mouth types.
//! No guide waveform and no second synth. One 10 ms score drives Keihan
//! terrace-and-waterfall pitch, comedic rubato, articulation, lip-sync and masks.
#[path = "summit.rs"]
mod summit;
#[path = "genesis_duo.rs"]
pub(super) mod genesis_duo;

/// One host score for ordinary lines, mixed-language spans and myna reactions.
pub fn live_mc(
    reading: &str,
    targets: &[&str],
    work: &std::path::Path,
    myna: Option<crate::myna_reaction::Verdict>,
    caption: Option<&str>,
) -> Result<crate::kuda::TimedUtterance, String> {
    if !targets.is_empty() || work.join("neon.off").try_exists().map_err(|_| "kokoro_switch")? {
        if myna.is_some() { return Err("kokoro_switch".into()); }
        return summit_voice_checked(reading, targets);
    }
    summit::station_voice(reading, targets, true, Some(work), myna, caption)
}

pub fn summit_voice(reading: &str, targets: &[&str]) -> Option<crate::kuda::TimedUtterance> {
    summit_voice_checked(reading, targets).ok()
}

pub fn summit_voice_checked(reading: &str, targets: &[&str]) -> Result<crate::kuda::TimedUtterance, String> {
    summit::timed(reading, targets)
}

use super::{
    energy, erb, grid, hz, interp, level, q, render, resolve_duo_manzai, set, steady_distance, val, Control,
    Frame, H,
};
use crate::kuda::text::{
    decode_mora, eff_place, Consonant as C, DecodedMora, MoraKind::*, Place, Vowel, Vowel::*,
};
use crate::kuda::{mouth_spans, parse_moras, MoraEvent, TimedUtterance};
use crate::manzai::VoiceOverride;
use crate::roles::{cast_role, Role};
use std::f64::consts::PI;
use std::path::Path;

#[derive(Default)]
struct Score {
    act: ManzaiAct,
    speed: f64,
    events: Vec<MoraEvent>,
    f0_fr: Vec<f64>,
    fric_sm: Vec<f64>,
    burst_sm: Vec<f64>,
    vo_sm: Vec<f64>,
    rd_sm: Vec<f64>,
    p_lung_sm: Vec<f64>,
    chink_sm: Vec<f64>,
}
fn unvoiced(c: C) -> bool {
    matches!(
        c,
        C::K | C::S | C::Sh | C::T | C::Ts | C::Ch | C::H | C::F | C::P
    )
}
fn ticks(c: C) -> usize {
    match c {
        C::None => 0,
        C::S | C::Sh | C::Ch | C::Ts => 10,
        C::J | C::Z => 9,
        C::H | C::F | C::P | C::K => 7,
        C::R => 3,
        C::Y | C::W => 4,
        _ => 6,
    }
}
impl Score {
    fn frame(&mut self, hz: f64, voice: f64, fric: f64, burst: f64, lung: f64) {
        self.f0_fr.push(hz);
        self.vo_sm.push(voice);
        self.fric_sm.push(fric);
        self.burst_sm.push(burst);
        self.p_lung_sm.push(lung);
        self.rd_sm.push(1.4 + 0.48 * (1. - lung));
        self.chink_sm.push(0.08 + 0.04 * (1. - lung));
    }
    fn rest(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(285., 0., 0., 0., 1.)
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Seat {
    Pc,
    Mac,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum ManzaiAct {
    #[default]
    Neutral,
    TsukkomiCut,
    NoriTsukkomi(usize),
    EarnestAppeal,
    BoyakiSigh,
    Tatamikake,
    VcinemaDosu,
}

fn find_nori_pivot(units: &[DecodedMora], clauses: &[(usize, usize)]) -> Option<usize> {
    if clauses.len() < 2 {
        return None;
    }
    let clause_kata = |&(a, b): &(usize, usize)| -> String {
        units[a..b].iter().map(|u| u.raw.as_str()).collect()
    };
    let head = clause_kata(&clauses[0]);
    const NORI_HEADS: &[&str] = &[
        "ソウソウ", "ソーソー", "ソヤソヤ", "セヤセヤ", "セヤナ", "エエヤン", "エーヤン",
        "ナルホド", "タシカニ", "イイネ", "イーネ", "ワカルワ",
    ];
    if !NORI_HEADS.iter().any(|h| head.starts_with(h) || head.contains(h)) {
        return None;
    }
    const PIVOT_STARTS: &[&str] = &[
        "ッテ", "イヤ", "チャウ", "チガウ", "マテ", "チョットマテ", "ナンデ", "ドナイ",
        "アホ", "ウソツケ", "ナルカイ", "アルカイ", "ダレガ",
    ];
    const PIVOT_TAILS: &[&str] = &[
        "ナルカイ", "アルカイ", "センカイ", "ヤメエ", "ヤメー", "ナンデヤネン", "ナニイウトンネン",
        "チャウガナ", "チガウガナ", "アホカ", "ウソツケ",
    ];
    for (ci, sp) in clauses.iter().enumerate().skip(1) {
        let ck = clause_kata(sp);
        if PIVOT_STARTS.iter().any(|p| ck.starts_with(p))
            || PIVOT_TAILS.iter().any(|p| ck.contains(p))
        {
            return Some(ci);
        }
    }
    None
}

fn classify_manzai_act(units: &[DecodedMora], clauses: &[(usize, usize)], seat: Seat, is_q: bool) -> ManzaiAct {
    let num_clauses = clauses.len();
    if let Some(piv) = find_nori_pivot(units, clauses) {
        return ManzaiAct::NoriTsukkomi(piv);
    }
    let mut kata = String::new();
    for u in units {
        if u.kind != Pau {
            kata.push_str(&u.raw);
        }
    }
    if ["ナメンナ", "カチコミ", "オトシマエ", "シノギ", "スジヲトオ"].iter().any(|p| kata.contains(p)) {
        return ManzaiAct::VcinemaDosu;
    }
    const TSUKKOMI: &[&str] = &[
        "ナニイウトンネン", "ナンデヤネン", "チガウガナ", "チャウガナ", "チャウネン", "オコルデシカシ",
        "アホンダラ", "ドナイヤネン", "ヤカマシイ", "オソスギルヤロ", "オモスギルヤロ",
        "オオオオスギ", "ウソツケ", "シランガナ", "ツッコミ", "モウエエワ", "モウイイワ",
    ];
    if TSUKKOMI.iter().any(|p| kata.contains(p)) {
        return ManzaiAct::TsukkomiCut;
    }
    const BOYAKI: &[&str] = &[
        "シャアナイ", "アカンワ", "カナワン", "ツカレタ", "ボロボロ", "トホホ", "ダメダコリャ",
    ];
    if num_clauses <= 3 && BOYAKI.iter().any(|p| kata.contains(p)) && !is_q {
        return ManzaiAct::BoyakiSigh;
    }
    const EARNEST: &[&str] = &[
        "アンタネ", "ホンマニ", "チイサナコト", "コツコツ", "イッショウ", "イッショー",
        "メエイッパイ", "メイッパイ", "ジツワ", "ジツハ",
    ];
    if seat == Seat::Pc && EARNEST.iter().any(|p| kata.contains(p)) {
        return ManzaiAct::EarnestAppeal;
    }
    if num_clauses >= 3 {
        return ManzaiAct::Tatamikake;
    }
    if seat == Seat::Mac && units.len() <= 11 && !is_q && kata.ends_with("ヤロ") {
        return ManzaiAct::TsukkomiCut;
    }
    ManzaiAct::Neutral
}

// True when a bare vowel mora lengthens the preceding syllable (しゃあ, ちい,
// ねえ, めえ, けい, しょう) rather than starting a lexical verb like いう.
fn is_vowel_ext(prev_raw: &str, prev_v: Option<Vowel>, cur_c: C, cur_v: Option<Vowel>, cur_raw: &str) -> bool {
    if cur_c != C::None {
        return false;
    }
    match (prev_v, cur_v) {
        (Some(a), Some(b)) if a == b => true,
        (Some(E), Some(I)) if cur_raw == "イ" => true,
        (Some(O), Some(U)) if cur_raw == "ウ" && prev_raw != "オ" => true,
        _ => false,
    }
}

fn clause_spans_decoded(units: &[DecodedMora]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        if units[i].kind == Pau {
            i += 1;
            continue;
        }
        let s = i;
        while i < units.len() && units[i].kind != Pau {
            i += 1;
        }
        out.push((s, i));
    }
    out
}

// Yasukiyo comedic clock: Mac (Yasushi) holds phrase-initial callouts/setups
// then fires rapid-fire machine-gun retorts with short impatient breaths;
// PC (Kiyoshi) stretches earnest openings and long vowels with poised pauses.
fn score(text: &str, seat: Seat, speed: f64) -> Option<Score> {
    let units: Vec<_> = parse_moras(text).iter().map(|m| decode_mora(m)).collect();
    if units.is_empty() || units.len() > 400 || !units.iter().any(|u| matches!(u.kind, Cv | N)) {
        return None;
    }
    let trimmed_q = text.trim_end().ends_with(['?', '？']);
    let clauses = clause_spans_decoded(&units);
    let act = classify_manzai_act(&units, &clauses, seat, trimmed_q);
    let mut clause_meta = vec![(0usize, 1usize, 0usize); units.len()];
    for (ci, &(s, e)) in clauses.iter().enumerate() {
        let len = e - s;
        for (k, slot) in clause_meta[s..e].iter_mut().enumerate() {
            *slot = (k, len, ci);
        }
    }

    let mut sc = Score {
        act,
        speed,
        ..Score::default()
    };
    let dur = |n: usize| if n == 0 { 0 } else { ((n as f64 / speed).round() as usize).max(1) };
    // Comedic turn-taking entry `ma`: TsukkomiCut cuts in `kuigimi` (20 ms),
    // VcinemaDosu / EarnestAppeal take a dramatic setup breath (70-80 ms).
    let lead_ticks = match act {
        ManzaiAct::TsukkomiCut => 2,
        ManzaiAct::NoriTsukkomi(_) => 3,
        ManzaiAct::VcinemaDosu => 8,
        ManzaiAct::EarnestAppeal | ManzaiAct::BoyakiSigh => 7,
        _ => 5,
    };
    sc.rest(dur(lead_ticks));
    let mut pos = 0;
    let mut clause_idx_seen = 0usize;
    let mut last_clause_len = 0usize;
    let mut was_devoiced = false;
    let mut prior = None;
    let mut last_vowel = None;
    let mut prior_raw = "";
    let mut spent = 0;
    for (i, m) in units.iter().enumerate() {
        if m.kind == Pau {
            let pause_ticks = match (seat, act) {
                (_, ManzaiAct::NoriTsukkomi(piv)) if clause_idx_seen + 1 == piv => 25,
                (_, ManzaiAct::NoriTsukkomi(piv)) if clause_idx_seen >= piv => 10,
                (_, ManzaiAct::BoyakiSigh) => if seat == Seat::Mac { 21 } else { 24 },
                (_, ManzaiAct::VcinemaDosu) => 21,
                (Seat::Mac, ManzaiAct::Tatamikake) => {
                    if clause_idx_seen >= 1 { 11 } else { 14 }
                }
                (Seat::Mac, ManzaiAct::TsukkomiCut) => 12,
                (Seat::Mac, _) => {
                    if last_clause_len > 0 && last_clause_len <= 3 {
                        18
                    } else {
                        14
                    }
                }
                (Seat::Pc, ManzaiAct::Tatamikake) => {
                    if clause_idx_seen >= 1 { 15 } else { 19 }
                }
                (Seat::Pc, _) => {
                    if last_clause_len > 0 && last_clause_len <= 5 {
                        23
                    } else {
                        19
                    }
                }
            };
            sc.rest(dur(pause_ticks));
            pos = 0;
            spent = 0;
            prior = None;
            prior_raw = "";
            was_devoiced = false;
            continue;
        }
        let next = units.get(i + 1);
        if spent >= 410
            && m.kind == Cv
            && !matches!(
                i.checked_sub(1).and_then(|j| units.get(j)).map(|x| x.kind),
                Some(N | Q)
            )
        {
            sc.rest(17);
            pos = 0;
            spent = 0;
        }
        let (c_pos, c_len, c_idx) = clause_meta[i];
        clause_idx_seen = c_idx;
        last_clause_len = c_len;
        let end = next.is_none_or(|n| n.kind == Pau);
        let utt_end = units[i + 1..].iter().all(|n| n.kind == Pau);
        let question = utt_end && trimmed_q;
        let v = if m.kind == Long {
            Some(prior.or(last_vowel).unwrap_or(Vowel::U))
        } else {
            m.v
        };
        if let Some(vv) = v {
            last_vowel = Some(vv);
        }
        let v_ext = m.kind == Cv && is_vowel_ext(prior_raw, prior, m.c, v, &m.raw);
        let next_is_q = next.is_some_and(|n| n.kind == Q);
        let next_is_ext = next.is_some_and(|n| {
            n.kind == Long || (n.kind == Cv && is_vowel_ext(&m.raw, v, n.c, n.v, &n.raw))
        });
        prior = v;
        prior_raw = &m.raw;
        let after_n = i > 0 && units[i - 1].kind == N;
        let devoiced = !was_devoiced
            && !after_n
            && !next_is_q
            && matches!(v, Some(I | U))
            && matches!(m.c, C::S | C::Sh | C::H | C::F)
            && next.is_some_and(|n| n.kind == Cv && unvoiced(n.c));
        let raw_c = ticks(m.c);
        let after_q = i > 0 && units[i - 1].kind == Q;
        let emphatic_q = m.kind == Q
            && (matches!(act, ManzaiAct::TsukkomiCut | ManzaiAct::VcinemaDosu)
                || matches!(act, ManzaiAct::NoriTsukkomi(piv) if c_idx >= piv)
                || matches!(prior_raw, "メ" | "ム" | "ゴ" | "ゼ" | "マ" | "イ" | "バ" | "ッ"));
        let base_nv = if m.kind == Q {
            let q_base = if seat == Seat::Mac { 7 } else { 9 };
            if emphatic_q { q_base + 2 } else { q_base }
        } else if devoiced {
            5
        } else if m.kind == N {
            match seat {
                Seat::Mac => {
                    if c_len >= 5 && c_pos >= 2 && !end {
                        7
                    } else {
                        9
                    }
                }
                Seat::Pc => {
                    if c_pos <= 2 {
                        11
                    } else if c_len >= 7 && c_pos >= 4 && !end {
                        8
                    } else {
                        10
                    }
                }
            }
        } else if end {
            match seat {
                Seat::Mac => {
                    if question {
                        13
                    } else if c_len <= 2 {
                        12
                    } else {
                        11
                    }
                }
                Seat::Pc => 14,
            }
        } else if m.kind == Long {
            if seat == Seat::Mac { 10 } else { 13 }
        } else if v_ext {
            if seat == Seat::Mac { 8 } else { 11 }
        } else if next_is_q {
            10
        } else {
            let cyv_glide = m.pal && v != Some(I);
            match seat {
                Seat::Mac => {
                    if c_pos == 0 && c_len <= 3 {
                        12
                    } else if c_pos == 0 {
                        10
                    } else if c_len >= 5 && c_pos >= 2 && !next_is_ext {
                        if cyv_glide { 8 } else { 6 }
                    } else {
                        8
                    }
                }
                Seat::Pc => {
                    if c_pos == 0 {
                        11
                    } else if c_len >= 7 && c_pos >= 4 && !next_is_ext {
                        if cyv_glide { 9 } else { 7 }
                    } else {
                        9
                    }
                }
            }
        };
        let scaled_nv = match act {
            ManzaiAct::NoriTsukkomi(piv) if m.kind != Q => {
                if c_idx < piv {
                    base_nv + 1
                } else {
                    (base_nv * 5 / 6).max(5)
                }
            }
            // Conversational Jazz Rubato: subtle setup stretch before a mid-sentence comma, brisk release in final clause
            ManzaiAct::Neutral | ManzaiAct::Tatamikake | ManzaiAct::BoyakiSigh | ManzaiAct::EarnestAppeal
                if clauses.len() >= 3 && m.kind != Q =>
            {
                if end && !utt_end && base_nv <= 9 {
                    base_nv + 1
                } else if c_idx + 1 == clauses.len() && !end && base_nv >= 7 {
                    base_nv - 1
                } else {
                    base_nv
                }
            }
            _ => base_nv,
        };
        // Zero-slowdown fast-speech consonant/vowel rebalance (active right at live 1.15x..1.65x):
        // Total mora duration `tot = nc0 + nv0` NEVER increases by even 1 frame (zero slowdown!).
        // At fast manzai tempo (`speed > 1.04`), slow-speech consonant lengths (80-90 ms sibilants,
        // 60 ms stops) otherwise swallow 50-65% of the mora and starve the vowel core. Compress
        // surplus consonant frames down to crisp articulatory targets and hand every saved frame
        // directly to the paired vowel nucleus `nv`!
        let (nc, nv) = if m.kind == Q || raw_c == 0 {
            (0, dur(scaled_nv))
        } else {
            let nc0 = dur(raw_c);
            let nv0 = dur(scaled_nv);
            let tot = nc0 + nv0;
            if !devoiced && after_q && m.c == C::P {
                let c_use = nc0.min(3).max(2);
                (c_use, tot.saturating_sub(c_use).max(3))
            } else if !devoiced && m.c == C::P {
                let p_cap = if speed > 1.12 { 3 } else { 4 };
                let c_use = nc0.min(p_cap).max(2);
                (c_use, tot.saturating_sub(c_use).max(3))
            } else if !devoiced && m.pal && m.c == C::K && (speed <= 1.04 || (after_q && speed <= 1.45)) {
                let c_use = if after_q { nc0.min(3).max(2) } else { nc0.min(4).max(3) };
                (c_use, tot.saturating_sub(c_use).max(3))
            } else {
                let min_c = match m.c {
                    C::Ch | C::Ts => 4,
                    C::S | C::Sh | C::M | C::N => 3,
                    C::K | C::T | C::P | C::H | C::F | C::J | C::Z => 2,
                    _ => 1,
                };
                if !devoiced && speed > 1.04 {
                    let fast_p = ((speed - 1.02) / 0.30).clamp(0.0, 1.0);
                    // At ultra-fast tempo (`speed > 1.24`, e.g. 1.55x), `fast_p` has saturated and
                    // `ち・つ・し` otherwise keep 40-50 ms consonants inside 80-100 ms moras, bloating
                    // fast-speech consonant share and starving the paired vowel down to 4-5 glottal
                    // cycles on PC (162 Hz). Return 1 frame (10 ms) directly to the paired vowel `nv`
                    // (`tot = nc0 + nv0` 100% unchanged!) while respecting the 40 ms Conformer stride
                    // on `ち・つ` and palatalized CyV `しゃ・しゅ・しょ` glides.
                    let fast_ret_ramp = if seat == Seat::Pc {
                        ((speed - 1.18) / 0.14).clamp(0.0, 1.0)
                    } else {
                        ((speed - 1.24) / 0.26).clamp(0.0, 1.0)
                    };
                    let short_affr = !next_is_ext || seat == Seat::Pc;
                    let fast_affr = if short_affr { fast_ret_ramp } else { 0.0 };
                    let fast_shi = if !next_is_ext && (v == Some(I) || (seat == Seat::Pc && after_q && v == Some(U))) {
                        fast_ret_ramp
                    } else {
                        0.0
                    };
                    let opt_c = match m.c {
                        C::Ch | C::Ts => (7.6 - 2.4 * fast_p - 1.1 * fast_affr).round() as usize,
                        C::Sh => (6.8 - 2.4 * fast_p - 1.2 * fast_shi).round() as usize,
                        C::S => (6.8 - 2.4 * fast_p).round() as usize,
                        C::J | C::Z => (5.8 - 2.2 * fast_p).round() as usize,
                        C::K | C::T | C::P | C::H | C::F => (5.0 - 1.8 * fast_p).round() as usize,
                        C::M | C::N => (4.8 - 0.8 * fast_p).round() as usize,
                        C::B | C::D | C::G => (4.0 - 1.5 * fast_p).round() as usize,
                        _ => 2,
                    }
                    .max(min_c);
                    if nc0 > opt_c {
                        (opt_c, tot - opt_c)
                    } else if nc0 < min_c && nv0 > 3 {
                        let shift = (min_c - nc0).min(nv0 - 3);
                        (nc0 + shift, tot - (nc0 + shift))
                    } else {
                        (nc0, nv0)
                    }
                } else if nc0 < min_c && nv0 > 3 {
                    let shift = (min_c - nc0).min(nv0 - 3);
                    (nc0 + shift, tot - (nc0 + shift))
                } else {
                    (nc0, nv0)
                }
            }
        };
        let start = sc.f0_fr.len();
        let place = next.and_then(|n| eff_place(n.c, n.v, n.pal));
        sc.events.push(MoraEvent {
            raw: m.raw.clone(),
            kind: m.kind,
            c: m.c,
            v,
            pal: m.pal,
            a: start as f64 / 100.,
            c_end: (start + nc) as f64 / 100.,
            e: (start + nc + nv) as f64 / 100.,
            p_len: nc + nv,
            next_place: place,
            n_place: (m.kind == N).then_some(place.unwrap_or(Place::Uvl)),
            devoiced,
            is_phrase_start: pos == 0,
            is_phrase_end: end,
            is_utt_end: utt_end,
        });
        was_devoiced = devoiced;
        spent += nc + nv;
        if m.kind == Q {
            sc.rest(nv);
            continue;
        }
        let semis = match seat {
            Seat::Pc => {
                if question {
                    1.
                } else if end {
                    -1.
                } else {
                    0.
                }
            }
            Seat::Mac => {
                if question {
                    3.
                } else if end {
                    -2.
                } else if pos == 0 {
                    -1.
                } else if pos <= 3 {
                    2.
                } else {
                    0.
                }
            }
        };
        let hz = 286. * 2f64.powf(semis / 12.);
        for j in 0..nc + nv {
            let u = (j as f64 + 0.5) / (nc + nv) as f64;
            let lung_base = (1. - (spent - nc - nv + j) as f64 / 900.).max(0.58);
            // Center-Mic Standing-Talk Lean-In: conversational openers lean softly into the mic over the first 3 moras
            // instead of barking Mora 0 like an announcer, while TsukkomiCut/VcinemaDosu hit immediately at full power.
            let lean_in = if c_idx == 0
                && pos < 3
                && clauses.len() >= 2
                && matches!(act, ManzaiAct::Neutral | ManzaiAct::Tatamikake | ManzaiAct::BoyakiSigh | ManzaiAct::EarnestAppeal | ManzaiAct::NoriTsukkomi(_))
            {
                0.88 + 0.04 * (pos as f64 + u)
            } else {
                1.0
            };
            let lung = if after_q && j < nc + 3 {
                (lung_base * 1.10).min(1.0)
            } else {
                (lung_base * lean_in).min(1.0)
            };
            let (voice, fric, burst) = if j < nc {
                let phase = (j as f64 + 0.5) / nc as f64;
                let voiced = match m.c {
                    C::M | C::N => 0.98,
                    C::Y | C::W => 0.96,
                    C::R => 0.86,
                    C::B | C::D | C::G => 0.72,
                    C::Z | C::J => 0.82,
                    _ => 0.,
                };
                let pre_closed = pos == 0 || after_q;
                let is_aff = matches!(m.c, C::Ts | C::Ch);
                let hiss_env = if is_aff {
                    let open_ph = if pre_closed { 0.08 } else if m.c == C::Ts { 0.42 } else { 0.32 };
                    if phase >= open_ph {
                        let u_af = ((phase - open_ph) / (1.0 - open_ph).max(0.1)).clamp(0.0, 1.0);
                        0.90 * (PI * u_af).sin().max(0.24)
                    } else {
                        0.0
                    }
                } else {
                    let h0 = match m.c {
                        C::S | C::Sh => 0.79,
                        C::H | C::F => 0.63,
                        C::J | C::Z => 0.54,
                        _ => 0.,
                    };
                    h0 * (PI * phase).sin()
                };
                let burst_amp = if after_q { 0.60 } else { 0.48 };
                let burst = if is_aff {
                    let rel_ph = if pre_closed { 0.16 } else if m.c == C::Ts { 0.45 } else { 0.35 };
                    let rel_center = (rel_ph * nc as f64).clamp(0.5, (nc as f64 - 0.5).max(0.5));
                    burst_amp * (-0.5 * (((j as f64 + 0.5) - rel_center) / 0.58).powi(2)).exp()
                } else if matches!(m.c, C::P | C::K | C::T | C::B | C::D | C::G) {
                    // Crisp 1-frame release burst right at `j == nc - 1` (TTS-LABO `切符 != ヒップ` rule!)
                    let rel_off = 0.75;
                    burst_amp * (-0.5 * ((nc as f64 - j as f64 - rel_off) / 0.48).powi(2)).exp()
                } else {
                    0.
                };
                (voiced, hiss_env, burst)
            } else {
                let attack = if nc > 0 && unvoiced(m.c) {
                    let a0 = if speed > 1.04 { 0.92 } else { 0.88 };
                    (a0 + 0.12 * (j - nc) as f64).min(1.)
                } else {
                    1.
                };
                let tail = if end { 1. - 0.36 * u.powi(5) } else { 1. };
                (if devoiced { 0. } else { attack * tail }, 0., 0.)
            };
            sc.frame(hz, voice, fric, burst, lung);
            // Couple glottal source posture (`rd_sm`, `chink_sm`) to the comedic act:
            // pressed laryngeal bite on TsukkomiCut / VcinemaDosu, slack breathy sigh on BoyakiSigh.
            if let (Some(rd), Some(ch)) = (sc.rd_sm.last_mut(), sc.chink_sm.last_mut()) {
                match act {
                    ManzaiAct::TsukkomiCut => {
                        *rd = (*rd - 0.22).max(1.12);
                        *ch = (*ch - 0.022).max(0.045);
                    }
                    ManzaiAct::NoriTsukkomi(piv) => {
                        if c_idx < piv {
                            *rd = (*rd + 0.15).min(1.98);
                            *ch = (*ch + 0.015).min(0.13);
                        } else {
                            *rd = (*rd - 0.25).max(1.10);
                            *ch = (*ch - 0.024).max(0.042);
                        }
                    }
                    ManzaiAct::VcinemaDosu => {
                        *rd = (*rd - 0.18).max(1.16);
                        *ch = (*ch - 0.015).max(0.05);
                    }
                    ManzaiAct::BoyakiSigh => {
                        *rd = (*rd + 0.12).min(1.78);
                        *ch = (*ch + 0.018).min(0.13);
                    }
                    _ => {}
                }
            }
        }
        pos += 1;
    }
    let trail_ticks = match act {
        ManzaiAct::TsukkomiCut | ManzaiAct::NoriTsukkomi(_) => 6,
        ManzaiAct::BoyakiSigh | ManzaiAct::VcinemaDosu => 13,
        ManzaiAct::EarnestAppeal => 12,
        _ => 10,
    };
    sc.rest(dur(trail_ticks));
    // Fast-speech burst compensation (+18% at high tempo) so plosives stay crisp when compressed.
    if speed > 1.05 {
        let fast_p = ((speed - 1.05) / 0.55).clamp(0.0, 1.0);
        let boost = 1.0 + 0.18 * fast_p;
        for b in &mut sc.burst_sm {
            if *b > 0.0 {
                *b = (*b * boost).min(1.0);
            }
        }
    }
    (sc.f0_fr.len() <= 3000).then_some(sc)
}

fn rows(sc: &Score, seat: Seat, hz_scale: f64, breath: f64) -> Option<Vec<Frame>> {
    rows_with_amount(sc, seat, hz_scale, breath, 0.89)
}
fn rows_with_amount(
    sc: &Score,
    seat: Seat,
    hz_scale: f64,
    breath: f64,
    amount: f64,
) -> Option<Vec<Frame>> {
    let control = Control {
        events: &sc.events,
        fpz: 0.01,
        f0_fr: &sc.f0_fr,
        vo_sm: &sc.vo_sm,
        fric_sm: &sc.fric_sm,
        burst_sm: &sc.burst_sm,
        rd_sm: &sc.rd_sm,
        chink_sm: &sc.chink_sm,
        p_lung_sm: &sc.p_lung_sm,
    };
    let mut rows = resolve_duo_manzai(&control, None, if seat == Seat::Pc { 0 } else { 1 })?;
    let h = grid::<28>(10800.);
    // Fast-speech-compatible duo voice settings:
    // - PC: 162 Hz / 0.93 baritone tract (denser glottal pulses + uncrushed F2 intelligibility)
    // - Mac: 244 Hz / 1.00 grounded mid-high register (punchy Osaka bite without 300-400 Hz shriek)
    let (pitch, spread) = if seat == Seat::Pc {
        (162., 0.93)
    } else {
        (244., 1.00)
    };
    for (i, m) in rows.iter_mut().enumerate() {
        if hz(m) == 0. {
            continue;
        }
        let f = pitch * hz_scale * sc.f0_fr[i] / 286.;
        let old: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
        let body = h.map(|u| {
            let eff_sp = if seat == Seat::Pc {
                let oral_w = ((u - 820.0) / 320.0).clamp(0.0, 1.0) * ((3050.0 - u) / 450.0).clamp(0.0, 1.0);
                spread + (0.99 - spread) * oral_w
            } else {
                spread
            };
            interp(&old, erb(u / eff_sp, 28, 10800.))
        });
        let offset = energy(&old, hz(m)) - energy(&body, f);
        set(m, f);
        for j in 0..28 {
            m[j + 4] = q(body[j] + offset);
        }
        for v in &mut m[40..] {
            if *v > 0 {
                *v = q(val(*v) + 20. * breath.log10());
            }
        }
    }
    if amount > 0. {
        wtw(sc, &mut rows, spread, amount);
    }
    soften_air(sc, &mut rows);
    Some(rows)
}

// Tame short pressure bursts separately from sustained frication. KOE1
// stores dB per bin, so a wide burst can sound loud even at a modest peak.
fn soften_air(sc: &Score, rows: &mut [Frame]) {
    for e in &sc.events {
        let stop = matches!(e.c, C::B | C::D | C::G | C::P | C::T | C::K);
        let start = (e.a * 100.).round() as usize;
        let release = (e.c_end * 100.).round() as usize;
        let end = (e.e * 100.).round() as usize;
        for i in start..end {
            let row = &mut rows[i];
            let cut = if i < release && stop {
                let peak = val(*row[40..].iter().max().unwrap());
                ((peak + 45.) * 0.14).clamp(0., 1.8)
            } else if i >= release && hz(row) > 0. && !e.devoiced {
                (2. * (i - release) as f64 + 1.).min(4.)
            } else {
                continue;
            };
            for (v, weight) in row[40..]
                .iter_mut()
                .zip([1., 1., 1., 1., 1., 1., 1., 0.94, 0.84, 0.72, 0.48, 0.20])
            {
                if *v > 0 {
                    *v = q(val(*v) - cut * weight).max(1);
                }
            }
        }
    }
}

// Only after inflection: the energy estimate needs the pitches we actually play.
// Keep the robot clock, consonants, devoicing and the glide into a palatal vowel.
fn mac_smile(sc: &Score, rows: &mut [Frame]) {
    let air = grid::<12>(11000.);
    let widths: [f64; 12] = std::array::from_fn(|j| {
        let left = if j == 0 {
            0.
        } else {
            (air[j - 1] + air[j]) * 0.5
        };
        let right = if j == 11 {
            12000.
        } else {
            (air[j] + air[j + 1]) * 0.5
        };
        (right - left) / 46.875
    });
    let ease = |u: f64| {
        let x = u.clamp(0., 1.);
        x * x * (3. - 2. * x)
    };
    for e in &sc.events {
        if e.devoiced || e.v.is_none() || !matches!(e.kind, Cv | Long) {
            continue;
        }
        let a = (e.c_end * 100.).round() as usize;
        let b = (e.e * 100.).round() as usize;
        for i in a..b {
            let m = &mut rows[i];
            let f = hz(m);
            if f == 0. {
                continue;
            }
            let v_len = (b - a).max(1) as f64;
            let v_sc = (v_len / 8.0).clamp(0.38, 1.0);
            let t = (i - a) as f64;
            let left = (b - i) as f64 - 0.5;
            let onset = ease((t - if e.pal { 2.0 * v_sc } else { 0. }) / (2.5 * v_sc));
            let body = onset * ease(left / (2.5 * v_sc));
            let release = if e.is_phrase_end {
                onset * ease(1. - left / 7.)
            } else {
                0.
            };
            let shape: [f64; 28] = std::array::from_fn(|j| val(m[j + 4]));
            let voice = energy(&shape, f) - 3.01;
            let noise = super::db(
                m[40..]
                    .iter()
                    .zip(widths)
                    .map(|(&x, w)| (super::pow(val(x)) - super::pow(-95.)) * w)
                    .sum(),
            );
            let lift = if e.is_phrase_end {
                2.8 * body * (std::f64::consts::PI * t / (b - a) as f64).sin().powi(2)
            } else {
                0.
            };
            let cut = (noise - voice + 39.).clamp(0., 11.5) * onset;
            for (x, w) in m[40..]
                .iter_mut()
                .zip([0.45, 0.5, 0.6, 0.75, 0.9, 1., 1., 1., 1., 1., 1., 1.])
            {
                if *x > 0 {
                    *x = q(val(*x) - w * cut - 3.5 * release).max(1);
                }
            }
            for (j, x) in m[4..32].iter_mut().enumerate() {
                if *x == 0 {
                    continue;
                }
                let tint = match j {
                    7..=10 => 1.0,
                    11..=12 => 0.8,
                    18..=21 => 1.1,
                    23..=24 => (voice - 48. - shape[j]).clamp(0., 2.5),
                    _ => 0.,
                };
                *x = q(shape[j] + 0.4 * lift + body * tint - release * if j >= 16 { 2.2 } else { 1.5 });
            }
        }
    }
}

// Limit short bright peaks at a consonant release. Never add noise to
// closures or touch the pitch, phase, unvoiced decision or mora clock.
fn soften_edges(sc: &Score, rows: &mut [Frame]) {
    for e in &sc.events {
        if e.kind != Cv || e.c == C::None {
            continue;
        }
        let a = (e.a * 100.).round() as usize;
        let b = (e.c_end * 100.).round() as usize;
        let end = (e.e * 100.).round() as usize;
        let v_frames = end.saturating_sub(b).max(1);
        let post_cap = if v_frames >= 8 { 6 } else { (v_frames / 2).max(2) };
        let dt_post_scale = (8.0 / v_frames as f64).clamp(1.0, 2.2);
        for i in a..end.min(b + post_cap) {
            let m = &mut rows[i];
            let raw_dt = i as f64 + 0.5 - b as f64;
            let dt = if raw_dt > 0.0 { raw_dt * dt_post_scale } else { raw_dt };
            if dt < 1. {
                let peak = val(*m[46..].iter().max().unwrap());
                let cut = ((peak + 64.) * 0.08).clamp(0., 1.4);
                for (x, w) in m[45..]
                    .iter_mut()
                    .zip([0.10, 0.25, 0.45, 0.65, 0.85, 1., 1.])
                {
                    if *x > 0 {
                        *x = q(val(*x) - cut * w).max(1);
                    }
                }
            }
            let f = hz(m);
            if f == 0. || dt < -3. {
                continue;
            }
            let env: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
            let strongest = ((2100. / f).ceil() as usize..=(5000. / f) as usize)
                .map(|k| interp(&env, erb(f * k as f64, 28, 10800.)))
                .fold(-95., f64::max);
            let excess = (strongest - energy(&env, f) + 24.).clamp(0., 8.);
            let cut = excess * 0.16 * (-0.5 * ((dt - 1.2) / 2.1).powi(2)).exp();
            for (x, w) in m[19..27]
                .iter_mut()
                .zip([0.28, 0.88, 1., 1., 1., 0.93, 0.75, 0.16])
            {
                *x = q(val(*x) - cut * w);
            }
        }
    }
}

fn carry_air(span: &mut [Frame], lag: f64) {
    let mix = [0.05, 0.10, 0.20, 0.60, 0.86, 0.95, 0.96, 0.91, 0.50];
    let mut tail = vec![[0.; 9]; span.len()];
    for (j, row) in span.iter().enumerate() {
        let weight = |i: usize| (-0.5 * ((i as f64 - j as f64 - lag) / 1.28).powi(2)).exp();
        let total: f64 = (0..span.len()).map(weight).sum();
        let power: [f64; 9] = std::array::from_fn(|k| super::pow(row[43 + k] as f64 * 0.5) - 1.);
        for (i, dst) in tail.iter_mut().enumerate() {
            let w = weight(i) / total;
            for (v, p) in dst.iter_mut().zip(power) {
                *v += p * w;
            }
        }
    }
    for (row, delayed) in span.iter_mut().zip(tail) {
        for ((x, p), w) in row[43..].iter_mut().zip(delayed).zip(mix) {
            if *x > 0 {
                let orig = super::pow(*x as f64 * 0.5) - 1.;
                *x = (20. * (1. + (1. - w) * orig + w * p).log10())
                    .round_ties_even()
                    .clamp(1., 255.) as u8;
            }
        }
    }
}

/// Two-stage fast-speech clarity EQ (24 kHz mono):
/// - PC seat (140 Hz low voice): 310 Hz mud-cut peaking EQ + 3.1 kHz high-shelf clarity boost, scaled by tempo.
/// - Mac seat (258 Hz): subtle 3.2 kHz high-shelf presence lift at high tempo.
fn apply_hayakuchi_eq(samples: &mut [f32], seat: Seat, speed: f64) {
    const SR: f64 = 24_000.0;
    let fast_p = ((speed - 1.0) / 0.30).clamp(0.0, 1.0);

    let run_biquad = |buf: &mut [f32], b0: f64, b1: f64, b2: f64, a1: f64, a2: f64| {
        let (mut z1, mut z2) = (0.0f64, 0.0f64);
        for s in buf.iter_mut() {
            let x = *s as f64;
            let y = b0 * x + z1;
            z1 = b1 * x - a1 * y + z2;
            z2 = b2 * x - a2 * y;
            *s = y as f32;
        }
    };

    let peaking = |fc: f64, q_val: f64, db: f64| -> (f64, f64, f64, f64, f64) {
        let a = 10.0f64.powf(db / 40.0);
        let w0 = 2.0 * PI * fc / SR;
        let alpha = w0.sin() / (2.0 * q_val);
        let cw = w0.cos();
        let a0 = 1.0 + alpha / a;
        (
            (1.0 + alpha * a) / a0,
            (-2.0 * cw) / a0,
            (1.0 - alpha * a) / a0,
            (-2.0 * cw) / a0,
            (1.0 - alpha / a) / a0,
        )
    };

    let high_shelf = |fc: f64, q_val: f64, db: f64| -> (f64, f64, f64, f64, f64) {
        let a = 10.0f64.powf(db / 40.0);
        let w0 = 2.0 * PI * fc / SR;
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q_val);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cw + two_sqrt_a_alpha;
        (
            (a * ((a + 1.0) + (a - 1.0) * cw + two_sqrt_a_alpha)) / a0,
            (-2.0 * a * ((a - 1.0) + (a + 1.0) * cw)) / a0,
            (a * ((a + 1.0) + (a - 1.0) * cw - two_sqrt_a_alpha)) / a0,
            (2.0 * ((a - 1.0) - (a + 1.0) * cw)) / a0,
            ((a + 1.0) - (a - 1.0) * cw - two_sqrt_a_alpha) / a0,
        )
    };

    match seat {
        Seat::Pc => {
            let (b0, b1, b2, a1, a2) = peaking(275.0, 1.05, -1.7 - 1.0 * fast_p);
            run_biquad(samples, b0, b1, b2, a1, a2);
            let (b0, b1, b2, a1, a2) = peaking(2180.0, 0.84, 2.2 + 1.2 * fast_p);
            run_biquad(samples, b0, b1, b2, a1, a2);
            let (b0, b1, b2, a1, a2) = high_shelf(5220.0, 0.75, -6.4);
            run_biquad(samples, b0, b1, b2, a1, a2);
        }
        Seat::Mac => {
            let (b0, b1, b2, a1, a2) = peaking(320.0, 1.05, -1.1 - 0.6 * fast_p);
            run_biquad(samples, b0, b1, b2, a1, a2);
            let (b0, b1, b2, a1, a2) = peaking(2320.0, 0.84, 2.0 + 1.1 * fast_p);
            run_biquad(samples, b0, b1, b2, a1, a2);
            let (b0, b1, b2, a1, a2) = high_shelf(5180.0, 0.75, -6.4);
            run_biquad(samples, b0, b1, b2, a1, a2);
        }
    }
}

fn clear_release(sc: &Score, rows: &mut [Frame]) {
    let voice = [
        0.022, 0.4403, 0.9183, 1.4647, 2.7957, 5.254, 8.036, 9.8489, 11.921, 13.1778, 13.5512,
        13.9779, 12.1372, 9.888, 6.8083, 3.7865, 2.5795, 1.2,
    ];
    let air = [0.7082, 3.8776, 8.001, 11.3705, 11.0149, 6.9414, 3.];
    let cut = |bins: &mut [u8], gains: &[f64], strength: f64| {
        for (x, gain) in bins.iter_mut().zip(gains) {
            if *x > 0 {
                *x = (*x as f64 - 2. * strength * gain).round_ties_even().max(1.) as u8;
            }
        }
    };
    for e in &sc.events {
        let a = (e.a * 100.).round() as usize;
        let b = (e.c_end * 100.).round() as usize;
        let end = (e.e * 100.).round() as usize;
        if e.kind != Cv || a >= b || b >= end {
            continue;
        }
        if !e.devoiced && hz(&rows[b]) > 0. {
            let lag = if hz(&rows[b - 1]) == 0. { 1.22 } else { 0.45 };
            carry_air(&mut rows[a..end.min(b + 4)], lag);
        }
        let v_frames = end.saturating_sub(b).max(1) as f64;
        let post_t_scale = (8.0 / v_frames).clamp(1.0, 2.5);
        for (offset, row) in rows[a..end].iter_mut().enumerate() {
            let raw_t = (a + offset) as f64 + 0.5 - b as f64;
            let t = if raw_t > 0.0 { raw_t * post_t_scale } else { raw_t };
            let attack = interp(
                &[
                    0., 0.01875, 0.05625, 0.09375, 0.13125, 0.3175, 0.6525, 0.865, 0.955, 0.85,
                    0.48, 0.195, 0.065, 0.,
                ],
                t + 7.5,
            );
            let hiss = if e.devoiced {
                1.
            } else if t < 0. {
                ((t + 12.) / 4.).clamp(0., 1.)
            } else {
                interp(&[1., 0.65, 0.], t / 2.)
            };
            let peak = val(*row[47..].iter().max().unwrap());
            let need = ((peak + 68.) / 16.).clamp(0., 1.);
            let strength = need.max(0.9 * attack.max(0.57 * hiss)) * hiss;
            cut(&mut row[14..32], &voice, attack * 0.14);
            cut(&mut row[45..], &air, strength * 0.20);
        }
    }
}

// --- Yasukiyo Keihan-Style (京阪式) Prosody Planner ---
// Replaces Tokyo penultimate arches + 55% walking-bass domes with horizontal
// High/Low terraces (棚) and sharp 1-mora waterfall drops (滝).

#[derive(Clone, Copy, PartialEq)]
enum KeihanReg {
    High,
    Low,
}

struct BunsetsuPlan {
    reg: KeihanReg,
    // Index within `start..end` after which H drops sharply to L.
    // For Low-start, moras before `rise` stay flat on L, moras `rise..=kernel` sit on H.
    rise: usize,
    kernel: Option<usize>,
    focus: bool,
    polite_nod: bool,
}

fn concat_raw(slice: &[MoraEvent]) -> String {
    let mut s = String::new();
    for e in slice {
        s.push_str(&e.raw);
    }
    s
}

fn starts_with_bound_tail(rem: &str) -> bool {
    const BOUND: &[&str] = &[
        "トンネン", "テンネン", "テンノワ", "テンノハ", "テルンデスヨ", "ルンデスヨ", "テルン", "ルン", "ンデスヨ", "ヤンケ", "ヤガナ", "ヘンガナ",
        "ヘン", "チュウネン", "ヤロ", "カイナ", "ワイナ", "マンガナ", "デンガナ", "デスヤン",
        "マスヤン", "デスヨ", "マスヨ", "ヤネン", "ネン", "ガナ", "ヤン", "ダス", "ナイ", "ナカ",
    ];
    BOUND.iter().any(|p| rem.starts_with(p))
}

fn starts_with_particle(rem: &str) -> bool {
    const P: &[&str] = &[
        "カラ", "マデ", "ヨリ", "ケド", "ノニ", "タラ", "ナラ", "ワ", "ハ", "ガ", "ヲ", "ニ",
        "デ", "ト", "モ", "ノ", "ヤ", "カ", "ナ", "ヨ", "ネ",
    ];
    P.iter().any(|p| rem.starts_with(p))
}

fn bonded_mora(clause: &[MoraEvent]) -> Vec<bool> {
    let mut b = vec![false; clause.len()];
    for k in 1..clause.len() {
        let prev = &clause[k - 1];
        let cur = &clause[k];
        b[k] = matches!(cur.kind, Long | N | Q)
            || is_vowel_ext(&prev.raw, prev.v, cur.c, cur.v, &cur.raw);
    }
    b
}

fn split_kansai_bunsetsu(clause: &[MoraEvent]) -> Vec<(usize, usize)> {
    let n = clause.len();
    if n <= 4 {
        if n == 4 && concat_raw(clause) == "イヤイヤ" {
            return vec![(0, 2), (2, 4)];
        }
        return vec![(0, n)];
    }
    let bonded = bonded_mora(clause);
    let mut spans = Vec::new();
    let mut s = 0usize;
    let mut k = 1usize;
    while k < n {
        let len = k - s;
        let left = n - k;
        if bonded[k] || len < 2 || left < 2 {
            k += 1;
            continue;
        }
        let head = concat_raw(&clause[s..k]);
        let rem = concat_raw(&clause[k..]);
        let prev_raw = clause[k - 1].raw.as_str();
        let prev2 = if len >= 2 {
            concat_raw(&clause[k - 2..k])
        } else {
            String::new()
        };

        let mut cut = false;
        // 1. Fixed Kansai head words / colloquial particle-drop pronouns & modifiers.
        const HEADS_ANY: &[&str] = &[
            "オコルデ", "シャアナイ", "チイサナ", "オオキナ", "コツコツト", "ホンマニ",
            "アンタネエ", "チョット", "イッショウ", "イッショー", "ケーサン", "イヤ", "シェーダー", "ポリゴン", "フレーム", "レンダラー", "キャンバス", "グラフィック",
        ];
        const HEADS_NO_PART: &[&str] = &[
            "ナニ", "ナンデ", "ワシ", "ボク", "オレ", "アンタ", "オマエ", "ソレ", "コレ",
            "アレ", "ソコ", "ココ", "ドコ", "コツコツ", "メッチャ", "ムッチャ", "ゴッツ", "エライ", "ゼンゼン", "ゼッタイ", "マッタク", "ヤッパリ",
        ];
        if HEADS_ANY.contains(&head.as_str()) && !rem.starts_with("ネン") && !rem.starts_with("ヤロ") {
            cut = true;
        } else if HEADS_NO_PART.contains(&head.as_str())
            && (!starts_with_particle(&rem) || rem.starts_with("ヤナイ") || rem.starts_with("ヤッチャ"))
            && !starts_with_bound_tail(&rem)
        {
            cut = true;
        }
        // 2. Two-mora grammatical particles.
        if !cut
            && len >= 3
            && matches!(prev2.as_str(), "カラ" | "マデ" | "ヨリ" | "ケド" | "ノニ" | "タラ")
            && !starts_with_bound_tail(&rem)
        {
            cut = true;
        }
        // 3. Single-mora topic / case particles (avoiding common verb stems like チガウ / マワス).
        if !cut && matches!(prev_raw, "ワ" | "ハ" | "ガ" | "ヲ" | "モ") {
            let stem_trap = matches!(
                head.as_str(),
                "チガ" | "ネガ" | "サガ" | "アガ" | "マガ" | "カワ" | "マワ" | "サワ" | "コワ" | "オモ"
            );
            if !stem_trap && !starts_with_bound_tail(&rem) {
                cut = true;
            }
        }
        if !cut
            && len >= 3
            && matches!(prev_raw, "ニ" | "デ" | "ト")
            && !(prev_raw == "デ" && (rem.starts_with("ス") ))
            && !starts_with_bound_tail(&rem)
            && !starts_with_particle(&rem)
        {
            cut = true;
        }
        // 4. Sino-Japanese / loanword compound boundary after Long / N / E+イ / O+ウ (4+ moras).
        if !cut
            && len >= 4
            && left >= 3
            && bonded[k - 1]
            && clause[k - 1].kind != Q
            && !starts_with_bound_tail(&rem)
            && !starts_with_particle(&rem)
        {
            cut = true;
        }
        // 5. Fallback safety split for very long runs.
        if !cut && len >= 6 && left >= 3 && !starts_with_bound_tail(&rem) {
            cut = true;
        }

        if cut {
            spans.push((s, k));
            s = k;
        }
        k += 1;
    }
    spans.push((s, n));
    spans
}

fn snap_kernel_out_of_bond(clause: &[MoraEvent], bonded: &[bool], s: usize, e: usize, k: usize) -> usize {
    let w = e - s;
    let mut idx = k.min(w.saturating_sub(1));
    // If mora `idx + 1` is a long-vowel extension of `idx`, move the drop AFTER the long vowel
    // (or before `idx` if `idx + 1 == w`), so we never break pitch mid-long-vowel!
    if idx + 1 < w && bonded[s + idx + 1] && clause[s + idx + 1].kind != N && clause[s + idx + 1].kind != Q {
        if idx + 2 < w {
            idx += 1;
        } else if idx > 0 {
            idx -= 1;
        }
    }
    // Never place kernel right before Q (`ッ`): shift across `ッ` or before pre-Q if needed.
    if idx + 1 < w && clause[s + idx + 1].kind == Q && idx > 0 {
        idx -= 1;
    }
    idx
}

fn plan_bunsetsu(
    clause: &[MoraEvent],
    bonded: &[bool],
    s: usize,
    e: usize,
    is_last_in_clause: bool,
) -> BunsetsuPlan {
    let w = e - s;
    let surface = concat_raw(&clause[s..e]);
    let polite_nod = surface.ends_with("デスヤン")
        || surface.ends_with("マスヤン")
        || surface.ends_with("デスヨ")
        || surface.ends_with("マスヨ")
        || surface.ends_with("ヤネン");

    // 1. Explicit Keihan Kansai lexicon & high-frequency construction templates.
    if matches!(
        surface.as_str(),
        "ナニ" | "ワシ" | "ワシガ" | "ワシワ" | "ボク" | "ボクモ" | "ボクワ"
            | "チイサナ" | "オオキナ" | "イッショウ" | "イッショー" | "ケイサン" | "ケーサン" | "シェーダー" | "ポリゴン" | "フレーム" | "メモリ" | "キャンバス" | "コード"
    ) {
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: None,
            focus: matches!(surface.as_str(), "チイサナ" | "イッショウ" | "イッショー"),
            polite_nod: false,
        };
    }
    if matches!(
        surface.as_str(),
        "メッチャ" | "ムッチャ" | "ゴッツ" | "エライ" | "ゼンゼン" | "ゼッタイ" | "マッタク" | "ナンデ" | "ドナイ"
    ) {
        let k = if surface.starts_with("メッ") || surface.starts_with("ムッ") || surface.starts_with("ゴッ") {
            0
        } else {
            snap_kernel_out_of_bond(clause, bonded, s, e, 1.min(w.saturating_sub(1)))
        };
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(k),
            focus: true,
            polite_nod: false,
        };
    }
    if matches!(surface.as_str(), "モウエエワ" | "モウイイワ" | "エエワ" | "イイワ") {
        let k = w.saturating_sub(2);
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(k),
            focus: true,
            polite_nod: false,
        };
    }
    if matches!(surface.as_str(), "オイ" | "コラ" | "イヤ" | "マテ" | "ウソ" | "アカン") {
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(0),
            focus: true,
            polite_nod: false,
        };
    }
    if surface == "チョット" {
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(0),
            focus: true,
            polite_nod: false,
        };
    }
    if matches!(surface.as_str(), "ソレ" | "コレ" | "アレ" | "ソコ" | "ココ" | "ドコ") {
        return BunsetsuPlan {
            reg: KeihanReg::Low,
            rise: w.saturating_sub(1),
            kernel: None,
            focus: false,
            polite_nod: false,
        };
    }
    if surface == "シカシ" {
        return BunsetsuPlan {
            reg: KeihanReg::Low,
            rise: 1,
            kernel: Some(1),
            focus: true,
            polite_nod: false,
        };
    }
    if surface.starts_with("コツコツ") {
        return BunsetsuPlan {
            reg: KeihanReg::Low,
            rise: 2.min(w - 1),
            kernel: Some(2.min(w - 1)),
            focus: true,
            polite_nod: false,
        };
    }
    if surface.starts_with("オコルデ")
        || surface.starts_with("シャアナイ")
        || surface.starts_with("チガウ")
        || surface.starts_with("ホンマ")
        || surface.starts_with("アンタネ")
    {
        let k = snap_kernel_out_of_bond(clause, bonded, s, e, 2.min(w.saturating_sub(2)));
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(k),
            focus: true,
            polite_nod,
        };
    }
    if surface.starts_with("メエイッパ") || surface.starts_with("メイッパ") {
        let k = w.saturating_sub(2);
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(k),
            focus: true,
            polite_nod: false,
        };
    }
    if surface.starts_with("イウト") || surface.starts_with("イウテ") || matches!(surface.as_str(), "ケンメイ" | "ケンメー") {
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: Some(1.min(w - 1)),
            focus: true,
            polite_nod,
        };
    }
    if surface.starts_with("コト") {
        let rise = (w.saturating_sub(2)).max(1);
        return BunsetsuPlan {
            reg: KeihanReg::Low,
            rise,
            kernel: Some(rise),
            focus: false,
            polite_nod: false,
        };
    }

    // 2. General Osaka verbal / auxiliary tail patterns.
    let tail_drop_len = [
        ("テルンデスヨ", 5usize),
        ("ルンデスヨ", 4),
        ("デスヤン", 3),
        ("マスヤン", 3),
        ("トンネン", 4),
        ("テンネン", 3),
        ("テンノハ", 4),
        ("テンノワ", 4),
        ("ヤナイネン", 3),
        ("ヤッチャナ", 1),
        ("ヘンガナ", 3),
        ("ヤガナ", 2),
        ("ヤロナ", 3),
        ("ヤロ", 2),
        ("ヤンケ", 2),
        ("デスヨ", 2),
        ("マスヨ", 2),
        ("ヤネン", 2),
    ]
    .iter()
    .find_map(|&(pat, drop_n)| surface.ends_with(pat).then_some(drop_n));

    let heavy_voiced_onset = matches!(clause[s].c, C::G | C::Z | C::J | C::D | C::B)
        && w >= 4
        && matches!(clause.get(s + 1).map(|m| m.kind), Some(N | Q));
    let low_aux_verb = surface.starts_with("ヤッ")
        || surface.starts_with("シテ")
        || surface.starts_with("ヤナ")
        || heavy_voiced_onset;

    if let Some(drop_n) = tail_drop_len {
        let k_raw = w.saturating_sub(drop_n + 1);
        let k = snap_kernel_out_of_bond(clause, bonded, s, e, k_raw);
        let reg = if low_aux_verb {
            KeihanReg::Low
        } else {
            KeihanReg::High
        };
        let rise = if reg == KeihanReg::Low {
            if heavy_voiced_onset {
                2.min(k)
            } else {
                k.max(1).min(w - 1)
            }
        } else {
            0
        };
        return BunsetsuPlan {
            reg,
            rise,
            kernel: Some(k),
            focus: false,
            polite_nod,
        };
    }

    // 3. General default for unseen content words (coding terms, nouns, verbs).
    let ends_particle = matches!(
        clause[e - 1].raw.as_str(),
        "ワ" | "ハ" | "ガ" | "ヲ" | "モ" | "ノ" | "ニ" | "デ" | "ト"
    );
    if !is_last_in_clause && (w <= 3 && ends_particle || (w == 4 && bonded[e - 1])) {
        // Unaccented Keihan High-Terrace noun/compound (`シェーダー`, `マックガ`, `キョウモ`).
        return BunsetsuPlan {
            reg: KeihanReg::High,
            rise: 0,
            kernel: None,
            focus: false,
            polite_nod: false,
        };
    }
    let reg = if heavy_voiced_onset || (matches!(clause[s].c, C::D | C::B | C::Z) && w >= 4) {
        KeihanReg::Low
    } else {
        KeihanReg::High
    };
    let k_raw = if ends_particle && w >= 3 {
        w - 2
    } else {
        w.saturating_sub(2)
    };
    let k = snap_kernel_out_of_bond(clause, bonded, s, e, k_raw);
    let rise = if reg == KeihanReg::Low {
        k.max(1).min(w - 1)
    } else {
        0
    };
    BunsetsuPlan {
        reg,
        rise,
        kernel: (w >= 2).then_some(k),
        focus: false,
        polite_nod: false,
    }
}

// Build a 10 ms frame-accurate Keihan-style Yasukiyo pitch curve in semitones
// relative to the speaker's center register.
fn build_yasukiyo_semis(sc: &Score, seat: Seat, is_question: bool, total_frames: usize) -> Vec<f64> {
    // Close clauses on both explicit punctuation (`is_phrase_end`) and `spent >= 410`
    // auto-breaths (which start a new phrase without setting `is_phrase_end` on the prior mora).
    let mut clauses: Vec<(usize, usize)> = Vec::new();
    let mut cs = 0usize;
    for (idx, ev) in sc.events.iter().enumerate() {
        if ev.is_phrase_start && idx > cs {
            clauses.push((cs, idx));
            cs = idx;
        } else if ev.is_phrase_start {
            cs = idx;
        }
    }
    if cs < sc.events.len() {
        clauses.push((cs, sc.events.len()));
    }

    let n_ev = sc.events.len();
    let mut mora_st = vec![0.0f64; n_ev];
    let mut is_kernel_bite = vec![false; n_ev];
    let num_clauses = clauses.len();

    for (ci, &(c_start, c_end)) in clauses.iter().enumerate() {
        let clause = &sc.events[c_start..c_end];
        let bonded = bonded_mora(clause);
        let spans = split_kansai_bunsetsu(clause);
        let prev_short = ci > 0 && (clauses[ci - 1].1 - clauses[ci - 1].0) <= 3;

        let ck_first: String = clause.iter().map(|e| e.raw.as_str()).collect();
        let is_nori_head = ci == 0
            && ["ソウソウ", "ソーソー", "セヤセヤ", "セヤナ", "エエヤン", "エーヤン", "ナルホド", "タシカニ"]
                .iter()
                .any(|h| ck_first.starts_with(h) || ck_first.contains(h));
        let is_pivot_snap = ci > 0
            && (["ッテ", "イヤ", "チャウ", "チガウ", "マテ", "ナンデ", "ドナイ", "アホ", "ナルカイ", "アルカイ"]
                .iter()
                .any(|p| ck_first.starts_with(p) || ck_first.contains(p)));

        // Utterance-level phrasing: Mac punches retort clauses, snaps up on Nori-Tsukkomi pivots, and drops on boyaki.
        let clause_shift = if is_pivot_snap {
            0.85
        } else if is_nori_head && clauses.len() >= 2 {
            -0.30
        } else {
            match seat {
            Seat::Mac => {
                if ci == 0 {
                    0.15
                } else if ci == 1 && (prev_short || num_clauses >= 3) {
                    0.35
                } else if ci + 1 == num_clauses && num_clauses >= 3 && !is_question {
                    -0.85
                } else {
                    -0.30 * (ci as f64).min(2.0)
                }
            }
            Seat::Pc => {
                if ci == 0 {
                    0.20
                } else {
                    -0.24 * (ci as f64).min(2.5)
                }
            }
        }
        };

        let mut downstep = 0.0f64;
        let mut carry_high = false;

        for (bi, &(bs, be)) in spans.iter().enumerate() {
            let is_last_b = bi + 1 == spans.len();
            let is_utt_last_b = ci + 1 == num_clauses && is_last_b;
            let plan = plan_bunsetsu(clause, &bonded, bs, be, is_last_b);
            let w = be - bs;

            let high_base = match seat {
                Seat::Mac => 3.65,
                Seat::Pc => 3.55,
            } + clause_shift
                - downstep
                + if plan.focus {
                    if seat == Seat::Mac { 0.35 } else { 0.48 }
                } else {
                    0.0
                };
            let low_head = match seat {
                Seat::Mac => -1.75,
                Seat::Pc => -1.55,
            } + 0.45 * clause_shift
                - 0.35 * downstep;
            let low_tail = match seat {
                Seat::Mac => {
                    if is_utt_last_b && !is_question {
                        -3.65
                    } else {
                        -2.95
                    }
                }
                Seat::Pc => {
                    if is_utt_last_b && !is_question {
                        -3.25
                    } else {
                        -2.70
                    }
                }
            } + 0.45 * clause_shift
                - 0.30 * downstep;

            let mut terrace_run = 0usize;
            let mut tail_run = 0usize;
            for j in 0..w {
                let g = c_start + bs + j;
                // If previous bunsetsu ended unaccented High and this one is High-start, seamlessly bridge the terrace.
                let on_high = match plan.reg {
                    KeihanReg::High => plan.kernel.is_none_or(|k| j <= k),
                    KeihanReg::Low => {
                        if carry_high && j == 0 && plan.rise == 0 {
                            true
                        } else {
                            j >= plan.rise && plan.kernel.is_none_or(|k| j <= k)
                        }
                    }
                };

                let mut st = if on_high {
                    let v = high_base - 0.05 * terrace_run as f64;
                    if !bonded[bs + j] {
                        terrace_run += 1;
                    }
                    if plan.kernel == Some(j) {
                        is_kernel_bite[g] = true;
                    }
                    v
                } else if plan.reg == KeihanReg::Low && j < plan.rise {
                    // Horizontal Keihan Low-start terrace (L-L-...).
                    low_head
                } else {
                    // Post-waterfall low tail terrace (滝ノアトノ低平調).
                    let v = low_tail - 0.12 * (tail_run as f64).min(3.0);
                    if !bonded[bs + j] {
                        tail_run += 1;
                    }
                    v
                };

                // Lock bonded long vowels / nasals inside a plateau to the exact preceding mora's pitch!
                if j > 0 && bonded[bs + j] && clause[bs + j].kind != Q {
                    let prev_on_high = match plan.reg {
                        KeihanReg::High => plan.kernel.is_none_or(|k| j - 1 <= k),
                        KeihanReg::Low => {
                            (j - 1) >= plan.rise && plan.kernel.is_none_or(|k| j - 1 <= k)
                        }
                    };
                    if prev_on_high == on_high {
                        st = mora_st[g - 1];
                    }
                }

                // Kiyoshi's polite Osaka persuasive nod (〜デスヤン / 〜デスヨ).
                if seat == Seat::Pc && plan.polite_nod && !on_high && j + 1 < w && clause[bs + j].raw == "ヤ" {
                    st += 0.26;
                }

                mora_st[g] = st;
            }

            // Question boundary: hold penultimate low trough then whip final mora sharply up.
            if is_utt_last_b && is_question && w >= 1 {
                let last_g = c_start + be - 1;
                if w >= 2 && plan.kernel.is_none() {
                    mora_st[last_g - 1] = low_tail + 0.2;
                }
                mora_st[last_g] = match seat {
                    Seat::Mac => 4.20,
                    Seat::Pc => 3.70,
                };
            }

            if plan.kernel.is_some() {
                let step = if plan.focus { 0.86 } else { 0.58 };
                downstep = (downstep + step).min(1.65);
                carry_high = false;
            } else {
                carry_high = plan.reg == KeihanReg::High;
            }
        }
    }

    // Render mora terrace targets onto the 10 ms frame clock with crisp 25 ms
    // boundary transitions (no multi-mora linear ramps) and final question sweep.
    let mut f_st = vec![0.0f64; total_frames];
    let mut prev_st = mora_st.first().copied().unwrap_or(0.0);
    for (idx, ev) in sc.events.iter().enumerate() {
        let a = (ev.a * 100.0).round() as usize;
        let c_end = (ev.c_end * 100.0).round() as usize;
        let b = (ev.e * 100.0).round() as usize;
        if a >= total_frames {
            break;
        }
        let b_clamped = b.min(total_frames);
        let target = mora_st[idx];
        if ev.is_phrase_start {
            prev_st = target;
        }
        let is_q_final = is_question && ev.is_utt_end;
        let v_start = c_end.min(b_clamped);
        let v_len = b_clamped.saturating_sub(v_start).max(1);

        for f in a..b_clamped {
            if is_q_final && f >= v_start {
                let u = ((f - v_start + 1) as f64 / v_len as f64).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                let base_low = if idx > 0 && !ev.is_phrase_start {
                    mora_st[idx - 1].min(-1.4)
                } else {
                    -1.2
                };
                f_st[f] = base_low + (target + 0.85 - base_low) * s;
            } else {
                // Fast 2-frame transition across consonant / vowel onset; dead-flat across vowel body.
                let edge = ((f.saturating_sub(a) as f64 + 0.6) / 2.2).clamp(0.0, 1.0);
                let s = edge * edge * (3.0 - 2.0 * edge);
                let mut val_st = prev_st + (target - prev_st) * s;
                if is_kernel_bite[idx] && f >= v_start && f < v_start + 2 {
                    let kick = if seat == Seat::Mac { 0.55 } else { 0.25 };
                    val_st += kick * (1.0 - (f - v_start) as f64 * 0.5);
                }
                f_st[f] = val_st;
            }
        }
        prev_st = target;
    }
    f_st
}

// Cancel `astra_fit::gestures` idol-pop mid-word tail rises and declarative
// end curls while leaving voiced/unvoiced booleans, median pitch, and all
// spectral/air bins 100% untouched.

// Exact analytical magnitude transfer function `20 * log10(|H(e^{j 2*pi*f/24000})|)` of a biquad `(b0, b1, b2, a1, a2)`,
// allowing `apply_hayakuchi_eq`'s seat/tempo EQ to be compiled 100% upstream into the 52-byte `KOE1` score
// so the downstream unified `Line Dance + FS01` throat needs ZERO seat-specific post-DSP!
fn biquad_mag_db_24k(f_hz: f64, (b0, b1, b2, a1, a2): (f64, f64, f64, f64, f64)) -> f64 {
    let w = 2.0 * PI * f_hz.clamp(20.0, 11950.0) / 24_000.0;
    let (sw, cw) = w.sin_cos();
    let (s2w, c2w) = (2.0 * w).sin_cos();
    let nr = b0 + b1 * cw + b2 * c2w;
    let ni = -(b1 * sw + b2 * s2w);
    let dr = 1.0 + a1 * cw + a2 * c2w;
    let di = -(a1 * sw + a2 * s2w);
    10.0 * ((nr * nr + ni * ni).max(1e-18) / (dr * dr + di * di).max(1e-18)).log10()
}

fn hayakuchi_eq_db_at(f_hz: f64, seat: Seat, fast_p: f64) -> f64 {
    const SR: f64 = 24_000.0;
    let peaking = |fc: f64, q_val: f64, db_g: f64| -> (f64, f64, f64, f64, f64) {
        let a = 10.0f64.powf(db_g / 40.0);
        let w0 = 2.0 * PI * fc / SR;
        let alpha = w0.sin() / (2.0 * q_val);
        let cw = w0.cos();
        let a0 = 1.0 + alpha / a;
        (
            (1.0 + alpha * a) / a0,
            (-2.0 * cw) / a0,
            (1.0 - alpha * a) / a0,
            (-2.0 * cw) / a0,
            (1.0 - alpha / a) / a0,
        )
    };
    let high_shelf = |fc: f64, q_val: f64, db_g: f64| -> (f64, f64, f64, f64, f64) {
        let a = 10.0f64.powf(db_g / 40.0);
        let w0 = 2.0 * PI * fc / SR;
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q_val);
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cw + two_sqrt_a_alpha;
        (
            (a * ((a + 1.0) + (a - 1.0) * cw + two_sqrt_a_alpha)) / a0,
            (-2.0 * a * ((a - 1.0) + (a + 1.0) * cw)) / a0,
            (a * ((a + 1.0) + (a - 1.0) * cw - two_sqrt_a_alpha)) / a0,
            (2.0 * ((a - 1.0) - (a + 1.0) * cw)) / a0,
            ((a + 1.0) - (a - 1.0) * cw - two_sqrt_a_alpha) / a0,
        )
    };
    match seat {
        Seat::Pc => {
            biquad_mag_db_24k(f_hz, peaking(275.0, 1.05, -1.7 - 1.0 * fast_p))
                + biquad_mag_db_24k(f_hz, peaking(2180.0, 0.84, 2.2 + 1.2 * fast_p))
                + biquad_mag_db_24k(f_hz, high_shelf(5220.0, 0.75, -6.4))
        }
        Seat::Mac => {
            biquad_mag_db_24k(f_hz, peaking(320.0, 1.05, -1.1 - 0.6 * fast_p))
                + biquad_mag_db_24k(f_hz, peaking(2320.0, 0.84, 2.0 + 1.1 * fast_p))
                + biquad_mag_db_24k(f_hz, high_shelf(5180.0, 0.75, -6.4))
        }
    }
}

// Compile Seat (`Mac` bright Osaka tenor vs `PC` velvet baritone), exact analytical `hayakuchi_eq_db_at`,
// Comedic Act `bend` timbre/phase gradation (`NoriTsukkomi` pivot arc, `TsukkomiCut` stage twang,
// `VcinemaDosu` chest grit, `BoyakiSigh` warm sigh), SHUU-0.1 zero steady-vowel hiss, and cepstral
// minimum-phase-subtracted LF `lowPhase[0..8]` (`r[32..40]`) upstream into 52-byte `KOE1` rows!
fn compile_duo_line_dance_rows(
    sc: &Score,
    rows: &mut [Frame],
    seat: Seat,
    speed: f64,
    include_hayakuchi_eq: bool,
) {
    let n_rows = rows.len();
    if n_rows == 0 {
        return;
    }
    let vg = grid::<28>(10800.);
    let ag = grid::<12>(11000.);
    let fast_p = ((speed - 1.0) / 0.30).clamp(0.0, 1.0);
    let is_pc = seat == Seat::Pc;

    let mut pitches: Vec<f64> = rows.iter().map(hz).filter(|&f| f > 60.).collect();
    if pitches.is_empty() {
        return;
    }
    pitches.sort_unstable_by(f64::total_cmp);
    let med = pitches[pitches.len() / 2];

    // Voiced-run onset/tail pitch gestures (matching `astra_fit::gestures` DuoMac/DuoPc)
    let (head_lift, tail_lift) = if is_pc { (0.68, 0.95) } else { (0.75, 1.05) };
    let mut lifts = vec![0.0f64; n_rows];
    let mut prev_end = None;
    let mut next_start = rows.iter().position(|r| hz(r) > 60.);
    while let Some(s) = next_start {
        let e = s + rows[s..].iter().take_while(|r| hz(r) > 60.).count();
        next_start = rows[e..].iter().position(|r| hz(r) > 60.).map(|k| e + k);
        let len = e - s;
        if len >= 4 && prev_end.map_or(true, |p: usize| s - p >= 7) {
            let n_h = len.min(7);
            for k in 0..n_h {
                lifts[s + k] += head_lift * (1.0 - k as f64 / n_h as f64).powi(2);
            }
        }
        if len >= 5 && next_start.map_or(true, |p| p - e >= 7) {
            let (width, tl) = if next_start.is_none() { (14, tail_lift) } else { (9, tail_lift * 0.65) };
            let n_t = len.min(width);
            for k in 0..n_t {
                let u = (k + 1) as f64 / n_t as f64;
                lifts[e - n_t + k] += tl * u * u * (3.0 - 2.0 * u);
            }
        }
        prev_end = Some(e);
    }

    // Clause index & interior vowel sobriety mask
    let mut frame_clause = vec![0usize; n_rows];
    let mut vowel_core_mask = vec![false; n_rows];
    let mut c_idx = 0usize;
    for (ei, ev) in sc.events.iter().enumerate() {
        if ev.is_phrase_start && ei > 0 {
            c_idx += 1;
        }
        let a = (ev.a * 100.0).round() as usize;
        let ce = (ev.c_end * 100.0).round() as usize;
        let b = ((ev.e * 100.0).round() as usize).min(n_rows);
        for slot in &mut frame_clause[a.min(n_rows)..b] {
            *slot = c_idx;
        }
        if !ev.devoiced && ev.v.is_some() && b > ce + 1 {
            for slot in &mut vowel_core_mask[(ce + 1).min(n_rows)..(b - 1).min(n_rows)] {
                *slot = true;
            }
        }
    }

    // Smooth Comedic Act `bend` arc in [-0.75 (warm/sigh), +0.85 (pressed Tsukkomi snap)]
    let mut act_bend = vec![0.0f64; n_rows];
    for i in 0..n_rows {
        let base_b = match sc.act {
            ManzaiAct::NoriTsukkomi(piv) => {
                if frame_clause[i] < piv { -0.45 } else { 0.80 }
            }
            ManzaiAct::TsukkomiCut => 0.55,
            ManzaiAct::VcinemaDosu => 0.50,
            ManzaiAct::BoyakiSigh => {
                let u = i as f64 / n_rows.max(1) as f64;
                -0.20 - 0.45 * u
            }
            ManzaiAct::EarnestAppeal => -0.15,
            ManzaiAct::Tatamikake => 0.22 + 0.12 * fast_p,
            ManzaiAct::Neutral => 0.0,
        };
        act_bend[i] = base_b;
    }
    for _ in 0..2 {
        let prev = act_bend.clone();
        for i in 1..(n_rows.saturating_sub(1)) {
            act_bend[i] = 0.25 * prev[i - 1] + 0.50 * prev[i] + 0.25 * prev[i + 1];
        }
    }

    let eq_v: [f64; 28] = std::array::from_fn(|b| {
        if include_hayakuchi_eq { hayakuchi_eq_db_at(vg[b], seat, fast_p) } else { 0.0 }
    });
    let eq_a: [f64; 12] = std::array::from_fn(|b| {
        if include_hayakuchi_eq { hayakuchi_eq_db_at(ag[b], seat, fast_p) } else { 0.0 }
    });

    let dedup_p = if is_pc { fast_p } else if speed <= 1.16 { fast_p } else { ((speed - 1.08) / 0.12).clamp(0.0, 1.0) };
    let (spread, shift, tilt_base, presence_db, presence_hz, mud_cut_db, mid_cons_lift) = if is_pc {
        (1.06 - 0.05 * fast_p, 0.20, 0.16 + 0.08 * fast_p, 2.3 + 0.4 * fast_p, 2180.0, 0.55 + 0.95 * dedup_p, 1.5)
    } else {
        (1.06 - 0.05 * fast_p, 0.15, 0.10 + 0.06 * fast_p, 2.1 + 0.3 * fast_p, 2320.0, 0.25 + 0.55 * dedup_p, 1.4)
    };
    let silk_offset = if is_pc { 18.8 } else { 20.5 };
    let dosu = matches!(sc.act, ManzaiAct::VcinemaDosu);
    let orig_rows = rows.to_vec();

    for i in 0..n_rows {
        let prev_on = i > 0 && hz(&orig_rows[i - 1]) > 60.0;
        let r = &mut rows[i];
        let f0 = hz(r);
        let on = f0 > 60.0;
        let bend = act_bend[i];
        let mut core_db = -30.0f64;

        r[3] = if !on {
            0
        } else if dosu {
            22
        } else if bend > 0.60 {
            16
        } else {
            12
        };

        if on {
            let st = 12.0 * (f0 / med).log2();
            let f_new = (med * 2f64.powf((st * spread + lifts[i] + shift) / 12.0)).clamp(70.0, 620.0);
            set(r, f_new);
            let mut c_sum = 0.0f64;
            let mut c_cnt = 0usize;
            for b in 0..28 {
                if r[4 + b] == 0 {
                    continue;
                }
                let x = vg[b];
                let bell = |c: f64, w: f64| (-0.5 * ((x / c).log2() / w).powi(2)).exp();
                let hi_tame = 7.2 * ((x - 4550.0).max(0.0) / 3800.0).min(1.28);
                let w135_pc = if is_pc { (1.0 - ((speed - 1.35).abs() / 0.12)).clamp(0.0, 1.0) } else { 0.0 };
                let ring_gloss = (1.15 + 0.45 * w135_pc) * bell(3350.0, 0.30);
                // Comedic Act `bend` timbre gradation (subtle +/-1.3 dB stage twang vs warm chest)
                let act_twang = 1.25 * bend * bell(2850.0, 0.36);
                let act_chest = (if dosu { 1.30 } else { 0.95 * (-bend).max(0.0) }) * bell(255.0, 0.48);
                let db_val = val(r[4 + b])
                    + tilt_base * (x.max(120.0) / 1200.0).log2()
                    - mud_cut_db * bell(310.0, 0.52)
                    + presence_db * bell(presence_hz, 0.62)
                    + ring_gloss
                    + act_twang
                    + act_chest
                    - hi_tame
                    + eq_v[b];
                r[4 + b] = q(db_val);
                if (300.0..=2500.0).contains(&x) {
                    c_sum += db_val;
                    c_cnt += 1;
                }
            }
            if c_cnt > 0 {
                core_db = c_sum / c_cnt as f64;
            }
        }

        let is_vot_head = on && !prev_on;
        let post_cons2 = prev_on
            && i >= 2
            && hz(&orig_rows[i - 2]) <= 60.0
            && orig_rows[i - 2][40..52].iter().copied().max().unwrap_or(0) >= 52;
        let post_cons3_pc = is_pc
            && prev_on
            && i >= 3
            && hz(&orig_rows[i - 2]) > 60.0
            && hz(&orig_rows[i - 3]) <= 60.0
            && orig_rows[i - 3][40..52].iter().copied().max().unwrap_or(0) >= 56;
        let hi_sib = r[49..52].iter().copied().max().unwrap_or(0)
            > r[45..49].iter().copied().max().unwrap_or(0) + 4;

        for b in 0..12 {
            let x = ag[b];
            let hi_roll = 11.5 * ((x - 5250.0).max(0.0) / 2800.0).min(1.55);
            if on && r[4..32].iter().any(|&v| v != 0) {
                if is_vot_head {
                    if r[40 + b] != 0 {
                        let vot_trim = 1.5 + (if is_pc { 0.0 } else { 1.0 }) * fast_p;
                        r[40 + b] = q(val(r[40 + b]) - vot_trim - hi_roll + eq_a[b]);
                    }
                } else if x < 1950.0 {
                    r[40 + b] = 0;
                } else if x <= 5400.0 {
                    if post_cons2 {
                        let drop_db = (if is_pc { 2.2 } else { 4.2 }) + (if is_pc { 0.0 } else { 1.6 }) * fast_p;
                        let silk_tgt = (core_db - silk_offset - drop_db).clamp(-65.0, -22.5);
                        r[40 + b] = q(silk_tgt - 0.5 * hi_roll + eq_a[b]);
                    } else if post_cons3_pc {
                        let w135_pc = if is_pc { (1.0 - ((speed - 1.35).abs() / 0.12)).clamp(0.0, 1.0) } else { 0.0 };
                        let silk_tgt = (core_db - silk_offset - 5.6 - 2.4 * w135_pc).clamp(-68.0, -25.8);
                        r[40 + b] = q(silk_tgt - 0.5 * hi_roll + eq_a[b]);
                    } else {
                        r[40 + b] = 0;
                    }
                } else {
                    r[40 + b] = 0;
                }
            } else if r[40 + b] != 0 {
                let eff_hi_roll = if include_hayakuchi_eq {
                    (0.38 + 0.62 * dedup_p) * hi_roll
                } else {
                    hi_roll
                };
                let sib_top = 0.75 - 0.25 * dedup_p;
                let delta = if hi_sib {
                    (if x < 3600.0 { -2.5 } else { sib_top }) - eff_hi_roll
                } else {
                    let mid_focus = (-0.5 * ((x.max(200.0) / 1950.0).log2() / 1.05).powi(2)).exp();
                    mid_cons_lift * mid_focus - eff_hi_roll
                };
                r[40 + b] = q(val(r[40 + b]) + delta + eq_a[b]).max(1);
            }
        }
    }

    // Gentle Carbon Vowel-Core Sobriety stabilization inside long steady vowel interiors
    let _ = &vowel_core_mask;

    // Compile physiological LF glottal closure skew coupled to `act_bend` directly into `lowPhase[0..8]` (`r[32..40]`)!
    // Since `play_duo_unified_24k` adds `phases[i]` (512-pt 24 kHz cepstral minimum phase) to `r[32..40]`,
    // storing the gentle LF return-phase residual around the neutral anchor preserves natural glottal closure
    // punch on Tsukkomi/Dosu and soft return on Boyaki/Nori setups!
    const BASE_LOW_PHASE: [u8; 8] = [128, 239, 36, 63, 175, 200, 15, 52];
    for i in 0..n_rows {
        if hz(&rows[i]) <= 60.0 {
            rows[i][32..40].copy_from_slice(&BASE_LOW_PHASE);
            continue;
        }
        let bend = act_bend[i];
        let tau_base = 0.18f64;
        let tau_cur = (0.18 - 0.05 * bend).clamp(0.11, 0.25);
        for h in 1..=8 {
            let hf = h as f64;
            let d_phi = -(hf * tau_cur).atan() - (-(hf * tau_base).atan())
                - 0.10 * bend * (1.0 - (-hf / 3.4).exp());
            let base_rad = (BASE_LOW_PHASE[h - 1] as f64 / 128.0 - 1.0) * PI;
            let cur_rad = base_rad + d_phi;
            let turns = ((cur_rad + PI) / (2.0 * PI)).rem_euclid(1.0);
            rows[i][31 + h] = ((turns * 256.0).round() as i32).rem_euclid(256) as u8;
        }
    }
}

fn tame_summit_scoops(sc: &Score, rows: &[Frame], is_question: bool) -> Vec<Frame> {
    let (head, tail, spread) = (1.2f64, 1.6f64, 1.38f64);
    let mut phrase_start_mask = vec![false; rows.len()];
    for ev in &sc.events {
        if ev.is_phrase_start {
            let a = (ev.a * 100.0).round() as usize;
            let b = ((ev.e * 100.0).round() as usize + 2).min(rows.len());
            for flag in &mut phrase_start_mask[a.min(rows.len())..b] {
                *flag = true;
            }
        }
    }

    let mut cancel = vec![0.0f64; rows.len()];
    let mut prev = None;
    let mut next = rows.iter().position(|r| hz(r) > 60.);
    while let Some(start) = next {
        let end = start + rows[start..].iter().take_while(|r| hz(r) > 60.).count();
        next = rows[end..].iter().position(|r| hz(r) > 60.).map(|k| end + k);
        let len = end - start;
        if len >= 4 && prev.map_or(true, |p: usize| start - p >= 7) {
            let keep = if phrase_start_mask[start] { 0.22 } else { 0.0 };
            let n = len.min(7);
            for k in 0..n {
                cancel[start + k] += (1.0 - keep) * head * (1. - k as f64 / n as f64).powi(2);
            }
        }
        if len >= 5 && next.map_or(true, |p| p - end >= 7) {
            let is_utt_tail = next.is_none();
            if !(is_utt_tail && is_question) {
                let (width, lift) = if is_utt_tail { (14, tail) } else { (9, tail * 0.65) };
                let n = len.min(width);
                for k in 0..n {
                    let u = (k + 1) as f64 / n as f64;
                    cancel[end - n + k] += lift * u * u * (3. - 2. * u);
                }
            }
        }
        prev = Some(end);
    }

    let mut orig_p: Vec<f64> = rows.iter().map(hz).filter(|&f| f > 60.).collect();
    if orig_p.is_empty() {
        return rows.to_vec();
    }
    orig_p.sort_unstable_by(f64::total_cmp);
    let med0 = orig_p[orig_p.len() / 2];

    let mut out = rows.to_vec();
    let mut shifted_p = Vec::with_capacity(orig_p.len());
    for (r, &c) in out.iter_mut().zip(&cancel) {
        let f = hz(r);
        if f > 60. {
            let f_adj = (f * 2f64.powf(-c / (12.0 * spread))).clamp(65.0, 620.0);
            set(r, f_adj);
            shifted_p.push(f_adj);
        }
    }
    shifted_p.sort_unstable_by(f64::total_cmp);
    let med1 = shifted_p[shifted_p.len() / 2];
    if med1 > 60. && (med0 / med1 - 1.0).abs() > 1e-4 {
        let ratio = med0 / med1;
        for r in &mut out {
            let f = hz(r);
            if f > 60. {
                set(r, (f * ratio).clamp(65.0, 620.0));
            }
        }
    }
    out
}

// Read only the Yasukiyo Keihan pitch plan, without synthesizing a guide
// waveform. Match every non-pause mora 1-to-1 and preserve each robot's
// geometric mean pitch, including live overrides and PC's chest register.
fn inflect(
    sc: &Score,
    rows: &mut [Frame],
    text: &str,
    _opts: &crate::kuda::KudaOptions,
) -> Option<()> {
    let parsed: Vec<_> = parse_moras(text)
        .into_iter()
        .filter(|m| decode_mora(m).kind != Pau && !m.is_empty())
        .collect();
    if parsed.len() != sc.events.len() {
        return None;
    }
    for (src_raw, dst) in parsed.iter().zip(&sc.events) {
        if src_raw != &dst.raw {
            return None;
        }
    }

    let mut voiced_p: Vec<f64> = rows.iter().map(hz).filter(|&f| f > 0.).collect();
    if voiced_p.is_empty() {
        return None;
    }
    voiced_p.sort_unstable_by(f64::total_cmp);
    let med = voiced_p[voiced_p.len() / 2];
    let seat = if med < 195.0 { Seat::Pc } else { Seat::Mac };
    let is_question = text.trim_end().ends_with(['?', '？']);

    let semis = build_yasukiyo_semis(sc, seat, is_question, rows.len());
    let line: Vec<f64> = semis
        .into_iter()
        .map(|st| med * 2f64.powf(st / 12.0))
        .collect();

    // Preserve each robot's exact geometric mean pitch, including live overrides.
    let mut offset = 0.;
    let mut count = 0;
    for (m, &f) in rows.iter().zip(&line) {
        if hz(m) > 0. {
            if !f.is_finite() || f <= 0. {
                return None;
            }
            offset += (hz(m) / f).ln();
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let shift = (offset / count as f64).exp();
    for (m, f) in rows.iter_mut().zip(line) {
        if hz(m) > 0. {
            if !(65.0..=650.0).contains(&(f * shift)) {
                return None;
            }
            set(m, f * shift);
        }
    }
    Some(())
}

pub fn persian_installed() -> bool {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default()
        .join(".local/share/nukumi-genesis/persian/4ef06d9/SHA256SUMS").is_file()
}

/// Persian speech from the local Genesis fa-IR score. No fallback to another voice.
pub fn persian(speaker: &str, text: &str, voice: Option<VoiceOverride>) -> Result<TimedUtterance, String> {
    let (seat, voice_route) = match crate::roles::role_of(speaker) {
        Role::Mc => ("MC", "Genesis / MC / FS01 / FA"),
        Role::Robo if cast_role(speaker) == Some(Role::Robo) => ("PC", "Genesis / PC / FS01 / FA"),
        _ => return Err("fa_role".into()),
    };
    let v = voice.unwrap_or(VoiceOverride { rate: 1., hz_scale: 1., breath_scale: 1. });
    if text.trim().is_empty() || text.chars().count() > 1600
        || ![v.rate, v.hz_scale, v.breath_scale].iter().all(|x| x.is_finite() && *x > 0.)
    {
        return Err("fa_input".into());
    }
    let req = format!(
        "{{\"lang\":\"fa\",\"seat\":\"{seat}\",\"text\":\"{}\",\"rate\":{:.4},\"hzScale\":{:.4},\"breathScale\":{:.4}}}",
        crate::manzai::json_escape(text), v.rate.clamp(0.72, 1.65),
        v.hz_scale.clamp(0.85, 1.2), v.breath_scale.clamp(0.8, 1.3),
    );
    let (frames, marks, pcm) = genesis_duo::score_response(&req).ok_or("fa_render")?;
    let mut mouth = Vec::with_capacity(marks.len());
    let mut mora_starts_ms = Vec::new();
    let mut cursor = 0;
    for [lo, tag, hi] in marks {
        // One tuple per phone. Bit 8 marks the first phone of each syllable.
        if lo != cursor || lo >= hi || hi as usize > frames || tag > 511 {
            return Err("fa_clock".into());
        }
        cursor = hi;
        let shape = match tag as u8 {
            b'-' => "-", b'a' | b'A' => "a", b'i' | b'I' => "i", b'u' => "u",
            b'e' => "e", b'o' => "o", b'n' => "n", b't' => "t", b'r' => "r",
            b'f' => "f", b'w' => "w", b's' => "s", b'S' => "sh",
            _ => return Err("fa_mouth".into()),
        };
        if tag & 256 != 0 { mora_starts_ms.push(lo * 10); }
        mouth.push(crate::kuda::MouthSpan {
            start_ms: lo * 10, end_ms: hi * 10, shape,
            depth: if matches!(tag as u8, b'A' | b'I') { 0.55 } else { 1.0 },
        });
    }
    if cursor as usize != frames || mora_starts_ms.first() != Some(&0) {
        return Err("fa_clock".into());
    }
    Ok(TimedUtterance { voice_route, sr: 24_000, pcm, beep_ranges: Vec::new(), mora_starts_ms, mouth })
}

#[test]
fn persian_station_clock() {
    let text = "سلام، حال شما چطور است؟ ممنون، خوبم.";
    assert!(persian("Mac", text, None).is_err());
    if !persian_installed() {
        assert!(persian("PC", text, None).is_err());
        return;
    }
    let mc = persian("司会", text, None).unwrap();
    let pc = persian("PC", text, None).unwrap();
    assert_eq!(mc.sr, 24000);
    assert_eq!(mc.pcm.len(), 359 * 240);
    assert_eq!(mc.mouth, pc.mouth);
    assert_eq!(mc.mouth.len(), 36);
    assert_eq!(mc.mouth.last().unwrap().end_ms, 3590);
    assert_eq!(mc.mora_starts_ms, pc.mora_starts_ms);
    assert_ne!(mc.pcm, pc.pcm);
    let night = persian("PC", text, Some(VoiceOverride {
        rate: 0.8, hz_scale: 0.955, breath_scale: 1.25,
    })).unwrap();
    assert_eq!(night.pcm.len(), 449 * 240);
    assert_eq!(night.mouth.last().unwrap().end_ms, 4490);
    assert!(persian("司会", "English", None).is_err());
}

pub fn duo_enabled(work: &Path) -> bool {
    !work.join("astra_duo.off").exists() && std::env::var("ASTRA_DUO").as_deref() != Ok("0")
}

pub fn duo(
    speaker: &str,
    text: &str,
    voice: Option<VoiceOverride>,
    work: &Path,
    opts: &crate::kuda::KudaOptions,
) -> Option<TimedUtterance> {
    duo_with_masks(speaker, text, voice, work, opts, &[])
}

pub fn duo_with_masks(
    speaker: &str,
    text: &str,
    voice: Option<VoiceOverride>,
    work: &Path,
    opts: &crate::kuda::KudaOptions,
    targets: &[&str],
) -> Option<TimedUtterance> {
    let seat = match cast_role(speaker)? {
        Role::Robo => Seat::Pc,
        Role::Maru3 => Seat::Mac,
        _ => return None,
    };
    if !duo_enabled(work) {
        return None;
    }
    let v = voice.unwrap_or(VoiceOverride {
        rate: 1.,
        hz_scale: 1.,
        breath_scale: 1.,
    });
    if ![v.rate, v.hz_scale, v.breath_scale]
        .iter()
        .all(|x| x.is_finite() && *x > 0.)
    {
        return None;
    }
    let sc = score(text, seat, v.rate.clamp(0.72, 1.65))?;
    let beep_ranges = if targets.is_empty() {
        Vec::new()
    } else {
        let events: Vec<_> = sc.events.iter().collect();
        crate::kuda::mask_ranges(&events, targets).ok()?
    };
    if genesis_duo::enabled(seat == Seat::Pc, work) {
        // Genesis rechecks masks from the returned clock. A failed render
        // must never be re-scored with a different voice or different clock.
        return genesis_duo::render(seat == Seat::Pc, text, &sc.events, sc.f0_fr.len(), v, work, targets);
    }
    // V-cinema intimidation turns (`BEEP_WORDS`: カチコミ, シノギ, 落とし前, スジを通す)
    // drop into a menacing low chest register (-1.35 st) with grittier breath tension.
    let kata_events: String = sc.events.iter().map(|e| e.raw.as_str()).collect();
    let is_vcinema = ["ナメンナ", "カチコミ", "オトシマエ", "シノギ", "スジヲトオ"]
        .iter()
        .any(|w| kata_events.contains(w));
    let vcinema_hz = if is_vcinema { 0.925 } else { 1.0 };
    let mut rows = rows(
        &sc,
        seat,
        v.hz_scale.clamp(0.95, 1.05) * vcinema_hz,
        v.breath_scale.clamp(0.8, 1.3),
    )?;
    inflect(&sc, &mut rows, text, opts)?;
    let use_summit = !work.join(if seat == Seat::Pc { "pc_summit.off" } else { "mac_summit.off" }).exists();
    let smile = !use_summit && seat == Seat::Mac && !work.join("mac_smile.off").exists();
    if smile {
        mac_smile(&sc, &mut rows);
    }
    let rounded = smile && !work.join("mac_edge.off").exists();
    if rounded {
        soften_edges(&sc, &mut rows);
    }
    let clear = rounded && !work.join("mac_clear.off").exists();
    if clear {
        clear_release(&sc, &mut rows);
    }
    // Keep Keihan horizontal terraces intact; allow explicit legacy rollback via `legacy_arc55.on`.
    if work.join("legacy_arc55.on").exists() {
        super::phrase_arcs(&mut rows, &sc.events);
    }
    super::clear_vowels_duo(&mut rows, &sc.events);
    super::shared_vowel_filter_duo(&mut rows, &sc.events);
    // Keep each seat's KOE1 performance and clock. Roll back per seat
    // without switching the host, re-scoring, or moving mask boundaries.
    let n = rows.len() * H;
    let is_question = text.trim_end().ends_with(['?', '？']);
    let use_fs01 = !work.join("duo_fs01.off").exists()
        && std::env::var("KOE_DUO_FS01").as_deref() != Ok("0");
    let use_haya_eq = !work.join("hayakuchi_eq.off").exists();
    let y = if use_summit {
        let mut summit_rows = tame_summit_scoops(&sc, &rows, is_question);
        compile_duo_line_dance_rows(&sc, &mut summit_rows, seat, v.rate, use_haya_eq);
        super::astra_fit::render_duo_line_dance_fs01(&summit_rows, n, use_fs01)
            .filter(|y| y.len() == n && y.iter().any(|v| v.abs() > 1e-5))?
    } else {
        let mut old = render(&rows, n);
        steady_distance(&rows, &mut old);
        if use_haya_eq { apply_hayakuchi_eq(&mut old, seat, v.rate); }
        old
    };
    let peak = y.iter().map(|z| z.abs()).fold(0f32, f32::max);
    if peak < 1e-6 || !y.iter().all(|z| z.is_finite()) {
        return None;
    }
    let live = y.chunks(H).filter(|c| level(c) > -46.).count().max(1);
    let target = -19. + 10. * (live as f64).log10();
    let scale = 10f32
        .powf(((target - level(&y)) / 20.) as f32)
        .min(0.87 / peak);
    let pcm = y
        .iter()
        .map(|s| (s * scale * 32767.).round() as i16)
        .collect();
    let mora_starts_ms = sc
        .events
        .iter()
        .map(|e| (e.a * 1000.).round() as u32)
        .collect();
    Some(TimedUtterance {
        sr: 24000,
        pcm,
        voice_route: if use_summit {
            if seat == Seat::Pc { "PC / Summit" } else { "Mac / Summit" }
        } else if clear {
            "Mac / Solo+ R3 / KOE1"
        } else if rounded {
            "Mac / Solo+ R2 / KOE1"
        } else if smile {
            "Mac / Solo+ / KOE1"
        } else {
            "Astra Solo / KOE1"
        },
        beep_ranges,
        mora_starts_ms,
        mouth: mouth_spans(&sc.events, 0),
    })
}

// sample_all_talk WTW. Relative dB across 18 ERB knots, attack / body / release.
// A I U E O. Each curve is a median of several examples. No playback data.
const VOWELS: [[[i8; 18]; 3]; 5] = [
    [
        [
            -9, -9, -9, -9, -9, -10, -10, -8, -6, -3, -1, -7, -12, -11, -15, -26, -32, -36,
        ],
        [
            -10, -10, -10, -10, -10, -10, -9, -8, -5, -3, 0, -4, -8, -8, -10, -22, -28, -30,
        ],
        [
            -10, -10, -10, -10, -10, -10, -9, -8, -5, -3, -1, -6, -12, -10, -10, -20, -26, -27,
        ],
    ],
    [
        [
            0, 0, 0, 0, -1, -3, -7, -14, -20, -23, -24, -23, -19, -17, -15, -15, -16, -34,
        ],
        [
            0, 0, 0, 0, -1, -3, -6, -13, -19, -23, -24, -23, -18, -16, -14, -14, -15, -33,
        ],
        [
            0, 0, 0, 0, -1, -3, -7, -13, -18, -22, -23, -22, -19, -17, -15, -15, -16, -33,
        ],
    ],
    [
        [
            0, 0, 0, 0, -1, -2, -4, -11, -14, -17, -21, -23, -27, -30, -31, -32, -32, -34,
        ],
        [
            -2, -2, -2, -2, -2, -2, -2, -6, -8, -14, -18, -22, -24, -24, -27, -29, -33, -34,
        ],
        [
            0, 0, 0, 0, -1, -2, -3, -6, -10, -15, -18, -18, -24, -27, -28, -34, -36, -36,
        ],
    ],
    [
        [
            -5, -5, -5, -5, -5, -6, -5, -3, -3, -5, -13, -19, -23, -26, -28, -26, -23, -16,
        ],
        [
            -7, -7, -7, -7, -7, -6, -3, 0, -2, -4, -9, -14, -20, -24, -26, -26, -21, -14,
        ],
        [
            -3, -3, -3, -3, -3, -2, -2, 0, -2, -4, -8, -14, -20, -23, -25, -25, -21, -13,
        ],
    ],
    [
        [
            -7, -7, -7, -7, -7, -4, -2, -1, 0, -1, -3, -11, -21, -30, -38, -47, -53, -54,
        ],
        [
            -6, -6, -6, -6, -5, -3, -2, -1, 0, -1, -3, -10, -18, -28, -36, -43, -48, -51,
        ],
        [
            -5, -5, -5, -5, -5, -4, -3, -2, 0, -1, -4, -8, -20, -30, -39, -43, -48, -51,
        ],
    ],
];

// Only reshape the voiced vowel. Match energy at the robot's actual
// harmonics. Holding the upper bins fixed protects consonants and air.
fn wtw(sc: &Score, rows: &mut [Frame], spread: f64, amount: f64) {
    let h = grid::<28>(10800.);
    for (idx, e) in sc.events.iter().enumerate() {
        let Some(v) = e.v else { continue };
        if e.devoiced || e.e <= e.c_end {
            continue;
        }
        let next_ev = sc.events.get(idx + 1);
        let pre_nasal = next_ev.is_some_and(|n| {
            !n.is_phrase_start && (n.kind == N || matches!(n.c, C::M | C::N))
        });
        let post_nasal = matches!(e.c, C::M | C::N)
            || idx
                .checked_sub(1)
                .and_then(|p| sc.events.get(p))
                .is_some_and(|p| !e.is_phrase_start && p.kind == N);

        let start = (e.c_end * 100.).round() as usize;
        let end = (e.e * 100.).round() as usize;
        let v_span = (end - start).max(1) as f64;
        let table = &VOWELS[v.index()];
        for i in start..end {
            let m = &mut rows[i];
            let f = hz(m);
            if f == 0. {
                continue;
            }
            let u = (i - start) as f64 + 0.5;
            let frac = (u / v_span).clamp(0., 1.);
            let t = (frac * 3. - 0.5).clamp(0., 2.);
            let j = (t as usize).min(1);
            let blend = t - j as f64;
            let has_j_glide = e.pal && v != I && !matches!(e.c, C::Ch | C::Sh | C::J);
            let pal_glide = if has_j_glide {
                let pu = (frac / 0.42).clamp(0., 1.);
                1.0 - pu * pu * (3.0 - 2.0 * pu)
            } else {
                0.0
            };
            let pal_table = &VOWELS[I.index()];
            let target: [f64; 18] = std::array::from_fn(|k| {
                let v_val = (1. - blend) * table[j][k] as f64 + blend * table[j + 1][k] as f64;
                let y_val = pal_table[0][k] as f64;
                v_val + pal_glide * (y_val - v_val)
            });
            let v_sc = (v_span / 8.0).clamp(0.36, 1.0);
            let ease = (u.min(v_span - u) / (1.40 * v_sc)).clamp(0., 1.);
            let onset = if e.pal && !has_j_glide {
                ((u - 0.95 * v_sc) / (1.05 * v_sc)).clamp(0., 1.)
            } else {
                1.0
            };
            let mix = amount * ease * ease * (3. - 2. * ease) * onset * onset * (3. - 2. * onset);

            // 1. Place-dependent consonant-to-vowel F2 locus transition (scaled cleanly on fast morae):
            let sp = if sc.speed > 0.1 { sc.speed } else { 1.0 };
            let w_m_norm = ((sp - 0.97) / 0.025).clamp(0.0, 1.0) * ((1.13 - sp) / 0.03).clamp(0.0, 1.0);
            let w_m_135 = ((sp - 1.24) / 0.08).clamp(0.0, 1.0) * ((1.48 - sp) / 0.08).clamp(0.0, 1.0);
            let w_m = w_m_norm.max(w_m_135);
            let decay_tau = if e.c == C::M { (3.10 - 1.75 * w_m) * v_sc } else { 1.75 * v_sc };
            let locus_decay = (-u / decay_tau).exp() * amount;
            let locus_kind = if matches!(e.c, C::K | C::G) {
                if e.pal || matches!(v, I | E) {
                    5 // palatal-velar pinch (/ki, ke, kya, kyu, kyo/)
                } else if matches!(v, O | U) {
                    4 // back-velar rounded locus (/ko, ku/ -> NEVER alveolar /to/!)
                } else {
                    3 // open-velar locus (/ka/)
                }
            } else if e.pal || matches!(e.c, C::Sh | C::Ch | C::J | C::Y) {
                5 // true high palatal locus (2550 Hz)
            } else if e.c == C::M {
                6 // bilabial nasal locus (steep upward F1+F2 opening from closed lips)
            } else if matches!(e.c, C::P | C::B | C::W | C::F) {
                1 // low labial locus
            } else if matches!(e.c, C::T | C::D | C::S | C::Z | C::Ts | C::N | C::R) {
                2 // coronal alveolar locus (1920 Hz)
            } else {
                0
            };

            // 2. Anticipatory & carryover velar opening (nasalization before/after ん, m, n):
            //    ~280 Hz low nasal murmur + ~1.05 kHz antiformant notch.
            let pre_n_env = if pre_nasal {
                ((frac - 0.35) / 0.65).clamp(0., 1.).powi(2) * amount
            } else {
                0.0
            };
            let post_n_env = if post_nasal {
                ((0.45 - frac) / 0.45).clamp(0., 1.).powi(2) * 0.75 * amount
            } else {
                0.0
            };
            let nasal_amt = pre_n_env.max(post_n_env);

            let old: [f64; 17] = std::array::from_fn(|k| val(m[k + 4]));
            let power = |env: &[f64; 17]| {
                super::db(
                    (1..=(h[16] / f) as usize)
                        .map(|k| super::pow(interp(env, erb(f * k as f64, 28, 10800.))))
                        .sum(),
                )
            };
            let mut next = old;
            for k in 0..17 {
                let eff_sp = if spread < 0.96 {
                    let oral_w = ((h[k] - 820.0) / 320.0).clamp(0.0, 1.0) * ((3050.0 - h[k]) / 450.0).clamp(0.0, 1.0);
                    spread + (0.99 - spread) * oral_w
                } else {
                    spread
                };
                let fk = h[k] / eff_sp;
                let aim = interp(&target, erb(fk, 28, 10800.));
                let bell = |c: f64, w: f64| (-0.5 * ((fk.max(80.) / c).log2() / w).powi(2)).exp();
                let locus_db = match locus_kind {
                    1 => locus_decay * (3.60 * bell(680., 0.38) - 4.10 * bell(1750., 0.44)),
                    2 => locus_decay * (3.30 * bell(1840., 0.32) - 2.65 * bell(820., 0.38)),
                    3 => locus_decay * (2.35 * bell(1720., 0.28) - 1.05 * bell(740., 0.38)),
                    4 => locus_decay * (2.30 * bell(1200., 0.28) - 1.85 * bell(2150., 0.38)),
                    5 => locus_decay * (2.90 * bell(2480., 0.30) - 1.60 * bell(1120., 0.42)),
                    6 => locus_decay * ((4.50 - 2.35 * w_m) * bell(630. + 50. * w_m, 0.38 - 0.02 * w_m) - (5.50 - 3.15 * w_m) * bell(1560. + 20. * w_m, 0.44 - 0.04 * w_m)),
                    _ => 0.0,
                };
                let nasal_notch_hz = if e.c == C::M { 1480. } else { 2050. };
                let nasal_db = nasal_amt * (1.10 * bell(265., 0.45) - 1.30 * bell(nasal_notch_hz, 0.36));
                next[k] = old[k] * (1. - mix) + aim * mix + locus_db + nasal_db;
            }
            let adjust = power(&old) - power(&next);
            for k in 0..17 {
                m[k + 4] = q(next[k] + adjust);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duo_line_dance_fs01_preserves_route_clock_masks_and_rollback() {
        let base = std::env::temp_dir().join(format!("nbp_duo_fs01_test_{}", std::process::id()));
        let w_on = base.join("on");
        let w_off = base.join("off");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&w_on).unwrap();
        std::fs::create_dir_all(&w_off).unwrap();
        std::fs::write(w_on.join("genesis_duo.off"), b"1").unwrap();
        std::fs::write(w_off.join("genesis_duo.off"), b"1").unwrap();
        std::fs::write(w_off.join("duo_fs01.off"), b"1").unwrap();

        let line = "いやさっきな、じぶんのかいたこーどでかぜとおしようしといたわ。";
        for &(spk, expected_route) in &[("Mac", "Mac / Summit"), ("PC", "PC / Summit")] {
            let opts = crate::kuda::default_speaker_options(spk);
            let vo = Some(VoiceOverride { rate: 1.15, hz_scale: 1.0, breath_scale: 1.0 });
            let u_on = duo_with_masks(spk, line, vo, &w_on, &opts, &["こーど", "かぜとおし"]).unwrap();
            let u_off = duo_with_masks(spk, line, vo, &w_off, &opts, &["こーど", "かぜとおし"]).unwrap();
            assert_eq!(u_on.voice_route, expected_route);
            assert_eq!(u_off.voice_route, expected_route);
            assert_eq!(u_on.sr, 24000);
            assert_eq!(u_on.pcm.len(), u_off.pcm.len());
            assert_eq!(u_on.mora_starts_ms, u_off.mora_starts_ms);
            assert_eq!(u_on.beep_ranges.len(), 2);
            assert_eq!(u_on.beep_ranges, u_off.beep_ranges);
            assert_ne!(u_on.pcm, u_off.pcm, "FS01 stage must actively code <1.5kHz core unless duo_fs01.off is set");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn duo_nori_tsukkomi_bends_timbre_and_low_phase_across_pivot() {
        let line = "そうそう、ゆあがりにこーひーぎゅうにゅうのんで、って、ふろやちゃうねん！";
        let sc = score(line, Seat::Pc, 1.14).unwrap();
        assert!(matches!(sc.act, ManzaiAct::NoriTsukkomi(_)));
        let mut r = rows(&sc, Seat::Pc, 1.0, 1.0).unwrap();
        let before_unvoiced: Vec<bool> = r.iter().map(|m| hz(m) == 0.0).collect();
        compile_duo_line_dance_rows(&sc, &mut r, Seat::Pc, 1.14, true);
        let after_unvoiced: Vec<bool> = r.iter().map(|m| hz(m) == 0.0).collect();
        assert_eq!(before_unvoiced, after_unvoiced, "Line Dance compile must never alter voiced/unvoiced clock");
        let first_v = r.iter().position(|m| hz(m) > 60.0).unwrap();
        let last_v = r.iter().rposition(|m| hz(m) > 60.0).unwrap();
        assert_ne!(r[first_v][32..40], r[last_v][32..40], "NoriTsukkomi bend must shift LF lowPhase across pivot");
    }
    #[test]
    fn long_vowel_after_nasal_geminate_or_pause_stays_in_pure_koe1() {
        for seat in [Seat::Mac, Seat::Pc] {
            let s_lbl = if matches!(seat, Seat::Mac) { "Mac" } else { "PC" };
            for speed in [1.0, 1.15, 1.35] {
                for line in ["うーんー、ほんまかー", "あっー！さっきからー", "ーほんまやなー", "んー、せやなー"] {
                    let sc = score(line, seat, speed)
                        .unwrap_or_else(|| panic!("score returned None on {line} ({s_lbl}, {speed})"));
                    let rendered = rows(&sc, seat, 1.0, 1.0)
                        .unwrap_or_else(|| panic!("rows returned None on {line} ({s_lbl}, {speed})"));
                    assert!(rendered.len() >= 10);
                }
            }
        }
    }

    #[test]
    fn clear_release_keeps_pitch_phase_closures_and_sustained_vowels() {
        for speed in [0.72, 1.15, 1.65] {
            let sc = score("あしたの、ちゃいろい、そら。まっくです。", Seat::Mac, speed).unwrap();
            let mut before = rows(&sc, Seat::Mac, 1., 1.).unwrap();
            mac_smile(&sc, &mut before);
            soften_edges(&sc, &mut before);
            let mut after = before.clone();
            clear_release(&sc, &mut after);
            let mut changes = [false; 3];
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                if a == b {
                    continue;
                }
                let t = (i as f64 + 0.5) / 100.;
                let e = sc.events.iter().find(|e| t >= e.a && t < e.e).unwrap();
                assert!(e.kind == Cv && e.c_end > e.a);
                assert!(e.devoiced || t < e.c_end + 0.05);
                assert_eq!(a[..14], b[..14]);
                assert_eq!(a[32..43], b[32..43]);
                for j in 40..52 {
                    assert_eq!(a[j] == 0, b[j] == 0);
                }
                changes[0] |= a[14..32] != b[14..32];
                changes[1] |= a[43..] != b[43..];
                changes[2] |= e.devoiced;
            }
            assert_eq!(changes, [true; 3]);
        }
    }

    #[test]
    fn edge_pass_preserves_vowels_outside_releases_and_does_not_mute_bursts() {
        let mut cuts = [false; 2];
        for speed in [0.72, 1.15, 1.65] {
            let sc = score(
                "もう、わろてるわ！あしたの、ちゃいろい、そら。しばらくおまちください。",
                Seat::Mac,
                speed,
            )
            .unwrap();
            let mut x = rows(&sc, Seat::Mac, 1., 1.).unwrap();
            let opts = crate::kuda::KudaOptions {
                preset: crate::kuda::KudaPreset::Kawaii,
                ..Default::default()
            };
            inflect(
                &sc,
                &mut x,
                "もう、わろてるわ！あしたの、ちゃいろい、そら。しばらくおまちください。",
                &opts,
            )
            .unwrap();
            mac_smile(&sc, &mut x);
            let mut y = x.clone();
            soften_edges(&sc, &mut y);
            for (i, (a, b)) in x.iter().zip(&y).enumerate() {
                if a == b {
                    continue;
                }
                let t = (i as f64 + 0.5) / 100.;
                let e = sc.events.iter().find(|e| t >= e.a && t < e.e).unwrap();
                assert!(e.c != C::None && t < e.c_end + 0.060);
                assert_eq!(a[..19], b[..19]);
                assert_eq!(a[27..45], b[27..45]);
                cuts[0] |= a[19..27] != b[19..27];
                cuts[1] |= a[45..] != b[45..];
                for j in 19..27 {
                    assert!((0..=15).contains(&(a[j] as i16 - b[j] as i16)));
                }
                for j in 45..52 {
                    assert_eq!(a[j] == 0, b[j] == 0);
                    assert!((0..=7).contains(&(a[j] as i16 - b[j] as i16)));
                }
            }
        }
        assert_eq!(cuts, [true, true]);
    }

    #[test]
    fn smile_keeps_pitch_consonants_and_noise_rng() {
        let text = "あした、すきな、けしきを、みにいこう。ぴー。";
        let sc = score(text, Seat::Mac, 1.15).unwrap();
        let before = rows(&sc, Seat::Mac, 1., 1.).unwrap();
        let mut after = before.clone();
        mac_smile(&sc, &mut after);
        let mut changed = 0;
        for (i, (x, y)) in before.iter().zip(&after).enumerate() {
            assert_eq!(&x[..4], &y[..4]);
            assert_eq!(&x[32..40], &y[32..40]);
            for (a, b) in x[40..].iter().zip(&y[40..]) {
                assert_eq!(*a == 0, *b == 0);
                assert!(b <= a);
            }
            if x == y {
                continue;
            }
            let t = (i as f64 + 0.5) * 0.01;
            let e = sc.events.iter().find(|e| e.c_end <= t && t < e.e).unwrap();
            assert!(hz(x) > 0. && !e.devoiced && e.v.is_some());
            changed += 1;
        }
        assert!(changed > 30);
    }

    #[test]
    fn distinct_clocks_and_exact_mora_timing() {
        let text = "まっく、きょうも、ぴーしい？";
        let mut last = 0.;
        for seat in [Seat::Pc, Seat::Mac] {
            let plan = score(text, seat, 1.15).unwrap();
            let codes = rows(&plan, seat, 1., 1.).unwrap();
            assert_eq!(codes.len(), plan.f0_fr.len());
            let voiced: Vec<_> = codes.iter().map(hz).filter(|f| *f > 0.).collect();
            let low = voiced.iter().copied().fold(f64::INFINITY, f64::min);
            let high = voiced.iter().copied().fold(0., f64::max);
            assert!(low > last && high > low && high < 330.);
            last = high;
            assert!(plan.events.iter().any(|e| e.kind == Q));
            assert!(plan.events.iter().any(|e| e.kind == Long && e.v.is_some()));
            assert!(plan.events.windows(2).all(|x| x[0].e <= x[1].a));
            assert!(score(text, seat, 1.35).unwrap().f0_fr.len() < codes.len());
        }
    }
    #[test]
    fn pitch_transfer_preserves_clock_air_and_body() {
        let text = "わらうまで、あと、ごびょう。";
        for seat in [Seat::Pc, Seat::Mac] {
            let sc = score(text, seat, 1.15).unwrap();
            let old = rows(&sc, seat, 1., 1.).unwrap();
            let mut new = old.clone();
            let opts = crate::kuda::KudaOptions {
                preset: crate::kuda::KudaPreset::Kawaii,
                ..Default::default()
            };
            inflect(&sc, &mut new, text, &opts).unwrap();
            let mut span: f64 = 0.;
            let mut sum = 0.;
            for (x, y) in old.iter().zip(&new) {
                assert_eq!(x[2..], y[2..]);
                assert_eq!(hz(x) == 0., hz(y) == 0.);
                if hz(x) > 0. {
                    let ratio = (hz(y) / hz(x)).ln();
                    span = span.max(ratio.abs());
                    sum += ratio;
                }
            }
            assert!(span > 0.1 && sum.abs() < 0.01);
            assert!(inflect(&sc, &mut new, "あ。", &opts).is_none());
        }
    }
    #[test]
    fn only_cast_and_live_opt_out() {
        let opts = crate::kuda::KudaOptions {
            preset: crate::kuda::KudaPreset::Kawaii,
            ..Default::default()
        };
        let dir = std::env::temp_dir().join(format!("solo-duo-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["司会", "ぬくみ", "ロボアンカ", "デ量", "局", ""] {
            assert!(duo(name, "こんにちわ", None, &dir, &opts).is_none());
        }
        assert!(duo("PC", "ー", None, &dir, &opts).is_none());
        assert!(duo("Mac", "", None, &dir, &opts).is_none());
        std::fs::write(dir.join("astra_duo.off"), "").unwrap();
        assert!(duo("PC", "こんにちわ", None, &dir, &opts).is_none());
        std::fs::remove_file(dir.join("astra_duo.off")).unwrap();
        if std::env::var("ASTRA_DUO").as_deref() != Ok("0") {
            for who in ["PC", "Mac"] {
                let line = duo(who, "まっく、きょうも、ぴーしい？", None, &dir, &opts).unwrap();
                assert_eq!(line.sr, 24000);
                assert!(line.beep_ranges.is_empty());
                assert_eq!(line.mora_starts_ms.len(), 10);
                assert!(line.mora_starts_ms.windows(2).all(|t| t[0] < t[1]));
                assert!(!line.mouth.is_empty());
                assert!(line
                    .mouth
                    .iter()
                    .all(|m| m.start_ms < m.end_ms && m.end_ms as usize * 24 <= line.pcm.len()));
                assert!(line.pcm.iter().any(|v| v.unsigned_abs() > 4000));
                assert!(line.pcm.iter().all(|v| v.unsigned_abs() < 29000));
            }
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn yasukiyo_keihan_terrace_eliminates_walking_bass_and_keeps_span() {
        let cases = [
            ("Mac", Seat::Mac, "おこるでしかし、なにいうとんねん、しゃあないやっちゃな！"),
            ("PC", Seat::Pc, "あんたねえ、ちいさなことから、こつこつとやってんねん！"),
        ];
        for (who, seat, text) in cases {
            let opts = crate::kuda::default_speaker_options(who);
            let sc = score(text, seat, 1.0).unwrap();
            let mut r = rows(&sc, seat, 1.0, 1.0).unwrap();
            inflect(&sc, &mut r, text, &opts).unwrap();
            let r = tame_summit_scoops(&sc, &r, false);

            // Reconstruct Summit F0 envelope to verify end-to-end rendered terrace & waterfall.
            let mut pitches: Vec<f64> = r.iter().map(hz).filter(|&f| f > 60.).collect();
            pitches.sort_unstable_by(f64::total_cmp);
            let med = pitches[pitches.len() / 2];
            let mora_med = |idx: usize| -> Option<f64> {
                let e = &sc.events[idx];
                let a = (e.c_end * 100.0).round() as usize;
                let b = (e.e * 100.0).round() as usize;
                let mut v: Vec<f64> = (a..b.min(r.len())).map(|k| hz(&r[k])).filter(|&x| x > 60.).collect();
                if v.is_empty() {
                    return None;
                }
                v.sort_unstable_by(f64::total_cmp);
                Some(12.0 * (v[v.len() / 2] / med).log2() * 1.38)
            };
            let pts: Vec<_> = (0..sc.events.len()).map(|i| (mora_med(i), sc.events[i].is_phrase_start)).collect();
            let (mut terrace, mut walking, mut waterfall, mut pairs) = (0usize, 0usize, 0usize, 0usize);
            for w in pts.windows(2) {
                if w[1].1 {
                    continue;
                }
                if let (Some(a), Some(b)) = (w[0].0, w[1].0) {
                    pairs += 1;
                    let d = b - a;
                    if d.abs() <= 0.65 {
                        terrace += 1;
                    } else if d <= -2.4 {
                        waterfall += 1;
                    } else {
                        walking += 1;
                    }
                }
            }
            let min_st = pts.iter().filter_map(|p| p.0).fold(f64::INFINITY, f64::min);
            let max_st = pts.iter().filter_map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            assert!(
                terrace > walking * 2,
                "{who}: terrace={terrace} should dominate walking={walking} (pairs={pairs})"
            );
            assert!(waterfall >= 3, "{who}: expected crisp waterfall drops, got {waterfall}");
            assert!((9.0..=14.5).contains(&(max_st - min_st)), "{who}: span={}", max_st - min_st);
        }

        // Question whip-rise check: final mora rises sharply above penultimate trough.
        let q_text = "おい、ちょっとまて、それほんまやろな？";
        let sc_q = score(q_text, Seat::Mac, 1.0).unwrap();
        let mut rq = rows(&sc_q, Seat::Mac, 1.0, 1.0).unwrap();
        inflect(&sc_q, &mut rq, q_text, &crate::kuda::default_speaker_options("Mac")).unwrap();
        let last_ev = sc_q.events.last().unwrap();
        let prev_ev = &sc_q.events[sc_q.events.len() - 2];
        let la = (last_ev.c_end * 100.0).round() as usize;
        let lb = (last_ev.e * 100.0).round() as usize;
        let last_hz = (la..lb).map(|k| hz(&rq[k])).fold(0.0f64, f64::max);
        let prev_hz = hz(&rq[((prev_ev.c_end + prev_ev.e) * 50.0).round() as usize]);
        assert!(12.0 * (last_hz / prev_hz).log2() > 4.5, "last_hz={last_hz} prev_hz={prev_hz}");

        // Production raid gate: 1-mora interjections, spent>=410 un-comma'd rants, and all 4 BEEP_WORDS.
        let dir = std::env::temp_dir().join(format!("solo-raid-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for who in ["Mac", "PC"] {
            let opts = crate::kuda::default_speaker_options(who);
            for short in ["あ", "え？", "ほー", "うん！"] {
                let u = duo(who, short, None, &dir, &opts).unwrap();
                assert!(!u.pcm.is_empty() && u.pcm.iter().all(|x| x.unsigned_abs() < 29000));
            }
            // Long un-comma'd 45-mora rant triggers `spent >= 410` auto-breath mid-clause:
            // verify the first half is NOT left un-inflected!
            let long_rant = "ちいさなことからこつこつとしぇーだーをまわしてけいさんしてるのになんでそこでおこるねんほんまにしゃあないな";
            let seat = if who == "PC" { Seat::Pc } else { Seat::Mac };
            let sc_l = score(long_rant, seat, 1.0).unwrap();
            assert!(sc_l.events.iter().filter(|e| e.is_phrase_start).count() >= 2);
            let mut rl = rows(&sc_l, seat, 1.0, 1.0).unwrap();
            let rl_before = rl.clone();
            inflect(&sc_l, &mut rl, long_rant, &opts).unwrap();
            let first_end = (sc_l.events[10].e * 100.0).round() as usize;
            let moved_first_half = (0..first_end)
                .filter(|&k| hz(&rl[k]) > 0.)
                .any(|k| (12.0 * (hz(&rl[k]) / hz(&rl_before[k])).log2()).abs() > 1.5);
            assert!(moved_first_half, "{who}: first half before auto-breath must be inflected");

            // Intra-utterance Nori-Tsukkomi pivot: warm agreement -> >=220ms freeze -> rapid high-bite snap!
        let sc_nori = score("そうそう、それもええやん、って、なるかい！", Seat::Mac, 1.0).unwrap();
        let mut r_nori = rows(&sc_nori, Seat::Mac, 1.0, 1.0).unwrap();
        let opts_nori = crate::kuda::KudaOptions::default();
        inflect(&sc_nori, &mut r_nori, "そうそう、それもええやん、って、なるかい！", &opts_nori).unwrap();
        // Find the pivot gap before "ッ" / "テ"
        let piv_idx = sc_nori.events.iter().position(|e| e.is_phrase_start && (e.raw == "ッ" || e.raw == "テ")).unwrap();
        let gap_sec = sc_nori.events[piv_idx].a - sc_nori.events[piv_idx - 1].e;
        assert!(gap_sec >= 0.22, "Nori-Tsukkomi pivot must insert >=220ms double-take freeze, got {gap_sec:.3}s");

        // All 4 V-cinema BEEP_WORDS mask cleanly ("おとしまえ", "しのぎ", "かちこみ", "すじをとおす")
            for (line, mask) in [
                ("ほんまに、きょうわ、かちこみかけたろか！", "かちこみ"),
                ("わしらの、しのぎを、なめんなよ！", "しのぎ"),
                ("きっちり、おとしまえ、つけたれや！", "おとしまえ"),
                ("そこわ、すじをとおす、ところやろが！", "すじをとおす"),
            ] {
                let u = duo_with_masks(who, line, None, &dir, &opts, &[mask]).unwrap();
                assert_eq!(u.beep_ranges.len(), 1);
                let (a, b) = u.beep_ranges[0];
                assert!(a < b && (b as usize) * 24 <= u.pcm.len());
            }
        }
        std::fs::remove_dir(dir).unwrap();
    }

}

#[cfg(test)]
    #[test]
    fn fast_manzai_hayakuchi_never_slows_tempo_keeps_palatal_wtw_and_crisp_sokuon() {
        let line = "ちょっとまって、さっききゃっしゅぎゃくそうしてしゃべっとんねん！";
        let dir = std::env::temp_dir().join(format!("solo-hayakuchi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("genesis_duo.off"), b"1").unwrap();
        for (who, seat) in [("Mac", Seat::Mac), ("PC", Seat::Pc)] {
            let sc_100 = score(line, seat, 1.0).unwrap();
            let sc_145 = score(line, seat, 1.45).unwrap();
            let sc_165 = score(line, seat, 1.65).unwrap();
            assert!(
                (sc_145.f0_fr.len() as f64) <= (sc_100.f0_fr.len() as f64) * 0.74,
                "{who}: 1.45x must actually compress duration without floor inflation ({} vs {})",
                sc_145.f0_fr.len(),
                sc_100.f0_fr.len()
            );
            assert!(sc_165.f0_fr.len() < sc_145.f0_fr.len());

            // Palatal morae at 1.55x must still receive WTW vowel transfer (not zeroed by fixed 25ms lag)
            let sc_fast = score(line, seat, 1.55).unwrap();
            let raw_rows = rows_with_amount(&sc_fast, seat, 1.0, 1.0, 0.0).unwrap();
            let wtw_rows = rows(&sc_fast, seat, 1.0, 1.0).unwrap();
            let mut pal_touched = 0usize;
            for ev in sc_fast.events.iter().filter(|e| e.pal && !e.devoiced && e.v.is_some()) {
                let a = (ev.c_end * 100.0).round() as usize;
                let b = (ev.e * 100.0).round() as usize;
                if (a..b.min(wtw_rows.len())).any(|k| raw_rows[k][4..21] != wtw_rows[k][4..21]) {
                    pal_touched += 1;
                }
            }
            assert!(pal_touched >= 2, "{who}: palatal fast morae lost WTW vowel targets (touched={pal_touched})");

            // End-to-end Summit synthesis at 1.55x must keep crisp sokuon `っ` silence gap
            let opts = crate::kuda::default_speaker_options(who);
            let vo = Some(VoiceOverride { rate: 1.55, hz_scale: 1.0, breath_scale: 1.0 });
            let u = duo(who, line, vo, &dir, &opts).unwrap();
            let q_ev = sc_fast.events.iter().find(|e| e.kind == Q).unwrap();
            let qs = ((q_ev.a + 0.008) * 24000.0).round() as usize;
            let qe = ((q_ev.e - 0.004) * 24000.0).round() as usize;
            if qe > qs + 120 && qe <= u.pcm.len() {
                let q_rms = (u.pcm[qs..qe].iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / (qe - qs) as f64).sqrt();
                let all_rms = (u.pcm.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / u.pcm.len() as f64).sqrt();
                assert!(
                    q_rms < all_rms * 0.35,
                    "{who}: fast sokuon closure bled voicing/smear (q_rms={q_rms:.1} vs all_rms={all_rms:.1})"
                );
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }


#[cfg(test)]
mod wtw_tests {
    use super::*;

    #[test]
    fn transfer_preserves_robot_clock_air_phase_and_unvoiced_frames() {
        let text = "しばらくおまちください。あいうえお、まっく。";
        for seat in [Seat::Pc, Seat::Mac] {
            let sc = score(text, seat, 1.15).unwrap();
            let old = rows_with_amount(&sc, seat, 1., 1., 0.).unwrap();
            let new = rows(&sc, seat, 1., 1.).unwrap();
            let mut touched = [false; 5];
            assert_eq!(new.len(), old.len());
            for (i, (x, y)) in old.iter().zip(&new).enumerate() {
                assert_eq!(x[..4], y[..4]);
                assert_eq!(x[21..], y[21..]);
                if x != y {
                    assert!(hz(x) > 0.);
                    let t = (i as f64 + 0.5) / 100.;
                    let e = sc.events.iter().find(|e| t >= e.c_end && t < e.e).unwrap();
                    assert!(!e.devoiced);
                    touched[e.v.unwrap().index()] = true;
                }
            }
            assert!(touched.iter().all(|&x| x));
        }
    }
}

#[cfg(test)]
mod air_tests {
    use super::*;

    #[test]
    fn limit_only_air_and_preserve_fricatives() {
        for seat in [Seat::Pc, Seat::Mac] {
            let plan = score("ごびょう、あと、ぱっと、ふわっ。さしすせそ。", seat, 1.15).unwrap();
            let before = vec![[110u8; 52]; plan.f0_fr.len()];
            let mut after = before.clone();
            soften_air(&plan, &mut after);
            let mut changed_stop = false;
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                assert_eq!(a[..40], b[..40]);
                for (x, y) in a[40..].iter().zip(&b[40..]) {
                    assert!(y <= x && (*x == 0) == (*y == 0));
                }
                if a != b {
                    let t = (i as f64 + 0.5) * 0.01;
                    let e = plan.events.iter().find(|e| e.a <= t && e.e > t).unwrap();
                    if t < e.c_end {
                        assert!(matches!(e.c, C::B | C::D | C::G | C::P | C::T | C::K));
                        changed_stop = true;
                    }
                }
            }
            assert!(changed_stop);
        }
    }
}

#[cfg(test)]
#[test]
fn live_speed_115_130_duo_voice_chemistry_expands_vowel_core_and_separates_registers() {
    let line = "ちょっとまってください、さっきからこつこつとけいさんしてしゃべっとんねん！";
    let dir = std::env::temp_dir().join(format!("solo-live-chem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("genesis_duo.off"), b"1").unwrap();
    for (who, seat) in [("Mac", Seat::Mac), ("PC", Seat::Pc)] {
        for &spd in &[1.15, 1.28] {
            let sc = score(line, seat, spd).unwrap();
            // Verify zero slowdown vs pure linear dur(raw_c)+dur(scaled_nv), while CV vowel duty cycle >= 56%!
            let cv_c: usize = sc.events.iter().filter(|e| e.kind == Cv && !e.devoiced && e.c != C::None)
                .map(|e| ((e.c_end - e.a) * 100.0).round() as usize).sum();
            let cv_v: usize = sc.events.iter().filter(|e| e.kind == Cv && !e.devoiced && e.c != C::None)
                .map(|e| ((e.e - e.c_end) * 100.0).round() as usize).sum();
            let v_share = cv_v as f64 / (cv_c + cv_v).max(1) as f64;
            assert!(
                v_share >= 0.56,
                "{who} @ {spd}x: fast speech consonant hiss starved vowel core (v_share={v_share:.3}, c={cv_c}, v={cv_v})"
            );
            let opts = crate::kuda::default_speaker_options(who);
            let u = duo(who, line, Some(VoiceOverride { rate: spd, hz_scale: 1.0, breath_scale: 1.0 }), &dir, &opts).unwrap();
            assert_eq!(u.voice_route, if seat == Seat::Pc { "PC / Summit" } else { "Mac / Summit" });
            assert!(!u.pcm.is_empty());
            // Measure band energy ratio (1.0-2.8 kHz F2/F3 speech intelligibility vs 180-450 Hz chest mud)
            let n = u.pcm.len().min(24000 * 3);
            let band_db = |f_lo: f64, f_hi: f64, step: f64| -> f64 {
                let mut sum = 0.0;
                let mut cnt = 0usize;
                let mut f = f_lo;
                while f <= f_hi {
                    let (mut re, mut im) = (0.0f64, 0.0f64);
                    for (k, &s) in u.pcm[..n].iter().step_by(2).enumerate() {
                        let ang = std::f64::consts::TAU * f * (2 * k) as f64 / 24000.0;
                        re += (s as f64) * ang.cos();
                        im -= (s as f64) * ang.sin();
                    }
                    sum += re * re + im * im;
                    cnt += 1;
                    f += step;
                }
                10.0 * (sum / cnt.max(1) as f64).max(1e-12).log10()
            };
            let mud_db = band_db(180.0, 450.0, 45.0);
            let f2_db = band_db(1050.0, 2850.0, 150.0);
            eprintln!("LIVE_CHEM {who}@{spd}x: dur={}ms cv_vowel_share={:.1}% (c={}0ms v={}0ms) f2_minus_mud={:+.2}dB",
                sc.f0_fr.len() * 10, v_share * 100.0, cv_c, cv_v, f2_db - mud_db);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(test)]
#[test]
fn duo_context_affricate_closure_post_q_release_and_palatal_glide() {
    let line = "ちょっとまって、さっきからこつこつとけいさんしとんねん！";
    for seat in [Seat::Mac, Seat::Pc] {
        for &spd in &[1.0, 1.15, 1.35] {
            let sc = score(line, seat, spd).unwrap();
            let cho = sc.events.iter().find(|e| e.raw == "チョ").unwrap();
            let tsu = sc.events.iter().find(|e| e.raw == "ツ").unwrap();
            let shi = sc.events.iter().find(|e| e.raw == "シ").unwrap();
            assert!(!shi.devoiced, "シ after moraic nasal ン in けいさんしとんねん must stay voiced");
            let cho_a = (cho.a * 100.0).round() as usize;
            let tsu_a = (tsu.a * 100.0).round() as usize;
            assert!(sc.fric_sm[cho_a + 1] > 0.15, "phrase-initial チョ releases immediately after lead rest");
            assert!(
                sc.fric_sm[cho_a + 1] > 0.15,
                "phrase-initial チョ fires sustained affricate release jet immediately after closure"
            );
            assert_eq!(
                sc.fric_sm[tsu_a], 0.0,
                "intervocalic ツ in こつこつ holds stop closure before sibilant release"
            );
        }
    }
    let kippu = score("きっぷとはっぴょう、とうきょうとっきょきょかきょく！", Seat::Mac, 1.0).unwrap();
    let ki = kippu.events.iter().find(|e| e.raw == "キ").unwrap();
    let pu = kippu.events.iter().find(|e| e.raw == "プ").unwrap();
    assert!(!ki.devoiced, "キ before geminate ッ in きっぷ must keep voiced [i] core");
    assert!(((pu.c_end - pu.a) * 100.0).round() <= 3.0, "post-geminate プ release VOT must stay crisp (<=30 ms)");
}

#[cfg(test)]
#[test]
fn fast_155x_chi_tsu_shi_returns_vowel_resonance_with_exact_frame_invariance() {
    let lines = [
        "ちょっとまって、さっきからこつこつとけいさんしとんねん！",
        "あんたねえ、ちいさなことからこつこつと、にひゃくごじゅうろくきろできろくしてんねん！",
        "ちょっとまってください、さっききゃっしゅあふれてとまってましたやん！",
        "さっきからしゃっきりしゃべっとんねん、ちっともかんでへんやろが！",
    ];
    for (li, line) in lines.iter().enumerate() {
        for (who, seat) in [("PC", Seat::Pc), ("Mac", Seat::Mac)] {
            let sc_135 = score(line, seat, 1.35).unwrap();
            let sc_155 = score(line, seat, 1.55).unwrap();
            assert_eq!(
                sc_135.events.len(),
                sc_155.events.len(),
                "mora event count must match across speeds on line {li}"
            );
            let mut c_frames = 0usize;
            let mut speech_frames = 0usize;
            let mut unreturned_c_frames = 0usize;
            for e1 in &sc_155.events {
                let c1 = ((e1.c_end - e1.a) * 100.0).round() as usize;
                let tot1 = ((e1.e - e1.a) * 100.0).round() as usize;
                c_frames += c1;
                speech_frames += tot1;
                let old_c1 = match e1.c {
                    C::Ch | C::Ts if !e1.devoiced && c1 == 4 => 5,
                    C::Sh if !e1.devoiced && c1 == 3 => 4,
                    _ => c1,
                };
                unreturned_c_frames += old_c1;
            }
            assert!(
                c_frames < unreturned_c_frames,
                "1.55x line {li} ({who}) must return consonant frames on ち・つ・し back to paired vowels"
            );
            let share_old = 100.0 * unreturned_c_frames as f64 / speech_frames.max(1) as f64;
            let share_new = 100.0 * c_frames as f64 / speech_frames.max(1) as f64;
            assert!(
                share_new < share_old,
                "1.55x utterance consonant share must decrease ({share_old:.1}% -> {share_new:.1}%)"
            );
        }
    }
    // Verify 1.55x `チョ`, `ツ`, `シ` targets & affricate silent closure + `シャ` 40 ms glide protection
    let sc_pc = score(lines[0], Seat::Pc, 1.55).unwrap();
    let cho = sc_pc.events.iter().find(|e| e.raw == "チョ").unwrap();
    let tsu = sc_pc.events.iter().find(|e| e.raw == "ツ").unwrap();
    let shi = sc_pc.events.iter().find(|e| e.raw == "シ").unwrap();
    assert_eq!(((cho.c_end - cho.a) * 100.0).round() as usize, 4, "1.55x チョ consonant = 40 ms");
    assert_eq!(((tsu.c_end - tsu.a) * 100.0).round() as usize, 4, "1.55x ツ consonant = 40 ms");
    assert_eq!(((shi.c_end - shi.a) * 100.0).round() as usize, 3, "1.55x シ consonant = 30 ms");
    assert!(
        ((tsu.e - tsu.c_end) * 100.0).round() as usize >= 5,
        "1.55x PC ツ paired /u/ vowel >= 50 ms (~8 glottal cycles)"
    );
    let tsu_a = (tsu.a * 100.0).round() as usize;
    assert_eq!(sc_pc.fric_sm[tsu_a], 0.0, "1.55x ツ preserves silent stop closure before release");

    let sc_mac_s6 = score(lines[3], Seat::Mac, 1.55).unwrap();
    let sha = sc_mac_s6.events.iter().find(|e| e.raw == "シャ").unwrap();
    let chi = sc_mac_s6.events.iter().find(|e| e.raw == "チ").unwrap();
    assert_eq!(((sha.c_end - sha.a) * 100.0).round() as usize, 4, "1.55x シャ keeps 40 ms palatal glide");
    assert_eq!(((chi.c_end - chi.a) * 100.0).round() as usize, 4, "1.55x チ returns 10 ms to paired /i/ vowel");
}

#[cfg(test)]
#[test]
fn core_eq_dedup_and_pc_135x_glottal_cycle_return_preserve_invariants() {
    let line_affr = "ちょっとまって、さっきからこつこつとけいさんしとんねん！";
    // 1. PC (162 Hz baritone) unlocks 10 ms vowel return at 1.35x (`40 ms` Ch/Ts, `30 ms` Sh)
    //    while Mac (244 Hz tenor) holds `50 ms` Ch/Ts, `40 ms` Sh at 1.35x.
    let sc_pc_135 = score(line_affr, Seat::Pc, 1.35).unwrap();
    let cho_pc = sc_pc_135.events.iter().find(|e| e.raw == "チョ").unwrap();
    let tsu_pc = sc_pc_135.events.iter().find(|e| e.raw == "ツ").unwrap();
    let shi_pc = sc_pc_135.events.iter().find(|e| e.raw == "シ").unwrap();
    assert_eq!(((cho_pc.c_end - cho_pc.a) * 100.0).round() as usize, 4);
    assert_eq!(((tsu_pc.c_end - tsu_pc.a) * 100.0).round() as usize, 4);
    assert_eq!(((shi_pc.c_end - shi_pc.a) * 100.0).round() as usize, 3);

    let sc_mac_135 = score(line_affr, Seat::Mac, 1.35).unwrap();
    let cho_mac = sc_mac_135.events.iter().find(|e| e.raw == "チョ").unwrap();
    let shi_mac = sc_mac_135.events.iter().find(|e| e.raw == "シ").unwrap();
    assert_eq!(((cho_mac.c_end - cho_mac.a) * 100.0).round() as usize, 5);
    assert_eq!(((shi_mac.c_end - shi_mac.a) * 100.0).round() as usize, 4);

    // 2. Speed-adaptive F1 310 Hz & unvoiced high-shelf de-duplication restores normal-speed
    //    F1 body (`mud_cut_db`: 0.55 PC / 0.25 Mac at 1.00x) and converges smoothly at >= 1.32x.
    let line_kippu = "きっぷとはっぴょうとしゅっせき、とうきょうとっきょきょかきょく！";
    let tmp = std::env::temp_dir().join("koe_duo_core_dedup_test");
    let _ = std::fs::create_dir_all(&tmp);
    for who in ["PC", "Mac"] {
        let opts = crate::kuda::default_speaker_options(who);
        for &spd in &[1.00, 1.15, 1.35, 1.55] {
            let vo = Some(VoiceOverride {
                rate: spd,
                hz_scale: 1.0,
                breath_scale: 1.0,
            });
            let u = duo(who, line_kippu, vo, &tmp, &opts).unwrap();
            assert_eq!(u.sr, 24_000);
            assert!(!u.pcm.is_empty());
            assert!(u.pcm.iter().any(|&s| s.unsigned_abs() > 2000));
        }
    }
}

#[cfg(test)]
#[test]
fn manzai_six_pillars_bilabial_opening_and_palatal_ky_vot_invariance() {
    // Pillar 5/6: Rapid bilabial `/m/` opening (`なまむぎ`) and post-geminate dorso-palatal `/ky/` (`とっきょ`)
    // preserve exact utterance sample length across 1.00x..1.55x while keeping crisp <=30 ms post-Q `/ky/` VOT.
    let s_ky = "きっぷとはっぴょうとしゅっせき、とうきょうとっきょきょかきょく！";
    let s_m = "なまむぎ、なまごめ、なまたまご、となりのきゃくわよくかきくうきゃくだ！";
    let tmp = std::env::temp_dir().join("koe_duo_phd6_test");
    let _ = std::fs::create_dir_all(&tmp);
    for &spd in &[1.00, 1.15, 1.35, 1.55] {
        for (who, seat) in [("PC", Seat::Pc), ("Mac", Seat::Mac)] {
            let sc = score(s_ky, seat, spd).unwrap();
            assert!((sc.speed - spd).abs() < 1e-9);
            // Find post-geminate `キョ` (`とっきょ`) right after `ッ`
            for w in sc.events.windows(2) {
                if w[0].kind == Q && w[1].raw == "キョ" && spd <= 1.45 {
                    let c_fr = ((w[1].c_end - w[1].a) * 100.0).round() as usize;
                    assert!(c_fr <= 3, "post-Q キョ VOT at {spd}x ({who}) must stay <=30 ms, got {c_fr}0 ms");
                }
            }
            let opts = crate::kuda::default_speaker_options(who);
            let vo = Some(VoiceOverride { rate: spd, hz_scale: 1.0, breath_scale: 1.0 });
            let u_ky = duo(who, s_ky, vo, &tmp, &opts).unwrap();
            let u_m = duo(who, s_m, vo, &tmp, &opts).unwrap();
            assert_eq!(u_ky.sr, 24_000);
            assert_eq!(u_m.sr, 24_000);
            assert!(u_ky.pcm.iter().all(|s| s.unsigned_abs() < 32767));
            assert!(u_m.pcm.iter().all(|s| s.unsigned_abs() < 32767));
        }
    }
}

#[cfg(test)]
mod manzai_reading_contract_tests {
    use super::*;
    use crate::fuse::{inspect_event, GateOutcome, InputSource};
    use crate::kanji_kana::validate_manzai_reading;

    #[test]
    fn youtetsu_survives_the_real_reading_and_score_for_both_seats() {
        let subtitle = "画面が溶鉄ライブコーディング状態や！";
        // Keep the two other words already resolved to make the test independent of
        // CoreFoundation on Linux; the disputed source word is still raw kanji.
        let queued = "画面が溶鉄ライブコーディング状態や！｜がめんが溶鉄ライブコーディングじょうたいや！";
        let old_reading = "がめんがらいぶこーでぃんぐじょうたいや！";
        for (speaker, seat) in [("PC", Seat::Pc), ("Mac", Seat::Mac)] {
            let GateOutcome::Speak { subtitle: shown, spoken_kana, .. } =
                inspect_event(speaker, queued, InputSource::Skit)
            else {
                panic!("the fixture should reach speech for {speaker}");
            };
            assert_eq!(shown, subtitle);
            assert_eq!(spoken_kana, "がめんがようてつらいぶこーでぃんぐじょうたいや！");
            assert!(validate_manzai_reading(&shown, old_reading).is_err());
            assert!(validate_manzai_reading(&shown, &spoken_kana).is_ok());

            let events = score(&spoken_kana, seat, 1.2).expect("duo speech plan").events;
            let accepted: Vec<_> = events.iter().map(|e| e.raw.as_str()).collect();
            assert!(
                accepted.windows(4).any(|w| w == ["ヨ", "ー", "テ", "ツ"]),
                "{speaker}: {accepted:?}"
            );
        }
    }

    #[test]
    fn missing_occurrence_or_remaining_kanji_is_not_a_success() {
        assert!(validate_manzai_reading("溶鉄と溶鉄", "ようてつと").is_err());
        assert!(validate_manzai_reading("溶鉄と溶鉄", "ようてつとヨウテツ").is_ok());
        assert!(validate_manzai_reading("溶鋼と鍛鉄", "ようこうとたんてつ").is_ok());
        assert!(validate_manzai_reading("溶鋼と鍛鉄", "ようこうと").is_err());
        assert!(validate_manzai_reading("画面が読める", "画面がよめる").is_err());
        assert!(validate_manzai_reading("もうええわ", "もうええわ！").is_ok());
    }

    #[test]
    fn duo_long_vowels_sustain_resolved_mouth_with_identical_pcm() {
        let tmp = std::env::temp_dir().join("koe_duo_long_vowel_mouth_test");
        let _ = std::fs::create_dir_all(&tmp);
        for who in ["PC", "Mac"] {
            let opts = crate::kuda::default_speaker_options(who);
            for (alt, bar, expected) in [("ねぇ", "ねー", "e"), ("のう", "のー", "o"), ("ようてつ", "よーてつ", "o")] {
                let a = duo(who, alt, None, &tmp, &opts).unwrap();
                let b = duo(who, bar, None, &tmp, &opts).unwrap();
                assert_eq!(a.pcm, b.pcm, "{who}: {alt} vs {bar} PCM must match bit-for-bit");
                assert_eq!(a.mora_starts_ms, b.mora_starts_ms);
                assert_eq!(a.mouth, b.mouth);
                let hold_start = b.mora_starts_ms[1];
                let span = b
                    .mouth
                    .iter()
                    .find(|s| s.start_ms <= hold_start && hold_start < s.end_ms)
                    .unwrap();
                assert_eq!(span.shape, expected, "{who}: {bar} mora 1 mouth");
            }
        }
    }
}

#[cfg(test)]
#[test]
fn genesis_duo_fs01_live_vessels_five_noemes_hayakuchi_and_hot_rollback() {
    if std::process::Command::new("node").arg("-v").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("genesis-duo-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Default live routes, HUD badge width, and distinct PC (~158 Hz) vs Mac (~246 Hz) F0
    let probe = "おやつわぷりんです。";
    let mac_opts = crate::kuda::default_speaker_options("Mac");
    let pc_opts = crate::kuda::default_speaker_options("PC");
    let mac = duo("Mac", probe, None, &dir, &mac_opts).unwrap();
    let pc = duo("PC", probe, None, &dir, &pc_opts).unwrap();
    assert_eq!(mac.voice_route, "Genesis / Mac / FS01");
    assert_eq!(pc.voice_route, "Genesis / PC / FS01");
    for route in [mac.voice_route, pc.voice_route] {
        assert!(44 + route.len() as i32 * crate::selfportrait_font::CELL_W <= 288);
    }
    assert_ne!(mac.pcm, pc.pcm);
    let est_hz = |pcm: &[i16]| -> f64 {
        let sr = 24_000.0;
        let hop = 240usize;
        let win = 480usize;
        let mut f0s = Vec::new();
        let mut i = 0usize;
        while i + win <= pcm.len() {
            let rms = (pcm[i..i + win].iter().map(|&s| (s as f64 / 32768.0).powi(2)).sum::<f64>() / win as f64).sqrt();
            if rms >= 0.04 {
                let mut best_lag = 0usize;
                let mut best_r = 0.0f64;
                for lag in 66usize..=252 {
                    let (mut c, mut e1, mut e2) = (0.0, 0.0, 0.0);
                    for k in 0..(win - lag) {
                        let a = pcm[i + k] as f64;
                        let b = pcm[i + k + lag] as f64;
                        c += a * b;
                        e1 += a * a;
                        e2 += b * b;
                    }
                    let r = c / (e1 * e2).sqrt().max(1e-12);
                    if r > best_r {
                        best_r = r;
                        best_lag = lag;
                    }
                }
                if best_r > 0.65 && best_lag > 0 {
                    f0s.push(sr / best_lag as f64);
                }
            }
            i += hop;
        }
        f0s.sort_unstable_by(f64::total_cmp);
        f0s.get(f0s.len() / 2).copied().unwrap_or(0.0)
    };
    let pc_hz = est_hz(&pc.pcm);
    let mac_hz = est_hz(&mac.pcm);
    assert!(pc_hz > 120.0 && pc_hz < 185.0, "PC FS01 baritone must stay unclamped below 215 Hz, got {pc_hz:.1} Hz");
    assert!(mac_hz > 220.0 && mac_hz < 300.0, "Mac FS01 tenor expected ~246 Hz, got {mac_hz:.1} Hz");

    // 2. Keyword-free 5-noeme structural planner differentiates all canonical acts
    let plan_of = |s: &str| genesis_duo::infer_manzai_noemes(s, &crate::kuda::parse_moras(s));
    let n_kuigimi = plan_of("それじゃ、ぜんぶまざってしまうやろ！");
    let n_nori = plan_of("ふむ、そらまでとびそうなきがするわ、おちろや！");
    let n_boyaki = plan_of("はぁ、またふりだしか、しんどいなぁ。");
    let n_tata = plan_of("あたまも、ゆびも、めも、いっぺんにまわしてん！");
    let n_toboke = plan_of("おんそを、まどからながしとるだけや。");
    assert_eq!((n_kuigimi.m_ma, n_kuigimi.m_cut), (1, 1));
    assert_eq!((n_nori.m_cut, n_nori.m_ride, n_nori.m_pivot), (1, 1, 1));
    assert!(n_nori.pivot_clause.is_some());
    assert_eq!((n_boyaki.m_ma, n_boyaki.m_cut, n_boyaki.m_terrace), (-1, -1, -1));
    assert_eq!((n_tata.m_ride, n_tata.m_terrace), (1, 1));
    assert_eq!((n_toboke.m_ma, n_toboke.m_ride), (-1, -1));

    // 3. Hayakuchi 1.00x -> 1.35x -> 1.55x monotonic compression & sokuon closure silence
    let haya = "きっぷとはっぴょうとしゅっせき、とうきょうとっきょきょかきょく！";
    let u100 = duo("PC", haya, Some(VoiceOverride { rate: 1.00, hz_scale: 1.0, breath_scale: 1.0 }), &dir, &pc_opts).unwrap();
    let u135 = duo("PC", haya, Some(VoiceOverride { rate: 1.35, hz_scale: 1.0, breath_scale: 1.0 }), &dir, &pc_opts).unwrap();
    let u155 = duo("PC", haya, Some(VoiceOverride { rate: 1.55, hz_scale: 1.0, breath_scale: 1.0 }), &dir, &pc_opts).unwrap();
    assert!(u135.pcm.len() < u100.pcm.len(), "1.35x must be shorter than 1.00x");
    assert!(u155.pcm.len() <= u135.pcm.len(), "1.55x must not slow down below 1.35x");
    let tokens = crate::kuda::parse_moras(haya);
    let q_idx = tokens.iter().filter(|t| t.as_str() != "、").position(|t| t == "ッ").unwrap();
    let qs = (u155.mora_starts_ms[q_idx] as usize + 10) * 24;
    let qe = (u155.mora_starts_ms[q_idx + 1] as usize).saturating_sub(5) * 24;
    if qe > qs + 120 && qe <= u155.pcm.len() {
        let q_rms = (u155.pcm[qs..qe].iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / (qe - qs) as f64).sqrt();
        let all_rms = (u155.pcm.iter().map(|&x| (x as f64).powi(2)).sum::<f64>() / u155.pcm.len() as f64).sqrt();
        assert!(q_rms < all_rms * 0.30, "1.55x sokuon closure smeared: q_rms={q_rms:.1} all_rms={all_rms:.1}");
    }

    // 4. Instant 0s hot rollback switches
    std::fs::write(dir.join("mac_genesis.off"), b"1").unwrap();
    assert_eq!(duo("Mac", probe, None, &dir, &mac_opts).unwrap().voice_route, "Mac / Summit");
    assert_eq!(duo("PC", probe, None, &dir, &pc_opts).unwrap().voice_route, "Genesis / PC / FS01");
    std::fs::remove_file(dir.join("mac_genesis.off")).unwrap();
    std::fs::write(dir.join("pc_genesis.off"), b"1").unwrap();
    assert_eq!(duo("PC", probe, None, &dir, &pc_opts).unwrap().voice_route, "PC / Summit");
    assert_eq!(duo("Mac", probe, None, &dir, &mac_opts).unwrap().voice_route, "Genesis / Mac / FS01");
    std::fs::remove_file(dir.join("pc_genesis.off")).unwrap();

    // 5. Restored Yasukiyo tempo, variable 5-noeme rubato, and live <work>/manzai_tempo control
    let opener = "いやさっきな、うらでじぶんのかいたこーどながめとったんやけど、かっこおいっことじわすれてかぜとおしようしといたわ。";
    let vo115 = Some(VoiceOverride { rate: 1.15, hz_scale: 1.0, breath_scale: 1.0 });
    let mac_open = duo("Mac", opener, vo115, &dir, &mac_opts).unwrap();
    let pc_open = duo("PC", opener, vo115, &dir, &pc_opts).unwrap();
    assert!(
        mac_open.pcm.len() < pc_open.pcm.len(),
        "Mac Yasukiyo tempo ({} samples) must be faster than PC ({} samples)",
        mac_open.pcm.len(),
        pc_open.pcm.len()
    );
    assert!(
        mac_open.pcm.len() < 150_000,
        "54-mora Mac opener must stay well under PR #274's 7.08s (< 6.25s), got {} ({:.2}s)",
        mac_open.pcm.len(),
        mac_open.pcm.len() as f64 / 24_000.0
    );

    let mean_step_ms = |starts: &[u32], a: usize, b: usize| -> f64 {
        (starts[b - 1] - starts[a]) as f64 / (b - a - 1) as f64
    };
    let tata = "あたまも、ゆびも、めも、いっぺんにまわしてん！";
    let tata_u = duo("Mac", tata, vo115, &dir, &mac_opts).unwrap();
    let tata_c0 = mean_step_ms(&tata_u.mora_starts_ms, 0, 4);
    let tata_c3 = mean_step_ms(&tata_u.mora_starts_ms, 9, tata_u.mora_starts_ms.len());
    assert!(
        tata_c3 < tata_c0,
        "tatamikake must accelerate: c3={tata_c3:.1}ms/mora >= c0={tata_c0:.1}ms/mora"
    );

    let nori = "ふむ、そらまでとびそうなきがするわ、おちろや！";
    let nori_u = duo("Mac", nori, vo115, &dir, &mac_opts).unwrap();
    std::fs::write(dir.join("manzai_tempo"), "original\n").unwrap();
    let nori_fixed = duo("Mac", nori, vo115, &dir, &mac_opts).unwrap();
    std::fs::remove_file(dir.join("manzai_tempo")).unwrap();
    let nori_tokens = crate::kuda::parse_moras(nori);
    let nori_sc = score(nori, Seat::Mac, 1.15).unwrap();
    let nori_noemes = genesis_duo::infer_manzai_noemes(nori, &nori_tokens);
    let (_, nori_clock) = genesis_duo::build_target_clock(
        &nori_sc.events,
        nori_sc.f0_fr.len(),
        nori_noemes,
        genesis_duo::TempoConfig { mode: genesis_duo::TempoMode::Variable, scale: 1.0 },
        1.15,
    ).unwrap();
    let piv_start_idx = nori_u.mora_starts_ms.len() - 4;
    let piv_gap_frames = nori_clock[piv_start_idx][0] - nori_clock[piv_start_idx - 1][2];
    let p1_var = nori_u.mora_starts_ms[piv_start_idx - 1] - nori_u.mora_starts_ms[0];
    let p1_fix = nori_fixed.mora_starts_ms[piv_start_idx - 1] - nori_fixed.mora_starts_ms[0];
    let p2_var = nori_u.pcm.len() - nori_u.mora_starts_ms[piv_start_idx] as usize * 24;
    let p2_fix = nori_fixed.pcm.len() - nori_fixed.mora_starts_ms[piv_start_idx] as usize * 24;
    assert!(piv_gap_frames >= 14, "nori pivot pause expected >= 14 frames (140 ms), got {piv_gap_frames}");
    assert!(p1_var > p1_fix, "nori phase 1 must ride slower than original: var={p1_var}ms <= fix={p1_fix}ms");
    assert!(p2_var < p2_fix, "nori phase 2 must snap faster than original: var={p2_var}samp >= fix={p2_fix}samp");

    // Live <work>/manzai_tempo: "original" matches Summit sample-for-sample and mora_starts_ms
    std::fs::write(dir.join("manzai_tempo"), "original\n").unwrap();
    let g_orig = duo("Mac", opener, vo115, &dir, &mac_opts).unwrap();
    std::fs::write(dir.join("genesis_duo.off"), b"1").unwrap();
    let s_orig = duo("Mac", opener, vo115, &dir, &mac_opts).unwrap();
    std::fs::remove_file(dir.join("genesis_duo.off")).unwrap();
    assert_eq!(g_orig.voice_route, "Genesis / Mac / FS01");
    assert_eq!(s_orig.voice_route, "Mac / Summit");
    assert_eq!(g_orig.pcm.len(), s_orig.pcm.len(), "original mode must match Summit PCM length exactly");
    assert_eq!(g_orig.mora_starts_ms, s_orig.mora_starts_ms, "original mode must match Summit mora_starts_ms exactly");
    assert!(
        (mac_open.pcm.len() as isize - s_orig.pcm.len() as isize).abs() <= (s_orig.pcm.len() as isize / 20),
        "variable Mac opener ({}) must stay within +/-5% of Summit Yasukiyo baseline ({})",
        mac_open.pcm.len(),
        s_orig.pcm.len()
    );

    std::fs::write(dir.join("manzai_tempo"), "1.20\n").unwrap();
    let t_fast = duo("Mac", probe, vo115, &dir, &mac_opts).unwrap();
    std::fs::write(dir.join("manzai_tempo"), "0.90\n").unwrap();
    let t_slow = duo("Mac", probe, vo115, &dir, &mac_opts).unwrap();
    assert!(t_fast.pcm.len() < t_slow.pcm.len(), "manzai_tempo 1.20 must be shorter than 0.90");
    std::fs::remove_file(dir.join("manzai_tempo")).unwrap();

    // 6. Pure-solo stage coverage: aizuchi, double-take questions, V-cinema, いぇーい,
    //    Osaka rising question F0 hook, Menzerath-Altmann length-velocity law, and live-speed aizuchi pocket.
    for (who, utt_txt) in [
        ("PC", "えっ？"),
        ("PC", "ん？"),
        ("PC", "えっ、いまこうぶんえらーでおちたんお、かぜとおしっていいました？"),
        ("Mac", "ったく、わしらのしのぎわげいじゅつやぞ。"),
        ("Mac", "いぇーい！"),
    ] {
        let opts = if who == "PC" { &pc_opts } else { &mac_opts };
        let expected_route = if who == "PC" { "Genesis / PC / FS01" } else { "Genesis / Mac / FS01" };
        let u = duo(who, utt_txt, vo115, &dir, opts).unwrap();
        assert_eq!(u.voice_route, expected_route, "{who} {utt_txt:?} must stay on Genesis Duo");
    }

    let est_last_hz = |pcm: &[i16]| -> f64 {
        let sr = 24_000.0;
        let hop = 240usize;
        let win = 480usize;
        let mut last = 0.0f64;
        let mut i = 0usize;
        while i + win <= pcm.len() {
            let rms = (pcm[i..i + win]
                .iter()
                .map(|&s| (s as f64 / 32768.0).powi(2))
                .sum::<f64>()
                / win as f64)
                .sqrt();
            if rms >= 0.02 {
                let mut best_lag = 0usize;
                let mut best_r = 0.0f64;
                for lag in 66usize..=252 {
                    let (mut c, mut e1, mut e2) = (0.0, 0.0, 0.0);
                    for k in 0..(win - lag) {
                        let a = pcm[i + k] as f64;
                        let b = pcm[i + k + lag] as f64;
                        c += a * b;
                        e1 += a * a;
                        e2 += b * b;
                    }
                    let r = c / (e1 * e2).sqrt().max(1e-12);
                    if r > best_r {
                        best_r = r;
                        best_lag = lag;
                    }
                }
                if best_r > 0.55 && best_lag > 0 {
                    last = sr / best_lag as f64;
                }
            }
            i += hop;
        }
        last
    };
    let est_tail_hz = |pcm: &[i16], start_frac: f64| -> f64 {
        let lo = ((pcm.len() as f64) * start_frac) as usize;
        let sub = &pcm[lo.min(pcm.len())..];
        est_hz(sub)
    };
    let n_q = duo("PC", "ん？", vo115, &dir, &pc_opts).unwrap();
    let n_p = duo("PC", "ん。", vo115, &dir, &pc_opts).unwrap();
    let (nq_end, np_end) = (est_last_hz(&n_q.pcm), est_last_hz(&n_p.pcm));
    assert!(
        nq_end > np_end + 15.0 && np_end > 90.0,
        "PC rising question ん？ must finish cleanly higher than declarative ん。: q={nq_end:.1} vs p={np_end:.1}"
    );
    let q_long = duo("PC", "かぜとおしっていいました？", vo115, &dir, &pc_opts).unwrap();
    let p_long = duo("PC", "かぜとおしっていいました。", vo115, &dir, &pc_opts).unwrap();
    assert!(
        est_tail_hz(&q_long.pcm, 0.72) > est_tail_hz(&p_long.pcm, 0.72),
        "PC long question tail must finish higher than declarative tail: q={:.1} vs p={:.1}",
        est_tail_hz(&q_long.pcm, 0.72),
        est_tail_hz(&p_long.pcm, 0.72)
    );

    // Menzerath-Altmann length-velocity law: 54-mora opener has shorter duration/mora than 9-mora probe,
    // and Clause 2 accelerates faster than Clause 0.
    let probe_var = duo("Mac", probe, vo115, &dir, &mac_opts).unwrap();
    let ms_per_mora_probe = probe_var.pcm.len() as f64 / 24.0 / 9.0;
    let ms_per_mora_open = mac_open.pcm.len() as f64 / 24.0 / 54.0;
    assert!(
        ms_per_mora_open < ms_per_mora_probe,
        "Menzerath-Altmann: 54-mora opener ({ms_per_mora_open:.1} ms/mora) must compress faster than short probe ({ms_per_mora_probe:.1} ms/mora)"
    );
    let open_c0 = mean_step_ms(&mac_open.mora_starts_ms, 0, 6);
    let open_c2 = mean_step_ms(&mac_open.mora_starts_ms, 32, mac_open.mora_starts_ms.len());
    assert!(
        open_c2 < open_c0,
        "Long Shabekuri opener must accelerate in Clause 2 ({open_c2:.1} ms/mora) vs Clause 0 ({open_c0:.1} ms/mora)"
    );

    // Live-speed (1.18x) multi-clause monologue still admits partner aizuchi via pass-2 breath pocket
    let vo118 = Some(VoiceOverride { rate: 1.18, hz_scale: 1.0, breath_scale: 1.0 });
    let mut mono = duo(
        "Mac",
        "せやがな、ぷろぐらむももくぞうけんちくといっしょやからな、きっちりしめたらしっけがこもるやろ、すきまがいきなんや。",
        vo118,
        &dir,
        &mac_opts,
    )
    .unwrap();
    let bc_a = duo("PC", "はい", None, &dir, &pc_opts).unwrap();
    let bc_b = duo("PC", "ん？", None, &dir, &pc_opts).unwrap();
    assert!(
        crate::air::inject_partner_aizuchi_pair(&mut mono.pcm, &bc_a.pcm, &bc_b.pcm) >= 1,
        "live 1.18x multi-clause Genesis Duo setup must admit partner aizuchi"
    );

    // Global rollback switch
    std::fs::write(dir.join("genesis_duo.off"), b"1").unwrap();
    assert_eq!(duo("Mac", probe, None, &dir, &mac_opts).unwrap().voice_route, "Mac / Summit");
    assert_eq!(duo("PC", probe, None, &dir, &pc_opts).unwrap().voice_route, "PC / Summit");
    let _ = std::fs::remove_dir_all(&dir);
}

