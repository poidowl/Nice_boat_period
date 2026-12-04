//! Articulation from poidowl/tokiko main d5af5a7 (KUDA v0.2.0); phrase pitch from main e7b7ff4 (KUDA v0.2.1).
use super::score::{MoraEvent, MAX_M};
use super::text::{AccentPhrase, Consonant, Manner, MoraKind, Place, Vowel};
use std::f64::consts::PI;

/// Exact discrete response of a critically damped second-order articulator.
pub(super) fn damp(target: &[f64], step: f64, tau: f64, lead: f64) -> Vec<f64> {
    let Some(&start) = target.first() else {
        return Vec::new();
    };
    let w = 1.0 / tau.max(0.002);
    let h = w * step;
    let decay = (-h).exp();
    let ahead = (lead / step).round() as usize;
    let mut position = start;
    let mut velocity = 0.0;
    (0..target.len())
        .map(|i| {
            let goal = target[(i + ahead).min(target.len() - 1)];
            let offset = position - goal;
            position = goal + decay * ((1.0 + h) * offset + step * velocity);
            velocity = decay * ((1.0 - h) * velocity - w * h * offset);
            position
        })
        .collect()
}

pub(super) fn pitch(
    events: &[MoraEvent],
    phrases: &[AccentPhrase],
    n: usize,
    step: f64,
    hz: f64,
    question: bool,
) -> Vec<f64> {
    // Fujisaki command-response F0 (KUDA v0.2.1): phrase/accent commands with downstep,
    // a -0.13 ln declination across the utterance, then the voiced geometric mean is
    // anchored to `hz * 1.012` so `hz` is the speaker's actual average pitch.
    let voiced: Vec<_> = events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind != MoraKind::Pau)
        .collect();
    if voiced.is_empty() || phrases.is_empty() {
        return vec![hz; n];
    }
    const ALPHA: f64 = 2.85;
    const BETA: f64 = 19.0;
    let ga = |dt: f64| {
        if dt > 0.0 {
            1.0 - (1.0 + BETA * dt) * (-BETA * dt).exp()
        } else {
            0.0
        }
    };
    // (t0, Ap) phrase commands and (t1, t2, Aa) accent commands.
    let mut p_cmds: Vec<(f64, f64)> = Vec::with_capacity(phrases.len());
    let mut a_cmds: Vec<(f64, f64, f64)> = Vec::with_capacity(phrases.len() * 2);
    let mut prev_end = None;
    for (i, p) in phrases.iter().enumerate() {
        let Some(&(begin, first)) = voiced.get(p.start) else {
            continue;
        };
        let last_index = (p.start + p.len.saturating_sub(1)).min(voiced.len() - 1);
        let (end, last) = voiced[last_index];
        let paused = i == 0
            || prev_end.is_some_and(|prev: usize| {
                events[prev + 1..begin]
                    .iter()
                    .any(|e| e.kind == MoraKind::Pau)
            });
        prev_end = Some(end);
        let downstep = if i == 0 {
            1.0
        } else if paused {
            0.9
        } else {
            0.84
        };
        let ap = if paused {
            if i == 0 {
                0.3
            } else {
                0.22
            }
        } else {
            0.14
        } * downstep;
        p_cmds.push((first.a - 0.068, ap));
        let later = if i == 0 { 1.0 } else { 0.92 };
        let acc = p.accent.unwrap_or(0);
        let t1 = if acc == 1 || p.len == 1 {
            first.a - 0.032
        } else {
            voiced[(p.start + 1).min(voiced.len() - 1)].1.a - 0.022
        };
        let (t2, aa) = if acc > 0 && acc < p.len {
            (
                voiced[(p.start + acc - 1).min(voiced.len() - 1)].1.e - 0.015,
                if acc == 1 { 0.31 } else { 0.29 } * later,
            )
        } else {
            (last.e + 0.035, 0.16 * later)
        };
        if t2 > t1 + 0.02 {
            a_cmds.push((t1, t2, aa));
        }
        if p.question || (question && i + 1 == phrases.len()) {
            a_cmds.push((first.a.max(last.e - 0.115), last.e + 0.18, 0.34));
        }
    }
    let u_start = voiced[0].1.a;
    let u_span = (voiced[voiced.len() - 1].1.e - u_start).max(0.4);
    let mut curve: Vec<f64> = (0..n)
        .map(|frame| {
            let sec = (frame as f64 + 0.5) * step;
            let prog = ((sec - u_start) / u_span).clamp(0.0, 1.0);
            let mut y = -0.13 * prog;
            for &(t0, ap) in &p_cmds {
                let dt = sec - t0;
                if dt > 0.0 {
                    y += ap * ALPHA * ALPHA * dt * (-ALPHA * dt).exp();
                }
            }
            for &(t1, t2, aa) in &a_cmds {
                y += aa * (ga(sec - t1) - ga(sec - t2));
            }
            y
        })
        .collect();
    let mut ln_sum = 0.0;
    let mut ln_cnt = 0usize;
    if n > 0 {
        for (_, m) in &voiced {
            let b = if m.c_end != 0.0 { m.c_end } else { m.a };
            let t0 = (b / step).floor().max(0.0) as usize;
            let t1 = ((m.e / step).ceil().max(0.0) as usize).min(n - 1);
            for t in t0..=t1 {
                ln_sum += curve[t];
                ln_cnt += 1;
            }
        }
    }
    let mean = if ln_cnt > 0 { ln_sum / ln_cnt as f64 } else { 0.0 };
    let shift = (hz * 1.012).max(90.0).ln() - mean;
    for y in curve.iter_mut() {
        *y = (*y + shift).exp();
    }
    curve
}

// Return the consonant posture and its mixing weight, plus palatalization.
fn gesture(e: &MoraEvent, sec: f64) -> (Option<usize>, f64, f64) {
    if e.kind == MoraKind::N {
        return (e.n_place.and_then(Place::cpost_index), 0.68, 0.0);
    }
    if e.kind != MoraKind::Cv || e.c == Consonant::None {
        return (None, 0.0, 0.0);
    }
    let pl = super::text::eff_place(e.c, e.v, e.pal);
    let delta = sec - e.c_end;
    let decay = |span: f64| (1.0 - delta / span).clamp(0.0, 1.0);
    let (post, w) = match e.c {
        Consonant::Y => (Some(2), 0.88 * decay(0.032)),
        Consonant::W => (Some(0), 0.85 * (0.5 - 0.5 * (PI * decay(0.048)).cos())),
        Consonant::R => (
            Some(6),
            if delta < 0.0 {
                0.78
            } else {
                0.72 * decay(0.022).powf(1.4)
            },
        ),
        _ => {
            let (span, peak) = match pl {
                Some(Place::Alv) => (0.022, 0.50),
                Some(Place::Vel | Place::VelA | Place::VelF) => (0.044, 0.84),
                _ if matches!(e.c.manner(), Some(Manner::Stop | Manner::Nas)) => (0.032, 0.72),
                _ => (0.026, 0.60),
            };
            let onset = if delta < 0.0 && !e.is_phrase_start {
                let u = ((sec - e.a) / ((e.c_end - e.a) * 0.5).clamp(0.010, 0.020)).min(1.0);
                0.45 + 0.55 * (0.5 - 0.5 * (PI * u).cos())
            } else {
                decay(span).powf(1.4)
            };
            (pl.and_then(Place::cpost_index), peak * onset)
        }
    };
    let pal = if !e.pal {
        0.0
    } else {
        let pal = pl == Some(Place::Pal);
        let back = matches!(e.v, Some(Vowel::U | Vowel::O));
        if delta < 0.0 {
            if e.c == Consonant::R {
                0.26
            } else if pal && back {
                0.62
            } else {
                0.82
            }
        } else {
            let (span, peak) = if pal && back {
                (0.024, 0.48)
            } else if pal {
                (0.042, 0.84)
            } else {
                (0.030, 0.78)
            };
            peak * decay(span).powf(1.3)
        }
    };
    (post, w, pal)
}

pub(super) fn tract(
    events: &[MoraEvent],
    indices: &[i32],
    vowels: &[[f64; MAX_M]; 5],
    postures: &[[f64; MAX_M]; 7],
    areas: &mut [[f64; MAX_M]],
    sections: usize,
    epi: usize,
    sway: f64,
    step: f64,
) {
    let anchors: Vec<_> = events
        .iter()
        .filter_map(|e| {
            let start = (e.a - 0.024).max(0.0);
            e.v.map(|v| {
                (
                    v,
                    start,
                    (start + 0.028).max(if e.c != Consonant::None {
                        e.c_end + 0.006
                    } else {
                        e.a + 0.032
                    }),
                )
            })
        })
        .collect();
    let mut anchor = 0;
    let frames: Vec<_> = indices
        .iter()
        .enumerate()
        .map(|(t, &idx)| {
            let sec = (t as f64 + 0.5) * step;
            while anchor + 1 < anchors.len() && sec >= anchors[anchor + 1].1 {
                anchor += 1;
            }
            let (v, start, end) = anchors.get(anchor).copied().unwrap_or((Vowel::A, 0.0, 1.0));
            let prev = anchors.get(anchor.saturating_sub(1)).map_or(v, |a| a.0);
            let blend =
                0.5 - 0.5 * (PI * ((sec - start) / (end - start).max(0.012)).clamp(0.0, 1.0)).cos();
            let ev = usize::try_from(idx).ok().map(|i| &events[i]);
            let (post, w, pal) = ev.map_or((None, 0.0, 0.0), |e| gesture(e, sec));
            (
                prev,
                v,
                blend,
                post,
                w,
                pal,
                post == Some(0) && ev.is_some_and(|e| e.c != Consonant::W),
            )
        })
        .collect();
    for j in 0..sections {
        let pos = j as f64 - (epi - 4) as f64;
        let mut dorsum = Vec::with_capacity(frames.len());
        let mut weights = Vec::with_capacity(frames.len());
        let mut targets = Vec::with_capacity(frames.len());
        for &(prev, v, blend, post, strength, pal, lab) in &frames {
            let base = vowels[prev.index()][j] * (1.0 - blend) + vowels[v.index()][j] * blend;
            let mut target = base;
            let mut w = 0.0;
            if let Some(p) = post.filter(|_| strength > 0.001) {
                let spatial = if lab {
                    ((pos - 24.0) / 3.5).clamp(0.0, 1.0)
                } else if p == 1 || p == 6 {
                    ((pos - 17.5) / 5.0).clamp(0.12, 1.0)
                } else {
                    1.0
                };
                w = strength * spatial;
                target = postures[p][j];
            }
            if pal > 0.001 {
                let pw = pal * (1.0 - (pos - 20.0).abs() / 7.5).clamp(0.0, 1.0);
                let front = vowels[Vowel::I.index()][j];
                target = if w > 0.001 {
                    target * (1.0 - pw) + front * pw
                } else {
                    front
                };
                w += pw * (1.0 - w);
            }
            dorsum.push(base);
            weights.push(w);
            targets.push(target);
        }
        let (slow, fast) = if pos <= 18.0 {
            (0.024, 0.016)
        } else if pos <= 24.0 {
            (0.019, 0.012)
        } else {
            (0.014, 0.0095)
        };
        let d = damp(&dorsum, step, slow, slow * 1.35);
        let w = damp(&weights, step, fast, fast * 1.25);
        let g = damp(&targets, step, fast, fast * 1.25);
        let r = pos.max(0.0);
        for (t, row) in areas.iter_mut().enumerate() {
            let weight = w[t].clamp(0.0, 1.0);
            let a = d[t] * (1.0 - weight) + g[t] * weight;
            let phase = 2.0 * PI * (0.65 + 0.032 * r) * t as f64 * step + r * 0.72;
            row[j] = (a * (1.0 + if j <= epi { sway } else { 0.026 } * phase.sin())).max(0.20);
        }
    }
}

pub(super) fn normalize(text: &str) -> String {
    let mut result = text.to_owned();
    for (key, kana) in [
        ("日本語", "にほんご"),
        ("今日", "きょう"),
        ("明日", "あした"),
        ("昨日", "きのう"),
        ("天気", "てんき"),
        ("元気", "げんき"),
        ("物語", "ものがたり"),
        ("始ま", "はじま"),
        ("私", "わたし"),
        ("僕", "ぼく"),
        ("君", "きみ"),
        ("皆", "みんな"),
        ("一緒", "いっしょ"),
        ("大丈夫", "だいじょうぶ"),
        ("本当", "ほんとう"),
        ("内緒", "ないしょ"),
        ("春", "はる"),
        ("夏", "なつ"),
        ("秋", "あき"),
        ("冬", "ふゆ"),
        ("朝", "あさ"),
        ("夜", "よる"),
        ("空", "そら"),
        ("風", "かぜ"),
        ("花", "はな"),
        ("歌", "うた"),
        ("声", "こえ"),
        ("音", "おと"),
        ("心", "こころ"),
        ("夢", "ゆめ"),
        ("光", "ひかり"),
        ("世界", "せかい"),
        ("時間", "じかん"),
        ("言葉", "ことば"),
        ("優し", "やさし"),
        ("嬉し", "うれし"),
        ("楽し", "たのし"),
        ("可愛", "かわい"),
        ("好き", "すき"),
        ("聴い", "きい"),
        ("聞い", "きい"),
    ] {
        if result.contains(key) {
            result = result.replace(key, kana);
        }
    }
    result
}

pub(super) fn inhale(e: &MoraEvent, sec: f64) -> Option<f64> {
    let duration = e.e - e.a;
    if e.kind != MoraKind::Pau || duration < 0.135 {
        return None;
    }
    let u = (sec - e.a) / duration;
    (0.22..=0.85).contains(&u).then_some((u - 0.22) / 0.63)
}
