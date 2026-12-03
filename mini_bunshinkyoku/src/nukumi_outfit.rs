//! Canvasぬくみ outfit catalog, rotation, and the chest-name label for Rust ぬくみ.
//!
//! Look keys and names come from `assets/rust_nukumi/looks.txt`, copied from Canvasぬくみ's
//! `LOOKS` object (`nukumi_opus.html`) in `Object.keys` order. Names are used exactly;
//! this module does not invent any. Season filters are ignored: every baked look is in
//! the rotation, wrapping around.
//!
//! The current look's layers are swapped on a script change (see `OutfitCursor::note_script`).
//! The index (look key + last script id) is persisted in a small work-dir file so a restart
//! does not always jump back to the first outfit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::stage::{HEIGHT, WIDTH};

const LOOKS_TXT: &str = include_str!("../assets/rust_nukumi/looks.txt");
const GLYPH_HEX: &str = include_str!("../assets/rust_nukumi/outfit_glyphs.hex");

/// Coverage cell size used by `scripts/bake_outfit_glyphs.py`.
pub const GLYPH_CELL: usize = 16;

/// Look key + Japanese name, in Canvasぬくみ's `LOOKS` insertion order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub key: &'static str,
    pub name: &'static str,
}

/// Files the air loop (or a test) hands to the wardrobe.
#[derive(Clone, Debug)]
pub struct NukumiPaths {
    /// Directory of `<key>.rnk` + `<key>_parts.txt` (and `looks.txt`).
    pub assets_dir: PathBuf,
    /// Small persistence file (`look=...` / `script=...`).
    pub state_file: PathBuf,
    /// Kill switch for the chest name only (`<work>/rust_nukumi_label.off`).
    pub label_off_file: PathBuf,
    /// Kill switch that freezes the current outfit (`<work>/rust_nukumi_rotate.off`).
    pub rotate_off_file: PathBuf,
}

impl NukumiPaths {
    /// Work-dir + repo-dir layout used by the air loop.
    pub fn for_air(repo_dir: &Path, work_dir: &Path) -> Self {
        Self {
            assets_dir: repo_dir.join("mini_bunshinkyoku/assets/rust_nukumi"),
            state_file: work_dir.join("rust_nukumi_outfit"),
            label_off_file: work_dir.join("rust_nukumi_label.off"),
            rotate_off_file: work_dir.join("rust_nukumi_rotate.off"),
        }
    }

    /// Crate assets dir (tests / `cargo run` from the crate). State files still go in `work`.
    pub fn for_tests(work_dir: &Path) -> Self {
        Self {
            assets_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi"),
            state_file: work_dir.join("rust_nukumi_outfit"),
            label_off_file: work_dir.join("rust_nukumi_label.off"),
            rotate_off_file: work_dir.join("rust_nukumi_rotate.off"),
        }
    }
}

/// Canvasぬくみ LOOKS, in source order (64 entries).
pub fn looks() -> &'static [Look] {
    static LOOKS: OnceLock<Vec<Look>> = OnceLock::new();
    LOOKS.get_or_init(|| {
        LOOKS_TXT
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let (key, name) = line.split_once('\t')?;
                if key.is_empty() || name.is_empty() {
                    return None;
                }
                Some(Look { key, name })
            })
            .collect()
    })
}

/// Look by Canvas key.
pub fn look_by_key(key: &str) -> Option<Look> {
    looks().iter().copied().find(|l| l.key == key)
}

fn env_allows(var: &str) -> bool {
    match std::env::var(var) {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        Err(_) => true,
    }
}

/// `RUST_NUKUMI_LABEL=0` hides the chest name for the whole run.
pub fn label_env_allows() -> bool {
    env_allows("RUST_NUKUMI_LABEL")
}

/// `RUST_NUKUMI_ROTATE=0` freezes the current outfit for the whole run.
pub fn rotate_env_allows() -> bool {
    env_allows("RUST_NUKUMI_ROTATE")
}

/// One `wardrobe_N.rnp` shard: a text header plus concatenated baked files.
struct PackShard {
    data: Vec<u8>,
    files: HashMap<String, (usize, usize)>,
}

impl PackShard {
    fn get(&self, name: &str) -> Option<&[u8]> {
        let &(off, n) = self.files.get(name)?;
        self.data.get(off..off + n)
    }
    fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }
}

fn parse_pack(data: Vec<u8>) -> Option<PackShard> {
    if !data.starts_with(b"RNKPACK1
") {
        return None;
    }
    let marker = b"
END
";
    let pos = data.windows(marker.len()).position(|w| w == marker)?;
    let header = std::str::from_utf8(&data[..=pos]).ok()?;
    let mut off = pos + marker.len();
    let mut files = HashMap::new();
    for line in header.lines().skip(1) {
        if line == "END" {
            break;
        }
        let (name, n) = line.rsplit_once(' ')?;
        let n: usize = n.parse().ok()?;
        if off.checked_add(n)? > data.len() {
            return None;
        }
        files.insert(name.to_string(), (off, n));
        off += n;
    }
    if off != data.len() {
        return None;
    }
    Some(PackShard { data, files })
}

struct PackCache {
    dir: PathBuf,
    shards: Vec<Arc<PackShard>>,
}

fn pack_shards(assets_dir: &Path) -> Vec<Arc<PackShard>> {
    static CACHE: Mutex<Option<PackCache>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap();
    if let Some(c) = guard.as_ref() {
        if c.dir == assets_dir {
            return c.shards.clone();
        }
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(assets_dir) {
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with("wardrobe_") && name.ends_with(".rnp") {
                paths.push(p);
            }
        }
    }
    paths.sort();
    let mut shards = Vec::new();
    for p in paths {
        if let Ok(bytes) = std::fs::read(&p) {
            if let Some(s) = parse_pack(bytes) {
                shards.push(Arc::new(s));
            }
        }
    }
    let out = shards.clone();
    *guard = Some(PackCache {
        dir: assets_dir.to_path_buf(),
        shards,
    });
    out
}

/// Bytes of `<name>` from a loose file or a wardrobe pack shard.
pub fn outfit_file(assets_dir: &Path, name: &str) -> Option<Vec<u8>> {
    let path = assets_dir.join(name);
    if path.is_file() {
        return std::fs::read(path).ok();
    }
    for shard in pack_shards(assets_dir) {
        if let Some(b) = shard.get(name) {
            return Some(b.to_vec());
        }
    }
    None
}

/// Whether `<name>` is a loose file or inside a wardrobe pack.
pub fn outfit_file_exists(assets_dir: &Path, name: &str) -> bool {
    if assets_dir.join(name).is_file() {
        return true;
    }
    pack_shards(assets_dir).iter().any(|s| s.contains(name))
}

/// Whether `<key>.rnk` and `<key>_parts.txt` are present (loose or packed), or the look is the compiled-in gingham.
pub fn look_is_baked(assets_dir: &Path, key: &str) -> bool {
    if key == "gingham" {
        return true;
    }
    outfit_file_exists(assets_dir, &format!("{key}.rnk"))
        && outfit_file_exists(assets_dir, &format!("{key}_parts.txt"))
}

/// Baked looks in Canvas order. Season is ignored. `gingham` is always included
/// (its layers are compiled in even if the file is missing).
pub fn baked_looks(assets_dir: &Path) -> Vec<Look> {
    looks()
        .iter()
        .copied()
        .filter(|l| look_is_baked(assets_dir, l.key))
        .collect()
}

/// Persistent wardrobe cursor: one step forward on each new on-air script, wrapping.
#[derive(Clone, Debug)]
pub struct OutfitCursor {
    pub paths: NukumiPaths,
    key: String,
    last_script: String,
}

impl OutfitCursor {
    pub fn load(paths: NukumiPaths) -> Self {
        let (mut key, last_script) = read_state(&paths.state_file);
        let baked = baked_looks(&paths.assets_dir);
        if baked.is_empty() {
            key = "gingham".into();
        } else if !baked.iter().any(|l| l.key == key) {
            // Unknown or not-yet-baked key after a restart: start at the first baked look.
            key = baked[0].key.to_string();
        }
        Self {
            paths,
            key,
            last_script,
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn look(&self) -> Look {
        look_by_key(&self.key).unwrap_or(Look {
            key: "gingham",
            name: "ギンガムチェック",
        })
    }

    pub fn last_script(&self) -> &str {
        &self.last_script
    }

    /// Called when a clip starts playing. Returns `true` if the look advanced.
    ///
    /// The first script after a fresh start (empty last_script) wears the current
    /// outfit and does not advance, so a restart mid-show does not skip a look.
    /// A later script with a different id advances by 1 (mod N baked looks).
    /// Empty `script_id` (comments, tests) is ignored.
    pub fn note_script(&mut self, script_id: &str) -> bool {
        if script_id.is_empty() {
            return false;
        }
        if self.last_script == script_id {
            return false;
        }
        let first = self.last_script.is_empty();
        self.last_script = script_id.to_string();
        let advanced = if first {
            false
        } else if rotate_env_allows() && !self.paths.rotate_off_file.exists() {
            self.advance()
        } else {
            false
        };
        self.save();
        advanced
    }

    /// Advance to the next baked look in Canvas order, wrapping. Returns whether the key changed.
    pub fn advance(&mut self) -> bool {
        let baked = baked_looks(&self.paths.assets_dir);
        if baked.is_empty() {
            return false;
        }
        let i = baked
            .iter()
            .position(|l| l.key == self.key)
            .unwrap_or(baked.len() - 1);
        let next = baked[(i + 1) % baked.len()];
        if next.key == self.key {
            return false;
        }
        self.key = next.key.to_string();
        true
    }

    pub fn save(&self) {
        let text = format!("look={}\nscript={}\n", self.key, self.last_script);
        let tmp = self.paths.state_file.with_extension("outfit.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            if std::fs::rename(&tmp, &self.paths.state_file).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
}

fn read_state(path: &Path) -> (String, String) {
    let mut key = String::from("gingham");
    let mut script = String::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return (key, script);
    };
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("look=") {
            let v = v.trim();
            if !v.is_empty() {
                key = v.to_string();
            }
        } else if let Some(v) = line.strip_prefix("script=") {
            script = v.trim().to_string();
        }
    }
    (key, script)
}

/// Script id stamped on an utterance so the air mixer can see a 台本 change.
/// Shelf skits (including `interview_*`) use the skit id; each LLM beat gets its own
/// batch number. Anything else (comments, fallbacks) returns empty and does not rotate.
pub fn script_id_for(src_tag: &str, topic: &str, llm_batch: u64) -> String {
    match src_tag {
        "shelf" => {
            if topic.is_empty() {
                String::new()
            } else {
                format!("shelf:{topic}")
            }
        }
        "llm" => format!("llm:{llm_batch}"),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------- label glyphs

fn glyph_chars() -> &'static [char] {
    static CHARS: OnceLock<Vec<char>> = OnceLock::new();
    CHARS.get_or_init(|| {
        let mut s: Vec<char> = looks().iter().flat_map(|l| l.name.chars()).collect();
        s.sort_unstable();
        s.dedup();
        s
    })
}

fn glyph_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let h = GLYPH_HEX.trim().as_bytes();
        let nib = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
        h.chunks_exact(2)
            .map(|p| nib(p[0]) << 4 | nib(p[1]))
            .collect()
    })
}

fn glyph_index(ch: char) -> Option<usize> {
    glyph_chars().iter().position(|&c| c == ch)
}

fn glyph_advance(i: usize) -> i32 {
    glyph_bytes().get(i).copied().unwrap_or(GLYPH_CELL as u8) as i32
}

fn glyph_cell(i: usize) -> Option<&'static [u8]> {
    let n = glyph_chars().len();
    let start = n + i * GLYPH_CELL * GLYPH_CELL;
    glyph_bytes().get(start..start + GLYPH_CELL * GLYPH_CELL)
}

/// Width of `name` in pixels (sum of advances).
pub fn label_width(name: &str) -> i32 {
    name.chars()
        .map(|ch| {
            glyph_index(ch)
                .map(glyph_advance)
                .unwrap_or(GLYPH_CELL as i32)
        })
        .sum()
}

/// Baseline of the name, in ぬくみ-box coordinates (0 = top of the 420x570 box).
///
/// The mouth sits below y≈200 in the box (see rust_nukumi tests). The chest is further
/// down; 378 places the 16px type on the clothing, clear of the face and mouth, and
/// still inside the 570-tall box.
pub const LABEL_BASELINE_IN_BOX: i32 = 378;

const LABEL_FG: [u8; 3] = [250, 246, 236];
const LABEL_SHADOW: [u8; 3] = [20, 16, 12];

fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], a: u8) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 || a == 0 {
        return;
    }
    let i = ((y as usize) * WIDTH + x as usize) * 3;
    let aa = a as u16;
    let ia = 255 - aa;
    buf[i] = ((c[0] as u16 * aa + buf[i] as u16 * ia) / 255) as u8;
    buf[i + 1] = ((c[1] as u16 * aa + buf[i + 1] as u16 * ia) / 255) as u8;
    buf[i + 2] = ((c[2] as u16 * aa + buf[i + 2] as u16 * ia) / 255) as u8;
}

fn draw_glyph(buf: &mut [u8], i: usize, x: i32, y: i32, c: [u8; 3], a_scale: u8) {
    let Some(cell) = glyph_cell(i) else { return };
    for gy in 0..GLYPH_CELL {
        for gx in 0..GLYPH_CELL {
            let a = cell[gy * GLYPH_CELL + gx] as u16 * a_scale as u16 / 255;
            if a > 6 {
                blend_px(buf, x + gx as i32, y + gy as i32, c, a as u8);
            }
        }
    }
}

/// Draws the outfit name at chest height, centred in the ぬくみ box, clamped to x 851..1271.
/// Returns the label's top-left and size `(x, y, w, h)` in screen pixels, or `None` if empty.
pub fn draw_outfit_name(
    buf: &mut [u8],
    box_x: i32,
    box_y: i32,
    name: &str,
) -> Option<(i32, i32, i32, i32)> {
    if name.is_empty() {
        return None;
    }
    let w = label_width(name);
    let box_w = 420;
    let mut x = box_x + (box_w - w) / 2;
    let min_x = box_x + 4;
    let max_x = box_x + box_w - 4 - w;
    if w > box_w - 8 {
        x = min_x;
    } else {
        x = x.clamp(min_x, max_x.max(min_x));
    }
    // Keep every glyph inside the Rust ぬくみ column (x 851..1271).
    x = x.max(crate::rust_nukumi::BOX_X);
    if x + w > crate::rust_nukumi::BOX_X + box_w {
        x = crate::rust_nukumi::BOX_X + box_w - w;
    }
    let y = box_y + LABEL_BASELINE_IN_BOX - 13; // 13 = bake baseline
                                                // Shadow first, then the cream type, so it stays readable on any shirt.
    let mut cx = x;
    for ch in name.chars() {
        if let Some(i) = glyph_index(ch) {
            draw_glyph(buf, i, cx + 1, y + 1, LABEL_SHADOW, 220);
            cx += glyph_advance(i);
        }
    }
    let mut cx = x;
    for ch in name.chars() {
        if let Some(i) = glyph_index(ch) {
            draw_glyph(buf, i, cx, y, LABEL_FG, 255);
            cx += glyph_advance(i);
        }
    }
    Some((x, y, w, GLYPH_CELL as i32 + 1))
}

/// Unique work-dir for tests (std-only; no tempfile crate).
pub fn test_work_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "nukumi_outfit_{}_{}_{tag}",
        std::process::id(),
        nanos
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_load_from_packs_without_loose_files() {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let work = test_work_dir("pack_only");
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy();
            if name.ends_with(".rnp") || name == "looks.txt" {
                std::fs::copy(&p, work.join(name.as_ref())).unwrap();
            }
        }
        assert!(!work.join("itsumo.rnk").is_file());
        assert!(look_is_baked(&work, "itsumo"));
        assert!(look_is_baked(&work, "april"));
        assert_eq!(baked_looks(&work).len(), 64);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn wardrobe_packs_contain_every_canvas_look() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let shards = pack_shards(&dir);
        assert!(
            !shards.is_empty() || dir.join("itsumo.rnk").is_file(),
            "need wardrobe_*.rnp or loose baked looks"
        );
        for look in looks() {
            assert!(
                look_is_baked(&dir, look.key),
                "missing baked look {}",
                look.key
            );
        }
        // Pack parser rejects a truncated shard.
        assert!(parse_pack(b"RNKPACK1\nfoo.rnk 4\nEND\nab".to_vec()).is_none());
        let ok = parse_pack(b"RNKPACK1\nfoo.rnk 4\nEND\nabcd".to_vec()).unwrap();
        assert_eq!(ok.get("foo.rnk"), Some(b"abcd".as_ref()));
    }

    #[test]
    fn catalog_has_canvas_looks_in_source_order_with_exact_names() {
        let l = looks();
        assert_eq!(l.len(), 64, "Canvasぬくみ LOOKS is 64 entries");
        assert_eq!(
            l[0],
            Look {
                key: "itsumo",
                name: "いつもの"
            }
        );
        assert_eq!(
            l.iter().find(|x| x.key == "gingham").map(|x| x.name),
            Some("ギンガムチェック")
        );
        assert_eq!(
            l.iter().find(|x| x.key == "showa2").map(|x| x.name),
            Some("昭和中期（テレビ黎明期）")
        );
        assert_eq!(
            l.last().copied(),
            Some(Look {
                key: "april",
                name: "エイプリルフール（執事）"
            })
        );
        // No invented aliases: every name is the Canvas string, and keys are unique.
        let mut keys: Vec<_> = l.iter().map(|x| x.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 64);
    }

    #[test]
    fn every_name_character_has_a_baked_glyph() {
        let n = glyph_chars().len();
        assert_eq!(n, 186);
        assert_eq!(
            glyph_bytes().len(),
            n + n * GLYPH_CELL * GLYPH_CELL,
            "hex layout: N advances + N cells"
        );
        for (i, &ch) in glyph_chars().iter().enumerate() {
            let cell = glyph_cell(i).expect("cell");
            assert!(cell.iter().any(|&a| a > 128), "glyph for {ch} is blank");
            assert!(glyph_advance(i) > 0 && glyph_advance(i) <= GLYPH_CELL as i32);
        }
        // Longest Canvas name still fits in the 420px box.
        let longest = looks()
            .iter()
            .map(|l| (label_width(l.name), l.name))
            .max_by_key(|x| x.0)
            .unwrap();
        assert!(
            longest.0 <= 420 - 8,
            "{} is {}px, wider than the box",
            longest.1,
            longest.0
        );
    }

    #[test]
    fn cursor_advances_in_canvas_order_and_wraps() {
        let work = test_work_dir("wrap");
        let mut cur = OutfitCursor::load(NukumiPaths::for_tests(&work));
        let baked = baked_looks(&cur.paths.assets_dir);
        assert!(!baked.is_empty());
        // First script wears the current look and does not advance.
        let start = cur.key().to_string();
        assert!(!cur.note_script("shelf:skit_a"));
        assert_eq!(cur.key(), start);
        assert_eq!(cur.last_script(), "shelf:skit_a");
        // Same script, even repeated, does not advance.
        assert!(!cur.note_script("shelf:skit_a"));
        assert_eq!(cur.key(), start);
        // A new script steps one look forward (skipping any unbaked keys).
        let did = cur.note_script("shelf:skit_b");
        if baked.len() == 1 {
            assert!(!did);
            assert_eq!(cur.key(), start);
        } else {
            assert!(did);
            assert_ne!(cur.key(), start);
            let i0 = baked.iter().position(|l| l.key == start).unwrap();
            assert_eq!(cur.key(), baked[(i0 + 1) % baked.len()].key);
        }
        // Empty id (comments) is ignored.
        let mid = cur.key().to_string();
        assert!(!cur.note_script(""));
        assert_eq!(cur.key(), mid);
        // Wrap: walk the rest of the ring back to start.
        let n = baked.len();
        let already = if start == mid { 0 } else { 1 };
        for k in 0..(n - already) {
            cur.note_script(&format!("shelf:wrap_{k}"));
        }
        assert_eq!(cur.key(), start);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn cursor_persists_key_and_script_across_reload() {
        let work = test_work_dir("persist");
        let paths = NukumiPaths::for_tests(&work);
        let mut a = OutfitCursor::load(paths.clone());
        a.note_script("shelf:first");
        a.note_script("shelf:second");
        let key = a.key().to_string();
        let script = a.last_script().to_string();
        drop(a);
        let b = OutfitCursor::load(NukumiPaths::for_tests(&work));
        assert_eq!(b.key(), key, "restart must not reset to outfit 0");
        assert_eq!(b.last_script(), script);
        // Resuming the same script still does not advance.
        let mut b = b;
        assert!(!b.note_script(&script));
        assert_eq!(b.key(), key);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn script_id_for_shelf_interview_llm_and_comments() {
        assert_eq!(
            script_id_for("shelf", "h009_danbou_keiji", 0),
            "shelf:h009_danbou_keiji"
        );
        assert_eq!(
            script_id_for("shelf", "interview_20261204_000218", 0),
            "shelf:interview_20261204_000218"
        );
        assert_eq!(script_id_for("llm", "深夜の省エネ会議", 7), "llm:7");
        assert_eq!(script_id_for("comment_reply", "hello", 1), "");
        assert_eq!(script_id_for("comment_fallback", "x", 1), "");
        assert_eq!(script_id_for("shelf", "", 0), "");
    }

    #[test]
    fn label_sits_on_the_chest_inside_the_nukumi_box() {
        let mut buf = vec![40u8; WIDTH * HEIGHT * 3];
        let name = "ギンガムチェック";
        let (x, y, w, h) = draw_outfit_name(
            &mut buf,
            crate::rust_nukumi::BOX_X,
            crate::rust_nukumi::BOX_Y,
            name,
        )
        .unwrap();
        assert!(x >= crate::rust_nukumi::BOX_X);
        assert!(x + w <= crate::rust_nukumi::BOX_X + 420);
        assert!(
            y >= crate::rust_nukumi::BOX_Y + 300,
            "must sit below the face/mouth, got y={y}"
        );
        assert!(y + h <= crate::rust_nukumi::BOX_Y + 570);
        // The cream type actually painted something in that rectangle.
        let mut lit = 0u32;
        for yy in y..y + h {
            for xx in x..x + w {
                let i = ((yy as usize) * WIDTH + xx as usize) * 3;
                if buf[i] > 80 {
                    lit += 1;
                }
            }
        }
        assert!(lit > 40, "name should be visible ({lit} lit px)");
        // Nothing in the face/mouth band (box y 0..280) should have been touched.
        let face_y1 = crate::rust_nukumi::BOX_Y + 280;
        for yy in crate::rust_nukumi::BOX_Y..face_y1 {
            for xx in crate::rust_nukumi::BOX_X..crate::rust_nukumi::BOX_X + 420 {
                let i = ((yy as usize) * WIDTH + xx as usize) * 3;
                assert_eq!(buf[i], 40, "label spilled onto the face at {xx},{yy}");
            }
        }
    }
}
