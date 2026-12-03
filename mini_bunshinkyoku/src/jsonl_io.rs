//! Bounded JSONL tail-reader and non-disruptive atomic tail-preserving rotator.
//!
//! Ensures long-running 24/7 broadcasts never read multi-MB logs from byte 0 and never
//! grow `air_log.jsonl`, `yosou_kouzu.jsonl`, or `mimi_kansa.jsonl` without bound:
//! - `read_jsonl_tail_lines` seeks from EOF on raw bytes and aligns to the first `\n`
//!   before decoding UTF-8, guaranteeing clean multibyte Japanese line boundaries in `O(1)`.
//! - `cap_jsonl_keep_tail` snapshots the full file to `<path>.1` (single bounded backup)
//!   and atomically replaces `<path>` with its last `keep_bytes` of complete lines via `rename`,
//!   so concurrent readers never observe an empty log or a torn line.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

fn backup_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".1");
    PathBuf::from(os)
}

fn temp_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Read complete non-empty lines from at most the trailing `max_bytes` of `path`.
pub fn read_jsonl_tail_lines(path: &Path, max_bytes: u64) -> Vec<String> {
    if max_bytes == 0 {
        return Vec::new();
    }
    let Ok(mut f) = File::open(path) else {
        return Vec::new();
    };
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return Vec::new();
    };
    if len == 0 {
        return Vec::new();
    }

    let seeked = if len > max_bytes {
        let start = len.saturating_sub(max_bytes).saturating_sub(1);
        if f.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
        start > 0
    } else {
        false
    };

    let mut buf = Vec::with_capacity((len.min(max_bytes + 1)) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }

    let slice: &[u8] = if seeked {
        match buf.iter().position(|&b| b == b'\n') {
            Some(nl) => &buf[nl + 1..],
            None => return Vec::new(),
        }
    } else {
        &buf[..]
    };

    let text = String::from_utf8_lossy(slice);
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// Read trailing lines, falling back to `<path>.1` if `path` is missing or empty.
pub fn read_jsonl_tail_with_backup(path: &Path, max_bytes: u64) -> Vec<String> {
    let lines = read_jsonl_tail_lines(path, max_bytes);
    if !lines.is_empty() {
        return lines;
    }
    read_jsonl_tail_lines(&backup_path(path), max_bytes)
}

/// If `path` exceeds `max_bytes`, save a single `.1` backup and atomically compact `path`
/// down to at most its trailing `keep_bytes` of complete newline-terminated records.
/// Returns `Ok(true)` if compaction occurred, `Ok(false)` if under cap or absent.
pub fn cap_jsonl_keep_tail(path: &Path, max_bytes: u64, keep_bytes: u64) -> Result<bool, String> {
    let Ok(meta) = fs::metadata(path) else {
        return Ok(false);
    };
    let len = meta.len();
    if len <= max_bytes {
        return Ok(false);
    }

    let keep = keep_bytes.min(max_bytes).max(1024);
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let start = len.saturating_sub(keep).saturating_sub(1);
    if start > 0 {
        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    drop(f);

    let mut kept_slice: &[u8] = if start > 0 {
        match buf.iter().position(|&b| b == b'\n') {
            Some(nl) if nl + 1 < buf.len() => &buf[nl + 1..],
            // Single oversized line fallback: keep from first valid UTF-8 boundary or empty
            _ => &[],
        }
    } else {
        &buf[..]
    };
    // Drop any incomplete trailing fragment that doesn't end with '\n'
    if let Some(last_nl) = kept_slice.iter().rposition(|&b| b == b'\n') {
        kept_slice = &kept_slice[..=last_nl];
    } else {
        kept_slice = &[];
    }

    // 1. Preserve pre-compaction snapshot in `<path>.1` (bounded single generation)
    let bak = backup_path(path);
    let bak_tmp = temp_path(path, ".1.tmp");
    if fs::copy(path, &bak_tmp).is_ok() {
        let _ = fs::rename(&bak_tmp, &bak);
    } else {
        let _ = fs::remove_file(&bak_tmp);
    }

    // 2. Atomically swap compacted tail into `path`
    let cap_tmp = temp_path(path, ".cap.tmp");
    {
        let mut out = File::create(&cap_tmp).map_err(|e| e.to_string())?;
        out.write_all(kept_slice).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
    fs::rename(&cap_tmp, path).map_err(|e| {
        let _ = fs::remove_file(&cap_tmp);
        e.to_string()
    })?;

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_read_aligns_multibyte_utf8_and_cap_rotates_atomically() {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("jsonl_io_ut_{}_{}", std::process::id(), ts));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("yosou_kouzu.jsonl");

        // Build ~995 KB of realistic multibyte Japanese JSONL lines (simulating M1's >900KB file)
        let mut raw = String::with_capacity(1_100_000);
        for seq in 1..=5200u64 {
            raw.push_str(&format!(
                "{{\"kind\":\"grade\",\"target_scene_seq\":{},\"target_scene_id\":\"sc_{:06}\",\"verdict\":\"scored\",\"actual\":\"close\",\"pattern_desc\":\"3拍周期(ぬくみ→ロボ→寄り)\",\"speaker\":\"ロボアンカ\"}}\n",
                seq, seq
            ));
        }
        assert!(raw.len() > 920_000, "test payload should exceed 900KB: {}", raw.len());
        fs::write(&p, raw.as_bytes()).unwrap();

        // Tail read of 64 KB must align cleanly on UTF-8 boundaries and end at seq 5200
        let tail_before = read_jsonl_tail_lines(&p, 64 * 1024);
        assert!(!tail_before.is_empty());
        assert!(tail_before[0].starts_with("{\"kind\":\"grade\","));
        assert!(tail_before.last().unwrap().contains("\"sc_005200\""));

        // Compact at max 384 KB -> keep 192 KB
        let rotated = cap_jsonl_keep_tail(&p, 384 * 1024, 192 * 1024).unwrap();
        assert!(rotated);

        let new_len = fs::metadata(&p).unwrap().len();
        let bak_len = fs::metadata(backup_path(&p)).unwrap().len();
        assert!(
            (150 * 1024..=192 * 1024).contains(&new_len),
            "compacted size out of expected range: {}",
            new_len
        );
        assert!(bak_len > 920_000, "backup .1 should preserve full snapshot");

        // Every kept line must be valid complete JSONL and preserve latest scene_seq
        let tail_after = read_jsonl_tail_lines(&p, 256 * 1024);
        assert!(tail_after.len() > 500);
        assert!(tail_after[0].starts_with("{\"kind\":\"grade\","));
        assert!(tail_after.last().unwrap().contains("\"sc_005200\""));

        // Second call right below cap is a no-op
        assert!(!cap_jsonl_keep_tail(&p, 384 * 1024, 192 * 1024).unwrap());

        let _ = fs::remove_dir_all(&dir);
    }
}
