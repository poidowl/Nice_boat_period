// Standard-library-only FS01 path search. One frame = 10 ms.
use std::collections::HashMap;
const F: usize = 132;
const PENALTY: f64 = 0.065;
#[derive(Clone, PartialEq)]
struct Span {
    key: String,
    onset: usize,
    a: usize,
    b: usize,
    l: String,
    r: String,
    h: f64,
    s: bool,
    e: bool,
}
struct Unit {
    m: Span,
    src: usize,
    data: Vec<u8>,
}
type Bank = HashMap<String, Vec<Unit>>;
fn rank(u: &Unit, t: &Span) -> f64 {
    let m = &u.m;
    // Nearest-frame retiming can skip consonant attacks. Prefer a closer
    // duration when the query has a consonant. Keep vowel scoring intact.
    let duration = if t.key.starts_with("_/") { 0.32 } else { 0.8 };
    3. * ((m.l != t.l) as u8 + (m.r != t.r) as u8) as f64
        + (m.b - m.a).abs_diff(t.b - t.a) as f64 * duration
        + 10. * (m.h - t.h).abs()
        + 1.2 * (m.s != t.s) as u8 as f64
        + 1.6 * (m.e != t.e) as u8 as f64
}
fn adjacent(u: &Unit, v: &Unit) -> bool {
    u.src == v.src && u.m.b == v.m.a
}
fn shape(frame: &[u8]) -> [f64; 16] {
    let mut bins = [0.; 16];
    for j in 0..60 {
        let (hz, q) = if j < 24 {
            let p = j * 4;
            (
                u16::from_le_bytes([frame[p], frame[p + 1]]) as f64 * 0.25,
                frame[p + 2],
            )
        } else {
            (
                400. * 30f64.powf((j as f64 - 23.5) / 36.) - 200.,
                frame[96 + j - 24],
            )
        };
        if q != 0 {
            bins[((4. * (1. + hz / 500.).log2()) as usize).min(15)] +=
                10f64.powf((q as f64 - 210.) / 20.);
        }
    }
    let sum = bins.iter().sum::<f64>().max(1e-15);
    bins.map(|v| (v / sum).sqrt())
}
fn jump(a: &[f64; 16], b: &[f64; 16]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
        / 2f64.sqrt()
}
fn frame(u: &Unit, j: usize, n: usize) -> &[u8] {
    let k = (((j as f64 + 0.5) * (u.m.b - u.m.a) as f64 / n as f64) as usize)
        .min(u.m.b - u.m.a - 1)
        * F;
    &u.data[k..k + F]
}
// A copied analysis window would replay the same burst every 10 ms.
// Advance high partials only on extra copies, relative to the original.
fn write_unit(rows: &mut [u8], u: &Unit, t: &Span) {
    let n = t.b - t.a;
    // J49: keep the query onset intact on a single extra 10 ms hop.
    // Only the suffix uses nearest-frame retiming. No change to joins.
    let m = u.m.b - u.m.a;
    let cut = t.onset;
    let source = |j: usize| {
        if n == m + 1 && cut > 0 && cut < m && !t.key.starts_with("_/") {
            let k = if j < cut { j } else {
                cut + (2 * (j - cut) + 1) * (m - cut) / (2 * (n - cut))
            };
            &u.data[k * F..(k + 1) * F]
        } else {
            frame(u, j, n)
        }
    };
    let mut copies = 0usize;
    for j in 0..n {
        let src = source(j);
        let at = (t.a + j) * F;
        let dst = &mut rows[at..at + F];
        dst.copy_from_slice(src);
        if j == 0 || t.key.starts_with("_/") || !std::ptr::eq(src, source(j - 1)) {
            copies = 0;
            continue;
        }
        copies += 1;
        for peak in dst[..96].chunks_exact_mut(4) {
            let q = u16::from_le_bytes([peak[0], peak[1]]) as usize;
            if q >= 3000 * 4 && peak[2] != 0 {
                // Quarter Hz, 10 ms hop, 256 phase steps per cycle.
                let step = ((q % 400) * copies * 256 + 200) / 400;
                peak[3] = peak[3].wrapping_add(step as u8);
            }
        }
    }
}

fn best(v: &[f64]) -> usize {
    (0..v.len()).min_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap()
}
// Keep the requested log-pitch contour across cuts, including the exit
// from a vowel into a voiced consonant. Zero pitch means no target.
fn contour(left: &Unit, right: &Unit, a: &Span, b: &Span) -> f64 {
    if adjacent(left, right) || [left.m.h, right.m.h, a.h, b.h].iter().any(|&h| h <= 0.) {
        return 0.;
    }
    // Consonants can interrupt voicing. Allow more pitch variation there.
    let error = ((right.m.h - left.m.h) - (b.h - a.h)).abs();
    if a.key.starts_with("_/") || b.key.starts_with("_/") {
        25. * error
    } else {
        // Dead band in natural log Hz (about 1.7 semitones).
        12. * (error - 0.10).max(0.)
    }
}

fn path<'a>(options: &[Vec<&'a Unit>], spans: &[&Span], joins: bool) -> Vec<&'a Unit> {
    let mut history = vec![];
    let mut costs = vec![];
    let mut ends = vec![];
    for (i, pool) in options.iter().enumerate() {
        let t = spans[i];
        let n = t.b - t.a;
        let mut back = vec![];
        let mut next = vec![];
        for (k, &u) in pool.iter().enumerate() {
            let mut min = f64::INFINITY;
            let mut idx = 0;
            if i > 0 {
                let start = if joins {
                    shape(frame(u, 0, n))
                } else {
                    [0.; 16]
                };
                for (j, &old) in costs.iter().enumerate() {
                    let prev = options[i - 1][j];
                    let edge = if joins {
                        jump(&ends[j], &start)
                    } else if adjacent(prev, u) {
                        0.
                    } else {
                        5. + contour(prev, u, spans[i - 1], t)
                    };
                    let cost = old + edge;
                    if cost < min {
                        min = cost;
                        idx = j;
                    }
                }
            } else {
                min = 0.;
            }
            next.push(
                min + if !joins {
                    rank(u, t)
                } else if k == 0 {
                    0.
                } else {
                    PENALTY
                },
            );
            back.push(idx);
        }
        if joins {
            ends = pool.iter().map(|u| shape(frame(u, n - 1, n))).collect();
        }
        costs = next;
        history.push(back);
    }
    let mut k = best(&costs);
    let mut out = vec![];
    for i in (0..options.len()).rev() {
        out.push(options[i][k]);
        k = history[i][k];
    }
    out.reverse();
    out
}
// Memoize only the two searches on the immutable base bank. Supplement
// selection, frame writing and playback still run on every request.
#[derive(Clone)]
struct Answer {
    key: Vec<Span>,
    orig: Vec<&'static Unit>,
    chosen: Vec<&'static Unit>,
}
#[derive(Default)]
struct Notebook {
    recent: std::collections::VecDeque<Answer>,
    hits: usize,
    searches: usize,
}
impl Notebook {
    fn recall(&mut self, key: &[Span]) -> Option<Answer> {
        let Some(i) = self.recent.iter().position(|a| a.key == key) else {
            self.searches += 1;
            return None;
        };
        let a = self.recent.remove(i)?;
        self.hits += 1;
        self.recent.push_front(a.clone());
        Some(a)
    }
    fn remember(&mut self, a: Answer) {
        if self.recent.len() >= 128 {
            self.recent.pop_back();
        }
        self.recent.push_front(a);
    }
}
static MEMORY: std::sync::LazyLock<std::sync::Mutex<Notebook>> =
    std::sync::LazyLock::new(Default::default);
fn relative(spans: &[&Span]) -> Vec<Span> {
    spans
        .iter()
        .map(|s| {
            let mut m = (**s).clone();
            m.a -= spans[0].a;
            m.b -= spans[0].a;
            m
        })
        .collect()
}
fn solve(bank: &'static Bank, spans: &[&Span]) -> (Vec<&'static Unit>, Vec<&'static Unit>) {
    let key = (spans.len() <= 64).then(|| relative(spans));
    if let Some(a) = key.as_ref().and_then(|k| MEMORY.lock().ok()?.recall(k)) {
        return (a.orig, a.chosen);
    }
    let initial: Vec<_> = spans
        .iter()
        .map(|m| {
            let mut pool: Vec<_> = bank[&m.key].iter().collect();
            pool.sort_by(|a, b| rank(a, m).total_cmp(&rank(b, m)));
            pool.truncate(24);
            pool
        })
        .collect();
    let orig = path(&initial, spans, false);
    let pools: Vec<_> = orig
        .iter()
        .enumerate()
        .map(|(j, &u)| {
            let mut pool = vec![u];
            let m = spans[j];
            if spans.len() > 1
                && !(j > 0 && adjacent(orig[j - 1], u)
                    || j + 1 < orig.len() && adjacent(u, orig[j + 1]))
            {
                let mut near: Vec<_> = bank[&m.key]
                    .iter()
                    .filter(|v| {
                        !std::ptr::eq(*v, u)
                            && v.m.l == u.m.l
                            && v.m.r == u.m.r
                            && (v.m.h - u.m.h).abs() < 0.06
                            && rank(v, m) <= rank(u, m) + 0.65
                    })
                    .collect();
                near.sort_by(|a, b| rank(a, m).total_cmp(&rank(b, m)));
                pool.extend(near.into_iter().take(5));
            }
            pool
        })
        .collect();
    let chosen = path(&pools, spans, true);

    if let Some(key) = key {
        if let Ok(mut m) = MEMORY.lock() {
            m.remember(Answer {
                key,
                orig: orig.clone(),
                chosen: chosen.clone(),
            });
        }
    }
    (orig, chosen)
}
// Record both FS01 fields independently. A spectral peak is not a
// voicing decision. Do not retain the frame, its position or the reading.
#[derive(Default)]
struct Frication {
    // sh/i, h/i. Columns are neither, atoms alone, residual alone, both.
    counts: [[u64; 4]; 2],
}
impl Frication {
    fn observe(&mut self, line: &[Span], rows: &[u8]) {
        for m in line {
            let class = match m.key.as_str() {
                "sh/i" | "sh/I" => 0,
                "h/i" | "h/I" => 1,
                _ => continue,
            };
            if m.b > rows.len() / F || m.a >= m.b || m.onset == 0 {
                continue;
            }
            let end = m.a + m.onset.min(m.b - m.a);
            for frame in rows[m.a * F..end * F].chunks_exact(F) {
                let atoms = frame[..96].chunks_exact(4)
                    .any(|a| a[2] != 0 && (a[0] != 0 || a[1] != 0));
                let residual = frame[96..].iter().any(|&b| b != 0);
                self.counts[class][usize::from(atoms) + 2 * usize::from(residual)] += 1;
            }
        }
    }
}

// Keep only aggregate final-score joins by onset class. No lines, timestamps,
// FS01 or PCM in the report. A large jump can also be a legitimate release.
fn observe(dir: &std::path::Path, line: &[Span], data: &[u8], supplements: usize) {
    const CLASSES: [&str; 11] = ["k", "s", "t", "h", "p", "sh", "ch", "ts", "f", "_", "other"];
    #[derive(Default)]
    struct Report {
        calls: u64,
        clauses: u64,
        bins: [[u64; 3]; 11],
        frication: Frication,
    }
    static LOG: std::sync::LazyLock<std::sync::Mutex<Report>> =
        std::sync::LazyLock::new(Default::default);
    let Ok(mut log) = LOG.lock() else { return };
    log.calls += 1;
    log.clauses += supplements as u64;
    let rows = &data[16..];
    log.frication.observe(line, rows);
    for pair in line.windows(2) {
        let t = &pair[1];
        if pair[0].b != t.a || t.a == 0 || t.b > rows.len() / F {
            continue;
        }
        let pos = t.a * F;
        let d = jump(&shape(&rows[pos - F..pos]), &shape(&rows[pos..pos + F]));
        let c = t.key.split('/').next().unwrap_or("");
        let bin = &mut log.bins[CLASSES
            .iter()
            .position(|&s| s == c)
            .unwrap_or(CLASSES.len() - 1)];
        bin[0] += 1;
        bin[1] += (d * 1000.).round() as u64;
        bin[2] += (d >= 0.65) as u64;
    }
    if log.calls > 2 && log.calls % 16 != 0 {
        return;
    }
    let Ok(mem) = MEMORY.lock() else { return };
    let mut report = format!(
        "renders {} reuse {} searches {} clauses {}\nonset joins sum_distance_x1000 ge650\n",
        log.calls, mem.hits, mem.searches, log.clauses
    );
    drop(mem);
    for (name, b) in CLASSES.iter().zip(log.bins) {
        report.push_str(&format!("{} {} {} {}\n", name, b[0], b[1], b[2]));
    }
    let mut fields = String::from("onset silent atoms_only residual_only both\n");
    for (name, c) in ["sh/i", "h/i"].iter().zip(log.frication.counts) {
        fields.push_str(&format!("{name} {} {} {} {}\n", c[0], c[1], c[2], c[3]));
    }
    let temp = dir.join(format!("onset-fields.{}.tmp", std::process::id()));
    if std::fs::write(&temp, fields).is_ok() {
        let _ = std::fs::rename(temp, dir.join("onset-fields.txt"));
    }
    let temp = dir.join(format!("join-study.{}.tmp", std::process::id()));
    if std::fs::write(&temp, report).is_ok() {
        let _ = std::fs::rename(temp, dir.join("join-study.txt"));
    }
}
fn resolve(bank: &'static Bank, line: &[Span], packet: &mut [u8]) -> [usize; 4] {
    let rows = &mut packet[16..];
    assert_eq!(rows.len() % F, 0);
    let valid: Vec<_> = line
        .iter()
        .filter(|m| m.b > m.a && m.b <= rows.len() / F && bank.contains_key(&m.key))
        .collect();
    let mut before = 0.;
    let mut after = 0.;
    let mut changes = 0;
    let mut count = 0;
    for spans in valid.chunk_by(|a, b| a.b == b.a) {
        let (orig, chosen) = solve(bank, spans);
        for (i, &u) in chosen.iter().enumerate() {
            let t = spans[i];
            let n = t.b - t.a;
            if i > 0 {
                let p = spans[i - 1];
                let len = p.b - p.a;
                before += jump(
                    &shape(frame(orig[i - 1], len - 1, len)),
                    &shape(frame(orig[i], 0, n)),
                );
                after += jump(
                    &shape(frame(chosen[i - 1], len - 1, len)),
                    &shape(frame(u, 0, n)),
                );
                count += 1;
            }
            changes += (!std::ptr::eq(u, orig[i])) as usize;
            write_unit(rows, u, t);
        }
    }
    debug_assert!(after <= before + 1e-7);
    let scaled = |x: f64| (1000. * x / count.max(1) as f64).round_ties_even() as usize;
    [scaled(before), scaled(after), count, changes]
}

use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    sync::OnceLock,
};
const BRIDGE: &str = concat!(include_str!("genesis.cjs"), "\n", include_str!("sparkless_v2.cjs"));
fn node(mode: &str, text: &str) -> Option<std::process::Child> {
    [
        "node",
        "/opt/homebrew/bin/node",
        "/usr/local/bin/node",
        "/usr/bin/node",
    ]
    .iter()
    .find_map(|exe| {
        Command::new(exe)
            .args(["-e", BRIDGE, "--", mode, text])
            .env_remove("NODE_OPTIONS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}
fn span(s: &str) -> Option<Span> {
    let mut v = s.split_whitespace();
    let m = Span {
        key: v.next()?.into(),
        a: v.next()?.parse().ok()?,
        b: v.next()?.parse().ok()?,
        l: v.next()?.into(),
        r: v.next()?.into(),
        h: v.next()?.parse().ok()?,
        s: v.next()? == "1",
        e: v.next()? == "1",
        onset: v.next().unwrap_or("0").parse().ok()?,
    };
    (m.h.is_finite() && m.b > m.a && m.b < 1_000_000 && v.next().is_none()).then_some(m)
}
// A supplementary take must cover the entire pause-delimited clause.
// No individual unit from it can leak into a different clause.
fn apply_clauses(extra: &Bank, line: &[Span], data: &mut [u8]) -> usize {
    let rows = &mut data[16..];
    let mut hits = 0;
    for clause in line.chunk_by(|a, b| a.b == b.a) {
        if clause.len() < 3 || clause.iter().any(|t| t.b > rows.len() / F) {
            continue;
        }
        let Some(starts) = extra.get(&clause[0].key) else {
            continue;
        };
        let mut best = f64::INFINITY;
        let mut chosen = Vec::new();
        for first in starts {
            if first.m.l != "pau" {
                continue;
            }
            let mut pos = first.m.a;
            let mut cost = 0.;
            let mut run = Vec::new();
            for t in clause {
                let Some(u) = extra
                    .get(&t.key)
                    .and_then(|v| v.iter().find(|x| x.src == first.src && x.m.a == pos))
                else {
                    break;
                };
                let m = &u.m;
                if (m.s, m.e) != (t.s, t.e)
                    || m.l != t.l
                    || m.r != t.r
                    || (m.h - t.h).abs() > 0.18
                    || (m.b - m.a).abs_diff(t.b - t.a) > 3
                {
                    break;
                }
                cost += rank(u, t);
                pos = m.b;
                run.push(u);
            }
            if run.len() == clause.len() && run.last().unwrap().m.r == "pau" && cost < best {
                best = cost;
                chosen = run;
            }
        }
        if chosen.is_empty() {
            continue;
        }
        hits += 1;
        for (u, t) in chosen.iter().zip(clause) {
            write_unit(rows, u, t);
        }
    }
    hits
}
fn load(mode: &str) -> Option<Bank> {
    let mut child = node(mode, "")?;
    let mut read = || -> Option<Bank> {
        let mut bank = Bank::new();
        for row in BufReader::new(child.stdout.take()?).lines() {
            let row = row.ok()?;
            let (src, rest) = row.split_once(' ')?;
            let (meta, hex) = rest.split_once('|')?;
            let m = span(meta)?;
            if !hex.is_ascii() || hex.len() != (m.b - m.a) * F * 2 {
                return None;
            }
            let data = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            bank.entry(m.key.clone()).or_default().push(Unit {
                src: src.parse().ok()?,
                m,
                data,
            });
        }
        (!bank.is_empty()).then_some(bank)
    };
    let result = read();
    if !child.wait().ok()?.success() {
        return None;
    }
    result
}
fn word(r: &mut impl Read) -> Option<usize> {
    let mut b = [0; 4];
    r.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b) as usize)
}
// A missing supplement is not a permanent decision. Check once per utterance.
// The offline writer publishes complete files atomically. A failed load only
// disables that file version, so the base voice stays available.
fn clause_bank(path: &std::path::Path) -> Option<std::sync::Arc<Bank>> {
    use std::sync::{Arc, Mutex};
    struct Cached {
        stamp: (std::time::SystemTime, u64),
        bank: Option<Arc<Bank>>,
    }
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
    let meta = path.metadata().ok()?;
    if !meta.is_file() || !(1..=32 * 1024 * 1024).contains(&meta.len()) {
        return None;
    }
    let stamp = (meta.modified().ok()?, meta.len());
    let mut cache = CACHE.lock().ok()?;
    if let Some(old) = cache.as_ref() {
        if stamp == old.stamp {
            return old.bank.clone();
        }
    }
    let bank = load("clauses").map(Arc::new);
    *cache = Some(Cached {
        stamp,
        bank: bank.clone(),
    });
    bank
}

pub(super) fn bank_dir() -> Option<std::path::PathBuf> {
    if std::env::var("NUKUMI_GENESIS").as_deref() == Ok("0") {
        return None;
    }
    let dir =
        std::path::PathBuf::from(std::env::var_os("HOME")?).join(".local/share/nukumi-genesis");
    // Kokoro and MAXI share readiness markers. Only MAXI reads this bank.
    if !dir.join("current/units.json").is_file()
        || !dir.join("current/credit.txt").is_file()
        || !dir.join("current/join.ready").exists()
        || ["off", "join.off", "path.off"]
            .iter()
            .any(|x| dir.join(x).exists())
    {
        return None;
    }
    Some(dir)
}

pub(super) fn render(dir: &std::path::Path, text: &str, count: usize) -> Option<(Vec<u8>, [usize; 4], usize)> {
    if count == 0 { return None; }
    static BANK: OnceLock<Bank> = OnceLock::new();
    if BANK.get().is_none() {
        let _ = BANK.set(load("bank")?);
    }
    let bank = BANK.get()?;
    let extra = clause_bank(&dir.join("current/clauses.json"));
    let mut child = node("speak", text)?;
    let result = (|| {
        let mut reader = child.stdout.take()?;
        let n = word(&mut reader)?;
        if !(17..=16_777_216).contains(&n) {
            return None;
        }
        let mut body = vec![0; n];
        reader.read_exact(&mut body).ok()?;
        let i = body.iter().position(|&b| b == 0)?;
        let line = std::str::from_utf8(&body[..i])
            .ok()?
            .lines()
            .map(span)
            .collect::<Option<Vec<_>>>()?;
        let data = &mut body[i + 1..];
        if line.len() != count
            || data.get(..4)? != b"FS01"
            || data.len() != 16 + word(&mut data.get(12..)?)? * F
            || !line
                .iter()
                .any(|t| bank.contains_key(&t.key) && t.b <= (data.len() - 16) / F)
        {
            return None;
        }
        let mut stats = resolve(bank, &line, data);
        let hits = extra
            .as_deref()
            .map_or(0, |b| apply_clauses(b, &line, data));
        if hits > 0 {
            // The base-only join diagnostic no longer describes the emitted score.
            stats = [0; 4];
        }
        child.stdin.take()?.write_all(data).ok()?;
        let mut audio = vec![];
        reader.take(64 * 1024 * 1024).read_to_end(&mut audio).ok()?;
        if audio.len() < 4 + 8 * count + 960
            || audio.len() >= 64 * 1024 * 1024
            || word(&mut audio.as_slice())? != count * 2
            || (audio.len() - 4 - 8 * count) % 960 != 0
        {
            return None;
        }
        observe(&dir, &line, data, hits);
        Some((audio, stats, hits))
    })();
    if result.is_none() {
        let _ = child.kill();
    }
    if !child.wait().ok()?.success() {
        return None;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onset_fields_are_independent_and_do_not_count_the_vowel() {
        let line = [
            span("sh/i 0 3 pau h 5 1 0 2").unwrap(),
            span("h/I 3 6 i k 0 0 0 2").unwrap(),
            span("h/a 6 7 i pau 5 0 1 1").unwrap(),
        ];
        let mut data = [0u8; 7 * F];
        data[96] = 4;
        data[F + 92] = 3;
        data[F + 94] = 1;
        data[2 * F..3 * F].fill(1);
        data[4 * F..5 * F].fill(1);
        let mut counts = Frication::default();
        counts.observe(&line, &data);
        assert_eq!(counts.counts, [[0, 1, 1, 0], [1, 0, 0, 1]]);
    }

    #[test]
    fn reuse_tracks_context_pitch_and_duration_but_not_absolute_position() {
        let a = span("k/u 1 7 pau r 5 1 0").unwrap();
        let mut b = span("k/u 51 57 pau r 5 1 0").unwrap();
        let mut m = Notebook::default();
        m.remember(Answer {
            key: relative(&[&a]),
            orig: vec![],
            chosen: vec![],
        });
        assert!(m.recall(&relative(&[&b])).is_some());
        b.h += 0.01;
        assert!(m.recall(&relative(&[&b])).is_none());
        b.h = a.h;
        b.b += 1;
        assert!(m.recall(&relative(&[&b])).is_none());
        b.b -= 1;
        b.r = "s".into();
        assert!(m.recall(&relative(&[&b])).is_none());
        for i in 1..=130 {
            b.b = b.a + i;
            m.remember(Answer {
                key: relative(&[&b]),
                orig: vec![],
                chosen: vec![],
            });
        }
        assert_eq!(m.recent.len(), 128);
        assert!(m.recall(&relative(&[&a])).is_none());
    }

    #[test]
    fn one_hop_extends_suffix_without_repeating_attack() {
        let u = Unit { m: span("k/a 0 6 pau pau 5 1 1").unwrap(), src: 0,
            data: (0..6).flat_map(|i| vec![i; F]).collect() };
        let mut t = span("k/a 0 7 pau pau 5 1 1 4").unwrap();
        for n in 1..=10 {
            t.b = n;
            let mut rows = vec![0; F * n];
            write_unit(&mut rows, &u, &t);
            if n == 7 {
                assert_eq!(rows.chunks_exact(F).map(|x|x[0]).collect::<Vec<_>>(), [0,1,2,3,4,5,5]);
            } else {
                for j in 0..n { assert_eq!(&rows[j*F..(j+1)*F], frame(&u,j,n)); }
            }
        }
    }

    #[test]
    fn only_extra_consonant_frames_advance_high_phase() {
        let mut m = span("s/a 0 1 pau pau 5 1 1").unwrap();
        let mut data = vec![17; F];
        // 3025 Hz advances a quarter cycle per hop. 2025 Hz stays untouched.
        data[..8].copy_from_slice(&[68, 47, 100, 240, 164, 31, 100, 240]);
        let u = Unit {
            m: m.clone(),
            src: 0,
            data,
        };
        m.b = 3;
        let mut rows = vec![0; F * 3];
        write_unit(&mut rows, &u, &m);
        let mut want = u.data.repeat(3);
        want[F + 3] = 48;
        want[2 * F + 3] = 112;
        assert_eq!(rows, want);
        m.key = "_/a".into();
        write_unit(&mut rows, &u, &m);
        assert_eq!(rows, u.data.repeat(3));
    }

    #[test]
    fn vowel_choice_accounts_for_the_next_voiced_consonant() {
        let a = span("k/a 0 8 pau i 5.7 1 0").unwrap();
        let b = span("_/i 8 15 a d 5.8 0 0").unwrap();
        let c = span("d/a 15 26 i pau 5.7 0 1").unwrap();
        let unit = |m: &Span, src, h| Unit {
            m: Span { h, ..m.clone() },
            src,
            data: vec![],
        };
        let ka = unit(&a, 1, 5.95);
        let i = unit(&b, 2, 6.05);
        let flat = unit(&c, 3, 5.7);
        let aligned = unit(&c, 4, 5.95);
        let picks = path(
            &[vec![&ka], vec![&i], vec![&flat, &aligned]],
            &[&a, &b, &c],
            false,
        );
        assert_eq!(picks[2].src, 4);
        assert!(contour(&i, &flat, &b, &c) > 0.);
        assert_eq!(contour(&i, &unit(&c, 2, 5.7), &b, &c), 0.);
        assert_eq!(contour(&i, &unit(&c, 3, 0.), &b, &c), 0.);
        assert!(contour(&ka, &flat, &a, &c) > 0.);
        // Preserve an intentional rise rather than favoring a flat pitch.
        let rise = Span {
            h: 6.05,
            ..c.clone()
        };
        assert!(
            contour(&i, &unit(&c, 3, 6.30), &b, &rise) < contour(&i, &unit(&c, 4, 6.05), &b, &rise)
        );
    }

    #[test]
    fn follow_pitch_between_two_consonant_initial_moras() {
        let a = span("k/a 0 8 pau d 5.5 1 0").unwrap();
        let b = span("d/a 8 16 a pau 5.7 0 1").unwrap();
        let unit = |m: &Span, src, h| Unit {
            m: Span { h, ..m.clone() },
            src,
            data: vec![],
        };
        let left = unit(&a, 1, 5.65);
        let falling = unit(&b, 2, 5.6);
        let rising = unit(&b, 3, 5.8);
        let chosen = path(&[vec![&left], vec![&falling, &rising]], &[&a, &b], false);
        assert_eq!(chosen[1].src, 3);
        assert_eq!(contour(&left, &unit(&b, 1, 5.7), &a, &b), 0.);
        assert_eq!(contour(&left, &unit(&b, 2, 0.), &a, &b), 0.);
    }

    #[test]
    fn prefer_less_retiming_for_consonants() {
        for (key, expected) in [("k/a", 0.8), ("_/a", 0.32)] {
            let target = span(&format!("{key} 10 20 i u 5 1 0")).unwrap();
            let mut unit = Unit {
                m: target.clone(),
                src: 0,
                data: vec![],
            };
            assert_eq!(rank(&unit, &target), 0.);
            for end in [19, 21] {
                unit.m.b = end;
                assert_eq!(rank(&unit, &target), expected);
            }
        }
    }

    #[test]
    fn reject_invalid_spans() {
        assert!(span("k/a 10 11 i u 5 1 0").is_some());
        for row in [
            "k/a 11 10 i u 5 1 0",
            "k/a 10 10 i u 5 1 0",
            "k/a 10 11 i u NaN 1 0",
        ] {
            assert!(span(row).is_none());
        }
    }
}

#[cfg(test)]
mod clause_tests {
    use super::*;
    #[test]
    fn only_complete_matching_clause_is_replaced() {
        let mut bank = Bank::new();
        let mut line = Vec::new();
        for (i, key) in ["k/a", "s/u", "t/o"].iter().enumerate() {
            let m = span(&format!("{key} {} {} pau pau 5 1 1", i, i + 1)).unwrap();
            line.push(m.clone());
            bank.entry(key.to_string()).or_default().push(Unit {
                src: 0,
                m,
                data: vec![9; F],
            });
        }
        let mut packet = vec![0; 16 + 7 * F];
        let mut suffix = line.clone();
        for m in &mut suffix {
            m.a += 4;
            m.b += 4;
        }
        suffix[1].h += 1.;
        line.extend(suffix);
        assert_eq!(apply_clauses(&bank, &line, &mut packet), 1);
        assert_eq!(packet[16..16 + 3 * F], vec![9; 3 * F]);
        assert_eq!(packet[16 + 3 * F..], vec![0; 4 * F]);
        bank.get_mut("s/u").unwrap()[0].src = 1;
        assert_eq!(apply_clauses(&bank, &line, &mut packet), 0);
    }
}
