//! Minimal zero-dependency HTTP server for OBS Browser Source (`overlay.html` + `/state.json`).
//!
//! Embeds `web/overlay.html` directly into the binary via `include_str!`, so OBS can simply point
//! a Browser Source at `http://127.0.0.1:<port>/` with zero external files or CORS issues.

use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

pub const OVERLAY_HTML: &str = include_str!("../web/overlay.html");
pub const MAX_QUEUED_COMMENTS: usize = 64;

pub type CommentQueue = Arc<Mutex<VecDeque<(String, String)>>>;

/// Spawn a background HTTP server on `127.0.0.1:<port>` serving `/` (`overlay.html`) and `/state.json`.
/// Returns the actual bound port (useful when `port == 0` in tests).
pub fn spawn_overlay_server(
    port: u16,
    state_json: Arc<Mutex<String>>,
    subtitle_json_path: Option<PathBuf>,
) -> Result<u16, String> {
    spawn_overlay_server_with_comments(port, state_json, subtitle_json_path, None)
}

/// Spawn the built-in overlay server with optional `POST /comment` viewer comment intake.
pub fn spawn_overlay_server_with_comments(
    port: u16,
    state_json: Arc<Mutex<String>>,
    subtitle_json_path: Option<PathBuf>,
    comments: Option<CommentQueue>,
) -> Result<u16, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("overlay bind 127.0.0.1:{}: {}", port, e))?;
    let bound_port = listener
        .local_addr()
        .map_err(|e| format!("overlay local_addr: {}", e))?
        .port();

    thread::spawn(move || {
        for stream_res in listener.incoming() {
            let Ok(mut stream) = stream_res else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
            let raw = read_http_request(&mut stream, 8192);
            if raw.is_empty() {
                continue;
            }
            let (head_bytes, body_bytes) = match raw.windows(4).position(|w| w == b"\r\n\r\n") {
                Some(pos) => (&raw[..pos], &raw[pos + 4..]),
                None => (&raw[..], &[][..]),
            };
            let head = String::from_utf8_lossy(head_bytes);
            let mut req_parts = head.lines().next().unwrap_or("").split_whitespace();
            let method = req_parts.next().unwrap_or("GET");
            let path = req_parts.next().unwrap_or("/");
            let clean_path = path.split('?').next().unwrap_or("/");

            if method.eq_ignore_ascii_case("POST") && clean_path == "/comment" {
                let body_str = String::from_utf8_lossy(body_bytes);
                let Some(ref queue) = comments else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: 31\r\nConnection: close\r\n\r\n{\"accepted\":false,\"reason\":\"off\"}",
                    );
                    continue;
                };
                let sp = extract_json_str(&body_str, "speaker")
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "視聴者".to_string());
                let tx = extract_json_str(&body_str, "text").unwrap_or_default();
                if tx.trim().is_empty() {
                    let _ = stream.write_all(
                        b"HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: 37\r\nConnection: close\r\n\r\n{\"accepted\":false,\"reason\":\"no_text\"}",
                    );
                    continue;
                }
                let queued = if let Ok(mut q) = queue.lock() {
                    while q.len() >= MAX_QUEUED_COMMENTS {
                        q.pop_front();
                    }
                    q.push_back((sp, tx));
                    q.len()
                } else {
                    0
                };
                let resp_body = format!(r#"{{"accepted":true,"queued":{}}}"#, queued);
                let resp = format!(
                    "HTTP/1.1 202 Accepted\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if clean_path == "/state.json" {
                let body = subtitle_json_path
                    .as_ref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| {
                        state_json
                            .lock()
                            .map(|g| g.clone())
                            .unwrap_or_else(|_| r#"{"state":"LIVE","speaker":"","subtitle":""}"#.to_string())
                    });
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if clean_path == "/" || clean_path == "/overlay.html" {
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    OVERLAY_HTML.len(),
                    OVERLAY_HTML
                );
                let _ = stream.write_all(resp.as_bytes());
            } else {
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found",
                );
            }
        }
    });

    Ok(bound_port)
}

fn read_http_request(stream: &mut std::net::TcpStream, max_bytes: usize) -> Vec<u8> {
    let mut raw = Vec::new();
    let mut tmp = [0u8; 2048];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;

    while raw.len() < max_bytes {
        let n = stream.read(&mut tmp).unwrap_or(0);
        if n == 0 {
            break;
        }
        let take = n.min(max_bytes - raw.len());
        raw.extend_from_slice(&tmp[..take]);
        if header_end.is_none() {
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let hdr = String::from_utf8_lossy(&raw[..pos]);
                for line in hdr.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("Content-Length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(hend) = header_end {
            if raw.len() >= hend + content_len {
                break;
            }
        }
    }
    raw
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\"", key);
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => break,
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    fn http_get(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let req = format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n", path);
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_embedded_overlay_html_and_live_state_json() {
        let shared = Arc::new(Mutex::new(
            r#"{"state":"NICE_BOAT","speaker":"","subtitle":""}"#.to_string(),
        ));
        let port = spawn_overlay_server(0, Arc::clone(&shared), None).unwrap();

        let html_resp = http_get(port, "/");
        assert!(html_resp.starts_with("HTTP/1.1 200 OK"));
        assert!(html_resp.contains("Nice boat."));
        assert!(html_resp.contains("boat-screen"));

        let json_resp = http_get(port, "/state.json");
        assert!(json_resp.starts_with("HTTP/1.1 200 OK"));
        assert!(json_resp.contains(r#""state":"NICE_BOAT""#));
    }

    #[test]
    fn accepts_post_comment_and_queues_it() {
        let shared = Arc::new(Mutex::new(
            r#"{"state":"LIVE","speaker":"","subtitle":""}"#.to_string(),
        ));
        let queue: CommentQueue = Arc::new(Mutex::new(VecDeque::new()));
        let port = spawn_overlay_server_with_comments(
            0,
            Arc::clone(&shared),
            None,
            Some(Arc::clone(&queue)),
        )
        .unwrap();

        let body = r#"{"speaker":"リスナーA","text":"今夜もぬるいね！"}"#;
        let req = format!(
            "POST /comment HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();

        assert!(resp.starts_with("HTTP/1.1 202 Accepted"));
        assert!(resp.contains(r#""accepted":true"#));
        let popped = queue.lock().unwrap().pop_front().unwrap();
        assert_eq!(popped, ("リスナーA".to_string(), "今夜もぬるいね！".to_string()));
    }
}
