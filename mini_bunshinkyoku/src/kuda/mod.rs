//! Built-in pure-Rust `tokiko` (KUDA) physical vocal-tract TTS engine,
//! dynamic `voices.json` preset loader (for seamless JS-to-Rust parameter tuning),
//! and strongly-typed mora-span beep range resolver.

pub mod rng;
pub mod score;
pub mod synth;
pub mod text;

use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub use rng::{make_rng, Rng};
pub use score::{MoraEvent, M, MN, MP, MS};
pub use synth::{encode_wav, synth_kuda, KudaOptions, KudaOutput, KudaPreset, PresetParams, SR};
pub use text::{annotate, parse_moras, romaji_to_kata, to_kata, MoraKind};

use crate::audio::SAMPLE_RATE;

/// Collection of per-speaker `KudaOptions` loaded from optional `work/voices.json`.
#[derive(Clone, Debug, Default)]
pub struct VoiceBank {
    overrides: HashMap<String, KudaOptions>,
}

impl VoiceBank {
    /// Load speaker presets from `voices.json` if present. Missing or unreadable file returns defaults.
    pub fn load_optional(path: &Path) -> Self {
        Self::load_layered(&[path])
    }

    /// Layer multiple JSON preset files in order (later files override earlier ones).
    pub fn load_layered(paths: &[&Path]) -> Self {
        let mut overrides: HashMap<String, KudaOptions> = HashMap::new();
        for p in paths {
            let Ok(raw) = fs::read_to_string(p) else {
                continue;
            };
            for (speaker, obj_str) in split_top_level_json_objects(&raw) {
                let mut base = overrides
                    .remove(&speaker)
                    .unwrap_or_else(|| default_speaker_options(&speaker));
                apply_voice_json_fields(&mut base, &obj_str);
                migrate_legacy_nukumi_template(&speaker, &mut base);
                overrides.insert(speaker, base);
            }
        }
        Self { overrides }
    }

    pub fn from_json_str(raw: &str) -> Self {
        let mut overrides = HashMap::new();
        for (speaker, obj_str) in split_top_level_json_objects(raw) {
            let mut base = default_speaker_options(&speaker);
            apply_voice_json_fields(&mut base, &obj_str);
            migrate_legacy_nukumi_template(&speaker, &mut base);
            overrides.insert(speaker, base);
        }
        Self { overrides }
    }

    pub fn options_for(&self, speaker: &str) -> KudaOptions {
        let trimmed = speaker.trim();
        if let Some(exact) = self.overrides.get(trimmed) {
            return exact.clone();
        }
        // A renamed manzai comedian uses the `PC` / `Mac` entry first, then its drawn character's.
        let key = crate::roles::voice_key(trimmed);
        if key != trimmed {
            let seat = match crate::roles::cast_role(trimmed) {
                Some(crate::roles::Role::Robo) => crate::roles::DEFAULT_ROBO_NAME,
                Some(crate::roles::Role::Maru3) => crate::roles::DEFAULT_MARU3_NAME,
                _ => "",
            };
            if let Some(exact) = self.overrides.get(seat) {
                return exact.clone();
            }
            if let Some(exact) = self.overrides.get(key) {
                return exact.clone();
            }
        }
        for (k, v) in &self.overrides {
            if !k.is_empty() && trimmed.contains(k.as_str()) {
                return v.clone();
            }
        }
        default_speaker_options(trimmed)
    }

    /// Synthesizes vocal DNA synced to `デ量`'s visual character gene (`chip` / `plug` / `spirit` / `round`).
    pub fn options_for_with_gene(&self, speaker: &str, gene_spec: &str) -> KudaOptions {
        let mut opts = self.options_for(speaker);
        let trimmed = speaker.trim();
        if gene_spec.trim().is_empty()
            || trimmed.is_empty()
            || trimmed.contains("ぬくみ")
            || trimmed.contains("ロボ")
            || trimmed.contains(crate::roles::MC_NAME)
            || crate::roles::cast_role(trimmed).is_some()
            || self.overrides.contains_key(trimmed)
        {
            return opts;
        }
        let low = gene_spec.to_ascii_lowercase();
        if low.contains("chip") {
            opts.preset = KudaPreset::Genki;
            opts.flat_hz = Some(192.0);
            opts.scoop = Some(0.82);
            opts.rate = Some(1.07);
        } else if low.contains("plug") {
            opts.preset = KudaPreset::Amae;
            opts.flat_hz = Some(160.0);
            opts.smile = Some(0.44);
            opts.rate = Some(0.90);
        } else if low.contains("spirit") || low.contains("diamond") {
            opts.preset = KudaPreset::Amae;
            opts.flat_hz = Some(246.0);
            opts.smile = Some(0.56);
            opts.rate = Some(0.96);
        } else if low.contains("round") {
            opts.preset = KudaPreset::Kawaii;
            opts.flat_hz = Some(222.0);
            opts.smile = Some(0.72);
            opts.rate = Some(1.04);
        }
        opts
    }
}

/// Per-utterance voice override on top of a speaker's VoiceBank options (manzai: tok/s of the
/// line → speaking speed and pitch). `speed` > 1 speaks faster: KudaOptions.rate is a duration
/// multiplier, so it becomes `base_rate / speed`. `hz_scale` multiplies the base pitch (and a
/// flat pitch, if one is set); `breath_scale` multiplies the aspiration noise (`asp`, `asp_mid`).
/// KudaOptions has no single "breathiness" knob; aspiration is the closest. The bank and
/// `voices.json` are not touched.
pub fn apply_voice_override(opts: &mut KudaOptions, speed: f64, hz_scale: f64, breath_scale: f64) {
    let p = opts.preset.defaults();
    if speed.is_finite() && speed > 0.0 {
        let base = opts.rate.unwrap_or(p.rate);
        opts.rate = Some(base / speed);
    }
    if hz_scale.is_finite() && hz_scale > 0.0 {
        let base = opts.hz.unwrap_or(p.hz);
        opts.hz = Some(base * hz_scale);
        if let Some(f) = opts.flat_hz {
            opts.flat_hz = Some(f * hz_scale);
        }
    }
    if breath_scale.is_finite() && breath_scale > 0.0 {
        opts.asp = Some(opts.asp.unwrap_or(p.asp) * breath_scale);
        opts.asp_mid = Some(opts.asp_mid.unwrap_or(p.asp_mid) * breath_scale);
    }
}

pub fn default_speaker_options(speaker: &str) -> KudaOptions {
    // Manzai comedians (PC / Mac, or renamed ones) borrow ロボアンカ's / ぬくみ's voice.
    let speaker = crate::roles::voice_key(speaker);
    let mut opts = KudaOptions {
        sr_out: SAMPLE_RATE,
        seed: 42,
        ..KudaOptions::default()
    };
    if speaker.contains(crate::roles::MC_NAME) {
        // 司会 (着替えぬくみ): between ぬくみ (clear, ~296 Hz) and ロボアンカ (flat 136 Hz).
        opts.preset = KudaPreset::Amae;
        opts.hz = Some(216.0);
        opts.smile = Some(0.48);
        opts.rd_base = Some(1.40);
        opts.rd_tail = Some(2.10);
        opts.scoop = Some(1.30);
        opts.asp = Some(0.040);
        opts.asp_mid = Some(0.110);
        opts.rate = Some(1.04);
    } else if speaker.contains("ロボ") {
        opts.preset = KudaPreset::Genki;
        opts.flat_hz = Some(136.0);
        opts.smile = Some(0.34);
        opts.rd_base = Some(1.92);
        opts.rd_tail = Some(2.68);
        opts.scoop = Some(1.20);
        opts.asp = Some(0.135);
        opts.asp_mid = Some(0.420);
        opts.rate = Some(0.96);
    } else if speaker.contains("ぬくみ") || trimmed_is_empty(speaker) {
        opts.preset = KudaPreset::Clear;
    } else if speaker.contains("視聴者") {
        opts.preset = KudaPreset::Amae;
    } else {
        // Procedural vocal DNA for guest characters (コンセントばあちゃん, BIOSチップ, LLM-spawned guests)
        let mut h: u32 = 2166136261;
        for b in speaker.as_bytes() {
            h ^= *b as u32;
            h = h.wrapping_mul(16777619);
        }
        opts.seed = h.max(1) as i64;
        if speaker.contains("ばあ") || speaker.contains("爺") || speaker.contains("親分") {
            opts.preset = KudaPreset::Amae;
            opts.flat_hz = Some(158.0 + (h % 22) as f64);
            opts.rate = Some(0.90);
            opts.smile = Some(0.42);
        } else if speaker.contains("チップ") || speaker.contains("AI") || speaker.contains("機") {
            opts.preset = KudaPreset::Genki;
            opts.flat_hz = Some(182.0 + (h % 45) as f64);
            opts.scoop = Some(0.85);
            opts.rate = Some(1.06);
        } else {
            opts.preset = match h % 3 {
                0 => KudaPreset::Genki,
                1 => KudaPreset::Amae,
                _ => KudaPreset::Kawaii,
            };
            opts.flat_hz = Some(165.0 + (h % 95) as f64);
            opts.smile = Some(0.35 + ((h >> 8) % 45) as f64 * 0.01);
            opts.rate = Some(0.92 + ((h >> 16) % 20) as f64 * 0.01);
        }
    }
    opts
}

fn trimmed_is_empty(s: &str) -> bool {
    s.trim().is_empty()
}

/// Synthesize 24 kHz mono `i16` PCM and resolve `[start_ms, end_ms]` spans for every `beep_readings` entry.
/// Fails closed if `spoken_kana` has no pronounceable moras or if any `beep_readings` target cannot be aligned.
pub fn synth_utterance_pcm(
    spoken_kana: &str,
    opts: &KudaOptions,
    beep_readings: &[&str],
) -> Result<(u32, Vec<i16>, Vec<(u32, u32)>), String> {
    let t = synth_utterance_timed(spoken_kana, opts, beep_readings)?;
    Ok((t.sr, t.pcm, t.beep_ranges))
}

/// PCM plus per-mora onsets (ms, on the same trimmed timeline as `pcm`).
pub struct TimedUtterance {
    pub sr: u32,
    pub pcm: Vec<i16>,
    pub beep_ranges: Vec<(u32, u32)>,
    pub mora_starts_ms: Vec<u32>,
    /// Mouth shapes over the same timeline, for lip-sync (Rust ぬくみ).
    pub mouth: Vec<MouthSpan>,
}

/// One mouth shape on the spoken timeline (ms). `shape` is a Canvasぬくみ key:
/// a/i/u/e/o vowels, `n` closed lips, `-` rest, or a consonant mouth (f w s sh t r).
/// `depth` < 1 opens the mouth less (k/g/h/y consonants, devoiced vowels).
#[derive(Clone, Debug, PartialEq)]
pub struct MouthSpan {
    pub start_ms: u32,
    pub end_ms: u32,
    pub shape: &'static str,
    pub depth: f32,
}

fn consonant_mouth(c: text::Consonant) -> Option<&'static str> {
    use text::Consonant as C;
    match c {
        C::F => Some("f"),
        C::W => Some("w"),
        C::S | C::Z | C::Ts => Some("s"),
        C::Sh | C::Ch | C::J => Some("sh"),
        C::T | C::D | C::N => Some("t"),
        C::R => Some("r"),
        C::M | C::B | C::P => Some("n"),
        C::K | C::G | C::H | C::Y | C::None => None,
    }
}

/// Mouth spans for the spoken (non-pause) events, shifted by `trim_ms`.
pub fn mouth_spans(events: &[MoraEvent], trim_ms: u32) -> Vec<MouthSpan> {
    let ms = |t: f64| ((t * 1000.0).floor().max(0.0) as u32).saturating_sub(trim_ms);
    let mut out = Vec::new();
    for ev in events.iter().filter(|e| e.kind != MoraKind::Pau && !e.raw.is_empty()) {
        let (a, c_end, e) = (ms(ev.a), ms(ev.c_end), ms(ev.e));
        match ev.kind {
            MoraKind::N | MoraKind::Q => {
                out.push(MouthSpan { start_ms: a, end_ms: e.max(a + 1), shape: "n", depth: 1.0 });
            }
            _ => {
                let vowel = ev.v.map(|v| v.as_str()).unwrap_or("-");
                let depth = if ev.devoiced { 0.4 } else { 1.0 };
                if c_end > a {
                    let (shape, d) = match consonant_mouth(ev.c) {
                        Some(s) => (s, 1.0),
                        None => (vowel, 0.55),
                    };
                    out.push(MouthSpan { start_ms: a, end_ms: c_end, shape, depth: d * depth });
                }
                out.push(MouthSpan { start_ms: c_end.max(a), end_ms: e.max(c_end + 1), shape: vowel, depth });
            }
        }
    }
    out
}

pub const MAX_MORA_COUNT: usize = 512;

pub fn synth_utterance_timed(
    spoken_kana: &str,
    opts: &KudaOptions,
    beep_readings: &[&str],
) -> Result<TimedUtterance, String> {
    let check_moras: Vec<String> = parse_moras(spoken_kana)
        .into_iter()
        .filter(|m| m != "、")
        .collect();
    if check_moras.is_empty() {
        return Err("empty_phonetic_moras".to_string());
    }
    if check_moras.len() > MAX_MORA_COUNT {
        return Err("utterance_too_long".to_string());
    }

    let out = synth_kuda(spoken_kana, opts);
    let mut pcm = Vec::with_capacity(out.samples.len());
    for &s in &out.samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        pcm.push(v);
    }

    let spoken_events: Vec<&MoraEvent> = out
        .events
        .iter()
        .filter(|ev| ev.kind != MoraKind::Pau && !ev.raw.is_empty())
        .collect();

    let mut beep_ranges = Vec::new();
    for &target in beep_readings {
        let needle: Vec<String> = parse_moras(target)
            .into_iter()
            .filter(|m| m != "、")
            .collect();
        if needle.is_empty() {
            return Err("empty_beep_target".to_string());
        }
        let mut matched_this_target = false;
        if needle.len() <= spoken_events.len() {
            for i in 0..=(spoken_events.len() - needle.len()) {
                if let Some(end) = match_beep_span(&spoken_events, i, &needle) {
                    let s_ms = ((spoken_events[i].a * 1000.0).floor() as i64 - 18).max(0) as u32;
                    let e_ms = ((spoken_events[end].e * 1000.0).ceil() as i64 + 28)
                        .max((s_ms as i64) + 1) as u32;
                    beep_ranges.push((s_ms, e_ms));
                    matched_this_target = true;
                }
            }
        }
        if !matched_this_target {
            return Err(format!("beep_splice_miss:{}", target));
        }
    }

    // Trim excess leading dead silence beyond 40ms so voice & lip-sync start on the exact frame
    // the subtitle card appears, keeping `beep_ranges` shifted by the exact trimmed duration.
    let first_sound = pcm.iter().position(|&s| s.unsigned_abs() > 24).unwrap_or(0);
    let keep_lead = ((out.sr as usize) * 40) / 1000;
    let mut applied_trim_ms = 0u32;
    if first_sound > keep_lead {
        let trim_samples = first_sound - keep_lead;
        let trim_ms = ((trim_samples as u64) * 1000 / (out.sr as u64)) as u32;
        let can_trim = beep_ranges.iter().all(|&(s, _)| s >= trim_ms);
        if can_trim {
            pcm.drain(..trim_samples);
            applied_trim_ms = trim_ms;
            for (s, e) in &mut beep_ranges {
                *s -= trim_ms;
                *e = e.saturating_sub(trim_ms).max(*s + 1);
            }
        }
    }

    let mora_starts_ms = spoken_events
        .iter()
        .map(|ev| ((ev.a * 1000.0).floor().max(0.0) as u32).saturating_sub(applied_trim_ms))
        .collect();
    let mouth = mouth_spans(&out.events, applied_trim_ms);

    Ok(TimedUtterance {
        sr: out.sr,
        pcm,
        beep_ranges,
        mora_starts_ms,
        mouth,
    })
}

fn is_bare_vowel(d: &text::DecodedMora) -> bool {
    d.kind == MoraKind::Cv && d.c == text::Consonant::None && d.v.is_some() && !d.pal
}

fn vowel_continues_prev(prev: Option<text::Vowel>, cur: Option<text::Vowel>) -> bool {
    match (prev, cur) {
        (Some(a), Some(b)) if a == b => true,
        (Some(text::Vowel::O), Some(text::Vowel::U))
        | (Some(text::Vowel::E), Some(text::Vowel::I)) => true,
        _ => false,
    }
}

/// Match `needle` against `spoken_events` starting at `start`, returning the inclusive end index
/// in `spoken_events`. When a needle mora is `Long` (or a bare vowel continuing the preceding
/// mora's vowel) or `Q`, allow consuming 1 or more consecutive elongated `Long`/continuing-vowel
/// (or `Q`) spoken events so elongated BEEP words (`すじをとーーす`, `すじをとおおす`) splice
/// across the entire elongated span.
fn match_beep_span(
    spoken_events: &[&MoraEvent],
    start: usize,
    needle: &[String],
) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut si = start;
    let mut prev_needle_vowel: Option<text::Vowel> = None;
    let mut prev_spoken_vowel: Option<text::Vowel> = None;
    for nj in needle {
        if si >= spoken_events.len() {
            return None;
        }
        let spoken_raw = &spoken_events[si].raw;
        if !mora_matches(spoken_raw, nj) {
            return None;
        }
        let dt = text::decode_mora(nj);
        let ds = text::decode_mora(spoken_raw);
        let needle_is_long =
            dt.kind == MoraKind::Long || (is_bare_vowel(&dt) && vowel_continues_prev(prev_needle_vowel, dt.v));
        let needle_is_q = dt.kind == MoraKind::Q;

        if !(ds.kind == MoraKind::Long
            || (is_bare_vowel(&ds) && vowel_continues_prev(prev_spoken_vowel, ds.v)))
        {
            prev_spoken_vowel = match ds.kind {
                MoraKind::Q | MoraKind::N => None,
                _ => ds.v,
            };
        }
        si += 1;

        if needle_is_long {
            while si < spoken_events.len() {
                let next_ds = text::decode_mora(&spoken_events[si].raw);
                if next_ds.kind == MoraKind::Long
                    || (is_bare_vowel(&next_ds) && vowel_continues_prev(prev_spoken_vowel, next_ds.v))
                {
                    si += 1;
                } else {
                    break;
                }
            }
        } else if needle_is_q {
            while si < spoken_events.len()
                && text::decode_mora(&spoken_events[si].raw).kind == MoraKind::Q
            {
                si += 1;
            }
        }

        if !needle_is_long {
            prev_needle_vowel = match dt.kind {
                MoraKind::Q | MoraKind::N => None,
                _ => dt.v,
            };
        }
    }
    Some(si - 1)
}

fn mora_matches(spoken: &str, target: &str) -> bool {
    if spoken == target {
        return true;
    }
    if matches!((spoken, target), ("ワ", "ハ") | ("ハ", "ワ")) {
        return true;
    }
    let ds = text::decode_mora(spoken);
    let dt = text::decode_mora(target);
    if ds.kind == dt.kind && ds.c == dt.c && ds.v == dt.v && ds.pal == dt.pal {
        return true;
    }
    (ds.kind == MoraKind::Long && is_bare_vowel(&dt))
        || (dt.kind == MoraKind::Long && is_bare_vowel(&ds))
}

fn split_top_level_json_objects(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] != b'{' {
        i += 1;
    }
    if i >= bytes.len() {
        return out;
    }
    i += 1;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        let Some((key, next_i)) = parse_json_string_at(raw, i) else {
            break;
        };
        i = next_i;
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b':') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'{' {
            break;
        }
        let obj_start = i;
        let mut depth = 0usize;
        let mut in_str = false;
        let mut esc = false;
        while i < bytes.len() {
            let b = bytes[i];
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
            } else if b == b'"' {
                in_str = true;
            } else if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    i += 1;
                    break;
                }
            }
            i += 1;
        }
        if depth == 0 {
            out.push((key, raw[obj_start..i].to_string()));
        }
    }
    out
}

fn parse_json_string_at(s: &str, start_quote: usize) -> Option<(String, usize)> {
    if s.as_bytes().get(start_quote).copied() != Some(b'"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = s[start_quote + 1..].char_indices();
    while let Some((off, ch)) = chars.next() {
        if ch == '\\' {
            if let Some((_, esc_ch)) = chars.next() {
                out.push(esc_ch);
            }
        } else if ch == '"' {
            return Some((out, start_quote + 1 + off + 1));
        } else {
            out.push(ch);
        }
    }
    None
}

fn extract_str_field(obj: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let pos = obj.find(&pat)?;
    let rest = &obj[pos + pat.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let (val, _) = parse_json_string_at(after, 0)?;
    Some(val)
}

fn extract_num_field(obj: &str, keys: &[&str]) -> Option<f64> {
    for &key in keys {
        let pat = format!("\"{}\"", key);
        let Some(pos) = obj.find(&pat) else {
            continue;
        };
        let rest = &obj[pos + pat.len()..];
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let after = rest[colon + 1..].trim_start();
        if after.starts_with("null") {
            continue;
        }
        let end = after
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
            .unwrap_or(after.len());
        if end > 0 {
            if let Ok(v) = after[..end].parse::<f64>() {
                return Some(v);
            }
        }
    }
    None
}

fn extract_bool_field(obj: &str, keys: &[&str]) -> Option<bool> {
    for &key in keys {
        let pat = format!("\"{}\"", key);
        let Some(pos) = obj.find(&pat) else {
            continue;
        };
        let rest = &obj[pos + pat.len()..];
        let Some(colon) = rest.find(':') else {
            continue;
        };
        let after = rest[colon + 1..].trim_start();
        if after.starts_with("true") {
            return Some(true);
        } else if after.starts_with("false") {
            return Some(false);
        }
    }
    None
}

fn reset_preset_overrides(opts: &mut KudaOptions) {
    opts.hz = None;
    opts.smile = None;
    opts.rd_base = None;
    opts.rd_tail = None;
    opts.scoop = None;
    opts.asp = None;
    opts.asp_mid = None;
    opts.rate = None;
    opts.epi_len = None;
    opts.epi_area = None;
    opts.mp_len = None;
    opts.sin_on_nasal = None;
    opts.wall_loss = None;
    opts.cheek_loss = None;
    opts.epi_loss = None;
    opts.flesh_yield = None;
    opts.rg_closed = None;
    opts.rg_open_drop = None;
    opts.oq_floor = None;
    opts.closure_sharpness = None;
    opts.return_time_scale = None;
    opts.chink_scale = None;
    opts.jitter_scale = None;
    opts.visc_alpha = None;
    opts.room_scale = None;
    opts.vowel_contrast = None;
    opts.clear_artic = None;
    opts.phar_open = None;
    opts.epi_flare = None;
    opts.orifice_visc = None;
    opts.neck_rad = None;
    opts.thorax_rad = None;
    opts.sync_asp = None;
    opts.epi_sway = None;
    opts.accent_lung = None;
    opts.agc_depth = None;
    opts.mucosal_ring = None;
    opts.mucosal_detune = None;
    opts.mucosal_direct = None;
    opts.mucosal_drive = None;
    opts.mucosal_fb = None;
    opts.mucosal_cutoff_hz = None;
    opts.mucosal_octave = None;
    opts.mucosal_third = None;
    opts.mucosal_attack_ms = None;
    opts.chest_body = None;
    opts.voice_attack_ms = None;
    opts.flute_mode = None;
    opts.flute_bias = None;
    opts.flute_chiff = None;
    opts.flute_vib = None;
    opts.wood_pole = None;
    opts.homorganic_lab = None;
}

fn apply_voice_json_fields(opts: &mut KudaOptions, obj: &str) {
    if let Some(p_str) = extract_str_field(obj, "preset") {
        if let Some(p) = KudaPreset::from_name(p_str.trim()) {
            if opts.preset != p {
                reset_preset_overrides(opts);
                opts.preset = p;
            }
        }
    }
    if let Some(v) = extract_num_field(obj, &["hz"]) {
        opts.hz = Some(v);
    }
    if obj.contains("\"flat_hz\":null") || obj.contains("\"flat_hz\": null") || obj.contains("\"flatHz\":null") || obj.contains("\"flatHz\": null") {
        opts.flat_hz = None;
    } else if let Some(v) = extract_num_field(obj, &["flat_hz", "flatHz"]) {
        opts.flat_hz = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["smile"]) {
        opts.smile = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["rd_base", "rdBase"]) {
        opts.rd_base = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["rd_tail", "rdTail"]) {
        opts.rd_tail = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["scoop"]) {
        opts.scoop = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["asp"]) {
        opts.asp = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["asp_mid", "aspMid"]) {
        opts.asp_mid = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["rate"]) {
        opts.rate = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["bern_s", "bernS"]) {
        opts.bern_s = v;
    }
    if let Some(v) = extract_num_field(obj, &["pau_s", "pauS"]) {
        opts.pau_s = v;
    }
    if let Some(v) = extract_num_field(obj, &["seed"]) {
        opts.seed = v as i64;
    }
    if let Some(v) = extract_num_field(obj, &["epi_len", "epiLen"]) {
        opts.epi_len = Some((v.round() as isize).clamp(4, 12) as usize);
    }
    if let Some(v) = extract_num_field(obj, &["epi_area", "epiArea"]) {
        opts.epi_area = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mp_len", "mpLen"]) {
        opts.mp_len = Some((v.round() as isize).clamp(1, 8) as usize);
    }
    if let Some(b) = extract_bool_field(obj, &["sin_on_nasal", "sinOnNasal"]) {
        opts.sin_on_nasal = Some(b);
    }
    if let Some(v) = extract_num_field(obj, &["wall_loss", "wallLoss"]) {
        opts.wall_loss = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["cheek_loss", "cheekLoss"]) {
        opts.cheek_loss = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["epi_loss", "epiLoss"]) {
        opts.epi_loss = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["flesh_yield", "fleshYield"]) {
        opts.flesh_yield = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["rg_closed", "rgClosed"]) {
        opts.rg_closed = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["rg_open_drop", "rgOpenDrop"]) {
        opts.rg_open_drop = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["oq_floor", "oqFloor"]) {
        opts.oq_floor = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["closure_sharpness", "closureSharpness"]) {
        opts.closure_sharpness = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["return_time_scale", "returnTimeScale"]) {
        opts.return_time_scale = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["chink_scale", "chinkScale"]) {
        opts.chink_scale = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["jitter_scale", "jitterScale"]) {
        opts.jitter_scale = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["visc_alpha", "viscAlpha"]) {
        opts.visc_alpha = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["room_scale", "roomScale"]) {
        opts.room_scale = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["vowel_contrast", "vowelContrast"]) {
        opts.vowel_contrast = Some(v);
    }
    if let Some(b) = extract_bool_field(obj, &["clear_artic", "clearArtic"]) {
        opts.clear_artic = Some(b);
    }
    if let Some(v) = extract_num_field(obj, &["phar_open", "pharOpen"]) {
        opts.phar_open = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["epi_flare", "epiFlare"]) {
        opts.epi_flare = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["orifice_visc", "orificeVisc"]) {
        opts.orifice_visc = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["neck_rad", "neckRad"]) {
        opts.neck_rad = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["thorax_rad", "thoraxRad"]) {
        opts.thorax_rad = Some(v);
    }
    if let Some(b) = extract_bool_field(obj, &["sync_asp", "syncAsp"]) {
        opts.sync_asp = Some(b);
    }
    if let Some(v) = extract_num_field(obj, &["epi_sway", "epiSway"]) {
        opts.epi_sway = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["accent_lung", "accentLung"]) {
        opts.accent_lung = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["agc_depth", "agcDepth"]) {
        opts.agc_depth = Some(v);
    }
    if let Some(b) = extract_bool_field(obj, &["mucosal_ring", "mucosalRing"]) {
        opts.mucosal_ring = Some(b);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_detune", "mucosalDetune"]) {
        opts.mucosal_detune = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_direct", "mucosalDirect"]) {
        opts.mucosal_direct = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_drive", "mucosalDrive"]) {
        opts.mucosal_drive = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_fb", "mucosalFb"]) {
        opts.mucosal_fb = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_cutoff_hz", "mucosalCutoffHz"]) {
        opts.mucosal_cutoff_hz = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_octave", "mucosalOctave"]) {
        opts.mucosal_octave = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_third", "mucosalThird"]) {
        opts.mucosal_third = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["mucosal_attack_ms", "mucosalAttackMs"]) {
        opts.mucosal_attack_ms = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["chest_body", "chestBody"]) {
        opts.chest_body = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["voice_attack_ms", "voiceAttackMs"]) {
        opts.voice_attack_ms = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["flute_mode", "fluteMode"]) {
        opts.flute_mode = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["flute_bias", "fluteBias"]) {
        opts.flute_bias = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["flute_chiff", "fluteChiff"]) {
        opts.flute_chiff = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["flute_vib", "fluteVib"]) {
        opts.flute_vib = Some(v);
    }
    if let Some(v) = extract_num_field(obj, &["wood_pole", "woodPole"]) {
        opts.wood_pole = Some(v);
    }
    if let Some(b) = extract_bool_field(obj, &["homorganic_lab", "homorganicLab"]) {
        opts.homorganic_lab = Some(b);
    }
}

/// Follow the current Carbon v0.2.4 source settings when a local copy still uses old stock values.
fn migrate_legacy_nukumi_template(speaker: &str, opts: &mut KudaOptions) {
    let eq = |a: Option<f64>, b: f64| a.map(|v| (v - b).abs() < 1e-9).unwrap_or(false);
    let old_kawaii = opts.preset == KudaPreset::Kawaii
        && eq(opts.rd_base, 1.40) && eq(opts.rd_tail, 2.14)
        && eq(opts.asp, 0.044) && eq(opts.asp_mid, 0.178);
    let old_clear_v014 = opts.preset == KudaPreset::Clear
        && eq(opts.rd_base, 1.28) && eq(opts.rd_tail, 1.96)
        && eq(opts.asp, 0.020) && eq(opts.asp_mid, 0.058);
    let old_clear_v018 = opts.preset == KudaPreset::Clear
        && eq(opts.rd_base, 1.24) && eq(opts.rd_tail, 1.92)
        && eq(opts.asp, 0.030) && eq(opts.asp_mid, 0.090);
    let old_carbon_v021 = opts.preset == KudaPreset::Clear
        && eq(opts.rd_base, 1.36) && eq(opts.rd_tail, 2.02)
        && eq(opts.asp, 0.024) && eq(opts.asp_mid, 0.068)
        && eq(opts.voice_attack_ms, 74.0);
    if speaker.contains("ぬくみ") && (old_kawaii || old_clear_v014 || old_clear_v018 || old_carbon_v021)
        && opts.flat_hz.is_none() && eq(opts.hz, 296.0) && eq(opts.smile, 0.54)
        && eq(opts.scoop, 1.54) && eq(opts.rate, 1.00)
    {
        opts.preset = KudaPreset::Clear;
        let p = KudaPreset::Clear.defaults();
        opts.smile = Some(p.smile);
        opts.rd_base = Some(p.rd_base);
        opts.rd_tail = Some(p.rd_tail);
        opts.asp = Some(p.asp);
        opts.asp_mid = Some(p.asp_mid);
        opts.voice_attack_ms = Some(p.voice_attack_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_override_scales_speed_and_pitch_on_top_of_the_bank_voice() {
        let base = default_speaker_options("ロボアンカ");
        let p = base.preset.defaults();
        let (r0, h0) = (base.rate.unwrap_or(p.rate), base.hz.unwrap_or(p.hz));
        let a0 = base.asp.unwrap_or(p.asp);
        let mut fast = base.clone();
        apply_voice_override(&mut fast, 1.25, 1.1, 1.4);
        assert!((fast.rate.unwrap() - r0 / 1.25).abs() < 1e-9);
        assert!((fast.hz.unwrap() - h0 * 1.1).abs() < 1e-9);
        assert!((fast.asp.unwrap() - a0 * 1.4).abs() < 1e-9);
        let mut same = base.clone();
        apply_voice_override(&mut same, 1.0, 1.0, 1.0);
        assert!((same.rate.unwrap() - r0).abs() < 1e-9 && (same.hz.unwrap() - h0).abs() < 1e-9);
        assert!((same.asp.unwrap() - a0).abs() < 1e-9);
        // Faster speech is shorter audio.
        let text = "ボクは、きょうも、げんきです";
        let slow_opts = {
            let mut o = base.clone();
            apply_voice_override(&mut o, 0.8, 0.9, 1.0);
            o
        };
        let a = synth_utterance_timed(text, &fast, &[]).expect("fast");
        let b = synth_utterance_timed(text, &slow_opts, &[]).expect("slow");
        assert!(a.pcm.len() < b.pcm.len(), "{} vs {}", a.pcm.len(), b.pcm.len());
        // The bank options themselves are untouched (a fresh copy is still the base voice).
        let again = default_speaker_options("ロボアンカ");
        assert_eq!(again.rate, base.rate);
        assert_eq!(again.hz, base.hz);
    }

    #[test]
    fn timed_synth_reports_mouth_shapes_for_lip_sync() {
        let opts = default_speaker_options("ぬくみ");
        let text = "ふわっと、すしを、たべます";
        let t = synth_utterance_timed(text, &opts, &[]).expect("synth");
        let total_ms = (t.pcm.len() as u64 * 1000 / t.sr as u64) as u32;
        assert!(t.mouth.len() >= t.mora_starts_ms.len());
        assert!(t.mouth.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
        assert!(t.mouth.iter().all(|m| m.start_ms < m.end_ms && m.start_ms <= total_ms + 50));
        let shapes: Vec<&str> = t.mouth.iter().map(|m| m.shape).collect();
        for want in ["f", "u", "w", "a", "s", "i", "o", "t", "e", "n"] {
            assert!(shapes.contains(&want), "{want} missing from {shapes:?}");
        }
    }

    #[test]
    fn timed_synth_reports_monotone_mora_onsets_inside_clip() {
        let opts = default_speaker_options("ロボ");
        let text = "きっちり、すじを、とおすのだ！";
        let t = synth_utterance_timed(text, &opts, &[]).expect("synth");
        let total_ms = (t.pcm.len() as u64 * 1000 / t.sr as u64) as u32;
        assert!(!t.mora_starts_ms.is_empty());
        assert!(t.mora_starts_ms.windows(2).all(|w| w[0] <= w[1]));
        assert!(t.mora_starts_ms.iter().all(|&ms| ms < total_ms));
    }

    #[test]
    fn resolves_beep_span_even_across_comma_pause_and_rejects_partial_miss() {
        let opts = default_speaker_options("ロボ");
        // Previously broke in JS kuda_say.mjs because ev.kind === "pau" was compared to "pause"
        let (sr, pcm, ranges) =
            synth_utterance_pcm("きっちり、すじを、とおすのだ！", &opts, &["すじをとおす"])
                .expect("should synth and align across comma pause");
        assert_eq!(sr, 24_000);
        assert!(pcm.len() > 24_000);
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].1 > ranges[0].0);

        // If 2 beep words are required and 1 is missing from spoken_kana, must fail closed
        let miss = synth_utterance_pcm("きょうのしのぎなのだ", &opts, &["しのぎ", "かちこみ"]);
        assert!(miss.is_err());
    }

    #[test]
    fn loads_js_tuned_voice_parameters_from_json() {
        let js_export = r#"{
            "ぬくみ": { "preset": "kawaii", "hz": 312.5, "smile": 0.62, "rdBase": 1.48, "rate": 0.98 },
            "ロボ": { "preset": "genki", "flatHz": 198.0, "scoop": 1.1 }
        }"#;
        let bank = VoiceBank::from_json_str(js_export);
        let nukumi = bank.options_for("ぬくみ");
        assert_eq!(nukumi.preset, KudaPreset::Kawaii);
        assert_eq!(nukumi.hz, Some(312.5));
        assert_eq!(nukumi.smile, Some(0.62));
        assert_eq!(nukumi.rd_base, Some(1.48));
        assert_eq!(nukumi.rate, Some(0.98));

        let robo = bank.options_for("ロボ");
        assert_eq!(robo.flat_hz, Some(198.0));
        assert_eq!(robo.scoop, Some(1.1));
        assert_eq!(robo.rd_base, Some(1.92));
        assert!(robo.voice_attack_ms.is_none());

        let tuned = VoiceBank::from_json_str(
            r#"{ "ぬくみ": { "preset": "clear", "voiceAttackMs": 40, "agcDepth": 0.1, "syncAsp": false } }"#,
        );
        let clear = tuned.options_for("ぬくみ");
        assert_eq!(clear.voice_attack_ms, Some(40.0));
        assert_eq!(clear.agc_depth, Some(0.1));
        assert_eq!(clear.sync_asp, Some(false));
    }

    #[test]
    fn nukumi_defaults_and_voices_json_example_use_tokiko_carbon_clear() {
        let nukumi_def = default_speaker_options("ぬくみ");
        assert_eq!(nukumi_def.preset, KudaPreset::Clear);

        let ex_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("work/voices.json.example");
        let bank = VoiceBank::load_optional(&ex_path);
        let nukumi_ex = bank.options_for("ぬくみ");
        assert_eq!(nukumi_ex.preset, KudaPreset::Clear);
        assert_eq!(nukumi_ex.smile, Some(0.57));
        assert_eq!(nukumi_ex.rd_base, Some(1.40));
        assert_eq!(nukumi_ex.rd_tail, Some(2.02));
        assert_eq!(nukumi_ex.asp, Some(0.024));
        assert_eq!(nukumi_ex.asp_mid, Some(0.068));
        assert_eq!(nukumi_ex.voice_attack_ms, Some(82.0));

        // Stale v0.1.3 `kawaii` and v0.2.1 `Carbon` `work/voices.json` copies must NOT
        // silently hold `ぬくみ` back from Carbon v0.2.4:
        let stale_v013 = r#"{
            "ぬくみ": {
                "preset": "kawaii",
                "hz": 296.0,
                "smile": 0.54,
                "rdBase": 1.40,
                "rdTail": 2.14,
                "scoop": 1.54,
                "asp": 0.044,
                "aspMid": 0.178,
                "rate": 1.00
            }
        }"#;
        let migrated = VoiceBank::from_json_str(stale_v013).options_for("ぬくみ");
        assert_eq!(migrated.preset, KudaPreset::Clear);
        assert_eq!(migrated.smile, Some(0.57));
        assert_eq!(migrated.rd_base, Some(KudaPreset::Clear.defaults().rd_base));
        assert_eq!(migrated.asp_mid, Some(0.068));
        assert_eq!(migrated.voice_attack_ms, Some(82.0));

        let stale_v021 = r#"{
            "ぬくみ": {
                "preset": "Carbon",
                "hz": 296,
                "smile": 0.54,
                "rdBase": 1.36,
                "rdTail": 2.02,
                "scoop": 1.54,
                "asp": 0.024,
                "aspMid": 0.068,
                "voiceAttackMs": 74,
                "rate": 1
            }
        }"#;
        let migrated_v021 = VoiceBank::from_json_str(stale_v021).options_for("ぬくみ");
        assert_eq!(migrated_v021.preset, KudaPreset::Clear);
        assert_eq!(migrated_v021.smile, Some(0.57));
        assert_eq!(migrated_v021.rd_base, Some(1.40));
        assert_eq!(migrated_v021.voice_attack_ms, Some(82.0));

        // tokiko Carbon v0.2.4 (Sakura Wood Traverso), seed 42, 24 kHz: 116400 samples, RMS 0.08179.
        let phrase = "きょうは、がっこうで、ちゃっかり、じゅんびして、がんばるよ！";
        let raw_out = synth_kuda(phrase, &nukumi_def);
        assert_eq!(raw_out.samples.len(), 116_400);
        assert_eq!(raw_out.wav.len(), 232_844);
        assert!(raw_out.samples.iter().all(|x| x.is_finite()));
        let rms = (raw_out.samples.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>()
            / (raw_out.samples.len() as f64))
            .sqrt();
        assert!(
            (0.077..=0.085).contains(&rms),
            "unexpected Carbon v0.2.4 preset RMS: {rms}"
        );

        // Homorganic nasal/geminate/hiatus phrase parity: 85320 samples (170684 WAV bytes)
        let hom_out = synth_kuda("れんあい、しんぱい、きっぷ、ままごと", &nukumi_def);
        assert_eq!(hom_out.samples.len(), 85_320);
        assert_eq!(hom_out.wav.len(), 170_684);
        assert!(hom_out.samples.iter().all(|x| x.is_finite()));

        // Synthesize timed utterance with beep alignment under Carbon v0.2.4 preset
        let timed = synth_utterance_timed(phrase, &nukumi_ex, &["ちゃっかり"])
            .expect("Carbon v0.2.4 preset utterance synth");
        assert_eq!(timed.sr, 24_000);
        assert!(timed.pcm.len() > 24_000);
        assert_eq!(timed.beep_ranges.len(), 1);
        assert!(timed.beep_ranges[0].1 > timed.beep_ranges[0].0);
        let peak = timed.pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 8_000, "Carbon v0.2.4 preset PCM peak too low: {}", peak);
    }

    #[test]
    fn manzai_cast_voices_from_example() {
        // P 2026-12-04: 司会 = plain Carbon, Mac = plain Neon, PC = Neon at 140 Hz
        // with breath (asp/aspMid) doubled from Neon defaults. Own rate 1 so everyone
        // gets the same talk speed (TALK_SPEED_DEFAULT 1.15 divides this rate).
        let ex_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("work/voices.json.example");
        let bank = VoiceBank::load_optional(&ex_path);
        let mc = bank.options_for(crate::roles::MC_NAME);
        let mac = bank.options_for("Mac");
        let pc = bank.options_for("PC");
        let neon = KudaPreset::Kawaii.defaults();
        assert_eq!(mc.preset, KudaPreset::Clear);
        assert_eq!(mac.preset, KudaPreset::Kawaii);
        assert_eq!(pc.preset, KudaPreset::Kawaii);
        // Unset fields fall through to the preset (Carbon 296 Hz / Neon 296 Hz).
        assert!(mc.hz.is_none() && mc.asp.is_none() && mc.asp_mid.is_none());
        assert!(mac.hz.is_none() && mac.asp.is_none() && mac.asp_mid.is_none());
        assert_eq!(pc.hz, Some(140.0));
        assert!(pc.flat_hz.is_none());
        assert_eq!(pc.asp, Some(neon.asp * 2.0));
        assert_eq!(pc.asp_mid, Some(neon.asp_mid * 2.0));
        for o in [&mc, &mac, &pc] {
            assert_eq!(o.rate, Some(1.0));
        }
        // A renamed comedian keeps its seat's voice.
        crate::roles::register_cast("テスト改名ぴーしー", crate::roles::Role::Robo);
        assert_eq!(bank.options_for("テスト改名ぴーしー").hz, pc.hz);
    }

    #[test]
    fn deryou_guest_voice_from_example_is_audible() {
        let ex_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("work/voices.json.example");
        let bank = VoiceBank::load_optional(&ex_path);
        let guest = bank.options_for("デ量");
        let hashed = default_speaker_options("デ量");
        assert_eq!(guest.preset, KudaPreset::Clear);
        assert_eq!(guest.hz, Some(168.0));
        assert!(guest.flat_hz.is_none());
        assert!(hashed.flat_hz.is_some(), "unnamed guest still uses the hash voice");
        assert_ne!(guest.hz, hashed.hz);

        let phrase = "ことばのかたちを、したかきに、つかいます。";
        let guest_pcm = synth_utterance_timed(phrase, &guest, &[])
            .expect("デ量 voice synth")
            .pcm;
        let host = bank.options_for("ロボアンカ");
        let host_pcm = synth_utterance_timed(phrase, &host, &[])
            .expect("ロボアンカ voice synth")
            .pcm;
        let peak = |pcm: &[i16]| pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        let guest_peak = peak(&guest_pcm);
        let host_peak = peak(&host_pcm);
        assert!(guest_peak > 8_000, "デ量 peak too low: {guest_peak}");
        assert!(
            u32::from(guest_peak) * 3 > u32::from(host_peak),
            "デ量 peak {guest_peak} is far below ロボアンカ {host_peak}"
        );
    }

    #[test]
    fn r2_mg4_synth_utterance_timed_rejects_excessive_mora_count() {
        let too_long = "あ".repeat(MAX_MORA_COUNT + 1);
        match synth_utterance_timed(&too_long, &KudaOptions::default(), &[]) {
            Err(err) => assert_eq!(err, "utterance_too_long"),
            Ok(_) => panic!("moras > MAX_MORA_COUNT must fail fast"),
        }
    }
}
