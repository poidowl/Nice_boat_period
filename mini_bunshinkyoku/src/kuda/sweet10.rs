//! Keep one vocal colour across adjacent voiced gestures. MC only.
use super::{energy, grid, hz, median, q, set, smooth, val, Frame, MoraKind, Score, C};
use crate::kuda::text::Vowel;

fn ease(x: f64) -> f64 {
    let u = x.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

pub(super) fn apply(rows: &mut [Frame], sc: &Score) {
    if ["KOE_SWEET10", "KOE_SWEET09", "KOE_SWEET05"]
        .iter()
        .any(|k| std::env::var(k).as_deref() == Ok("0"))
    {
        return;
    }
    shape(rows, sc)
}
// Use the original vowel mask and dB law without the pitch, resonance,
// first-vowel boost or stop treatment. Smooth inside the vowel boundary.
pub(super) fn vowel_air(rows: &mut [Frame], sc: &Score) {
    if rows.iter().filter(|m| hz(m) > 0.).take(3).count() < 3 {
        return;
    }
    let mut mask = vec![0.; rows.len()];
    let at = |s: f64| ((s * 100. - 0.5).ceil() as usize).min(rows.len());
    for e in &sc.events {
        if !e.devoiced
            && matches!(e.kind, MoraKind::Cv | MoraKind::Long)
            && e.v.is_some()
            && e.e > e.c_end
        {
            mask[at(e.c_end)..at(e.e)].fill(1.);
        }
    }
    let w = smooth(&mask, 1.65);
    for (i, m) in rows.iter_mut().enumerate() {
        if mask[i] > 0. && hz(m) > 0. {
            // Ease in from zero inside the boundary. Keep the original
            // depth at the centre and leave neighbouring consonants alone.
            lower_air(m, ease((w[i] - 0.5) * 2.));
        }
    }
}

fn lower_air(m: &mut Frame, weight: f64) {
    // Preserve an active row's random draws, even at the noise floor.
    for v in &mut m[40..] {
        *v = q(val(*v) - 5. * weight).max((*v).min(1));
    }
}

fn shape(rows: &mut [Frame], sc: &Score) {
    let pitches: Vec<_> = rows.iter().map(hz).filter(|&f| f > 0.).collect();
    if pitches.len() < 3 {
        return;
    }
    let centre = median(pitches);
    let n = rows.len();
    let mut voiced = vec![0.; n];
    let mut open = vec![0.; n];
    let mut lead = vec![0.0_f64; n];
    let frame = |t: f64| ((t * 100. - 0.5).ceil() as usize).min(n);
    for e in &sc.events {
        if e.devoiced
            || !matches!(e.kind, MoraKind::Cv | MoraKind::Long)
            || e.v.is_none()
            || e.e <= e.c_end
        {
            continue;
        }
        let first = frame(e.c_end);
        let end = frame(e.e);
        // A brief /k/ or /t/ can stand out when both vowel shoulders
        // recede. Ease only the upper air bands during the closure/release.
        if e.kind == MoraKind::Cv && matches!(e.c, C::T | C::K) {
            for m in &mut rows[frame(e.a)..first] {
                if hz(m) == 0. {
                    for (v, cut) in m[47..].iter_mut().zip([1., 2., 3., 3., 3.]) {
                        *v = q(val(*v) - cut).max((*v).min(1));
                    }
                }
            }
        }
        voiced[first..end].fill(1.);
        if e.v == Some(Vowel::A) {
            open[first..end].fill(1.);
        }
        // Let a soft initial vowel come through before its short attack ends.
        if e.is_phrase_start && e.kind == MoraKind::Cv && e.c == C::None {
            for (j, l) in lead[first..frame(e.c_end + 0.145)].iter_mut().enumerate() {
                let t = (first + j) as f64 * 0.01 + 0.005 - e.c_end;
                *l = l.max(ease(t / 0.035) * ease((0.145 - t) / 0.070));
            }
        }
    }
    let w = smooth(&voiced, 1.65);
    let a = smooth(&open, 1.65);
    let h = grid::<28>(10800.);
    let (low, mid, high, contrast, range, attack) = (-1.75, 1.5, 4., 0.30, 0.10, 4.);
    for (i, m) in rows.iter_mut().enumerate() {
        let f = hz(m);
        if f == 0. {
            continue;
        }
        let cents = (1200. * range * (f / centre).log2()).clamp(-45., 55.);
        let pitch = f * (cents / 1200.).exp2();
        let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
        let broad = smooth(&body, 1.8);
        let mut next = body;
        for (j, &u) in h.iter().enumerate() {
            let tilt = low * ease((u / f - 1.) / 1.8);
            let presence = mid
                * (0.15 + 0.85 * a[i])
                * ease((u - 540.) / 460.)
                * (1. - ease((u - 1600.) / 1050.));
            let top = high * ease((u - 2500.) / 1100.) * (1. - 0.72 * ease((u - 4900.) / 2600.));
            let detail = (body[j] - broad[j]).clamp(-8., 8.)
                * ease((u - 400.) / 800.)
                * (1. - ease((u - 3100.) / 2000.));
            next[j] += contrast * detail - (0.5 + 0.5 * w[i]) * (tilt + presence + top);
        }
        let gain = energy(&body, f) - energy(&next, pitch) + attack * lead[i];
        set(m, pitch);
        for (j, &v) in next.iter().enumerate() {
            m[4 + j] = q(v + gain);
        }
        lower_air(m, w[i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuda::score::{build_score, ScoreOptions};
    fn frame(pitch: f64) -> Frame {
        let mut m = [124; 52];
        set(&mut m, pitch);
        m
    }
    #[test]
    fn keeps_pause_and_unrelated_noise_and_clocks() {
        let sc = build_score("あした、きょう。", &ScoreOptions::default());
        let mut rows = vec![frame(310.); 240];
        rows[73] = [0; 52];
        rows[90] = frame(0.);
        rows[45][40..].fill(1);
        let before = rows.clone();
        shape(&mut rows, &sc);
        assert_eq!(rows[73], before[73]);
        assert_eq!(rows[90], before[90]);
        assert_ne!(rows[45], before[45]);
        for (m, p) in rows.iter().zip(before) {
            assert_eq!(m[2..4], p[2..4]);
            assert_eq!(m[32..40], p[32..40]);
            assert_eq!(
                m[40..].iter().any(|v| *v > 0),
                p[40..].iter().any(|v| *v > 0)
            );
        }
    }
    #[test]
    fn protects_the_lower_stop_bands_and_leaves_sibilants_alone() {
        let sc = build_score("かたさ。", &ScoreOptions::default());
        let mut rows = vec![frame(0.); 160];
        rows[1] = frame(320.);
        rows[2] = frame(320.);
        rows[3] = frame(320.);
        let before = rows.clone();
        shape(&mut rows, &sc);
        for e in &sc.events {
            if !matches!(e.c, C::K | C::T | C::S) {
                continue;
            }
            let i = ((e.a + e.c_end) * 50.) as usize;
            assert_eq!(&rows[i][..47], &before[i][..47]);
            if e.c == C::S {
                assert_eq!(before[i], rows[i]);
            } else {
                assert_eq!(before[i][51] - rows[i][51], 6);
            }
        }
    }
    #[test]
    fn tracks_the_existing_pitch_centre_with_bounded_excursions() {
        let sc = build_score("おかえり。", &ScoreOptions::default());
        let mut rows = vec![frame(310.); 96];
        rows[55] = frame(400.);
        rows[67] = frame(210.);
        let before = rows.clone();
        shape(&mut rows, &sc);
        assert_eq!(hz(&rows[52]), 310.);
        assert!(hz(&rows[55]) > 400. && hz(&rows[55]) < 414.);
        assert!(hz(&rows[67]) < 210. && hz(&rows[67]) > 204.);
        let power =
            |m: &Frame| energy(&std::array::from_fn::<f64, 28, _>(|j| val(m[j + 4])), hz(m));
        assert!((power(&rows[60]) - power(&before[60])).abs() < 0.3);
        assert!(power(&rows[47]) - power(&before[47]) > 2.);
        for n in 0..3 {
            let mut short = before[..n].to_vec();
            shape(&mut short, &sc);
            assert_eq!(&short[..], &before[..n]);
        }
    }
}
