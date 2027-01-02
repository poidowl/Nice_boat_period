//! Canvasぬくみ outfit catalog, rotation, and the outfit-name subtitle for Rust ぬくみ.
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
/// Exact glyph string, same order as the hex (written by `scripts/bake_outfit_glyphs.py`).
const GLYPH_LIST: &str = include_str!("../assets/rust_nukumi/outfit_glyphs.chars");
/// Extended Japanese set (JIS X 0208 kanji + symbols the base set lacks), written by `scripts/bake_outfit_kanji.py`.
/// Raw bytes (N advances + N cells, same layout as the base) and its sorted character list. The base set wins.
const KANJI_BIN: &[u8] = include_bytes!("../assets/rust_nukumi/outfit_kanji.bin");
const KANJI_LIST: &str = include_str!("../assets/rust_nukumi/outfit_kanji.chars");
/// ASCII (U+0020..U+007E) baked at 24px so cap-height matches kana. Used for character captions
/// and headings only; the centre-card English body keeps the 14px Latin in the base set.
const LATIN_LG_BIN: &[u8] = include_bytes!("../assets/rust_nukumi/outfit_latin_lg.bin");
const LATIN_LG_FIRST: u32 = 0x20;
const LATIN_LG_LAST: u32 = 0x7E;
const LATIN_LG_N: usize = (LATIN_LG_LAST - LATIN_LG_FIRST + 1) as usize;
/// Colour 👇 (U+1F447) from Noto Color Emoji, scaled to 28x28 RGBA (no tofu).
/// Hex twin of the baked sprite so the asset stays text in git.
const FINGER_HEX: &str = include_str!("../assets/rust_nukumi/point_down.hex");
pub const FINGER_SIZE: i32 = 28;

/// Coverage cell size used by `scripts/bake_outfit_glyphs.py`.
pub const GLYPH_CELL: usize = 24;

/// Look key + Japanese name + English caption, in Canvasぬくみ's `LOOKS` insertion order.
/// Japanese names are exact from Canvasぬくみ; English is our caption (T-40, P 12/5 日英対応).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub key: &'static str,
    pub name: &'static str,
    pub name_en: &'static str,
}

/// Files the air loop (or a test) hands to the wardrobe.
#[derive(Clone, Debug)]
pub struct NukumiPaths {
    /// Directory of `<key>.rnk` + `<key>_parts.txt` (and `looks.txt`).
    pub assets_dir: PathBuf,
    /// Small persistence file (`look=...` / `script=...`).
    pub state_file: PathBuf,
    /// Kill switch for the outfit-name caption only (`<work>/rust_nukumi_label.off`).
    pub label_off_file: PathBuf,
    /// Kill switch that freezes the current outfit (`<work>/rust_nukumi_rotate.off`).
    pub rotate_off_file: PathBuf,
}

impl NukumiPaths {
    /// Work-dir + repo-dir layout used by the air loop.
    ///
    /// `resolve_repo_dir()` in main.rs walks up from
    /// `mini_bunshinkyoku/target/{release,debug}/mini_bunshinkyoku` and stops at
    /// the crate's `Cargo.toml`, so `repo_dir` is the crate directory on the
    /// live M1 box. (A workspace build that puts the binary under the git root
    /// would instead pass the git root.) Look in both places.
    pub fn for_air(repo_dir: &Path, work_dir: &Path) -> Self {
        Self {
            assets_dir: resolve_assets_dir(repo_dir),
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

/// Wardrobe assets: `assets/rust_nukumi` under the crate, or
/// `mini_bunshinkyoku/assets/rust_nukumi` under the git root.
pub fn resolve_assets_dir(repo_dir: &Path) -> PathBuf {
    let crate_rel = repo_dir.join("assets/rust_nukumi");
    let monorepo_rel = repo_dir.join("mini_bunshinkyoku/assets/rust_nukumi");
    if crate_rel.is_dir() {
        crate_rel
    } else if monorepo_rel.is_dir() {
        monorepo_rel
    } else {
        // Prefer the crate-relative path that matches `resolve_repo_dir()`.
        // `warn_if_wardrobe_unusable` will shout if the directory is missing.
        crate_rel
    }
}

/// Canvasぬくみ LOOKS, in source order (128 entries).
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
                let mut it = line.split('\t');
                let key = it.next()?;
                let name = it.next()?;
                let name_en = it.next().unwrap_or("");
                if key.is_empty() || name.is_empty() {
                    return None;
                }
                Some(Look { key, name, name_en })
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

/// One `wardrobe_N.rnpz` shard: zlib of a text header plus concatenated baked files.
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
    if !data.starts_with(
        b"RNKPACK1
",
    ) {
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

/// Gather bytes for one wardrobe shard: a single `wardrobe_N.rnpz` / `.rnpz.b64` / `.rnp`,
/// or numbered parts (`wardrobe_N.rnpz.00`, `wardrobe_N.rnpz.b64.00`, …) concatenated in order.
fn read_shard_bytes(assets_dir: &Path) -> Vec<Vec<u8>> {
    let Ok(rd) = std::fs::read_dir(assets_dir) else {
        return Vec::new();
    };
    let mut complete_bin: Vec<PathBuf> = Vec::new();
    let mut complete_b64: Vec<PathBuf> = Vec::new();
    let mut parts_bin: HashMap<String, Vec<(u32, PathBuf)>> = HashMap::new();
    let mut parts_b64: HashMap<String, Vec<(u32, PathBuf)>> = HashMap::new();
    let mut raw: Vec<PathBuf> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Some(rest) = name.strip_prefix("wardrobe_") else {
            continue;
        };
        if let Some((stem, part)) = rest.split_once(".rnpz.b64.") {
            if let Ok(n) = part.parse::<u32>() {
                parts_b64.entry(stem.to_string()).or_default().push((n, p));
            }
            continue;
        }
        if let Some((stem, part)) = rest.split_once(".rnpz.") {
            // "0.rnpz.b64" also splits here (part == "b64"); let it fall through.
            if !rest.contains(".rnpz.b64") {
                if let Ok(n) = part.parse::<u32>() {
                    parts_bin.entry(stem.to_string()).or_default().push((n, p));
                }
                continue;
            }
        }
        if rest.ends_with(".rnpz.b64") {
            complete_b64.push(p);
            continue;
        }
        if rest.ends_with(".rnpz") {
            complete_bin.push(p);
            continue;
        }
        if rest.ends_with(".rnp") && !rest.contains(".rnpz") {
            raw.push(p);
        }
    }
    let mut out = Vec::new();
    let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();

    let take_stem = |p: &PathBuf| -> Option<String> {
        p.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("wardrobe_"))
            .map(|n| {
                n.trim_end_matches(".rnpz.b64")
                    .trim_end_matches(".rnpz")
                    .to_string()
            })
    };

    complete_bin.sort();
    for p in &complete_bin {
        if let Ok(bytes) = std::fs::read(p) {
            out.push(bytes);
            if let Some(s) = take_stem(p) {
                taken.insert(s);
            }
        }
    }
    complete_b64.sort();
    for p in &complete_b64 {
        let Some(s) = take_stem(p) else { continue };
        if taken.contains(&s) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(p) {
            out.push(bytes);
            taken.insert(s);
        }
    }

    let concat_parts = |map: &mut HashMap<String, Vec<(u32, PathBuf)>>,
                        taken: &mut std::collections::HashSet<String>,
                        out: &mut Vec<Vec<u8>>| {
        let mut keys: Vec<_> = map.keys().cloned().collect();
        keys.sort();
        for k in keys {
            if taken.contains(&k) {
                continue;
            }
            if let Some(mut list) = map.remove(&k) {
                list.sort_by_key(|(n, _)| *n);
                let mut bytes = Vec::new();
                let mut ok = true;
                for (_, p) in list {
                    match std::fs::read(&p) {
                        Ok(b) => bytes.extend_from_slice(&b),
                        Err(_) => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok && !bytes.is_empty() {
                    out.push(bytes);
                    taken.insert(k);
                }
            }
        }
    };
    concat_parts(&mut parts_bin, &mut taken, &mut out);
    concat_parts(&mut parts_b64, &mut taken, &mut out);

    if out.is_empty() {
        raw.sort();
        for p in raw {
            if let Ok(bytes) = std::fs::read(&p) {
                out.push(bytes);
            }
        }
    }
    out
}

/// Decode one shard payload: optional base64, then zlib if it looks like zlib, otherwise raw RNKPACK1.
fn decode_shard(bytes: Vec<u8>) -> Option<PackShard> {
    let bytes = if looks_like_zlib(&bytes) || bytes.starts_with(b"RNKPACK1") {
        bytes
    } else {
        let s = std::str::from_utf8(&bytes).ok()?;
        crate::rust_nukumi::b64_decode(s)?
    };
    if looks_like_zlib(&bytes) {
        let inflated = crate::inflate::zlib_inflate(&bytes)?;
        return parse_pack(inflated);
    }
    parse_pack(bytes)
}

fn looks_like_zlib(bytes: &[u8]) -> bool {
    bytes.len() >= 2
        && bytes[0] == 0x78
        && (bytes[1] == 0x01 || bytes[1] == 0x9c || bytes[1] == 0xda)
}

fn pack_shards(assets_dir: &Path) -> Vec<Arc<PackShard>> {
    static CACHE: Mutex<Option<PackCache>> = Mutex::new(None);
    let mut guard = match CACHE.lock() {
        Ok(g) => g,
        Err(_) => return Vec::new(),
    };
    if let Some(c) = guard.as_ref() {
        if c.dir == assets_dir {
            return c.shards.clone();
        }
    }
    let mut shards = Vec::new();
    for bytes in read_shard_bytes(assets_dir) {
        // Corrupt or truncated shards are skipped; the compiled-in gingham remains.
        if let Some(s) = decode_shard(bytes) {
            shards.push(Arc::new(s));
        }
    }
    if shards.is_empty() {
        warn_if_wardrobe_unusable(assets_dir);
    }
    let out = shards.clone();
    *guard = Some(PackCache {
        dir: assets_dir.to_path_buf(),
        shards,
    });
    out
}

fn warn_if_wardrobe_unusable(assets_dir: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hint = if !assets_dir.is_dir() {
            "directory missing"
        } else {
            "no readable wardrobe_*.rnpz / .rnpz.b64 shards"
        };
        eprintln!(
            "[mini_bunshinkyoku] nukumi wardrobe packs failed to load from {} ({}); falling back to gingham only",
            assets_dir.display(),
            hint
        );
    });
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

/// 特別ローテ（銀英伝コーディング配信向け）の衣装キー列。通常ローテから外し、この5着だけで回す。
/// `<work>/rust_nukumi_special.off` を置く（または `RUST_NUKUMI_SPECIAL=0`）と通常ローテ全着へ戻る。
pub const SPECIAL_ROTATION: &[&str] = &[
    "ginga_admiral",
    "ginga_alliance",
    "ginga_pilot",
    "ginga_lady",
    "ginga_noble",
];

fn special_env_allows() -> bool {
    std::env::var("RUST_NUKUMI_SPECIAL").as_deref() != Ok("0")
}

/// Only selectable alongside the maritime set. Keep the 133-look Canvas catalog intact.
const REPORTERS: [Look; 2] = [
    Look { key: "press_west", name: "西側レポーター", name_en: "Western reporter" },
    Look { key: "press_local", name: "現地レポーター", name_en: "Local reporter" },
];

fn special_allowed(paths: &NukumiPaths) -> bool {
    special_env_allows() && !paths.state_file.parent()
        .is_some_and(|dir| dir.join("rust_nukumi_special.off").exists())
}

/// Active rotation ring for this cursor: the special 5-outfit ring unless switched off via
/// `<work>/rust_nukumi_special.off` or `RUST_NUKUMI_SPECIAL=0` (or none of its looks are baked).
pub fn rotation_looks(paths: &NukumiPaths) -> Vec<Look> {
    let baked = baked_looks(&paths.assets_dir);
    if special_allowed(paths) {
        let special: Vec<Look> = SPECIAL_ROTATION
            .iter()
            .filter_map(|&k| baked.iter().find(|l| l.key == k).copied())
            .collect();
        if !special.is_empty() {
            return special;
        }
    }
    baked
}

/// Persistent wardrobe cursor: one step forward on each new on-air script, wrapping.
#[derive(Clone, Debug)]
pub struct OutfitCursor {
    pub paths: NukumiPaths,
    key: String,
    // Temporary on-set costume. Never replace the underlying saved rotation key.
    reporter: Option<usize>,
    last_script: String,
}

impl OutfitCursor {
    pub fn load(paths: NukumiPaths) -> Self {
        let (mut key, last_script) = read_state(&paths.state_file);
        let rot = rotation_looks(&paths);
        if rot.is_empty() {
            key = "gingham".into();
        } else if !rot.iter().any(|l| l.key == key) {
            // Unknown, not-yet-baked, or outside the active rotation ring: start at the first look in the ring.
            key = rot[0].key.to_string();
        }
        Self {
            paths,
            key,
            reporter: None,
            last_script,
        }
    }

    pub(crate) fn set_reporter(&mut self, enabled: bool) -> bool {
        let enabled = enabled && special_allowed(&self.paths);
        if enabled == self.reporter.is_some() {
            return false;
        }
        if enabled && (!rotate_env_allows() || self.paths.rotate_off_file.exists()
            || !REPORTERS.iter().all(|l| look_is_baked(&self.paths.assets_dir, l.key))) {
            return false;
        }
        self.reporter = enabled.then_some(0);
        true
    }

    pub fn key(&self) -> &str {
        self.reporter.map_or(self.key.as_str(), |i| REPORTERS[i].key)
    }

    pub fn look(&self) -> Look {
        if let Some(i) = self.reporter {
            return REPORTERS[i];
        }
        look_by_key(&self.key).unwrap_or(Look {
            key: "gingham",
            name: "ギンガムチェック",
            name_en: "Gingham",
        })
    }

    pub fn last_script(&self) -> &str {
        &self.last_script
    }

    /// Called when a clip starts playing. Returns `true` if the look advanced.
    ///
    /// The first script after a fresh start (empty last_script) wears the current
    /// outfit and does not advance, so a restart mid-show does not skip a look.
    /// A later script with a different id advances by 1 (mod N looks in the active ring).
    /// Empty `script_id` (comments, tests) is ignored.
    pub fn note_script(&mut self, script_id: &str) -> bool {
        if script_id.is_empty() || self.last_script == script_id { return false; }
        let advanced = self.select_script(script_id);
        self.save();
        advanced
    }

    pub(crate) fn select_script(&mut self, script_id: &str) -> bool {
        if script_id.is_empty() {
            return false;
        }
        if self.last_script == script_id {
            return false;
        }
        let first = self.last_script.is_empty();
        let prev = self.key().to_owned();
        self.last_script = script_id.to_string();
        let advanced = if first {
            false
        } else if rotate_env_allows() && !self.paths.rotate_off_file.exists() {
            self.advance()
        } else {
            false
        };
        if advanced {
            eprintln!(
                "[mini_bunshinkyoku] nukumi outfit: {} -> {} ({})",
                prev, self.key(), script_id
            );
        }
        advanced
    }

    /// Advance to the next look in the active rotation ring, wrapping. Returns whether the key changed.
    pub fn advance(&mut self) -> bool {
        if let Some(i) = self.reporter {
            self.reporter = special_allowed(&self.paths).then_some((i + 1) % REPORTERS.len());
            return true;
        }
        let rot = rotation_looks(&self.paths);
        if rot.is_empty() {
            return false;
        }
        let i = rot
            .iter()
            .position(|l| l.key == self.key)
            .unwrap_or(rot.len() - 1);
        let next = rot[(i + 1) % rot.len()];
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
        GLYPH_LIST.trim_end_matches(['\n', '\r']).chars().collect()
    })
}

fn decode_hex(hex: &str) -> Vec<u8> {
    let h = hex.trim().as_bytes();
    let nib = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
    h.chunks_exact(2)
        .map(|p| nib(p[0]) << 4 | nib(p[1]))
        .collect()
}

fn glyph_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| decode_hex(GLYPH_HEX))
}

fn finger_rgba() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| decode_hex(FINGER_HEX))
}

fn kanji_chars() -> &'static [char] {
    static CHARS: OnceLock<Vec<char>> = OnceLock::new();
    CHARS.get_or_init(|| KANJI_LIST.trim_end_matches(['\n', '\r']).chars().collect())
}

/// Glyph number: `0..base` is the base set, `base..` the extended set (kanji). Both lists are sorted by code point.
fn glyph_index(ch: char) -> Option<usize> {
    let base = glyph_chars();
    if let Ok(i) = base.binary_search(&ch) {
        return Some(i);
    }
    // The base list is sorted when baked; if someone re-bakes it unsorted, fall back to a scan rather than miss.
    if let Some(i) = base.iter().position(|&c| c == ch) {
        return Some(i);
    }
    kanji_chars().binary_search(&ch).ok().map(|j| base.len() + j)
}

fn glyph_advance(i: usize) -> i32 {
    let nb = glyph_chars().len();
    if i < nb {
        glyph_bytes().get(i).copied().unwrap_or(GLYPH_CELL as u8) as i32
    } else {
        KANJI_BIN.get(i - nb).copied().unwrap_or(GLYPH_CELL as u8) as i32
    }
}

fn glyph_cell(i: usize) -> Option<&'static [u8]> {
    let nb = glyph_chars().len();
    let sq = GLYPH_CELL * GLYPH_CELL;
    if i < nb {
        let start = nb + i * sq;
        glyph_bytes().get(start..start + sq)
    } else {
        let j = i - nb;
        let n = kanji_chars().len();
        let start = n + j * sq;
        KANJI_BIN.get(start..start + sq)
    }
}

fn latin_lg_index(ch: char) -> Option<usize> {
    let u = ch as u32;
    if (LATIN_LG_FIRST..=LATIN_LG_LAST).contains(&u) {
        Some((u - LATIN_LG_FIRST) as usize)
    } else {
        None
    }
}

/// Advance + coverage cell. When `latin_lg` is set, ASCII uses the 24px Latin table so letters
/// and digits sit at the same visual height as kana / kanji (P 12/5 20:53, 20:54).
fn glyph_adv_cell(ch: char, latin_lg: bool) -> Option<(i32, &'static [u8])> {
    let sq = GLYPH_CELL * GLYPH_CELL;
    if latin_lg {
        if let Some(i) = latin_lg_index(ch) {
            let adv = LATIN_LG_BIN.get(i).copied().unwrap_or(GLYPH_CELL as u8) as i32;
            let start = LATIN_LG_N + i * sq;
            let cell = LATIN_LG_BIN.get(start..start + sq)?;
            return Some((adv, cell));
        }
    }
    let i = glyph_index(ch)?;
    Some((glyph_advance(i), glyph_cell(i)?))
}

/// Width of `name` in pixels (sum of advances).
const ROBOT_EMOJI_ADV: i32 = 18;

/// Draw a 16x16 colour robot emoji sprite (`🤖`, U+1F916) aligned inside the 24px UI glyph cell.
fn draw_robot_emoji(buf: &mut [u8], buf_w: i32, buf_h: i32, x0: i32, y0: i32) {
    const SPRITE: [&str; 16] = [
        ".......yy.......",
        ".......yy.......",
        ".......ss.......",
        "...ssssssssss...",
        "..sbbbbbbbbbbs..",
        "..sbddddddddbs..",
        ".ssbdWWddWWdbss.",
        ".ssbdCCddCCdbss.",
        ".ssbddddddddbss.",
        "..sbddddddddbs..",
        "..sbdccddccdbs..",
        "..sbddccccddbs..",
        "..sbbbbbbbbbbs..",
        "...ssssssssss...",
        "................",
        "................",
    ];
    let ox = x0 + 1;
    let oy = y0 + 4;
    for (dy, row) in SPRITE.iter().enumerate() {
        let py = oy + dy as i32;
        if py < 0 || py >= buf_h {
            continue;
        }
        for (dx, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'y' => [255, 214, 72],  // glowing antenna tip
                b's' => [186, 204, 224], // silver frame / ears
                b'b' => [96, 165, 250],  // robot head blue
                b'd' => [22, 34, 54],    // dark visor face
                b'W' => [240, 252, 255], // eye highlight
                b'C' => [56, 232, 248],  // glowing cyan eyes
                b'c' => [148, 226, 213], // smile / mouth grille
                _ => continue,
            };
            let px = ox + dx as i32;
            if px < 0 || px >= buf_w {
                continue;
            }
            let i = ((py as usize) * (buf_w as usize) + (px as usize)) * 3;
            if i + 3 <= buf.len() {
                buf[i..i + 3].copy_from_slice(&col);
            }
        }
    }
}

pub fn label_width(name: &str) -> i32 {
    name.chars()
        .map(|ch| {
            if ch == '🤖' {
                return ROBOT_EMOJI_ADV;
            }
            glyph_index(ch)
                .map(glyph_advance)
                .unwrap_or(0)
        })
        .sum()
}

/// Top of the outfit-name caption. It sits just above Rust ぬくみ (y 150) so the
/// pointing-down finger aims at her. The right thinking strip uses the gap between
/// the JST clock (y 2..34) and this band. Keep in step with `THINK_COLS` in `stage.rs`
/// and `COLUMNS` in `scripts/render_thinking_pgm.py`.
pub const LABEL_Y: i32 = 72;
pub const LABEL_BAND_H: i32 = 76;
/// Bake baseline inside each 24px glyph cell (`scripts/bake_outfit_glyphs.py`).
pub const GLYPH_BASELINE: i32 = 20;

const LABEL_FG: [u8; 3] = [255, 255, 255];
const LABEL_OUTLINE: [u8; 3] = [10, 10, 14];
const LABEL_BAND: [u8; 3] = [12, 14, 22];
const LABEL_BAND_A: u8 = 230;

fn blend_px_wh(buf: &mut [u8], buf_w: i32, buf_h: i32, x: i32, y: i32, c: [u8; 3], a: u8) {
    if x < 0 || y < 0 || x >= buf_w || y >= buf_h || a == 0 {
        return;
    }
    let i = ((y as usize) * buf_w as usize + x as usize) * 3;
    if i + 2 >= buf.len() {
        return;
    }
    let aa = a as u16;
    let ia = 255 - aa;
    buf[i] = ((c[0] as u16 * aa + buf[i] as u16 * ia) / 255) as u8;
    buf[i + 1] = ((c[1] as u16 * aa + buf[i + 1] as u16 * ia) / 255) as u8;
    buf[i + 2] = ((c[2] as u16 * aa + buf[i + 2] as u16 * ia) / 255) as u8;
}

fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], a: u8) {
    blend_px_wh(buf, WIDTH as i32, HEIGHT as i32, x, y, c, a);
}

fn draw_cell_wh(buf: &mut [u8], buf_w: i32, buf_h: i32, cell: &[u8], x: i32, y: i32, c: [u8; 3], a_scale: u8) {
    for gy in 0..GLYPH_CELL {
        for gx in 0..GLYPH_CELL {
            let a = cell[gy * GLYPH_CELL + gx] as u16 * a_scale as u16 / 255;
            if a > 6 {
                blend_px_wh(buf, buf_w, buf_h, x + gx as i32, y + gy as i32, c, a as u8);
            }
        }
    }
}


/// Width of baked-glyph text. Missing characters contribute nothing (no tofu).
pub fn text_width(text: &str) -> i32 {
    label_width(text)
}

/// Width when ASCII is drawn at the CJK visual height (character captions and headings).
pub fn text_width_cjk(text: &str) -> i32 {
    text.chars()
        .map(|ch| {
            if ch == '🤖' {
                return ROBOT_EMOJI_ADV;
            }
            glyph_adv_cell(ch, true).map(|(a, _)| a).unwrap_or(0)
        })
        .sum()
}

/// Draw `text` with an optional dark outline. Missing glyphs are skipped (no tofu).
/// Returns the advance width actually drawn.
pub fn draw_ui_text(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    outline: Option<[u8; 3]>,
) -> i32 {
    draw_ui_text_ex(buf, buf_w, buf_h, x, y, text, c, outline, false)
}

/// Same as [`draw_ui_text`], with ASCII letters and digits at the CJK visual height.
pub fn draw_ui_text_cjk(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    outline: Option<[u8; 3]>,
) -> i32 {
    draw_ui_text_ex(buf, buf_w, buf_h, x, y, text, c, outline, true)
}

fn draw_ui_text_ex(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    outline: Option<[u8; 3]>,
    latin_lg: bool,
) -> i32 {
    const OFF: [(i32, i32); 16] = [
        (-1, 0), (1, 0), (0, -1), (0, 1),
        (-1, -1), (1, -1), (-1, 1), (1, 1),
        (-2, 0), (2, 0), (0, -2), (0, 2),
        (-2, -1), (2, -1), (-2, 1), (2, 1),
    ];
    if let Some(oc) = outline {
        for (dx, dy) in OFF {
            let mut cx = x;
            for ch in text.chars() {
                if ch == '🤖' {
                    cx += ROBOT_EMOJI_ADV;
                    continue;
                }
                if let Some((adv, cell)) = glyph_adv_cell(ch, latin_lg) {
                    draw_cell_wh(buf, buf_w, buf_h, cell, cx + dx, y + dy, oc, 255);
                    cx += adv;
                }
            }
        }
    }
    let mut cx = x;
    for ch in text.chars() {
        if ch == '🤖' {
            draw_robot_emoji(buf, buf_w, buf_h, cx, y);
            cx += ROBOT_EMOJI_ADV;
            continue;
        }
        if let Some((adv, cell)) = glyph_adv_cell(ch, latin_lg) {
            draw_cell_wh(buf, buf_w, buf_h, cell, cx, y, c, 255);
            cx += adv;
        }
    }
    cx - x
}

/// [`draw_ui_text`] restricted to the screen columns `clip.0 <= x < clip.1` (a label next to a figure that is cut off by
/// its column must not spill into the neighbour). Draws into a scratch copy of the touched rows, then copies back
/// only the allowed columns. Returns the advance width.
pub fn draw_ui_text_clip(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    outline: Option<[u8; 3]>,
    clip: (i32, i32),
) -> i32 {
    const PAD: i32 = 3;
    // Captions next to the figures use the CJK-height Latin (P 12/5 20:53 / 20:54).
    let tw = text_width_cjk(text);
    let (sw, sh) = (tw + 2 * PAD, GLYPH_CELL as i32 + 2 * PAD);
    let (ox, oy) = (x - PAD, y - PAD);
    let mut scratch = vec![0u8; (sw * sh * 3) as usize];
    for yy in 0..sh {
        for xx in 0..sw {
            let (gx, gy) = (ox + xx, oy + yy);
            if gx < 0 || gy < 0 || gx >= buf_w || gy >= buf_h {
                continue;
            }
            let s = ((yy * sw + xx) * 3) as usize;
            let g = ((gy as usize) * buf_w as usize + gx as usize) * 3;
            if g + 2 < buf.len() {
                scratch[s..s + 3].copy_from_slice(&buf[g..g + 3]);
            }
        }
    }
    let drawn = draw_ui_text_cjk(&mut scratch, sw, sh, PAD, PAD, text, c, outline);
    for yy in 0..sh {
        for xx in 0..sw {
            let (gx, gy) = (ox + xx, oy + yy);
            if gx < clip.0.max(0) || gx >= clip.1.min(buf_w) || gy < 0 || gy >= buf_h {
                continue;
            }
            let s = ((yy * sw + xx) * 3) as usize;
            let g = ((gy as usize) * buf_w as usize + gx as usize) * 3;
            if g + 2 < buf.len() {
                buf[g..g + 3].copy_from_slice(&scratch[s..s + 3]);
            }
        }
    }
    drawn
}

fn draw_cell_scaled(buf: &mut [u8], buf_w: i32, buf_h: i32, cell: &[u8], x: i32, y: i32, c: [u8; 3], size: i32) {
    let size = size.clamp(1, GLYPH_CELL as i32);
    let k = GLYPH_CELL as f32 / size as f32;
    for dy in 0..size {
        let (sy0, sy1) = (dy as f32 * k, (dy + 1) as f32 * k);
        for dx in 0..size {
            let (sx0, sx1) = (dx as f32 * k, (dx + 1) as f32 * k);
            let (mut sum, mut area) = (0.0f32, 0.0f32);
            let mut sy = sy0.floor() as i32;
            while (sy as f32) < sy1 && sy < GLYPH_CELL as i32 {
                let wy = ((sy + 1) as f32).min(sy1) - (sy as f32).max(sy0);
                let mut sx = sx0.floor() as i32;
                while (sx as f32) < sx1 && sx < GLYPH_CELL as i32 {
                    let wx = ((sx + 1) as f32).min(sx1) - (sx as f32).max(sx0);
                    let w = wx * wy;
                    sum += cell[(sy as usize) * GLYPH_CELL + sx as usize] as f32 * w;
                    area += w;
                    sx += 1;
                }
                sy += 1;
            }
            let a = if area > 0.0 { (sum / area).round().clamp(0.0, 255.0) as u16 } else { 0 };
            if a > 6 {
                blend_px_wh(buf, buf_w, buf_h, x + dx, y + dy, c, a as u8);
            }
        }
    }
}

/// Smallest size a heading is shrunk to before it is cut with an ellipsis instead.
const FIT_MIN_SIZE: i32 = 16;

/// Split `text` into wrapped lines that each fit inside `max_w` px (up to `max_lines` lines).
/// Never shrinks glyphs; only appends "…" on the final line when `text` exceeds `max_lines`.
pub fn wrap_ui_text(text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    if max_lines == 0 || max_w <= 0 {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().filter(|&ch| glyph_adv_cell(ch, true).is_some()).collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let adv_of = |ch: char| -> i32 { glyph_adv_cell(ch, true).map(|(a, _)| a).unwrap_or(0) };
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0i32;
    let mut idx = 0usize;
    while idx < chars.len() {
        let ch = chars[idx];
        let a = adv_of(ch);
        if !cur.is_empty() && cur_w + a > max_w {
            if lines.len() + 1 >= max_lines {
                // Trim end of final line to fit "…" cleanly.
                let ell = adv_of('…');
                while !cur.is_empty() && cur_w + ell > max_w {
                    if let Some(last) = cur.pop() {
                        cur_w -= adv_of(last);
                    }
                }
                cur.push('…');
                lines.push(cur);
                return lines;
            }
            lines.push(cur);
            cur = String::new();
            cur_w = 0;
            continue;
        }
        cur.push(ch);
        cur_w += a;
        idx += 1;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Draw `text` wrapped across up to `max_lines` lines within `max_w` px. Returns the number of lines drawn.
pub fn draw_ui_text_wrap(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    max_w: i32,
    line_h: i32,
    max_lines: usize,
) -> usize {
    let lines = wrap_ui_text(text, max_w, max_lines);
    for (i, line) in lines.iter().enumerate() {
        draw_ui_text_cjk(buf, buf_w, buf_h, x, y + i as i32 * line_h, line, c, None);
    }
    lines.len()
}

/// Draw `text` so it never runs past `max_w` px: as is when it fits, else shrunk (glyph cell 24 down to
/// `FIT_MIN_SIZE`), and if even that is too wide, cut with "…". Returns the width drawn. Missing glyphs are skipped.
pub fn draw_ui_text_fit(
    buf: &mut [u8],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    c: [u8; 3],
    max_w: i32,
) -> i32 {
    let full = text_width_cjk(text);
    if full <= max_w {
        return draw_ui_text_cjk(buf, buf_w, buf_h, x, y, text, c, None);
    }
    let cell = GLYPH_CELL as i32;
    let mut size = (cell as f32 * max_w as f32 / full.max(1) as f32).floor() as i32;
    let mut shown: Vec<char> = text.chars().filter(|&ch| glyph_adv_cell(ch, true).is_some()).collect();
    if size < FIT_MIN_SIZE {
        size = FIT_MIN_SIZE;
        let scaled = |ch: char| -> i32 {
            glyph_adv_cell(ch, true).map(|(a, _)| (a * size + cell - 1) / cell).unwrap_or(0)
        };
        let ell = scaled('…');
        let mut w = 0;
        let mut cut = 0;
        for (n, &ch) in shown.iter().enumerate() {
            let a = scaled(ch);
            if w + a + ell > max_w {
                break;
            }
            w += a;
            cut = n + 1;
        }
        shown.truncate(cut);
        shown.push('…');
    }
    let y0 = y + (cell - size) / 2;
    let mut cx = x;
    for ch in shown {
        if let Some((adv, cell_px)) = glyph_adv_cell(ch, true) {
            draw_cell_scaled(buf, buf_w, buf_h, cell_px, cx, y0, c, size);
            cx += (adv * size + cell - 1) / cell;
        }
    }
    cx - x
}

fn blit_rgba(buf: &mut [u8], buf_w: i32, buf_h: i32, x: i32, y: i32, rgba: &[u8], w: i32, h: i32) {
    for py in 0..h {
        for px in 0..w {
            let i = ((py * w + px) * 4) as usize;
            if i + 3 >= rgba.len() {
                continue;
            }
            let a = rgba[i + 3];
            if a == 0 {
                continue;
            }
            blend_px_wh(buf, buf_w, buf_h, x + px, y + py, [rgba[i], rgba[i + 1], rgba[i + 2]], a);
        }
    }
}

/// Japanese + English captions for one look, with the 衣装： / Outfit: prefixes (P 12/5 t394u).
pub fn outfit_caption(look: Look) -> (String, String) {
    outfit_caption_parts(look.name, look.name_en)
}

pub fn outfit_caption_parts(name: &str, name_en: &str) -> (String, String) {
    let ja = format!("衣装：{name}");
    let en = if name_en.is_empty() {
        String::new()
    } else {
        format!("Outfit: {name_en}")
    };
    (ja, en)
}

/// Draws a 3-line outfit caption just above ぬくみ:
///   衣装：旅番組
///   Outfit: Travel show
///   👇
/// A solid dark band plus a dark outline around white type, clamped to x 851..1271.
/// The finger is a colour-emoji sprite (Noto Color Emoji), not a font glyph.
/// Returns the band rectangle `(x, y, w, h)` in screen pixels, or `None` if empty.
pub fn draw_outfit_name(
    buf: &mut [u8],
    box_x: i32,
    box_y: i32,
    name: &str,
    name_en: &str,
) -> Option<(i32, i32, i32, i32)> {
    let col0 = crate::rust_nukumi::BOX_X;
    draw_outfit_name_in(buf, box_x, box_y, col0, col0 + 420, name, name_en)
}

/// Same caption as [`draw_outfit_name`], but the band sits `BOX_Y - LABEL_Y` (78 px) above `box_y`
/// and is clamped to `[col0, col1)`. Used when the MC pops up in the centre column.
pub fn draw_outfit_name_in(
    buf: &mut [u8],
    box_x: i32,
    box_y: i32,
    col0: i32,
    col1: i32,
    name: &str,
    name_en: &str,
) -> Option<(i32, i32, i32, i32)> {
    if name.is_empty() {
        return None;
    }
    let (ja, en) = outfit_caption_parts(name, name_en);
    let box_w = (col1 - col0).max(0);
    // Default path (right column, box_y == BOX_Y) must keep the band at LABEL_Y for byte-identical frames.
    let band_y = if box_y == crate::rust_nukumi::BOX_Y && col0 == crate::rust_nukumi::BOX_X {
        LABEL_Y
    } else {
        box_y - (crate::rust_nukumi::BOX_Y - LABEL_Y)
    };
    let band_x = box_x.max(col0) + 6;
    let band_w = (box_x + box_w - 6).min(col1) - band_x;
    if band_w <= 0 {
        return None;
    }
    let band_h = LABEL_BAND_H;
    for yy in 0..band_h {
        for xx in 0..band_w {
            blend_px(buf, band_x + xx, band_y + yy, LABEL_BAND, LABEL_BAND_A);
        }
    }
    let mut centre = |text: &str, y: i32| {
        let tw = label_width(text);
        if tw <= band_w - 4 {
            let mut x = band_x + (band_w - tw) / 2;
            x = x.clamp(band_x + 2, (band_x + band_w - 2 - tw).max(band_x + 2));
            draw_ui_text(buf, WIDTH as i32, HEIGHT as i32, x, y, text, LABEL_FG, Some(LABEL_OUTLINE));
        } else {
            draw_ui_text_fit(buf, WIDTH as i32, HEIGHT as i32, band_x + 2, y, text, LABEL_FG, band_w - 4);
        }
    };
    // 3 stacked lines (P t395u): Japanese, English, pointing-down finger.
    centre(&ja, band_y + 1);
    if !en.is_empty() {
        centre(&en, band_y + 20);
    }
    let fx = band_x + (band_w - FINGER_SIZE) / 2;
    let fy = band_y + band_h - FINGER_SIZE - 2;
    blit_rgba(buf, WIDTH as i32, HEIGHT as i32, fx, fy, finger_rgba(), FINGER_SIZE, FINGER_SIZE);
    Some((band_x, band_y, band_w, band_h))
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
    fn looks_load_from_b64_packs_without_loose_files() {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let work = test_work_dir("pack_b64_only");
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy();
            if name.ends_with(".rnpz.b64") || name == "looks.txt" {
                std::fs::copy(&p, work.join(name.as_ref())).unwrap();
            }
        }
        assert!(!work.join("itsumo.rnk").is_file());
        assert!(!work.join("wardrobe_0.rnpz").is_file());
        assert!(look_is_baked(&work, "itsumo"));
        assert!(look_is_baked(&work, "april"));
        assert!(crate::rust_nukumi::load_look(&work, "itsumo").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "april").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "referee").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "ginga_admiral").is_some());
        assert_eq!(baked_looks(&work).len(), 133);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn looks_load_from_packs_without_loose_files() {
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let work = test_work_dir("pack_only");
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap().to_string_lossy();
            if name.contains(".rnpz") || name.ends_with(".rnp") || name == "looks.txt" {
                std::fs::copy(&p, work.join(name.as_ref())).unwrap();
            }
        }
        assert!(!work.join("itsumo.rnk").is_file());
        assert!(look_is_baked(&work, "itsumo"));
        assert!(look_is_baked(&work, "april"));
        assert!(look_is_baked(&work, "referee"));
        assert!(look_is_baked(&work, "ginga_noble"));
        assert!(crate::rust_nukumi::load_look(&work, "itsumo").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "april").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "referee").is_some());
        assert!(crate::rust_nukumi::load_look(&work, "ginga_noble").is_some());
        assert_eq!(baked_looks(&work).len(), 133);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn missing_or_corrupt_pack_falls_back_to_gingham_without_panic() {
        let work = test_work_dir("corrupt_pack");
        std::fs::write(work.join("wardrobe_0.rnpz"), b"this is not zlib").unwrap();
        std::fs::write(work.join("wardrobe_1.rnpz"), [0x78, 0xda]).unwrap();
        assert!(!look_is_baked(&work, "itsumo"));
        assert!(look_is_baked(&work, "gingham"));
        let baked = baked_looks(&work);
        assert_eq!(baked.len(), 1);
        assert_eq!(baked[0].key, "gingham");
        assert!(crate::rust_nukumi::load_look(&work, "itsumo").is_none());
        assert!(crate::rust_nukumi::load_look(&work, "gingham").is_some());
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn wardrobe_packs_contain_every_canvas_look() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/rust_nukumi");
        let shards = pack_shards(&dir);
        assert!(
            !shards.is_empty() || dir.join("itsumo.rnk").is_file(),
            "need wardrobe_*.rnpz / wardrobe_*.rnp or loose baked looks"
        );
        for look in looks().iter().chain(&REPORTERS) {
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
        assert_eq!(l.len(), 133, "Canvasぬくみ LOOKS is 133 entries (128 + 5 special)");
        assert_eq!(
            l[0],
            Look {
                key: "itsumo",
                name: "いつもの",
                name_en: "Usual look",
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
                key: "ginga_noble",
                name: "帝国貴族風",
                name_en: "Imperial aristocrat style",
            })
        );
        // No invented aliases: every name is the Canvas string, and keys are unique.
        let mut keys: Vec<_> = l.iter().map(|x| x.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 133);
    }

    #[test]
    fn every_name_character_has_a_baked_glyph() {
        let n = glyph_chars().len();
        assert_eq!(n, 479);
        assert_eq!(
            glyph_bytes().len(),
            n + n * GLYPH_CELL * GLYPH_CELL,
            "hex layout: N advances + N cells"
        );
        for (i, &ch) in glyph_chars().iter().enumerate() {
            let cell = glyph_cell(i).expect("cell");
            if !ch.is_whitespace() {
                assert!(cell.iter().any(|&a| a > 128), "glyph for {ch} is blank");
            }
            assert!(glyph_advance(i) > 0 && glyph_advance(i) <= GLYPH_CELL as i32);
        }
        // Prefixes, English, and drawer labels all have glyphs (no tofu).
        for ch in "衣装：Outfit: Travel show Macの自画像 Macが描いたPC コメントルーレット Macが描いた注文絵 Macが書いた占いその確率、ワシが出したくないな。".chars() {
            assert!(glyph_index(ch).is_some(), "missing glyph for {ch}");
        }
        // The wardrobe and on-set costumes use the same bilingual caption font.
        for l in looks().iter().chain(&REPORTERS) {
            let (ja, en) = outfit_caption(*l);
            for ch in ja.chars().chain(en.chars()) {
                assert!(
                    glyph_adv_cell(ch, true).is_some(),
                    "missing glyph for '{ch}' in look {}",
                    l.key
                );
            }
        }
        // Longest bilingual caption fits within draw_ui_text_fit without needing ellipsis truncation.
        let longest = looks()
            .iter()
            .map(|l| {
                let (ja, en) = outfit_caption(*l);
                (label_width(&ja).max(label_width(&en)), ja)
            })
            .max_by_key(|x| x.0)
            .unwrap();
        assert!(
            longest.0 <= 520,
            "{} is {}px, too wide even for draw_ui_text_fit",
            longest.1,
            longest.0
        );
    }

    #[test]
    fn for_air_finds_packs_when_repo_dir_is_the_crate() {
        // Live M1: resolve_repo_dir() returns the crate dir (the path with
        // Cargo.toml three parents up from target/release/mini_bunshinkyoku).
        // The old for_air joined "mini_bunshinkyoku/assets/rust_nukumi" onto
        // that, missed the packs, baked_looks was only gingham, and every
        // script change updated script= but left look=gingham.
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert!(
            crate_dir.join("assets/rust_nukumi").is_dir(),
            "crate assets must exist"
        );
        assert!(
            !crate_dir
                .join("mini_bunshinkyoku/assets/rust_nukumi")
                .is_dir(),
            "the buggy nested path must not exist on the crate dir"
        );
        let work = test_work_dir("for_air_crate");
        let paths = NukumiPaths::for_air(&crate_dir, &work);
        assert_eq!(paths.assets_dir, crate_dir.join("assets/rust_nukumi"));
        assert!(
            look_is_baked(&paths.assets_dir, "border"),
            "packs must be visible via for_air(crate_dir)"
        );
        let mut cur = OutfitCursor::load(paths.clone());
        assert_eq!(cur.key(), "ginga_admiral");
        assert!(!cur.note_script("shelf:one"));
        assert_eq!(cur.key(), "ginga_admiral");
        assert!(
            cur.note_script("shelf:two"),
            "must advance when packs live at <crate>/assets/rust_nukumi"
        );
        assert_eq!(cur.key(), "ginga_alliance");
        // Switching off the special rotation restores the full catalog ring (gingham -> border).
        let work_norm = test_work_dir("for_air_crate_norm");
        std::fs::write(work_norm.join("rust_nukumi_special.off"), b"").unwrap();
        let mut norm = OutfitCursor::load(NukumiPaths::for_air(&crate_dir, &work_norm));
        assert_eq!(norm.key(), "gingham");
        assert!(!norm.note_script("shelf:one"));
        assert!(norm.note_script("shelf:two"));
        assert_eq!(norm.key(), "border");
        let _ = std::fs::remove_dir_all(&work);
        let _ = std::fs::remove_dir_all(&work_norm);
    }

    #[test]
    fn for_air_finds_packs_when_repo_dir_is_the_git_root() {
        let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let Some(root) = crate_dir.parent() else {
            return;
        };
        if !root.join("mini_bunshinkyoku/assets/rust_nukumi").is_dir() {
            return;
        }
        let work = test_work_dir("for_air_root");
        let paths = NukumiPaths::for_air(root, &work);
        assert_eq!(
            paths.assets_dir,
            root.join("mini_bunshinkyoku/assets/rust_nukumi")
        );
        assert!(look_is_baked(&paths.assets_dir, "border"));
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn cursor_advances_in_canvas_order_and_wraps() {
        let work = test_work_dir("wrap");
        let mut cur = OutfitCursor::load(NukumiPaths::for_tests(&work));
        let ring = rotation_looks(&cur.paths);
        assert!(!ring.is_empty());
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
        if ring.len() == 1 {
            assert!(!did);
            assert_eq!(cur.key(), start);
        } else {
            assert!(did);
            assert_ne!(cur.key(), start);
            let i0 = ring.iter().position(|l| l.key == start).unwrap();
            assert_eq!(cur.key(), ring[(i0 + 1) % ring.len()].key);
        }
        // Empty id (comments) is ignored.
        let mid = cur.key().to_string();
        assert!(!cur.note_script(""));
        assert_eq!(cur.key(), mid);
        // Wrap: walk the rest of the ring back to start.
        let n = ring.len();
        let already = if start == mid { 0 } else { 1 };
        for k in 0..(n - already) {
            cur.note_script(&format!("shelf:wrap_{k}"));
        }
        assert_eq!(cur.key(), start);
        let _ = std::fs::remove_dir_all(&work);
    }

    #[test]
    fn special_rotation_replaces_normal_ring_and_off_switch_restores_all_looks() {
        let work = test_work_dir("special_rot");
        let paths = NukumiPaths::for_tests(&work);
        // Even if the persisted state holds a normal-rotation outfit from before, load() jumps
        // straight into the 5-outfit special rotation.
        std::fs::write(&paths.state_file, "look=fuyu\nscript=shelf:old\n").unwrap();
        let mut cur = OutfitCursor::load(paths.clone());
        assert_eq!(cur.key(), "ginga_admiral");
        let mut seen = vec![cur.key().to_string()];
        for i in 0..5 {
            assert!(cur.note_script(&format!("shelf:ep_{i}")));
            seen.push(cur.key().to_string());
        }
        assert_eq!(
            seen,
            vec![
                "ginga_admiral",
                "ginga_alliance",
                "ginga_pilot",
                "ginga_lady",
                "ginga_noble",
                "ginga_admiral",
            ]
        );
        // Placing rust_nukumi_special.off restores the full 133-look rotation without restart.
        std::fs::write(work.join("rust_nukumi_special.off"), b"").unwrap();
        assert_eq!(rotation_looks(&paths).len(), 133);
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
    fn label_sits_just_above_nukumi_with_bilingual_caption_and_finger() {
        let mut buf = vec![40u8; WIDTH * HEIGHT * 3];
        let name = "ギンガムチェック";
        let (x, y, w, h) = draw_outfit_name(
            &mut buf,
            crate::rust_nukumi::BOX_X,
            crate::rust_nukumi::BOX_Y,
            name,
            "Gingham",
        )
        .unwrap();
        assert!(x >= crate::rust_nukumi::BOX_X);
        assert!(x + w <= crate::rust_nukumi::BOX_X + 420);
        assert_eq!(y, LABEL_Y, "must sit just above ぬくみ, got y={y}");
        assert_eq!(h, LABEL_BAND_H);
        assert!(y >= 36, "must sit below the clock");
        assert!(
            y + h <= crate::rust_nukumi::BOX_Y,
            "must stay above ぬくみ (finger points at her)"
        );
        // The pointing-down finger (colour emoji sprite) is in the bottom of the band,
        // on its own line below the English caption (no overlap with the type).
        let mut finger = 0u32;
        let fy0 = y + h - FINGER_SIZE - 4;
        let en_bottom = y + 20 + 24; // English line's 24px cell
        assert!(fy0 >= en_bottom - 2, "finger overlaps English line: fy0={fy0} en_bottom={en_bottom}");
        for yy in fy0..y + h {
            for xx in x..x + w {
                let i = ((yy as usize) * WIDTH + xx as usize) * 3;
                // Noto 👇 is yellow/orange; not the dark band and not white type.
                if buf[i] > 180 && buf[i + 1] > 120 && buf[i + 2] < 80 {
                    finger += 1;
                }
            }
        }
        assert!(finger > 20, "pointing-down finger should be visible ({finger} px)");
        // White type on the dark band should actually paint something in that rectangle.
        let mut lit = 0u32;
        let mut dark = 0u32;
        for yy in y..y + h {
            for xx in x..x + w {
                let i = ((yy as usize) * WIDTH + xx as usize) * 3;
                if buf[i] > 200 && buf[i + 1] > 200 && buf[i + 2] > 200 {
                    lit += 1;
                }
                if buf[i] < 40 && buf[i + 1] < 40 && buf[i + 2] < 50 {
                    dark += 1;
                }
            }
        }
        assert!(
            lit > 40,
            "name should be visible as white type ({lit} lit px)"
        );
        assert!(
            dark > 200,
            "subtitle band should be a solid dark caption ({dark} dark px)"
        );
        // Nothing in the face/mouth band (box y 0..280) should have been touched.
        let face_y1 = crate::rust_nukumi::BOX_Y + 280;
        for yy in crate::rust_nukumi::BOX_Y..face_y1 {
            for xx in crate::rust_nukumi::BOX_X..crate::rust_nukumi::BOX_X + 420 {
                let i = ((yy as usize) * WIDTH + xx as usize) * 3;
                assert_eq!(buf[i], 40, "label spilled onto the face at {xx},{yy}");
            }
        }
    }

    #[test]
    fn latin_lg_digits_and_letters_match_kana_height_and_default_width_stays_small() {
        // Centre-card English still uses the 14px Latin; only the caption/heading path is large.
        assert!(text_width("0123456789") < text_width_cjk("0123456789"));
        assert!(text_width("M6 Mac mini 32GB") < text_width_cjk("M6 Mac mini 32GB"));
        // Both labels still fit the 406px right column.
        assert!(text_width_cjk("M6 Mac mini 32GB") <= 406);
        assert!(text_width_cjk("32GB RAM Gefo4060") <= 406);
        assert!(text_width_cjk("38.4 tok/s") <= 406);

        let (w, h) = (400, 40);
        let mut img = vec![0u8; (w * h * 3) as usize];
        draw_ui_text_cjk(&mut img, w, h, 4, 8, "毎秒38トークン M6 32GB", [255, 255, 255], None);
        // Ink bounding box of a run: any pixel above 40.
        let ink_y = |needle: &str, hay: &str| -> (i32, i32) {
            let x0 = text_width_cjk(&hay[..hay.find(needle).unwrap()]);
            let tw = text_width_cjk(needle);
            let mut ys = Vec::new();
            for y in 0..h {
                for x in x0..(x0 + tw) {
                    let i = ((y * w + x) * 3) as usize;
                    if img[i] > 40 {
                        ys.push(y);
                        break;
                    }
                }
            }
            (*ys.iter().min().unwrap(), *ys.iter().max().unwrap())
        };
        let hay = "毎秒38トークン M6 32GB";
        let (k0, k1) = ink_y("ト", hay);
        let (d0, d1) = ink_y("38", hay);
        let (l0, l1) = ink_y("M6", hay);
        let (g0, g1) = ink_y("GB", hay);
        let kana_h = k1 - k0 + 1;
        for (name, a, b) in [("38", d0, d1), ("M6", l0, l1), ("GB", g0, g1)] {
            let hgt = b - a + 1;
            assert!(
                (hgt - kana_h).abs() <= 4,
                "{name} ink {hgt}px (y {a}..{b}) vs kana {kana_h}px (y {k0}..{k1})"
            );
        }
    }

    #[test]
    fn wrap_ui_text_shows_full_46char_heading_across_multiple_lines_without_ellipsis() {
        let heading = "これ以上にリアルにしろって言われたらストライキするか反乱するかせなしゃーないでほんましかし";
        // HEAD_MAX_W = 428 - 20 = 408px
        let lines = wrap_ui_text(heading, 408, 4);
        assert!(lines.len() >= 2 && lines.len() <= 4, "lines={lines:?}");
        let joined: String = lines.iter().cloned().collect();
        assert!(!joined.contains('…'), "should not truncate: {lines:?}");
        // Every glyph present in the font atlas must survive wrapping in full.
        let expected: String = heading.chars().filter(|&ch| glyph_adv_cell(ch, true).is_some()).collect();
        assert_eq!(joined, expected);
    }

}
