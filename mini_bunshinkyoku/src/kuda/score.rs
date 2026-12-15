//! Frame-rate (200 Hz) articulatory score builder:
//! F0 accent rule, vocal-tract area trajectories, consonant postures,
//! and precomputed 200 Hz reflection coefficients `k_tr`.

use std::f64::consts::PI;

use super::rng::make_rng;
use super::text::{
    annotate, decode_mora, eff_place, is_particle_mora, is_special_mora, parse_moras,
    AccentPhrase, Consonant, Manner, MoraKind, Place, Vowel,
};

pub const M: usize = 31;
pub const MAX_M: usize = 40;
pub const MN: usize = 23;
pub const MS: usize = 10;
pub const MP: usize = 3;
pub const VEL_J: usize = 14;
pub const SIN_J: usize = 15;
pub const PIR_J: usize = 4;
pub const FP: f64 = 5.0;

#[derive(Clone, Copy, Debug)]
pub struct AccentParams {
    pub reg: f64,
    pub rng: f64,
    pub jump: f64,
    pub fall: f64,
    pub sag: f64,
    pub lag: f64,
    pub rlag: f64,
    pub ds: f64,
    pub ds_h: f64,
    pub reset: f64,
    pub decl: f64,
    pub fin: f64,
    pub qrise: f64,
    pub sm: f64,
    pub fp_ms: f64,
    pub fit_range: bool,
}

pub const ACCENT_KAWAII: AccentParams = AccentParams {
    reg: 335.0,
    rng: 9.2,
    jump: 4.8,
    fall: 5.2,
    sag: 1.0,
    lag: 1.0,
    rlag: 0.5,
    ds: 1.7,
    ds_h: 0.4,
    reset: 0.72,
    decl: 0.9,
    fin: 0.55,
    qrise: 5.8,
    sm: 32.0,
    fp_ms: 5.0,
    fit_range: true,
};

#[derive(Clone, Debug)]
pub struct MoraEvent {
    pub raw: String,
    pub kind: MoraKind,
    pub c: Consonant,
    pub v: Option<Vowel>,
    pub pal: bool,
    pub a: f64,
    pub c_end: f64,
    pub e: f64,
    pub p_len: usize,
    pub next_place: Option<Place>,
    pub n_place: Option<Place>,
    pub devoiced: bool,
    pub is_phrase_start: bool,
    pub is_phrase_end: bool,
    pub is_utt_end: bool,
}

#[derive(Clone, Debug)]
pub struct ScoreOptions {
    pub rate: f64,
    pub pau_s: f64,
    pub flat_hz: Option<f64>,
    pub uta_hz: Option<Vec<f64>>,
    pub uta_portamento_sec: f64,
    pub hz: f64,
    pub smile: f64,
    pub rd_base: f64,
    pub rd_tail: f64,
    pub scoop: f64,
    pub flat_timing: bool,
    pub seed: i64,
    pub epi_len: usize,
    pub epi_area: f64,
    pub epi_flare: f64,
    pub phar_open: f64,
    pub epi_sway: f64,
    pub vowel_contrast: f64,
    pub chink_scale: f64,
    pub accent_lung: f64,
    pub flute_vib: f64,
    pub clear_artic: bool,
    pub homorganic_lab: bool,
    pub manzai_artic: bool,
    pub initial_lung: f64,
}

impl Default for ScoreOptions {
    fn default() -> Self {
        Self {
            rate: 1.0,
            pau_s: 0.24,
            flat_hz: None,
            uta_hz: None,
            uta_portamento_sec: 0.025,
            hz: 296.0,
            smile: 0.52,
            rd_base: 1.40,
            rd_tail: 2.14,
            scoop: 1.54,
            flat_timing: false,
            seed: 2024,
            epi_len: 4,
            epi_area: 0.33,
            epi_flare: 0.0,
            phar_open: 1.0,
            epi_sway: 0.095,
            vowel_contrast: 1.0,
            chink_scale: 1.0,
            accent_lung: 0.0,
            flute_vib: 0.0,
            clear_artic: false,
            homorganic_lab: false,
            manzai_artic: false,
            initial_lung: 0.94,
        }
    }
}

pub struct Score {
    pub n: usize,
    pub fpz: f64,
    pub m_cur: usize,
    pub epi_len: usize,
    pub pir_j: usize,
    pub vel_j: usize,
    pub sin_j: usize,
    /// Full 200 Hz vocal-tract area trajectories `A[t][0..m_cur]` (cm²).
    pub a_tr: Vec<[f64; MAX_M]>,
    pub vel_sm: Vec<f64>,
    pub vo_sm: Vec<f64>,
    pub rd_sm: Vec<f64>,
    pub chink_sm: Vec<f64>,
    pub p_lung_sm: Vec<f64>,
    pub fric_sm: Vec<f64>,
    pub sib_alv_fric_sm: Vec<f64>,
    pub sib_pal_fric_sm: Vec<f64>,
    pub broad_fric_sm: Vec<f64>,
    pub glot_fric_sm: Vec<f64>,
    pub burst_sm: Vec<f64>,
    pub lab_pop_sm: Vec<f64>,
    pub fric_j_tr: Vec<i32>,
    pub stop_sm: Vec<f64>,
    pub sigh_sm: Vec<f64>,
    pub f0_fr: Vec<f64>,
    pub voiced_bool: Vec<bool>,
    pub events: Vec<MoraEvent>,
    pub final_lung: f64,
    pub(crate) auto_breaths: Vec<(f64, f64)>,
}

/// Boxcar smoother matching `smooth1(x, ms)` in `kuda.mjs`.
pub fn smooth1(x: &[f64], ms: f64) -> Vec<f64> {
    let k = ((ms / FP).trunc() as isize).max(1) as usize;
    let n = x.len();
    if k <= 1 || n == 0 {
        return x.to_vec();
    }
    let big_n = n + 2 * k;
    let mut a = vec![0.0_f64; big_n];
    for i in 0..k {
        a[i] = x[0];
        a[k + n + i] = x[n - 1];
    }
    a[k..k + n].copy_from_slice(x);
    let off = (k - 1) / 2;
    let inv = 1.0 / (k as f64);
    let mut out = vec![0.0_f64; n];
    for i in 0..n {
        let j = i + k + off;
        let mut s = 0.0;
        for m in 0..k {
            if j >= m {
                let q = j - m;
                if q < big_n {
                    s += a[q] * inv;
                }
            }
        }
        out[i] = s;
    }
    out
}

/// Critically damped 2nd-order Task-Dynamic filter (Saltzman & Munhall 1989).
fn crit_damp2(u_arr: &[f64], fpz: f64, tau_sec: f64, lead_sec: f64) -> Vec<f64> {
    let n = u_arr.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out = vec![0.0_f64; n];
    let lead_fr = ((lead_sec / fpz).round() as isize).max(0) as usize;
    let w0 = 1.0 / tau_sec.max(0.002);
    let h = fpz;
    let eh = (-w0 * h).exp();
    let wh = w0 * h;
    let a00 = eh * (1.0 + wh);
    let a01 = eh * h;
    let a10 = -eh * w0 * wh;
    let a11 = eh * (1.0 - wh);
    let b0 = 1.0 - eh * (1.0 + wh);
    let b1 = eh * w0 * wh;
    let mut y = u_arr[0];
    let mut v = 0.0_f64;
    for t in 0..n {
        let u = u_arr[(t + lead_fr).min(n - 1)];
        let ny = a00 * y + a01 * v + b0 * u;
        let nv = a10 * y + a11 * v + b1 * u;
        y = ny;
        v = nv;
        out[t] = y;
    }
    out
}

/// Fujisaki & Hirose (1984) Command-Response F0 Model in log-Hz space.
fn f0_fujisaki(
    moras: &[MoraEvent],
    n: usize,
    fpz: f64,
    in_phrases: Option<&[AccentPhrase]>,
    question: bool,
    reg: f64,
) -> Vec<f64> {
    let phrases: Vec<AccentPhrase> = match in_phrases {
        Some(in_p) if !in_p.is_empty() => in_p.to_vec(),
        _ => {
            let toks: Vec<&str> = moras.iter().map(|m| m.raw.as_str()).collect();
            guess_phrases_from_tokens(&toks)
        }
    };
    let idx: Vec<usize> = moras
        .iter()
        .enumerate()
        .filter(|(_, m)| m.kind != MoraKind::Pau)
        .map(|(j, _)| j)
        .collect();
    let mut out = vec![reg; n];
    if idx.is_empty() || phrases.is_empty() {
        return out;
    }

    let alpha = 2.85_f64;
    let beta = 19.0_f64;
    let gp = |dt: f64| -> f64 {
        if dt > 0.0 {
            alpha * alpha * dt * (-alpha * dt).exp()
        } else {
            0.0
        }
    };
    let ga = |dt: f64| -> f64 {
        if dt > 0.0 {
            1.0 - (1.0 + beta * dt) * (-beta * dt).exp()
        } else {
            0.0
        }
    };

    let mut p_cmds: Vec<(f64, f64)> = Vec::new();
    let mut a_cmds: Vec<(f64, f64, f64)> = Vec::new();

    for (pi, p) in phrases.iter().enumerate() {
        let s = p.start;
        let l = p.len;
        if s >= idx.len() || l == 0 {
            continue;
        }
        let m_start = &moras[idx[s]];
        let m_end = &moras[idx[(s + l - 1).min(idx.len() - 1)]];
        let mut has_pau_before = pi == 0;
        if pi > 0 {
            let pp = phrases[pi - 1];
            let prev_last = idx[(pp.start + pp.len.saturating_sub(1)).min(idx.len() - 1)];
            if prev_last + 1 < idx[s] {
                has_pau_before = (prev_last + 1..idx[s]).any(|j| moras[j].kind == MoraKind::Pau);
            }
        }
        let t0p = m_start.a - 0.068;
        let downstep = if pi == 0 {
            1.0
        } else if has_pau_before {
            0.9
        } else {
            0.84
        };
        let ap = (if has_pau_before {
            if pi == 0 { 0.3 } else { 0.22 }
        } else {
            0.14
        }) * downstep;
        p_cmds.push((t0p, ap));

        let acc = p.accent.unwrap_or(0);
        let t1 = if acc == 1 || l == 1 {
            m_start.a - 0.032
        } else {
            moras[idx[(s + 1).min(idx.len() - 1)]].a - 0.022
        };
        let (t2, aa) = if acc > 0 && acc < l {
            (
                moras[idx[s + acc - 1]].e - 0.015,
                (if acc == 1 { 0.31 } else { 0.29 }) * if pi == 0 { 1.0 } else { 0.92 },
            )
        } else {
            (m_end.e + 0.035, 0.16 * if pi == 0 { 1.0 } else { 0.92 })
        };
        if t2 > t1 + 0.02 {
            a_cmds.push((t1, t2, aa));
        }
        if p.question || (question && pi + 1 == phrases.len()) {
            a_cmds.push((m_start.a.max(m_end.e - 0.115), m_end.e + 0.18, 0.34));
        }
    }

    let u_start = moras[idx[0]].a;
    let u_span = (moras[*idx.last().unwrap()].e - u_start).max(0.4);
    let mut ln_arr = vec![0.0_f64; n];
    for t in 0..n {
        let sec = (t as f64 + 0.5) * fpz;
        let prog = ((sec - u_start) / u_span).clamp(0.0, 1.0);
        let mut ln_f0 = -0.13 * prog;
        for &(t0, ap) in &p_cmds {
            ln_f0 += ap * gp(sec - t0);
        }
        for &(t1, t2, aa) in &a_cmds {
            ln_f0 += aa * (ga(sec - t1) - ga(sec - t2));
        }
        ln_arr[t] = ln_f0;
    }

    let mut ln_sum = 0.0_f64;
    let mut ln_cnt = 0usize;
    for &j in &idx {
        let m = &moras[j];
        let b = if m.c_end != 0.0 { m.c_end } else { m.a };
        let t0 = ((b / fpz).floor() as isize).max(0) as usize;
        let t1 = ((m.e / fpz).ceil() as usize).min(n - 1);
        for t in t0..=t1 {
            ln_sum += ln_arr[t];
            ln_cnt += 1;
        }
    }
    let shift_ln = (reg * 1.012).max(90.0).ln() - if ln_cnt > 0 { ln_sum / (ln_cnt as f64) } else { 0.0 };
    for t in 0..n {
        out[t] = (ln_arr[t] + shift_ln).exp();
    }
    out
}

const CORE_KANJI_KANA: &[(&str, &str)] = &[
    ("日本語", "にほんご"), ("今日", "きょう"), ("明日", "あした"), ("昨日", "きのう"),
    ("天気", "てんき"), ("元気", "げんき"), ("物語", "ものがたり"), ("始ま", "はじま"),
    ("私", "わたし"), ("僕", "ぼく"), ("君", "きみ"), ("皆", "みんな"), ("一緒", "いっしょ"),
    ("大丈夫", "だいじょうぶ"), ("本当", "ほんとう"), ("内緒", "ないしょ"), ("春", "はる"),
    ("夏", "なつ"), ("秋", "あき"), ("冬", "ふゆ"), ("朝", "あさ"), ("夜", "よる"),
    ("空", "そら"), ("風", "かぜ"), ("花", "はな"), ("歌", "うた"), ("声", "こえ"),
    ("音", "おと"), ("心", "こころ"), ("夢", "ゆめ"), ("光", "ひかり"), ("世界", "せかい"),
    ("時間", "じかん"), ("言葉", "ことば"), ("優し", "やさし"), ("嬉し", "うれし"),
    ("楽し", "たのし"), ("可愛", "かわい"), ("好き", "すき"), ("聴い", "きい"), ("聞い", "きい"),
];

fn normalize_clear_text(s: &str) -> String {
    if !s.chars().any(|c| ('\u{4e00}'..='\u{9faf}').contains(&c)) {
        return s.to_string();
    }
    let mut out = s.to_string();
    for &(k, kana) in CORE_KANJI_KANA {
        if out.contains(k) {
            out = out.replace(k, kana);
        }
    }
    out
}

fn smooth_tri(x: &[f64], k: usize) -> Vec<f64> {
    if k <= 1 || x.is_empty() {
        return x.to_vec();
    }
    let mut cur = x.to_vec();
    for p in 0..2 {
        let hl = if p == 0 { k / 2 } else { k - 1 - (k / 2) };
        let hr = k - 1 - hl;
        let n = cur.len();
        let pad_len = hl + n + hr;
        let mut pad = vec![0.0_f64; pad_len];
        for i in 0..hl {
            pad[i] = cur[0];
        }
        pad[hl..hl + n].copy_from_slice(&cur);
        for i in 0..hr {
            pad[hl + n + i] = cur[n - 1];
        }
        let mut c = vec![0.0_f64; pad_len + 1];
        for i in 0..pad_len {
            c[i + 1] = c[i] + pad[i];
        }
        let mut nx = vec![0.0_f64; n];
        let inv_k = 1.0 / (k as f64);
        for i in 0..n {
            nx[i] = (c[i + k] - c[i]) * inv_k;
        }
        cur = nx;
    }
    cur
}

fn guess_phrases_from_tokens(tokens: &[&str]) -> Vec<AccentPhrase> {
    let mut chunks: Vec<Vec<&str>> = Vec::new();
    let mut qs: Vec<bool> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for &t in tokens {
        if t == "'" || t == "/" {
            continue;
        }
        if t == "、" || t == "?" {
            if !cur.is_empty() {
                chunks.push(cur);
                qs.push(t == "?");
                cur = Vec::new();
            } else if t == "?" {
                if let Some(last) = qs.last_mut() {
                    *last = true;
                }
            }
        } else {
            cur.push(t);
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
        qs.push(false);
    }
    let mut phr = Vec::with_capacity(chunks.len());
    let mut k = 0;
    for (ci, seg) in chunks.iter().enumerate() {
        let l = seg.len();
        let w = l - if is_particle_mora(seg[l - 1]) && l > 2 { 1 } else { 0 };
        let mut acc = if w >= 3 { (w - 2).max(1) } else { 1 };
        while acc > 1 && is_special_mora(seg[acc - 1]) {
            acc -= 1;
        }
        phr.push(AccentPhrase {
            start: k,
            len: l,
            accent: Some(acc),
            question: qs[ci],
        });
        k += l;
    }
    phr
}

fn is_heavy(m1: &MoraEvent, m2: &MoraEvent) -> bool {
    if is_special_mora(&m2.raw) {
        return true;
    }
    if let Some(v) = m1.v {
        let long_chars = match v {
            Vowel::A => "ア",
            Vowel::I => "イ",
            Vowel::U => "ウ",
            Vowel::E => "エイ",
            Vowel::O => "オウ",
        };
        if long_chars.contains(m2.raw.as_str()) {
            return true;
        }
    }
    false
}

/// Japanese accent F0 contour generator matching `f0Rule` in `kuda.mjs`.
pub fn f0_rule(
    moras: &[MoraEvent],
    n: usize,
    in_phrases: Option<&[AccentPhrase]>,
    question: bool,
    params: AccentParams,
) -> Vec<f64> {
    let phrases: Vec<AccentPhrase> = match in_phrases {
        None => {
            let toks: Vec<&str> = moras.iter().map(|m| m.raw.as_str()).collect();
            guess_phrases_from_tokens(&toks)
        }
        Some(in_p) => {
            let non_pau: Vec<&str> = moras
                .iter()
                .filter(|m| m.kind != MoraKind::Pau)
                .map(|m| m.raw.as_str())
                .collect();
            in_p.iter()
                .map(|p| {
                    if p.accent.is_some() {
                        *p
                    } else {
                        let end = (p.start + p.len).min(non_pau.len());
                        let guessed = if p.start < end {
                            guess_phrases_from_tokens(&non_pau[p.start..end])
                                .first()
                                .and_then(|g| g.accent)
                                .unwrap_or(1)
                        } else {
                            1
                        };
                        AccentPhrase {
                            start: p.start,
                            len: p.len,
                            accent: Some(guessed),
                            question: p.question,
                        }
                    }
                })
                .collect()
        }
    };

    let idx: Vec<usize> = moras
        .iter()
        .enumerate()
        .filter(|(_, m)| m.kind != MoraKind::Pau)
        .map(|(j, _)| j)
        .collect();

    let mut lv: Vec<Option<[f64; 2]>> = vec![None; moras.len()];

    if !idx.is_empty() && !phrases.is_empty() {
        let mut top = 0.0_f64;
        for pi in 0..phrases.len() {
            let p = phrases[pi];
            let s = p.start;
            let l = p.len;
            let acc = p.accent.unwrap_or(0);
            if pi > 0 {
                let pp = phrases[pi - 1];
                let prev_end = idx[pp.start + pp.len - 1];
                let this_start = idx[s];
                top -= if pp.accent.unwrap_or(0) != 0 {
                    params.ds
                } else {
                    params.ds_h
                };
                let has_pau = (prev_end + 1..this_start).any(|j| moras[j].kind == MoraKind::Pau);
                if has_pau {
                    top *= 1.0 - params.reset;
                }
            }
            let h = top;
            let lo = top - params.jump;
            let weak = l > 1 && is_heavy(&moras[idx[s]], &moras[idx[s + 1]]);
            for q in 0..l {
                let j = idx[s + q];
                let pos = q + 1;
                let (a, b) = if acc == 1 && pos == 1 {
                    (h, h)
                } else if acc != 0 && pos > acc {
                    let d = params.fall + params.sag * ((pos - acc - 1) as f64);
                    let mut a_val = h - d;
                    let b_val = h - d;
                    if pos == acc + 1 {
                        a_val = h - params.fall * (1.0 - params.lag);
                    }
                    (a_val, b_val)
                } else if pos == 1 {
                    let v = if l == 1 {
                        h - 1.0
                    } else if weak {
                        h - params.jump * 0.45
                    } else {
                        lo
                    };
                    (v, v)
                } else {
                    let mut a_val = h;
                    if pos == 2 && !weak {
                        a_val = h - params.jump * params.rlag;
                    }
                    (a_val, h)
                };
                lv[j] = Some([a, b]);
            }
            if p.question {
                let j = idx[s + l - 1];
                if let Some(ref mut pair) = lv[j] {
                    pair[1] = pair[0] + params.qrise;
                }
            }
        }
        let last = *idx.last().unwrap();
        if question {
            if let Some(ref mut pair) = lv[last] {
                pair[1] = pair[0] + params.qrise;
            }
        } else if !phrases.last().unwrap().question {
            if let Some(ref mut pair) = lv[last] {
                pair[1] = pair[0] - params.fin;
            }
            if idx.len() > 1 {
                let prev_last = idx[idx.len() - 2];
                if let Some(ref mut pair) = lv[prev_last] {
                    pair[1] -= params.fin * 0.25;
                }
            }
        }
    }

    let mut kt: Vec<f64> = Vec::new();
    let mut kv: Vec<f64> = Vec::new();
    for (i, m) in moras.iter().enumerate() {
        if let Some([la, lb]) = lv[i] {
            let b = if m.e - m.c_end < 0.02 { m.a } else { m.c_end };
            kt.push(b);
            kt.push(m.e);
            kv.push(la);
            kv.push(lb);
        }
    }
    if kt.is_empty() {
        return vec![0.0; n];
    }
    let t0 = kt[0];
    for i in 0..kv.len() {
        kv[i] -= params.decl * (kt[i] - t0);
    }
    let fp = params.fp_ms / 1000.0;
    let mut st = vec![0.0_f64; n];
    let mut j = 0;
    let last_k = kt.len() - 1;
    for i in 0..n {
        let t = (i as f64) * fp;
        if t <= kt[0] {
            st[i] = kv[0];
            continue;
        }
        if t >= kt[last_k] {
            st[i] = kv[last_k];
            continue;
        }
        while kt[j + 1] < t {
            j += 1;
        }
        let a = kt[j];
        let b = kt[j + 1];
        let w = if b <= a { 0.0 } else { (t - a) / (b - a) };
        st[i] = kv[j] + w * (kv[j + 1] - kv[j]);
    }
    let k_sm = ((params.sm / params.fp_ms).trunc() as isize).max(1) as usize;
    st = smooth_tri(&st, k_sm);

    let mut vs = st.clone();
    vs.sort_by(|a, b| a.total_cmp(b));
    if params.fit_range && params.rng != 0.0 {
        let lo = vs[((0.05 * ((vs.len() - 1) as f64)).trunc()) as usize];
        let hi = vs[((0.95 * ((vs.len() - 1) as f64)).trunc()) as usize];
        let k = if hi - lo > 1e-6 { params.rng / (hi - lo) } else { 1.0 };
        for x in &mut st {
            *x *= k;
        }
        for x in &mut vs {
            *x *= k;
        }
    }
    let mu = vs.iter().sum::<f64>() / (vs.len() as f64);
    st.iter()
        .map(|&x| params.reg * 2.0_f64.powf((x - mu) / 12.0))
        .collect()
}

#[inline]
fn gauss(j: usize, c: f64, w: f64) -> f64 {
    let d = (j as f64 - c) / w;
    (-0.5 * d * d).exp()
}

/// Anatomical 5-vowel cross-sectional area function (`M_cur = M + (epi_len - 4)` sections, cm²).
pub fn build_vowel_area(
    v: Option<Vowel>,
    smile: f64,
    contrast: f64,
    epi_len: usize,
    epi_area: f64,
    phar_open: f64,
    epi_flare: f64,
) -> [f64; MAX_M] {
    let epi_len = epi_len.clamp(4, 12);
    let extra_epi = epi_len - 4;
    let m_cur = M + extra_epi;
    let mut area = [0.0_f64; MAX_M];
    let sm = smile.clamp(0.0, 1.5);
    let epi_scale = match v {
        Some(Vowel::A) => 0.88,
        Some(Vowel::E) => 0.92,
        Some(Vowel::I) => 0.95,
        Some(Vowel::U) => 1.04,
        Some(Vowel::O) => 1.04,
        None => 1.0,
    };
    for j_full in 0..m_cur {
        let mut a = if j_full < epi_len {
            let u_epi = (j_full as f64) / ((epi_len - 1).max(1) as f64);
            let je = if epi_len == 4 {
                j_full as f64
            } else {
                3.0 * u_epi
            };
            let flare = if epi_flare > 0.0 && u_epi > 0.55 {
                1.0 + epi_flare * ((u_epi - 0.55) / 0.45).powf(1.7)
            } else {
                1.0
            };
            (epi_area + 0.054 * je) * epi_scale * flare
        } else if j_full == epi_len {
            1.82 * (0.62 + 0.38 * epi_scale)
        } else {
            let j = j_full - extra_epi;
            let mut av = match v {
                Some(Vowel::A) => {
                    2.50 - 2.12 * gauss(j, 9.6, 3.6)
                        + 3.05 * gauss(j, 21.5, 4.5)
                        + (0.72 + 0.25 * sm) * gauss(j, 30.0, 2.2)
                }
                Some(Vowel::I) => {
                    2.60 + 3.15 * gauss(j, 10.5, 4.2)
                        - 2.38 * gauss(j, 23.0, 3.6)
                        + (1.45 + 0.24 * sm) * gauss(j, 30.2, 1.8)
                }
                Some(Vowel::U) => {
                    2.40 + 2.80 * gauss(j, 8.6, 3.5)
                        - 2.24 * gauss(j, 16.2, 3.1)
                        + 1.75 * gauss(j, 24.0, 2.8)
                        - (2.10 - 0.18 * sm) * gauss(j, 29.8, 2.5)
                }
                Some(Vowel::E) => {
                    2.30 + 1.80 * gauss(j, 11.0, 4.0)
                        - 1.48 * gauss(j, 19.2, 3.2)
                        + (0.62 + 0.24 * sm) * gauss(j, 29.8, 2.2)
                }
                Some(Vowel::O) => {
                    2.50 - 2.08 * gauss(j, 12.0, 3.3)
                        + 3.45 * gauss(j, 22.5, 3.4)
                        - (1.98 - 0.15 * sm) * gauss(j, 29.6, 2.3)
                }
                None => 2.35,
            };
            if (contrast - 1.0).abs() > 1e-12 && v.is_some() {
                av = 2.35 * (av.max(1e-6) / 2.35).powf(contrast);
            }
            if (phar_open - 1.0).abs() > 1e-12 {
                av *= 1.0 + (phar_open - 1.0) * gauss(j, 7.2, 2.4);
            }
            av
        };
        if j_full == epi_len && (phar_open - 1.0).abs() > 1e-12 {
            a *= 0.5 + 0.5 * phar_open;
        }
        area[j_full] = a.max(0.22);
    }
    area
}

/// 8 consonant whole-tract postures: `[lab, alv, pal, vel, velA, velF, r, uvl]`.
fn build_cons_postures(epi_len: usize, epi_area: f64, clear_artic: bool) -> [[f64; MAX_M]; 8] {
    let epi_len = epi_len.clamp(4, 12);
    let extra_epi = epi_len - 4;
    let m_cur = M + extra_epi;
    let mut out = [[0.0_f64; MAX_M]; 8];
    for (pl_idx, arr) in out.iter_mut().enumerate() {
        for j_full in 0..m_cur {
            arr[j_full] = if j_full < epi_len {
                let je = if epi_len == 4 {
                    j_full as f64
                } else {
                    3.0 * (j_full as f64) / ((epi_len - 1).max(1) as f64)
                };
                epi_area + 0.055 * je
            } else if j_full == epi_len {
                1.82
            } else {
                let j = j_full - extra_epi;
                match pl_idx {
                    0 => (2.50 - 2.08 * gauss(j, 12.0, 3.3) + 3.45 * gauss(j, 22.5, 3.4)
                        - 2.60 * gauss(j, 29.6, 2.3))
                    .max(0.24), // lab
                    1 => (2.35 + 0.35 * gauss(j, 12.0, 4.0) - 1.15 * gauss(j, 26.5, 2.0)
                        + 0.65 * gauss(j, 30.2, 1.8))
                    .max(0.55), // alv
                    2 => (2.55 + 2.95 * gauss(j, 10.5, 4.2) - 2.30 * gauss(j, 22.8, 3.5)
                        + 1.25 * gauss(j, 30.2, 1.8))
                    .max(0.26), // pal
                    3 => {
                        if clear_artic {
                            (2.40 + 2.45 * gauss(j, 8.6, 3.1) - 2.28 * gauss(j, 15.6, 2.5)
                                + 2.15 * gauss(j, 22.8, 2.9)
                                - 1.68 * gauss(j, 29.8, 2.3))
                            .max(0.22)
                        } else {
                            (2.40 + 2.05 * gauss(j, 8.8, 3.2) - 2.05 * gauss(j, 15.8, 2.8)
                                + 1.45 * gauss(j, 23.5, 3.0)
                                - 1.32 * gauss(j, 29.8, 2.2))
                            .max(0.30)
                        }
                    } // vel
                    4 => {
                        if clear_artic {
                            (2.25 + 1.85 * gauss(j, 9.0, 3.2) - 2.18 * gauss(j, 17.0, 2.4)
                                + 2.35 * gauss(j, 23.8, 2.7)
                                + 0.35 * gauss(j, 30.0, 2.0))
                            .max(0.22)
                        } else {
                            (2.35 + 1.20 * gauss(j, 9.5, 3.4) - 1.95 * gauss(j, 17.8, 2.6)
                                + 1.65 * gauss(j, 24.8, 3.0)
                                + 0.45 * gauss(j, 30.0, 2.0))
                            .max(0.30)
                        }
                    } // velA
                    5 => (2.40 + 1.85 * gauss(j, 10.5, 4.0) - 1.75 * gauss(j, 20.0, 3.2)
                        + 0.85 * gauss(j, 29.8, 2.2))
                    .max(0.32), // velF
                    6 => (2.20 + 0.50 * gauss(j, 10.0, 3.5) + 2.10 * gauss(j, 20.5, 2.8)
                        - 2.05 * gauss(j, 26.8, 1.8)
                        + 1.10 * gauss(j, 30.2, 1.5))
                    .max(0.30), // r
                    _ => (2.35 + 1.15 * gauss(j, 8.5, 3.2) - 1.55 * gauss(j, 15.0, 3.0)
                        + 1.20 * gauss(j, 23.5, 3.4)
                        + 0.25 * gauss(j, 30.0, 2.2))
                    .max(0.45), // uvl
                }
            };
        }
    }
    out
}

#[inline]
fn cpost_idx_for_place(pl: Place, homorganic_lab: bool) -> Option<usize> {
    if homorganic_lab && pl == Place::Uvl {
        Some(7)
    } else {
        pl.cpost_index()
    }
}

#[derive(Clone, Copy)]
struct ConsLoc {
    c: f64,
    w: f64,
    inj: i32,
}

const CONS_LOC: [ConsLoc; 7] = [
    ConsLoc { c: 28.9, w: 0.95, inj: 29 }, // 0: lab
    ConsLoc { c: 26.5, w: 1.10, inj: 27 }, // 1: alv
    ConsLoc { c: 23.0, w: 1.35, inj: 24 }, // 2: pal
    ConsLoc { c: 19.8, w: 1.55, inj: 20 }, // 3: velF
    ConsLoc { c: 17.8, w: 1.55, inj: 18 }, // 4: velA
    ConsLoc { c: 16.4, w: 1.65, inj: 17 }, // 5: vel
    ConsLoc { c: 14.5, w: 1.75, inj: 15 }, // 6: uvl
];

#[inline]
fn vowel_dur(v: Option<Vowel>) -> f64 {
    match v {
        Some(Vowel::A) => 0.094,
        Some(Vowel::E) => 0.090,
        Some(Vowel::I) => 0.086,
        Some(Vowel::O) => 0.096,
        Some(Vowel::U) => 0.086,
        None => 0.088,
    }
}

#[inline]
fn vowel_plung(v: Option<Vowel>) -> f64 {
    match v {
        Some(Vowel::A) => 1.12,
        Some(Vowel::O) => 1.02,
        Some(Vowel::U) => 1.06,
        Some(Vowel::I) => 1.02,
        Some(Vowel::E) => 1.08,
        None => 1.06,
    }
}

pub fn build_score(text: &str, opts: &ScoreOptions) -> Score {
    score_pass(text, opts, &[])
}

pub fn build_score_from_events(
    events: Vec<MoraEvent>,
    total_t: f64,
    external_f0_200hz: &[f64],
    opts: &ScoreOptions,
) -> Score {
    build_score_from_events_inner(
        events,
        total_t,
        "",
        &[0],
        &[],
        Vec::new(),
        Some(external_f0_200hz),
        opts,
    )
}

#[path = "breath.rs"]
pub(super) mod breath;

fn score_pass(text: &str, opts: &ScoreOptions, cuts: &[usize]) -> Score {
    let clear_artic = opts.clear_artic;
    let homorganic_lab = opts.homorganic_lab;
    let norm_text = if clear_artic {
        normalize_clear_text(text)
    } else {
        text.to_string()
    };
    let mut raw_ms = parse_moras(&norm_text);
    let mut intake = Vec::new();
    let mut offset = 0;
    for &cut in cuts {
        let idx = cut + offset;
        if raw_ms[idx] != "、" {
            raw_ms.insert(idx, "、".to_owned());
            offset += 1;
        }
        intake.push(idx);
    }
    let mut auto_breaths = Vec::new();
    let is_singing = opts.uta_hz.as_ref().map(|u| !u.is_empty()).unwrap_or(false);
    let dec: Vec<_> = raw_ms.iter().map(|m| decode_mora(m)).collect();

    let mut phrase_len = vec![0usize; dec.len()];
    {
        let mut i = 0;
        while i < dec.len() {
            if dec[i].kind == MoraKind::Pau {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < dec.len() && dec[j].kind != MoraKind::Pau {
                j += 1;
            }
            for q in i..j {
                phrase_len[q] = j - i;
            }
            i = j;
        }
    }

    let mut starts = Vec::new();
    let mut mora_role = vec![0_i8; dec.len()];
    if clear_artic && !opts.flat_timing && !is_singing {
        let (_, phr_early) = annotate(&norm_text);
        let non_pau_idx: Vec<usize> = dec
            .iter()
            .enumerate()
            .filter(|(_, d)| d.kind != MoraKind::Pau)
            .map(|(i, _)| i)
            .collect();
        for p in phr_early {
            if let Some(&idx) = non_pau_idx.get(p.start) {
                starts.push(idx);
            }
            let p_acc = p.accent.unwrap_or(0);
            if p_acc > 0 && p_acc <= p.len && p.start + p_acc - 1 < non_pau_idx.len() {
                mora_role[non_pau_idx[p.start + p_acc - 1]] = 1;
                if p_acc < p.len && p.start + p_acc < non_pau_idx.len() {
                    mora_role[non_pau_idx[p.start + p_acc]] = -1;
                }
            }
            if p.len >= 3
                && p.start + p.len - 2 < non_pau_idx.len()
                && mora_role[non_pau_idx[p.start + p.len - 2]] == 0
            {
                mora_role[non_pau_idx[p.start + p.len - 2]] = 2;
            }
        }
    }

    let pre = 0.42;
    let post = 0.36;
    let mut cur_t = pre;
    let mut events: Vec<MoraEvent> = Vec::with_capacity(dec.len());

    for i in 0..dec.len() {
        let d = &dec[i];
        let prev = if i > 0 { Some(&dec[i - 1]) } else { None };
        let nxt = dec.get(i + 1);
        let nxt2 = dec.get(i + 2);
        let is_phrase_start = prev.map(|p| p.kind == MoraKind::Pau).unwrap_or(true);
        let is_phrase_end = nxt.map(|p| p.kind == MoraKind::Pau).unwrap_or(true);
        let is_utt_end = i + 1 == dec.len();
        let p_len = phrase_len[i];

        if d.kind == MoraKind::Pau {
            let prev_len = if i > 0 { phrase_len[i - 1] } else { 3 };
            let next_len = if i + 1 < dec.len() { phrase_len[i + 1] } else { 3 };
            let dur = if intake.binary_search(&i).is_ok() {
                auto_breaths.push((cur_t, cur_t + 0.29));
                0.29
            } else if prev_len <= 1 && next_len <= 1 {
                0.17
            } else if prev_len <= 1 || next_len <= 1 {
                0.16
            } else {
                opts.pau_s
            };
            events.push(MoraEvent {
                raw: d.raw.clone(),
                kind: d.kind,
                c: d.c,
                v: d.v,
                pal: d.pal,
                a: cur_t,
                c_end: cur_t,
                e: cur_t + dur,
                p_len: 0,
                next_place: None,
                n_place: None,
                devoiced: false,
                is_phrase_start: false,
                is_phrase_end: false,
                is_utt_end: false,
            });
            cur_t += dur;
            continue;
        }

        if d.kind == MoraKind::Q {
            let dur = 0.084 * opts.rate;
            let next_place = nxt
                .and_then(|nx| eff_place(nx.c, nx.v, nx.pal))
                .unwrap_or(Place::Alv);
            events.push(MoraEvent {
                raw: d.raw.clone(),
                kind: d.kind,
                c: d.c,
                v: d.v,
                pal: d.pal,
                a: cur_t,
                c_end: cur_t + dur,
                e: cur_t + dur,
                p_len,
                next_place: Some(next_place),
                n_place: None,
                devoiced: false,
                is_phrase_start: false,
                is_phrase_end: false,
                is_utt_end: false,
            });
            cur_t += dur;
            continue;
        }

        if d.kind == MoraKind::N {
            let is_pre_vowel_n = homorganic_lab
                && nxt
                    .map(|nx| nx.kind == MoraKind::Cv && nx.c == Consonant::None)
                    .unwrap_or(false);
            let dur = (if opts.flat_timing {
                0.098
            } else if (is_phrase_end && p_len >= 2) || is_pre_vowel_n {
                0.120
            } else {
                0.096
            }) * opts.rate;
            let next_place = nxt.and_then(|nx| {
                if nx.kind == MoraKind::Cv {
                    eff_place(nx.c, nx.v, nx.pal)
                } else {
                    None
                }
            });
            let n_place = match next_place {
                Some(
                    p @ (Place::Lab
                    | Place::Alv
                    | Place::Pal
                    | Place::Vel
                    | Place::VelA
                    | Place::VelF),
                ) => p,
                _ => Place::Uvl,
            };
            events.push(MoraEvent {
                raw: d.raw.clone(),
                kind: d.kind,
                c: d.c,
                v: d.v,
                pal: d.pal,
                a: cur_t,
                c_end: cur_t,
                e: cur_t + dur,
                p_len,
                next_place: None,
                n_place: Some(n_place),
                devoiced: false,
                is_phrase_start,
                is_phrase_end,
                is_utt_end,
            });
            cur_t += dur;
            continue;
        }

        if d.kind == MoraKind::Long {
            let prev_v = events.iter().rev().find_map(|e| e.v).unwrap_or(Vowel::A);
            let dur = (if opts.flat_timing { 0.098 } else { 0.100 }) * opts.rate;
            events.push(MoraEvent {
                raw: d.raw.clone(),
                kind: d.kind,
                c: d.c,
                v: Some(prev_v),
                pal: d.pal,
                a: cur_t,
                c_end: cur_t,
                e: cur_t + dur,
                p_len,
                next_place: None,
                n_place: None,
                devoiced: false,
                is_phrase_start,
                is_phrase_end,
                is_utt_end,
            });
            cur_t += dur;
            continue;
        }

        let cd = (if opts.flat_timing {
            if d.c != Consonant::None { 0.072 } else { 0.0 }
        } else {
            d.c.duration_s()
        }) * opts.rate;
        let mut vd = (if opts.flat_timing { 0.092 } else { vowel_dur(d.v) }) * opts.rate;
        if !opts.flat_timing && is_phrase_start && p_len >= 2 {
            vd *= 0.94;
        }
        if clear_artic && !opts.flat_timing && !is_singing {
            if mora_role[i] == 1 && !is_phrase_end {
                vd *= 1.12;
            } else if mora_role[i] == -1 && !is_phrase_end {
                vd *= 0.93;
            } else if mora_role[i] == 2 {
                vd *= 1.07;
            }
        }
        if is_utt_end {
            vd *= if clear_artic { 1.54 } else { 1.48 };
        } else if is_phrase_end && p_len >= 2 {
            vd *= 1.28;
        } else if is_phrase_end && p_len == 1 {
            vd *= 2.05;
        }

        let next_vl = nxt
            .map(|nx| {
                (nx.kind == MoraKind::Cv && nx.c.is_voiceless())
                    || (nx.kind == MoraKind::Q
                        && nxt2
                            .map(|nx2| nx2.kind == MoraKind::Cv && nx2.c.is_voiceless())
                            .unwrap_or(false))
            })
            .unwrap_or(false);
        let prev_dev = events.last().map(|e| e.devoiced).unwrap_or(false);
        let is_final_su = is_utt_end
            && matches!(d.c, Consonant::S | Consonant::Sh)
            && matches!(d.v, Some(Vowel::U | Vowel::I));
        let devoiced = !is_singing
            && !opts.flat_timing
            && !prev_dev
            && matches!(d.v, Some(Vowel::I | Vowel::U))
            && d.c.is_voiceless()
            && (is_final_su || next_vl);
        if devoiced {
            vd = vd.min(0.044 * opts.rate);
        }

        events.push(MoraEvent {
            raw: d.raw.clone(),
            kind: d.kind,
            c: d.c,
            v: d.v,
            pal: d.pal,
            a: cur_t,
            c_end: cur_t + cd,
            e: cur_t + cd + vd,
            p_len,
            next_place: None,
            n_place: None,
            devoiced,
            is_phrase_start,
            is_phrase_end,
            is_utt_end,
        });
        cur_t += cd + vd;
    }

    let total_t = cur_t + post;
    build_score_from_events_inner(events, total_t, &norm_text, cuts, &starts, auto_breaths, None, opts)
}

#[allow(clippy::too_many_arguments)]
fn build_score_from_events_inner(
    events: Vec<MoraEvent>,
    total_t: f64,
    norm_text: &str,
    cuts: &[usize],
    starts: &[usize],
    auto_breaths: Vec<(f64, f64)>,
    external_f0_200hz: Option<&[f64]>,
    opts: &ScoreOptions,
) -> Score {
    let clear_artic = opts.clear_artic;
    let homorganic_lab = opts.homorganic_lab;
    let manzai_artic = opts.manzai_artic;
    let is_singing = opts.uta_hz.as_ref().map(|u| !u.is_empty()).unwrap_or(false);
    let fpz = FP / 1000.0;
    let n = ((total_t / fpz).ceil() as usize).max(1);

    let epi_len = opts.epi_len.clamp(4, 12);
    let extra_epi = epi_len - 4;
    let m_cur = M + extra_epi;
    let chink_scale = opts.chink_scale;

    // 7 vowel area templates: 0:a, 1:i, 2:u, 3:e, 4:o, 5:u_cor, 6:a_front
    let schwa_area = build_vowel_area(None, opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare);
    let mut varea: [[f64; MAX_M]; 7] = [
        build_vowel_area(Some(Vowel::A), opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare),
        build_vowel_area(Some(Vowel::I), opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare),
        build_vowel_area(Some(Vowel::U), opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare),
        build_vowel_area(Some(Vowel::E), opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare),
        build_vowel_area(Some(Vowel::O), opts.smile, opts.vowel_contrast, epi_len, opts.epi_area, opts.phar_open, opts.epi_flare),
        [0.0; MAX_M],
        [0.0; MAX_M],
    ];
    if homorganic_lab {
        for j in 0..m_cur {
            varea[5][j] = 0.76 * varea[2][j] + 0.24 * varea[3][j]; // u_cor
            varea[6][j] = 0.80 * varea[0][j] + 0.20 * varea[3][j]; // a_front
        }
    }
    let cpost = build_cons_postures(epi_len, opts.epi_area + 0.03, clear_artic || manzai_artic);

    let mut a_tr = vec![[0.0_f64; MAX_M]; n];
    let mut vel_tr = vec![0.0_f64; n];
    let mut vo_tr = vec![0.0_f64; n];
    let mut rd_tr = vec![opts.rd_base; n];
    let mut chink_tr = vec![0.36 * chink_scale; n];
    let mut p_lung_tr = vec![0.0_f64; n];
    let mut fric_tr = vec![0.0_f64; n];
    let mut sib_alv_fric_tr = vec![0.0_f64; n];
    let mut sib_pal_fric_tr = vec![0.0_f64; n];
    let mut broad_fric_tr = vec![0.0_f64; n];
    let mut glot_fric_tr = vec![0.0_f64; n];
    let mut burst_tr = vec![0.0_f64; n];
    let mut lab_pop_tr = vec![0.0_f64; n];
    let mut fric_j_tr = vec![-1_i32; n];
    let mut stop_tr = vec![0.0_f64; n];
    let mut sigh_tr = vec![0.0_f64; n];
    let mut scoop_tr = vec![0.0_f64; n];
    let mut lip_part_tr = vec![0.0_f64; n];
    let mut sib_pal_cav_tr = vec![0.0_f64; n];
    let mut voiced_bool = vec![false; n];

    let n_ev = events.len();
    let mut ev_idx = vec![-1_i32; n];
    let mut next_v_from: Vec<Option<Vowel>> = vec![None; n_ev + 1];
    let mut prev_v_up_to: Vec<Option<Vowel>> = vec![None; n_ev + 1];
    for i in (0..n_ev).rev() {
        next_v_from[i] = events[i].v.or(next_v_from[i + 1]);
    }
    for i in 0..n_ev {
        prev_v_up_to[i + 1] = events[i].v.or(prev_v_up_to[i]);
    }
    let mut next_start_idx = vec![0usize; n];
    {
        let mut ei = 0usize;
        for t in 0..n {
            let sec = (t as f64 + 0.5) * fpz;
            while ei < n_ev && events[ei].e <= sec {
                ei += 1;
            }
            ev_idx[t] = if ei < n_ev && sec >= events[ei].a {
                ei as i32
            } else {
                -1
            };
            next_start_idx[t] = ei;
        }
    }

    if clear_artic {
        // Task-Dynamic Separated 2nd-Order Articulators (Öhman 1966 V-to-V dorsum + nimble apical/labial gestures)
        struct VAnchor {
            v_idx: usize,
            t0: f64,
            t1: f64,
        }
        let mut v_anchors: Vec<VAnchor> = Vec::new();
        for i in 0..n_ev {
            let e = &events[i];
            if e.kind == MoraKind::Pau {
                continue;
            }
            if let Some(ev_v) = e.v {
                let prev_e = if i > 0 { Some(&events[i - 1]) } else { None };
                let after_pause = homorganic_lab && prev_e.map(|p| p.kind == MoraKind::Pau).unwrap_or(false);
                let after_gem_q = homorganic_lab && prev_e.map(|p| p.kind == MoraKind::Q).unwrap_or(false);
                let after_lab_n = homorganic_lab
                    && prev_e
                        .map(|p| p.kind == MoraKind::N && p.n_place == Some(Place::Lab))
                        .unwrap_or(false)
                    && e.c.place() == Some(Place::Lab);
                let after_hiatus_n = homorganic_lab
                    && prev_e.map(|p| p.kind == MoraKind::N).unwrap_or(false)
                    && e.c == Consonant::None;

                let (trans_start, trans_end) = if after_pause {
                    let pe = prev_e.unwrap();
                    let ts = (pe.a + 0.02).max(e.a - 0.110);
                    let te = (ts + 0.036).max(e.a - 0.028);
                    (ts, te)
                } else if after_gem_q {
                    let pe = prev_e.unwrap();
                    let ts = (pe.a + 0.30 * (pe.e - pe.a)).max(0.0);
                    let te = (ts + 0.032).max(if e.c != Consonant::None { e.c_end - 0.006 } else { e.a + 0.024 });
                    (ts, te)
                } else if after_lab_n {
                    let pe = prev_e.unwrap();
                    let ts = (pe.a + 0.52 * (pe.e - pe.a)).max(0.0);
                    let te = (ts + 0.032).max(e.c_end + 0.008);
                    (ts, te)
                } else if after_hiatus_n {
                    ((e.a - 0.020).max(0.0), e.a + 0.018)
                } else if homorganic_lab && matches!(e.c, Consonant::M | Consonant::N) {
                    let ts = (e.a - 0.034).max(0.0);
                    let te = (ts + 0.058).max(e.c_end + 0.028);
                    (ts, te)
                } else {
                    let ts = (e.a - 0.024).max(0.0);
                    let te = (ts + 0.028).max(if e.c != Consonant::None { e.c_end + 0.006 } else { e.a + 0.032 });
                    (ts, te)
                };

                let nxt_e = events.get(i + 1);
                let is_diphthong_ai = homorganic_lab
                    && ev_v == Vowel::A
                    && nxt_e
                        .map(|nx| nx.kind == MoraKind::Cv && nx.c == Consonant::None && matches!(nx.v, Some(Vowel::I | Vowel::E)))
                        .unwrap_or(false);
                let is_coronal_su = homorganic_lab
                    && ev_v == Vowel::U
                    && matches!(e.c, Consonant::S | Consonant::Z | Consonant::Ts);
                let v_idx = if is_diphthong_ai {
                    6
                } else if is_coronal_su {
                    5
                } else {
                    ev_v.index()
                };
                v_anchors.push(VAnchor { v_idx, t0: trans_start, t1: trans_end });
            }
        }

        let mut dorsum_u = vec![vec![0.0_f64; n]; m_cur];
        let mut gest_u = vec![vec![0.0_f64; n]; m_cur];
        let mut gest_w = vec![vec![0.0_f64; n]; m_cur];

        let mut ak = 0usize;
        for t in 0..n {
            let sec = (t as f64 + 0.5) * fpz;
            while ak + 1 < v_anchors.len() && sec >= v_anchors[ak + 1].t0 {
                ak += 1;
            }
            if v_anchors.is_empty() {
                for j in 0..m_cur {
                    dorsum_u[j][t] = varea[0][j];
                }
            } else if ak == 0 && sec < v_anchors[0].t1 {
                let b = &varea[v_anchors[0].v_idx];
                for j in 0..m_cur {
                    dorsum_u[j][t] = b[j];
                }
            } else {
                let cur_a = &v_anchors[ak];
                let prv_idx = if ak > 0 { v_anchors[ak - 1].v_idx } else { cur_a.v_idx };
                if prv_idx != cur_a.v_idx && sec < cur_a.t1 {
                    let u = ((sec - cur_a.t0) / (cur_a.t1 - cur_a.t0).max(0.012)).clamp(0.0, 1.0);
                    let s = 0.5 - 0.5 * (PI * u).cos();
                    let b0 = &varea[prv_idx];
                    let b1 = &varea[cur_a.v_idx];
                    for j in 0..m_cur {
                        dorsum_u[j][t] = b0[j] * (1.0 - s) + b1[j] * s;
                    }
                } else {
                    let b = &varea[cur_a.v_idx];
                    for j in 0..m_cur {
                        dorsum_u[j][t] = b[j];
                    }
                }
            }

            let ei = ev_idx[t];
            let mut c_post_idx: Option<usize> = None;
            let mut c_post_w = 0.0_f64;
            let mut pal_w = 0.0_f64;
            if ei >= 0 {
                let eiu = ei as usize;
                let ev = &events[eiu];
                if homorganic_lab && ev.kind == MoraKind::Q {
                    if let Some(cpi) = ev.next_place.and_then(|p| cpost_idx_for_place(p, homorganic_lab)) {
                        c_post_idx = Some(cpi);
                        let u_q = (sec - ev.a) / (ev.e - ev.a).max(0.01);
                        c_post_w = if u_q < 0.25 {
                            0.55 + 0.31 * (0.5 - 0.5 * (PI * (u_q / 0.25)).cos())
                        } else {
                            0.86
                        };
                    }
                } else if ev.kind == MoraKind::N {
                    if let Some(np) = ev.n_place {
                        if let Some(cpi) = cpost_idx_for_place(np, homorganic_lab) {
                            c_post_idx = Some(cpi);
                            let nxt_e = events.get(eiu + 1);
                            let is_hiatus_uvl = homorganic_lab
                                && np == Place::Uvl
                                && nxt_e.map(|nx| nx.kind == MoraKind::Cv && nx.c == Consonant::None).unwrap_or(false);
                            let hom_stop_or_nas = homorganic_lab
                                && nxt_e
                                    .map(|nx| {
                                        nx.kind == MoraKind::Cv
                                            && ((np == Place::Lab && nx.c.place() == Some(Place::Lab))
                                                || (np == Place::Alv
                                                    && (matches!(nx.c, Consonant::T | Consonant::D)
                                                        || (nx.c == Consonant::N && nx.v != Some(Vowel::I)))))
                                    })
                                    .unwrap_or(false);
                            if is_hiatus_uvl {
                                let u_n = (sec - ev.a) / (ev.e - ev.a).max(0.01);
                                c_post_w = 0.52 * (PI * (0.10 + 0.80 * u_n).min(1.0)).sin();
                            } else {
                                c_post_w = if hom_stop_or_nas { 0.84 } else { 0.68 };
                            }
                        }
                    }
                } else if ev.kind == MoraKind::Cv && ev.c != Consonant::None {
                    let pl = eff_place(ev.c, ev.v, ev.pal);
                    let mn = ev.c.manner();
                    if ev.c == Consonant::Y {
                        c_post_idx = Some(2);
                        if homorganic_lab {
                            let y_peak = 0.52;
                            if sec < ev.c_end {
                                let u_y = (sec - ev.a) / (ev.c_end - ev.a).max(0.008);
                                c_post_w = if ev.is_phrase_start {
                                    y_peak
                                } else {
                                    y_peak * (0.30 + 0.70 * (0.5 - 0.5 * (PI * u_y.min(1.0)).cos()))
                                };
                            } else {
                                let u_rel = (sec - ev.c_end) / 0.056;
                                c_post_w = if u_rel < 1.0 {
                                    y_peak * (0.5 + 0.5 * (PI * u_rel).cos())
                                } else {
                                    0.0
                                };
                            }
                        } else {
                            c_post_w = if sec < ev.c_end {
                                0.88
                            } else {
                                (0.88 * (1.0 - (sec - ev.c_end) / 0.032)).max(0.0)
                            };
                        }
                    } else if ev.c == Consonant::W {
                        c_post_idx = Some(0);
                        c_post_w = if sec < ev.c_end {
                            0.85
                        } else {
                            0.85 * (0.5 + 0.5 * (PI * ((sec - ev.c_end) / 0.048).min(1.0)).cos())
                        };
                    } else if mn == Some(Manner::Tap) {
                        c_post_idx = Some(6);
                        c_post_w = if sec < ev.c_end {
                            0.78
                        } else {
                            (0.72 * (1.0 - (sec - ev.c_end) / 0.022).max(0.0).powf(1.4)).max(0.0)
                        };
                    } else if let Some(pl_val) = pl {
                        if pl_val != Place::Glot {
                            if let Some(cpi) = cpost_idx_for_place(pl_val, homorganic_lab) {
                                c_post_idx = Some(cpi);
                                let is_alv = pl_val == Place::Alv;
                                let is_vel_p = matches!(pl_val, Place::Vel | Place::VelA | Place::VelF);
                                let prv_e = if eiu > 0 { Some(&events[eiu - 1]) } else { None };
                                let from_hom_cluster = homorganic_lab
                                    && prv_e
                                        .map(|pe| {
                                            (pe.kind == MoraKind::N
                                                && pe.n_place == Some(pl_val)
                                                && !(ev.c == Consonant::N && ev.v == Some(Vowel::I)))
                                                || (pe.kind == MoraKind::Q && pe.next_place == Some(pl_val))
                                        })
                                        .unwrap_or(false);
                                let is_smooth_nas = homorganic_lab && mn == Some(Manner::Nas);
                                let is_stop_nas = matches!(mn, Some(Manner::Stop | Manner::Nas));
                                let trans_dur = if is_alv {
                                    if is_smooth_nas { 0.028 } else { 0.022 }
                                } else if is_vel_p {
                                    0.044
                                } else if is_smooth_nas {
                                    0.024
                                } else if is_stop_nas {
                                    0.032
                                } else {
                                    0.026
                                };
                                let peak_w = if is_alv {
                                    if from_hom_cluster {
                                        0.72
                                    } else if is_smooth_nas {
                                        0.46
                                    } else {
                                        0.50
                                    }
                                } else if is_vel_p {
                                    0.84
                                } else if from_hom_cluster {
                                    0.86
                                } else if is_smooth_nas {
                                    0.62
                                } else if is_stop_nas {
                                    0.72
                                } else {
                                    0.60
                                };
                                if sec < ev.c_end {
                                    if !ev.is_phrase_start && !from_hom_cluster {
                                        let entry_u = ((sec - ev.a) / (0.5 * (ev.c_end - ev.a)).max(0.010).min(0.020)).min(1.0);
                                        c_post_w = peak_w * (0.45 + 0.55 * (0.5 - 0.5 * (PI * entry_u).cos()));
                                    } else {
                                        c_post_w = peak_w;
                                    }
                                } else {
                                    let u = (sec - ev.c_end) / trans_dur;
                                    c_post_w = if u < 1.0 {
                                        if is_smooth_nas {
                                            peak_w * (0.5 + 0.5 * (PI * u).cos())
                                        } else {
                                            peak_w * (1.0 - u).powf(1.4)
                                        }
                                    } else {
                                        0.0
                                    };
                                }
                            }
                        }
                    }
                    if ev.pal {
                        let already_pal = pl == Some(Place::Pal);
                        let is_back = matches!(ev.v, Some(Vowel::U | Vowel::O));
                        if sec < ev.c_end {
                            pal_w = if ev.c == Consonant::R {
                                0.26
                            } else if already_pal && is_back {
                                0.62
                            } else {
                                0.82
                            };
                        } else {
                            let p_dur = if already_pal {
                                if is_back { 0.024 } else { 0.042 }
                            } else {
                                0.030
                            };
                            let p_peak = if already_pal {
                                if is_back { 0.48 } else { 0.84 }
                            } else {
                                0.78
                            };
                            let u = (sec - ev.c_end) / p_dur;
                            pal_w = if u < 1.0 {
                                p_peak * (1.0 - u).powf(1.3)
                            } else {
                                0.0
                            };
                        }
                    }
                }
            }

            let cp = c_post_idx.map(|idx| &cpost[idx]);
            let is_pure_lab = c_post_idx == Some(0) && !(ei >= 0 && events[ei as usize].c == Consonant::W);
            let is_apical_only = matches!(c_post_idx, Some(1) | Some(6));
            let v_i = &varea[Vowel::I.index()];
            for j in 0..m_cur {
                let mut w = 0.0_f64;
                let mut tgt = dorsum_u[j][t];
                if let Some(cp_arr) = cp {
                    if c_post_w > 0.001 {
                        let spat = if is_pure_lab {
                            ((j as f64 - (24.0 + extra_epi as f64)) / 3.5).clamp(0.0, 1.0)
                        } else if is_apical_only {
                            ((j as f64 - (17.5 + extra_epi as f64)) / 5.0).clamp(0.12, 1.0)
                        } else {
                            1.0
                        };
                        w = c_post_w * spat;
                        tgt = cp_arr[j];
                    }
                }
                if pal_w > 0.001 {
                    let pw = pal_w * (1.0 - (j as f64 - (20.0 + extra_epi as f64)).abs() / 7.5).clamp(0.0, 1.0);
                    tgt = if w > 0.001 {
                        tgt * (1.0 - pw) + v_i[j] * pw
                    } else {
                        v_i[j]
                    };
                    w = (w + pw * (1.0 - w)).min(1.0);
                }
                gest_w[j][t] = w;
                gest_u[j][t] = tgt;
            }
        }

        let e_sw = opts.epi_sway;
        for j in 0..m_cur {
            let j_ref = j.saturating_sub(extra_epi);
            let tau_dorsum = if j_ref <= 18 {
                0.024
            } else if j_ref <= 24 {
                0.019
            } else {
                0.014
            };
            let tau_gest = if j_ref <= 18 {
                0.016
            } else if j_ref <= 24 {
                0.012
            } else {
                0.0095
            };
            let sm_dors = crit_damp2(&dorsum_u[j], fpz, tau_dorsum, tau_dorsum * 1.35);
            let sm_w = crit_damp2(&gest_w[j], fpz, tau_gest, tau_gest * 1.25);
            let sm_gest = crit_damp2(&gest_u[j], fpz, tau_gest, tau_gest * 1.25);
            let sway_amp = if j <= epi_len { e_sw } else { 0.026 };
            let sway_freq = 2.0 * PI * (0.65 + 0.032 * (j_ref as f64));
            let sway_ph = (j_ref as f64) * 0.72;
            for t in 0..n {
                let w = sm_w[t].clamp(0.0, 1.0);
                let combined = sm_dors[t] * (1.0 - w) + sm_gest[t] * w;
                let sec = (t as f64) * fpz;
                let sway = 1.0 + sway_amp * (sway_freq * sec + sway_ph).sin();
                a_tr[t][j] = (combined * sway).max(0.20);
            }
        }
    } else {
        let mut raw_a = vec![vec![0.0_f64; n]; m_cur];
        for t in 0..n {
            let sec = (t as f64 + 0.5) * fpz;
            let ei = ev_idx[t];
            let v;
            let mut c_post_idx: Option<usize> = None;
            let mut c_post_w = 0.0_f64;
            let mut pal_w = 0.0_f64;

            if ei >= 0 {
                let eiu = ei as usize;
                let ev = &events[eiu];
                if let Some(ev_v) = ev.v {
                    v = ev_v;
                } else if ev.kind == MoraKind::Q || ev.kind == MoraKind::N {
                    let nxt_v = events.get(eiu + 1).and_then(|e| e.v);
                    let prv_v = if eiu > 0 { events[eiu - 1].v } else { None };
                    v = nxt_v.or(prv_v).unwrap_or(Vowel::A);
                    if ev.kind == MoraKind::N {
                        if let Some(np) = ev.n_place.and_then(|p| p.cpost_index()) {
                            c_post_idx = Some(np);
                            c_post_w = 0.72;
                        }
                    }
                } else {
                    v = next_v_from[eiu + 1].or(prev_v_up_to[eiu]).unwrap_or(Vowel::A);
                }

                if ev.kind == MoraKind::Cv && ev.c != Consonant::None {
                    let pl = eff_place(ev.c, ev.v, ev.pal);
                    let mn = ev.c.manner();
                    if ev.c == Consonant::Y {
                        c_post_idx = Some(2);
                        c_post_w = if sec < ev.c_end {
                            0.90
                        } else {
                            (0.90 * (1.0 - (sec - ev.c_end) / 0.034)).max(0.0)
                        };
                    } else if ev.c == Consonant::W {
                        c_post_idx = Some(0);
                        c_post_w = if sec < ev.c_end {
                            1.0
                        } else {
                            (1.0 - (sec - ev.c_end) / 0.042).max(0.0)
                        };
                    } else if mn == Some(Manner::Tap) {
                        c_post_idx = Some(6);
                        c_post_w = if sec < ev.c_end {
                            0.85
                        } else {
                            (0.78 * (1.0 - (sec - ev.c_end) / 0.032).max(0.0).powf(1.3)).max(0.0)
                        };
                    } else if let Some(pl_val) = pl {
                        if pl_val != Place::Glot {
                            if let Some(cpi) = pl_val.cpost_index() {
                                c_post_idx = Some(cpi);
                                let is_alv = pl_val == Place::Alv;
                                let is_stop_nas = matches!(mn, Some(Manner::Stop | Manner::Nas));
                                let trans_dur = if is_alv {
                                    0.026
                                } else if is_stop_nas {
                                    0.036
                                } else {
                                    0.028
                                };
                                let peak_w = if is_alv {
                                    0.55
                                } else if is_stop_nas {
                                    0.76
                                } else {
                                    0.62
                                };
                                if sec < ev.c_end {
                                    c_post_w = peak_w;
                                } else {
                                    let u = (sec - ev.c_end) / trans_dur;
                                    c_post_w = if u < 1.0 {
                                        peak_w * (1.0 - u).powf(1.35)
                                    } else {
                                        0.0
                                    };
                                }
                            }
                        }
                    }
                    if ev.pal {
                        let already_pal = pl == Some(Place::Pal);
                        let is_back = matches!(ev.v, Some(Vowel::U | Vowel::O));
                        if sec < ev.c_end {
                            pal_w = if ev.c == Consonant::R {
                                0.28
                            } else if already_pal && is_back {
                                0.65
                            } else {
                                0.86
                            };
                        } else {
                            let p_dur = if already_pal {
                                if is_back { 0.026 } else { 0.048 }
                            } else {
                                0.034
                            };
                            let p_peak = if already_pal {
                                if is_back { 0.50 } else { 0.88 }
                            } else {
                                0.82
                            };
                            let u = (sec - ev.c_end) / p_dur;
                            pal_w = if u < 1.0 {
                                p_peak * (1.0 - u).powf(1.25)
                            } else {
                                0.0
                            };
                        }
                    }
                }
            } else {
                let ni = next_start_idx[t];
                v = next_v_from[ni].or(prev_v_up_to[ni]).unwrap_or(Vowel::A);
            }
            let use_schwa = manzai_artic
                && ev_idx[t] < 0
                && events.get(next_start_idx[t]).is_some_and(|ne| {
                    ne.is_phrase_start && ne.c == Consonant::None && (ne.a - sec) > 0.008
                });
            let base = if use_schwa { &schwa_area } else { &varea[v.index()] };
            let cp = c_post_idx.map(|idx| &cpost[idx]);
            let v_i = &varea[Vowel::I.index()];
            for j in 0..m_cur {
                let mut val = base[j];
                if let Some(cp_arr) = cp {
                    if c_post_w > 0.001 {
                        val = val * (1.0 - c_post_w) + cp_arr[j] * c_post_w;
                    }
                }
                if pal_w > 0.001 {
                    val = val * (1.0 - pal_w) + v_i[j] * pal_w;
                }
                raw_a[j][t] = val;
            }
        }

        let e_sw = opts.epi_sway;
        for j in 0..m_cur {
            let glide_ms = if manzai_artic { (16.0 * (opts.rate * 1.05).min(1.0)).max(9.0) } else { 18.0 };
            let sm = smooth1(&raw_a[j], glide_ms);
            let j_ref = j.saturating_sub(extra_epi);
            let sway_amp = if j <= epi_len { e_sw } else { 0.030 };
            let sway_freq = 2.0 * PI * (0.65 + 0.032 * (j_ref as f64));
            let sway_ph = (j_ref as f64) * 0.72;
            for t in 0..n {
                let sec = (t as f64) * fpz;
                let sway = 1.0 + sway_amp * (sway_freq * sec + sway_ph).sin();
                a_tr[t][j] = (sm[t] * sway).max(0.20);
            }
        }
    }

    let mut cons_amt = vec![vec![0.0_f64; n]; 7];
    let mut cons_min_a = vec![vec![2.0_f64; n]; 7];

    let mut v_lung = opts.initial_lung;
    let mut lung_tr = vec![v_lung; n];

    for t in 0..n {
        let sec = (t as f64 + 0.5) * fpz;
        let ei = ev_idx[t];
        if ei < 0 || events[ei as usize].kind == MoraKind::Pau {
            vo_tr[t] = 0.0;
            rd_tr[t] = opts.rd_tail;
            let is_interior_pau = clear_artic
                && ei > 0
                && (ei as usize) + 1 < n_ev
                && events[ei as usize].kind == MoraKind::Pau
                && (events[ei as usize].e - events[ei as usize].a) >= 0.135;
            if is_interior_pau {
                let ev = &events[ei as usize];
                let p_dur = ev.e - ev.a;
                let u_p = (sec - ev.a) / p_dur;
                if (0.22..=0.85).contains(&u_p) {
                    let u_in = (u_p - 0.22) / 0.63;
                    let b_bell = (PI * u_in).sin().powf(1.45);
                    v_lung = (v_lung + (0.60 * fpz) / (0.63 * p_dur).max(0.08)).min(0.95);
                    p_lung_tr[t] = 0.17 * b_bell;
                    chink_tr[t] = (0.50 + 0.34 * b_bell) * chink_scale;
                    glot_fric_tr[t] = 0.105 * b_bell;
                    broad_fric_tr[t] = 0.020 * b_bell;
                    vel_tr[t] = 0.34 * b_bell;
                    lip_part_tr[t] = 0.50 * b_bell;
                    fric_j_tr[t] = VEL_J as i32;
                } else {
                    p_lung_tr[t] = 0.02;
                }
            } else {
                p_lung_tr[t] = 0.02;
            }
            lung_tr[t] = v_lung;
            continue;
        }
        let eiu = ei as usize;
        let ev = &events[eiu];

        p_lung_tr[t] = 0.95 + 0.05 * (2.0 * PI * 0.9 * sec).sin();

        if ev.kind == MoraKind::Q {
            vo_tr[t] = 0.0;
            stop_tr[t] = 1.0;
            if let Some(pl) = ev.next_place {
                if let Some(li) = pl.cons_loc_index() {
                    cons_amt[li][t] = 1.0;
                    cons_min_a[li][t] = 0.010;
                    fric_j_tr[t] = CONS_LOC[li].inj;
                    if pl != Place::Lab {
                        lip_part_tr[t] = 1.0;
                    }
                } else {
                    fric_j_tr[t] = 2;
                }
            } else {
                fric_j_tr[t] = 2;
            }
            continue;
        }

        if ev.kind == MoraKind::N {
            let u_n = (sec - ev.a) / (ev.e - ev.a).max(0.01);
            let bell_n = (PI * (0.12 + 0.78 * u_n).min(1.0)).sin();
            let npl = ev.n_place.unwrap_or(Place::Uvl);
            let nxt_ev = events.get(eiu + 1);
            let nxt_pl = nxt_ev
                .filter(|nx| nx.kind == MoraKind::Cv && nx.c != Consonant::None)
                .and_then(|nx| eff_place(nx.c, nx.v, nx.pal));
            let nxt_mn = nxt_ev
                .filter(|nx| nx.kind == MoraKind::Cv && nx.c != Consonant::None)
                .and_then(|nx| nx.c.manner());
            let hom_hold = homorganic_lab
                && nxt_ev
                    .map(|nx| {
                        nx.kind == MoraKind::Cv
                            && ((npl == Place::Lab
                                && nxt_pl == Some(Place::Lab)
                                && matches!(nxt_mn, Some(Manner::Stop | Manner::Nas)))
                                || (npl == Place::Alv
                                    && nxt_pl == Some(Place::Alv)
                                    && (nxt_mn == Some(Manner::Stop)
                                        || (nx.c == Consonant::N && nx.v != Some(Vowel::I)))))
                    })
                    .unwrap_or(false);
            let pre_hiatus_v = homorganic_lab
                && npl == Place::Uvl
                && nxt_ev
                    .map(|nx| nx.kind == MoraKind::Cv && nx.c == Consonant::None)
                    .unwrap_or(false);
            let pre_oral_stop = homorganic_lab
                && nxt_ev.map(|nx| nx.kind == MoraKind::Cv).unwrap_or(false)
                && nxt_mn == Some(Manner::Stop);

            if pre_hiatus_v {
                let hiatus_dip = if u_n > 0.74 {
                    0.18 + 0.82 * (0.5 + 0.5 * (PI * ((u_n - 0.74) / 0.26)).cos())
                } else {
                    1.0
                };
                vo_tr[t] = 0.86 * hiatus_dip;
                voiced_bool[t] = u_n <= 0.88;
                let vel_close = if u_n > 0.64 {
                    0.5 + 0.5 * (PI * ((u_n - 0.64) / 0.36).min(1.0)).cos()
                } else {
                    1.0
                };
                vel_tr[t] = (0.95 + 0.65 * (PI * (u_n * 1.15).min(1.0)).sin()) * vel_close;
                let uvl_li = Place::Uvl.cons_loc_index().unwrap();
                cons_amt[uvl_li][t] = 0.55 * (PI * (0.12 + 0.80 * u_n).min(1.0)).sin() * vel_close;
                cons_min_a[uvl_li][t] = 0.38;
                rd_tr[t] = opts.rd_base + 0.28 + 0.35 * (1.0 - hiatus_dip);
                p_lung_tr[t] *= 0.76 * (0.55 + 0.45 * hiatus_dip);
                continue;
            }

            let next_is_nas = manzai_artic
                && nxt_ev.is_some_and(|nx| matches!(nx.c, Consonant::N | Consonant::M));
            let n_dip = if next_is_nas && u_n > 0.78 {
                0.45 + 0.55 * (1.0 - (u_n - 0.78) / 0.22)
            } else {
                1.0
            };
            vo_tr[t] = (if manzai_artic { 0.92 } else if clear_artic { 0.86 } else { 0.84 }) * n_dip;
            if manzai_artic {
                p_lung_tr[t] *= 1.18;
            }
            voiced_bool[t] = true;
            if pre_oral_stop && u_n > 0.70 {
                let v_close = 0.5 + 0.5 * (PI * ((u_n - 0.70) / 0.30).min(1.0)).cos();
                vel_tr[t] = (0.85 + 0.70 * bell_n) * v_close;
            } else {
                vel_tr[t] = if clear_artic { 0.85 + 0.70 * bell_n } else { 1.85 };
            }
            if let Some(li) = npl.cons_loc_index() {
                if hom_hold {
                    let seal_in = if u_n < 0.28 {
                        0.5 - 0.5 * (PI * (u_n / 0.28)).cos()
                    } else {
                        1.0
                    };
                    cons_amt[li][t] = 0.64 + 0.36 * seal_in;
                    cons_min_a[li][t] = if npl == Place::Alv { 0.012 } else { 0.018 };
                } else {
                    cons_amt[li][t] = if clear_artic { 0.62 + 0.38 * bell_n } else { 1.0 };
                    cons_min_a[li][t] = if clear_artic { 0.016 } else { 0.010 };
                }
            }
            if npl == Place::Alv {
                lip_part_tr[t] = 0.8;
            }
            rd_tr[t] = opts.rd_base + if clear_artic { 0.20 } else { 0.14 };
            p_lung_tr[t] *= if clear_artic { 0.76 } else { 1.14 };
            continue;
        }

        let in_cons = sec < ev.c_end;
        let pl = eff_place(ev.c, ev.v, ev.pal);
        let mn = ev.c.manner();
        let is_alv_sib = ev.c.is_alv_sib();
        let is_pal_sib = ev.c.is_pal_sib();

        if in_cons && pl.is_some() {
            let pl_val = pl.unwrap();
            let u = (sec - ev.a) / (ev.c_end - ev.a).max(0.005);
            if is_pal_sib {
                sib_pal_cav_tr[t] = 1.0;
            }
            let is_rounded_vel = clear_artic
                && pl_val == Place::Vel
                && matches!(ev.v, Some(Vowel::O | Vowel::U));
            if pl_val != Place::Lab && pl_val != Place::Glot && !is_rounded_vel {
                lip_part_tr[t] = 1.0;
            }

            if pl_val == Place::Glot {
                vo_tr[t] = if manzai_artic {
                    if u > 0.68 { 0.45 * (u - 0.68) / 0.32 } else { 0.0 }
                } else if u > 0.78 {
                    (u - 0.78) / 0.22
                } else {
                    0.0
                };
                rd_tr[t] = 2.35;
                let hf = (if manzai_artic { 1.14 } else { 0.90 })
                    * (PI * u.min(1.0)).sin().powf(if manzai_artic { 1.30 } else { 1.55 });
                fric_tr[t] = hf;
                glot_fric_tr[t] = hf;
                if manzai_artic {
                    broad_fric_tr[t] = 0.24 * hf;
                }
                fric_j_tr[t] = 2;
            } else if ev.c == Consonant::H && pl_val == Place::Pal {
                vo_tr[t] = if u > 0.72 {
                    ((u - 0.72) / 0.28).powf(1.35)
                } else {
                    0.0
                };
                let pal_li = Place::Pal.cons_loc_index().unwrap();
                cons_amt[pal_li][t] = (if manzai_artic { 0.24 } else { 0.36 }) * (PI * u.min(1.0)).sin();
                cons_min_a[pal_li][t] = if manzai_artic { 0.62 } else { 0.50 };
                let hf = (if manzai_artic { 0.74 } else { 0.56 })
                    * (PI * u.min(1.0)).sin().powf(if manzai_artic { 1.45 } else { 1.85 });
                fric_tr[t] = hf;
                sib_pal_fric_tr[t] = hf * if manzai_artic { 0.32 } else { 0.45 };
                glot_fric_tr[t] = hf * if manzai_artic { 0.72 } else { 0.65 };
                sib_pal_cav_tr[t] = if manzai_artic { 0.35 } else { 0.45 };
                fric_j_tr[t] = CONS_LOC[pal_li].inj;
            } else if mn == Some(Manner::Stop) {
                let li = pl_val.cons_loc_index().unwrap();
                let is_vl = ev.c.is_voiceless();
                let is_vel = matches!(pl_val, Place::Vel | Place::VelA | Place::VelF);
                let hold_end = if is_vl {
                    if is_vel { 0.50 } else { 0.56 }
                } else if clear_artic && is_vel {
                    0.52
                } else {
                    0.60
                };
                let prev_stop_ev = if eiu > 0 { Some(&events[eiu - 1]) } else { None };
                let after_gem_q = homorganic_lab && prev_stop_ev.map(|p| p.kind == MoraKind::Q).unwrap_or(false);
                let after_hom_stop = homorganic_lab
                    && prev_stop_ev
                        .map(|p| {
                            (p.kind == MoraKind::N && p.n_place == Some(pl_val))
                                || (p.kind == MoraKind::Q && p.next_place == Some(pl_val))
                        })
                        .unwrap_or(false);
                if u < hold_end {
                    let close_ramp = if clear_artic && !ev.is_phrase_start && !after_hom_stop {
                        0.5 - 0.5 * (PI * (u / 0.28).min(1.0)).cos()
                    } else {
                        1.0
                    };
                    vo_tr[t] = if is_vl {
                        if clear_artic && !ev.is_phrase_start && !after_gem_q && u < 0.16 {
                            0.38 * (1.0 - u / 0.16)
                        } else {
                            0.0
                        }
                    } else if clear_artic {
                        0.52 - 0.18 * close_ramp
                    } else if manzai_artic {
                        0.72
                    } else {
                        0.32
                    };
                    if !is_vl {
                        voiced_bool[t] = true;
                        p_lung_tr[t] *= if clear_artic { 0.86 } else { 0.80 };
                    }
                    cons_amt[li][t] = if clear_artic { 0.55 + 0.45 * close_ramp } else { 1.0 };
                    cons_min_a[li][t] = if clear_artic {
                        if is_vl {
                            0.005 + 0.04 * (1.0 - close_ramp)
                        } else {
                            0.012
                        }
                    } else if manzai_artic {
                        if is_vl { 0.003 } else if is_vel { 0.028 } else { 0.012 }
                    } else {
                        0.005
                    };
                    stop_tr[t] = if clear_artic {
                        if is_vl {
                            if after_hom_stop || u > 0.18 { 1.0 } else { u / 0.18 }
                        } else if after_hom_stop {
                            0.94
                        } else if u > 0.20 && u < hold_end - 0.06 {
                            0.92
                        } else {
                            0.45 * close_ramp
                        }
                    } else {
                        1.0
                    };
                    fric_j_tr[t] = CONS_LOC[li].inj;
                } else {
                    let rel = (u - hold_end) / (1.0 - hold_end);
                    let vl_start = if manzai_artic {
                        0.96
                    } else if is_vel {
                        if clear_artic { 0.75 } else { 0.70 }
                    } else {
                        0.65
                    };
                    let vd_wait = if clear_artic && is_vel { 0.26 } else { 0.15 };
                    vo_tr[t] = if is_vl {
                        if rel > vl_start {
                            (rel - vl_start) / (1.0 - vl_start)
                        } else {
                            0.0
                        }
                    } else if rel < vd_wait {
                        0.34
                    } else {
                        0.34 + 0.66 * ((rel - vd_wait) / (1.0 - vd_wait)).min(1.0)
                    };
                    if !is_vl || rel > vl_start {
                        voiced_bool[t] = true;
                    }
                    let rel_rate = if clear_artic {
                        if is_vel { 1.12 } else { 1.10 }
                    } else {
                        1.85
                    };
                    cons_amt[li][t] = (1.0 - rel_rate * rel).max(0.0);
                    cons_min_a[li][t] = if clear_artic {
                        if is_vel {
                            0.10 + 0.46 * rel
                        } else {
                            0.12 + 0.48 * rel
                        }
                    } else {
                        0.18 + 0.68 * rel
                    };
                    let b_env = (PI * (rel * if clear_artic && is_vel { 1.02 } else { 1.18 }).min(1.0)).sin();
                    if pl_val == Place::Lab {
                        lip_part_tr[t] = if manzai_artic { 0.0 } else { (rel * 1.18).min(0.70) };
                        lab_pop_tr[t] = (if clear_artic {
                            if is_vl {
                                if after_gem_q { 0.44 } else { 0.32 }
                            } else {
                                0.24
                            }
                        } else if manzai_artic {
                            if is_vl {
                                if eiu > 0 && events[eiu - 1].kind == MoraKind::Q { 0.88 } else { 0.82 }
                            } else {
                                0.50
                            }
                        } else {
                            0.44
                        }) * b_env;
                        if is_vl && rel < vl_start {
                            glot_fric_tr[t] = 0.38 * b_env;
                        }
                    } else {
                        let b_amp = if is_vl {
                            if pl_val == Place::Alv {
                                if clear_artic { 0.20 } else { 0.96 }
                            } else if clear_artic {
                                0.19
                            } else if manzai_artic {
                                0.92
                            } else {
                                0.70
                            }
                        } else if pl_val == Place::Alv {
                            if clear_artic { 0.32 } else if manzai_artic { 0.44 } else { 0.86 }
                        } else if clear_artic {
                            0.30
                        } else if manzai_artic {
                            0.32
                        } else {
                            0.56
                        };
                        burst_tr[t] = b_amp * if clear_artic { b_env.powf(1.35) } else { b_env };
                        if clear_artic && is_vl {
                            let vot_jet = (if pl_val == Place::Alv { 0.30 } else { 0.27 })
                                * (PI * rel.powf(0.68)).sin();
                            broad_fric_tr[t] = broad_fric_tr[t].max(vot_jet);
                            glot_fric_tr[t] = glot_fric_tr[t].max(0.45 * (1.0 - 0.40 * rel));
                        }
                    }
                    fric_j_tr[t] = CONS_LOC[li].inj;
                }
            } else if mn == Some(Manner::Affr) {
                let li = pl_val.cons_loc_index().unwrap();
                vo_tr[t] = 0.0;
                let hold_affr = if clear_artic || manzai_artic {
                    if is_alv_sib {
                        0.44
                    } else if ev.v == Some(Vowel::I) {
                        0.28
                    } else {
                        0.35
                    }
                } else {
                    0.14
                };
                if u < hold_affr {
                    cons_amt[li][t] = 1.0;
                    cons_min_a[li][t] = if clear_artic || manzai_artic { 0.004 } else { 0.010 };
                    stop_tr[t] = if clear_artic || manzai_artic { 1.0 } else { 0.85 };
                    if !(clear_artic || manzai_artic) {
                        let toe = 0.26 * (u / 0.14).powf(1.4);
                        fric_tr[t] = toe;
                        if is_alv_sib {
                            sib_alv_fric_tr[t] = toe;
                        } else {
                            sib_pal_fric_tr[t] = toe;
                        }
                    }
                } else {
                    let fr = (u - hold_affr) / (1.0 - hold_affr);
                    cons_amt[li][t] = 0.94 - 0.16 * fr;
                    cons_min_a[li][t] = 0.08 + 0.05 * fr;
                    if clear_artic || manzai_artic {
                        if fr < 0.24 {
                            burst_tr[t] = (if is_alv_sib { 0.76 } else { 0.46 })
                                * (PI * (fr / 0.24)).sin();
                        }
                        let af = (if is_alv_sib { 1.18 } else { 1.08 })
                            * (PI * fr.min(1.0).powf(if is_alv_sib { 0.46 } else { 0.58 }))
                                .sin()
                                .powf(1.25);
                        fric_tr[t] = af;
                        if is_alv_sib {
                            sib_alv_fric_tr[t] = af;
                        } else {
                            sib_pal_fric_tr[t] = af;
                        }
                    } else {
                        let af = 0.26 * (1.0 - fr * 2.5).max(0.0)
                            + 0.96 * (PI * fr.min(1.0)).sin().powf(1.75);
                        fric_tr[t] = af;
                        if is_alv_sib {
                            sib_alv_fric_tr[t] = af;
                        } else {
                            sib_pal_fric_tr[t] = af;
                        }
                    }
                }
                fric_j_tr[t] = CONS_LOC[li].inj;
            } else if mn == Some(Manner::Fric) {
                let li = pl_val.cons_loc_index().unwrap();
                let is_vl = ev.c.is_voiceless();
                let prev_ev = if eiu > 0 { Some(&events[eiu - 1]) } else { None };
                let after_pau_or_n = prev_ev
                    .map(|p| p.kind == MoraKind::Pau || p.kind == MoraKind::N)
                    .unwrap_or(true);
                let after_pau_n_q = prev_ev
                    .map(|p| matches!(p.kind, MoraKind::Pau | MoraKind::N | MoraKind::Q))
                    .unwrap_or(true);
                let is_dzu = clear_artic && (ev.raw.starts_with('ヅ') || ev.raw.starts_with('ヂ'));
                let is_affr_start = !is_vl
                    && if clear_artic {
                        is_dzu || after_pau_n_q
                    } else {
                        after_pau_or_n
                    };
                let affr_cut = if clear_artic {
                    if ev.c == Consonant::J || is_dzu {
                        if after_pau_or_n { 0.34 } else { 0.25 }
                    } else {
                        0.24
                    }
                } else if ev.c == Consonant::J {
                    0.22
                } else {
                    0.14
                };
                if is_affr_start && u < affr_cut {
                    vo_tr[t] = 0.34;
                    p_lung_tr[t] *= 0.80;
                    voiced_bool[t] = true;
                    cons_amt[li][t] = 1.0;
                    cons_min_a[li][t] = 0.008;
                    stop_tr[t] = if clear_artic { 1.0 } else { 0.90 };
                    fric_j_tr[t] = CONS_LOC[li].inj;
                } else {
                    let fu = if is_affr_start {
                        (u - affr_cut) / (1.0 - affr_cut)
                    } else {
                        u
                    };
                    let fric_arch = (PI * (0.10 + 0.82 * fu).min(1.0)).sin();
                    vo_tr[t] = if is_vl {
                        if ev.c == Consonant::F && manzai_artic && u > 0.78 {
                            0.28 * (u - 0.78) / 0.22
                        } else if clear_artic && !manzai_artic && !ev.is_phrase_start && u < 0.18 {
                            0.40 * (1.0 - u / 0.18)
                        } else {
                            0.0
                        }
                    } else if manzai_artic {
                        0.58 - 0.08 * fric_arch
                    } else if clear_artic {
                        0.54 - 0.18 * fric_arch
                    } else {
                        0.33
                    };
                    if !is_vl {
                        voiced_bool[t] = true;
                    }
                    if clear_artic && is_affr_start && fu < 0.24 {
                        burst_tr[t] = 0.32 * (PI * (fu / 0.24)).sin();
                    }
                    let env_f = if is_vl {
                        (PI * fu.min(1.0)).sin().powf(1.75)
                    } else {
                        let fu_s = fu.min(1.0).powf(if clear_artic && is_affr_start { 0.65 } else { 1.0 });
                        (PI * fu_s).sin().powf(1.40)
                    };
                    let s_rel = if homorganic_lab && is_vl && is_alv_sib && u > 0.78 {
                        0.45 + 0.55 * (0.5 + 0.5 * (PI * ((u - 0.78) / 0.22)).cos())
                    } else {
                        1.0
                    };
                    cons_amt[li][t] = if clear_artic {
                        if is_vl {
                            (0.48 + 0.48 * fric_arch) * s_rel
                        } else {
                            0.50 + 0.42 * fric_arch
                        }
                    } else {
                        0.96
                    };
                    cons_min_a[li][t] = if ev.c == Consonant::F {
                        if manzai_artic { 0.22 } else { 0.16 }
                    } else if manzai_artic {
                        if is_vl { 0.095 } else { 0.080 }
                    } else if clear_artic && !is_vl {
                        0.085
                    } else {
                        0.08
                    };
                    let fv = (if is_vl {
                        if ev.c == Consonant::F { if manzai_artic { 0.80 } else { 0.70 } } else { 1.00 }
                    } else if manzai_artic {
                        0.96
                    } else {
                        1.24
                    }) * env_f;
                    fric_tr[t] = fv;
                    if ev.c == Consonant::F {
                        lip_part_tr[t] = if manzai_artic { 0.0 } else { 0.45 };
                        lab_pop_tr[t] = if manzai_artic { 0.0 } else { 0.18 * env_f };
                        broad_fric_tr[t] = fv;
                        if manzai_artic {
                            glot_fric_tr[t] = 0.48 * env_f;
                        }
                    } else if is_alv_sib {
                        sib_alv_fric_tr[t] = fv;
                    } else if is_pal_sib {
                        sib_pal_fric_tr[t] = fv;
                    } else {
                        broad_fric_tr[t] = fv;
                    }
                    fric_j_tr[t] = CONS_LOC[li].inj;
                }
            } else if mn == Some(Manner::Nas) {
                let li = pl_val.cons_loc_index().unwrap();
                let prev_nas_ev = if eiu > 0 { Some(&events[eiu - 1]) } else { None };
                let after_hom_n_nas = homorganic_lab
                    && prev_nas_ev
                        .map(|p| {
                            p.kind == MoraKind::N
                                && p.n_place == Some(pl_val)
                                && !(ev.c == Consonant::N && ev.v == Some(Vowel::I))
                        })
                        .unwrap_or(false);
                let soft = if ev.is_phrase_start {
                    if manzai_artic {
                        0.86 + 0.14 * ((sec - ev.a) / 0.012).min(1.0)
                    } else if clear_artic {
                        0.28 + 0.72 * ((sec - ev.a) / 0.045).min(1.0)
                    } else {
                        0.35 + 0.65 * ((sec - ev.a) / 0.024).min(1.0)
                    }
                } else {
                    1.0
                };
                let bell = (PI * (0.10 + 0.82 * u).min(1.0)).sin();
                vo_tr[t] = (if manzai_artic { 0.94 } else if clear_artic { 0.86 } else { 0.84 }) * soft;
                voiced_bool[t] = true;
                if homorganic_lab {
                    if after_hom_n_nas {
                        let vel_rel = if u > 0.64 {
                            0.5 + 0.5 * (PI * ((u - 0.64) / 0.36).min(1.0)).cos()
                        } else {
                            1.0
                        };
                        vel_tr[t] = (0.85 + 0.65 * bell) * vel_rel;
                    } else {
                        let v_arch = (PI * u.clamp(0.0, 1.0).powf(0.85)).sin();
                        vel_tr[t] = (if ev.is_phrase_start {
                            0.82
                        } else if pl_val == Place::Alv {
                            0.64
                        } else {
                            0.68
                        }) * v_arch;
                    }
                    if pl_val == Place::Lab {
                        let entry = if after_hom_n_nas {
                            1.0
                        } else if u < 0.32 {
                            0.56 + 0.38 * (0.5 - 0.5 * (PI * (u / 0.32)).cos())
                        } else {
                            0.94
                        };
                        let rel_out = if after_hom_n_nas {
                            if u > 0.76 {
                                0.30 + 0.70 * (0.5 + 0.5 * (PI * ((u - 0.76) / 0.24)).cos())
                            } else {
                                1.0
                            }
                        } else if u > 0.62 {
                            0.48 + 0.52 * (0.5 + 0.5 * (PI * ((u - 0.62) / 0.38)).cos())
                        } else {
                            1.0
                        };
                        cons_amt[li][t] = entry * rel_out;
                        cons_min_a[li][t] = if after_hom_n_nas {
                            0.018
                        } else if u > 0.62 {
                            0.032 + 0.16 * ((u - 0.62) / 0.38)
                        } else {
                            0.032
                        };
                        if after_hom_n_nas && u > 0.80 {
                            let pop_u = (u - 0.80) / 0.20;
                            lab_pop_tr[t] = lab_pop_tr[t].max(0.08 * (PI * pop_u).sin());
                        }
                    } else if after_hom_n_nas {
                        let rel_n = if u > 0.76 {
                            0.36 + 0.64 * (0.5 + 0.5 * (PI * ((u - 0.76) / 0.24)).cos())
                        } else {
                            1.0
                        };
                        cons_amt[li][t] = rel_n;
                        cons_min_a[li][t] = 0.018;
                        lip_part_tr[t] = 0.75;
                    } else {
                        let is_post_n = prev_nas_ev.map(|p| p.kind == MoraKind::N).unwrap_or(false);
                        let base_n = if is_post_n { 0.58 + 0.42 * bell } else { 0.54 + 0.34 * bell };
                        let rel_single_n = if !is_post_n && u > 0.60 {
                            0.48 + 0.52 * (0.5 + 0.5 * (PI * ((u - 0.60) / 0.40)).cos())
                        } else {
                            1.0
                        };
                        cons_amt[li][t] = base_n * rel_single_n;
                        cons_min_a[li][t] = if is_post_n {
                            0.046
                        } else if u > 0.60 {
                            0.056 + 0.18 * ((u - 0.60) / 0.40)
                        } else {
                            0.056
                        };
                    }
                } else if manzai_artic {
                    vel_tr[t] = 2.45;
                    cons_amt[li][t] = 1.0;
                    cons_min_a[li][t] = 0.003;
                    stop_tr[t] = 0.22;
                } else {
                    vel_tr[t] = if clear_artic { 0.85 + 0.70 * bell } else { 1.85 };
                    cons_amt[li][t] = if clear_artic {
                        if pl_val == Place::Lab {
                            0.76 + 0.24 * bell
                        } else {
                            0.58 + 0.42 * bell
                        }
                    } else {
                        1.0
                    };
                    cons_min_a[li][t] = if clear_artic {
                        if pl_val == Place::Lab { 0.016 } else { 0.046 }
                    } else {
                        0.010
                    };
                }
                rd_tr[t] = opts.rd_base + if clear_artic { 0.22 } else { 0.14 };
                p_lung_tr[t] *= (if clear_artic {
                    if ev.is_utt_end { 0.94 } else { 0.72 }
                } else {
                    1.14
                }) * soft;
            } else if mn == Some(Manner::Tap) {
                let li = pl_val.cons_loc_index().unwrap();
                let flap = (PI * u).sin();
                let soft = if ev.is_phrase_start {
                    0.35 + 0.65 * ((sec - ev.a) / 0.022).min(1.0)
                } else {
                    1.0
                };
                vo_tr[t] = (if clear_artic {
                    0.92 - 0.34 * flap
                } else {
                    0.92 - 0.44 * flap
                }) * soft;
                p_lung_tr[t] *= (if clear_artic {
                    0.98 - 0.24 * flap
                } else {
                    1.00 - 0.38 * flap
                }) * soft;
                voiced_bool[t] = true;
                cons_amt[li][t] = (flap * if clear_artic { 1.22 } else { 1.04 }).min(1.0);
                cons_min_a[li][t] = if manzai_artic { 0.026 } else if clear_artic { 0.058 } else { 0.060 };
            } else if mn == Some(Manner::Glide) {
                let soft = if ev.is_phrase_start {
                    0.28 + 0.72 * ((sec - ev.a) / 0.028).min(1.0)
                } else {
                    1.0
                };
                vo_tr[t] = 0.92 * soft;
                p_lung_tr[t] *= 0.94 * soft;
                voiced_bool[t] = true;
            }
        } else {
            let v_u = (sec - ev.c_end) / (ev.e - ev.c_end).max(0.01);
            if homorganic_lab && !ev.devoiced && mn == Some(Manner::Nas) {
                if let Some(li) = pl.and_then(|p| p.cons_loc_index()) {
                    let dt_v = sec - ev.c_end;
                    if (0.0..0.036).contains(&dt_v) {
                        let u_tail = dt_v / 0.036;
                        let c_tail = 0.5 + 0.5 * (PI * u_tail).cos();
                        cons_amt[li][t] = cons_amt[li][t].max(0.44 * c_tail);
                        cons_min_a[li][t] = 0.22 + 0.58 * u_tail;
                    }
                }
            }
            if ev.devoiced {
                vo_tr[t] = 0.0;
                if is_pal_sib {
                    sib_pal_cav_tr[t] = 0.90;
                }
                if pl != Some(Place::Lab) && pl != Some(Place::Glot) {
                    lip_part_tr[t] = 0.85;
                }
                let df = (if is_alv_sib || is_pal_sib { 0.74 } else { 0.55 })
                    * (PI * (0.12 + 0.88 * v_u)).sin().powf(1.7);
                fric_tr[t] = df;
                if is_alv_sib {
                    sib_alv_fric_tr[t] = df;
                } else if is_pal_sib {
                    sib_pal_fric_tr[t] = df;
                } else {
                    glot_fric_tr[t] = df;
                }
                fric_j_tr[t] = pl
                    .and_then(|p| p.cons_loc_index())
                    .map(|li| CONS_LOC[li].inj)
                    .unwrap_or(2);
                rd_tr[t] = 2.25;
            } else {
                let prev_v_ev = if eiu > 0 { Some(&events[eiu - 1]) } else { None };
                let after_hiatus_vowel = homorganic_lab
                    && ev.c == Consonant::None
                    && prev_v_ev.map(|p| p.kind == MoraKind::N).unwrap_or(false);
                let bare_start = (ev.is_phrase_start || after_hiatus_vowel) && ev.c == Consonant::None;
                if manzai_artic && matches!(ev.c, Consonant::N | Consonant::M) {
                    let since_rel = sec - ev.c_end;
                    if since_rel < 0.028 {
                        vel_tr[t] = vel_tr[t].max(1.65 * (1.0 - since_rel / 0.028));
                    }
                }
                if manzai_artic {
                    if let Some(nx) = events.get(eiu + 1) {
                        if (nx.kind == MoraKind::N || matches!(nx.c, Consonant::N | Consonant::M))
                            && (ev.e - sec) < 0.022
                        {
                            vel_tr[t] = vel_tr[t].max(1.15 * (1.0 - (ev.e - sec) / 0.022));
                        }
                    }
                }
                let v_dur_ev = ev.e - ev.c_end;
                let vot_hold_sec = if manzai_artic && v_dur_ev >= 0.046 && matches!(ev.c, Consonant::K | Consonant::T | Consonant::P) {
                    let cap: f64 = if ev.c == Consonant::K {
                        if ev.pal { 0.013 } else { 0.011 }
                    } else {
                        0.008
                    };
                    cap.min(0.20 * v_dur_ev)
                } else {
                    0.0
                };
                let in_vot_asp = vot_hold_sec > 0.0 && (sec - ev.c_end) < vot_hold_sec;
                let bare_u = if bare_start { ((sec - ev.a) / 0.016).clamp(0.0, 1.0) } else { 1.0 };
                let soft_on = if bare_start {
                    if manzai_artic {
                        0.08 + 0.92 * (0.5 - 0.5 * (PI * bare_u).cos())
                    } else if clear_artic {
                        0.20 + 0.80 * (0.5 * PI * ((sec - ev.a) / 0.052).min(1.0)).sin()
                    } else {
                        0.30 + 0.70 * ((sec - ev.a) / 0.022).min(1.0)
                    }
                } else {
                    1.0
                };
                vo_tr[t] = if in_vot_asp {
                    0.0
                } else if bare_start {
                    if manzai_artic {
                        0.06 + 0.94 * (0.5 - 0.5 * (PI * bare_u).cos())
                    } else if clear_artic {
                        (0.25 + 0.75 * ((sec - ev.a) / 0.046)).min(1.0)
                    } else {
                        (0.35 + 0.65 * ((sec - ev.a) / 0.020)).min(1.0)
                    }
                } else {
                    1.0
                };
                if in_vot_asp {
                    let vot_env = 1.0 - (sec - ev.c_end) / vot_hold_sec;
                    glot_fric_tr[t] = glot_fric_tr[t].max(0.52 * vot_env);
                    broad_fric_tr[t] = broad_fric_tr[t].max(0.32 * vot_env);
                    if ev.pal {
                        sib_pal_fric_tr[t] = sib_pal_fric_tr[t].max(0.28 * vot_env);
                    }
                    fric_tr[t] = fric_tr[t].max(0.45 * vot_env);
                    fric_j_tr[t] = pl.and_then(|p| p.cons_loc_index()).map(|li| CONS_LOC[li].inj).unwrap_or(2);
                }
                voiced_bool[t] = !in_vot_asp;
                let long_end = ev.is_utt_end || (ev.is_phrase_end && ev.p_len >= 2);
                let mut s_tail = 0.0;
                if long_end && v_u > 0.52 {
                    s_tail = ((v_u - 0.52) / 0.48).powf(1.35)
                        * if ev.is_utt_end { 1.0 } else { 0.45 };
                }
                if long_end && (ev.e - sec) < 0.105 {
                    let sc_u = 1.0 - (ev.e - sec).max(0.0) / 0.105;
                    scoop_tr[t] = sc_u.powf(1.65) * if ev.is_utt_end { 1.0 } else { 0.76 };
                }
                let edge = (1.0 - v_u * 4.5).max(0.0) * 0.16
                    + if v_u > 0.82 {
                        (v_u - 0.82) / 0.18 * 0.18
                    } else {
                        0.0
                    };
                sigh_tr[t] = s_tail;
                rd_tr[t] = opts.rd_base + (opts.rd_tail - opts.rd_base) * s_tail + 0.18 * edge + if manzai_artic && bare_start { 0.52 * (1.0 - bare_u) } else { 0.0 };

                let after_vl = ev.c.is_voiceless();
                let after_soft_c = matches!(ev.c, Consonant::H | Consonant::F);
                let after_glide = matches!(ev.c, Consonant::W | Consonant::Y);
                let (onset_ramp, nuc_shape) = if clear_artic {
                    let s_curve = |span: f64| -> f64 {
                        0.5 - 0.5 * (PI * (v_u / span).clamp(0.0, 1.0)).cos()
                    };
                    let after_nas = mn == Some(Manner::Nas);
                    let o_r = if ev.is_phrase_start {
                        if after_soft_c {
                            0.48 + 0.52 * s_curve(0.62)
                        } else if after_vl {
                            0.50 + 0.50 * s_curve(0.66)
                        } else {
                            0.78 + 0.22 * s_curve(0.45)
                        }
                    } else if after_vl {
                        0.52 + 0.48 * s_curve(0.64)
                    } else {
                        0.94 + 0.06 * s_curve(0.35)
                    };
                    let n_s = (PI * v_u.clamp(0.0, 1.0)).sin();
                    if after_nas && (sec - ev.c_end) < 0.028 {
                        vel_tr[t] = vel_tr[t]
                            .max(0.52 * (0.5 + 0.5 * (PI * ((sec - ev.c_end) / 0.028)).cos()));
                    }
                    if let Some(nxt_ev) = events.get(eiu + 1) {
                        if (nxt_ev.kind == MoraKind::N
                            || (nxt_ev.kind == MoraKind::Cv && nxt_ev.c.manner() == Some(Manner::Nas)))
                            && (ev.e - sec) < 0.030
                        {
                            vel_tr[t] = vel_tr[t]
                                .max(0.50 * (0.5 - 0.5 * (PI * (1.0 - (ev.e - sec) / 0.030)).cos()));
                        }
                    }
                    (o_r, n_s)
                } else {
                    let o_r = if after_soft_c {
                        (0.45 + 1.45 * v_u).min(1.0)
                    } else if after_vl {
                        (0.66 + 1.40 * v_u).min(1.0)
                    } else if after_glide && ev.is_phrase_start {
                        (0.72 + 0.35 * v_u).min(0.92)
                    } else {
                        (0.90 + 0.30 * v_u).min(1.0)
                    };
                    let n_s = (PI * v_u.clamp(0.0, 1.0).powf(0.80)).sin();
                    (o_r, n_s)
                };
                let v_gain = if clear_artic {
                    if ev.v == Some(Vowel::A) {
                        1.04
                    } else if mn == Some(Manner::Nas) && !ev.is_utt_end {
                        0.85
                    } else {
                        1.00
                    }
                } else {
                    vowel_plung(ev.v)
                };
                p_lung_tr[t] *= soft_on
                    * onset_ramp
                    * (if clear_artic {
                        0.91 + 0.12 * nuc_shape
                    } else {
                        0.87 + 0.19 * nuc_shape
                    })
                    * v_gain;

                if ev.v == Some(Vowel::A) {
                    chink_tr[t] = 0.24 * chink_scale;
                    rd_tr[t] -= 0.10;
                } else {
                    chink_tr[t] = 0.36 * chink_scale;
                }
                let tail_start = if clear_artic { 0.44 } else { 0.58 };
                if long_end && v_u > tail_start {
                    let u_rel = (v_u - tail_start) / (1.0 - tail_start);
                    let s_rel = if clear_artic {
                        0.5 - 0.5 * (PI * u_rel.min(1.0)).cos()
                    } else {
                        u_rel
                    };
                    p_lung_tr[t] *= 1.0
                        - (if ev.is_utt_end {
                            if clear_artic { 0.38 } else { 0.42 }
                        } else {
                            0.20
                        }) * s_rel;
                    if clear_artic && ev.is_utt_end {
                        vo_tr[t] *= 1.0 - 0.14 * s_rel;
                    }
                }
            }
        }
    }

    if clear_artic {
        let mut cost = vec![0.0; n_ev];
        let mut cur_lung = opts.initial_lung;
        for t in 0..n {
            let ei = ev_idx[t];
            if ei > 0
                && (ei as usize) + 1 < n_ev
                && events[ei as usize].kind == MoraKind::Pau
                && (events[ei as usize].e - events[ei as usize].a) >= 0.135
            {
                let ev = &events[ei as usize];
                let u_p = ((t as f64 + 0.5) * fpz - ev.a) / (ev.e - ev.a);
                if (0.22..=0.85).contains(&u_p) {
                    cur_lung = (cur_lung + (0.58 * fpz) / (0.63 * (ev.e - ev.a)).max(0.08)).min(0.95);
                }
            } else if vo_tr[t] > 0.05 || fric_tr[t] > 0.05 {
                let used = (0.105 * vo_tr[t] + 0.15 * fric_tr[t]) * fpz;
                if ei >= 0 {
                    cost[ei as usize] += used;
                }
                cur_lung = (cur_lung - used).max(0.36);
                p_lung_tr[t] *= 0.89 + 0.13 * cur_lung;
                if voiced_bool[t] {
                    rd_tr[t] += 0.11 * (0.92 - cur_lung);
                }
            }
            lung_tr[t] = cur_lung;
        }
        if cuts.is_empty() && !is_singing && !opts.flat_timing {
            let plan = breath::plan(&events, &cost, &starts, opts.initial_lung);
            if !plan.is_empty() {
                return score_pass(norm_text, opts, &plan);
            }
        }
    }

    let lip_part_sm = smooth1(&lip_part_tr, 14.0);
    let sib_pal_cav_sm = smooth1(&sib_pal_cav_tr, 14.0);
    for t in 0..n {
        let lp = lip_part_sm[t];
        if lp > 0.01 {
            for j in (27 + extra_epi)..m_cur {
                let target = a_tr[t][j].max(2.15);
                a_tr[t][j] = a_tr[t][j] * (1.0 - lp) + target * lp;
            }
        }
        let scv = sib_pal_cav_sm[t];
        if scv > 0.01 {
            for j in (25 + extra_epi)..=(27 + extra_epi) {
                a_tr[t][j] = a_tr[t][j] * (1.0 - scv) + 1.85 * scv;
            }
            for j in (28 + extra_epi)..m_cur {
                a_tr[t][j] = a_tr[t][j] * (1.0 - scv) + 2.15 * scv;
            }
        }
    }

    for li in 0..7 {
        let min_track: Vec<f64> = if clear_artic {
            let mut filled_min = vec![0.0_f64; n];
            for t in 0..n {
                if cons_amt[li][t] > 0.001 {
                    filled_min[t] = cons_min_a[li][t];
                } else {
                    let mut best = 0.12;
                    for d in 1..=10 {
                        if t >= d && cons_amt[li][t - d] > 0.001 {
                            best = cons_min_a[li][t - d];
                            break;
                        }
                        if t + d < n && cons_amt[li][t + d] > 0.001 {
                            best = cons_min_a[li][t + d];
                            break;
                        }
                    }
                    filled_min[t] = best;
                }
            }
            smooth1(&filled_min, 9.0)
        } else {
            cons_min_a[li].clone()
        };

        let sm_amt = if clear_artic {
            let (tau, lead) = match li {
                0 => (0.0075, 0.0095), // lab
                1 => (0.0078, 0.0095), // alv
                _ => (0.0140, 0.0155),
            };
            crit_damp2(&cons_amt[li], fpz, tau, lead)
        } else {
            smooth1(&cons_amt[li], if manzai_artic { 5.5 } else { 10.0 })
        };

        let loc = CONS_LOC[li];
        let loc_c = if manzai_artic && li == 6 {
            (VEL_J + 2 + extra_epi) as f64 + 0.4
        } else {
            loc.c + (extra_epi as f64)
        };
        let loc_w = if manzai_artic && li == 6 { 1.15 } else { loc.w };
        let mut g_tab = [0.0_f64; MAX_M];
        for j in (5 + extra_epi)..m_cur {
            let d = (j as f64 - loc_c) / loc_w;
            g_tab[j] = (-0.5 * d * d).exp();
        }
        for t in 0..n {
            let raw_a_t = cons_amt[li][t];
            let hom_nas_seal = homorganic_lab && (li == 0 || li == 1) && raw_a_t > 0.95 && cons_min_a[li][t] <= 0.02;
            let seal_w = if clear_artic && stop_tr[t] > 0.72 && raw_a_t > 0.88 {
                ((stop_tr[t] - 0.72) / 0.22).min(1.0)
            } else if hom_nas_seal {
                0.88
            } else {
                0.0
            };
            let a = if seal_w > 0.0 {
                sm_amt[t] + (sm_amt[t].max(0.98) - sm_amt[t]) * seal_w
            } else {
                sm_amt[t]
            };
            if a <= 0.005 {
                continue;
            }
            let target_min = if seal_w > 0.0 {
                min_track[t] + (cons_min_a[li][t] - min_track[t]) * seal_w
            } else {
                min_track[t]
            };
            let full_lip_seal = homorganic_lab && li == 0 && target_min <= 0.06;
            let vel_j_cur = VEL_J + extra_epi;
            for j in (5 + extra_epi)..m_cur {
                if manzai_artic && (vel_tr[t] > 0.12 || li == 6) && j <= vel_j_cur {
                    continue;
                }
                let mut g = g_tab[j];
                if full_lip_seal && j >= m_cur - 2 {
                    g = g.max(if j == m_cur - 1 { 0.90 } else { 0.96 });
                }
                let is_voiced_vel = manzai_artic && (li == 3 || li == 4 || li == 5) && voiced_bool[t];
                let eff_min = if is_voiced_vel { target_min.max(0.028) } else { target_min };
                let seal_boost = if manzai_artic && !is_voiced_vel && eff_min <= 0.025 { 1.22 } else { 1.0 };
                let w = (seal_boost * a * g).min(1.0);
                if w > 0.001 {
                    a_tr[t][j] = a_tr[t][j] * (1.0 - w) + eff_min * w;
                }
            }
        }
    }

    let pir_j = PIR_J + extra_epi;
    let vel_j = VEL_J + extra_epi;
    let sin_j = SIN_J + extra_epi;

    let vel_sm = if clear_artic {
        smooth1(&smooth1(&vel_tr, 24.0), 16.0)
    } else if manzai_artic {
        smooth1(&vel_tr, 8.0)
    } else {
        smooth1(&vel_tr, 16.0)
    };
    let mut vo_sm = if clear_artic {
        smooth1(&smooth1(&vo_tr, 11.0), 8.0)
    } else if manzai_artic {
        smooth1(&vo_tr, 7.0)
    } else {
        smooth1(&vo_tr, 12.0)
    };
    if manzai_artic {
        for t in 0..n {
            if !voiced_bool[t] && (stop_tr[t] > 0.5 || vo_tr[t] == 0.0) {
                let ei = ev_idx[t];
                if ei >= 0 {
                    let ev = &events[ei as usize];
                    let extra_vot = if matches!(ev.c, Consonant::K | Consonant::T | Consonant::P) && (ev.e - ev.c_end) >= 0.046 {
                        0.007
                    } else {
                        -0.002
                    };
                    if ev.kind == MoraKind::Q || (ev.c.is_voiceless() && (t as f64 + 0.5) * fpz < ev.c_end + extra_vot) {
                        vo_sm[t] = 0.0;
                    }
                }
            }
        }
    }
    let mut rd_sm = smooth1(&rd_tr, 26.0);
    let mut chink_sm = smooth1(&chink_tr, 26.0);
    let mut p_lung_sm = if clear_artic {
        smooth1(&smooth1(&p_lung_tr, 24.0), 18.0)
    } else {
        smooth1(&p_lung_tr, 16.0)
    };

    // Nearest-neighbor fill for fric_j_tr
    {
        let mut filled = fric_j_tr.clone();
        for t in 0..n {
            if filled[t] >= 0 {
                continue;
            }
            let mut best = 27_i32;
            let mut best_d = 9999_usize;
            for d in 1..=12 {
                if t + d < n && fric_j_tr[t + d] >= 0 {
                    best = fric_j_tr[t + d];
                    best_d = d;
                    break;
                }
                if t >= d && fric_j_tr[t - d] >= 0 {
                    best = fric_j_tr[t - d];
                    best_d = d;
                    break;
                }
            }
            filled[t] = if best_d < 9999 { best } else { 27 };
        }
        for t in 0..n {
            fric_j_tr[t] = if filled[t] > 4 {
                filled[t] + (extra_epi as i32)
            } else {
                filled[t]
            };
        }
    }

    let mut fric_sm = smooth1(&fric_tr, 46.0);
    let mut sib_alv_fric_sm = smooth1(&smooth1(&sib_alv_fric_tr, 32.0), 32.0);
    let mut sib_pal_fric_sm = smooth1(&smooth1(&sib_pal_fric_tr, 36.0), 36.0);
    let mut broad_fric_sm = smooth1(&broad_fric_tr, 36.0);
    let glot_fric_sm = smooth1(&glot_fric_tr, 38.0);
    let burst_sm = if clear_artic {
        smooth1(&smooth1(&burst_tr, 16.0), 12.0)
    } else {
        smooth1(&burst_tr, 14.0)
    };
    let lab_pop_sm = smooth1(&lab_pop_tr, if clear_artic { 10.0 } else { 14.0 });
    let stop_sm = smooth1(&stop_tr, if clear_artic { 8.0 } else { 10.0 });
    if clear_artic || manzai_artic {
        for t in 0..n {
            let open_gate = ((0.78 - stop_sm[t]) / 0.48).clamp(0.0, 1.0);
            sib_alv_fric_sm[t] *= open_gate;
            sib_pal_fric_sm[t] *= open_gate;
            if clear_artic {
                broad_fric_sm[t] *= open_gate;
                fric_sm[t] *= open_gate;
            }
        }
    }
    let sigh_sm = smooth1(&sigh_tr, 30.0);
    let scoop_sm = smooth1(&scoop_tr, 16.0);

    let mut f0_fr: Vec<f64> = if let Some(ext_f0) = external_f0_200hz {
        (0..n).map(|t| ext_f0.get(t).copied().unwrap_or(opts.hz)).collect()
    } else if let Some(fh) = opts.flat_hz {
        vec![fh; n]
    } else if let Some(ref uta) = opts.uta_hz {
        if !uta.is_empty() {
            let non_pau: Vec<&MoraEvent> =
                events.iter().filter(|e| e.kind != MoraKind::Pau).collect();
            if clear_artic {
                let mut ln_target = vec![uta[0].max(80.0).ln(); n];
                for t in 0..n {
                    let sec = (t as f64 + 0.5) * fpz;
                    let mut val = uta[0];
                    for (i, ev) in non_pau.iter().enumerate() {
                        if sec >= ev.a && sec <= ev.e {
                            val = uta[i.min(uta.len() - 1)];
                            break;
                        }
                        if sec > ev.e {
                            val = uta[i.min(uta.len() - 1)];
                        }
                    }
                    ln_target[t] = val.max(80.0).ln();
                }
                let sm_ln = crit_damp2(
                    &ln_target,
                    fpz,
                    opts.uta_portamento_sec,
                    opts.uta_portamento_sec * 0.95,
                );
                let mut f_out = vec![0.0_f64; n];
                for t in 0..n {
                    f_out[t] = sm_ln[t].exp();
                    let st_high = (12.0 * (f_out[t] / opts.hz.max(120.0)).log2()).max(0.0);
                    if st_high > 2.5 && voiced_bool[t] {
                        rd_sm[t] = (rd_sm[t] + 0.028 * (st_high - 2.5)).min(2.05);
                    }
                }
                f_out
            } else {
                let mut v = vec![uta[0]; n];
                for t in 0..n {
                    let sec = (t as f64 + 0.5) * fpz;
                    let mut val = uta[0];
                    for (i, ev) in non_pau.iter().enumerate() {
                        if sec >= ev.a && sec <= ev.e {
                            val = uta[i.min(uta.len() - 1)];
                            break;
                        }
                        if sec > ev.e {
                            val = uta[i.min(uta.len() - 1)];
                        }
                    }
                    v[t] = val;
                }
                smooth1(&v, 45.0)
            }
        } else {
            let (_, phrases) = annotate(&norm_text);
            let trimmed = norm_text.trim();
            let question = trimmed.ends_with('?') || trimmed.ends_with('？');
            if clear_artic {
                f0_fujisaki(&events, n, fpz, Some(&phrases), question, opts.hz)
            } else {
                let mut p = ACCENT_KAWAII;
                p.reg = opts.hz;
                f0_rule(&events, n, Some(&phrases), question, p)
            }
        }
    } else {
        let (_, phrases) = annotate(&norm_text);
        let trimmed = norm_text.trim();
        let question = trimmed.ends_with('?') || trimmed.ends_with('？');
        if clear_artic {
            f0_fujisaki(&events, n, fpz, Some(&phrases), question, opts.hz)
        } else {
            let mut p = ACCENT_KAWAII;
            p.reg = opts.hz;
            f0_rule(&events, n, Some(&phrases), question, p)
        }
    };

    {
        let mut rng_f0 = make_rng(opts.seed + 7919);
        let mut micro_st = vec![0.0_f64; n];
        let mut cf0 = 0.0_f64;
        let mut mu1 = 0.0_f64;
        let mut mu2 = 0.0_f64;
        let mut ct_drift = 0.0_f64;
        let mut vib_phase = 0.4_f64;
        let mut v_hold = 0.0_f64;
        let mut last_v: Option<Vowel> = None;
        let decay = (-fpz / 0.030).exp();
        let has_flat = opts.flat_hz.is_some();
        for t in 0..n {
            let v_now = voiced_bool[t];
            let v_prev = t > 0 && voiced_bool[t - 1];
            let sec = (t as f64 + 0.5) * fpz;
            let ei = ev_idx[t];
            let ev = if ei >= 0 { Some(&events[ei as usize]) } else { None };
            if v_now && !v_prev {
                if ev.map(|e| e.is_phrase_start).unwrap_or(false) {
                    cf0 = if manzai_artic && ev.map(|e| e.c == Consonant::None).unwrap_or(false) {
                        0.0
                    } else if has_flat {
                        -2.00
                    } else {
                        -0.50
                    };
                } else {
                    cf0 = if ev.map(|e| e.c.is_voiced_obs()).unwrap_or(false) {
                        if clear_artic { -0.55 } else { -1.15 }
                    } else if has_flat {
                        1.80
                    } else if clear_artic {
                        0.45
                    } else {
                        1.25
                    };
                }
            } else {
                cf0 *= decay;
            }
            let g = (rng_f0.random_f64() + rng_f0.random_f64() + rng_f0.random_f64() - 1.5) * 0.82;
            let mu_new = 0.80 * mu1 - 0.28 * mu2 + 0.31 * g;
            mu2 = mu1;
            mu1 = mu_new;
            let micro_vib = if clear_artic {
                let cur_v = ev.and_then(|e| e.v).or(last_v);
                let in_vowel = ev
                    .map(|e| e.c == Consonant::None || sec >= e.c_end)
                    .unwrap_or(true);
                if v_now && cur_v == last_v && in_vowel {
                    v_hold += fpz;
                } else {
                    v_hold = 0.0;
                    last_v = cur_v;
                }
                ct_drift = 0.96 * ct_drift + 0.09 * mu1;
                let vib_bloom = ((v_hold - if is_singing { 0.145 } else { 0.130 })
                    / if is_singing { 0.165 } else { 0.180 })
                    .clamp(0.0, 1.0);
                vib_phase += 2.0
                    * PI
                    * ((if is_singing { 5.45 } else { 5.3 })
                        + (if is_singing { 0.65 } else { 0.7 }) * ct_drift)
                    * fpz;
                (if is_singing { 0.31 } else { 0.24 }) * vib_bloom * vib_phase.sin()
                    + (if is_singing { 0.55 } else { 0.85 }) * mu1
                    + (if is_singing { 0.65 } else { 0.95 }) * ct_drift
            } else {
                0.40 * (2.0 * PI * 5.6 * sec + 0.4).sin() + mu1
            };
            let sc_lift = (if is_singing && clear_artic {
                0.18 * opts.scoop
            } else {
                opts.scoop
            }) * scoop_sm[t];
            micro_st[t] = cf0 + micro_vib + sc_lift;
        }
        let sm_micro = smooth1(&micro_st, 6.0);
        for t in 0..n {
            f0_fr[t] *= 2.0_f64.powf(sm_micro[t] / 12.0);
        }
    }

    if opts.accent_lung != 0.0 {
        let a_lung = opts.accent_lung;
        let f0_macro = smooth1(&f0_fr, 22.0);
        let mut v_f0: Vec<f64> = Vec::new();
        for t in 0..n {
            if voiced_bool[t] && sigh_sm[t] < 0.25 {
                v_f0.push(f0_macro[t]);
            }
        }
        v_f0.sort_by(|a, b| a.total_cmp(b));
        let med_f0 = if !v_f0.is_empty() {
            v_f0[((v_f0.len() as f64) * 0.45).floor() as usize]
        } else {
            opts.hz
        };
        let mut effort_gain = vec![0.0_f64; n];
        for t in 0..n {
            let st = (12.0 * (f0_macro[t].max(70.0) / med_f0.max(70.0)).log2()).clamp(-4.5, 6.0);
            effort_gain[t] = (1.0 + a_lung * st).max(0.55);
            if voiced_bool[t] {
                if !clear_artic {
                    rd_sm[t] = (rd_sm[t] - 0.042 * st).max(0.92);
                    chink_sm[t] = (chink_sm[t] * (1.0 - 0.055 * st)).max(0.04);
                }
            }
        }
        let sm_effort = smooth1(&effort_gain, 16.0);
        for t in 0..n {
            p_lung_sm[t] *= sm_effort[t];
        }
        if opts.flute_vib > 0.0 {
            let mut vh = 0.0_f64;
            let mut lv: Option<Vowel> = None;
            let mut ph_v = 0.4_f64;
            for t in 0..n {
                let sec = (t as f64 + 0.5) * fpz;
                let ei = ev_idx[t];
                let ev = if ei >= 0 { Some(&events[ei as usize]) } else { None };
                let cur_v = ev.and_then(|e| e.v).or(lv);
                let in_vowel = ev
                    .map(|e| e.c == Consonant::None || sec >= e.c_end)
                    .unwrap_or(true);
                if voiced_bool[t] && cur_v == lv && in_vowel {
                    vh += fpz;
                } else {
                    vh = 0.0;
                    lv = cur_v;
                }
                let bloom = ((vh - 0.095) / 0.135).clamp(0.0, 1.0);
                ph_v += 2.0 * PI * 5.20 * fpz;
                let s = ph_v.sin();
                p_lung_sm[t] *= 1.0 + 0.038 * opts.flute_vib * bloom * s;
                f0_fr[t] *= 2.0_f64.powf((0.15 * opts.flute_vib * bloom * s) / 12.0);
            }
        }
    }

    let final_lung = if clear_artic { lung_tr[n - 1] } else { 0.94 };

    Score {
        n,
        fpz,
        m_cur,
        epi_len,
        pir_j,
        vel_j,
        sin_j,
        a_tr,
        vel_sm,
        vo_sm,
        rd_sm,
        chink_sm,
        p_lung_sm,
        fric_sm,
        sib_alv_fric_sm,
        sib_pal_fric_sm,
        broad_fric_sm,
        glot_fric_sm,
        burst_sm,
        lab_pop_sm,
        fric_j_tr,
        stop_sm,
        sigh_sm,
        f0_fr,
        voiced_bool,
        events,
        final_lung,
        auto_breaths,
    }
}
