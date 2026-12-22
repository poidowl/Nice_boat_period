//! Reading, articulation timing and phrase controls.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum C {
    K,
    G,
    P,
    B,
    T,
    D,
    M,
    N,
    R,
    S,
    Sh,
    Ch,
    Ts,
    H,
    F,
    Z,
    J,
    Y,
    W,
    None,
}
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Place {
    Lab,
    Alv,
    Pal,
    VelA,
    Vel,
    VelF,
    Uvl,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MoraKind {
    Cv,
    N,
    Q,
    Pau,
}
use MoraKind::*;
#[derive(Clone, Copy)]
struct Unit {
    kind: MoraKind,
    c: C,
    v: Option<&'static str>,
    pal: bool,
    mark: char,
    source_start: usize,
    source_end: usize,
}

pub struct TimedMora {
    pub resolved_vowel: Option<&'static str>,
    pub source: std::ops::Range<usize>,
    pub start: usize,
    pub consonant_end: usize,
    pub end: usize,
    pub devoiced: bool,
}

impl TimedMora {
    fn new(unit: Unit, start: usize, consonant_end: usize, end: usize, devoiced: bool) -> Self {
        Self {
            source: unit.source_start..unit.source_end,
            resolved_vowel: unit.v,
            start,
            consonant_end,
            end,
            devoiced,
        }
    }
}
pub struct Event {
    pub kind: MoraKind,
    pub c: C,
    pub v: Option<&'static str>,
    pub pal: bool,
    pub is_phrase_start: bool,
    pub is_phrase_end: bool,
    pub n_place: Option<Place>,
    pub a: f64,
    pub c_end: f64,
    pub e: f64,
    pub devoiced: bool,
}
#[derive(Default)]
pub struct Score {
    pub timing: Vec<TimedMora>,
    pub events: Vec<Event>,
    pub inhales: Vec<(usize, usize)>,
    pub fpz: f64,
    pub f0_fr: Vec<f64>,
    pub fric_sm: Vec<f64>,
    pub burst_sm: Vec<f64>,
    pub vo_sm: Vec<f64>,
    pub rd_sm: Vec<f64>,
    pub p_lung_sm: Vec<f64>,
    pub chink_sm: Vec<f64>,
}

fn attach_small_kana(p: &Unit, ch: char) -> bool {
    let loanword_w = p.mark == 'う' && matches!(ch, 'ぃ' | 'ぇ' | 'ぉ');
    p.kind == Cv && !p.pal && (p.c != C::None || loanword_w)
}

fn parse(text: &str) -> Result<Vec<Unit>, String> {
    let mut out: Vec<Unit> = vec![];
    for (source_start, raw) in text.char_indices() {
        let ch = if ('ァ'..='ヶ').contains(&raw) {
            char::from_u32(raw as u32 - 96).unwrap()
        } else {
            raw
        };
        let mut m = Unit {
            kind: Cv,
            c: C::None,
            v: None,
            pal: false,
            mark: ch,
            source_start,
            source_end: source_start + raw.len_utf8(),
        };
        match ch {
            'っ' => m.kind = Q,
            'ん' => m.kind = N,
            'ー' => {
                m.v = Some(
                    out.last()
                        .and_then(|p| p.v)
                        .ok_or("long mark needs a vowel")?,
                )
            }
            '、' | ',' | '。' | '.' | '!' | '！' | '?' | '？' | '・' | '…' | '，' | '　' | ' '
            | '\n' | '\t' | '\r' => {
                m.kind = Pau;
                if let Some(prev) = out.last_mut().filter(|p| p.kind == Pau) {
                    if "？！?!".contains(ch)
                        || ("。.".contains(ch) && !"?!？！".contains(prev.mark))
                    {
                        prev.mark = ch;
                    }
                    continue;
                }
            }
            'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' => {
                let p = out.last_mut().ok_or("unattached small kana")?;
                if !attach_small_kana(p, ch) {
                    return Err("unattached small kana".into());
                }
                if p.mark == 'う' && p.c == C::None {
                    p.c = C::W;
                }
                p.source_end = m.source_end;
                let y = "ゃゅょ".contains(ch);
                if y && p.v != Some("i") {
                    return Err("expected i-row before small y".into());
                }
                p.pal = y && !matches!(p.c, C::Sh | C::Ch | C::J);
                p.v = Some(match ch {
                    'ゃ' | 'ぁ' => "a",
                    'ぃ' => "i",
                    'ゅ' | 'ぅ' => "u",
                    'ぇ' => "e",
                    _ => "o",
                });
                continue;
            }
            _ => {
                for (row, c) in [
                    ("あいうえお", C::None),
                    ("かきくけこ", C::K),
                    ("がぎぐげご", C::G),
                    ("さしすせそ", C::S),
                    ("ざじずぜぞ", C::Z),
                    ("たちつてと", C::T),
                    ("だぢづでど", C::D),
                    ("なにぬねの", C::N),
                    ("はひふへほ", C::H),
                    ("ばびぶべぼ", C::B),
                    ("ぱぴぷぺぽ", C::P),
                    ("まみむめも", C::M),
                    ("らりるれろ", C::R),
                    ("や ゆ よ", C::Y),
                    ("わゐ ゑを", C::W),
                    ("  ゔ  ", C::B),
                ] {
                    if let Some(j) = row.chars().position(|z| z == ch) {
                        m.v = Some(["a", "i", "u", "e", "o"][j]);
                        m.c = match ch {
                            'し' => C::Sh,
                            'ち' => C::Ch,
                            'つ' => C::Ts,
                            'じ' | 'ぢ' => C::J,
                            'づ' => C::Z,
                            'ふ' => C::F,
                            'を' => C::None,
                            _ => c,
                        };
                        break;
                    }
                }
                if m.v.is_none() {
                    return Err(format!("unsupported {raw} — enter kana readings"));
                }
            }
        }
        out.push(m);
        if out.len() > 400 {
            return Err("split long input at a phrase boundary".into());
        }
    }
    if !out.iter().any(|m| matches!(m.kind, Cv | N)) {
        return Err("no speakable mora".into());
    }
    Ok(out)
}

fn place(n: Option<Unit>) -> Place {
    match n {
        Some(m) if m.pal => Place::Pal,
        Some(m) => match m.c {
            C::M | C::P | C::B | C::F => Place::Lab,
            C::T | C::D | C::S | C::Z | C::N | C::R | C::Ts => Place::Alv,
            C::Sh | C::Ch | C::J | C::Y => Place::Pal,
            C::K | C::G => match m.v {
                Some("i" | "e") => Place::VelF,
                Some("a") => Place::VelA,
                _ => Place::Vel,
            },
            _ => Place::Uvl,
        },
        _ => Place::Uvl,
    }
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
pub fn score(text: &str, rate: f64) -> Result<Score, String> {
    if !(0.65..=1.6).contains(&rate) {
        return Err("speed outside 0.65–1.6".into());
    }
    let units = parse(text)?;
    let mut sc = Score {
        fpz: 0.01,
        ..Score::default()
    };
    sc.rest(12);
    let mut pos = 0;
    let mut spent = 0;
    let mut was_devoiced = false;
    let dur = |n: usize| (n as f64 / rate).round() as usize;
    for (i, &m) in units.iter().enumerate() {
        if m.kind == Pau {
            if i > 0 {
                let gap = dur(if "。！？!?.…".contains(m.mark) {
                    32
                } else {
                    20
                });
                if spent >= 240 && i + 1 < units.len() {
                    sc.inhales.push((sc.f0_fr.len(), gap));
                }
                sc.rest(gap);
            }
            pos = 0;
            spent = 0;
            was_devoiced = false;
            continue;
        }
        if spent >= 410
            && m.kind == Cv
            && !matches!(i.checked_sub(1).map(|j| units[j].kind), Some(Q | N))
        {
            sc.inhales.push((sc.f0_fr.len(), 21));
            if let Some(prev) = sc.events.last_mut() {
                prev.is_phrase_end = true;
            }
            sc.rest(21);
            pos = 0;
            spent = 0;
        }
        if m.kind == Q {
            let start = sc.f0_fr.len();
            sc.rest(dur(9));
            sc.timing.push(TimedMora::new(m, start, start, sc.f0_fr.len(), false));
            was_devoiced = false;
            continue;
        }
        let next = units.get(i + 1).copied();
        let end = next.is_none_or(|n| n.kind == Pau);
        let question = next.is_some_and(|n| "？?".contains(n.mark));
        let devoiced = !was_devoiced
            && matches!(m.v, Some("i" | "u"))
            && unvoiced(m.c)
            && next.is_some_and(|n| unvoiced(n.c))
            && next.is_some_and(|n| n.kind == Cv);
        let nc = dur(ticks(m.c));
        let nv = dur(if m.kind == N {
            10
        } else if devoiced {
            5
        } else if end {
            13
        } else if m.mark == 'ー' {
            11
        } else {
            9
        });
        let start = sc.f0_fr.len();
        sc.timing.push(TimedMora::new(m, start, start + nc, start + nc + nv, devoiced));
        sc.events.push(Event {
            kind: m.kind,
            c: m.c,
            v: m.v,
            pal: m.pal,
            is_phrase_start: pos == 0,
            is_phrase_end: end,
            n_place: (m.kind == N).then(|| place(next)),
            a: start as f64 / 100.,
            c_end: (start + nc) as f64 / 100.,
            e: (start + nc + nv) as f64 / 100.,
            devoiced,
        });
        for j in 0..nc + nv {
            let u = (j as f64 + 0.5) / (nc + nv) as f64;
            let at = pos as f64 + u;
            let lung = (1. - (spent + j) as f64 / 720.).max(0.43);
            let lift = 1. - (-at * 1.9).exp();
            let finish = if end {
                if question {
                    3.4
                } else {
                    -2.2
                }
            } else {
                0.
            };
            let semis =
                -1.9 + 3.5 * lift - 0.22 * at.min(13.) + 0.65 * (1.5 * at).sin() + finish * u * u;
            let hz = 286. * 2f64.powf(semis / 12.);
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
                (voiced, hiss * (std::f64::consts::PI * phase).sin(), burst)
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
        spent += nc + nv;
        was_devoiced = devoiced;
    }
    sc.rest(12);
    if sc.f0_fr.len() > 30000 {
        return Err("KOE1 duration limit".into());
    }
    Ok(sc)
}

#[cfg(test)]
#[test]
fn loanword_w_keeps_its_glide_and_source() {
    for (s, v) in [("ウィ", "i"), ("ウェ", "e"), ("ウォ", "o"), ("うぉ", "o")] {
        let units = parse(s).unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!((units[0].c, units[0].v), (C::W, Some(v)));
        assert_eq!(units[0].source_start..units[0].source_end, 0..s.len());
    }
    assert!(parse("ォ").is_err());
}
