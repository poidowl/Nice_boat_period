//! Git paths `build.rs` should tell Cargo to watch so the on-air stamp rebuilds
//! when HEAD moves. Shared with crate tests (`src/build_stamp.rs`).
//!
//! The M1 live tree is a git worktree: its `.git` is a file, not a directory,
//! so naive candidates like `<repo>/.git/HEAD` do not exist. Cargo only reruns
//! `build.rs` when a `rerun-if-changed` path changes (or first appears). If
//! none of the emitted paths exist, a later `cargo build` after a fast-forward
//! keeps the previous stamp.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn abs_from(cwd: &Path, p: &str) -> PathBuf {
    let p = Path::new(p);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    joined.canonicalize().unwrap_or(joined)
}

/// Resolve this checkout's git directory (worktree-aware).
pub fn absolute_git_dir(cwd: &Path) -> Option<PathBuf> {
    git(cwd, &["rev-parse", "--absolute-git-dir"])
        .map(PathBuf::from)
        .or_else(|| git(cwd, &["rev-parse", "--git-dir"]).map(|s| abs_from(cwd, &s)))
}

/// Directory that holds shared refs (`refs/`, `packed-refs`). In a worktree this
/// is the main repository's `.git`, not the worktree git dir.
pub fn absolute_git_common_dir(cwd: &Path) -> Option<PathBuf> {
    git(cwd, &["rev-parse", "--git-common-dir"])
        .map(|s| abs_from(cwd, &s))
        .or_else(|| absolute_git_dir(cwd))
}

/// Symbolic ref `HEAD` points at, e.g. `refs/heads/minimal`. `None` if detached.
pub fn head_symbolic_ref(git_dir: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let r = head.trim().strip_prefix("ref:")?.trim();
    if !r.starts_with("refs/") || r.contains('\0') || r.contains('\\') {
        return None;
    }
    if r.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    Some(r.to_string())
}

/// Paths Cargo should watch. Emitted even when a file is missing (so creating
/// it later still retriggers the script). Empty if git is unavailable.
pub fn git_watch_paths(cwd: &Path) -> Vec<PathBuf> {
    let Some(git_dir) = absolute_git_dir(cwd) else {
        return Vec::new();
    };
    let common = absolute_git_common_dir(cwd).unwrap_or_else(|| git_dir.clone());
    let mut out = vec![
        git_dir.join("HEAD"),
        git_dir.join("logs").join("HEAD"),
        common.join("packed-refs"),
    ];
    if let Some(r) = head_symbolic_ref(&git_dir) {
        out.push(common.join(&r));
        out.push(common.join("logs").join(&r));
    }
    out
}
