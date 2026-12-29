//! Astra Talk MC. Host01's 24 kHz, 10 ms KOE1 v1 path. Each row is
//! F0/32 Hz code, attack, shimmer, 28 ERB levels, 8 phase offsets and
//! 12 noise densities. The score and frame clock are local to Astra.
// Solo02 resolver from poidowl/TTS-LABO 3858bc8, MIT (c) 2026 poidowl.
#[path = "summit_kana.rs"]
mod kana;
use kana::*;
// Local deterministic xorshift stream for air and microvariation.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e3779b97f4a7c15))
    }
    fn random_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / 9007199254740992.
    }
    fn uniform_f64(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random_f64()
    }
}
use std::f64::consts::PI;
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
fn energy(x: &[f64], f: f64) -> f64 {
    db((1..=(10800. / f) as usize)
        .map(|k| pow(interp(x, erb(k as f64 * f, 28, 10800.))))
        .sum())
}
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

fn gestures(sc: &Score, rows: &mut [Frame], vowel: &[f64]) {
    for (idx, e) in sc.events.iter().enumerate() {
        if e.devoiced || e.v.is_none() || e.e <= e.c_end {
            continue;
        }
        let ma = e.c == C::M && !e.pal && e.v == Some("a");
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
    let release = match c {
        C::K | C::T => 0., // Already shaped by the closure clock.
        _ => bell(dt, -0.016, 0.008),
    };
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

// Local adjustment to the noise spectrum. Keep the central portion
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

// Experiment for the short "ﾋｭｶ" in あした. An independent noise target for
// devoiced /i/ can restart the hiss near 3 kHz. Test one continuous envelope
// and a softer stop separately. One listener heard less impact with both.
// No inference yet about intelligibility or the cause of the percept.
fn resolve(sc: &Score, n: usize, zone: usize) -> Option<Vec<Frame>> {
    let count = n.div_ceil(H);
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
    for e in &sc.events {
        if matches!(e.kind, MoraKind::Pau | MoraKind::Q) {
            continue;
        }
        if e.is_phrase_start {
            phrase_start = e.a;
        }
        let v = if e.kind == MoraKind::N {
            "n"
        } else {
            e.v.unwrap_or("u")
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
            vo[i] = sample(&sc.vo_sm, i);
            form[i] = target(v);
            if e.kind == MoraKind::N {
                let phase = (t - e.a) / (e.e - e.a);
                form[i][1] = nasal_f2(e.n_place, phase);
            }
            let cons = t < b;
            if matches!(e.c, C::P | C::G | C::B | C::D) {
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
                    C::T => 3900.,
                    C::D => 3700.,
                    C::B => 1100.,
                    C::P => 1300.,
                    _ => 0.,
                };
                if center > 0. {
                    // A stop gets one release on the score clock. Keep the
                    // /t/ cue close to vowel onset and /k/ slightly earlier.
                    // Affricates share a single envelope with their friction.
                    let burst = sample(&sc.burst_sm, i);
                    let flow = sample(&sc.fric_sm, i);
                    let strength = match e.c {
                        C::K => 0.36 * bell(t, b - 0.016, 0.005),
                        C::T => 0.49 * bell(t, b - 0.015, 0.004),
                        C::Ts | C::Ch => (1.16 * flow.powf(1.6)).max(1.1 * burst),
                        C::S => flow.powf(1.5),
                        C::G | C::D | C::B | C::P => (1.8 * burst)
                            .min(1.).max(0.88 * bell(t, b - 0.016, 0.008)),
                        _ => (1.16 * flow).min(1.)
                            .max(0.65 * (PI * (t - e.a) / (b - e.a)).sin()),
                    };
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
                {
                    // Smooth the edges. P concentrates its energy at release.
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
    let center = median(valid.iter().map(|&i| sample(&sc.f0_fr, i)).collect());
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
                (327. * (sample(&sc.f0_fr, i) / center).powf(0.83) * 2f64.powf(wob * 49. / 1200.))
                    .clamp(175., 493.);
            set(m, f);
            let [a, b, c, offset] = form[i];
            let amp = -16.4
                + closure_db[i]
                + offset
                + 2. * db(vo[i])
                + 0.9 * db(sample(&sc.p_lung_sm, i).clamp(0.19, 2.))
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
                    - ((sample(&sc.rd_sm, i) - 1.4) * 5.).clamp(-3., 6.) * (h[j] / 2600.).min(1.);
            }
            let norm = energy(&body, f);
            for j in 0..28 {
                m[4 + j] = q(amp + body[j] - norm)
            }
            for j in 0..12 {
                air[i][j] = air[i][j].max(
                    amp - 51. + 6. * bell(g[j], b, 480.) + 3. * bell(g[j], c, 730.)
                        - (g[j] - 4000.).max(0.) / 550.
                        + (24. * (sample(&sc.chink_sm, i) - 0.09)).clamp(-3., 3.),
                );
            }
        }
        for j in 0..12 {
            m[40 + j] = q(air[i][j])
        }
    }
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
        if f > 0. {
            let mut body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
            for j in 0..28 {
                body[j] = val(q(body[j]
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

    // Inhalation lives in the payload, including on independent decoders.
    for &(start, len) in &sc.inhales {
        for j in 0..len {
            let u = (j as f64 + 0.5) / len as f64;
            let level = -67. + 20. * (PI * u).sin().log10();
            for (bin, &freq) in g.iter().enumerate() {
                rows[start + j][40 + bin] = q(level - 10. * (freq / 1700.).log2().abs());
            }
        }
    }

    Some(rows)
}

use crate::kuda::{mouth_spans, text, MoraEvent, TimedUtterance};

#[path = "kokoro.rs"]
mod kokoro;

// AKINA 0.12 compiler + synthetic whisper atlas + Sparkless, embedded in
// the binary so an atomic station update cannot pair mismatched versions.
#[path="genesis.rs"]
mod genesis;
fn maxi_voice(text: &str, timing: &[TimedMora], events: &mut [MoraEvent]) -> Option<TimedUtterance> {
    let (bytes, stats, clauses) = genesis::render(text, events.len())?;
    let voice = fs01_voice(&bytes, Some(clauses), timing, events)?;
    if stats[2] > 0 {
        crate::kuda::record_join_loss((stats[0] as u16, stats[1] as u16));
    }
    Some(voice)
}

fn akina_voice(text: &str, timing: &[TimedMora], events: &mut [MoraEvent]) -> Option<TimedUtterance> {
    use std::process::{Command, Stdio};
    use std::io::Write;
    let mut child = ["node", "/opt/homebrew/bin/node", "/usr/local/bin/node", "/usr/bin/node"]
        .iter().find_map(|exe| Command::new(exe).arg("-").arg(text)
            .env_remove("NODE_OPTIONS").stdin(Stdio::piped()).stdout(Stdio::piped())
            .stderr(Stdio::piped()).spawn().ok())?;
    let sent = child.stdin.take()?.write_all(include_bytes!("akina.cjs"));
    let output = child.wait_with_output().ok()?;
    if sent.is_err() || !output.status.success() { return None; }
    fs01_voice(&output.stdout, None, timing, events)
}

fn fs01_voice(bytes: &[u8], genesis: Option<usize>, timing: &[TimedMora], events: &mut [MoraEvent]) -> Option<TimedUtterance> {
    let word = |i: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(i..i+4)?.try_into().ok()?) as usize)
    };
    if events.is_empty() || timing.len() != events.len() || word(0)? != 2*events.len() { return None; }
    let audio = bytes.get(4+8*events.len()..)?;
    if audio.is_empty() || audio.len()%960 != 0 { return None; }
    let ticks = audio.len()/960;
    let mut centres = Vec::new();
    let mut starts = Vec::new();
    for i in 0..events.len() {
        let (left, centre) = (word(4+i*8)?, word(8+i*8)?);
        if left >= centre || centre >= ticks { return None; }
        let start = if i > 0 && left == centres[i-1] {
            left + ((centre-left)/3).min(5)
        } else { left };
        if i > 0 && start <= starts[i-1] { return None; }
        starts.push(start);
        centres.push(centre);
    }
    for i in 0..events.len() {
        // AKINA 0.12 (`options.long = true`) rewrites same-clause `ヨ`/`*ョ` + `ウ` to `/o:/`
        // (`きょう` == `きょー`, `ようてつ` == `よーてつ`). Project that exact vowel onto
        // `events` after synthesis so `mouth` matches the `/o:/` waveform with 0-bit PCM change.
        let akina_yo_long = i > 0
            && timing[i - 1].source.end == timing[i].source.start
            && (events[i - 1].raw == "ヨ" || events[i - 1].raw.ends_with('ョ'))
            && events[i].raw == "ウ";
        let e = &mut events[i];
        if akina_yo_long {
            e.v = Some(text::Vowel::O);
        }
        let end = starts.get(i+1).copied().unwrap_or(ticks).min(centres[i]+7);
        if end <= starts[i] { return None; }
        let fraction = ((e.c_end-e.a)/(e.e-e.a).max(0.01)).clamp(0.,1.);
        e.a = starts[i] as f64*0.01;
        e.e = end as f64*0.01;
        e.c_end = e.a + fraction*(e.e-e.a);
    }
    let wide: Vec<_> = audio.chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0],b[1]]) as f32/32768.).collect();
    let pcm = fusion::decimate(&wide, ticks*240).into_iter()
        .map(|x| (x*32767.).round() as i16).collect();
    Some(TimedUtterance {
        sr: 24000, pcm, voice_route: match genesis { Some(0) => "Genesis / MAXI / FS01", Some(_) => "Genesis / MAXI + CLAUSE", None => "AKINA / FS01 / Sparkless" },
        beep_ranges: vec![], mouth: mouth_spans(events, 0),
        mora_starts_ms: starts.iter().map(|t| (t*10) as u32).collect(),
    })
}

// Keep the host at normal speed. The same score drives audio, mask windows,
// subtitles and mouth motion. Never guess mask offsets on a parse mismatch.
pub(super) fn timed(reading: &str, targets: &[&str]) -> Result<TimedUtterance, String> {
    timed_station(reading, targets, true)
}
fn timed_station(reading: &str, targets: &[&str], allow_whisper: bool) -> Result<TimedUtterance, String> {
    station_voice(reading, targets, allow_whisper, None, None, None)
}

#[path = "neon.rs"]
mod neon;

#[derive(Clone, Copy, PartialEq, Debug)]
enum MaxiOrder { First, Backup, Off }

fn maxi_order(work: &std::path::Path) -> MaxiOrder {
    if work.join("maxi.off").exists() {
        MaxiOrder::Off
    } else if ["neon_three.off", "neon_8519dac.off", "neon_b.off"]
        .iter().any(|name| work.join(name).exists()) {
        MaxiOrder::Backup
    } else {
        MaxiOrder::First
    }
}

pub(super) fn station_voice(
    reading: &str,
    targets: &[&str],
    allow_whisper: bool,
    live_work: Option<&std::path::Path>,
    myna: Option<crate::myna_reaction::Verdict>,
    caption: Option<&str>,
) -> Result<TimedUtterance, String> {
    let cleaned = reading.replace(['/', '|'], "、").replace(['\'', '’', '#', '0'], "");
    let text = text::summit_mora_text(&cleaned);
    let sc = score(&text, 1.00)?;
    // Use the originating spelling on each timed audio mora. Mouth timing is
    // a projection of this same list, not a second parse with its own count.
    let events: Vec<MoraEvent> = sc.timing.iter().map(|m| {
        let raw = text::to_kata(&text[m.source.clone()]);
        // A standalone long mark has no vowel. Keep its spelling for masks,
        // but animate the vowel the score actually sustains.
        let mut d = text::decode_mora(&raw);
        if raw == "ー" {
            use text::Vowel;
            d.v = match m.resolved_vowel {
                Some("a") => Some(Vowel::A),
                Some("i") => Some(Vowel::I),
                Some("u") => Some(Vowel::U),
                Some("e") => Some(Vowel::E),
                Some("o") => Some(Vowel::O),
                _ => None,
            };
        }
        MoraEvent {
            raw, kind: d.kind, c: d.c, v: d.v, pal: d.pal,
            a: m.start as f64 / 100., c_end: m.consonant_end as f64 / 100., e: m.end as f64 / 100.,
            is_phrase_start: false, is_phrase_end: false, is_utt_end: false,
            p_len: 0, next_place: None, n_place: None, devoiced: m.devoiced,
        }
    }).collect();
    // Only unmasked MC. Never estimate censorship windows from vowel centres.
    let enable_fs01 = allow_whisper && targets.is_empty()
        && std::env::var("KOE_MC_WHISPER").as_deref() != Ok("0")
        && std::env::var("KOE_MC_AKINA").as_deref() != Ok("0");
    let live_work = live_work.filter(|_| targets.is_empty());
    // Read the priority once per line. Keep explicit Neon choices and the
    // no-Neon (offline / neon.off) order. Never retry a failed MAXI query.
    let order = live_work.map_or(MaxiOrder::First, maxi_order);
    if live_work.is_some() && kokoro::dm02_requested() {
        if myna.is_some() { return Err("kokoro_switch".into()); }
        return kokoro::render(&text, &sc.timing, &events, None, None);
    }
    // Only an ordinary line may follow the alternate routes below. Neither
    // an opt-out nor a Kokoro error should turn a reaction into another voice.
    if enable_fs01 && order == MaxiOrder::First && live_work.is_some() && kokoro::selected()? {
        return kokoro::render(&text, &sc.timing, &events, myna, caption);
    }
    if myna.is_some() { return Err("kokoro_switch".into()); }
    if enable_fs01 && order == MaxiOrder::First {
        if let Some(voice) = maxi_voice(&text, &sc.timing, &mut events.clone()) {
            return Ok(voice);
        }
    }
    if let Some(work) = live_work {
        if let Some(voice) = neon::render(&text, events.clone(), work) {
            return Ok(voice);
        }
        eprintln!("[MC] Neon DM02 unavailable or incompatible timing, retrying previous route");
    }
    if enable_fs01 {
        if order == MaxiOrder::Backup {
            if let Some(voice) = maxi_voice(&text, &sc.timing, &mut events.clone()) {
                return Ok(voice);
            }
        }
        if let Some(voice) = akina_voice(&text, &sc.timing, &mut events.clone()) { return Ok(voice); }
        eprintln!("[MC] AKINA unavailable or reading unsupported, using Summit");
        return timed_station(reading, targets, false);
    }
    let masks: Vec<_> = targets.iter().map(|s| text::summit_mora_text(s)).collect();
    let targets = &masks.iter().map(String::as_str).collect::<Vec<_>>();
    let beep_ranges = crate::kuda::mask_ranges(&events.iter().collect::<Vec<_>>(), targets)?;
    let n = sc.f0_fr.len() * H;
    let rows = resolve(&sc, n, register(&text)).ok_or("Summit returned no voice score")?;
    // Keep the original station score for masking and lip sync.
    let live = std::env::var("KOE_MC_LINE_DANCE").as_deref() != Ok("0");
    let use_akina = live && std::env::var("KOE_MC_NUKUMI").as_deref() != Ok("0")
        && std::env::var("KOE_MC_AKINA").as_deref() != Ok("0");
    let y = if live {
        let mut frames = rows;
        if std::env::var("KOE_MC_NUKUMI").as_deref() == Ok("0") {
            line_dance::voice(&mut frames, &sc);
        } else {
            line_dance::nukumi(&mut frames, &sc, register(&text));
            if use_akina { line_dance::akina(&mut frames, &sc); }
        }
        line_dance::render(&frames)
    } else {
        if std::env::var("KOE_MC_FUSION").as_deref() == Ok("0") {
            None
        } else {
            fusion::render(rows.clone(), &sc)
        }
        .or_else(|| super::super::astra_fit::render_mirai(&rows, n)).ok_or("Summit rendered no audio")?
    };
    Ok(TimedUtterance {
        sr: 24000,
        pcm: y.into_iter().map(|x| (x * 32767.).round() as i16).collect(),
        voice_route: if use_akina { "AKINA AIM / KOE1 / LINE DANCE" } else if live { "KOE1 / LINE DANCE" } else { "Solo02 / Summit Mirai" },
        beep_ranges,
        mora_starts_ms: sc.timing.iter().map(|m| m.start as u32 * 10).collect(),
        mouth: mouth_spans(&events, 0),
    })
}

#[cfg(test)]
#[test]
fn shared_mora_masks_cover_holds_and_w_glides() {
    let a = timed("ねぇぇ、ウォーター", &["ねぇぇ", "うぉーたー"]).unwrap();
    let b = timed("ねーー、うぉーたー", &["ねーー", "ウォーター"]).unwrap();
    assert_eq!(a.mora_starts_ms.len(), 7);
    assert_eq!(a.beep_ranges.len(), 2);
    assert_eq!(a.beep_ranges, b.beep_ranges);
    assert_eq!(a.mora_starts_ms, b.mora_starts_ms);
    assert_eq!(a.pcm, b.pcm);
    assert_eq!(*a.mouth, *b.mouth);
    assert!(timed("ウォーター", &["ねぇ"]).is_err());
}

// LINE DANCE, 48 kHz WTW player (centre-aligned friction).
// Only 52-byte KOE1 rows reach play(). No score or speaker lookup there.
mod line_dance {
    use super::fusion::{decimate, Band, CH};
    use super::{erb, grid, hz, interp, val, Frame, PI};
    use std::array::from_fn;
    use std::f64::consts::TAU;
    const SR: f64 = 48000.;
    fn mix(a: f64, b: f64, t: f64) -> f64 {
        a + (b - a) * t
    }
    fn wrap(x: f64) -> f64 {
        x - TAU * (x / TAU + 0.5).floor()
    }
    fn amp(x: f64) -> f64 {
        if x <= -95. {
            0.
        } else {
            10f64.powf(x / 20.)
        }
    }
    fn random(s: &mut u32) -> f64 {
        *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        *s as f64 / 2147483648. - 1.
    }
    fn fft(x: &mut [(f64, f64); 512], sign: f64) {
        for i in 0usize..512 {
            let j = i.reverse_bits() >> (usize::BITS - 9);
            if j > i {
                x.swap(i, j)
            }
        }
        for bit in 0..9 {
            let h = 1 << bit;
            let (sn, cs) = (sign * PI / h as f64).sin_cos();
            for pair in x.chunks_exact_mut(2 * h) {
                let (mut c, mut s) = (1., 0.);
                for j in 0..h {
                    let (r, i) = pair[j + h];
                    let (u, v) = (r * c - i * s, r * s + i * c);
                    let (a, b) = pair[j];
                    pair[j] = (a + u, b + v);
                    pair[j + h] = (a - u, b - v);
                    (c, s) = (c * cs - s * sn, c * sn + s * cs);
                }
            }
        }
    }
    fn minimum(db: &[f64; 28]) -> [f64; 257] {
        let mut x = from_fn(|i| {
            let f = i.min(512 - i) as f64 * SR / 512.;
            (
                interp(db, erb(f.max(40.), 28, 10800.)) * std::f64::consts::LN_10 / 20.,
                0.,
            )
        });
        fft(&mut x, 1.);
        for (i, a) in x.iter_mut().enumerate() {
            *a = (
                a.0 / 512.
                    * match i {
                        0 | 256 => 1.,
                        1..=255 => 2.,
                        _ => 0.,
                    },
                0.,
            );
        }
        fft(&mut x, -1.);
        from_fn(|i| x[i].1)
    }
    struct Gain {
        f: f64,
        shim: f64,
        h: [f64; 65],
        p: [f64; 9],
        a: [f64; 12],
        c: [f64; 14],
        w: f64,
    }
    const SCALE: [f64; 12] = [
        0.8763691437248982,
        1.2665780537011602,
        1.4030686335993758,
        1.7000357200305973,
        1.9819916145190493,
        2.3532328653600945,
        2.766519633574959,
        3.26396988350385,
        3.8510272156968113,
        4.538917841934411,
        5.35312659357061,
        4.7512945478644575,
    ];
    fn prepare(r: &Frame, vg: &[f64; 28], group: &[usize; 14]) -> Gain {
        let mut g = Gain {
            f: 0.,
            shim: r[3] as f64 / 255.,
            h: [0.; 65],
            p: [0.; 9],
            a: from_fn(|i| amp(val(r[40 + i]))),
            c: [0.; 14],
            w: 1.,
        };
        if hz(r) <= 60. {
            for i in 0..12 {
                g.a[i] *= SCALE[i]
            }
            return g;
        }
        g.f = hz(r);
        let db = from_fn(|j| val(r[4 + j]));
        let at = |f: f64| {
            let j = vg.partition_point(|&v| v < f).clamp(1, 27);
            amp(mix(
                db[j - 1],
                db[j],
                ((f / vg[j - 1]).ln() / (vg[j] / vg[j - 1]).ln()).clamp(0., 1.),
            ))
        };
        let mp = minimum(&db);
        for h in 1..=64 {
            let f = h as f64 * g.f;
            if f <= 10800. {
                g.h[h] = at(f)
            }
            if h <= 8 {
                g.p[h] = wrap(r[31 + h] as f64 / 256. * TAU - PI + interp(&mp, f * 512. / SR))
            }
        }
        let mut e = [0.; 12];
        for i in 0..14 {
            g.c[i] = at(CH[i]);
            e[group[i]] += g.c[i] * g.c[i]
        }
        let ratio = (g.a[3..8].iter().map(|x| x * x).sum::<f64>()
            / (e[3..8].iter().sum::<f64>() + 1e-20))
            .sqrt();
        g.w = 1. / (1. + (ratio / 0.065).powi(4));
        for i in 0..14 {
            let k = group[i];
            if e[k] > 0. {
                g.c[i] *= g.a[k] * ((1. - g.w) / e[k]).sqrt()
            }
        }
        for i in 0..12 {
            if e[i] > 0. {
                g.a[i] *= g.w.sqrt()
            }
        }
        g
    }
    fn bank<const N: usize>(
        b: &mut [Band; N],
        drive: f64,
        a: &[f64; N],
        z: &[f64; N],
        t: f64,
    ) -> f64 {
        let mut y = 0.;
        for i in 0..N {
            let v = mix(a[i], z[i], t) * b[i].run(drive);
            y += if i % 2 == 0 { v } else { -v }
        }
        y
    }
    pub(super) fn play(rows: &[Frame]) -> Vec<f32> {
        let vg = grid::<28>(10800.);
        let ag = grid::<12>(11000.);
        let group = from_fn(|j| {
            (0..12)
                .min_by(|&a, &b| {
                    let dist = |i: usize| ((ag[i] + 229.) / (CH[j] + 229.)).ln().abs();
                    dist(a).total_cmp(&dist(b))
                })
                .unwrap()
        });
        let mut gs: Vec<_> = rows.iter().map(|r| prepare(r, &vg, &group)).collect();
        for i in 0..gs.len() {
            if gs[i].f > 0. {
                continue;
            }
            let mut w = 0.;
            let mut sum = 0.;
            for sign in [-1isize, 1] {
                for delta in 1..16 {
                    let Some(g) = gs.get(i.wrapping_add_signed(sign * delta)) else {
                        break;
                    };
                    if g.f > 0. {
                        let k = (16 - delta) as f64;
                        w += g.w * k;
                        sum += k;
                        break;
                    }
                }
            }
            if sum > 0. {
                gs[i].w = w / sum
            }
        }
        let mut narrow = ag.map(|f| Band::new(f, 1.02, 65.));
        let mut breath = CH.map(|f| Band::new(f, 0.78, 55.));
        let mut free = ag.map(|f| {
            let (s, c) = (TAU * f.max(80.) / SR).sin_cos();
            let x = s / 4.4;
            (
                (x / (1. + x)).sqrt(),
                -2. * c / (1. + x),
                (1. - x) / (1. + x),
                0.,
                0.,
            )
        });
        let mut delay = [0.; 240];
        let (mut x1, mut x2) = (0., 0.);
        let (mut white, mut flow, mut cycle) = (0x51a7c319, 0x82ad39ce, 0x931a9b02);
        let (mut phase, mut gate, mut jit, mut trem, mut lp, mut last, mut dc) =
            (0., 0., 0., 0., 0., 0., 0.);
        let (mut pk, mut sq) = (0f64, 0.);
        let lo = 1. - (-TAU * 11500. / SR).exp();
        let hi = 1. - (-TAU * 13800. / SR).exp();
        let mut out = vec![0f32; gs.len() * 480];
        for (i, a) in gs.iter().enumerate() {
            let b = gs.get(i + 1).unwrap_or(a);
            let f1 = if a.f > 0. { a.f } else { b.f };
            let f2 = if b.f > 0. { b.f } else { a.f };
            let max = 64.min((10800. / f1.min(f2)) as usize);
            let on = a.f > 0.;
            let base = if on { a.p } else { b.p };
            let dp: [f64; 9] = from_fn(|h| {
                if on && b.f > 0. {
                    wrap(b.p[h] - a.p[h])
                } else {
                    0.
                }
            });
            let coeff = 1.
                - (-1.
                    / (SR
                        * if on {
                            mix(0.005, 0.0034, a.w)
                        } else {
                            mix(0.015, 0.0098, a.w)
                        }))
                .exp();
            for s in 0..480 {
                let t = s as f64 / 480.;
                let n = i * 480 + s;
                let time = n as f64;
                let f = mix(f1, f2, t);
                let w = mix(a.w, b.w, t);
                gate += coeff * ((on as u8 as f64) - gate);
                let vib = 1.
                    + mix(
                        0.002 * (TAU * 4.9 * (time + 1.) / SR).sin(),
                        0.0018 * (TAU * 5.2 * time / SR).sin(),
                        w,
                    );
                phase += TAU * f * vib * (1. + jit) / SR;
                if phase >= TAU {
                    phase -= TAU;
                    let shim = mix(a.shim, b.shim, t);
                    jit = 0.4 * jit + 0.6 * random(&mut cycle) * 0.012 * shim;
                    trem = 0.36 * trem + 0.64 * random(&mut cycle) * 0.25 * shim;
                }
                let mut v = 0.;
                if f > 0. && gate > 1e-5 {
                    for h in 1..=max {
                        let g = mix(a.h[h], b.h[h], t);
                        let k = h as f64;
                        if g <= 1e-8 || k * f >= 21500. {
                            continue;
                        }
                        let mut p = k * phase
                            + if h <= 8 {
                                base[h] + t * dp[h]
                            } else {
                                (k * 2.399963229728653 + k * k * 0.41887902) % TAU
                            };
                        if k * f > 2300. {
                            let rate =
                                TAU * 42. * (0.7 + 0.6 * ((h * 7919) % 97) as f64 / 97.) / SR;
                            p += w
                                * 1.85
                                * ((k * f - 2300.) / 2200.).clamp(0., 1.)
                                * (time * rate + TAU * (k * 1.61803398875).fract()).sin()
                        }
                        v += g * p.cos()
                    }
                }
                let open = (0.5 - 0.5 * phase.cos()).powi(2);
                let asp = bank(
                    &mut breath,
                    random(&mut flow) * 3f64.sqrt() * gate * (0.14 + 1.45 * open),
                    &a.c,
                    &b.c,
                    t,
                );
                let x = random(&mut white) * 3f64.sqrt();
                let mut wide = 0.;
                for (j, (norm, a1, a2, y1, y2)) in free.iter_mut().enumerate() {
                    let z = *norm * (x - x2) - *a1 * *y1 - *a2 * *y2;
                    *y2 = *y1;
                    *y1 = z;
                    wide += mix(a.a[j], b.a[j], t) * z;
                }
                x2 = x1;
                x1 = x;
                let y = v * gate * (1. + trem) + asp + delay[n % 240];
                delay[n % 240] = mix(bank(&mut narrow, x, &a.a, &b.a, t), wide, w);
                lp += mix(hi, lo, w) * (y - lp);
                dc = lp - last + 0.996 * dc;
                last = lp;
                out[n] = dc as f32;
                pk = pk.max(dc.abs());
                sq += dc * dc;
            }
        }
        let gain = (0.15 / (sq / out.len() as f64).sqrt().max(1e-8)).min(0.87 / pk.max(1e-8));
        for s in &mut out {
            *s = (*s as f64 * gain) as f32
        }
        out
    }
    // AKINA 0.3 AIM (shift 0) + 0.12 shape.clarify, adapted to KOE1.
    // Use this utterance's own vowel nuclei. No external atlas or PCM.
    // Leave the pitch, closure, breath, mask and animation clocks alone.
    pub(super) fn akina(rows: &mut [Frame], sc: &super::Score) {
        use super::{q, C, MoraKind};
        type Shape = [f64; 28];
        fn norm(v: &Shape) -> f64 {
            v.iter().map(|x| x*x).sum::<f64>().sqrt()
        }
        fn nucleus(rows: &[Frame]) -> Option<Shape> {
            let mut shape = [0.; 28];
            for r in rows.iter().filter(|r| hz(r) > 60.) {
                for (j, x) in shape.iter_mut().enumerate() {
                    *x += amp(val(r[4+j])).powi(2);
                }
            }
            let v = shape.map(f64::sqrt);
            let a = norm(&v);
            (a > 1e-5).then(|| v.map(|x| x/a))
        }
        fn steer(row: &mut Frame, target: &Shape, w: f64) {
            if hz(row) <= 60. { return; }
            let x: Shape = from_fn(|j| amp(val(row[4+j])));
            let a = norm(&x);
            if a <= 1e-5 { return; }
            let y: Shape = from_fn(|j| {
                if x[j] == 0. { 0. } else { mix(x[j], target[j]*a, w) }
            });
            let scale = a / norm(&y).max(1e-12);
            for j in 0..28 {
                if y[j] > 0. { row[4+j] = q(20. * (y[j]*scale).log10()); }
            }
        }
        let tick = |s: f64| ((100.*s).round() as usize).min(rows.len());
        let spans: Vec<_> = sc.events.iter().map(|e| {
            let (lo, hi) = (tick(e.c_end), tick(e.e));
            let mid = (lo + hi)/2;
            if e.kind != MoraKind::Cv || e.devoiced || hi < lo+4 { return None; }
            nucleus(&rows[mid-1..mid+2]).map(|v| (lo, mid, hi, v))
        }).collect();
        for (i, span) in spans.iter().enumerate() {
            let Some(&(lo, mid, hi, ref v)) = span.as_ref() else { continue };
            let width = 3.min(mid-lo).min(hi-mid);
            for j in mid-width..mid+width {
                let t = (j as f64 + 0.5 - mid as f64)/width as f64;
                steer(&mut rows[j], v, 0.18 * (0.5 + 0.5*(PI*t).cos()));
            }
            let Some(Some((_, _, _, dest))) = spans.get(i+1) else { continue };
            let e = &sc.events[i];
            let next = &sc.events[i+1];
            // A rest, inhale, moraic closure or nasal breaks the gesture.
            if e.is_phrase_end || next.is_phrase_start || (e.e-next.a).abs() > 0.001
                || next.v == e.v { continue; }
            let (lead, strength) = match next.c {
                C::None | C::W | C::Y => (5, 0.72),
                C::M | C::N | C::R => (4, 0.48),
                _ => (3, 0.28),
            };
            let n = lead.min(hi-mid);
            for k in 0..n {
                let t = (k+1) as f64/n as f64;
                steer(&mut rows[hi-n+k], dest, strength*t*t*(3.-2.*t));
            }
        }
    }

    // Nukumi carries one expression across a breath.
    pub(super) fn nukumi(rows: &mut [Frame], sc: &super::Score, zone: usize) {
        use super::{bell, energy, median, q, set};
        let mid = median(rows.iter().map(hz).filter(|&f| f > 60.).collect());
        if mid <= 60. {
            return;
        }
        let anchor = [287., 305., 323.][zone];
        let voiced = super::smooth(&sc.vo_sm, 1.2);
        let mut start = 0.;
        let mut end = 0.;
        for (j, e) in sc.events.iter().enumerate() {
            if e.is_phrase_start || j == 0 {
                start = e.a;
                end = sc.events[j..].iter().find(|m| m.is_phrase_end)
                    .or_else(|| sc.events.last()).unwrap().e;
            }
            let left = (e.a * 100.).round() as usize;
            let right = ((e.e * 100.).round() as usize).min(rows.len());
            for i in left..right {
                let row = &mut rows[i];
                let f = hz(row);
                if f <= 60. {
                    continue;
                }
                let t = (i as f64 + 0.5) / 100.;
                let lift = bell(t - start, 0.24, 0.15);
                let release = bell(end - t, 0., 0.095);
                let arc = 1.15 * lift - 0.75 * release;
                let pitch = anchor * (f / mid).powf(1.06) * 2f64.powf(arc / 12.);
                set(row, pitch.clamp(155., 450.));

                // Follow the score's voicing envelope, including between adjacent vowels.
                // Share the energy correction with breath on that very same row.
                let weight = voiced[i].clamp(0., 1.);
                let smile = match e.v {
                    Some("o" | "u") => 0.35,
                    Some("a" | "e" | "i") => 1.,
                    _ => 0.,
                } * weight * (0.45 + 0.55 * lift);
                let old: [f64; 28] = from_fn(|k| val(row[4 + k]));
                let new: [f64; 28] = from_fn(|k| {
                    let x = k as f64;
                    let shifted = interp(&old, x - 0.43 * smile * bell(x, 16., 3.));
                    shifted + weight * (2.8 * bell(x, 6., 2.5)
                        - 2.2 * bell(x, 19., 2.8) - release * 3. * bell(x, 21., 5.))
                });
                let trim = (energy(&old, f) - energy(&new, hz(row))).clamp(-5., 5.);
                for k in 0..28 {
                    if row[4 + k] != 0 {
                        row[4 + k] = q(new[k] + trim);
                    }
                }
                for bin in &mut row[40..52] {
                    if *bin != 0 {
                        *bin = q(val(*bin) + weight * trim);
                    }
                }
            }
        }
    }

    // Resolve on the original mora clock. Keep the pitch movement and formant
    // movement tied to the same vowel progress. No station register bake.
    pub(super) fn voice(rows: &mut [Frame], sc: &super::Score) {
        use super::{bell, energy, median, q, set};
        let mid = median(rows.iter().map(hz).filter(|&f| f > 60.).collect());
        if mid <= 60. {
            return;
        }
        for r in rows.iter_mut() {
            let f = hz(r);
            if f > 60. {
                set(r, (320. * (f / mid).powf(1.2)).clamp(155., 450.))
            }
        }
        for e in &sc.events {
            let len = e.e - e.c_end;
            if e.devoiced || len <= 0. {
                continue;
            }
            let (centre, turn, low, high) = match e.v {
                Some("a") => (15., -3., -5., 4.),
                Some("i") => (17., -2., -2., -3.),
                Some("u") => (7., -1., 4., -4.),
                Some("e") => (13., -2., -5., -2.),
                Some("o") => (9., -1., -1., -5.),
                _ => continue,
            };
            let end = ((e.e * 100.).ceil() as usize).min(rows.len());
            for i in (e.c_end * 100.) as usize..end {
                let dt = (i as f64 + 0.5) * 0.01 - e.c_end;
                let row = &mut rows[i];
                let f = hz(row);
                if dt <= 0. || dt >= len || f <= 60. {
                    continue;
                }
                let u = dt / len;
                let onset = (dt.min(len - dt) / 0.022).min(1.);
                let mix = onset * onset * (3. - 2. * onset);
                let motion = (PI * u).sin() * (1. - 1.4 * u);
                set(row, (f * 2f64.powf(mix * motion / 9.)).clamp(150., 465.));
                let old: [f64; 28] = from_fn(|j| val(row[4 + j]));
                let new: [f64; 28] = from_fn(|j| {
                    let k = j as f64;
                    old[j]
                        + mix
                            * (low * bell(k, 5., 2.5)
                                + 5. * bell(k, centre + turn * (u - 0.5), 2.3)
                                + high * bell(k, 18. + motion, 2.)
                                + 5. * bell(k, 23., 3.))
                });
                let trim = energy(&old, f) - energy(&new, hz(row));
                for j in 0..28 {
                    if old[j] > -94. {
                        row[4 + j] = q(new[j] + trim)
                    }
                }
            }
        }
    }

    pub(super) fn render(rows: &[Frame]) -> Vec<f32> {
        // Station output trim only. Keep the 48 kHz player identical to JS.
        let mut pcm = decimate(&play(rows), rows.len() * 240);
        for x in &mut pcm { *x *= 0.75; }
        pcm
    }
}
// Rust adaptation of TTS-LABO Neon 081987d (MIT, (c) 2026 poidowl):
// summit-bake, complete_akina V11 Natural and anti_artifact. Station keeps
// the 10 ms score clock including masks. Render 48 kHz then decimate.
pub(super) mod fusion {
    use super::{grid, hz, q, set, val, Frame, PI};
    use std::f64::consts::TAU;
    const SR: f64 = 48000.;
    pub(super) const CH: [f64; 14] = [
        680., 860., 1080., 1340., 1650., 2020., 2450., 2950., 3520., 4180., 4950., 5950., 7350.,
        9200.,
    ];
    const DVHIGH: [f64; 28] = [
        -12.4, -8.7, -4.9, -1.5, 0.9, -1.1, -4.5, -9.1, -13.7, -17.6, -20.1, -19., -16.3, -14.4,
        -12., -10.2, -10.6, -9.2, -8.2, -10.1, -8.7, -10.7, -5.9, -4.5, -4.7, -4.5, -5.3, -6.8,
    ];
    const DVLOW: [f64; 28] = [
        -7., -3.3, 0.6, 0.7, -2.9, -7.7, -11.2, -14.1, -16.1, -17.7, -19.5, -17., -14.1, -10.,
        -6.4, -4.3, -5.2, -4.5, -3.3, -6.2, -5.4, -7.4, -5., -4.5, -5.1, -4.9, -5.7, -7.3,
    ];
    const DAHIGH: [f64; 12] = [
        -10., -10., -10., -10., 9., 9.3, 9., 2.3, -1.4, -4., -9., -10.5,
    ];
    const DALOW: [f64; 12] = [
        -10., -10., -10., -10., 13.5, 13.5, 13., 7.5, 3.6, 0.5, -9., -10.5,
    ];
    fn rand(x: &mut u32) -> f64 {
        *x ^= *x << 13;
        *x ^= *x >> 17;
        *x ^= *x << 5;
        *x as f64 / 4294967296.
    }
    fn med(mut a: Vec<f64>) -> f64 {
        a.sort_unstable_by(f64::total_cmp);
        a[a.len() / 2]
    }
    fn edges(rows: &[Frame]) -> Vec<(usize, usize)> {
        let mut e = vec![(999, 999); rows.len()];
        let mut i = 0;
        while i < rows.len() {
            if hz(&rows[i]) <= 60. {
                i += 1;
                continue;
            }
            let start = i;
            while i < rows.len() && hz(&rows[i]) > 60. {
                i += 1;
            }
            for k in start..i {
                e[k] = (k - start, i - 1 - k);
            }
        }
        e
    }
    fn bake(rows: &mut [Frame], edge: &[(usize, usize)]) {
        let n = rows.len();
        let low = |m: &Frame| m[6..15].iter().map(|&v| val(v)).sum::<f64>() / 9.;
        let mid = med(rows.iter().map(hz).filter(|&f| f > 60.).collect());
        let body = med(rows.iter().filter(|m| hz(m) > 60.).map(low).collect());
        let mut phrases: Vec<(usize, usize)> = vec![];
        for (i, r) in rows.iter().enumerate() {
            if hz(r) > 60. || r[40..].iter().any(|&v| val(v) > -85.) {
                match phrases.last_mut() {
                    Some((_, b)) if i - *b <= 8 => *b = i,
                    _ => phrases.push((i, i)),
                }
            }
        }
        let mut raw = vec![[0.; 3]; n];
        let mut p = 0;
        for (i, r) in rows.iter().enumerate() {
            if hz(r) <= 60. {
                let [m, o, s] = if i == 0 { [0.35, 0., -1.] } else { raw[i - 1] };
                raw[i] = [m, o * 0.9, s];
                continue;
            }
            while i > phrases[p].1 {
                p += 1
            }
            let (a, b) = phrases[p];
            let u = (i - a) as f64 / (b - a).max(1) as f64;
            let d = (0.16 - 0.48 * (hz(r) / mid).log2() - 0.02 * (low(r) - body)).clamp(0., 0.35);
            let rise = |t: f64, k: f64| {
                let x = u / t;
                if u < t {
                    x * x * (3. - 2. * x)
                } else {
                    1. - k * (u - t) / (1. - t)
                }
            };
            let count = phrases.len();
            raw[i] = if p == 0 && count > 1 {
                let x = rise(0.72, 0.12);
                [
                    (0.45 - 0.4 * x + 0.15 * d).clamp(0.02, 0.65),
                    -1.8 + 3.6 * x + 0.4 * (PI * u * 0.88).sin(),
                    -1.2 * (1. - x),
                ]
            } else if count >= 4 && p + 2 == count {
                let x = rise(0.65, 0.2);
                [
                    (0.76 - 0.36 * x + 0.15 * d).clamp(0.25, 0.90),
                    1.6 * x,
                    -4.2 + 1.8 * x,
                ]
            } else if p + 1 == count {
                let t = ((u - 0.45) / 0.55).max(0.).powi(2);
                let (m, o, s) = if count == 1 {
                    (0.22, 1.5, 0.)
                } else {
                    (0.72, 0.4, -4.8)
                };
                [
                    (m + (0.96 - m) * t + 0.18 * d).clamp(0.15, 1.),
                    o * (1. - u) - 2.79 * t,
                    s - 11.5 * t,
                ]
            } else {
                [
                    (0.68 + 0.18 * u * u + 0.18 * d).clamp(0.45, 0.96),
                    0.5 * (1. - u) - u * u,
                    -4.5 - 2.2 * u * u,
                ]
            };
        }
        let mut pitch = vec![0.; n];
        for (i, r) in rows.iter_mut().enumerate() {
            let w = &raw[i.saturating_sub(5)..(i + 6).min(n)];
            let [m, o, s]: [f64; 3] =
                std::array::from_fn(|j| w.iter().map(|x| x[j]).sum::<f64>() / w.len() as f64);
            if hz(r) > 60. {
                pitch[i] = (289.
                    * (182. / 289f64).powf(m)
                    * (hz(r) / mid).powf(1.35)
                    * 2f64.powf(o / 12.))
                .clamp(152., 345.);
                let t = TAU * i as f64 / 100.;
                let level = s - 7. * m
                    + (0.45 + 0.55 * m)
                        * (0.62 * (25.5 * t + 0.4 * (3.1 * t).sin()).sin()
                            + 0.38 * (37.2 * t + 1.3).sin());
                for j in 0..28 {
                    let v = val(r[4 + j]);
                    if v > -94. {
                        r[4 + j] = q(v
                            + level
                            + 0.88
                                * (DVHIGH[j] * (1. - m) + DVLOW[j] * m)
                                * if (7..=13).contains(&j) { 1.12 } else { 1. });
                    }
                }
                for j in 0..12 {
                    let v = val(r[40 + j]);
                    if v > -94. {
                        r[40 + j] =
                            q(v + 0.72 * (DAHIGH[j] * (1. - m) + DALOW[j] * m) - 0.34
                                + level * 0.5);
                    }
                }
            } else {
                for j in 0..12 {
                    let v = val(r[40 + j]);
                    if v > -94. {
                        r[40 + j] = q(v + (0.65 * s).clamp(-9., 0.)
                            - match j {
                                9.. => 10.5,
                                7.. => 7.5,
                                5.. => 4.,
                                _ => 2.,
                            });
                    }
                }
            }
        }
        let avg = |i: usize| {
            let (mut sum, mut weight) = (0., 0.);
            for j in i.saturating_sub(2)..(i + 3).min(n) {
                if pitch[j] > 60. {
                    let w = [0.36, 0.22, 0.10][j.abs_diff(i)];
                    sum += w * pitch[j];
                    weight += w;
                }
            }
            (sum / weight * 32.).round() / 32.
        };
        let mid = med((0..n).filter(|&i| pitch[i] > 60.).map(avg).collect());
        let mut seed = 0x7f4a7c15;
        let vg = grid::<28>(10800.);
        let boost = [-1.5, 0., 3., 5.5, 4.5, 5., 5.2, 3.4, 4., 5.5, 6.8, 7.5];
        for (i, r) in rows.iter_mut().enumerate() {
            if pitch[i] <= 60. {
                continue;
            }
            let f = (mid * (avg(i) / mid).powf(1.18) * 2f64.powf(-0.35 / 12.)).clamp(136., 345.);
            set(r, f);
            let intr = ((245. - f) / 88.).clamp(0., 1.);
            let a = (1. - edge[i].0 as f64 / 5.).max(0.);
            let b = (1. - edge[i].1 as f64 / 10.).max(0.);
            let e = b.max(0.75 * a);
            r[3] = ((0.06 + 0.10 * intr + 0.16 * e + 0.08 * rand(&mut seed)) * 255.).round() as u8;
            for (j, &f) in vg.iter().enumerate() {
                let v = val(r[4 + j]);
                if v > -94. {
                    r[4 + j] = q(v - 4.5 * b * b - 1.6 * a
                        + if f < 360. {
                            1.4 * intr
                        } else if (1800. ..=3800.).contains(&f) {
                            0.5 * (1. - 0.5 * e)
                        } else {
                            0.
                        });
                }
            }
            for j in 0..12 {
                let v = val(r[40 + j]);
                if v > -92. {
                    r[40 + j] = q((v
                        + boost[j] * (0.60 + 0.40 * intr)
                        + if (3..=9).contains(&j) { 5.2 * e } else { 0. })
                    .min(-26.));
                }
            }
        }
    }

    pub(super) struct Band {
        c: f64,
        s: f64,
        g: f64,
        x: f64,
        y: f64,
        z: f64,
        w: f64,
    }
    impl Band {
        pub(super) fn new(f: f64, k: f64, min: f64) -> Self {
            let r = (-TAU * min.max(k * 24.7 * (0.00437 * f + 1.)) / SR).exp();
            let (s, c) = (TAU * f / SR).sin_cos();
            Self {
                c: c * r,
                s: s * r,
                g: (2. * (1. - r * r).powi(3) / (1. + r * r)).sqrt(),
                x: 0.,
                y: 0.,
                z: 0.,
                w: 0.,
            }
        }
        pub(super) fn run(&mut self, v: f64) -> f64 {
            (self.x, self.y) = (
                self.c * self.x - self.s * self.y + self.g * v,
                self.s * self.x + self.c * self.y,
            );
            (self.z, self.w) = (
                self.c * self.z - self.s * self.w + self.x,
                self.s * self.z + self.c * self.w + self.y,
            );
            self.z
        }
    }
    struct Gain {
        h: [f64; 64],
        a: [f64; 12],
        c: [f64; 14],
        f: f64,
        m: f64,
        e: f64,
    }
    fn gains(r: &Frame, f: f64, m: f64, (on, off): (usize, usize), vg: &[f64; 28]) -> Gain {
        let e = (0.72 * (1. - on as f64 / 5.))
            .max(1. - off as f64 / 9.)
            .max(0.);
        let tract = |x: f64, h: usize| {
            if hz(r) <= 60. || x > 21120. {
                return 0.;
            }
            let p = x;
            let j = vg.partition_point(|&z| z < p).clamp(1, 27);
            let u = ((p / vg[j - 1]).ln() / (vg[j] / vg[j - 1]).ln()).clamp(0., 1.);
            let mut d = val(r[3 + j]) * (1. - u) + val(r[4 + j]) * u;
            if d <= -94.5 {
                return 0.;
            }
            if h == 1 {
                d += 1.6 * (0.45 + 0.55 * m);
            }
            const EQ: [f64; 28] = [
                0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2, 0.5, 0.6, 0.2, -0.6, 1.6, 1.8, 2.0, 2.0, 1.8,
                3.0, 3.2, 4.0, 3.4, 4.2, 4.6, 3.8, 3.2, 2.8, 2.4, 2.0, 1.6,
            ];
            d += (EQ[j - 1] * (1. - u) + EQ[j] * u) * (1. - 0.12 * e);
            if h == 0 && d <= -92. {
                0.
            } else {
                10f64.powf(d / 20.)
            }
        };
        let u = ((on as f64 + 0.5) / 5.).min(1.);
        let scale = (0.44 + 0.56 * u * u * (3. - 2. * u))
            * (0.48 + 0.52 * ((off as f64 + 0.5) / 9.).min(1.).sqrt());
        Gain {
            h: std::array::from_fn(|j| tract(f * (j + 1) as f64, j + 1) * scale),
            c: CH.map(|x| tract(x, 0)),
            a: std::array::from_fn(|j| {
                if r[40 + j] > 1 {
                    10f64.powf(val(r[40 + j]) / 20.)
                } else {
                    0.
                }
            }),
            f,
            m,
            e,
        }
    }
    // MC only. Move a broad resonance through each vowel, leaving consonants,
    // breath, phase and the baked pitch intact. Band indices are on the ERB grid.
    fn bloom(sc: &super::Score, rows: &mut [Frame]) {
        use super::{bell, energy};
        for e in &sc.events {
            let length = e.e - e.c_end;
            if e.devoiced || length <= 0. { continue; }
            let (centre, travel, lift, upper) = match e.v {
                Some("a") => (11., 1.6, 7., 3.),
                Some("i") => (11., 1., 4., -3.),
                Some("u") => (8., -1., 5., -4.),
                Some("e") => (11., 1.3, 6., -2.),
                Some("o") => (9., -1.2, 7., -6.),
                _ => continue,
            };
            let end = ((e.e * 100.).ceil() as usize).min(rows.len());
            for i in (e.c_end * 100.) as usize..end {
                let dt = (i as f64 + 0.5) * 0.01 - e.c_end;
                let row = &mut rows[i];
                let f = hz(row);
                if dt <= 0. || dt >= length || f < 60. { continue; }
                let u = dt / length;
                let fade = (dt.min(length - dt) / 0.022).min(1.);
                let amount = 0.68 * fade * fade * (3. - 2. * fade);
                let peak = centre + travel * (0.5 - u);
                let old: [f64; 28] = std::array::from_fn(|j| val(row[4 + j]));
                let new: [f64; 28] = std::array::from_fn(|j| {
                    let b = j as f64;
                    old[j] + amount * (lift * (1.15 - 0.4 * u) * bell(b, peak, 2.2)
                        - 4. * bell(b, 4., 2.) + upper * bell(b, 17. + u, 2.4))
                });
                let trim = energy(&old, f) - energy(&new, f);
                for j in 0..28 {
                    if old[j] > -94. { row[4 + j] = q(new[j] + trim); }
                }
            }
        }
    }

    pub(super) fn render(mut rows: Vec<Frame>, sc: &super::Score) -> Option<Vec<f32>> {
        if !rows.iter().any(|r| hz(r) > 60.) {
            return None;
        }
        let ed = edges(&rows);
        bake(&mut rows, &ed);
        // After register/pitch inference so changing colour cannot move the score.
        if std::env::var("KOE_MC_BLOOM").as_deref() != Ok("0") {
            bloom(sc, &mut rows);
        }
        let n = rows.len();
        let mut last = med(rows.iter().map(hz).filter(|&f| f > 60.).collect());
        let freq: Vec<_> = rows
            .iter()
            .map(|r| {
                if hz(r) > 60. {
                    last = hz(r);
                }
                last
            })
            .collect();
        let vg = grid::<28>(10800.);
        let ag = grid::<12>(11000.);
        let mut air = ag.map(|f| Band::new(f, 1.02, 65.));
        let mut ch = CH.map(|f| Band::new(f, 0.78, 55.));
        let gain = |i: usize| {
            let w = &freq[i.saturating_sub(3)..(i + 4).min(n)];
            let m = w
                .iter()
                .map(|x| ((245. - x) / 88.).clamp(0., 1.))
                .sum::<f64>()
                / w.len() as f64;
            gains(&rows[i], freq[i], m, ed[i], &vg)
        };
        let mut prev = gain(0);
        let mut seed = 0x51a7c319;
        let mut noise = || 2. * rand(&mut seed) - 1.;
        let (mut ph, mut gate, mut jit, mut amp, mut js, mut am, mut lp, mut dc) =
            (0., 0., 1., 1., 0., 0., 0., 0.);
        let base: [f64; 64] = std::array::from_fn(|j| {
            let h = (j + 1) as f64;
            if j < 6 {
                -0.32 * j as f64
            } else {
                (h * 2.399963229728653 + h * h * 0.37) % TAU
            }
        });
        let mut out = Vec::with_capacity(n * 480);
        for (i, r) in rows.iter().enumerate() {
            let next = gain((i + 1).min(n - 1));
            let on = hz(r) > 60.;
            let rate = 1. - (-1. / (SR * if on { 0.005 } else { 0.015 })).exp();
            let max = (21120. / prev.f.min(next.f)).min(64.) as usize;
            for s in 0..480 {
                let u = s as f64 / 480.;
                let mix = |a: f64, b: f64| a + (b - a) * u;
                let f = mix(prev.f, next.f);
                let m = mix(prev.m, next.m);
                let e = mix(prev.e, next.e);
                gate += rate * (on as u8 as f64 - gate);
                ph +=
                    TAU * f * (1. + 0.0020 * (TAU * 4.9 * (out.len() + 1) as f64 / SR).sin()) * jit
                        / SR;
                if ph >= TAU {
                    ph -= TAU;
                    js = 0.40 * js + 0.60 * noise();
                    am = 0.36 * am + 0.64 * noise();
                    jit = 1. + 0.0022 * (0.45 + 0.65 * m + 0.55 * e) * js;
                    amp =
                        1. + 0.044 * (0.45 + 0.55 * m + 0.65 * e + 0.40 * r[3] as f64 / 255.) * am;
                }
                // Preserve the reference PRNG stream without modulating individual harmonics.
                for _ in 0..6 {
                    noise();
                }
                let lock = (ph * 0.5).sin().powi(4);
                let mut y = 0.;
                if gate > 1e-4 {
                    for j in 0..max {
                        let a = mix(prev.h[j], next.h[j]);
                        if a <= 1e-7 {
                            continue;
                        }
                        y += a * (((j + 1) as f64) * ph + base[j]).cos();
                    }
                    y *= gate * 2.25 * amp;
                    let x = noise()
                        * 3f64.sqrt()
                        * gate
                        * (0.24 * (0.5 + 0.75 * m) + 0.68 * e * (0.65 + 0.55 * m))
                        * (0.14 + 1.45 * lock);
                    for j in 0..14 {
                        y += if j % 2 == 0 { 3.4 } else { -3.4 }
                            * ch[j].run(x)
                            * mix(prev.c[j], next.c[j]);
                    }
                }
                let x = noise() * 3f64.sqrt() * (1. + gate * (1.15 * lock - 0.70));
                for j in 0..12 {
                    let mask = if ag[j] < 4200. {
                        ((ag[j] - 2800.) / 1400.).max(0.)
                    } else {
                        0.55
                    };
                    let duck = 1. + gate * (mask - 1.);
                    y += if j % 2 == 0 { 1.479 } else { -1.479 }
                        * air[j].run(x)
                        * mix(prev.a[j], next.a[j])
                        * duck;
                }
                let delta = (1. - (-TAU * 13800. / SR).exp()) * (y - lp);
                lp += delta;
                dc = delta + 0.996 * dc;
                out.push(dc as f32);
            }
            prev = next;
        }
        let peak = |x: &[f32]| x.iter().map(|s| s.abs()).fold(0f32, f32::max);
        let gain = 0.86 / peak(&out).max(1e-9);
        for v in &mut out {
            *v *= gain;
        }
        sculpt(&mut out);
        let mut pcm = decimate(&out, n * 240);
        let pk = peak(&pcm);
        if pk < 1e-5 || !pcm.iter().all(|v| v.is_finite()) {
            return None;
        }
        for v in &mut pcm {
            *v *= 0.88 / pk;
        }
        Some(pcm)
    }
    pub(in crate::kuda) fn decimate(x: &[f32], n: usize) -> Vec<f32> {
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

    // V8 zero-phase split, 16 kHz delayed NLMS and cubic reconstruction.
    fn low(x: &[f32], fc: f64) -> Vec<f32> {
        let mut y = x.to_vec();
        let (s, c) = (TAU * fc / SR).sin_cos();
        let a = s / 2f64.sqrt();
        let b = (1. - c) * 0.5;
        for _ in 0..2 {
            let (mut u, mut v, mut p, mut q) = (0., 0., 0., 0.);
            for sample in &mut y {
                let z = *sample as f64;
                let f = (b * (z + 2. * u + v) + 2. * c * p - (1. - a) * q) / (1. + a);
                v = u;
                u = z;
                q = p;
                p = f;
                *sample = f as f32;
            }
            y.reverse();
        }
        y
    }
    fn sculpt(x: &mut [f32]) {
        let mut lo = low(x, 500.);
        let mut sum = x.to_vec();
        for (fc, amount) in [(1300., 0f32), (3500., 0.14), (7500., 0.38)] {
            let hi = low(x, fc);
            let mut band: Vec<_> = hi.iter().zip(&lo).map(|(a, b)| a - b).collect();
            lo = hi;
            if fc == 1300. {
                let d = 24000f32 / 910.;
                let k = d as usize;
                for i in (0..x.len()).rev() {
                    let delay = if i >= k {
                        band[i - k] * (1. - d.fract())
                    } else {
                        0.
                    } + if i > k {
                        band[i - k - 1] * d.fract()
                    } else {
                        0.
                    };
                    let change = 0.045 * (delay - band[i]);
                    band[i] += change;
                    sum[i] += change;
                }
            }
            if amount == 0. {
                continue;
            }
            let mut weights = [0.; 120];
            let mut pred = vec![0f32; x.len() / 3];
            if pred.len() <= 156 {
                continue;
            }
            for i in 148..pred.len() {
                let (mut norm, mut est) = (1e-6, 0.);
                for (k, w) in weights.iter().enumerate() {
                    let z = band[3 * (i - 28 - k)] as f64;
                    norm += z * z;
                    est += w * z;
                }
                let target = band[3 * i] as f64;
                let limit = 1.15 * target.abs() + 1e-5;
                pred[i] = est.clamp(-limit, limit) as f32;
                let step = 0.18 * (target - est) / norm;
                for (k, w) in weights.iter_mut().enumerate() {
                    *w = 0.9995 * *w + step * band[3 * (i - 28 - k)] as f64;
                }
            }
            for i in 1..pred.len() - 2 {
                let (a, b, c, d) = (pred[i - 1], pred[i], pred[i + 1], pred[i + 2]);
                for j in 0..3 {
                    let t = j as f32 / 3.;
                    sum[3 * i + j] -= amount
                        * 0.5
                        * (2. * b
                            + t * ((c - a)
                                + t * ((2. * a - 5. * b + 4. * c - d)
                                    + t * (3. * (b - c) + d - a))));
                }
            }
        }
        x.copy_from_slice(&sum);
    }
}

#[cfg(test)]
#[test]
fn host_holds_show_the_scored_vowel() {
    for (reading, expected) in [
        ("なーー", "a"), ("にーー", "i"), ("ぬーー", "u"),
        ("ねー", "e"), ("ねぇぇ", "e"), ("のー", "o"), ("ウォー", "o"),
    ] {
        let t = timed(reading, &[]).unwrap();
        assert!(t.mora_starts_ms.len() >= 2);
        for &start in &t.mora_starts_ms[1..] {
            let span = t.mouth.iter().find(|s| s.start_ms <= start && start < s.end_ms).unwrap();
            assert_eq!(span.shape, expected, "{reading} at {start} ms");
        }
    }
}

#[test]
fn akina_aim_stops_at_rests_and_preserves_carrier() {
    for (reading, linked) in [("あい", true), ("あ、い", false), ("あっい", false)] {
        let sc = score(reading, 1.).unwrap();
        let split = (sc.events[0].e * 100.).round() as usize;
        let mut rows = vec![[0;52]; sc.f0_fr.len()];
        for (i, r) in rows.iter_mut().enumerate() {
            set(r, 300.);
            r[4..32].fill(85);
            r[if i < split { 10 } else { 16 }] = 160;
        }
        let before = rows.clone();
        line_dance::akina(&mut rows, &sc);
        assert_eq!(rows[..split] != before[..split], linked);
        assert_eq!(rows[split..], before[split..]);
        for (a,b) in rows.iter().zip(before.iter()) {
            assert_eq!(a[..4], b[..4]);
            assert_eq!(a[32..], b[32..]);
        }
    }
}

#[cfg(test)]
#[test]
fn proof_long_vowel_preserves_pcm_fingerprint_and_whisper_yo_holds() {
    let pcm_fnv1a = |pcm: &[i16]| -> u64 {
        pcm.iter().flat_map(|x| x.to_le_bytes()).fold(
            0xcbf29ce484222325u64,
            |h, byte| (h ^ u64::from(byte)).wrapping_mul(0x100000001b3),
        )
    };
    for allow_whisper in [true, false] {
        for (spelling, expected) in [("ねー", "e"), ("のー", "o"), ("なーー", "a"), ("ウォー", "o")] {
            let sc = score(&text::summit_mora_text(spelling), 1.0).unwrap();
            assert_eq!(sc.events[1].v, Some(expected));
            let rendered = timed_station(spelling, &[], allow_whisper).unwrap();
            for &start in &rendered.mora_starts_ms[1..] {
                let span = rendered
                    .mouth
                    .iter()
                    .find(|s| s.start_ms <= start && start < s.end_ms)
                    .unwrap();
                assert_eq!(span.shape, expected, "{spelling} (whisper={allow_whisper}) at {start} ms");
            }
        }
        for (small, bar) in [("ねぇ", "ねー"), ("のぉ", "のー")] {
            let a = timed_station(small, &[], allow_whisper).unwrap();
            let b = timed_station(bar, &[], allow_whisper).unwrap();
            assert_eq!(pcm_fnv1a(&a.pcm), pcm_fnv1a(&b.pcm));
            assert_eq!(a.pcm, b.pcm);
            assert_eq!(a.mora_starts_ms, b.mora_starts_ms);
            assert_eq!(a.mouth, b.mouth);
        }
    }
    let kyo_u = timed("きょう", &[]).unwrap();
    if kyo_u.voice_route == "AKINA / FS01 / Sparkless" {
        for (ou, bar) in [
            ("きょう", "きょー"),
            ("よう", "よー"),
            ("ようてつ", "よーてつ"),
            ("しょう", "しょー"),
        ] {
            let a = timed(ou, &[]).unwrap();
            let b = timed(bar, &[]).unwrap();
            assert_eq!(a.voice_route, "AKINA / FS01 / Sparkless");
            assert_eq!(pcm_fnv1a(&a.pcm), pcm_fnv1a(&b.pcm), "{ou} vs {bar} PCM fingerprint");
            assert_eq!(a.pcm, b.pcm);
            assert_eq!(a.mora_starts_ms, b.mora_starts_ms);
            assert_eq!(a.mouth, b.mouth, "{ou} vs {bar} mouth spans");
            let hold_start = a.mora_starts_ms[1];
            let hold_span = a
                .mouth
                .iter()
                .find(|s| s.start_ms <= hold_start && hold_start < s.end_ms)
                .unwrap();
            assert_eq!(hold_span.shape, "o", "{ou} mora 1 must sustain 'o', not 'u'");
        }
        let paused = timed("よ、う", &[]).unwrap();
        let u_start = paused.mora_starts_ms[1];
        let u_span = paused
            .mouth
            .iter()
            .find(|s| s.start_ms <= u_start && u_start < s.end_ms)
            .unwrap();
        assert_eq!(u_span.shape, "u", "paused 'よ、う' must keep 'u' across clause boundary");
    }
}
