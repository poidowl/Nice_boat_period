//! Sweet 09. Re-analyse the MC's own dry guide into KOE1. The guide sets
//! articulation and pressure, the host score sets pitch and vocal colour.
//! All offsets are at 24 kHz. No recorded speech or external models.
use super::{db, energy, erb, fft, grid, hz, interp, q, val, Frame, Score, H, PI};

fn sample(x: &[f32], t: f64) -> f64 {
    if !(0.0..x.len() as f64).contains(&t) {
        return 0.;
    }
    let j = t as usize;
    let a = x[j] as f64;
    a + (x.get(j + 1).copied().unwrap_or(0.) as f64 - a) * t.fract()
}

// The synthesizer already knows the approximate glottal period. Search
// locally to follow the radiated waveform without jumping an octave.
fn period(x: &[f32], center: usize, f: f64) -> f64 {
    let nominal = 24000. / f;
    let lag = nominal.round() as usize;
    let score = |l: usize| {
        let mut xy = 0.;
        let mut sum = 1e-12;
        let start = (center + l / 2).saturating_sub(360);
        for j in (start..(center + 360 - l / 2).min(x.len().saturating_sub(l))).step_by(2) {
            let a = x[j] as f64;
            let b = x[j + l] as f64;
            xy += a * b;
            sum += a * a + b * b;
        }
        2. * xy / sum
    };
    let mut best = lag;
    let mut peak = 0.55;
    let radius = lag / 12;
    for l in lag - radius..=lag + radius {
        let s = score(l);
        if s > peak {
            peak = s;
            best = l;
        }
    }
    if peak <= 0.55 {
        return nominal;
    }
    let (a, b) = (score(best - 1), score(best + 1));
    best as f64 + (0.5 * (b - a) / (2. * peak - a - b).max(1e-9)).clamp(-0.5, 0.5)
}

fn body(m: &mut Frame, x: &[f32], center: f64, cycle: f64, grid: &[f64; 28]) {
    // Four cycles, so each partial falls on every fourth FFT bin.
    let mut a = [(0., 0.); 512];
    for (j, z) in a.iter_mut().enumerate() {
        z.0 = sample(x, center + (j as f64 - 256.) * cycle / 128.)
            * (PI * j as f64 / 512.).sin().powi(2);
    }
    fft(&mut a, false);
    let source = 24000. / cycle;
    let n = ((10900. / source) as usize).clamp(1, 63);
    let mut levels = [0.; 63];
    for k in 1..=n {
        let (r, i) = a[4 * k];
        levels[k - 1] = db((r * r + i * i) / (128. * 128.));
    }
    let mut shape = grid.map(|f| {
        let k = (f / source).floor().clamp(1., n as f64) as usize;
        if f <= source || k == n {
            return levels[k - 1];
        }
        let u = ((f + 1. / 0.00437) / (k as f64 * source + 1. / 0.00437)).ln()
            / (source / (k as f64 * source + 1. / 0.00437)).ln_1p();
        levels[k - 1] + u * (levels[k] - levels[k - 1])
    });
    let target = energy(&shape, source);
    let peak = shape.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let host = val(*m[4..32].iter().max().unwrap());
    // Blend relative shapes in dB and re-evaluate power at the final
    // melody. A pitch change can move a partial across a formant peak.
    for (j, b) in shape.iter_mut().enumerate() {
        let tilt = 4. * ((grid[j] - 350.) / 2200.).clamp(0., 1.);
        *b += 0.50 * (val(m[4 + j]) - host + peak - *b - tilt).clamp(-20., 20.);
    }
    let gain = target - energy(&shape, hz(m));
    for (v, b) in m[4..32].iter_mut().zip(shape) {
        *v = q(b + gain);
    }
}

fn air(m: &mut Frame, x: &[f32], center: f64, cycle: Option<f64>, bands: &[f64; 257]) {
    let mut a = [(0., 0.); 512];
    for (j, z) in a[..2 * H].iter_mut().enumerate() {
        let t = center + j as f64 - H as f64;
        let y = sample(x, t);
        // Adjacent cycles predict the periodic part. Normalize the residual
        // for the noise gain of [ -1/2, 1, -1/2 ].
        let r = match cycle {
            Some(p) => (y - 0.5 * (sample(x, t - p) + sample(x, t + p))) / 1.5_f64.sqrt(),
            None => y,
        };
        z.0 = r * (PI * j as f64 / 479.).sin().powi(2);
    }
    fft(&mut a, false);
    let mut power = [0.; 12];
    let mut weights = [0.; 12];
    for j in 2..=245 {
        let u = bands[j];
        let (r, i) = a[j];
        let p = 2. * (r * r + i * i) / (512. * 179.625);
        let b = u.floor() as usize;
        for k in b..=(b + 1).min(11) {
            let w = 1. - (k as f64 - u).abs();
            power[k] += w * p;
            weights[k] += w;
        }
    }
    for j in 0..12 {
        m[40 + j] = q(db(power[j] / weights[j]));
    }
}

pub(super) fn apply(rows: &mut [Frame], sc: &Score, x: &[f32]) {
    if std::env::var("KOE_SWEET09").as_deref() == Ok("0")
        || std::env::var("KOE_SWEET05").as_deref() == Ok("0")
    {
        return;
    }
    let h = grid(10800.);
    let bands = std::array::from_fn(|j| erb(j as f64 * 24000. / 512., 12, 11000.));
    for (i, m) in rows.iter_mut().enumerate() {
        let voiced = hz(m) > 0.;
        if !voiced && m[40..].iter().all(|&b| b == 0) {
            continue;
        }
        let c = i * H + H / 2;
        let cycle = if voiced {
            let f = interp(&sc.f0_fr, (i as f64 + 0.5) * 0.01 / sc.fpz - 0.5);
            if !(185.0..=550.).contains(&f) {
                continue;
            }
            let p = period(x, c, f);
            body(m, x, c as f64, p, &h);
            Some(p)
        } else {
            None
        };
        air(m, x, c as f64, cycle, &bands);
    }
}

#[cfg(test)]
mod tests {
    use super::super::set;
    use super::*;
    use crate::kuda::score::{build_score, ScoreOptions};

    #[test]
    fn corrects_small_period_error_and_keeps_tone_out_of_air() {
        let x: Vec<_> = (0..2400)
            .map(|j| (0.2 * (PI * j as f64 / 40.).sin()) as f32)
            .collect();
        let p = period(&x, 1200, 308.);
        assert!((p - 80.).abs() < 0.1);
        let bands = std::array::from_fn(|j| erb(j as f64 * 24000. / 512., 12, 11000.));
        let mut noise = [0; 52];
        air(&mut noise, &x, 1200., None, &bands);
        assert!(noise[40..].iter().any(|&v| v > 70));
        air(&mut noise, &x, 1200., Some(p), &bands);
        assert!(noise[40..].iter().all(|&v| v < 3));
    }
    #[test]
    fn preserves_score_lanes_rests_and_partial_final_frame() {
        let sc = build_score("おかえり。", &ScoreOptions::default());
        let x: Vec<_> = (0..2403)
            .map(|j| (0.2 * (PI * j as f64 / 40.).sin()) as f32)
            .collect();
        let mut rows = vec![[124; 52]; x.len().div_ceil(H)];
        for m in &mut rows {
            set(m, 320.);
        }
        rows[1] = [0; 52];
        set(&mut rows[3], 0.);
        let before = rows.clone();
        apply(&mut rows, &sc, &x);
        assert_eq!(rows[1], before[1]);
        for (m, o) in rows.iter().zip(before) {
            assert_eq!(m[..4], o[..4]);
            assert_eq!(m[32..40], o[32..40]);
            if hz(m) == 0. {
                assert_eq!(m[4..32], o[4..32]);
            }
        }
    }
}
