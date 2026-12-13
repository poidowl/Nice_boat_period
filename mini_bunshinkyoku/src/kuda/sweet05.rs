//! Sweet 05. Move through a synthetic /a/ on voiced time while the score
//! retains the full consonant clock. Only the live host calls this pass.
use super::{bell, energy, grid, hz, q, set, val, Frame};
use crate::kuda::{text::Vowel, MoraEvent, MoraKind};

fn ease(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// The lab uses linear interpolation between frequency knots in Hz.
fn sample(h: &[f64; 28], band: impl Fn(usize) -> f64, f: f64) -> f64 {
    let j = h.partition_point(|&x| x < f).clamp(1, 27);
    let t = ((f - h[j - 1]) / (h[j] - h[j - 1])).clamp(0., 1.);
    band(j - 1) * (1. - t) + band(j) * t
}

// The synthetic /a/ has a steep roll-off. Reapplying it to each short
// vowel can make the upper partials recede between consonants. Only lift
// weak knots relative to this frame's peak, before power normalisation.
fn open_vowel(body: &mut [f64; 28], h: &[f64; 28], a: bool, w: f64) {
    let peak = body.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    for (&f, db) in h.iter().zip(body.iter_mut()) {
        // Keep the open /a/ core. Give other vowels some of their
        // original formant contrast back in the articulation band.
        let upper = ease((f - 2900.) / 1400.) * ease((8150. - f) / 2750.);
        let weak = ease((peak - *db - 23.) / 16.);
        let mid = if a {
            0.
        } else {
            ease((f - 580.) / 680.) * ease((3900. - f) / 1250.) * ease((peak - *db - 5.) / 12.)
        };
        *db += w * (7.5 * upper * weak + 3.25 * mid);
    }
}

fn colour(m: &mut Frame, h: &[f64; 28], a: bool, w: f64, u: f64, k: usize, pitch: f64, open: bool) {
    let left = VOICE[k / 4];
    let right = VOICE[(k / 4 + 1).min(VOICE.len() - 1)];
    let at = |i: usize| left[i] as f64 + (right[i] as f64 - left[i] as f64) * (k % 4) as f64 / 4.;
    let mut body: [f64; 28] = std::array::from_fn(|j| val(m[4 + j]));
    let target = energy(&body, hz(m))
        + w * (1.8 * bell(u, 0.22, 0.2 / 2f64.sqrt()) - 2.8 * ease((u - 0.58) / 0.42));
    for (j, b) in body.iter_mut().enumerate() {
        if a {
            // Keep low partials attached to F0 and upper resonances fixed in Hz.
            let ratio = PITCH[k] as f64 / (32. * pitch);
            let x = h[j] * (1. + (ratio - 1.) * ((2700. - h[j]) / 1200.).clamp(0., 1.));
            let shape = sample(h, |i| -0.5 * at(9 + i), x);
            *b += 0.94 * w * (shape - *b);
        } else {
            *b += 0.68 * w * TINT[j];
        }
    }
    if open {
        open_vowel(&mut body, h, a, w);
    }
    let gain = target - energy(&body, pitch);
    for (i, b) in body.iter().enumerate() {
        m[4 + i] = q(b + gain);
    }
    for j in 0..8 {
        let p = m[32 + j] as f64;
        let delta = (at(1 + j) - p + 128.).rem_euclid(256.) - 128.;
        m[32 + j] = (p + w * delta).round().rem_euclid(256.) as u8;
    }
    m[3] = (m[3] as f64 + 0.52 * w * (at(0) - m[3] as f64)).round() as u8;
    let cut = if a { 13. } else { 8. };
    for n in &mut m[40..] {
        *n = (*n as f64 - w * cut).round() as u8;
    }
}

fn boundary(s: f64) -> usize {
    (100. * s - 0.5).ceil() as usize
}

fn phrase(rows: &mut [Frame], events: &[MoraEvent], h: &[f64; 28], cue: bool, open: bool) {
    let first = boundary(events[0].a);
    let last = boundary(events[events.len() - 1].e).min(rows.len());
    if first >= last {
        return;
    }
    let span = &mut rows[first..last];
    let total = span.iter().filter(|m| hz(m) > 0.).count();
    let mut count = 0;
    let mut e = 0;
    let mut onset = 0.;
    let mut end = 0.;
    let mut vowel = None;
    for (i, m) in span.iter_mut().enumerate() {
        let t = (first + i) as f64 + 0.5;
        // Carry one aperture through all consecutive length marks.
        while t >= end && e < events.len() {
            let event = &events[e];
            onset = event.c_end * 100.;
            end = event.e * 100.;
            vowel = if event.devoiced { None } else { event.v };
            e += 1;
            while e < events.len() && events[e].kind == MoraKind::Long && events[e].v == event.v {
                end = events[e].e * 100.;
                e += 1;
            }
        }
        let f = hz(m);
        if f == 0. {
            continue;
        }
        let u = (count as f64 + 0.5) / total as f64;
        count += 1;
        let k = (u * if cue { 47. } else { 136. }).round_ties_even() as usize;
        let weight = if cue { 0.83 } else { 0.59 };
        let mut pitch = f * (PITCH[k] as f64 / (32. * f)).powf(weight);
        if cue {
            pitch *= 2f64.powf(0.1 * ease(u / 0.61));
        }
        if let Some(v) = vowel {
            if t > onset && t < end {
                let fade = ((end - onset) * 0.45).min(3.4);
                let w = ease((t - onset) / fade) * ease((end - t) / fade.min(2.3));
                colour(m, h, v == Vowel::A, w, u, k, pitch, open);
            }
        }
        set(m, pitch);
    }
}

// Only the last vowel can turn up. Never jump across a voiceless ending.
fn ask(rows: &mut [Frame], events: &[MoraEvent]) {
    let Some(i) = events
        .iter()
        .rposition(|e| !matches!(e.kind, MoraKind::Pau | MoraKind::Long))
    else {
        return;
    };
    let last = &events[i];
    if last.devoiced || last.v.is_none() {
        return;
    }
    let stop = events[i..]
        .iter()
        .take_while(|e| e.kind != MoraKind::Pau)
        .last()
        .unwrap()
        .e;
    let end = boundary(stop).min(rows.len());
    let start = boundary(last.c_end).min(end);
    let mut tail: Vec<_> = rows[start..end]
        .iter_mut()
        .rev()
        .filter(|m| hz(m) > 0.)
        .take(23)
        .collect();
    let n = tail.len();
    if n < 4 {
        return;
    }
    tail.reverse();
    let f = hz(tail[0]);
    let knots = [
        (0., f),
        (0.21, f.min(295.)),
        (0.53, 340.),
        (0.88, 408.),
        (1., 399.),
    ];
    for (j, m) in tail.into_iter().enumerate() {
        let x = j as f64 / (n - 1) as f64;
        let k = knots.partition_point(|&(t, _)| t < x).max(1);
        let (t, a) = knots[k - 1];
        let (s, b) = knots[k];
        set(m, a + (b - a) * ease((x - t) / (s - t)));
    }
}

pub(super) fn apply(rows: &mut [Frame], sc: &super::Score, text: &str) {
    if std::env::var("KOE_SWEET05").as_deref() == Ok("0") {
        return;
    }
    let h = grid::<28>(10800.);
    let open = std::env::var("KOE_SWEET06").as_deref() != Ok("0");
    let mut phrases = sc
        .events
        .split(|e| e.kind == MoraKind::Pau)
        .filter(|p| !p.is_empty())
        .peekable();
    while let Some(p) = phrases.next() {
        let cue = phrases.peek().is_some()
            && p[0].v == Some(Vowel::A)
            && p[1..].iter().all(|e| e.kind == MoraKind::Long);
        phrase(rows, p, &h, cue, open);
    }
    if text.trim_end().ends_with(['?', '？']) {
        ask(rows, &sc.events);
    }
}
// Synthetic open-vowel trajectory, 10 ms per pitch point (Hz × 32).
const PITCH: [u16; 137] = [
    9398, 9494, 9633, 9812, 9991, 10140, 10284, 10427, 10568, 10723, 10858, 10984, 11107, 11243,
    11358, 11468, 11561, 11616, 11651, 11665, 11682, 11698, 11712, 11730, 11753, 11745, 11745,
    11726, 11713, 11698, 11684, 11655, 11620, 11593, 11570, 11540, 11511, 11477, 11434, 11376,
    11340, 11294, 11248, 11216, 11198, 11178, 11135, 11091, 11064, 11020, 10977, 10934, 10907,
    10894, 10882, 10849, 10803, 10757, 10709, 10684, 10652, 10627, 10583, 10542, 10508, 10486,
    10442, 10411, 10405, 10381, 10356, 10309, 10300, 10293, 10251, 10227, 10212, 10201, 10182,
    10173, 10148, 10129, 10101, 10078, 10071, 10053, 10045, 10041, 10053, 10028, 10014, 9991, 9982,
    9985, 9965, 9958, 9967, 9973, 9985, 10019, 10031, 10041, 10045, 10055, 10067, 10062, 10057,
    10053, 10067, 10078, 10076, 10077, 10080, 10047, 10031, 10014, 9976, 9950, 9938, 9915, 9875,
    9844, 9818, 9795, 9772, 9734, 9702, 9676, 9639, 9603, 9557, 9516, 9509, 9485, 9448, 9420, 9390,
];
// Every fourth point: shimmer, eight phase offsets and 28 relative half-dB levels.
#[rustfmt::skip]
const VOICE: [[u8;37];35] = [
    [62, 128, 195, 205, 9, 139, 143, 49, 98, 0, 0, 0, 0, 1, 7, 17, 28, 31, 27, 27, 40, 47, 52, 80, 94, 95, 99, 101, 92, 107, 111, 117, 117, 126, 126, 117, 126],
    [49, 128, 208, 230, 25, 150, 160, 39, 85, 0, 0, 0, 0, 1, 4, 12, 20, 26, 22, 21, 32, 44, 45, 62, 90, 94, 99, 101, 88, 100, 105, 111, 119, 137, 137, 120, 137],
    [32, 128, 226, 11, 48, 165, 185, 25, 65, 0, 0, 0, 0, 0, 3, 9, 13, 19, 18, 14, 23, 42, 37, 42, 81, 94, 100, 102, 82, 91, 97, 106, 122, 142, 138, 123, 142],
    [22, 128, 235, 28, 58, 172, 196, 18, 56, 0, 0, 0, 0, 0, 1, 6, 12, 17, 16, 13, 20, 38, 36, 35, 70, 92, 101, 102, 81, 88, 94, 104, 124, 142, 138, 125, 144],
    [23, 128, 234, 26, 57, 172, 194, 19, 57, 0, 0, 0, 0, 0, 3, 7, 12, 17, 18, 15, 19, 35, 38, 36, 65, 91, 101, 103, 82, 88, 93, 103, 123, 142, 139, 125, 143],
    [22, 128, 235, 28, 58, 172, 195, 18, 57, 0, 0, 0, 0, 0, 1, 5, 10, 15, 16, 14, 17, 31, 37, 34, 62, 89, 99, 101, 80, 86, 92, 102, 121, 140, 137, 123, 141],
    [20, 128, 237, 34, 61, 174, 198, 16, 54, 0, 0, 0, 0, 0, 2, 5, 9, 15, 17, 15, 17, 30, 37, 33, 59, 89, 100, 102, 80, 86, 92, 102, 123, 141, 138, 124, 142],
    [14, 128, 244, 45, 70, 179, 207, 15, 52, 0, 0, 0, 0, 0, 1, 4, 7, 11, 13, 12, 15, 29, 36, 30, 54, 87, 99, 101, 78, 82, 88, 100, 124, 141, 137, 124, 142],
    [13, 128, 245, 46, 73, 178, 209, 16, 54, 0, 0, 0, 0, 0, 1, 4, 8, 12, 15, 13, 16, 30, 37, 32, 56, 88, 99, 101, 80, 84, 90, 102, 126, 142, 138, 125, 143],
    [17, 128, 240, 38, 64, 176, 201, 15, 52, 0, 0, 0, 0, 0, 1, 4, 8, 13, 16, 13, 16, 31, 37, 32, 59, 89, 100, 101, 79, 85, 91, 101, 123, 141, 138, 125, 142],
    [22, 128, 235, 28, 58, 172, 195, 18, 56, 0, 0, 0, 0, 0, 2, 6, 11, 16, 18, 16, 19, 34, 38, 35, 64, 92, 102, 102, 81, 88, 94, 104, 124, 142, 139, 125, 143],
    [19, 128, 238, 34, 62, 175, 199, 16, 53, 0, 0, 0, 0, 0, 2, 6, 10, 15, 16, 14, 19, 35, 37, 35, 65, 92, 102, 102, 80, 87, 93, 103, 125, 143, 138, 125, 144],
    [21, 128, 237, 32, 60, 173, 198, 16, 54, 0, 0, 0, 0, 0, 2, 6, 10, 16, 17, 14, 19, 36, 37, 35, 68, 93, 102, 103, 80, 88, 93, 103, 125, 144, 139, 125, 144],
    [36, 128, 221, 0, 41, 161, 177, 29, 71, 0, 0, 0, 0, 0, 2, 8, 13, 19, 19, 16, 20, 39, 40, 41, 76, 93, 100, 102, 84, 94, 99, 108, 121, 141, 138, 122, 141],
    [49, 128, 208, 230, 25, 150, 160, 39, 85, 0, 0, 0, 0, 0, 3, 10, 17, 24, 23, 18, 23, 42, 42, 47, 85, 92, 97, 101, 88, 99, 104, 111, 119, 139, 137, 120, 137],
    [38, 128, 219, 254, 40, 159, 176, 30, 73, 0, 0, 0, 0, 0, 3, 9, 15, 21, 20, 16, 23, 44, 40, 43, 84, 94, 100, 102, 85, 96, 100, 109, 121, 141, 138, 122, 141],
    [15, 128, 242, 42, 67, 178, 204, 13, 49, 0, 0, 0, 0, 0, 2, 6, 10, 15, 15, 13, 23, 42, 34, 37, 78, 97, 104, 104, 80, 88, 92, 104, 128, 143, 140, 127, 143],
    [13, 128, 245, 46, 73, 178, 209, 16, 55, 0, 0, 0, 0, 0, 2, 6, 10, 15, 14, 13, 24, 41, 33, 38, 78, 96, 102, 103, 80, 86, 91, 104, 129, 142, 139, 125, 142],
    [19, 128, 238, 36, 63, 175, 200, 16, 53, 0, 0, 0, 0, 0, 3, 8, 12, 17, 17, 15, 27, 43, 36, 43, 82, 99, 105, 105, 82, 90, 95, 106, 129, 143, 141, 127, 143],
    [18, 128, 240, 37, 63, 176, 202, 15, 51, 0, 0, 0, 0, 0, 2, 6, 11, 16, 16, 14, 26, 42, 35, 43, 82, 98, 104, 104, 81, 89, 95, 105, 128, 142, 140, 127, 142],
    [11, 128, 250, 52, 89, 175, 219, 28, 78, 0, 0, 0, 0, 0, 2, 6, 11, 15, 14, 15, 29, 42, 33, 41, 77, 92, 96, 100, 83, 86, 90, 108, 131, 142, 137, 121, 142],
    [7, 128, 4, 63, 118, 170, 237, 50, 116, 0, 0, 0, 0, 0, 3, 6, 11, 13, 13, 15, 29, 42, 32, 40, 70, 83, 85, 94, 86, 83, 86, 111, 134, 141, 132, 113, 141],
    [7, 128, 5, 63, 119, 170, 238, 52, 119, 0, 0, 0, 0, 1, 2, 6, 11, 14, 13, 16, 31, 42, 32, 41, 70, 83, 85, 93, 86, 83, 86, 111, 134, 141, 131, 113, 141],
    [9, 128, 0, 58, 105, 173, 229, 41, 98, 0, 0, 0, 0, 0, 2, 5, 10, 13, 13, 15, 30, 41, 32, 43, 74, 87, 90, 96, 85, 84, 88, 108, 133, 140, 134, 117, 140],
    [9, 128, 0, 58, 104, 173, 229, 40, 98, 0, 0, 0, 0, 0, 2, 6, 11, 14, 14, 15, 30, 43, 33, 43, 74, 88, 92, 97, 86, 85, 88, 109, 133, 142, 135, 118, 142],
    [7, 128, 4, 62, 116, 171, 236, 49, 114, 0, 0, 0, 0, 0, 3, 6, 11, 13, 13, 15, 30, 42, 33, 41, 71, 85, 87, 94, 87, 84, 86, 110, 134, 142, 132, 114, 142],
    [8, 128, 2, 62, 113, 171, 234, 47, 110, 0, 0, 0, 0, 0, 2, 5, 10, 13, 13, 14, 29, 41, 32, 41, 72, 85, 88, 94, 87, 84, 87, 110, 134, 140, 132, 114, 140],
    [10, 128, 252, 54, 95, 174, 223, 33, 85, 0, 0, 0, 0, 1, 3, 6, 11, 16, 15, 16, 30, 42, 35, 45, 78, 93, 96, 100, 87, 87, 91, 109, 134, 140, 138, 122, 140],
    [13, 128, 246, 47, 75, 178, 211, 19, 59, 0, 0, 0, 0, 0, 3, 7, 11, 15, 15, 16, 31, 43, 36, 50, 83, 100, 105, 106, 85, 90, 95, 108, 133, 140, 140, 129, 140],
    [17, 128, 240, 37, 64, 177, 202, 14, 51, 0, 0, 0, 0, 0, 3, 8, 13, 16, 16, 18, 32, 42, 38, 55, 87, 101, 107, 108, 85, 91, 97, 108, 130, 138, 138, 131, 138],
    [25, 128, 232, 23, 55, 170, 192, 20, 59, 0, 0, 0, 0, 1, 4, 9, 15, 18, 17, 19, 34, 42, 40, 60, 89, 101, 107, 109, 88, 95, 100, 110, 129, 134, 134, 131, 134],
    [35, 128, 221, 2, 42, 162, 178, 29, 70, 0, 0, 0, 0, 0, 4, 11, 17, 20, 18, 20, 36, 43, 43, 66, 90, 100, 104, 107, 90, 98, 104, 112, 126, 130, 130, 129, 130],
    [36, 128, 221, 2, 42, 161, 178, 29, 70, 0, 0, 0, 0, 1, 5, 11, 18, 21, 19, 22, 38, 44, 44, 69, 91, 100, 105, 108, 92, 99, 104, 112, 126, 129, 129, 129, 129],
    [21, 128, 235, 28, 58, 172, 195, 18, 57, 0, 0, 0, 0, 0, 3, 9, 15, 17, 16, 21, 38, 41, 40, 67, 90, 102, 107, 110, 91, 94, 100, 110, 128, 128, 128, 128, 128],
    [11, 128, 250, 50, 86, 176, 217, 26, 72, 0, 0, 0, 0, 1, 4, 8, 13, 15, 15, 22, 41, 41, 37, 65, 87, 98, 103, 107, 92, 92, 96, 110, 125, 125, 125, 125, 125],
];
// Smoothed difference from the host /a/ in dB, limited for other vowels.
const TINT: [f64; 28] = [
    -0.0065, 0.1380, 0.3958, 0.6422, 0.6143, 0.0000, -1.2689, -2.7811, -3.9008, -4.3883, -4.5860,
    -4.9119, -5.5488, -6.8549, -8.0000, -8.0000, -8.0000, -8.0000, -8.0000, -8.0000, -8.0000,
    -8.0000, -8.0000, -8.0000, -8.0000, -8.0000, -8.0000, -8.0000,
];
#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuda::score::{build_score, ScoreOptions};
    #[test]
    fn silent_rows_keep_their_bytes_and_long_vowels_stay_open() {
        let sc = build_score("あ、そっかーーー。", &ScoreOptions::default());
        let mut rows = vec![[128; 52]; 500];
        for m in &mut rows {
            set(m, 310.);
        }
        let last = sc.events.iter().find(|e| e.kind == MoraKind::Long).unwrap();
        let join = boundary(last.a);
        set(&mut rows[join + 3], 0.);
        let silent = rows[join + 3];
        for p in sc
            .events
            .split(|e| e.kind == MoraKind::Pau)
            .filter(|p| !p.is_empty())
        {
            phrase(&mut rows, p, &grid(10800.), false, true);
        }
        assert_eq!(rows[join + 3], silent);
        for m in &rows[join - 1..=join + 1] {
            assert_eq!(m[40], 115);
            assert_ne!(m[4], m[26]);
        }
    }
    #[test]
    fn upper_partials_are_bounded_and_strong_peaks_stay_put() {
        let h = grid::<28>(10800.);
        let mut body = [-55.; 28];
        body[6] = -14.;
        body[20] = -32.;
        let old = body;
        open_vowel(&mut body, &h, true, 1.);
        for (j, &f) in h.iter().enumerate() {
            if f <= 2900. || f >= 8150. {
                assert_eq!(body[j], old[j]);
            }
        }
        assert!(body[18] > old[18] && body[18] < old[18] + 0.5);
        assert_eq!(body[20], old[20]);
        assert!(body[21] > old[21] + 6.);
        assert_eq!(body[25..], old[25..]);
        for (a, b) in body.iter().zip(old) {
            assert!((0.0..=7.5).contains(&(a - b)));
        }
    }
    #[test]
    fn open_mode_keeps_timing_pitch_phase_air_and_power() {
        let h = grid(10800.);
        for a in [true, false] {
            let mut m = [128; 52];
            set(&mut m, 310.);
            for j in 0..28 {
                m[4 + j] = q(-14. - j as f64 * 1.8);
            }
            let mut n = m;
            colour(&mut m, &h, a, 1., 0.4, 54, 320., false);
            colour(&mut n, &h, a, 1., 0.4, 54, 320., true);
            assert_eq!(m[..4], n[..4]);
            assert_eq!(m[32..], n[32..]);
            assert_ne!(m[4..32], n[4..32]);
            let db =
                |r: &Frame| energy(&r[4..32].iter().copied().map(val).collect::<Vec<_>>(), 320.);
            assert!((db(&m) - db(&n)).abs() < 0.5);
        }
    }
    #[test]
    fn question_only_updates_pitch_in_last_vowel() {
        let sc = build_score("あ、そっかーーー？", &ScoreOptions::default());
        let mut rows = vec![[91; 52]; 500];
        for m in &mut rows {
            set(m, 270.);
        }
        let old = rows.clone();
        ask(&mut rows, &sc.events);
        let changed: Vec<_> = rows.iter().zip(&old).filter(|(a, b)| a != b).collect();
        assert!(!changed.is_empty() && changed.len() <= 22);
        assert_eq!(hz(changed.last().unwrap().0), 399.);
        for (a, b) in changed {
            assert_eq!(a[2..], b[2..]);
        }
        ask(&mut [], &[]);
    }
}
