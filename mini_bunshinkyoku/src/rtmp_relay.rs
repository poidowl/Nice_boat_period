//! Zero-`ps`-leakage local RTMP -> RTMPS (`openssl s_client`) proxy.
//!
//! `ffmpeg` publishes to `rtmp://127.0.0.1:<ephemeral_port>/<app>/<same_len_dummy_key>`.
//! This in-process TCP relay accepts exactly one local connection, closes the listener immediately,
//! passes the 3073-byte RTMP C0/C1/C2 handshake verbatim, and replaces every occurrence of the
//! dummy key across `releaseStream`, `FCPublish`, and `publish` (including across TCP `read()`
//! boundaries and multi-RTT command turns) before forwarding over TLS via `openssl s_client`.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::obs_import::RtmpEndpoint;

const RTMP_HANDSHAKE_BYTES: usize = 1 + 1536 + 1536; // C0 + C1 + C2
const COMMAND_SCAN_WINDOW_BYTES: usize = 131_072;

pub struct LocalRtmpRelay {
    local_url: String,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LocalRtmpRelay {
    pub fn spawn(endpoint: RtmpEndpoint) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| format!("rtmp_relay_bind_failed: {}", e))?;
        let local_port = listener
            .local_addr()
            .map_err(|e| format!("rtmp_relay_addr_failed: {}", e))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("rtmp_relay_nonblock_failed: {}", e))?;

        let dummy_key = generate_same_len_dummy(&endpoint.key);
        debug_assert_eq!(dummy_key.len(), endpoint.key.len());
        debug_assert_ne!(dummy_key, endpoint.key);

        let local_url = format!(
            "rtmp://127.0.0.1:{}/{}/{}",
            local_port, endpoint.app, dummy_key
        );
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop_flag);

        let worker = thread::spawn(move || {
            let accept_deadline = Instant::now() + Duration::from_secs(15);
            let client_stream = loop {
                if stop_bg.load(Ordering::Relaxed) || Instant::now() >= accept_deadline {
                    return;
                }
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => return,
                }
            };
            // Drop listener immediately so no second local process can connect to the ephemeral port.
            drop(listener);
            let _ = client_stream.set_nonblocking(false);
            let _ = client_stream.set_nodelay(true);

            if endpoint.tls {
                run_openssl_upstream(client_stream, &endpoint, dummy_key.as_bytes(), &stop_bg);
            } else {
                run_tcp_upstream(client_stream, &endpoint, dummy_key.as_bytes(), &stop_bg);
            }
        });

        Ok(Self {
            local_url,
            stop_flag,
            worker: Some(worker),
        })
    }

    /// Local URL safe to pass to `ffmpeg` on the command line (contains only `dummy_key`).
    pub fn local_ffmpeg_url(&self) -> &str {
        &self.local_url
    }

    pub fn shutdown(mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

fn generate_same_len_dummy(real_key: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let len = real_key.len();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5eed_cafe);
    let mut state = nanos ^ ((std::process::id() as u64) << 17) ^ 0x9e37_79b9_7f4a_7c15;

    let mut out = Vec::with_capacity(len);
    let prefix = b"__NBK_";
    if len >= 10 {
        out.extend_from_slice(prefix);
    }
    while out.len() < len {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let idx = (state.wrapping_mul(0x2545_f491_4f6c_dd1d) as usize) % ALPHABET.len();
        out.push(ALPHABET[idx]);
    }
    if !out.is_empty() && out == real_key.as_bytes() {
        out[0] = if out[0] == b'X' { b'Y' } else { b'X' };
    }
    String::from_utf8(out).expect("ASCII dummy key")
}

pub fn openssl_s_client_args(endpoint: &RtmpEndpoint) -> Vec<String> {
    let connect_arg = format!("{}:{}", endpoint.host, endpoint.port);
    vec![
        "s_client".to_string(),
        "-quiet".to_string(),
        "-verify_return_error".to_string(),
        "-verify_hostname".to_string(),
        endpoint.host.clone(),
        "-servername".to_string(),
        endpoint.host.clone(),
        "-connect".to_string(),
        connect_arg,
    ]
}

fn run_openssl_upstream(
    client: TcpStream,
    endpoint: &RtmpEndpoint,
    dummy: &[u8],
    stop_flag: &AtomicBool,
) {
    let args = openssl_s_client_args(endpoint);
    let Ok(mut child) = Command::new("openssl")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        let _ = client.shutdown(Shutdown::Both);
        return;
    };

    let (Some(up_in), Some(mut up_out)) = (child.stdin.take(), child.stdout.take()) else {
        kill_and_reap(&mut child);
        return;
    };
    let Ok(mut client_write) = client.try_clone() else {
        kill_and_reap(&mut child);
        return;
    };

    let down_worker = thread::spawn(move || {
        let _ = io::copy(&mut up_out, &mut client_write);
        let _ = client_write.shutdown(Shutdown::Both);
    });

    pump_client_to_upstream(client, up_in, dummy, endpoint.key.as_bytes(), stop_flag);
    kill_and_reap(&mut child);
    let _ = down_worker.join();
}

fn run_tcp_upstream(
    client: TcpStream,
    endpoint: &RtmpEndpoint,
    dummy: &[u8],
    stop_flag: &AtomicBool,
) {
    let Ok(upstream) = TcpStream::connect((endpoint.host.as_str(), endpoint.port)) else {
        let _ = client.shutdown(Shutdown::Both);
        return;
    };
    let _ = upstream.set_nodelay(true);
    let Ok(mut up_read) = upstream.try_clone() else {
        return;
    };
    let Ok(up_shutdown) = upstream.try_clone() else {
        return;
    };
    let Ok(mut client_write) = client.try_clone() else {
        return;
    };

    let down_worker = thread::spawn(move || {
        let _ = io::copy(&mut up_read, &mut client_write);
        let _ = client_write.shutdown(Shutdown::Both);
    });

    pump_client_to_upstream(client, upstream, dummy, endpoint.key.as_bytes(), stop_flag);
    let how = if stop_flag.load(Ordering::Relaxed) {
        Shutdown::Both
    } else {
        Shutdown::Write
    };
    let _ = up_shutdown.shutdown(how);
    let _ = down_worker.join();
}

fn kill_and_reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn pump_client_to_upstream<W: Write>(
    mut client_read: TcpStream,
    mut upstream_write: W,
    dummy: &[u8],
    real_key: &[u8],
    stop_flag: &AtomicBool,
) {
    let mut raw_buf = [0u8; 8192];
    let mut total_in = 0usize;
    let mut work: Vec<u8> = Vec::new();
    let mut timeout_armed = false;
    let _ = client_read.set_read_timeout(Some(Duration::from_millis(500)));

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        match client_read.read(&mut raw_buf) {
            Ok(0) => {
                if !work.is_empty() {
                    replace_in_place(&mut work, dummy, real_key);
                    let _ = upstream_write.write_all(&work);
                    let _ = upstream_write.flush();
                }
                break;
            }
            Ok(n) => {
                timeout_armed = false;
                let mut slice = &raw_buf[..n];

                // 1. Pass C0 + C1 + C2 (3073 bytes) straight through without buffering.
                if total_in < RTMP_HANDSHAKE_BYTES {
                    let hs_rem = (RTMP_HANDSHAKE_BYTES - total_in).min(slice.len());
                    if upstream_write.write_all(&slice[..hs_rem]).is_err()
                        || upstream_write.flush().is_err()
                    {
                        break;
                    }
                    total_in += hs_rem;
                    slice = &slice[hs_rem..];
                    if slice.is_empty() {
                        continue;
                    }
                }

                // 2. Command phase: replace all occurrences of `dummy` with `real_key`,
                //    holding back at most `k` bytes ONLY if the buffer ends with `&dummy[..k]`.
                let post_hs = total_in - RTMP_HANDSHAKE_BYTES;
                if post_hs < COMMAND_SCAN_WINDOW_BYTES && !dummy.is_empty() {
                    work.extend_from_slice(slice);
                    total_in += slice.len();
                    replace_in_place(&mut work, dummy, real_key);

                    let hold = longest_suffix_matching_prefix(&work, dummy);
                    let flush_len = work.len() - hold;
                    if flush_len > 0 {
                        if upstream_write.write_all(&work[..flush_len]).is_err()
                            || upstream_write.flush().is_err()
                        {
                            break;
                        }
                        work.drain(..flush_len);
                    }
                    if !work.is_empty() {
                        timeout_armed = true;
                    }
                } else {
                    if !work.is_empty() {
                        replace_in_place(&mut work, dummy, real_key);
                        if upstream_write.write_all(&work).is_err() {
                            break;
                        }
                        work.clear();
                    }
                    total_in += slice.len();
                    if upstream_write.write_all(slice).is_err() {
                        break;
                    }
                }
            }
            Err(ref e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                if timeout_armed {
                    timeout_armed = false;
                    if !work.is_empty() {
                        if upstream_write.write_all(&work).is_err()
                            || upstream_write.flush().is_err()
                        {
                            break;
                        }
                        work.clear();
                    }
                }
            }
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let _ = client_read.shutdown(Shutdown::Both);
}

fn replace_in_place(buf: &mut [u8], dummy: &[u8], real_key: &[u8]) {
    if dummy.is_empty() || dummy.len() != real_key.len() || buf.len() < dummy.len() {
        return;
    }
    let klen = dummy.len();
    let mut i = 0usize;
    while i + klen <= buf.len() {
        if &buf[i..i + klen] == dummy {
            buf[i..i + klen].copy_from_slice(real_key);
            i += klen;
        } else {
            i += 1;
        }
    }
}

fn longest_suffix_matching_prefix(buf: &[u8], pattern: &[u8]) -> usize {
    if buf.is_empty() || pattern.len() <= 1 {
        return 0;
    }
    let max_k = (pattern.len() - 1).min(buf.len());
    for k in (1..=max_k).rev() {
        if &buf[buf.len() - k..] == &pattern[..k] {
            return k;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_dummy_key_across_multi_rtt_commands_and_split_tcp_reads() {
        let upstream_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let real_key = "yt-secret-key-9988-7766";

        let server_thread = thread::spawn(move || -> Vec<u8> {
            let (mut srv, _) = upstream_listener.accept().unwrap();
            let mut captured = Vec::new();
            let mut hs = vec![0u8; RTMP_HANDSHAKE_BYTES];
            srv.read_exact(&mut hs).unwrap();
            captured.extend_from_slice(&hs);

            // Round 1: read `connect("live2")` and reply `_result` so client proceeds
            let mut tmp = [0u8; 256];
            let n1 = srv.read(&mut tmp).unwrap();
            captured.extend_from_slice(&tmp[..n1]);
            srv.write_all(b"_result_connect_ok").unwrap();
            srv.flush().unwrap();

            // Round 2: read `releaseStream` + `FCPublish` + `createStream`, reply `_result`
            let n2 = srv.read(&mut tmp).unwrap();
            captured.extend_from_slice(&tmp[..n2]);
            srv.write_all(b"_result_stream_1").unwrap();
            srv.flush().unwrap();

            // Round 3: read `publish` (sent in two split chunks across dummy key)
            srv.read_to_end(&mut captured).unwrap();
            captured
        });

        let ep = RtmpEndpoint {
            tls: false,
            host: "127.0.0.1".into(),
            port: upstream_port,
            app: "live2".into(),
            key: real_key.into(),
        };
        let relay = LocalRtmpRelay::spawn(ep).unwrap();
        let ffmpeg_url = relay.local_ffmpeg_url().to_string();
        assert!(!ffmpeg_url.contains(real_key));

        // Extract host:port and dummy key from `rtmp://127.0.0.1:<port>/live2/<dummy>`
        let stripped = ffmpeg_url.strip_prefix("rtmp://").unwrap();
        let (relay_addr, path_rest) = stripped.split_once('/').unwrap();
        let (_, dummy_key) = path_rest.split_once('/').unwrap();
        assert_eq!(dummy_key.len(), real_key.len());

        let mut client = TcpStream::connect(relay_addr).unwrap();
        client.set_nodelay(true).unwrap();

        // Send 3073-byte C0+C1+C2 handshake
        client.write_all(&vec![0x03u8; RTMP_HANDSHAKE_BYTES]).unwrap();
        // Send connect("live2") and wait for server reply (proves zero holdback deadlock
        // AND causally guarantees worker has already executed accept() + drop(listener)!)
        client.write_all(b"AMF0:connect:live2").unwrap();
        client.flush().unwrap();
        let mut ack = [0u8; 64];
        let a1 = client.read(&mut ack).unwrap();
        assert_eq!(&ack[..a1], b"_result_connect_ok");

        // Second connection attempt to the ephemeral port must fail now that listener is dropped
        assert!(TcpStream::connect(relay_addr).is_err());

        // Send releaseStream + FCPublish + createStream
        let cmd2 = format!("releaseStream({})|FCPublish({})|createStream", dummy_key, dummy_key);
        client.write_all(cmd2.as_bytes()).unwrap();
        client.flush().unwrap();
        let a2 = client.read(&mut ack).unwrap();
        assert_eq!(&ack[..a2], b"_result_stream_1");

        // Send publish(dummy_key) deliberately split right in the middle of `dummy_key`!
        let split_at = dummy_key.len() / 2;
        let part_a = format!("publish({}", &dummy_key[..split_at]);
        let part_b = format!("{},live)|FLV_MEDIA_DATA", &dummy_key[split_at..]);
        client.write_all(part_a.as_bytes()).unwrap();
        client.flush().unwrap();
        thread::sleep(Duration::from_millis(5));
        client.write_all(part_b.as_bytes()).unwrap();
        client.flush().unwrap();
        drop(client);

        let received = server_thread.join().unwrap();
        relay.shutdown();

        let after_hs = String::from_utf8_lossy(&received[RTMP_HANDSHAKE_BYTES..]);
        assert!(!after_hs.contains(dummy_key), "dummy key leaked upstream: {}", after_hs);
        let expected_sub = format!(
            "releaseStream({})|FCPublish({})|createStream",
            real_key, real_key
        );
        let expected_pub = format!("publish({},live)|FLV_MEDIA_DATA", real_key);
        assert!(after_hs.contains(&expected_sub), "got: {}", after_hs);
        assert!(after_hs.contains(&expected_pub), "got: {}", after_hs);
    }

    #[test]
    fn shutdown_unblocks_even_with_idle_connected_client() {
        let upstream_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let srv = thread::spawn(move || {
            let (mut s, _) = upstream_listener.accept().unwrap();
            let mut buf = [0u8; 64];
            let _ = s.read(&mut buf);
        });

        let ep = RtmpEndpoint {
            tls: false,
            host: "127.0.0.1".into(),
            port: upstream_port,
            app: "live2".into(),
            key: "yt-idle-key-1234-5678".into(),
        };
        let relay = LocalRtmpRelay::spawn(ep).unwrap();
        let stripped = relay.local_ffmpeg_url().strip_prefix("rtmp://").unwrap();
        let (relay_addr, _) = stripped.split_once('/').unwrap();
        let _idle_client = TcpStream::connect(relay_addr).unwrap();
        thread::sleep(Duration::from_millis(50));

        let t0 = Instant::now();
        relay.shutdown();
        assert!(
            t0.elapsed() < Duration::from_secs(2),
            "relay.shutdown hung on idle client: {:?}",
            t0.elapsed()
        );
        let _ = srv.join();
    }

    #[test]
    fn openssl_s_client_args_enforces_tls_cert_and_hostname_verification() {
        let ep = RtmpEndpoint {
            tls: true,
            host: "a.rtmps.youtube.com".into(),
            port: 443,
            app: "live2".into(),
            key: "secret-stream-key".into(),
        };
        let args = openssl_s_client_args(&ep);
        assert!(args.contains(&"-verify_return_error".to_string()));
        let vh_pos = args
            .iter()
            .position(|a| a == "-verify_hostname")
            .expect("missing -verify_hostname");
        assert_eq!(args.get(vh_pos + 1).map(String::as_str), Some("a.rtmps.youtube.com"));
        let sni_pos = args
            .iter()
            .position(|a| a == "-servername")
            .expect("missing -servername");
        assert_eq!(args.get(sni_pos + 1).map(String::as_str), Some("a.rtmps.youtube.com"));
        assert!(!args.iter().any(|a| a.contains("secret-stream-key")));
    }
}
