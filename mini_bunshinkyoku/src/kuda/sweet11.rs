//! MC only. Carry the soft vowel into speech, with different intonation
//! for a continuing clause and a direct address. All clocks stay in KOE1.
use super::{
    bell, energy, erb, grid, hz, interp, median, q, set, smooth, val, Frame, MoraKind, Score,
};
use crate::kuda::MoraEvent;

// Relative dB of partials 1–12, medians over the steady 1.2 s of the
// synthetic held /a/. The last value only tapers the correction to zero.
const PARTIALS: [f64; 12] = [
    0., -6.98, -8.54, -19.68, -19.44, -36.70, -46.75, -49.41, -48.60, -45.73, -42.13, -42.94,
];

fn ease(x: f64) -> f64 {
    let u = x.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

fn tone(m: &mut Frame, h: &[f64; 28], w: f64) {
    let f = hz(m);
    if f == 0. || w <= 0.001 {
        return;
    }
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let at = |k: f64| interp(&body, erb(f * k, 28, 10800.));
    let first = at(1.);
    // A bound on both sides keeps weak harmonics from becoming whistles.
    let delta: [f64; 12] = std::array::from_fn(|k| {
        let weight = match k {
            0 | 11 => 0.,
            1 => 0.45,
            2..=5 => 0.92,
            6..=8 => 0.74,
            9 => 0.74 * 0.8,
            _ => 0.74 * 0.45,
        };
        weight * (PARTIALS[k] - (at(k as f64 + 1.) - first)).clamp(-12., 3.)
    });
    let change = smooth(&h.map(|u| interp(&delta, u / f - 1.)), 0.64);
    let next: [f64; 28] = std::array::from_fn(|j| body[j] + 0.84 * w * change[j]);
    let gain = energy(&body, f) - energy(&next, f);
    for (v, x) in m[4..32].iter_mut().zip(next) {
        *v = q(x + gain);
    }
}

fn vowels(rows: &mut [Frame], events: &[MoraEvent], h: &[f64; 28]) {
    for (i, e) in events.iter().enumerate() {
        if e.kind != MoraKind::Cv || e.devoiced {
            continue;
        }
        let Some(v) = e.v else { continue };
        let mut stop = e.e;
        for mark in &events[i + 1..] {
            if mark.kind != MoraKind::Long || mark.v != e.v {
                break;
            }
            stop = mark.e;
        }
        let strength = [1., 0.1568, 0.2688, 0.336, 0.4256][v.index()];
        let attack = if e.pal { 0.044 } else { 0.026 };
        let frame = |s: f64| ((s * 100. - 0.5).ceil() as usize).min(rows.len());
        let start = frame(e.c_end);
        let last = frame(stop);
        for (j, m) in rows[start..last].iter_mut().enumerate() {
            let t = (start + j) as f64 * 0.01 + 0.005;
            let w = strength * ease((t - e.c_end - 0.004) / attack) * ease((stop - t) / 0.024);
            tone(m, h, w);
        }
    }
}

// When raising a syllable, move the low partials with it. Blend back
// into absolute frequencies above 1.4 kHz to retain the higher resonances.
fn bend(m: &mut Frame, h: &[f64; 28], semitones: f64, level: f64) {
    let old = hz(m);
    let f =
        ((old * (semitones.clamp(-2., 3.6) / 12.).exp2()).clamp(190., 430.) * 32.).round() / 32.;
    let body: [f64; 28] = std::array::from_fn(|j| val(m[j + 4]));
    let next = h.map(|u| {
        let x = u * (1. + (old / f - 1.) * 0.8 * ((2600. - u) / 1200.).clamp(0., 1.));
        let j = h.partition_point(|&p| p < x).clamp(1, 27);
        let t = ((x - h[j - 1]) / (h[j] - h[j - 1])).clamp(0., 1.);
        body[j - 1] + t * (body[j] - body[j - 1])
    });
    let gain = energy(&body, old) - energy(&next, f) + level;
    for (v, x) in m[4..32].iter_mut().zip(next) {
        *v = q(x + gain);
    }
    set(m, f);
}

// Preserve the pitch accents within each phrase. Use the last voiced
// nucleus for a small return in "ne" or "yo", instead of a late pitch step.
fn phrase(rows: &mut [Frame], p: &[MoraEvent], h: &[f64; 28], first: bool, last: bool) {
    let mut nuclei = p.iter().filter(|e| e.kind == MoraKind::Cv && !e.devoiced);
    if nuclei.next().is_none() {
        return;
    }
    let Some(end) = nuclei.next_back() else {
        return;
    };
    let frame = |s: f64| ((s * 100. - 0.5).ceil() as usize).min(rows.len());
    let indices: Vec<_> = (frame(p[0].a)..frame(p[p.len() - 1].e))
        .filter(|&i| hz(&rows[i]) > 0.)
        .collect();
    let n = indices.len();
    if n < 10 {
        return;
    }
    let a = indices[0];
    let z = indices[n - 1];
    let tail = hz(&rows[z]);
    if tail > 385. && tail > 1.04 * hz(&rows[indices[n / 2]]) {
        return;
    }
    let span = (z - a + 1) as f64;
    let length = (span / 36.).min(1.);
    let center = median(indices.iter().map(|&i| hz(&rows[i])).collect());
    let words: String = p.iter().map(|e| e.raw.as_str()).collect();
    let word = words.trim_end_matches('ー');
    let ends = |list: &[&str]| list.iter().any(|s| word.ends_with(s));
    let address = ends(&["ネ", "ヨ", "カナ", "ナア", "ノヨ", "モン", "カイ", "ヨウ"]);
    let link = if last {
        0.
    } else if ends(&[
        "ワ", "ガ", "ノ", "モ", "ナ", "ヲ", "ニ", "テ", "ト", "デ", "カラ", "マデ", "ラ", "ク",
        "シ",
    ]) {
        1.
    } else {
        0.55
    };
    let width = (p[p.len() - 1].e - end.c_end + 0.060).min(0.210);
    let bias = (0.6_f64 + 0.3 * link + if address { 0.4 } else { 0. }).min(1.);
    for i in indices {
        let u = ((i - a) as f64 + 0.5) / span;
        let head = bell(u, 0.045, 0.22);
        let peak = bell(u, 0.37, 0.17);
        let hand = ease((u - 0.49) / 0.51);
        let turn = bell(u, 0.82, 0.16);
        let shape = if address {
            let t = i as f64 * 0.01 + 0.005 - end.c_end;
            0.6 * head - 1.1 * peak - 0.37 * bell(u, 0.68, 0.19)
                + 2.85 * ease((t + 0.068) / width)
                + 0.53 * turn
        } else {
            let pickup = if first { 0.45 } else { 1. };
            pickup * head - 0.86 * link * peak + 1.7 * link * hand
        };
        let c = 12. * (hz(&rows[i]) / center).log2();
        let pitch = length * (1.18 * shape - 0.20 * c * bias);
        let level = length
            * 1.5
            * ((if address { 0.9 * turn } else { 0. }) + 0.75 * bell(u, 0.6, 0.16) * link
                - 0.80 * hand);
        bend(&mut rows[i], h, pitch, level);
    }
}

pub(super) fn apply(rows: &mut [Frame], sc: &Score) {
    if ["KOE_SWEET11", "KOE_SWEET10", "KOE_SWEET09", "KOE_SWEET05"]
        .iter()
        .any(|key| std::env::var(key).as_deref() == Ok("0"))
    {
        return;
    }
    let h = grid::<28>(10800.);
    vowels(rows, &sc.events, &h);
    let mut parts = sc
        .events
        .split(|e| e.kind == MoraKind::Pau)
        .filter(|p| !p.is_empty())
        .peekable();
    let mut first = true;
    while let Some(p) = parts.next() {
        phrase(rows, p, &h, first, parts.peek().is_none());
        first = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuda::score::{build_score, ScoreOptions};

    fn row(pitch: f64) -> Frame {
        let mut m = [115; 52];
        set(&mut m, pitch);
        m
    }

    #[test]
    fn tames_loud_partials_without_turning_down_the_vowel() {
        let h = grid(10800.);
        let mut m = row(322.);
        let old = m;
        tone(&mut m, &h, 1.);
        let levels = |m: Frame| std::array::from_fn::<_, 28, _>(|j| val(m[4 + j]));
        let power = |m: Frame| energy(&levels(m), hz(&m));
        let gap = |m: Frame| {
            interp(&levels(m), erb(1610., 28, 10800.)) - interp(&levels(m), erb(322., 28, 10800.))
        };
        assert!((power(old) - power(m)).abs() < 0.3);
        assert!(gap(m) < gap(old) - 3.);
        assert_eq!(old[..4], m[..4]);
        assert_eq!(old[32..], m[32..]);
        let mut rest = [0; 52];
        tone(&mut rest, &h, 1.);
        assert_eq!(rest, [0; 52]);
    }

    #[test]
    fn address_keeps_air_phase_and_mora_timing_and_lifts_the_end() {
        let sc = build_score("あおうね。", &ScoreOptions::default());
        let mut m = vec![row(318.); 240];
        let before = m.clone();
        phrase(&mut m, &sc.events, &grid(10800.), true, true);
        let last = ((sc.events.last().unwrap().e * 100. - 0.5).ceil() as usize) - 1;
        assert!(hz(&m[last]) > 340.);
        assert_eq!(m[0], before[0]);
        assert_eq!(m[last + 1..], before[last + 1..]);
        for (a, b) in before.iter().zip(&m) {
            assert_eq!(a[2..4], b[2..4]);
            assert_eq!(a[32..], b[32..]);
        }
    }

    #[test]
    fn keep_existing_question_rise_and_never_fill_in_gaps() {
        let sc = build_score("あおうね。", &ScoreOptions::default());
        let mut m = vec![row(315.); 240];
        let last = ((sc.events.last().unwrap().e * 100. - 0.5).ceil() as usize) - 1;
        m[last] = row(409.);
        m[last - 5] = [0; 52];
        let before = m.clone();
        let h = grid(10800.);
        phrase(&mut m, &sc.events, &h, true, true);
        assert_eq!(m, before);
        vowels(&mut m, &sc.events, &h);
        assert_eq!(m[last - 5], [0; 52]);
        assert!(m
            .iter()
            .zip(&before)
            .all(|(a, b)| a[..4] == b[..4] && a[32..] == b[32..]));
        assert_ne!(m, before);
        let mut short = vec![row(312.); 10];
        let saved = short.clone();
        vowels(&mut short, &sc.events, &h);
        phrase(&mut short, &sc.events, &h, true, true);
        assert_eq!(short, saved);
    }
}
