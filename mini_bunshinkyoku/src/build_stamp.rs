//! Quiet on-air label for the PR / short SHA the running binary was built from.
//!
//! The text itself is baked at compile time by `build.rs` (see that file for
//! how the number is derived on the M1 deploy). This module formats it and
//! exposes kill-switch helpers used by the HUD.

use std::sync::OnceLock;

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

/// The stamp baked into this binary. Empty when git was unavailable at build time.
pub fn compiled_text() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let pr = option_env!("BUILD_STAMP_PR").unwrap_or("").trim();
        let sha = option_env!("BUILD_STAMP_SHA").unwrap_or("").trim();
        let pr_n = if pr.is_empty() { None } else { pr.parse().ok() };
        format_stamp(pr_n, sha)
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
    fn compiled_text_is_empty_or_well_formed() {
        let t = compiled_text();
        if t.is_empty() {
            return;
        }
        // Either `#N · sha`, `#N`, or a short sha.
        let ok = t.starts_with('#') || (t.len() <= 12 && t.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(ok, "unexpected baked stamp {t:?}");
        assert!(t.chars().all(|c| "0123456789#·abcdefABCDEF ".contains(c)));
    }
}
