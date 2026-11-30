//! Zero-dependency OpenAI-compatible local LLM HTTP/1.1 client over `std::net::TcpStream`.

use std::fmt;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Configuration for connecting to an OpenAI-compatible chat completions endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmConfig {
    /// Full HTTP endpoint URL (e.g. `http://127.0.0.1:8090/v1/chat/completions`).
    pub url: String,
    /// Model identifier passed in the JSON payload.
    pub model: String,
    /// Connect/read/write timeout in milliseconds.
    pub timeout_ms: u64,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:8090/v1/chat/completions".to_string(),
            model: "local-model".to_string(),
            timeout_ms: 30_000,
        }
    }
}

impl LlmConfig {
    /// Builds a config from explicit host, port, path, model, and timeout.
    pub fn from_parts(host: &str, port: u16, path: &str, model: &str, timeout_ms: u64) -> Self {
        let normalized_path = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{}", path)
        };
        Self {
            url: format!("http://{}:{}{}", host, port, normalized_path),
            model: model.to_string(),
            timeout_ms,
        }
    }
}

/// A single chat message in an OpenAI-compatible conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self::new("system", content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::new("user", content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new("assistant", content)
    }
}

/// Error returned by the local LLM client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    InvalidUrl(String),
    Connect(String),
    Io(String),
    HttpStatus(u16, String),
    InvalidResponse(String),
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LlmError::InvalidUrl(msg) => write!(f, "invalid URL: {}", msg),
            LlmError::Connect(msg) => write!(f, "connection failed: {}", msg),
            LlmError::Io(msg) => write!(f, "I/O error: {}", msg),
            LlmError::HttpStatus(code, body) => write!(f, "HTTP {}: {}", code, body),
            LlmError::InvalidResponse(msg) => write!(f, "invalid response: {}", msg),
        }
    }
}

impl std::error::Error for LlmError {}

impl From<LlmError> for String {
    fn from(err: LlmError) -> Self {
        err.to_string()
    }
}

/// Parses an `http://host[:port][/path]` URL into `(host, port, path)`.
pub fn parse_http_url(url: &str) -> Result<(String, u16, String), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| LlmError::InvalidUrl("URL must start with http://".to_string()).to_string())?;

    if rest.is_empty() {
        return Err(LlmError::InvalidUrl("missing host".to_string()).to_string());
    }

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };

    if authority.is_empty() {
        return Err(LlmError::InvalidUrl("empty host".to_string()).to_string());
    }

    let (host, port) = if authority.starts_with('[') {
        // IPv6 literal: [::1]:8090 or [::1]
        let close = authority
            .find(']')
            .ok_or_else(|| LlmError::InvalidUrl("unclosed IPv6 bracket".to_string()).to_string())?;
        let host_part = &authority[1..close];
        if host_part.is_empty() {
            return Err(LlmError::InvalidUrl("empty IPv6 host".to_string()).to_string());
        }
        let after = &authority[close + 1..];
        let port = if after.is_empty() {
            80
        } else if let Some(port_str) = after.strip_prefix(':') {
            parse_port(port_str)?
        } else {
            return Err(LlmError::InvalidUrl("unexpected characters after IPv6 host".to_string()).to_string());
        };
        (host_part.to_string(), port)
    } else if let Some(colon) = authority.rfind(':') {
        let host_part = &authority[..colon];
        let port_str = &authority[colon + 1..];
        if host_part.is_empty() {
            return Err(LlmError::InvalidUrl("empty host".to_string()).to_string());
        }
        let port = parse_port(port_str)?;
        (host_part.to_string(), port)
    } else {
        (authority.to_string(), 80)
    };

    Ok((host, port, path.to_string()))
}

fn parse_port(port_str: &str) -> Result<u16, String> {
    let port: u16 = port_str
        .parse()
        .map_err(|_| LlmError::InvalidUrl(format!("invalid port '{}'", port_str)).to_string())?;
    if port == 0 {
        return Err(LlmError::InvalidUrl("port must be non-zero".to_string()).to_string());
    }
    Ok(port)
}

/// Sends a chat completion request to an OpenAI-compatible HTTP endpoint and returns the assistant content.
pub fn ask_chat(
    cfg: &LlmConfig,
    messages: &[ChatMessage],
    max_tokens: u32,
    temperature: f32,
) -> Result<String, String> {
    let (host, port, path) = parse_http_url(&cfg.url)?;
    let body = build_chat_request_json(&cfg.model, messages, max_tokens, temperature);

    let timeout = if cfg.timeout_ms > 0 {
        Some(Duration::from_millis(cfg.timeout_ms))
    } else {
        None
    };

    let mut addrs = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| LlmError::Connect(format!("DNS/address resolution failed: {}", e)).to_string())?;
    let addr = addrs
        .next()
        .ok_or_else(|| LlmError::Connect("no socket addresses resolved".to_string()).to_string())?;

    let mut stream = match timeout {
        Some(t) => TcpStream::connect_timeout(&addr, t),
        None => TcpStream::connect(addr),
    }
    .map_err(|e| LlmError::Connect(e.to_string()).to_string())?;

    stream
        .set_read_timeout(timeout)
        .map_err(|e| LlmError::Io(e.to_string()).to_string())?;
    stream
        .set_write_timeout(timeout)
        .map_err(|e| LlmError::Io(e.to_string()).to_string())?;

    let host_header = if host.contains(':') {
        format!("[{}]:{}", host, port)
    } else {
        format!("{}:{}", host, port)
    };

    let request = format!(
        "POST {path} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         Content-Type: application/json\r\n\
         Accept: application/json\r\n\
         Content-Length: {len}\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        path = path,
        host_header = host_header,
        len = body.len(),
        body = body,
    );

    stream
        .write_all(request.as_bytes())
        .map_err(|e| LlmError::Io(format!("write failed: {}", e)).to_string())?;
    stream
        .flush()
        .map_err(|e| LlmError::Io(format!("flush failed: {}", e)).to_string())?;

    let mut raw_resp = Vec::new();
    stream
        .read_to_end(&mut raw_resp)
        .map_err(|e| LlmError::Io(format!("read failed: {}", e)).to_string())?;

    let (headers_bytes, body_bytes) = split_http_response_bytes(&raw_resp)
        .ok_or_else(|| LlmError::InvalidResponse("malformed HTTP response".to_string()).to_string())?;
    let headers_part = String::from_utf8_lossy(headers_bytes);

    let status_code = parse_http_status_code(&headers_part)?;
    let decoded_bytes = if is_chunked_encoding(&headers_part) {
        decode_chunked_bytes(body_bytes)?
    } else {
        body_bytes.to_vec()
    };
    let decoded_body = String::from_utf8_lossy(&decoded_bytes).into_owned();

    if !(200..300).contains(&status_code) {
        let snippet: String = decoded_body.chars().take(200).collect();
        return Err(LlmError::HttpStatus(status_code, snippet).to_string());
    }

    extract_json_content(&decoded_body)
}

fn build_chat_request_json(
    model: &str,
    messages: &[ChatMessage],
    max_tokens: u32,
    temperature: f32,
) -> String {
    let mut out = String::with_capacity(256);
    out.push_str("{\"model\":\"");
    escape_json_into(model, &mut out);
    out.push_str("\",\"messages\":[");
    for (idx, msg) in messages.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("{\"role\":\"");
        escape_json_into(&msg.role, &mut out);
        out.push_str("\",\"content\":\"");
        escape_json_into(&msg.content, &mut out);
        out.push_str("\"}");
    }
    out.push_str("],\"max_tokens\":");
    out.push_str(&max_tokens.to_string());
    out.push_str(",\"temperature\":");
    if temperature.is_finite() {
        out.push_str(&format!("{:.3}", temperature));
    } else {
        out.push_str("0.700");
    }
    out.push_str(",\"stream\":false}");
    out
}

fn escape_json_into(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

fn split_http_response_bytes(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        Some((&raw[..pos], &raw[pos + 4..]))
    } else if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        Some((&raw[..pos], &raw[pos + 2..]))
    } else {
        None
    }
}

fn parse_http_status_code(headers: &str) -> Result<u16, String> {
    let status_line = headers
        .lines()
        .next()
        .ok_or_else(|| LlmError::InvalidResponse("missing HTTP status line".to_string()).to_string())?;
    let mut parts = status_line.split_whitespace();
    let _version = parts
        .next()
        .ok_or_else(|| LlmError::InvalidResponse("missing HTTP version".to_string()).to_string())?;
    let code_str = parts
        .next()
        .ok_or_else(|| LlmError::InvalidResponse("missing HTTP status code".to_string()).to_string())?;
    code_str
        .parse::<u16>()
        .map_err(|_| LlmError::InvalidResponse(format!("invalid status code '{}'", code_str)).to_string())
}

fn is_chunked_encoding(headers: &str) -> bool {
    headers.lines().skip(1).any(|line| {
        if let Some((name, val)) = line.split_once(':') {
            name.trim().eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
        } else {
            false
        }
    })
}

fn decode_chunked_bytes(body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let (size_line, after_size) = if let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") {
            (&rest[..pos], &rest[pos + 2..])
        } else if let Some(pos) = rest.iter().position(|&b| b == b'\n') {
            (&rest[..pos], &rest[pos + 1..])
        } else {
            break;
        };
        let size_str = std::str::from_utf8(size_line)
            .map_err(|_| LlmError::InvalidResponse("non-utf8 chunk size".to_string()).to_string())?;
        let size_hex = size_str.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| LlmError::InvalidResponse(format!("invalid chunk size '{}'", size_hex)).to_string())?;
        if size == 0 {
            break;
        }
        if after_size.len() < size {
            return Err(LlmError::InvalidResponse("truncated chunked body".to_string()).to_string());
        }
        out.extend_from_slice(&after_size[..size]);
        rest = &after_size[size..];
        if let Some(stripped) = rest.strip_prefix(b"\r\n") {
            rest = stripped;
        } else if let Some(stripped) = rest.strip_prefix(b"\n") {
            rest = stripped;
        }
    }
    Ok(out)
}

/// Minimal JSON string extractor for `"content":"..."` in OpenAI chat completion responses.
///
/// Properly skips other JSON string literals so `"content"` inside a string value is not
/// mistaken for a key, and decodes `\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, and `\uXXXX`
/// (including UTF-16 surrogate pairs).
pub fn extract_json_content(json: &str) -> Result<String, String> {
    let bytes = json.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'"' {
            let (key, next_idx) = parse_json_string(json, i)?;
            i = next_idx;

            // Skip whitespace after string literal
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }

            if j < bytes.len() && bytes[j] == b':' {
                // This string was an object key.
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if key == "content" {
                    if j < bytes.len() && bytes[j] == b'"' {
                        let (value, _) = parse_json_string(json, j)?;
                        return Ok(value);
                    }
                    return Err(
                        LlmError::InvalidResponse("field 'content' is not a JSON string".to_string())
                            .to_string(),
                    );
                }
                i = j;
            }
        } else {
            i += 1;
        }
    }

    Err(LlmError::InvalidResponse("missing \"content\" field in JSON response".to_string()).to_string())
}

fn parse_json_string(json: &str, start_quote: usize) -> Result<(String, usize), String> {
    let bytes = json.as_bytes();
    if start_quote >= bytes.len() || bytes[start_quote] != b'"' {
        return Err(LlmError::InvalidResponse("expected '\"' at start of JSON string".to_string()).to_string());
    }

    let mut out = String::new();
    let mut i = start_quote + 1;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            return Ok((out, i + 1));
        }
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return Err(LlmError::InvalidResponse("unterminated JSON escape".to_string()).to_string());
            }
            match bytes[i] {
                b'"' => {
                    out.push('"');
                    i += 1;
                }
                b'\\' => {
                    out.push('\\');
                    i += 1;
                }
                b'/' => {
                    out.push('/');
                    i += 1;
                }
                b'b' => {
                    out.push('\u{08}');
                    i += 1;
                }
                b'f' => {
                    out.push('\u{0C}');
                    i += 1;
                }
                b'n' => {
                    out.push('\n');
                    i += 1;
                }
                b'r' => {
                    out.push('\r');
                    i += 1;
                }
                b't' => {
                    out.push('\t');
                    i += 1;
                }
                b'u' => {
                    i += 1;
                    let code_unit = parse_hex4(json, i)?;
                    i += 4;
                    if (0xD800..=0xDBFF).contains(&code_unit) {
                        // High surrogate; check for following \uXXXX low surrogate.
                        if i + 6 <= bytes.len() && bytes[i] == b'\\' && bytes[i + 1] == b'u' {
                            let low = parse_hex4(json, i + 2)?;
                            if (0xDC00..=0xDFFF).contains(&low) {
                                i += 6;
                                let combined = 0x10000
                                    + (((code_unit as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                if let Some(ch) = char::from_u32(combined) {
                                    out.push(ch);
                                    continue;
                                }
                            }
                        }
                        out.push(char::REPLACEMENT_CHARACTER);
                    } else if let Some(ch) = char::from_u32(code_unit as u32) {
                        out.push(ch);
                    } else {
                        out.push(char::REPLACEMENT_CHARACTER);
                    }
                }
                other => {
                    return Err(LlmError::InvalidResponse(format!(
                        "unknown JSON escape '\\{}'",
                        other as char
                    ))
                    .to_string());
                }
            }
        } else {
            let ch = json[i..]
                .chars()
                .next()
                .ok_or_else(|| LlmError::InvalidResponse("invalid UTF-8 in JSON string".to_string()).to_string())?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    Err(LlmError::InvalidResponse("unterminated JSON string".to_string()).to_string())
}

fn parse_hex4(json: &str, start: usize) -> Result<u16, String> {
    if start + 4 > json.len() {
        return Err(LlmError::InvalidResponse("truncated \\uXXXX escape".to_string()).to_string());
    }
    let hex = &json[start..start + 4];
    u16::from_str_radix(hex, 16)
        .map_err(|_| LlmError::InvalidResponse(format!("invalid \\u escape '{}'", hex)).to_string())
}

/// Strips `<think>...</think>` blocks and markdown emphasis (`**`, `__`, `` ` ``).
pub fn strip_think_tags(s: &str) -> String {
    let mut cleaned = String::with_capacity(s.len());
    let mut rest = s;

    while let Some(start) = rest.find("<think>") {
        cleaned.push_str(&rest[..start]);
        let after_open = &rest[start + "<think>".len()..];
        if let Some(end) = after_open.find("</think>") {
            rest = &after_open[end + "</think>".len()..];
        } else {
            // Unclosed <think> tag: discard the remainder.
            rest = "";
            break;
        }
    }
    cleaned.push_str(rest);

    cleaned
        .replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .to_string()
}

/// Parses `話者: セリフ` or `話者：セリフ` lines into `(speaker, utterance)` pairs.
///
/// Strips `<think>...</think>` blocks and markdown emphasis first, skips empty lines,
/// and falls back to `default_speaker` when no speaker prefix is present.
pub fn parse_dialogue_lines(raw: &str, default_speaker: &str) -> Vec<(String, String)> {
    let cleaned = strip_think_tags(raw);
    let mut result = Vec::new();

    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let half_pos = trimmed.find(':');
        let full_pos = trimmed.find('：');

        let split_at = match (half_pos, full_pos) {
            (Some(a), Some(b)) => {
                if a < b {
                    Some((a, ':'.len_utf8()))
                } else {
                    Some((b, '：'.len_utf8()))
                }
            }
            (Some(a), None) => Some((a, ':'.len_utf8())),
            (None, Some(b)) => Some((b, '：'.len_utf8())),
            (None, None) => None,
        };

        if let Some((idx, sep_len)) = split_at {
            let speaker_raw = trimmed[..idx].trim();
            let text_raw = trimmed[idx + sep_len..].trim();

            // Avoid misinterpreting URLs like "http://..." as speaker prefixes.
            if speaker_raw.eq_ignore_ascii_case("http") || speaker_raw.eq_ignore_ascii_case("https") {
                result.push((default_speaker.to_string(), trimmed.to_string()));
                continue;
            }

            if text_raw.is_empty() {
                continue;
            }

            let speaker = if speaker_raw.is_empty() {
                default_speaker.to_string()
            } else {
                speaker_raw.to_string()
            };
            result.push((speaker, text_raw.to_string()));
        } else {
            result.push((default_speaker.to_string(), trimmed.to_string()));
        }
    }

    result
}

/// Detect broken/looping LLM skits (excessive repeated lines or 4x consecutive intra-line phrase loops).
/// Mirrors the `kai` PR #1156 `duplicate_lines` gate so broken LLM outputs auto-fallback to `SkitShelf`.
pub fn has_excessive_line_repetition(lines: &[(String, String)]) -> bool {
    use crate::preferences::{normalize_text, shadow_text};
    use std::collections::HashMap;

    if lines.is_empty() {
        return false;
    }

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut prev_norm = String::new();
    let mut adjacent_dups = 0usize;
    let mut non_empty = 0usize;

    for (_sp, text) in lines {
        let norm: String = shadow_text(&normalize_text(text))
            .chars()
            .filter(|c| !matches!(c, '、' | '。' | '!' | '?' | '！' | '？' | '…' | '・'))
            .collect();
        if norm.is_empty() {
            continue;
        }
        non_empty += 1;

        // Intra-line 4x consecutive phrase loop (3..=12 chars with >= 3 distinct chars)
        let chars: Vec<char> = norm.chars().collect();
        if chars.len() >= 12 {
            for pat_len in 3..=12 {
                if pat_len * 4 > chars.len() {
                    break;
                }
                for start in 0..=(chars.len() - pat_len * 4) {
                    let pat = &chars[start..start + pat_len];
                    if chars[start + pat_len..start + pat_len * 2] == *pat
                        && chars[start + pat_len * 2..start + pat_len * 3] == *pat
                        && chars[start + pat_len * 3..start + pat_len * 4] == *pat
                    {
                        let mut uniq = pat.to_vec();
                        uniq.sort_unstable();
                        uniq.dedup();
                        if uniq.len() >= 3 {
                            return true;
                        }
                    }
                }
            }
        }

        if chars.len() >= 6 {
            if norm == prev_norm {
                adjacent_dups += 1;
                if adjacent_dups >= 2 {
                    return true;
                }
            }
            let c = counts.entry(norm.clone()).or_insert(0);
            *c += 1;
            if *c >= 3 {
                return true;
            }
        }
        prev_norm = norm;
    }

    if non_empty >= 4 && counts.len() * 2 <= non_empty && !counts.is_empty() {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn test_has_excessive_line_repetition() {
        let normal = vec![
            ("ぬくみ".into(), "今夜もぬるい暖房ニュースです。".into()),
            ("ロボ".into(), "どれがほんまか当ててみせるのだ。".into()),
            ("ぬくみ".into(), "では第1問から参りましょう。".into()),
            ("ロボ".into(), "電気代は上がってるのだ。".into()),
        ];
        assert!(!has_excessive_line_repetition(&normal));

        let repeated = vec![
            ("ロボ".into(), "それってほんまに暖房ニュースなんですか。".into()),
            ("ぬくみ".into(), "それってほんまに暖房ニュースなんですか！".into()),
            ("ロボ".into(), "それってほんまに暖房ニュースなんですか？".into()),
        ];
        assert!(has_excessive_line_repetition(&repeated));

        let intra_loop = vec![(
            "ロボ".into(),
            "暖房ニュース暖房ニュース暖房ニュース暖房ニュース".into(),
        )];
        assert!(has_excessive_line_repetition(&intra_loop));
    }

    #[test]
    fn test_default_config() {
        let cfg = LlmConfig::default();
        assert_eq!(cfg.url, "http://127.0.0.1:8090/v1/chat/completions");
        assert!(cfg.timeout_ms > 0);
    }

    #[test]
    fn test_parse_http_url() {
        let (h, p, path) = parse_http_url("http://127.0.0.1:8090/v1/chat/completions").unwrap();
        assert_eq!(h, "127.0.0.1");
        assert_eq!(p, 8090);
        assert_eq!(path, "/v1/chat/completions");

        let (h, p, path) = parse_http_url("http://localhost").unwrap();
        assert_eq!(h, "localhost");
        assert_eq!(p, 80);
        assert_eq!(path, "/");

        let (h, p, path) = parse_http_url("http://[::1]:11434/v1/chat/completions").unwrap();
        assert_eq!(h, "::1");
        assert_eq!(p, 11434);
        assert_eq!(path, "/v1/chat/completions");

        assert!(parse_http_url("https://example.com/v1").is_err());
        assert!(parse_http_url("http://127.0.0.1:0/v1").is_err());
        assert!(parse_http_url("http://:8090/v1").is_err());
    }

    #[test]
    fn test_strip_think_tags() {
        let input = "<think>internal reasoning\nline2</think>\n**こんにちは** __世界__ `code`";
        assert_eq!(strip_think_tags(input), "こんにちは 世界 code");

        let multi = "<think>a</think>Hello <think>b</think>World";
        assert_eq!(strip_think_tags(multi), "Hello World");

        let unclosed = "Visible text<think>cut off mid-thought";
        assert_eq!(strip_think_tags(unclosed), "Visible text");
    }

    #[test]
    fn test_parse_dialogue_lines() {
        let raw = "<think>planning...</think>\n\n  アリス: **おはよう**ございます！\nボブ：今日もいい天気ですね\n\n独り言です。\n  : 空話者テスト\n";
        let lines = parse_dialogue_lines(raw, "ナレーター");
        assert_eq!(
            lines,
            vec![
                ("アリス".to_string(), "おはようございます！".to_string()),
                ("ボブ".to_string(), "今日もいい天気ですね".to_string()),
                ("ナレーター".to_string(), "独り言です。".to_string()),
                ("ナレーター".to_string(), "空話者テスト".to_string()),
            ]
        );
    }

    #[test]
    fn test_extract_json_content() {
        let json = r#"{"id":"chatcmpl-1","choices":[{"index":0,"message":{"role":"assistant","content":"Hello \"world\"!\nLine\t2\\end \u3042 \uD83D\uDE00"},"finish_reason":"stop"}]}"#;
        let content = extract_json_content(json).unwrap();
        assert_eq!(content, "Hello \"world\"!\nLine\t2\\end あ 😀");

        // Ensure "content" inside a string value does not fool the extractor.
        let tricky = r#"{"note":"fake \"content\":\"nope\"","choices":[{"message":{"role":"assistant","content" : "real reply"}}]}"#;
        assert_eq!(extract_json_content(tricky).unwrap(), "real reply");

        assert!(extract_json_content(r#"{"choices":[]}"#).is_err());
    }

    #[test]
    fn test_ask_chat_mock_tcp_server() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock listener");
        let port = listener.local_addr().unwrap().port();

        let server_handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept connection");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();

            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let n = stream.read(&mut chunk).expect("read request");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf);
                if let Some(header_end) = text.find("\r\n\r\n") {
                    let headers = &text[..header_end];
                    let content_len = headers
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= header_end + 4 + content_len {
                        break;
                    }
                }
            }

            let req = String::from_utf8(buf).expect("valid utf8 request");
            assert!(
                req.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"),
                "unexpected request line: {}",
                req
            );
            assert!(req.contains("Connection: close\r\n"));
            assert!(req.contains("Content-Type: application/json\r\n"));
            assert!(req.contains(r#""model":"test-model""#));
            assert!(req.contains(r#""role":"user""#));
            assert!(req.contains(r#""content":"こんにちは""#));

            let body = r#"{"id":"cmpl-123","object":"chat.completion","choices":[{"index":0,"message":{"role":"assistant","content":"<think>ok</think>\n司会: こんばんは！"},"finish_reason":"stop"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).expect("write response");
            stream.flush().unwrap();
        });

        let cfg = LlmConfig::from_parts("127.0.0.1", port, "/v1/chat/completions", "test-model", 5000);
        let messages = vec![
            ChatMessage::system("You are a host."),
            ChatMessage::user("こんにちは"),
        ];

        let reply = ask_chat(&cfg, &messages, 128, 0.7).expect("ask_chat should succeed");
        server_handle.join().expect("server thread panicked");

        assert_eq!(reply, "<think>ok</think>\n司会: こんばんは！");
        let dialogue = parse_dialogue_lines(&reply, "デフォルト");
        assert_eq!(dialogue, vec![("司会".to_string(), "こんばんは！".to_string())]);
    }

    #[test]
    fn test_decode_chunked_bytes_splits_multibyte_utf8_safely() {
        // Split 3-byte UTF-8 'あ' (E3 81 82) across two HTTP chunks
        let mut raw = Vec::new();
        raw.extend_from_slice(b"2\r\n");
        raw.extend_from_slice(&[0xE3, 0x81]);
        raw.extend_from_slice(b"\r\n1\r\n");
        raw.extend_from_slice(&[0x82]);
        raw.extend_from_slice(b"\r\n0\r\n\r\n");
        let decoded = decode_chunked_bytes(&raw).expect("decode split utf8");
        assert_eq!(String::from_utf8(decoded).unwrap(), "あ");
    }
}
