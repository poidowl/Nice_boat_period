//! Minimal zero-dependency HTTP server for OBS Browser Source (`overlay.html` + `/state.json`).
//!
//! Embeds `web/overlay.html` directly into the binary via `include_str!`, so OBS can simply point
//! a Browser Source at `http://127.0.0.1:<port>/` with zero external files or CORS issues.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

pub const OVERLAY_HTML: &str = include_str!("../web/overlay.html");

/// Spawn a background HTTP server on `127.0.0.1:<port>` serving `/` (`overlay.html`) and `/state.json`.
/// Returns the actual bound port (useful when `port == 0` in tests).
pub fn spawn_overlay_server(
    port: u16,
    state_json: Arc<Mutex<String>>,
    subtitle_json_path: Option<PathBuf>,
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
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let clean_path = path.split('?').next().unwrap_or("/");

            if clean_path == "/state.json" {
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
}
