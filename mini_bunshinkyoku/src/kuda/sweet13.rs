//! Sweet 13. Phrase gestures over a 24 kHz KOE1 voice, 10 ms per row.
//! The pitch leads. Vowel colour follows, then releases into the last word.
//! Leave the air, phase, shimmer, attack and all the clocks intact.
pub struct Cue {
    pub start: f64,
    pub vowel: f64,
    pub end: f64,
    pub voiced: bool,
    pub stop: bool,
    pub pause: bool,
    pub front: bool,
    pub address: bool,
}

fn ease(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn hump(x: f64, centre: f64, width: f64) -> f64 {
    (-0.5 * ((x - centre) / width).powi(2)).exp()
}

pub fn speak(
    rows: &mut [[u8; 52]],
    cues: &[Cue],
    text: &str,
    h: &[f64; 28],
    energy: fn(&[f64], f64) -> f64,
) {
    let line = text.trim_end();
    let question = line.ends_with(['?', '？']);
    let joy = line.ends_with(['!', '！']);
    let mut phrases = cues.split(|e| e.pause).filter(|p| !p.is_empty()).peekable();
    let mut first = true;
    while let Some(p) = phrases.next() {
        let last = phrases.peek().is_none();
        let mut vowels = p.iter().filter(|e| e.voiced && e.end > e.vowel);
        let Some(head) = vowels.next() else { continue };
        let second = vowels.next();
        let tail = vowels.next_back().or(second).unwrap_or(head);
        let begin = p[0].start;
        let end = p[p.len() - 1].end;
        let span = (tail.end - head.vowel).max(0.06);
        let call = last && (joy || p[p.len() - 1].address);
        // Anticipate a short reply. For a longer sentence follow the
        // speaker's first two vowel nuclei instead of a metronome.
        let accent = second
            .filter(|e| e.vowel - head.vowel < 0.34)
            .unwrap_or(head);
        let peak = accent.vowel + 0.42 * (accent.end - accent.vowel).min(0.16);
        let width = (0.30 * span).clamp(0.066, 0.155);
        let strength = if joy && last {
            1.
        } else if call || !last {
            0.83
        } else if first {
            0.72
        } else {
            0.59
        };
        let at = |s: f64| ((s * 100. - 0.5).ceil() as usize).min(rows.len());
        let low = at(begin);
        let high = at(end);
        if high <= low {
            continue;
        }
        let mut k = 0;
        for (j, m) in rows[low..high].iter_mut().enumerate() {
            let f = u16::from_le_bytes([m[0], m[1]]) as f64 / 32.;
            if !(120.0..=550.0).contains(&f) {
                continue;
            }
            let t = (low + j) as f64 * 0.01 + 0.005;
            while k + 1 < p.len() && t >= p[k].end {
                k += 1;
            }
            let e = &p[k];
            let focus = hump(t, peak, width);
            let lift = hump(t, peak + 0.045, width * 1.32);
            let ending = ease(1. - (tail.end - t) / (0.48 * span).clamp(0.07, 0.20));
            let arrive = ease((t - begin) / 0.055);
            let pickup = hump(t, head.vowel + 0.012, 0.061);
            let turn = if last && question {
                0.
            } else if call {
                1.45
            } else if last {
                -0.72
            } else {
                0.68
            };
            let pitch = arrive * (0.34 + strength * (2.38 * focus - 1.18 * pickup) + turn * ending);
            // Ease out of a high register without flattening the existing accent.
            let semi = if pitch > 0. {
                pitch * ease((445. - f) / 108.)
            } else {
                pitch
            };
            let nf = (f * (semi / 12.).exp2() * 32.).round() / 32.;
            let pressure = arrive
                * (0.92 * strength * focus
                    - 0.55 * pickup
                    - if last { 1.85 * ending } else { 0.78 * ending });
            // Allow the stop to release fully before opening the vowel.
            let gate = if e.voiced {
                let onset = if e.stop { 0.027 } else { 0.004 };
                ease((t - e.vowel - onset) / 0.032) * ease((e.end - t) / 0.025)
            } else {
                0.
            };
            let smile = gate * (0.49 + strength * (0.56 * lift + 0.21 * ending)).min(1.);
            let body: [f64; 28] = std::array::from_fn(|i| m[4 + i] as f64 * 0.5 - 95.);
            let next = h.map(|u| {
                let bottom = ease((2000. - u) / 1050.);
                let top = hump(u, 2660., 1060.);
                let x =
                    u * (1. + bottom * (f / nf - 1.) * 0.82 - (1. - bottom) * 0.052 * smile * top);
                let b = h.partition_point(|&v| v < x).clamp(1, 27);
                let w = ((x - h[b - 1]) / (h[b] - h[b - 1])).clamp(0., 1.);
                let moved = body[b - 1] + w * (body[b] - body[b - 1]);
                let ring = if e.front { 2940. } else { 2370. };
                moved
                    + smile
                        * (1.85 * hump(u, nf, 195.) + 2.8 * hump(u, ring, 540.)
                            - 2.4 * hump(u, 1150., 445.)
                            - 2.1 * hump(u, 4550., 970.))
            });
            let shift = energy(&body, f) - energy(&next, nf) + pressure;
            m[..2].copy_from_slice(&((nf * 32.) as u16).to_le_bytes());
            for (v, x) in m[4..32].iter_mut().zip(next) {
                *v = ((x + shift + 95.) * 2.).round().clamp(0., 255.) as u8;
            }
        }
        first = false;
    }
}
