//! Live Genesis 132B `FS01` × 31-DOF `VesselOp` × `VesselFlowOp` × 5 Manzai Noemes
//! adapter for the two Osaka Manzai seats (`Mac` = `maru3` ~246 Hz, `PC` = `robo` ~158 Hz).
//!
//! Uses a single stdin-bootstrapped warm Node worker running unmodified
//! active Genesis on_air/sparkless-connected.cjs (offline copy at 0229062)
//! + `genesis_duo.cjs` (0 B human audio, zero process-wide env mutation),
//! streaming `[u32le len][PROGRAM]` once over `stdin` to stay well under Linux
//! `E2BIG` argument limits. Only explicit switches select a legacy voice.

use crate::kuda::text::{decode_mora, MoraKind::{Pau, Q}};
use crate::kuda::{mask_ranges, mouth_spans, parse_moras, MoraEvent, MouthSpan, TimedUtterance};
use crate::manzai::{json_escape, VoiceOverride};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const BOOT: &str = "let n=-1,b=Buffer.alloc(0);function g(c){b=Buffer.concat([b,c]);if(n<0&&b.length>=4){n=b.readUInt32LE(0);b=b.subarray(4);}if(n>=0&&b.length>=n){const s=b.subarray(0,n).toString('utf8'),r=b.subarray(n);process.stdin.off('data',g);eval(s);if(r.length)process.stdin.emit('data',r);}}process.stdin.on('data',g);";
const PROGRAM: &str = concat!(
    "\n",
    include_str!("duo_profile.cjs"),
    "\n",
    include_str!("genesis_duo.cjs")
);

const MAX_RESPONSE_BYTES: u64 = 13 + 400 * 12 + 3600 * 480 * 4;
const REQUEST_TIMEOUT: Duration = Duration::from_millis(6000);
const SHORT_CACHE_CAP: usize = 32;

struct WarmWorker {
    child: Child,
}

impl Drop for WarmWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone)]
struct CachedUtterance {
    voice_route: &'static str,
    sr: u32,
    pcm: Vec<i16>,
    beep_ranges: Vec<(u32, u32)>,
    mora_starts_ms: Vec<u32>,
    mouth: Vec<MouthSpan>,
}

impl CachedUtterance {
    fn from_timed(u: &TimedUtterance) -> Self {
        Self {
            voice_route: u.voice_route,
            sr: u.sr,
            pcm: u.pcm.clone(),
            beep_ranges: u.beep_ranges.clone(),
            mora_starts_ms: u.mora_starts_ms.clone(),
            mouth: u.mouth.clone(),
        }
    }
    fn to_timed(&self) -> TimedUtterance {
        TimedUtterance {
            voice_route: self.voice_route,
            sr: self.sr,
            pcm: self.pcm.clone(),
            beep_ranges: self.beep_ranges.clone(),
            mora_starts_ms: self.mora_starts_ms.clone(),
            mouth: self.mouth.clone(),
        }
    }
}

thread_local! {
    static WARM: RefCell<Option<WarmWorker>> = const { RefCell::new(None) };
    static SHORT_CACHE: RefCell<Vec<(String, CachedUtterance)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ManzaiNoemes {
    pub m_ma: i8,
    pub m_cut: i8,
    pub m_ride: i8,
    pub m_pivot: i8,
    pub m_terrace: i8,
    pub pivot_clause: Option<usize>,
}

pub(super) fn enabled(seat_is_pc: bool, work: &Path) -> bool {
    if std::env::var("KOE_GENESIS_DUO").as_deref() == Ok("0")
        || std::env::var("KOE_DUO_FS01").as_deref() == Ok("0")
    {
        return false;
    }
    let seat_off = if seat_is_pc {
        "pc_genesis.off"
    } else {
        "mac_genesis.off"
    };
    let summit_off = if seat_is_pc {
        "pc_summit.off"
    } else {
        "mac_summit.off"
    };
    !work.join("genesis_duo.off").exists()
        && !work.join("duo_fs01.off").exists()
        && !work.join(seat_off).exists()
        && !work.join(summit_off).exists()
}

/// Infer 5 ternary (`{-1, 0, +1}`) Manzai Noemes (`M_MA, M_CUT, M_RIDE, M_PIVOT, M_TERRACE`)
/// combining classic Kansai lexical cues with keyword-free structural discourse geometry.
pub(super) fn infer_manzai_noemes(raw_text: &str, tokens: &[String]) -> ManzaiNoemes {
    let mut clauses: Vec<String> = Vec::new();
    let mut clause_lens: Vec<usize> = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0usize;
    let mut kata = String::new();

    for tok in tokens {
        if tok == "、" || decode_mora(tok).kind == Pau {
            if cur_len > 0 {
                clauses.push(std::mem::take(&mut cur));
                clause_lens.push(cur_len);
                cur_len = 0;
            }
            continue;
        }
        cur.push_str(tok);
        cur_len += 1;
        kata.push_str(tok);
    }
    if cur_len > 0 {
        clauses.push(cur);
        clause_lens.push(cur_len);
    }

    let trimmed = raw_text.trim();
    let is_q = trimmed.ends_with(['?', '？']);
    let is_ex = trimmed.ends_with(['!', '！']);
    let num_clauses = clauses.len();

    // 1. Nori-Tsukkomi lexical pattern (`そうそう…って、…`)
    if num_clauses >= 2 {
        const NORI_HEADS: &[&str] = &[
            "ソウソウ", "ソーソー", "ソヤソヤ", "セヤセヤ", "セヤナ", "エエヤン", "エーヤン",
            "ナルホド", "タシカニ", "イイネ", "イーネ", "ワカルワ",
        ];
        const PIVOT_STARTS: &[&str] = &[
            "ッテ", "イヤ", "チャウ", "チガウ", "マテ", "チョットマテ", "ナンデ", "ドナイ",
            "アホ", "ウソツケ", "ナルカイ", "アルカイ", "ダレガ",
        ];
        const PIVOT_TAILS: &[&str] = &[
            "ナルカイ", "アルカイ", "センカイ", "ヤメエ", "ヤメー", "ナンデヤネン", "ナニイウトンネン",
            "チャウガナ", "チガウガナ", "アホカ", "ウソツケ",
        ];
        let head = &clauses[0];
        if NORI_HEADS.iter().any(|h| head.starts_with(h) || head.contains(h)) {
            for (ci, ck) in clauses.iter().enumerate().skip(1) {
                if PIVOT_STARTS.iter().any(|p| ck.starts_with(p))
                    || PIVOT_TAILS.iter().any(|p| ck.contains(p))
                {
                    return ManzaiNoemes {
                        m_ma: 0,
                        m_cut: 1,
                        m_ride: 1,
                        m_pivot: 1,
                        m_terrace: 0,
                        pivot_clause: Some(ci),
                    };
                }
            }
        }
    }

    // 2. V-cinema dosu whisper (`kuigimi_dosu_whisper` zero-shot composition)
    if ["ナメンナ", "カチコミ", "オトシマエ", "シノギ", "スジヲトオ"]
        .iter()
        .any(|p| kata.contains(p))
    {
        return ManzaiNoemes {
            m_ma: 1,
            m_cut: -1,
            m_ride: -1,
            m_pivot: 0,
            m_terrace: -1,
            pivot_clause: None,
        };
    }

    // 3. Explicit Tsukkomi / Boyaki lexical cues
    const TSUKKOMI: &[&str] = &[
        "ナニイウトンネン", "ナンデヤネン", "チガウガナ", "チャウガナ", "チャウネン", "オコルデシカシ",
        "アホンダラ", "ドナイヤネン", "ヤカマシイ", "オソスギルヤロ", "オモスギルヤロ",
        "オオオオスギ", "ウソツケ", "シランガナ", "ツッコミ", "モウエエワ", "モウイイワ",
    ];
    if TSUKKOMI.iter().any(|p| kata.contains(p)) {
        return ManzaiNoemes {
            m_ma: 1,
            m_cut: 1,
            m_ride: 0,
            m_pivot: 0,
            m_terrace: 0,
            pivot_clause: None,
        };
    }

    const BOYAKI: &[&str] = &[
        "シャアナイ", "アカンワ", "カナワン", "ツカレタ", "ボロボロ", "トホホ", "ダメダコリャ",
    ];
    if num_clauses <= 3 && !is_q && !is_ex && BOYAKI.iter().any(|p| kata.contains(p)) {
        return ManzaiNoemes {
            m_ma: -1,
            m_cut: -1,
            m_ride: 0,
            m_pivot: 0,
            m_terrace: -1,
            pivot_clause: None,
        };
    }

    // 4. Keyword-free structural discourse rules (blind-discovered 5-noeme mapping)
    let disp = trimmed.split_once('｜').map(|(d, _)| d).unwrap_or(trimmed).trim();
    const SIGH_HEADS: &[&str] = &["ハァ", "ハー", "フゥ", "フー", "ヤレヤレ"];
    if !is_ex
        && !is_q
        && (SIGH_HEADS.iter().any(|h| kata.starts_with(h))
            || disp.starts_with("……")
            || disp.starts_with('…')
            || disp.starts_with("..."))
    {
        return ManzaiNoemes {
            m_ma: -1,
            m_cut: -1,
            m_ride: 0,
            m_pivot: 0,
            m_terrace: -1,
            pivot_clause: None,
        };
    }

    if is_ex && num_clauses >= 3 {
        let head = &clauses[0];
        let head_len = clause_lens[0];
        const SHORT_NORI_HEADS: &[&str] = &[
            "フム", "ナルホド", "ウン", "ヘー", "ヘェ", "エー", "エェ", "マー", "マァ", "ソラ", "タシカニ",
        ];
        let is_ride_then_pivot = num_clauses == 3
            && head_len <= 6
            && clause_lens[1] >= head_len + 3
            && clause_lens[2] <= clause_lens[1];
        if SHORT_NORI_HEADS.iter().any(|h| head.starts_with(h)) || is_ride_then_pivot {
            let pivot_idx = clauses
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, c)| c.starts_with("ッテ"))
                .map(|(i, _)| i)
                .unwrap_or(num_clauses - 1);
            return ManzaiNoemes {
                m_ma: 0,
                m_cut: 1,
                m_ride: 1,
                m_pivot: 1,
                m_terrace: 0,
                pivot_clause: Some(pivot_idx),
            };
        }
        return ManzaiNoemes {
            m_ma: 0,
            m_cut: 0,
            m_ride: 1,
            m_pivot: 0,
            m_terrace: 1,
            pivot_clause: None,
        };
    }

    if is_ex && num_clauses <= 2 {
        const RETORT_TAILS: &[&str] = &[
            "ヤロ", "ネン", "ガナ", "カイ", "ゾ", "ゼ", "ワ", "カ", "コラ", "オイ",
        ];
        if RETORT_TAILS.iter().any(|t| kata.ends_with(t)) {
            return ManzaiNoemes {
                m_ma: 1,
                m_cut: 1,
                m_ride: 0,
                m_pivot: 0,
                m_terrace: 0,
                pivot_clause: None,
            };
        }
    }

    if is_q && num_clauses <= 2 && !(disp.starts_with("えっ") || kata.starts_with("エッ")) {
        const Q_RETORT_KEYS: &[&str] = &["ナンデ", "ドコ", "ダレ", "ナニイウ", "ショウキ", "ドンナ"];
        const Q_RETORT_TAILS: &[&str] = &["ヤロ", "ネン", "ガナ", "カイ", "カイナ"];
        if Q_RETORT_KEYS.iter().any(|p| kata.contains(p))
            || Q_RETORT_TAILS.iter().any(|t| kata.ends_with(t))
        {
            return ManzaiNoemes {
                m_ma: 1,
                m_cut: 1,
                m_ride: 0,
                m_pivot: 0,
                m_terrace: 0,
                pivot_clause: None,
            };
        }
    }

    if is_q && num_clauses <= 3 && (disp.starts_with("えっ、") || kata.starts_with("エッ")) {
        return ManzaiNoemes {
            m_ma: -1,
            m_cut: 0,
            m_ride: -1,
            m_pivot: 0,
            m_terrace: 0,
            pivot_clause: None,
        };
    }

    if !is_ex && !is_q && num_clauses <= 2 {
        const DEADPAN_TAILS: &[&str] = &["ダケヤ", "ダケデス", "ダケヤデ"];
        if DEADPAN_TAILS.iter().any(|t| kata.ends_with(t))
            || disp.starts_with("えっ、")
            || kata.starts_with("エッ")
        {
            return ManzaiNoemes {
                m_ma: -1,
                m_cut: 0,
                m_ride: -1,
                m_pivot: 0,
                m_terrace: 0,
                pivot_clause: None,
            };
        }
    }

    ManzaiNoemes {
        m_ma: 0,
        m_cut: 0,
        m_ride: 0,
        m_pivot: 0,
        m_terrace: 0,
        pivot_clause: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TempoMode {
    Original,
    Variable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TempoConfig {
    pub mode: TempoMode,
    pub scale: f64,
}

fn parse_tempo_config(raw: &str) -> TempoConfig {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "variable" || s == "auto" {
        return TempoConfig {
            mode: TempoMode::Variable,
            scale: 1.0,
        };
    }
    if matches!(s.as_str(), "original" | "strict" | "fixed") {
        return TempoConfig {
            mode: TempoMode::Original,
            scale: 1.0,
        };
    }
    if let Some((m, num_s)) = s.split_once(':') {
        let mode = match m.trim() {
            "original" | "strict" | "fixed" => TempoMode::Original,
            _ => TempoMode::Variable,
        };
        let scale = num_s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0)
            .clamp(0.70, 1.60);
        return TempoConfig { mode, scale };
    }
    if let Ok(v) = s.parse::<f64>() {
        if v.is_finite() && v > 0.0 {
            return TempoConfig {
                mode: TempoMode::Variable,
                scale: v.clamp(0.70, 1.60),
            };
        }
    }
    TempoConfig {
        mode: TempoMode::Variable,
        scale: 1.0,
    }
}

pub(super) fn load_tempo_config(work: &Path) -> TempoConfig {
    if let Ok(txt) = std::fs::read_to_string(work.join("manzai_tempo")) {
        return parse_tempo_config(&txt);
    }
    if let Ok(txt) = std::env::var("KOE_MANZAI_TEMPO") {
        return parse_tempo_config(&txt);
    }
    TempoConfig {
        mode: TempoMode::Variable,
        scale: 1.0,
    }
}

struct BaseMoraTiming {
    s0: usize,
    e0: usize,
    gap_before0: usize,
    nc0: usize,
    nv0: usize,
    is_q: bool,
    clause_idx: usize,
    pos_in_clause: usize,
}

/// Build the target 10 ms mora clock from `solo.rs::score`'s Yasukiyo base clock,
/// optionally modulated by bounded 5-noeme comedic rubato and `TempoConfig`.
pub(super) fn build_target_clock(
    base_events: &[MoraEvent],
    base_total_frames: usize,
    noemes: ManzaiNoemes,
    cfg: TempoConfig,
    rate: f64,
) -> Option<(usize, Vec<[usize; 4]>)> {
    if base_events.is_empty() || base_total_frames == 0 || base_total_frames > 3000 {
        return None;
    }

    let mut moras: Vec<BaseMoraTiming> = Vec::with_capacity(base_events.len());
    let mut prev_e = 0usize;
    let mut lead0 = 0usize;
    let mut clause_idx = 0usize;
    let mut pos_in_clause = 0usize;

    for (i, ev) in base_events.iter().enumerate() {
        let s0 = (ev.a * 100.0).round() as usize;
        let c0 = (ev.c_end * 100.0).round() as usize;
        let e0 = (ev.e * 100.0).round() as usize;
        if s0 < prev_e || c0 < s0 || c0 >= e0 || e0 > base_total_frames {
            return None;
        }
        let gap_before0 = if i == 0 {
            lead0 = s0;
            0
        } else {
            s0 - prev_e
        };
        if i > 0 && gap_before0 > 0 {
            clause_idx += 1;
            pos_in_clause = 0;
        }
        let is_q = ev.kind == Q;
        let raw_nc0 = c0 - s0;
        let tot0 = e0 - s0;
        let (nc0, nv0) = if is_q {
            (0, tot0)
        } else if ev.devoiced && raw_nc0 > 4 {
            let c_keep = (tot0 * 2 / 5).clamp(2, 4);
            (c_keep, tot0.saturating_sub(c_keep).max(1))
        } else {
            (raw_nc0, e0 - c0)
        };
        moras.push(BaseMoraTiming {
            s0,
            e0,
            gap_before0,
            nc0,
            nv0,
            is_q,
            clause_idx,
            pos_in_clause,
        });
        pos_in_clause += 1;
        prev_e = e0;
    }
    let trail0 = base_total_frames.saturating_sub(prev_e);

    // Exact Original fast-path: bit-identical frame positions and total length to Summit.
    if cfg.mode == TempoMode::Original && (cfg.scale - 1.0).abs() < 1e-6 {
        let out: Vec<[usize; 4]> = moras
            .into_iter()
            .map(|m| [m.s0, m.s0 + m.nc0, m.e0, usize::from(m.is_q)])
            .collect();
        return Some((base_total_frames, out));
    }

    let num_clauses = clause_idx + 1;
    let is_nori =
        cfg.mode == TempoMode::Variable && noemes.m_pivot > 0 && noemes.m_cut > 0 && num_clauses >= 2;
    let is_tatami = cfg.mode == TempoMode::Variable
        && noemes.m_terrace > 0
        && noemes.m_ride > 0
        && num_clauses >= 2;
    let is_kuigimi = cfg.mode == TempoMode::Variable
        && noemes.m_ma > 0
        && noemes.m_cut > 0
        && noemes.m_pivot == 0;
    let is_toboke = cfg.mode == TempoMode::Variable && noemes.m_ma < 0 && noemes.m_ride < 0;
    let is_boyaki = cfg.mode == TempoMode::Variable
        && noemes.m_cut < 0
        && noemes.m_terrace < 0
        && noemes.m_ma < 0;
    let is_vcinema = cfg.mode == TempoMode::Variable
        && noemes.m_ma > 0
        && noemes.m_cut < 0
        && noemes.m_terrace < 0;

    let piv = noemes
        .pivot_clause
        .unwrap_or(num_clauses.saturating_sub(1))
        .clamp(1, num_clauses.saturating_sub(1).max(1));

    let n_moras = moras.len();
    let is_long_shabekuri = cfg.mode == TempoMode::Variable && n_moras >= 24 && num_clauses >= 2;
    let lead0_adj = if is_kuigimi {
        2.min(lead0.max(1))
    } else {
        lead0
    };
    let trail0_adj = if is_nori || is_kuigimi || is_tatami {
        5.min(trail0.max(4))
    } else {
        trail0
    };

    let mut cursor = if lead0_adj == 0 {
        0
    } else {
        ((lead0_adj as f64) / cfg.scale).round().max(1.0) as usize
    };
    let last_non_q = moras.iter().rposition(|m| !m.is_q);
    let round_accel = if cfg.mode == TempoMode::Variable {
        ((rate - 1.15) / 0.25).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let opening_poise = if cfg.mode == TempoMode::Variable && rate < 1.12 {
        ((1.12 - rate) / 0.14).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut out = Vec::with_capacity(moras.len());

    for (i, m) in moras.iter().enumerate() {
        let c = m.clause_idx;
        let u = if num_clauses > 1 {
            c as f64 / (num_clauses - 1) as f64
        } else {
            0.0
        };
        if m.gap_before0 > 0 {
            let gap_adj = if is_nori && c == piv && m.pos_in_clause == 0 {
                m.gap_before0
                    .max(((21.0 / rate.max(0.8)).round() as usize).max(14))
            } else if is_tatami {
                ((m.gap_before0 as f64) * (0.98 - 0.22 * u))
                    .round()
                    .max(7.0) as usize
            } else {
                let shabekuri_trim = if is_long_shabekuri { 0.10 * u } else { 0.0 };
                let scaled = ((m.gap_before0 as f64)
                    * (1.0 + 0.18 * opening_poise - 0.24 * round_accel - shabekuri_trim))
                    .round() as usize;
                if m.gap_before0 >= 11 {
                    scaled.max(11)
                } else if m.gap_before0 >= 7 {
                    scaled.max(7)
                } else {
                    scaled.max(1)
                }
            };
            let gap = ((gap_adj as f64) / cfg.scale).round().max(4.0) as usize;
            cursor += gap;
        }

        let rubato = if is_nori {
            if c < piv {
                1.14
            } else {
                0.82
            }
        } else if is_tatami {
            1.04 - 0.19 * u
        } else if is_kuigimi {
            0.90
        } else if is_toboke {
            1.07
        } else if is_boyaki {
            1.10
        } else if is_vcinema {
            1.06
        } else if cfg.mode == TempoMode::Variable && n_moras <= 7 {
            1.05 * (1.0 - 0.04 * round_accel)
        } else if is_long_shabekuri {
            (1.03 - 0.11 * u) * (1.0 - 0.05 * round_accel)
        } else if cfg.mode == TempoMode::Variable && c == 0 && m.pos_in_clause == 0 && num_clauses >= 2 {
            1.05 * (1.0 - 0.05 * round_accel)
        } else {
            1.0 * (1.0 - 0.05 * round_accel)
        };
        let eff = rubato / cfg.scale;
        let (nc, nv) = if m.is_q {
            let min_q = m.nv0.min(3).max(2) as f64;
            (0, ((m.nv0 as f64) * eff).round().max(min_q) as usize)
        } else {
            let nc = if m.nc0 == 0 {
                0
            } else {
                ((m.nc0 as f64) * eff.sqrt())
                    .round()
                    .clamp(1.0, (m.nc0 + 1) as f64) as usize
            };
            let min_nv = m.nv0.min(3).max(1) as f64;
            let mut nv = ((m.nv0 as f64) * eff).round().max(min_nv) as usize;
            if is_boyaki && Some(i) == last_non_q {
                nv += 3;
            } else if (is_kuigimi || is_tatami || (is_nori && c >= piv))
                && Some(i) == last_non_q
                && nv >= 7
            {
                nv -= 1;
            }
            (nc, nv)
        };
        let ts = cursor;
        let tc = ts + nc;
        let te = tc + nv;
        if tc >= te || te > 3000 {
            return None;
        }
        out.push([ts, tc, te, usize::from(m.is_q)]);
        cursor = te;
    }

    let trail = if trail0_adj == 0 {
        0
    } else {
        ((trail0_adj as f64) / cfg.scale).round().max(2.0) as usize
    };
    let total_frames = cursor + trail;
    if total_frames == 0 || total_frames > 3000 {
        return None;
    }
    Some((total_frames, out))
}

fn build_canonical_reading(raw_text: &str, tokens: &[String], expected_moras: usize) -> Option<String> {
    let mut non_pau = 0usize;
    let mut clause_start = true;
    for tok in tokens {
        if tok == "、" {
            clause_start = true;
            continue;
        }
        if clause_start && tok == "ー" {
            return None;
        }
        clause_start = false;
        non_pau += 1;
    }
    if non_pau == 0 || non_pau != expected_moras {
        return None;
    }
    let mut canonical = tokens.concat();
    let trimmed = raw_text.trim_end();
    if trimmed.ends_with(['?', '？']) {
        canonical.push('?');
    } else if trimmed.ends_with(['!', '！']) {
        canonical.push('!');
    }
    Some(canonical)
}

// Populate only the gaps in AKINA's lexicon at worker startup. The station
// score has already normalized long vowels. Preserve the original token for
// masks, timing and captions, including non-standard spellings.
fn station_pairs() -> String {
    use crate::kuda::text::{k2v, small_vowel, Consonant as C};
    use std::fmt::Write;
    let mut js = String::from("const stationPairs = {");
    for base in ('ァ'..='ヶ').filter(|&c| k2v(c).is_some()) {
        for small in ('ァ'..='ヶ').filter(|&c| small_vowel(c).is_some()) {
            let m = decode_mora(&format!("{base}{small}"));
            let hira = |c: char| char::from_u32(c as u32 - 0x60).unwrap();
            let onset = match m.c {
                C::None => "", C::K => "k", C::G => "g", C::S => "s", C::Z => "z",
                C::Sh => "sh", C::J => "j", C::T => "t", C::D => "d", C::Ch => "ch",
                C::Ts => "ts", C::N => "n", C::H => "h", C::F => "f", C::M => "m",
                C::Y => "y", C::R => "r", C::W => "w", C::B => "b", C::P => "p",
            };
            write!(js, "{}{}:[", hira(base), hira(small)).unwrap();
            if !onset.is_empty() {
                write!(js, "'{onset}',").unwrap();
            }
            if m.pal && m.c != C::Y {
                js.push_str("'y',");
            }
            write!(js, "'{}'],", m.v.unwrap().as_str()).unwrap();
        }
    }
    js.push_str("};\n");
    js
}

fn spawn_worker() -> Option<WarmWorker> {
    // Standalone installs without a Genesis release use the same pinned source.
    // A broken installed release must never select a different engine.
    let installed = std::env::var_os("HOME").map(std::path::PathBuf::from)?
        .join(".local/share/nukumi-genesis/engines/Genesis.json").try_exists().ok()?;
    let decoder = if installed {
        concat!("const scoreWorker = true;\n", include_str!("kokoro_start.cjs"))
    } else {
        concat!(include_str!("sparkless_v2.cjs"), "\nconst standalone = module.exports; module.exports = () => standalone;")
    };
    let program = [decoder, &station_pairs(), PROGRAM].concat();
    let mut child = [
        "node",
        "/opt/homebrew/bin/node",
        "/usr/local/bin/node",
        "/usr/bin/node",
    ]
    .iter()
    .find_map(|exe| {
        let mut cmd = Command::new(exe);
        // Never leak broadcast credentials or NODE_OPTIONS into the voice worker.
        cmd.env_clear();
        for key in ["HOME", "PATH"] {
            if let Some(val) = std::env::var_os(key) {
                cmd.env(key, val);
            }
        }
        cmd.args(["-e", BOOT])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })?;

    let mut stdin = child.stdin.take()?;
    let src_bytes = program.as_bytes();
    let len_le = (src_bytes.len() as u32).to_le_bytes();
    if stdin.write_all(&len_le).is_err()
        || stdin.write_all(src_bytes).is_err()
        || stdin.flush().is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    child.stdin = Some(stdin);
    Some(WarmWorker { child })
}

pub(in crate::kuda::synth::talk) fn call_worker(payload: &str) -> Option<Vec<u8>> {
    let limit = if payload.starts_with("FS:") { 3 + (16 + 132 * 3600) * 2 } else { 32768 };
    if payload.len() > limit || payload.contains('\n') {
        return None;
    }
    let start = Instant::now();
    WARM.with(|slot| {
        let mut worker = match slot.take() {
            Some(w) => w,
            None => spawn_worker()?,
        };
        let mut tx = worker.child.stdin.take()?;
        let mut rx = worker.child.stdout.take()?;
        let (send, recv) = mpsc::channel();
        let line = payload.to_string();
        let spawn_res = thread::Builder::new().spawn(move || {
            let io_res = (|| -> std::io::Result<_> {
                tx.write_all(line.as_bytes())?;
                tx.write_all(b"\n")?;
                tx.flush()?;
                let mut hdr = [0u8; 4];
                rx.read_exact(&mut hdr)?;
                let n = u32::from_le_bytes(hdr) as u64;
                if n == 0 || n > MAX_RESPONSE_BYTES {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
                let mut buf = vec![0u8; n as usize];
                rx.read_exact(&mut buf)?;
                Ok((tx, rx, buf))
            })();
            let _ = send.send(io_res);
        });
        if spawn_res.is_err() {
            // `worker` drops here, killing & reaping the child.
            return None;
        }
        let wait_left = REQUEST_TIMEOUT.saturating_sub(start.elapsed());
        match recv.recv_timeout(wait_left) {
            Ok(Ok((tx, rx, body))) => {
                worker.child.stdin = Some(tx);
                worker.child.stdout = Some(rx);
                *slot.borrow_mut() = Some(worker);
                Some(body)
            }
            _ => {
                // Timeout or I/O failure: drop `worker` to kill & reap cleanly.
                None
            }
        }
    })
}

fn format_target_clock_json(total_frames: usize, moras: &[[usize; 4]]) -> String {
    let mut s = String::with_capacity(48 + moras.len() * 18);
    s.push_str("{\"totalFrames\":");
    s.push_str(&total_frames.to_string());
    s.push_str(",\"moras\":[");
    for (i, m) in moras.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push('[');
        s.push_str(&m[0].to_string());
        s.push(',');
        s.push_str(&m[1].to_string());
        s.push(',');
        s.push_str(&m[2].to_string());
        s.push(',');
        s.push_str(&m[3].to_string());
        s.push(']');
    }
    s.push_str("]}");
    s
}

// Both languages receive the same 48 kHz FS01 packet and use the same
// anti-alias filter, level and peak ceiling. Only the score marks differ.
pub(super) fn score_response(req: &str) -> Option<(usize, Vec<[u32; 3]>, Vec<i16>)> {
    let body = call_worker(req)?;
    if body.len() < 9 || body[0] != 1 {
        return None;
    }
    let mora_count = u32::from_le_bytes(body[1..5].try_into().ok()?) as usize;
    let total_frames = u32::from_le_bytes(body[5..9].try_into().ok()?) as usize;
    if !(1..=400).contains(&mora_count) || !(1..=3000).contains(&total_frames) {
        return None;
    }
    let pcm_off = 9 + mora_count * 12;
    let expected_pcm_bytes = total_frames * 480 * 4;
    if body.len() != pcm_off + expected_pcm_bytes {
        return None;
    }

    let marks = body[9..pcm_off].chunks_exact(12).map(|b| {
        let word = |off| u32::from_le_bytes(b[off..off+4].try_into().unwrap());
        [word(0), word(4), word(8)]
    }).collect();
    let wide: Vec<f32> = body[pcm_off..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    if wide.len() != total_frames * 480 || !wide.iter().all(|x| x.is_finite()) {
        return None;
    }
    let y = super::summit::fusion::decimate(&wide, total_frames * 240);
    let peak = y.iter().map(|z| z.abs()).fold(0f32, f32::max);
    if peak < 1e-6 || !y.iter().all(|z| z.is_finite()) {
        return None;
    }
    let live = y.chunks(240).filter(|c| super::level(c) > -46.0).count().max(1);
    let target = -19.0 + 10.0 * (live as f64).log10();
    let scale = 10f32
        .powf(((target - super::level(&y)) / 20.0) as f32)
        .min(0.87 / peak);
    let pcm: Vec<i16> = y.iter().map(|s| (s * scale * 32767.0).round() as i16).collect();

    Some((total_frames, marks, pcm))
}

pub(super) fn render(
    seat_is_pc: bool,
    text: &str,
    base_events: &[MoraEvent],
    base_total_frames: usize,
    voice: VoiceOverride,
    work: &Path,
    targets: &[&str],
) -> Option<TimedUtterance> {
    if base_events.is_empty() || base_events.len() > 360 {
        return None;
    }
    let tokens = parse_moras(text);
    let canonical = build_canonical_reading(text, &tokens, base_events.len())?;
    let noemes = infer_manzai_noemes(text, &tokens);
    let tempo_cfg = load_tempo_config(work);
    let rate = voice.rate.clamp(0.72, 1.65);
    let (target_total_frames, target_moras) =
        build_target_clock(base_events, base_total_frames, noemes, tempo_cfg, rate)?;
    let target_clock_json = format_target_clock_json(target_total_frames, &target_moras);
    let seat_str = if seat_is_pc { "PC" } else { "Mac" };
    let pivot_json = match noemes.pivot_clause {
        Some(idx) => idx.to_string(),
        None => "null".to_string(),
    };
    // The selector can change between short replies. Never reuse a cached
    // response while a private pair is selected, including malformed selectors.
    let local_profile = !work.join("duo_profile.off").exists()
        && std::env::var_os("HOME").is_some_and(|home| {
            Path::new(&home).join(".local/share/nukumi-genesis/duo-pairs/selected").is_file()
        });
    let req = format!(
        "{{\"localProfile\":{local_profile},\"seat\":\"{}\",\"text\":\"{}\",\"moraCount\":{},\"rate\":{:.4},\"hzScale\":{:.4},\"breathScale\":{:.4},\"noemes\":[{},{},{},{},{}],\"pivotClause\":{},\"targetClock\":{}}}",
        seat_str,
        json_escape(&canonical),
        base_events.len(),
        rate,
        voice.hz_scale.clamp(0.85, 1.2),
        voice.breath_scale.clamp(0.8, 1.3),
        noemes.m_ma,
        noemes.m_cut,
        noemes.m_ride,
        noemes.m_pivot,
        noemes.m_terrace,
        pivot_json,
        target_clock_json,
    );

    let cacheable = !local_profile && targets.is_empty() && base_events.len() <= 6
        && !std::env::var_os("HOME").is_some_and(|home|
            Path::new(&home).join(".local/share/nukumi-genesis/engines/Genesis.json").exists());
    if cacheable {
        if let Some(hit) = SHORT_CACHE.with(|c| {
            c.borrow()
                .iter()
                .find(|(k, _)| k == &req)
                .map(|(_, v)| v.to_timed())
        }) {
            return Some(hit);
        }
    }

    let (total_frames, marks, pcm) = score_response(&req)?;
    if marks.len() != base_events.len() { return None; }
    let mora_count = marks.len();
    let mut events = base_events.to_vec();
    let mut mora_starts_ms = Vec::with_capacity(mora_count);
    let mut prev_end = 0usize;
    let mut prev_start: Option<usize> = None;
    for (ev, mark) in events.iter_mut().zip(marks) {
        let [s, c, e] = mark.map(|n| n as usize);
        if s < prev_end || c < s || c >= e || e > total_frames || prev_start.is_some_and(|ps| s <= ps)
        {
            return None;
        }
        prev_start = Some(s);
        prev_end = e;
        ev.a = s as f64 * 0.01;
        ev.c_end = c as f64 * 0.01;
        ev.e = e as f64 * 0.01;
        mora_starts_ms.push((s * 10) as u32);
    }

    let beep_ranges = if targets.is_empty() {
        Vec::new()
    } else {
        let refs: Vec<&MoraEvent> = events.iter().collect();
        mask_ranges(&refs, targets).ok()?
    };

    let out = TimedUtterance {
        sr: 24000,
        pcm,
        voice_route: if seat_is_pc {
            "Genesis / PC / FS01"
        } else {
            "Genesis / Mac / FS01"
        },
        beep_ranges,
        mora_starts_ms,
        mouth: mouth_spans(&events, 0),
    };
    if cacheable {
        SHORT_CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if cache.len() >= SHORT_CACHE_CAP {
                cache.remove(0);
            }
            cache.push((req, CachedUtterance::from_timed(&out)));
        });
    }
    Some(out)
}

// Run the embedded planner, including long-vowel slot expansion, without
// rendering hundreds of WAVs or needing a private voice installation.
#[test]
fn duo_station_pair_contract() {
    use crate::kuda::text::{k2v, small_vowel};
    let mut cases = Vec::new();
    let mut add = |s: String| {
        let tokens = parse_moras(&s);
        let count = tokens.iter().filter(|t| *t != "、").count();
        let input = build_canonical_reading(&s, &tokens, count).unwrap();
        cases.push(format!("['{input}',{count}]"));
    };
    for base in ('ァ'..='ヶ').filter(|&c| k2v(c).is_some()) {
        for small in ('ァ'..='ヶ').filter(|&c| small_vowel(c).is_some()) {
            add(format!("{base}{small}"));
        }
    }
    for phrase in ["ダントィン", "トィトィ、ドェー？", "テャフョ、クァッティ！", "カァ、チィー"] {
        add(phrase.to_owned());
    }
    assert_eq!(cases.len(), 568 + 4);
    let mut node = Command::new("node").arg("-").stdin(Stdio::piped()).spawn().unwrap();
    let mut input = node.stdin.take().unwrap();
    let (planner, _) = PROGRAM.split_once("// Warm newline-JSON").unwrap();
    writeln!(input, "{}{}\nconst cases = [{}];", station_pairs(), planner, cases.join(",")).unwrap();
    input.write_all(r#"
const assert = require("node:assert/strict");
for (const [text,n] of cases) {
  const g = AkinaMod.generate(text, VOICE_LAWS, {
    options:"UAP", speed:1.28, direction:"auto", variants:false,
    link:Boolean(VOICE_LAWS.P?.link), station:true
  });
  assert.ok(extractSourceMoras(g.events,n), text);
}
const phones = t => ResolverMod.kanaToMoras(t)[0].syms;
assert.deepEqual(phones("とぃ"), phones("てぃ"));
assert.deepEqual(phones("くぁ"), ["k","w","a"]);
assert.deepEqual(phones("てゃ"), ["ch","a"]);
})();
"#.as_bytes()).unwrap();
    drop(input);
    assert!(node.wait().unwrap().success());
}
