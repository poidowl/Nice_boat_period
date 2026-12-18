//! MC-only comparison. Each queued utterance owns its own replies. Never wait in the mixer.
use crate::{fuse, nukumi_outfit::draw_ui_text_cjk};
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{sync_channel, SyncSender},
        Arc, OnceLock,
    },
};

#[cfg(target_os = "macos")]
mod native {
    use std::{
        fs,
        path::{Path, PathBuf},
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant, SystemTime},
    };
    include!("ear_helpers.rs");

    // Each model gets its own setup lock. No asset download on the audio path.
    static SETUP: [std::sync::Mutex<Option<(Instant, Result<(), &'static str>)>>; 2] =
        [const { std::sync::Mutex::new(None) }; 2];

    pub fn warm(dir: PathBuf, lane: usize) {
        let Ok(mut state) = SETUP[lane].try_lock() else {
            return;
        };
        if state.is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        let result = (|| {
            let bin = ensure_macos_speech_transcriber_helper(&dir).ok_or("ビルド失敗")?;
            let mut cmd = Command::new(bin);
            cmd.args(["/dev/null", ["--speech", "--dictation"][lane], "--prepare"]);
            let status =
                run_command_with_timeout(cmd, Duration::from_secs(90)).ok_or("準備時間切れ")?;
            match status
                .lines()
                .find_map(|l| l.strip_prefix("STATUS\t"))
                .and_then(|l| l.split('\t').next())
            {
                Some("ready") => Ok(()),
                Some("speech_transcriber:unsupported") => Err("非対応"),
                _ => Err("モデル準備失敗"),
            }
        })();
        let _ = fs::write(dir.join("setup.status"), result.err().unwrap_or("ready"));
        *state = Some((Instant::now(), result));
    }

    pub fn listen(
        dir: &Path,
        lane: usize,
        pcm: &[u8],
        detail: &std::sync::OnceLock<String>,
    ) -> Result<String, &'static str> {
        if lane == 2 {
            return hear(dir, lane, pcm, detail);
        }
        let state = *SETUP[lane].try_lock().map_err(|_| "モデル準備中")?;
        let answer = match state {
            Some((_, Ok(()))) => hear(dir, lane, pcm, detail),
            Some((_, Err(msg))) => Err(msg),
            None => Err("モデル準備中"),
        };
        if (state.is_none()
            || state.is_some_and(|(_, r)| r.is_err())
            || answer == Err("モデル準備中"))
            && state.is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(60))
        {
            super::start_setup(dir.to_owned(), lane);
        }
        answer
    }

    pub fn hear(
        dir: &Path,
        lane: usize,
        audio: &[u8],
        detail: &std::sync::OnceLock<String>,
    ) -> Result<String, &'static str> {
        fs::create_dir_all(dir).map_err(|_| "保存不可")?;
        let helper = if lane == 2 {
            ensure_macos_sfspeech_helper(dir)
        } else {
            ensure_macos_speech_transcriber_helper(dir)
        }
        .ok_or("ビルド失敗")?;
        let wav = dir.join(format!("mc-{}.wav", std::process::id()));
        fs::write(&wav, audio).map_err(|_| "保存不可")?;
        let mut cmd = Command::new(helper);
        cmd.arg(&wav);
        if lane == 2 {
            cmd.args(["unused", "--local"]);
        } else {
            cmd.args([
                if lane == 0 { "--speech" } else { "--dictation" },
                "--installed-only",
            ]);
        }
        let out = run_command_with_timeout(cmd, Duration::from_secs(5));
        let _ = fs::remove_file(wav);
        let out = out.as_deref().ok_or("時間切れ")?;
        if let Some(msg) = super::diagnostic(out) {
            let _ = detail.set(msg);
        }
        let text = transcript(out, lane)?;
        Ok(crate::kanji_kana::to_spoken_hiragana_tts(text))
    }
    use super::transcript;
}

#[cfg(any(target_os = "macos", test))]
fn diagnostic(out: &str) -> Option<String> {
    let mut fields = out
        .lines()
        .find_map(|s| s.strip_prefix("STATUS\t"))?
        .split('\t');
    let kind = fields.next()?;
    let code = fields.next()?.parse::<i64>().ok()?;
    let stage = match kind {
        "sfs_error" => "",
        "apple_error" => match fields.next()? {
            "asset" => "モデル",
            "input" => "入力",
            "decode" => "解析",
            _ => return None,
        },
        _ => return None,
    };
    let family = match fields.next() {
        Some("lsr") if code == 201 => return Some("Siri・音声入力 無効 E201".to_owned()),
        Some("lsr") if code == 102 => return Some("モデル未導入 E102".to_owned()),
        Some("lsr") => " LSR",
        Some("cancel") => " 中断",
        Some("os") => " OS",
        Some("cocoa") => " Cocoa",
        Some("posix") => " POSIX",
        Some("assistant") => " Ast",
        Some("speech") => " Speech",
        Some("other") => " その他",
        _ => "",
    };
    Some(format!("{stage}{family} E{code}").trim_start().to_owned())
}

#[cfg(any(target_os = "macos", test))]
fn transcript(out: &str, lane: usize) -> Result<&str, &'static str> {
    let mut fields = out
        .lines()
        .find_map(|s| s.strip_prefix("STATUS\t"))
        .ok_or("起動失敗")?
        .split('\t');
    let code = fields.next().unwrap_or("");
    let expected = [
        "speech_transcriber:ok",
        "dictation_transcriber:ok",
        "on_device_ok",
    ][lane];
    if code != expected {
        return Err(match code {
            "sfs_timeout" => "認識時間切れ",
            "sfs_error" => match fields.next() {
                Some("1100") => "認識競合",
                Some("1101" | "1107") => "認識接続切れ",
                _ => "認識エラー",
            },
            "asset" => "モデル準備中",
            "unauthorized" | "auth_pending" => "権限なし",
            "unavailable" | "unsupported" | "speech_transcriber:unsupported" => "非対応",
            s if s.ends_with("empty") => "聞き取れず",
            _ => "認識エラー",
        });
    }
    let text = fields.next().unwrap_or("").trim();
    if text.is_empty() {
        return Err("聞き取れず");
    }
    if !safe(text) {
        return Err("表示対象外");
    }
    Ok(text)
}

pub fn warm_up(work: &Path) {
    #[cfg(target_os = "macos")]
    if !work.join("mc_ears.off").exists() {
        for lane in 0..2 {
            start_setup(work.join("mc_ears").join(lane.to_string()), lane);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = work;
}
#[cfg(target_os = "macos")]
fn start_setup(dir: PathBuf, lane: usize) {
    let _ = std::thread::Builder::new()
        .name(format!("mc-ear-setup-{lane}"))
        .spawn(move || native::warm(dir, lane));
}

fn safe(text: &str) -> bool {
    !text.trim().is_empty() && matches!(fuse::check_text(text, true), fuse::Verdict::Allow)
}

fn kana(text: &str) -> Vec<char> {
    text.chars()
        .filter_map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60),
            'ぁ'..='ゖ' | 'ー' => Some(c),
            _ => None,
        })
        .collect()
}

// One gap before every reference letter, plus a final gap. Backtrace with
// unit edit costs. An omitted letter never shifts the rest of the ASR row.
#[derive(Default, Clone)]
struct Cell {
    extra: Vec<char>,
    hit: Option<char>,
}
fn align(a: &[char], b: &[char]) -> Vec<Cell> {
    let (mut i, mut j) = (a.len(), b.len());
    let mut d = vec![vec![0usize; j + 1]; i + 1];
    for x in 0..=i {
        for y in 0..=j {
            d[x][y] = if x == 0 || y == 0 {
                x + y
            } else {
                (d[x - 1][y - 1] + usize::from(a[x - 1] != b[y - 1]))
                    .min(1 + d[x - 1][y].min(d[x][y - 1]))
            };
        }
    }
    let mut cells = vec![Cell::default(); i + 1];
    while i + j > 0 {
        if i > 0 && j > 0 && d[i][j] == d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]) {
            i -= 1;
            j -= 1;
            cells[i].hit = Some(b[j]);
        } else if i > 0 && d[i][j] == d[i - 1][j] + 1 {
            i -= 1;
        } else {
            j -= 1;
            cells[i].extra.push(b[j]);
        }
    }
    for cell in &mut cells {
        cell.extra.reverse();
    }
    cells
}

pub struct Board {
    text: Vec<char>,
    times: Vec<u32>,
    dir: PathBuf,
    rate: u32,
    started: OnceLock<std::time::Instant>,
    pub(crate) bridge: &'static [i16],
    diagnostic: [OnceLock<String>; 3],
    rows: [OnceLock<Result<Vec<Cell>, &'static str>>; 3],
}
pub fn prepare(
    work: &Path,
    text: &str,
    starts: &[u32],
    duration: u32,
    rate: u32,
) -> Option<Arc<Board>> {
    if !safe(text) || duration == 0 {
        return None;
    }
    let text = kana(text);
    if text.is_empty() || text.len() > 512 {
        return None;
    }
    let mut mora = Vec::new();
    for (idx, &ch) in text.iter().enumerate() {
        if idx == 0 || !"ぁぃぅぇぉゃゅょゎ".contains(ch) {
            mora.push(idx);
        }
    }
    let mut times = Vec::new();
    for (i, &pos) in mora.iter().enumerate() {
        let at = |n: usize| {
            if n == mora.len() {
                duration
            } else {
                if starts.is_empty() {
                    (n as u64 * duration as u64 / mora.len() as u64) as u32
                } else {
                    starts[n * starts.len() / mora.len()].min(duration)
                }
            }
        };
        let t = at(i);
        let len = mora.get(i + 1).copied().unwrap_or(text.len()) - pos;
        for k in 0..len {
            times.push(t + at(i + 1).saturating_sub(t) * k as u32 / len as u32);
        }
    }
    Some(Arc::new(Board {
        text,
        times,
        dir: work.join("mc_ears"),
        rate,
        started: OnceLock::new(),
        bridge: &[],
        diagnostic: Default::default(),
        rows: Default::default(),
    }))
}

// Give the local decoders endpoint context without changing playback or its timestamps.
fn recognition_wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let src: Vec<_> = samples.iter().map(|&x| x as f32).collect();
    let speech = crate::audio::resample_sinc(&src, rate, 16000);
    let peak = speech.iter().fold(0f32, |p, x| p.max(x.abs()));
    let gain = (26000.0 / peak.max(1.0)).min(8.0);
    let mut pcm = vec![0; 2400];
    pcm.extend(speech.iter().map(|&v| (gain * v).round() as i16));
    pcm.resize(pcm.len() + 8000, 0);
    crate::audio::encode_wav_mono16(16000, &pcm)
}
type Job = (Arc<Board>, Arc<Vec<u8>>);
fn worker(lane: usize) -> SyncSender<Job> {
    let (tx, rx) = sync_channel::<Job>(1);
    let _ = std::thread::Builder::new()
        .name(format!("mc-ear-{lane}"))
        .spawn(move || {
            while let Ok((board, pcm)) = rx.recv() {
                if board.rows[lane].get().is_some() || Arc::strong_count(&board) == 1 {
                    continue;
                }
                let dir = board.dir.join(lane.to_string());
                #[cfg(target_os = "macos")]
                let answer = native::listen(&dir, lane, &pcm, &board.diagnostic[lane]);
                #[cfg(not(target_os = "macos"))]
                let answer: Result<String, &'static str> = {
                    let _ = (dir, pcm);
                    Err("非対応")
                };
                let result = answer.and_then(|s| {
                    if !safe(&s) {
                        return Err("表示対象外");
                    }
                    let letters = kana(&s);
                    if letters.is_empty() || letters.len() > 512 {
                        return Err("かな変換不可");
                    }
                    Ok(align(&board.text, &letters))
                });
                let status = board.diagnostic[lane]
                    .get()
                    .map(String::as_str)
                    .unwrap_or_else(|| result.as_ref().err().copied().unwrap_or("ok"));
                if board.rows[lane].set(result).is_ok() {
                    let _ = std::fs::write(
                        board.dir.join(lane.to_string()).join("last.status"),
                        status,
                    );
                }
            }
        });
    tx
}

// One shared page for the four aligned rows, including insertion columns.
fn page(cols: &[[Option<char>; 4]]) -> &[[Option<char>; 4]] {
    const WIDTH: usize = 14;
    &cols[cols.len().saturating_sub(1) / WIDTH * WIDTH..]
}
impl Board {
    // Called on the producer, never under the mixer's lock.
    pub fn with_band(self: Arc<Self>, enabled: bool) -> Arc<Self> {
        use crate::{house_band as band, kuda};
        static RIFF: OnceLock<Vec<i16>> = OnceLock::new();
        let mut board = self;
        if enabled {
            let riff = RIFF.get_or_init(|| {
                let cue = band::BandCue::RescueSwing;
                let (title, kana) = (
                    "♪ ズンチャッ、パラッパ",
                    "ずんちゃっ、ぱらっぱ、ずんちゃっ、ぱっぱ",
                );
                let mut opts = kuda::default_speaker_options(band::HOUSE_BAND_SPEAKER);
                band::configure_kuda_options(&mut opts, cue.as_str(), title, kana);
                let Ok((sr, pcm, _)) = kuda::synth_utterance_pcm(kana, &opts, &[]) else {
                    return vec![];
                };
                if sr != crate::audio::SAMPLE_RATE {
                    return vec![];
                }
                let start = crate::air::voiced_start_sample(&pcm);
                let end = crate::air::voiced_end_sample(&pcm);
                let mut audio = pcm.get(start..end).unwrap_or_default().to_vec();
                let len = audio.len();
                for (i, s) in audio.iter_mut().enumerate() {
                    let fade = i.min(len - 1 - i).min(240) as i32;
                    *s = (*s as i32 * fade / 480) as i16;
                }
                audio
            });
            if let Some(b) = Arc::get_mut(&mut board) {
                b.bridge = riff;
            }
        }
        board
    }

    // Deadline starts at submission, so earlier turns count towards the wait.
    pub(crate) fn ready(&self, now: std::time::Instant) -> bool {
        let Some(start) = self.started.get() else {
            return true;
        };
        if now.saturating_duration_since(*start) >= std::time::Duration::from_millis(5300) {
            for row in &self.rows {
                if row.get().is_none() {
                    let _ = row.set(Err("時間切れ"));
                }
            }
        }
        self.rows.iter().all(|r| r.get().is_some())
    }

    pub fn listen(self: &Arc<Self>, samples: &[i16]) {
        if self.started.set(std::time::Instant::now()).is_err() {
            return;
        }
        static WORKERS: OnceLock<[SyncSender<Job>; 3]> = OnceLock::new();
        let wav = Arc::new(recognition_wav(self.rate, samples));
        for (i, tx) in WORKERS
            .get_or_init(|| std::array::from_fn(worker))
            .iter()
            .enumerate()
        {
            if tx.try_send((self.clone(), wav.clone())).is_err() {
                let _ = self.rows[i].set(Err("混雑中"));
            }
        }
    }

    fn columns(&self, ms: u32) -> Vec<[Option<char>; 4]> {
        let mut cols = Vec::new();
        let rows = self
            .rows
            .each_ref()
            .map(|r| r.get().and_then(|result| result.as_ref().ok()));
        let n = self.times.partition_point(|t| *t <= ms);
        for i in 0..=n {
            if i == n && n != self.text.len() {
                break;
            }
            let cells = rows.map(|r| r.map(|v| &v[i]));
            let extra = cells
                .iter()
                .flatten()
                .map(|c| c.extra.len())
                .max()
                .unwrap_or(0);
            for j in 0..extra {
                let [x, y, z] = cells.map(|c| c.and_then(|c| c.extra.get(j).copied()));
                cols.push([None, x, y, z]);
            }
            if i < n {
                let [x, y, z] = cells.map(|c| c.and_then(|c| c.hit));
                cols.push([Some(self.text[i]), x, y, z]);
            }
        }
        cols
    }

    pub fn draw(&self, frame: &mut [u8], ms: u32) {
        let cols = self.columns(ms);
        let window = page(&cols);
        for row in 0..4 {
            let y = 145 + row * 76;
            let accent = [245, 248, 255];
            rect(frame, 20, y, 820, 72, [14, 22, 42]);
            rect(frame, 20, y, 5, 72, accent);
            let label = ["ぬくみ", "ASR 1", "ASR 2", "ASR 3"][row];
            let sub = ["よみ", "Speech", "Dictation", "SFS"][row];
            draw_ui_text_cjk(frame, 1280, 720, 34, y as i32 + 9, label, accent, None);
            draw_ui_text_cjk(
                frame,
                1280,
                720,
                34,
                y as i32 + 37,
                sub,
                [197, 209, 229],
                None,
            );
            if row > 0 {
                let status = match self.rows[row - 1].get() {
                    None => "認識中",
                    Some(Err("認識エラー")) => self.diagnostic[row - 1]
                        .get()
                        .map(String::as_str)
                        .unwrap_or("認識エラー"),
                    Some(Err(reason)) => *reason,
                    Some(Ok(_)) => "",
                };
                if !status.is_empty() {
                    draw_ui_text_cjk(
                        frame,
                        1280,
                        720,
                        162,
                        y as i32 + 24,
                        status,
                        [168, 185, 209],
                        None,
                    );
                    continue;
                }
            }
            for (k, col) in window.iter().enumerate() {
                let x = 158 + k * 48;
                let active = k + 1 == window.len();
                if active {
                    rect(frame, x, y + 6, 48, 60, [43, 57, 83]);
                }
                let color = if row > 0 && col[row] != col[0] {
                    [255, 170, 0]
                } else {
                    accent
                };
                if let Some(ch) = col[row] {
                    let mut tile = [0; 24 * 24 * 3];
                    draw_ui_text_cjk(&mut tile, 24, 24, 0, 0, &ch.to_string(), color, None);
                    for (p, rgb) in tile.chunks_exact(3).enumerate() {
                        if rgb != [0, 0, 0] {
                            rect(
                                frame,
                                x + (p % 24) * 2,
                                y + 12 + (p / 24) * 2,
                                2,
                                2,
                                [rgb[0], rgb[1], rgb[2]],
                            );
                        }
                    }
                }
                // Ignore blank padding in another recognizer's insertion column.
                if row > 0 && col[row] != col[0] {
                    if col[row].is_none() {
                        // Solid square, centered in the 48px kana cell, even without a font glyph.
                        rect(frame, x + 8, y + 20, 32, 32, color);
                    } else {
                        rect(frame, x + 3, y + 62, 42, 3, color);
                    }
                }
            }
        }
    }
}
fn rect(f: &mut [u8], x: usize, y: usize, w: usize, h: usize, c: [u8; 3]) {
    for line in y..y + h {
        let offset = (line * 1280 + x) * 3;
        for p in f[offset..offset + w * 3].chunks_exact_mut(3) {
            p.copy_from_slice(&c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wait_for_all_and_freeze_timeout() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let board = prepare(Path::new("."), "ぬくみ", &[0, 100, 200], 300, 24000)
            .unwrap()
            .with_band(true);
        assert!(board.bridge.iter().any(|s| s.unsigned_abs() > 200));
        board.started.set(now).unwrap();
        board.rows[0].set(Err("非対応")).unwrap_or_default();
        board.rows[1]
            .set(Ok(align(&board.text, &kana("ぬみ"))))
            .unwrap_or_default();
        assert!(!board.ready(now));
        assert!(board.ready(now + Duration::from_secs(6)));
        assert!(board.rows[2]
            .set(Ok(align(&board.text, &board.text)))
            .is_err());
        assert!(matches!(board.rows[2].get(), Some(Err("時間切れ"))));
        let b = prepare(Path::new("."), "つぎ", &[], 300, 24000)
            .unwrap()
            .with_band(false);
        assert!(b.bridge.is_empty());
        b.started.set(now).unwrap();
        for r in &b.rows {
            let _ = r.set(Ok(align(&b.text, &b.text)));
        }
        assert!(b.ready(now));
    }
    #[test]
    fn fixed_pages() {
        let cols: Vec<_> = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへ"
            .chars()
            .map(|c| [Some(c); 4])
            .collect();
        for n in 0..=29 {
            let start = match n {
                0..=14 => 0,
                15..=28 => 14,
                _ => 28,
            };
            assert_eq!(page(&cols[..n]), &cols[start..n]);
        }
    }
    #[test]
    fn asr_copy() {
        let (rate, pcm) =
            crate::audio::decode_wav_mono16(&recognition_wav(24000, &[1000; 24000])).unwrap();
        assert_eq!((rate, pcm.len()), (16000, 26400));
        assert!(pcm[..2400].iter().chain(&pcm[18400..]).all(|&x| x == 0));
        assert!(pcm[2400..18400].iter().all(|&x| x == 8000));
    }
    #[test]
    fn diagnostic_only_displays_known_phases_and_numbers() {
        assert_eq!(
            diagnostic("STATUS\tapple_error\t0\tdecode\tcancel").as_deref(),
            Some("解析 中断 E0")
        );
        assert_eq!(
            diagnostic("STATUS\tapple_error\t0\tdecode\tprivate").as_deref(),
            Some("解析 E0")
        );
        assert_eq!(
            diagnostic("STATUS\tapple_error\t-50\tinput").as_deref(),
            Some("入力 E-50")
        );
        assert_eq!(
            diagnostic("STATUS\tsfs_error\t203").as_deref(),
            Some("E203")
        );
        assert_eq!(diagnostic("STATUS\tapple_error\t42\tprivate"), None);
        assert_eq!(diagnostic("STATUS\tsfs_error\tprivate"), None);
        assert_eq!(diagnostic("STATUS\ton_device_ok\t123"), None);
    }
    #[test]
    fn local_dictation_disabled() {
        assert_eq!(
            diagnostic("STATUS\tsfs_error\t201\tlsr").as_deref(),
            Some("Siri・音声入力 無効 E201")
        );
        assert_eq!(
            diagnostic("STATUS\tsfs_error\t201\tother").as_deref(),
            Some("その他 E201")
        );
    }
    #[test]
    fn backend_messages() {
        assert_eq!(transcript("STATUS\tsfs_timeout", 2), Err("認識時間切れ"));
        assert_eq!(
            transcript("STATUS\tsfs_error\t1101", 2),
            Err("認識接続切れ")
        );
        assert_eq!(transcript("STATUS\tempty", 2), Err("聞き取れず"));
        for (i, code) in [
            "speech_transcriber:ok",
            "dictation_transcriber:ok",
            "on_device_ok",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                transcript(&format!("STATUS\t{code}\tぬくみ\t"), i),
                Ok("ぬくみ")
            );
        }
        assert_eq!(transcript("STATUS\tunauthorized", 2), Err("権限なし"));
        assert_eq!(transcript("STATUS\tasset", 1), Err("モデル準備中"));
        assert_eq!(
            transcript("STATUS\tspeech_transcriber:err\tprivate", 0),
            Err("認識エラー")
        );
    }
    #[test]
    fn small_kana_and_late_results() {
        let b = prepare(Path::new("."), "きょう", &[40, 200], 380, 24000).unwrap();
        assert_eq!(b.times, [40, 120, 200]);
        let next = prepare(Path::new("."), "つぎ", &[], 300, 24000).unwrap();
        b.rows[0]
            .set(Ok(align(&b.text, &kana("きょお"))))
            .ok()
            .unwrap();
        assert_eq!(
            next.columns(150),
            vec![
                [Some('つ'), None, None, None],
                [Some('ぎ'), None, None, None]
            ]
        );
        assert!(prepare(Path::new("."), "", &[], 300, 24000).is_none());
    }
    #[test]
    fn holes_extra_and_clock() {
        let board = prepare(Path::new("."), "ぬくみ", &[100, 220, 360], 500, 24000).unwrap();
        assert!(board.columns(99).is_empty());
        assert_eq!(board.columns(220).len(), 2);
        for (i, s) in ["ぬみ", "ぬっくみ", "ぬぐみ"].iter().enumerate() {
            board.rows[i]
                .set(Ok(align(&board.text, &kana(s))))
                .ok()
                .unwrap();
        }
        let c = board.columns(360);
        assert_eq!(c[1], [None, None, Some('っ'), None]);
        assert_eq!(c[2], [Some('く'), None, Some('く'), Some('ぐ')]);
        assert_eq!(c[3], [Some('み'); 4]);
        let mut frame = vec![0; 1280 * 720 * 3];
        board.draw(&mut frame, 360);
        let pixel = |row: usize, col: usize, dy: usize| {
            let i = ((145 + row * 76 + dy) * 1280 + 158 + col * 48 + 24) * 3;
            &frame[i..i + 3]
        };
        for row in 0..4 {
            assert_eq!(pixel(row, 3, 63), [43, 57, 83]); // matching, active
        }
        assert_eq!(pixel(1, 1, 63), [14, 22, 42]); // blank insertion padding
        assert_eq!(pixel(2, 1, 63), [255, 170, 0]); // insertion
        assert_eq!(pixel(1, 1, 36), [14, 22, 42]); // no square for padding
        for dy in 20..52 {
            assert_eq!(pixel(1, 2, dy), [255, 170, 0]); // omission
        }
        assert_eq!(pixel(1, 2, 60), [14, 22, 42]);
        assert_eq!(pixel(3, 2, 63), [255, 170, 0]); // substitution
        if let Ok(path) = std::env::var("EAR_PREVIEW") {
            std::fs::write(path, frame).unwrap();
        }
    }
}
