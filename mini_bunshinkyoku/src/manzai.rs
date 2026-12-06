//! Manzai spool: lines written by the external dual-LLM orchestrator (`duo/spool.py`) for the
//! two local-LLM speakers and optional MC (`司会`).
//!
//! * The orchestrator writes one JSON object per file into `<work>/manzai_spool/`, named
//!   `<seq>.json` (zero-padded, written as `.tmp` then renamed). Fields:
//!   `seq`, `round`, `speaker`, `text` (`字幕` or `字幕｜かな`), `kind` (`llm` | `mc`),
//!   `brain`, optional `model` / `spec` / `machine` / `tok_s` (model id with quant, machine
//!   spec line, machine tag, and measured speed), `topic`, and `role` (`robo` | `maru3` | `mc`):
//!   `role` tells [`crate::roles`] which canvas role moves its mouth and lends its voice.
//! * The air loop takes the lowest `seq` when it is ready for the next line, removes the file,
//!   and answers in `<work>/manzai_ack.jsonl`: `queued` (synthesized and queued), `aired`
//!   (started playing, with `aired_ts_ms` and `dur_ms`), `dropped` (the fuse tripped and
//!   NICE_BOAT fired, or TTS refused the line; the orchestrator stops waiting),
//!   or `skipped` (kill switch).
//! * While lines keep coming, the shelf waits. If nothing new arrives for [`HOLD`] (30 s) the
//!   shelf comes back on its own. With an empty spool the whole thing is inert.
//!
//! Kill switches, each independent, checked about once a second:
//! `MANZAI=0` at start or `<work>/manzai.off` (no manzai lines at all; queued files are
//! drained as `skipped`), and `MANZAI_MC=0` or `<work>/manzai_mc.off` (MC lines only), and
//! `MANZAI_VOICE_MAP=0` or `<work>/manzai_voice_map.off` (ignore the per-line voice overrides).
//!
//! Optional voice overrides carried on each comedian line: `voice_rate` (speaking speed,
//! 1.05 = 5 % faster), `voice_hz_scale` (pitch multiplier) and `voice_breath_scale`
//! (aspiration / breathiness multiplier). The orchestrator computes them as the character's
//! configured good centre plus a small offset, by default once per round from the MC's speed
//! probe (so they stay fixed within a round), optionally from a slow EMA with a per-line step
//! limit. They are applied on top of the speaker's VoiceBank options for that one
//! utterance ([`crate::kuda::apply_voice_override`]); `voices.json` is never rewritten. Values are
//! clamped to [`VOICE_RATE_MIN`]..[`VOICE_RATE_MAX`], [`VOICE_HZ_MIN`]..[`VOICE_HZ_MAX`] and
//! [`VOICE_BREATH_MIN`]..[`VOICE_BREATH_MAX`].
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the shelf waits for the next manzai line before it takes over again.
pub const HOLD: Duration = Duration::from_secs(30);
/// Maximum size of a single spool `.json` file (64 KiB) to prevent OOM DoS.
pub const MAX_SPOOL_BYTES: u64 = 65_536;
/// Spool directory scan interval.
const POLL_EVERY: Duration = Duration::from_millis(200);
const ACK_MAX_BYTES: u64 = 512 * 1024;
const ACK_KEEP_BYTES: u64 = 128 * 1024;
/// Hard clamps for the per-line voice overrides (the orchestrator clamps first, from its config).
/// Kept narrow on purpose: big swings would reveal that every character is the same engine, and
/// each character must stay around its own base voice (丸三つ high, ロボ low, 司会 in between).
pub const VOICE_RATE_MIN: f64 = 0.9;
pub const VOICE_RATE_MAX: f64 = 1.1;
pub const VOICE_HZ_MIN: f64 = 0.95;
pub const VOICE_HZ_MAX: f64 = 1.05;
pub const VOICE_BREATH_MIN: f64 = 0.8;
pub const VOICE_BREATH_MAX: f64 = 1.3;
/// Talking speed for every manzai voice (PC, Mac and the MC), multiplied on top of the per-line
/// override. P asked for a bit faster talk (2026-12-04): there is token headroom to spare.
/// Change it live with `<work>/manzai_speed` (a number such as 1.2), or `MANZAI_TALK_SPEED` at start.
pub const TALK_SPEED_DEFAULT: f64 = 1.15;
pub const TALK_SPEED_MIN: f64 = 0.8;
pub const TALK_SPEED_MAX: f64 = 1.5;

/// Apply the talking speed to a line's override (a line without one gets a speed-only override).
pub fn with_talk_speed(v: Option<VoiceOverride>, speed: f64) -> Option<VoiceOverride> {
    if !speed.is_finite() || (speed - 1.0).abs() < 1e-6 {
        return v;
    }
    let mut o = v.unwrap_or(VoiceOverride { rate: 1.0, hz_scale: 1.0, breath_scale: 1.0 });
    o.rate *= speed.clamp(TALK_SPEED_MIN, TALK_SPEED_MAX);
    Some(o)
}

fn parse_speed(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

/// Per-utterance voice override from the spool (speaking speed and pitch multipliers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceOverride {
    /// Speaking speed: 1.0 = the character's base speed, 1.3 = 30 % faster.
    pub rate: f64,
    /// Pitch multiplier on the character's base hz.
    pub hz_scale: f64,
    /// Breathiness multiplier on the character's base aspiration (`asp` / `asp_mid`).
    pub breath_scale: f64,
}

impl VoiceOverride {
    /// Clamp the values (missing ones = 1.0); `None` if none is a usable number.
    pub fn new(
        rate: Option<f64>,
        hz_scale: Option<f64>,
        breath_scale: Option<f64>,
    ) -> Option<Self> {
        let ok = |v: Option<f64>| v.filter(|x| x.is_finite() && *x > 0.0);
        let (rate, hz, breath) = (ok(rate), ok(hz_scale), ok(breath_scale));
        if rate.is_none() && hz.is_none() && breath.is_none() {
            return None;
        }
        Some(Self {
            rate: rate.unwrap_or(1.0).clamp(VOICE_RATE_MIN, VOICE_RATE_MAX),
            hz_scale: hz.unwrap_or(1.0).clamp(VOICE_HZ_MIN, VOICE_HZ_MAX),
            breath_scale: breath
                .unwrap_or(1.0)
                .clamp(VOICE_BREATH_MIN, VOICE_BREATH_MAX),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Written by a local LLM (checked by the fuse; banned words trip the fuse and fire NICE_BOAT).
    Llm,
    /// MC template line with measured numbers only.
    Mc,
}

impl LineKind {
    /// Source tag used in the air log.
    pub fn src_tag(self) -> &'static str {
        match self {
            LineKind::Llm => "manzai_llm",
            LineKind::Mc => "manzai_mc",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManzaiLine {
    pub seq: u64,
    pub round: u64,
    pub speaker: String,
    pub text: String,
    pub kind: LineKind,
    pub brain: String,
    pub topic: String,
    /// `robo` / `maru3` / `mc` from the spool (which drawn character speaks this on-air name).
    pub role: String,
    /// Optional per-line voice override (`voice_rate` / `voice_hz_scale`), comedian lines only.
    pub voice: Option<VoiceOverride>,
    /// C.B. detail from the comedian's own machine (all optional; empty = unknown, the lineup uses
    /// its defaults): the model id with quant (`model`), the machine spec line (`spec`), the machine
    /// tag (`machine`: PC / Mac) and the line's measured speed (`tok_s`, 0 = unknown).
    pub model: String,
    pub spec: String,
    pub machine: String,
    pub tok_s: f64,
    /// Where the Chinese part of a comedian line starts, as a fraction (0..=1) of the subtitle
    /// (`zh_start` from the orchestrator). Drives the gong (銅鑼) and the panda. None = no Chinese.
    pub zh_start: Option<f64>,
    /// English flash subtitle for the top centre of the screen (`en` from the orchestrator, written by
    /// the second-stage translation call). Comedian lines only; empty = none. NOT yet inspected: the
    /// air loop runs it through the fuse before use.
    pub en: String,
    /// English word or short phrase from `en` that the translator rendered as the Japanese beep word
    /// (`en_beep` from the orchestrator). Empty = no mapping; the flash is then hidden on a beep line.
    pub en_beep: String,
}

impl ManzaiLine {
    /// 台本 identity for Rust ぬくみ's outfit: one outfit per manzai round.
    pub fn script_id(&self) -> String {
        format!("manzai:{}", self.round)
    }
}

fn env_allows(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        Err(_) => true,
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Minimal JSON escape for the ack lines.
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum FlatJsonVal {
    Str(String),
    Int(u64),
    Num(f64),
    Bool(bool),
    Null,
}

pub const MAX_SPOOL_TEXT_CHARS: usize = 512;

struct FlatJsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> FlatJsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let slice = &self.bytes[self.pos..self.pos + 4];
        if !slice.iter().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let s = std::str::from_utf8(slice).ok()?;
        let val = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b < 0x20 {
                return None;
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u") {
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let combined = 0x10000
                                        + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                    if let Some(ch) = char::from_u32(combined) {
                                        out.push(ch);
                                    }
                                } else {
                                    return None;
                                }
                            } else {
                                return None;
                            }
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return None;
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => return None,
                }
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let c = self.bytes[self.pos];
                    if c == b'"' || c == b'\\' || c < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                out.push_str(&self.input[start..self.pos]);
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<FlatJsonVal> {
        let start = self.pos;
        let mut neg = false;
        if self.peek() == Some(b'-') {
            neg = true;
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return None;
                }
            }
            b'1'..=b'9' => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        if !neg && !is_float {
            if let Ok(u) = s.parse::<u64>() {
                return Some(FlatJsonVal::Int(u));
            }
        }
        let f = s.parse::<f64>().ok()?;
        if !f.is_finite() {
            return None;
        }
        Some(FlatJsonVal::Num(f))
    }

    fn parse_primitive_value(&mut self) -> Option<FlatJsonVal> {
        self.skip_ws();
        match self.peek()? {
            b'"' => self.parse_string().map(FlatJsonVal::Str),
            b'-' | b'0'..=b'9' => self.parse_number(),
            b't' => {
                if self.bytes.get(self.pos..self.pos + 4) == Some(b"true") {
                    self.pos += 4;
                    Some(FlatJsonVal::Bool(true))
                } else {
                    None
                }
            }
            b'f' => {
                if self.bytes.get(self.pos..self.pos + 5) == Some(b"false") {
                    self.pos += 5;
                    Some(FlatJsonVal::Bool(false))
                } else {
                    None
                }
            }
            b'n' => {
                if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") {
                    self.pos += 4;
                    Some(FlatJsonVal::Null)
                } else {
                    None
                }
            }
            // Reject nested objects `{` and arrays `[` as well as any invalid token.
            _ => None,
        }
    }

    fn parse_flat_object(&mut self) -> Option<Vec<(String, FlatJsonVal)>> {
        self.skip_ws();
        if self.peek() != Some(b'{') {
            return None;
        }
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.skip_ws();
            return (self.pos == self.bytes.len()).then_some(entries);
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_primitive_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        self.skip_ws();
        (self.pos == self.bytes.len()).then_some(entries)
    }
}

fn parse_flat_json_object(body: &str) -> Option<Vec<(String, FlatJsonVal)>> {
    FlatJsonParser::new(body).parse_flat_object()
}

fn flat_get<'a>(entries: &'a [(String, FlatJsonVal)], key: &str) -> Option<&'a FlatJsonVal> {
    entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn flat_str(entries: &[(String, FlatJsonVal)], key: &str) -> Option<String> {
    match flat_get(entries, key) {
        Some(FlatJsonVal::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn flat_u64(entries: &[(String, FlatJsonVal)], key: &str) -> Option<u64> {
    match flat_get(entries, key) {
        Some(FlatJsonVal::Int(u)) => Some(*u),
        _ => None,
    }
}

fn flat_f64(entries: &[(String, FlatJsonVal)], key: &str) -> Option<f64> {
    match flat_get(entries, key) {
        Some(FlatJsonVal::Int(u)) => Some(*u as f64),
        Some(FlatJsonVal::Num(f)) if f.is_finite() => Some(*f),
        _ => None,
    }
}

/// String field of a strict flat JSON object (handles standard escapes and `\uXXXX`).
pub fn json_str(obj: &str, field: &str) -> Option<String> {
    let entries = parse_flat_json_object(obj)?;
    flat_str(&entries, field)
}

/// Unsigned integer field of a strict flat JSON object (rejects floats and trailing garbage).
pub fn json_u64(obj: &str, field: &str) -> Option<u64> {
    let entries = parse_flat_json_object(obj)?;
    flat_u64(&entries, field)
}

/// Finite number field of a strict flat JSON object.
pub fn json_f64(obj: &str, field: &str) -> Option<f64> {
    let entries = parse_flat_json_object(obj)?;
    flat_f64(&entries, field)
}

/// Parse one spool file body. `None` = malformed (the file is removed and acked as dropped).
pub fn parse_line(body: &str) -> Option<ManzaiLine> {
    let entries = parse_flat_json_object(body)?;
    let seq = flat_u64(&entries, "seq")?;
    if seq == 0 {
        return None;
    }
    let speaker = flat_str(&entries, "speaker")?.trim().to_string();
    let text = flat_str(&entries, "text")?.trim().to_string();
    if speaker.is_empty()
        || text.is_empty()
        || speaker.chars().count() > 20
        || text.chars().count() > MAX_SPOOL_TEXT_CHARS
    {
        return None;
    }
    let kind = match flat_get(&entries, "kind") {
        None | Some(FlatJsonVal::Null) => LineKind::Llm,
        Some(FlatJsonVal::Str(s)) if s == "mc" => LineKind::Mc,
        Some(FlatJsonVal::Str(s)) if s == "llm" => LineKind::Llm,
        _ => return None,
    };
    Some(ManzaiLine {
        seq,
        round: flat_u64(&entries, "round").unwrap_or(0),
        speaker,
        text,
        kind,
        brain: flat_str(&entries, "brain").unwrap_or_default(),
        topic: flat_str(&entries, "topic").unwrap_or_default(),
        role: flat_str(&entries, "role").unwrap_or_default(),
        model: flat_str(&entries, "model").unwrap_or_default(),
        spec: flat_str(&entries, "spec").unwrap_or_default(),
        machine: flat_str(&entries, "machine").unwrap_or_default(),
        tok_s: flat_f64(&entries, "tok_s")
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0),
        en: if kind == LineKind::Llm {
            flat_str(&entries, "en")
                .map(|t| t.trim().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        },
        en_beep: if kind == LineKind::Llm {
            flat_str(&entries, "en_beep")
                .map(|t| t.trim().to_string())
                .unwrap_or_default()
        } else {
            String::new()
        },
        zh_start: if kind == LineKind::Llm {
            flat_f64(&entries, "zh_start")
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 1.0))
        } else {
            None
        },
        voice: if kind == LineKind::Llm {
            VoiceOverride::new(
                flat_f64(&entries, "voice_rate"),
                flat_f64(&entries, "voice_hz_scale"),
                flat_f64(&entries, "voice_breath_scale"),
            )
        } else {
            None
        },
    })
}

/// Spool reader, ack writer, shelf hold and kill switches for the air loop.
pub struct ManzaiGate {
    spool: PathBuf,
    ack: PathBuf,
    off_file: PathBuf,
    mc_off_file: PathBuf,
    voice_off_file: PathBuf,
    speed_file: PathBuf,
    env_on: bool,
    env_mc_on: bool,
    env_voice_on: bool,
    on: bool,
    mc_on: bool,
    voice_on: bool,
    last_switch_check: Option<Instant>,
    last_poll: Option<Instant>,
    last_line: Option<Instant>,
}

impl ManzaiGate {
    pub fn new(work_dir: &Path) -> Self {
        Self {
            spool: work_dir.join("manzai_spool"),
            ack: work_dir.join("manzai_ack.jsonl"),
            off_file: work_dir.join("manzai.off"),
            mc_off_file: work_dir.join("manzai_mc.off"),
            env_on: env_allows("MANZAI"),
            env_mc_on: env_allows("MANZAI_MC"),
            env_voice_on: env_allows("MANZAI_VOICE_MAP"),
            voice_on: true,
            voice_off_file: work_dir.join("manzai_voice_map.off"),
            speed_file: work_dir.join("manzai_speed"),
            on: true,
            mc_on: true,
            last_switch_check: None,
            last_poll: None,
            last_line: None,
        }
    }

    fn refresh_switches(&mut self, now: Instant) {
        if self
            .last_switch_check
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
        {
            return;
        }
        self.last_switch_check = Some(now);
        self.on = self.env_on && !self.off_file.exists();
        self.mc_on = self.env_mc_on && !self.mc_off_file.exists();
        self.voice_on = self.env_voice_on && !self.voice_off_file.exists();
    }

    /// Talking speed for all manzai voices: `<work>/manzai_speed`, else `MANZAI_TALK_SPEED`,
    /// else [`TALK_SPEED_DEFAULT`]; clamped to [`TALK_SPEED_MIN`]..[`TALK_SPEED_MAX`].
    pub fn talk_speed(&self) -> f64 {
        std::fs::read_to_string(&self.speed_file)
            .ok()
            .and_then(|s| parse_speed(&s))
            .or_else(|| std::env::var("MANZAI_TALK_SPEED").ok().and_then(|s| parse_speed(&s)))
            .unwrap_or(TALK_SPEED_DEFAULT)
            .clamp(TALK_SPEED_MIN, TALK_SPEED_MAX)
    }

    /// Whether per-line voice overrides apply (`MANZAI_VOICE_MAP=0` / `manzai_voice_map.off`).
    pub fn voice_map_on(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.voice_on
    }

    pub fn enabled(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.on
    }

    /// True while the shelf should wait for the next manzai line (a line was taken < HOLD ago).
    pub fn holding(&mut self, now: Instant) -> bool {
        self.refresh_switches(now);
        self.on && self.last_line.is_some_and(|t| now.duration_since(t) < HOLD)
    }

    /// Lowest-seq spool files, sorted.
    fn spool_files(&self) -> Vec<PathBuf> {
        let Ok(rd) = fs::read_dir(&self.spool) else {
            return Vec::new();
        };
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| e.file_type().ok().is_some_and(|ft| ft.is_file()))
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        v.sort();
        v
    }

    /// Next line to air, or `None`. Rate-limited directory scan; inert when the spool is absent.
    pub fn take_next(&mut self, now: Instant) -> Option<ManzaiLine> {
        if self
            .last_poll
            .is_some_and(|t| now.duration_since(t) < POLL_EVERY)
        {
            return None;
        }
        self.last_poll = Some(now);
        self.refresh_switches(now);
        loop {
            let files = self.spool_files();
            let path = files.first()?.clone();
            let seq_from_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let mut raw = Vec::new();
            let read_res = fs::File::open(&path)
                .and_then(|f| f.take(MAX_SPOOL_BYTES + 1).read_to_end(&mut raw));
            if let Err(e) = fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return None;
                }
            }
            let body = match read_res {
                Ok(_) if raw.len() as u64 > MAX_SPOOL_BYTES => {
                    self.ack(seq_from_name, "dropped", "oversized_spool_file", 0, 0);
                    continue;
                }
                Ok(_) => match String::from_utf8(raw) {
                    Ok(s) => s,
                    Err(_) => {
                        self.ack(seq_from_name, "dropped", "invalid_spool_utf8", 0, 0);
                        continue;
                    }
                },
                Err(_) => {
                    self.ack(seq_from_name, "dropped", "malformed_spool_file", 0, 0);
                    continue;
                }
            };
            let Some(line) = parse_line(&body) else {
                self.ack(seq_from_name, "dropped", "malformed_spool_file", 0, 0);
                continue;
            };
            if !self.on {
                self.ack(line.seq, "skipped", "killswitch_manzai", 0, 0);
                continue;
            }
            if line.kind == LineKind::Mc && !self.mc_on {
                self.ack(line.seq, "skipped", "killswitch_manzai_mc", 0, 0);
                continue;
            }
            match line.role.as_str() {
                "robo" => crate::roles::register_cast(&line.speaker, crate::roles::Role::Robo),
                "maru3" => crate::roles::register_cast(&line.speaker, crate::roles::Role::Maru3),
                _ => {}
            }
            self.last_line = Some(now);
            return Some(line);
        }
    }

    /// Append one ack line for the orchestrator.
    pub fn ack(&self, seq: u64, status: &str, reason: &str, aired_ts_ms: u64, dur_ms: u64) {
        let _ = crate::jsonl_io::cap_jsonl_keep_tail(&self.ack, ACK_MAX_BYTES, ACK_KEEP_BYTES);
        let line = format!(
            "{{\"seq\":{},\"status\":\"{}\",\"reason\":\"{}\",\"ts_ms\":{},\"aired_ts_ms\":{},\"dur_ms\":{}}}\n",
            seq,
            json_escape(status),
            json_escape(reason),
            now_ms(),
            aired_ts_ms,
            dur_ms
        );
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.ack) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// Ack every manzai seq that will never air because NICE_BOAT just fired, so the
    /// orchestrator does not wait forever. Each ack is `dropped` with reason
    /// `nice_boat:<reason>`. `seq == 0` is ignored; a seq is written once.
    pub fn ack_cleared_for_nice_boat(&self, seqs: impl IntoIterator<Item = u64>, reason: &str) {
        let why = format!("nice_boat:{}", reason);
        let mut seen = Vec::new();
        for seq in seqs {
            if seq > 0 && !seen.contains(&seq) {
                seen.push(seq);
                self.ack(seq, "dropped", &why, 0, 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_work(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "manzai_test_{}_{}_{}",
            tag,
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("manzai_spool")).unwrap();
        d
    }

    fn put(work: &Path, seq: u64, body: &str) {
        fs::write(
            work.join("manzai_spool").join(format!("{seq:012}.json")),
            body,
        )
        .unwrap();
    }

    #[test]
    fn parses_cb_detail_fields_and_stays_compatible_without_them() {
        let l = parse_line(r#"{"seq":9,"round":1,"speaker":"PC","text":"せやな","kind":"llm","brain":"Qwen4-35B-A3B UD-Q4_K_XL PC","topic":"t","role":"robo","model":"Qwen4-35B-A3B UD-Q4_K_XL","spec":"32GB RAM Gefo4060","machine":"PC","tok_s":23.4}"#).unwrap();
        assert_eq!(l.model, "Qwen4-35B-A3B UD-Q4_K_XL");
        assert_eq!(l.spec, "32GB RAM Gefo4060");
        assert_eq!(l.machine, "PC");
        assert!((l.tok_s - 23.4).abs() < 1e-9);
        let old = parse_line(r#"{"seq":1,"speaker":"司会","text":"はい","kind":"mc","brain":"","topic":"","role":"mc"}"#).unwrap();
        assert_eq!((old.model.as_str(), old.spec.as_str(), old.tok_s), ("", "", 0.0));
    }

    #[test]
    fn zh_start_is_read_for_comedian_lines_only_and_clamped() {
        let l = parse_line(r#"{"seq":1,"speaker":"Mac","text":"ワシ这个ええやろ","kind":"llm","zh_start":0.25}"#).unwrap();
        assert_eq!(l.zh_start, Some(0.25));
        let l = parse_line(r#"{"seq":2,"speaker":"Mac","text":"ワシ这个","kind":"llm","zh_start":1.7}"#).unwrap();
        assert_eq!(l.zh_start, Some(1.0));
        let l = parse_line(r#"{"seq":3,"speaker":"Mac","text":"ふつうやで","kind":"llm"}"#).unwrap();
        assert_eq!(l.zh_start, None);
        let l = parse_line(r#"{"seq":4,"speaker":"司会","text":"次いこか","kind":"mc","zh_start":0.5}"#).unwrap();
        assert_eq!(l.zh_start, None);
    }

    #[test]
    fn parses_spool_lines() {
        let l = parse_line(r#"{"seq":7,"round":2,"speaker":"ロボアンカ","text":"それは冷蔵庫や\u3002","kind":"llm","brain":"Qwen4-35B-A3B","topic":"冷蔵庫"}"#).unwrap();
        assert_eq!(l.seq, 7);
        assert_eq!(l.round, 2);
        assert_eq!(l.speaker, "ロボアンカ");
        assert_eq!(l.text, "それは冷蔵庫や。");
        assert_eq!(l.kind, LineKind::Llm);
        assert_eq!(l.script_id(), "manzai:2");
        assert_eq!(l.en, "");
        assert_eq!(l.en_beep, "");
        let l = parse_line(r#"{"seq":7,"speaker":"Mac","text":"それは冷蔵庫や","kind":"llm","en":" That's a fridge. "}"#).unwrap();
        assert_eq!(l.en, "That's a fridge.");
        assert_eq!(l.en_beep, "");
        let l = parse_line(r#"{"seq":7,"speaker":"Mac","text":"ワシのシノギや","kind":"llm","en":"My fridge sings.","en_beep":" fridge "}"#).unwrap();
        assert_eq!(l.en_beep, "fridge");
        // the MC never carries an English flash
        let l = parse_line(r#"{"seq":7,"speaker":"司会","text":"次いこか","kind":"mc","en":"Next!"}"#).unwrap();
        assert_eq!(l.en, "");
        let mc =
            parse_line(r#"{"seq":8,"speaker":"司会","text":"返しまで1.2秒","kind":"mc"}"#).unwrap();
        assert_eq!(mc.kind, LineKind::Mc);
        assert!(parse_line(r#"{"seq":9,"speaker":"","text":"x"}"#).is_none());
        assert!(parse_line(r#"{"speaker":"司会","text":"x"}"#).is_none());
        assert!(parse_line(r#"{"seq":1,"speaker":"司会","text":"x","kind":"evil"}"#).is_none());
    }

    #[test]
    fn voice_overrides_parse_clamp_and_only_apply_to_comedian_lines() {
        let l = parse_line(r#"{"seq":1,"speaker":"Mac","text":"ワシや","kind":"llm","role":"maru3","voice_rate":1.045,"voice_hz_scale":1.02,"voice_breath_scale":1.1,"voice_tok_s":42.0}"#).unwrap();
        let v = l.voice.unwrap();
        assert!((v.rate - 1.045).abs() < 1e-9 && (v.hz_scale - 1.02).abs() < 1e-9);
        assert!((v.breath_scale - 1.1).abs() < 1e-9);
        // Out-of-range values are clamped, missing ones default to 1.0.
        let l = parse_line(r#"{"seq":2,"speaker":"x","text":"y","kind":"llm","voice_rate":5}"#)
            .unwrap();
        assert_eq!(
            l.voice,
            Some(VoiceOverride {
                rate: VOICE_RATE_MAX,
                hz_scale: 1.0,
                breath_scale: 1.0
            })
        );
        let l =
            parse_line(r#"{"seq":3,"speaker":"x","text":"y","kind":"llm","voice_hz_scale":0.1}"#)
                .unwrap();
        assert_eq!(
            l.voice,
            Some(VoiceOverride {
                rate: 1.0,
                hz_scale: VOICE_HZ_MIN,
                breath_scale: 1.0
            })
        );
        // No fields, garbage, or an MC line: no override.
        assert!(
            parse_line(r#"{"seq":4,"speaker":"x","text":"y","kind":"llm"}"#)
                .unwrap()
                .voice
                .is_none()
        );
        assert!(parse_line(
            r#"{"seq":5,"speaker":"x","text":"y","kind":"llm","voice_rate":"fast"}"#
        )
        .unwrap()
        .voice
        .is_none());
        assert!(parse_line(
            r#"{"seq":6,"speaker":"司会","text":"y","kind":"mc","voice_rate":1.2}"#
        )
        .unwrap()
        .voice
        .is_none());
    }

    #[test]
    fn voice_map_kill_switch_file() {
        let work = tmp_work("voicemap");
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        assert!(g.voice_map_on(t));
        fs::write(work.join("manzai_voice_map.off"), b"").unwrap();
        // Re-checked about once a second.
        assert!(!g.voice_map_on(t + Duration::from_secs(2)));
        fs::remove_file(work.join("manzai_voice_map.off")).unwrap();
        assert!(g.voice_map_on(t + Duration::from_secs(4)));
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn empty_spool_is_inert_and_never_holds_the_shelf() {
        let work = tmp_work("inert");
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        assert!(g.take_next(t).is_none());
        assert!(!g.holding(t));
        // No spool dir at all is inert too.
        let _ = fs::remove_dir_all(work.join("manzai_spool"));
        assert!(g.take_next(t + Duration::from_secs(1)).is_none());
        assert!(!work.join("manzai_ack.jsonl").exists());
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn role_field_registers_renamed_comedians() {
        let work = tmp_work("role");
        put(
            &work,
            1,
            r#"{"seq":1,"round":1,"speaker":"テスト改名まる","text":"ワシや","kind":"llm","role":"maru3"}"#,
        );
        let mut g = ManzaiGate::new(&work);
        let l = g.take_next(Instant::now()).unwrap();
        assert_eq!(l.role, "maru3");
        assert_eq!(
            crate::roles::role_of("テスト改名まる"),
            crate::roles::Role::Maru3
        );
        assert_eq!(crate::roles::voice_key("テスト改名まる"), "ぬくみ");
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn takes_lowest_seq_first_holds_the_shelf_then_releases_after_30s() {
        let work = tmp_work("order");
        put(
            &work,
            2,
            r#"{"seq":2,"round":1,"speaker":"ぬくみ","text":"二番目","kind":"llm"}"#,
        );
        put(
            &work,
            1,
            r#"{"seq":1,"round":1,"speaker":"司会","text":"一番目","kind":"mc"}"#,
        );
        let mut g = ManzaiGate::new(&work);
        let t0 = Instant::now();
        assert_eq!(g.take_next(t0).unwrap().seq, 1);
        assert!(g.take_next(t0).is_none(), "rate-limited scan");
        let t1 = t0 + Duration::from_millis(300);
        assert_eq!(g.take_next(t1).unwrap().seq, 2);
        assert!(g.holding(t1 + Duration::from_secs(29)));
        assert!(
            !g.holding(t1 + Duration::from_secs(31)),
            "shelf comes back after 30 s"
        );
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn kill_switch_files_skip_lines_and_ack_them() {
        let work = tmp_work("kill");
        put(
            &work,
            1,
            r#"{"seq":1,"speaker":"司会","text":"MC","kind":"mc"}"#,
        );
        put(
            &work,
            2,
            r#"{"seq":2,"speaker":"ロボアンカ","text":"ボケ","kind":"llm"}"#,
        );
        fs::write(work.join("manzai_mc.off"), "").unwrap();
        let mut g = ManzaiGate::new(&work);
        let t = Instant::now();
        let l = g.take_next(t).unwrap();
        assert_eq!(l.seq, 2, "MC line skipped by manzai_mc.off");
        put(
            &work,
            3,
            r#"{"seq":3,"speaker":"ぬくみ","text":"ツッコミ","kind":"llm"}"#,
        );
        fs::write(work.join("manzai.off"), "").unwrap();
        let t2 = t + Duration::from_secs(2);
        assert!(g.take_next(t2).is_none());
        assert!(!g.holding(t2), "off releases the shelf at once");
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(ack.contains("\"seq\":1,\"status\":\"skipped\""));
        assert!(ack.contains("\"seq\":3,\"status\":\"skipped\""));
        assert!(fs::read_dir(work.join("manzai_spool"))
            .unwrap()
            .next()
            .is_none());
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn nice_boat_clears_ack_the_tripped_line_and_other_queued_seqs() {
        let work = tmp_work("nb");
        let g = ManzaiGate::new(&work);
        g.ack_cleared_for_nice_boat([7, 0, 8, 7], "banned_word");
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        let lines: Vec<_> = ack.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains(
            "\"seq\":7,\"status\":\"dropped\",\"reason\":\"nice_boat:banned_word\""
        ));
        assert!(lines[1].contains(
            "\"seq\":8,\"status\":\"dropped\",\"reason\":\"nice_boat:banned_word\""
        ));
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn malformed_file_is_removed_and_acked() {
        let work = tmp_work("bad");
        put(&work, 5, "not json");
        let mut g = ManzaiGate::new(&work);
        assert!(g.take_next(Instant::now()).is_none());
        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(
            ack.contains("\"seq\":5,\"status\":\"dropped\",\"reason\":\"malformed_spool_file\"")
        );
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn talk_speed_speeds_up_every_line_and_reads_the_work_file() {
        let none = with_talk_speed(None, 1.15).unwrap();
        assert!((none.rate - 1.15).abs() < 1e-9 && none.hz_scale == 1.0);
        let v = VoiceOverride { rate: 1.05, hz_scale: 1.02, breath_scale: 1.1 };
        let sped = with_talk_speed(Some(v), 1.2).unwrap();
        assert!((sped.rate - 1.26).abs() < 1e-9 && sped.hz_scale == 1.02);
        assert_eq!(with_talk_speed(Some(v), 1.0), Some(v));
        assert_eq!(with_talk_speed(None, 1.0), None);
        let dir = std::env::temp_dir().join(format!("manzai_speed_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let gate = ManzaiGate::new(&dir);
        if std::env::var("MANZAI_TALK_SPEED").is_err() {
            assert_eq!(gate.talk_speed(), TALK_SPEED_DEFAULT);
        }
        std::fs::write(dir.join("manzai_speed"), "1.3\n").unwrap();
        assert_eq!(gate.talk_speed(), 1.3);
        std::fs::write(dir.join("manzai_speed"), "9").unwrap();
        assert_eq!(gate.talk_speed(), TALK_SPEED_MAX);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_line_rejects_seq_zero_floats_nested_objects_and_garbage() {
        for bad in [
            r#"{"seq":0,"speaker":"Mac","text":"hello"}"#,
            r#"{"seq":12.5,"speaker":"Mac","text":"hello"}"#,
            r#"{"seq":12abc,"speaker":"Mac","text":"hello"}"#,
            r#"{"seq":1,"speaker":"Mac","text":"hello","extra":{"kind":"mc"},"kind":"llm"}"#,
            r#"{"seq":1,"speaker":"Mac","text":"hello","tags":[1,2]}"#,
            r#"not even json {"seq":1,"speaker":"Mac","text":"hello"}"#,
            r#"{"seq":1,"speaker":"Mac","text":"hello"} trailing"#,
        ] {
            assert!(parse_line(bad).is_none(), "expected None for: {bad}");
        }
        let ok = parse_line(r#"{"seq":1,"speaker":"Mac","text":"hello\nworld","kind":"llm","tok_s":42.5}"#);
        let line = ok.expect("valid flat JSON must parse");
        assert_eq!(line.seq, 1);
        assert_eq!(line.text, "hello\nworld");
        assert!((line.tok_s - 42.5).abs() < 1e-9);
    }

    #[test]
    fn oversized_and_invalid_utf8_spool_files_are_dropped_and_acked() {
        let work = tmp_work("oversized");
        let spool = work.join("manzai_spool");
        fs::create_dir_all(&spool).unwrap();

        // 1. Oversized (> 64 KiB) spool file
        let big = format!(
            "{{\"seq\":10,\"speaker\":\"Mac\",\"text\":\"{}\"}}",
            "a".repeat((MAX_SPOOL_BYTES as usize) + 128)
        );
        fs::write(spool.join("0000000000000010.json"), big).unwrap();

        // 2. Invalid UTF-8 spool file
        fs::write(spool.join("0000000000000011.json"), [0xFF, 0xFE, 0xFD]).unwrap();

        let mut g = ManzaiGate::new(&work);
        assert!(g.take_next(Instant::now()).is_none());
        assert!(fs::read_dir(&spool).unwrap().next().is_none());

        let ack = fs::read_to_string(work.join("manzai_ack.jsonl")).unwrap();
        assert!(ack.contains("\"seq\":10,\"status\":\"dropped\",\"reason\":\"oversized_spool_file\""));
        assert!(ack.contains("\"seq\":11,\"status\":\"dropped\",\"reason\":\"invalid_spool_utf8\""));
        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn r2_mg2_and_mg4_flat_json_parser_is_linear_and_bounds_text_chars() {
        // Text at exact MAX_SPOOL_TEXT_CHARS succeeds; +1 char is rejected.
        let at_limit = format!(
            "{{\"seq\":1,\"speaker\":\"Mac\",\"text\":\"{}\"}}",
            "あ".repeat(MAX_SPOOL_TEXT_CHARS)
        );
        let parsed = parse_line(&at_limit).expect("text at MAX_SPOOL_TEXT_CHARS must parse");
        assert_eq!(parsed.text.chars().count(), MAX_SPOOL_TEXT_CHARS);

        let over_limit = format!(
            "{{\"seq\":2,\"speaker\":\"Mac\",\"text\":\"{}\"}}",
            "あ".repeat(MAX_SPOOL_TEXT_CHARS + 1)
        );
        assert!(parse_line(&over_limit).is_none(), "text > MAX_SPOOL_TEXT_CHARS must be rejected");

        // Linear-time parse_flat_json_object on ~60 KiB Japanese string (previously ~1s+ O(N^2)).
        let huge_jp = format!(
            "{{\"seq\":3,\"speaker\":\"Mac\",\"text\":\"{}\"}}",
            "あ".repeat(20_000)
        );
        let t0 = Instant::now();
        let entries = parse_flat_json_object(&huge_jp).expect("60 KiB flat JSON must parse");
        assert!(t0.elapsed() < Duration::from_millis(250), "parse_flat_json_object too slow: {:?}", t0.elapsed());
        assert_eq!(flat_str(&entries, "text").unwrap().chars().count(), 20_000);
    }

    #[test]
    fn r2_mg3_directory_named_json_in_spool_does_not_spin_or_flood_ack() {
        let work = tmp_work("dir_entry");
        let spool = work.join("manzai_spool");
        fs::create_dir_all(spool.join("0000000000000001.json")).unwrap();
        // Also place a valid file after the directory to confirm it is still consumed cleanly.
        fs::write(
            spool.join("0000000000000002.json"),
            r#"{"seq":2,"speaker":"Mac","text":"こんにちは"}"#,
        )
        .unwrap();

        let mut g = ManzaiGate::new(&work);
        let line = g.take_next(Instant::now()).expect("valid file after .json dir must be taken");
        assert_eq!(line.seq, 2);
        assert!(!work.join("manzai_ack.jsonl").exists(), "directory entry must not flood ack");
        let _ = fs::remove_dir_all(&work);
    }
}
