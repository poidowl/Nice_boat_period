//! Static skit shelf loader for Lv.1 standalone & LLM-down fallback playback.
//!
//! Reads `skit_lib`-compatible `.txt` files (`@title:`, `@kind:`, `話者: セリフ | optional English`),
//! ignoring stage directives (`[...]`) and cycling round-robin forever.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfSkit {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub lines: Vec<(String, String)>,
}

/// Parse a single `skit_lib`-style `.txt` file into a `ShelfSkit`.
pub fn parse_skit_txt(id: &str, raw: &str) -> Option<ShelfSkit> {
    let mut title = String::new();
    let mut kind = String::new();
    let mut lines: Vec<(String, String)> = Vec::new();

    for ln in raw.lines() {
        let s = ln.trim();
        if s.is_empty() || s.starts_with('[') || s.starts_with('#') {
            continue;
        }
        if let Some(rest) = s.strip_prefix('@') {
            if let Some((k, v)) = rest.split_once(':') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "title" => title = v.trim().to_string(),
                    "kind" => kind = v.trim().to_string(),
                    _ => {}
                }
            }
            continue;
        }
        if let Some((sp, utter_raw)) = s.split_once(':').or_else(|| s.split_once('：')) {
            let speaker = sp.trim();
            // Strip optional bilingual `| English` suffix
            let ja_part = utter_raw.split('|').next().unwrap_or(utter_raw).trim();
            if !speaker.is_empty() && speaker.chars().count() <= 20 && !ja_part.is_empty() {
                lines.push((speaker.to_string(), ja_part.to_string()));
            }
        }
    }

    if lines.is_empty() {
        return None;
    }
    Some(ShelfSkit {
        id: id.to_string(),
        title: if title.is_empty() { id.to_string() } else { title },
        kind,
        lines,
    })
}

pub struct SkitShelf {
    skits: Vec<ShelfSkit>,
    cursor: usize,
}

impl SkitShelf {
    /// Load all valid `.txt` skits from `dir` (sorted by filename for deterministic order).
    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        let mut paths: Vec<PathBuf> = Vec::new();
        collect_txt_files(dir, &mut paths)?;
        paths.sort();

        let mut skits = Vec::new();
        for p in paths {
            let id = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("skit")
                .to_string();
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Some(skit) = parse_skit_txt(&id, &raw) {
                    skits.push(skit);
                }
            }
        }
        if skits.is_empty() {
            return Err(format!("no valid .txt skits found in {}", dir.display()));
        }
        Ok(Self { skits, cursor: 0 })
    }

    pub fn from_skits(skits: Vec<ShelfSkit>) -> Self {
        Self { skits, cursor: 0 }
    }

    pub fn len(&self) -> usize {
        self.skits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skits.is_empty()
    }

    /// Return the next skit in round-robin order.
    pub fn next_skit(&mut self) -> Option<ShelfSkit> {
        if self.skits.is_empty() {
            return None;
        }
        let skit = self.skits[self.cursor % self.skits.len()].clone();
        self.cursor = (self.cursor + 1) % self.skits.len();
        Some(skit)
    }
}

fn collect_txt_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {}", dir.display(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = collect_txt_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("txt") {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_skit_txt_stripping_directives_and_english_tail() {
        let raw = "\
@title: さわれガイドライン：テスト
@kind: さわれガイドライン
[SE ゴング]
実況: 第1試合開始です。 | Match one begins.
ロボ: 落とし前つけるのだ！
[間 1.5]
";
        let skit = parse_skit_txt("sw_test", raw).expect("should parse");
        assert_eq!(skit.id, "sw_test");
        assert_eq!(skit.title, "さわれガイドライン：テスト");
        assert_eq!(skit.kind, "さわれガイドライン");
        assert_eq!(
            skit.lines,
            vec![
                ("実況".to_string(), "第1試合開始です。".to_string()),
                ("ロボ".to_string(), "落とし前つけるのだ！".to_string()),
            ]
        );
    }

    #[test]
    fn round_robin_cycles_forever() {
        let mut shelf = SkitShelf::from_skits(vec![
            ShelfSkit { id: "a".into(), title: "A".into(), kind: "".into(), lines: vec![("ぬくみ".into(), "A".into())] },
            ShelfSkit { id: "b".into(), title: "B".into(), kind: "".into(), lines: vec![("ロボ".into(), "B".into())] },
        ]);
        assert_eq!(shelf.next_skit().unwrap().id, "a");
        assert_eq!(shelf.next_skit().unwrap().id, "b");
        assert_eq!(shelf.next_skit().unwrap().id, "a");
    }
}
