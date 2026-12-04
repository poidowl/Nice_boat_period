//! Bake the on-air build stamp (`#N · sha`) from this checkout's git history.
//!
//! The M1 live tree is a full git clone (`auto_sync_minimal.sh` fetches and
//! fast-forwards `origin/minimal`, then `cargo build --release` in this crate).
//! The PR number is taken from the merge commit subject
//! `Merge pull request #N from ...`, or a squash subject ending in `(#N)`,
//! of HEAD or the latest such commit on first-parent history.
//!
//! Git missing, a detached or shallow checkout, or a failed command must never
//! fail the build: the crate just gets empty strings and draws nothing.

fn main() {
    let (pr, sha) = read_stamp();
    println!("cargo:rustc-env=BUILD_STAMP_PR={pr}");
    println!("cargo:rustc-env=BUILD_STAMP_SHA={sha}");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_PR");
    println!("cargo:rerun-if-env-changed=BUILD_STAMP_SHA");
    println!("cargo:rerun-if-changed=build.rs");
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let repo = std::path::Path::new(&manifest);
        for rel in ["../.git/HEAD", "../.git/logs/HEAD", ".git/HEAD"] {
            let p = repo.join(rel);
            if p.exists() {
                println!("cargo:rerun-if-changed={}", p.display());
            }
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

#[cfg(test)]
mod tests {
    // build.rs unit tests are not run by `cargo test` of the crate; the
    // canonical cases live in `src/build_stamp.rs`.
}
