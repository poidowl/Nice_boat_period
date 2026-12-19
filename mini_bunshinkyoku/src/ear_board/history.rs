//! One snapshot per actually aired MC board, never from decoder callbacks.
use super::{Board, Arc, Path, SyncSender, sync_channel};
use crate::manzai::json_escape;
use std::{io::Write, fs::OpenOptions, thread};

type Entry = (Arc<Board>, String, u64);

pub struct History {
    tx: SyncSender<Entry>,
    worker: thread::JoinHandle<()>,
}

impl History {
    pub fn start(work: &Path) -> Option<Self> {
        let path = work.join("mc_ears.jsonl");
        let (tx, rx) = sync_channel::<Entry>(32);
        let worker = thread::Builder::new().name("mc-ear-log".into()).spawn(move || {
            for (board, sid, ms) in rx {
                if let Err(e) = append(&path, &snapshot(&board, &sid, ms)) {
                    eprintln!("[mc_ears] {sid} log failed: {e}");
                }
            }
        }).map_err(|e| eprintln!("[mc_ears] logger unavailable: {e}")).ok()?;
        Some(Self { tx, worker })
    }

    pub fn aired(&self, board: &Arc<Board>, sid: &str, ms: u64) {
        if self.tx.try_send((board.clone(), sid.to_owned(), ms)).is_err() {
            eprintln!("[mc_ears] {sid} log dropped (full or disconnected)");
        }
    }

    pub fn finish(self) {
        drop(self.tx);
        let _ = self.worker.join();
    }
}

fn append(path: &Path, line: &str) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.create(true).append(true).open(path)
        .and_then(|mut file| file.write_all(line.as_bytes())).map_err(|e| e.to_string())?;
    crate::jsonl_io::cap_jsonl_keep_tail(path, 16 << 20, 8 << 20)?;
    Ok(())
}

fn snapshot(board: &Board, sid: &str, ms: u64) -> String {
    let mut out = format!(
        r#"{{"scene_id":"{}","aired_ts_ms":{},"build":"{}","expected_kana":"{}""#,
        json_escape(sid), ms, json_escape(option_env!("BUILD_STAMP_SHA").unwrap_or("")),
        board.text.iter().collect::<String>()
    );
    for (i, name) in ["speech", "dictation", "sfs"].iter().enumerate() {
        let (status, heard) = match board.rows[i].get() {
            Some(Ok(cells)) => {
                // Each leading gap precedes its hit. The final gap can contain insertions.
                let kana: String = cells.iter().flat_map(|c|
                    c.extra.iter().copied().chain(c.hit)
                ).collect();
                ("ok", format!(r#""{kana}""#))
            }
            Some(Err(e)) => (*e, "null".to_owned()),
            None => ("未確定", "null".to_owned()),
        };
        let detail = board.diagnostic[i].get().map(String::as_str).unwrap_or("");
        out.push_str(&format!(
            r#","{name}":{{"status":"{}","detail":"{}","heard_kana":{heard}}}"#,
            json_escape(status), json_escape(detail)
        ));
    }
    out.push_str("}\n");
    out
}

#[test]
fn air_history_retains_insertions_omissions_and_errors() {
    use super::{prepare, align, kana};
    let dir = std::env::temp_dir().join(format!("mc-ears-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let h = History::start(&dir).unwrap();
    let b = prepare(&dir, "ぬくみ", &[], 300, 24000).unwrap();
    for (i, s) in ["あぬくみよね", "ぬみ"].iter().enumerate() {
        assert!(b.rows[i].set(Ok(align(&b.text, &kana(s)))).is_ok());
    }
    assert!(b.rows[2].set(Err("認識エラー")).is_ok());
    b.diagnostic[2].set("E201".into()).unwrap();
    h.aired(&b, "sc_000001", 101);
    let late = prepare(&dir, "あ", &[], 100, 24000).unwrap();
    assert!(late.rows[0].set(Err("時間切れ")).is_ok());
    h.aired(&late, "sc_000002", 102);
    h.finish();
    let path = dir.join("mc_ears.jsonl");
    let log = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<_> = log.lines().collect();
    assert_eq!(rows.len(), 2);
    for s in ["sc_000001", "101", "ぬくみ", "あぬくみよね", "ぬみ", "E201", r#""heard_kana":null"#] {
        assert!(rows[0].contains(s));
    }
    assert!(rows[1].contains("時間切れ") && !rows[1].contains("E201"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
