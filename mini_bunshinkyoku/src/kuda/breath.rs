//! Plan on the dry articulatory score, before rendering or generating cue times.
use super::{is_particle_mora, MoraEvent, MoraKind};

// 0.36 is the model floor. Reserve a little for phrase-final lengthening.
const RESERVE: f64 = 0.405;
pub(super) fn plan(
    events: &[MoraEvent],
    cost: &[f64],
    starts: &[usize],
    initial: f64,
) -> Vec<usize> {
    use MoraKind::*;
    let mut cuts = Vec::new();
    let mut lung = initial;
    let mut first = 0;
    let mut i = 0;
    while i < events.len() {
        let e = &events[i];
        if e.kind == Pau && e.e - e.a >= 0.135 {
            lung = (lung + 0.58).min(0.95);
            first = i + 1;
        } else if lung - cost[i] < RESERVE && i > first {
            // Prefer an accent boundary after a particle. Never separate a
            // geminate from its release, or a long mark from its vowel.
            let boundary = (first + 1..=i)
                .rev()
                .take(14)
                .filter(|&j| {
                    let prev = &events[j - 1];
                    !matches!(prev.kind, Q | Pau) && !matches!(events[j].kind, Q | Long | N)
                })
                .max_by_key(|&j| {
                    let prev = &events[j - 1].raw;
                    let particle = is_particle_mora(prev) || matches!(prev.as_str(), "ワ" | "ト");
                    let phrase = starts.binary_search(&j).is_ok();
                    let short_tail = events.len() - j < 3;
                    25 * (events[j].kind == Pau) as i32 + 10 * phrase as i32 + 7 * particle as i32
                        - (i - j) as i32
                        - 8 * short_tail as i32
                });
            if let Some(j) = boundary {
                cuts.push(j);
                lung = 0.95;
                first = j + usize::from(events[j].kind == Pau);
                i = first;
                continue;
            }
        }
        lung -= cost[i];
        i += 1;
    }
    cuts
}

// A quiet, tapered intake in the added gap. Talk strips the guide's
// unvoiced pauses, so do this after selecting the final renderer.
pub(crate) fn inhale(samples: &mut [f32], sr: u32, intervals: &[(f64, f64)]) {
    let mut rng = super::make_rng(314159);
    for &(a, b) in intervals {
        let start = ((a + 0.032) * sr as f64) as usize;
        let end = (((b - 0.042) * sr as f64) as usize).min(samples.len());
        if end <= start {
            continue;
        }
        let (mut low, mut high) = (0., 0.);
        let alpha = |hz: f64| 1. - (-std::f64::consts::TAU * hz / sr as f64).exp();
        let (lo, hi) = (alpha(1050.), alpha(3650.));
        for (k, s) in samples[start..end].iter_mut().enumerate() {
            let x = rng.uniform_f64(-1., 1.);
            low += lo * (x - low);
            high += hi * (x - high);
            let u = k as f64 / (end - start) as f64;
            let env = (std::f64::consts::PI * u).sin().powi(2);
            *s = (*s + (0.016 * env * (high - low)) as f32).clamp(-1., 1.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{build_score, ScoreOptions};
    use super::*;
    #[test]
    fn long_line_refills_and_preserves_moras() {
        let s="きょうはあさからとてもいいてんきだったのできんじょのこうえんまであるいていってともだちといっしょにおひるごはんをたべてきました。".repeat(3);
        let opts = ScoreOptions {
            clear_artic: true,
            ..Default::default()
        };
        let sc = build_score(&s, &opts);
        assert!(sc.auto_breaths.len() >= 2);
        assert!(sc.final_lung > 0.36);
        for &(a, b) in &sc.auto_breaths {
            assert!((b - a - 0.29).abs() < 0.001);
            assert!(sc.glot_fric_sm[((a + b) / 2. / sc.fpz) as usize] > 0.05);
        }
        let fixed = build_score(
            &s,
            &ScoreOptions {
                flat_timing: true,
                ..opts
            },
        );
        assert!(fixed.auto_breaths.is_empty());
        let spoken = |v: &[MoraEvent]| {
            v.iter()
                .filter(|e| e.kind != MoraKind::Pau)
                .map(|e| e.raw.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(spoken(&sc.events), spoken(&fixed.events));
    }
    #[test]
    fn natural_gaps_are_enough() {
        let sc = build_score(
            &"おはようございます、".repeat(8),
            &ScoreOptions {
                clear_artic: true,
                ..Default::default()
            },
        );
        assert!(sc.auto_breaths.is_empty());
    }
}
