//! Live Genesis 132B `FS01` × 31-DOF `VesselOp` × `VesselFlowOp` × 5 Manzai Noemes
//! adapter for the two Osaka Manzai seats (`Mac` = `maru3` ~246 Hz, `PC` = `robo` ~158 Hz).
//!
//! Uses a single stdin-bootstrapped warm Node worker running unmodified
//! `sparkless_v2.cjs` + `genesis_duo.cjs` (0 B human audio, zero process-wide env mutation),
//! streaming `[u32le len][PROGRAM]` once over `stdin` to stay well under Linux
//! `E2BIG` argument limits. Any switch-off, mismatch, or timeout falls back
//! transparently to the pure-Rust `Summit` / `KOE1` path.

use crate::kuda::text::{decode_mora, MoraKind::Pau};
use crate::kuda::{mask_ranges, mouth_spans, parse_moras, MoraEvent, TimedUtterance};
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
    include_str!("sparkless_v2.cjs"),
    "\n",
    include_str!("genesis_duo.cjs")
);

const MAX_RESPONSE_BYTES: u64 = 13 + 400 * 12 + 3000 * 480 * 4;
const REQUEST_TIMEOUT: Duration = Duration::from_millis(6000);

struct WarmWorker {
    child: Child,
}

impl Drop for WarmWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

thread_local! {
    static WARM: RefCell<Option<WarmWorker>> = const { RefCell::new(None) };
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

    if !is_ex && num_clauses <= 2 {
        const DEADPAN_TAILS: &[&str] = &["ダケヤ", "トル", "テルデ", "マシタ"];
        if DEADPAN_TAILS.iter().any(|t| kata.ends_with(t))
            || disp.starts_with("えっ、")
            || disp.starts_with("え？")
            || disp.starts_with("ん？")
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

fn spawn_worker() -> Option<WarmWorker> {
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
    let src_bytes = PROGRAM.as_bytes();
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

fn call_worker(payload: &str) -> Option<Vec<u8>> {
    if payload.len() > 16384 || payload.contains('\n') {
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

pub(super) fn render(
    seat_is_pc: bool,
    text: &str,
    base_events: &[MoraEvent],
    voice: VoiceOverride,
    work: &Path,
    targets: &[&str],
) -> Option<TimedUtterance> {
    if !enabled(seat_is_pc, work) || base_events.is_empty() || base_events.len() > 360 {
        return None;
    }
    let tokens = parse_moras(text);
    let canonical = build_canonical_reading(text, &tokens, base_events.len())?;
    let noemes = infer_manzai_noemes(text, &tokens);
    let seat_str = if seat_is_pc { "PC" } else { "Mac" };
    let pivot_json = match noemes.pivot_clause {
        Some(idx) => idx.to_string(),
        None => "null".to_string(),
    };
    let req = format!(
        "{{\"seat\":\"{}\",\"text\":\"{}\",\"moraCount\":{},\"rate\":{:.4},\"hzScale\":{:.4},\"breathScale\":{:.4},\"noemes\":[{},{},{},{},{}],\"pivotClause\":{}}}",
        seat_str,
        json_escape(&canonical),
        base_events.len(),
        voice.rate.clamp(0.72, 1.65),
        voice.hz_scale.clamp(0.85, 1.2),
        voice.breath_scale.clamp(0.8, 1.3),
        noemes.m_ma,
        noemes.m_cut,
        noemes.m_ride,
        noemes.m_pivot,
        noemes.m_terrace,
        pivot_json,
    );

    let body = call_worker(&req)?;
    if body.len() < 9 || body[0] != 1 {
        return None;
    }
    let mora_count = u32::from_le_bytes(body[1..5].try_into().ok()?) as usize;
    let total_frames = u32::from_le_bytes(body[5..9].try_into().ok()?) as usize;
    if mora_count != base_events.len() || !(1..=3000).contains(&total_frames) {
        return None;
    }
    let pcm_off = 9 + mora_count * 12;
    let expected_pcm_bytes = total_frames * 480 * 4;
    if body.len() != pcm_off + expected_pcm_bytes {
        return None;
    }

    let mut events = base_events.to_vec();
    let mut mora_starts_ms = Vec::with_capacity(mora_count);
    let mut prev_end = 0usize;
    let mut prev_start: Option<usize> = None;
    for (i, ev) in events.iter_mut().enumerate() {
        let off = 9 + i * 12;
        let s = u32::from_le_bytes(body[off..off + 4].try_into().ok()?) as usize;
        let c = u32::from_le_bytes(body[off + 4..off + 8].try_into().ok()?) as usize;
        let e = u32::from_le_bytes(body[off + 8..off + 12].try_into().ok()?) as usize;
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

    Some(TimedUtterance {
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
    })
}
