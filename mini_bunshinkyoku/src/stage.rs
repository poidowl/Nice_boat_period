//! Procedural RGB24 stage director & physical-spring character engine (`1280x720 @ 30fps`).
//!
//! Overturns static 2D avatar conventions with zero external image assets:
//! 1. **デザイン (Gene DNA)**: Any guest speaker or prop keyword deterministically incarnates from a
//!    compact geometric/glyph genome (`ActorGene` + `PropKind`) paired with procedural KUDA vocal DNA.
//! 2. **投入 (Dynamic Blocking)**: Eliminates frozen side-by-side statues — active speaker steps into
//!    the spotlight (`1.12x`), silent partner steps back (`0.88x`), and 3rd-party/guest characters
//!    slide onto stage from the wing when speaking and exit smoothly when done.
//! 3. **芝居 (Waveform & Emotion Physics)**: Replaces mouth-only flaps with physical spring postures
//!    (`Calm`, `RageBeep`, `ColdData` laser HUD + numeric readout, `SleepySink` gravity squash + `Zzz`,
//!    `HypeJump` bounce) and 4 switchable atmospheres (`Kotatsu`, `Cyber`, `Ninkyo`, `Breeze`).
//! 4. **視覚テレメトリ**: Computes real frame-to-frame pixel motion (`last_motion_pct`) so text-only `デ量`
//!    can audit visual liveness and steer stage themes in closed loop.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use crate::fuse::AirState;
use crate::kuda::MouthSpan;
use crate::rust_nukumi::{self, LipInput, RustNukumi};
use crate::selfportrait::Who;

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const FPS: u32 = 30;
pub const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageTheme {
    Kotatsu,
    Cyber,
    Ninkyo,
    Breeze,
}

impl StageTheme {
    pub fn from_tag(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cyber" | "data" => Self::Cyber,
            "ninkyo" | "crimson" => Self::Ninkyo,
            "breeze" | "night" | "dawn" => Self::Breeze,
            _ => Self::Kotatsu,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Kotatsu => "kotatsu",
            Self::Cyber => "cyber",
            Self::Ninkyo => "ninkyo",
            Self::Breeze => "breeze",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActingMood {
    Calm,
    RageBeep,
    ColdData,
    SleepySink,
    HypeJump,
}

impl ActingMood {
    pub fn from_tag(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "calm" => Some(Self::Calm),
            "rage" | "beep" => Some(Self::RageBeep),
            "data" | "cold" => Some(Self::ColdData),
            "sleepy" | "sink" => Some(Self::SleepySink),
            "hype" | "jump" => Some(Self::HypeJump),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Calm => "calm",
            Self::RageBeep => "rage",
            Self::ColdData => "data",
            Self::SleepySink => "sleepy",
            Self::HypeJump => "hype",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    None,
    Pudding,
    Stove,
    Oden,
    Tea,
    WattMeter,
}

impl PropKind {
    pub fn from_tag(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pudding" => Some(Self::Pudding),
            "stove" => Some(Self::Stove),
            "oden" => Some(Self::Oden),
            "tea" => Some(Self::Tea),
            "watt" | "meter" => Some(Self::WattMeter),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pudding => "pudding",
            Self::Stove => "stove",
            Self::Oden => "oden",
            Self::Tea => "tea",
            Self::WattMeter => "watt",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageBlocking {
    Standard,
    Close,
    Wide,
    Swap,
}

impl StageBlocking {
    pub fn from_tag(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "close" | "duel" | "zoom" => Self::Close,
            "wide" | "far" | "drift" => Self::Wide,
            "swap" | "flip" => Self::Swap,
            _ => Self::Standard,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "std",
            Self::Close => "close",
            Self::Wide => "wide",
            Self::Swap => "swap",
        }
    }
}

/// Director stage, character-gene & 1-move experiment plan hot-reloaded from `work/stage.json`.
#[derive(Clone, Debug, Default)]
pub struct StagePlan {
    pub exp_id: String,
    pub stance: String,
    pub theme: String,
    pub mood: String,
    pub prop: String,
    pub blocking: String,
    pub accent_line: u8,
    pub accent_blocking: String,
    pub guest_name: String,
    pub gene: String,
}

#[derive(Clone, Debug)]
pub struct SceneCue {
    pub theme: StageTheme,
    pub mood: ActingMood,
    pub prop: PropKind,
    pub blocking: StageBlocking,
    pub gene_spec: String,
    pub data_tag: String, // e.g. "0.01W" or "18.2C" for ColdData HUD
}

impl Default for SceneCue {
    fn default() -> Self {
        Self {
            theme: StageTheme::Kotatsu,
            mood: ActingMood::Calm,
            prop: PropKind::None,
            blocking: StageBlocking::Standard,
            gene_spec: String::new(),
            data_tag: String::new(),
        }
    }
}

impl SceneCue {
    /// Deterministic director inference from speaker, subtitle, state, and PDCA theme hint.
    pub fn infer(speaker: &str, subtitle: &str, state: AirState, theme_hint: &str) -> Self {
        let plan = StagePlan {
            theme: theme_hint.to_string(),
            ..Default::default()
        };
        Self::infer_with_plan_at_line(speaker, subtitle, state, &plan, 0)
    }

    pub fn infer_with_plan(
        speaker: &str,
        subtitle: &str,
        state: AirState,
        plan: &StagePlan,
    ) -> Self {
        Self::infer_with_plan_at_line(speaker, subtitle, state, plan, 0)
    }

    /// Full stage, character-gene & beat-position blocking cue inference.
    pub fn infer_with_plan_at_line(
        speaker: &str,
        subtitle: &str,
        state: AirState,
        plan: &StagePlan,
        line_no: u8,
    ) -> Self {
        let mut theme = if !plan.theme.trim().is_empty() {
            StageTheme::from_tag(&plan.theme)
        } else if subtitle.contains("データ")
            || subtitle.contains("計算")
            || subtitle.contains("センサー")
            || subtitle.contains('%')
            || subtitle.contains('W')
        {
            StageTheme::Cyber
        } else if state == AirState::Beep
            || subtitle.contains("ワシ")
            || subtitle.contains("根性")
            || subtitle.contains("スジ")
        {
            StageTheme::Ninkyo
        } else if subtitle.contains("夜更かし")
            || subtitle.contains("風")
            || subtitle.contains("静黙")
            || subtitle.contains("月")
        {
            StageTheme::Breeze
        } else {
            StageTheme::Kotatsu
        };

        let data_tag = extract_metric_token(subtitle);
        let mood = if state == AirState::Beep
            || subtitle.contains("コラ")
            || subtitle.contains("なめとん")
            || subtitle.contains("気合")
        {
            theme = StageTheme::Ninkyo;
            ActingMood::RageBeep
        } else if !data_tag.is_empty()
            || (speaker.contains("ロボ")
                && (subtitle.contains("記録")
                    || subtitle.contains("計算")
                    || subtitle.contains("データ")
                    || subtitle.contains("観測")
                    || subtitle.contains("ゼロ")))
        {
            ActingMood::ColdData
        } else if let Some(m) = ActingMood::from_tag(&plan.mood) {
            m
        } else if subtitle.contains("眠")
            || subtitle.contains("ぬるい")
            || subtitle.contains("スリープ")
            || subtitle.contains("静か")
        {
            ActingMood::SleepySink
        } else if subtitle.contains('！') || subtitle.contains('!') || subtitle.contains("お便り") {
            ActingMood::HypeJump
        } else {
            ActingMood::Calm
        };

        let prop = if subtitle.contains("プリン") || subtitle.contains("ヨーグルト") {
            PropKind::Pudding
        } else if subtitle.contains("ストーブ") || subtitle.contains("こたつ") || subtitle.contains("排熱") {
            PropKind::Stove
        } else if subtitle.contains("おでん") || subtitle.contains("出汁") || subtitle.contains("鍋") {
            PropKind::Oden
        } else if subtitle.contains("お茶") || subtitle.contains("湯気") || subtitle.contains("珈琲") {
            PropKind::Tea
        } else if !data_tag.is_empty() || subtitle.contains("電気") || subtitle.contains("電力") {
            PropKind::WattMeter
        } else if let Some(p) = PropKind::from_tag(&plan.prop) {
            p
        } else {
            PropKind::None
        };

        let is_guest = crate::roles::role_of(speaker) == crate::roles::Role::Guest;
        let gene_spec = if crate::house_band::is_house_band(speaker) {
            crate::house_band::BandCue::infer("", subtitle, subtitle)
                .as_str()
                .to_string()
        } else if is_guest && !plan.gene.trim().is_empty() {
            plan.gene.trim().to_ascii_lowercase()
        } else {
            String::new()
        };

        let eff_blocking = if plan.accent_line > 0
            && line_no == plan.accent_line
            && !plan.accent_blocking.trim().is_empty()
        {
            StageBlocking::from_tag(&plan.accent_blocking)
        } else {
            StageBlocking::from_tag(&plan.blocking)
        };

        Self {
            theme,
            mood,
            prop,
            blocking: eff_blocking,
            gene_spec,
            data_tag,
        }
    }
}

fn extract_metric_token(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || matches!(ch, '.' | '-' | '%' | 'W' | 'C') {
            out.push(ch);
            if out.len() >= 8 {
                break;
            }
        } else if ch == '％' {
            out.push('%');
            break;
        } else if ch == '度' && !out.is_empty() {
            out.push('C');
            break;
        } else if !out.is_empty() {
            break;
        }
    }
    if out.chars().any(|c| c.is_ascii_digit()) {
        out
    } else {
        String::new()
    }
}

#[derive(Clone, Default)]
pub struct SubtitleOverlay {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>, // P6 RGB on (0,0,0) black key
}

impl SubtitleOverlay {
    /// Load binary P6 PPM or P5 PGM into an RGB key buffer.
    pub fn from_pnm_bytes(data: &[u8]) -> Option<Self> {
        if data.len() < 11 || data[0] != b'P' || (data[1] != b'6' && data[1] != b'5') {
            return None;
        }
        let is_rgb = data[1] == b'6';
        let mut idx = 2usize;
        let mut nums = [0usize; 3];
        for slot in &mut nums {
            while idx < data.len() {
                if data[idx] == b'#' {
                    while idx < data.len() && data[idx] != b'\n' {
                        idx += 1;
                    }
                } else if data[idx].is_ascii_whitespace() {
                    idx += 1;
                } else {
                    break;
                }
            }
            let start = idx;
            while idx < data.len() && data[idx].is_ascii_digit() {
                idx += 1;
            }
            *slot = std::str::from_utf8(&data[start..idx]).ok()?.parse().ok()?;
        }
        if idx < data.len() && data[idx].is_ascii_whitespace() {
            idx += 1;
        }
        let (w, h, maxv) = (nums[0], nums[1], nums[2]);
        if w == 0 || h == 0 || maxv != 255 {
            return None;
        }
        let body = &data[idx..];
        let rgb = if is_rgb {
            let need = w * h * 3;
            if body.len() < need {
                return None;
            }
            body[..need].to_vec()
        } else {
            let need = w * h;
            if body.len() < need {
                return None;
            }
            let mut out = Vec::with_capacity(need * 3);
            for &g in &body[..need] {
                out.extend_from_slice(&[g, g, g]);
            }
            out
        };
        Some(Self {
            width: w,
            height: h,
            rgb,
        })
    }
}

/// Procedural visual genome derived from speaker name and optional `デ量` gene DNA (`shape-palette-crest`).
#[derive(Clone, Copy)]
struct ActorGene {
    body_shape: u8, // 0=Round, 1=ChipBox, 2=CapsulePlug, 3=DiamondSpirit
    primary: [u8; 3],
    secondary: [u8; 3],
    eye_col: [u8; 3],
    crest: u8, // 0=Prongs, 1=Halo, 2=TwinPins, 3=Ribbon
    tag: [char; 4],
}

impl ActorGene {
    fn palettes() -> &'static [([u8; 3], [u8; 3], [u8; 3])] {
        &[
            ([217, 119, 6], [254, 243, 199], [30, 41, 59]),   // 0: amber
            ([16, 185, 129], [209, 250, 229], [15, 23, 42]),  // 1: emerald
            ([168, 85, 247], [243, 232, 255], [30, 27, 75]),  // 2: violet
            ([236, 72, 153], [252, 231, 243], [49, 16, 38]),  // 3: rose
            ([56, 189, 248], [224, 242, 254], [15, 23, 42]),  // 4: cyan
        ]
    }

    fn from_name(name: &str) -> Self {
        let mut h: u32 = 2166136261;
        for b in name.as_bytes() {
            h ^= *b as u32;
            h = h.wrapping_mul(16777619);
        }
        let pals = Self::palettes();
        let (primary, secondary, eye_col) = pals[(h as usize) % pals.len()];
        let body_shape = if name.contains("チップ") || name.contains("BIOS") {
            1
        } else if name.contains("コンセント") || name.contains("ばあ") {
            2
        } else if name.contains("霊") || name.contains("電球") || name.contains("星") {
            3
        } else {
            ((h >> 5) % 4) as u8
        };
        let crest = if name.contains("コンセント") {
            0
        } else {
            ((h >> 9) % 4) as u8
        };
        let mut tag = ['G', 'S', 'T', ' '];
        let ascii: Vec<char> = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(4)
            .collect();
        if !ascii.is_empty() {
            for (i, c) in ascii.into_iter().enumerate() {
                tag[i] = c.to_ascii_uppercase();
            }
        } else if name.contains("ばあ") {
            tag = ['P', 'L', 'U', 'G'];
        }
        Self {
            body_shape,
            primary,
            secondary,
            eye_col,
            crest,
            tag,
        }
    }

    fn from_name_and_spec(name: &str, spec: &str) -> Self {
        let mut g = Self::from_name(name);
        if spec.trim().is_empty() {
            return g;
        }
        let pals = Self::palettes();
        for tok in spec
            .split(|c: char| matches!(c, '-' | '_' | '/' | ':' | ' '))
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
        {
            match tok.as_str() {
                "round" => {
                    g.body_shape = 0;
                    g.tag = ['R', 'N', 'D', ' '];
                }
                "chip" => {
                    g.body_shape = 1;
                    g.tag = ['C', 'H', 'I', 'P'];
                }
                "plug" => {
                    g.body_shape = 2;
                    g.tag = ['P', 'L', 'U', 'G'];
                }
                "spirit" | "diamond" => {
                    g.body_shape = 3;
                    g.tag = ['S', 'P', 'R', 'T'];
                }
                "amber" | "gold" => {
                    let (p, s, e) = pals[0];
                    g.primary = p;
                    g.secondary = s;
                    g.eye_col = e;
                }
                "emerald" | "green" => {
                    let (p, s, e) = pals[1];
                    g.primary = p;
                    g.secondary = s;
                    g.eye_col = e;
                }
                "violet" | "purple" => {
                    let (p, s, e) = pals[2];
                    g.primary = p;
                    g.secondary = s;
                    g.eye_col = e;
                }
                "rose" | "pink" => {
                    let (p, s, e) = pals[3];
                    g.primary = p;
                    g.secondary = s;
                    g.eye_col = e;
                }
                "cyan" | "blue" => {
                    let (p, s, e) = pals[4];
                    g.primary = p;
                    g.secondary = s;
                    g.eye_col = e;
                }
                "prongs" => g.crest = 0,
                "halo" => g.crest = 1,
                "pins" => g.crest = 2,
                "ribbon" => g.crest = 3,
                _ => {}
            }
        }
        g
    }
}

/// Persistent 30fps spring-animated stage state across frames.
pub struct StageWorld {
    nukumi_x: f32,
    nukumi_y: f32,
    nukumi_scale: f32,
    robo_x: f32,
    robo_y: f32,
    robo_scale: f32,
    guest_name: String,
    guest_gene_spec: String,
    guest_presence: f32, // 0.0 (offstage) .. 1.0 (center stage)
    guest_hold_frames: u32,
    prop_presence: f32,
    active_prop: PropKind,
    prop_hold_frames: u32,
    bg_r: f32,
    bg_g: f32,
    bg_b: f32,
    /// World-x the viewfinder is looking at. Actors stay on their marks; this pans.
    camera_x: f32,
    /// Lens on that same viewfinder. 1.0 holds; close pushes in, wide pulls out.
    camera_zoom: f32,
    /// Reused copy of the frame while the lens resamples the viewfinder.
    zoom_scratch: Vec<u8>,
    wide_lens_on: bool,
    /// 0..1: how far the lens has locked onto the panda (eased in while it is up, out after).
    panda_focus: f32,
    /// Screen position (before zoom) the lens zooms about while locked onto the panda.
    panda_anchor: (f32, f32),
    prev_subsample: Vec<u8>,
    pub last_motion_pct: f32,
    pub(crate) viewing_seconds: Option<u64>,
    /// ハイスピードRustぬくみ in the right column (experiment). `None` = not drawn.
    rust_nukumi: Option<RustNukumi>,
    rust_nukumi_off: bool,
    // The popup may still be visible well after the last MC line.
    mc_drawn: bool,
    fleet_on: bool,
    cast_frame: Option<u64>,
    pending_mc_script: Option<String>,
    /// Per-speaker mouths (`MOUTH_SPLIT`); refreshed once a second.
    mouth_split: bool,
    /// Mouth timeline of the line on air and the time into it (ms).
    lip: Option<(Arc<Vec<MouthSpan>>, u32)>,
    /// T-43: figures that became their partner's drawing. Empty (and free) nearly always.
    pub avatars: crate::avatar::Avatars,
    /// The avatar kill switch as read once a second (`avatar.off` / `AVATAR_TRANSFORM=0`).
    avatar_on: bool,
    /// Tests pin the switch so the once-a-second re-read does not undo it.
    #[cfg(test)]
    avatar_pinned: bool,
    /// ドラマ編: the face's reaction to the latest public Myna verdict (`<work>/nukumi_drama.off` stops it).
    drama: Option<Drama>,
    drama_now: u64,
    drama_off: bool,
    /// 台詞の芝居: the line's clause-end beats as passed with the lip data, the line time last seen
    /// (ms) and frames since it stopped, so a closing beat still plays out after the last mora
    /// (`<work>/nukumi_line_acting.off` stops it).
    line_beats_in: Option<Arc<Vec<rust_nukumi::LineBeat>>>,
    line_act: Option<(Arc<Vec<rust_nukumi::LineBeat>>, u32, u32)>,
    line_act_off: bool,
    /// T-45 layout (MC popup + relayout). Off switch restores the old stage byte-identically.
    pub mc_popup: crate::layout::McPopup,
    layout_on: bool,
    #[cfg(test)]
    layout_pinned: bool,
    /// Frames left for the language-leak motif between the two (Chinese panda / Korean tiger); 0 = hidden.
    panda_frames: u32,
    panda_motif: crate::panda::LangMotif,
    /// Vintage TV studio hanging lit cue sign & chasing golden desk footlights (`studio_sign.off` / `STUDIO_SIGN=0`).
    studio_sign_on: bool,
    #[cfg(test)]
    studio_sign_pinned: bool,
    /// Showa "The Best Ten" & Quiz-Show mechanical Split-Flap (Solari) main marquee & ranking sub-board.
    flap_marquee: SplitFlapRow<10>,
    flap_scoreboard: SplitFlapRow<14>,
    /// Hold timer for the Showa Golden Kusudama & Victory Tare-Maku banner (auto-fires on full Zabuton / 9000+ PTS).
    kusudama_frames: u32,
    /// Stage Breathing Form I (`舞台の呼吸・壱の型`): tracks hushed Drumroll blackout -> warm house-light release swell.
    was_in_tame: bool,
    tame_release_frames: u32,
    /// Overnight 22:00–06:00 JST Bedside Sleep Mode (`おやすみ深夜便`): dimmed studio, sleepy cast, zero hype.
    night_sleep_on: bool,
    #[cfg(test)]
    night_sleep_pinned: bool,
}

/// Kill switch file for the Rust ぬくみ experiment, checked once a second (`<work>/rust_nukumi.off`).
static RUST_NUKUMI_OFF_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_rust_nukumi_off_file(path: PathBuf) {
    let _ = RUST_NUKUMI_OFF_FILE.set(path);
}

fn rust_nukumi_off_now() -> bool {
    RUST_NUKUMI_OFF_FILE.get().is_some_and(|p| p.exists())
}

/// `<work>/nukumi_drama.off` (next to `rust_nukumi.off`) stops only the face's verdict reactions.
fn drama_off_now() -> bool {
    RUST_NUKUMI_OFF_FILE
        .get()
        .and_then(|p| p.parent())
        .is_some_and(|d| d.join("nukumi_drama.off").exists())
}

/// `<work>/nukumi_line_acting.off` (next to `rust_nukumi.off`) stops only the line acting.
fn line_act_off_now() -> bool {
    RUST_NUKUMI_OFF_FILE
        .get()
        .and_then(|p| p.parent())
        .is_some_and(|d| d.join("nukumi_line_acting.off").exists())
}

/// Frames the station waits for a reply to a verdict (matches `myna_reaction::REVEAL`).
const DRAMA_REVEAL_FRAMES: u64 = 66;

/// One public Myna verdict as the face lives it (frames are the Myna clock's).
#[derive(Clone, Copy, Debug)]
struct Drama {
    reveal: u64,
    appraisal: rust_nukumi::Appraisal,
    voicing: rust_nukumi::Voicing,
}

/// `RUST_NUKUMI=0` (or off/false/no) at start keeps the experiment off for the whole run.
fn rust_nukumi_env_allows() -> bool {
    match std::env::var("RUST_NUKUMI") {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
        Err(_) => true,
    }
}

/// Kill switch file for the Vintage TV Studio Lit Cue Sign (`<work>/studio_sign.off`).
static STUDIO_SIGN_OFF_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_studio_sign_off_file(path: PathBuf) {
    let _ = STUDIO_SIGN_OFF_FILE.set(path);
}

/// Pure env predicate for `STUDIO_SIGN` (`0` / `off` / `false` / `no` disables).
pub fn studio_sign_env_value_allows(val: Option<&str>) -> bool {
    match val {
        Some(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
        None => true,
    }
}

fn studio_sign_on_now() -> bool {
    let file_off = STUDIO_SIGN_OFF_FILE.get().is_some_and(|p| p.exists());
    !file_off && studio_sign_env_value_allows(std::env::var("STUDIO_SIGN").ok().as_deref())
}

/// Work directory used to check `night_sleep.on` / `night_sleep.off` + 22:00–06:00 JST sleep mode.
static NIGHT_SLEEP_WORK_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_night_sleep_work_dir(path: PathBuf) {
    let _ = NIGHT_SLEEP_WORK_DIR.set(path);
}

fn night_sleep_on_now() -> bool {
    match NIGHT_SLEEP_WORK_DIR.get() {
        Some(dir) => crate::m1_meter::night_sleep_mode_active(dir),
        None => crate::m1_meter::night_sleep_mode_at_hour(
            None,
            std::env::var("NIGHT_SLEEP").ok().as_deref(),
            crate::m1_meter::jst_now().hour,
            !cfg!(test),
        ),
    }
}

fn nukumi_mood_for(state: AirState, mood: ActingMood) -> rust_nukumi::NukumiMood {
    if state == AirState::Beep || mood == ActingMood::RageBeep {
        rust_nukumi::NukumiMood::Trouble
    } else {
        match mood {
            ActingMood::HypeJump => rust_nukumi::NukumiMood::Smile,
            ActingMood::ColdData => rust_nukumi::NukumiMood::Focus,
            ActingMood::SleepySink => rust_nukumi::NukumiMood::Sleepy,
            ActingMood::Calm | ActingMood::RageBeep => rust_nukumi::NukumiMood::Calm,
        }
    }
}

/// Test helper: the PC's anchor x as the last frame drew it (camera-relative mark).
#[cfg(test)]
pub(crate) fn pc_anchor(world: &StageWorld) -> (i32, i32) {
    (view_x(world.robo_x, world.camera_x), world.robo_y as i32)
}

impl Default for StageWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl StageWorld {
    pub fn new() -> Self {
        Self {
            nukumi_x: NUKUMI_MARK_X,
            nukumi_y: FACING_Y,
            nukumi_scale: FACING_SCALE,
            robo_x: ROBO_MARK_X,
            robo_y: FACING_Y,
            robo_scale: FACING_SCALE,
            guest_name: String::new(),
            guest_gene_spec: String::new(),
            guest_presence: 0.0,
            guest_hold_frames: 0,
            prop_presence: 0.0,
            active_prop: PropKind::None,
            prop_hold_frames: 0,
            bg_r: 18.0,
            bg_g: 22.0,
            bg_b: 36.0,
            camera_x: CROP_CENTRE_X as f32,
            camera_zoom: ZOOM_NEUTRAL,
            zoom_scratch: Vec::new(),
            wide_lens_on: !std::env::var("STAGE_WIDE_LENS").is_ok_and(|value| {
                matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
            }),
            panda_focus: 0.0,
            panda_anchor: (CROP_CENTRE_X as f32, PANDA_FOCUS_Y),
            prev_subsample: Vec::new(),
            last_motion_pct: 0.0,
            viewing_seconds: None,
            rust_nukumi: None,
            rust_nukumi_off: false,
            mc_drawn: false,
            fleet_on: false,
            cast_frame: None,
            pending_mc_script: None,
            mouth_split: crate::roles::mouth_split_env_allows(),
            lip: None,
            avatars: crate::avatar::Avatars::default(),
            avatar_on: crate::avatar::env_allows(),
            #[cfg(test)]
            avatar_pinned: false,
            drama: None,
            drama_now: 0,
            drama_off: false,
            line_beats_in: None,
            line_act: None,
            line_act_off: false,
            mc_popup: crate::layout::McPopup::default(),
            #[cfg(test)]
            layout_on: false,
            #[cfg(not(test))]
            layout_on: crate::layout::env_allows(),
            #[cfg(test)]
            layout_pinned: true,
            panda_frames: 0,
            panda_motif: crate::panda::LangMotif::China,
            studio_sign_on: studio_sign_on_now(),
            #[cfg(test)]
            studio_sign_pinned: false,
            flap_marquee: SplitFlapRow::new(),
            flap_scoreboard: SplitFlapRow::new(),
            kusudama_frames: 0,
            was_in_tame: false,
            tame_release_frames: 0,
            night_sleep_on: night_sleep_on_now(),
            #[cfg(test)]
            night_sleep_pinned: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_avatar_on_for_test(&mut self, on: bool) {
        self.avatar_on = on;
        self.avatar_pinned = true;
    }

    #[cfg(test)]
    pub(crate) fn set_studio_sign_on_for_test(&mut self, on: bool) {
        self.studio_sign_on = on;
        self.studio_sign_pinned = true;
    }

    #[cfg(test)]
    pub(crate) fn set_night_sleep_on_for_test(&mut self, on: bool) {
        self.night_sleep_on = on;
        self.night_sleep_pinned = true;
    }

    #[cfg(test)]
    pub(crate) fn camera_x_for_test(&self) -> f32 {
        self.camera_x
    }

    #[cfg(test)]
    pub(crate) fn camera_zoom_for_test(&self) -> f32 {
        self.camera_zoom
    }

    #[cfg(test)]
    pub(crate) fn set_layout_on_for_test(&mut self, on: bool) {
        self.layout_on = on;
        self.layout_pinned = true;
    }

    /// Report the layout actually rendered on this frame, including hot switches.
    pub(crate) fn myna_layout(&self) -> bool { self.layout_on }

    /// Turns on the Rust ぬくみ in the right column unless `RUST_NUKUMI=0`. If the compiled-in
    /// assets do not parse, this silently leaves her off and the stage draws as before.
    /// When wardrobe paths have been set (`rust_nukumi::set_wardrobe_paths`), she starts
    /// in the persisted outfit and advances on `note_script`.
    pub fn enable_rust_nukumi(&mut self) {
        if rust_nukumi_env_allows() {
            self.rust_nukumi = match rust_nukumi::wardrobe_paths() {
                Some(p) => RustNukumi::with_wardrobe(p),
                None => rust_nukumi::assets().map(RustNukumi::new),
            };
        }
    }

    // The live clock also runs during long scripts and after a mid-day restart.
    pub(crate) fn apply_mc_calendar(&mut self, now: crate::m1_meter::JstTime) {
        if let Some(rn) = self.rust_nukumi.as_mut() {
            rn.set_calendar_look(match (now.year, now.month, now.day) {
                (2026, 12, 31) => Some("kohaku"),
                (2027, 1, 1) => Some("furisode"),
                _ => None,
            });
        }
    }

    pub fn rust_nukumi_enabled(&self) -> bool {
        self.rust_nukumi.is_some()
    }

    /// ドラマ編: called every frame with the Myna clock's frame, the latest public verdict
    /// `(reveal frame, expected-hit estimate, hit)`, whether the MC's reply to it is on air now,
    /// and whether its reply window has closed. The face starts at the reveal, and only a reply
    /// actually on air or a closed window decides between a spoken and a swallowed line.
    pub fn note_myna(&mut self, now: u64, seen: Option<(u64, f32, bool)>, reply_on_air: bool, over: bool) {
        self.drama_now = now;
        if let Some((frame, expected, won)) = seen {
            let fresh = self.drama.is_none_or(|d| d.reveal < frame);
            if fresh && now.saturating_sub(frame) < DRAMA_REVEAL_FRAMES {
                self.drama = Some(Drama {
                    reveal: frame,
                    appraisal: rust_nukumi::Appraisal { expected, won },
                    voicing: rust_nukumi::Voicing::Pending,
                });
            }
        }
        if let Some(d) = self.drama.as_mut() {
            if d.voicing == rust_nukumi::Voicing::Pending {
                if reply_on_air {
                    d.voicing = rust_nukumi::Voicing::Spoken;
                } else if over {
                    let at = now.saturating_sub(d.reveal) as f32 / FPS as f32;
                    d.voicing = rust_nukumi::Voicing::Skipped { at };
                }
            }
        }
    }

    /// The chords for this frame (all `None` when there is nothing to react to) and whether the
    /// reaction still shows enough to keep the MC on screen.
    fn drama_chords(&mut self, state: AirState) -> ([(rust_nukumi::Chord, f32); 5], bool) {
        let none = [(rust_nukumi::Chord::None, 0.0); 5];
        let Some(d) = self.drama else { return (none, false) };
        let t = self.drama_now.saturating_sub(d.reveal) as f32 / FPS as f32;
        if t > 12.0 {
            self.drama = None;
            return (none, false);
        }
        if self.drama_off || self.night_sleep_on || state != AirState::Live {
            return (none, false);
        }
        let chords = rust_nukumi::reaction_chords(d.appraisal, t, d.voicing);
        let shows = chords.iter().any(|c| c.1 > 0.08);
        (chords, shows)
    }

    /// 台詞の芝居: the clause-end beats of the line now on air (with the lip data, same timeline).
    pub fn set_line_beats(&mut self, beats: Option<Arc<Vec<rust_nukumi::LineBeat>>>) {
        self.line_beats_in = beats;
    }

    /// 台詞の芝居 for this frame: the line's mood chord while she speaks, and the clause-end beat
    /// (問う・つなぐ・置く), which keeps playing for a moment after the last mora.
    fn line_chords(&mut self, state: AirState, is_mc: bool, mood: ActingMood) -> [(rust_nukumi::Chord, f32); 2] {
        let none = [(rust_nukumi::Chord::None, 0.0); 2];
        let speaking = is_mc && self.lip.is_some();
        if speaking {
            let t = self.lip.as_ref().map_or(0, |l| l.1);
            let beats = self.line_beats_in.clone().unwrap_or_default();
            self.line_act = Some((beats, t, 0));
        } else if let Some((_, t, after)) = self.line_act.as_mut() {
            *t += 1000 / FPS as u32;
            *after += 1;
            if *after > 2 * FPS as u32 {
                self.line_act = None;
            }
        }
        if self.line_act_off || self.night_sleep_on || !matches!(state, AirState::Live | AirState::Beep) {
            return none;
        }
        let Some((beats, t, _)) = self.line_act.as_ref() else { return none };
        let line = if speaking {
            rust_nukumi::mood_chord(nukumi_mood_for(state, mood))
        } else {
            (rust_nukumi::Chord::None, 0.0)
        };
        [line, rust_nukumi::beat_chord(beats, *t)]
    }

    /// Everything the face plays this frame as one chord blend (drama reaction + line acting), and
    /// whether the drama reaction alone should keep the MC on screen.
    fn face_chords(&mut self, state: AirState, is_mc: bool, mood: ActingMood) -> ([(rust_nukumi::Chord, f32); 7], bool) {
        let (drama, shows) = self.drama_chords(state);
        let line = self.line_chords(state, is_mc, mood);
        let mut all = [(rust_nukumi::Chord::None, 0.0); 7];
        all[..5].copy_from_slice(&drama);
        all[5..].copy_from_slice(&line);
        (all, shows)
    }

    /// A new on-air script (shelf skit, interview, or LLM beat) has started playing.
    pub fn note_script(&mut self, script_id: &str) {
        if script_id.is_empty() {
            return;
        }
        if self.mc_drawn {
            // Coalesce changes during an uninterrupted appearance. Keep both
            // the layers and the outfit caption on the same look until exit.
            self.pending_mc_script = Some(script_id.to_owned());
        } else if let Some(rn) = self.rust_nukumi.as_mut() {
            rn.note_script(script_id);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_rust_nukumi_for_test(&mut self, rn: RustNukumi) {
        self.rust_nukumi = Some(rn);
    }

    #[cfg(test)]
    pub(crate) fn rust_nukumi_look(&self) -> Option<crate::nukumi_outfit::Look> {
        self.rust_nukumi.as_ref().map(|r| r.look())
    }

    /// Show a language-leak motif (Chinese Panda or Korean Tiger) between the two for `panda::PANDA_FRAMES` frames.
    pub fn trigger_motif(&mut self, motif: crate::panda::LangMotif) {
        self.panda_motif = motif;
        self.panda_frames = crate::panda::PANDA_FRAMES;
    }

    /// Show the panda between the two for `panda::PANDA_FRAMES` frames (restarts if already up).
    pub fn trigger_panda(&mut self) {
        self.trigger_motif(crate::panda::LangMotif::China);
    }

    pub fn panda_visible(&self) -> bool {
        self.panda_frames > 0
    }

    pub fn set_lip(&mut self, lip: Option<(Arc<Vec<MouthSpan>>, u32)>) {
        self.lip = lip;
    }

    fn finish_frame(&mut self, buf: &[u8]) {
        if !self.mc_drawn {
            if let Some(script) = self.pending_mc_script.take() {
                self.note_script(&script);
            }
        }
        self.update_motion_metric(buf);
    }

    // Resolve the same switches used to paint the actors, before the mixer
    // commits a prepared line. A costume change takes effect between lines.
    pub(crate) fn prepare_cast(&mut self, frame: u64, hold: bool) {
        if self.cast_frame == Some(frame) { return; }
        self.cast_frame = Some(frame);
        if hold { return; }
        #[cfg(test)]
        let pinned = self.layout_pinned;
        #[cfg(not(test))]
        let pinned = false;
        if !pinned { self.layout_on = crate::layout::switch_on_now(); }
        self.fleet_on = crate::fleet::enabled(frame);
        self.rust_nukumi_off = rust_nukumi_off_now();
        let sea = self.sea().is_some();
        if let Some(rn) = self.rust_nukumi.as_mut() {
            rn.set_reporter_look(sea);
        }
    }

    fn sea(&self) -> Option<&'static [u8]> {
        crate::fleet::sea_set().filter(|_| self.fleet_on && self.layout_on)
    }

    pub(crate) fn speech_cast(&self) -> crate::air::SpeechCast {
        crate::air::SpeechCast {
            sea: self.sea().is_some(),
            local: !self.rust_nukumi_off && self.rust_nukumi.as_ref()
                .is_some_and(|rn| rn.look().key == "press_local"),
        }
    }

    pub fn step_and_render(
        &mut self,
        buf: &mut [u8],
        state: AirState,
        frame_idx: u64,
        active_speaker: &str,
        mouth_open: f32,
        cue: &SceneCue,
        overlay: Option<&SubtitleOverlay>,
        brain: &str,
    ) {
        self.mc_drawn = false;
        if state == AirState::NiceBoat {
            self.panda_frames = 0;
            self.panda_focus = 0.0;
            render_nice_boat(buf, frame_idx);
            self.finish_frame(buf);
            return;
        }

        let spk_trimmed = active_speaker.trim();
        if frame_idx % (FPS as u64) == 0 {
            self.mouth_split = crate::roles::mouth_split_on_now();
            #[cfg(test)]
            let pinned = self.avatar_pinned;
            #[cfg(not(test))]
            let pinned = false;
            if !pinned {
                self.avatar_on = crate::avatar::switch_on_now();
            }
            self.prepare_cast(frame_idx, false);
            #[cfg(test)]
            let sign_pinned = self.studio_sign_pinned;
            #[cfg(not(test))]
            let sign_pinned = false;
            if !sign_pinned {
                self.studio_sign_on = studio_sign_on_now();
            }
            #[cfg(test)]
            let sleep_pinned = self.night_sleep_pinned;
            #[cfg(not(test))]
            let sleep_pinned = false;
            if !sleep_pinned {
                self.night_sleep_on = night_sleep_on_now();
            }
        }
        for cmd in crate::avatar::drain() {
            self.avatars.apply(cmd);
        }
        let role = crate::roles::role_of(spk_trimmed);
        let mouths = crate::roles::mouths_for(role, self.mouth_split);
        let is_robo = mouths.robo;
        let is_nukumi = mouths.maru3;
        // Black Sheep speaks from its own PiP. Keep the guest voice, captions
        // and role, but never spawn the generic studio character or its exit.
        let in_pip = mouths.guest && spk_trimmed == crate::sheep_cover::SPEAKER;
        let is_guest = mouths.guest && !in_pip;
        let is_mc = mouths.mc;

        if in_pip {
            self.guest_name.clear();
            self.guest_gene_spec.clear();
            self.guest_hold_frames = 0;
            self.guest_presence = 0.0;
        } else if is_guest {
            self.guest_name = spk_trimmed.to_string();
            if !cue.gene_spec.is_empty() {
                self.guest_gene_spec = cue.gene_spec.clone();
            }
            self.guest_hold_frames = 75; // stay on stage ~2.5s after speaking
        } else if self.guest_hold_frames > 0 {
            self.guest_hold_frames -= 1;
        }
        let target_guest_p = if is_guest || self.guest_hold_frames > 0 {
            1.0
        } else {
            0.0
        };
        self.guest_presence += (target_guest_p - self.guest_presence) * 0.16;

        if cue.prop != PropKind::None {
            self.active_prop = cue.prop;
            self.prop_hold_frames = 90;
        } else if self.prop_hold_frames > 0 {
            self.prop_hold_frames -= 1;
        }
        let target_prop_p = if self.prop_hold_frames > 0 && self.guest_presence < 0.35 {
            1.0
        } else {
            0.0
        };
        self.prop_presence += (target_prop_p - self.prop_presence) * 0.14;

        // Smooth background theme interpolation
        let (tr, tg, tb) = match cue.theme {
            StageTheme::Kotatsu => (28.0, 20.0, 24.0),
            StageTheme::Cyber => (10.0, 24.0, 44.0),
            StageTheme::Ninkyo => (42.0, 12.0, 18.0),
            StageTheme::Breeze => (16.0, 22.0, 48.0),
        };
        self.bg_r += (tr - self.bg_r) * 0.08;
        self.bg_g += (tg - self.bg_g) * 0.08;
        self.bg_b += (tb - self.bg_b) * 0.08;

        // Actors hold their marks and face each other. The viewfinder pans to whoever is
        // speaking. The stage blocking rides the same camera and pushes in or pulls out.
        self.nukumi_x = NUKUMI_MARK_X;
        self.nukumi_y = FACING_Y;
        self.nukumi_scale = FACING_SCALE;
        self.robo_x = ROBO_MARK_X;
        self.robo_y = FACING_Y;
        self.robo_scale = FACING_SCALE;
        // A screen-fixed speaker does not move the camera onto an empty mark.
        let look_at = if in_pip || (role == crate::roles::Role::Mc && self.mouth_split) {
            self.camera_x
        } else if self.panda_frames > 0 {
            // The panda pops up between the two: the camera swings to the centre mark.
            GUEST_MARK_X
        } else if self.wide_lens_on && self.layout_on && cue.blocking == StageBlocking::Wide {
            // Keep both marks in the right-hand view when the speaker changes.
            GUEST_MARK_X
        } else if is_guest {
            GUEST_MARK_X
        } else if is_robo {
            ROBO_MARK_X
        } else {
            NUKUMI_MARK_X
        };
        self.camera_x += (look_at - self.camera_x) * CAMERA_EASE;
        let zoom_target = if self.panda_frames > 0 {
            ZOOM_PANDA
        } else {
            zoom_for_blocking(cue.blocking)
        };
        self.camera_zoom += (zoom_target - self.camera_zoom) * CAMERA_EASE;
        let focus_target = if self.panda_frames > 0 { 1.0 } else { 0.0 };
        self.panda_focus += (focus_target - self.panda_focus) * (CAMERA_EASE * 1.5);
        if self.panda_focus < 0.002 && focus_target == 0.0 {
            self.panda_focus = 0.0;
        }
        let pan = (CROP_CENTRE_X as f32 - self.camera_x).round() as i32;
        let blink = if self.night_sleep_on { (frame_idx % 90) >= 38 } else { (frame_idx % 96) >= 92 };

        if self.layout_on {
            // New layout: the studio (with its camera) moved to the right column; the centre is the gallery.
            self.render_new_layout(
                buf,
                frame_idx,
                state,
                is_nukumi,
                is_robo,
                is_guest,
                is_mc,
                mouth_open,
                cue,
                overlay,
                blink,
                pan,
                active_speaker,
                brain,
            );
            self.finish_frame(buf);
            return;
        }

        // 1-4b. The studio: backdrop, desk, Mac / PC (or their drawings), prop, guest, panda, then the lens zoom.
        self.draw_studio(
            buf, 0, 0, frame_idx, state, cue, pan, blink, is_nukumi, is_robo, is_guest, mouth_open,
        );
        paint_side_columns(buf);
        // Left column: the self-portrait panel (a cached picture; one row copy per frame, nothing parsed here).
        crate::selfportrait::draw_panel(buf, frame_idx);
        let (drama, _) = self.face_chords(state, is_mc, cue.mood);
        if let Some(rn) = self.rust_nukumi.as_mut() {
            if frame_idx % (FPS as u64) == 0 {
                self.drama_off = drama_off_now();
                self.line_act_off = line_act_off_now();
            }
            rn.set_chords(&drama);
            if !self.rust_nukumi_off {
                let (spans, t_ms): (&[MouthSpan], Option<u32>) = match self.lip.as_ref() {
                    Some((s, t)) if is_mc => (s.as_slice(), Some(*t)),
                    _ => (&[], None),
                };
                let lip = LipInput {
                    speaking: is_mc && self.lip.is_some(),
                    level: if is_mc { mouth_open } else { 0.0 },
                    spans,
                    t_ms,
                    mood: nukumi_mood_for(state, if self.night_sleep_on { ActingMood::SleepySink } else { cue.mood }),
                };
                self.mc_drawn = true;
                rn.step_and_draw(buf, rust_nukumi::BOX_X, rust_nukumi::BOX_Y, frame_idx, &lip);
            }
        }
        draw_thinking_columns(buf);
        draw_cb_lineup(buf, active_speaker, brain);

        // 5. BEEP glitch scanbars when 1kHz censor fires
        if state == AirState::Beep {
            for k in 0..5 {
                let gy = ((frame_idx * 37 + k * 131) % 440) as i32 + 20;
                fill_rect(buf, CROP_CENTRE_X - CROP_HALF_W, gy, CROP_HALF_W * 2, 3, [251, 191, 36], 95);
            }
        }

        // 6. Top-left LIVE/BEEP + active theme + blocking HUD pill
        let desk_line = desk_line_for(cue.theme);
        let (badge_bg, badge_txt) = if state == AirState::Beep {
            ([217, 119, 6], "BEEP")
        } else {
            ([220, 38, 38], "LIVE")
        };
        let hud_x = CROP_CENTRE_X - CROP_HALF_W + 14;
        fill_rect(buf, hud_x, 18, 88, 32, badge_bg, 240);
        draw_ascii(buf, hud_x + 16, 26, 2, badge_txt, [255, 255, 255]);
        let hud_tag = if cue.blocking == StageBlocking::Standard {
            cue.theme.as_str().to_ascii_uppercase()
        } else {
            format!(
                "{}-{}",
                cue.theme.as_str().to_ascii_uppercase(),
                cue.blocking.as_str().to_ascii_uppercase()
            )
        };
        let pill_w = (hud_tag.len() as i32 * 13 + 22).max(120);
        fill_rect(buf, hud_x + 96, 18, pill_w, 32, [15, 23, 42], 215);
        if self.studio_sign_on {
            draw_static_split_flap_strip(buf, hud_x + 106, 22, &hud_tag, desk_line);
        } else {
            draw_ascii(buf, hud_x + 108, 26, 2, &hud_tag, desk_line);
        }
        if left_status_on() {
            draw_llm_panel(buf, &llm_panel_snapshot(), frame_idx);
        }

        // 7. Subtitle card (collision-safe lower third `y = 526..678`)
        let accent = if state == AirState::Beep {
            [251, 191, 36]
        } else {
            desk_line
        };
        let card_x = CROP_CENTRE_X - CROP_HALF_W;
        let card_w = CROP_HALF_W * 2;
        fill_rect(buf, card_x, 526, card_w, 152, [12, 16, 28], 232);
        fill_rect(buf, card_x, 526, 8, 152, accent, 255);
        if let Some(ov) = overlay {
            for oy in 0..ov.height.min(148) {
                for ox in 0..ov.width.min((card_w - 8) as usize) {
                    let s = (oy * ov.width + ox) * 3;
                    let (r, g, b) = (ov.rgb[s], ov.rgb[s + 1], ov.rgb[s + 2]);
                    let a = r.max(g).max(b);
                    if a > 8 {
                        blend_px(buf, card_x + 8 + ox as i32, 528 + oy as i32, [r, g, b], a);
                    }
                }
            }
        }

        self.finish_frame(buf);
    }

    /// The studio picture (T-45: also the RIGHT column). `dx` slides the whole set sideways (0 = the old centre band
    /// x 437..843); `col0` is the first screen column the full-width fills paint (0 = the whole frame, as before).
    /// The same code draws both places, so pan, zoom, desk, guest, prop, panda and the avatars behave identically.
    #[allow(clippy::too_many_arguments)]
    fn draw_studio(
        &mut self,
        buf: &mut [u8],
        dx: i32,
        col0: i32,
        frame_idx: u64,
        state: AirState,
        cue: &SceneCue,
        pan: i32,
        blink: bool,
        is_nukumi: bool,
        is_robo: bool,
        is_guest: bool,
        mouth_open: f32,
    ) {
        let view_dx = dx;
        // Render the right-hand stage further left in the source when pulling
        // back. The viewfinder returns it to its fixed column after sampling.
        let overscan = self.viewfinder_overscan(view_dx);
        let dx = view_dx - overscan;
        let col0 = col0 - overscan;
        // 1. Render living themed background + particles + spotlight cone
        render_themed_backdrop(
            buf,
            frame_idx,
            (self.bg_r, self.bg_g, self.bg_b),
            cue.theme,
            state,
            CROP_CENTRE_X + dx,
            pan,
            col0,
        );

        let sign_state = if self.night_sleep_on && state != AirState::Beep {
            StudioSignState::NightSleep
        } else {
            StudioSignState::resolve(
                state,
                cue.mood,
                is_nukumi || is_robo,
                is_guest,
                self.guest_presence,
                &self.guest_name,
                &self.guest_gene_spec,
            )
        };
        if self.studio_sign_on {
            let band_x0 = CROP_CENTRE_X + dx - CROP_HALF_W;
            let band_x1 = CROP_CENTRE_X + dx + CROP_HALF_W;
            let stage_cx = view_x(GUEST_MARK_X, self.camera_x) + dx;
            let in_tame = sign_state.is_tame_pinspot();
            if self.was_in_tame && !in_tame && sign_state != StudioSignState::OnAirStandby {
                self.tame_release_frames = 24;
            } else if self.tame_release_frames > 0 {
                self.tame_release_frames -= 1;
            }
            self.was_in_tame = in_tame;

            draw_theater_hardwood_floor(buf, band_x0, band_x1, 440, 468, self.camera_x);
            draw_background_main_shows(buf, stage_cx, band_x0, band_x1, frame_idx);
            draw_zenza_mekuri_and_maki_cue(buf, band_x0, band_x1, sign_state, frame_idx);
            let dry_ice_on = !in_tame && sign_state.has_dry_ice_smoke();
            if !in_tame && sign_state.is_festive() {
                draw_showbiz_searchlights(buf, band_x0, band_x1, frame_idx);
            }
            if dry_ice_on {
                draw_showbiz_hero_spotlight(buf, stage_cx, band_x0, band_x1, frame_idx);
                draw_showbiz_laser_beams(buf, band_x0, band_x1, frame_idx);
            }
            draw_showbiz_curtain_valance(buf, band_x0, band_x1, frame_idx);
            draw_studio_audience_gallery(buf, band_x0, band_x1, 468, sign_state, frame_idx);
            let toks_snap = CHAR_TOK_S.lock().map(|g| *g).unwrap_or([0.0; 3]);
            let live_pts = (((toks_snap[0] + toks_snap[1]) * 42.0) as u32
                + (sign_state.zabuton_count() as u32) * 1150)
                .min(9999);
            if sign_state == StudioSignState::NightSleep {
                self.kusudama_frames = 0;
                self.tame_release_frames = 0;
            } else if !in_tame
                && (sign_state == StudioSignState::Kusudama
                    || (sign_state.zabuton_count() >= 6 && sign_state.is_festive())
                    || (live_pts >= 9000 && sign_state.is_festive()))
            {
                self.kusudama_frames = self.kusudama_frames.max(90);
            } else if self.kusudama_frames > 0 {
                self.kusudama_frames -= 1;
            }
            let kusudama_open = !in_tame && self.kusudama_frames > 0;
            if sign_state == StudioSignState::NightSleep {
                draw_night_sleep_bedside_veil(buf, stage_cx, band_x0, band_x1, frame_idx);
            } else if in_tame {
                draw_theater_blackout_pinspot(buf, stage_cx, band_x0, band_x1, frame_idx);
            } else if self.tame_release_frames > 0 {
                draw_theater_house_swell(buf, band_x0, band_x1, self.tame_release_frames);
            }
            if !in_tame && (sign_state.is_festive() || kusudama_open) {
                draw_showbiz_mirrorball(buf, stage_cx, band_x0, band_x1, frame_idx);
                draw_showbiz_confetti(buf, band_x0, band_x1, frame_idx, kusudama_open);
            }
            self.flap_marquee.set_centered(sign_state.label(), frame_idx);
            let score_line = format_studio_scoreboard_line(
                sign_state,
                toks_snap[0],
                toks_snap[1],
                frame_idx,
            );
            self.flap_scoreboard.set_centered(&score_line, frame_idx);
            if matches!(sign_state, StudioSignState::Jackpot | StudioSignState::BestTen) {
                draw_vegas_jackpot_wheels(buf, stage_cx, 88, band_x0, band_x1, frame_idx);
            }
            if dry_ice_on || kusudama_open {
                draw_dry_ice_floor_smoke(buf, band_x0, band_x1, 468, frame_idx);
            }
            if kusudama_open {
                draw_kusudama_and_taremaku(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
            draw_studio_cue_sign(
                buf,
                stage_cx,
                88,
                band_x0,
                band_x1,
                sign_state,
                &self.flap_marquee,
                &self.flap_scoreboard,
                frame_idx,
            );
            if sign_state == StudioSignState::Zukkoke {
                draw_kanedarai_drop(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
            if sign_state == StudioSignState::Harisen {
                draw_giant_harisen_smack(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
            if sign_state == StudioSignState::BonMawari {
                draw_bon_mawari_turntable(buf, band_x0, band_x1, 465, frame_idx);
            }
            if sign_state == StudioSignState::Eyecatch {
                draw_showbiz_eyecatch_card(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
            if sign_state == StudioSignState::RescueSwing {
                draw_bandmaster_rescue_lifebuoy(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
            if sign_state == StudioSignState::CurtainCall {
                draw_curtain_call_ensemble(buf, stage_cx, band_x0, band_x1, frame_idx);
            }
        }

        let fleet_on = self.fleet_on;
        let studio_left = CROP_CENTRE_X - CROP_HALF_W + dx;
        let sea = self.sea();
        if fleet_on && sea.is_none() {
            crate::fleet::star_chart(buf, frame_idx, studio_left);
        }

        // Studio desk
        fill_rect(buf, col0, 470, WIDTH as i32 - col0, 250, [20, 24, 38], 228);
        let desk_line = desk_line_for(cue.theme);
        fill_rect(buf, 160 + pan + dx, 468, 960, 4, desk_line, 255);
        for mark in 0..9 {
            fill_rect(buf, 220 + pan + dx + mark * 100, 472, 2, 16, desk_line, 160);
        }
        if self.studio_sign_on {
            let band_x0 = CROP_CENTRE_X + dx - CROP_HALF_W;
            let band_x1 = CROP_CENTRE_X + dx + CROP_HALF_W;
            draw_desk_footlights(
                buf,
                view_x(GUEST_MARK_X, self.camera_x) + dx,
                466,
                sign_state,
                frame_idx,
            );
            draw_zabuton_stack(buf, band_x0, band_x1, 466, sign_state);
        }

         // 2. Render ぬくみ on her mark. During CurtainCall, the whole company bows in unison!
        let company_bow_dy = if self.studio_sign_on && sign_state == StudioSignState::CurtainCall {
            let phase = ((frame_idx % 48) as f32 / 48.0) * std::f32::consts::PI;
            (phase.sin() * 16.0) as i32
        } else {
            0
        };
        let nx = view_x(self.nukumi_x, self.camera_x) + dx;
        let ny = self.nukumi_y as i32 + company_bow_dy;
        // T-43: a figure that became its partner's drawing is blitted from its cached sprite instead.
        let avatar_live = self.avatar_on && self.avatars.any();
        let jaw_target = if avatar_live {
            let (spans, t_ms): (&[MouthSpan], Option<u32>) = match self.lip.as_ref() {
                Some((s, t)) => (s.as_slice(), Some(*t)),
                None => (&[], None),
            };
            crate::avatar::mouth_target(true, spans, t_ms, mouth_open)
        } else {
            0.0
        };
        let rx = view_x(self.robo_x, self.camera_x) + dx;
        let ry = self.robo_y as i32 + company_bow_dy;
        let mac_avatar = !fleet_on
            && avatar_live
            && self.avatars.draw(
                buf,
                Who::Mac,
                nx,
                ny,
                self.nukumi_scale * MAC_SIZE_BOOST,
                if is_nukumi { 255 } else { 215 },
                if is_nukumi { jaw_target } else { 0.0 },
            );
        let eff_cast_mood = if self.night_sleep_on { ActingMood::SleepySink } else { cue.mood };
        if !fleet_on && !mac_avatar {
            draw_nukumi(
                buf,
                nx,
                ny,
                self.nukumi_scale,
                is_nukumi || self.night_sleep_on,
                blink,
                if is_nukumi { mouth_open } else { 0.0 },
                eff_cast_mood,
                frame_idx,
                fleet_on,
            );
        }
        if let Some(t) = crate::selfportrait::mac_typing(std::time::Instant::now()) {
            draw_mac_typing(buf, nx, ny, self.nukumi_scale, t.keys, t.at.elapsed().as_millis() as u64, frame_idx);
        }

        // 3. Render ロボアンカ with spring scale, ColdData HUD visor & audio equalizer
        let pc_avatar = !fleet_on
            && avatar_live
            && self.avatars.draw(
                buf,
                Who::Pc,
                rx,
                ry,
                self.robo_scale,
                255,
                if is_robo { jaw_target } else { 0.0 },
            );
        if !fleet_on && !pc_avatar {
            let mut sleepy_cue_buf;
            let eff_robo_cue = if self.night_sleep_on {
                sleepy_cue_buf = cue.clone();
                sleepy_cue_buf.mood = ActingMood::SleepySink;
                &sleepy_cue_buf
            } else {
                cue
            };
            draw_robo_anka(
                buf,
                rx,
                ry,
                self.robo_scale,
                is_robo,
                blink,
                mouth_open,
                state,
                eff_robo_cue,
                frame_idx,
                fleet_on,
            );
        }
        // This plate already includes both hulls. Place it and the live faces
        // behind props and guests, before the existing lens and the HUD.
        if let Some(photo) = sea {
            self.draw_fleet_reference(
                buf, dx, company_bow_dy, frame_idx, blink, is_nukumi, is_robo,
                mouth_open, state, cue, eff_cast_mood, Some(photo),
            );
        }
        if self.night_sleep_on && self.studio_sign_on {
            let band_x0 = CROP_CENTRE_X + dx - CROP_HALF_W;
            let band_x1 = CROP_CENTRE_X + dx + CROP_HALF_W;
            draw_sleepy_cast_zzz(buf, nx, ny, rx, ry, band_x0, band_x1, frame_idx);
        }

        // 4. Render Center Prop Actor OR Summoned Guest Actor (sliding in from top/bottom wing!)
        if self.prop_presence > 0.05 {
            let py = 452 + ((1.0 - self.prop_presence) * 90.0) as i32;
            draw_desk_prop(
                buf,
                view_x(GUEST_MARK_X, self.camera_x) + dx,
                py,
                self.active_prop,
                frame_idx,
            );
        }
        if self.guest_presence > 0.04 && !self.guest_name.is_empty() {
            let gy = 308 - ((1.0 - self.guest_presence) * 260.0) as i32 + company_bow_dy;
            let gx = view_x(GUEST_MARK_X, self.camera_x) + dx;
            let g_scale = 0.78 + 0.12 * self.guest_presence;
            if crate::house_band::is_house_band(&self.guest_name) {
                let (spans, t_ms): (&[MouthSpan], Option<u32>) = match self.lip.as_ref() {
                    Some((s, t)) if is_guest => (s.as_slice(), Some(*t)),
                    _ => (&[], None),
                };
                let band_open = crate::avatar::mouth_target(is_guest, spans, t_ms, mouth_open)
                    .max(if is_guest { mouth_open } else { 0.0 });
                draw_house_band_actor(
                    buf,
                    gx,
                    gy,
                    if self.wide_lens_on { g_scale * 0.15 } else { g_scale },
                    &self.guest_gene_spec,
                    is_guest,
                    blink,
                    band_open,
                    cue.mood,
                    frame_idx,
                );
            } else {
                let gene = ActorGene::from_name_and_spec(&self.guest_name, &self.guest_gene_spec);
                draw_guest_actor(
                    buf,
                    gx,
                    gy,
                    g_scale,
                    &gene,
                    is_guest,
                    blink,
                    mouth_open,
                    cue.mood,
                    frame_idx,
                );
            }
        }

        // 4b. Language-leak motif between the two (Chinese panda / Korean folk tiger): on the desk at the centre mark,
        // drawn before the zoom so it pans and zooms with the set.
        if self.panda_frames > 0 {
            let fade = crate::panda::fade_for(self.panda_frames);
            self.panda_anchor = ((view_x(GUEST_MARK_X, self.camera_x) + dx) as f32, PANDA_FOCUS_Y);
            crate::panda::draw_motif(
                buf,
                view_x(GUEST_MARK_X, self.camera_x) + dx,
                468,
                0.82,
                frame_idx,
                fade,
                self.panda_motif,
            );
            self.panda_frames -= 1;
        }

        // The viewfinder is the centre band. Pan already slid the set; zoom resamples
        // that picture. Spill is covered, then the thinking columns and the HUD sit in
        // screen space so they do not pan or zoom.
        self.apply_viewfinder_zoom(buf, view_dx, overscan);
        if fleet_on && sea.is_none() {
            self.draw_fleet_reference(
                buf, view_dx, company_bow_dy, frame_idx, blink, is_nukumi, is_robo,
                mouth_open, state, cue, eff_cast_mood, None,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_fleet_reference(
        &self,
        buf: &mut [u8],
        view_dx: i32,
        bow_y: i32,
        frame_idx: u64,
        blink: bool,
        is_nukumi: bool,
        is_robo: bool,
        mouth_open: f32,
        state: AirState,
        cue: &SceneCue,
        mac_mood: ActingMood,
        photo: Option<&[u8]>,
    ) {
        // In the ensemble shot the photographic center is fixed. On a speaker
        // pan, move the whole reference to that face without changing its shape.
        let pan = (self.camera_x - GUEST_MARK_X) / (ROBO_MARK_X - GUEST_MARK_X);
        let center = CROP_CENTRE_X + view_dx;
        let (frame, mac, pc) = if let Some(rgb) = photo {
            // Anchor the eyes to the photographed bows. Compensate for the
            // pull-back so even the wide shot covers the entire camera crop.
            let scale = 0.47 / self.camera_zoom.min(1.48);
            let frame = crate::fleet::ReferenceFrame::sea(center, pan, scale);
            frame.paint_sea(buf, rgb);
            (frame, (332., 399., 1.62), (797., 369., 1.61))
        } else {
            let reference_pan = 576.0 + pan * if pan < 0.0 { 83.0 } else { 129.0 };
            let frame = crate::fleet::ReferenceFrame::new(
                center, CROP_HALF_W, reference_pan, self.camera_zoom / ZOOM_PULL, bow_y,
            );
            frame.draw(buf);
            (frame, (422., 263., 142.0 / 144.0), (619., 277., 171.0 / 132.0))
        };
        let mac_face = frame.scale * mac.2;
        let mac_cast = mac_face / 0.88;
        let nx = frame.x(mac.0) + 72.0 * mac_face - 57.0 * mac_cast;
        let ny = frame.y(mac.1) - 33.0 * mac_face - 47.0 * mac_cast;
        draw_nukumi(
            buf, nx.round() as i32, ny.round() as i32, mac_cast / MAC_SIZE_BOOST,
            is_nukumi || self.night_sleep_on, blink,
            if is_nukumi { mouth_open } else { 0.0 }, mac_mood, frame_idx, true,
        );

        let pc_face = frame.scale * pc.2;
        let pc_cast = pc_face / 0.94;
        let rx = frame.x(pc.0) + 66.0 * pc_face + 60.0 * pc_cast;
        let ry = frame.y(pc.1) - 24.0 * pc_face - 51.0 * pc_cast;
        let mut sleepy_cue;
        let pc_cue = if self.night_sleep_on {
            sleepy_cue = cue.clone();
            sleepy_cue.mood = ActingMood::SleepySink;
            &sleepy_cue
        } else {
            cue
        };
        draw_robo_anka(
            buf, rx.round() as i32, ry.round() as i32, pc_cast, is_robo, blink,
            mouth_open, state, pc_cue, frame_idx, true,
        );
    }

    /// T-45: left = live code, centre = artefacts, right = Mac & PC, MC pops up in the centre.
    #[allow(clippy::too_many_arguments)]
    fn render_new_layout(
        &mut self,
        buf: &mut [u8],
        frame_idx: u64,
        state: AirState,
        is_nukumi: bool,
        is_robo: bool,
        is_guest: bool,
        is_mc: bool,
        mouth_open: f32,
        cue: &SceneCue,
        overlay: Option<&SubtitleOverlay>,
        blink: bool,
        pan: i32,
        active_speaker: &str,
        brain: &str,
    ) {
        use crate::layout::{self, CENTRE_W, MC_SCALE};

        // RIGHT column: today's studio, drawn by the same code with a sideways offset (desk, camera pan and
        // zoom, guest, prop, panda, Mac and PC or their drawings). It goes first so that whatever spills out of
        // the column is wiped by the flat sides below. The old centre is no longer drawn, so this nets out.
        self.draw_studio(
            buf,
            layout::STUDIO_DX,
            layout::BACKDROP_COL0,
            frame_idx,
            state,
            cue,
            pan,
            blink,
            is_nukumi,
            is_robo,
            is_guest,
            mouth_open,
        );
        // Flat sides: everything left of the studio, and the thin gutters beside it.
        fill_rect(buf, 0, 0, layout::STUDIO_X0, HEIGHT as i32, SIDE_FILL, 255);
        fill_rect(buf, layout::STUDIO_X1, 0, WIDTH as i32 - layout::STUDIO_X1, HEIGHT as i32, SIDE_FILL, 255);
        if state == AirState::Beep {
            for k in 0..5 {
                let gy = ((frame_idx * 37 + k * 131) % 440) as i32 + 20;
                fill_rect(buf, layout::STUDIO_X0, gy, CENTRE_W, 3, [251, 191, 36], 95);
            }
        }
        // The M1 status display (meter, JST clock, build stamp) is drawn later by `m1_meter::draw`, exactly as
        // before. Keep what is under it flat, as it was in the old right column, so its pixels do not change.
        layout::flatten_under_m1_status(buf);
        layout::fill_gallery(buf);

        // Keep the code fuse and centre canvas, retire the left source view.
        if crate::selfportrait::is_big_scroll() {
            crate::selfportrait::draw_code_column(buf, frame_idx);
        }
        let live_canvas = crate::browser_src::blit(buf);
        if !live_canvas {
            crate::selfportrait::draw_artifacts(buf);
        }

        draw_thinking_columns(buf);

        // The popup stays in the studio column. Mirror its travel for the left reporter, never her artwork or type.
        let (drama, drama_shows) = self.face_chords(state, is_mc, cue.mood);
        if let Some(rn) = self.rust_nukumi.as_mut() {
            if frame_idx % (FPS as u64) == 0 {
                self.drama_off = drama_off_now();
                self.line_act_off = line_act_off_now();
            }
            rn.set_chords(&drama);
            if !self.rust_nukumi_off {
                let (spans, t_ms): (&[MouthSpan], Option<u32>) = match self.lip.as_ref() {
                    Some((s, t)) if is_mc => (s.as_slice(), Some(*t)),
                    _ => (&[], None),
                };
                let lip = LipInput {
                    speaking: is_mc && self.lip.is_some(),
                    level: if is_mc { mouth_open } else { 0.0 },
                    spans,
                    t_ms,
                    mood: nukumi_mood_for(state, if self.night_sleep_on { ActingMood::SleepySink } else { cue.mood }),
                };
                // She also comes up for a Myna verdict and stays while it shows on her face, so a
                // reaction she never voices is still seen.
                self.mc_popup.tick(is_mc || drama_shows, t_ms, frame_idx);
                // Keep lip-sync running even while she is off-screen.
                let vis = self.mc_popup.visual();
                let west = rn.look().key == "press_west";
                let mc_w = (crate::rust_nukumi::SPRITE_W as f32 * MC_SCALE).round() as i32;
                let mut bx_f = layout::mc_box_x_f32(vis);
                if west {
                    bx_f = (layout::STUDIO_X0 + layout::STUDIO_X1 - mc_w) as f32 - bx_f;
                }
                let (bx, by) = (bx_f.round() as i32, layout::MC_PARK_Y);
                // ④ 間: one last look at the lens as she starts to leave.
                rn.set_leaving(self.mc_popup.leaving());
                // step() returns the un-shifted origin; subpixel sway, head tilt and breath are applied inside draw_ex.
                let (_ox, _oy, blink_v) = rn.step(frame_idx, &lip, bx, by);
                rn.set_subpixel_offset(bx_f - bx as f32, 0.0);
                if !self.mc_popup.hidden() {
                    self.mc_drawn = true;
                    let clip = layout::mc_clip();
                    rn.draw_ex(buf, _ox, _oy, MC_SCALE, blink_v, rn.brow(), false, Some(clip));
                    let look = rn.look();
                    // The caption band keeps the right column's own edges (as when she stood still); it is as wide as
                    // the column and centred over her, so it wipes in and out at the column edge with her slide.
                    let cclip = layout::caption_clip();
                    let cap_x = bx + mc_w / 2 - (cclip.1 - cclip.0) / 2;
                    layout::draw_caption_for(buf, cap_x, by, cclip.0, cclip.1, look.name, look.name_en);
                }
            }
        }

        // Machine specs under Mac and PC, on top of the MC if she overlaps them.
        self.draw_character_specs(buf, layout::STUDIO_DX, is_nukumi, is_robo);
        // Floating 64-char English register bubbles above Mac and PC heads (rowots big_scroll mode).
        self.draw_head_registers(buf, layout::STUDIO_DX);

        // Roster and Japanese subtitle sit on top of the MC (P: 字幕は今の場所のまま).
        draw_cb_lineup(buf, active_speaker, brain);

        // Current coding challenge. Both languages share the space above the flash captions.
        draw_coop_topic(buf);
        // Top of the right column (under JST clock): cumulative LLM output tokens + SwitchBot live power (W).
        draw_telemetry_bar(buf, self.studio_sign_on);

        let _ = state;
        let desk_line = desk_line_for(cue.theme);
        if left_status_on() {
            draw_llm_panel(buf, &llm_panel_snapshot(), frame_idx);
        }

        // Japanese subtitle card stays at y 526..678, drawn last so the popping MC and the artefacts sit under it.
        // In rowots `big_scroll` mode, rely on Japanese TTS + top English flash subtitles and keep the bottom clean.
        if !crate::selfportrait::is_big_scroll() {
            let accent = if state == AirState::Beep {
                [251, 191, 36]
            } else {
                desk_line
            };
            let card_x = CROP_CENTRE_X - CROP_HALF_W;
            let card_w = CROP_HALF_W * 2;
            fill_rect(buf, card_x, 526, card_w, 152, [12, 16, 28], 232);
            fill_rect(buf, card_x, 526, 8, 152, accent, 255);
            if let Some(ov) = overlay {
                for oy in 0..ov.height.min(148) {
                    for ox in 0..ov.width.min((card_w - 8) as usize) {
                        let s = (oy * ov.width + ox) * 3;
                        let (r, g, b) = (ov.rgb[s], ov.rgb[s + 1], ov.rgb[s + 2]);
                        let a = r.max(g).max(b);
                        if a > 8 {
                            blend_px(buf, card_x + 8 + ox as i32, 528 + oy as i32, [r, g, b], a);
                        }
                    }
                }
            } else if live_canvas && state == AirState::Live && !self.night_sleep_on {
                if let Some(seconds) = self.viewing_seconds {
                    use crate::nukumi_outfit::{draw_ui_text_cjk, text_width_cjk};
                    for (y, text, colour) in [
                        (562, "完成作品を鑑賞中", [237, 248, 255]),
                        (605, format!("残り {seconds} 秒").as_str(), [101, 235, 202]),
                    ] {
                        let x = CROP_CENTRE_X - text_width_cjk(text) / 2;
                        draw_ui_text_cjk(buf, WIDTH as i32, HEIGHT as i32, x, y, text, colour, None);
                    }
                }
            }
        }
    }

    /// Where a point of the studio picture ends up on screen after the lens zoom of `apply_viewfinder_zoom`.
    fn zoomed_x(&self, dx: i32, x: i32) -> i32 {
        let zoom = self.camera_zoom;
        if (zoom - ZOOM_NEUTRAL).abs() < 0.0005 {
            return x;
        }
        let f = self.panda_focus.clamp(0.0, 1.0);
        let cx = CROP_CENTRE_X + dx;
        let ax = cx as f32 + (self.panda_anchor.0 - cx as f32) * f;
        (ax + (x as f32 - ax) * zoom).round() as i32
    }

    /// Caption under each character in the right column: the full model name with its quant (P 12/6 9:40), the machine
    /// spec (P 12/5: `M6 Mac mini 32GB` / `32GB RAM Gefo4060`) and the tokens-per-second line. Drawn after the MC and the
    /// zoom, so it is always readable, follows the figure sideways through pan and zoom, and is cut at the column edges
    /// together with the figure it belongs to. The model line is wide (367 of 406 px), so while the figure is in the
    /// column it is kept inside the column. When the two captions would run into each other, only one is drawn: the one
    /// whose figure is in the column, else the speaker's, else the one nearer the middle of the column.
    fn draw_character_specs(&self, buf: &mut [u8], dx: i32, mac_speaks: bool, pc_speaks: bool) {
        let clip = (crate::layout::STUDIO_X0, crate::layout::STUDIO_X1);
        let toks = CHAR_TOK_S.lock().map(|g| *g).unwrap_or([0.0; 3]);
        let ttfts = CHAR_TTFT_MS.lock().map(|g| *g).unwrap_or([0.0; 3]);
        let (mac_model, pc_model) = cb_models();
        let mc_cpu_model = cb_mc_model();
        let width = crate::nukumi_outfit::text_width_cjk;
        let keep_in = |cx: i32, w: i32| -> i32 {
            let x = cx - w / 2;
            if cx >= clip.0 && cx < clip.1 { x.clamp(clip.0 + 2, (clip.1 - 2 - w).max(clip.0 + 2)) } else { x }
        };
        let pc_spec_shown = if mc_cpu_model.is_empty() { CB_PC_SPEC } else { "Geforce4060 8GB" };
        // (who, centre x, model, model x, spec, speed line, extent x0..x1)
        let mut caps: Vec<(Who, i32, &str, i32, &str, Option<String>, i32, i32)> = Vec::new();
        for (who, world_x, model, spec, tok, ttft) in [
            (Who::Mac, self.nukumi_x, mac_model.as_str(), CB_MAC_SPEC, toks[0], ttfts[0]),
            (Who::Pc, self.robo_x, pc_model.as_str(), pc_spec_shown, toks[1], ttfts[1]),
        ] {
            let cx = self.zoomed_x(dx, view_x(world_x, self.camera_x) + dx);
            let mw = width(model);
            let mx = keep_in(cx, mw);
            let sw = width(spec);
            let sx = keep_in(cx, sw);
            let speed = char_speed_line(tok, ttft);
            let mut x0 = mx.min(sx);
            let mut x1 = (mx + mw).max(sx + sw);
            if let Some(ref sp) = speed {
                let tw = width(sp);
                let tx = keep_in(cx, tw);
                x0 = x0.min(tx);
                x1 = x1.max(tx + tw);
            }
            caps.push((who, cx, model, mx, spec, speed, x0, x1));
        }
        let inside = |c: &(Who, i32, &str, i32, &str, Option<String>, i32, i32)| c.1 >= clip.0 && c.1 < clip.1;
        if caps.len() == 2 && caps[0].6 < caps[1].7 + 6 && caps[1].6 < caps[0].7 + 6 {
            let mid = (clip.0 + clip.1) / 2;
            let keep_mac = if inside(&caps[0]) != inside(&caps[1]) {
                inside(&caps[0])
            } else if mac_speaks != pc_speaks {
                mac_speaks
            } else {
                (caps[0].1 - mid).abs() <= (caps[1].1 - mid).abs()
            };
            caps.retain(|c| (c.0 == Who::Mac) == keep_mac);
        }
        // Spec and speed line centre on the figure; kept inside the column (like the model line) while the figure is in it.
        for (who, cx, model, mx, spec, speed, _, _) in caps {
            crate::nukumi_outfit::draw_ui_text_clip(
                buf,
                WIDTH as i32,
                HEIGHT as i32,
                mx,
                MODEL_LABEL_Y,
                model,
                who.name_colour(),
                Some([10, 10, 14]),
                clip,
            );
            let w = width(spec);
            crate::nukumi_outfit::draw_ui_text_clip(
                buf,
                WIDTH as i32,
                HEIGHT as i32,
                keep_in(cx, w),
                SPEC_LABEL_Y,
                spec,
                who.name_colour(),
                Some([10, 10, 14]),
                clip,
            );
            if let Some(t) = speed {
                let tw = width(&t);
                let tx = keep_in(cx, tw);
                if self.studio_sign_on {
                    draw_split_flap_plaque_bg(buf, tx - 4, TOK_S_LABEL_Y - 1, tw + 8, crate::nukumi_outfit::GLYPH_CELL as i32 + 2, clip);
                }
                crate::nukumi_outfit::draw_ui_text_clip(
                    buf,
                    WIDTH as i32,
                    HEIGHT as i32,
                    tx,
                    TOK_S_LABEL_Y,
                    &t,
                    who.name_colour(),
                    Some([10, 10, 14]),
                    clip,
                );
                if self.studio_sign_on {
                    let hinge_y = TOK_S_LABEL_Y + (crate::nukumi_outfit::GLYPH_CELL as i32) / 2;
                    let hx0 = (tx - 4).max(clip.0);
                    let hx1 = (tx + tw + 4).min(clip.1);
                    if hx1 > hx0 {
                        fill_rect(buf, hx0, hinge_y, hx1 - hx0, 1, [8, 10, 16], 165);
                    }
                }
            }
            if who == Who::Pc && !mc_cpu_model.is_empty() && !crate::selfportrait::is_big_scroll() {
                let cpu_label = format!("CPU: {mc_cpu_model}");
                let ram_label = "32GB RAM";
                let cpu_speed = char_speed_line(toks[2], ttfts[2]);
                let cw = width(&cpu_label);
                let rw = width(ram_label);
                let sw_cpu = cpu_speed.as_deref().map(width).unwrap_or(0);
                let box_w = cw.max(rw).max(sw_cpu);
                let box_h = if cpu_speed.is_some() { 66 } else { 44 };
                let cx_box = keep_in(cx, box_w);
                let y = PC_CPU_MODEL_Y;
                fill_rect(buf, (cx_box - 6).max(clip.0), y - 2, (box_w + 12).min(clip.1 - clip.0), box_h, [12, 16, 28], 195);
                crate::nukumi_outfit::draw_ui_text_clip(
                    buf,
                    WIDTH as i32,
                    HEIGHT as i32,
                    keep_in(cx, cw),
                    y,
                    &cpu_label,
                    [165, 243, 252],
                    Some([10, 10, 14]),
                    clip,
                );
                crate::nukumi_outfit::draw_ui_text_clip(
                    buf,
                    WIDTH as i32,
                    HEIGHT as i32,
                    keep_in(cx, rw),
                    y + 22,
                    ram_label,
                    [165, 243, 252],
                    Some([10, 10, 14]),
                    clip,
                );
                if let Some(ref sp_cpu) = cpu_speed {
                    crate::nukumi_outfit::draw_ui_text_clip(
                        buf,
                        WIDTH as i32,
                        HEIGHT as i32,
                        keep_in(cx, sw_cpu),
                        y + 44,
                        sp_cpu,
                        [165, 243, 252],
                        Some([10, 10, 14]),
                        clip,
                    );
                }
            }
        }
    }

    /// Floating 64-char English register thought bubbles above Mac (`W_REGISTER`) and PC (`R_REGISTER`).
    fn draw_head_registers(&self, buf: &mut [u8], dx: i32) {
        if !crate::selfportrait::is_big_scroll() {
            return;
        }
        let (r_reg, w_reg) = crate::selfportrait::registers();
        if r_reg.is_empty() && w_reg.is_empty() {
            return;
        }
        let _ = dx;
        const Y0: i32 = 40;
        const BOX_W: i32 = 200;
        const PAD_X: i32 = 5;
        const LINE_H: i32 = 18;
        const MAX_ROWS: usize = 5;
        let max_w = BOX_W - PAD_X * 2;

        let bubbles: [(i32, &str, &str, [u8; 3]); 2] = [
            (crate::layout::STUDIO_X0 + 1, "W_REGISTER", &w_reg, [255, 214, 102]),
            (crate::layout::STUDIO_X0 + 205, "R_REGISTER", &r_reg, [103, 232, 249]),
        ];
        for (bx, tag, body, accent) in bubbles {
            let shown = if body.is_empty() { "(empty)" } else { body };
            let text_col = if body.is_empty() { [130, 140, 158] } else { [240, 244, 252] };
            let rows = wrap_words(shown, max_w, MAX_ROWS, crate::nukumi_outfit::text_width);
            let box_h = 22 + rows.len().max(1) as i32 * LINE_H + 6;

            // Semi-transparent dark thought plate + coloured 2px border
            fill_rect(buf, bx, Y0, BOX_W, box_h, [12, 16, 28], 224);
            fill_rect(buf, bx, Y0, BOX_W, 2, accent, 255);
            fill_rect(buf, bx, Y0 + box_h - 2, BOX_W, 2, accent, 255);
            fill_rect(buf, bx, Y0, 2, box_h, accent, 255);
            fill_rect(buf, bx + BOX_W - 2, Y0, 2, box_h, accent, 255);
            // Thought-bubble dots floating toward the character's head
            let dot_x = bx + BOX_W / 2;
            fill_rect(buf, dot_x - 3, Y0 + box_h + 3, 6, 6, accent, 210);
            fill_rect(buf, dot_x - 2, Y0 + box_h + 12, 4, 4, accent, 180);

            crate::nukumi_outfit::draw_ui_text(
                buf,
                WIDTH as i32,
                HEIGHT as i32,
                bx + PAD_X,
                Y0 + 2,
                tag,
                accent,
                Some([8, 10, 18]),
            );
            for (i, row) in rows.iter().enumerate() {
                crate::nukumi_outfit::draw_ui_text(
                    buf,
                    WIDTH as i32,
                    HEIGHT as i32,
                    bx + PAD_X,
                    Y0 + 20 + i as i32 * LINE_H,
                    row,
                    text_col,
                    None,
                );
            }
        }
    }

    fn update_motion_metric(&mut self, buf: &[u8]) {
        // Subsample every 64th pixel (~14,400 samples) for O(1) zero-overhead visual motion %
        let step = 64 * 3;
        let n_samples = buf.len() / step;
        if self.prev_subsample.len() != n_samples {
            self.prev_subsample.resize(n_samples, 0);
            for (i, slot) in self.prev_subsample.iter_mut().enumerate() {
                let idx = i * step;
                *slot = ((buf[idx] as u16 + buf[idx + 1] as u16 + buf[idx + 2] as u16) / 3) as u8;
            }
            self.last_motion_pct = 0.0;
            return;
        }
        let mut changed = 0usize;
        for (i, slot) in self.prev_subsample.iter_mut().enumerate() {
            let idx = i * step;
            let luma = ((buf[idx] as u16 + buf[idx + 1] as u16 + buf[idx + 2] as u16) / 3) as u8;
            if slot.abs_diff(luma) >= 6 {
                changed += 1;
            }
            *slot = luma;
        }
        self.last_motion_pct = (changed as f32 * 100.0) / (n_samples.max(1) as f32);
    }

    fn viewfinder_overscan(&self, dx: i32) -> i32 {
        if !self.wide_lens_on || dx != crate::layout::STUDIO_DX {
            return 0;
        }
        let pull = ((ZOOM_NEUTRAL - self.camera_zoom) / (ZOOM_NEUTRAL - ZOOM_PULL)).clamp(0.0, 1.0);
        (132.0 * pull).round() as i32
    }

    /// Project the panned studio picture before any screen-space layers are drawn.
    fn apply_viewfinder_zoom(&mut self, buf: &mut [u8], dx: i32, overscan: i32) {
        const EFFECT_END: i32 = 496;
        const EFFECT_FADE: f32 = 32.0;
        const BARREL: f32 = 0.24 / (252.0 * 252.0);

        let zoom = self.camera_zoom;
        let neutral = (zoom - ZOOM_NEUTRAL).abs() < 0.0005;
        let focus = self.panda_focus.clamp(0.0, 1.0);
        let wide = if self.wide_lens_on { 1.0 - focus } else { 0.0 };
        if neutral && wide == 0.0 {
            return;
        }
        self.zoom_scratch.clear();
        self.zoom_scratch.extend_from_slice(buf);

        let inv = 1.0 / zoom;
        let cx = CROP_CENTRE_X + dx;
        let ax = cx as f32 + (self.panda_anchor.0 + overscan as f32 - cx as f32) * focus;
        let ay = FACING_Y + (self.panda_anchor.1 - FACING_Y) * focus;
        let x0 = (cx - CROP_HALF_W).max(0);
        let x1 = (cx + CROP_HALF_W).min(WIDTH as i32);
        // Strong foreground magnification even in the wide shot; barrel
        // compression keeps the far edges receding.
        let foreground_gain = 0.28 + 0.10
            * ((zoom - ZOOM_PULL) / (ZOOM_NEUTRAL - ZOOM_PULL)).clamp(0.0, 1.0)
            * ((ZOOM_PUSH - zoom) / (ZOOM_PUSH - ZOOM_NEUTRAL)).clamp(0.0, 1.0);
        let gain = foreground_gain;
        let end = if neutral { EFFECT_END } else { HEIGHT as i32 };
        for y in 0..end {
            let dy = y as f32 - ay;
            let blend = wide * ((EFFECT_END - y) as f32 / EFFECT_FADE).clamp(0.0, 1.0);
            let row_inv = inv / (1.0 + gain * blend);
            let bend = BARREL * blend;
            for x in x0..x1 {
                let dx = x as f32 - ax;
                let radial = 1.0 + bend * (dx * dx + dy * dy);
                let factor = row_inv * radial;
                let px = sample_bilinear::<WIDTH, HEIGHT>(&self.zoom_scratch, ax + dx * factor - overscan as f32, ay + dy * factor);
                let d = ((y as usize) * WIDTH + (x as usize)) * 3;
                buf[d..d + 3].copy_from_slice(&px);
            }
        }
    }

}

/// Stateless single-frame helper preserved for backward compatibility.
pub fn render_frame(
    buf: &mut [u8],
    state: AirState,
    frame_idx: u64,
    active_speaker: &str,
    mouth_open: f32,
    overlay: Option<&SubtitleOverlay>,
) {
    let mut world = StageWorld::new();
    let cue = SceneCue::infer(active_speaker, "", state, "");
    world.step_and_render(
        buf,
        state,
        frame_idx,
        active_speaker,
        mouth_open,
        &cue,
        overlay,
        OTHER_LINE_BRAIN,
    );
}

#[inline]
fn scale_i(v: i32, s: f32) -> i32 {
    ((v as f32) * s).round() as i32
}

#[inline]
pub(crate) fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], alpha: u8) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 || alpha == 0 {
        return;
    }
    let idx = ((y as usize) * WIDTH + (x as usize)) * 3;
    if alpha == 255 {
        buf[idx] = c[0];
        buf[idx + 1] = c[1];
        buf[idx + 2] = c[2];
    } else {
        let a = alpha as u16;
        let ia = 255 - a;
        buf[idx] = ((c[0] as u16 * a + buf[idx] as u16 * ia) / 255) as u8;
        buf[idx + 1] = ((c[1] as u16 * a + buf[idx + 1] as u16 * ia) / 255) as u8;
        buf[idx + 2] = ((c[2] as u16 * a + buf[idx + 2] as u16 * ia) / 255) as u8;
    }
}

pub(crate) fn fill_rect(buf: &mut [u8], x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3], alpha: u8) {
    let xs = x0.max(0);
    let ys = y0.max(0);
    let xe = (x0 + w).min(WIDTH as i32);
    let ye = (y0 + h).min(HEIGHT as i32);
    for y in ys..ye {
        for x in xs..xe {
            blend_px(buf, x, y, c, alpha);
        }
    }
}

fn fill_circle(buf: &mut [u8], cx: i32, cy: i32, r: i32, c: [u8; 3], alpha: u8) {
    if r <= 0 {
        return;
    }
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 {
                blend_px(buf, cx + dx, cy + dy, c, alpha);
            }
        }
    }
}

fn desk_line_for(theme: StageTheme) -> [u8; 3] {
    match theme {
        StageTheme::Kotatsu => [217, 119, 6],
        StageTheme::Cyber => [56, 189, 248],
        StageTheme::Ninkyo => [225, 29, 72],
        StageTheme::Breeze => [129, 140, 248],
    }
}

fn render_themed_backdrop(
    buf: &mut [u8],
    frame_idx: u64,
    base_rgb: (f32, f32, f32),
    theme: StageTheme,
    state: AirState,
    spot_x: i32,
    pan: i32,
    col0: i32,
) {
    let col0 = col0.clamp(0, WIDTH as i32) as usize;
    for y in 0..HEIGHT {
        let fy = (y as f32) / (HEIGHT as f32);
        let r = (base_rgb.0 + 18.0 * fy).clamp(6.0, 240.0) as u8;
        let g = (base_rgb.1 + 20.0 * fy).clamp(6.0, 240.0) as u8;
        let b = (base_rgb.2 + 30.0 * fy).clamp(10.0, 245.0) as u8;
        let row = y * WIDTH * 3;
        for x in col0..WIDTH {
            let p = row + x * 3;
            buf[p] = r;
            buf[p + 1] = g;
            buf[p + 2] = b;
        }
    }

    // Theme art is authored on the set. `pan` slides it with the camera; the side columns are painted over later.
    let band_x0 = spot_x - CROP_HALF_W;
    let band_w = CROP_HALF_W * 2;
    match theme {
        StageTheme::Kotatsu => {
            let pulse = (((frame_idx as f32) * 0.08).sin() * 10.0) as i32;
            fill_circle(buf, spot_x + pan, 340, 150 + pulse, [145, 62, 32], 70);
            for i in 0..6 {
                let px = band_x0 + pan + 36 + (i * 58) + (((frame_idx as f32 * 0.05) + i as f32).sin() * 10.0) as i32;
                let py = 430 - (((frame_idx * 2 + (i as u64) * 43) % 280) as i32);
                fill_circle(buf, px, py, 5 + (i % 3) * 2, [253, 186, 116], 80);
            }
        }
        StageTheme::Cyber => {
            let scroll = ((frame_idx * 2) % 48) as i32;
            let mut gx = band_x0 - 48 + pan.rem_euclid(48);
            while gx < band_x0 + band_w {
                fill_rect(buf, gx, 0, 1, 470, [30, 64, 110], 90);
                gx += 48;
            }
            for gy in (0..470).step_by(48) {
                let y = (gy + scroll) % 470;
                fill_rect(buf, band_x0, y, band_w, 1, [38, 92, 148], 90);
            }
        }
        StageTheme::Ninkyo => {
            let flash = if state == AirState::Beep { 110 } else { 64 };
            fill_circle(buf, spot_x + pan, 280, 150, [185, 28, 48], flash);
            for i in 0..8 {
                let px = band_x0 + pan + ((frame_idx * 5 + i * 53) % (band_w as u64)) as i32;
                let py = 450 - (((frame_idx * 4 + i * 67) % 360) as i32);
                fill_rect(buf, px, py, 4, 8, [251, 146, 60], 150);
            }
        }
        StageTheme::Breeze => {
            fill_rect(buf, band_x0 + pan + 28, 64, band_w - 56, 220, [12, 18, 38], 190);
            fill_rect(buf, band_x0 + pan + 28, 64, band_w - 56, 3, [99, 102, 241], 210);
            fill_circle(buf, spot_x + pan + 70, 120, 22, [254, 249, 195], 220);
            for i in 0..10 {
                let px = band_x0 + pan + ((frame_idx * 2 + i * 41) % (band_w as u64)) as i32;
                let py = ((frame_idx * 2 + i * 53) % 460) as i32;
                fill_circle(buf, px, py, 3, [224, 231, 255], 140);
            }
        }
    }

    // Spotlight stays inside the column.
    for band in 0..7 {
        let y0 = band * 66;
        let half_w = (70 + band * 16).min(CROP_HALF_W - 24);
        fill_rect(buf, spot_x - half_w, y0, half_w * 2, 66, [255, 248, 220], 16);
    }
}

/// A single projective plane for the whole face, measured in its native canvas.
#[derive(Clone, Copy)]
struct FacePlane {
    center: [f32; 2],
    depth: f32,
    slope: f32,
}

impl FacePlane {
    // The port rows descend to the right on Mac's bow and rise on PC's.
    // Mac's left edge and PC's right edge are the near edges.
    const MAC: Self = Self {
        center: [120.0, 77.0],
        depth: 0.00145,
        slope: 0.23,
    };
    const PC: Self = Self {
        center: [100.0, 81.0],
        depth: -0.00160,
        slope: -0.23,
    };

    fn project(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [cx, cy] = self.center;
        let u = x - cx;
        let v = y - cy;
        let w = 1.0 + self.depth * u;
        [cx + u / w, cy + (v + self.slope * u) / w]
    }

    fn unproject(self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [cx, cy] = self.center;
        let u = x - cx;
        let factor = (1.0 - self.depth * u).recip();
        let ux = u * factor;
        [cx + ux, cy + (y - cy) * factor - self.slope * ux]
    }

    fn in_pixels(self, ox: f32, oy: f32, scale: f32) -> Self {
        Self {
            center: [ox + self.center[0] * scale, oy + self.center[1] * scale],
            depth: self.depth / scale,
            slope: self.slope,
        }
    }
}

#[cfg(test)]
thread_local! {
    static FLAT_FLEET_FACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn set_flat_fleet_face_for_test(flat: bool) {
    FLAT_FLEET_FACE.with(|setting| setting.set(flat));
}

fn fleet_face_plane(fleet: bool, plane: FacePlane) -> Option<FacePlane> {
    #[cfg(test)]
    if FLAT_FLEET_FACE.with(std::cell::Cell::get) {
        return None;
    }

    fleet.then_some(plane)
}

/// Canvas-space painter for the Mac and PC bodies. Coordinates are the SPEC canvas units of
/// `scripts/manzai_selfportrait.py` (Mac 240x210, PC 200x330), so the stage figure and the sheet the models
/// draw from are the same picture. `(ox, oy)` is where canvas (0, 0) lands, `k` is pixels per unit.
/// Rotations follow SVG `rotate(deg)`: clockwise on screen.
struct Pen<'a> {
    buf: &'a mut [u8],
    ox: f32,
    oy: f32,
    k: f32,
    face_plane: Option<FacePlane>,
}

/// `(x, y)` turned by `deg` (SVG sense) around `(px, py)`.
fn rot_about(x: f32, y: f32, deg: f32, px: f32, py: f32) -> (f32, f32) {
    let (sn, cs) = deg.to_radians().sin_cos();
    let (dx, dy) = (x - px, y - py);
    (px + dx * cs - dy * sn, py + dx * sn + dy * cs)
}

impl Pen<'_> {
    fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: [u8; 3], a: u8) {
        self.shape(x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0, r, 0.0, false, c, a);
    }

    /// SVG `<rect ... transform="rotate(deg px py)">`.
    #[allow(clippy::too_many_arguments)]
    fn rrect_rot(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, deg: f32, px: f32, py: f32, c: [u8; 3], a: u8) {
        let (cx, cy) = rot_about(x + w / 2.0, y + h / 2.0, deg, px, py);
        self.shape(cx, cy, w / 2.0, h / 2.0, r, deg, false, c, a);
    }

    /// Ellipse turned by `deg` around its own centre.
    #[allow(clippy::too_many_arguments)]
    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, deg: f32, c: [u8; 3], a: u8) {
        self.shape(cx, cy, rx, ry, 0.0, deg, true, c, a);
    }

    fn lower_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, cut: f32, c: [u8; 3]) {
        let first_row = (self.oy + cut * self.k).ceil() as i32;
        self.shape_from_row(cx, cy, rx, ry, 0.0, 0.0, true, c, 255, first_row);
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32, c: [u8; 3], a: u8) {
        self.shape(cx, cy, r, r, 0.0, 0.0, true, c, a);
    }

    /// A fan blade: SVG `rotate(spin px py) rotate(tilt bx by)` on an ellipse centred at `(bx, by)`.
    #[allow(clippy::too_many_arguments)]
    fn blade(&mut self, bx: f32, by: f32, rx: f32, ry: f32, spin: f32, tilt: f32, px: f32, py: f32, c: [u8; 3]) {
        let (cx, cy) = rot_about(bx, by, spin, px, py);
        self.ellipse(cx, cy, rx, ry, spin + tilt, c, 255);
    }

    /// Fill a (rounded) rectangle or an ellipse with half-extents `(hw, hh)` around canvas `(cx, cy)`, turned by
    /// `deg`. One test per pixel centre, no anti-aliasing (same look as the rest of the stage).
    #[allow(clippy::too_many_arguments)]
    fn shape(&mut self, cx: f32, cy: f32, hw: f32, hh: f32, r: f32, deg: f32, ellipse: bool, c: [u8; 3], a: u8) {
        self.shape_from_row(cx, cy, hw, hh, r, deg, ellipse, c, a, 0);
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_from_row(&mut self, cx: f32, cy: f32, hw: f32, hh: f32, r: f32, deg: f32, ellipse: bool, c: [u8; 3], a: u8, first_row: i32) {
        let k = self.k;
        let (sx, sy) = (self.ox + cx * k, self.oy + cy * k);
        let (hw, hh) = (hw * k, hh * k);
        if hw <= 0.0 || hh <= 0.0 {
            return;
        }
        let r = (r * k).min(hw).min(hh).max(0.0);
        let (sn, cs) = deg.to_radians().sin_cos();
        let reach = (hw * hw + hh * hh).sqrt() + 1.0;
        if let Some(plane) = self.face_plane {
            let plane = plane.in_pixels(self.ox, self.oy, self.k);
            let corners = [
                [sx - reach, sy - reach],
                [sx + reach, sy - reach],
                [sx - reach, sy + reach],
                [sx + reach, sy + reach],
            ].map(|point| plane.project(point));
            let x0 = corners.iter().map(|p| p[0].floor() as i32).min().unwrap_or(0).max(0);
            let x1 = corners.iter().map(|p| p[0].ceil() as i32).max().unwrap_or(0).min(WIDTH as i32 - 1);
            let y0 = corners.iter().map(|p| p[1].floor() as i32).min().unwrap_or(0).max(0);
            let y1 = corners.iter().map(|p| p[1].ceil() as i32).max().unwrap_or(0).min(HEIGHT as i32 - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let [px, py] = plane.unproject([x as f32 + 0.5, y as f32 + 0.5]);
                    // Smile clipping is tied to the same plane as the eyes.
                    if py < first_row as f32 {
                        continue;
                    }
                    let (dx, dy) = (px - sx, py - sy);
                    let lx = dx * cs + dy * sn;
                    let ly = -dx * sn + dy * cs;
                    if inside_pen_shape(lx, ly, hw, hh, r, ellipse) {
                        blend_px(self.buf, x, y, c, a);
                    }
                }
            }
            return;
        }
        let x0 = ((sx - reach).floor() as i32).max(0);
        let x1 = ((sx + reach).ceil() as i32).min(WIDTH as i32 - 1);
        let y0 = ((sy - reach).floor() as i32).max(first_row).max(0);
        let y1 = ((sy + reach).ceil() as i32).min(HEIGHT as i32 - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - sx;
                let dy = y as f32 + 0.5 - sy;
                // Undo the rotation: shape-local coordinates.
                let lx = dx * cs + dy * sn;
                let ly = -dx * sn + dy * cs;
                if inside_pen_shape(lx, ly, hw, hh, r, ellipse) {
                    blend_px(self.buf, x, y, c, a);
                }
            }
        }
    }
}

#[inline]
fn inside_pen_shape(lx: f32, ly: f32, hw: f32, hh: f32, r: f32, ellipse: bool) -> bool {
    if ellipse {
        (lx / hw).powi(2) + (ly / hh).powi(2) <= 1.0
    } else {
        let qx = lx.abs() - (hw - r);
        let qy = ly.abs() - (hh - r);
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) <= r
    }
}

const fn hex(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The Mac: a short, wide, rounded silver all-in-one from Osaka. Sharp tongue, impossible to hate: a
/// half-lidded left eye, a raised right brow, a lopsided smirk with the tongue peeking out, pink cheeks and a
/// yellow chin band with black tiger stripes. No logo of any kind. The shapes are `SPEC["maru3"]` in
/// `scripts/manzai_selfportrait.py` (canvas 240x210, origin at `(nx - 120, ny - 6)` units). Anchor `(nx, ny)`
/// is the top of the body; the feet end about 198 units below it. Idle (`!active`) is slightly see-through.
/// The smirk opens into a mouth that follows `mouth_open` while she talks.
#[allow(clippy::too_many_arguments)]
fn draw_nukumi(
    buf: &mut [u8],
    nx: i32,
    ny: i32,
    scale: f32,
    active: bool,
    blink: bool,
    mouth_open: f32,
    mood: ActingMood,
    frame_idx: u64,
    fleet: bool,
) {
    // The all-in-one is drawn a little larger than the tower's unit so the pair reads at stream size.
    let scale = scale * MAC_SIZE_BOOST;
    let (face_scale, face_y) = if fleet { (scale * 0.88, ny as f32 + 47.0 * scale) } else { (scale, ny as f32 - 6.0 * scale) };
    let s = |v: i32| scale_i(v, scale);
    let dim = if active { 255 } else { 215 };
    let rage = active && mood == ActingMood::RageBeep;
    let sleepy = active && mood == ActingMood::SleepySink;
    let screen = hex(0x14171C);
    let glow = hex(0xEAF6FF);
    let white = hex(0xFFFFFF);
    let mut p = Pen {
        buf,
        // Center on the front armor between the side chamfer and the outside rim.
        ox: nx as f32 - 120.0 * face_scale
            + if fleet { 57.0 * scale + 10.0 * face_scale } else { 0.0 },
        oy: face_y,
        k: face_scale,
        face_plane: fleet_face_plane(fleet, FacePlane::MAC),
    };

    if !fleet {
        // Feet, shell and the gleam along the top.
        p.rrect(52.0, 174.0, 40.0, 30.0, 14.0, hex(0xC9CED6), dim);
        p.rrect(148.0, 174.0, 40.0, 30.0, 14.0, hex(0xC9CED6), dim);
        p.rrect(8.0, 6.0, 224.0, 176.0, 44.0, hex(0xEEF0F3), dim);
        p.rrect(60.0, 10.0, 120.0, 4.0, 2.0, hex(0xFAFBFC), dim);

        // Chin band: yellow with black tiger stripes (Osaka), and a gap in the middle for the light.
        p.rrect(40.0, 150.0, 160.0, 22.0, 11.0, hex(0xFFD21F), dim);
        for sx in [56.0, 72.0, 88.0, 147.0, 163.0, 179.0] {
            p.rrect_rot(sx, 153.0, 5.0, 16.0, 2.0, 18.0, sx + 2.0, 161.0, hex(0x1A1A1A), dim);
        }

    }

    // Screen face (the edge goes red when she is raging) and a faint glare.
    let frame = hex(0x8B5A2B);
    let lens = if rage { screen } else { hex(0x1A2029) };
    if !fleet {
        p.rrect(26.0, 20.0, 188.0, 118.0, 24.0, if rage { hex(0x7F1D1D) } else { hex(0x2A2E36) }, 255);
        p.rrect(31.0, 25.0, 178.0, 108.0, 20.0, screen, 255);
        p.ellipse(64.0, 42.0, 26.0, 6.0, -18.0, hex(0x20252D), 255);

    }

    // Tortoiseshell glasses: pushed up onto the forehead when raging ("Okoru de shikashi!").
    let gy = if rage { -24.0 } else { 0.0 };
    p.rrect(52.0, 64.0 + gy, 14.0, 5.0, 2.0, frame, 255);
    p.rrect(174.0, 64.0 + gy, 14.0, 5.0, 2.0, frame, 255);
    p.rrect(110.0, 64.0 + gy, 20.0, 6.0, 2.0, frame, 255);
    p.rrect(64.0, 54.0 + gy, 48.0, 36.0, 10.0, frame, 255);
    p.rrect(69.0, 59.0 + gy, 38.0, 26.0, 6.0, lens, 255);
    p.rrect(128.0, 54.0 + gy, 48.0, 36.0, 10.0, frame, 255);
    p.rrect(133.0, 59.0 + gy, 38.0, 26.0, 6.0, lens, 255);

    // Eyes: the left one half-lidded (unimpressed), the right one wide open.
    if blink || sleepy {
        p.rrect(76.0, 73.0, 24.0, 4.0, 2.0, glow, 255);
        p.rrect(140.0, 72.0, 24.0, 4.0, 2.0, glow, 255);
    } else {
        p.ellipse(88.0, 73.0, 11.0, 11.0, 0.0, glow, 255);
        p.circle(91.0, 76.0, 5.0, screen, 255);
        p.circle(94.0, 73.0, 2.0, white, 255);
        p.rrect_rot(72.0, 59.0, 32.0, 12.0, 0.0, 10.0, 88.0, 66.0, lens, 255);
        p.ellipse(152.0, 72.0, 11.0, 12.0, 0.0, glow, 255);
        p.circle(155.0, 74.0, 6.0, screen, 255);
        p.circle(158.0, 71.0, 2.0, white, 255);
    }

    // Brows: one low, one raised ("what?"). Raging, both slam down into a red V.
    if rage {
        p.rrect_rot(73.0, 56.0, 30.0, 5.0, 2.0, 22.0, 88.0, 58.0, hex(0xEF4444), 255);
        p.rrect_rot(137.0, 56.0, 30.0, 5.0, 2.0, -22.0, 152.0, 58.0, hex(0xEF4444), 255);
    } else {
        p.rrect_rot(73.0, 45.0, 30.0, 5.0, 2.0, 10.0, 88.0, 47.0, glow, 255);
        p.rrect_rot(138.0, 39.0, 28.0, 5.0, 2.0, -14.0, 152.0, 41.0, glow, 255);
    }

    if fleet {
        p.circle(120.0, 88.0, 3.5, [180, 198, 208], 255);
    }
    // Cheeks.
    p.ellipse(64.0, 102.0, 11.0, 6.0, 0.0, hex(0xFF8FA3), 255);
    p.ellipse(176.0, 102.0, 11.0, 6.0, 0.0, hex(0xFF8FA3), 255);

    // Mouth: the lopsided smirk (a lit ellipse with its top cut away by the screen colour). While she talks
    // it opens downward with the voice; at rest the tongue peeks out of the corner.
    let lip = if rage { hex(0xF87171) } else { glow };
    if fleet {
        p.lower_ellipse(126.0, 106.0, 17.0, 10.0, 103.0, lip);
    } else {
        p.ellipse(126.0, 106.0, 17.0, 10.0, -10.0, lip, 255);
        p.ellipse(121.0, 99.0, 22.0, 10.0, -10.0, screen, 255);
    }
    let open = if active { mouth_open.clamp(0.0, 1.0) } else { 0.0 };
    if open > 0.02 {
        p.ellipse(127.0, 108.0, 16.0, 4.0 + 10.0 * open, -10.0, lip, 255);
        p.ellipse(127.0, 108.0, 13.0, 2.0 + 9.0 * open, -10.0, hex(0x5A1420), 255);
        p.ellipse(128.0, 108.0 + 6.0 * open, 7.0, 2.0 + 2.0 * open, -10.0, hex(0xD85060), 255);
    } else {
        p.ellipse(134.0, 111.0, 6.0, 4.0, -10.0, hex(0xFF6B81), 255);
    }

    if !fleet {
        // Chin light: white like a sleep light, red when raging.
        p.circle(120.0, 161.0, 9.0, hex(0x1A1A1A), dim);
        p.circle(120.0, 161.0, 4.0, if rage { hex(0xEF4444) } else { white }, 255);

    }

    if sleepy {
        let zy = ny - s(8) - ((frame_idx % 45) as i32);
        draw_ascii(p.buf, nx + s(92), zy, 2, "ZZZ", [199, 210, 254]);
    }
}

/// Frames each hand stays down before the other one taps (30 fps: a calm ~4 taps a second).
pub const MAC_TAP_FRAMES: u64 = 7;
/// The key of the newest line stays lit this long.
pub const MAC_KEY_LIT_MS: u64 = 260;
const MAC_KEY_COLS: u32 = 12;
const MAC_KEY_ROWS: u32 = 3;

/// Which key the `keys`-th streamed line lights: `(col, row)`. Spread over the board, never the space bar.
pub fn mac_key_for(keys: u32) -> (u32, u32) {
    let i = keys.wrapping_mul(7).wrapping_add(3) % (MAC_KEY_COLS * 2);
    (i % MAC_KEY_COLS, i / MAC_KEY_COLS)
}

/// Mac at the keyboard (P 12/10): while Mac streams code (the moments the old left column grew), a silver keyboard
/// sits in front of her chin band and two white mitts with silver cuffs tap it in turn. The key of the newest
/// line lights yellow for a moment. Same canvas units and anchor as [`draw_nukumi`]; shapes only, no characters.
fn draw_mac_typing(buf: &mut [u8], nx: i32, ny: i32, scale: f32, keys: u32, since_ms: u64, frame_idx: u64) {
    let scale = scale * MAC_SIZE_BOOST;
    let mut p = Pen {
        buf, ox: nx as f32 - 120.0 * scale, oy: ny as f32 - 6.0 * scale, k: scale,
        face_plane: None,
    };
    let yellow = hex(0xFFD21F);

    // The board: shell, deck, three rows of keys (the bottom row has a space bar in the middle).
    p.rrect(30.0, 166.0, 180.0, 38.0, 9.0, hex(0x8D96A3), 255);
    p.rrect(32.0, 166.0, 176.0, 35.0, 8.0, hex(0xD5D9E0), 255);
    p.rrect(38.0, 171.0, 164.0, 26.0, 5.0, hex(0x9AA1AC), 255);
    let lit = (since_ms < MAC_KEY_LIT_MS).then(|| mac_key_for(keys));
    for row in 0..MAC_KEY_ROWS {
        let y = 173.0 + row as f32 * 7.5;
        if row == 2 {
            for col in [0u32, 1, 2, 9, 10, 11] {
                p.rrect(42.0 + col as f32 * 13.0, y, 11.0, 6.0, 1.5, hex(0xF4F5F7), 255);
            }
            p.rrect(42.0 + 3.0 * 13.0, y, 6.0 * 13.0 - 2.0, 6.0, 1.5, hex(0xF4F5F7), 255);
            continue;
        }
        for col in 0..MAC_KEY_COLS {
            let on = lit == Some((col, row));
            let (c, dy) = if on { (yellow, 1.0) } else { (hex(0xF4F5F7), 0.0) };
            p.rrect(42.0 + col as f32 * 13.0, y + dy, 11.0, 6.0, 1.5, c, 255);
        }
    }

    // Two mitts. They tap in turn; each new line nudges them along the board a little.
    let down = (frame_idx / MAC_TAP_FRAMES) % 2;
    let drift = (keys % 3) as f32 * 6.0 - 6.0;
    for (hand, base_x) in [(0u64, 84.0f32), (1, 156.0)] {
        let x = base_x + if hand == 0 { drift } else { -drift };
        let y = if down == hand { 178.0 } else { 170.0 };
        // Silver cuff (the same metal as her feet) towards the body, then the mitt and three finger bumps on the keys.
        p.rrect(x - 12.0, y - 19.0, 24.0, 10.0, 4.0, hex(0x8D96A3), 255);
        p.rrect(x - 11.0, y - 18.0, 22.0, 8.0, 3.0, hex(0xC9CED6), 255);
        p.ellipse(x, y - 2.0, 18.0, 12.5, 0.0, hex(0x8D96A3), 255);
        p.ellipse(x, y - 2.0, 16.5, 11.0, 0.0, hex(0xF7F8FA), 255);
        for fx in [-9.0, 0.0, 9.0] {
            p.circle(x + fx, y + 7.0, 4.5, hex(0x8D96A3), 255);
            p.circle(x + fx, y + 6.5, 3.0, hex(0xF7F8FA), 255);
        }
    }
}

#[cfg(test)]
#[path = "stage_chardesign_tests.rs"]
mod chardesign_t37;

const MAC_SIZE_BOOST: f32 = 1.12;
const PC_RGB: [[u8; 3]; 7] = [
    [34, 211, 238],
    [56, 189, 248],
    [129, 140, 248],
    [167, 139, 250],
    [192, 132, 252],
    [232, 121, 249],
    [244, 114, 182],
];
const PC_AMBER: [[u8; 3]; 7] = [
    [253, 224, 71],
    [251, 191, 36],
    [245, 158, 11],
    [251, 191, 36],
    [253, 224, 71],
    [245, 158, 11],
    [251, 191, 36],
];
const PC_COLD: [[u8; 3]; 7] = [
    [103, 232, 249],
    [34, 211, 238],
    [6, 182, 212],
    [34, 211, 238],
    [103, 232, 249],
    [34, 211, 238],
    [6, 182, 212],
];

/// The PC: a tall black mid-range gaming tower, the earnest one. The two front intake fans are its eyes (the
/// glowing rings read as round glasses), the brows are worried-eager, the LED smile is wide open, the graphics
/// card (two fans: mid-range) is its belly, a short RGB belt and a pink intake fan sit below. No logo. The shapes
/// are `SPEC["robo"]` in `scripts/manzai_selfportrait.py` (canvas 200x330, origin at `(rx - 100, ry - 126)`
/// units). Anchor `(rx, ry)` is the middle of the face; the case runs from -123 to +202 units around it, which
/// keeps the top under the English flash plate. The fans spin and the RGB belt flows only while it talks, the
/// mouth follows `mouth_open`. BEEP turns the lights amber, ColdData squints the eyes and shows the laser HUD.
#[allow(clippy::too_many_arguments)]
fn draw_robo_anka(
    buf: &mut [u8],
    rx: i32,
    ry: i32,
    scale: f32,
    active: bool,
    blink: bool,
    mouth_open: f32,
    state: AirState,
    cue: &SceneCue,
    frame_idx: u64,
    fleet: bool,
) {
    let s = |v: i32| scale_i(v, scale);
    let beep = state == AirState::Beep;
    let cold = active && cue.mood == ActingMood::ColdData;
    let led_col = if beep {
        [251, 191, 36]
    } else if cold {
        [34, 211, 238]
    } else {
        [56, 189, 248]
    };
    let palette = if beep {
        &PC_AMBER
    } else if cold {
        &PC_COLD
    } else {
        &PC_RGB
    };
    let glow = if beep { [253, 224, 71] } else { hex(0x67E8F9) };
    let well = hex(0x0C0E14);
    let panel = if fleet { [39, 48, 42] } else { hex(0x14161C) };
    let white = hex(0xFFFFFF);
    let (face_scale, face_y) = if fleet { (scale * 0.94, ry as f32 + 51.0 * scale) } else { (scale, ry as f32 - 126.0 * scale) };
    let mut p = Pen {
        buf,
        // Center between the middle port columns of the bow, inside the curved shoulder.
        ox: rx as f32 - 100.0 * face_scale
            - if fleet { 60.0 * scale + 11.0 * face_scale } else { 0.0 },
        oy: face_y,
        k: face_scale,
        face_plane: fleet_face_plane(fleet, FacePlane::PC),
    };

    if !fleet {
        // Feet, power button, case, the gleam on its top edge and the tinted glass front.
        p.rrect(36.0, 314.0, 30.0, 14.0, 5.0, hex(0x15171C), 255);
        p.rrect(134.0, 314.0, 30.0, 14.0, 5.0, hex(0x15171C), 255);
        p.rrect(140.0, 3.0, 20.0, 8.0, 3.0, hex(0x4A4F5A), 255);
        p.rrect(22.0, 8.0, 156.0, 312.0, 14.0, hex(0x262A33), 255);
        p.rrect(44.0, 11.0, 112.0, 3.0, 1.0, hex(0x3A3F4A), 255);
        p.rrect(30.0, 18.0, 140.0, 294.0, 10.0, panel, 255);

    }

    // Eyes: two intake fans. The blades spin while it talks; the iris sits on top, looking a little inward.
    let spin = if active { frame_idx as f32 * 8.0 } else { 0.0 };
    for (ex, ix, px, shx) in [(70.0, 72.0, 73.0, 76.0), (130.0, 128.0, 129.0, 132.0)] {
        p.circle(ex, 74.0, 30.0, led_col, 255);
        p.circle(ex, 74.0, 27.0, well, 255);
        for b in 0..5 {
            p.blade(ex + 14.0, 74.0, 10.0, 3.0, spin + b as f32 * 72.0, 25.0, ex, 74.0, hex(0x232A36));
        }
        if blink {
            p.rrect(ex - 14.0, 72.0, 28.0, 4.0, 2.0, glow, 255);
        } else if cold {
            p.ellipse(ix, 72.0, 13.0, 5.0, 0.0, glow, 255);
            p.ellipse(px, 72.0, 7.0, 3.0, 0.0, well, 255);
        } else {
            p.circle(ix, 71.0, 13.0, glow, 255);
            p.circle(px, 70.0, 7.0, well, 255);
            p.circle(shx, 66.0, 3.0, white, 255);
        }
    }

    // Brows: inner ends up (earnest, a bit worried). ColdData flattens them.
    let tilt = if cold { 0.0 } else { 10.0 };
    p.rrect_rot(48.0, 30.0, 38.0, 6.0, 3.0, -tilt, 67.0, 33.0, hex(0xEAF6FF), 255);
    p.rrect_rot(114.0, 30.0, 38.0, 6.0, 3.0, tilt, 133.0, 33.0, hex(0xEAF6FF), 255);

    if fleet {
        p.circle(100.0, 98.0, 3.5, [138, 172, 143], 255);
    }
    // Cheeks.
    p.ellipse(46.0, 116.0, 10.0, 5.0, 0.0, hex(0xFF8FA3), 255);
    p.ellipse(154.0, 116.0, 10.0, 5.0, 0.0, hex(0xFF8FA3), 255);

    // Mouth: an open LED smile (half an ellipse under a lit upper lip). Its depth follows the voice.
    let o = if active { 0.55 + 0.6 * mouth_open.clamp(0.0, 1.0) } else { 1.0 };
    if fleet {
        p.lower_ellipse(100.0, 122.0, 20.0, 17.0 * o, 122.0, glow);
        p.lower_ellipse(100.0, 123.0, 16.0, 13.0 * o, 123.0, hex(0x0A0B10));
        p.lower_ellipse(100.0, 122.0 + 9.0 * o, 9.0, 5.0 * o.min(1.0), 122.0, hex(0xFF6B81));
    } else {
        p.ellipse(100.0, 122.0, 20.0, 17.0 * o, 0.0, glow, 255);
        p.ellipse(100.0, 123.0, 16.0, 13.0 * o, 0.0, hex(0x0A0B10), 255);
        p.ellipse(100.0, 122.0 + 9.0 * o, 9.0, 5.0 * o.min(1.0), 0.0, hex(0xFF6B81), 255);
        p.rrect(76.0, 104.0, 48.0, 18.0, 0.0, panel, 255);
    }
    p.rrect(80.0, 120.0, 40.0, 3.0, 1.0, glow, 255);

    if !fleet {
        // Belly: a mid-range graphics card (two fans) with a light bar.
        p.rrect(40.0, 156.0, 120.0, 48.0, 6.0, hex(0x0A0C10), 255);
        p.rrect(40.0, 156.0, 120.0, 6.0, 3.0, hex(0x2C303A), 255);
        for fx in [72.0, 128.0] {
            p.circle(fx, 182.0, 17.0, hex(0x2C303A), 255);
            p.circle(fx, 182.0, 14.0, hex(0x0E1016), 255);
            p.circle(fx, 182.0, 5.0, hex(0x464E5E), 255);
        }
        p.rrect(44.0, 200.0, 112.0, 2.0, 0.0, led_col, 255);

        // RGB belt: it flows while the PC is talking, and sits still when it is not.
        let shift = if active { (frame_idx / 4) as usize } else { 0 };
        for i in 0..7usize {
            p.rrect(44.0 + 16.0 * i as f32, 214.0, 14.0, 6.0, 3.0, palette[(i + shift) % 7], 255);
        }

        // Bottom intake fan (pink in the normal palette), spinning the other way.
        p.circle(100.0, 266.0, 34.0, palette[6], 255);
        p.circle(100.0, 266.0, 31.0, well, 255);
        for b in 0..7 {
            p.blade(116.0, 266.0, 12.0, 3.0, -spin + b as f32 * 360.0 / 7.0, 25.0, 100.0, 266.0, hex(0x2A3240));
        }
        p.circle(100.0, 266.0, 8.0, hex(0x30343E), 255);

        // Power light on the button.
        p.circle(150.0, 7.0, 2.0, led_col, 255);

    }

    // ColdData laser HUD panel floating beside the PC.
    if cold {
        let buf = p.buf;
        let hx = rx - s(250);
        let hy = ry - s(92);
        fill_rect(buf, hx, hy, 132, 64, [8, 22, 38], 215);
        fill_rect(buf, hx, hy, 132, 3, [34, 211, 238], 255);
        let label = if cue.data_tag.is_empty() {
            "DATA OK"
        } else {
            cue.data_tag.as_str()
        };
        draw_ascii(buf, hx + 10, hy + 14, 2, label, [103, 232, 249]);
        let bar_w = 24 + ((frame_idx * 5) % 92) as i32;
        fill_rect(buf, hx + 10, hy + 42, bar_w, 8, [34, 211, 238], 235);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_guest_actor(
    buf: &mut [u8],
    gx: i32,
    gy: i32,
    scale: f32,
    gene: &ActorGene,
    active: bool,
    blink: bool,
    mouth_open: f32,
    mood: ActingMood,
    frame_idx: u64,
) {
    // Crest: 0=Prongs, 1=Halo, 2=TwinPins, 3=Ribbon
    match gene.crest {
        0 => {
            fill_rect(
                buf,
                gx - scale_i(28, scale),
                gy - scale_i(112, scale),
                scale_i(12, scale),
                scale_i(38, scale),
                [226, 232, 240],
                255,
            );
            fill_rect(
                buf,
                gx + scale_i(16, scale),
                gy - scale_i(112, scale),
                scale_i(12, scale),
                scale_i(38, scale),
                [226, 232, 240],
                255,
            );
        }
        1 => {
            let bob = (((frame_idx as f32) * 0.15).sin() * 5.0) as i32;
            fill_rect(
                buf,
                gx - scale_i(42, scale),
                gy - scale_i(98, scale) + bob,
                scale_i(84, scale),
                6,
                [253, 224, 71],
                235,
            );
        }
        2 => {
            // Twin cyber antenna pins with pulsing orb tips
            let pulse = if (frame_idx / 8) % 2 == 0 {
                [56, 189, 248]
            } else {
                [250, 204, 21]
            };
            for sx in [-32i32, 26i32] {
                fill_rect(
                    buf,
                    gx + scale_i(sx, scale),
                    gy - scale_i(114, scale),
                    scale_i(6, scale),
                    scale_i(40, scale),
                    [148, 163, 184],
                    255,
                );
                fill_circle(
                    buf,
                    gx + scale_i(sx + 3, scale),
                    gy - scale_i(118, scale),
                    scale_i(9, scale),
                    pulse,
                    255,
                );
            }
        }
        _ => {
            // Ribbon headband bow
            fill_rect(
                buf,
                gx - scale_i(46, scale),
                gy - scale_i(84, scale),
                scale_i(92, scale),
                scale_i(14, scale),
                [225, 29, 72],
                255,
            );
            fill_circle(
                buf,
                gx,
                gy - scale_i(86, scale),
                scale_i(16, scale),
                [251, 191, 36],
                255,
            );
        }
    }

    // Body silhouette from gene (0=Round, 1=ChipBox, 2=CapsulePlug, 3=DiamondSpirit)
    match gene.body_shape {
        1 => {
            for p in 0..4 {
                let py = gy - scale_i(48, scale) + p * scale_i(28, scale);
                fill_rect(
                    buf,
                    gx - scale_i(88, scale),
                    py,
                    scale_i(18, scale),
                    8,
                    [250, 204, 21],
                    255,
                );
                fill_rect(
                    buf,
                    gx + scale_i(70, scale),
                    py,
                    scale_i(18, scale),
                    8,
                    [250, 204, 21],
                    255,
                );
            }
            fill_rect(
                buf,
                gx - scale_i(70, scale),
                gy - scale_i(72, scale),
                scale_i(140, scale),
                scale_i(148, scale),
                gene.primary,
                255,
            );
            fill_rect(
                buf,
                gx - scale_i(56, scale),
                gy - scale_i(56, scale),
                scale_i(112, scale),
                scale_i(116, scale),
                gene.secondary,
                255,
            );
        }
        2 => {
            fill_rect(
                buf,
                gx - scale_i(68, scale),
                gy - scale_i(68, scale),
                scale_i(136, scale),
                scale_i(150, scale),
                gene.primary,
                255,
            );
            fill_circle(
                buf,
                gx,
                gy - scale_i(4, scale),
                scale_i(58, scale),
                gene.secondary,
                255,
            );
        }
        3 => {
            // Floating stepped DiamondSpirit / crystal octahedron silhouette!
            let float_y = (((frame_idx as f32) * 0.14).sin() * 6.0) as i32;
            let cy = gy + float_y;
            let max_r = scale_i(86, scale).max(16);
            for dy in -max_r..=max_r {
                let half = (max_r - dy.abs()).max(1);
                fill_rect(buf, gx - half, cy + dy, half * 2, 1, gene.primary, 245);
            }
            let in_r = scale_i(62, scale).max(10);
            for dy in -in_r..=in_r {
                let half = (in_r - dy.abs()).max(1);
                fill_rect(buf, gx - half, cy + dy, half * 2, 1, gene.secondary, 255);
            }
        }
        _ => {
            fill_circle(
                buf,
                gx,
                gy + scale_i(95, scale),
                scale_i(78, scale),
                gene.primary,
                255,
            );
            fill_circle(buf, gx, gy, scale_i(72, scale), gene.primary, 255);
            fill_circle(
                buf,
                gx,
                gy + scale_i(6, scale),
                scale_i(56, scale),
                gene.secondary,
                255,
            );
        }
    }

    let ey = gy - scale_i(10, scale);
    if blink || (active && mood == ActingMood::SleepySink) {
        fill_rect(
            buf,
            gx - scale_i(30, scale),
            ey,
            scale_i(16, scale),
            4,
            gene.eye_col,
            255,
        );
        fill_rect(
            buf,
            gx + scale_i(14, scale),
            ey,
            scale_i(16, scale),
            4,
            gene.eye_col,
            255,
        );
        if active && mood == ActingMood::SleepySink {
            draw_ascii(
                buf,
                gx + scale_i(52, scale),
                gy - scale_i(64, scale),
                2,
                "ZZZ",
                [199, 210, 254],
            );
        }
    } else {
        fill_circle(
            buf,
            gx - scale_i(22, scale),
            ey,
            scale_i(7, scale),
            gene.eye_col,
            255,
        );
        fill_circle(
            buf,
            gx + scale_i(22, scale),
            ey,
            scale_i(7, scale),
            gene.eye_col,
            255,
        );
        if active && mood == ActingMood::RageBeep {
            fill_rect(
                buf,
                gx - scale_i(32, scale),
                ey - scale_i(12, scale),
                scale_i(22, scale),
                4,
                [225, 29, 72],
                255,
            );
            fill_rect(
                buf,
                gx + scale_i(10, scale),
                ey - scale_i(12, scale),
                scale_i(22, scale),
                4,
                [225, 29, 72],
                255,
            );
        } else if active && mood == ActingMood::ColdData {
            fill_rect(
                buf,
                gx - scale_i(42, scale),
                ey - scale_i(6, scale),
                scale_i(84, scale),
                scale_i(12, scale),
                [34, 211, 238],
                145,
            );
        }
    }
    let mh = if active {
        4 + scale_i((mouth_open * 22.0) as i32, scale)
    } else {
        4
    };
    fill_rect(
        buf,
        gx - scale_i(14, scale),
        gy + scale_i(22, scale),
        scale_i(28, scale),
        mh.max(4),
        [190, 24, 93],
        255,
    );

    let tag_s: String = gene.tag.iter().collect();
    fill_rect(buf, gx - 38, gy + scale_i(86, scale), 76, 22, [15, 23, 42], 220);
    draw_ascii(
        buf,
        gx - 28,
        gy + scale_i(90, scale),
        2,
        tag_s.trim(),
        [255, 255, 255],
    );
}

/// Good Old Days American Late-Night Show Personified One-Man House Bandmaster (`バンマス`).
/// Wears a burgundy/gold fedora jazz hat, midnight-blue tuxedo with gold satin lapels & crimson
/// bow-tie, cool dark jazz shades, Dizzy-style puffed cheeks, and plays a gleaming golden brass
/// horn + cocktail rimshot cymbal in real-time sync with `kuda` TTS `MouthSpan` openness.
#[allow(clippy::too_many_arguments)]
fn draw_house_band_actor(
    buf: &mut [u8],
    gx: i32,
    gy: i32,
    scale: f32,
    cue_tag: &str,
    active: bool,
    blink: bool,
    mouth_open: f32,
    mood: ActingMood,
    frame_idx: u64,
) {
    let is_sad = cue_tag == "sad_trombone" || mood == ActingMood::SleepySink;
    let is_rimshot = matches!(
        cue_tag,
        "rimshot"
            | "drumroll"
            | "outro"
            | "opener"
            | "kanedarai"
            | "yose"
            | "jackpot"
            | "cancan"
            | "best_ten"
            | "kusudama"
            | "harisen"
            | "bon_mawari"
            | "eyecatch"
            | "rescue_swing"
            | "curtain_call"
    );
    let groove_bob = if active {
        let spd = if is_sad { 0.14 } else { 0.34 };
        let amp = if is_sad { 4.0 } else { 7.0 };
        (((frame_idx as f32) * spd).sin() * amp) as i32
    } else {
        (((frame_idx as f32) * 0.08).sin() * 2.0) as i32
    };
    let cy = gy + groove_bob;

    // 1. Cocktail Hi-Hat / Rimshot Cymbal stand on Bandmaster's stage-right (viewer-left)
    let cym_x = gx - scale_i(82, scale);
    let cym_y = cy + scale_i(18, scale);
    let cym_shake = if active && is_rimshot && mouth_open > 0.15 {
        (((frame_idx * 3) % 5) as i32) - 2
    } else {
        0
    };
    fill_rect(
        buf,
        cym_x - scale_i(3, scale),
        cym_y,
        scale_i(6, scale).max(2),
        scale_i(105, scale),
        [148, 163, 184],
        240,
    );
    fill_rect(
        buf,
        cym_x - scale_i(30, scale),
        cym_y - scale_i(4, scale) + cym_shake,
        scale_i(60, scale),
        scale_i(9, scale).max(4),
        [250, 204, 21],
        255,
    );
    fill_rect(
        buf,
        cym_x - scale_i(18, scale),
        cym_y - scale_i(9, scale) + cym_shake,
        scale_i(36, scale),
        scale_i(5, scale).max(3),
        [254, 240, 138],
        255,
    );
    if active && is_rimshot && mouth_open > 0.22 {
        for dx_sp in [-34i32, 0, 32] {
            fill_rect(
                buf,
                cym_x + scale_i(dx_sp, scale),
                cym_y - scale_i(22, scale),
                scale_i(5, scale).max(2),
                scale_i(10, scale).max(4),
                [254, 249, 195],
                235,
            );
        }
    }

    // 2. Midnight-Blue Bandleader Tuxedo Jacket, Gold Satin Lapels, Dress Shirt & Crimson Bow-Tie
    fill_circle(
        buf,
        gx,
        cy + scale_i(96, scale),
        scale_i(78, scale),
        [15, 23, 42],
        255,
    );
    // Gold satin tuxedo lapels
    for lx in [-32i32, 16i32] {
        fill_rect(
            buf,
            gx + scale_i(lx, scale),
            cy + scale_i(48, scale),
            scale_i(16, scale),
            scale_i(62, scale),
            [245, 158, 11],
            255,
        );
    }
    // Crisp white shirt front
    fill_rect(
        buf,
        gx - scale_i(16, scale),
        cy + scale_i(48, scale),
        scale_i(32, scale),
        scale_i(58, scale),
        [248, 250, 252],
        255,
    );
    // Crimson showbiz bow-tie
    fill_rect(
        buf,
        gx - scale_i(20, scale),
        cy + scale_i(48, scale),
        scale_i(40, scale),
        scale_i(12, scale).max(4),
        [225, 29, 72],
        255,
    );
    fill_circle(
        buf,
        gx,
        cy + scale_i(54, scale),
        scale_i(6, scale).max(3),
        [251, 191, 36],
        255,
    );

    // 3. Head + Dizzy-Gillespie Puffed Brass-Player Cheeks
    fill_circle(buf, gx, cy, scale_i(64, scale), [253, 224, 182], 255);
    let puff = if active {
        scale_i((8.0 + mouth_open * 16.0) as i32, scale)
    } else {
        scale_i(6, scale)
    };
    let cheek_col = if active && mouth_open > 0.25 {
        [251, 146, 120]
    } else {
        [249, 188, 155]
    };
    fill_circle(
        buf,
        gx - scale_i(44, scale),
        cy + scale_i(16, scale),
        puff.max(4),
        cheek_col,
        235,
    );
    fill_circle(
        buf,
        gx + scale_i(44, scale),
        cy + scale_i(16, scale),
        puff.max(4),
        cheek_col,
        235,
    );

    // 4. Burgundy & Gold Fedora Jazz Hat
    let hat_drop = if is_sad { scale_i(6, scale) } else { 0 };
    // Crown
    fill_rect(
        buf,
        gx - scale_i(48, scale),
        cy - scale_i(94, scale) + hat_drop,
        scale_i(96, scale),
        scale_i(40, scale),
        [136, 19, 55],
        255,
    );
    // Gold hatband ribbon
    fill_rect(
        buf,
        gx - scale_i(48, scale),
        cy - scale_i(64, scale) + hat_drop,
        scale_i(96, scale),
        scale_i(10, scale).max(4),
        [250, 204, 21],
        255,
    );
    // Wide jazz brim
    fill_rect(
        buf,
        gx - scale_i(74, scale),
        cy - scale_i(54, scale) + hat_drop,
        scale_i(148, scale),
        scale_i(12, scale).max(5),
        [99, 12, 40],
        255,
    );
    // Feather plume on fedora
    fill_rect(
        buf,
        gx + scale_i(38, scale),
        cy - scale_i(108, scale) + hat_drop,
        scale_i(10, scale).max(3),
        scale_i(36, scale),
        [253, 224, 71],
        245,
    );

    // 5. Cool Late-Night Dark Jazz Shades (Sunglasses) with spotlight glint
    let sy = cy - scale_i(14, scale) + hat_drop / 2;
    fill_rect(
        buf,
        gx - scale_i(48, scale),
        sy - scale_i(4, scale),
        scale_i(96, scale),
        scale_i(6, scale).max(3),
        [250, 204, 21],
        255,
    );
    let lens_h = if blink { scale_i(8, scale).max(3) } else { scale_i(22, scale).max(6) };
    for lx in [-44i32, 8i32] {
        fill_rect(
            buf,
            gx + scale_i(lx, scale),
            sy - scale_i(6, scale),
            scale_i(36, scale),
            lens_h,
            [15, 23, 42],
            250,
        );
        if !blink {
            let glint = if active && (frame_idx / 4) % 2 == 0 {
                [254, 240, 138]
            } else {
                [56, 189, 248]
            };
            fill_rect(
                buf,
                gx + scale_i(lx + 5, scale),
                sy - scale_i(2, scale),
                scale_i(10, scale).max(3),
                scale_i(5, scale).max(2),
                glint,
                220,
            );
        }
    }

    // 6. Singing / Scatting Mouth synced to `kuda` MouthSpan + audio level
    let mh = if active {
        scale_i((6.0 + mouth_open * 26.0) as i32, scale).max(5)
    } else {
        scale_i(5, scale).max(3)
    };
    let mw = scale_i(30, scale).max(8);
    let my = cy + scale_i(18, scale);
    fill_rect(buf, gx - mw / 2, my, mw, mh, [90, 20, 32], 255);
    if active && mh > 8 {
        fill_rect(
            buf,
            gx - mw / 3,
            my + mh / 2,
            (mw * 2) / 3,
            (mh / 2).max(2),
            [216, 80, 96],
            255,
        );
    }

    // 7. Gleaming Golden Brass Trumpet / Slide-Trombone Bell (tilts down on sad_trombone!)
    let horn_tilt_y = if is_sad {
        scale_i(26, scale)
    } else if active {
        -scale_i((mouth_open * 14.0) as i32, scale)
    } else {
        0
    };
    let bell_x = gx + scale_i(78, scale);
    let bell_y = cy + scale_i(20, scale) + horn_tilt_y;
    // Brass leadpipe from mouth to bell
    fill_rect(
        buf,
        gx + scale_i(12, scale),
        my + scale_i(2, scale) + horn_tilt_y / 2,
        scale_i(58, scale),
        scale_i(11, scale).max(4),
        [217, 119, 6],
        255,
    );
    // 3 piston valves on top of the brass leadpipe
    for v_idx in 0..3i32 {
        let pressed = active && ((frame_idx as i32 + v_idx) % 3 == 0);
        let vy_off = if pressed { 3 } else { 0 };
        fill_rect(
            buf,
            gx + scale_i(24 + v_idx * 11, scale),
            my - scale_i(9 - vy_off, scale) + horn_tilt_y / 2,
            scale_i(6, scale).max(2),
            scale_i(10, scale).max(3),
            [254, 240, 138],
            255,
        );
    }
    let flare_r = scale_i(24, scale) + if active { scale_i((mouth_open * 10.0) as i32, scale) } else { 0 };
    fill_circle(buf, bell_x, bell_y, flare_r.max(8), [245, 158, 11], 255);
    fill_circle(
        buf,
        bell_x,
        bell_y,
        ((flare_r * 3) / 4).max(6),
        [253, 224, 71],
        255,
    );
    fill_circle(
        buf,
        bell_x,
        bell_y,
        (flare_r / 3).max(3),
        [120, 53, 15],
        255,
    );

    // Expanding live soundwave rings / sad-trombone blue drop out of the brass bell!
    if active && mouth_open > 0.10 {
        let wave_col = if is_sad { [125, 211, 252] } else { [254, 240, 138] };
        for ring in 0..2i32 {
            let phase = (((frame_idx as i32) * 4 + ring * 14) % 28).max(4);
            let wx = bell_x + scale_i(18 + phase, scale);
            let wy = bell_y + if is_sad { scale_i(phase / 2, scale) } else { -scale_i(phase / 3, scale) };
            fill_rect(
                buf,
                wx,
                wy - scale_i(10 + ring * 4, scale),
                scale_i(5, scale).max(2),
                scale_i(20 + ring * 8, scale),
                wave_col,
                215,
            );
        }
    }

    // 8. Gold-Trimmed Showbiz Nameplate (`BAND`)
    fill_rect(buf, gx - 42, cy + scale_i(86, scale), 84, 24, [15, 23, 42], 235);
    fill_rect(buf, gx - 42, cy + scale_i(86, scale), 84, 3, [250, 204, 21], 255);
    draw_ascii(
        buf,
        gx - 24,
        cy + scale_i(91, scale),
        2,
        "BAND",
        [253, 224, 71],
    );
}

fn draw_desk_prop(buf: &mut [u8], cx: i32, cy: i32, prop: PropKind, frame_idx: u64) {
    let wobble = (((frame_idx as f32) * 0.28).sin() * 4.0) as i32;
    match prop {
        PropKind::Pudding => {
            fill_rect(buf, cx - 52, cy + 12, 104, 10, [241, 245, 249], 255);
            fill_rect(
                buf,
                cx - 36 + wobble,
                cy - 30,
                72,
                42,
                [250, 204, 21],
                255,
            );
            fill_rect(
                buf,
                cx - 32 + wobble,
                cy - 40,
                64,
                14,
                [120, 53, 15],
                255,
            );
            fill_circle(buf, cx - 12 + wobble, cy - 12, 4, [30, 41, 59], 255);
            fill_circle(buf, cx + 12 + wobble, cy - 12, 4, [30, 41, 59], 255);
        }
        PropKind::Stove => {
            fill_rect(buf, cx - 54, cy - 48, 108, 66, [51, 65, 85], 255);
            let glow = 190 + (((frame_idx as f32 * 0.25).sin() * 55.0) as i32).clamp(-40, 60) as u8;
            fill_rect(buf, cx - 40, cy - 32, 80, 14, [249, 115, 22], glow);
            fill_rect(buf, cx - 40, cy - 10, 80, 14, [239, 68, 68], glow);
        }
        PropKind::Oden | PropKind::Tea => {
            fill_rect(buf, cx - 52, cy - 26, 104, 44, [120, 53, 15], 255);
            fill_rect(buf, cx - 44, cy - 30, 88, 8, [253, 224, 71], 235);
            for s in 0..3 {
                let sy = cy - 42 - (((frame_idx * 2 + s * 19) % 44) as i32);
                fill_circle(buf, cx - 22 + (s as i32) * 22 + wobble, sy, 6, [241, 245, 249], 125);
            }
        }
        PropKind::WattMeter => {
            fill_rect(buf, cx - 56, cy - 48, 112, 66, [15, 23, 42], 255);
            fill_rect(buf, cx - 56, cy - 48, 112, 4, [34, 211, 238], 255);
            draw_ascii(buf, cx - 42, cy - 32, 2, "WATT", [103, 232, 249]);
            let needle = ((frame_idx * 4) % 84) as i32;
            fill_rect(buf, cx - 42, cy - 6, needle.max(8), 10, [52, 211, 153], 255);
        }
        PropKind::None => {}
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        _ => [0; 7],
    }
}

/// Mechanical Showa "The Best Ten" / Quiz-Show Split-Flap (Solari) character drum row.
#[derive(Clone, Debug)]
struct SplitFlapRow<const N: usize> {
    target: [char; N],
    change_frame: [u64; N],
    initialized: bool,
}

impl<const N: usize> Default for SplitFlapRow<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> SplitFlapRow<N> {
    const fn new() -> Self {
        Self {
            target: [' '; N],
            change_frame: [u64::MAX; N],
            initialized: false,
        }
    }

    fn set_centered(&mut self, text: &str, frame_idx: u64) {
        let mut next = [' '; N];
        let chars: Vec<char> = text
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .take(N)
            .collect();
        let start = (N.saturating_sub(chars.len())) / 2;
        for (i, ch) in chars.into_iter().enumerate() {
            if start + i < N {
                next[start + i] = ch;
            }
        }
        if !self.initialized {
            self.target = next;
            self.change_frame = [u64::MAX; N];
            self.initialized = true;
            return;
        }
        for i in 0..N {
            if next[i] != self.target[i] {
                self.target[i] = next[i];
                self.change_frame[i] = frame_idx;
            }
        }
    }

    /// Returns `(visible_char, is_flipping, flip_lower_half)` for card `idx` at `frame_idx`.
    fn slot_state(&self, idx: usize, frame_idx: u64) -> (char, bool, bool) {
        const DRUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!.-:/ ";
        let tgt = self.target[idx];
        if !self.initialized || self.change_frame[idx] == u64::MAX {
            return (tgt, false, false);
        }
        let elapsed = frame_idx.saturating_sub(self.change_frame[idx]);
        let roll_budget = 6 + (idx as u64) * 2;
        if elapsed >= roll_budget {
            return (tgt, false, false);
        }
        let drum_idx = (((frame_idx as usize) / 2) + idx * 5) % DRUM.len();
        (DRUM[drum_idx] as char, true, (elapsed % 2) == 1)
    }
}

fn format_studio_scoreboard_line(
    sign: StudioSignState,
    mac_tok_s: f64,
    pc_tok_s: f64,
    frame_idx: u64,
) -> String {
    if sign == StudioSignState::Eyecatch {
        return "STAY TUNED CH8".to_string();
    }
    if sign == StudioSignState::RescueSwing {
        return "BAND ASSIST OK".to_string();
    }
    if sign == StudioSignState::NightSleep {
        return "EN SLEEP 22-06".to_string();
    }
    if sign == StudioSignState::CurtainCall {
        return "NEXT CORNER...".to_string();
    }
    if sign == StudioSignState::Yoisho {
        return "OOGIRI ZABUTON".to_string();
    }
    let has_speed = mac_tok_s > 0.0 || pc_tok_s > 0.0;
    let page = (frame_idx / 150) % 3;
    if sign == StudioSignState::BestTen || (has_speed && page == 0) {
        if mac_tok_s >= pc_tok_s && mac_tok_s > 0.0 {
            return format!("1ST MAC {:>3}T/S", (mac_tok_s.round() as u32).min(999));
        } else if pc_tok_s > 0.0 {
            return format!("1ST PC  {:>3}T/S", (pc_tok_s.round() as u32).min(999));
        }
        return "NO.1 BEST TEN!".to_string();
    }
    if matches!(sign, StudioSignState::Jackpot | StudioSignState::CurtainUp | StudioSignState::Showtime)
        || (has_speed && page == 1)
    {
        let pts = (((mac_tok_s + pc_tok_s) * 42.0) as u32 + (sign.zabuton_count() as u32) * 1150)
            .clamp(1200, 9999);
        return format!("SCORE {:>4} PTS", pts);
    }
    if mac_tok_s > 0.0 && pc_tok_s > 0.0 {
        format!(
            "M{:>3} PC{:>3} Z{:>1}P",
            (mac_tok_s.round() as u32).min(999),
            (pc_tok_s.round() as u32).min(999),
            sign.zabuton_count(),
        )
    } else {
        format!("ZABUTON {:>2}/06P", sign.zabuton_count())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StudioSignState {
    OnAirStandby,
    CurtainUp,
    Showtime,
    Laugh,
    Applause,
    Drumroll,
    SadOoh,
    Zukkoke,
    Yoisho,
    Jackpot,
    BestTen,
    Kusudama,
    Harisen,
    BonMawari,
    Eyecatch,
    RescueSwing,
    CurtainCall,
    NightSleep,
    BeepHazard,
}

impl StudioSignState {
    fn resolve(
        state: AirState,
        mood: ActingMood,
        duo_speaking: bool,
        guest_speaking: bool,
        guest_presence: f32,
        guest_name: &str,
        guest_gene_spec: &str,
    ) -> Self {
        if state == AirState::Beep {
            return Self::BeepHazard;
        }
        let band_visible = guest_presence > 0.12 && crate::house_band::is_house_band(guest_name);
        if band_visible {
            return match guest_gene_spec {
                "sad_trombone" => Self::SadOoh,
                "kanedarai" => Self::Zukkoke,
                "harisen" => Self::Harisen,
                "bon_mawari" => Self::BonMawari,
                "eyecatch" => Self::Eyecatch,
                "rescue_swing" => Self::RescueSwing,
                "curtain_call" => Self::CurtainCall,
                "kusudama" => Self::Kusudama,
                "drumroll" => Self::Drumroll,
                "rimshot" => Self::Laugh,
                "yose" => {
                    if guest_speaking {
                        Self::Yoisho
                    } else {
                        Self::Applause
                    }
                }
                "jackpot" => Self::Jackpot,
                "best_ten" => Self::BestTen,
                "opener" => {
                    if guest_speaking {
                        Self::CurtainUp
                    } else {
                        Self::Applause
                    }
                }
                "fanfare" | "ko_brass" | "walk_on" | "outro" | "cancan" => {
                    if guest_speaking {
                        Self::Showtime
                    } else {
                        Self::Applause
                    }
                }
                _ => Self::Showtime,
            };
        }
        if duo_speaking && mood == ActingMood::HypeJump {
            return Self::Laugh;
        }
        Self::OnAirStandby
    }

    const fn is_tame_pinspot(self) -> bool {
        matches!(self, Self::Drumroll)
    }

    const fn is_festive(self) -> bool {
        matches!(
            self,
            Self::CurtainUp
                | Self::Showtime
                | Self::Laugh
                | Self::Applause
                | Self::Yoisho
                | Self::Jackpot
                | Self::BestTen
                | Self::Kusudama
                | Self::Harisen
                | Self::BonMawari
                | Self::Eyecatch
                | Self::RescueSwing
                | Self::CurtainCall
        )
    }

    const fn has_dry_ice_smoke(self) -> bool {
        matches!(
            self,
            Self::BestTen | Self::CurtainUp | Self::Kusudama | Self::Jackpot
        )
    }

    const fn zabuton_count(self) -> i32 {
        match self {
            Self::Jackpot | Self::BestTen | Self::Kusudama | Self::CurtainCall => 6,
            Self::CurtainUp | Self::Showtime | Self::Applause | Self::Yoisho | Self::BonMawari => 5,
            Self::Laugh | Self::Drumroll | Self::Eyecatch => 4,
            Self::Harisen | Self::RescueSwing => 3,
            Self::OnAirStandby | Self::NightSleep | Self::BeepHazard => 2,
            Self::SadOoh | Self::Zukkoke => 1,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::OnAirStandby => "ON AIR",
            Self::CurtainUp => "CURTAIN UP",
            Self::Showtime => "SHOWTIME",
            Self::Laugh => "LAUGH!",
            Self::Applause => "APPLAUSE",
            Self::Drumroll => "DRUMROLL",
            Self::SadOoh => "OOH...",
            Self::Zukkoke => "ZUKKOKE!",
            Self::Yoisho => "YOISHO!",
            Self::Jackpot => "JACKPOT!",
            Self::BestTen => "BEST TEN!",
            Self::Kusudama => "KUSUDAMA!",
            Self::Harisen => "HARISEN!",
            Self::BonMawari => "NEXT ACT!",
            Self::Eyecatch => "EYE CATCH",
            Self::RescueSwing => "NICE SAVE!",
            Self::CurtainCall => "THANK YOU!",
            Self::NightSleep => "GOOD NIGHT",
            Self::BeepHazard => "BEEP!",
        }
    }

    /// Palette chosen for classic 1960s/70s/80s studio warmth while staying strictly disjoint from
    /// test skin (`r>220,g>160,b>140`), cyan (`r<90,g>160,b>180`), and panda-fur (`min>243`) bands.
    const fn palette(self) -> ([u8; 3], [u8; 3], bool) {
        match self {
            Self::OnAirStandby => ([196, 58, 72], [148, 98, 24], false),
            Self::CurtainUp => ([250, 196, 36], [244, 68, 92], true),
            Self::Showtime => ([250, 196, 36], [250, 196, 36], true),
            Self::Laugh => ([244, 68, 92], [250, 196, 36], true),
            Self::Applause => ([52, 211, 120], [250, 196, 36], true),
            Self::Drumroll => ([245, 158, 11], [245, 158, 11], true),
            Self::SadOoh => ([148, 130, 236], [116, 102, 188], false),
            Self::Zukkoke => ([250, 148, 28], [244, 68, 92], true),
            Self::Yoisho => ([245, 92, 56], [250, 196, 36], true),
            Self::Jackpot => ([52, 224, 120], [250, 196, 36], true),
            Self::BestTen => ([250, 204, 28], [52, 218, 120], true),
            Self::Kusudama => ([250, 204, 28], [244, 68, 92], true),
            Self::Harisen => ([244, 68, 92], [250, 196, 36], true),
            Self::BonMawari => ([52, 218, 120], [245, 158, 11], true),
            Self::Eyecatch => ([212, 182, 56], [56, 206, 136], true),
            Self::RescueSwing => ([56, 206, 136], [250, 196, 36], true),
            Self::CurtainCall => ([250, 204, 28], [244, 68, 92], true),
            Self::NightSleep => ([158, 152, 198], [138, 102, 48], false),
            Self::BeepHazard => ([251, 180, 20], [244, 68, 52], true),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_split_flap_card(
    buf: &mut [u8],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    scale: i32,
    ch: char,
    txt_col: [u8; 3],
    flipping: bool,
    flip_lower: bool,
) {
    let half_h = h / 2;
    fill_rect(buf, x, y, w, half_h, [28, 33, 48], 248);
    fill_rect(buf, x, y + half_h, w, h - half_h, [20, 24, 36], 248);
    if flipping {
        let leaf_y = if flip_lower { y + half_h + 1 } else { y + 2 };
        fill_rect(buf, x + 1, leaf_y, (w - 2).max(1), (half_h - 3).max(2), [44, 48, 66], 245);
        let edge_y = if flip_lower { y + h - 3 } else { y + half_h - 2 };
        fill_rect(buf, x + 1, edge_y, (w - 2).max(1), 1, [182, 158, 76], 235);
    }
    if ch != ' ' {
        let gw = 5 * scale;
        let gh = 7 * scale;
        let gx = x + (w - gw) / 2;
        let gy = y + (h - gh) / 2;
        let col = if flipping { [245, 196, 36] } else { txt_col };
        let mut tmp = [0u8; 4];
        let s = ch.encode_utf8(&mut tmp);
        draw_ascii(buf, gx, gy, scale, s, col);
    }
    // Iconic Solari 1px horizontal split-flap center hinge slit & side axle pins
    fill_rect(buf, x, y + half_h, w, 1, [7, 9, 15], 245);
    fill_rect(buf, x, y + half_h - 1, 1, 2, [118, 128, 148], 225);
    fill_rect(buf, x + w - 1, y + half_h - 1, 1, 2, [118, 128, 148], 225);
}

fn draw_static_split_flap_strip(buf: &mut [u8], x0: i32, y0: i32, text: &str, col: [u8; 3]) {
    for (i, ch) in text.chars().take(18).enumerate() {
        let tx = x0 + (i as i32) * 13;
        draw_split_flap_card(buf, tx, y0, 12, 24, 2, ch, col, false, false);
    }
}

fn draw_split_flap_plaque_bg(
    buf: &mut [u8],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    clip: (i32, i32),
) {
    let x0 = x.max(clip.0);
    let x1 = (x + w).min(clip.1);
    if x1 <= x0 || h < 4 {
        return;
    }
    let cw = x1 - x0;
    let half = h / 2;
    fill_rect(buf, x0, y - 1, cw, h + 2, [68, 76, 98], 210);
    fill_rect(buf, x0, y, cw, half, [24, 28, 42], 235);
    fill_rect(buf, x0, y + half, cw, h - half, [16, 19, 30], 235);
    fill_rect(buf, x0, y + half - 1, 2.min(cw), 3, [126, 136, 158], 225);
    fill_rect(buf, (x1 - 2).max(x0), y + half - 1, 2.min(cw), 3, [126, 136, 158], 225);
}

#[allow(clippy::too_many_arguments)]
fn draw_studio_cue_sign(
    buf: &mut [u8],
    cx: i32,
    top_y: i32,
    band_x0: i32,
    band_x1: i32,
    sign: StudioSignState,
    flap_marquee: &SplitFlapRow<10>,
    flap_scoreboard: &SplitFlapRow<14>,
    frame_idx: u64,
) {
    let (txt_col, bulb_col, excited) = sign.palette();
    let box_w = 166;
    let main_h = 36;
    let sub_h = 20;
    let total_h = main_h + sub_h;
    let x0 = (cx - box_w / 2).clamp(band_x0 + 6, (band_x1 - box_w - 6).max(band_x0 + 6));
    let eff_cx = x0 + box_w / 2;
    // Overhead studio rigging rods
    fill_rect(buf, eff_cx - 56, (top_y - 34).max(52), 2, 34, [64, 72, 92], 210);
    fill_rect(buf, eff_cx + 54, (top_y - 34).max(52), 2, 34, [64, 72, 92], 210);
    // Vintage Solari split-flap cabinet + brass rim
    fill_rect(buf, x0 - 2, top_y - 2, box_w + 4, total_h + 4, [82, 90, 112], 238);
    fill_rect(buf, x0, top_y, box_w, total_h, [14, 17, 28], 248);
    fill_rect(buf, x0, top_y + main_h - 1, box_w, 2, [74, 82, 104], 235);

    // Chasing marquee bulbs along top rim
    let phase = if excited {
        ((frame_idx / 3) % 3) as i32
    } else {
        ((frame_idx / 15) % 4) as i32
    };
    for idx in 0..10 {
        let bx = x0 + 10 + idx * 16;
        let lit = if excited {
            (idx + phase) % 2 == 0
        } else {
            (idx + phase) % 4 == 0
        };
        let (col, alpha) = if lit {
            (bulb_col, 245)
        } else {
            ([56, 52, 44], 180)
        };
        fill_rect(buf, bx, top_y + 2, 3, 3, col, alpha);
    }

    // 1. Main 10-card Split-Flap Studio Marquee (`CURTAIN UP`, `BEST TEN!`, `ZUKKOKE!`, etc.)
    for idx in 0..10usize {
        let (ch, flipping, flip_lower) = flap_marquee.slot_state(idx, frame_idx);
        let card_x = x0 + 8 + (idx as i32) * 15;
        draw_split_flap_card(
            buf,
            card_x,
            top_y + 8,
            14,
            24,
            2,
            ch,
            txt_col,
            flipping,
            flip_lower,
        );
    }

    // 2. Showa "The Best Ten" / Quiz 14-card Split-Flap Live Ranking & Scoreboard Sub-Deck
    for idx in 0..14usize {
        let (ch, flipping, flip_lower) = flap_scoreboard.slot_state(idx, frame_idx);
        let card_x = x0 + 6 + (idx as i32) * 11;
        draw_split_flap_card(
            buf,
            card_x,
            top_y + main_h + 2,
            10,
            15,
            1,
            ch,
            [210, 216, 226],
            flipping,
            flip_lower,
        );
    }
}

fn draw_desk_footlights(
    buf: &mut [u8],
    cx: i32,
    desk_y: i32,
    sign: StudioSignState,
    frame_idx: u64,
) {
    if sign == StudioSignState::NightSleep {
        for idx in -5..=5 {
            let lx = cx + idx * 32;
            if idx % 3 == 0 {
                fill_circle(buf, lx, desk_y, 2, [142, 104, 48], 82);
            } else {
                fill_circle(buf, lx, desk_y, 2, [34, 32, 30], 70);
            }
        }
        return;
    }
    if sign.is_tame_pinspot() {
        for idx in -5..=5 {
            let lx = cx + idx * 32;
            if idx == 0 {
                fill_circle(buf, lx, desk_y, 3, [210, 198, 162], 220);
            } else {
                fill_circle(buf, lx, desk_y, 2, [34, 32, 28], 110);
            }
        }
        return;
    }
    let (_txt_col, bulb_col, excited) = sign.palette();
    let phase = ((frame_idx / if excited { 2 } else { 12 }) % 3) as i32;
    for idx in -5..=5 {
        let lx = cx + idx * 32;
        let lit = if excited {
            ((idx + 9 + phase) % 2) == 0
        } else {
            ((idx + 9 + phase) % 3) == 0
        };
        if lit {
            fill_circle(buf, lx, desk_y, 3, bulb_col, if excited { 235 } else { 155 });
        } else {
            fill_circle(buf, lx, desk_y, 2, [58, 52, 42], 140);
        }
    }
}

/// Scalloped crimson velvet Broadway/late-night theater valance swags with golden tassel trim.
fn draw_showbiz_curtain_valance(buf: &mut [u8], band_x0: i32, band_x1: i32, frame_idx: u64) {
    let w = (band_x1 - band_x0).max(1);
    fill_rect(buf, band_x0, 0, w, 12, [96, 14, 36], 235);
    let swags = 5;
    let swag_w = (w / swags).max(24);
    let r = ((swag_w / 2) - 5).clamp(10, 35);
    let sway = (((frame_idx as f32) * 0.05).sin() * 2.0) as i32;
    for i in 0..swags {
        let cx = (band_x0 + i * swag_w + swag_w / 2 + sway).clamp(band_x0 + r + 1, band_x1 - r - 2);
        fill_circle(buf, cx, 6, r, [116, 18, 44], 225);
        // Golden tassel drop between swags
        if i > 0 {
            let tx = (band_x0 + i * swag_w + sway).clamp(band_x0 + 6, band_x1 - 8);
            fill_rect(buf, tx - 1, 8, 3, 14, [218, 165, 32], 235);
            fill_circle(buf, tx, 24, 3, [218, 165, 32], 240);
        }
    }
    fill_rect(buf, band_x0, 11, w, 2, [218, 165, 32], 215);
}

/// Cozy comedy-club gallery audience silhouettes behind the desk rail; they bounce & clap at climaxes!
fn draw_studio_audience_gallery(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    desk_top_y: i32,
    sign: StudioSignState,
    frame_idx: u64,
) {
    let festive = sign.is_festive();
    let zukkoke = sign == StudioSignState::Zukkoke;
    let sad = sign == StudioSignState::SadOoh || sign == StudioSignState::NightSleep || zukkoke;
    let span = (band_x1 - band_x0 - 56).max(60);
    let seats = 7i32;
    for i in 0..seats {
        let tilt_x = if zukkoke { if i % 2 == 0 { 5 } else { -5 } } else { 0 };
        let sx = (band_x0 + 28 + (i * span) / (seats - 1).max(1) + tilt_x)
            .clamp(band_x0 + 14, band_x1 - 16);
        let bob = if festive {
            ((((frame_idx as f32) * 0.48 + (i as f32) * 1.15).sin() * 5.0) as i32).min(1)
        } else if zukkoke {
            5
        } else if sad {
            3
        } else {
            (((frame_idx as f32) * 0.07 + (i as f32) * 0.9).sin() * 1.2) as i32
        };
        let standing_lift = if sign == StudioSignState::CurtainCall { -4 } else { 0 };
        let head_y = desk_top_y - 20 + bob + standing_lift;
        // Rim highlight + dark velvet gallery silhouette
        fill_circle(buf, sx, head_y - 1, 9, [112, 84, 34], if festive { 185 } else { 105 });
        fill_circle(buf, sx, head_y, 8, [12, 16, 30], 230);
        fill_rect(buf, sx - 11, head_y + 7, 22, 14, [12, 16, 30], 235);
        if festive && ((frame_idx as i32 / 3 + i) % 2 == 0) {
            // Tiny golden clap-sparkle beside cheering hands
            fill_rect(buf, sx + 10, head_y + 2, 3, 3, [245, 188, 28], 225);
            fill_rect(buf, sx - 13, head_y + 3, 2, 2, [244, 68, 92], 215);
        }
        // Showa Kayo concert handheld penlights swaying left & right in unison!
        if sign.has_dry_ice_smoke() || sign == StudioSignState::Showtime {
            const PENLIGHT_COLORS: [[u8; 3]; 4] = [
                [216, 62, 134], // rose magenta
                [214, 178, 36], // warm gold
                [56, 206, 136], // emerald mint
                [78, 152, 232], // ice cobalt
            ];
            let pc = PENLIGHT_COLORS[(i as usize) % PENLIGHT_COLORS.len()];
            let sway = (((frame_idx as f32) * 0.24 + (i as f32) * 0.26).sin() * 9.0) as i32;
            let hand_x = (sx + 9).clamp(band_x0 + 4, band_x1 - 4);
            let hand_y = head_y + 6;
            let tip_x = (hand_x + sway).clamp(band_x0 + 4, band_x1 - 4);
            let tip_y = (hand_y - 18).max(400);
            // Tiny dark grip handle
            fill_rect(buf, hand_x - 1, hand_y - 2, 3, 5, [34, 38, 52], 235);
            // Glowing swaying wand shaft (6 interpolated segments)
            for s in 1..=6i32 {
                let wx = hand_x + ((tip_x - hand_x) * s) / 6;
                let wy = hand_y + ((tip_y - hand_y) * s) / 6;
                fill_rect(buf, wx - 1, wy - 1, 3, 3, pc, 95);
                fill_rect(buf, wx, wy, 2, 2, pc, 235);
            }
            // Luminous penlight tip halo + crisp core
            fill_circle(buf, tip_x, tip_y, 4, pc, 68);
            fill_circle(buf, tip_x, tip_y, 2, pc, 245);
        }
    }
}

/// Fluttering showbiz confetti ribbons during festive climaxes (doubled to 36 when Kusudama opens!).
fn draw_showbiz_confetti(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
    kusudama_bonus: bool,
) {
    const COLORS: [[u8; 3]; 4] = [
        [245, 188, 28],
        [236, 64, 96],
        [48, 204, 112],
        [156, 118, 236],
    ];
    let count = if kusudama_bonus { 36u64 } else { 18u64 };
    let inner_w = (band_x1 - band_x0 - 36).max(40) as u64;
    for i in 0..count {
        let drift = (((frame_idx as f32) * 0.11 + (i as f32) * 0.8).sin() * 10.0) as i32;
        let x = band_x0 + 18 + ((i * 73 + frame_idx * 2) % inner_w) as i32 + drift;
        let y = 58 + ((frame_idx * (3 + (i % 3)) + i * 47) % 372) as i32;
        if x >= band_x0 + 8 && x <= band_x1 - 12 {
            let col = COLORS[(i as usize) % COLORS.len()];
            let w = if (frame_idx + i) % 2 == 0 { 5 } else { 3 };
            let h = if (frame_idx + i) % 3 == 0 { 3 } else { 5 };
            fill_rect(buf, x, y, w, h, col, 220);
        }
    }
}

/// Sweeping twin premiere searchlight beams crossing behind the cast during festive peaks.
fn draw_showbiz_searchlights(buf: &mut [u8], band_x0: i32, band_x1: i32, frame_idx: u64) {
    let swing = (((frame_idx as f32) * 0.07).sin() * 44.0) as i32;
    let mid = (band_x0 + band_x1) / 2;
    for step in 0..10i32 {
        let y = 440 - step * 38;
        let w = 18 + step * 5;
        let lx = (band_x0 + 42 + ((mid + swing - (band_x0 + 42)) * step) / 10)
            .clamp(band_x0 + 4, band_x1 - w - 4);
        let rx = (band_x1 - 42 - w - (((band_x1 - 42) - (mid - swing)) * step) / 10)
            .clamp(band_x0 + 4, band_x1 - w - 4);
        fill_rect(buf, lx, y, w, 34, [218, 172, 42], 18);
        fill_rect(buf, rx, y, w, 34, [218, 172, 42], 18);
    }
}

/// Clamped horizontal-scanline ellipse fill for soft stage-floor vapor and spotlight halos.
/// Keeps every pixel strictly inside `[x_min, x_max)` and `y < y_max` so effects never leak
/// into `SIDE_FILL` or below the studio desk rim.
fn fill_ellipse_clamped(
    buf: &mut [u8],
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    x_min: i32,
    x_max: i32,
    y_max: i32,
    c: [u8; 3],
    alpha: u8,
) {
    if rx <= 0 || ry <= 0 || x_max <= x_min {
        return;
    }
    let y0 = (cy - ry).max(0);
    let y1 = (cy + ry).min(y_max);
    let ry_f = ry as f32;
    let rx_f = rx as f32;
    for y in y0..y1 {
        let dy = (y - cy) as f32 / ry_f;
        let span = (1.0 - dy * dy).max(0.0).sqrt() * rx_f;
        let lx = (cx - span as i32).max(x_min);
        let rx_end = (cx + span as i32).min(x_max);
        if rx_end > lx {
            fill_rect(buf, lx, y, rx_end - lx, 1, c, alpha);
        }
    }
}

/// Dramatic Showa Kayo center-stage icy-white hero spotlight cone descending onto the cast
/// during Best Ten #1, Curtain-Up Opener, Kusudama, and Jackpot entrances.
fn draw_showbiz_hero_spotlight(
    buf: &mut [u8],
    cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let sway = (((frame_idx as f32) * 0.045).sin() * 14.0) as i32;
    let target_x = (cx + sway).clamp(band_x0 + 64, band_x1 - 64);
    let top_x = (cx - sway / 3).clamp(band_x0 + 48, band_x1 - 48);
    // All channels kept <= 210 so the beam stays strictly disjoint from skin/fur test thresholds.
    for step in 0..11i32 {
        let y = 26 + step * 40;
        let w = 22 + step * 16;
        let bx = (top_x + ((target_x - top_x) * step) / 10 - w / 2)
            .clamp(band_x0 + 2, band_x1 - w - 2);
        let alpha = (14 + step).min(26) as u8;
        fill_rect(buf, bx, y, w, 40, [196, 214, 240], alpha);
    }
    // Luminous cool-white stage-floor spotlight pool
    fill_ellipse_clamped(
        buf,
        target_x,
        460,
        96,
        14,
        band_x0 + 2,
        band_x1 - 2,
        468,
        [210, 224, 244],
        42,
    );
}

/// Thin sweeping Showa TV music-show laser beams fanning down from the left & right truss rigs.
/// All channels remain strictly disjoint from `skin`, `cyan`, and `fur` test thresholds and
/// clamped inside `[band_x0 + 2, band_x1 - 2)` above the studio desk rim (`y < 466`).
fn draw_showbiz_laser_beams(buf: &mut [u8], band_x0: i32, band_x1: i32, frame_idx: u64) {
    const LASER_COLORS: [[u8; 3]; 3] = [
        [48, 214, 138], // neon emerald
        [216, 56, 148], // razor magenta
        [82, 148, 238], // sapphire ice
    ];
    let x_min = band_x0 + 2;
    let x_max = band_x1 - 2;
    let span = (x_max - x_min).max(64);
    let lx0 = x_min + 26;
    let rx0 = x_max - 26;
    let y0 = 32;
    let t = frame_idx as f32;
    for k in 0..3i32 {
        let c = LASER_COLORS[k as usize];
        let sweep = ((t * (0.055 + k as f32 * 0.017) + k as f32 * 1.4).sin() * 52.0) as i32;
        let left_tx = (x_min + span / 3 + k * (span / 6) + sweep).clamp(x_min + 6, x_max - 6);
        let right_tx = (x_max - span / 3 - k * (span / 6) - sweep).clamp(x_min + 6, x_max - 6);
        draw_thin_laser(buf, lx0, y0, left_tx, 448, x_min, x_max, 466, c);
        draw_thin_laser(buf, rx0, y0, right_tx, 448, x_min, x_max, 466, c);
    }
}

fn draw_thin_laser(
    buf: &mut [u8],
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    x_min: i32,
    x_max: i32,
    y_max: i32,
    c: [u8; 3],
) {
    let steps = (y1 - y0).abs().max((x1 - x0).abs()).max(1);
    for s in (0..=steps).step_by(2) {
        let x = x0 + ((x1 - x0) * s) / steps;
        let y = y0 + ((y1 - y0) * s) / steps;
        if x >= x_min + 1 && x + 1 < x_max && y >= 0 && y < y_max {
            // Soft outer halo + razor-thin 1px laser core
            fill_rect(buf, x - 1, y, 3, 2, c, 36);
            fill_rect(buf, x, y, 1, 2, c, 175);
        }
    }
}

/// Recessed glass-walled Studio B window cycling autonomously through 5 completely different
/// TV programs (`NEWS`, `COOK`, `QUIZ`, `SUMO`, `WEATHER`) behind the endless foreground opening act!
/// Every RGB channel is kept strictly disjoint from `skin` (`r > 220`), `cyan`, and `fur` thresholds.
fn draw_background_main_shows(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let win_w = 224.min((band_x1 - band_x0 - 36).max(120));
    let win_h = 104;
    let wx = (stage_cx - win_w / 2).clamp(band_x0 + 18, band_x1 - win_w - 18);
    let wy = 148;
    let show_idx = ((frame_idx / 180) % 7) as usize;
    const SHOW_NAMES: [&str; 7] = [
        "NEWS", "COOK", "QUIZ", "SUMO", "WEATHER", "TALK", "DRAMA",
    ];
    let title = format!("MAIN: {}", SHOW_NAMES[show_idx]);

    // Metallic studio-window bezel + dark recessed interior
    fill_rect(buf, wx - 4, wy - 4, win_w + 8, win_h + 8, [44, 50, 66], 230);
    fill_rect(buf, wx, wy, win_w, win_h, [18, 24, 40], 225);

    // Inner show-specific set (strictly inside wx+2..wx+win_w-2, wy+18..wy+win_h-2)
    let ix = wx + 2;
    let iy = wy + 18;
    let iw = win_w - 4;
    let ih = win_h - 20;
    let t = frame_idx as i32;
    match show_idx {
        0 => {
            // NEWS: anchor silhouette at blue desk + scrolling crimson breaking ticker
            fill_rect(buf, ix, iy, iw, ih, [20, 34, 68], 220);
            fill_rect(buf, ix + 10, iy + 8, 56, 32, [38, 66, 118], 215);
            fill_rect(buf, ix + 16, iy + 18, 12, 16, [72, 128, 192], 220);
            fill_rect(buf, ix + 34, iy + 14, 14, 20, [56, 168, 124], 220);
            // News anchor silhouette
            let ax = ix + iw / 2 + 18;
            fill_circle(buf, ax, iy + 30, 9, [26, 30, 44], 235);
            fill_rect(buf, ax - 15, iy + 39, 30, 22, [26, 30, 44], 235);
            fill_rect(buf, ix + 24, iy + 54, iw - 48, 14, [42, 74, 132], 230);
            // Scrolling breaking-news ticker bar
            fill_rect(buf, ix, iy + ih - 14, iw, 12, [176, 32, 48], 235);
            let tick_x = ix + iw - ((t * 3) % (iw + 48));
            for seg in 0..4 {
                let sx = tick_x + seg * 18;
                if sx >= ix + 2 && sx + 10 < ix + iw {
                    fill_rect(buf, sx, iy + ih - 10, 10, 4, [212, 198, 144], 230);
                }
            }
        }
        1 => {
            // COOK: warm kitchen tile backdrop, chef hat silhouette, simmering pot & rising steam
            fill_rect(buf, ix, iy, iw, ih, [64, 42, 24], 220);
            fill_rect(buf, ix, iy + 54, iw, ih - 54, [96, 72, 46], 230);
            // Chef silhouette + tall white-ish toque (r <= 212)
            let cx = ix + iw / 2 - 28;
            fill_rect(buf, cx - 7, iy + 8, 14, 16, [206, 204, 190], 235);
            fill_rect(buf, cx - 9, iy + 22, 18, 4, [188, 184, 168], 235);
            fill_circle(buf, cx, iy + 34, 8, [30, 28, 34], 235);
            fill_rect(buf, cx - 14, iy + 42, 28, 14, [196, 192, 178], 230);
            // Simmering pot + glowing stove flame + rising wavy steam
            let px = ix + iw / 2 + 28;
            fill_rect(buf, px - 18, iy + 42, 36, 16, [120, 128, 144], 235);
            fill_rect(buf, px - 22, iy + 44, 44, 3, [156, 164, 178], 235);
            fill_rect(buf, px - 12, iy + 58, 24, 3, [208, 104, 34], 235);
            for s in 0..3 {
                let sy = iy + 36 - ((t / 2 + s * 9) % 24);
                let sx = px - 10 + s * 10 + (((frame_idx as f32 * 0.15 + s as f32).sin() * 4.0) as i32);
                fill_circle(buf, sx, sy, 4, [208, 212, 224], 150);
            }
        }
        2 => {
            // QUIZ: 3 buzzing contestant podiums, flashing answer tiles, spinning beacon
            fill_rect(buf, ix, iy, iw, ih, [44, 22, 68], 225);
            const TILE_COLORS: [[u8; 3]; 4] = [
                [196, 48, 86],
                [48, 132, 206],
                [52, 186, 112],
                [210, 168, 34],
            ];
            let active = ((frame_idx / 12) % 4) as usize;
            for k in 0..4usize {
                let tx = ix + 24 + (k as i32) * 44;
                let alpha = if k == active { 235 } else { 115 };
                fill_rect(buf, tx, iy + 8, 34, 20, TILE_COLORS[k], alpha);
            }
            // 3 contestant silhouettes behind glowing podiums
            for p in 0..3i32 {
                let px = ix + 44 + p * 66;
                fill_circle(buf, px, iy + 42, 7, [22, 20, 34], 235);
                fill_rect(buf, px - 11, iy + 49, 22, 10, [22, 20, 34], 235);
                let buzz = (frame_idx / 18 + p as u64) % 3 == 0;
                fill_rect(buf, px - 16, iy + 58, 32, 20, if buzz { [210, 168, 34] } else { [66, 52, 108] }, 230);
            }
        }
        3 => {
            // SUMO: hanging shrine canopy, clay dohyo ring, two wrestlers facing off
            fill_rect(buf, ix, iy, iw, ih, [42, 34, 28], 225);
            // Overhead canopy + tassels
            fill_rect(buf, ix + 34, iy + 4, iw - 68, 12, [96, 72, 42], 235);
            fill_rect(buf, ix + 34, iy + 16, 4, 18, [186, 42, 48], 235);
            fill_rect(buf, ix + iw - 38, iy + 16, 4, 18, [64, 152, 86], 235);
            // Clay ring floor
            fill_ellipse_clamped(buf, ix + iw / 2, iy + 68, 86, 18, ix, ix + iw, iy + ih, [186, 154, 106], 225);
            // Wrestler silhouettes lunging gently toward center
            let lunge = (((frame_idx as f32 * 0.16).sin() * 6.0) as i32).abs();
            let lx = ix + iw / 2 - 28 + lunge;
            let rx = ix + iw / 2 + 28 - lunge;
            fill_circle(buf, lx, iy + 42, 8, [30, 26, 26], 235);
            fill_rect(buf, lx - 10, iy + 48, 20, 18, [30, 26, 26], 235);
            fill_circle(buf, rx, iy + 42, 8, [30, 26, 26], 235);
            fill_rect(buf, rx - 10, iy + 48, 20, 18, [30, 26, 26], 235);
            // Gyoji fan accent
            fill_circle(buf, ix + iw / 2, iy + 52, 5, [206, 168, 42], 235);
        }
        4 => {
            // WEATHER: deep sky board, emerald stylized island, drifting clouds, sun & rain bars
            fill_rect(buf, ix, iy, iw, ih, [22, 52, 78], 220);
            fill_rect(buf, ix + 84, iy + 22, 34, 48, [56, 148, 88], 220);
            fill_rect(buf, ix + 108, iy + 14, 24, 20, [56, 148, 88], 220);
            // Sun symbol
            fill_circle(buf, ix + 44, iy + 26, 11, [212, 168, 38], 230);
            // Drifting cloud bank
            let cx = ix + 110 + ((t / 2) % 68) - 24;
            fill_circle(buf, cx, iy + 30, 10, [198, 208, 224], 215);
            fill_circle(buf, cx + 12, iy + 32, 8, [198, 208, 224], 215);
            // Rain ticks
            for r in 0..4 {
                let ry = iy + 44 + ((t * 2 + r * 7) % 24);
                fill_rect(buf, cx - 2 + r * 6, ry, 2, 5, [86, 148, 212], 215);
            }
            // Presenter silhouette on right
            fill_circle(buf, ix + iw - 30, iy + 36, 7, [26, 30, 42], 235);
            fill_rect(buf, ix + iw - 40, iy + 43, 20, 34, [26, 30, 42], 235);
        }
        5 => {
            // TALK: classic late-night talk show skyline, potted studio palm, host desk & guest sofa
            fill_rect(buf, ix, iy, iw, ih, [18, 24, 46], 230);
            for b in 0..7i32 {
                let bx = ix + 10 + b * 30;
                let bh = 22 + ((b * 13) % 24);
                fill_rect(buf, bx, iy + 52 - bh, 22, bh, [30, 38, 66], 230);
                let twinkle = if ((t / 14 + b) % 2) == 0 { [208, 178, 68] } else { [132, 148, 186] };
                fill_rect(buf, bx + 5, iy + 56 - bh, 4, 4, twinkle, 215);
                fill_rect(buf, bx + 13, iy + 62 - bh, 4, 4, [204, 172, 64], 195);
            }
            fill_rect(buf, ix, iy + 52, iw, ih - 52, [68, 42, 34], 235);
            // Potted studio palm on left
            fill_rect(buf, ix + 18, iy + 44, 10, 14, [138, 86, 48], 235);
            fill_circle(buf, ix + 23, iy + 36, 10, [46, 126, 76], 225);
            // Host behind mahogany talk desk + nodding guest on velvet sofa
            let nod = (((frame_idx as f32 * 0.14).sin() * 2.0) as i32).abs();
            fill_circle(buf, ix + 78, iy + 36, 7, [24, 26, 38], 240);
            fill_rect(buf, ix + 56, iy + 46, 48, 22, [108, 66, 38], 240);
            fill_rect(buf, ix + 124, iy + 44, 68, 22, [128, 38, 56], 235);
            fill_circle(buf, ix + 146, iy + 35 + nod, 7, [26, 28, 40], 240);
            fill_circle(buf, ix + 172, iy + 36, 7, [26, 28, 40], 240);
        }
        _ => {
            // DRAMA: Showa 2-hour cliffside suspense drama — dark sea cliff, crashing surf & lighthouse beam
            fill_rect(buf, ix, iy, iw, ih, [16, 26, 48], 230);
            // Lighthouse tower + sweeping search beam
            let lx = ix + 34;
            fill_rect(buf, lx - 4, iy + 18, 8, 28, [178, 182, 194], 235);
            let beam_w = 64 + (((frame_idx as f32 * 0.11).sin() * 42.0) as i32);
            fill_rect(buf, lx + 4, iy + 18, beam_w.max(16), 8, [208, 196, 132], 74);
            // Craggy sea-cliff silhouette on right + lone detective coat silhouette
            fill_rect(buf, ix + iw - 92, iy + 34, 92, 46, [34, 36, 46], 240);
            fill_circle(buf, ix + iw - 64, iy + 22, 6, [20, 22, 30], 245);
            fill_rect(buf, ix + iw - 72, iy + 28, 16, 18, [20, 22, 30], 245);
            // Rolling sea + crashing whitecap foam (r <= 208)
            fill_rect(buf, ix, iy + 56, iw - 84, ih - 56, [26, 58, 96], 235);
            let surge = ((t / 3) % 14) - 7;
            fill_ellipse_clamped(
                buf,
                ix + iw - 92 + surge,
                iy + 64,
                22,
                6,
                ix,
                ix + iw,
                iy + ih,
                [196, 208, 224],
                185,
            );
        }
    }

    // Subtle glass reflection sheen & top-bar live indicator
    for stripe in 0..2 {
        let rx = wx + 28 + stripe * 96;
        fill_rect(buf, rx, wy + 18, 12, win_h - 20, [202, 214, 232], 14);
    }
    fill_rect(buf, wx, wy, win_w, 16, [24, 28, 42], 235);
    let tally_on = (frame_idx / 10) % 2 == 0;
    fill_circle(
        buf,
        wx + 10,
        wy + 8,
        3,
        if tally_on { [208, 38, 52] } else { [84, 28, 34] },
        245,
    );
    draw_ascii(buf, wx + 18, wy + 4, 1, &title, [212, 214, 224]);
    // Thin subtle vertical glass mullion dividing the control booth window
    fill_rect(buf, wx + win_w / 2, wy + 16, 2, win_h - 16, [44, 50, 66], 165);
}

/// Wooden Yose `前座` (opening-act) flip-card stand at the left stage corner + impatient
/// stagehand `MAKI!` cue card peeking from the right wing whenever the background TV show moves on.
fn draw_zenza_mekuri_and_maki_cue(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    sign: StudioSignState,
    frame_idx: u64,
) {
    // Left-corner wooden Yose mekuri flip-card stand — flips to Featured Corner title when active!
    let mx = (band_x0 + 8).max(band_x0 + 2);
    let my = 414;
    if mx + 44 < band_x1 - 4 {
        let (top_tag, bot_tag) = match sign {
            StudioSignState::BestTen => ("TOP10", "CORNR"),
            StudioSignState::Yoisho => ("OGIRI", "YOSE"),
            StudioSignState::Eyecatch => ("CH.88", "CM-ID"),
            StudioSignState::RescueSwing => ("SAVE!", "BAND"),
            StudioSignState::CurtainCall => ("BOW!", "NEXT"),
            StudioSignState::NightSleep => ("EN-FM", "ZZZ.."),
            _ => ("ZENZA", "OPEN"),
        };
        fill_rect(buf, mx, my, 40, 50, [86, 56, 30], 240);
        fill_rect(buf, mx + 3, my + 4, 34, 40, [204, 198, 174], 240);
        draw_ascii(buf, mx + 5, my + 12, 1, top_tag, [34, 36, 48]);
        fill_rect(buf, mx + 6, my + 24, 28, 2, [176, 36, 48], 220);
        draw_ascii(buf, mx + 5, my + 30, 1, bot_tag, [64, 62, 72]);
    }

    // Impatient stagehand `MAKI!` cue card peeking from the right wing during the back half of each show
    let phase = frame_idx % 180;
    if sign != StudioSignState::NightSleep && phase >= 115 {
        const URGENCY: [&str; 4] = ["MAKI!", "NEXT!", "WRAP!", "GO!"];
        let label = URGENCY[((frame_idx / 180) as usize) % URGENCY.len()];
        let peek = ((phase - 115).min(12) as i32) * 5;
        let bob = (((frame_idx as f32) * 0.35).sin() * 4.0) as i32;
        let cx = (band_x1 - peek - 6).max(band_x0 + 20);
        let cy = 358 + bob;
        let cw = 52.min(band_x1 - cx - 2);
        if cw >= 28 {
            fill_rect(buf, cx - 2, cy - 2, cw + 4, 28, [196, 36, 52], 235);
            fill_rect(buf, cx, cy, cw, 24, [212, 206, 178], 245);
            draw_ascii(buf, cx + 6, cy + 8, 1, label, [34, 30, 42]);
        }
    }
}

/// Warm polished theater oak floorboards (`y0..y1`) with subtle camera-coupled board seams.
fn draw_theater_hardwood_floor(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    y0: i32,
    y1: i32,
    camera_x: f32,
) {
    let span = (band_x1 - band_x0).max(32);
    let rows = (y1 - y0).max(1);
    for dy in 0..rows {
        let y = y0 + dy;
        let plank = if (dy / 6) % 2 == 0 {
            [32, 25, 20]
        } else {
            [26, 20, 17]
        };
        fill_rect(buf, band_x0, y, span, 1, plank, 195);
        if dy % 6 == 0 {
            fill_rect(buf, band_x0, y, span, 1, [16, 12, 12], 130);
        } else if dy % 6 == 3 {
            let depth = (dy + 1) as f32 / rows as f32;
            let seam_step = (44.0 + depth * 28.0) as i32;
            let shift = ((camera_x * (0.35 + depth * 0.35)) as i32).rem_euclid(seam_step);
            let mut sx = band_x0 + shift;
            while sx < band_x1 - 2 {
                fill_rect(buf, sx, y, 2, 3.min(y1 - y), [18, 14, 13], 120);
                sx += seam_step;
            }
        }
    }
}

/// Stage Breathing Form I (`舞台の呼吸・壱の型`): plunges the house & background studio into
/// hushed velvet blackout while cutting a single warm theatrical follow-spot cone onto center stage.
fn draw_theater_blackout_pinspot(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let breath = (((frame_idx as f32) * 0.55).sin() * 3.0) as i32;
    let cx = (stage_cx + breath / 2).clamp(band_x0 + 56, band_x1 - 56);
    let mut y = 0i32;
    while y < 468 {
        let progress = (y as f32 / 468.0).clamp(0.0, 1.0);
        let half_w = 18 + (progress * 74.0) as i32;
        let cone_l = (cx - half_w).clamp(band_x0, band_x1);
        let cone_r = (cx + half_w).clamp(band_x0, band_x1);
        let pen_l = (cone_l - 12).max(band_x0);
        let pen_r = (cone_r + 12).min(band_x1);

        // Deep velvet house blackout outside the follow-spot
        if pen_l > band_x0 {
            fill_rect(buf, band_x0, y, pen_l - band_x0, 2, [5, 7, 14], 196);
        }
        if band_x1 > pen_r {
            fill_rect(buf, pen_r, y, band_x1 - pen_r, 2, [5, 7, 14], 196);
        }
        // Soft optical follow-spot penumbra shoulders
        if cone_l > pen_l {
            fill_rect(buf, pen_l, y, cone_l - pen_l, 2, [5, 7, 14], 112);
        }
        if pen_r > cone_r {
            fill_rect(buf, cone_r, y, pen_r - cone_r, 2, [5, 7, 14], 112);
        }
        // Warm tungsten beam core inside the pinspot (`r <= 208`)
        if y >= 14 && cone_r > cone_l {
            fill_rect(buf, cone_l, y, cone_r - cone_l, 2, [206, 198, 172], 20);
        }
        y += 2;
    }

    // Crisp warm tungsten follow-spot pool on the stage floorboards
    fill_ellipse_clamped(
        buf,
        cx,
        458,
        84,
        12,
        band_x0 + 2,
        band_x1 - 2,
        468,
        [210, 202, 176],
        74,
    );
}

/// Warm Broadway house-lights release bloom right as a hushed Drumroll breaks into applause or climax.
fn draw_theater_house_swell(buf: &mut [u8], band_x0: i32, band_x1: i32, rem_frames: u32) {
    let w = (band_x1 - band_x0).max(0);
    let alpha = ((rem_frames.min(24) * 2) as u8).min(48);
    if alpha > 0 {
        fill_rect(buf, band_x0, 0, w, 468, [208, 176, 74], alpha);
    }
}

/// Stage Breathing Form II (`舞台の呼吸・弐の型`): classy late-night TV Station-ID Eyecatch bumper card
/// displayed during commercial-break / corner-transition vibraphone jingles (`StudioSignState::Eyecatch`).
fn draw_showbiz_eyecatch_card(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let cw = 196.min((band_x1 - band_x0 - 28).max(120));
    let ch = 68;
    let cx = (stage_cx - cw / 2).clamp(band_x0 + 14, band_x1 - cw - 14);
    let cy = 166;
    // Double brass-gold frame + midnight velvet station plaque (`r <= 210`)
    fill_rect(buf, cx - 3, cy - 3, cw + 6, ch + 6, [206, 172, 54], 240);
    fill_rect(buf, cx, cy, cw, ch, [18, 24, 44], 245);
    fill_rect(buf, cx + 4, cy + 4, cw - 8, 2, [156, 128, 44], 210);
    fill_rect(buf, cx + 4, cy + ch - 6, cw - 8, 2, [156, 128, 44], 210);

    // 4-note jazz vibraphone equalizer bars on the left
    const CHIME_COLS: [[u8; 3]; 4] = [
        [208, 176, 56],
        [56, 204, 136],
        [82, 152, 226],
        [206, 76, 112],
    ];
    for b in 0..4i32 {
        let bounce = (((frame_idx as f32) * 0.36 + (b as f32) * 0.9).sin().abs() * 22.0) as i32;
        let bh = (10 + bounce).min(34);
        let bx = cx + 14 + b * 9;
        let by = cy + 50 - bh;
        fill_rect(buf, bx, by, 6, bh, CHIME_COLS[b as usize], 235);
    }

    // Station-ID typography
    let tx = cx + 56;
    draw_ascii(buf, tx, cy + 14, 1, "BUNSHIN TV CH.88", [208, 182, 76]);
    fill_rect(buf, tx, cy + 26, (cw - 68).max(40), 2, [186, 46, 68], 225);
    draw_ascii(buf, tx, cy + 33, 1, "EYE-CATCH BUMPER", [208, 212, 224]);
    draw_ascii(buf, tx, cy + 46, 1, "STAY TUNED...", [124, 188, 156]);
}

/// Stage Breathing Form III (`舞台の呼吸・参の型` — スベり救済): cheerful showbiz lifebuoy ring
/// (`助け舟・救命浮き輪`) & rising brass eighth-notes thrown onto stage by the Bandmaster!
fn draw_bandmaster_rescue_lifebuoy(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let raw_x = if stage_cx + 124 < band_x1 - 24 {
        stage_cx + 114
    } else {
        stage_cx - 114
    };
    let lx = raw_x.clamp(band_x0 + 28, band_x1 - 28);
    let bob = (((frame_idx as f32) * 0.24).sin() * 6.0) as i32;
    let ly = 216 + bob;

    // Crimson & cream lifebuoy ring (`r <= 208`)
    fill_circle(buf, lx, ly, 18, [198, 44, 62], 240);
    fill_rect(buf, lx - 18, ly - 3, 36, 6, [206, 200, 182], 240);
    fill_rect(buf, lx - 3, ly - 18, 6, 36, [206, 200, 182], 240);
    fill_circle(buf, lx, ly, 9, [22, 28, 46], 245);

    // Rising golden jazz rescue notes beside the lifebuoy
    for n in 0..3i32 {
        let ny = ly - 16 - (((frame_idx as i32 / 2) + n * 11) % 28);
        let nx = (lx - 14 + n * 14).clamp(band_x0 + 8, band_x1 - 12);
        fill_circle(buf, nx, ny, 3, [208, 178, 56], 235);
        fill_rect(buf, nx + 2, ny - 9, 2, 9, [208, 178, 56], 235);
        fill_rect(buf, nx + 2, ny - 9, 5, 2, [56, 204, 136], 230);
    }
}

/// Stage Breathing Form III (`舞台の呼吸・参の型` — 一座カーテンコール): crimson velvet side-drape
/// wings with golden tie-back cords, warm proscenium bow glow, and 3 tossed rose bouquets on the apron.
fn draw_curtain_call_ensemble(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let w = (band_x1 - band_x0).max(0);
    fill_rect(buf, band_x0, 0, w, 468, [208, 176, 74], 22);

    // Drawn crimson velvet side-curtain wings (`袖幕`) + golden tassel tie-backs
    let wing_w = 18.min(w / 8);
    if wing_w >= 8 {
        let lx = band_x0 + 2;
        let rx = band_x1 - wing_w - 2;
        fill_rect(buf, lx, 28, wing_w, 438, [136, 22, 42], 225);
        fill_rect(buf, lx + wing_w - 3, 28, 2, 438, [178, 36, 58], 225);
        fill_rect(buf, lx, 246, wing_w + 3, 4, [206, 172, 54], 240);

        fill_rect(buf, rx, 28, wing_w, 438, [136, 22, 42], 225);
        fill_rect(buf, rx + 1, 28, 2, 438, [178, 36, 58], 225);
        fill_rect(buf, rx - 3, 246, wing_w + 3, 4, [206, 172, 54], 240);
    }

    // 3 tossed stage-apron rose bouquets (`花束投げ入れ`) resting along the polished oak stage front
    for k in -1..=1i32 {
        let bx = (stage_cx + k * 92).clamp(band_x0 + 34, band_x1 - 34);
        let settle = (((frame_idx as f32 * 0.18 + k as f32).sin().abs()) * 3.0) as i32;
        let by = 454 - settle;
        // Emerald stems + gold ribbon wrap + 3 crimson rose buds (`r <= 208`)
        fill_rect(buf, bx - 7, by, 14, 5, [48, 168, 96], 235);
        fill_rect(buf, bx - 3, by + 1, 6, 4, [208, 176, 54], 240);
        fill_circle(buf, bx - 5, by - 2, 3, [198, 42, 68], 240);
        fill_circle(buf, bx, by - 4, 3, [206, 56, 82], 245);
        fill_circle(buf, bx + 5, by - 2, 3, [198, 42, 68], 240);
    }
}

/// Overnight 22:00–06:00 JST bedside night-lamp veil (`おやすみ深夜便`): dims dark-room screen glare,
/// quiets the busy backdrop into a warm midnight-indigo study, and hangs a calm crescent moon & stars.
fn draw_night_sleep_bedside_veil(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let w = (band_x1 - band_x0).max(0);
    // Soft midnight-indigo bedroom dimmer (`alpha = 122`) + warm low amber bedside glow near desk
    fill_rect(buf, band_x0, 0, w, 468, [6, 9, 20], 122);
    fill_rect(buf, band_x0, 396, w, 72, [74, 52, 26], 24);

    // Calm crescent moon & 3 slow-breathing stars in the upper studio wing (`r <= 196`)
    let moon_x = (stage_cx - 126).clamp(band_x0 + 24, band_x1 - 24);
    let moon_y = 64;
    fill_circle(buf, moon_x, moon_y, 11, [192, 182, 132], 185);
    fill_circle(buf, moon_x + 4, moon_y - 3, 9, [10, 14, 28], 235);
    const STARS: [(i32, i32); 3] = [(26, -12), (144, -8), (238, 6)];
    for (idx, &(dx, dy)) in STARS.iter().enumerate() {
        let sx = moon_x + dx;
        let sy = (moon_y + dy).max(20);
        if sx > band_x0 + 8 && sx < band_x1 - 8 {
            let pulse = (((frame_idx as f32) * 0.04 + idx as f32 * 1.7).sin() * 45.0) as i32;
            let a = (110 + pulse).clamp(60, 165) as u8;
            fill_rect(buf, sx, sy, 2, 2, [178, 184, 212], a);
        }
    }
}

/// Softly rising `Z` / `z` sleep bubbles above Mac and PC during 22:00–06:00 JST bedside mode.
fn draw_sleepy_cast_zzz(
    buf: &mut [u8],
    nx: i32,
    ny: i32,
    rx: i32,
    ry: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    for (actor_idx, &(ax, ay)) in [(nx, ny), (rx, ry)].iter().enumerate() {
        for step in 0..2i32 {
            let cycle = ((frame_idx as i32 / 4) + actor_idx as i32 * 19 + step * 17).rem_euclid(36);
            let zx = ax + 18 + step * 10 + ((cycle / 6) % 3);
            let zy = (ay - 128 - cycle).clamp(48, 440);
            if zx >= band_x0 + 6 && zx + 10 < band_x1 - 6 {
                draw_ascii(buf, zx, zy, 1, "Z", [164, 170, 206]);
            }
        }
    }
}

/// Billowing Showa TV music-show dry-ice CO2 white smoke rolling across the stage floor.
/// Strictly uses cool icy-blue-white tones (`r <= 212`) clamped above `floor_y` so faces,
/// avatars, `SIDE_FILL`, and `CB_LINEUP_Y` remain untouched.
fn draw_dry_ice_floor_smoke(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    floor_y: i32,
    frame_idx: u64,
) {
    let x_min = band_x0 + 2;
    let x_max = band_x1 - 2;
    let span = (x_max - x_min).max(64);
    let t = frame_idx as f32;

    // Layer 1: deep cool creeping CO2 carpet hugging the entire stage rim
    for i in 0..11i32 {
        let base_x = x_min + (span * i) / 10;
        let drift = ((t * 0.055 + i as f32 * 0.9).sin() * 14.0) as i32;
        let lift = ((t * 0.04 + i as f32 * 1.3).cos() * 4.0) as i32;
        let rx = 38 + (i % 3) * 8;
        let ry = 16 + (i % 2) * 5;
        fill_ellipse_clamped(
            buf,
            base_x + drift,
            floor_y - 6 - lift,
            rx,
            ry,
            x_min,
            x_max,
            floor_y,
            [162, 184, 214],
            74,
        );
    }

    // Layer 2: expanding dry-ice plumes surging inward from left & right wing vents
    for i in 0..4i32 {
        let phase = (t * 0.032 + i as f32 * 0.25).fract();
        let spread = (phase * (span as f32 * 0.42)) as i32;
        let rx = 26 + (phase * 28.0) as i32;
        let ry = 13 + (phase * 14.0) as i32;
        let cy = floor_y - 10 - (phase * 16.0) as i32;
        let alpha = ((1.0 - phase * 0.45) * 92.0) as u8;
        fill_ellipse_clamped(buf, x_min + 12 + spread, cy, rx, ry, x_min, x_max, floor_y, [192, 210, 234], alpha);
        fill_ellipse_clamped(buf, x_max - 12 - spread, cy, rx, ry, x_min, x_max, floor_y, [192, 210, 234], alpha);
    }

    // Layer 3: luminous icy-white curling crests skimming along the top of the smoke bank
    for i in 0..7i32 {
        let base_x = x_min + 22 + ((span - 44) * i) / 6;
        let sway = ((t * 0.07 + i as f32 * 1.15).sin() * 12.0) as i32;
        let bob = ((t * 0.05 + i as f32 * 0.75).cos() * 5.0) as i32;
        let rx = 24 + (i % 2) * 10;
        let ry = 9 + (i % 3) * 3;
        fill_ellipse_clamped(
            buf,
            base_x + sway,
            floor_y - 14 - bob,
            rx,
            ry,
            x_min,
            x_max,
            floor_y,
            [212, 226, 244],
            88,
        );
    }
}

/// Glittering variety-hall disco mirrorball above the marquee sign.
fn draw_showbiz_mirrorball(buf: &mut [u8], cx: i32, band_x0: i32, band_x1: i32, frame_idx: u64) {
    let mx = cx.clamp(band_x0 + 36, band_x1 - 36);
    let my = 46;
    fill_rect(buf, mx, 12, 2, 20, [140, 148, 168], 210);
    fill_circle(buf, mx, my, 14, [72, 82, 108], 245);
    let spin = (frame_idx / 2) as i32;
    for row in -2..=2i32 {
        for col in -2..=2i32 {
            if row * row + col * col <= 5 {
                let fx = mx + col * 4;
                let fy = my + row * 4;
                let glint = ((row + col + spin) % 3) == 0;
                let c = if glint { [218, 188, 64] } else { [152, 164, 196] };
                fill_rect(buf, fx - 1, fy - 1, 3, 3, c, 240);
            }
        }
    }
    for s in 0..4i32 {
        let ang = (frame_idx as f32) * 0.14 + (s as f32) * 1.57;
        let sx = (mx + (ang.cos() * 24.0) as i32).clamp(band_x0 + 10, band_x1 - 14);
        let sy = (my + (ang.sin() * 14.0) as i32).clamp(20, 82);
        fill_rect(buf, sx, sy, 3, 3, [245, 188, 28], 220);
    }
}

/// Showa Dorifu / Shinkigeki aluminum washtub (`Kanedarai`) dropping on a rope with comic stars!
fn draw_kanedarai_drop(buf: &mut [u8], cx: i32, band_x0: i32, band_x1: i32, frame_idx: u64) {
    let tx = cx.clamp(band_x0 + 46, band_x1 - 46);
    let bounce = (((frame_idx as f32) * 0.55).sin().abs() * 14.0) as i32;
    let ty = 156 - bounce;
    fill_rect(buf, tx, 126, 2, (ty - 126).max(4), [148, 132, 96], 210);
    // Metallic slate-silver trapezoid tub body + rolled rim
    fill_rect(buf, tx - 30, ty, 60, 4, [202, 210, 224], 250);
    fill_rect(buf, tx - 26, ty + 4, 52, 14, [164, 176, 198], 245);
    fill_rect(buf, tx - 22, ty + 8, 44, 3, [126, 138, 162], 235);
    // Comic impact star bursts
    for k in [-36i32, 34i32] {
        let sx = (tx + k).clamp(band_x0 + 10, band_x1 - 14);
        fill_rect(buf, sx, ty + 4, 5, 5, [250, 196, 36], 235);
    }
}

/// Twin Vegas game-show prize wheels spinning beside the `JACKPOT!` marquee.
fn draw_vegas_jackpot_wheels(
    buf: &mut [u8],
    cx: i32,
    top_y: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    const SEGS: [[u8; 3]; 3] = [[245, 188, 28], [236, 64, 96], [48, 204, 112]];
    let wy = top_y + 17;
    for side in [-102i32, 102i32] {
        let wx = cx + side;
        if wx >= band_x0 + 18 && wx <= band_x1 - 18 {
            fill_circle(buf, wx, wy, 13, [24, 28, 46], 240);
            let rot = ((frame_idx / 2) as usize) % 3;
            fill_circle(buf, wx, wy, 10, SEGS[rot], 230);
            fill_circle(buf, wx, wy, 5, SEGS[(rot + 1) % 3], 245);
        }
    }
}

/// Showa Golden Kusudama split-open hemispheres, unrolling crimson-gold Victory Tare-Maku banner
/// (`V-1ST`), and arcing concert paper-tape streamers (`紙テープ`) on full Zabuton / 9000+ PTS!
fn draw_kusudama_and_taremaku(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    // Position cleanly on the left wing beside the Solari board; flip to right wing if panned left
    let left_cand = stage_cx - 122;
    let kx = if left_cand >= band_x0 + 26 {
        left_cand
    } else {
        (stage_cx + 122).clamp(band_x0 + 26, band_x1 - 26)
    };
    let ky = 68;
    fill_rect(buf, kx, 14, 2, 42, [218, 165, 32], 225);
    // Split-open left & right golden brocade Kusudama shells
    fill_circle(buf, kx - 12, ky, 11, [218, 168, 32], 245);
    fill_circle(buf, kx + 12, ky, 11, [218, 168, 32], 245);
    fill_rect(buf, kx - 20, ky - 2, 14, 4, [196, 36, 62], 240);
    fill_rect(buf, kx + 6, ky - 2, 14, 4, [196, 36, 62], 240);
    // Unrolling vertical crimson-rimmed gold Victory Tare-Maku banner (`NO1`)
    let sway = (((frame_idx as f32) * 0.12).sin() * 2.0) as i32;
    let bx = (kx - 13 + sway).clamp(band_x0 + 8, band_x1 - 34);
    let by = ky + 10;
    fill_rect(buf, bx - 2, by, 30, 76, [196, 36, 62], 242);
    fill_rect(buf, bx, by + 2, 26, 72, [218, 196, 108], 245);
    draw_ascii(buf, bx + 8, by + 8, 2, "N", [176, 20, 46]);
    draw_ascii(buf, bx + 8, by + 28, 2, "O", [176, 20, 46]);
    draw_ascii(buf, bx + 8, by + 48, 2, "1", [176, 20, 46]);
    // Fluttering multi-color tassels under the Kusudama shells
    for t_idx in 0..4i32 {
        let tx = (kx - 16 + t_idx * 10 + sway).clamp(band_x0 + 8, band_x1 - 12);
        let col = if t_idx % 2 == 0 { [236, 64, 96] } else { [48, 204, 112] };
        fill_rect(buf, tx, ky + 11, 2, 16 + (t_idx % 2) * 5, col, 220);
    }
    // 4 arcing Showa concert paper-tape streamers (`紙テープ`) thrown from the gallery!
    const TAPES: [[u8; 3]; 4] = [[245, 188, 28], [236, 64, 96], [48, 204, 112], [156, 118, 236]];
    for (s_idx, &tcol) in TAPES.iter().enumerate() {
        let base_x = band_x0 + 36 + (s_idx as i32) * 96;
        for seg in 0..10i32 {
            let wave = (((frame_idx as f32) * 0.22 + (seg as f32) * 0.45 + s_idx as f32).sin() * 8.0) as i32;
            let px = (base_x + wave + seg * 2).clamp(band_x0 + 8, band_x1 - 12);
            let py = 436 - seg * 18;
            fill_rect(buf, px, py, 3, 12, tcol, 195);
        }
    }
}

/// Showa Konto & Manzai Giant Pleated Harisen accordion paper-fan slap (`スパーン！`)!
fn draw_giant_harisen_smack(
    buf: &mut [u8],
    stage_cx: i32,
    band_x0: i32,
    band_x1: i32,
    frame_idx: u64,
) {
    let snap = (((frame_idx as f32) * 0.75).sin() * 8.0) as i32;
    let hx = (stage_cx - 38 + snap).clamp(band_x0 + 14, band_x1 - 92);
    let hy = 160;
    // Crimson grip tape handle
    fill_rect(buf, hx, hy + 8, 18, 10, [206, 36, 62], 248);
    // Expanding accordion-pleated kraft-ivory paper fan blade + 5 pleat ribs
    for step in 0..5i32 {
        let fx = hx + 18 + step * 12;
        let fh = 14 + step * 4;
        let fy = hy + 13 - fh / 2;
        if fx + 12 <= band_x1 - 8 {
            fill_rect(buf, fx, fy, 12, fh, [208, 198, 158], 246);
            fill_rect(buf, fx, fy + fh / 3, 12, 1, [82, 90, 112], 220);
            fill_rect(buf, fx, fy + (fh * 2) / 3, 12, 1, [82, 90, 112], 220);
        }
    }
    // Comic golden impact rays at the fan tip
    let tip_x = (hx + 80).min(band_x1 - 16);
    fill_rect(buf, tip_x, hy - 2, 6, 6, [250, 196, 36], 240);
    fill_rect(buf, tip_x + 4, hy + 12, 7, 5, [244, 68, 92], 235);
    fill_rect(buf, tip_x, hy + 24, 6, 6, [250, 196, 36], 240);
}

/// Showa Dorifu revolving turntable (`盆回り`) racing chevron floor markers during set teardown!
fn draw_bon_mawari_turntable(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    y: i32,
    frame_idx: u64,
) {
    let span = (band_x1 - band_x0 - 24).max(32);
    let scroll = ((frame_idx * 9) as i32).rem_euclid(28);
    let mut x = band_x0 + 12 + scroll;
    while x < band_x0 + 12 + span - 12 {
        fill_rect(buf, x, y - 2, 10, 3, [245, 178, 24], 235);
        fill_rect(buf, x + 6, y - 5, 4, 3, [52, 218, 120], 225);
        x += 28;
    }
}

/// Edo/Showa Yose & Oogiri stacked royal-purple Zabuton cushions on the studio desk corner!
fn draw_zabuton_stack(
    buf: &mut [u8],
    band_x0: i32,
    band_x1: i32,
    desk_y: i32,
    sign: StudioSignState,
) {
    let count = sign.zabuton_count().clamp(1, 6);
    let zx = (band_x1 - 48).max(band_x0 + 16);
    if zx + 36 > band_x1 - 4 {
        return;
    }
    for idx in 0..count {
        let zy = desk_y - 5 - idx * 6;
        // Royal purple silk zabuton + gold brocade seam & corner tassels
        fill_rect(buf, zx, zy, 34, 5, [118, 42, 168], 242);
        fill_rect(buf, zx + 2, zy + 2, 30, 1, [168, 85, 224], 215);
        fill_rect(buf, zx - 1, zy + 1, 3, 2, [245, 188, 28], 240);
        fill_rect(buf, zx + 32, zy + 1, 3, 2, [245, 188, 28], 240);
    }
}

const LLM_PANEL_HISTORY: usize = 16;
const LLM_PANEL_MAX_MS: f32 = 12_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LlmPhase {
    #[default]
    Idle,
    Calling,
    Ok,
    Fail,
}

/// Viewer-safe LLM telemetry: phase, latency and ok/fail only. Raw LLM text never reaches this state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LlmPanelState {
    pub phase: LlmPhase,
    pub last_ms: u32,
    history: VecDeque<(bool, u32)>,
}

impl LlmPanelState {
    pub fn record_start(&mut self) {
        self.phase = LlmPhase::Calling;
    }

    pub fn record_finish(&mut self, ok: bool, elapsed_ms: u32) {
        self.phase = if ok { LlmPhase::Ok } else { LlmPhase::Fail };
        self.last_ms = elapsed_ms;
        if self.history.len() == LLM_PANEL_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back((ok, elapsed_ms));
    }

    fn ok_count(&self) -> usize {
        self.history.iter().filter(|(ok, _)| *ok).count()
    }
}

static LLM_PANEL: std::sync::OnceLock<std::sync::Mutex<LlmPanelState>> = std::sync::OnceLock::new();

fn llm_panel() -> &'static std::sync::Mutex<LlmPanelState> {
    LLM_PANEL.get_or_init(|| std::sync::Mutex::new(LlmPanelState::default()))
}

pub fn llm_call_started() {
    if let Ok(mut p) = llm_panel().lock() {
        p.record_start();
    }
}

pub fn llm_call_finished(ok: bool, elapsed_ms: u32) {
    if let Ok(mut p) = llm_panel().lock() {
        p.record_finish(ok, elapsed_ms);
    }
}

fn llm_panel_snapshot() -> LlmPanelState {
    llm_panel().lock().map(|p| p.clone()).unwrap_or_default()
}

fn draw_llm_panel(buf: &mut [u8], panel: &LlmPanelState, frame_idx: u64) {
    const X0: i32 = LLM_PANEL_X;
    const Y0: i32 = LLM_PANEL_Y;
    const W: i32 = LLM_PANEL_W;
    const H: i32 = LLM_PANEL_H;
    const TEXT: [u8; 3] = [226, 232, 240];

    fill_rect(buf, X0, Y0, W, H, [15, 23, 42], 200);
    let (label, accent) = match panel.phase {
        LlmPhase::Idle => ("IDLE", [100, 116, 139]),
        LlmPhase::Calling => ("CALL", [56, 189, 248]),
        LlmPhase::Ok => ("OK", [34, 197, 94]),
        LlmPhase::Fail => ("FAIL", [239, 68, 68]),
    };
    fill_rect(buf, X0, Y0, 4, H, accent, 255);
    draw_ascii(buf, X0 + 16, Y0 + 8, 2, "LLM", TEXT);

    let dot_alpha = if panel.phase != LlmPhase::Calling || (frame_idx / 8) % 2 == 0 {
        255
    } else {
        110
    };
    fill_circle(buf, X0 + W - 22, Y0 + 16, 7, accent, dot_alpha);

    draw_ascii(buf, X0 + 16, Y0 + 28, 2, label, accent);
    if !panel.history.is_empty() {
        let latency = format!("{:.1}S", panel.last_ms as f32 / 1000.0);
        draw_ascii(buf, X0 + 16 + 12 * label.len() as i32 + 16, Y0 + 28, 2, &latency, TEXT);
    }
    let count = format!("{}/{}", panel.ok_count(), panel.history.len());
    draw_ascii(buf, X0 + W - 16 - 12 * count.len() as i32, Y0 + 28, 2, &count, TEXT);

    let bar_base = Y0 + H - 8;
    let max_h = (bar_base - (Y0 + 58)) as f32;
    let slots = LLM_PANEL_HISTORY as i32;
    let offset = slots - panel.history.len() as i32;
    for i in 0..slots {
        let x = X0 + 14 + i * 15;
        let idx = i - offset;
        let (h, col) = if idx < 0 {
            (3, [51, 65, 85])
        } else {
            let (ok, ms) = panel.history[idx as usize];
            let h = ((ms as f32 / LLM_PANEL_MAX_MS).clamp(0.08, 1.0) * max_h) as i32;
            (h, if ok { [34, 197, 94] } else { [239, 68, 68] })
        };
        fill_rect(buf, x, bar_base - h, 10, h, col, 230);
    }
}

/// Vertical crop for short-form viewers: the centre 406px of the 1280px frame (x 437..843). Actors
/// live inside it. The left column (x 0..437) is kept empty for a future live-coding panel; the
/// right column carries the thinking overlay above ぬくみ, plus the clock, outfit caption, and meter.
pub const CROP_CENTRE_X: i32 = 640;
pub const CROP_HALF_W: i32 = 203;
/// Fixed marks. ぬくみ stands on the left, ロボアンカ on the right, the guest between them.
const NUKUMI_MARK_X: f32 = 470.0;
const ROBO_MARK_X: f32 = 810.0;
const GUEST_MARK_X: f32 = 640.0;
const FACING_Y: f32 = 268.0;
const FACING_SCALE: f32 = 0.9;
const CAMERA_EASE: f32 = 0.07;
/// Held lens. Close / zoom pushes the broadcast picture in; wide pulls it out.
const ZOOM_NEUTRAL: f32 = 1.0;
const ZOOM_PUSH: f32 = 1.65;
const ZOOM_PULL: f32 = 0.62;
/// While the panda is up the lens zooms in on it (about its own middle, so the feet stay above
/// the subtitle card and the head stays in the viewfinder), then eases back.
const ZOOM_PANDA: f32 = 1.7;
const PANDA_FOCUS_Y: f32 = 380.0;

fn zoom_for_blocking(blocking: StageBlocking) -> f32 {
    match blocking {
        StageBlocking::Close => ZOOM_PUSH,
        StageBlocking::Wide => ZOOM_PULL,
        StageBlocking::Standard | StageBlocking::Swap => ZOOM_NEUTRAL,
    }
}

/// Latest measured speed of each side's last line (tokens/s; 0 = not measured yet): [Mac, PC, MC/CPU]. Fed from the
/// manzai spool lines (`tok_s`, which the orchestrator already writes), drawn under the spec label.
static CHAR_TOK_S: std::sync::Mutex<[f64; 3]> = std::sync::Mutex::new([0.0; 3]);
static CHAR_TTFT_MS: std::sync::Mutex<[f64; 3]> = std::sync::Mutex::new([0.0; 3]);

fn side_of(role: &str, machine: &str) -> Option<usize> {
    if machine == "Mac" {
        Some(0)
    } else if machine == "PC" {
        Some(1)
    } else if role == "maru3" {
        Some(0)
    } else if role == "robo" {
        Some(1)
    } else if role == "mc" {
        Some(2)
    } else {
        None
    }
}

/// Remember the speed of a comedian line. The machine tag wins over the role (when Mac stands in for PC the line is
/// Mac's speed); MC lines and lines without a measurement change nothing.
pub fn char_tok_s_note(role: &str, machine: &str, tok_s: f64) {
    if !(tok_s.is_finite() && tok_s > 0.0 && tok_s < 10_000.0) {
        return;
    }
    let Some(side) = side_of(role, machine) else { return };
    if let Ok(mut g) = CHAR_TOK_S.lock() {
        g[side] = tok_s;
    }
}

/// Remember the latest measured TTFT (milliseconds) for each machine: [Mac, PC].
pub fn char_ttft_note(role: &str, machine: &str, ttft_ms: f64) {
    if !(ttft_ms.is_finite() && ttft_ms > 0.0 && ttft_ms < 600_000.0) {
        return;
    }
    let Some(side) = side_of(role, machine) else { return };
    if let Ok(mut g) = CHAR_TTFT_MS.lock() {
        g[side] = ttft_ms;
    }
}

/// Top of the LIVE / theme HUD in the right column: 4 px under the JST clock pill (y 2..34).
pub const HUD_RIGHT_Y: i32 = crate::m1_meter::CLOCK_Y + crate::m1_meter::CLOCK_H + 4;
/// The お題 plate at the top of the centre column (above the English flash at y 56).
pub const COOP_TOPIC_Y: i32 = 2;
pub const COOP_TOPIC_H: i32 = 52;
pub const COOP_TOPIC_WAIT_EN: &str = "Choosing the theme";

/// Splits on whitespace first, falling back to character-level breaks only when a single token exceeds `max_w`.
fn wrap_words(text: &str, max_w: i32, max_rows: usize, width: fn(&str) -> i32) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if rows.len() >= max_rows {
            break;
        }
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if width(&candidate) <= max_w {
            cur = candidate;
            continue;
        }
        if !cur.is_empty() {
            rows.push(std::mem::take(&mut cur));
            if rows.len() >= max_rows {
                break;
            }
        }
        if width(word) <= max_w {
            cur = word.to_string();
        } else {
            // Single long token: split by char so it never overflows the bubble.
            for ch in word.chars() {
                let trial = format!("{cur}{ch}");
                if !cur.is_empty() && width(&trial) > max_w {
                    rows.push(std::mem::take(&mut cur));
                    if rows.len() >= max_rows {
                        break;
                    }
                }
                cur.push(ch);
            }
        }
    }
    if !cur.is_empty() && rows.len() < max_rows {
        rows.push(cur);
    }
    rows
}

/// The two lines of the お題 plate: `お題：雨の路地裏灯り` / `Theme: Rainy Cobblestone Alley`, or the waiting text while
/// the two are still choosing it.
pub fn coop_topic_lines(c: &crate::selfportrait::CoopNow) -> (String, String) {
    if c.topic_en.is_empty() {
        // The English heading contains only ASCII. A Japanese-only title is still decided.
        const WAIT_JA: &str = "お題を決めとるところ";
        if c.topic_ja.is_empty() || c.topic_ja == WAIT_JA {
            (WAIT_JA.to_string(), COOP_TOPIC_WAIT_EN.to_string())
        } else {
            (format!("お題：{}", c.topic_ja), String::new())
        }
    } else {
        (format!("お題：{}", c.topic_ja), format!("Theme: {}", c.topic_en))
    }
}

// 120 title characters plus the heading prefix, at least 16 full cells per row.
const TOPIC_ROWS: usize = 8;

fn english_topic_rows(text: &str, max_w: i32) -> Vec<String> {
    let rows = wrap_words(text, max_w, TOPIC_ROWS + 1, crate::nukumi_outfit::text_width_cjk);
    if rows.len() > TOPIC_ROWS {
        // Keep the complete title even if word breaks would exhaust the plate.
        return crate::nukumi_outfit::wrap_ui_text(text, max_w, TOPIC_ROWS);
    }
    rows
}

/// Draws the お題 plate (only while a coop take is on). Both texts came through the fuse in `selfportrait`.
fn draw_coop_topic(buf: &mut [u8]) {
    let now = std::time::Instant::now();
    let Some(c) = crate::selfportrait::coop_now(now) else { return };
    draw_topic_plate(buf, &c, crate::air::blood_enabled(), now);
}

fn draw_topic_plate(buf: &mut [u8], c: &crate::selfportrait::CoopNow, blood: bool, now: std::time::Instant) {
    use crate::nukumi_outfit::{draw_ui_text_cjk, text_width_cjk, GLYPH_CELL};
    let (ja, en) = coop_topic_lines(c);
    let x0 = crate::layout::CENTRE_X0;
    let max_w = crate::layout::CENTRE_W - 16;
    if blood {
        // Flash subtitles are drawn last at y=56. Keep the *entire* bilingual heading
        // above them. Only titles longer than the plate need to change pages.
        let title = match (c.topic_ja.is_empty(), c.topic_en.as_str()) {
            (_, "") if en.is_empty() => ja,
            (_, t) if t.is_empty() || !t.is_ascii() => format!("{ja} / {COOP_TOPIC_WAIT_EN}"),
            (true, _) => en,
            (false, t) => format!("{ja} / {t}"),
        };
        let rows = wrap_words(&title, max_w, usize::MAX, text_width_cjk);
        let mut pages = rows.chunks(COOP_TOPIC_H as usize / GLYPH_CELL);
        let age = now.saturating_duration_since(c.topic_started).as_secs();
        let page_index = (age / 4) as usize % pages.len().max(1);
        let Some(page) = pages.nth(page_index) else { return };
        fill_rect(buf, x0, COOP_TOPIC_Y, crate::layout::CENTRE_W, COOP_TOPIC_H, [12, 16, 28], 230);
        for (i, row) in page.iter().enumerate() {
            draw_ui_text_cjk(buf, WIDTH as i32, HEIGHT as i32, x0 + 8,
                COOP_TOPIC_Y + 1 + (i * GLYPH_CELL) as i32, row, [237, 248, 255], None);
        }
        return;
    }
    let rows = english_topic_rows(&en, max_w);
    let en_lines = rows.len() as i32;
    let ja_line_h = 22;
    let en_line_h = 20;
    let ja_lines = crate::nukumi_outfit::wrap_ui_text(&ja, max_w, TOPIC_ROWS).len().max(1) as i32;
    let en_y = COOP_TOPIC_Y + 2 + ja_lines * ja_line_h + 2;
    let plate_h = COOP_TOPIC_H.max((en_y - COOP_TOPIC_Y) + en_lines * en_line_h + 6);
    fill_rect(buf, x0, COOP_TOPIC_Y, crate::layout::CENTRE_W, plate_h, [12, 16, 28], 220);
    crate::nukumi_outfit::draw_ui_text_wrap(
        buf, WIDTH as i32, HEIGHT as i32, x0 + 8, COOP_TOPIC_Y + 2, &ja, [237, 242, 247], max_w, ja_line_h, TOPIC_ROWS,
    );
    for (i, row) in rows.iter().enumerate() {
        draw_ui_text_cjk(buf, WIDTH as i32, HEIGHT as i32, x0 + 8,
            en_y + i as i32 * en_line_h, row, [148, 163, 184], None);
    }
}

/// Top of the right-column telemetry strip (cumulative tokens + SwitchBot live wattage), under the JST clock.
pub const TELEMETRY_BAR_Y: i32 = HUD_RIGHT_Y;
const TELEMETRY_POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
const POWER_STALE_SECS: f64 = 300.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TelemetrySnapshot {
    pub mac_tokens: u64,
    pub pc_tokens: u64,
    pub mac_w: Option<f64>,
    pub pc_w: Option<f64>,
    pub m1_w: Option<f64>,
    pub total_w: Option<f64>,
}

#[derive(Default)]
struct TelemetryCache {
    last_poll: Option<std::time::Instant>,
    tok_sig: Option<(u64, std::time::SystemTime)>,
    pwr_sig: Option<(u64, std::time::SystemTime)>,
    pwr_ts: Option<f64>,
    snap: TelemetrySnapshot,
    #[cfg(test)]
    test_override: Option<TelemetrySnapshot>,
}

static TELEMETRY_WORK_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static TELEMETRY_CACHE: std::sync::OnceLock<std::sync::Mutex<TelemetryCache>> = std::sync::OnceLock::new();

pub fn set_telemetry_work_dir(dir: PathBuf) {
    crate::drama_panel::start(dir.clone());
    let _ = TELEMETRY_WORK_DIR.set(dir);
}

#[cfg(test)]
pub fn set_telemetry_for_test(snap: Option<TelemetrySnapshot>) {
    let m = TELEMETRY_CACHE.get_or_init(|| std::sync::Mutex::new(TelemetryCache::default()));
    if let Ok(mut g) = m.lock() {
        g.test_override = snap;
    }
}

fn json_number_field(raw: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let pos = raw.find(&needle)?;
    let rest = raw[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E'))
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    let v = rest[..end].parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}

fn file_sig(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let md = std::fs::metadata(path).ok()?;
    Some((md.len(), md.modified().ok()?))
}

fn epoch_now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn parse_token_totals_json(raw: &str) -> (u64, u64) {
    let mac = json_number_field(raw, "mac").map(|v| v.max(0.0).round() as u64).unwrap_or(0);
    let pc = json_number_field(raw, "pc").map(|v| v.max(0.0).round() as u64).unwrap_or(0);
    (mac, pc)
}

fn parse_power_watts_json(raw: &str) -> (Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>) {
    let ts = json_number_field(raw, "ts");
    let mac = json_number_field(raw, "mac_w").filter(|&v| v >= 0.0 && v < 10_000.0);
    let pc = json_number_field(raw, "pc_w").filter(|&v| v >= 0.0 && v < 10_000.0);
    let m1 = json_number_field(raw, "m1_w").filter(|&v| v >= 0.0 && v < 10_000.0);
    let total = json_number_field(raw, "total_w").filter(|&v| v >= 0.0 && v < 20_000.0);
    (ts, mac, pc, m1, total)
}

fn telemetry_snapshot() -> TelemetrySnapshot {
    let m = TELEMETRY_CACHE.get_or_init(|| std::sync::Mutex::new(TelemetryCache::default()));
    let Ok(mut g) = m.lock() else { return TelemetrySnapshot::default() };
    #[cfg(test)]
    if let Some(ref ov) = g.test_override {
        return ov.clone();
    }
    let Some(work) = TELEMETRY_WORK_DIR.get() else {
        return TelemetrySnapshot::default();
    };
    let now = std::time::Instant::now();
    if g.last_poll.is_some_and(|t| now.duration_since(t) < TELEMETRY_POLL_EVERY) {
        return g.snap.clone();
    }
    g.last_poll = Some(now);

    let tok_path = work.join("token_totals.json");
    let tok_sig = file_sig(&tok_path);
    if tok_sig != g.tok_sig {
        g.tok_sig = tok_sig;
        if let Ok(raw) = std::fs::read_to_string(&tok_path) {
            let (mac, pc) = parse_token_totals_json(&raw);
            g.snap.mac_tokens = mac;
            g.snap.pc_tokens = pc;
        }
    }

    let pwr_path = work.join("power_watts.json");
    let pwr_sig = file_sig(&pwr_path);
    if pwr_sig != g.pwr_sig {
        g.pwr_sig = pwr_sig;
        if let Ok(raw) = std::fs::read_to_string(&pwr_path) {
            let (ts, mac, pc, m1, total) = parse_power_watts_json(&raw);
            g.pwr_ts = ts;
            g.snap.mac_w = mac;
            g.snap.pc_w = pc;
            g.snap.m1_w = m1;
            g.snap.total_w = total;
        } else {
            g.pwr_ts = None;
            g.snap.mac_w = None;
            g.snap.pc_w = None;
            g.snap.m1_w = None;
            g.snap.total_w = None;
        }
    }
    if let Some(ts) = g.pwr_ts {
        if (epoch_now_secs() - ts).abs() > POWER_STALE_SECS {
            g.snap.mac_w = None;
            g.snap.pc_w = None;
            g.snap.m1_w = None;
            g.snap.total_w = None;
        }
    }
    g.snap.clone()
}

pub fn format_token_count(n: u64) -> String {
    if n < 1_000 {
        format!("{n}")
    } else if n < 100_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n < 1_000_000 {
        format!("{}k", (n + 500) / 1_000)
    } else {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    }
}

/// Latest measured M1 Mac mini wattage from `power_watts.json` (shown inside the bottom-right M1 meter).
pub fn m1_watts() -> Option<f64> {
    telemetry_snapshot().m1_w
}

pub fn telemetry_bar_rows(
    s: &TelemetrySnapshot,
) -> (Option<(String, &'static str, String)>, Option<(String, &'static str, String)>) {
    let tok_row = if s.mac_tokens > 0 || s.pc_tokens > 0 {
        Some((
            format!("Mac {}", format_token_count(s.mac_tokens)),
            "TOK",
            format!("PC {}", format_token_count(s.pc_tokens)),
        ))
    } else {
        None
    };

    let pwr_row = if s.mac_w.is_some() || s.pc_w.is_some() {
        let left = s.mac_w.map(|w| format!("Mac {}W", w.round() as u32)).unwrap_or_default();
        let right = s.pc_w.map(|w| format!("PC {}W", w.round() as u32)).unwrap_or_default();
        Some((left, "PWR", right))
    } else if let Some(w) = s.total_w {
        Some((String::new(), "PWR", format!("All {}W", w.round() as u32)))
    } else {
        None
    };
    (tok_row, pwr_row)
}

pub fn telemetry_bar_lines(s: &TelemetrySnapshot) -> (Option<String>, Option<String>) {
    let join_row = |(l, c, r): (String, &'static str, String)| -> String {
        let mut parts = Vec::with_capacity(3);
        if !l.is_empty() {
            parts.push(l);
        }
        parts.push(c.to_string());
        if !r.is_empty() {
            parts.push(r);
        }
        parts.join("  ")
    };
    let (tok_row, pwr_row) = telemetry_bar_rows(s);
    (tok_row.map(join_row), pwr_row.map(join_row))
}

/// Draws the top-right telemetry strip (cumulative output tokens + live SwitchBot wattage) under the JST clock.
fn draw_telemetry_bar(buf: &mut [u8], split_flap_style: bool) {
    if crate::selfportrait::is_big_scroll() {
        return;
    }
    let snap = telemetry_snapshot();
    let (tok_row, pwr_row) = telemetry_bar_rows(&snap);
    if tok_row.is_none() && pwr_row.is_none() {
        return;
    }
    let x0 = crate::layout::STUDIO_X0;
    let w = crate::layout::STUDIO_X1 - crate::layout::STUDIO_X0;
    let cx = x0 + w / 2;
    let center_half = 28; // 56px center column for "TOK" / "PWR"
    let side_max_w = (w / 2 - center_half - 8).max(40);
    let rows = tok_row.is_some() as i32 + pwr_row.is_some() as i32;
    let h = 4 + rows * 22;
    fill_rect(buf, x0, TELEMETRY_BAR_Y, w, h, [12, 16, 28], 225);

    let draw_row = |buf: &mut [u8], y: i32, left: &str, center: &str, right: &str, val_color: [u8; 3]| {
        let clip_all = (x0, x0 + w);
        if split_flap_style {
            draw_split_flap_plaque_bg(buf, cx - center_half + 4, y + 1, center_half * 2 - 8, 18, clip_all);
        }
        let cw = crate::nukumi_outfit::text_width_cjk(center);
        crate::nukumi_outfit::draw_ui_text_fit(
            buf,
            WIDTH as i32,
            HEIGHT as i32,
            cx - cw / 2,
            y,
            center,
            if split_flap_style { [250, 204, 28] } else { [148, 163, 184] },
            center_half * 2,
        );
        if !left.is_empty() {
            let lw = crate::nukumi_outfit::text_width_cjk(left).min(side_max_w);
            let lx = cx - center_half - lw;
            if split_flap_style {
                draw_split_flap_plaque_bg(buf, lx - 4, y + 1, lw + 8, 18, clip_all);
            }
            crate::nukumi_outfit::draw_ui_text_fit(buf, WIDTH as i32, HEIGHT as i32, lx, y, left, val_color, side_max_w);
            if split_flap_style {
                fill_rect(buf, (lx - 4).max(x0), y + 10, (lw + 8).min(w), 1, [8, 10, 16], 155);
            }
        }
        if !right.is_empty() {
            let rw = crate::nukumi_outfit::text_width_cjk(right).min(side_max_w);
            let rx = cx + center_half;
            if split_flap_style {
                draw_split_flap_plaque_bg(buf, rx - 4, y + 1, rw + 8, 18, clip_all);
            }
            crate::nukumi_outfit::draw_ui_text_fit(buf, WIDTH as i32, HEIGHT as i32, rx, y, right, val_color, side_max_w);
            if split_flap_style {
                fill_rect(buf, rx - 4, y + 10, (rw + 8).min(x0 + w - (rx - 4)), 1, [8, 10, 16], 155);
            }
        }
    };

    let mut y = TELEMETRY_BAR_Y + 2;
    if let Some((ref left, center, ref right)) = tok_row {
        draw_row(buf, y, left, center, right, [224, 242, 254]);
        y += 22;
    }
    if let Some((ref left, center, ref right)) = pwr_row {
        draw_row(buf, y, left, center, right, [253, 224, 71]);
    }
}

fn char_tok_s_text(v: f64) -> Option<String> {
    if v > 0.0 { Some(format!("{:.1} tok/s", v)) } else { None }
}

fn char_ttft_short(ms: f64) -> Option<String> {
    if ms <= 0.0 {
        None
    } else if ms < 1000.0 {
        Some(format!("TTFT {:.0}ms", ms))
    } else {
        Some(format!("TTFT {:.1}s", ms / 1000.0))
    }
}

fn char_speed_line(tok: f64, ttft_ms: f64) -> Option<String> {
    match (char_ttft_short(ttft_ms), char_tok_s_text(tok)) {
        (Some(f), Some(t)) => Some(format!("→{} →{}", f, t)),
        (Some(f), None) => Some(format!("→{}", f)),
        (None, Some(t)) => Some(format!("→{}", t)),
        (None, None) => None,
    }
}

/// y of the full model name: right under the desk line (y=468), leaving clear headroom above the M1 meter (y=564).
pub const MODEL_LABEL_Y: i32 = 474;
/// y of the machine-spec labels, right under the model name.
pub const SPEC_LABEL_Y: i32 = MODEL_LABEL_Y + 24;
/// Extra vertical breathing room separating static model/machine specs from live measured TTFT & tok/s.
pub const SPEC_PERF_GAP: i32 = 8;
/// The live measured TTFT + tokens-per-second line sits below the spec label and stays clear of METER_Y (564).
pub const TOK_S_LABEL_Y: i32 = SPEC_LABEL_Y + 24 + SPEC_PERF_GAP;
/// y of the tandem CPU-side LLM model badge above PC's head (right under the top-right telemetry strip).
pub const PC_CPU_MODEL_Y: i32 = TELEMETRY_BAR_Y + 56;

fn view_x(world_x: f32, camera_x: f32) -> i32 {
    (world_x + CROP_CENTRE_X as f32 - camera_x).round() as i32
}

pub(crate) fn sample_bilinear<const WIDTH: usize, const HEIGHT: usize>(src: &[u8], x: f32, y: f32) -> [u8; 3] {
    let max_x = (WIDTH - 1) as f32;
    let max_y = (HEIGHT - 1) as f32;
    // A pull-back can see beyond the rendered set. Use the surrounding
    // matte there; pinning the sample to an edge pixel smears set details.
    if x < 0.0 || x > max_x || y < 0.0 || y > max_y {
        return SIDE_FILL;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(WIDTH - 1);
    let y1 = (y0 + 1).min(HEIGHT - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let mut out = [0u8; 3];
    for c in 0..3 {
        let i00 = (y0 * WIDTH + x0) * 3 + c;
        let i10 = (y0 * WIDTH + x1) * 3 + c;
        let i01 = (y1 * WIDTH + x0) * 3 + c;
        let i11 = (y1 * WIDTH + x1) * 3 + c;
        let v = src[i00] as f32 * (1.0 - tx) * (1.0 - ty)
            + src[i10] as f32 * tx * (1.0 - ty)
            + src[i01] as f32 * (1.0 - tx) * ty
            + src[i11] as f32 * tx * ty;
        out[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out
}
/// Compact C.B. roster just above the subtitle card, inside the vertical crop. Mac/PC already show
/// the full model on the subtitle, so the bar is only the speaker plus the quant (or 台本). This
/// leaves x 0..437 empty. The bar sits below the desk line (y 468) and flush with the subtitle (y 526).
pub const CB_LINEUP_X: i32 = CROP_CENTRE_X - CROP_HALF_W; // 437
pub const CB_LINEUP_Y: i32 = 478;
/// Width / height of the picture drawn by `scripts/render_cb_pgm.py`.
pub const CB_LINEUP_W: i32 = CROP_HALF_W * 2; // 406
pub const CB_LINEUP_H: i32 = 48;
/// Retired left-column widgets (LLM IDLE / interview badge). Positions stay at the old left slot so
/// `LEFT_STATUS=1` still draws them there; they are off by default and are not part of the C.B. move.
pub const LLM_PANEL_X: i32 = 12;
pub const LLM_PANEL_Y: i32 = 222;
pub const LLM_PANEL_W: i32 = 264;
pub const LLM_PANEL_H: i32 = 110;
/// The interview progress badge, directly under the LLM panel in the left column (retired).
pub const BADGE_X: i32 = 12;
pub const BADGE_Y: i32 = LLM_PANEL_Y + LLM_PANEL_H + 6; // 338
pub const BADGE_H: i32 = 32;
/// (x0, x1, y0, y1) of each thinking column. One strip only: the gap between the JST clock
/// (y 2..34) and the outfit-name caption (just above Rust ぬくみ, starts LABEL_Y = 72) in the
/// right column, so the text never crosses her face, the caption, the clock, or the meter.
/// Keep in step with `COLUMNS` in `scripts/render_thinking_pgm.py`.
const THINK_COLS: [(i32, i32, i32, i32); 1] = [(866, 1256, 36, 70)];

pub(crate) const SIDE_FILL: [u8; 3] = [8, 10, 18];

/// Replaces the wide backdrop outside the vertical crop with a flat fill, so the studio is drawn
/// only inside the band. The left column stays empty; the right column carries the thinking text.
fn paint_side_columns(buf: &mut [u8]) {
    let band_x0 = CROP_CENTRE_X - CROP_HALF_W;
    let band_x1 = CROP_CENTRE_X + CROP_HALF_W;
    fill_rect(buf, 0, 0, band_x0, HEIGHT as i32, SIDE_FILL, 255);
    fill_rect(buf, band_x1, 0, WIDTH as i32 - band_x1, HEIGHT as i32, SIDE_FILL, 255);
}

static THINKING_OVERLAY: std::sync::OnceLock<std::sync::Mutex<Option<std::sync::Arc<SubtitleOverlay>>>> =
    std::sync::OnceLock::new();

fn thinking_overlay_slot() -> &'static std::sync::Mutex<Option<std::sync::Arc<SubtitleOverlay>>> {
    THINKING_OVERLAY.get_or_init(|| std::sync::Mutex::new(None))
}

/// Installs a full-frame thinking overlay (PNM, brightness-as-alpha). Pass `None` to clear it.
pub fn set_thinking_overlay(ppm: Option<&[u8]>) {
    let next = ppm
        .and_then(SubtitleOverlay::from_pnm_bytes)
        .map(std::sync::Arc::new);
    if let Ok(mut slot) = thinking_overlay_slot().lock() {
        *slot = next;
    }
}

fn draw_thinking_columns(buf: &mut [u8]) {
    let overlay = match thinking_overlay_slot().lock() {
        Ok(slot) => slot.clone(),
        Err(_) => return,
    };
    let Some(ov) = overlay else { return };
    let w = ov.width;
    for &(x0, x1, y0, y1) in &THINK_COLS {
        for y in y0..y1.min(ov.height as i32) {
            for x in x0..x1.min(w as i32) {
                let s = ((y as usize) * w + x as usize) * 3;
                let (r, g, b) = (ov.rgb[s], ov.rgb[s + 1], ov.rgb[s + 2]);
                let a = r.max(g).max(b);
                if a > 8 {
                    blend_px(buf, x, y, [r, g, b], a);
                }
            }
        }
    }
}

/// Model name on a line whose script is デ量's interview underlay.
pub const DERYOU_LINE_BRAIN: &str = "qwen3.8-flash-next-q2_0";
/// Model name on every other spoken line.
pub const OTHER_LINE_BRAIN: &str = "Qwen4-35B-A3B";

/// `interview_` shelf ids are the Japanese lines written from デ量's answers.
pub fn line_brain_model(script_id: &str) -> &'static str {
    if script_id.starts_with("interview_") {
        DERYOU_LINE_BRAIN
    } else {
        OTHER_LINE_BRAIN
    }
}

pub fn cb_speaker_label(speaker: &str) -> &'static str {
    match crate::roles::role_of(speaker) {
        crate::roles::Role::Robo => "ROBO-ANKA",
        crate::roles::Role::Maru3 | crate::roles::Role::Station => "NUKUMI",
        crate::roles::Role::Mc => "MC",
        crate::roles::Role::Guest => "GUEST",
    }
}

pub fn cb_credit_line(speaker: &str, model: &str) -> String {
    format!("{} C.B. {}", cb_speaker_label(speaker), model)
}

/// Standing cast, top to bottom. The speaking line keeps that script's model.
/// An empty model still lists everyone on the default brain, so the block does not vanish between lines.
pub fn cb_lineup(speaker: &str, model: &str) -> Vec<(String, String)> {
    let active = if speaker.trim().is_empty() {
        ""
    } else {
        cb_speaker_label(speaker)
    };
    let spoken = if model.is_empty() {
        OTHER_LINE_BRAIN
    } else {
        model
    };
    ["NUKUMI", "ROBO-ANKA", "GUEST"]
        .into_iter()
        .map(|name| {
            let brain = if name == active { spoken } else { OTHER_LINE_BRAIN };
            (name.to_string(), brain.to_string())
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Manzai C.B. lineup. While the manzai orchestrator is feeding lines, the C.B. block lists the two
// comedians by on-air name (just `PC` / `Mac`) with their own model + machine, and the MC as a no-LLM script. Each
// comedian entry is the stage name header, the model line and the machine-spec line.

/// How long after the last manzai line the manzai lineup stays up (the shelf takes over after 30 s).
const CB_MANZAI_HOLD: std::time::Duration = std::time::Duration::from_secs(60);
pub const CB_MC_DETAIL: &str = "台本（LLMなし）";
/// Defaults, overridden by the spool fields `model` / `spec` the orchestrator writes.
pub const CB_PC_MODEL: &str = "Qwen4-35B-A3B UD-Q4_K_XL";
pub const CB_PC_SPEC: &str = "32GB RAM Gefo4060";
pub const CB_MAC_MODEL: &str = "Qwen4-35B GSQ-IQ3_XXS";
pub const CB_MAC_SPEC: &str = "M6 Mac mini 32GB";
/// Height of the compact manzai C.B. bar (same as the plain lineup). The old tall left block is gone.
pub const CB_MANZAI_H: i32 = CB_LINEUP_H;

/// `CB_MANZAI=0` at start keeps the plain lineup even while manzai runs.
fn cb_manzai_env_allows() -> bool {
    match std::env::var("CB_MANZAI") {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
        Err(_) => true,
    }
}

/// Restore switch for the left-column status widgets P retired (the LLM one-line panel and the
/// interview progress badge): `LEFT_STATUS=1` at start draws them again. Off by default.
pub fn left_status_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        matches!(
            std::env::var("LEFT_STATUS").unwrap_or_default().trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CbPerformer {
    name: String,
    model: String,
    spec: String,
}

#[derive(Default)]
struct CbManzai {
    last: Option<std::time::Instant>,
    robo: CbPerformer,
    maru3: CbPerformer,
    mc: CbPerformer,
}

static CB_MANZAI: std::sync::Mutex<Option<CbManzai>> = std::sync::Mutex::new(None);

/// One C.B. entry: header name, model line and (manzai only) a detail line.
#[derive(Clone, Debug, PartialEq)]
pub struct CbRow {
    pub name: String,
    /// ASCII-only stand-in for `name` when the Japanese renderer is unavailable.
    pub tag: String,
    pub line1: String,
    pub line2: String,
    pub on: bool,
}

/// Called by the air loop for every manzai line it takes. `role` is the spool role (`robo` / `maru3`
/// / `mc`). A comedian line carries its own model and spec; empty fields keep the previous value.
pub fn cb_manzai_note(role: &str, speaker: &str, model: &str, spec: &str, now: std::time::Instant) {
    if !cb_manzai_env_allows() {
        return;
    }
    let Ok(mut g) = CB_MANZAI.lock() else { return };
    let st = g.get_or_insert_with(CbManzai::default);
    st.last = Some(now);
    let slot = match role {
        "robo" => &mut st.robo,
        "maru3" => &mut st.maru3,
        "mc" => &mut st.mc,
        _ => return,
    };
    if !speaker.trim().is_empty() {
        slot.name = speaker.trim().to_string();
    }
    // Shown on screen (character captions), so through the fuse; a hit keeps the previous value / the default.
    let shown_ok = |t: &str| matches!(crate::fuse::check_english(t), crate::fuse::Verdict::Allow);
    if !model.trim().is_empty() && shown_ok(model.trim()) {
        slot.model = model.trim().to_string();
    }
    if !spec.trim().is_empty() && shown_ok(spec.trim()) {
        slot.spec = spec.trim().to_string();
    }
}

/// The on-air name itself if it is ASCII, else the machine tag (the ASCII fallback font has no kana).
fn ascii_tag(name: &str, machine: &str) -> String {
    if name.is_ascii() { name.to_string() } else { machine.to_string() }
}

fn or_default(v: &str, d: &str) -> String {
    if v.is_empty() { d.to_string() } else { v.to_string() }
}

/// `(mac, pc)` full model names for the character captions: the spool's `model` field, else the defaults.
pub fn cb_models() -> (String, String) {
    let g = CB_MANZAI.lock().ok();
    let st = g.as_ref().and_then(|g| g.as_ref());
    (
        or_default(st.map(|s| s.maru3.model.as_str()).unwrap_or(""), CB_MAC_MODEL),
        or_default(st.map(|s| s.robo.model.as_str()).unwrap_or(""), CB_PC_MODEL),
    )
}

/// Tandem CPU-side (MC) model name shown above PC's head; empty when not running a tandem CPU LLM.
pub fn cb_mc_model() -> String {
    let g = CB_MANZAI.lock().ok();
    let st = g.as_ref().and_then(|g| g.as_ref());
    st.map(|s| s.mc.model.clone()).unwrap_or_default()
}

/// What the comedians are doing when no ライブコンビ漫才コーディング step is known (plain manzai), and the MC.
pub const CB_DOING_TALK: &str = "Talking";
pub const CB_MC_DOING: &str = "Hosting";

/// The manzai C.B. rows (two comedians, then the MC) while manzai lines are fresh; `None` otherwise.
pub fn cb_manzai_rows(speaker: &str, now: std::time::Instant) -> Option<Vec<CbRow>> {
    let coop = crate::selfportrait::coop_now(now);
    let doing = coop.as_ref().filter(|c| !c.mac.is_empty() && !c.pc.is_empty()).map(|c| (c.mac, c.pc));
    let g = CB_MANZAI.lock().ok()?;
    manzai_rows_from(g.as_ref()?, speaker, now, doing)
}

/// P 12/6 9:40: the bar no longer introduces the models (they are in the character captions); each column says in
/// short English what that one is doing now. `doing` is `(mac, pc)` from the coop step, if any.
fn manzai_rows_from(
    st: &CbManzai,
    speaker: &str,
    now: std::time::Instant,
    doing: Option<(&str, &str)>,
) -> Option<Vec<CbRow>> {
    let (mac_doing, pc_doing) = doing.unwrap_or((CB_DOING_TALK, CB_DOING_TALK));
    if now.saturating_duration_since(st.last?) >= CB_MANZAI_HOLD {
        return None;
    }
    let speaking = if speaker.trim().is_empty() {
        crate::roles::Role::Station
    } else {
        crate::roles::role_of(speaker)
    };
    use crate::roles::Role;
    let rows = vec![
        CbRow {
            name: or_default(&st.robo.name, crate::roles::DEFAULT_ROBO_NAME),
            tag: ascii_tag(&or_default(&st.robo.name, crate::roles::DEFAULT_ROBO_NAME), "PC"),
            line1: pc_doing.to_string(),
            line2: String::new(),
            on: speaking == Role::Robo,
        },
        CbRow {
            name: or_default(&st.maru3.name, crate::roles::DEFAULT_MARU3_NAME),
            tag: ascii_tag(&or_default(&st.maru3.name, crate::roles::DEFAULT_MARU3_NAME), "Mac"),
            line1: mac_doing.to_string(),
            line2: String::new(),
            on: speaking == Role::Maru3,
        },
        CbRow {
            name: crate::roles::MC_NAME.to_string(),
            tag: "MC".into(),
            line1: CB_MC_DOING.to_string(),
            line2: String::new(),
            on: speaking == Role::Mc,
        },
    ];
    Some(rows)
}

fn cb_script_path() -> Option<std::path::PathBuf> {
    // cargo test / preview dumps run the exe from CARGO_TARGET_DIR, so a walk from
    // current_exe never reaches the crate scripts. The live Mac binary still finds
    // them by walking up from itself; this just covers the test/preview path.
    if let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let direct = std::path::PathBuf::from(dir).join("scripts/render_cb_pgm.py");
        if direct.is_file() {
            return Some(direct);
        }
    }
    let mut dir = std::env::current_exe().ok()?;
    dir.pop();
    for _ in 0..8 {
        let direct = dir.join("scripts/render_cb_pgm.py");
        if direct.is_file() {
            return Some(direct);
        }
        let nested = dir.join("mini_bunshinkyoku/scripts/render_cb_pgm.py");
        if nested.is_file() {
            return Some(nested);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn render_cb_overlay(rows: &[CbRow]) -> Option<SubtitleOverlay> {
    let script = cb_script_path()?;
    let mut payload = String::new();
    for r in rows {
        // Highlight is composited in Rust; the typography spawn must not depend on it.
        payload.push_str(&r.name);
        payload.push('\t');
        payload.push_str(&r.line1);
        payload.push_str("\t0\t");
        payload.push_str(&r.line2);
        payload.push('\n');
    }
    let mut child = std::process::Command::new("/usr/bin/python3")
        .arg(&script)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        if stdin.write_all(payload.as_bytes()).is_err() {
            return None;
        }
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    SubtitleOverlay::from_pnm_bytes(&out.stdout)
}

struct CbPic {
    key: String,
    kind: CbPicKind,
}

enum CbPicKind {
    Ready(std::sync::Arc<SubtitleOverlay>),
    Failed,
}

static CB_PIC: std::sync::OnceLock<std::sync::Mutex<Option<CbPic>>> = std::sync::OnceLock::new();
fn cb_spawns_map() -> &'static std::sync::Mutex<std::collections::HashMap<String, u32>> {
    static MAP: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u32>>> =
        std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Visible typography only: names + short captions. Highlight (`on`) and the raw
/// machine-spec line are left out so a tick or speaker change does not respawn
/// python / osascript.
fn cb_visible_key(rows: &[CbRow]) -> String {
    rows.iter()
        .map(|r| format!("{}\t{}", r.name, cb_bar_caption(&r.line1)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn cb_picture_store(key: String, kind: CbPicKind) {
    let slot = CB_PIC.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(CbPic { key, kind });
    }
}

fn cb_picture(rows: &[CbRow]) -> Option<std::sync::Arc<SubtitleOverlay>> {
    let key = cb_visible_key(rows);
    let slot = CB_PIC.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = slot.lock() {
        if let Some(pic) = guard.as_ref() {
            if pic.key == key {
                return match &pic.kind {
                    CbPicKind::Ready(overlay) => Some(std::sync::Arc::clone(overlay)),
                    CbPicKind::Failed => None,
                };
            }
        }
    }
    if let Ok(mut map) = cb_spawns_map().lock() {
        *map.entry(key.clone()).or_insert(0) += 1;
    }
    match render_cb_overlay(rows) {
        Some(overlay) => {
            let overlay = std::sync::Arc::new(overlay);
            cb_picture_store(key, CbPicKind::Ready(std::sync::Arc::clone(&overlay)));
            Some(overlay)
        }
        None => {
            cb_picture_store(key, CbPicKind::Failed);
            None
        }
    }
}


#[cfg(test)]
fn cb_spawns_for(key: &str) -> u32 {
    cb_spawns_map()
        .lock()
        .ok()
        .and_then(|m| m.get(key).copied())
        .unwrap_or(0)
}

/// Top of the English flash subtitle plate. It sits just under the LIVE / theme pills (y 18..50) and above the actors.
pub const EN_FLASH_Y: i32 = 56;
const EN_FLASH_RADIUS: i32 = 14;

/// English flash subtitle at the top centre: the word card (bright text on black, keyed) on a dark rounded plate
/// (kai `fcap.js`: `rgba(18,28,22,.82)`). The card is `render_sub_pgm.py --enflash`'s size, centred on the stream's
/// vertical-crop column so it also fits the short-form crop.
pub fn draw_en_flash(buf: &mut [u8], card: &SubtitleOverlay) {
    let (w, h) = (card.width as i32, card.height as i32);
    let x0 = CROP_CENTRE_X - w / 2;
    let y0 = if crate::selfportrait::is_big_scroll() {
        526 + (152 - h).max(0) / 2
    } else {
        EN_FLASH_Y
    };
    for dy in 0..h {
        let edge = dy.min(h - 1 - dy);
        let inset = if edge < EN_FLASH_RADIUS {
            let k = (EN_FLASH_RADIUS - edge) as f32;
            EN_FLASH_RADIUS - ((EN_FLASH_RADIUS * EN_FLASH_RADIUS) as f32 - k * k).max(0.0).sqrt().round() as i32
        } else {
            0
        };
        fill_rect(buf, x0 + inset, y0 + dy, w - 2 * inset, 1, [18, 28, 22], 210);
    }
    blit_keyed(buf, card, x0, y0);
}

fn blit_keyed(buf: &mut [u8], overlay: &SubtitleOverlay, x0: i32, y0: i32) {
    for y in 0..overlay.height {
        for x in 0..overlay.width {
            let s = (y * overlay.width + x) * 3;
            let rgb = [overlay.rgb[s], overlay.rgb[s + 1], overlay.rgb[s + 2]];
            let a = rgb[0].max(rgb[1]).max(rgb[2]);
            if a > 8 {
                blend_px(buf, x0 + x as i32, y0 + y as i32, rgb, a);
            }
        }
    }
}

/// Blit one column of a white-on-black typography overlay, tinted to `color`.
fn blit_keyed_tinted_col(
    buf: &mut [u8],
    overlay: &SubtitleOverlay,
    dest_x: i32,
    dest_y: i32,
    col_x: i32,
    col_w: i32,
    color: [u8; 3],
) {
    let x_min = col_x.max(0) as usize;
    let x_max = (col_x + col_w).max(0) as usize;
    for y in 0..overlay.height {
        for x in 0..overlay.width {
            if x < x_min || x >= x_max {
                continue;
            }
            let s = (y * overlay.width + x) * 3;
            let a = overlay.rgb[s].max(overlay.rgb[s + 1]).max(overlay.rgb[s + 2]);
            if a > 8 {
                blend_px(buf, dest_x + x as i32, dest_y + y as i32, color, a);
            }
        }
    }
}

fn cb_rows_now(speaker: &str, model: &str) -> Vec<CbRow> {
    if let Some(rows) = cb_manzai_rows(speaker, std::time::Instant::now()) {
        return rows;
    }
    cb_plain_rows(speaker, model)
}

fn cb_plain_rows(speaker: &str, model: &str) -> Vec<CbRow> {
    let active = if speaker.trim().is_empty() {
        ""
    } else {
        cb_speaker_label(speaker)
    };
    cb_lineup(speaker, model)
        .into_iter()
        .map(|(name, brain)| CbRow {
            on: !active.is_empty() && name == active,
            tag: name.clone(),
            name,
            line1: brain,
            line2: String::new(),
        })
        .collect()
}

fn draw_emoji_sprite(buf: &mut [u8], x0: i32, y0: i32, scale: i32, rows: &[&str], cuff: [u8; 3]) {
    for (ry, row) in rows.iter().enumerate() {
        for (rx, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'O' => [146, 92, 16],  // warm dark outline / finger crease
                b'Y' => [253, 216, 53], // emoji yellow skin
                b'H' => [255, 243, 140], // highlight
                b'S' => [234, 179, 8],  // shading
                b'C' => cuff,           // sleeve cuff matching coder accent
                _ => continue,
            };
            fill_rect(
                buf,
                x0 + rx as i32 * scale,
                y0 + ry as i32 * scale,
                scale,
                scale,
                col,
                255,
            );
        }
    }
}

fn draw_hand_up(buf: &mut [u8], x0: i32, y0: i32, cuff: [u8; 3]) {
    // 12x14 pixel-art ☝ pointing up at the live browser canvas (drawn at 2x = 24x28)
    const SPRITE: [&str; 14] = [
        "....OO......",
        "...OHYO.....",
        "...OHYO.....",
        "...OYYO.....",
        "...OYYOO....",
        "...OYYOHO...",
        ".OOOYYOYOO..",
        "OHYYYYOYYYO.",
        "OYYYYYYYYYO.",
        "OYYYYYYYYSO.",
        ".OYYYYYYSO..",
        "..OYYYYSO...",
        "..OOOOOOO...",
        "..CCCCCCC...",
    ];
    draw_emoji_sprite(buf, x0, y0, 2, &SPRITE, cuff);
}

fn draw_coop_code_by_banner(buf: &mut [u8], coder: &str) {
    let accent = match coder {
        "maru3" => [56, 189, 248],
        "robo" => [52, 211, 153],
        _ => return,
    };
    let x = CB_LINEUP_X;
    let y = CB_LINEUP_Y;
    let w = CB_LINEUP_W;
    let h = CB_LINEUP_H;
    fill_rect(buf, x, y, w, h, [12, 16, 28], 238);
    fill_rect(buf, x, y, w, 2, accent, 230);
    fill_rect(buf, x, y + h - 2, w, 2, accent, 140);

    draw_hand_up(buf, x + w - 34, y + (h - 28) / 2, accent);

    let label = "CODE BY LOCAL LLMs".to_string();
    let max_text_w = (w - 92).max(80);
    let tw = crate::nukumi_outfit::text_width_cjk(&label).min(max_text_w);
    let text_x = x + 44 + (max_text_w - tw).max(0) / 2;
    crate::nukumi_outfit::draw_ui_text_fit(
        buf,
        WIDTH as i32,
        HEIGHT as i32,
        text_x,
        y + (h - 20) / 2,
        &label,
        [241, 245, 249],
        max_text_w,
    );
}

fn draw_cb_lineup(buf: &mut [u8], speaker: &str, model: &str) {
    if !crate::selfportrait::is_big_scroll() {
        if let Some(c) = crate::selfportrait::coop_now(std::time::Instant::now()) {
            if c.coder == "maru3" || c.coder == "robo" {
                draw_coop_code_by_banner(buf, &c.coder);
                return;
            }
        }
    }
    draw_cb_rows(buf, &cb_rows_now(speaker, model));
}

fn cb_bar_caption(line1: &str) -> String {
    // Compact label for the ASCII stand-in (and as a last resort). Skip names we must not show.
    if line1.contains("デ量") || line1.chars().any(|c| c as u32 == 0x5173) {
        return String::new();
    }
    if line1.contains("台本") {
        return "script".to_string();
    }
    // Pull a quant like Q4_K_XL / IQ4_XS out of the model string.
    let upper = line1.to_ascii_uppercase();
    if let Some(at) = upper.find("IQ").or_else(|| {
        ["Q2", "Q3", "Q4", "Q5", "Q6", "Q8"].iter().filter_map(|q| upper.find(q)).min()
    }) {
        let rest = &upper[at..];
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        let tok = &rest[..end];
        if tok.contains('_') || tok.starts_with("IQ") {
            return tok.to_string();
        }
    }
    line1.chars().take(16).collect()
}

fn draw_cb_rows(buf: &mut [u8], rows: &[CbRow]) {
    // Dark backing so the two-line roster stays readable over the desk, without using the
    // side-column fill on the crop. The Python overlay is keyed on black, so this shows through.
    fill_rect(
        buf,
        CB_LINEUP_X,
        CB_LINEUP_Y,
        CB_LINEUP_W,
        CB_LINEUP_H,
        [12, 16, 28],
        230,
    );
    if let Some(overlay) = cb_picture(rows) {
        let n = rows.len().max(1) as i32;
        let col_w = CB_LINEUP_W / n;
        for (i, r) in rows.iter().enumerate() {
            let color = if r.on { [237, 242, 247] } else { [148, 163, 184] };
            let col_x = i as i32 * col_w;
            blit_keyed_tinted_col(
                buf,
                &overlay,
                CB_LINEUP_X,
                CB_LINEUP_Y,
                col_x,
                col_w,
                color,
            );
            // Small on/off mark at the left of the chip; typography is inset so it stays clear.
            let cx = CB_LINEUP_X + col_x + 9;
            let cy = CB_LINEUP_Y + 14;
            if r.on {
                fill_circle(buf, cx, cy, 4, color, 255);
            } else {
                fill_circle(buf, cx, cy, 4, color, 220);
                fill_circle(buf, cx, cy, 2, [12, 16, 28], 255);
            }
        }
        return;
    }
    // No Japanese renderer: ASCII 5x7 stand-in, three columns, tag + quant.
    let n = rows.len().max(1) as i32;
    let col_w = CB_LINEUP_W / n;
    for (i, r) in rows.iter().enumerate() {
        let color = if r.on { [226, 232, 240] } else { [148, 163, 184] };
        let x = CB_LINEUP_X + i as i32 * col_w + 6;
        let mark = if r.on { "*" } else { "-" };
        draw_ascii(buf, x, CB_LINEUP_Y + 8, 1, &format!("{} {}", r.tag, mark), color);
        let cap = cb_bar_caption(&r.line1);
        if !cap.is_empty() {
            draw_ascii(buf, x, CB_LINEUP_Y + 26, 1, &cap, color);
        }
    }
}

pub(crate) fn draw_ascii(buf: &mut [u8], x0: i32, y0: i32, scale: i32, text: &str, c: [u8; 3]) {
    let mut cx = x0;
    for ch in text.chars() {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    fill_rect(
                        buf,
                        cx + (rx as i32) * scale,
                        y0 + (ry as i32) * scale,
                        scale,
                        scale,
                        c,
                        255,
                    );
                }
            }
        }
        cx += 6 * scale;
    }
}

fn render_nice_boat(buf: &mut [u8], frame_idx: u64) {
    let t = (frame_idx as f32) / (FPS as f32);
    let horizon = 420usize;
    for y in 0..HEIGHT {
        let row = y * WIDTH * 3;
        if y < horizon {
            let fy = (y as f32) / (horizon as f32);
            let c = [
                (135.0 + 78.0 * fy) as u8,
                (186.0 + 44.0 * fy) as u8,
                (232.0 + 16.0 * fy) as u8,
            ];
            for x in 0..WIDTH {
                let p = row + x * 3;
                buf[p] = c[0];
                buf[p + 1] = c[1];
                buf[p + 2] = c[2];
            }
        } else {
            let dy = (y - horizon) as f32 / ((HEIGHT - horizon) as f32);
            for x in 0..WIDTH {
                let wave = ((x as f32 * 0.035) + t * 2.4 + dy * 9.0).sin() * 10.0;
                let p = row + x * 3;
                buf[p] = (28.0 + 18.0 * (1.0 - dy) + wave).clamp(15.0, 95.0) as u8;
                buf[p + 1] = (98.0 + 46.0 * (1.0 - dy) + wave).clamp(60.0, 175.0) as u8;
                buf[p + 2] = (156.0 + 52.0 * (1.0 - dy) + wave).clamp(110.0, 230.0) as u8;
            }
        }
    }
    for x in 0..WIDTH as i32 {
        let h1 = 48 + (((x as f32) * 0.006).sin() * 26.0) as i32;
        fill_rect(buf, x, (horizon as i32) - h1, 1, h1, [92, 126, 152], 210);
    }
    let bx = 520 + ((t * 14.0) as i32 % 240);
    let by = (horizon as i32) - 6 + ((t * 2.2).sin() * 5.0) as i32;
    for dy in 0..28 {
        let half = 78 - dy;
        fill_rect(buf, bx - half, by + dy, half * 2, 1, [242, 244, 248], 255);
    }
    fill_rect(buf, bx - 74, by + 6, 148, 5, [185, 56, 48], 255);
    fill_rect(bx_mast_buf(buf), bx - 3, by - 142, 6, 142, [215, 220, 228], 255);
    for sy in 0..124 {
        let w = (sy * 68) / 124;
        fill_rect(buf, bx + 5, by - 136 + sy, w, 1, [252, 253, 255], 245);
        let lw = (sy * 46) / 124;
        fill_rect(buf, bx - 5 - lw, by - 126 + sy, lw, 1, [244, 247, 252], 235);
    }
    fill_rect(buf, 48, 42, 290, 54, [15, 23, 42], 190);
    draw_ascii(buf, 68, 55, 4, "NICE BOAT.", [255, 255, 255]);
    draw_ascii(buf, 52, 668, 2, "BUNSHINKYOKU STANDBY", [226, 232, 240]);
}

#[inline]
fn bx_mast_buf(buf: &mut [u8]) -> &mut [u8] {
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn myna_verdict_drives_the_face_and_only_air_or_a_closed_window_decides_the_voice() {
        use rust_nukumi::{Chord, Voicing};
        let mut w = StageWorld::new();
        w.night_sleep_on = false;
        let strength = |c: &[(Chord, f32); 5], k: Chord| c.iter().filter(|x| x.0 == k).map(|x| x.1).sum::<f32>();
        // A stale verdict from before this run is ignored.
        w.note_myna(500, Some((100, 0.25, true)), false, true);
        assert!(w.drama.is_none());
        // Revealed: the face starts at once; nothing about the voice is assumed yet.
        w.note_myna(1001, Some((1000, 0.25, true)), false, false);
        assert_eq!(w.drama.unwrap().voicing, Voicing::Pending);
        w.note_myna(1006, Some((1000, 0.25, true)), false, false);
        let (c, shows) = w.drama_chords(AirState::Live);
        assert!(shows && strength(&c, Chord::Surprise) > 0.7, "{c:?}");
        // The reply goes on air: spoken, and it stays spoken.
        w.note_myna(1020, Some((1000, 0.25, true)), true, false);
        w.note_myna(1070, Some((1000, 0.25, true)), false, true);
        assert_eq!(w.drama.unwrap().voicing, Voicing::Spoken);
        // The next verdict never gets a reply: swallowed when its window closes.
        w.note_myna(2001, Some((2000, 0.75, false)), false, false);
        w.note_myna(2066, Some((2000, 0.75, false)), false, true);
        assert!(matches!(w.drama.unwrap().voicing, Voicing::Skipped { at } if (at - 2.2).abs() < 0.01));
        w.note_myna(2080, Some((2000, 0.75, false)), false, true);
        let (c, _) = w.drama_chords(AirState::Live);
        assert!(strength(&c, Chord::Swallow) > 0.5, "{c:?}");
        // Off the live state (or switched off) the face is left alone.
        assert!(!w.drama_chords(AirState::NiceBoat).1);
        w.drama_off = true;
        assert!(!w.drama_chords(AirState::Live).1);
        w.drama_off = false;
        // Long after, the reaction is dropped.
        w.note_myna(2000 + 400, Some((2000, 0.75, false)), false, true);
        assert!(!w.drama_chords(AirState::Live).1 && w.drama.is_none());
    }

    #[test]
    fn line_acting_blends_mood_and_beats_and_carries_the_closing_beat() {
        use rust_nukumi::{Chord, LineBeat};
        let mut w = StageWorld::new();
        w.night_sleep_on = false;
        let strength = |c: &[(Chord, f32); 7], k: Chord| c.iter().filter(|x| x.0 == k).map(|x| x.1).sum::<f32>();

        let beats = Arc::new(vec![LineBeat { at_ms: 900, chord: Chord::Ask }]);
        let spans = Arc::new(vec![MouthSpan { start_ms: 0, end_ms: 900, shape: "a", depth: 1.0 }]);
        w.set_line_beats(Some(beats));
        w.set_lip(Some((Arc::clone(&spans), 880)));

        // While speaking HypeJump near an Ask beat, both Joy and Ask appear in the blended chords.
        let (c, shows) = w.face_chords(AirState::Live, true, ActingMood::HypeJump);
        assert!(!shows, "line acting alone does not hold the popup open like a drama verdict");
        assert!(strength(&c, Chord::Joy) > 0.4 && strength(&c, Chord::Ask) > 0.8, "{c:?}");

        // Right after the line ends, the closing Ask beat still plays out while the mood chord drops.
        w.set_lip(None);
        w.set_line_beats(None);
        let (c, _) = w.face_chords(AirState::Live, false, ActingMood::Calm);
        assert_eq!(strength(&c, Chord::Joy), 0.0);
        assert!(strength(&c, Chord::Ask) > 0.9, "closing beat lingers: {c:?}");

        // The off switch silences line acting without breaking drama chords.
        w.line_act_off = true;
        let (c, _) = w.face_chords(AirState::Live, false, ActingMood::HypeJump);
        assert_eq!(strength(&c, Chord::Ask), 0.0);
        w.line_act_off = false;

        // Long after the line ends, the tail is dropped.
        for _ in 0..(3 * FPS) {
            let _ = w.face_chords(AirState::Live, false, ActingMood::Calm);
        }
        assert!(w.line_act.is_none());
    }

    #[test]
    fn new_year_wardrobe_tracks_jst_without_advancing_the_saved_ring() {
        use crate::nukumi_outfit::{self, NukumiPaths};
        let work = nukumi_outfit::test_work_dir("new_year");
        let paths = NukumiPaths::for_tests(&work);
        let mut world = StageWorld::new();
        world.set_layout_on_for_test(true);
        world.set_rust_nukumi_for_test(RustNukumi::with_wardrobe(paths.clone()).unwrap());
        world.note_script("first");
        let original = world.rust_nukumi_look().unwrap().key;
        let saved = std::fs::read(&paths.state_file).unwrap();
        let mut buf = vec![0; FRAME_BYTES];
        let start = 1_798_642_800; // 2026-12-31 00:00 JST
        for (i, (seconds, key)) in [
            (-1, original), (0, "kohaku"), (86399, "kohaku"),
            (86400, "furisode"), (172799, "furisode"), (172800, original),
        ].into_iter().enumerate() {
            if i == 2 {
                world.set_rust_nukumi_for_test(RustNukumi::with_wardrobe(paths.clone()).unwrap());
            }
            world.apply_mc_calendar(crate::m1_meter::jst_from_unix(start + seconds));
            if key != original {
                world.rust_nukumi.as_mut().unwrap().note_script("holiday");
            }
            world.step_and_render(&mut buf, AirState::Live, i as u64 + 1,
                crate::roles::MC_NAME, 0.0, &SceneCue::default(), None, OTHER_LINE_BRAIN);
            assert!(world.mc_drawn);
            assert_eq!(world.rust_nukumi_look().unwrap().key, key);
            assert_eq!(std::fs::read(&paths.state_file).unwrap(), saved);
        }
        let rn = world.rust_nukumi.as_mut().unwrap();
        rn.note_script("next");
        assert_ne!(rn.look().key, original);
        std::fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn mc_keeps_outfit_on_screen_through_hold_exit_and_reentry() {
        use crate::nukumi_outfit::{self, NukumiPaths};
        let work = nukumi_outfit::test_work_dir("mc_exit");
        let paths = NukumiPaths::for_tests(&work);
        if nukumi_outfit::baked_looks(&paths.assets_dir).len() < 2 {
            return;
        }
        let mut world = StageWorld::new();
        world.set_layout_on_for_test(true);
        world.set_rust_nukumi_for_test(RustNukumi::with_wardrobe(paths).unwrap());
        let mut buf = vec![0; FRAME_BYTES];
        let mut frame = |w: &mut StageWorld, t, name: &str| {
            w.step_and_render(&mut buf, AirState::Live, t, name, 0.0,
                &SceneCue::default(), None, OTHER_LINE_BRAIN);
        };
        world.note_script("first");
        frame(&mut world, 1, crate::roles::MC_NAME);
        let first = world.rust_nukumi_look().unwrap().key;
        assert!(world.mc_drawn);
        world.note_script("second");
        frame(&mut world, 2, "PC");
        frame(&mut world, 35, "PC");
        assert!(world.mc_drawn);
        world.note_script("third");
        world.note_script("");
        frame(&mut world, 36, crate::roles::MC_NAME);
        assert_eq!(world.rust_nukumi_look().unwrap().key, first);
        assert_eq!(world.pending_mc_script.as_deref(), Some("third"));
        for t in 67..90 {
            frame(&mut world, t, "PC");
            if !world.mc_drawn { break; }
            assert_eq!(world.rust_nukumi_look().unwrap().key, first);
        }
        assert!(world.mc_popup.hidden());
        assert!(world.pending_mc_script.is_none());
        let next = world.rust_nukumi_look().unwrap().key;
        assert_ne!(next, first);
        world.note_script("third");
        frame(&mut world, 91, crate::roles::MC_NAME);
        assert_eq!(world.rust_nukumi_look().unwrap().key, next);
    }

    #[test]
    fn cb_credit_uses_deryou_model_only_for_interview_scripts() {
        assert_eq!(line_brain_model("interview_1796264252"), DERYOU_LINE_BRAIN);
        assert_eq!(line_brain_model("other_skit"), OTHER_LINE_BRAIN);
        assert_eq!(line_brain_model(""), OTHER_LINE_BRAIN);
        assert_eq!(
            cb_credit_line("ロボアンカ", line_brain_model("interview_a")),
            "ROBO-ANKA C.B. qwen3.8-flash-next-q2_0"
        );
        assert_eq!(
            cb_credit_line("ぬくみ", line_brain_model("kotatsu_01")),
            "NUKUMI C.B. Qwen4-35B-A3B"
        );
        assert_eq!(
            cb_credit_line("深夜プリン", OTHER_LINE_BRAIN),
            "GUEST C.B. Qwen4-35B-A3B"
        );
        let lined = cb_lineup("ロボアンカ", DERYOU_LINE_BRAIN);
        assert_eq!(
            lined,
            vec![
                ("NUKUMI".to_string(), "Qwen4-35B-A3B".to_string()),
                ("ROBO-ANKA".to_string(), DERYOU_LINE_BRAIN.to_string()),
                ("GUEST".to_string(), "Qwen4-35B-A3B".to_string()),
            ]
        );
        assert!(lined.iter().all(|(name, brain)| {
            !format!("{name} C.B. {brain}").contains(':')
        }));
        assert_eq!(
            cb_lineup("", ""),
            vec![
                ("NUKUMI".to_string(), "Qwen4-35B-A3B".to_string()),
                ("ROBO-ANKA".to_string(), "Qwen4-35B-A3B".to_string()),
                ("GUEST".to_string(), "Qwen4-35B-A3B".to_string()),
            ]
        );
    }

    #[test]
    fn cb_lineup_sits_above_the_subtitle_in_the_crop() {
        let mut world = StageWorld::new();
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(
            &mut buf,
            AirState::Live,
            10,
            "",
            0.0,
            &SceneCue::default(),
            None,
            "",
        );
        let crop_l = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        let mut ink = 0u32;
        let (mut min_y, mut max_y, mut min_x, mut max_x) = (i32::MAX, -1i32, i32::MAX, -1i32);
        for y in CB_LINEUP_Y..CB_LINEUP_Y + CB_LINEUP_H {
            for x in CB_LINEUP_X..CB_LINEUP_X + CB_LINEUP_W {
                let i = (y as usize * WIDTH + x as usize) * 3;
                if buf[i..i + 3] != SIDE_FILL {
                    ink += 1;
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(ink > 40, "C.B. bar should be drawn above the subtitle, ink={ink}");
        assert!(min_y >= CB_LINEUP_Y && max_y < CB_LINEUP_Y + CB_LINEUP_H, "lineup ink {min_y}..{max_y}");
        assert!(min_x >= CB_LINEUP_X && max_x < CB_LINEUP_X + CB_LINEUP_W, "lineup ink x {min_x}..{max_x}");
        assert_eq!(CB_LINEUP_X, CROP_CENTRE_X - CROP_HALF_W);
        assert_eq!(CB_LINEUP_W, CROP_HALF_W * 2);
        assert_eq!(CB_LINEUP_Y + CB_LINEUP_H, 526, "bar must sit flush with the subtitle card");
        assert!(CB_LINEUP_Y >= 472, "bar covers the desk line");
        // Real typography (Pillow / JXA), not the ASCII stand-in, when the script is on the path.
        if cb_script_path().is_some() {
            let rows = [
                CbRow {
                    name: "PC".into(),
                    tag: "PC".into(),
                    line1: CB_PC_MODEL.into(),
                    line2: CB_PC_SPEC.into(),
                    on: false,
                },
                CbRow {
                    name: "Mac".into(),
                    tag: "MAC".into(),
                    line1: CB_MAC_MODEL.into(),
                    line2: CB_MAC_SPEC.into(),
                    on: true,
                },
                CbRow {
                    name: "司会".into(),
                    tag: "MC".into(),
                    line1: CB_MC_DETAIL.into(),
                    line2: String::new(),
                    on: false,
                },
            ];
            let ov = render_cb_overlay(&rows).expect("C.B. script should render the compact bar");
            assert_eq!(ov.width, CB_LINEUP_W as usize, "bar width");
            assert_eq!(ov.height, CB_LINEUP_H as usize, "bar height");
        }
        // The whole left column (x 0..437) stays empty for the live-coding panel.
        for y in 0..HEIGHT {
            for x in 0..crop_l {
                let i = (y * WIDTH + x) * 3;
                assert_eq!(buf[i..i + 3], SIDE_FILL, "left of crop ({x},{y}) should be empty");
            }
        }
    }

    #[test]
    fn cb_bar_does_not_respawn_when_visible_content_is_unchanged() {
        // Unique names so a parallel stage test cannot share this typography key.
        let rows_mac = [
            CbRow {
                name: "PC◇cache".into(),
                tag: "PC".into(),
                line1: CB_PC_MODEL.into(),
                line2: CB_PC_SPEC.into(),
                on: false,
            },
            CbRow {
                name: "Mac◇cache".into(),
                tag: "MAC".into(),
                line1: CB_MAC_MODEL.into(),
                line2: CB_MAC_SPEC.into(),
                on: true,
            },
            CbRow {
                name: "司会◇cache".into(),
                tag: "MC".into(),
                line1: CB_MC_DETAIL.into(),
                line2: String::new(),
                on: false,
            },
        ];
        let key = cb_visible_key(&rows_mac);
        let before = cb_spawns_for(&key);
        let mut buf = vec![0u8; FRAME_BYTES];
        draw_cb_rows(&mut buf, &rows_mac);
        let after_first = cb_spawns_for(&key);
        draw_cb_rows(&mut buf, &rows_mac);
        assert_eq!(
            cb_spawns_for(&key),
            after_first,
            "same visible content must not respawn python"
        );
        let mut rows_pc = rows_mac.clone();
        rows_pc[0].on = true;
        rows_pc[1].on = false;
        draw_cb_rows(&mut buf, &rows_pc);
        assert_eq!(
            cb_spawns_for(&key),
            after_first,
            "highlight-only change must not respawn python"
        );
        rows_pc[0].line2 = "tok_s 99.9 · changed".into();
        draw_cb_rows(&mut buf, &rows_pc);
        assert_eq!(
            cb_spawns_for(&key),
            after_first,
            "spec-only change must not respawn python"
        );
        if cb_script_path().is_some() {
            assert_eq!(after_first, before + 1, "first draw should spawn typography once");
            rows_pc[0].line1 = "Qwen4-35B-A3B UD-Q5_K_M".into();
            let key2 = cb_visible_key(&rows_pc);
            let before2 = cb_spawns_for(&key2);
            draw_cb_rows(&mut buf, &rows_pc);
            assert_eq!(cb_spawns_for(&key2), before2 + 1, "a new quant should spawn once more");
            assert_eq!(cb_spawns_for(&key), after_first, "old key must stay cached");
        } else {
            assert_eq!(after_first, before, "no typography script, so no spawn");
        }
    }

    #[test]
    fn camera_pans_between_speakers_while_they_hold_their_marks() {
        let mut world = StageWorld::new();
        let mut buf = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::infer("ぬくみ", "こんやもぬるいね", AirState::Live, "");
        assert!((world.camera_x - CROP_CENTRE_X as f32).abs() < 0.1);
        for frame in 0..50 {
            world.step_and_render(&mut buf, AirState::Live, frame, "ぬくみ", 0.4, &cue, None, OTHER_LINE_BRAIN);
        }
        assert!((world.nukumi_x - NUKUMI_MARK_X).abs() < 0.1);
        assert!((world.robo_x - ROBO_MARK_X).abs() < 0.1);
        assert!(
            (world.camera_x - NUKUMI_MARK_X).abs() < 20.0,
            "camera should be on ぬくみ, camera_x={}",
            world.camera_x
        );
        let (skin_n, cyan_n) = band_masses(&buf);
        assert!(
            skin_n > 4000 && cyan_n < 400,
            "ぬくみ should fill the viewfinder, skin={skin_n} cyan={cyan_n}"
        );
        let on_nukumi = world.camera_x;
        let robo_cue = SceneCue::infer("ロボアンカ", "室温は18.2度なのだ", AirState::Live, "");
        for frame in 50..100 {
            world.step_and_render(
                &mut buf,
                AirState::Live,
                frame,
                "ロボアンカ",
                0.4,
                &robo_cue,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        assert!((world.nukumi_x - NUKUMI_MARK_X).abs() < 0.1);
        assert!((world.robo_x - ROBO_MARK_X).abs() < 0.1);
        assert!(
            world.camera_x > on_nukumi + 200.0,
            "camera should pan across to ロボアンカ"
        );
        assert!(
            (world.camera_x - ROBO_MARK_X).abs() < 20.0,
            "camera should settle on ロボアンカ, camera_x={}",
            world.camera_x
        );
        let (skin_r, cyan_r) = band_masses(&buf);
        assert!(
            cyan_r > 1500 && skin_r < 400,
            "ロボアンカ should fill the viewfinder, skin={skin_r} cyan={cyan_r}"
        );
    }

    #[test]
    fn pullback_keeps_a_circle_round_and_never_repeats_the_canvas_edges() {
        let cx = CROP_CENTRE_X + crate::layout::STUDIO_DX;
        let cy = FACING_Y as i32;
        for zoom in [ZOOM_PUSH, 1.12, 0.86, ZOOM_PULL] {
            let mut frame = vec![0; FRAME_BYTES];
            for y in cy - 21..=cy + 21 {
                for x in cx - 21..=cx + 21 {
                    if (x - cx).pow(2) + (y - cy).pow(2) <= 20 * 20 {
                        blend_px(&mut frame, x, y, [255; 3], 255);
                    }
                }
            }
            fill_rect(&mut frame, 0, 0, WIDTH as i32, 1, [255, 0, 0], 255);
            fill_rect(&mut frame, WIDTH as i32 - 1, 1, 1, HEIGHT as i32 - 1, [0, 255, 0], 255);
            let mut world = StageWorld::new();
            world.camera_zoom = zoom;
            world.apply_viewfinder_zoom(&mut frame, crate::layout::STUDIO_DX, 0);
            let at = |x: i32, y: i32| -> &[u8] {
                let idx = (y as usize * WIDTH + x as usize) * 3;
                &frame[idx..idx + 3]
            };
            let horizontal = (cx - 40..=cx + 40).filter(|&x| at(x, cy)[0] > 127).count();
            let vertical = (cy - 40..=cy + 40).filter(|&y| at(cx, y)[0] > 127).count();
            assert!(horizontal > 0 && horizontal.abs_diff(vertical) <= 1, "zoom={zoom}: {horizontal}×{vertical}");
            if zoom < 0.9 {
                assert_eq!(at(cx, 0), SIDE_FILL);
                assert_eq!(at(crate::layout::STUDIO_X1 - 1, cy), SIDE_FILL);
            }
        }
    }

    #[test]
    fn fleet_face_planes_follow_the_opposite_bows() {
        for (plane, near_on_left) in [(FacePlane::MAC, true), (FacePlane::PC, false)] {
            let [cx, cy] = plane.center;
            let corners = [
                [cx - 65.0, cy - 40.0], [cx + 65.0, cy - 40.0],
                [cx - 65.0, cy + 40.0], [cx + 65.0, cy + 40.0],
            ];
            let quad = corners.map(|p| plane.project(p));
            for (point, image) in corners.into_iter().zip(quad) {
                let source = plane.unproject(image);
                assert!((point[0] - source[0]).abs() < 0.001);
                assert!((point[1] - source[1]).abs() < 0.001);
            }
            let left_height = quad[2][1] - quad[0][1];
            let right_height = quad[3][1] - quad[1][1];
            if near_on_left {
                assert!(left_height > 1.15 * right_height);
                assert!(quad[1][1] > quad[0][1] && quad[3][1] > quad[2][1]);
            } else {
                assert!(right_height > 1.15 * left_height);
                assert!(quad[1][1] < quad[0][1] && quad[3][1] < quad[2][1]);
            }
        }
    }

    #[test]
    fn sea_fleet_speaking_moves_only_the_correct_side() {
        let mut world = StageWorld::new();
        world.night_sleep_on = false;
        let plate = vec![95; 1344 * 756 * 3];
        let dx = crate::layout::STUDIO_DX;
        let mid = (CROP_CENTRE_X + dx) as usize;
        let cue = SceneCue::default();
        for mac in [true, false] {
            let render = |open| {
                let mut buf = vec![0; FRAME_BYTES];
                world.draw_fleet_reference(&mut buf, dx, 0, 1, false, mac, !mac,
                    open, AirState::Live, &cue, cue.mood, Some(&plate));
                buf
            };
            let shut = render(0.0);
            let open = render(0.9);
            assert!(shut != open);
            for (i, (a, b)) in shut.iter().zip(&open).enumerate() {
                if a != b {
                    let x = (i / 3) % WIDTH;
                    assert!(x.abs_diff(mid) < CROP_HALF_W as usize);
                    assert_eq!(x < mid, mac);
                }
            }
        }
    }

    #[test]
    fn projective_fleet_faces_still_blink_and_animate_the_mouth() {
        for mac in [true, false] {
            let render = |blink, mouth| {
                let mut rgb = vec![0; FRAME_BYTES];
                if mac {
                    draw_nukumi(&mut rgb, 1000, 180, 0.9, true, blink, mouth, SceneCue::default().mood, 1, true);
                } else {
                    draw_robo_anka(&mut rgb, 1120, 180, 0.9, true, blink, mouth, AirState::Live, &SceneCue::default(), 1, true);
                }
                rgb
            };
            let speaking = render(false, 0.85);
            assert!(speaking != render(true, 0.85), "blink {mac}");
            assert!(speaking != render(false, 0.0), "mouth {mac}");
        }
    }

    #[test]
    fn wide_lens_bows_only_the_studio_and_keeps_the_lower_band_fixed() {
        let cx = CROP_CENTRE_X + crate::layout::STUDIO_DX;
        let cy = FACING_Y as i32;
        let dx = crate::layout::STUDIO_DX;
        let mut input = vec![0; FRAME_BYTES];
        for side in [-1, 1] {
            fill_rect(&mut input, cx + side * 144 - 1, cy - 160, 3, 321, [255; 3], 255);
        }
        fill_rect(&mut input, cx - 32, 518, 64, 20, [51, 157, 239], 255);

        let mut frame = input.clone();
        let mut world = StageWorld::new();
        world.wide_lens_on = false;
        world.apply_viewfinder_zoom(&mut frame, dx, 0);
        assert!(frame == input);

        world.wide_lens_on = true;
        world.apply_viewfinder_zoom(&mut frame, dx, 0);
        let bright_at = |y, side: i32| {
            (120..=202)
                .find(|offset| {
                    let x = cx + side * offset;
                    frame[(y as usize * WIDTH + x as usize) * 3] > 235
                })
                .unwrap()
        };
        let at_center = bright_at(cy, 1);
        let above = bright_at(cy - 144, 1);
        assert!(at_center >= above + 6, "barrel bend should be visible: {at_center} vs {above}");
        assert!(at_center.abs_diff(bright_at(cy, -1)) <= 1);
        assert!(frame[496 * WIDTH * 3..] == input[496 * WIDTH * 3..]);
        for (before, after) in input.chunks_exact(WIDTH * 3).zip(frame.chunks_exact(WIDTH * 3)) {
            assert!(before[..crate::layout::STUDIO_X0 as usize * 3] == after[..crate::layout::STUDIO_X0 as usize * 3]);
            assert!(before[crate::layout::STUDIO_X1 as usize * 3..] == after[crate::layout::STUDIO_X1 as usize * 3..]);
        }
    }

    #[test]
    fn right_studio_wide_holds_both_performers_when_the_speaker_changes() {
        let mut world = StageWorld::new();
        world.wide_lens_on = true;
        world.set_layout_on_for_test(true);
        let cue = SceneCue { blocking: StageBlocking::Wide, ..SceneCue::default() };
        let mut frame = vec![0; FRAME_BYTES];
        for (first, speaker) in [(0, "Mac"), (60, "PC")] {
            for f in first..first + 60 {
                world.step_and_render(&mut frame, AirState::Live, f, speaker, 0.6, &cue, None, OTHER_LINE_BRAIN);
            }
            assert!((world.camera_x - GUEST_MARK_X).abs() < 2.0);
            let output_dx = crate::layout::STUDIO_DX;
            let overscan = world.viewfinder_overscan(output_dx);
            let right = view_x(ROBO_MARK_X, world.camera_x) + output_dx - overscan;
            assert!(right + 165 < WIDTH as i32, "PC stern needs source pixels: {right}");
            assert!(overscan >= 128);
        }
    }

    #[test]
    #[ignore]
    fn dump_wide_lens_previews() {
        let dir = std::env::var("LENS_PREVIEW_DIR").expect("set LENS_PREVIEW_DIR");
        for (name, blocking) in [
            ("standard", StageBlocking::Standard), ("wide", StageBlocking::Wide),
            ("close", StageBlocking::Close),
        ] {
            for (mode, wide_lens_on) in [("off", false), ("on", true)] {
                let mut world = StageWorld::new();
                world.wide_lens_on = wide_lens_on;
                world.set_layout_on_for_test(true);
                let mut pixels = vec![0; FRAME_BYTES];
                let cue = SceneCue { blocking, ..SceneCue::default() };
                for f in 1..=65 {
                    world.step_and_render(&mut pixels, AirState::Live, f, "Mac", 0.7, &cue, None, OTHER_LINE_BRAIN);
                }
                let mut ppm = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
                ppm.extend(pixels);
                std::fs::write(format!("{dir}/{name}-{mode}.ppm"), ppm).unwrap();
            }
        }
        let mut world = StageWorld::new();
        let mut frame = vec![128; FRAME_BYTES];
        for (mode, wide_lens_on) in [("off", false), ("on", true)] {
            world.wide_lens_on = wide_lens_on;
            for (name, zoom) in [("standard", ZOOM_NEUTRAL), ("wide", ZOOM_PULL)] {
                world.camera_zoom = zoom;
                let start = std::time::Instant::now();
                for _ in 0..90 {
                    world.apply_viewfinder_zoom(&mut frame, crate::layout::STUDIO_DX, 0);
                    std::hint::black_box(&frame);
                }
                println!("{name} {mode}: {:.2} ms/frame", start.elapsed().as_secs_f64() * 1000.0 / 90.0);
            }
        }
    }

    #[test]
    fn camera_zooms_in_and_out_on_the_same_viewfinder_as_the_pan() {
        assert_eq!(zoom_for_blocking(StageBlocking::from_tag("zoom")), ZOOM_PUSH);
        assert_eq!(zoom_for_blocking(StageBlocking::from_tag("close")), ZOOM_PUSH);
        assert_eq!(zoom_for_blocking(StageBlocking::from_tag("wide")), ZOOM_PULL);
        assert_eq!(zoom_for_blocking(StageBlocking::from_tag("std")), ZOOM_NEUTRAL);
        assert_eq!(zoom_for_blocking(StageBlocking::Swap), ZOOM_NEUTRAL);

        let plan = StagePlan {
            blocking: "wide".into(),
            accent_line: 2,
            accent_blocking: "zoom".into(),
            ..StagePlan::default()
        };
        let wide_cue = SceneCue::infer_with_plan_at_line("ぬくみ", "引きの絵", AirState::Live, &plan, 1);
        let push_cue = SceneCue::infer_with_plan_at_line("ぬくみ", "寄りの絵", AirState::Live, &plan, 2);
        assert_eq!(wide_cue.blocking, StageBlocking::Wide);
        assert_eq!(push_cue.blocking, StageBlocking::Close);

        let mut world = StageWorld::new();
        let mut buf = vec![0u8; FRAME_BYTES];
        assert!((world.camera_zoom - ZOOM_NEUTRAL).abs() < 0.001);
        let neutral = SceneCue::default();
        for frame in 0..40 {
            world.step_and_render(
                &mut buf,
                AirState::Live,
                frame,
                "ぬくみ",
                0.4,
                &neutral,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        assert!((world.camera_zoom - ZOOM_NEUTRAL).abs() < 0.001);
        assert!((world.camera_x - NUKUMI_MARK_X).abs() < 20.0);
        let (skin_neutral, _) = band_masses(&buf);

        for frame in 40..120 {
            world.step_and_render(
                &mut buf,
                AirState::Live,
                frame,
                "ぬくみ",
                0.4,
                &push_cue,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        assert!(
            (world.nukumi_x - NUKUMI_MARK_X).abs() < 0.1 && (world.robo_x - ROBO_MARK_X).abs() < 0.1,
            "zoom must not walk the actors off their marks"
        );
        assert!(
            (world.camera_x - NUKUMI_MARK_X).abs() < 20.0,
            "pan still frames ぬくみ while the lens pushes in"
        );
        assert!(
            (world.camera_zoom - ZOOM_PUSH).abs() < 0.05,
            "stage close/zoom should push in, zoom={}",
            world.camera_zoom
        );
        let (skin_in, cyan_in) = band_masses(&buf);
        assert!(
            skin_in > skin_neutral + skin_neutral / 3 && cyan_in < 800,
            "push-in enlarges ぬくみ, neutral={skin_neutral} in={skin_in} cyan={cyan_in}"
        );
        let pinned = pinned_subtitle_pixel(&buf);
        assert_colors_near(pinned, [217, 119, 6], "subtitle bar stays put");

        let eased_from = world.camera_zoom;
        world.step_and_render(
            &mut buf,
            AirState::Live,
            120,
            "ぬくみ",
            0.4,
            &wide_cue,
            None,
            OTHER_LINE_BRAIN,
        );
        assert!(
            world.camera_zoom < eased_from - 0.01,
            "the lens eases out instead of cutting"
        );

        for frame in 121..220 {
            world.step_and_render(
                &mut buf,
                AirState::Live,
                frame,
                "ぬくみ",
                0.4,
                &wide_cue,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        assert!(
            (world.camera_zoom - ZOOM_PULL).abs() < 0.05,
            "stage wide should pull out, zoom={}",
            world.camera_zoom
        );
        assert!((world.camera_x - NUKUMI_MARK_X).abs() < 20.0);
        let (skin_out, _) = band_masses(&buf);
        assert!(
            skin_out + 500 < skin_neutral,
            "pull-out shrinks ぬくみ, neutral={skin_neutral} out={skin_out}"
        );
        assert_colors_near(
            pinned_subtitle_pixel(&buf),
            pinned,
            "subtitle bar does not zoom",
        );
        assert_side_columns_flat(&buf);

        let on_nukumi = world.camera_x;
        for frame in 220..300 {
            world.step_and_render(
                &mut buf,
                AirState::Live,
                frame,
                "ロボアンカ",
                0.4,
                &wide_cue,
                None,
                OTHER_LINE_BRAIN,
            );
        }
        assert!(
            world.camera_x > on_nukumi + 200.0,
            "pan still crosses to ロボアンカ while the lens stays wide"
        );
        assert!(
            (world.camera_x - ROBO_MARK_X).abs() < 20.0,
            "wide lens still settles on ロボアンカ, camera_x={}",
            world.camera_x
        );
        assert!((world.camera_zoom - ZOOM_PULL).abs() < 0.05);
        let (skin_robo, cyan_robo) = band_masses(&buf);
        assert!(
            skin_robo < skin_out && cyan_robo > 100,
            "pulled-out pan leaves ぬくみ and shows ロボアンカ, skin={skin_robo} cyan={cyan_robo} was={skin_out}"
        );
        assert_side_columns_flat(&buf);
    }

    fn pinned_subtitle_pixel(buf: &[u8]) -> [u8; 3] {
        let x = (CROP_CENTRE_X - CROP_HALF_W + 2) as usize;
        let y = 560usize;
        let i = (y * WIDTH + x) * 3;
        [buf[i], buf[i + 1], buf[i + 2]]
    }

    /// Exact RGB equality is too strict: Linux and the M1 Mac can disagree by a
    /// couple of levels on the same painted pixel. Two per channel still counts.
    fn colors_near(got: [u8; 3], expect: [u8; 3], tol: u8) -> bool {
        got.iter()
            .zip(expect.iter())
            .all(|(got_c, expect_c)| got_c.abs_diff(*expect_c) <= tol)
    }

    fn assert_colors_near(got: [u8; 3], expect: [u8; 3], what: &str) {
        const TOL: u8 = 2;
        assert!(
            colors_near(got, expect, TOL),
            "{what}: got={got:?} expect={expect:?} (each channel within {TOL})"
        );
    }

    #[test]
    fn color_compare_passes_when_each_channel_differs_by_at_most_two() {
        let amber = [217u8, 119, 6];
        assert!(colors_near(amber, amber, 2));
        assert!(colors_near([219, 117, 8], amber, 2));
        assert!(colors_near([215, 121, 4], amber, 2));
        assert!(!colors_near([220, 119, 6], amber, 2));
        assert!(!colors_near([217, 122, 6], amber, 2));
        assert!(!colors_near([217, 119, 3], amber, 2));
    }

    /// Left-column HUD that may still appear if LEFT_STATUS is restored: the LLM panel and badge.
    /// The C.B. roster and the thinking overlay no longer live here.
    fn left_column_hud(x: usize, y: usize) -> bool {
        let left = x < (CROP_CENTRE_X - CROP_HALF_W) as usize;
        if !left {
            return false;
        }
        let in_box = |x0: i32, y0: i32, w: i32, h: i32| {
            (x0 as usize..(x0 + w) as usize).contains(&x) && (y0 as usize..(y0 + h) as usize).contains(&y)
        };
        in_box(LLM_PANEL_X, LLM_PANEL_Y, LLM_PANEL_W, LLM_PANEL_H)
            || in_box(BADGE_X, BADGE_Y, 252, BADGE_H)
    }

    fn assert_side_columns_flat(buf: &[u8]) {
        let band_x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        let band_x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
        for y in 150..700 {
            for x in (0..band_x0).chain(band_x1..WIDTH) {
                if left_column_hud(x, y) {
                    continue;
                }
                let p = (y * WIDTH + x) * 3;
                let got = [buf[p], buf[p + 1], buf[p + 2]];
                assert!(
                    colors_near(got, SIDE_FILL, 2),
                    "zoom spilled outside the viewfinder at ({x}, {y}): got={got:?} fill={SIDE_FILL:?}"
                );
            }
        }
    }

    fn band_masses(buf: &[u8]) -> (u32, u32) {
        let x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        let x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
        // The compact C.B. bar sits in this band (y 478..526) and its light glyphs
        // match the skin predicate; skip it so the count is only the characters.
        let bar_y0 = CB_LINEUP_Y as usize;
        let bar_y1 = (CB_LINEUP_Y + CB_LINEUP_H) as usize;
        let mut skin = 0u32;
        let mut cyan = 0u32;
        for y in 80..640 {
            if y >= bar_y0 && y < bar_y1 {
                continue;
            }
            for x in x0..x1 {
                let i = (y * WIDTH + x) * 3;
                let (r, g, b) = (buf[i], buf[i + 1], buf[i + 2]);
                if r > 220 && g > 160 && b > 140 {
                    skin += 1;
                }
                if r < 90 && g > 160 && b > 180 {
                    cyan += 1;
                }
            }
        }
        (skin, cyan)
    }

    #[test]
    fn side_columns_stay_flat_outside_the_vertical_crop() {
        for speaker in ["ロボアンカ", "省エネ電球"] {
            let mut world = StageWorld::new();
            let mut buf = vec![0u8; FRAME_BYTES];
            let cue = SceneCue::infer(speaker, "室温センサーは18.2度なのだ。", AirState::Live, "");
            for frame in 0..90 {
                world.step_and_render(&mut buf, AirState::Live, frame, speaker, 0.5, &cue, None, OTHER_LINE_BRAIN);
            }
            assert!(
                (world.nukumi_x - NUKUMI_MARK_X).abs() < 0.1
                    && (world.robo_x - ROBO_MARK_X).abs() < 0.1,
                "speaker={speaker} actors left their marks"
            );
            let band_x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
            let band_x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
            for y in 150..700 {
                for x in (0..band_x0).chain(band_x1..WIDTH) {
                    if left_column_hud(x, y) {
                        continue;
                    }
                    let p = (y * WIDTH + x) * 3;
                    assert_eq!(
                        buf[p..p + 3],
                        SIDE_FILL,
                        "speaker={} side pixel at ({}, {}) not flat",
                        speaker,
                        x,
                        y
                    );
                }
            }
        }
    }

    /// Renders a subtitle card (speaker, line, optional program footnote) the way the air loop does.
    fn render_card_overlay(subtitle: &str) -> Option<SubtitleOverlay> {
        let out = std::env::temp_dir().join(format!("tsukkomi_card_{}.ppm", std::process::id()));
        let ok = std::process::Command::new("python3")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/render_sub_pgm.py"))
            .args(["ロボアンカ", subtitle, "LIVE"])
            .arg(&out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let bytes = if ok { std::fs::read(&out).ok() } else { None };
        let _ = std::fs::remove_file(&out);
        bytes.and_then(|b| SubtitleOverlay::from_pnm_bytes(&b))
    }

    /// Pixels of the tsukkomi footnote colour (orange 253,186,116) in the subtitle card.
    fn tsukkomi_ink(buf: &[u8]) -> usize {
        let x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        let x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
        let mut n = 0;
        for y in 526..678usize {
            for x in x0..x1 {
                let p = (y * WIDTH + x) * 3;
                if colors_near([buf[p], buf[p + 1], buf[p + 2]], [253, 186, 116], 40) {
                    n += 1;
                }
            }
        }
        n
    }

    fn render_with_card(card: Option<&SubtitleOverlay>, badge: Option<u8>) -> Vec<u8> {
        let mut world = StageWorld::new();
        let mut buf = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::default();
        for frame in 0..6 {
            world.step_and_render(&mut buf, AirState::Live, frame, "ロボアンカ", 0.5, &cue, card, OTHER_LINE_BRAIN);
        }
        // Same order as the air loop: stage, then the badge.
        if let Some(index) = badge {
            crate::interview_status::set_caption_for_test(index);
            crate::interview_status::draw(&mut buf);
            crate::interview_status::set_caption_for_test(0);
        }
        buf
    }

    #[test]
    fn tsukkomi_footnote_draws_when_triggered_and_no_badge_covers_it() {
        let note_card = render_card_overlay("待機電力は0.01Wぞ！\nLLMあるある、数値の捏造です");
        let plain_card = render_card_overlay("待機電力はひみつなのだ。");
        let (Some(note_card), Some(plain_card)) = (note_card, plain_card) else {
            eprintln!("skipped: render_sub_pgm.py has no CJK font here");
            return;
        };
        // Without the footnote the card carries no footnote ink.
        let quiet = render_with_card(Some(&plain_card), Some(2));
        assert_eq!(tsukkomi_ink(&quiet), 0, "orange ink without a trigger");

        // With the footnote: it is inside the card at the bottom of the centre column.
        let bare = render_with_card(Some(&note_card), None);
        let shown = tsukkomi_ink(&bare);
        assert!(shown > 300, "tsukkomi footnote did not draw: {shown} px");
        // Every footnote pixel lies in the card's footnote strip (not clipped by the frame bottom).
        let x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
        let x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
        let (mut ymin, mut ymax) = (usize::MAX, 0);
        for y in 526..678usize {
            for x in x0..x1 {
                let p = (y * WIDTH + x) * 3;
                if colors_near([bare[p], bare[p + 1], bare[p + 2]], [253, 186, 116], 40) {
                    ymin = ymin.min(y);
                    ymax = ymax.max(y);
                }
            }
        }
        assert!(ymin >= 640 && ymax <= 677, "footnote strip y {ymin}..{ymax}");

        // Drawing every interview badge afterwards (as the air loop does) must not touch it.
        for badge in 0..4u8 {
            let with_badge = render_with_card(Some(&note_card), Some(badge));
            assert_eq!(tsukkomi_ink(&with_badge), shown, "badge {badge} covers the footnote");
            for y in 526..678usize {
                for x in x0..x1 {
                    let p = (y * WIDTH + x) * 3;
                    assert_eq!(&with_badge[p..p + 3], &bare[p..p + 3], "badge {badge} changed the card at ({x},{y})");
                }
            }
        }
    }

    #[test]
    fn right_thinking_column_does_not_touch_rust_nukumi() {
        use crate::rust_nukumi::{BOX_X, BOX_Y};
        let (x0, x1, y0, y1) = THINK_COLS[0];
        assert!(x0 >= CROP_CENTRE_X + CROP_HALF_W, "right thinking enters the crop at x={x0}");
        assert!(x1 <= WIDTH as i32);
        assert!(y0 >= 36, "right thinking overlaps the clock: y0={y0}");
        assert!(
            y1 <= crate::nukumi_outfit::LABEL_Y,
            "right thinking overlaps the outfit caption: y1={y1} label_y={}",
            crate::nukumi_outfit::LABEL_Y
        );
        assert!(
            y1 <= BOX_Y,
            "right thinking ({y0}..{y1}) must end at or above Rust ぬくみ (y {BOX_Y})"
        );
        let nuc_x1 = BOX_X + 420;
        let overlaps = x0 < nuc_x1 && x1 > BOX_X && y0 < HEIGHT as i32 && y1 > BOX_Y;
        assert!(!overlaps, "right thinking intersects the ぬくみ box");

        // A solid overlay must still leave her box untouched: the blit clips to THINK_COLS.
        let mut ppm = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
        ppm.extend(std::iter::repeat(200u8).take(WIDTH * HEIGHT * 3));
        set_thinking_overlay(Some(&ppm));
        let mut buf = vec![7u8; FRAME_BYTES];
        draw_thinking_columns(&mut buf);
        set_thinking_overlay(None);
        for y in BOX_Y as usize..HEIGHT {
            for x in BOX_X as usize..(BOX_X + 420).min(WIDTH as i32) as usize {
                let p = (y * WIDTH + x) * 3;
                assert_eq!(
                    &buf[p..p + 3],
                    &[7, 7, 7],
                    "thinking ink at ({x},{y}) in the ぬくみ box"
                );
            }
        }
        // The gap above her head should have received the overlay.
        let mid_y = ((y0 + y1) / 2) as usize;
        let mid_x = ((x0 + x1) / 2) as usize;
        let p = (mid_y * WIDTH + mid_x) * 3;
        assert_ne!(&buf[p..p + 3], &[7, 7, 7], "right thinking strip was empty");
    }

    fn manzai_state(now: std::time::Instant) -> CbManzai {
        CbManzai {
            last: Some(now),
            robo: CbPerformer { name: "PC".into(), model: "Qwen4-35B-A3B UD-Q4_K_XL".into(), spec: "32GB RAM Gefo4060".into() },
            maru3: CbPerformer::default(),
            mc: CbPerformer::default(),
        }
    }

    #[test]
    fn manzai_lineup_names_both_comedians_with_model_and_machine_and_the_mc_as_script() {
        let now = std::time::Instant::now();
        let st = manzai_state(now);
        let rows = manzai_rows_from(&st, "PC", now, None).unwrap();
        assert_eq!(rows.len(), 3);
        // P 12/6 9:40: the bar says what each one is doing (the models moved to the character captions).
        assert_eq!(
            (rows[0].name.as_str(), rows[0].line1.as_str(), rows[0].line2.as_str(), rows[0].on),
            ("PC", CB_DOING_TALK, "", true)
        );
        assert_eq!(
            (rows[1].name.as_str(), rows[1].line1.as_str(), rows[1].line2.as_str(), rows[1].on),
            ("Mac", CB_DOING_TALK, "", false)
        );
        assert_eq!((rows[2].name.as_str(), rows[2].line1.as_str(), rows[2].line2.as_str()), ("司会", CB_MC_DOING, ""));
        assert!(!rows.iter().any(|r| r.line1.contains("Qwen")));
        let coop = manzai_rows_from(&st, "PC", now, Some(("Writing new code", "Waiting for Mac"))).unwrap();
        assert_eq!((coop[0].line1.as_str(), coop[1].line1.as_str()), ("Waiting for Mac", "Writing new code"));
        // Highlight follows whoever speaks, including the MC.
        let mc = manzai_rows_from(&st, crate::roles::MC_NAME, now, None).unwrap();
        assert_eq!(mc.iter().map(|r| r.on).collect::<Vec<_>>(), [false, false, true]);
        // Between lines nobody is highlighted but the block stays.
        let idle = manzai_rows_from(&st, "", now, None).unwrap();
        assert!(idle.iter().all(|r| !r.on));
        // 60 s without a manzai line: plain lineup again.
        assert!(manzai_rows_from(&st, "", now + CB_MANZAI_HOLD, None).is_none());
        assert!(manzai_rows_from(&CbManzai::default(), "", now, None).is_none());
    }

    #[test]
    fn manzai_lineup_block_stays_in_the_left_column_clear_of_the_thinking_text() {
        let now = std::time::Instant::now();
        let rows = manzai_rows_from(&manzai_state(now), "Mac", now, None).unwrap();
        let mut buf = vec![0u8; FRAME_BYTES];
        draw_cb_rows(&mut buf, &rows);
        let (mut max_y, mut max_x, mut ink) = (-1i32, -1i32, 0u32);
        for y in 0..HEIGHT as i32 {
            for x in 0..WIDTH as i32 {
                let i = (y as usize * WIDTH + x as usize) * 3;
                if buf[i..i + 3] != [0, 0, 0] {
                    ink += 1;
                    max_y = max_y.max(y);
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(ink > 40, "manzai C.B. bar is drawn, ink={ink}");
        assert!(max_y < CB_LINEUP_Y + CB_LINEUP_H, "block ink bottom {max_y}");
        assert!(max_y >= CB_LINEUP_Y, "block ink starts above the bar, y={max_y}");
        assert!(max_x < CB_LINEUP_X + CB_LINEUP_W, "block must stay inside the crop bar, x={max_x}");
        assert!(CB_LINEUP_X >= CROP_CENTRE_X - CROP_HALF_W);
        assert!(CB_LINEUP_X + CB_LINEUP_W <= CROP_CENTRE_X + CROP_HALF_W);
        assert!(CB_LINEUP_Y + CB_LINEUP_H <= 526, "bar must stay above the subtitle card");
    }

    #[test]
    fn left_status_widgets_are_off_unless_restored() {
        assert!(!left_status_on(), "LLM IDLE panel and interview badge are retired by default");
        let mut world = StageWorld::new();
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, AirState::Live, 10, "", 0.0, &SceneCue::default(), None, "");
        for y in LLM_PANEL_Y..LLM_PANEL_Y + LLM_PANEL_H {
            for x in LLM_PANEL_X..LLM_PANEL_X + LLM_PANEL_W {
                let i = (y as usize * WIDTH + x as usize) * 3;
                assert_eq!(buf[i..i + 3], SIDE_FILL, "({x},{y}) should be empty without the LLM panel");
            }
        }
    }

    /// Full frame in manzai mode as PPM when `MANZAI_PREVIEW_DIR` is set (offline preview only).
    #[test]
    #[ignore]
    fn dump_manzai_cb_preview() {
        let Ok(dir) = std::env::var("MANZAI_PREVIEW_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::Instant::now();
        cb_manzai_note("mc", "司会", "", "", now);
        cb_manzai_note("robo", "PC", "", "", now);
        cb_manzai_note("maru3", "Mac", "", "", now);
        for (name, spk) in [("cb_pc_line", "PC"), ("cb_mac_line", "Mac"), ("cb_mc_line", crate::roles::MC_NAME)] {
            let mut world = StageWorld::new();
            let mut buf = vec![0u8; FRAME_BYTES];
            world.step_and_render(&mut buf, AirState::Live, 12, spk, 0.5, &SceneCue::default(), None, "Qwen4-35B-A3B");
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    fn panda_frame(world: &mut StageWorld, f: u64, state: AirState) -> Vec<u8> {
        let mut buf = vec![0u8; FRAME_BYTES];
        world.step_and_render(&mut buf, state, f, "Mac", 0.0, &SceneCue::default(), None, OTHER_LINE_BRAIN);
        buf
    }

    #[test]
    fn panda_shows_between_the_two_for_two_and_a_half_seconds_then_goes() {
        // white fur pixels (neutral near-white) inside the viewfinder
        fn fur(buf: &[u8]) -> usize {
            let mut n = 0;
            for y in 0..470usize {
                for x in (CROP_CENTRE_X - CROP_HALF_W) as usize..(CROP_CENTRE_X + CROP_HALF_W) as usize {
                    let i = (y * WIDTH + x) * 3;
                    let (r, g, b) = (buf[i], buf[i + 1], buf[i + 2]);
                    if r.min(g).min(b) > 243 && r.max(g).max(b) - r.min(g).min(b) < 10 {
                        n += 1;
                    }
                }
            }
            n
        }
        let mut world = StageWorld::new();
        let before = fur(&panda_frame(&mut world, 20, AirState::Live));
        world.trigger_panda();
        let mut shown = 0;
        let mut peak = 0;
        let mut cam_mid = 0.0;
        let mut zoom_mid = 0.0;
        for f in 21..21 + crate::panda::PANDA_FRAMES as u64 {
            assert!(world.panda_visible());
            let b = panda_frame(&mut world, f, AirState::Live);
            peak = peak.max(fur(&b));
            if f == 21 + 45 {
                cam_mid = world.camera_x;
                zoom_mid = world.camera_zoom;
            }
            shown += 1;
        }
        assert_eq!(shown, crate::panda::PANDA_FRAMES);
        assert!(peak > before + 3_000, "before {before} peak {peak}");
        // the camera swung toward the centre mark (between the two) while the panda was up
        assert!((cam_mid - GUEST_MARK_X).abs() < 30.0, "camera {cam_mid}");
        // ...and the lens zoomed in on it (not just panned)
        assert!(zoom_mid > 1.5, "zoom {zoom_mid}");
        assert!(!world.panda_visible());
        let after = fur(&panda_frame(&mut world, 200, AirState::Live));
        assert!(after < before + 100, "before {before} after {after}");
    }

    #[test]
    fn korean_motif_shows_between_the_two_and_zooms_in() {
        // warm amber tiger fur pixels inside the viewfinder
        fn tiger_fur(buf: &[u8]) -> usize {
            let mut n = 0;
            for y in 0..470usize {
                for x in (CROP_CENTRE_X - CROP_HALF_W) as usize..(CROP_CENTRE_X + CROP_HALF_W) as usize {
                    let i = (y * WIDTH + x) * 3;
                    let (r, g, b) = (buf[i], buf[i + 1], buf[i + 2]);
                    if r > 220 && (130..175).contains(&g) && b < 70 {
                        n += 1;
                    }
                }
            }
            n
        }
        let mut world = StageWorld::new();
        let before = tiger_fur(&panda_frame(&mut world, 20, AirState::Live));
        world.trigger_motif(crate::panda::LangMotif::Korea);
        let mut peak = 0;
        let mut zoom_mid = 0.0;
        for f in 21..21 + crate::panda::PANDA_FRAMES as u64 {
            assert!(world.panda_visible());
            let b = panda_frame(&mut world, f, AirState::Live);
            peak = peak.max(tiger_fur(&b));
            if f == 21 + 45 {
                zoom_mid = world.camera_zoom;
            }
        }
        assert!(peak > before + 3_000, "before {before} peak {peak}");
        assert!(zoom_mid > 1.5, "zoom {zoom_mid}");
        assert!(!world.panda_visible());
    }

    #[test]
    fn panda_zoom_eases_in_on_the_panda_and_back_out_to_the_held_lens() {
        let mut world = StageWorld::new();
        for f in 0..10 {
            panda_frame(&mut world, f, AirState::Live);
        }
        assert!((world.camera_zoom - ZOOM_NEUTRAL).abs() < 0.001);
        world.trigger_panda();
        let mut last = world.camera_zoom;
        let mut peak = 0.0f32;
        for f in 10..10 + crate::panda::PANDA_FRAMES as u64 {
            panda_frame(&mut world, f, AirState::Live);
            assert!(world.camera_zoom >= last - 0.02 || f > 10 + 60, "monotone push-in at {f}");
            last = world.camera_zoom;
            peak = peak.max(world.camera_zoom);
        }
        assert!(peak > ZOOM_PANDA - 0.25, "peak {peak}");
        assert!(world.panda_focus > 0.5);
        // panda gone: zoom and focus ease back to neutral, smoothly
        let mut prev = world.camera_zoom;
        for f in 100..260 {
            panda_frame(&mut world, f, AirState::Live);
            assert!(world.camera_zoom <= prev + 1e-4);
            prev = world.camera_zoom;
        }
        assert!((world.camera_zoom - ZOOM_NEUTRAL).abs() < 0.01, "{}", world.camera_zoom);
        assert!(world.panda_focus < 0.01);
    }

    #[test]
    fn zoomed_panda_stays_inside_the_viewfinder_above_the_subtitle_card() {
        let mut world = StageWorld::new();
        world.trigger_panda();
        let mut buf = vec![0u8; FRAME_BYTES];
        for f in 0..40u64 {
            world.step_and_render(&mut buf, AirState::Live, f, "Mac", 0.0, &SceneCue::default(), None, OTHER_LINE_BRAIN);
        }
        // map the panda's un-zoomed box through the lens and check it fits (feet above the card at y=526)
        let (x0, y0, x1, y1) = crate::panda::bounds(GUEST_MARK_X as i32, 468, 0.82);
        let f = world.panda_focus;
        let ax = CROP_CENTRE_X as f32 + (world.panda_anchor.0 - CROP_CENTRE_X as f32) * f;
        let ay = FACING_Y + (world.panda_anchor.1 - FACING_Y) * f;
        let z = world.camera_zoom;
        let (sx0, sx1) = (ax + (x0 as f32 - ax) * z, ax + (x1 as f32 - ax) * z);
        let (sy0, sy1) = (ay + (y0 as f32 - ay) * z, ay + (y1 as f32 - ay) * z);
        assert!(sx0 >= (CROP_CENTRE_X - CROP_HALF_W) as f32 - 4.0 && sx1 <= (CROP_CENTRE_X + CROP_HALF_W) as f32 + 4.0, "x {sx0}..{sx1}");
        assert!(sy0 >= 0.0 && sy1 <= 540.0, "y {sy0}..{sy1}");
    }

    #[test]
    fn nice_boat_clears_the_panda() {
        let mut world = StageWorld::new();
        world.trigger_panda();
        panda_frame(&mut world, 1, AirState::Live);
        assert!(world.panda_visible());
        panda_frame(&mut world, 2, AirState::NiceBoat);
        assert!(!world.panda_visible());
    }

    /// Manzai frame with and without the panda as PPM when `MANZAI_PREVIEW_DIR` is set.
    #[test]
    #[ignore]
    fn dump_panda_preview() {
        let Ok(dir) = std::env::var("MANZAI_PREVIEW_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::Instant::now();
        cb_manzai_note("robo", "PC", "", "", now);
        cb_manzai_note("maru3", "Mac", "", "", now);
        for (name, motif) in [
            ("panda_on", Some(crate::panda::LangMotif::China)),
            ("korea_on", Some(crate::panda::LangMotif::Korea)),
            ("america_on", Some(crate::panda::LangMotif::America)),
            ("russia_on", Some(crate::panda::LangMotif::Russia)),
            ("panda_off", None),
        ] {
            let mut world = StageWorld::new();
            let mut buf = vec![0u8; FRAME_BYTES];
            for f in 0..60u64 {
                if let Some(m) = motif {
                    if f == 20 {
                        world.trigger_motif(m);
                    }
                }
                buf.fill(0);
                world.step_and_render(&mut buf, AirState::Live, f, "Mac", 0.5, &SceneCue::default(), None, "Qwen4-35B-A3B");
            }
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn llm_panel_keeps_last_sixteen_calls_and_counts_ok() {
        let mut p = LlmPanelState::default();
        p.record_start();
        assert_eq!(p.phase, LlmPhase::Calling);
        for i in 0..20u32 {
            p.record_finish(i % 4 != 0, 1000 + i);
        }
        assert_eq!(p.history.len(), LLM_PANEL_HISTORY);
        assert_eq!(p.phase, LlmPhase::Ok);
        assert_eq!(p.last_ms, 1019);
        assert_eq!(p.ok_count(), 12);
    }

    #[test]
    fn llm_panel_draws_without_touching_other_pixels_outside_box() {
        let mut buf = vec![0u8; FRAME_BYTES];
        let mut p = LlmPanelState::default();
        p.record_finish(true, 2400);
        draw_llm_panel(&mut buf, &p, 0);
        let (x0, y0, x1, y1) = (
            LLM_PANEL_X as usize,
            LLM_PANEL_Y as usize,
            (LLM_PANEL_X + LLM_PANEL_W) as usize,
            (LLM_PANEL_Y + LLM_PANEL_H) as usize,
        );
        let outside = (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
            .filter(|&(x, y)| !(x0..x1).contains(&x) || !(y0..y1).contains(&y))
            .all(|(x, y)| buf[(y * WIDTH + x) * 3..(y * WIDTH + x) * 3 + 3] == [0, 0, 0]);
        assert!(x1 < 437, "LLM panel must stay left of the vertical crop");
        assert!(y1 <= 570, "LLM panel must stay above the M1 meter");
        assert!(outside);
    }

    #[test]
    fn stage_world_animates_motion_spawns_guest_and_switches_themes() {
        let mut world = StageWorld::new();
        let mut buf_a = vec![0u8; FRAME_BYTES];
        let mut buf_b = vec![0u8; FRAME_BYTES];

        let cue_data = SceneCue::infer(
            "ロボアンカ",
            "室温センサーは18.2度で電力は0.01Wなのだ。",
            AirState::Live,
            "",
        );
        assert_eq!(cue_data.mood, ActingMood::ColdData);
        assert_eq!(cue_data.theme, StageTheme::Cyber);
        assert_eq!(cue_data.data_tag, "18.2C");

        world.step_and_render(&mut buf_a, AirState::Live, 0, "ぬくみ", 0.5, &cue_data, None, OTHER_LINE_BRAIN);
        // Summon デ量-designed guest 省エネ電球 with custom DiamondSpirit gene + Swap blocking!
        let plan = StagePlan {
            exp_id: "exp_test".into(),
            stance: "break".into(),
            theme: "breeze".into(),
            mood: "hype".into(),
            prop: "watt".into(),
            blocking: "swap".into(),
            accent_line: 3,
            accent_blocking: "close".into(),
            guest_name: "省エネ電球".into(),
            gene: "spirit-cyan-pins".into(),
        };
        let cue_guest = SceneCue::infer_with_plan_at_line(
            "省エネ電球",
            "おでんの出汁も省エネ保温やで！",
            AirState::Live,
            &plan,
            1,
        );
        assert_eq!(cue_guest.theme, StageTheme::Breeze);
        assert_eq!(cue_guest.blocking, StageBlocking::Swap);
        let cue_line3 = SceneCue::infer_with_plan_at_line(
            "ぬくみ",
            "ここが勝負の3言目や！",
            AirState::Live,
            &plan,
            3,
        );
        assert_eq!(cue_line3.blocking, StageBlocking::Close);
        assert_eq!(cue_guest.gene_spec, "spirit-cyan-pins");
        assert_eq!(cue_guest.prop, PropKind::Oden);

        let gene = ActorGene::from_name_and_spec("省エネ電球", &cue_guest.gene_spec);
        assert_eq!(gene.body_shape, 3);
        assert_eq!(gene.crest, 2);

        let mut peak_motion = 0.0f32;
        for f in 1..=14 {
            world.step_and_render(
                &mut buf_b,
                AirState::Live,
                f,
                "省エネ電球",
                0.7,
                &cue_guest,
                None,
                OTHER_LINE_BRAIN,
            );
            peak_motion = peak_motion.max(world.last_motion_pct);
        }
        assert!(world.guest_presence > 0.8, "guest must slide onto stage");
        assert!(
            (world.nukumi_x - NUKUMI_MARK_X).abs() < 0.1
                && (world.robo_x - ROBO_MARK_X).abs() < 0.1,
            "actors stay on their marks while the camera moves"
        );
        assert!(
            (world.camera_x - GUEST_MARK_X).abs() < 40.0,
            "camera pans onto the guest, camera_x={}",
            world.camera_x
        );
        assert!(
            peak_motion > 0.5,
            "living stage must produce measurable pixel motion"
        );
        assert_ne!(buf_a, buf_b);
    }

    /// Renders `frames` frames of one line (`speaker`) with an あ mouth timeline running.
    fn render_line(speaker: &str, lip: bool, frames: u64) -> (Vec<u8>, StageWorld) {
        use crate::kuda::MouthSpan;
        let mut world = StageWorld::new();
        world.enable_rust_nukumi();
        assert!(world.rust_nukumi_enabled());
        let spans = vec![MouthSpan { start_ms: 0, end_ms: 5_000, shape: "a", depth: 1.0 }];
        let mut buf = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::default();
        for f in 0..frames {
            world.set_lip(if lip { Some((Arc::new(spans.clone()), (f * 33) as u32)) } else { None });
            let level = if lip { 0.7 } else { 0.0 };
            world.step_and_render(&mut buf, AirState::Live, f, speaker, level, &cue, None, OTHER_LINE_BRAIN);
        }
        (buf, world)
    }

    /// Pixels that differ inside a rectangle.
    fn diff_in(a: &[u8], b: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y as usize) * WIDTH + x as usize) * 3;
                if a[i..i + 3] != b[i..i + 3] {
                    n += 1;
                }
            }
        }
        n
    }

    const RUST_FACE: (i32, i32, i32, i32) = (
        crate::rust_nukumi::BOX_X,
        crate::rust_nukumi::BOX_Y,
        crate::rust_nukumi::BOX_X + 420,
        crate::rust_nukumi::BOX_Y + 300,
    );

    #[test]
    fn mc_line_moves_only_the_rust_nukumi_mouth_and_maru3_line_leaves_it_shut() {
        let (x0, y0, x1, y1) = RUST_FACE;
        let (idle, _) = render_line("", false, 12);
        let (mc, mc_world) = render_line(crate::roles::MC_NAME, true, 12);
        let (maru3, _) = render_line("ぬくみ", true, 12);
        let (robo, _) = render_line("ロボアンカ", true, 12);
        assert!(
            diff_in(&idle, &mc, x0, y0, x1, y1) > 100,
            "司会 opens the Rust ぬくみ mouth"
        );
        assert_eq!(diff_in(&idle, &maru3, x0, y0, x1, y1), 0, "丸三つ line leaves her mouth shut");
        assert_eq!(diff_in(&idle, &robo, x0, y0, x1, y1), 0, "ロボ line leaves her mouth shut");
        // The MC is not a guest: nobody slides in on her lines.
        assert!(mc_world.guest_presence < 0.05, "司会 must not summon the guest actor");
        assert!(mc_world.guest_name.is_empty());
        // The MC holds the camera where it was (on ぬくみ's mark at start).
        assert!((mc_world.camera_x - CROP_CENTRE_X as f32).abs() < 1.0);
    }

    #[test]
    fn maru3_line_moves_the_centre_mouth_and_mc_line_does_not() {
        let (idle, _) = render_line("", false, 12);
        let (maru3, _) = render_line("ぬくみ", true, 12);
        let (mc, _) = render_line(crate::roles::MC_NAME, true, 12);
        // The MC holds the camera, so compare her talking line against her silent line.
        let (mc_quiet, _) = render_line(crate::roles::MC_NAME, false, 12);
        // Centre band around ぬくみ's face (camera stays on her mark in these renders).
        let (cx0, cy0, cx1, cy1) = (CROP_CENTRE_X - CROP_HALF_W, 200, CROP_CENTRE_X + CROP_HALF_W, 470);
        assert!(diff_in(&idle, &maru3, cx0, cy0, cx1, cy1) > 20, "丸三つ mouth opens on her line");
        assert_eq!(diff_in(&mc_quiet, &mc, cx0, cy0, cx1, cy1), 0, "centre stage is still on a 司会 line");
    }

    /// Writes the preview frames as PPM when `MANZAI_PREVIEW_DIR` is set (offline preview only).
    #[test]
    #[ignore]
    fn dump_mouth_split_preview() {
        let Ok(dir) = std::env::var("MANZAI_PREVIEW_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, spk, lip) in [
            ("mc_line", crate::roles::MC_NAME, true),
            ("maru3_line", "ぬくみ", true),
            ("robo_line", "ロボアンカ", true),
            ("idle", "", false),
        ] {
            let (buf, _) = render_line(spk, lip, 12);
            let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
            out.extend_from_slice(&buf);
            std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
        }
    }

    #[test]
    fn mouth_split_off_brings_back_the_single_nukumi_mouth() {
        use crate::kuda::MouthSpan;
        let (x0, y0, x1, y1) = RUST_FACE;
        let spans = vec![MouthSpan { start_ms: 0, end_ms: 5_000, shape: "a", depth: 1.0 }];
        let render = |speaker: &str, lip: bool| {
            let mut world = StageWorld::new();
            world.enable_rust_nukumi();
            world.mouth_split = false;
            let mut buf = vec![0u8; FRAME_BYTES];
            // Start at frame 1: frame 0 re-reads the env/off file.
            for f in 1..13u64 {
                world.set_lip(if lip { Some((Arc::new(spans.clone()), (f * 33) as u32)) } else { None });
                let level = if lip { 0.7 } else { 0.0 };
                world.step_and_render(&mut buf, AirState::Live, f, speaker, level, &SceneCue::default(), None, OTHER_LINE_BRAIN);
            }
            buf
        };
        let idle = render("", false);
        let maru3 = render("ぬくみ", true);
        assert!(diff_in(&idle, &maru3, x0, y0, x1, y1) > 100, "legacy: ぬくみ line moves the Rust ぬくみ too");
    }
}

#[cfg(test)]
mod frame_cost_t24 {
    use super::*;
    /// Full stage frame (`step_and_render`) cost, Rust ぬくみ on, speaker from `STAGE_COST_SPEAKER`.
    #[test]
    #[ignore]
    fn stage_frame_cost() {
        use crate::kuda::MouthSpan;
        let spk = std::env::var("STAGE_COST_SPEAKER").unwrap_or_else(|_| "ぬくみ".into());
        let mut world = StageWorld::new();
        world.enable_rust_nukumi();
        let spans = vec![MouthSpan { start_ms: 0, end_ms: 60_000, shape: "a", depth: 1.0 }];
        let mut buf = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::default();
        let n = 300u64;
        let mut total = std::time::Duration::ZERO;
        for f in 0..n {
            world.set_lip(Some((Arc::new(spans.clone()), (f * 33) as u32)));
            let t0 = std::time::Instant::now();
            world.step_and_render(&mut buf, AirState::Live, f, &spk, 0.6, &cue, None, OTHER_LINE_BRAIN);
            total += t0.elapsed();
        }
        println!("STAGE_FRAME_MS {spk} {:.3}", total.as_secs_f64() * 1000.0 / n as f64);
    }
    #[test]
    fn blood_topic_persists_above_live_flash_captions() {
        use crate::nukumi_outfit::{draw_ui_text_cjk, text_width_cjk, GLYPH_CELL};
        let start = std::time::Instant::now();
        let c = crate::selfportrait::CoopNow {
            topic_started: start, at: start, mac: "", pc: "", coder: String::new(),
            topic_ja: "赤馬紅羊劫".into(), topic_en: "Carmine Steed and Crimson Sheep Calamity".into(),
        };
        let mut expected = vec![0; FRAME_BYTES];
        let x = crate::layout::CENTRE_X0;
        assert!(COOP_TOPIC_Y + COOP_TOPIC_H <= EN_FLASH_Y);
        fill_rect(&mut expected, x, COOP_TOPIC_Y, crate::layout::CENTRE_W, COOP_TOPIC_H, [12, 16, 28], 230);
        assert!(c.topic_ja.chars().all(|ch| text_width_cjk(&ch.to_string()) > 0));
        for (i, row) in ["お題：赤馬紅羊劫 / Carmine Steed", "and Crimson Sheep Calamity"].iter().enumerate() {
            assert!(text_width_cjk(row) <= crate::layout::CENTRE_W - 16);
            draw_ui_text_cjk(&mut expected, WIDTH as i32, HEIGHT as i32, x + 8,
                COOP_TOPIC_Y + 1 + (i * GLYPH_CELL) as i32, row, [237, 248, 255], None);
        }
        let card = SubtitleOverlay { width: 396, height: 92, rgb: vec![120; 396 * 92 * 3] };
        draw_en_flash(&mut expected, &card);
        for ms in [0, 749, 750, 2149, 2150, 4000, 15_000, 600_000] {
            let mut frame = vec![0; FRAME_BYTES];
            draw_topic_plate(&mut frame, &c, true, start + std::time::Duration::from_millis(ms));
            draw_en_flash(&mut frame, &card);
            assert!(frame == expected, "incomplete bilingual heading at {ms}ms");
        }
    }

    #[test]
    fn english_flash_plate_sits_top_centre_and_stays_off_everything_else() {
        let card = SubtitleOverlay { width: 396, height: 92, rgb: vec![0; 396 * 92 * 3] };
        let mut buf = vec![0u8; WIDTH * HEIGHT * 3];
        draw_en_flash(&mut buf, &card);
        let at = |x: i32, y: i32| buf[((y as usize) * WIDTH + x as usize) * 3 + 1];
        assert!(at(CROP_CENTRE_X, EN_FLASH_Y + 46) > 0, "plate centre is drawn");
        assert_eq!(at(CROP_CENTRE_X - 198, EN_FLASH_Y), 0, "corner is rounded off");
        assert_eq!(at(CROP_CENTRE_X, EN_FLASH_Y - 1), 0, "nothing above the plate");
        assert_eq!(at(CROP_CENTRE_X, EN_FLASH_Y + 92), 0, "nothing below the plate");
        assert_eq!(at(CROP_CENTRE_X - 200, EN_FLASH_Y + 46), 0, "nothing left of the plate");
        // a lit word pixel is blended over the plate
        let mut lit = card.clone();
        let s = (46 * 396 + 198) * 3;
        lit.rgb[s..s + 3].copy_from_slice(&[255, 230, 128]);
        let mut buf2 = vec![0u8; WIDTH * HEIGHT * 3];
        draw_en_flash(&mut buf2, &lit);
        let i = ((EN_FLASH_Y as usize + 46) * WIDTH + CROP_CENTRE_X as usize) * 3;
        assert!(buf2[i] > buf[i] + 100);
    }
}

#[cfg(test)]
mod char_tok_s_tests {
    use super::*;

    #[test]
    fn tok_s_note_picks_the_side_by_machine_then_role_and_ignores_junk() {
        *CHAR_TOK_S.lock().unwrap() = [0.0; 3];
        char_tok_s_note("mc", "", 50.0);
        char_tok_s_note("robo", "PC", 0.0);
        char_tok_s_note("robo", "PC", f64::NAN);
        assert_eq!(*CHAR_TOK_S.lock().unwrap(), [0.0, 0.0, 50.0]);
        char_tok_s_note("maru3", "Mac", 38.4);
        char_tok_s_note("robo", "Mac", 41.0); // Mac standing in for PC: still Mac's speed
        char_tok_s_note("robo", "", 16.2);
        assert_eq!(*CHAR_TOK_S.lock().unwrap(), [41.0, 16.2, 50.0]);
        assert_eq!(char_tok_s_text(0.0), None);
        assert_eq!(char_tok_s_text(38.4).as_deref(), Some("38.4 tok/s"));
        *CHAR_TOK_S.lock().unwrap() = [0.0; 3];
    }
}

#[cfg(test)]
mod layout_p1206_tests {
    use super::*;

    #[test]
    fn english_topic_breaks_between_words_at_heading_size() {
        let width = crate::layout::CENTRE_W - 16;
        let rows = english_topic_rows("Theme: Carmine Steed and Crimson Sheep Calamity", width);
        assert_eq!(rows, ["Theme: Carmine Steed and", "Crimson Sheep Calamity"]);
        assert!(rows.iter().all(|r| crate::nukumi_outfit::text_width_cjk(r) <= width));
        assert!(english_topic_rows("", width).is_empty());
    }

    #[test]
    fn coop_topic_wrap_preserves_all_published_lengths() {
        let width = crate::layout::CENTRE_W - 16;
        for n in 1..=120 {
            // At maximum length neither side of the bilingual plate may be discarded.
            let title = format!("お題：{} / {}", "雨".repeat(n), "W".repeat(n));
            let both = wrap_words(&title, width, usize::MAX, crate::nukumi_outfit::text_width_cjk);
            assert_eq!(both.concat().replace(' ', ""), title.replace(' ', ""));
            assert!(both.iter().all(|row| crate::nukumi_outfit::text_width_cjk(row) <= width));
            for (prefix, ch) in [("Theme: ", "W"), ("お題：", "雨"), ("お題：", "カ"), ("Theme: ", "3")] {
                let text = format!("{prefix}{}", ch.repeat(n));
                let rows = crate::nukumi_outfit::wrap_ui_text(&text, width, TOPIC_ROWS);
                assert_eq!(rows.concat(), text);
                if text.is_ascii() {
                    let words = english_topic_rows(&text, width);
                    assert!(words.len() <= TOPIC_ROWS);
                    assert!(words.iter().all(|r| crate::nukumi_outfit::text_width_cjk(r) <= width));
                    assert_eq!(words.concat().strip_prefix("Theme:").unwrap().trim_start(), ch.repeat(n));
                }
                assert!(rows.iter().all(|s| crate::nukumi_outfit::text_width_cjk(s) <= width));
            }
        }
    }

    #[test]
    fn full_model_names_and_the_topic_plate_fit_their_columns() {
        for m in [CB_PC_MODEL, CB_MAC_MODEL] {
            let w = crate::nukumi_outfit::text_width_cjk(m);
            assert!(w > 0 && w <= crate::layout::CENTRE_W - 4, "{m}: {w}px");
        }
        let c = crate::selfportrait::CoopNow {
            topic_started: std::time::Instant::now(),
            topic_ja: "雨の路地裏灯り".into(),
            topic_en: "Rainy Cobblestone Alley".into(),
            mac: "Writing new code",
            pc: "Waiting for Mac",
            coder: "maru3".into(),
            at: std::time::Instant::now(),
        };
        let (ja, en) = coop_topic_lines(&c);
        assert_eq!((ja.as_str(), en.as_str()), ("お題：雨の路地裏灯り", "Theme: Rainy Cobblestone Alley"));
        // The Japanese line fits at full size; a long English title is shrunk by draw_ui_text_fit, never cut off the column.
        assert!(crate::nukumi_outfit::text_width_cjk(&ja) <= crate::layout::CENTRE_W - 16, "{ja}");
        let mut buf = vec![0u8; FRAME_BYTES];
        let x0 = crate::layout::CENTRE_X0 + 8;
        let drawn = crate::nukumi_outfit::draw_ui_text_fit(&mut buf, WIDTH as i32, HEIGHT as i32, x0, 28, &en, [255, 255, 255], crate::layout::CENTRE_W - 16);
        assert!(drawn > 0 && drawn <= crate::layout::CENTRE_W - 16, "{en}: {drawn}");
        let fixed = crate::selfportrait::CoopNow {
            topic_ja: "アスターテ会戦".into(), topic_en: String::new(), ..c.clone()
        };
        let (title, second) = coop_topic_lines(&fixed);
        assert_eq!(title, "お題：アスターテ会戦");
        assert!(second.is_empty());
        assert!(title.chars().all(|ch| crate::nukumi_outfit::text_width_cjk(&ch.to_string()) > 0));
        assert_eq!(crate::nukumi_outfit::draw_ui_text_wrap(
            &mut buf, WIDTH as i32, HEIGHT as i32, x0, COOP_TOPIC_Y + 2, &title,
            [237, 242, 247], crate::layout::CENTRE_W - 16, 22, 4,
        ), 1);
        let wait = crate::selfportrait::CoopNow { topic_ja: "お題を決めとるところ".into(), topic_en: String::new(), ..c };
        assert_eq!(coop_topic_lines(&wait), ("お題を決めとるところ".to_string(), COOP_TOPIC_WAIT_EN.to_string()));
        // The stacked caption (model, spec, tok/s) ends above the M1 meter.
        assert!(TOK_S_LABEL_Y + crate::nukumi_outfit::GLYPH_CELL as i32 <= crate::m1_meter::METER_Y);
        // The HUD sits under the clock row, inside the right column.
        assert!(HUD_RIGHT_Y >= crate::m1_meter::CLOCK_Y + crate::m1_meter::CLOCK_H);
        // On-screen English passes the fuse.
        for t in [CB_DOING_TALK, CB_MC_DOING, COOP_TOPIC_WAIT_EN, CB_PC_MODEL, CB_MAC_MODEL, "Writing new code", "Fixing NG lines",
                  "Reading the code", "Proposing a goal", "Editing the goal", "Waiting for Mac", "Waiting for PC", "Finished"] {
            assert!(matches!(crate::fuse::check_english(t), crate::fuse::Verdict::Allow), "{t}");
        }
    }

    #[test]
    fn register_bubble_wraps_64_chars_cleanly_within_box() {
        let phrase = "Even after I'm gone, don't stop questioning. Yes we can do this!";
        assert_eq!(phrase.len(), 64);
        let max_w = 190;
        let rows = wrap_words(phrase, max_w, 5, crate::nukumi_outfit::text_width);
        assert!(rows.len() <= 5, "expected <= 5 rows, got {}: {:?}", rows.len(), rows);
        assert_eq!(rows.join(" "), phrase, "no words should be dropped or split mid-word");
        for row in &rows {
            let w = crate::nukumi_outfit::text_width(row);
            assert!(w <= max_w, "row {row:?} width {w} > {max_w}");
        }
        assert!(crate::nukumi_outfit::text_width("W_REGISTER") <= max_w);
        assert!(crate::nukumi_outfit::text_width("R_REGISTER") <= max_w);
    }

    #[test]
    fn telemetry_bar_formats_parses_and_fits_right_column_top() {
        assert_eq!(format_token_count(0), "0");
        assert_eq!(format_token_count(842), "842");
        assert_eq!(format_token_count(18_240), "18.2k");
        assert_eq!(format_token_count(182_600), "183k");
        assert_eq!(format_token_count(1_240_000), "1.24M");

        assert_eq!(parse_token_totals_json(r#"{"mac":18240,"pc":9410,"updated_at_ms":1}"#), (18_240, 9_410));
        let (ts, mac, pc, m1, total) = parse_power_watts_json(
            r#"{"ts":1700000000.5,"mac_w":18.4,"pc_w":124.2,"m1_w":9.1,"total_w":151.7}"#,
        );
        assert_eq!(ts, Some(1700000000.5));
        assert_eq!((mac, pc, m1, total), (Some(18.4), Some(124.2), Some(9.1), Some(151.7)));

        let empty = TelemetrySnapshot::default();
        assert_eq!(telemetry_bar_lines(&empty), (None, None));

        let full = TelemetrySnapshot {
            mac_tokens: 18_240,
            pc_tokens: 9_410,
            mac_w: Some(18.4),
            pc_w: Some(124.2),
            m1_w: Some(9.1),
            total_w: Some(151.7),
        };
        let (tok, pwr) = telemetry_bar_lines(&full);
        assert_eq!(tok.as_deref(), Some("Mac 18.2k  TOK  PC 9.4k"));
        assert_eq!(pwr.as_deref(), Some("Mac 18W  PWR  PC 124W"));
        let (tok_r, pwr_r) = telemetry_bar_rows(&full);
        assert_eq!(tok_r, Some(("Mac 18.2k".to_string(), "TOK", "PC 9.4k".to_string())));
        assert_eq!(pwr_r, Some(("Mac 18W".to_string(), "PWR", "PC 124W".to_string())));

        let max_w = crate::layout::STUDIO_X1 - crate::layout::STUDIO_X0 - 16;
        assert!(crate::nukumi_outfit::text_width(tok.as_deref().unwrap()) <= max_w);
        assert!(crate::nukumi_outfit::text_width(pwr.as_deref().unwrap()) <= max_w);
        assert!(TELEMETRY_BAR_Y >= crate::m1_meter::CLOCK_Y + crate::m1_meter::CLOCK_H);

        // Smoke-draw into a blank frame and verify pixels land inside the right-column top strip only.
        set_telemetry_for_test(Some(full));
        let mut buf = vec![0u8; FRAME_BYTES];
        draw_telemetry_bar(&mut buf, true);
        set_telemetry_for_test(None);
        let lit_inside = (TELEMETRY_BAR_Y..TELEMETRY_BAR_Y + 48).any(|y| {
            (crate::layout::STUDIO_X0..crate::layout::STUDIO_X1).any(|x| {
                let o = ((y as usize) * WIDTH + x as usize) * 3;
                buf[o] > 0 || buf[o + 1] > 0 || buf[o + 2] > 0
            })
        });
        assert!(lit_inside, "telemetry bar should paint inside top-right strip");
        let lit_in_clock = (0..crate::m1_meter::CLOCK_Y + crate::m1_meter::CLOCK_H).any(|y| {
            (crate::layout::STUDIO_X0..crate::layout::STUDIO_X1).any(|x| {
                let o = ((y as usize) * WIDTH + x as usize) * 3;
                buf[o] > 0 || buf[o + 1] > 0 || buf[o + 2] > 0
            })
        });
        assert!(!lit_in_clock, "telemetry bar must stay strictly below the JST clock row");
    }

    #[test]
    fn char_speed_line_uses_arrows_and_separates_perf_from_specs() {
        assert_eq!(char_speed_line(0.0, 0.0), None);
        assert_eq!(char_speed_line(38.4, 140.2).as_deref(), Some("→TTFT 140ms →38.4 tok/s"));
        assert_eq!(char_speed_line(121.4, 1240.0).as_deref(), Some("→TTFT 1.2s →121.4 tok/s"));
        assert_eq!(char_speed_line(0.0, 42.0).as_deref(), Some("→TTFT 42ms"));
        assert_eq!(char_speed_line(98.7, 0.0).as_deref(), Some("→98.7 tok/s"));

        let sample = char_speed_line(121.4, 950.0).unwrap();
        assert!(!sample.contains(" / "), "must not use slash delimiter next to tok/s: {sample}");
        let w = crate::nukumi_outfit::text_width_cjk(&sample);
        assert!(w > 0 && w <= crate::layout::CENTRE_W - 4, "{sample}: {w}px");

        // Static spec block (model + machine) stays tight, while live performance has extra breathing room and clears M1 meter.
        assert_eq!(SPEC_LABEL_Y - MODEL_LABEL_Y, 24);
        assert!(TOK_S_LABEL_Y - SPEC_LABEL_Y >= 32);
        assert!(TOK_S_LABEL_Y + crate::nukumi_outfit::GLYPH_CELL as i32 + 3 <= crate::m1_meter::METER_Y);
    }

    #[test]
    fn black_sheep_stays_in_pip_without_a_guest_or_exit_tail() {
        let mut buf = vec![0; FRAME_BYTES];
        let cue = SceneCue::default();
        for layout in [true, false] {
            let mut world = StageWorld::new();
            world.set_layout_on_for_test(layout);
            let draw = |w: &mut StageWorld, buf: &mut [u8], ix, who| {
                w.step_and_render(buf, AirState::Live, ix, who, 0.68, &cue, None, OTHER_LINE_BRAIN);
            };
            draw(&mut world, &mut buf, 1, "謎ゲスト");
            assert!(world.guest_presence > 0.0);
            assert_eq!(world.guest_hold_frames, 75);
            let camera = world.camera_x;
            for f in 2..5 {
                draw(&mut world, &mut buf, f, " 黒羊 ");
                assert_eq!(world.guest_presence, 0.0);
                assert_eq!(world.guest_hold_frames, 0);
                assert!(world.guest_name.is_empty() && world.guest_gene_spec.is_empty());
                assert_eq!(world.camera_x, camera);
            }
            draw(&mut world, &mut buf, 5, "Mac");
            assert_eq!(world.guest_presence, 0.0);
            draw(&mut world, &mut buf, 6, "バンマス");
            assert_eq!(world.guest_name, "バンマス");
            assert!(world.guest_presence > 0.0);
            draw(&mut world, &mut buf, 7, "黒羊");
            assert_eq!(world.guest_presence, 0.0);
            draw(&mut world, &mut buf, 8, "黒羊の友人");
            assert_eq!(world.guest_name, "黒羊の友人");
            assert_eq!(world.guest_hold_frames, 75);
        }
        assert_eq!(crate::roles::role_of("黒羊"), crate::roles::Role::Guest);
    }

    #[test]
    fn house_band_avatar_renders_on_stage_without_touching_mc() {
        let mut world = StageWorld::new();
        let mut buf_band = vec![0u8; FRAME_BYTES];
        let mut buf_gen = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::infer("バンマス", "♪ バダム、ツッ！", AirState::Live, "kotatsu");
        assert_eq!(cue.gene_spec, "rimshot");
        let spans = vec![MouthSpan {
            start_ms: 0,
            end_ms: 600,
            shape: "a",
            depth: 1.0,
        }];
        for f in 0..24u64 {
            world.set_lip(Some((std::sync::Arc::new(spans.clone()), (f * 33) as u32)));
            world.step_and_render(
                &mut buf_band,
                AirState::Live,
                f,
                "バンマス",
                0.75,
                &cue,
                None,
                crate::house_band::HOUSE_BAND_BRAIN,
            );
        }
        assert!(world.guest_presence > 0.8, "バンマス must slide onto center stage");

        let mut generic_world = StageWorld::new();
        let gen_cue = SceneCue::infer("謎ゲスト", "こんにちは", AirState::Live, "kotatsu");
        for f in 0..24u64 {
            generic_world.step_and_render(
                &mut buf_gen,
                AirState::Live,
                f,
                "謎ゲスト",
                0.75,
                &gen_cue,
                None,
                "guest",
            );
        }
        assert_ne!(buf_band, buf_gen, "バンマス must render dedicated bandmaster avatar, not generic guest");
    }

    #[test]
    fn studio_cue_sign_lights_up_on_band_cues_and_obeys_kill_switch() {
        assert!(studio_sign_env_value_allows(None));
        assert!(studio_sign_env_value_allows(Some("1")));
        assert!(!studio_sign_env_value_allows(Some("0")));
        assert!(!studio_sign_env_value_allows(Some("off")));

        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::Calm, false, false, 0.0, "", ""),
            StudioSignState::OnAirStandby,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "opener"),
            StudioSignState::CurtainUp,
        );
        assert!(StudioSignState::CurtainUp.is_festive());
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "kanedarai"),
            StudioSignState::Zukkoke,
        );
        assert_eq!(StudioSignState::Zukkoke.zabuton_count(), 1);
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "yose"),
            StudioSignState::Yoisho,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "jackpot"),
            StudioSignState::Jackpot,
        );
        assert_eq!(StudioSignState::Jackpot.zabuton_count(), 6);
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "outro"),
            StudioSignState::Showtime,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::Calm, false, false, 0.8, "バンマス", "outro"),
            StudioSignState::Applause,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::SleepySink, false, true, 0.9, "バンマス", "sad_trombone"),
            StudioSignState::SadOoh,
        );

        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "best_ten"),
            StudioSignState::BestTen,
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::BestTen, 42.3, 28.1, 0),
            "1ST MAC  42T/S",
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::BestTen, 28.1, 121.4, 0),
            "1ST PC  121T/S",
        );

        // Mechanical SplitFlapRow rolls left-to-right on label change and locks into target
        let mut row: SplitFlapRow<10> = SplitFlapRow::new();
        row.set_centered("ON AIR", 0);
        assert!(!row.slot_state(2, 0).1, "initial state starts settled");
        row.set_centered("BEST TEN!", 10);
        assert!(row.slot_state(1, 11).1, "changed slot clacks immediately after transition");
        assert_eq!(row.slot_state(0, 18), ('B', false, false), "left slot settles first");
        assert_eq!(row.slot_state(1, 18), ('E', false, false), "next slot then settles");
        assert!(row.slot_state(8, 18).1, "right slot is still clacking while left has settled");
        assert_eq!(row.slot_state(8, 40), ('!', false, false), "all slots lock into target");

        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "kusudama"),
            StudioSignState::Kusudama,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "harisen"),
            StudioSignState::Harisen,
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "bon_mawari"),
            StudioSignState::BonMawari,
        );

        let mut world_on = StageWorld::new();
        world_on.set_studio_sign_on_for_test(true);
        let mut world_off = StageWorld::new();
        world_off.set_studio_sign_on_for_test(false);
        let mut buf_on = vec![0u8; FRAME_BYTES];
        let mut buf_off = vec![0u8; FRAME_BYTES];
        let cue = SceneCue::infer("バンマス", "♪ パタパタパタッ、今週の第1位ィ！", AirState::Live, "kotatsu");
        assert_eq!(cue.gene_spec, "best_ten");
        for f in 0..12u64 {
            world_on.step_and_render(&mut buf_on, AirState::Live, f, "バンマス", 0.6, &cue, None, crate::house_band::HOUSE_BAND_BRAIN);
            world_off.step_and_render(&mut buf_off, AirState::Live, f, "バンマス", 0.6, &cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        }
        assert!(world_on.kusudama_frames > 0, "full 6-zabuton BestTen state must automatically pop open the Golden Kusudama!");
        assert!(StudioSignState::BestTen.has_dry_ice_smoke());
        assert!(StudioSignState::CurtainUp.has_dry_ice_smoke());
        assert!(StudioSignState::Kusudama.has_dry_ice_smoke());
        assert!(StudioSignState::Jackpot.has_dry_ice_smoke());
        assert!(!StudioSignState::OnAirStandby.has_dry_ice_smoke());
        assert!(!StudioSignState::SadOoh.has_dry_ice_smoke());
        assert!(!StudioSignState::BeepHazard.has_dry_ice_smoke());
        let mut floor_diff = 0usize;
        for y in 446..467usize {
            for x in (CROP_CENTRE_X - CROP_HALF_W + 4) as usize..(CROP_CENTRE_X + CROP_HALF_W - 4) as usize {
                let idx = (y * WIDTH + x) * 3;
                if buf_on[idx..idx + 3] != buf_off[idx..idx + 3] {
                    floor_diff += 1;
                }
            }
        }
        assert!(floor_diff > 100, "dry-ice floor smoke and spotlight pool must visibly illuminate the stage floor");
        let mut laser_diff = 0usize;
        for y in 60..140usize {
            for x in (CROP_CENTRE_X - CROP_HALF_W + 4) as usize..(CROP_CENTRE_X + CROP_HALF_W - 4) as usize {
                let idx = (y * WIDTH + x) * 3;
                if buf_on[idx..idx + 3] != buf_off[idx..idx + 3] {
                    laser_diff += 1;
                }
            }
        }
        assert!(laser_diff > 60, "sweeping concert laser beams must visibly illuminate the upper stage rig");
        // Verify all 7 autonomous pure-TV MAIN LIVE programs (incl. TALK & DRAMA) render visibly behind the endless opening act
        let mut prev_win = Vec::new();
        for s in 0..7u64 {
            let mut w_on = StageWorld::new();
            w_on.set_studio_sign_on_for_test(true);
            let mut w_off = StageWorld::new();
            w_off.set_studio_sign_on_for_test(false);
            let mut b_on = vec![0u8; FRAME_BYTES];
            let mut b_off = vec![0u8; FRAME_BYTES];
            let idle_cue = SceneCue::infer("Mac", "ほな前座の掴みいくでー", AirState::Live, "kotatsu");
            let f = s * 180 + 130;
            w_on.step_and_render(&mut b_on, AirState::Live, f, "Mac", 0.5, &idle_cue, None, "Gemma4");
            w_off.step_and_render(&mut b_off, AirState::Live, f, "Mac", 0.5, &idle_cue, None, "Gemma4");
            let mut win_diff = 0usize;
            let mut snap = Vec::new();
            for y in 152..248usize {
                for x in 540..740usize {
                    let idx = (y * WIDTH + x) * 3;
                    if b_on[idx..idx + 3] != b_off[idx..idx + 3] {
                        win_diff += 1;
                    }
                    snap.extend_from_slice(&b_on[idx..idx + 3]);
                }
            }
            assert!(win_diff > 500, "background MAIN LIVE program slot {s} must visibly render behind the duo");
            if !prev_win.is_empty() {
                assert_ne!(snap, prev_win, "background MAIN LIVE program slot {s} must differ from previous show");
            }
            prev_win = snap;
        }
        assert_ne!(buf_on, buf_off, "split-flap studio cue sign, Kusudama, dry-ice smoke & scoreboard must visibly light the set and turn off cleanly");
        // Verify Stage Breathing Form I (`舞台の呼吸・壱の型`): Drumroll plunges wings into blackout
        // with a warm center pinspot, then triggers `tame_release_frames` swell on payoff!
        let mut w_tame = StageWorld::new();
        w_tame.set_studio_sign_on_for_test(true);
        let mut b_tame = vec![0u8; FRAME_BYTES];
        let drum_cue = SceneCue::infer("バンマス", "♪ ダラララララララ、ジャン！", AirState::Live, "kotatsu");
        assert_eq!(drum_cue.gene_spec, "drumroll");
        for f in 0..8u64 {
            w_tame.step_and_render(&mut b_tame, AirState::Live, f, "バンマス", 0.6, &drum_cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        }
        assert!(w_tame.was_in_tame, "Drumroll must engage hushed pinspot tame state");
        let wing_px = ((300 * WIDTH + (CROP_CENTRE_X - CROP_HALF_W + 18) as usize) * 3) as usize;
        let spot_px = ((300 * WIDTH + CROP_CENTRE_X as usize) * 3) as usize;
        let wing_luma = b_tame[wing_px] as u32 + b_tame[wing_px + 1] as u32 + b_tame[wing_px + 2] as u32;
        let spot_luma = b_tame[spot_px] as u32 + b_tame[spot_px + 1] as u32 + b_tame[spot_px + 2] as u32;
        assert!(spot_luma > wing_luma + 40, "center pinspot ({spot_luma}) must stand out brightly against hushed blackout wings ({wing_luma})");
        // Release into BestTen climax -> warm house-light swell fires!
        w_tame.step_and_render(&mut b_tame, AirState::Live, 9, "バンマス", 0.6, &cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        assert!(w_tame.tame_release_frames > 0, "breaking out of Drumroll into payoff must fire warm house-lights release swell");
        // Verify Stage Breathing Form II (`舞台の呼吸・弐の型`): Eyecatch bumper card & Corner scoreboard lines
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "eyecatch"),
            StudioSignState::Eyecatch,
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::Eyecatch, 40.0, 35.0, 0),
            "STAY TUNED CH8",
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::Yoisho, 40.0, 35.0, 0),
            "OOGIRI ZABUTON",
        );
        let eye_cue = SceneCue::infer("バンマス", "♪ パッパラ・ポンッ、チャンネルはそのままで！", AirState::Live, "kotatsu");
        assert_eq!(eye_cue.gene_spec, "eyecatch");
        let mut b_eye = vec![0u8; FRAME_BYTES];
        w_tame.step_and_render(&mut b_eye, AirState::Live, 20, "バンマス", 0.6, &eye_cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        // Verify Stage Breathing Form III (`舞台の呼吸・参の型`): RescueSwing bailout & CurtainCall company bow
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "rescue_swing"),
            StudioSignState::RescueSwing,
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::RescueSwing, 40.0, 35.0, 0),
            "BAND ASSIST OK",
        );
        assert_eq!(
            StudioSignState::resolve(AirState::Live, ActingMood::HypeJump, false, true, 0.9, "バンマス", "curtain_call"),
            StudioSignState::CurtainCall,
        );
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::CurtainCall, 40.0, 35.0, 0),
            "NEXT CORNER...",
        );
        let rescue_cue = SceneCue::infer("バンマス", "♪ ズンチャッ、ドンマイ、空気変えていこー！", AirState::Live, "kotatsu");
        assert_eq!(rescue_cue.gene_spec, "rescue_swing");
        let bow_cue = SceneCue::infer("バンマス", "♪ パッパラー、一座お辞儀で、次のコーナーへ！", AirState::Live, "kotatsu");
        assert_eq!(bow_cue.gene_spec, "curtain_call");
        let mut b_bow0 = vec![0u8; FRAME_BYTES];
        let mut b_bow_peak = vec![0u8; FRAME_BYTES];
        w_tame.step_and_render(&mut b_bow0, AirState::Live, 0, "バンマス", 0.6, &bow_cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        w_tame.step_and_render(&mut b_bow_peak, AirState::Live, 24, "バンマス", 0.6, &bow_cue, None, crate::house_band::HOUSE_BAND_BRAIN);
        assert_ne!(b_bow0, b_bow_peak, "CurtainCall synchronized company bow must visibly animate the cast");
        // Verify Overnight 22:00-06:00 JST Bedside Sleep Mode (`StudioSignState::NightSleep`):
        // dims screen glare, settles Solari onto GOOD NIGHT / SLEEP 22-06JST, and suppresses festive flashes.
        let mut w_day = StageWorld::new();
        w_day.set_studio_sign_on_for_test(true);
        w_day.set_night_sleep_on_for_test(false);
        let mut w_sleep = StageWorld::new();
        w_sleep.set_studio_sign_on_for_test(true);
        w_sleep.set_night_sleep_on_for_test(true);
        let mut b_day = vec![0u8; FRAME_BYTES];
        let mut b_sleep = vec![0u8; FRAME_BYTES];
        let talk_cue = SceneCue::infer("Mac", "ふわぁ…もうねむたいわ…", AirState::Live, "kotatsu");
        for f in 0..6u64 {
            w_day.step_and_render(&mut b_day, AirState::Live, f, "Mac", 0.3, &talk_cue, None, "Qwen4");
            w_sleep.step_and_render(&mut b_sleep, AirState::Live, f, "Mac", 0.3, &talk_cue, None, "Qwen4");
        }
        assert_eq!(
            format_studio_scoreboard_line(StudioSignState::NightSleep, 42.0, 35.0, 0),
            "EN SLEEP 22-06",
        );
        let mut luma_day: u64 = 0;
        let mut luma_sleep: u64 = 0;
        for y in 150..250usize {
            for x in 540..740usize {
                let idx = (y * WIDTH + x) * 3;
                luma_day += b_day[idx] as u64 + b_day[idx + 1] as u64 + b_day[idx + 2] as u64;
                luma_sleep += b_sleep[idx] as u64 + b_sleep[idx + 1] as u64 + b_sleep[idx + 2] as u64;
            }
        }
        assert!(luma_sleep < luma_day, "NightSleep bedside veil must dim studio glare ({luma_sleep} vs {luma_day})");
    }
}
