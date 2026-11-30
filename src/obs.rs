//! Minimal OBS WebSocket v5 client implemented with pure Rust `std` only.
//!
//! Supports RFC 6455 WebSocket handshake & framing, SHA-1, SHA-256, Base64,
//! OBS WebSocket v5 authentication, and `SetCurrentProgramScene`.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_WS_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;

static NONCE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Configuration for connecting to an OBS WebSocket v5 server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    pub password: Option<String>,
    pub timeout_ms: u64,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 4455,
            password: None,
            timeout_ms: 5000,
        }
    }
}

/// Minimal OBS WebSocket v5 client over a raw `TcpStream`.
pub struct ObsClient {
    stream: TcpStream,
    next_request_id: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamStatus {
    pub active: bool,
    pub reconnecting: bool,
    pub duration_ms: u64,
}

impl ObsClient {
    /// Connects to the OBS WebSocket v5 server, performs the RFC 6455 HTTP
    /// upgrade handshake, reads `op: 0` (Hello), sends `op: 1` (Identify) with
    /// optional SHA-256 authentication, and verifies `op: 2` (Identified).
    pub fn connect(cfg: &ObsConfig) -> Result<Self, String> {
        let timeout = Duration::from_millis(cfg.timeout_ms.max(1));
        let addr_str = format!("{}:{}", cfg.host, cfg.port);
        let addrs: Vec<_> = addr_str
            .to_socket_addrs()
            .map_err(|e| format!("failed to resolve {addr_str}: {e}"))?
            .collect();

        if addrs.is_empty() {
            return Err(format!("no socket addresses resolved for {addr_str}"));
        }

        let mut last_err = None;
        let mut connected = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(s) => {
                    connected = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }

        let mut stream = connected.ok_or_else(|| {
            format!(
                "failed to connect to {addr_str}: {}",
                last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "unknown error".to_string())
            )
        })?;

        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| format!("failed to set read timeout: {e}"))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| format!("failed to set write timeout: {e}"))?;
        let _ = stream.set_nodelay(true);

        // 1. RFC 6455 HTTP Upgrade handshake
        let ws_key = generate_ws_key();
        let expected_accept = compute_ws_accept(&ws_key);
        let request = format!(
            "GET / HTTP/1.1\r\n\
             Host: {}:{}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {}\r\n\
             Sec-WebSocket-Version: 13\r\n\
             \r\n",
            cfg.host, cfg.port, ws_key
        );
        stream
            .write_all(request.as_bytes())
            .map_err(|e| format!("failed to write WebSocket handshake: {e}"))?;
        stream
            .flush()
            .map_err(|e| format!("failed to flush WebSocket handshake: {e}"))?;

        let response_headers = read_http_headers(&mut stream)?;
        verify_handshake_response(&response_headers, &expected_accept)?;

        let mut client = Self {
            stream,
            next_request_id: 1,
        };

        // 2. Read OBS op: 0 (Hello)
        let hello = client.read_text_frame()?;
        let hello_op = json_extract_i64(&hello, "op")
            .ok_or_else(|| format!("missing op in OBS Hello: {hello}"))?;
        if hello_op != 0 {
            return Err(format!("expected OBS Hello (op=0), got op={hello_op}"));
        }

        // 3. Build & send OBS op: 1 (Identify)
        let challenge = json_extract_string(&hello, "challenge");
        let salt = json_extract_string(&hello, "salt");

        let identify_payload = match (challenge, salt) {
            (Some(challenge), Some(salt)) => {
                let password = cfg.password.as_deref().ok_or_else(|| {
                    "OBS server requires authentication, but no password was configured".to_string()
                })?;
                let auth = compute_obs_auth(password, &salt, &challenge);
                format!(
                    r#"{{"op":1,"d":{{"rpcVersion":1,"authentication":"{}"}}}}"#,
                    json_escape(&auth)
                )
            }
            _ => r#"{"op":1,"d":{"rpcVersion":1}}"#.to_string(),
        };

        client.write_text_frame(&identify_payload)?;

        // 4. Read OBS op: 2 (Identified)
        let identified = client.read_text_frame()?;
        let id_op = json_extract_i64(&identified, "op")
            .ok_or_else(|| format!("missing op in OBS Identified: {identified}"))?;
        if id_op != 2 {
            return Err(format!("expected OBS Identified (op=2), got op={id_op}"));
        }

        Ok(client)
    }

    /// Sends an OBS `SetCurrentProgramScene` request (`op: 6`) and waits for
    /// the matching `RequestResponse` (`op: 7`), verifying `result: true`.
    pub fn set_current_program_scene(&mut self, scene_name: &str) -> Result<(), String> {
        let data = format!(r#"{{"sceneName":"{}"}}"#, json_escape(scene_name));
        self.send_request("SetCurrentProgramScene", &data)
    }

    /// Updates an OBS `ffmpeg_source` input's `local_file` via `SetInputSettings` (`op: 6`)
    /// so generated VOICEVOX WAVs play directly into OBS's broadcast audio mixer.
    pub fn set_input_local_file(&mut self, input_name: &str, local_file: &str) -> Result<(), String> {
        let data = format!(
            r#"{{"inputName":"{}","inputSettings":{{"local_file":"{}","is_local_file":true,"looping":false,"restart_on_activate":true}},"overlay":true}}"#,
            json_escape(input_name),
            json_escape(local_file)
        );
        self.send_request("SetInputSettings", &data)
    }

    /// Queries OBS `GetStreamStatus` (`op: 6`) to inspect whether the live stream is active or reconnecting.
    pub fn get_stream_status(&mut self) -> Result<StreamStatus, String> {
        let msg = self.send_request_raw("GetStreamStatus", "{}")?;
        Ok(StreamStatus {
            active: json_extract_bool(&msg, "outputActive").unwrap_or(false),
            reconnecting: json_extract_bool(&msg, "outputReconnecting").unwrap_or(false),
            duration_ms: json_extract_i64(&msg, "outputDuration").unwrap_or(0).max(0) as u64,
        })
    }

    fn send_request(&mut self, request_type: &str, request_data_json: &str) -> Result<(), String> {
        self.send_request_raw(request_type, request_data_json).map(|_| ())
    }

    fn send_request_raw(&mut self, request_type: &str, request_data_json: &str) -> Result<String, String> {
        let req_id = format!("req-{}", self.next_request_id);
        self.next_request_id = self.next_request_id.wrapping_add(1);

        let payload = format!(
            r#"{{"op":6,"d":{{"requestType":"{}","requestId":"{}","requestData":{}}}}}"#,
            json_escape(request_type),
            json_escape(&req_id),
            request_data_json
        );
        self.write_text_frame(&payload)?;

        // Skip unrelated frames (such as op: 5 Event notifications) until we
        // receive the matching op: 7 RequestResponse.
        for _ in 0..64 {
            let msg = self.read_text_frame()?;
            let op = match json_extract_i64(&msg, "op") {
                Some(v) => v,
                None => continue,
            };
            if op != 7 {
                continue;
            }
            if json_extract_string(&msg, "requestId").as_deref() != Some(req_id.as_str()) {
                continue;
            }
            let ok = json_extract_bool(&msg, "result").unwrap_or(false);
            if ok {
                return Ok(msg);
            }
            let code = json_extract_i64(&msg, "code")
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".to_string());
            let comment = json_extract_string(&msg, "comment").unwrap_or_default();
            return Err(format!(
                "{request_type} failed (code={code}): {comment}"
            ));
        }

        Err(format!(
            "did not receive RequestResponse for {req_id} within frame limit"
        ))
    }

    fn write_text_frame(&mut self, text: &str) -> Result<(), String> {
        write_ws_frame(&mut self.stream, 0x1, text.as_bytes(), true)
    }

    fn read_text_frame(&mut self) -> Result<String, String> {
        loop {
            let (opcode, payload) = read_ws_frame(&mut self.stream)?;
            match opcode {
                0x1 => {
                    return String::from_utf8(payload)
                        .map_err(|e| format!("invalid UTF-8 in WebSocket text frame: {e}"));
                }
                0x9 => {
                    // Ping -> reply with Pong carrying the same payload
                    write_ws_frame(&mut self.stream, 0xA, &payload, true)?;
                }
                0xA => {
                    // Unsolicited Pong -> ignore
                }
                0x8 => {
                    let close_code = if payload.len() >= 2 {
                        Some(u16::from_be_bytes([payload[0], payload[1]]))
                    } else {
                        None
                    };
                    return Err(format!(
                        "WebSocket closed by server (code={close_code:?})"
                    ));
                }
                other => {
                    return Err(format!("unexpected WebSocket opcode: 0x{other:02x}"));
                }
            }
        }
    }
}

/// Computes the OBS WebSocket v5 authentication string:
/// `base64(sha256(base64(sha256(password + salt)) + challenge))`
pub fn compute_obs_auth(password: &str, salt: &str, challenge: &str) -> String {
    let mut secret_input = String::with_capacity(password.len() + salt.len());
    secret_input.push_str(password);
    secret_input.push_str(salt);
    let secret = base64_encode(&sha256(secret_input.as_bytes()));

    let mut auth_input = String::with_capacity(secret.len() + challenge.len());
    auth_input.push_str(&secret);
    auth_input.push_str(challenge);
    base64_encode(&sha256(auth_input.as_bytes()))
}

/// Computes `Sec-WebSocket-Accept` per RFC 6455.
fn compute_ws_accept(ws_key: &str) -> String {
    let mut combined = String::with_capacity(ws_key.len() + WS_GUID.len());
    combined.push_str(ws_key);
    combined.push_str(WS_GUID);
    base64_encode(&sha1(combined.as_bytes()))
}

/// Generates a 16-byte Base64-encoded `Sec-WebSocket-Key`.
fn generate_ws_key() -> String {
    let bytes = pseudo_random_bytes();
    base64_encode(&bytes)
}

fn generate_mask_key() -> [u8; 4] {
    let bytes = pseudo_random_bytes();
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

fn pseudo_random_bytes() -> [u8; 16] {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = NONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id() as u64;

    let mut seed = [0u8; 32];
    seed[0..16].copy_from_slice(&nanos.to_le_bytes());
    seed[16..24].copy_from_slice(&seq.to_le_bytes());
    seed[24..32].copy_from_slice(&pid.to_le_bytes());

    let digest = sha256(&seed);
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[0..16]);
    out
}

/// Reads HTTP response headers byte-by-byte until `\r\n\r\n` so no subsequent
/// WebSocket frame bytes are consumed into an internal buffer.
fn read_http_headers<R: Read>(reader: &mut R) -> Result<String, String> {
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];

    while buf.len() < MAX_HTTP_HEADER_BYTES {
        reader
            .read_exact(&mut byte)
            .map_err(|e| format!("failed to read HTTP handshake response: {e}"))?;
        buf.push(byte[0]);
        if buf.len() >= 4 && &buf[buf.len() - 4..] == b"\r\n\r\n" {
            return String::from_utf8(buf)
                .map_err(|e| format!("HTTP handshake response is not valid UTF-8: {e}"));
        }
    }

    Err("HTTP handshake response headers exceeded maximum length".to_string())
}

fn verify_handshake_response(headers: &str, expected_accept: &str) -> Result<(), String> {
    let mut lines = headers.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "empty HTTP handshake response".to_string())?;
    let mut parts = status_line.split_whitespace();
    let _http_ver = parts.next();
    let status_code = parts.next();
    if status_code != Some("101") {
        return Err(format!(
            "WebSocket upgrade rejected, status line: {status_line}"
        ));
    }

    let mut accept_header = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                accept_header = Some(value.trim());
            }
        }
    }

    match accept_header {
        Some(actual) if actual == expected_accept => Ok(()),
        Some(actual) => Err(format!(
            "Sec-WebSocket-Accept mismatch: expected {expected_accept}, got {actual}"
        )),
        None => Err("missing Sec-WebSocket-Accept header in handshake response".to_string()),
    }
}

/// Writes a single RFC 6455 WebSocket frame (FIN=1).
/// Client-to-server frames MUST set `masked = true`.
fn write_ws_frame<W: Write>(
    writer: &mut W,
    opcode: u8,
    payload: &[u8],
    masked: bool,
) -> Result<(), String> {
    let len = payload.len();
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0F));

    let mask_bit = if masked { 0x80u8 } else { 0x00u8 };
    if len <= 125 {
        header.push(mask_bit | (len as u8));
    } else if len <= 65535 {
        header.push(mask_bit | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(mask_bit | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }

    if masked {
        let mask = generate_mask_key();
        header.extend_from_slice(&mask);
        writer
            .write_all(&header)
            .map_err(|e| format!("failed to write WebSocket frame header: {e}"))?;

        let mut masked_payload = Vec::with_capacity(len);
        for (i, &b) in payload.iter().enumerate() {
            masked_payload.push(b ^ mask[i & 3]);
        }
        writer
            .write_all(&masked_payload)
            .map_err(|e| format!("failed to write WebSocket frame payload: {e}"))?;
    } else {
        writer
            .write_all(&header)
            .map_err(|e| format!("failed to write WebSocket frame header: {e}"))?;
        writer
            .write_all(payload)
            .map_err(|e| format!("failed to write WebSocket frame payload: {e}"))?;
    }

    writer
        .flush()
        .map_err(|e| format!("failed to flush WebSocket frame: {e}"))?;
    Ok(())
}

/// Reads a single RFC 6455 WebSocket frame (supports 7-bit, 16-bit, and 64-bit
/// payload lengths, as well as masked or unmasked payloads).
fn read_ws_frame<R: Read>(reader: &mut R) -> Result<(u8, Vec<u8>), String> {
    let mut first_two = [0u8; 2];
    reader
        .read_exact(&mut first_two)
        .map_err(|e| format!("failed to read WebSocket frame header: {e}"))?;

    let opcode = first_two[0] & 0x0F;
    let masked = (first_two[1] & 0x80) != 0;
    let len_code = first_two[1] & 0x7F;

    let payload_len: usize = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut ext = [0u8; 2];
            reader
                .read_exact(&mut ext)
                .map_err(|e| format!("failed to read 16-bit WebSocket length: {e}"))?;
            u16::from_be_bytes(ext) as usize
        }
        127 => {
            let mut ext = [0u8; 8];
            reader
                .read_exact(&mut ext)
                .map_err(|e| format!("failed to read 64-bit WebSocket length: {e}"))?;
            let n = u64::from_be_bytes(ext);
            usize::try_from(n)
                .map_err(|_| format!("WebSocket frame length overflows usize: {n}"))?
        }
        _ => unreachable!(),
    };

    if payload_len > MAX_WS_PAYLOAD_BYTES {
        return Err(format!(
            "WebSocket frame payload too large: {payload_len} bytes"
        ));
    }

    let mask_key = if masked {
        let mut mk = [0u8; 4];
        reader
            .read_exact(&mut mk)
            .map_err(|e| format!("failed to read WebSocket mask key: {e}"))?;
        Some(mk)
    } else {
        None
    };

    let mut payload = vec![0u8; payload_len];
    reader
        .read_exact(&mut payload)
        .map_err(|e| format!("failed to read WebSocket frame payload: {e}"))?;

    if let Some(mk) = mask_key {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mk[i & 3];
        }
    }

    Ok((opcode, payload))
}

// ---------------------------------------------------------------------------
// Pure Rust SHA-1 (FIPS 180-4)
// ---------------------------------------------------------------------------

/// Computes the SHA-1 digest of `data`.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);

        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

// ---------------------------------------------------------------------------
// Pure Rust SHA-256 (FIPS 180-4)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Computes the SHA-256 digest of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// Pure Rust Base64 (RFC 4648 standard alphabet)
// ---------------------------------------------------------------------------

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `data` into standard RFC 4648 Base64 with `=` padding.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i + 3 <= data.len() {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | (data[i + 2] as u32);
        out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(B64_TABLE[(n & 0x3F) as usize] as char);
        i += 3;
    }

    let rem = data.len() - i;
    if rem == 1 {
        let n = (data[i] as u32) << 16;
        out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8);
        out.push(B64_TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }

    out
}

// ---------------------------------------------------------------------------
// Minimal JSON helpers (zero-dependency)
// ---------------------------------------------------------------------------

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\n' => out.push_str(r#"\n"#),
            '\r' => out.push_str(r#"\r"#),
            '\t' => out.push_str(r#"\t"#),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// Finds the byte slice starting immediately after `"<key>"\s*:\s*`.
fn json_find_value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let bytes = json.as_bytes();
    let mut search_from = 0;

    while let Some(pos) = json[search_from..].find(&needle) {
        let after_key = search_from + pos + needle.len();
        let rest = json[after_key..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            // Make sure the key wasn't preceded by an unescaped backslash
            let key_start = search_from + pos;
            if key_start == 0 || bytes[key_start - 1] != b'\\' {
                return Some(after_colon.trim_start());
            }
        }
        search_from = after_key;
    }

    None
}

fn json_extract_i64(json: &str, key: &str) -> Option<i64> {
    let val = json_find_value(json, key)?;
    let bytes = val.as_bytes();
    let mut end = 0;
    if bytes.first() == Some(&b'-') {
        end = 1;
    }
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == 0 || (end == 1 && bytes[0] == b'-') {
        return None;
    }
    val[..end].parse::<i64>().ok()
}

fn json_extract_bool(json: &str, key: &str) -> Option<bool> {
    let val = json_find_value(json, key)?;
    if val.starts_with("true") {
        Some(true)
    } else if val.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_extract_string(json: &str, key: &str) -> Option<String> {
    let val = json_find_value(json, key)?;
    let mut chars = val.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            match ch {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn to_hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    #[test]
    fn test_sha1_vectors() {
        assert_eq!(
            to_hex(&sha1(b"")),
            "da39a3ee5e6b4b0d3255bfef95601890afd80709"
        );
        assert_eq!(
            to_hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            to_hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // RFC 6455 Sec-WebSocket-Accept vector
        assert_eq!(
            compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn test_sha256_vectors() {
        assert_eq!(
            to_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            to_hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn test_base64_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn test_compute_obs_auth_vector() {
        // OBS WebSocket v5 official protocol documentation test vector
        let password = "supersecretpassword";
        let salt = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
        let challenge = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";
        let expected = "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=";
        assert_eq!(compute_obs_auth(password, salt, challenge), expected);
    }

    #[test]
    fn test_mock_obs_v5_round_trip() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock OBS server");
        let port = listener.local_addr().expect("local_addr").port();

        let password = "supersecretpassword";
        let salt = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
        let challenge = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";
        let expected_auth = compute_obs_auth(password, salt, challenge);

        let server_handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept client");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();

            // 1. Read client HTTP upgrade request
            let req_headers = read_http_headers(&mut stream).expect("read client HTTP headers");
            let mut ws_key = None;
            for line in req_headers.split("\r\n") {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                        ws_key = Some(v.trim().to_string());
                    }
                }
            }
            let ws_key = ws_key.expect("client sent Sec-WebSocket-Key");
            let accept = compute_ws_accept(&ws_key);

            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\n\
                 Upgrade: websocket\r\n\
                 Connection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n\
                 \r\n"
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();

            // 2. Send OBS op: 0 Hello (unmasked server text frame, >125 bytes to exercise 16-bit length)
            let hello = format!(
                r#"{{"op":0,"d":{{"obsWebSocketVersion":"5.3.0","rpcVersion":1,"authentication":{{"challenge":"{challenge}","salt":"{salt}"}}}}}}"#
            );
            assert!(hello.len() > 125, "hello should exercise 16-bit frame length");
            write_ws_frame(&mut stream, 0x1, hello.as_bytes(), false).unwrap();

            // 3. Read client op: 1 Identify (masked client text frame)
            let (op, payload) = read_ws_frame(&mut stream).unwrap();
            assert_eq!(op, 0x1);
            let identify = String::from_utf8(payload).unwrap();
            assert_eq!(json_extract_i64(&identify, "op"), Some(1));
            assert_eq!(
                json_extract_string(&identify, "authentication").as_deref(),
                Some(expected_auth.as_str())
            );

            // 4. Send OBS op: 2 Identified
            let identified = r#"{"op":2,"d":{"negotiatedRpcVersion":1}}"#;
            write_ws_frame(&mut stream, 0x1, identified.as_bytes(), false).unwrap();

            // 5. Read client op: 6 SetCurrentProgramScene
            let (op, payload) = read_ws_frame(&mut stream).unwrap();
            assert_eq!(op, 0x1);
            let req = String::from_utf8(payload).unwrap();
            assert_eq!(json_extract_i64(&req, "op"), Some(6));
            assert_eq!(
                json_extract_string(&req, "requestType").as_deref(),
                Some("SetCurrentProgramScene")
            );
            assert_eq!(
                json_extract_string(&req, "sceneName").as_deref(),
                Some("NICE_BOAT")
            );
            let req_id = json_extract_string(&req, "requestId").expect("requestId present");

            // Send an unrelated op: 5 Event first to verify client skips events
            let event = r#"{"op":5,"d":{"eventType":"CurrentProgramSceneChanged","eventIntent":4,"eventData":{"sceneName":"NICE_BOAT"}}}"#;
            write_ws_frame(&mut stream, 0x1, event.as_bytes(), false).unwrap();

            // 6. Send op: 7 RequestResponse with result: true
            let resp_frame = format!(
                r#"{{"op":7,"d":{{"requestType":"SetCurrentProgramScene","requestId":"{req_id}","requestStatus":{{"result":true,"code":100}}}}}}"#
            );
            write_ws_frame(&mut stream, 0x1, resp_frame.as_bytes(), false).unwrap();

            // 7. Read op: 6 SetInputSettings (ffmpeg_source voice local_file)
            let (op2, payload2) = read_ws_frame(&mut stream).unwrap();
            assert_eq!(op2, 0x1);
            let req2 = String::from_utf8(payload2).unwrap();
            assert_eq!(
                json_extract_string(&req2, "requestType").as_deref(),
                Some("SetInputSettings")
            );
            assert_eq!(
                json_extract_string(&req2, "inputName").as_deref(),
                Some("voice")
            );
            assert_eq!(
                json_extract_string(&req2, "local_file").as_deref(),
                Some("/tmp/nice_boat_obs_000001.wav")
            );
            let req_id2 = json_extract_string(&req2, "requestId").expect("requestId2 present");
            let resp_frame2 = format!(
                r#"{{"op":7,"d":{{"requestType":"SetInputSettings","requestId":"{req_id2}","requestStatus":{{"result":true,"code":100}}}}}}"#
            );
            write_ws_frame(&mut stream, 0x1, resp_frame2.as_bytes(), false).unwrap();

            // 8. Read op: 6 GetStreamStatus
            let (op3, payload3) = read_ws_frame(&mut stream).unwrap();
            assert_eq!(op3, 0x1);
            let req3 = String::from_utf8(payload3).unwrap();
            assert_eq!(
                json_extract_string(&req3, "requestType").as_deref(),
                Some("GetStreamStatus")
            );
            let req_id3 = json_extract_string(&req3, "requestId").expect("requestId3 present");
            let resp_frame3 = format!(
                r#"{{"op":7,"d":{{"requestType":"GetStreamStatus","requestId":"{req_id3}","requestStatus":{{"result":true,"code":100}},"responseData":{{"outputActive":true,"outputReconnecting":false,"outputDuration":123456}}}}}}"#
            );
            write_ws_frame(&mut stream, 0x1, resp_frame3.as_bytes(), false).unwrap();
        });

        let cfg = ObsConfig {
            host: "127.0.0.1".to_string(),
            port,
            password: Some(password.to_string()),
            timeout_ms: 5000,
        };

        let mut client = ObsClient::connect(&cfg).expect("ObsClient::connect");
        client
            .set_current_program_scene("NICE_BOAT")
            .expect("set_current_program_scene(NICE_BOAT)");
        client
            .set_input_local_file("voice", "/tmp/nice_boat_obs_000001.wav")
            .expect("set_input_local_file(voice)");
        let st = client.get_stream_status().expect("get_stream_status");
        assert!(st.active);
        assert!(!st.reconnecting);
        assert_eq!(st.duration_ms, 123456);

        server_handle.join().expect("mock OBS server thread panicked");
    }
}
