//! Zero-dependency VOICEVOX HTTP/1.1 client with mora-accurate beep splicing.
//!
//! Communicates with a local VOICEVOX Engine over `std::net::TcpStream`, parses
//! `/audio_query` mora timings, locates target beep words across contiguous moras,
//! and overwrites those intervals in the synthesized WAV via `crate::audio::splice_beep_into_wav`.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Connection configuration for a VOICEVOX Engine HTTP endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoicevoxConfig {
    pub base_url: String,
    pub timeout_ms: u64,
}

impl Default for VoicevoxConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:50021".to_string(),
            timeout_ms: 15_000,
        }
    }
}

impl VoicevoxConfig {
    pub fn new(base_url: impl Into<String>, timeout_ms: u64) -> Self {
        Self {
            base_url: base_url.into(),
            timeout_ms,
        }
    }
}

/// Cumulative timing interval of a single spoken mora in milliseconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoraTiming {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

/// Output of VOICEVOX synthesis with any matched beep intervals already spliced into the WAV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SynthResult {
    pub wav: Vec<u8>,
    pub beep_ranges_ms: Vec<(u32, u32)>,
}

/// RFC 3986 UTF-8 percent-encoding for URL query values (e.g. `?text=...`).
pub fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Parse VOICEVOX `/audio_query` JSON into cumulative per-mora millisecond intervals.
///
/// Accounts for `prePhonemeLength`, each accent phrase's `moras` (`text`, `consonant_length`,
/// `vowel_length`), optional `pause_mora`, and `speedScale`.
pub fn extract_mora_timings(audio_query_json: &str) -> Vec<MoraTiming> {
    let Ok(root) = parse_json(audio_query_json) else {
        return Vec::new();
    };
    let Some(obj) = root.as_object() else {
        return Vec::new();
    };

    let raw_speed = obj_f64(obj, "speedScale").unwrap_or(1.0);
    let speed_scale = if raw_speed > 0.0 && raw_speed.is_finite() {
        raw_speed
    } else {
        1.0
    };

    let mut cursor_sec = obj_f64(obj, "prePhonemeLength").unwrap_or(0.0).max(0.0);
    let mut timings = Vec::new();

    let Some(phrases) = obj_get(obj, "accent_phrases").and_then(JsonValue::as_array) else {
        return timings;
    };

    for phrase in phrases {
        let Some(p_obj) = phrase.as_object() else {
            continue;
        };

        if let Some(moras) = obj_get(p_obj, "moras").and_then(JsonValue::as_array) {
            for mora in moras {
                let Some(m_obj) = mora.as_object() else {
                    continue;
                };
                let text = obj_str(m_obj, "text").unwrap_or("").to_string();
                let cons = obj_f64(m_obj, "consonant_length").unwrap_or(0.0).max(0.0);
                let vowel = obj_f64(m_obj, "vowel_length").unwrap_or(0.0).max(0.0);
                let start_sec = cursor_sec;
                let end_sec = start_sec + cons + vowel;
                cursor_sec = end_sec;

                timings.push(MoraTiming {
                    text,
                    start_ms: sec_to_ms(start_sec / speed_scale),
                    end_ms: sec_to_ms(end_sec / speed_scale),
                });
            }
        }

        if let Some(pause_obj) = obj_get(p_obj, "pause_mora").and_then(JsonValue::as_object) {
            let cons = obj_f64(pause_obj, "consonant_length").unwrap_or(0.0).max(0.0);
            let vowel = obj_f64(pause_obj, "vowel_length").unwrap_or(0.0).max(0.0);
            cursor_sec += cons + vowel;
        }
    }

    timings
}

/// Locate katakana/hiragana-normalized `beep_words` across contiguous moras and return
/// sorted, merged `(start_ms, end_ms)` ranges.
pub fn find_beep_ranges_ms(timings: &[MoraTiming], beep_words: &[&str]) -> Vec<(u32, u32)> {
    let normalized_words: Vec<String> = beep_words
        .iter()
        .map(|w| normalize_kana(w))
        .filter(|w| !w.is_empty())
        .collect();

    if timings.is_empty() || normalized_words.is_empty() {
        return Vec::new();
    }

    let max_word_chars = normalized_words
        .iter()
        .map(|w| w.chars().count())
        .max()
        .unwrap_or(0);

    let mut ranges: Vec<(u32, u32)> = Vec::new();

    for i in 0..timings.len() {
        let mut raw_combined = String::new();
        for j in i..timings.len() {
            raw_combined.push_str(&timings[j].text);
            let combined = normalize_kana(&raw_combined);
            if combined.chars().count() > max_word_chars {
                break;
            }
            if normalized_words.iter().any(|w| w == &combined) {
                let start_ms = timings[i].start_ms;
                let end_ms = timings[j].end_ms;
                if end_ms > start_ms {
                    ranges.push((start_ms, end_ms));
                }
            }
        }
    }

    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                if end > last.1 {
                    last.1 = end;
                }
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

/// Synthesize speech via VOICEVOX and splice 1kHz beeps over any matched `beep_words`.
pub fn synthesize_with_beeps(
    cfg: &VoicevoxConfig,
    speaker_id: u32,
    text: &str,
    beep_words: &[&str],
) -> Result<SynthResult, String> {
    let query_path = format!(
        "/audio_query?text={}&speaker={}",
        percent_encode(text),
        speaker_id
    );
    let query_bytes = http_post(cfg, &query_path, "application/json", b"")?;
    let audio_query_json = String::from_utf8(query_bytes)
        .map_err(|e| format!("audio_query response was not valid UTF-8: {}", e))?;

    let timings = extract_mora_timings(&audio_query_json);
    let beep_ranges_ms = find_beep_ranges_ms(&timings, beep_words);

    let synth_path = format!("/synthesis?speaker={}", speaker_id);
    let mut wav = http_post(
        cfg,
        &synth_path,
        "application/json",
        audio_query_json.as_bytes(),
    )?;

    for &(start_ms, end_ms) in &beep_ranges_ms {
        crate::audio::splice_beep_into_wav(&mut wav, start_ms, end_ms, 1000.0, 0.35)
            .map_err(|e| format!("failed to splice beep [{}, {}): {}", start_ms, end_ms, e))?;
    }

    Ok(SynthResult {
        wav,
        beep_ranges_ms,
    })
}

fn sec_to_ms(sec: f64) -> u32 {
    if !sec.is_finite() || sec <= 0.0 {
        0
    } else {
        (sec * 1000.0).round() as u32
    }
}

/// Normalize katakana (`ァ..=ヶ`) to hiragana (`ぁ..=ゖ`) and absorb OpenJTalk pronunciation variants:
/// `を` -> `お`, `づ` -> `ず`, `ぢ` -> `じ`, and `お`/`う`/`ー` immediately following an o-row kana -> `ー`.
fn normalize_kana(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_o_row = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            continue;
        }
        let code = ch as u32;
        let mut hira = if (0x30A1..=0x30F6).contains(&code) {
            char::from_u32(code - 0x60).unwrap_or(ch)
        } else {
            ch.to_ascii_lowercase()
        };
        hira = match hira {
            'を' => 'お',
            'づ' => 'ず',
            'ぢ' => 'じ',
            other => other,
        };
        if prev_o_row && matches!(hira, 'お' | 'う' | 'ー') {
            hira = 'ー';
        }
        prev_o_row = matches!(
            hira,
            'お' | 'こ' | 'ご' | 'そ' | 'ぞ' | 'と' | 'ど' | 'の' | 'ほ' | 'ぼ' | 'ぽ' | 'も' | 'よ' | 'ょ' | 'ろ' | 'ぉ'
        );
        out.push(hira);
    }
    out
}

// ---------------------------------------------------------------------------
// Minimal HTTP/1.1 client over std::net::TcpStream
// ---------------------------------------------------------------------------

struct ParsedUrl {
    host_header: String,
    socket_addr: String,
    base_path: String,
}

fn parse_http_base_url(base_url: &str) -> Result<ParsedUrl, String> {
    let trimmed = base_url.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| format!("unsupported base_url (expected http://): {}", base_url))?;

    let (authority, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };

    if authority.is_empty() {
        return Err(format!("missing host in base_url: {}", base_url));
    }

    let socket_addr = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{}:80", authority)
    };

    let base_path = path_part.trim_end_matches('/').to_string();

    Ok(ParsedUrl {
        host_header: authority.to_string(),
        socket_addr,
        base_path,
    })
}

fn http_post(
    cfg: &VoicevoxConfig,
    path_and_query: &str,
    content_type: &str,
    body: &[u8],
) -> Result<Vec<u8>, String> {
    let parsed = parse_http_base_url(&cfg.base_url)?;
    let timeout = Duration::from_millis(cfg.timeout_ms.max(1));

    let addr = parsed
        .socket_addr
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve {}: {}", parsed.socket_addr, e))?
        .next()
        .ok_or_else(|| format!("no socket address found for {}", parsed.socket_addr))?;

    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("failed to connect to {}: {}", addr, e))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("failed to set read timeout: {}", e))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("failed to set write timeout: {}", e))?;

    let full_path = format!("{}{}", parsed.base_path, path_and_query);
    let header = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        full_path,
        parsed.host_header,
        content_type,
        body.len()
    );

    stream
        .write_all(header.as_bytes())
        .map_err(|e| format!("failed to write HTTP request header: {}", e))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|e| format!("failed to write HTTP request body: {}", e))?;
    }
    stream
        .flush()
        .map_err(|e| format!("failed to flush HTTP request: {}", e))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("failed to read HTTP response: {}", e))?;

    let header_end = find_subslice(&raw, b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response: missing header terminator".to_string())?;
    let header_bytes = &raw[..header_end];
    let body_bytes = &raw[header_end + 4..];

    let header_str = std::str::from_utf8(header_bytes)
        .map_err(|e| format!("HTTP response headers were not valid UTF-8: {}", e))?;
    let mut lines = header_str.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "empty HTTP response status line".to_string())?;
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {}", status_line))?;

    let mut is_chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    let decoded_body = if is_chunked {
        decode_chunked_body(body_bytes)?
    } else {
        body_bytes.to_vec()
    };

    if !(200..300).contains(&status_code) {
        let preview = String::from_utf8_lossy(&decoded_body);
        return Err(format!("HTTP {} for {}: {}", status_code, full_path, preview));
    }

    Ok(decoded_body)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn decode_chunked_body(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = find_subslice(data, b"\r\n")
            .ok_or_else(|| "malformed chunked response: missing chunk size CRLF".to_string())?;
        let size_line = std::str::from_utf8(&data[..line_end])
            .map_err(|_| "malformed chunked response: invalid UTF-8 chunk size".to_string())?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_hex, 16)
            .map_err(|_| format!("malformed chunked response: invalid chunk size '{}'", size_hex))?;
        data = &data[line_end + 2..];
        if chunk_len == 0 {
            break;
        }
        if data.len() < chunk_len + 2 {
            return Err("malformed chunked response: truncated chunk".to_string());
        }
        out.extend_from_slice(&data[..chunk_len]);
        data = &data[chunk_len + 2..];
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Minimal zero-dependency JSON parser for VOICEVOX /audio_query
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum JsonValue {
    Null,
    Bool,
    Number(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            JsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }
}

fn obj_get<'a>(obj: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn obj_f64(obj: &[(String, JsonValue)], key: &str) -> Option<f64> {
    obj_get(obj, key).and_then(JsonValue::as_f64)
}

fn obj_str<'a>(obj: &'a [(String, JsonValue)], key: &str) -> Option<&'a str> {
    obj_get(obj, key).and_then(JsonValue::as_str)
}

fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = JsonParser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_value()?;
    parser.skip_ws();
    Ok(val)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::Str),
            Some(b't') => self.expect_literal(b"true", JsonValue::Bool),
            Some(b'f') => self.expect_literal(b"false", JsonValue::Bool),
            Some(b'n') => self.expect_literal(b"null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(c) => Err(format!("unexpected byte '{}' at {}", c as char, self.pos)),
            None => Err("unexpected end of JSON".to_string()),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], value: JsonValue) -> Result<JsonValue, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(value)
        } else {
            Err(format!("invalid JSON literal at {}", self.pos))
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let val = self.parse_value()?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected '\"' at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| "unterminated escape in JSON string".to_string())?;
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
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            let combined =
                                0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            if let Some(ch) = char::from_u32(combined) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("invalid escape '\\{}' at {}", esc as char, self.pos)),
                }
            } else {
                let s = std::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                let ch = s.chars().next().unwrap();
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "truncated \\uXXXX escape".to_string())?;
        let hex = std::str::from_utf8(slice).map_err(|_| "invalid \\uXXXX escape".to_string())?;
        self.pos += 4;
        u16::from_str_radix(hex, 16).map_err(|_| format!("invalid hex escape '{}'", hex))
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number UTF-8".to_string())?;
        let n: f64 = s
            .parse()
            .map_err(|_| format!("invalid JSON number '{}'", s))?;
        Ok(JsonValue::Number(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    const SAMPLE_AUDIO_QUERY: &str = r#"{
        "accent_phrases": [
            {
                "moras": [
                    {"text": "オ", "consonant_length": null, "vowel_length": 0.10},
                    {"text": "ト", "consonant_length": 0.05, "vowel_length": 0.05},
                    {"text": "シ", "consonant_length": 0.05, "vowel_length": 0.05},
                    {"text": "マ", "consonant_length": 0.04, "vowel_length": 0.06},
                    {"text": "エ", "consonant_length": null, "vowel_length": 0.10}
                ],
                "accent": 4,
                "pause_mora": {"text": "、", "consonant_length": null, "vowel_length": 0.20}
            },
            {
                "moras": [
                    {"text": "ノ", "consonant_length": 0.03, "vowel_length": 0.07},
                    {"text": "シ", "consonant_length": 0.05, "vowel_length": 0.05},
                    {"text": "ノ", "consonant_length": 0.04, "vowel_length": 0.06},
                    {"text": "ギ", "consonant_length": 0.05, "vowel_length": 0.15}
                ],
                "accent": 1,
                "pause_mora": null
            }
        ],
        "speedScale": 1.0,
        "pitchScale": 0.0,
        "intonationScale": 1.0,
        "volumeScale": 1.0,
        "prePhonemeLength": 0.10,
        "postPhonemeLength": 0.10
    }"#;

    #[test]
    fn percent_encodes_utf8_and_preserves_unreserved() {
        assert_eq!(percent_encode("abc-123_4.5~"), "abc-123_4.5~");
        assert_eq!(percent_encode("a b+c"), "a%20b%2Bc");
        assert_eq!(
            percent_encode("シノギ"),
            "%E3%82%B7%E3%83%8E%E3%82%AE"
        );
    }

    #[test]
    fn extracts_mora_timings_with_pre_phoneme_pause_and_speed_scale() {
        let timings = extract_mora_timings(SAMPLE_AUDIO_QUERY);
        assert_eq!(timings.len(), 9);

        // prePhonemeLength = 100ms; "オ" = [100, 200), ..., "エ" = [500, 600)
        assert_eq!(timings[0], MoraTiming { text: "オ".into(), start_ms: 100, end_ms: 200 });
        assert_eq!(timings[4], MoraTiming { text: "エ".into(), start_ms: 500, end_ms: 600 });

        // pause_mora adds 200ms -> "ノ" starts at 800ms
        assert_eq!(timings[5], MoraTiming { text: "ノ".into(), start_ms: 800, end_ms: 900 });
        assert_eq!(timings[6], MoraTiming { text: "シ".into(), start_ms: 900, end_ms: 1000 });
        assert_eq!(timings[8], MoraTiming { text: "ギ".into(), start_ms: 1100, end_ms: 1300 });

        // With speedScale = 2.0, all timestamps halve
        let fast_json = SAMPLE_AUDIO_QUERY.replace("\"speedScale\": 1.0", "\"speedScale\": 2.0");
        let fast_timings = extract_mora_timings(&fast_json);
        assert_eq!(fast_timings[0].start_ms, 50);
        assert_eq!(fast_timings[0].end_ms, 100);
        assert_eq!(fast_timings[8].end_ms, 650);
    }

    #[test]
    fn finds_beep_ranges_across_hiragana_and_katakana() {
        let timings = extract_mora_timings(SAMPLE_AUDIO_QUERY);
        // "おとしまえ" (reading of 落とし前) matches katakana オトシマエ [100, 600)
        // "シノギ" matches katakana シノギ [900, 1300)
        let ranges = find_beep_ranges_ms(&timings, &["おとしまえ", "シノギ"]);
        assert_eq!(ranges, vec![(100, 600), (900, 1300)]);
    }

    #[test]
    fn synthesize_with_beeps_talks_to_mock_voicevox_and_splices_wav() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().unwrap();

        let handle = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept client");
                let mut req_buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req_buf.extend_from_slice(&chunk[..n]);
                    if let Some(hdr_end) = find_subslice(&req_buf, b"\r\n\r\n") {
                        let hdr_str = std::str::from_utf8(&req_buf[..hdr_end]).unwrap_or("");
                        let content_len: usize = hdr_str
                            .split("\r\n")
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    v.trim().parse().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        if req_buf.len() >= hdr_end + 4 + content_len {
                            break;
                        }
                    }
                }

                let req_str = String::from_utf8_lossy(&req_buf);
                let first_line = req_str.lines().next().unwrap_or("");
                if first_line.starts_with("POST /audio_query?") {
                    assert!(first_line.contains("speaker=3"));
                    let body = SAMPLE_AUDIO_QUERY.as_bytes();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                    stream.write_all(body).unwrap();
                } else if first_line.starts_with("POST /synthesis?speaker=3") {
                    // 1500ms silent mono 16-bit 24kHz WAV
                    let wav = crate::audio::generate_beep_wav(24_000, 1500, 1000.0, 0.0);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        wav.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                    stream.write_all(&wav).unwrap();
                } else {
                    panic!("unexpected mock request: {}", first_line);
                }
            }
        });

        let cfg = VoicevoxConfig::new(format!("http://{}", addr), 5_000);
        let result = synthesize_with_beeps(&cfg, 3, "落とし前のシノギ", &["おとしまえ", "シノギ"])
            .expect("synthesize_with_beeps should succeed");

        handle.join().expect("mock server thread panicked");

        assert_eq!(result.beep_ranges_ms, vec![(100, 600), (900, 1300)]);
        assert_eq!(&result.wav[0..4], b"RIFF");

        // 0..100ms (2400 samples) should remain silent
        let pcm = &result.wav[44..];
        let before_silent = pcm[..2400 * 2].iter().all(|&b| b == 0);
        assert!(before_silent, "expected silence before 100ms");

        // 100..600ms (samples 2400..14400) should contain non-zero beep audio
        let first_beep_nonzero = pcm[2400 * 2..14400 * 2].iter().any(|&b| b != 0);
        assert!(first_beep_nonzero, "expected beep in [100, 600) ms");

        // 600..900ms (samples 14400..21600) should remain silent
        let gap_silent = pcm[14400 * 2..21600 * 2].iter().all(|&b| b == 0);
        assert!(gap_silent, "expected silence in [600, 900) ms");

        // 900..1300ms (samples 21600..31200) should contain non-zero beep audio
        let second_beep_nonzero = pcm[21600 * 2..31200 * 2].iter().any(|&b| b != 0);
        assert!(second_beep_nonzero, "expected beep in [900, 1300) ms");
    }

    #[test]
    fn finds_beep_ranges_across_openjtalk_pronunciation_variants() {
        let timings_oo = vec![
            MoraTiming { text: "ス".into(), start_ms: 0, end_ms: 80 },
            MoraTiming { text: "ジ".into(), start_ms: 80, end_ms: 160 },
            MoraTiming { text: "オ".into(), start_ms: 160, end_ms: 240 },
            MoraTiming { text: "ト".into(), start_ms: 240, end_ms: 320 },
            MoraTiming { text: "オ".into(), start_ms: 320, end_ms: 400 },
            MoraTiming { text: "ス".into(), start_ms: 400, end_ms: 480 },
        ];
        assert_eq!(find_beep_ranges_ms(&timings_oo, &["すじをとおす"]), vec![(0, 480)]);

        let timings_bar = vec![
            MoraTiming { text: "ス".into(), start_ms: 0, end_ms: 80 },
            MoraTiming { text: "ジ".into(), start_ms: 80, end_ms: 160 },
            MoraTiming { text: "オ".into(), start_ms: 160, end_ms: 240 },
            MoraTiming { text: "ト".into(), start_ms: 240, end_ms: 320 },
            MoraTiming { text: "ー".into(), start_ms: 320, end_ms: 400 },
            MoraTiming { text: "ス".into(), start_ms: 400, end_ms: 480 },
        ];
        assert_eq!(find_beep_ranges_ms(&timings_bar, &["すじをとおす"]), vec![(0, 480)]);
    }
}
