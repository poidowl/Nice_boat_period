//! Bake the on-air build stamp (`#N · sha · MM/DD HH:MM JST`) from this checkout's git history.
//!
//! The M1 live tree is a git *worktree* (`auto_sync_minimal.sh` fetches and
//! fast-forwards `origin/minimal`, then `cargo build --release` in this crate).
//! Its `.git` is a file pointing at the main repository, so `<checkout>/.git/HEAD`
//! does not exist. Watch paths must come from `git rev-parse --absolute-git-dir`
//! (and the common dir, for branch refs). See `src/build_stamp_watch.rs`.
//!
//! The PR number is taken from the merge commit subject
//! `Merge pull request #N from ...`, `Merge #N: ...`, or a squash subject ending in `(#N)`,
//! of HEAD or the latest such commit on first-parent history.
//!
//! Source archives and debug builds may have no Git metadata. A release from
//! a Git checkout must carry a valid stamp; deployment separately checks its identity.

#[path = "src/build_stamp_watch.rs"]
mod build_stamp_watch;

fn main() {
    materialize_gong();
    let (pr, sha) = read_stamp();
    println!("cargo:rustc-env=BUILD_STAMP_PR={pr}");
    println!("cargo:rustc-env=BUILD_STAMP_SHA={sha}");
    let epoch = nonempty_env("BUILD_STAMP_EPOCH").unwrap_or_else(|| commit_time(&sha).map(|t| t.to_string()).unwrap_or_default());
    let revision = nonempty_env("BUILD_STAMP_REVISION").or_else(|| {
        let dir = std::env::var("CARGO_MANIFEST_DIR").ok()?;
        git(&dir, &["rev-parse", "HEAD"]).map(|s| s.trim().to_string())
    }).unwrap_or_default();
    // Release builds from a Git checkout must not turn a temporary Git
    // failure into a successful, permanently blank broadcast stamp.
    // Source archives and developer debug builds remain supported.
    let in_git_checkout = std::env::var("CARGO_MANIFEST_DIR").ok()
        .and_then(|d| std::path::Path::new(&d).parent().map(|p| p.join(".git").exists()))
        .unwrap_or(false);
    if nonempty_env("BUILD_STAMP_REVISION").is_some()
        || (std::env::var("PROFILE").as_deref() == Ok("release") && in_git_checkout)
    {
        assert!(
            revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit())
            && (7..=12).contains(&sha.len()) && revision.starts_with(&sha)
            && matches!(epoch.parse::<i64>(), Ok(0..=253_402_268_399))
            && (pr.is_empty() || pr.parse::<u32>().is_ok()),
            "invalid release build stamp; do not ship"
        );
    }
    println!("cargo:rustc-env=BUILD_STAMP_REVISION={revision}");
    println!("cargo:rustc-env=BUILD_STAMP_EPOCH={epoch}");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_PR");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_SHA");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_EPOCH");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_REVISION");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/build_stamp_watch.rs");
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        for p in build_stamp_watch::git_watch_paths(std::path::Path::new(&manifest)) {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
}

fn read_stamp() -> (String, String) {
    let env_pr = nonempty_env("BUILD_STAMP_PR");
    let env_sha = nonempty_env("BUILD_STAMP_SHA");
    if env_pr.is_none() && env_sha.is_none() {
        return git_stamp();
    }
    let (git_pr, git_sha) = git_stamp();
    (env_pr.unwrap_or(git_pr), env_sha.unwrap_or(git_sha))
}

fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn git_stamp() -> (String, String) {
    let dir = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(d) => d,
        Err(_) => return (String::new(), String::new()),
    };
    let sha = git(&dir, &["rev-parse", "--short=7", "HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| {
            let n = s.len();
            (4..=12).contains(&n) && s.chars().all(|c| c.is_ascii_hexdigit())
        })
        .unwrap_or_default();
    let log = git(&dir, &["log", "--first-parent", "--format=%s", "-80"]).unwrap_or_default();
    let pr = log
        .lines()
        .find_map(pr_from_subject)
        .map(|n| n.to_string())
        .unwrap_or_default();
    (pr, sha)
}

// Resolve the displayed revision, including a BUILD_STAMP_SHA override.
// %ct is the committer's Unix time, even for merges and detached builds.
fn commit_time(sha: &str) -> Option<i64> {
    if !(4..=40).contains(&sha.len()) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").ok()?;
    git(&dir, &["log", "-1", "--format=%ct", sha, "--"])?
        .trim()
        .parse()
        .ok()
}

fn git(dir: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

/// Keep in sync with `src/build_stamp.rs`.
fn pr_from_subject(subject: &str) -> Option<u32> {
    let s = subject.trim();
    if let Some(rest) = s.strip_prefix("Merge pull request #") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        if rest[digits.len()..].starts_with(" from") {
            return digits.parse().ok();
        }
    }
    // The live branch also uses short merge titles, e.g. "Merge #139: …".
    if let Some((number, _)) = s.strip_prefix("Merge #").and_then(|r| r.split_once(':')) {
        if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            return number.parse().ok();
        }
    }
    if let Some(i) = s.rfind("(#") {
        let rest = &s[i + 2..];
        if let Some(end) = rest.find(')') {
            if rest[end + 1..].trim().is_empty() {
                let n = &rest[..end];
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                    return n.parse().ok();
                }
            }
        }
    }
    None
}


/// Decode `assets/gong.wav.b64` (P's 1.5 s recording) into `$OUT_DIR/gong.wav`
/// so `audio.rs` can `include_bytes!` it. The GitHub push path cannot take a
/// binary `.wav` as a text argument; the base64 form is byte-identical after decode.
fn materialize_gong() {
    let manifest = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(d) => d,
        Err(_) => return,
    };
    let out = match std::env::var("OUT_DIR") {
        Ok(d) => d,
        Err(_) => panic!("OUT_DIR missing"),
    };
    let src = std::path::Path::new(&manifest).join("assets/gong.wav.b64");
    println!("cargo:rerun-if-changed={}", src.display());
    let text = std::fs::read_to_string(&src).expect("assets/gong.wav.b64");
    let bytes = decode_base64(text.as_bytes()).expect("gong.wav.b64 is not valid base64");
    assert!(
        bytes.starts_with(b"RIFF") && bytes.len() == 144_044,
        "decoded gong.wav is not the expected 144044-byte RIFF WAVE"
    );
    std::fs::write(std::path::Path::new(&out).join("gong.wav"), bytes)
        .expect("write $OUT_DIR/gong.wav");
}

fn decode_base64(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    fn val(b: u8) -> Result<u8, &'static str> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid_base64"),
        }
    }
    let mut filtered = Vec::with_capacity(input.len());
    let mut pad = 0usize;
    for &b in input {
        match b {
            b' ' | b'\n' | b'\r' | b'\t' => {}
            b'=' => pad += 1,
            _ => {
                if pad > 0 {
                    return Err("invalid_base64_pad");
                }
                filtered.push(val(b)?);
            }
        }
    }
    if (filtered.len() + pad) % 4 != 0 || pad > 2 {
        return Err("invalid_base64_len");
    }
    let mut out = Vec::with_capacity(filtered.len() * 3 / 4);
    for chunk in filtered.chunks(4) {
        if chunk.len() < 2 {
            return Err("invalid_base64_len");
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() >= 3 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() >= 4 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    Ok(out)
}
