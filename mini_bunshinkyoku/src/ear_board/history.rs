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
            let mut recent = std::collections::VecDeque::with_capacity(100);
            for (board, sid, ms) in rx {
                // Late recognizers must not hold the mixer's FIFO. This deadline is
                // measured from original submission, never restarted for a queued log.
                while !board.ready(std::time::Instant::now()) {
                    thread::sleep(std::time::Duration::from_millis(20));
                }
                let (mut line, sample) = measure(&board, &sid, ms);
                if recent.len() == 100 { recent.pop_front(); }
                recent.push_back(sample);
                line.push_str(&rolling(&recent, board.route));
                line.push_str("}\n");
                if let Err(e) = append(&path, &line) {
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

#[derive(Default)]
struct Sample {
    route: &'static str,
    scored: bool,
    empty: bool,
    pending: bool,
    drops: usize,
    holds: usize,
    substitutions: usize,
}

// Last 100 logged, aired MC boards in this process. Count only the current
// route for recognition statistics. Never pool fallback voices into Genesis.
fn rolling(window: &std::collections::VecDeque<Sample>, route: &str) -> String {
    let mut total = Sample::default();
    let mut same = 0;
    let mut scored = 0;
    let mut pending = 0;
    let mut empty = 0;
    for r in window.iter().filter(|x| x.route == route) {
        same += 1;
        scored += usize::from(r.scored);
        pending += usize::from(r.pending);
        empty += usize::from(r.empty);
        total.drops += r.drops;
        total.holds += r.holds;
        total.substitutions += r.substitutions;
    }
    format!(r#","recent":{{"aired":{},"same_route":{same},"scored":{scored},"pending_at_start":{pending},"all_empty":{empty},"drops":{},"long_marks":{},"same_substitution":{}}}"#,
        window.len(), total.drops, total.holds, total.substitutions)
}

#[cfg(test)]
fn snapshot(board: &Board, sid: &str, ms: u64) -> String {
    let (mut line, _) = measure(board, sid, ms);
    line.push_str("}\n");
    line
}

fn measure(board: &Board, sid: &str, ms: u64) -> (String, Sample) {
    let mut sample = Sample {
        route: board.route,
        pending: board.began_pending.get().copied().unwrap_or(false),
        ..Default::default()
    };
    let mut out = format!(
        r#"{{"scene_id":"{}","aired_ts_ms":{},"build":"{}","expected_kana":"{}""#,
        json_escape(sid), ms, json_escape(option_env!("BUILD_STAMP_SHA").unwrap_or("")),
        board.text.iter().collect::<String>()
    );
    out.push_str(&format!(r#","voice_route":"{}""#, json_escape(board.route)));
    out.push_str(&format!(r#","pending_at_start":{},"kana_start_ms":{:?}"#, sample.pending, board.times));
    // Zero-based reference kana positions. Match the orange holes on the board.
    // A missing recognizer is not a dropped syllable. Never mix retries or scenes.
    let mut complete = true;
    let mut undetected = 0;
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
        if status == "聞き取れず" { undetected += 1; }
        complete &= heard != "null";
        let detail = board.diagnostic[i].get().map(String::as_str).unwrap_or("");
        out.push_str(&format!(
            r#","{name}":{{"status":"{}","detail":"{}","heard_kana":{heard}}}"#,
            json_escape(status), json_escape(detail)
        ));
    }
    sample.scored = undetected == 3 || complete;
    if undetected == 3 {
        sample.empty = true;
        out.push_str(r#","joint":{"all_empty":true,"drops":[],"long_marks":[],"same_substitution":[]}"#);
        eprintln!("[mc_ears] {sid} {} all three undetected", board.route);
    } else if complete {
        let mut drops = Vec::new();
        let mut holds = Vec::new();
        let mut substitutions = Vec::new();
        let rows = board.rows.each_ref().map(|r| r.get().unwrap().as_ref().unwrap());
        let empty = rows.iter().all(|row| row.iter().all(|c| c.hit.is_none() && c.extra.is_empty()));
        sample.empty = empty;
        if !empty {
            for (i, &expected) in board.text.iter().enumerate() {
                let hits = rows.map(|row| super::packed(row, i).collect::<String>());
                if hits.iter().all(String::is_empty) {
                    if expected == 'ー' { holds.push(i); } else { drops.push(i); }
                } else if expected != 'ー' && hits[0].chars().count() == 1
                    && !hits[0].contains(expected) && hits[0] == hits[1] && hits[1] == hits[2] {
                    substitutions.push(i);
                }
            }
        }
        out.push_str(&format!(
            r#","joint":{{"all_empty":{empty},"drops":{drops:?},"long_marks":{holds:?},"same_substitution":{substitutions:?}}}"#
        ));
        sample.drops = drops.len();
        sample.holds = holds.len();
        sample.substitutions = substitutions.len();
        eprintln!("[mc_ears] {sid} {} empty={empty} drops={drops:?} holds={holds:?} same_sub={substitutions:?}", board.route);
    } else {
        out.push_str(r#","joint":null"#);
    }
    (out, sample)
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
    assert!(rows[0].contains(r#""joint":null"#));
    assert!(rows[1].contains("時間切れ") && !rows[1].contains("E201"));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn joint_keeps_route_holds_drops_and_substitutions_separate() {
    use super::{prepare, align, kana};
    let b = prepare(Path::new("."), "あーいうえお", &[], 800, 24000).unwrap().with_route("Neon / DM02");
    for r in &b.rows {
        assert!(r.set(Ok(align(&b.text, &kana("あいえか")))).is_ok());
    }
    let row = snapshot(&b, "test", 0);
    assert!(row.contains(r#""voice_route":"Neon / DM02""#));
    assert!(row.contains(r#""drops":[3],"long_marks":[1],"same_substitution":[5]"#), "{row}");
}

#[test]
fn three_explicit_empty_results_are_not_an_outage() {
    let b = super::prepare(Path::new("."), "ぬくみ", &[], 300, 24000).unwrap();
    for r in &b.rows {
        assert!(r.set(Err("聞き取れず")).is_ok());
    }
    assert!(snapshot(&b, "empty", 0).contains(r#""all_empty":true,"drops":[]"#));
}

#[test]
fn late_rows_join_only_their_own_air_and_route() {
    use super::{prepare, align, kana};
    let dir = std::env::temp_dir().join(format!("late-ears-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = History::start(&dir).unwrap();
    let b = prepare(&dir, "ぬくみ", &[60,180,290], 440, 24000).unwrap().with_route("Genesis / Neon 8519dac");
    b.started.set(std::time::Instant::now()).unwrap();
    b.mark_air_start();
    h.aired(&b, "late", 101);
    std::thread::sleep(std::time::Duration::from_millis(50));
    for r in &b.rows { assert!(r.set(Ok(align(&b.text, &kana("ぬみ")))).is_ok()); }
    let old = prepare(&dir, "ぬくみ", &[], 300, 24000).unwrap().with_route("old");
    h.aired(&old,"other",102);
    h.finish();
    let data = std::fs::read_to_string(dir.join("mc_ears.jsonl")).unwrap();
    let mut rows = data.lines();
    let first = rows.next().unwrap();
    assert!(first.contains(r#""kana_start_ms":[60, 180, 290]"#));
    assert!(first.contains(r#""drops":[1]"#));
    assert!(first.contains(r#""scored":1,"pending_at_start":1,"all_empty":0,"drops":1"#));
    assert!(rows.next().unwrap().contains(r#""aired":2,"same_route":1,"scored":0"#));
    std::fs::remove_dir_all(dir).unwrap();
}
