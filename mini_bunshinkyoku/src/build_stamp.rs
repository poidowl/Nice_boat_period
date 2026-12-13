//! Quiet on-air label for the PR / short SHA the running binary was built from.
//!
//! The text itself is baked at compile time by `build.rs` (see that file for
//! how the number is derived on the M1 deploy). This module formats it and
//! exposes kill-switch helpers used by the HUD.

use std::sync::OnceLock;

#[cfg(test)]
#[path = "build_stamp_watch.rs"]
mod build_stamp_watch;

/// Parse a GitHub merge or squash subject into a PR number.
///
/// Keep in sync with `build.rs`.
pub fn pr_from_subject(subject: &str) -> Option<u32> {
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

/// First matching subject in first-parent order (HEAD first).
pub fn pr_from_first_parent_subjects<'a, I>(subjects: I) -> Option<u32>
where
    I: IntoIterator<Item = &'a str>,
{
    subjects.into_iter().find_map(pr_from_subject)
}

pub fn format_stamp(pr: Option<u32>, sha: &str) -> String {
    let sha = sha.trim();
    match (pr, sha.is_empty()) {
        (Some(n), false) => format!("#{n} · {sha}"),
        (Some(n), true) => format!("#{n}"),
        (None, false) => sha.to_string(),
        (None, true) => String::new(),
    }
}

fn dated_stamp(pr: Option<u32>, sha: &str, epoch: &str) -> String {
    let label = format_stamp(pr, sha);
    // A missing or invalid time must never hide the revision or read as "now".
    if let Ok(secs @ 0..=253_402_268_399) = epoch.parse::<i64>() {
        if !sha.trim().is_empty() {
            let t = crate::m1_meter::jst_from_unix(secs);
            return format!(
                "{label} · {:02}/{:02} {:02}:{:02} JST",
                t.month, t.day, t.hour, t.minute
            );
        }
    }
    label
}

/// The stamp baked into this binary. Empty when git was unavailable at build time.
pub fn compiled_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let pr = option_env!("BUILD_STAMP_PR").unwrap_or("").trim();
        let sha = option_env!("BUILD_STAMP_SHA").unwrap_or("").trim();
        let pr_n = if pr.is_empty() { None } else { pr.parse().ok() };
        dated_stamp(pr_n, sha, option_env!("BUILD_STAMP_EPOCH").unwrap_or(""))
    })
    .as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_merge_commit_subject() {
        assert_eq!(
            pr_from_subject("Merge pull request #35 from poidowl/tsukkomi-badge-left"),
            Some(35)
        );
        assert_eq!(
            pr_from_subject("Merge pull request #36 from poidowl/outfit-rotate"),
            Some(36)
        );
        assert_eq!(pr_from_subject("Merge pull request # from nowhere"), None);
        assert_eq!(pr_from_subject("Merge pull request #12"), None);
    }

    #[test]
    fn short_merge_beats_an_older_standard_merge() {
        let history = ["Merge #140: 進行", "Merge #139: 司会", "Merge pull request #136 from a/b"];
        assert_eq!(pr_from_first_parent_subjects(history), Some(140));
        assert_eq!(pr_from_first_parent_subjects(history[1..].iter().copied()), Some(139));
        assert_eq!(pr_from_subject("Merge #12x: bad"), None);
        assert_eq!(pr_from_subject("Merge #12 without colon"), None);
        assert_eq!(pr_from_subject("Fix #12: ordinary commit"), None);
    }

    #[test]
    fn reads_a_squash_subject() {
        assert_eq!(
            pr_from_subject("Make each episode one monologue. (#30)"),
            Some(30)
        );
        assert_eq!(
            pr_from_subject("Swap the broadcast binary when the build succeeds. (#27)"),
            Some(27)
        );
        // Mid-sentence mention is not a squash trailer.
        assert_eq!(
            pr_from_subject("Cherry-pick PR #24 from main into minimal"),
            None
        );
        assert_eq!(pr_from_subject("Talk about issue (#12) in passing"), None);
    }

    #[test]
    fn walks_first_parent_and_prefers_head() {
        let subjects = [
            "Add zlib wardrobe pack shard 7 as base64 text.",
            "Rotate outfits on each script change.",
            "Merge pull request #35 from poidowl/tsukkomi-badge-left",
            "Merge pull request #34 from poidowl/m1-meter-clock",
        ];
        assert_eq!(pr_from_first_parent_subjects(subjects), Some(35));
        let merged = [
            "Merge pull request #36 from poidowl/outfit-rotate",
            "Merge pull request #35 from poidowl/tsukkomi-badge-left",
        ];
        assert_eq!(pr_from_first_parent_subjects(merged), Some(36));
        let squashed = [
            "Rotate Rust ぬくみ outfits on each script change. (#36)",
            "Merge pull request #35 from poidowl/tsukkomi-badge-left",
        ];
        assert_eq!(pr_from_first_parent_subjects(squashed), Some(36));
        assert_eq!(pr_from_first_parent_subjects(["wip", "notes"]), None);
    }

    #[test]
    fn formats_quietly() {
        assert_eq!(format_stamp(Some(36), "5a9ee77"), "#36 · 5a9ee77");
        assert_eq!(format_stamp(None, "5a9ee77"), "5a9ee77");
        assert_eq!(format_stamp(Some(36), ""), "#36");
        assert_eq!(format_stamp(None, ""), "");
        assert_eq!(format_stamp(None, "  "), "");
    }

    #[test]
    fn stamp_uses_japan_time_and_falls_back_to_the_revision() {
        assert_eq!(
            dated_stamp(Some(36), "5a9ee77", "1798731000"),
            "#36 · 5a9ee77 · 01/01 00:30 JST"
        );
        assert_eq!(
            dated_stamp(None, "abc1234", "0"),
            "abc1234 · 01/01 09:00 JST"
        );
        for bad in ["", "invalid", "9223372036854775807"] {
            assert_eq!(dated_stamp(Some(36), "5a9ee77", bad), "#36 · 5a9ee77");
        }
        assert_eq!(dated_stamp(Some(36), "", "0"), "#36");
        assert_eq!(dated_stamp(None, "", "0"), "");
    }

    #[test]
    fn compiled_text_is_empty_or_well_formed() {
        let t = compiled_text();
        if t.is_empty() {
            return;
        }
        let t = if let Some(dated) = t.strip_suffix(" JST") {
            let (label, date) = dated.rsplit_once(" · ").unwrap();
            assert_eq!(date.len(), 11);
            assert_eq!((&date[2..3], &date[5..6], &date[8..9]), ("/", " ", ":"));
            label
        } else {
            t
        };
        let ok = t.starts_with('#') || (t.len() <= 12 && t.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(ok, "unexpected baked stamp {t:?}");
        assert!(t.chars().all(|c| "0123456789#·abcdefABCDEF ".contains(c)));
    }
}

#[cfg(test)]
mod watch_tests {
    use super::build_stamp_watch::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn git(cwd: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    struct Tmp {
        root: PathBuf,
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = Command::new("git")
                .args(["worktree", "prune"])
                .current_dir(&self.root)
                .output();
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn tmp(tag: &str) -> Tmp {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "build_stamp_wt_{}_{}_{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Tmp { root }
    }

    fn init_repo(dir: &Path, branch: &str) {
        git(dir, &["init", "-q"]);
        git(dir, &["config", "user.name", "t"]);
        git(dir, &["config", "user.email", "t@t"]);
        git(dir, &["checkout", "-q", "-b", branch]);
        fs::write(dir.join("README"), "x").unwrap();
        git(dir, &["add", "README"]);
        git(
            dir,
            &[
                "commit",
                "-q",
                "-m",
                "Merge pull request #39 from poidowl/x",
            ],
        );
    }

    fn has_ending(paths: &[PathBuf], suffix: &str) -> bool {
        paths
            .iter()
            .any(|p| p.to_string_lossy().replace('\\', "/").ends_with(suffix))
    }

    #[test]
    fn regular_checkout_watches_head_and_branch_ref() {
        let t = tmp("plain");
        let repo = t.root.join("repo");
        fs::create_dir_all(&repo).unwrap();
        init_repo(&repo, "minimal");
        let crate_dir = repo.join("mini_bunshinkyoku");
        fs::create_dir_all(&crate_dir).unwrap();

        let paths = git_watch_paths(&crate_dir);
        let git_dir = absolute_git_dir(&crate_dir).expect("git dir");
        assert_eq!(
            head_symbolic_ref(&git_dir).as_deref(),
            Some("refs/heads/minimal")
        );
        assert!(git_dir.join("HEAD").is_file());
        assert!(paths.contains(&git_dir.join("HEAD")));
        assert!(paths.contains(&git_dir.join("logs").join("HEAD")));
        assert!(has_ending(&paths, "refs/heads/minimal"));
        assert!(has_ending(&paths, "packed-refs"));
        // The naive path happens to exist in a regular clone; we still list the real git dir.
        assert!(repo.join(".git").join("HEAD").is_file());
    }

    #[test]
    fn worktree_does_not_have_dot_git_head_and_still_watches_real_git_dir() {
        let t = tmp("wt");
        let repo = t.root.join("main");
        let live = t.root.join("Nice_boat_period_minimal");
        fs::create_dir_all(&repo).unwrap();
        init_repo(&repo, "minimal");
        // A branch can only be checked out in one worktree. Detach the main repo first,
        // the way the M1 main checkout can sit on another branch while `minimal` is in the worktree.
        git(&repo, &["checkout", "-q", "--detach", "HEAD"]);
        git(
            &repo,
            &["worktree", "add", "-q", live.to_str().unwrap(), "minimal"],
        );

        // Matches the M1 layout: `.git` is a file, crate is a subdirectory.
        let gitfile = fs::read_to_string(live.join(".git")).expect(".git file");
        assert!(
            gitfile.contains("gitdir:"),
            "expected worktree gitfile, got {gitfile:?}"
        );
        assert!(
            !live.join(".git").join("HEAD").exists(),
            "the old candidate <worktree>/.git/HEAD must not exist"
        );

        let crate_dir = live.join("mini_bunshinkyoku");
        fs::create_dir_all(&crate_dir).unwrap();
        let paths = git_watch_paths(&crate_dir);
        let git_dir = absolute_git_dir(&crate_dir).expect("worktree git dir");
        let common = absolute_git_common_dir(&crate_dir).expect("common dir");

        assert!(
            git_dir.to_string_lossy().contains("worktrees"),
            "expected a worktree git dir, got {git_dir:?}"
        );
        assert_ne!(
            git_dir, common,
            "worktree git dir must differ from the common dir"
        );
        assert!(git_dir.join("HEAD").is_file());
        assert!(git_dir.join("logs").join("HEAD").is_file());
        assert_eq!(
            head_symbolic_ref(&git_dir).as_deref(),
            Some("refs/heads/minimal")
        );
        assert!(common.join("refs/heads/minimal").is_file());

        assert!(paths.contains(&git_dir.join("HEAD")));
        assert!(paths.contains(&git_dir.join("logs").join("HEAD")));
        assert!(paths.contains(&common.join("refs/heads/minimal")));
        assert!(paths.contains(&common.join("packed-refs")));

        // A fast-forward of `minimal` writes the common-dir ref; that path is watched,
        // so Cargo would rerun build.rs. (We only check the path is the one that changes.)
        fs::write(live.join("more"), "y").unwrap();
        git(&live, &["add", "more"]);
        git(
            &live,
            &[
                "commit",
                "-q",
                "-m",
                "Merge pull request #42 from poidowl/y",
            ],
        );
        let dest = common.join("refs/heads/minimal");
        assert!(paths.contains(&dest));
        assert!(dest.is_file());
    }

    #[test]
    fn detached_head_still_watches_worktree_head() {
        let t = tmp("detach");
        let repo = t.root.join("repo");
        fs::create_dir_all(&repo).unwrap();
        init_repo(&repo, "minimal");
        let sha = git(&repo, &["rev-parse", "HEAD"]);
        git(&repo, &["checkout", "-q", "--detach", &sha]);
        let paths = git_watch_paths(&repo);
        let git_dir = absolute_git_dir(&repo).unwrap();
        assert!(head_symbolic_ref(&git_dir).is_none());
        assert!(paths.contains(&git_dir.join("HEAD")));
        assert!(!has_ending(&paths, "refs/heads/minimal"));
    }
}
