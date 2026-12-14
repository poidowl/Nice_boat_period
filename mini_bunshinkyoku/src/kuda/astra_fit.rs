//! TTS-LABO Summit 1e447ec: MC magical_mirai (cleaned), fallback otona_midnight, duo asagaeri_miku (KOE1, 48 kHz).
//! The score and duration remain on the station's 24 kHz clock.
use super::{grid, hz, val, Frame, PI, TAU};
#[derive(Clone, Copy, PartialEq)]
enum Preset { Duo, Midnight, Mirai }
const SR: f64 = 48000.;
const HOP: usize = 480;
fn sample(g: &[f64], v: &[f64], f: f64) -> f64 {
    let j = g.partition_point(|x| *x <= f);
    if j == 0 {
        return v[0];
    }
    if j == g.len() {
        return v[j - 1];
    }
    let u = (f / g[j - 1]).ln() / (g[j] / g[j - 1]).ln();
    v[j - 1] + u * (v[j] - v[j - 1])
}
struct Band {
    b: f64,
    a1: f64,
    a2: f64,
    x: [f64; 2],
    y: [f64; 2],
}
impl Band {
    fn new(f: f64) -> Self {
        let w = TAU * f.max(80.) / SR;
        let a = w.sin() / 4.4;
        Self {
            b: a / (1. + a),
            a1: -2. * w.cos() / (1. + a),
            a2: (1. - a) / (1. + a),
            x: [0.; 2],
            y: [0.; 2],
        }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b * (x - self.x[1]) - self.a1 * self.y[0] - self.a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}
fn decimate(x: &[f32], n: usize) -> Vec<f32> {
    // Symmetric half-band low pass. Center on the original clock.
    let mut h: [f64; 81] = std::array::from_fn(|i| {
        let k = i as f64 - 40.;
        let w = PI * k / 40.;
        let sinc = if k == 0. {
            0.46
        } else {
            (PI * 0.46 * k).sin() / (PI * k)
        };
        sinc * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos())
    });
    let sum = h.iter().sum::<f64>();
    for t in &mut h {
        *t /= sum;
    }
    (0..n)
        .map(|i| {
            h.iter()
                .enumerate()
                .map(|(j, c)| c * (*x.get((2 * i + j).wrapping_sub(40)).unwrap_or(&0.) as f64))
                .sum::<f64>() as f32
        })
        .collect()
}
#[derive(Clone)]
struct Env {
    f: f64,
    anchor: f64,
    on: bool,
    carrier: bool,
    air_present: u16,
    v: [f64; 28],
    a: [f64; 12],
}
// Per voiced run, leave the station's mora timing intact.
fn gestures(rows: &[Frame], preset: Preset) -> Vec<(f64, f64)> {
    let (bounce, head, tail) = match preset {
        Preset::Mirai => (0., 0., 1.2),
        Preset::Midnight => (0.3, 0.25, 0.75),
        Preset::Duo => (1.5, 1.2, 1.6),
    };
    let mut moves = vec![(0., 0.); rows.len()];
    let mut prev = None;
    let mut next = rows.iter().position(|r| hz(r) > 60.);
    while let Some(start) = next {
        let end = start + rows[start..].iter().take_while(|r| hz(r) > 60.).count();
        next = rows[end..].iter().position(|r| hz(r) > 60.).map(|k| end + k);
        let len = end - start;
        if len >= 3 {
            let n = len.min(4);
            for k in 0..n {
                moves[start + k].1 = bounce * (PI * (k as f64 + 0.5) / n as f64).sin();
            }
        }
        if len >= 4 && prev.map_or(true, |p: usize| start - p >= 7) {
            let n = len.min(7);
            for k in 0..n {
                moves[start + k].0 += head * (1. - k as f64 / n as f64).powi(2);
            }
        }
        if len >= 5 && next.map_or(true, |p| p - end >= 7) {
            let (width, lift) = if next.is_none() { (14, tail) } else { (9, tail * 0.65) };
            let n = len.min(width);
            for k in 0..n {
                let u = (k + 1) as f64 / n as f64;
                moves[end - n + k].0 += lift * u * u * (3. - 2. * u);
            }
        }
        prev = Some(end);
    }
    moves
}
fn warp(x: f64, preset: Preset) -> f64 {
    let ramp = |a: f64, b: f64| {
        let t = ((x - a) / (b - a)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let mid = ramp(850., 1450.) * (1. - 0.5 * ramp(4000., 7500.));
    let (lo, hi) = match preset {
        Preset::Mirai => (1.01, 1.12),
        Preset::Midnight => (0.98, 1.045),
        Preset::Duo => (1.02, 1.11),
    };
    x / (lo + (hi - lo) * mid)
}
fn envelopes(rows: &[Frame], vg: &[f64; 28], ag: &[f64; 12], preset: Preset) -> Vec<Env> {
    let (spread, shift, spark) = match preset {
        Preset::Mirai => (1.28, 2.6, 0.),
        Preset::Midnight => (1.22, -1.2, 0.4),
        Preset::Duo => (1.38, 2.2, 1.7),
    };
    let (base_tilt, coupling, air) = match preset {
        Preset::Mirai => (-0.28, 1.2, 0.),
        Preset::Midnight => (-0.55, 1.3, 1.2),
        Preset::Duo => (-0.2, 1.35, 0.2),
    };
    let (chest, nasal, brightness, center) = match preset {
        Preset::Mirai => (1.3, 5.8, 1.4, 3200.),
        Preset::Midnight => (0.2, 6.3, 0.85, 2100.),
        Preset::Duo => (1.2, 5.6, 2.3, 2350.),
    };
    let mut pitches: Vec<_> = rows.iter().map(hz).filter(|f| *f > 60.).collect();
    pitches.sort_unstable_by(f64::total_cmp);
    let med = pitches.get(pitches.len() / 2).copied().unwrap_or(280.);
    // Voiced ERB bins 2..=10, measured relative to this utterance.
    let low = |r: &Frame| r[6..15].iter().map(|&q| val(q)).sum::<f64>() / 9.;
    let mut lows: Vec<_> = rows.iter().filter(|r| hz(r) > 60.).map(low).collect();
    lows.sort_unstable_by(f64::total_cmp);
    let baseline = lows.get(lows.len() / 2).copied().unwrap_or(-30.);
    // Advance the oscillator through leading unvoiced frames at the
    // transposed median, matching Summit's lastF0 initialization.
    let mut f = if preset != Preset::Duo { med * 2f64.powf(shift / 12.) } else { med };
    let mut e: Vec<_> = rows
        .iter()
        .zip(gestures(rows, preset))
        .map(|(r, (lift, bounce))| {
            let on = hz(r) > 60.;
            let mut gain = bounce;
            if on {
                let st = 12. * (hz(r) / med).log2();
                f = (med * 2f64.powf((st * spread + shift + lift) / 12.)).clamp(75., 620.);
                gain += spark * (st / 4.).clamp(0., 1.);
            }
            let tilt = base_tilt
                + if on {
                    (low(r) - baseline).clamp(-8., 8.) * coupling / 8.
                } else {
                    0.
                };
            let raw: [f64; 28] = std::array::from_fn(|b| val(r[4 + b]));
            let v = std::array::from_fn(|b| {
                let x = vg[b];
                let bell = |c: f64, w: f64| (-0.5 * ((x / c).log2() / w).powi(2)).exp();
                sample(vg, &raw, warp(x, preset)) + tilt * (x.max(120.) / 1500.).log2()
                    - chest * bell(340., 0.5)
                    - nasal * bell(1150., 0.45)
                    + brightness * bell(center, if preset == Preset::Mirai { 0.55 } else { 0.65 }) + gain
                    - 6. * (x / 9500.).log2().max(0.)
            });
            let a = std::array::from_fn(|b| {
                let x = ag[b];
                let cut = if on {
                    16. * (1. - x / 1600.).max(0.)
                } else {
                    0.
                };
                // Move the measured air by the same tract delta as the vowel.
                // Do not recolor unvoiced consonants or create missing bands.
                if r[40 + b] == 0 {
                    return -95.;
                }
                let delta = if on {
                    (sample(vg, &raw, warp(x, preset)) - sample(vg, &raw, x)).clamp(-6., 6.)
                } else {
                    0.
                };
                val(r[40 + b]) + air - cut + delta
            });
            Env {
                f,
                anchor: f,
                on,
                air_present: r[40..].iter().enumerate().fold(0, |bits, (b, &v)| bits | (((v != 0) as u16) << b)),
                carrier: on && r[4..32].iter().any(|&b| b != 0),
                v,
                a,
            }
        })
        .collect();
    // Smooth pitch before measuring the +/-20 ms contour. The full
    // utterance is already available, so no extra station delay is needed.
    let mut pitch: Vec<_> = e.iter().map(|r| r.f).collect();
    for (i, w) in e.windows(3).enumerate() {
        if w.iter().all(|r| r.on) {
            pitch[i + 1] = 0.22 * (w[0].f + w[2].f) + 0.56 * w[1].f;
        }
    }
    let (hyst_rate, hyst_max) = if preset == Preset::Mirai {
        (-0.40, 1.6)
    } else {
        (-0.45, 1.8)
    };
    for (i, row) in e.iter_mut().enumerate() {
        row.f = pitch[i];
        if row.on {
            let change =
                12. * (pitch[(i + 2).min(pitch.len() - 1)] / pitch[i.saturating_sub(2)]).log2();
            let gain = (hyst_rate * change).clamp(-hyst_max, hyst_max);
            for v in &mut row.v {
                *v += gain;
            }
        }
    }
    let mut out = e.clone();
    for (w, d) in e.windows(3).zip(out.iter_mut().skip(1)) {
        if w[0].on == d.on && w[2].on == d.on {
            for b in 0..28 {
                d.v[b] = 0.14 * (w[0].v[b] + w[2].v[b]) + 0.72 * w[1].v[b];
            }
        }
        for b in 0..12 {
            if w[1].air_present & (1 << b) == 0 { continue; }
            d.a[b] = 0.15 * (w[0].a[b] + w[2].a[b]) + 0.70 * w[1].a[b];
        }
    }
    // Only the spectral correction uses the segment median, never the oscillator.
    for run in out.split_mut(|e| !e.on).filter(|s| !s.is_empty()) {
        let mut vals: Vec<_> = run.iter().map(|e| e.f).collect();
        let mid = vals.len() / 2;
        let anchor = *vals.select_nth_unstable_by(mid, f64::total_cmp).1;
        for e in run {
            e.anchor = anchor;
        }
    }
    out
}
fn balance(x: f64, g: [f64; 2], mirai: bool, air: bool) -> f64 {
    let ramp = |l: f64, h: f64| {
        let t = ((x - l) / (h - l)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    if mirai {
        let mid = g[0] * (ramp(560., 950.) - ramp(1800., 2600.));
        return if air {
            mid * 0.5 + g[1] * (ramp(3300., 5200.) - ramp(9200., 11400.))
        } else {
            mid + 12.0 * (ramp(2600., 3800.) - ramp(4400., 6200.))
        };
    }
    g[0] * (ramp(560., 950.) - ramp(1800., 2600.))
        + g[1] * (ramp(3300., 5200.) - ramp(9000., 11200.))
}
fn crystal(env: &[Env], vg: &[f64; 28], ag: &[f64; 12], preset: Preset) -> Vec<f32> {
    let (warmth, high, attack, release) = match preset {
        Preset::Mirai => (1.2, 17.5, 0.0034, 0.0098),
        Preset::Midnight => (2.6, 18.6, 0.0068, 0.016),
        Preset::Duo => (1., 18.8, 0.0036, 0.009),
    };
    let mirai = preset == Preset::Mirai;
    let (slope, cut, voiced, unvoiced) = if mirai {
        (11., 4400., 0.44, 0.56)
    } else {
        (5., 3500., 0.42, 0.58)
    };
    let g = [10.6, high];
    let amps = |e: &Env| -> ([f64; 52], [f64; 12]) {
        let h = std::array::from_fn(|j| {
            let x = (j + 1) as f64 * e.f;
            if !e.carrier || x > 0.44 * SR {
                return 0.;
            }
            let db = sample(vg, &e.v, x) + if j == 0 { warmth } else if mirai && j == 1 { 0.8 } else { 0. }
                - slope * (x / cut).log2().max(0.);
            10f64.powf((db + balance((j + 1) as f64 * e.anchor, g, mirai, false)) / 20.)
        });
        let a = std::array::from_fn(|j| {
            if e.a[j] <= -90. {
                0.
            } else {
                10f64.powf((e.a[j] + balance(ag[j], g, mirai, true)) / 20.) * if e.on { voiced } else { unvoiced }
            }
        });
        (h, a)
    };
    let phi: [f64; 52] = std::array::from_fn(|j| {
        if j < 5 {
            -0.35 * j as f64
        } else {
            let h = (j + 1) as f64;
            (h * 2.399963229728653 + h * h * 0.41887902) % TAU
        }
    });
    let drift: [(f64, f64); 52] = std::array::from_fn(|i| {
        let h = i + 1;
        (
            TAU * 42. * (0.7 + 0.6 * ((h * 7919) % 97) as f64 / 97.),
            (h as f64 * 1.61803398875).fract() * TAU,
        )
    });
    let mut bp = ag.map(Band::new);
    let mut rng = 0x51a7c319u32;
    let (mut p, mut gate, mut lp, mut dc) = (0., 0., 0., 0.);
    let mut y = Vec::with_capacity(env.len() * HOP);
    let mut prev = amps(&env[0]);
    let low = 1. - (-TAU * 11500. / SR).exp();
    for (i, e) in env.iter().enumerate() {
        let next = env.get(i + 1).unwrap_or(e);
        let end = amps(next);
        let rate = 1. - (-1. / (SR * if e.on { attack } else { release })).exp();
        for s in 0..HOP {
            let u = s as f64 / HOP as f64;
            let blend = |x: f64, z: f64| x + (z - x) * u;
            gate += rate * (e.on as u8 as f64 - gate);
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let wn = rng as f64 / 2147483648. - 1.;
            let modulation = 1. + 0.0018 * (TAU * 5.2 * (i * HOP + s) as f64 / SR).sin();
            p += TAU * blend(e.f, next.f) * modulation / SR;
            if p > PI {
                p -= TAU;
            }
            let mut v = 0.;
            if gate > 1e-4 {
                for j in 0..52 {
                    let a = blend(prev.0[j], end.0[j]);
                    if a > 1e-7 {
                        let h = (j + 1) as f64;
                        let mut ph = h * p + phi[j];
                        let fh = h * blend(e.f, next.f);
                        if fh > 2300. {
                            let depth = ((fh - 2300.) / 2200.).min(1.) * 1.85;
                            ph += depth
                                * (drift[j].0 * ((i * HOP + s) as f64 / SR) + drift[j].1).sin();
                        }
                        v += a * ph.cos();
                    }
                }
            }
            let mut air = 0.;
            for j in 0..12 {
                let a = blend(prev.1[j], end.1[j]);
                let b = bp[j].run(wn);
                if a > 1e-6 {
                    air += 2.8 * a * b;
                }
            }
            let delta = low * (v * gate * 2.2 + air - lp);
            lp += delta;
            dc = delta + 0.996 * dc;
            y.push(dc as f32);
        }
        prev = end;
    }
    y
}
pub(super) fn render(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    render_voice(rows, n, Preset::Duo)
}
pub(super) fn render_mc(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    render_voice(rows, n, Preset::Midnight)
}
pub(super) fn render_mirai(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    render_voice(rows, n, Preset::Mirai)
}
fn render_voice(rows: &[Frame], n: usize, preset: Preset) -> Option<Vec<f32>> {
    if rows.is_empty() || n == 0 || rows.len() * 240 < n || !rows.iter().any(|r| hz(r) > 60.) {
        return None;
    }
    let vg = grid::<28>(10800.);
    let ag = grid::<12>(11000.);
    let env = envelopes(rows, &vg, &ag, preset);
    let raw = crystal(&env, &vg, &ag, preset);
    let mut y = decimate(&raw, n);
    let peak = y.iter().map(|s| s.abs()).fold(0f32, f32::max);
    if peak < 1e-5 || !y.iter().all(|s| s.is_finite()) {
        return None;
    }
    for s in &mut y {
        *s *= 0.88 / peak;
    }
    Some(y)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_excitation_means_no_output() {
        let mut r = [[0u8; 52]; 20];
        for row in &mut r { row[1] = 32; }
        assert!(render_mc(&r, 4800).is_none());
        assert!(render_mirai(&r, 4800).is_none());
        r[9][47] = 105;
        assert!(render_mc(&r, 4800).is_some());
        assert!(render_mirai(&r, 4800).is_some());
    }
    #[test]
    fn pitchless_falls_back() {
        assert!(render(&[[0; 52]; 3], 720).is_none());
    }
    #[test]
    fn locked_pitch_does_not_flatten_the_melody() {
        let mut r = [[100; 52]; 5];
        for (row, f) in r.iter_mut().zip([220u16, 260, 310, 0, 350]) {
            row[..2].copy_from_slice(&(f * 32).to_le_bytes());
        }
        let e = envelopes(&r, &grid(10800.), &grid(11000.), Preset::Duo);
        assert_ne!(e[0].f, e[2].f);
        assert_eq!(e[0].anchor, e[2].anchor);
        assert_eq!(e[4].anchor, e[4].f);
        assert_eq!(render(&r, 1177).unwrap().len(), 1177);
        let mirai = render_mirai(&r, 1177).unwrap();
        assert_eq!(mirai.len(), 1177);
        assert!(mirai.iter().all(|s| s.is_finite()));
    }
}
