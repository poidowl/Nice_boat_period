//! Local, preflighted guest clips. Input, subtitle decoding and switch polling
//! happen outside the mixer. Nothing here submits or acknowledges a spool item.
use crate::{
    air::{Utterance, VoiceTrack},
    audio::SAMPLE_RATE,
    fuse::{self, AirState, GateOutcome, InputSource},
    kuda::MouthSpan,
    stage::{SceneCue, SubtitleOverlay, FPS},
};
use std::{
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub const SPEAKER: &str = "黒羊";
pub(crate) const LIP_BYTES: usize = 84 * 52 * 3;
const MAX_ITEMS: usize = 11;

// Reuse the existing panel refresh. No polling or file IO in the mixer.
static VISIBLE: AtomicBool = AtomicBool::new(false);
static ENABLED: AtomicBool = AtomicBool::new(false);

fn switches(work: &Path) -> (bool, bool) {
    let visible = !work.join("black_sheep.off").exists();
    let enabled = visible
        && crate::house_band::house_band_enabled(work)
        && !crate::m1_meter::night_sleep_mode_active(work)
        && !crate::m1_meter::night_english_mode_active(work)
        && !["black_sheep_cover.off", "manzai.off", "mc_ears.off", "stream.pause", "STOP"]
            .iter()
            .any(|f| work.join(f).exists());
    (visible, enabled)
}

pub(crate) fn refresh(work: &Path) {
    let (visible, enabled) = switches(work);
    VISIBLE.store(visible, Ordering::Relaxed);
    ENABLED.store(enabled, Ordering::Relaxed);
}
pub(crate) fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}
pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

const SR: usize = SAMPLE_RATE as usize;

pub struct Clip {
    pub name: String,
    pub text: String,
    pub kana: String,
    pub pcm: Vec<i16>,
    overlay: Arc<SubtitleOverlay>,
    mouth: Arc<Vec<MouthSpan>>,
    lips: Arc<Vec<u8>>,
}
impl Clip {
    fn read(work: &Path, dir: &Path, line: &str) -> Option<Self> {
        let mut parts = line.split('\t');
        let id = parts.next()?;
        let text = parts.next()?;
        let kana = parts.next()?;
        let samples = parts.next()?.parse::<usize>().ok()?;
        if parts.next().is_some()
            || !id.starts_with("ny")
            || id.len() != 4
            || !id.as_bytes()[2..].iter().all(u8::is_ascii_digit)
            || text.contains('｜')
            || kana.contains('｜')
            || text.trim().is_empty()
            || kana.trim().is_empty()
            || !(SR..=SR * 10).contains(&samples)
        {
            return None;
        }
        let GateOutcome::Speak { state: AirState::Live, subtitle, spoken_kana, beep_labels, .. } =
            fuse::inspect_event(SPEAKER, &format!("{text}｜{kana}"), InputSource::Skit)
        else {
            return None;
        };
        if subtitle != text || spoken_kana != kana || !beep_labels.is_empty() {
            return None;
        }
        let read = |ext: &str, max: usize| {
            let file = dir.join(format!("{id}.{ext}"));
            let meta = file.symlink_metadata().ok()?;
            if !meta.is_file() || meta.len() > max as u64 {
                return None;
            }
            fs::read(file).ok()
        };
        let wav = dir.join(format!("{id}.wav"));
        if !wav.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let timed = crate::manzai::load_live_onair_wav(work, wav.to_str()?).ok()?;
        if timed.pcm.len() != samples {
            return None;
        }
        let ppm = read("ppm", 386 * 148 * 3 + 128)?;
        if !ppm.starts_with(b"P6\n386 148\n255\n") {
            return None;
        }
        let overlay = SubtitleOverlay::from_pnm_bytes(&ppm)?;
        if !overlay.rgb.iter().any(|&p| p > 100) {
            return None;
        }
        let n = samples.div_ceil(SR / 12) * LIP_BYTES;
        let lips = read("lip", n)?;
        if lips.len() != n {
            return None;
        }
        Some(Self {
            name: id.into(),
            text: subtitle,
            kana: spoken_kana,
            pcm: timed.pcm,
            overlay: Arc::new(overlay),
            mouth: Arc::new(timed.mouth),
            lips: Arc::new(lips),
        })
    }

    fn utterance(&self, index: usize) -> Utterance {
        Utterance {
            air_id: u64::MAX - index as u64,
            state: AirState::Live,
            speaker: SPEAKER.into(),
            samples: self.pcm.clone(),
            overlay: Some(self.overlay.clone()),
            flash: vec![],
            en_flash: vec![],
            cue: SceneCue::default(),
            brain: SPEAKER.into(),
            voice_track: VoiceTrack { body: "LIVE_WAV", ..Default::default() },
            post_pad_frames: 4,
            mouth: self.mouth.clone(),
            script_id: String::new(),
            fx_panda_sample: None,
            fx_panda_motif: Default::default(),
            entry_gap_ms: 0,
        }
    }
}

#[derive(Clone, Default)]
pub struct Stock {
    items: Arc<Vec<Clip>>,
    pub(crate) player: Option<crate::black_sheep::Player>,
}
impl Stock {
    pub fn load(work: &Path) -> Self {
        let Ok(work) = work.canonicalize() else { return Self::default() };
        let Some(player) = crate::black_sheep::Player::load(&work) else { return Self::default() };
        refresh(&work);
        let mut stock = Self { player: Some(player), ..Self::default() };
        let dir = work.join("live_onair/black_sheep_stock");
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return stock;
        }
        let index = dir.join("index.tsv");
        if !index.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= 16384) {
            return stock;
        }
        let Ok(data) = fs::read_to_string(&index) else { return stock };
        let mut items = Vec::new();
        let mut n = 0;
        for line in data.lines().take(MAX_ITEMS) {
            if let Some(clip) = Clip::read(&work, &dir, line) {
                if items.iter().any(|c: &Clip| c.name == clip.name || c.text == clip.text) {
                    continue;
                }
                n += clip.pcm.len();
                items.push(clip);
            }
        }
        eprintln!("[sheep_cover] loaded clips={} ms={}", items.len(), n * 1000 / SR);
        stock.items = Arc::new(items);
        stock
    }
    pub fn get(&self, air_id: u64) -> Option<&Clip> {
        self.items.get(usize::try_from(u64::MAX - air_id).ok()?)
    }
    pub fn duration_ms(&self) -> usize {
        self.items.iter().map(|c| c.pcm.len()).sum::<usize>() * 1000 / SR
    }
    pub(crate) fn lips(&self, air_id: u64) -> Option<Arc<Vec<u8>>> {
        self.get(air_id).map(|c| c.lips.clone())
    }
}

#[derive(Default)]
pub(crate) struct Cover {
    pub stock: Stock,
    pub holding: bool,
    pub missed: bool,
    pub preparing_actor: bool,
    wait: usize,
    used: usize,
    next: usize,
    context: u8,
    played: u16,
    last: Option<usize>,
}
pub(crate) enum Action {
    Original,
    Quiet,
    Play(Utterance),
}

// Only classify trusted, aired dialogue. Never copy its words into a clip.
fn subject(text: &str) -> u8 {
    let groups: &[&[&str]] = &[
        &["数字", "字幕", "ワット", "ミリ秒", "行目", "トークン"],
        &["羊", "ひつじ"],
        &["バンマス", "楽器", "演奏"],
        &["司会", "進行"],
        &["ボケ", "ツッコミ", "漫才", "ツッコ"],
        &["見て", "見よ", "配信", "画面", "描画", "ブラウザ", "描い"],
        &["笑い", "笑う"],
    ];
    groups.iter().position(|words| words.iter().any(|w| text.contains(w)))
        .map_or(0, |i| i as u8 + 1)
}

impl Cover {
    pub fn observe(&mut self, speaker: &str, text: &str) {
        let topic = subject(text.lines().next().unwrap_or(""));
        self.context = match speaker {
            "バンマス" => 3,
            "司会" if topic == 0 => 4,
            "PC" | "Mac" if topic == 0 => 5,
            _ => topic,
        };
    }

    fn pick(&self) -> Option<usize> {
        let n = self.stock.items.len();
        let mut fallback = None;
        let mut general = None;
        for offset in 0..n {
            let i = (self.next + offset) % n;
            if self.played & (1 << i) != 0 || (n > 1 && self.last == Some(i)) {
                continue;
            }
            let topic = subject(&self.stock.items[i].text);
            if topic == self.context {
                return Some(i);
            }
            // A general viewing aside can open a gap. Never start a new topic mid-gap.
            if self.used == 0 {
                fallback.get_or_insert(i);
                if topic == 6 {
                    general.get_or_insert(i);
                }
            }
        }
        general.or(fallback)
    }

    pub fn reset_gap(&mut self) {
        self.wait = 0;
        self.used = 0;
        self.played = 0;
        self.missed = false;
    }
    pub fn decide(&mut self, vacant: bool, waiting_asr: bool, preparing: bool, day: bool) -> Action {
        if !day || self.stock.items.is_empty() {
            self.reset_gap();
            return Action::Original;
        }
        // A ready actor, a deliberate overlap or a regular band cue always wins.
        if !vacant && !waiting_asr {
            self.wait = 0;
            return Action::Original;
        }
        let preparing_actor = preparing && self.preparing_actor;
        if (preparing && !preparing_actor && !waiting_asr) || self.used >= self.stock.items.len() {
            self.wait = 0;
            return Action::Original;
        }
        // Don't cover an ordinary breath or the MC's normal <800 ms ASR lookup.
        // An explicit failed synthesis is stronger evidence than an empty FIFO.
        if !waiting_asr && !preparing_actor && !self.holding && !self.missed {
            self.wait = 0;
            return Action::Original;
        }
        let threshold = if self.used > 0 {
            FPS as usize
        } else if self.missed {
            10
        } else if waiting_asr || preparing_actor {
            FPS as usize * 2
        } else {
            FPS as usize * 4
        };
        self.wait += 1;
        if self.wait < threshold {
            return Action::Quiet;
        }
        let Some(i) = self.pick() else { return Action::Original };
        self.played |= 1 << i;
        self.last = Some(i);
        self.context = subject(&self.stock.items[i].text);
        self.next = (i + 1) % self.stock.items.len();
        self.wait = 0;
        self.missed = false;
        self.used += 1;
        Action::Play(self.stock.items[i].utterance(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn fake(n: usize) -> Cover {
        let clips = (0..n)
            .map(|i| Clip {
                name: format!("ny{i:02}"),
                text: "謹賀新年".into(),
                kana: "きんがしんねん".into(),
                pcm: vec![30; 24000],
                overlay: Arc::new(SubtitleOverlay::default()),
                mouth: Arc::default(),
                lips: Arc::default(),
            })
            .collect();
        Cover {
            stock: Stock { items: Arc::new(clips), player: None },
            preparing_actor: true,
            ..Default::default()
        }
    }
    #[test]
    fn follow_the_aired_subject_then_yield() {
        let mut c = fake(3);
        let clips = Arc::get_mut(&mut c.stock.items).unwrap();
        clips[0].text = "羊が動いた".into();
        clips[1].text = "ツッコミ".into();
        clips[2].text = "ボケ".into();
        c.observe("Mac", "漫才や");
        c.holding = true;
        let mut out = vec![];
        for _ in 0..300 {
            if let Action::Play(u) = c.decide(true, false, false, true) {
                out.push(u.air_id);
            }
        }
        assert_eq!(out, [u64::MAX - 1, u64::MAX - 2]);
        assert!(matches!(c.decide(true, false, false, true), Action::Original));
        c.reset_gap();
        c.observe("司会", "羊の話");
        assert_eq!(c.pick(), Some(0));
    }
    #[test]
    fn short_lookup_and_ready_turn_never_get_a_filler() {
        let mut c = fake(2);
        for _ in 0..25 {
            assert!(matches!(c.decide(false, true, false, true), Action::Quiet));
        }
        assert!(matches!(c.decide(false, false, true, true), Action::Original));
        for _ in 0..59 {
            assert!(matches!(c.decide(true, false, true, true), Action::Quiet));
        }
        assert!(matches!(c.decide(false, false, true, true), Action::Original));
        assert_eq!(c.used, 0);
    }
    #[test]
    fn actors_and_long_asr_only_not_scheduled_band() {
        for asr in [true, false] {
            let mut c = fake(2);
            for _ in 0..59 {
                assert!(matches!(c.decide(!asr, asr, !asr, true), Action::Quiet));
            }
            let Action::Play(u) = c.decide(!asr, asr, !asr, true) else { panic!("no cover") };
            assert_eq!((u.air_id, u.speaker.as_str(), u.samples.len()), (u64::MAX, "黒羊", 24000));
            assert!(matches!(c.decide(false, false, false, true), Action::Original));
            c.reset_gap();
            c.preparing_actor = false;
            for _ in 0..120 {
                assert!(matches!(c.decide(true, false, true, true), Action::Original));
            }
        }
    }
    #[test]
    fn lost_line_then_one_pass_only_and_rotate_on_return() {
        let mut c = fake(3);
        c.missed = true;
        c.holding = true;
        let mut out = Vec::new();
        for _ in 0..400 {
            if let Action::Play(u) = c.decide(true, false, false, true) {
                out.push(u.air_id);
            }
        }
        assert_eq!(out, [u64::MAX, u64::MAX - 1, u64::MAX - 2]);
        c.reset_gap();
        c.holding = true;
        for _ in 0..119 {
            assert!(matches!(c.decide(true, false, false, true), Action::Quiet));
        }
        assert!(matches!(c.decide(true, false, false, true), Action::Play(_)));
        c.reset_gap();
        c.missed = true;
        for _ in 0..9 {
            assert!(matches!(c.decide(true, false, false, true), Action::Quiet));
        }
        let Action::Play(u) = c.decide(true, false, false, true) else { panic!() };
        assert_eq!(u.air_id, u64::MAX - 1);
    }
    #[test]
    fn off_night_absent_emergency_reset() {
        let mut c = fake(3);
        c.missed = true;
        c.reset_gap();
        assert!(matches!(c.decide(true, false, false, true), Action::Original));
        c.holding = true;
        for _ in 0..125 {
            assert!(matches!(c.decide(true, false, true, false), Action::Original));
        }
        c.holding = false;
        c.missed = true;
        for _ in 0..9 {
            assert!(matches!(c.decide(true, false, false, true), Action::Quiet));
        }
        assert!(matches!(c.decide(true, false, false, true), Action::Play(_)));
        for _ in 0..125 {
            assert!(matches!(c.decide(true, false, false, true), Action::Original));
        }
        assert!(matches!(Cover::default().decide(true, false, true, true), Action::Original));
    }
    #[test]
    fn absent_files_and_switches() {
        let dir = std::env::temp_dir().join(format!("sheep-switch-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let stock = Stock::load(&dir);
        assert!(stock.items.is_empty() && stock.player.is_none());
        for name in [
            "black_sheep.off",
            "black_sheep_cover.off",
            "night_sleep.on",
            "night_english.on",
            "house_band.off",
            "manzai.off",
            "mc_ears.off",
            "stream.pause",
            "STOP",
        ] {
            let path = dir.join(name);
            fs::write(&path, b"").unwrap();
            assert_eq!(switches(&dir), (name != "black_sheep.off", false), "{name}");
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "requires a local preflight bundle"]
    fn real_bundle() {
        let dir = std::env::var("SHEEP_REHEARSAL").unwrap();
        let stock = Stock::load(Path::new(&dir));
        assert_eq!(stock.items.len(), 11);
        let index = fs::read_to_string(Path::new(&dir).join("live_onair/black_sheep_stock/index.tsv")).unwrap();
        let samples: usize = index.lines().map(|row| row.split('\t').nth(3).unwrap().parse::<usize>().unwrap()).sum();
        assert_eq!(stock.duration_ms(), samples * 1000 / SR);
        for (i, c) in stock.items.iter().enumerate() {
            assert_eq!(stock.get(c.utterance(i).air_id).unwrap().name, c.name);
            assert!(!c.mouth.is_empty());
            assert_eq!(c.overlay.width, 386);
        }
    }
    #[test]
    #[ignore = "writes only an offline video in the local test directory"]
    fn offline_recovery() {
        use crate::air::{AirEngine, AirTarget};
        let dir = std::env::var("SHEEP_REHEARSAL").unwrap();
        let stock = Stock::load(Path::new(&dir));
        assert_eq!(stock.items.len(), 11);
        let engine =
            AirEngine::spawn(AirTarget::LocalMp4(Path::new(&dir).join("recovery.mp4")), true, true).unwrap();
        engine.install_sheep_stock(stock.clone());
        let wait = engine.preparing_line(10, true).unwrap();
        let started = std::time::Instant::now();
        let mut ids = Vec::new();
        while started.elapsed() < Duration::from_secs(60) {
            ids.extend(engine.drain_aired());
            if !ids.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(ids[0].0, u64::MAX);
        // The real actor returns immediately: the filler must finish first, once.
        let mut normal = stock.items[1].utterance(1);
        normal.air_id = 10;
        normal.speaker = "Mac".into();
        normal.samples = vec![0; SR / 2];
        normal.flash.clear();
        normal.overlay = None;
        engine.enqueue(normal);
        drop(wait);
        while started.elapsed() < Duration::from_secs(90) {
            ids.extend(engine.drain_aired());
            if ids.len() > 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        std::thread::sleep(Duration::from_millis(700));
        ids.extend(engine.drain_aired());
        assert!(engine.shutdown_checked());
        eprintln!("guest and recovered turn: {ids:?}");
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[1].0, 10);
        // A debug renderer can take >100 ms per frame. Only the optimized
        // clock checks wall time. Playback order above is invariant in both.
        if !cfg!(debug_assertions) {
            assert!(ids[1].1 >= ids[0].1 + 5100 && ids[1].1 < ids[0].1 + 6700);
        }
    }
}
