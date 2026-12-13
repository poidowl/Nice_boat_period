//! MC only. Adjust the resonance of each voiced vowel at constant pitch
//! and nearly constant power. A bounded lift supports a fading phrase.
use super::{bell, energy, grid, hz, q, val, Frame, MoraKind, Score, C};
use crate::kuda::text::Vowel;
use crate::kuda::MoraEvent;

fn ease(x: f64) -> f64 {
    let u = x.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

// Broad dB curves, indexed by /a i u e o/. Move the front vowels forward
// while keeping /a/ and /o/ apart below the shared soft upper shoulder.
fn colour(v: Vowel, h: f64) -> f64 {
    let top = bell(h, 3970., 690.);
    let edge = bell(h, 2110., 265.);
    let low = bell(h, 871., 265.);
    let back = -5.5 * top - 3.6 * edge - 0.8 * low;
    match v {
        Vowel::A => back + 1.2 * bell(h, 1630., 173.),
        Vowel::I => -6. * top - 1.2 * edge + 7. * bell(h, 3110., 345.),
        Vowel::U => -4.8 * top - 0.25 * low + 0.4 * bell(h, 1670., 300.),
        Vowel::E => -6.4 * top - 1.8 * low + 5.5 * bell(h, 2620., 310.),
        Vowel::O => back - 2.5 * bell(h, 1700., 293.) + 0.3 * bell(h, 820., 245.),
    }
}

fn phrase(rows: &mut [Frame], p: &[MoraEvent], colours: &[[f64; 28]; 5], keep_release: bool) {
    if p.is_empty() {
        return;
    }
    let n = rows.len();
    let frame = |t: f64| ((t * 100. - 0.5).ceil() as usize).min(n);
    let mut peaks = Vec::new();
    for (j, e) in p.iter().enumerate() {
        if e.kind != MoraKind::Cv || e.devoiced {
            continue;
        }
        let Some(v) = e.v else { continue };
        let mut end = e.e;
        for mark in &p[j + 1..] {
            if mark.kind != MoraKind::Long || mark.v != e.v {
                break;
            }
            end = mark.e;
        }
        let start = frame(e.c_end);
        let stop = frame(end);
        if stop < start + 3 {
            continue;
        }
        let mut levels = Vec::new();
        // Dropping the upper harmonics immediately after a /t/ or /k/
        // exposes the preceding burst. Let the vowel start normally and
        // ease into the upper roll-off 20 ms later. No score time changes.
        let delay = if keep_release && matches!(e.c, C::K | C::T) {
            0.020
        } else {
            0.
        };
        let shape = &colours[v.index()];
        for (k, m) in rows[start..stop].iter_mut().enumerate() {
            let f = hz(m);
            if f == 0. {
                continue;
            }
            let t = (start + k) as f64 * 0.01 + 0.005;
            let width = if e.pal { 0.047 } else { 0.027 };
            let weight = |lag: f64| ease((t - e.c_end - lag) / width) * ease((end - t) / 0.032);
            let w = weight(0.);
            let body: [f64; 28] = std::array::from_fn(|i| val(m[4 + i]));
            let level = energy(&body, f);
            levels.push(level);
            if w <= 0.001 || level < -65. {
                continue;
            }
            let next = std::array::from_fn::<_, 28, _>(|i| body[i] + w * shape[i]);
            let gain = level - energy(&next, f);
            let mut result = next.map(|x| x + gain);
            if delay > 0. && t < e.c_end + delay + width {
                // ERB knot 19 is at 3557 Hz. Keep the entire lower lane
                // byte-identical, even if the upper shoulder changes.
                let mut guarded = result;
                let mix = weight(delay) / w;
                for j in 19..28 {
                    guarded[j] = body[j] + mix * (result[j] - body[j]);
                }
                if (energy(&guarded, f) - level).abs() <= 0.20 {
                    result = guarded;
                }
            }
            for (b, x) in m[4..32].iter_mut().zip(result) {
                *b = q(x);
            }
        }
        if levels.len() >= 3 {
            levels.sort_unstable_by(|a, b| b.total_cmp(a));
            peaks.push((e.a, end, levels[..3].iter().sum::<f64>() / 3.));
        }
    }
    // Use the last vowel only when the score really ends on it. Ignore
    // breaths, trailing non-vowels, short fragments and near-silence.
    let count = peaks.len();
    if count < 3 {
        return;
    }
    let (_, end, tail) = peaks[count - 1];
    if end < p[p.len() - 1].e - 0.045 || tail < -47. {
        return;
    }
    let loud = peaks.iter().map(|v| v.2).fold(tail, f64::max);
    // The station's final level rider already helps ordinary phrase endings.
    let extra = ((loud - tail - 12.0) * 0.76).clamp(0., 5.5);
    if extra < 0.25 {
        return;
    }
    let start = peaks[count.saturating_sub(4)].0.max(end - 0.48);
    let rise = (end - 0.073 - start).max(0.12);
    let from = frame(start);
    for (i, m) in rows[from..frame(end)].iter_mut().enumerate() {
        if hz(m) == 0. {
            continue;
        }
        let t = (i + from) as f64 * 0.01 + 0.005;
        let db = extra * ease((t - start) / rise) * ease((end - t) / 0.025);
        for b in &mut m[4..32] {
            if *b != 0 {
                *b = q(val(*b) + db);
            }
        }
    }
}

pub(super) fn apply(rows: &mut [Frame], sc: &Score) {
    if [
        "KOE_SWEET12",
        "KOE_SWEET11",
        "KOE_SWEET10",
        "KOE_SWEET09",
        "KOE_SWEET05",
    ]
    .iter()
    .any(|key| std::env::var(key).as_deref() == Ok("0"))
    {
        return;
    }
    let keep_release = std::env::var("KOE_SWEET12_EDGE").as_deref() != Ok("0");
    shape(rows, sc, keep_release);
}

fn shape(rows: &mut [Frame], sc: &Score, keep_release: bool) {
    let h = grid::<28>(10800.);
    let colours =
        [Vowel::A, Vowel::I, Vowel::U, Vowel::E, Vowel::O].map(|v| h.map(|u| colour(v, u)));
    for p in sc.events.split(|e| e.kind == MoraKind::Pau) {
        phrase(rows, p, &colours, keep_release);
    }
}

#[cfg(test)]
mod tests {
    use super::super::set;
    use super::*;
    use crate::kuda::score::{build_score, ScoreOptions};

    fn tone(v: u8) -> Frame {
        let mut m = [v; 52];
        set(&mut m, 320.);
        m
    }
    fn power(m: &Frame) -> f64 {
        let x: [f64; 28] = std::array::from_fn(|i| val(m[4 + i]));
        energy(&x, hz(m))
    }
    #[test]
    fn front_and_open_vowels_keep_different_resonances() {
        assert!(colour(Vowel::E, 2620.) > 3.);
        assert!(colour(Vowel::I, 3110.) > 3.);
        assert!(colour(Vowel::A, 1640.) > colour(Vowel::O, 1640.) + 3.);
        for v in [Vowel::A, Vowel::I, Vowel::U, Vowel::E, Vowel::O] {
            assert!(colour(v, 4000.) < -4.);
        }
    }
    #[test]
    fn same_pitch_air_phase_and_vowel_power_with_unvoiced_gap() {
        let sc = build_score("あした、きょう。", &ScoreOptions::default());
        let mut m = vec![tone(124); 240];
        let first = &sc.events[0];
        let gap = (((first.c_end + first.e) * 50.) as usize).min(239);
        m[gap] = [0; 52];
        let old = m.clone();
        shape(&mut m, &sc, true);
        assert_ne!(m, old);
        for (i, (x, y)) in m.iter().zip(&old).enumerate() {
            let t = i as f64 * 0.01 + 0.005;
            assert_eq!(x[..4], y[..4]);
            assert_eq!(x[32..], y[32..]);
            if hz(x) == 0.
                || !sc
                    .events
                    .iter()
                    .any(|e| !e.devoiced && e.c_end <= t && t < e.e)
            {
                assert_eq!(x, y);
            } else {
                assert!((power(x) - power(y)).abs() < 0.3);
            }
        }
        let mut clipped = vec![tone(121); 8];
        let old = clipped.clone();
        shape(&mut clipped, &sc, true);
        assert_eq!(old, clipped);
    }
    #[test]
    fn protect_only_the_high_shoulder_after_k_and_t() {
        let sc = build_score("かたさ。", &ScoreOptions::default());
        let mut vowel = tone(120);
        vowel[23..32].fill(60);
        let dry = vec![vowel; 240];
        let mut old = dry.clone();
        let mut new = dry.clone();
        shape(&mut old, &sc, false);
        shape(&mut new, &sc, true);
        let mut changed = [false; 2];
        for (i, (a, b)) in old.iter().zip(&new).enumerate() {
            assert_eq!(a[..23], b[..23]);
            assert_eq!(a[32..], b[32..]);
            let t = i as f64 * 0.01 + 0.005;
            let onset = sc.events.iter().find(|e| {
                matches!(e.c, C::K | C::T) && t >= e.c_end && t < e.e.min(e.c_end + 0.047)
            });
            if let Some(e) = onset {
                if t < e.c_end + 0.020 {
                    assert_eq!(b[23..32], dry[i][23..32]);
                }
                if a != b {
                    changed[usize::from(e.c == C::T)] = true;
                }
            } else {
                assert_eq!(a, b);
            }
        }
        assert_eq!(changed, [true, true]);
    }
    #[test]
    fn only_a_fading_end_needs_support() {
        let sc = build_score("あおうね。", &ScoreOptions::default());
        let tail = sc
            .events
            .iter()
            .rev()
            .find(|e| e.kind == MoraKind::Cv)
            .unwrap();
        let k = ((tail.e + tail.c_end) * 50.) as usize;
        // A 17.5 dB deficit requests 4.18 dB, then the bins round to 0.5 dB.
        for (level, lo, hi) in [
            (129, -0.3, 0.3),
            (105, -0.3, 0.3),
            (94, 3.8, 4.5),
            (82, 5.2, 5.8),
            (34, -0.3, 0.3),
        ] {
            let mut m = vec![tone(129); 240];
            for (j, row) in m.iter_mut().enumerate() {
                if j as f64 * 0.01 + 0.005 >= tail.c_end {
                    *row = tone(level);
                }
            }
            let old = m.clone();
            shape(&mut m, &sc, true);
            let delta = power(&m[k]) - power(&old[k]);
            assert!(delta >= lo && delta <= hi, "level {level} delta {delta}");
            let end = (tail.e * 100.).ceil() as usize;
            assert_eq!(m[end..], old[end..]);
        }
    }
}
