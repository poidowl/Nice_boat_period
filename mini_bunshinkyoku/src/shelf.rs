//! Static skit shelf loader supporting both `mini_bunshinkyoku` (`話者：字幕｜ひらがな`)
//! and `honmaru` `skit_lib` (`@title:`, `[SE ...]`, `話者: 日本語 | English`) `.txt` files,
//! with xorshift64 shuffling and persistent history anti-repeat.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfSkit {
    pub id: String,
    pub lines: Vec<(String, String)>,
    /// Display-only English tail per line (same index as `lines`); empty when the line has none.
    pub english: Vec<String>,
}

fn has_japanese_char(s: &str) -> bool {
    s.chars().any(|c| {
        ('\u{3040}'..='\u{30FF}').contains(&c)
            || ('\u{4E00}'..='\u{9FFF}').contains(&c)
            || c == '々'
    })
}

/// Normalize a single dialogue body:
/// - Fullwidth `｜`: always `字幕｜ひらがな` (preserved as `disp｜kana`).
/// - Halfwidth `|`: if right side contains Japanese chars, treat as `字幕｜ひらがな`;
///   if right side is ASCII English (`skit_lib` bilingual tail), strip the English tail.
pub fn normalize_shelf_utterance(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((left, right)) = trimmed.split_once('｜') {
        return format!("{}｜{}", left.trim(), right.trim());
    }
    if let Some((left, right)) = trimmed.split_once('|') {
        let r = right.trim();
        if has_japanese_char(r) {
            return format!("{}｜{}", left.trim(), r);
        }
        return left.trim().to_string();
    }
    trimmed.to_string()
}

/// Halfwidth `|` followed by an ASCII right side is the skit_lib English tail. It is kept for display only.
pub fn english_tail(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('｜') {
        return String::new();
    }
    match trimmed.split_once('|') {
        Some((_, right)) if !has_japanese_char(right) => right.trim().to_string(),
        _ => String::new(),
    }
}

pub fn parse_skit_txt(id: &str, raw: &str) -> Option<ShelfSkit> {
    let mut lines = Vec::new();
    let mut english = Vec::new();
    for ln in raw.lines() {
        let s = ln.trim();
        if s.is_empty() || s.starts_with('#') || s.starts_with('@') || s.starts_with('[') {
            continue;
        }
        if let Some((spk, rest)) = s.split_once('：').or_else(|| s.split_once(':')) {
            let raw_speaker = spk.trim();
            let speaker = if raw_speaker == "ロボ" {
                "ロボアンカ"
            } else {
                raw_speaker
            };
            let utter = normalize_shelf_utterance(rest);
            if !speaker.is_empty() && speaker.chars().count() <= 20 && !utter.is_empty() {
                lines.push((speaker.to_string(), utter));
                english.push(english_tail(rest));
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(ShelfSkit {
            id: id.to_string(),
            lines,
            english,
        })
    }
}

pub struct SkitShelf {
    dirs: Vec<PathBuf>,
    loaded_files: std::collections::HashSet<PathBuf>,
    skits: Vec<ShelfSkit>,
    cursor: usize,
    recent: VecDeque<String>,
    recent_cap: usize,
    history_path: Option<PathBuf>,
}

impl SkitShelf {
    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        Self::load_dirs(&[dir.to_path_buf()])
    }

    pub fn load_dirs(raw_dirs: &[PathBuf]) -> Result<Self, String> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut canon_seen = std::collections::HashSet::new();
        for d in raw_dirs {
            if !d.is_dir() {
                continue;
            }
            let key = fs::canonicalize(d).unwrap_or_else(|_| d.clone());
            if canon_seen.insert(key) {
                dirs.push(d.clone());
            }
        }

        let mut paths = Vec::new();
        for d in &dirs {
            let _ = collect_txt_files(d, &mut paths);
        }
        paths.sort();

        let mut loaded_files = std::collections::HashSet::new();
        let mut skits = Vec::new();
        for p in paths {
            let id = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("skit")
                .to_string();
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Some(skit) = parse_skit_txt(&id, &raw) {
                    loaded_files.insert(p);
                    skits.push(skit);
                }
            }
        }
        if skits.is_empty() {
            return Err("no_valid_skits_found".to_string());
        }
        let cap = (skits.len() / 2).clamp(1, 256);
        Ok(Self {
            dirs,
            loaded_files,
            skits,
            cursor: 0,
            recent: VecDeque::new(),
            recent_cap: cap,
            history_path: None,
        })
    }

    /// Scan watched directories for any newly added `.txt` skit files and insert them immediately.
    pub fn refresh_new_files(&mut self) -> usize {
        let mut paths = Vec::new();
        for d in &self.dirs {
            if d.is_dir() {
                let _ = collect_txt_files(d, &mut paths);
            }
        }
        paths.sort();
        let mut added = 0usize;
        for p in paths {
            if self.loaded_files.contains(&p) {
                continue;
            }
            let id = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("skit")
                .to_string();
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Some(skit) = parse_skit_txt(&id, &raw) {
                    self.loaded_files.insert(p);
                    // Insert right at cursor so newly committed repo skits air promptly!
                    let pos = self.cursor.min(self.skits.len());
                    self.skits.insert(pos, skit);
                    added += 1;
                }
            }
        }
        if added > 0 {
            self.recent_cap = (self.skits.len() / 2).clamp(1, 256);
        }
        added
    }

    pub fn len(&self) -> usize {
        self.skits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skits.is_empty()
    }

    pub fn shuffle_with_seed(&mut self, mut seed: u64) {
        if self.skits.len() <= 1 {
            return;
        }
        if seed == 0 {
            seed = 0x9e37_79b9_7f4a_7c15;
        }
        for i in (1..self.skits.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let j = (seed as usize) % (i + 1);
            self.skits.swap(i, j);
        }
    }

    pub fn with_history_file(mut self, path: PathBuf) -> Self {
        if let Ok(raw) = fs::read_to_string(&path) {
            for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if self.recent.len() >= self.recent_cap {
                    self.recent.pop_front();
                }
                self.recent.push_back(line.to_string());
            }
        }
        self.history_path = Some(path);
        self
    }

    pub fn next_skit(&mut self) -> Option<ShelfSkit> {
        if self.skits.is_empty() {
            return None;
        }
        let n = self.skits.len();
        let mut chosen_idx = self.cursor % n;
        for step in 0..n {
            let idx = (self.cursor + step) % n;
            let cand_id = &self.skits[idx].id;
            if !self.recent.iter().any(|r| r == cand_id) || n <= self.recent.len() {
                chosen_idx = idx;
                break;
            }
        }
        self.cursor = (chosen_idx + 1) % n;
        let skit = self.skits[chosen_idx].clone();
        if self.skits.len() > 1 {
            if self.recent.len() >= self.recent_cap {
                self.recent.pop_front();
            }
            self.recent.push_back(skit.id.clone());
        }
        if let Some(ref hp) = self.history_path {
            if let Some(parent) = hp.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(hp) {
                let _ = writeln!(f, "{}", skit.id);
            }
        }
        Some(skit)
    }
}

fn collect_txt_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {}", dir.display(), e))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = collect_txt_files(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("txt") {
            out.push(p);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_kana_pipe_and_bilingual_skit_lib_formats() {
        let raw = "\
@title: テスト台本
[SE ゴング]
ぬくみ：ミニマル放送だよ！｜みにまるほうそうだよ！
ロボ: 第1試合開始なのだ。 | Match one begins.
";
        let skit = parse_skit_txt("t01", raw).unwrap();
        assert_eq!(skit.lines.len(), 2);
        assert_eq!(
            skit.lines[0],
            ("ぬくみ".into(), "ミニマル放送だよ！｜みにまるほうそうだよ！".into())
        );
        assert_eq!(
            skit.lines[1],
            ("ロボアンカ".into(), "第1試合開始なのだ。".into())
        );
        assert_eq!(skit.english, vec![String::new(), "Match one begins.".to_string()]);
    }

    #[test]
    fn hot_discovers_newly_added_repo_skit_files_across_multiple_dirs() {
        let base = std::env::temp_dir().join(format!("nb_shelf_hot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir_a = base.join("repo_shelf");
        let dir_b = base.join("ext_shelf");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        fs::write(dir_b.join("old.txt"), "ぬくみ：既存ネタだよ\n").unwrap();

        let mut shelf = SkitShelf::load_dirs(&[dir_a.clone(), dir_b.clone()]).unwrap();
        assert_eq!(shelf.len(), 1);

        // Simulate git pull adding a brand-new .txt file in repo_shelf while broadcast is live
        fs::write(dir_a.join("brand_new.txt"), "ロボ：新着ネタなのだ！\n").unwrap();
        let added = shelf.refresh_new_files();
        assert_eq!(added, 1);
        assert_eq!(shelf.len(), 2);
        let next = shelf.next_skit().unwrap();
        assert_eq!(next.id, "brand_new");

        let _ = fs::remove_dir_all(&base);
    }
}
