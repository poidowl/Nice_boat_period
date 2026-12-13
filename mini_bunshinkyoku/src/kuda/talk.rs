//! Astra Talk MC. Host01's 24 kHz, 10 ms KOE1 v1 path. Each row is
//! F0/32 Hz code, attack, shimmer, 28 ERB levels, 8 phase offsets and
//! 12 noise densities. Keep the payload local and the KUDA clock intact.
use crate::kuda::{
    rng::Rng,
    score::Score,
    text::{Consonant as C, MoraKind, Place},
};
use std::f64::consts::{PI, TAU};
#[path = "solo.rs"]
pub mod solo;
#[path = "sweet05.rs"]
mod sweet05;
#[path = "sweet09.rs"]
mod sweet09;
#[path = "sweet10.rs"]
mod sweet10;
#[path = "sweet11.rs"]
mod sweet11;
#[path = "sweet12.rs"]
mod sweet12;
#[path = "sweet13.rs"]
mod sweet13;

type Frame = [u8; 52];
const H: usize = 240;
// Aggregate low / middle / bright registers (Hz and relative dB), no PCM.
const CENTERS: [f64; 3] = [230.125, 334.65625, 449.78125];
const PROFILE: [[f64; 40]; 3] = [
    [
        0.0, 0.0, 0.0, -0.5, -2.5, -4.0, -5.5, -8.0, -9.5, -11.0, -14.0, -18.5, -23.5, -29.0,
        -35.0, -41.0, -41.5, -37.0, -38.0, -41.5, -41.0, -35.5, -40.5, -50.0, -58.5, -59.0, -54.0,
        -58.5, -50.0, -42.5, -37.0, -35.0, -35.5, -40.0, -47.0, -46.0, -46.0, -47.0, -53.5, -54.0,
    ],
    [
        -1.0, -1.0, -1.0, -1.0, -1.0, -3.0, -4.0, -4.5, -4.5, -5.5, -10.0, -14.5, -19.5, -23.0,
        -25.5, -28.0, -30.5, -31.5, -33.0, -28.5, -29.5, -27.75, -31.5, -41.0, -52.0, -49.0,
        -44.25, -48.5, -57.5, -53.0, -44.5, -40.0, -41.0, -44.0, -44.5, -45.5, -42.0, -43.0, -49.5,
        -48.0,
    ],
    [
        -0.5, -0.5, -0.5, -0.5, -0.5, -0.5, -1.5, -3.5, -4.5, -3.5, -3.5, -8.0, -13.5, -18.0,
        -23.0, -27.5, -28.5, -29.5, -29.5, -26.5, -27.0, -26.0, -28.0, -36.0, -38.0, -37.0, -40.0,
        -43.0, -65.5, -59.5, -51.0, -45.0, -43.5, -46.5, -46.5, -46.5, -42.5, -42.5, -45.5, -46.0,
    ],
];
fn bell(x: f64, c: f64, s: f64) -> f64 {
    (-0.5 * ((x - c) / s).powi(2)).exp()
}
fn db(x: f64) -> f64 {
    10. * x.max(1e-12).log10()
}
fn pow(x: f64) -> f64 {
    10f64.powf(x / 10.)
}
fn q(x: f64) -> u8 {
    ((x + 95.) * 2.).round().clamp(0., 255.) as u8
}
fn val(x: u8) -> f64 {
    x as f64 * 0.5 - 95.
}
fn hz(m: &Frame) -> f64 {
    u16::from_le_bytes([m[0], m[1]]) as f64 / 32.
}
fn set(m: &mut Frame, f: f64) {
    m[..2].copy_from_slice(&((32. * f).round() as u16).to_le_bytes())
}
fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.;
    }
    v.sort_unstable_by(f64::total_cmp);
    (v[v.len() / 2] + v[(v.len() - 1) / 2]) * 0.5
}
fn grid<const N: usize>(top: f64) -> [f64; N] {
    let k = 1. / 0.00437;
    std::array::from_fn(|i| (70. + k) * ((top + k) / (70. + k)).powf(i as f64 / (N - 1) as f64) - k)
}
fn interp(x: &[f64], u: f64) -> f64 {
    let u = u.clamp(0., (x.len() - 1) as f64);
    let j = u as usize;
    x[j] + (u - j as f64) * (x[(j + 1).min(x.len() - 1)] - x[j])
}
fn erb(x: f64, n: usize, top: f64) -> f64 {
    let k = 1. / 0.00437;
    (n - 1) as f64 * ((x + k) / (70. + k)).ln() / ((top + k) / (70. + k)).ln()
}
fn smooth(v: &[f64], s: f64) -> Vec<f64> {
    let n = (4. * s).round() as isize;
    let w: Vec<_> = (-n..=n).map(|d| bell(d as f64, 0., s)).collect();
    let sum = w.iter().sum::<f64>();
    (0..v.len())
        .map(|i| {
            w.iter()
                .enumerate()
                .map(|(j, a)| a * v[((i + j) as isize - n).clamp(0, v.len() as isize - 1) as usize])
                .sum::<f64>()
                / sum
        })
        .collect()
}
type Spectrum = [(f64, f64); 512];
fn fft(a: &mut Spectrum, inv: bool) {
    for i in 0usize..512 {
        let j = i.reverse_bits() >> (usize::BITS - 9);
        if i < j {
            a.swap(i, j)
        }
    }
    for k in 0..9 {
        let h = 1 << k;
        let (s, c) = ((if inv { PI } else { -PI }) / h as f64).sin_cos();
        for row in a.chunks_exact_mut(2 * h) {
            let (mut x, mut y) = (1., 0.);
            for i in 0..h {
                let (re, im) = row[i + h];
                let (u, v) = (x * re - y * im, x * im + y * re);
                let (b, d) = row[i];
                row[i] = (b + u, d + v);
                row[i + h] = (b - u, d - v);
                (x, y) = (x * c - y * s, x * s + y * c);
            }
        }
    }
    if inv {
        for z in a {
            z.0 /= 512.;
            z.1 /= 512.;
        }
    }
}
fn level(x: &[f32]) -> f64 {
    db(x.iter().map(|z| (*z as f64).powi(2)).sum::<f64>() / H as f64)
}
// Use the native synth as an articulation guide; only measure its local spectrum.
fn guide(x: &[f32], i: usize) -> [f64; 257] {
    let mut a = [(0., 0.); 512];
    for (j, z) in a[..480].iter_mut().enumerate() {
        if let Some(p) = (i * H + j).checked_sub(120).and_then(|t| x.get(t)) {
            z.0 = *p as f64 * (PI * j as f64 / 479.).sin().powi(2);
        }
    }
    fft(&mut a, false);
    std::array::from_fn(|j| db((a[j].0 * a[j].0 + a[j].1 * a[j].1) * 2. / (512. * 179.625)))
}
fn energy(x: &[f64], f: f64) -> f64 {
    db((1..=(10800. / f) as usize)
        .map(|k| pow(interp(x, erb(k as f64 * f, 28, 10800.))))
        .sum())
}
#[path = "soft_pi.rs"]
pub mod soft_pi;

// Mean trajectory of two vowel runs, relative pitch in cents on normalized
// time. No waveform or voice-specific absolute register is needed.
fn arc55(rows: &mut [Frame]) {
    const ARC: [f64; 201] = [
        -882.0, -781.0, -681.0, -617.0, -594.0, -577.0, -563.0, -532.0, -500.0, -476.0, -452.0,
        -427.0, -403.0, -384.0, -365.0, -347.0, -331.0, -317.0, -304.0, -266.0, -221.0, -189.0,
        -160.0, -138.0, -110.0, -82.0, -57.0, -17.0, 29.0, 71.0, 114.0, 133.0, 140.0, 148.0, 154.0,
        175.0, 204.0, 216.0, 220.0, 253.0, 288.0, 310.0, 321.0, 343.0, 379.0, 405.0, 418.0, 425.0,
        432.0, 439.0, 446.0, 453.0, 460.0, 467.0, 472.0, 478.0, 484.0, 492.0, 500.0, 517.0, 535.0,
        552.0, 564.0, 575.0, 584.0, 591.0, 598.0, 603.0, 608.0, 612.0, 617.0, 622.0, 628.0, 634.0,
        638.0, 641.0, 644.0, 645.0, 647.0, 647.0, 645.0, 643.0, 639.0, 635.0, 631.0, 628.0, 624.0,
        619.0, 614.0, 609.0, 602.0, 595.0, 584.0, 572.0, 562.0, 556.0, 551.0, 548.0, 545.0, 535.0,
        504.0, 472.0, 454.0, 440.0, 426.0, 412.0, 399.0, 386.0, 372.0, 357.0, 335.0, 312.0, 264.0,
        213.0, 189.0, 174.0, 162.0, 153.0, 141.0, 129.0, 97.0, 60.0, 48.0, 41.0, 35.0, 29.0, 18.0,
        6.0, -30.0, -75.0, -98.0, -113.0, -126.0, -137.0, -153.0, -170.0, -185.0, -199.0, -213.0,
        -226.0, -238.0, -249.0, -259.0, -267.0, -274.0, -278.0, -281.0, -282.0, -284.0, -285.0,
        -286.0, -286.0, -285.0, -284.0, -283.0, -283.0, -283.0, -284.0, -288.0, -292.0, -298.0,
        -306.0, -315.0, -327.0, -339.0, -353.0, -366.0, -379.0, -391.0, -403.0, -414.0, -424.0,
        -435.0, -450.0, -463.0, -473.0, -481.0, -488.0, -508.0, -553.0, -591.0, -603.0, -616.0,
        -628.0, -640.0, -653.0, -668.0, -681.0, -697.0, -725.0, -750.0, -754.0, -759.0, -767.0,
        -773.0, -777.0, -780.0, -776.0, -769.0, -763.0, -756.0,
    ];
    let voiced: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (hz(m) > 0.).then_some(i))
        .collect();
    let n = voiced.len();
    if n < 8 {
        return;
    }
    let first = voiced[0];
    let span = voiced[n - 1] - first;
    let diff: Vec<_> = voiced
        .iter()
        .map(|&i| {
            let t = (i - first) as f64 / span as f64;
            interp(&ARC, t * 200.) / 1200. - hz(&rows[i]).log2()
        })
        .collect();
    // Match the audition's reflected Gaussian (sigma 2 voiced frames).
    let pad: Vec<_> = diff[..8]
        .iter()
        .rev()
        .chain(&diff)
        .chain(diff[n - 8..].iter().rev())
        .copied()
        .collect();
    let filtered = smooth(&pad, 2.);
    let shift = &filtered[8..8 + n];
    let mean = shift.iter().sum::<f64>() / n as f64;
    // Ease off on very short replies. Back off the whole phrase together
    // near the pitch limits, so the speaker's geometric mean is preserved.
    let mut mix = 0.55 * ((n - 8) as f64 / 24.).min(1.);
    for (&i, &v) in voiced.iter().zip(shift) {
        let f = hz(&rows[i]);
        let d = v - mean;
        if d.abs() > 1e-10 {
            let bound = if d > 0. { 650. } else { 65. };
            mix = mix.min(((bound / f).log2() / d).max(0.));
        }
    }
    for (&i, &v) in voiced.iter().zip(shift) {
        let f = hz(&rows[i]) * (mix * (v - mean)).exp2();
        set(&mut rows[i], f);
    }
}

fn phrase_arcs(rows: &mut [Frame], events: &[crate::kuda::MoraEvent]) {
    if std::env::var("KOE_ARC55").as_deref() == Ok("0") {
        return;
    }
    let mut start = 0;
    for e in events.iter().filter(|e| e.is_phrase_start) {
        let boundary = ((e.a * 100.).round() as usize).min(rows.len());
        if boundary > start {
            arc55(&mut rows[start..boundary]);
            start = boundary;
        }
    }
    arc55(&mut rows[start..]);
}

// On the final KOE1 grid use harmonic balance, not fixed formant bandwidth:
// the same ERB envelope can hit very different partials at different F0s.
fn vowel_balance(m: &mut Frame, h: &[f64; 28], mix: f64) {
    let f = hz(m);
    if f == 0. || mix <= 0. {
        return;
    }
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let p: [f64; 6] =
        std::array::from_fn(|k| pow(interp(&body, erb((k + 1) as f64 * f, 28, 10800.))));
    let strongest = p.iter().copied().fold(0., f64::max);
    let share = strongest / p.iter().sum::<f64>();
    let spread = ((share - 0.68) / 0.24).clamp(0., 1.);
    // Broaden only the shoulders of a dominant low peak. Keep the ring
    // around 3.35 kHz, taper brighter upper partials, never filter the air.
    let mut shaped = body;
    for (j, &freq) in h.iter().enumerate() {
        let shoulder =
            (db(strongest) - body[j] - 3.).clamp(0., 5.) * ((1350. - freq) / 400.).clamp(0., 1.);
        let silk = ((freq - 3500.) / 1550.).clamp(0., 1.);
        shaped[j] += mix * (spread * shoulder - 2.5 * silk);
    }
    let trim = energy(&shaped, f) - energy(&body, f);
    for j in 0..28 {
        m[4 + j] = q(shaped[j] - trim);
    }
}

fn smooth_vowel(span: &mut [Frame], h: &[f64; 28]) {
    if span.len() < 4 {
        return;
    }
    // Symmetric log-pitch curvature correction. Read original neighbours,
    // preserve linear slides and skip gaps. No lag on the mora clock.
    let mut prev = hz(&span[0]);
    for i in 1..span.len() - 1 {
        let f = hz(&span[i]);
        let next = hz(&span[i + 1]);
        let mix = (i.min(span.len() - 1 - i) as f64 / 2.).min(1.);
        if prev > 0. && f > 0. && next > 0. {
            let cents = 300. * (prev * next / (f * f)).log2();
            set(
                &mut span[i],
                f * 2f64.powf(mix * cents.clamp(-30., 30.) / 1200.),
            );
            vowel_balance(&mut span[i], h, mix);
        }
        prev = f;
    }
}

fn clear_vowels(rows: &mut [Frame], events: &[crate::kuda::MoraEvent]) {
    if std::env::var("KOE_CLEAR_VOWELS").as_deref() == Ok("0") {
        return;
    }
    let h = grid::<28>(10800.);
    for e in events {
        if e.devoiced || e.v.is_none() || !matches!(e.kind, MoraKind::Cv | MoraKind::Long) {
            continue;
        }
        // Protect consonant release, the palatal glide and closing transition.
        let onset = if e.pal { 0.024 } else { 0.010 };
        let start = ((e.c_end + onset) * 100.).round() as usize;
        let end = ((e.e * 100.).round() as usize).min(rows.len());
        if start < end {
            smooth_vowel(&mut rows[start..end], &h);
        }
    }
}

fn render(rows: &[Frame], n: usize) -> Vec<f32> {
    let trim = std::env::var("KOE_AIR_EDGE").as_deref() != Ok("0");
    render_air::<false>(rows, n, trim)
}

fn render_mode<const SOFT: bool>(rows: &[Frame], n: usize) -> Vec<f32> {
    render_air::<SOFT>(rows, n, false)
}

// Adjacent 20 ms air windows overlap by 10 ms. When the upper noise
// knots fall sharply, taper only the loud window's spill into the quiet
// neighbour. KOE1 encodes two steps per dB. Keep steady hiss unchanged.
fn air_drop(frame: &Frame, neighbour: &Frame) -> f64 {
    let peak = |m: &Frame| *m[47..].iter().max().unwrap() as f64;
    ((peak(frame) - peak(neighbour) - 18.) / 30.).clamp(0., 1.)
}

// A WTW row may specify that nearly all its power belongs to the
// opposite half. The live resolver uses 128, so keep its centre intact.
fn air_tail(t: f64, drop: f64, half: u8) -> f64 {
    if drop == 0. {
        return 1.;
    }
    let bias = ((64. - half as f64) / 56.).clamp(0., 1.);
    let u = ((t - 0.26 + 0.41 * bias) / 0.36).clamp(0., 1.);
    // Limit neutral live rows to a 6 dB cut even at the outermost tail.
    1. - (0.50 + 0.40 * bias) * drop * u * u * (3. - 2. * u)
}

fn render_air<const SOFT: bool>(rows: &[Frame], n: usize, trim: bool) -> Vec<f32> {
    render_motion::<SOFT>(rows, n, trim, 0.)
}

// Sweet 07: smoothly vary the upper partials' phase once per glottal
// cycle. Keep the first six partials and the low band on the master clock.
// The auxiliary clock is deterministic and consumes no air/shimmer RNG.
fn upper_phase(hz: f64, offset: f64, k: usize, depth: f64) -> f64 {
    if k <= 6 {
        return 0.;
    }
    let f = hz * k as f64;
    let t = ((f - 2650.) / 1600.).clamp(0., 1.);
    depth * offset * t * t * (3. - 2. * t)
}

fn render_mc(rows: &[Frame], n: usize) -> Vec<f32> {
    if std::env::var("KOE_SWEET07").as_deref() == Ok("0")
        || std::env::var("KOE_SWEET05").as_deref() == Ok("0")
    {
        return render(rows, n);
    }
    let trim = std::env::var("KOE_AIR_EDGE").as_deref() != Ok("0");
    // The bounded offset is +/-0.79. Scale to at most 1.383 radians.
    render_motion::<false>(rows, n, trim, 1.75)
}

fn render_motion<const SOFT: bool>(rows: &[Frame], n: usize, trim: bool, depth: f64) -> Vec<f32> {
    // Minimum phase via the real cepstrum; phase residuals share a single cycle clock.
    let mut rng = Rng::new(144);
    let mut y = vec![0f32; n];
    let eg: [f64; 257] = std::array::from_fn(|j| erb(j as f64 * 24000. / 512., 28, 10800.));
    let ag: [f64; 257] = std::array::from_fn(|j| erb(j as f64 * 24000. / 512., 12, 11000.));
    let mut phases = Vec::with_capacity(rows.len());
    for (i, m) in rows.iter().enumerate() {
        let mut a = [(0., 0.); 512];
        let air: [f64; 12] = std::array::from_fn(|j| val(m[40 + j]));
        if m[40..].iter().any(|b| *b > 0) {
            for j in 1..256 {
                let mag = 512. * ((pow(interp(&air, ag[j])) - pow(-95.)).max(0.) / 2.).sqrt();
                let (s, c) = (rng.random_f64() * TAU).sin_cos();
                a[j] = (mag * c, mag * s);
                a[512 - j] = (mag * c, -mag * s);
            }
            fft(&mut a, true);
            let left = if trim && i > 0 {
                air_drop(m, &rows[i - 1])
            } else {
                0.
            };
            let right = if trim && i + 1 < rows.len() {
                air_drop(m, &rows[i + 1])
            } else {
                0.
            };
            for j in 0..480 {
                if let Some(z) = (i * H + j).checked_sub(120).and_then(|idx| y.get_mut(idx)) {
                    let t = (j as f64 + 0.5) / 240. - 1.;
                    let gain =
                        (1. + (-4. * t).tanh() * (2. * m[2] as f64 / 255. - 1.) * 0.85).sqrt();
                    // Evaluate both tapers across the centre to avoid a step for extreme attacks.
                    let edge = air_tail(-t, left, m[2]) * air_tail(t, right, 255 - m[2]);
                    *z += (a[j].0 * (PI * t / 2.).cos() * gain * edge) as f32;
                }
            }
        }
        let mut phase = [0.; 257];
        if hz(m) > 0. {
            let env: Vec<_> = m[4..32].iter().copied().map(val).collect();
            for j in 0..512 {
                a[j] = (
                    interp(&env, eg[j.min(512 - j)]) * std::f64::consts::LN_10 / 20.,
                    0.,
                );
            }
            fft(&mut a, true);
            for j in 0..512 {
                a[j] = (
                    a[j].0
                        * match j {
                            0 | 256 => 1.,
                            1..=255 => 2.,
                            _ => 0.,
                        },
                    0.,
                )
            }
            fft(&mut a, false);
            for j in 0..257 {
                phase[j] = a[j].1
            }
        }
        phases.push(phase);
    }
    let mut start = 0;
    while start < rows.len() {
        if hz(&rows[start]) == 0. {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < rows.len() && hz(&rows[end]) > 0. {
            end += 1
        }
        let run = &rows[start..end];
        let fs: Vec<_> = run.iter().map(hz).collect();
        let len = ((end - start) * H).min(n - start * H);
        let mut theta = 0.;
        let clocks: Vec<_> = (0..len)
            .map(|j| {
                theta += TAU / 24000. * interp(&fs, (j as f64 + 0.5) / 240. - 0.5);
                theta
            })
            .collect();
        let delay = if SOFT || depth > 0. {
            soft_pi::delay(&clocks, theta, start)
        } else {
            Vec::new()
        };
        let mut tone = vec![0.; len];
        let mut amp = vec![0.; run.len()];
        let mut phi = amp.clone();
        let top = (10900. / fs.iter().copied().fold(600., f64::min)) as usize;
        for k in 1..=top {
            for (i, m) in run.iter().enumerate() {
                let f = fs[i] * k as f64;
                let idx = erb(f, 28, 10800.).clamp(0., 27.);
                let j = idx as usize;
                let level = val(m[4 + j]) + (val(m[(5 + j).min(31)]) - val(m[4 + j])) * idx.fract();
                // Sustained /pi:/ only. Leave the phase model and air layer alone.
                // Gently lift a few very weak partials over the steady vowel.
                let level = if SOFT && f > 5500. {
                    let ease = |u: f64| {
                        let u = u.clamp(0., 1.);
                        u * u * (3. - 2. * u)
                    };
                    let weight = ease((f - 5500.) / 1250.)
                        * ease((10700. - f) / 2400.)
                        * ease((i as f64 - 4.) / 12.)
                        * ease(((run.len() - 1 - i) as f64 - 10.) / 17.);
                    let target = val(m[4]) - 51. - 5. * ((f - 7150.) / 2100.).powi(2)
                        + 5. * (fs[i] / 390.).min(1.).log10();
                    level + weight * (target - level).clamp(0., 26.)
                } else {
                    level
                };
                amp[i] = pow(level / 2.) * ((11000. - f) / 600.).clamp(0., 1.);
                let p = interp(&phases[start + i], f * 512. / 24000.)
                    + if k <= 8 {
                        (m[31 + k] as f64 / 128. - 1.) * PI
                    } else {
                        -PI / 2.
                    };
                phi[i] = if i == 0 {
                    p
                } else {
                    p + TAU * ((phi[i - 1] - p) / TAU).round()
                };
            }
            let ph = smooth(&phi, if k <= 5 { 0.45 } else { 1.05 });
            for j in 0..len {
                let u = (j as f64 + 0.5) / 240. - 0.5;
                let a = interp(&amp, u);
                if a > 0.000015 {
                    let phase = k as f64 * clocks[j] + interp(&ph, u);
                    let d = if SOFT {
                        soft_pi::shift(delay[j], k)
                    } else if depth > 0. && k > 6 {
                        upper_phase(delay[j].0, delay[j].1, k, depth)
                    } else {
                        0.
                    };
                    tone[j] += a * (phase + d).cos()
                }
            }
        }
        let mut knot = 0.;
        let mut wob = 0.;
        let mut target_wob = 0.;
        for j in 0..len {
            if clocks[j] > knot {
                knot += TAU;
                target_wob = rng.uniform_f64(-0.012, 0.012);
            }
            // Ease each cycle's amplitude change over ~1 ms.
            wob += (target_wob - wob) * 0.04;
            let fade = (PI / 2. * ((j.min(len - 1 - j) as f64 + 0.5) / 156.).min(1.))
                .sin()
                .powi(2);
            y[start * H + j] += (tone[j] * fade * (1. + wob)) as f32;
        }
        start = end;
    }
    y
}
// Err on the side of a conversational register. Avoid treating every question as surprise.
fn register(text: &str) -> usize {
    let s = text.trim();
    if [
        "あら",
        "アラ",
        "わあ",
        "ワア",
        "えっ",
        "エッ",
        "おお",
        "オオ",
        "すごい",
        "スゴイ",
    ]
    .iter()
    .any(|p| s.starts_with(p))
        || s.ends_with(['!', '！'])
    {
        2
    } else if [
        "それでは",
        "ソレデハ",
        "ソレデワ",
        "つぎの",
        "ツギノ",
        "ここで",
        "ココデ",
        "それでわ",
    ]
    .iter()
    .any(|p| s.starts_with(p))
    {
        0
    } else {
        1
    }
}
fn target(v: &str) -> [f64; 4] {
    match v {
        "a" => [935., 1640., 3430., 0.],
        "i" => [345., 2970., 3720., -2.],
        "e" => [625., 2430., 3400., -1.],
        "o" => [530., 980., 3120., -1.],
        "n" => [285., 1090., 2340., -6.],
        "b" => [240., 975., 2280., -10.],
        "y" => [320., 2900., 3750., -3.],
        "w" => [360., 830., 2660., -3.],
        _ => [405., 1520., 3000., -3.],
    }
}
fn envelope(h: f64, [a, b, c, _]: [f64; 4]) -> f64 {
    db(pow(-20. * (h.max(370.) / 370.).log2())
        + pow(-4. - 12. * bell(a, 320., 135.) - 14. * (1. + ((h - a) / 185.).powi(2)).log2())
        + pow(-11. - 4. * bell(b, 3000., 370.) - 13. * (1. + ((h - b) / 230.).powi(2)).log2())
        + pow(-22. - 7. * bell(b, 1150., 500.) - 12. * (1. + ((h - c) / 320.).powi(2)).log2())
        + pow(-33. - 12. * (1. + ((h - 4580.) / 550.).powi(2)).log2()))
}
const OPEN: [f64; 28] = [
    0., 0., 0., 0., 0., -1., -3., -5., -7., -7., -7., -10., -16., -18., -21., -32., -42., -47.,
    -45., -38., -42., -45., -50., -58., -64., -64., -63., -68.,
];
// Support the vowel body without changing pitch, air or the phase clock.
// The fundamental already dominates many frames. Prefer the second harmonic
// when it is weak, and bring in the third only in the lower register.
fn warmth(m: &mut Frame, grid: &[f64; 28], vowel: f64) {
    let f = hz(m);
    if f == 0. || vowel <= 0. {
        return;
    }
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let at = |freq| interp(&body, erb(freq, 28, 10800.));
    let gap = at(f) - at(2. * f);
    let support = (2.8 + 0.24 * gap).clamp(1.0, 5.8);
    for (j, &freq) in grid.iter().enumerate() {
        let k = freq / f;
        let lift = 0.55 * bell(k, 1., 0.28)
            + support * bell(k, 2., 0.34)
            + 2.4 * bell(k, 3., 0.38) * bell(freq, 720., 205.);
        let taper = ((1250. - freq) / 300.).clamp(0., 1.);
        m[4 + j] = q(body[j] + vowel * lift * taper);
    }
}

// Separate speaking pitch from the register centres used for spectral colour.
// Keep the low register and let emphasis rise smoothly into a soft ceiling.
fn mc_pitch(zone: usize, ratio: f64) -> f64 {
    let f = [254., 286., 318.][zone] * ratio.max(0.);
    if f > 340. {
        340. + 62. * ((f - 340.) / 62.).tanh()
    } else {
        f.max(180.)
    }
}

// Approximate lip spreading by shifting the upper vowel resonances.
// Leave the fundamental, vowel body and noise track alone.
fn smile(m: &mut Frame, h: &[f64; 28], amount: f64, release: f64) {
    if amount <= 0. || hz(m) == 0. {
        return;
    }
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    for (j, &u) in h.iter().enumerate() {
        if !(950.0..5200.).contains(&u) {
            continue;
        }
        let band = ((u - 950.) / 650.).min(1.) * ((5200. - u) / 1550.).min(1.);
        let spread = amount * band;
        let source = u / (1. + 0.052 * spread);
        let shifted = interp(&body, erb(source, 28, 10800.));
        let lift = spread * (2.9 * bell(u, 2480., 1000.) - 1.7 * release);
        let delta = (shifted - body[j] + lift).clamp(-2.5, 4.5);
        m[4 + j] = q(body[j] + delta);
    }
}

// Match the broad vowel colour only. Upper harmonics track rapid F0
// movement, so lifting individual lines there can sound like chirps.
fn talk_colour(m: &mut Frame, h: &[f64; 28], vowel: f64) {
    let f = hz(m);
    if f == 0. {
        return;
    }
    let reg = ((f - 235.) / 114.).clamp(0., 1.);
    let strength = 0.66 + 0.34 * vowel;
    for (j, &u) in h.iter().enumerate() {
        if m[4 + j] == 0 || u >= 3000. {
            continue;
        }
        let gain = -(1.6 + 1.2 * reg) * bell(u, 330., 180.)
            + (3.8 - 0.9 * reg) * bell(u, 1160., 330.)
            + (2.4 - 1.7 * reg) * bell(u, 1720., 320.);
        m[4 + j] = q(val(m[4 + j]) + strength * gain);
    }
}

// Gesture01: 7 snapshots of the 28 voiced ERB bands from the two
// /maN/ examples. No waveform, pitch, residual phase or noise data.
const MA: [[u8; 28]; 7] = [
    [
        135, 135, 135, 134, 126, 117, 108, 97, 88, 88, 82, 75, 83, 76, 55, 48, 49, 45, 40, 17, 26,
        27, 28, 2, 0, 0, 14, 0,
    ],
    [
        133, 133, 133, 133, 131, 129, 126, 125, 128, 134, 138, 130, 119, 118, 98, 78, 63, 61, 65,
        92, 76, 88, 63, 45, 17, 27, 49, 18,
    ],
    [
        136, 136, 136, 136, 135, 134, 133, 132, 132, 140, 150, 155, 146, 148, 133, 110, 97, 89, 87,
        108, 103, 106, 79, 61, 35, 38, 67, 34,
    ],
    [
        135, 135, 135, 135, 134, 134, 136, 138, 142, 147, 154, 159, 152, 149, 139, 116, 104, 96,
        98, 122, 113, 118, 88, 72, 36, 37, 70, 45,
    ],
    [
        138, 138, 138, 138, 138, 138, 140, 142, 148, 152, 150, 144, 136, 138, 126, 103, 93, 79, 79,
        104, 103, 111, 81, 59, 47, 36, 71, 59,
    ],
    [
        146, 146, 146, 146, 146, 142, 136, 130, 122, 116, 109, 102, 96, 103, 101, 81, 74, 69, 56,
        61, 60, 83, 56, 33, 26, 19, 42, 44,
    ],
    [
        147, 147, 147, 147, 147, 144, 139, 130, 121, 113, 107, 97, 86, 94, 100, 89, 73, 72, 58, 58,
        47, 78, 69, 22, 14, 4, 24, 39,
    ],
];

fn ma_colour(m: &mut Frame, step: f64, mix: f64) {
    let f = hz(m);
    if f == 0. || mix <= 0. {
        return;
    }
    let step = step.clamp(0., 6.);
    let k = (step as usize).min(5);
    let u = step - k as f64;
    let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let gesture: [f64; 28] =
        std::array::from_fn(|j| val(MA[k][j]) * (1. - u) + val(MA[k + 1][j]) * u);
    // Match harmonic energy at the host's F0; restrict large excursions.
    let level = energy(&body, f);
    let offset = level - energy(&gesture, f);
    let mut next = body;
    for j in 0..28 {
        let delta = (gesture[j] + offset - body[j]).clamp(-12., 12.);
        next[j] += mix * delta * if j < 18 { 0.58 } else { 0.22 };
    }
    let trim = level - energy(&next, f);
    for j in 0..28 {
        m[4 + j] = q(next[j] + trim);
    }
}

fn quiet_vowel(m: &mut Frame, mix: f64) {
    if hz(m) == 0. || mix <= 0. {
        return;
    }
    for air in &mut m[40..] {
        *air = q(val(*air) - 10. * mix);
    }
}

fn gestures(sc: &Control, rows: &mut [Frame], vowel: &[f64]) {
    for (idx, e) in sc.events.iter().enumerate() {
        if e.devoiced || e.v.is_none() || e.e <= e.c_end {
            continue;
        }
        let ma = e.c == C::M && !e.pal && e.v.map(|v| v.as_str()) == Some("a");
        let nasal = sc
            .events
            .get(idx + 1)
            .is_some_and(|n| n.kind == MoraKind::N);
        let last = ((e.e * 100.).ceil() as usize).min(rows.len());
        for i in (e.a * 100.) as usize..last {
            let t = (i as f64 + 0.5) * 0.01;
            if t < e.a || t >= e.e {
                continue;
            }
            if ma && e.c_end > e.a {
                let step = if t < e.c_end {
                    (t - e.a) / (e.c_end - e.a)
                } else {
                    let open = (t - e.c_end) / (e.e - e.c_end);
                    1. + open * if nasal { 5. } else { 3. }
                };
                let mix = ((t - e.a).min(e.e - t) / 0.025).clamp(0., 1.);
                ma_colour(&mut rows[i], step, mix);
            }
            // Protect consonants and both sides of the vowel boundary.
            let inside = (t - e.c_end).min(e.e - t);
            let mix = ((inside - 0.015) / 0.025).clamp(0., 1.);
            quiet_vowel(&mut rows[i], mix * vowel[i]);
        }
    }
}

// Place cues live around the release. Keep the existing score clock,
// voiced/unvoiced decisions and the dictionary's /ma/ envelope.
fn articulation(c: C, dt: f64, duration: f64, f2: f64) -> (f64, f64, f64) {
    if duration <= 0. || dt < -duration || dt >= 0.040 {
        return (f2, 0., 0.);
    }
    let locus = match c {
        C::M | C::B | C::P => 850.,
        C::N | C::D | C::T | C::R => 1830.,
        C::K | C::G => (f2 + 380.).min(2700.),
        _ => return (f2, 0., 0.),
    };
    // Approach the constriction then release into the vowel.
    let span = if dt < 0. { duration.min(0.035) } else { 0.040 };
    let weight = (1. - dt.abs() / span).max(0.);
    let colour = f2 + 0.42 * weight * (locus - f2);
    if dt >= 0. {
        return (colour, 0., 0.);
    }
    if c == C::R {
        let tap = bell(dt, -duration * 0.5, 0.007);
        return (colour, 0., -4. * tap);
    }
    if !matches!(c, C::K | C::G | C::P | C::B | C::T | C::D) {
        return (colour, 0., 0.);
    }
    let release = bell(dt, -0.016, 0.008);
    let closure = ((-dt - 0.024) / 0.012).clamp(0., 1.);
    let air = 2.5 * release - 4. * closure;
    (colour, air, -2. * closure)
}

// Preserve the fricative tail into the vowel. Only affricates need a
// quiet closure before the hiss. Work in relative time for fast speech.
fn sibilant_db(c: C, phase: f64) -> f64 {
    if !(0.0..1.0).contains(&phase) {
        return 0.;
    }
    match c {
        C::Ch | C::Ts => -7. * (1. - (phase / 0.64).min(1.).powi(2)).powi(2),
        C::S | C::Sh => {
            let ease = -2.5 * bell(phase, 0., 0.23);
            ease + 1.5 * bell(phase, 0.75, 0.14)
        }
        _ => 0.,
    }
}

// A moraic nasal anticipates the next closure. These are partial F2
// targets for this voice, not transcriptions of the following vowel.
fn nasal_f2(place: Option<Place>, phase: f64) -> f64 {
    let base = target("n")[1];
    let goal = match place {
        Some(Place::Lab) => 890.,
        Some(Place::Alv) => 1480.,
        Some(Place::Pal) => 1750.,
        Some(Place::VelA) => 1290.,
        Some(Place::Vel) => 1420.,
        Some(Place::VelF) => 1590.,
        _ => return base,
    };
    let u = (phase / 0.72).clamp(0., 1.);
    base + (goal - base) * u * u * (3. - 2. * u)
}

// Partial adjustment to the guide spectrum. Keep the central portion
// of the frication distinct and taper to zero at both boundaries.
fn breath_colour(c: C, v: &str, pal: bool, phase: f64) -> (f64, f64) {
    if !(0.0..1.0).contains(&phase) {
        return (0., 0.);
    }
    let mix = (PI * phase).sin();
    match c {
        C::H if pal || v == "i" => (3300., 3. * mix),
        C::H if v == "a" => (1640., 1.8 * mix),
        C::H if v == "o" => (1150., 1.8 * mix),
        C::H if v == "e" => (2430., 1.2 * mix),
        C::F if v == "u" && !pal => (5200., -3.5 * mix),
        _ => (0., 0.),
    }
}

// One articulation per event. No frame indices or clock in this description.
// The caller maps the consonant to [0,1) and the vowel to [1,2].
#[derive(Clone, Copy)]
enum Gesture {
    Glide { from: [f64; 4], to: [f64; 4] },
    Buzz { closure: f64 },
}

impl Gesture {
    fn plan(c: C, v: &str, phrase_start: bool) -> Option<Self> {
        match c {
            C::Y | C::W => Some(Self::Glide {
                from: target(if c == C::Y { "y" } else { "w" }),
                to: target(v),
            }),
            C::Z | C::J => Some(Self::Buzz {
                closure: if phrase_start { 4. } else { 1.5 },
            }),
            _ => None,
        }
    }

    fn apply(self, phase: f64, form: &mut [f64; 4], air: &mut f64) {
        match self {
            Self::Glide { from, to } if (0.0..1.30).contains(&phase) => {
                // Retain the glide into the vowel, then meet the vowel at zero slope.
                let u = ((phase - 0.58) / 0.72).clamp(0., 1.);
                let open = u * u * (3. - 2. * u);
                for j in 0..4 {
                    form[j] = from[j] + open * (to[j] - from[j]);
                }
            }
            Self::Buzz { closure } if (0.0..1.0).contains(&phase) => {
                // Ease friction while retaining the periodic part of voiced Z/J.
                let pulse = (PI * phase).sin();
                *air -= closure * pulse * (1. - phase);
                form[3] += 2. * pulse;
            }
            _ => {}
        }
    }
}

// Read-only score lanes used by both Astra resolvers. MC runs on KUDA's
// clock with a PCM guide. Solo builds only these lanes on its own 10 ms clock.
struct Control<'a> {
    events: &'a [crate::kuda::MoraEvent],
    fpz: f64,
    f0_fr: &'a [f64],
    vo_sm: &'a [f64],
    fric_sm: &'a [f64],
    burst_sm: &'a [f64],
    rd_sm: &'a [f64],
    chink_sm: &'a [f64],
    p_lung_sm: &'a [f64],
}

fn resolve(sc: &Control, native: Option<&[f32]>, zone: usize) -> Option<Vec<Frame>> {
    let count = native.map_or(sc.f0_fr.len(), |x| x.len().div_ceil(H));
    let h = grid::<28>(10800.);
    let g = grid::<12>(11000.);
    let sample = |s: &[f64], i: usize| interp(s, (i as f64 + 0.5) * 0.01 / sc.fpz - 0.5);
    let mut form = vec![target("b"); count];
    let mut motion = vec![0.; count];
    let mut vowel = motion.clone();
    let mut plosive = motion.clone();
    let mut breath = vec![(0., 0.); count];
    let mut release_db = motion.clone();
    let mut closure_db = motion.clone();
    let mut spread = motion.clone();
    let mut phrase_start = 0.;
    let mut air = vec![[-95.; 12]; count];
    let mut vo = vec![0.; count];
    for e in sc.events {
        if matches!(e.kind, MoraKind::Pau | MoraKind::Q) {
            continue;
        }
        if e.is_phrase_start {
            phrase_start = e.a;
        }
        let v = if e.kind == MoraKind::N {
            "n"
        } else {
            e.v.map(|v| v.as_str()).unwrap_or("u")
        };
        let b = e.c_end;
        let plan = if b > e.a && e.e > b && e.v.is_some() && !e.devoiced {
            Gesture::plan(e.c, v, e.is_phrase_start)
        } else {
            None
        };
        for i in (e.a * 100.) as usize..((e.e * 100.).ceil() as usize).min(count) {
            let t = (i as f64 + 0.5) * 0.01;
            if t < e.a || t >= e.e {
                continue;
            }
            vo[i] = sample(sc.vo_sm, i);
            form[i] = target(v);
            if e.kind == MoraKind::N {
                let phase = (t - e.a) / (e.e - e.a);
                form[i][1] = nasal_f2(e.n_place, phase);
            }
            let cons = t < b;
            if matches!(e.c, C::K | C::P | C::T | C::G | C::B | C::D | C::Ch | C::Ts) {
                plosive[i] = bell(t, b - 0.018, 0.012)
            }
            if cons {
                motion[i] = 1.;
                match e.c {
                    C::N | C::M => form[i] = target("n"),
                    C::G | C::D | C::B | C::J | C::Z => form[i] = target("b"),
                    C::Y => form[i] = target("y"),
                    C::W => form[i] = target("w"),
                    C::R => {
                        form[i] = [440., 1750., 2550., -6.];
                        vo[i] *= 0.44
                    }
                    _ => {}
                }
                let center = match e.c {
                    C::S => 7900.,
                    C::Sh => 5100.,
                    C::Ch => 5050.,
                    C::Ts => 7300.,
                    C::J => 4850.,
                    C::Z => 6500.,
                    C::H => 2400.,
                    C::F => 1800.,
                    C::K => {
                        if matches!(v, "a" | "i" | "e") {
                            3050.
                        } else {
                            1850.
                        }
                    }
                    C::G => 2380.,
                    C::T => 5450.,
                    C::D => 3700.,
                    C::B => 1100.,
                    C::P => 1300.,
                    _ => 0.,
                };
                if center > 0. {
                    let mut strength =
                        (1.16 * sample(sc.fric_sm, i) + 1.8 * sample(sc.burst_sm, i)).min(1.);
                    strength =
                        strength.max(if matches!(e.c, C::K | C::G | C::T | C::D | C::B | C::P) {
                            0.88 * bell(t, b - 0.016, 0.008)
                        } else {
                            0.65 * (PI * (t - e.a) / (b - e.a)).sin()
                        });
                    let width = if matches!(e.c, C::S | C::Sh | C::Ch | C::Ts | C::J | C::Z) {
                        0.5
                    } else {
                        0.84
                    };
                    for j in 0..12 {
                        let mut z = -44. + 2. * db(strength.max(0.002))
                            - 10. * ((g[j] / center).log2() / width).powi(2);
                        if matches!(e.c, C::H | C::F) {
                            z = z.max(-52. - 13. * (g[j] / target(v)[1]).log2().abs())
                        }
                        air[i][j] = z;
                    }
                }
            } else if e.devoiced {
                vo[i] = 0.;
                motion[i] = 1.;
                for j in 0..12 {
                    air[i][j] =
                        -57. - 14. * (g[j] / if v == "i" { 3000. } else { 1600. }).log2().abs()
                }
            } else if e.kind != MoraKind::N {
                vowel[i] = 1.;
                // Ease into each greeting, relax on rounded vowels, smile
                // again just before the last vowel trails off.
                let opening = bell(t - phrase_start, 0.21, 0.16);
                let closing = if e.is_phrase_end {
                    bell(e.e - t, 0.085, 0.07)
                } else {
                    0.
                };
                let lips = match v {
                    "o" | "u" => 0.48,
                    "i" => 0.8,
                    _ => 1.,
                };
                spread[i] = lips * (0.70 + 0.38 * opening + 0.40 * closing).min(1.1);
            }
            if !e.pal && e.v.is_some() && e.kind != MoraKind::N {
                let (f2, burst, closure) = articulation(e.c, t - b, b - e.a, form[i][1]);
                form[i][1] = f2;
                release_db[i] = burst;
                closure_db[i] = closure;
            }
            if cons {
                let phase = (t - e.a) / (b - e.a);
                breath[i] = breath_colour(e.c, v, e.pal, phase);
                release_db[i] += sibilant_db(e.c, phase);
                if native.is_none() {
                    // Solo supplies its own breath and burst envelopes.
                    release_db[i] += match e.c {
                        C::F => 7. * (PI * phase).sin(),
                        C::H => -5. * (PI * phase).sin(),
                        C::P => 6. * bell(t, b - 0.016, 0.011),
                        _ => 0.,
                    };
                }
            }
            if let Some(action) = plan {
                let phase = if cons {
                    (t - e.a) / (b - e.a)
                } else {
                    1. + (t - b) / (e.e - b)
                };
                action.apply(phase, &mut form[i], &mut release_db[i]);
            }
            if e.pal && (b - 0.016..b + 0.024).contains(&t) {
                form[i] = target("y")
            }
        }
    }
    for j in 0..4 {
        let v = smooth(&form.iter().map(|z| z[j]).collect::<Vec<_>>(), 1.12);
        for i in 0..count {
            form[i][j] = v[i]
        }
    }
    let valid: Vec<_> = (0..count).filter(|&i| vo[i] > 0.105).collect();
    if valid.len() < 4 {
        return None;
    }
    let center = median(valid.iter().map(|&i| sample(sc.f0_fr, i)).collect());
    if !(70.0..600.).contains(&center) {
        return None;
    }
    let edge = smooth(
        &vo.iter()
            .map(|&v| if v > 0.105 { 1. } else { 0. })
            .collect::<Vec<_>>(),
        1.1,
    );
    let mut rows = vec![[0; 52]; count];
    let mut rng = Rng::new(327);
    let (mut pos, mut vel) = (0., 0.);
    for i in 0..count {
        let drive = rng.uniform_f64(-1., 1.) + rng.uniform_f64(-1., 1.) + rng.uniform_f64(-1., 1.);
        vel += 0.01 * (930. * (drive - pos) - 30. * vel);
        pos += 0.01 * vel;
        let m = &mut rows[i];
        m[2] = 128;
        m[3] = 18;
        m[32..40].copy_from_slice(&[128, 239, 36, 63, 175, 200, 15, 52]);
        if vo[i] > 0.105 {
            let wob = pos.tanh();
            let f =
                (327. * (sample(sc.f0_fr, i) / center).powf(0.83) * 2f64.powf(wob * 49. / 1200.))
                    .clamp(175., 493.);
            set(m, f);
            let [a, b, c, offset] = form[i];
            let amp = -16.4
                + closure_db[i]
                + offset
                + 2. * db(vo[i])
                + 0.9 * db(sample(sc.p_lung_sm, i).clamp(0.19, 2.))
                + 1.3 * wob
                - 10. * (1. - edge[i]);
            let mut body = h.map(|z| envelope(z, form[i]));
            let base = interp(&body, erb(f, 28, 10800.));
            let opened = 0.68 * bell(a, 935., 150.) * bell(b, 1640., 330.);
            for j in 0..28 {
                let mut z = body[j] - base;
                if a < 320. {
                    z -= 12. * ((h[j] - 420.) / 320.).clamp(0., 1.)
                }
                body[j] = (if h[j] < 280. { 0. } else { z.max(-63.) }) * (1. - opened)
                    + opened * OPEN[j]
                    - ((sample(sc.rd_sm, i) - 1.4) * 5.).clamp(-3., 6.) * (h[j] / 2600.).min(1.);
            }
            let norm = energy(&body, f);
            for j in 0..28 {
                m[4 + j] = q(amp + body[j] - norm)
            }
            for j in 0..12 {
                air[i][j] = air[i][j].max(
                    amp - 51. + 6. * bell(g[j], b, 480.) + 3. * bell(g[j], c, 730.)
                        - (g[j] - 4000.).max(0.) / 550.
                        + (24. * (sample(sc.chink_sm, i) - 0.09)).clamp(-3., 3.),
                );
            }
        }
        for j in 0..12 {
            m[40 + j] = q(air[i][j])
        }
    }
    // Recover local emphasis and consonant cues from the native guide.
    let gain = if let Some(x) = native {
        // Keep the guide calibration independent of playback edge shaping.
        let first = render_mode::<false>(&rows, x.len());
        let diff: Vec<_> = x
            .chunks(H)
            .zip(first.chunks(H))
            .map(|(a, b)| level(a) - level(b))
            .collect();
        let mid = median(valid.iter().map(|&i| diff[i]).collect());
        smooth(
            &diff
                .iter()
                .map(|&d| (d - mid).clamp(-10., 10.))
                .collect::<Vec<_>>(),
            0.95,
        )
    } else {
        vec![0.; count]
    };
    let near = smooth(&motion, 1.15);
    let w = smooth(&vowel, 1.2);
    let mut onset = vec![0.; count];
    let mut end = onset.clone();
    let mut a = 0;
    while a < count {
        if hz(&rows[a]) == 0. {
            a += 1;
            continue;
        }
        let mut b = a + 1;
        while b < count && hz(&rows[b]) > 0. {
            b += 1
        }
        let release = b - a >= 6 && rows[b..(b + 11).min(count)].iter().all(|m| hz(m) == 0.);
        for i in a..b {
            if b - a >= 5 {
                onset[i] = (-((i - a) as f64) / 2.2).exp()
            }
            if release {
                end[i] = (-((b - 1 - i) as f64) / 4.6).exp()
            }
        }
        a = b;
    }
    for (i, m) in rows.iter_mut().enumerate() {
        let f = hz(m);
        if f == 0. && motion[i] == 0. {
            continue;
        }
        let spectrum = native.map(|x| guide(x, i));
        if f > 0. {
            let df = sample(sc.f0_fr, i);
            let mut body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
            if let Some(spectrum) = spectrum
                .as_ref()
                .filter(|_| df > 70. && (df - f).abs() < 100.)
            {
                let delta: [f64; 28] = std::array::from_fn(|j| {
                    let k = (h[j] / df).round().max(1.);
                    interp(spectrum, k * df / 46.875) - body[j]
                });
                let offset = median(delta[..6].to_vec());
                for j in 0..28 {
                    body[j] += (0.24 + 0.4 * near[i]) * (delta[j] - offset).clamp(-12., 12.)
                }
            }
            for j in 0..28 {
                body[j] = val(q(body[j]
                    + 0.64 * gain[i]
                    + vowel[i]
                        * (2.6 * bell(h[j], 2550., 1250.)
                            + 1.2 * bell(h[j], 1300., 400.))));
            }
            // Bloom: open vowels, ease into each voiced run, and release at phrase ends.
            let cents = 110.4 * (f / 327.).log2() - 77. * onset[i] + 39. * end[i];
            let nf = f * 2f64.powf(cents / 1200.);
            set(m, nf);
            let z = h.map(|u| {
                let tilt = w[i]
                    * (3.8 * bell(u, 3430., 1050.)
                        - 1.9 * bell(u, 990., 440.)
                        - 3. * bell(u, 6600., 1750.));
                interp(
                    &body,
                    erb(
                        u / (1. + w[i] * (0.028 + 0.056 * bell(u, 2440., 1400.))),
                        28,
                        10800.,
                    ),
                ) + tilt
            });
            let adj = energy(&body, f) - energy(&z, nf) - 4.5 * end[i];
            for j in 0..28 {
                m[4 + j] = q(z[j] + adj)
            }
        }
        for j in 0..12 {
            let mut d = val(m[40 + j]);
            if let Some(spectrum) = spectrum.as_ref().filter(|_| motion[i] > 0.) {
                let u = g[j] / 46.875;
                let donor = db((pow(interp(spectrum, u - 1.))
                    + 2. * pow(interp(spectrum, u))
                    + pow(interp(spectrum, u + 1.)))
                    / 4.);
                if f == 0. {
                    d = db(0.36 * pow(d) + 0.64 * pow(donor))
                } else if g[j] > 1200. {
                    d += 0.4 * (donor - d).clamp(-5., 6.)
                }
            }
            let (focus, mix) = breath[i];
            if mix != 0. {
                let width = if mix < 0. { 2200. } else { 750. };
                let gate = ((d + 80.) * 0.05).clamp(0., 1.);
                d += mix * gate * bell(g[j], focus, width);
            }
            // Do not turn near-silent bins into a broadband burst.
            let cue = release_db[i] * ((d + 80.) / 20.).clamp(0., 1.);
            m[40 + j] = q(d
                + cue
                + (0.288 * gain[i]).clamp(-3., 3.)
                + plosive[i] * 3. * bell(g[j], 3800., 2800.)
                + w[i] * (3. + 4. * end[i]) * bell(g[j], 3400., 2200.));
        }
    }
    // Transfer relative colour across registers while keeping within-line intonation.
    let peak = |m: &Frame| val(*m[4..32].iter().max().unwrap());
    let strong: Vec<_> = valid
        .iter()
        .copied()
        .filter(|&i| peak(&rows[i]) > -42.5 && (145.0..560.).contains(&hz(&rows[i])))
        .collect();
    if strong.is_empty() {
        return None;
    }
    let base = median(strong.iter().map(|&i| hz(&rows[i])).collect());
    let baseline: [f64; 40] = std::array::from_fn(|j| {
        let ids = if j < 28 { &strong } else { &valid };
        median(
            ids.iter()
                .map(|&i| val(rows[i][if j < 28 { 4 + j } else { 12 + j }]) - peak(&rows[i]))
                .collect(),
        )
    });
    let spread = smooth(&spread, 2.2);
    for i in valid {
        let m = &mut rows[i];
        let f = mc_pitch(zone, hz(m) / base);
        set(m, f);
        let weights = CENTERS.map(|c| bell(f, c, 64.));
        let sum = weights.iter().sum::<f64>();
        let adj: [f64; 40] = std::array::from_fn(|j| {
            let cap = if j < 28 { 10. } else { 7. };
            ((0..3).map(|k| weights[k] * PROFILE[k][j]).sum::<f64>() / sum - baseline[j])
                .clamp(-cap, cap)
        });
        for (j, v) in smooth(&adj[..28], 0.68).iter().enumerate() {
            m[4 + j] = q(val(m[4 + j]) + 0.58 * v)
        }
        for j in 0..12 {
            m[40 + j] = q(val(m[40 + j]) + 0.45 * adj[28 + j])
        }
        warmth(m, &h, w[i]);
        smile(m, &h, spread[i] * w[i], end[i]);
        talk_colour(m, &h, w[i]);
    }
    gestures(sc, &mut rows, &vowel);
    Some(rows)
}

// Ride the slower changes in voiced energy, leaving the individual
// glottal cycles intact. Silence and frication never ask for gain.
fn steady_distance(rows: &[Frame], y: &mut [f32]) {
    let levels: Vec<_> = y.chunks(H).map(level).collect();
    let voiced: Vec<_> = rows
        .iter()
        .zip(&levels)
        .filter_map(|(m, &db)| (hz(m) > 0. && db > -65.).then_some(db))
        .collect();
    if voiced.len() < 12 {
        return;
    }
    let reference = median(voiced);
    let control: Vec<_> = rows
        .iter()
        .zip(&levels)
        .map(|(m, &db)| {
            if hz(m) == 0. {
                return 0.;
            }
            let gate = ((db - reference + 22.) / 12.).clamp(0., 1.);
            gate * ((reference - db) * 0.46).clamp(-3.5, 3.)
        })
        .collect();
    // 10 ms frames, 35 ms smoothing. Interpolate through consonant
    // boundaries so gain changes cannot introduce waveform steps.
    let gains: Vec<_> = smooth(&control, 3.5)
        .into_iter()
        .map(|db| 10f64.powf(db / 20.))
        .collect();
    for (j, s) in y.iter_mut().enumerate() {
        *s *= interp(&gains, (j as f64 + 0.5) / H as f64 - 0.5) as f32;
    }
}

// Pitch only, 10 ms per knot, Hz x 32.
const CALL: [u16; 49] = [
    9267, 9341, 9416, 9493, 9572, 9652, 9733, 9816, 9899, 9982, 10073, 10164, 10254, 10345, 10436,
    10527, 10642, 10776, 10924, 11082, 11245, 11407, 11563, 11715, 11890, 12077, 12260, 12422,
    12547, 12617, 12617, 12548, 12428, 12275, 12108, 11943, 11789, 11593, 11375, 11165, 10994,
    10893, 10894, 10999, 11171, 11371, 11560, 11716, 11888,
];
const ANSWER: [u16; 73] = [
    8522, 8522, 8599, 8696, 8803, 8909, 9000, 9079, 9154, 9229, 9306, 9388, 9479, 9581, 9698, 9846,
    9995, 10143, 10292, 10440, 10588, 10737, 10885, 11034, 11182, 11330, 11479, 11627, 11776,
    11924, 11991, 11983, 11861, 11660, 11426, 11203, 11024, 10844, 10657, 10472, 10343, 10214,
    10084, 9955, 9826, 9771, 9726, 9686, 9651, 9616, 9580, 9541, 9506, 9473, 9440, 9405, 9367,
    9322, 9267, 9192, 9101, 8999, 8892, 8787, 8690, 8606, 8540, 8478, 8420, 8365, 8314, 8268, 8226,
];
// Two short phrases share one pitch centre. Let the first rise later
// and the second settle. Transfer less when the durations differ from
// the hand-drawn example. Keep questions and automatic breaths intact.
fn paired_pitch(rows: &mut [Frame], sc: &Score, text: &str) {
    if text.trim_end().ends_with(['?', '？'])
        || !sc.auto_breaths.is_empty()
        || std::env::var("KOE_SWEET08").as_deref() == Ok("0")
        || std::env::var("KOE_SWEET05").as_deref() == Ok("0")
    {
        return;
    }
    let mut parts = sc
        .events
        .split(|e| e.kind == MoraKind::Pau)
        .filter(|p| !p.is_empty());
    let (Some(first), Some(last), None) = (parts.next(), parts.next(), parts.next()) else {
        return;
    };
    let mut points = Vec::new();
    let mut mismatch = 0.0_f64;
    for (part, line) in [(first, &CALL[..]), (last, &ANSWER[..])] {
        if part
            .iter()
            .filter(|e| e.kind == MoraKind::Cv && !e.devoiced)
            .count()
            < 2
        {
            return;
        }
        let at = |sec: f64| ((sec * 100. - 0.5).ceil() as usize).min(rows.len());
        let lo = at(part[0].a);
        let hi = at(part[part.len() - 1].e);
        let len = hi.saturating_sub(lo);
        if !(30..=120).contains(&len) {
            return;
        }
        mismatch = mismatch.max((len as f64 / line.len() as f64).ln().abs());
        let prev = points.len();
        for (j, m) in rows[lo..hi].iter().enumerate() {
            let f = hz(m);
            if f == 0. {
                continue;
            }
            let x = (j * (line.len() - 1)) as f64 / (len - 1) as f64;
            let i = x as usize;
            let a = line[i] as f64;
            let b = line[(i + 1).min(line.len() - 1)] as f64;
            points.push((lo + j, f, (a + (b - a) * x.fract()) / 32.));
        }
        if points.len() - prev < 15 {
            return;
        }
    }
    let blend = 0.38 + 0.62 * (-(mismatch / 0.24).powi(2)).exp();
    let center = median(points.iter().map(|p| p.1).collect());
    for (_, f, to) in &mut points {
        *to = *f * (*to / *f).powf(blend);
    }
    let gain = center / median(points.iter().map(|p| p.2).collect());
    for (i, _, to) in points {
        set(&mut rows[i], (to * gain).clamp(190., 425.));
    }
}

// Match the 60-of-136 listening loop. Sample whole KOE1 rows uniformly,
// keeping both endpoints. Midpoint ties belong to the earlier row.
fn thin_mc(rows: &mut [Frame]) {
    let n = rows.len();
    if n <= 2 {
        return;
    }
    let count = ((n * 60 + 68) / 136).max(2);
    let mut left = 0;
    let mut start = 0;
    for j in 1..count {
        let right = (j * (n - 1) + (count - 1) / 2) / (count - 1);
        let end = (left + right) / 2 + 1;
        let selected = rows[left];
        rows[start..end].fill(selected);
        start = end;
        left = right;
    }
    let last = rows[left];
    rows[start..].fill(last);
}

#[test]
fn mc_loop_keeps_sixty_complete_rows_and_the_clock() {
    let mut rows: Vec<Frame> = (0..136).map(|i| [i; 52]).collect();
    thin_mc(&mut rows);
    let kept: Vec<_> = (0..60).map(|i| (135 * i + 29) / 59).collect();
    for (i, row) in rows.iter().enumerate() {
        let nearest = kept.iter().copied().min_by_key(|&k| i.abs_diff(k)).unwrap();
        assert_eq!(*row, [nearest as u8; 52]);
    }
    rows.dedup();
    assert_eq!(rows.len(), 60);
    for n in 0..=2 {
        thin_mc(&mut rows[..n]);
    }
}

pub(super) fn voice(sc: &Score, x: &[f32], text: &str) -> Option<Vec<f32>> {
    if x.is_empty()
        || x.len() > 30 * 24000
        || sc.f0_fr.is_empty()
        || !x.iter().all(|s| s.is_finite())
    {
        return None;
    }
    let controls = Control {
        events: &sc.events,
        fpz: sc.fpz,
        f0_fr: &sc.f0_fr,
        vo_sm: &sc.vo_sm,
        fric_sm: &sc.fric_sm,
        burst_sm: &sc.burst_sm,
        rd_sm: &sc.rd_sm,
        chink_sm: &sc.chink_sm,
        p_lung_sm: &sc.p_lung_sm,
    };
    let mut rows = resolve(&controls, Some(x), register(text))?;
    phrase_arcs(&mut rows, &sc.events);
    clear_vowels(&mut rows, &sc.events);
    sweet05::apply(&mut rows, sc, text);
    paired_pitch(&mut rows, sc, text);
    sweet09::apply(&mut rows, sc, x);
    // Sweet 13 starts from 09. Never stack the two voice designs.
    let style = std::env::var("KOE_SWEET13").unwrap_or_default();
    if style == "0"
        || [
            "KOE_SWEET05",
            "KOE_SWEET09",
            "KOE_SWEET10",
            "KOE_SWEET11",
            "KOE_SWEET12",
        ]
        .iter()
        .any(|key| std::env::var(key).as_deref() == Ok("0"))
    {
        sweet10::apply(&mut rows, sc);
        sweet11::apply(&mut rows, sc);
        sweet12::apply(&mut rows, sc);
    } else if style != "09" {
        let cues: Vec<_> = sc
            .events
            .iter()
            .map(|e| sweet13::Cue {
                start: e.a,
                vowel: e.c_end,
                end: e.e,
                voiced: !e.devoiced && e.v.is_some(),
                stop: matches!(e.c, C::K | C::T),
                pause: e.kind == MoraKind::Pau,
                front: matches!(e.v.map(|v| v.as_str()), Some("e" | "i")),
                address: matches!(e.raw.as_str(), "ネ" | "ヨ" | "ね" | "よ"),
            })
            .collect();
        sweet13::speak(&mut rows, &cues, text, &grid::<28>(10800.), energy);
        if std::env::var("KOE_SWEET13_AIR").as_deref() != Ok("0") {
            sweet10::vowel_air(&mut rows, sc);
        }
    }
    if std::env::var("KOE_MC_THIN").as_deref() != Ok("0") {
        thin_mc(&mut rows);
    }
    let mut y = render_mc(&rows, x.len());
    steady_distance(&rows, &mut y);
    let peak = y.iter().map(|z| z.abs()).fold(0f32, f32::max);
    if peak < 1e-5 || !y.iter().all(|s| s.is_finite()) {
        return None;
    }
    let scale = (10f32.powf(((level(x) - level(&y)) / 20.) as f32))
        .clamp(0.05, 8.)
        .min(0.92 / peak);
    for z in &mut y {
        *z *= scale
    }
    Some(y)
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_phrases_retain_the_clock_and_all_nonpitch_fields() {
        use crate::kuda::score::{build_score, ScoreOptions};
        let line = "おかえり。まってたよ。";
        let sc = build_score(line, &ScoreOptions::default());
        let mut rows = vec![[113; 52]; 500];
        for row in &mut rows {
            set(row, 305.);
        }
        set(&mut rows[55], 0.);
        let old = rows.clone();
        paired_pitch(&mut rows, &sc, line);
        assert_ne!(rows, old);
        assert_eq!(rows[55], old[55]);
        for (a, b) in rows.iter().zip(&old) {
            assert_eq!(a[2..], b[2..]);
            assert!(hz(a) == 0. || (190.0..=425.0).contains(&hz(a)));
        }
    }

    #[test]
    fn paired_pitch_skips_questions_other_phrase_counts_and_breaths() {
        use crate::kuda::score::{build_score, ScoreOptions};
        let mut rows = vec![[99; 52]; 500];
        for row in &mut rows {
            set(row, 290.);
        }
        let old = rows.clone();
        for line in ["おかえり。", "おかえり。まってたよ？", "ただいま。おかえり。ありがとう。"] {
            let sc = build_score(line, &ScoreOptions::default());
            paired_pitch(&mut rows, &sc, line);
            assert_eq!(rows, old);
        }
        let line = "ただいま。おかえり。";
        let mut sc = build_score(line, &ScoreOptions::default());
        sc.auto_breaths.push((1., 1.29));
        paired_pitch(&mut rows, &sc, line);
        assert_eq!(rows, old);
    }

    #[test]
    fn phase_motion_protects_core_and_limits_upper_band() {
        for k in 1..=6 {
            assert_eq!(upper_phase(600., 0.79, k, 1.75), 0.);
        }
        assert_eq!(upper_phase(260., 0.79, 10, 1.75), 0.);
        let high = upper_phase(300., 0.79, 16, 1.75);
        assert!(high > 1.3 && high < 1.383);
        assert!(upper_phase(300., 0.79, 11, 1.75) < high);
        assert_eq!(upper_phase(300., -0.79, 16, 1.75), -high);
    }

    #[test]
    fn phase_motion_repeats_and_leaves_unvoiced_audio_intact() {
        let mut m = [0; 52];
        m[2] = 128;
        m[40..].fill(21);
        let mut rows = [m; 24];
        for r in &mut rows[4..18] {
            set(r, 330.);
            r[4..32].fill(94);
        }
        let n = rows.len() * H;
        let baseline = render_air::<false>(&rows, n, true);
        let y = render_motion::<false>(&rows, n, true, 1.75);
        assert_eq!(y.len(), n);
        assert_eq!(y, render_motion::<false>(&rows, n, true, 1.75));
        assert_eq!(y[..4 * H], baseline[..4 * H]);
        assert_eq!(y[18 * H..], baseline[18 * H..]);
        assert_ne!(y, baseline);
    }
    #[test]
    fn vowel_balance_spreads_a_lone_partial_and_keeps_power() {
        let h = grid::<28>(10800.);
        let mut m = [0; 52];
        set(&mut m, 320.);
        for (j, &f) in h.iter().enumerate() {
            m[4 + j] = q(-42. + 32. * bell(f, 320., 95.));
        }
        let old = m;
        vowel_balance(&mut m, &h, 1.);
        let body = |m: &Frame| m[4..32].iter().copied().map(val).collect::<Vec<_>>();
        let (a, b) = (body(&old), body(&m));
        let contrast = |x: &[f64]| interp(x, erb(320., 28, 10800.)) - interp(x, erb(640., 28, 10800.));
        assert!(contrast(&b) < contrast(&a) - 3.);
        assert!((energy(&b, 320.) - energy(&a, 320.)).abs() <= 0.26);
        assert_eq!(m[..4], old[..4]);
        assert_eq!(m[32..], old[32..]);
    }
    #[test]
    fn vowel_smoothing_keeps_boundaries_and_gaps() {
        let h = grid::<28>(10800.);
        let mut rows = [[117; 52]; 11];
        for m in &mut rows {
            set(m, 240.);
        }
        set(&mut rows[3], 265.);
        set(&mut rows[7], 0.);
        let before = rows;
        smooth_vowel(&mut rows, &h);
        for i in [0, 6, 7, 8, 10] {
            assert_eq!(rows[i], before[i]);
        }
        assert!(hz(&rows[3]) < 265. && hz(&rows[3]) > 260.);
        assert_eq!(hz(&rows[5]), 240.);
        for (a, b) in rows.iter().zip(before) {
            assert_eq!(a[2..4], b[2..4]);
            assert_eq!(a[32..], b[32..]);
        }
    }

    #[test]
    fn arc55_only_changes_pitch_and_keeps_the_register() {
        let mut rows = [[93; 52]; 100];
        for (i, m) in rows.iter_mut().enumerate() {
            set(m, if (42..48).contains(&i) { 0. } else { 280. });
        }
        let before = rows;
        arc55(&mut rows);
        assert!(hz(&rows[38]) > 340. && hz(&rows[95]) < 240.);
        let mut total = 0.;
        for (a, b) in rows.iter().zip(before) {
            assert_eq!(a[2..], b[2..]);
            if hz(&b) == 0. {
                assert_eq!(hz(a), 0.);
            } else {
                total += (hz(a) / hz(&b)).log2();
            }
        }
        assert!((1200. * total / 94.).abs() < 0.1);
    }

    #[test]
    fn arc55_handles_short_replies_and_extreme_registers() {
        let mut rows = [[0; 52]; 100];
        arc55(&mut rows);
        for f in [66., 280., 649.] {
            for m in &mut rows {
                set(m, f);
            }
            let before = rows;
            for n in 0..=8 {
                arc55(&mut rows[..n]);
            }
            assert_eq!(rows, before);
            arc55(&mut rows);
            assert!(rows.iter().all(|m| (65.0..=650.0).contains(&hz(m))));
        }
    }

    #[test]
    fn air_edge_preserves_steady_sound_and_clock() {
        let mut m = [0; 52];
        m[2] = 128;
        m[47..].fill(q(-45.));
        let quiet = [0; 52];
        assert_eq!(air_drop(&m, &m), 0.);
        assert_eq!(
            render_air::<false>(&[m; 4], 4 * H, true),
            render_mode::<false>(&[m; 4], 4 * H)
        );
        let rows = [quiet, m, quiet];
        let new = render_air::<false>(&rows, 3 * H, true);
        let old = render_mode::<false>(&rows, 3 * H);
        assert_eq!(new.len(), old.len());
        assert_eq!(new[H + 60..2 * H - 60], old[H + 60..2 * H - 60]);
        for r in [0..H, 2 * H..3 * H] {
            assert!(level(&new[r.clone()]) < level(&old[r]) - 3.);
        }
    }

    #[test]
    fn attack_bias_does_not_cut_the_other_half_or_step_at_centre() {
        for half in [0, 32, 128, 255] {
            let edge = |t| air_tail(t, 1., half);
            assert_eq!(edge(-0.5), 1.);
            assert!((edge(0.0021) - edge(-0.0021)).abs() < 0.02);
        }
        assert!(air_tail(0.2, 1., 0) < air_tail(0.2, 1., 128));
    }

    #[test]
    fn glide_is_independent_of_clock_and_reaches_vowel() {
        for c in [C::Y, C::W] {
            let plan = Gesture::plan(c, "a", false).unwrap();
            let mut air = 0.;
            let mut f = target("a");
            let mut distance = f64::INFINITY;
            for tick in 0..=130 {
                let phase = tick as f64 / 100.;
                f = target("a");
                plan.apply(phase, &mut f, &mut air);
                let d = (f[1] - target("a")[1]).abs();
                assert!(d <= distance);
                distance = d;
            }
            assert_eq!(f, target("a"));
            assert_eq!(air, 0.);
        }
        assert!(Gesture::plan(C::K, "a", true).is_none());
    }

    #[test]
    fn buzz_preserves_vowel_and_softens_initial_noise() {
        for c in [C::Z, C::J] {
            let sample = |start, phase| {
                let mut f = target("b");
                let mut air = 0.;
                Gesture::plan(c, "i", start)
                    .unwrap()
                    .apply(phase, &mut f, &mut air);
                (f, air)
            };
            assert!(sample(true, 0.4).1 < sample(false, 0.4).1);
            assert!(sample(false, 0.4).0[3] > target("b")[3]);
            assert_eq!(sample(true, 1.), (target("b"), 0.));
        }
    }

    #[test]
    fn breath_tracks_place_and_only_shapes_frication() {
        let hi = breath_colour(C::H, "i", false, 0.5);
        assert_eq!(hi, breath_colour(C::H, "a", true, 0.5));
        assert!(hi.0 > breath_colour(C::H, "a", false, 0.5).0);
        assert!(hi.1 > 0.);
        assert!(breath_colour(C::F, "u", false, 0.5).1 < 0.);
        assert_eq!(breath_colour(C::F, "a", false, 0.5).1, 0.);
        assert_eq!(breath_colour(C::S, "i", false, 0.5).1, 0.);
        for phase in [-0.1, 0., 1., 1.1] {
            assert_eq!(breath_colour(C::H, "i", false, phase).1, 0.);
        }
    }

    #[test]
    fn nasal_anticipates_the_next_place_without_changing_final_n() {
        let base = target("n")[1];
        for p in [
            Place::Lab,
            Place::Alv,
            Place::Pal,
            Place::VelA,
            Place::Vel,
            Place::VelF,
        ] {
            assert_eq!(nasal_f2(Some(p), 0.), base);
            let end = nasal_f2(Some(p), 1.);
            assert_eq!(end, nasal_f2(Some(p), 0.8));
            assert!((nasal_f2(Some(p), 0.36) - (base + end) / 2.).abs() < 1e-6);
        }
        assert!(nasal_f2(Some(Place::Lab), 1.) < base);
        assert!(nasal_f2(Some(Place::Alv), 1.) > base);
        assert_eq!(nasal_f2(Some(Place::Uvl), 1.), base);
        assert_eq!(nasal_f2(None, 1.), base);
    }

    #[test]
    fn sibilants_distinguish_friction_from_closure() {
        for c in [C::S, C::Sh, C::Ch, C::Ts] {
            assert_eq!(sibilant_db(c, -0.1), 0.);
            assert_eq!(sibilant_db(c, 1.), 0.);
            assert!(sibilant_db(c, 0.1) < sibilant_db(c, 0.75));
        }
        for (stop, hiss) in [(C::Ch, C::Sh), (C::Ts, C::S)] {
            assert!(sibilant_db(stop, 0.2) < sibilant_db(hiss, 0.2) - 3.);
            assert_eq!(sibilant_db(stop, 0.75), 0.);
            assert!(sibilant_db(hiss, 0.75) <= 1.5);
        }
        for c in [C::K, C::M, C::H, C::Z, C::None] {
            assert_eq!(sibilant_db(c, 0.1), 0.);
        }
    }

    #[test]
    fn articulation_is_local_and_place_dependent() {
        use super::*;
        for c in [C::K, C::G, C::P, C::B, C::T, C::D] {
            assert!(articulation(c, -0.045, 0.060, 1600.).1 < 0.);
            assert!(articulation(c, -0.016, 0.060, 1600.).1 > 2.);
            assert_eq!(articulation(c, 0.040, 0.060, 1600.), (1600., 0., 0.));
            assert_eq!(articulation(c, 0., 0., 1600.), (1600., 0., 0.));
        }
        assert!(articulation(C::M, 0., 0.05, 1600.).0 < 1600.);
        assert!(articulation(C::N, 0., 0.05, 1600.).0 > 1600.);
        assert_eq!(articulation(C::R, -0.016, 0.032, 1600.).2, -4.);
        for c in [C::S, C::Sh, C::H, C::Ts, C::None] {
            assert_eq!(articulation(c, -0.015, 0.060, 1600.), (1600., 0., 0.));
        }
    }

    #[test]
    fn ma_keeps_clock_and_energy_and_separates_air() {
        use super::*;
        for f in [190., 296., 450.] {
            let mut m = [108; 52];
            set(&mut m, f);
            let before = m;
            let level =
                |a: &Frame| energy(&a[4..32].iter().copied().map(val).collect::<Vec<_>>(), f);
            for step in [0., 1.5, 3., 6.] {
                m = before;
                ma_colour(&mut m, step, 1.);
                assert_eq!(m[..4], before[..4]);
                assert_eq!(m[32..], before[32..]);
                assert_ne!(m[4..32], before[4..32]);
                assert!((level(&m) - level(&before)).abs() < 0.3);
                let voiced = m;
                quiet_vowel(&mut m, 1.);
                assert_eq!(m[..40], voiced[..40]);
                assert_eq!(m[40..], [88; 12]);
            }
        }
        let mut gap = [0; 52];
        gap[40] = 110;
        let orig = gap;
        ma_colour(&mut gap, 3., 1.);
        quiet_vowel(&mut gap, 1.);
        assert_eq!(gap, orig);
    }

    #[test]
    fn vowel_body_keeps_pitch_air_and_upper_bands() {
        let h = grid::<28>(10800.);
        for f in [230., 330., 445.] {
            let mut m = [q(-35.); 52];
            set(&mut m, f);
            let before = m;
            warmth(&mut m, &h, 0.);
            assert_eq!(m, before);
            warmth(&mut m, &h, 1.);
            assert_eq!(&m[..4], &before[..4]);
            assert_eq!(&m[32..], &before[32..]);
            for (j, &freq) in h.iter().enumerate() {
                if freq >= 1250. {
                    assert_eq!(m[4 + j], before[4 + j]);
                }
            }
            let body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
            assert!(interp(&body, erb(2. * f, 28, 10800.)) > -33.5);
        }
        let mut silent = [0; 52];
        warmth(&mut silent, &h, 1.);
        assert_eq!(silent, [0; 52]);
    }
    use super::*;
    #[test]
    fn mc_pitch_preserves_register_order_and_softens_highs() {
        for zone in 0..3 {
            let mid = mc_pitch(zone, 1.);
            assert!(mc_pitch(zone, 0.9) < mid && mid < mc_pitch(zone, 1.1));
            assert!(mc_pitch(zone, 1.2) < mc_pitch(zone, 1.4));
            assert!(mc_pitch(zone, 2.) <= 402.);
            assert_eq!(mc_pitch(zone, 0.4), 180.);
        }
        assert!(mc_pitch(0, 1.) < mc_pitch(1, 1.));
        assert!(mc_pitch(1, 1.) < mc_pitch(2, 1.));
    }
    #[test]
    fn smile_keeps_voicing_body_and_air() {
        let h = grid::<28>(10800.);
        let mut m = [q(-36.); 52];
        set(&mut m, 286.);
        let plain = m;
        smile(&mut m, &h, 0., 0.);
        assert_eq!(m, plain);
        smile(&mut m, &h, 1., 0.);
        assert_eq!(m[..4], plain[..4]);
        assert_eq!(m[32..], plain[32..]);
        for (j, &u) in h.iter().enumerate() {
            if u < 950. || u >= 5200. {
                assert_eq!(m[4 + j], plain[4 + j]);
            }
        }
        let mut tail = plain;
        smile(&mut tail, &h, 1., 1.);
        assert!(m[4..32].iter().max() > tail[4..32].iter().max());
        let mut unvoiced = plain;
        set(&mut unvoiced, 0.);
        let before = unvoiced;
        smile(&mut unvoiced, &h, 1., 0.);
        assert_eq!(unvoiced, before);
    }
    #[test]
    fn distance_reduces_swings_and_leaves_unvoiced_gaps_alone() {
        let mut m = [0; 52];
        set(&mut m, 286.);
        let mut rows = vec![m; 120];
        rows[40..80].fill([0; 52]);
        let mut y = vec![0.025; H * 120];
        y[40 * H..80 * H].fill(0.002);
        y[80 * H..].fill(0.15);
        steady_distance(&rows, &mut y);
        assert!(y[20 * H] > 0.025 && y[20 * H] < 0.036);
        assert_eq!(y[60 * H], 0.002);
        assert!(y[100 * H] < 0.15 && y[100 * H] > 0.099);
        assert!(y
            .windows(2)
            .enumerate()
            .all(|(i, p)| (i + 1) % H == 0 || (p[1] - p[0]).abs() < 0.0001));
    }
    #[test]
    fn talk_colour_is_voiced_only_and_preserves_pitch_and_phase() {
        let h = grid::<28>(10800.);
        let mut m = [q(-40.); 52];
        set(&mut m, 0.);
        let before = m;
        talk_colour(&mut m, &h, 1.);
        assert_eq!(m, before);
        for f in [180., 235., 292., 349., 402.] {
            let mut m = before;
            set(&mut m, f);
            m[31] = 0;
            let old = m;
            talk_colour(&mut m, &h, 1.);
            assert_eq!(m[..4], old[..4]);
            assert_eq!(m[32..], old[32..]);
            for (i, &u) in h.iter().enumerate() {
                if u >= 3000. {
                    assert_eq!(m[4 + i], old[4 + i]);
                }
            }
            assert!(m[4] < old[4]);
            assert!(m[4..31].iter().any(|&v| v > old[4]));
        }
    }
    #[test]
    fn talk_registers() {
        assert_eq!(register("それでは、つぎの。"), 0);
        assert_eq!(register("じゅんびはいいですか？"), 1);
        assert_eq!(register("あら、もう？"), 2);
    }
    #[test]
    fn talk_opt_in() {
        use crate::kuda::{synth_kuda, KudaOptions};
        let mut opts = KudaOptions::default();
        let text = "みなさん、こんばんは。";
        let native = synth_kuda(text, &opts).wav;
        opts.talk_mc = true;
        let talk = synth_kuda(text, &opts).wav;
        assert_eq!(native.len(), talk.len());
        assert!(native != talk);
        opts.talk_mc = false;
        assert!(native == synth_kuda(text, &opts).wav);
    }
}
