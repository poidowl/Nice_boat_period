//! Astra Solo 02 for the two manzai seats. Share the station's kana tokenizer,
//! the KOE1 renderer and mouth types. No guide waveform and no second synth.
//! One 10 ms score drives pitch, articulation, lip-sync and subtitle onsets.
#[path = "summit.rs"]
mod summit;
pub fn summit_voice(reading: &str, targets: &[&str]) -> Option<crate::kuda::TimedUtterance> {
    summit::timed(reading, targets)
}

use super::{
    energy, erb, grid, hz, interp, level, q, render, resolve, set, steady_distance, val, Control,
    Frame, H,
};
use crate::kuda::text::{decode_mora, eff_place, Consonant as C, MoraKind::*, Place, Vowel::*};
use crate::kuda::{mouth_spans, parse_moras, MoraEvent, TimedUtterance};
use crate::manzai::VoiceOverride;
use crate::roles::{cast_role, Role};
use std::f64::consts::PI;
use std::path::Path;

#[derive(Default)]
struct Score {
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

// Pitch targets are held across a mora. The shared oscillator interpolates
// across boundaries, including the small final lift on questions.
#[derive(Clone, Copy, PartialEq)]
enum Seat {
    Pc,
    Mac,
}
fn score(text: &str, seat: Seat, speed: f64) -> Option<Score> {
    let units: Vec<_> = parse_moras(text).iter().map(|m| decode_mora(m)).collect();
    if units.is_empty() || units.len() > 400 {
        return None;
    }
    let mut sc = Score::default();
    let dur = |n: usize| (n as f64 / speed).round() as usize;
    sc.rest(5);
    let mut pos = 0;
    let mut was_devoiced = false;
    let mut prior = None;
    let mut spent = 0;
    for (i, m) in units.iter().enumerate() {
        if m.kind == Pau {
            sc.rest(dur(20));
            pos = 0;
            spent = 0;
            prior = None;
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
        let end = next.is_none_or(|n| n.kind == Pau);
        let question = next.is_none() && text.trim_end().ends_with(['?', '？']);
        let v = if m.kind == Long { Some(prior?) } else { m.v };
        prior = v;
        let devoiced = !was_devoiced
            && matches!(v, Some(I | U))
            && unvoiced(m.c)
            && next.is_some_and(|n| n.kind == Cv && unvoiced(n.c));
        let nc = dur(ticks(m.c));
        let nv = dur(if m.kind == Q {
            9
        } else if m.kind == N {
            10
        } else if devoiced {
            5
        } else if end {
            13
        } else if m.kind == Long {
            11
        } else {
            9
        });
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
            is_utt_end: next.is_none(),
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
            let lung = (1. - (spent - nc - nv + j) as f64 / 900.).max(0.58);
            let (voice, fric, burst) = if j < nc {
                let phase = (j as f64 + 0.5) / nc as f64;
                let voiced = match m.c {
                    C::Y | C::W | C::M | C::N | C::R => 0.91,
                    C::B | C::D | C::G => 0.48,
                    C::Z | C::J => 0.63,
                    _ => 0.,
                };
                let hiss = match m.c {
                    C::S | C::Sh => 0.77,
                    C::H | C::F => 0.61,
                    C::J | C::Z => 0.52,
                    C::Ts | C::Ch if phase > 0.35 => 0.86,
                    _ => 0.,
                };
                let burst =
                    if matches!(m.c, C::P | C::K | C::T | C::B | C::D | C::G | C::Ts | C::Ch) {
                        0.45 * (-0.5 * ((nc as f64 - j as f64 - 1.7) / 0.72).powi(2)).exp()
                    } else {
                        0.
                    };
                (voiced, hiss * (PI * phase).sin(), burst)
            } else {
                let attack = if nc > 0 && unvoiced(m.c) {
                    (0.64 + 0.18 * (j - nc) as f64).min(1.)
                } else {
                    1.
                };
                let tail = if end { 1. - 0.65 * u.powi(5) } else { 1. };
                (if devoiced { 0. } else { attack * tail }, 0., 0.)
            };
            sc.frame(hz, voice, fric, burst, lung);
        }
        pos += 1;
    }
    sc.rest(10);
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
    let mut rows = resolve(&control, None, if seat == Seat::Pc { 0 } else { 1 })?;
    let h = grid::<28>(10800.);
    let (pitch, spread) = if seat == Seat::Pc {
        (140., 0.87)
    } else {
        (258., 1.01)
    };
    for (i, m) in rows.iter_mut().enumerate() {
        if hz(m) == 0. {
            continue;
        }
        let f = pitch * hz_scale * sc.f0_fr[i] / 286.;
        let old: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
        let body = h.map(|u| interp(&old, erb(u / spread, 28, 10800.)));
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
                ((peak + 55.) * 0.48).clamp(0., 8.)
            } else if i >= release && hz(row) > 0. && !e.devoiced {
                // Ease in across the vowel boundary. Spare the consonant.
                (2. * (i - release) as f64 + 1.).min(4.)
            } else {
                continue;
            };
            for (v, weight) in row[40..]
                .iter_mut()
                .zip([1., 1., 1., 1., 1., 1., 1., 0.94, 0.84, 0.72, 0.48, 0.20])
            {
                if *v > 0 {
                    // Keep the same random draws on all subsequent frames.
                    *v = q(val(*v) - cut * weight).max(1);
                }
            }
        }
    }
}

// Only after inflection: the energy estimate needs the pitches we actually play.
// Keep the robot clock, consonants, devoicing and the glide into a palatal vowel.
fn mac_smile(sc: &Score, rows: &mut [Frame]) {
    // Approximate the 255 independent bins of render() by ERB cell widths.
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
            let t = (i - a) as f64;
            let left = (b - i) as f64 - 0.5;
            let onset = ease((t - if e.pal { 2. } else { 0. }) / 2.5);
            let body = onset * ease(left / 2.5);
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
            let cut = (noise - voice + 39.).clamp(0., 14.) * onset;
            // Fade the air along with the tone. Keep all active noise bins
            // nonzero so later cycles consume the same sequence of random draws.
            for (x, w) in m[40..]
                .iter_mut()
                .zip([0.65, 0.7, 0.8, 0.9, 1., 1., 1., 1., 1., 0.9, 0.7, 0.55])
            {
                if *x > 0 {
                    *x = q(val(*x) - w * cut - 4.5 * release).max(1);
                }
            }
            // Round the vowel, then let go. Lift only weak upper harmonics
            // above the 5.4 kHz knot. Do not boost the sibilant region.
            for (j, x) in m[4..32].iter_mut().enumerate() {
                if *x == 0 {
                    continue;
                }
                let tint = match j {
                    7..=10 => 2.2,
                    11..=12 => 0.8,
                    18..=21 => -1.8,
                    23..=26 => (voice - 52. - shape[j]).clamp(0., 4.),
                    _ => 0.,
                };
                *x = q(shape[j] + lift + body * tint - release * if j >= 16 { 7. } else { 4.5 });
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
        for i in a..end.min(b + 6) {
            let m = &mut rows[i];
            let dt = i as f64 + 0.5 - b as f64;
            // A broad hiss identifies the consonant. Only rein in prominent
            // peaks and soften the last burst approaching the vowel.
            if dt < 1. {
                let peak = val(*m[46..].iter().max().unwrap());
                let cut = ((peak + 64.) * 0.18).clamp(0., 3.2);
                for (x, w) in m[45..]
                    .iter_mut()
                    .zip([0.15, 0.48, 0.86, 1., 1., 0.76, 0.34])
                {
                    if *x > 0 {
                        *x = q(val(*x) - cut * w).max(1);
                    }
                }
            }
            // Estimate the strongest upper partial relative to the whole
            // voiced frame. Concentrate on the first few cycles of the vowel.
            let f = hz(m);
            if f == 0. || dt < -3. {
                continue;
            }
            let env: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
            let strongest = ((2100. / f).ceil() as usize..=(5000. / f) as usize)
                .map(|k| interp(&env, erb(f * k as f64, 28, 10800.)))
                .fold(-95., f64::max);
            let excess = (strongest - energy(&env, f) + 24.).clamp(0., 8.);
            let cut = excess * 0.9 * (-0.5 * ((dt - 1.2) / 2.1).powi(2)).exp();
            for (x, w) in m[19..27]
                .iter_mut()
                .zip([0.28, 0.88, 1., 1., 1., 0.93, 0.75, 0.16])
            {
                *x = q(val(*x) - cut * w);
            }
        }
    }
}

// R3. Carry a little of the consonant into the vowel in linear power.
// Normalize each source frame's kernel inside this mora. Silent cells stay
// closed so the renderer keeps the same noise draw sequence.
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

// Roll off the upper partials at release, then reopen by 50 ms. Compress
// the hiss according to its own peak, including devoiced syllables.
fn clear_release(sc: &Score, rows: &mut [Frame]) {
    // Maximum cuts in dB at the upper ERB knots of each generator.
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
        for (offset, row) in rows[a..end].iter_mut().enumerate() {
            // Frame centres in 10 ms ticks relative to the vowel onset.
            let t = (a + offset) as f64 + 0.5 - b as f64;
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
            cut(&mut row[14..32], &voice, attack);
            cut(&mut row[45..], &air, strength);
        }
    }
}

// Read only the pitch plan, without synthesizing a guide waveform. Match
// consonant and vowel spans independently so the mouth stays on Solo time.
fn inflect(
    sc: &Score,
    rows: &mut [Frame],
    text: &str,
    opts: &crate::kuda::KudaOptions,
) -> Option<()> {
    let settings = super::super::score_options(opts);
    let neon = crate::kuda::score::build_score(text, &settings);
    let mut events = neon
        .events
        .iter()
        .filter(|e| e.kind != Pau && !e.raw.is_empty());
    let mut line = vec![0.; rows.len()];
    for dst in &sc.events {
        let src = events.next()?;
        if src.raw != dst.raw {
            return None;
        }
        let start = (dst.a * 100.).round() as usize;
        let end = (dst.e * 100.).round() as usize;
        for i in start..end {
            let t = (i as f64 + 0.5) * 0.01;
            let (a, b, c, d) = if t < dst.c_end {
                (dst.a, dst.c_end, src.a, src.c_end)
            } else {
                (dst.c_end, dst.e, src.c_end, src.e)
            };
            let u = c + (t - a) / (b - a) * (d - c);
            line[i] = interp(&neon.f0_fr, u / neon.fpz - 0.5);
        }
    }
    if events.next().is_some() {
        return None;
    }
    // Preserve each robot's geometric mean pitch, including the live override.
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
    if work.join("astra_duo.off").exists() || std::env::var("ASTRA_DUO").as_deref() == Ok("0") {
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
    let mut rows = rows(
        &sc,
        seat,
        v.hz_scale.clamp(0.95, 1.05),
        v.breath_scale.clamp(0.8, 1.3),
    )?;
    inflect(&sc, &mut rows, text, opts)?;
    let smile = seat == Seat::Mac && !work.join("mac_smile.off").exists();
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
    super::phrase_arcs(&mut rows, &sc.events);
    super::clear_vowels(&mut rows, &sc.events);
    super::shared_vowel_filter(&mut rows, &sc.events);
    // Keep each seat's KOE1 performance and clock. Roll back per seat
    // without switching the host, re-scoring, or moving mask boundaries.
    let off = if seat == Seat::Pc { "pc_summit.off" } else { "mac_summit.off" };
    let n = rows.len() * H;
    let summit = if work.join(off).exists() {
        None
    } else {
        super::astra_fit::render(&rows, n).filter(|y| {
            y.len() == n && y.iter().all(|v| v.is_finite()) && y.iter().any(|v| v.abs() > 1e-5)
        })
    };
    let rendered_summit = summit.is_some();
    let y = summit.unwrap_or_else(|| {
        let mut old = render(&rows, n);
        steady_distance(&rows, &mut old);
        old
    });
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
        voice_route: if rendered_summit {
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
            0, 0, 0, 0, 0, -2, -5, -12, -18, -23, -26, -30, -32, -36, -40, -43, -40, -31,
        ],
        [
            0, 0, 0, 0, 0, -2, -4, -12, -16, -24, -29, -32, -33, -37, -41, -43, -40, -28,
        ],
        [
            0, 0, 0, 0, 0, -2, -5, -11, -15, -21, -28, -30, -32, -37, -42, -43, -38, -28,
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
    for e in &sc.events {
        let Some(v) = e.v else { continue };
        if e.devoiced || e.e <= e.c_end {
            continue;
        }
        let start = (e.c_end * 100.).round() as usize;
        let end = (e.e * 100.).round() as usize;
        let table = &VOWELS[v.index()];
        for i in start..end {
            let m = &mut rows[i];
            let f = hz(m);
            if f == 0. {
                continue;
            }
            let u = (i - start) as f64 + 0.5;
            let t = (u / (end - start) as f64 * 3. - 0.5).clamp(0., 2.);
            let j = (t as usize).min(1);
            let blend = t - j as f64;
            let target: [f64; 18] = std::array::from_fn(|k| {
                (1. - blend) * table[j][k] as f64 + blend * table[j + 1][k] as f64
            });
            let ease = (u.min((end - start) as f64 - u) / 1.8).clamp(0., 1.);
            // Keep the /j/ glide before applying a plain vowel profile.
            // talk::resolve holds it to +24 ms and smooths the release.
            let onset = if e.pal {
                ((u - 2.5) / 2.).clamp(0., 1.)
            } else {
                1.
            };
            let mix = amount * ease * ease * (3. - 2. * ease) * onset * onset * (3. - 2. * onset);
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
                let aim = interp(&target, erb(h[k] / spread, 28, 10800.));
                next[k] = old[k] * (1. - mix) + aim * mix;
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
                    let e = plan.events.iter().find(|e| e.a <= t && t < e.e).unwrap();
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
