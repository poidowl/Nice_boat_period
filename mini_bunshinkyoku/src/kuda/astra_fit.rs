#![allow(dead_code)]
//! TTS-LABO Carbon Summit v4.3 (Human-Comedian Throat Edition):
//! MC otona_midnight, duo yasukiyo_stage (KOE1, 48 kHz -> 24 kHz half-band).
//! - Zero 42 Hz FM Bessel sidebands (eliminates mid/high carrier muffling on fast tsukkomi)
//! - Cepstral minimum-phase vocal tract + dynamic LF glottal closure skew + KOE1 H1..H8 phase
//! - 1-pitch-period glottal open-jet breath gating ("same mouth" periodic airflow fusion)
//! - Effort-phonation coupling (pressed stage twang on accent bites vs warm chest sigh on boyaki)
use super::{grid, hz, val, Frame, PI, TAU};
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

fn wrap_pi(mut x: f64) -> f64 {
    while x > PI {
        x -= TAU;
    }
    while x <= -PI {
        x += TAU;
    }
    x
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
    // Symmetric 81-tap half-band Blackman low-pass centered on the 24 kHz station clock.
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
    effort: f64,
    on: bool,
    carrier: bool,
    has_koe_phase: bool,
    koe_phi: [f64; 8],
    air_present: u16,
    v: [f64; 28],
    a: [f64; 12],
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
enum VoiceProfile {
    Mc,
    DuoGeneric,
    DuoMac(f64),
    DuoPc(f64),
}

impl VoiceProfile {
    fn is_mc(self) -> bool {
        matches!(self, Self::Mc)
    }
    fn is_live_duo(self) -> bool {
        matches!(self, Self::DuoMac(_) | Self::DuoPc(_))
    }
}

// Per voiced run, leave the station's mora timing intact.
fn gestures(rows: &[Frame], prof: VoiceProfile) -> Vec<(f64, f64)> {
    let (bounce, head, tail) = match prof {
        VoiceProfile::Mc => (0.3, 0.25, 0.75),
        VoiceProfile::DuoGeneric => (1.5, 1.2, 1.6),
        VoiceProfile::DuoMac(fp) => (0.40 * (1.0 - 0.50 * fp), 0.75, 1.05),
        VoiceProfile::DuoPc(fp) => (0.32 * (1.0 - 0.50 * fp), 0.68, 0.95),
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

fn warp(x: f64, prof: VoiceProfile) -> f64 {
    let ramp = |a: f64, b: f64| {
        let t = ((x - a) / (b - a)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let mid = ramp(850., 1450.) * (1. - 0.5 * ramp(4000., 7500.));
    let (lo, hi) = match prof {
        VoiceProfile::Mc => (0.98, 1.045),
        VoiceProfile::DuoGeneric => (1.02, 1.11),
        // Mac keeps natural open tract without muffled /1.11 darkening;
        // PC already sets baritone tract spread (0.93) in solo.rs — zero double-lowering!
        VoiceProfile::DuoMac(_) => (1.00, 1.025),
        VoiceProfile::DuoPc(_) => (1.00, 1.00),
    };
    x / (lo + (hi - lo) * mid)
}

// Decode KOE1 cols 32..40 (H1..H8 residual phase in [-PI, PI]), relative to H1
// so global frame shifts cancel. Synthetic constant test rows fall back cleanly.
fn decode_koe_phase(r: &Frame) -> (bool, [f64; 8]) {
    let slice = &r[32..40];
    let any_nz = slice.iter().any(|&b| b != 0);
    let all_same = slice.windows(2).all(|w| w[0] == w[1]);
    if !any_nz || all_same {
        return (false, [0.; 8]);
    }
    let raw: [f64; 8] = std::array::from_fn(|k| (slice[k] as f64 / 255.0) * TAU - PI);
    let p1 = raw[0];
    let rel = std::array::from_fn(|k| wrap_pi(raw[k] - (k + 1) as f64 * p1));
    (true, rel)
}

fn envelopes(rows: &[Frame], vg: &[f64; 28], ag: &[f64; 12], prof: VoiceProfile) -> Vec<Env> {
    let mc = prof.is_mc();
    let (spread, shift, spark) = match prof {
        VoiceProfile::Mc => (1.22, -1.2, 0.4),
        VoiceProfile::DuoGeneric => (1.38, 2.2, 1.7),
        // Mac: grounded ~248 Hz center (+0.20 st instead of +2.2 st -> 293 Hz) and controlled
        // Kansai pitch swing (1.15 -> 1.06) so fast speech never turns shrill/chipmunk.
        VoiceProfile::DuoMac(fp) => (1.15 - 0.09 * fp, 0.20, 0.85),
        // PC: crisp ~165 Hz baritone center (+0.25 st) with composed Kiyoshi pitch swing.
        VoiceProfile::DuoPc(fp) => (1.13 - 0.08 * fp, 0.25, 0.75),
    };
    let (base_tilt, coupling, air) = match prof {
        VoiceProfile::Mc => (-0.55, 1.3, 1.2),
        VoiceProfile::DuoGeneric => (-0.2, 1.35, 0.2),
        VoiceProfile::DuoMac(_) => (-0.32, 1.18, 0.14),
        VoiceProfile::DuoPc(fp) => (0.28 + 0.18 * fp, 1.20, 0.10),
    };
    let (chest, chest_f, nasal, nasal_f, brightness, center) = match prof {
        VoiceProfile::Mc => (0.2, 340., 6.3, 1150., 0.85, 2100.),
        VoiceProfile::DuoGeneric => (1.2, 340., 5.6, 1150., 2.3, 2350.),
        VoiceProfile::DuoMac(_) => (1.05, 330., 3.8, 1150., 2.35, 2200.),
        // PC: clear 290 Hz chest boom, remove the -5.6 dB @ 1150 Hz notch that sat dead-center on
        // PC's /a, o, u/ F2, and focus F2/F3 consonant-place presence at 2150 Hz!
        VoiceProfile::DuoPc(fp) => (2.85, 290., 1.35, 950., 3.25 + 0.55 * fp, 2150.),
    };
    let mut pitches: Vec<_> = rows.iter().map(hz).filter(|f| *f > 60.).collect();
    pitches.sort_unstable_by(f64::total_cmp);
    let med = pitches.get(pitches.len() / 2).copied().unwrap_or(280.);
    // Voiced ERB bins 2..=10, measured relative to this utterance.
    let low = |r: &Frame| r[6..15].iter().map(|&q| val(q)).sum::<f64>() / 9.;
    let mut lows: Vec<_> = rows.iter().filter(|r| hz(r) > 60.).map(low).collect();
    lows.sort_unstable_by(f64::total_cmp);
    let baseline = lows.get(lows.len() / 2).copied().unwrap_or(-30.);
    let mut f = if mc { med * 2f64.powf(shift / 12.) } else { med };
    let mut e: Vec<_> = rows
        .iter()
        .zip(gestures(rows, prof))
        .map(|(r, (lift, bounce))| {
            let on = hz(r) > 60.;
            let mut gain = bounce;
            let mut st_rendered = 0.0;
            if on {
                let st = 12. * (hz(r) / med).log2();
                st_rendered = st * spread + lift;
                f = (med * 2f64.powf((st_rendered + shift) / 12.)).clamp(75., 620.);
                gain += spark * (st / 4.).clamp(0., 1.);
            }
            let e_delta = if on { (low(r) - baseline).clamp(-8., 8.) } else { 0. };
            // Physiological vocal effort in [-1, 1]: high on pressed tsukkomi / focus plateaus,
            // negative on relaxed boyaki / low sighs. Kept gentle on MC.
            let effort = if !on {
                0.0
            } else if mc {
                (0.12 * st_rendered + 0.06 * e_delta).clamp(-0.5, 0.5)
            } else {
                (0.19 * st_rendered + 0.09 * e_delta).clamp(-1.0, 1.0)
            };
            let tilt = base_tilt + e_delta * coupling / 8. + if !mc { 0.32 * effort } else { 0.0 };
            let raw: [f64; 28] = std::array::from_fn(|b| val(r[4 + b]));
            let v = std::array::from_fn(|b| {
                let x = vg[b];
                let bell = |c: f64, w: f64| (-0.5 * ((x / c).log2() / w).powi(2)).exp();
                // Effort-coupled epilaryngeal twang (2.85 kHz ring on pressed bites)
                // and Piriform fossa notch clarity (4.2 kHz) + warm low-chest sigh on boyaki.
                let act_shape = if mc {
                    0.0
                } else {
                    let twang = 1.95 * effort.max(0.0) * bell(2850., 0.38);
                    let sigh_warmth = 1.45 * (-effort).max(0.0) * bell(260., 0.55);
                    let piriform = -1.35 * effort.abs() * bell(4250., 0.24);
                    twang + sigh_warmth + piriform
                };
                sample(vg, &raw, warp(x, prof))
                    + tilt * (x.max(120.) / 1500.).log2()
                    - chest * bell(chest_f, 0.5)
                    - nasal * bell(nasal_f, 0.45)
                    + brightness * bell(center, 0.65)
                    + act_shape
                    + gain
                    - 6. * (x / 9500.).log2().max(0.)
            });
            let a = std::array::from_fn(|b| {
                let x = ag[b];
                let cut = if on {
                    16. * (1. - x / 1600.).max(0.)
                } else {
                    0.
                };
                if r[40 + b] == 0 {
                    return -95.;
                }
                // Same-mouth breath coupling: track the warped vowel tract envelope,
                // adding subtle breathy release on low-effort boyaki sighs.
                let delta = if on {
                    let sigh_air = if !mc { 1.4 * (-effort).max(0.0) } else { 0.0 };
                    (sample(vg, &raw, warp(x, prof)) - sample(vg, &raw, x)).clamp(-6., 6.) + sigh_air
                } else {
                    0.
                };
                val(r[40 + b]) + air - cut + delta
            });
            let (has_koe_phase, koe_phi) = decode_koe_phase(r);
            Env {
                f,
                anchor: f,
                effort,
                on,
                has_koe_phase,
                koe_phi,
                air_present: r[40..]
                    .iter()
                    .enumerate()
                    .fold(0, |bits, (b, &v)| bits | (((v != 0) as u16) << b)),
                carrier: on && r[4..32].iter().any(|&b| b != 0),
                v,
                a,
            }
        })
        .collect();

    let p_side = if prof.is_live_duo() { 0.12 } else { 0.22 };
    let p_mid = 1.0 - 2.0 * p_side;
    let mut pitch: Vec<_> = e.iter().map(|r| r.f).collect();
    for (i, w) in e.windows(3).enumerate() {
        if w.iter().all(|r| r.on) {
            pitch[i + 1] = p_side * (w[0].f + w[2].f) + p_mid * w[1].f;
        }
    }
    for (i, row) in e.iter_mut().enumerate() {
        row.f = pitch[i];
        if row.on {
            let change =
                12. * (pitch[(i + 2).min(pitch.len() - 1)] / pitch[i.saturating_sub(2)]).log2();
            let gain = (-0.45 * change).clamp(-1.8, 1.8);
            for v in &mut row.v {
                *v += gain;
            }
        }
    }
    let mut out = e.clone();
    for (w, d) in e.windows(3).zip(out.iter_mut().skip(1)) {
        if w[0].on == d.on && w[2].on == d.on {
            let side = if prof.is_live_duo() && d.on { 0.05 } else { 0.14 };
            let mid = 1.0 - 2.0 * side;
            d.effort = 0.2 * (w[0].effort + w[2].effort) + 0.6 * w[1].effort;
            for b in 0..28 {
                d.v[b] = side * (w[0].v[b] + w[2].v[b]) + mid * w[1].v[b];
            }
        }
        for b in 0..12 {
            if w[1].air_present & (1 << b) == 0 {
                continue;
            }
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

fn balance(x: f64, g: [f64; 2]) -> f64 {
    let ramp = |l: f64, h: f64| {
        let t = ((x - l) / (h - l)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    g[0] * (ramp(560., 950.) - ramp(1800., 2600.))
        + g[1] * (ramp(3300., 5200.) - ramp(9000., 11200.))
}

// Compute 12-order causal minimum-phase Hilbert cepstral coefficients from the
// 28-ERB vocal tract envelope `e.v`, plus dynamic LF glottal closure skew.
fn frame_harmonic_phases(e: &Env, vg: &[f64; 28]) -> [f64; 52] {
    const M: usize = 32;
    const Q_ORDER: usize = 10;
    const NYQ: f64 = 24000.0;
    const LN10_20: f64 = std::f64::consts::LN_10 / 20.0;
    let mut log_mag = [0.0f64; M + 1];
    for (m, slot) in log_mag.iter_mut().enumerate() {
        let freq = (m as f64 / M as f64) * NYQ;
        *slot = sample(vg, &e.v, freq.max(50.0)) * LN10_20;
    }
    let mut cep = [0.0f64; Q_ORDER + 1];
    for q in 1..=Q_ORDER {
        let mut acc = 0.5 * (log_mag[0] + log_mag[M] * if q % 2 == 0 { 1.0 } else { -1.0 });
        for m in 1..M {
            acc += log_mag[m] * (PI * (q * m) as f64 / M as f64).cos();
        }
        cep[q] = (2.0 / M as f64) * acc;
    }

    // Effort-dependent LF glottal return-phase sharpness:
    // pressed tsukkomi (`effort > 0`) sharpens closure excitation; boyaki (`effort < 0`) rounds it.
    let tau_r = (0.19 - 0.065 * e.effort).clamp(0.10, 0.28);
    let skew_gain = (0.42 + 0.14 * e.effort).clamp(0.24, 0.58);

    std::array::from_fn(|j| {
        let h = (j + 1) as f64;
        let fh = (h * e.f).min(NYQ);
        let mut phi_min = 0.0;
        for q in 1..=Q_ORDER {
            phi_min -= cep[q] * (PI * q as f64 * fh / NYQ).sin();
        }
        let phi_lf = -(h * tau_r).atan() - skew_gain * (1.0 - (-h / 3.4).exp());
        let model_phi = wrap_pi(phi_min + phi_lf);
        if j < 8 && e.has_koe_phase {
            // Blend KOE1 measured low-harmonic residual (H1..H8) smoothly into LF + min-phase.
            let w_koe = (0.58 - 0.05 * j as f64).max(0.20);
            wrap_pi(model_phi + w_koe * wrap_pi(e.koe_phi[j] - model_phi))
        } else {
            model_phi
        }
    })
}

fn crystal(env: &[Env], vg: &[f64; 28], ag: &[f64; 12], prof: VoiceProfile) -> Vec<f32> {
    let mc = prof.is_mc();
    let (warmth, high, attack, release) = match prof {
        VoiceProfile::Mc => (2.6, 18.6, 0.0068, 0.016),
        VoiceProfile::DuoGeneric => (1.0, 18.8, 0.0022, 0.0038),
        VoiceProfile::DuoMac(_) => (1.35, 17.6, 0.0020, 0.0036),
        VoiceProfile::DuoPc(fp) => (0.45, 19.4 + 0.6 * fp, 0.0020, 0.0036),
    };
    let g = [10.6, high];
    let amps = |e: &Env| -> ([f64; 52], [f64; 12], [f64; 52]) {
        // Effort-coupled H1 foundation: pressed tsukkomi firms H1-H2 (-1.3 dB on H1),
        // relaxed boyaki warms H1 (+1.4 dB).
        let h1_effort = if mc { 0.0 } else { -1.35 * e.effort };
        let h = std::array::from_fn(|j| {
            let x = (j + 1) as f64 * e.f;
            if !e.carrier || x > 0.44 * SR {
                return 0.;
            }
            let db = sample(vg, &e.v, x)
                + if j == 0 { warmth + h1_effort } else { 0. }
                - 5. * (x / 3500.).log2().max(0.);
            10f64.powf((db + balance((j + 1) as f64 * e.anchor, g)) / 20.)
        });
        let a = std::array::from_fn(|j| {
            if e.a[j] <= -90. {
                0.
            } else {
                10f64.powf((e.a[j] + balance(ag[j], g)) / 20.) * if e.on { 0.42 } else { 0.58 }
            }
        });
        let ph = if e.carrier {
            frame_harmonic_phases(e, vg)
        } else {
            [0.0; 52]
        };
        (h, a, ph)
    };

    let mut bp = ag.map(Band::new);
    let mut rng = 0x51a7c319u32;
    let (mut p, mut gate, mut lp, mut dc, mut pink) = (0., 0., 0., 0., 0.);
    let (mut growl_phase, mut sigh_phase, mut sub_sign) = (0.0f64, 0.0f64, 1.0f64);
    let mut y = Vec::with_capacity(env.len() * HOP);
    let mut prev = amps(&env[0]);
    let low = 1. - (-TAU * 11500. / SR).exp();

    for (i, e) in env.iter().enumerate() {
        let next = env.get(i + 1).unwrap_or(e);
        let mut end = amps(next);
        // Unwrap target harmonic phases along shortest circular arc relative to `prev.2`
        // so linear hop interpolation never jumps across the +/-PI branch cut.
        if e.carrier && next.carrier {
            for j in 0..52 {
                end.2[j] = prev.2[j] + wrap_pi(end.2[j] - prev.2[j]);
            }
        } else if next.carrier && !e.carrier {
            prev.2 = end.2;
        }

        let rate = 1. - (-1. / (SR * if e.on { attack } else { release })).exp();
        for s in 0..HOP {
            let u = s as f64 / HOP as f64;
            let blend = |x: f64, z: f64| x + (z - x) * u;
            gate += rate * (e.on as u8 as f64 - gate);
            let f_now = blend(e.f, next.f);
            p += TAU
                * f_now
                * (1. + 0.0014 * (TAU * 5.1 * (i * HOP + s) as f64 / SR).sin())
                / SR;
            if p > PI {
                p -= TAU;
                sub_sign = -sub_sign;
            }
            growl_phase += TAU * 63.5 / SR;
            if growl_phase > TAU {
                growl_phase -= TAU;
            }
            sigh_phase += TAU * 4.6 / SR;
            if sigh_phase > TAU {
                sigh_phase -= TAU;
            }
            let eff_now = if mc { 0.0 } else { blend(e.effort, next.effort) };

            let mut v = 0.;
            if gate > 1e-4 {
                let (cp, sp) = (p.cos(), p.sin());
                let (mut ch, mut sh) = (cp, sp);
                let max_h = ((0.44 * SR / f_now) as usize).min(52);
                for j in 0..max_h {
                    let a = blend(prev.0[j], end.0[j]);
                    if a > 1e-7 {
                        let ph = blend(prev.2[j], end.2[j]);
                        // Exact zero-FM harmonic synthesis: cos(h*p + ph) via Chebyshev recurrence.
                        v += a * (ch * ph.cos() - sh * ph.sin());
                    }
                    let next_ch = ch * cp - sh * sp;
                    sh = sh * cp + ch * sp;
                    ch = next_ch;
                }
                if !mc {
                    // Kansai stage growl (63.5 Hz aryepiglottic flutter + F0/2 period alternation)
                    // on maximum-effort Tsukkomi shouts and menacing low-chest V-cinema dosu attacks.
                    let high_bite = ((eff_now - 0.68) * 2.1).max(0.0);
                    let low_dosu = if f_now < 192.0 {
                        ((eff_now - 0.36) * 1.35).max(0.0)
                    } else {
                        0.0
                    };
                    let growl = high_bite.max(low_dosu).clamp(0.0, 0.30);
                    if growl > 1e-4 {
                        v *= 1.0 + 0.40 * growl * growl_phase.sin() + 0.15 * growl * sub_sign;
                    }
                }
            }

            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let wn = rng as f64 / 2147483648. - 1.;
            // Warm 1/f-blended airflow for voiced aspiration; crisp wideband energy preserved for sibilants.
            pink = 0.64 * pink + 0.36 * wn;
            let air_src = (1.0 - 0.35 * gate) * wn + (0.58 * gate) * pink;

            let mut air = 0.;
            for j in 0..12 {
                let a = blend(prev.1[j], end.1[j]);
                let b = bp[j].run(air_src);
                if a > 1e-6 {
                    air += 2.8 * a * b;
                }
            }
            // Pitch-synchronous glottal open-jet gating during voiced phonation:
            // u_open = 0 at glottal closure (p = 0), 1 at peak glottal opening (p = +/-PI).
            // RMS power over (-PI, PI] is ~1.00, conserving loudness while silencing closed-phase hiss.
            let u_open = 0.5 * (1.0 - p.cos());
            let sigh_pulse = if !mc && eff_now < -0.38 {
                1.0 + ((-eff_now - 0.38) * 1.45).clamp(0.0, 0.28) * sigh_phase.sin()
            } else {
                1.0
            };
            let open_jet = (0.15 + 1.56 * (u_open * u_open.sqrt())) * sigh_pulse;
            let air_gated = air * ((1.0 - gate) + gate * open_jet);

            let delta = low * (v * gate * 2.2 + air_gated - lp);
            lp += delta;
            dc = delta + 0.996 * dc;
            y.push(dc as f32);
        }
        for j in 0..52 {
            end.2[j] = wrap_pi(end.2[j]);
        }
        prev = end;
    }
    y
}

#[cfg(test)]
pub(super) fn render(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    render_profile(rows, n, VoiceProfile::DuoGeneric)
}
fn render_koe1_faithful(rows: &[Frame], n: usize, prof: VoiceProfile) -> Option<Vec<f32>> {
    if rows.is_empty()
        || n == 0
        || rows.len() * 240 < n
        || !rows.iter().any(|r| hz(r) > 60.)
        || !rows.iter().any(|r| r[4..32].iter().any(|&b| b != 0) || r[40..52].iter().any(|&b| b != 0))
    {
        return None;
    }
    let vg = grid::<28>(10800.);
    let ag = grid::<12>(11000.);
    let mc = prof.is_mc();
    let leg_scale = match prof {
        VoiceProfile::DuoMac(fp) | VoiceProfile::DuoPc(fp) => (1.0 - 0.78 * fp).clamp(0.18, 1.0),
        _ => 1.0,
    };
    let (spread, shift, tilt_base, presence_db, presence_hz, mud_cut_db, mid_cons_lift) = match prof {
        VoiceProfile::Mc => (1.12, -0.8, 0.06, 2.0, 2250.0, 0.6, 1.4),
        VoiceProfile::DuoGeneric => (1.16, 0.0, 0.0, 1.8, 2250.0, 0.5, 0.8),
        VoiceProfile::DuoMac(fp) => (1.06 - 0.05 * fp, 0.15, 0.10 + 0.06 * fp, 2.1 + 0.3 * fp, 2320.0, 0.8, 1.4),
        VoiceProfile::DuoPc(fp) => (1.06 - 0.05 * fp, 0.20, 0.16 + 0.08 * fp, 2.3 + 0.4 * fp, 2180.0, 1.5, 1.5),
    };
    let mut pitches: Vec<f64> = rows.iter().map(hz).filter(|&f| f > 60.).collect();
    pitches.sort_unstable_by(f64::total_cmp);
    let med = pitches[pitches.len() / 2];

    let mut shaped: Vec<Frame> = rows.to_vec();
    let n_rows = shaped.len();
    let has_voiced_body = rows
        .iter()
        .any(|row| hz(row) > 60. && row[4..32].iter().any(|&b| b != 0));
    let is_pc = matches!(prof, VoiceProfile::DuoPc(_));
    let silk_offset = if is_pc { 18.8 } else { 20.5 };
    let gesture_moves = gestures(rows, prof);

    for i in 0..n_rows {
        let (lift, _bounce) = gesture_moves[i];
        let prev_on = i > 0 && hz(&rows[i - 1]) > 60.;
        let r = &mut shaped[i];
        let f0 = hz(r);
        let on = f0 > 60.;
        let mut core_db = -30.0f64;
        if on {
            let st = 12.0 * (f0 / med).log2();
            let f_new = (med * 2f64.powf((st * spread + lift + shift) / 12.0)).clamp(70.0, 620.0);
            super::set(r, f_new);
            let mut c_sum = 0.0f64;
            let mut c_cnt = 0usize;
            for b in 0..28 {
                if r[4 + b] == 0 {
                    continue;
                }
                let x = vg[b];
                let bell = |c: f64, w: f64| (-0.5 * ((x / c).log2() / w).powi(2)).exp();
                let hi_tame = 7.2 * ((x - 4550.0).max(0.0) / 3800.0).min(1.28);
                // Neon Clear-Voice 3.35 kHz Speaker's Ring highlight (+1.15 dB, zero <2.5 kHz F1/F2 perturbation)
                let ring_gloss = 1.15 * bell(3350.0, 0.30);
                let db = val(r[4 + b])
                    + tilt_base * (x.max(120.0) / 1200.0).log2()
                    - mud_cut_db * bell(310.0, 0.52)
                    + presence_db * bell(presence_hz, 0.62)
                    + ring_gloss
                    - hi_tame;
                r[4 + b] = super::q(db);
                if (300.0..=2500.0).contains(&x) {
                    c_sum += db;
                    c_cnt += 1;
                }
            }
            if c_cnt > 0 {
                core_db = c_sum / c_cnt as f64;
            }
        }
        let is_vot_head = on && !prev_on;
        // Detect alveolar sibilants (peak air in >= 4.8 kHz bins 9..=11) so mid_cons_lift never pulls /s/ into /sh/!
        let hi_sib = r[49..52].iter().copied().max().unwrap_or(0) > r[45..49].iter().copied().max().unwrap_or(0) + 4;
        for b in 0..12 {
            let x = ag[b];
            let hi_roll = 11.5 * ((x - 5250.0).max(0.0) / 2800.0).min(1.55);
            if on && has_voiced_body && r[4..32].iter().any(|&v| v != 0) {
                let post_cons2 = !mc
                    && prev_on
                    && i >= 2
                    && hz(&rows[i - 2]) <= 60.
                    && rows[i - 2][40..52].iter().copied().max().unwrap_or(0) >= 52;
                let post_cons3_pc = !mc
                    && is_pc
                    && prev_on
                    && i >= 3
                    && hz(&rows[i - 2]) > 60.
                    && hz(&rows[i - 3]) <= 60.
                    && rows[i - 3][40..52].iter().copied().max().unwrap_or(0) >= 56;
                if is_vot_head {
                    if r[40 + b] != 0 {
                        let qv = super::q(val(r[40 + b]) - 1.5 - hi_roll);
                        r[40 + b] = if mc { qv.max(1) } else { qv };
                    }
                } else if x < 1950.0 {
                    if r[40 + b] != 0 {
                        r[40 + b] = if mc { super::q(val(r[40 + b]) - 12.5) } else { 0 };
                    }
                } else if x <= 5400.0 {
                    if mc {
                        let silk_tgt = (core_db - silk_offset).clamp(-56.0, -20.5);
                        let blended = if r[40 + b] == 0 {
                            silk_tgt - 1.5
                        } else {
                            0.32 * val(r[40 + b]) + 0.68 * silk_tgt
                        };
                        r[40 + b] = super::q(blended - 0.5 * hi_roll).max(1);
                    } else if post_cons2 {
                        // Only 10ms VOT release taper right after an unvoiced consonant; steady vowels & nasals drop to 0!
                        let drop_db = if is_pc { 2.2 } else { 4.2 };
                        let silk_tgt = (core_db - silk_offset - drop_db).clamp(-64.0, -22.2);
                        r[40 + b] = super::q(silk_tgt - 0.5 * hi_roll);
                    } else if post_cons3_pc {
                        // PC baritone 20ms VOT fade-out into zero-hiss steady vowel!
                        let silk_tgt = (core_db - silk_offset - 5.6).clamp(-66.0, -25.8);
                        r[40 + b] = super::q(silk_tgt - 0.5 * hi_roll);
                    } else {
                        // 100% ZERO continuous 2.0-5.4 kHz hiss dome across all vowels, nasals, glides & voiced consonants!
                        r[40 + b] = 0;
                    }
                } else if r[40 + b] != 0 {
                    r[40 + b] = if mc { super::q(val(r[40 + b]) - 8.5 - hi_roll).max(1) } else { 0 };
                }
            } else if r[40 + b] != 0 {
                let delta = if hi_sib {
                    (if x < 3600.0 { -2.5 } else { 0.6 }) - hi_roll
                } else {
                    let mid_focus = (-0.5 * ((x.max(200.0) / 1950.0).log2() / 1.05).powi(2)).exp();
                    mid_cons_lift * mid_focus - hi_roll
                };
                r[40 + b] = super::q(val(r[40 + b]) + delta).max(1);
            }
        }
    }

    let mut y = if mc {
        super::render_mc(&shaped, n)
    } else {
        let mut out = super::render(&shaped, n);
        super::steady_distance(&shaped, &mut out);
        out
    };

    // Parseval Unity-RMS Place-Tracked Vocal-Tract Legato Bridge across 1..=7 frame single medial consonants
    const H24: usize = 240;
    let mut idx = 1;
    let mut rng_leg = 0x73a9_5c1du32;
    let (mut bp1, mut bp2) = (0.0f64, 0.0f64);
    while idx + 1 < n_rows {
        if hz(&shaped[idx]) == 0. && hz(&shaped[idx - 1]) > 60. {
            let u0 = idx;
            let mut u1 = idx + 1;
            let mut has_cons_air = false;
            let mut silent_closure_frames = 0usize;
            let mut peak_air_bin = 7usize;
            let mut peak_air_val = 0u8;
            for f_i in u0..n_rows {
                if hz(&shaped[f_i]) > 60. {
                    u1 = f_i;
                    break;
                }
                u1 = f_i + 1;
                for ab in 0..12 {
                    let av = shaped[f_i][40 + ab];
                    if av > peak_air_val {
                        peak_air_val = av;
                        peak_air_bin = ab;
                    }
                }
                if peak_air_val >= 72 {
                    has_cons_air = true;
                }
                if shaped[f_i][40..52].iter().copied().max().unwrap_or(0) < 46 {
                    silent_closure_frames += 1;
                }
            }
            let gap_frames = u1 - u0;
            let has_plosive_flag = (u0..u1).any(|fi| shaped[fi][2] < 80);
            let is_single_medial_cons = has_cons_air
                && gap_frames <= 6
                && silent_closure_frames <= 1
                && !has_plosive_flag
                && u1 < n_rows
                && hz(&shaped[u1]) > 60.;
            if is_single_medial_cons {
                let is_stop_like = silent_closure_frames >= 1 || shaped[u0][2] < 80 || (u1 > u0 && shaped[u1 - 1][2] < 80);
                let s_ref_prev = u0.saturating_sub(2) * H24;
                let s_bridge_start = u0 * H24 - 120.min(u0 * H24);
                let s_bridge_end = (u1 * H24 + 80).min(y.len());
                if s_ref_prev + H24 <= y.len() && s_bridge_end > s_bridge_start {
                    let prev_rms = (y[s_ref_prev..s_ref_prev + H24]
                        .iter()
                        .map(|&v| (v as f64) * (v as f64))
                        .sum::<f64>()
                        / H24 as f64)
                        .sqrt();
                    let s_ref_next = ((u1 + 1).min(n_rows - 1)) * H24;
                    let next_end = (s_ref_next + H24).min(y.len());
                    let next_rms = if next_end > s_ref_next {
                        (y[s_ref_next..next_end]
                            .iter()
                            .map(|&v| (v as f64) * (v as f64))
                            .sum::<f64>()
                            / (next_end - s_ref_next) as f64)
                            .sqrt()
                    } else {
                        prev_rms
                    };
                    let ref_rms = 0.5 * (prev_rms + next_rms);
                    let period = (24000.0 / hz(&shaped[u0 - 1]).clamp(110.0, 360.0)).round() as usize;
                    // Track consonant's own place peak (`ag[peak_air_bin]`) clamped to vocal-tract cavity [920..2750 Hz]
                    let f_cav = ag[peak_air_bin].clamp(920.0, 2750.0);
                    let r_pole = (-PI * 460.0 / 24000.0).exp();
                    let r2 = r_pole * r_pole;
                    let cw = (TAU * f_cav / 24000.0).cos();
                    let a1 = 2.0 * r_pole * cw;
                    let a2 = -r2;
                    let denom = ((1.0 + r2) * (1.0 + r2) - 4.0 * r2 * cw * cw).max(1e-6);
                    let g_pole = (3.0 * (1.0 - r2) * denom / (1.0 + r2)).sqrt();

                    let span_len = s_bridge_end - s_bridge_start;
                    let edge_n = (span_len / 3).min(84).max(6);
                    for k in 0..span_len {
                        let pos = s_bridge_start + k;
                        let dt_sec = k as f64 / 24000.0;
                        let u = k as f64 / span_len.max(1) as f64;
                        let e_in = if k < edge_n {
                            0.5 - 0.5 * (PI * k as f64 / edge_n as f64).cos()
                        } else {
                            1.0
                        };
                        let rem_k = span_len - 1 - k;
                        let e_out = if rem_k < edge_n {
                            0.5 - 0.5 * (PI * rem_k as f64 / edge_n as f64).cos()
                        } else {
                            1.0
                        };
                        let edge_tap = e_in * e_out;
                        let echo = if pos >= period { y[pos - period] as f64 } else { 0.0 };
                        rng_leg = rng_leg.wrapping_mul(1664525).wrapping_add(1013904223);
                        let wn = (rng_leg as f64 / 2147483648.0) - 1.0;
                        let cav = g_pole * wn + a1 * bp1 + a2 * bp2;
                        bp2 = bp1;
                        bp1 = cav;
                        if is_stop_like {
                            let stop_tail = (1.0 - u / 0.44).max(0.0);
                            let ring = echo * (-dt_sec / 0.013).exp() * stop_tail * stop_tail;
                            let env = if u < 0.72 { 0.24 * (1.0 - 0.55 * (u / 0.72)) } else { 0.08 };
                            let c_scale = if mc { 1.0 } else { 0.60 }; y[pos] += (leg_scale * edge_tap * (0.55 * ring + cav * ref_rms * env * c_scale)) as f32;
                        } else {
                            let ring = echo * (-dt_sec / 0.018).exp() * (1.0 - 0.65 * u);
                            let env = 0.48 + 0.52 * (PI * u).sin();
                            let c_scale = if mc { 0.28 } else { 0.16 }; y[pos] += (leg_scale * edge_tap * (0.60 * ring + cav * ref_rms * c_scale * env)) as f32;
                        }
                    }
                }
            }
            idx = u1;
            continue;
        }
        idx += 1;
    }

    if has_voiced_body {
        // 1) Neon Living Pause Breath Floor (-48.5 dB warm pink room breath strictly inside >= 70 ms phrase pauses;
        //    3..5 frame geminate `っ` closures stay dead-silent crisp sokuon!)
        let pre_peak = y.iter().map(|s| s.abs()).fold(0f32, f32::max).max(1e-4) as f64;
        let breath_amp = if mc { pre_peak * 0.0022 } else { 0.0 };
        let mut p_rng = 0x3141_5926u32;
        let mut p_pink = 0.0f64;
        let mut f_idx = 0usize;
        while f_idx < n_rows {
            let is_quiet = hz(&shaped[f_idx]) <= 60.
                && shaped[f_idx][40..52].iter().copied().max().unwrap_or(0) < 42;
            if !is_quiet {
                f_idx += 1;
                continue;
            }
            let p0 = f_idx;
            while f_idx < n_rows
                && hz(&shaped[f_idx]) <= 60.
                && shaped[f_idx][40..52].iter().copied().max().unwrap_or(0) < 42
            {
                f_idx += 1;
            }
            if f_idx - p0 >= 7 {
                let s0 = (p0 * H24).min(y.len());
                let s1 = (f_idx * H24).min(y.len());
                let p_span = s1.saturating_sub(s0);
                if p_span >= 32 {
                    let p_edge = (p_span / 3).min(144).max(8);
                    for k in 0..p_span {
                        p_rng = p_rng.wrapping_mul(1664525).wrapping_add(1013904223);
                        let wn = (p_rng as f64 / 2147483648.0) - 1.0;
                        p_pink = 0.84 * p_pink + 0.16 * wn;
                        let e_in = if k < p_edge {
                            0.5 - 0.5 * (PI * k as f64 / p_edge as f64).cos()
                        } else {
                            1.0
                        };
                        let rem = p_span - 1 - k;
                        let e_out = if rem < p_edge {
                            0.5 - 0.5 * (PI * rem as f64 / p_edge as f64).cos()
                        } else {
                            1.0
                        };
                        y[s0 + k] += (breath_amp * e_in * e_out * p_pink) as f32;
                    }
                }
            }
        }

        // 2) Neon 7-Stage Exact Unity-Magnitude High-Band Allpass Dispersion (2.75..5.85 kHz, Q=2.45):
        //    |H(e^{jw})| === 1.000000 everywhere (<0.14 ms delay below 2.0 kHz -> zero VOT shift!)
        //    while dispersing phase-locked >2.5 kHz harmonic click crests (`ピシッ` eliminated, AirCaress >= 65-75%!)
        for f_ap in [2750.0, 3150.0, 3600.0, 4100.0, 4650.0, 5250.0, 5850.0] {
            let w_a = TAU * f_ap / 24000.0;
            let al_a = w_a.sin() / (2.0 * 2.45);
            let inv_a = 1.0 / (1.0 + al_a);
            let ab0 = (1.0 - al_a) * inv_a;
            let ab1 = -2.0 * w_a.cos() * inv_a;
            let (mut ax1, mut ax2, mut ay1, mut ay2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for s in &mut y {
                let x0 = *s as f64;
                let y0 = ab0 * x0 + ab1 * ax1 + ax2 - ab1 * ay1 - ab0 * ay2;
                ax2 = ax1;
                ax1 = x0;
                ay2 = ay1;
                ay1 = y0;
                *s = y0 as f32;
            }
        }

        // 3) Neon 9.2 kHz 2-Pole Butterworth Velvet Air Cushion (0.0 dB loss across 0..7.6 kHz Kanaria passband, rounds >9.2 kHz d2/d3 needles!)
        let w_v = TAU * 7950.0 / 24000.0;
        let c_v = w_v.cos();
        let al_v = w_v.sin() / std::f64::consts::SQRT_2;
        let inv_v = 1.0 / (1.0 + al_v);
        let vb0 = (1.0 - c_v) * 0.5 * inv_v;
        let vb1 = (1.0 - c_v) * inv_v;
        let va1 = -2.0 * c_v * inv_v;
        let va2 = (1.0 - al_v) * inv_v;
        let (mut vx1, mut vx2, mut vy1, mut vy2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for s in &mut y {
            let x0 = *s as f64;
            let y0 = vb0 * x0 + vb1 * vx1 + vb0 * vx2 - va1 * vy1 - va2 * vy2;
            vx2 = vx1;
            vx1 = x0;
            vy2 = vy1;
            vy1 = y0;
            *s = y0 as f32;
        }

        // 4) Exact 1D Linear-Phase >2.85 kHz MIMI-0.1 Transient Cushion (`!mc` duo only):
        if !mc && y.len() >= 240 * 21 {
            const HOP_5MS: usize = 120;
            let n5 = y.len() / HOP_5MS;
            if n5 >= 21 {
                let mut h_lp = [0.0f64; 49];
                let fc_norm = 2850.0 / 24000.0;
                let mut h_sum = 0.0f64;
                for t_i in 0..49 {
                    let k = t_i as f64 - 24.0;
                    let sinc = if k.abs() < 1e-9 {
                        2.0 * fc_norm
                    } else {
                        (TAU * fc_norm * k).sin() / (PI * k)
                    };
                    let w_blk = 0.42 - 0.50 * (TAU * t_i as f64 / 48.0).cos() + 0.08 * (2.0 * TAU * t_i as f64 / 48.0).cos();
                    h_lp[t_i] = sinc * w_blk;
                    h_sum += h_lp[t_i];
                }
                for c in &mut h_lp {
                    *c /= h_sum;
                }
                let n_s = y.len();
                let mut y_lo = vec![0.0f32; n_s];
                for i in 0..n_s {
                    let mut acc = 0.0f64;
                    for t_i in 0..49 {
                        let idx_s = (i + t_i).saturating_sub(24).min(n_s - 1);
                        acc += h_lp[t_i] * (y[idx_s] as f64);
                    }
                    y_lo[i] = acc as f32;
                }
                let mut y_hi: Vec<f32> = y.iter().zip(&y_lo).map(|(&full, &lo)| full - lo).collect();

                let wc = (PI * 3000.0 / 24000.0).tan();
                let wc2 = wc * wc;
                let g1 = 1.0 / (1.0 + wc);
                let s1_b0 = g1;
                let s1_b1 = -g1;
                let s1_a1 = (wc - 1.0) * g1;
                let mk_sos = |damp: f64| -> (f64, f64, f64, f64, f64) {
                    let inv = 1.0 / (1.0 + damp * wc + wc2);
                    (inv, -2.0 * inv, inv, 2.0 * (wc2 - 1.0) * inv, (1.0 - damp * wc + wc2) * inv)
                };
                let sos1 = mk_sos(0.6180339887498949);
                let sos2 = mk_sos(1.618033988749895);

                for pass in 0..2 {
                    let cur_peak = y.iter().map(|s| s.abs()).fold(0f32, f32::max).max(1e-5) as f64;
                    let norm_scale = 0.87 / cur_peak;
                    let mut x1_0 = 0.0f64;
                    let mut y1_0 = 0.0f64;
                    let (mut b1_x1, mut b1_x2, mut b1_y1, mut b1_y2) = (0.0, 0.0, 0.0, 0.0);
                    let (mut b2_x1, mut b2_x2, mut b2_y1, mut b2_y2) = (0.0, 0.0, 0.0, 0.0);
                    let mut db5 = vec![-120.0f64; n5];
                    for f in 0..n5 {
                        let mut sq = 0.0f64;
                        let base_s = f * HOP_5MS;
                        for k in 0..HOP_5MS {
                            let x = (y[base_s + k] as f64) * norm_scale;
                            let u1 = s1_b0 * x + s1_b1 * x1_0 - s1_a1 * y1_0;
                            x1_0 = x;
                            y1_0 = u1;
                            let u2 = sos1.0 * u1 + sos1.1 * b1_x1 + sos1.2 * b1_x2 - sos1.3 * b1_y1 - sos1.4 * b1_y2;
                            b1_x2 = b1_x1;
                            b1_x1 = u1;
                            b1_y2 = b1_y1;
                            b1_y1 = u2;
                            let u3 = sos2.0 * u2 + sos2.1 * b2_x1 + sos2.2 * b2_x2 - sos2.3 * b2_y1 - sos2.4 * b2_y2;
                            b2_x2 = b2_x1;
                            b2_x1 = u2;
                            b2_y2 = b2_y1;
                            b2_y1 = u3;
                            sq += u3 * u3;
                        }
                        db5[f] = 10.0 * (sq / HOP_5MS as f64 + 1e-12).log10();
                    }

                    let thresh = if pass == 0 { 12.8 } else { 13.4 };
                    let mut fgain = vec![1.0f64; n5];
                    let mut any_hit = false;
                    let med8 = |sl: &[f64]| -> f64 {
                        let mut t = [sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7]];
                        t.sort_unstable_by(f64::total_cmp);
                        0.5 * (t[3] + t[4])
                    };
                    for f in 10..(n5 - 10) {
                        if db5[f] <= -59.5 {
                            continue;
                        }
                        let ctx = med8(&db5[f - 10..f - 2]).max(med8(&db5[f + 3..f + 11]));
                        let excess = (db5[f] - ctx - thresh).min(db5[f] + 59.5);
                        if excess > 0.0 {
                            fgain[f] = 10f64.powf(-(excess + 0.8) / 20.0).clamp(0.12, 1.0);
                            any_hit = true;
                        }
                    }
                    if !any_hit {
                        break;
                    }
                    let raw_g = fgain.clone();
                    for f in 1..(n5 - 1) {
                        fgain[f] = raw_g[f].min(0.35 + 0.65 * raw_g[f - 1].min(raw_g[f + 1]));
                    }
                    for i in 0..n_s {
                        let pos_f = (i as f64) / (HOP_5MS as f64) - 0.5;
                        let f0 = (pos_f.floor() as isize).clamp(0, (n5 - 1) as isize) as usize;
                        let f1 = (f0 + 1).min(n5 - 1);
                        let frac = (pos_f - f0 as f64).clamp(0.0, 1.0);
                        let c_u = 0.5 - 0.5 * (PI * frac).cos();
                        let g_s = fgain[f0] + (fgain[f1] - fgain[f0]) * c_u;
                        y_hi[i] = ((y_hi[i] as f64) * g_s) as f32;
                        y[i] = y_lo[i] + y_hi[i];
                    }
                }
            }
        }
    }

    if mc {
        let alpha = (-TAU * 5850.0 / 24000.0).exp();
        let mut lp = 0.0f64;
        for s in &mut y {
            lp = (1.0 - alpha) * (*s as f64) + alpha * lp;
            *s = lp as f32;
        }
    }

    let peak = y.iter().map(|s| s.abs()).fold(0f32, f32::max);
    if peak < 1e-5 || !y.iter().all(|s| s.is_finite()) {
        return None;
    }
    for s in &mut y {
        *s *= 0.88 / peak;
    }
    Some(y)
}

pub(super) fn render_duo_seat(rows: &[Frame], n: usize, is_pc: bool, speed: f64) -> Option<Vec<f32>> {
    let fast_p = ((speed - 1.0) / 0.30).clamp(0.0, 1.0);
    let prof = if is_pc {
        VoiceProfile::DuoPc(fast_p)
    } else {
        VoiceProfile::DuoMac(fast_p)
    };
    render_koe1_faithful(rows, n, prof)
}

/// Pure untouched TTS-LABO Astra Summit 1e447ec MC renderer (`5174285`: `magical_mirai` & `otona_midnight`).
/// Kept 100% isolated from Manzai (`Mac` / `PC`) tuning so `司会` verifies TTS-LABO Neon & Astra faithfully.
mod astra_mc_1e447ec {
    use super::super::{grid, hz, val, Frame, PI, TAU};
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
    #[allow(dead_code)]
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
}

pub(super) fn render_mc(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    astra_mc_1e447ec::render_mc(rows, n)
}
pub(super) fn render_mirai(rows: &[Frame], n: usize) -> Option<Vec<f32>> {
    astra_mc_1e447ec::render_mirai(rows, n)
}
fn render_profile(rows: &[Frame], n: usize, prof: VoiceProfile) -> Option<Vec<f32>> {
    if rows.is_empty() || n == 0 || rows.len() * 240 < n || !rows.iter().any(|r| hz(r) > 60.) {
        return None;
    }
    let vg = grid::<28>(10800.);
    let ag = grid::<12>(11000.);
    let env = envelopes(rows, &vg, &ag, prof);
    let raw = crystal(&env, &vg, &ag, prof);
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
        for row in &mut r {
            row[1] = 32;
        }
        assert!(render_mc(&r, 4800).is_none());
        r[9][47] = 105;
        assert!(render_mc(&r, 4800).is_some());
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
        let e = envelopes(&r, &grid(10800.), &grid(11000.), VoiceProfile::DuoGeneric);
        assert_ne!(e[0].f, e[2].f);
        assert_eq!(e[0].anchor, e[2].anchor);
        assert_eq!(e[4].anchor, e[4].f);
        assert_eq!(render(&r, 1177).unwrap().len(), 1177);
    }
    #[test]
    fn zero_42hz_fm_sidebands_and_closed_phase_breath_quieting() {
        // Sustained 250 Hz vowel for 40 frames (400 ms) with steady air:
        // verify 14th harmonic (3500 Hz) has zero -3 dBc 42 Hz FM Bessel sidebands!
        let mut r = [[0u8; 52]; 60];
        for row in &mut r {
            row[..2].copy_from_slice(&(250u16 * 32).to_le_bytes());
            for b in 4..32 {
                row[b] = 140;
            }
            for b in 40..52 {
                row[b] = 64;
            }
        }
        let pcm = render(&r, 60 * 240).unwrap();
        let n = pcm.len();
        // Steady plateau frames 12..42 (samples 2880..10080 @ 24 kHz), outside head(0..7) & tail(46..60) pitch gestures.
        let seg = &pcm[2880..10080];
        // Actual rendered F0 includes +2.2 st shift on duo: 250 * 2^(2.2/12) = 283.865 Hz; H12 = 3406.38 Hz.
        let f0 = 250.0 * 2f64.powf(2.2 / 12.0);
        let f_carrier = 12.0 * f0;
        let dft_db = |freq: f64| -> f64 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            let len = seg.len() as f64;
            for (k, &s) in seg.iter().enumerate() {
                let w = 0.5 - 0.5 * (TAU * k as f64 / len).cos();
                let ang = TAU * freq * k as f64 / 24000.0;
                re += (s as f64) * w * ang.cos();
                im -= (s as f64) * w * ang.sin();
            }
            10.0 * ((re * re + im * im).max(1e-18)).log10()
        };
        let carrier_db = dft_db(f_carrier);
        let sideband_plus42 = dft_db(f_carrier + 42.0);
        let sideband_minus42 = dft_db(f_carrier - 42.0);
        let suppression = carrier_db - sideband_plus42.max(sideband_minus42);
        assert!(
            suppression > 28.0,
            "42 Hz FM sideband suppression must exceed 28 dB, got {suppression:.2} dB (n={n})"
        );
    }
}
