//! OBS Studio profile reader (`--from-obs`) and active OBS process interlock.
//!
//! Reads `global.ini` (`ProfileDir` -> `Profile`) and `basic/profiles/<dir>/service.json`
//! directly into memory without ever logging, printing, or persisting the stream key.

use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, PartialEq, Eq)]
pub struct RtmpEndpoint {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    pub app: String,
    pub key: String,
}

impl fmt::Debug for RtmpEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RtmpEndpoint")
            .field("tls", &self.tls)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("app", &self.app)
            .field("key", &format!("<REDACTED:{}B>", self.key.len()))
            .finish()
    }
}

impl RtmpEndpoint {
    /// Parse OBS `service.json` `"server"` + `"key"` (plus optional `"service"` name) into a validated endpoint.
    pub fn from_server_and_key(
        server: &str,
        key: &str,
        service_hint: Option<&str>,
    ) -> Result<Self, String> {
        let clean_key = key.trim();
        if clean_key.is_empty() {
            return Err(
                "obs_service_empty_key: service.json has an empty stream key (check OAuth vs stream-key mode)"
                    .into(),
            );
        }
        if !clean_key.is_ascii() || clean_key.chars().any(char::is_control) {
            return Err("obs_service_invalid_key_chars: stream key must be printable ASCII".into());
        }

        let srv_trimmed = server.trim();
        let resolved_server = if srv_trimmed.is_empty() || srv_trimmed.eq_ignore_ascii_case("auto") {
            let hint = service_hint.unwrap_or("");
            if hint.to_ascii_lowercase().contains("youtube") {
                "rtmps://a.rtmp.youtube.com:443/live2"
            } else {
                return Err(
                    "obs_service_auto_server: server is 'auto' for non-YouTube service; set explicit server URL"
                        .into(),
                );
            }
        } else {
            srv_trimmed
        };

        let (tls, default_port, rest) = if let Some(r) = resolved_server.strip_prefix("rtmps://") {
            (true, 443u16, r)
        } else if let Some(r) = resolved_server.strip_prefix("rtmp://") {
            (false, 1935u16, r)
        } else {
            return Err("obs_service_unsupported_scheme: expected rtmps:// or rtmp://".into());
        };

        let rest = rest.trim_end_matches('/');
        let (host_port, app) = rest
            .split_once('/')
            .ok_or_else(|| String::from("obs_service_missing_app_path"))?;
        let app = app.trim_matches('/');
        if app.is_empty() {
            return Err("obs_service_empty_app_path".into());
        }

        let (host, port) = parse_host_port(host_port, default_port)?;
        Ok(Self {
            tls,
            host,
            port,
            app: app.to_string(),
            key: clean_key.to_string(),
        })
    }

    /// Parse a full URL `rtmp(s)://host[:port]/app/key` into an `RtmpEndpoint`.
    pub fn from_full_url(url: &str) -> Result<Self, String> {
        let trimmed = url.trim().trim_end_matches('/');
        let scheme_end = trimmed
            .find("://")
            .ok_or_else(|| String::from("rtmp_url_missing_scheme"))?;
        let after_scheme = &trimmed[scheme_end + 3..];
        let last_slash = after_scheme
            .rfind('/')
            .ok_or_else(|| String::from("rtmp_url_missing_stream_key"))?;
        let server_part = &trimmed[..scheme_end + 3 + last_slash];
        let key_part = &after_scheme[last_slash + 1..];
        Self::from_server_and_key(server_part, key_part, None)
    }

    /// Upgrade plaintext YouTube RTMP (`rtmp://*.rtmp.youtube.com:1935/...`) to encrypted RTMPS (`:443`)
    /// so `LocalRtmpRelay` + `openssl s_client` always protects the stream key on the wire.
    pub fn upgrade_youtube_tls(mut self) -> Self {
        if !self.tls && self.host.to_ascii_lowercase().ends_with(".rtmp.youtube.com") {
            self.tls = true;
            if self.port == 1935 {
                self.port = 443;
            }
        }
        self
    }

    /// Public `tcUrl` (`rtmp(s)://host:port/app`) safe to pass to `ffmpeg -rtmp_tcurl` (contains zero key).
    pub fn public_tcurl(&self) -> String {
        let scheme = if self.tls { "rtmps" } else { "rtmp" };
        format!("{}://{}:{}/{}", scheme, self.host, self.port, self.app)
    }
}

fn parse_host_port(host_port: &str, default_port: u16) -> Result<(String, u16), String> {
    let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
        let parsed = p
            .parse::<u16>()
            .map_err(|_| String::from("obs_service_invalid_port"))?;
        (h, parsed)
    } else {
        (host_port, default_port)
    };
    if host.is_empty()
        || host.starts_with('-')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
    {
        return Err("obs_service_invalid_host".into());
    }
    if port == 0 {
        return Err("obs_service_zero_port".into());
    }
    Ok((host.to_string(), port))
}

/// Abort live startup if an OBS Studio process is currently running on this machine.
pub fn ensure_obs_not_running() -> Result<(), String> {
    if is_obs_process_running() {
        return Err(
            "obs_running_interlock: OBS process detected; aborting live output to prevent stream-key collision"
                .into(),
        );
    }
    Ok(())
}

pub fn is_obs_process_running() -> bool {
    // On macOS `/Applications/OBS.app/Contents/MacOS/OBS` has process name `OBS`; on Linux `obs`.
    if let Ok(st) = Command::new("pgrep")
        .args(["-ix", "obs"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        if st.success() {
            return true;
        }
    }
    false
}

pub fn default_obs_config_dir() -> Option<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let mac_dir = home.join("Library/Application Support/obs-studio");
    if cfg!(target_os = "macos") || mac_dir.exists() {
        return Some(mac_dir);
    }
    Some(home.join(".config/obs-studio"))
}

/// Read OBS `global.ini` (`ProfileDir` preferred over `Profile`) and load `service.json`.
pub fn load_obs_endpoint(obs_config_dir: Option<&Path>) -> Result<RtmpEndpoint, String> {
    load_obs_service(obs_config_dir).map(|svc| svc.primary)
}

/// Same lookup as [`load_obs_endpoint`], but also returns the optional second (X) destination
/// taken from the same `service.json` `settings` (`x_server` + `x_key`).
pub fn load_obs_service(obs_config_dir: Option<&Path>) -> Result<ObsService, String> {
    let base = match obs_config_dir {
        Some(p) => p.to_path_buf(),
        None => default_obs_config_dir().ok_or_else(|| String::from("obs_home_dir_not_found"))?,
    };
    let profiles_root = base.join("basic/profiles");
    if !profiles_root.is_dir() {
        return Err(format!(
            "obs_profiles_dir_missing: {}",
            profiles_root.display()
        ));
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(ini) = fs::read_to_string(base.join("global.ini")) {
        let (profile_dir, profile_name) = parse_global_ini_basic_profile(&ini);
        if let Some(d) = profile_dir {
            candidates.push(profiles_root.join(d).join("service.json"));
        }
        if let Some(n) = profile_name {
            let p = profiles_root.join(n).join("service.json");
            if !candidates.contains(&p) {
                candidates.push(p);
            }
        }
    }

    if let Ok(rd) = fs::read_dir(&profiles_root) {
        let mut dirs: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        for d in dirs {
            let p = d.join("service.json");
            if !candidates.contains(&p) {
                candidates.push(p);
            }
        }
    }

    let mut last_err = String::from("obs_service_json_not_found");
    for svc_path in candidates {
        if !svc_path.is_file() {
            continue;
        }
        let raw = match fs::read_to_string(&svc_path) {
            Ok(s) => s,
            Err(_) => {
                last_err = String::from("obs_service_json_read_failed");
                continue;
            }
        };
        match parse_service_json_with_x(&raw) {
            Ok(svc) => return Ok(svc),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// Primary (YouTube) endpoint plus the optional extra (X) endpoint from the same `service.json`.
///
/// `extra` is `Ok(None)` when `x_server`/`x_key` are absent or empty (single-output behaviour), and
/// `Err(code)` when they are present but invalid; callers must then stream the primary output only.
/// Error codes never contain the key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObsService {
    pub primary: RtmpEndpoint,
    pub extra: Result<Option<RtmpEndpoint>, String>,
}

fn parse_global_ini_basic_profile(ini: &str) -> (Option<String>, Option<String>) {
    let mut in_basic = false;
    let mut profile_dir = None;
    let mut profile_name = None;

    for raw_line in ini.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_basic = line[1..line.len() - 1].eq_ignore_ascii_case("Basic");
            continue;
        }
        if !in_basic {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            if key.eq_ignore_ascii_case("ProfileDir") {
                profile_dir = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("Profile") {
                profile_name = Some(val.to_string());
            }
        }
    }
    (profile_dir, profile_name)
}

pub fn parse_service_json(raw: &str) -> Result<RtmpEndpoint, String> {
    parse_service_json_with_x(raw).map(|svc| svc.primary)
}

/// Parse `service.json` `settings.server`/`settings.key` plus optional `settings.x_server`/`settings.x_key`.
/// The X destination is used verbatim (no YouTube rtmps upgrade is ever applied to it).
pub fn parse_service_json_with_x(raw: &str) -> Result<ObsService, String> {
    let scope = extract_json_object(raw, "settings").unwrap_or(raw);
    let server = extract_json_string(scope, "server").unwrap_or_default();
    let key = extract_json_string(scope, "key").unwrap_or_default();
    let service = extract_json_string(scope, "service");
    let primary = RtmpEndpoint::from_server_and_key(&server, &key, service.as_deref())?;

    let x_server = extract_json_string(scope, "x_server").unwrap_or_default();
    let x_key = extract_json_string(scope, "x_key").unwrap_or_default();
    let extra = if x_server.trim().is_empty() || x_key.trim().is_empty() {
        if x_server.trim().is_empty() != x_key.trim().is_empty() {
            Err(String::from(
                "x_service_incomplete: set both x_server and x_key (X output disabled)",
            ))
        } else {
            Ok(None)
        }
    } else if x_server.trim().eq_ignore_ascii_case("auto") {
        Err(String::from("x_service_auto_server: x_server must be an explicit rtmp(s):// URL"))
    } else {
        RtmpEndpoint::from_server_and_key(&x_server, &x_key, None).map(Some)
    };
    Ok(ObsService { primary, extra })
}

fn extract_json_object<'a>(raw: &'a str, field: &str) -> Option<&'a str> {
    let pat = format!("\"{}\"", field);
    let pos = raw.find(&pat)?;
    let rest = &raw[pos + pat.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('{') {
        return None;
    }
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (idx, &b) in bytes.iter().enumerate() {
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
                return Some(&after[..=idx]);
            }
        }
    }
    None
}

fn extract_json_string(raw: &str, field: &str) -> Option<String> {
    let pat = format!("\"{}\"", field);
    let mut search_from = 0usize;
    while let Some(rel) = raw[search_from..].find(&pat) {
        let pos = search_from + rel;
        let after_key = &raw[pos + pat.len()..];
        let trimmed = after_key.trim_start();
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            let val_start = after_colon.trim_start();
            if let Some(stripped) = val_start.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = stripped.chars();
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('/') => out.push('/'),
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('u') => {
                                let hex: String = chars.by_ref().take(4).collect();
                                if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                                    if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                }
                            }
                            Some(other) => out.push(other),
                            None => break,
                        }
                    } else if c == '"' {
                        return Some(out);
                    } else {
                        out.push(c);
                    }
                }
            }
        }
        search_from = pos + pat.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_profile_dir_over_display_name_and_redacts_debug() {
        let tmp = std::env::temp_dir().join(format!("nb_obs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let prof_dir = tmp.join("basic/profiles/YouTube_Main");
        fs::create_dir_all(&prof_dir).unwrap();
        fs::write(
            tmp.join("global.ini"),
            "[General]\nPre23Defaults=false\n\n[Basic]\nProfile=YouTube 本番\nProfileDir=YouTube_Main\n",
        )
        .unwrap();
        fs::write(
            prof_dir.join("service.json"),
            r#"{"type":"rtmp_common","settings":{"service":"YouTube - RTMPS","server":"rtmps://a.rtmp.youtube.com:443/live2/","key":"abcd-1234-efgh-5678-ijkl"}}"#,
        )
        .unwrap();

        let ep = load_obs_endpoint(Some(&tmp)).expect("should load active ProfileDir");
        assert!(ep.tls);
        assert_eq!(ep.host, "a.rtmp.youtube.com");
        assert_eq!(ep.port, 443);
        assert_eq!(ep.app, "live2");
        assert_eq!(ep.key.len(), 24);
        // Debug format must NEVER contain the raw stream key
        let dbg = format!("{:?}", ep);
        assert!(!dbg.contains("abcd-1234"));
        assert!(dbg.contains("<REDACTED:24B>"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn handles_auto_youtube_server_and_rejects_empty_oauth_key() {
        let ok = parse_service_json(
            r#"{"type":"rtmp_common","settings":{"service":"YouTube - RTMPS","server":"auto","key":"xxxx-yyyy-zzzz"}}"#,
        )
        .unwrap();
        assert!(ok.tls);
        assert_eq!(ok.host, "a.rtmp.youtube.com");
        assert_eq!(ok.port, 443);
        assert_eq!(ok.app, "live2");

        let empty = parse_service_json(
            r#"{"type":"rtmp_common","settings":{"service":"YouTube - RTMPS","server":"rtmps://a.rtmp.youtube.com:443/live2","key":""}}"#,
        );
        assert!(empty.is_err());
    }

    const FAKE_YT_KEY: &str = "fake-yt-1111-2222-3333";
    const FAKE_X_KEY: &str = "fake_x_key_ABCDEF123456";

    fn service_json(extra: &str) -> String {
        format!(
            r#"{{"type":"rtmp_common","settings":{{"service":"YouTube - RTMPS","server":"rtmps://a.rtmp.youtube.com:443/live2","key":"{}"{}}}}}"#,
            FAKE_YT_KEY, extra
        )
    }

    #[test]
    fn service_json_without_x_fields_is_single_output() {
        let svc = parse_service_json_with_x(&service_json("")).unwrap();
        assert_eq!(svc.extra, Ok(None));
        assert_eq!(svc.primary.host, "a.rtmp.youtube.com");
        // Same primary as the legacy parser.
        assert_eq!(svc.primary, parse_service_json(&service_json("")).unwrap());
        // Empty x fields behave like absent ones.
        let empty = parse_service_json_with_x(&service_json(r#","x_server":"","x_key":"""#)).unwrap();
        assert_eq!(empty.extra, Ok(None));
    }

    #[test]
    fn service_json_with_x_fields_parses_rtmps_and_rtmp_without_youtube_upgrade() {
        let extra = format!(r#","x_server":"rtmps://x-ingest.example.com:443/x","x_key":"{}""#, FAKE_X_KEY);
        let svc = parse_service_json_with_x(&service_json(&extra)).unwrap();
        let x = svc.extra.unwrap().expect("x endpoint");
        assert!(x.tls);
        assert_eq!((x.host.as_str(), x.port, x.app.as_str()), ("x-ingest.example.com", 443, "x"));
        assert_eq!(x.key, FAKE_X_KEY);
        // primary is unaffected by x fields (and `"key"` does not match `"x_key"`).
        assert_eq!(svc.primary.key, FAKE_YT_KEY);

        let plain = format!(r#","x_server":"rtmp://x-ingest.example.com:80/live/","x_key":"{}""#, FAKE_X_KEY);
        let x = parse_service_json_with_x(&service_json(&plain)).unwrap().extra.unwrap().unwrap();
        assert!(!x.tls);
        assert_eq!(x.port, 80);
        // Even a YouTube-looking X host is never upgraded unless the caller asks (main only upgrades primary).
        assert_eq!(x.public_tcurl(), "rtmp://x-ingest.example.com:80/live");
    }

    #[test]
    fn service_json_x_fields_before_key_order_and_partial_or_bad_x_never_break_primary() {
        // x fields placed before server/key must not confuse the primary parse.
        let raw = format!(
            r#"{{"settings":{{"x_key":"{}","x_server":"rtmps://x-ingest.example.com/x","server":"rtmps://a.rtmp.youtube.com:443/live2","key":"{}"}}}}"#,
            FAKE_X_KEY, FAKE_YT_KEY
        );
        let svc = parse_service_json_with_x(&raw).unwrap();
        assert_eq!(svc.primary.key, FAKE_YT_KEY);
        let x = svc.extra.unwrap().unwrap();
        assert_eq!(x.port, 443);
        assert_eq!(x.key, FAKE_X_KEY);

        let only_server = parse_service_json_with_x(&service_json(r#","x_server":"rtmps://x-ingest.example.com/x""#)).unwrap();
        assert!(only_server.extra.as_ref().unwrap_err().starts_with("x_service_incomplete"));
        let only_key = parse_service_json_with_x(&service_json(&format!(r#","x_key":"{}""#, FAKE_X_KEY))).unwrap();
        assert!(only_key.extra.as_ref().unwrap_err().starts_with("x_service_incomplete"));
        assert!(!only_key.extra.as_ref().unwrap_err().contains(FAKE_X_KEY));

        let bad_scheme = parse_service_json_with_x(&service_json(&format!(
            r#","x_server":"http://x-ingest.example.com/x","x_key":"{}""#,
            FAKE_X_KEY
        )))
        .unwrap();
        assert!(bad_scheme.extra.is_err());
        assert_eq!(bad_scheme.primary.key, FAKE_YT_KEY);
        let auto = parse_service_json_with_x(&service_json(&format!(r#","x_server":"auto","x_key":"{}""#, FAKE_X_KEY))).unwrap();
        assert!(auto.extra.is_err());
    }

    #[test]
    fn obs_service_debug_never_prints_either_key() {
        let extra = format!(r#","x_server":"rtmps://x-ingest.example.com:443/x","x_key":"{}""#, FAKE_X_KEY);
        let svc = parse_service_json_with_x(&service_json(&extra)).unwrap();
        let dbg = format!("{:?}", svc);
        assert!(!dbg.contains(FAKE_X_KEY), "{}", dbg);
        assert!(!dbg.contains(FAKE_YT_KEY), "{}", dbg);
        assert!(dbg.contains(&format!("<REDACTED:{}B>", FAKE_X_KEY.len())));
        let x_only = format!("{:?}", svc.extra.unwrap().unwrap());
        assert!(!x_only.contains("fake_x_key"));
    }

    #[test]
    fn load_obs_service_reads_x_fields_via_directory_scan_fallback_without_global_ini() {
        // OBS here keeps ProfileDir in user.ini, so global.ini has no [Basic] ProfileDir: the scan must still work.
        let tmp = std::env::temp_dir().join(format!("nb_obs_x_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let prof_dir = tmp.join("basic/profiles/無題");
        fs::create_dir_all(&prof_dir).unwrap();
        fs::write(tmp.join("global.ini"), "[General]\nPre23Defaults=false\n").unwrap();
        let extra = format!(r#","x_server":"rtmps://x-ingest.example.com:443/x","x_key":"{}""#, FAKE_X_KEY);
        fs::write(prof_dir.join("service.json"), service_json(&extra)).unwrap();

        let svc = load_obs_service(Some(&tmp)).expect("scan fallback");
        assert_eq!(svc.primary.key, FAKE_YT_KEY);
        assert_eq!(svc.extra.unwrap().unwrap().host, "x-ingest.example.com");
        // Legacy entry point is unchanged.
        assert_eq!(load_obs_endpoint(Some(&tmp)).unwrap().key, FAKE_YT_KEY);

        let _ = fs::remove_dir_all(&tmp);
    }
}
