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

use crate::fuse::AirState;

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

        let spk = speaker.trim();
        let is_guest = !spk.is_empty()
            && !spk.contains("ぬくみ")
            && !spk.contains("ロボ")
            && spk != "局";
        let gene_spec = if is_guest && !plan.gene.trim().is_empty() {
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
    prev_subsample: Vec<u8>,
    pub last_motion_pct: f32,
}

impl Default for StageWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl StageWorld {
    pub fn new() -> Self {
        Self {
            nukumi_x: band_map(340.0),
            nukumi_y: 312.0,
            nukumi_scale: ACTOR_BAND_SCALE,
            robo_x: band_map(940.0),
            robo_y: 306.0,
            robo_scale: ACTOR_BAND_SCALE,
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
            prev_subsample: Vec::new(),
            last_motion_pct: 0.0,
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
    ) {
        if state == AirState::NiceBoat {
            render_nice_boat(buf, frame_idx);
            self.update_motion_metric(buf);
            return;
        }

        let spk_trimmed = active_speaker.trim();
        let is_robo = spk_trimmed.contains("ロボ");
        let is_nukumi = spk_trimmed.is_empty() || spk_trimmed.contains("ぬくみ");
        let is_guest = !is_robo && !is_nukumi && spk_trimmed != "局";

        if is_guest {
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

        // Dynamic blocking choreography (`std` / `close` 詰め寄り / `wide` 引き / `swap` 左右交代)
        let guest_spread = self.guest_presence * 95.0;
        let (base_nx, base_rx, block_scale) = match cue.blocking {
            StageBlocking::Standard => (
                if is_nukumi { 385.0 } else { 315.0 } - guest_spread,
                if is_robo { 895.0 } else { 965.0 } + guest_spread,
                1.0f32,
            ),
            StageBlocking::Close => (
                if is_nukumi { 452.0 } else { 402.0 } - guest_spread * 1.25,
                if is_robo { 828.0 } else { 878.0 } + guest_spread * 1.25,
                1.10f32,
            ),
            StageBlocking::Wide => (
                if is_nukumi { 285.0 } else { 235.0 } - guest_spread * 0.5,
                if is_robo { 995.0 } else { 1045.0 } + guest_spread * 0.5,
                0.90f32,
            ),
            StageBlocking::Swap => (
                if is_nukumi { 895.0 } else { 965.0 } + guest_spread,
                if is_robo { 385.0 } else { 315.0 } - guest_spread,
                1.0f32,
            ),
        };
        let target_nx = band_map(base_nx);
        let target_rx = band_map(base_rx);
        let mut target_ns = (if is_nukumi { 1.12 } else { 0.88 }) * block_scale;
        let mut target_rs = (if is_robo { 1.12 } else { 0.88 }) * block_scale;
        let mut target_ny = if is_nukumi { 300.0 } else { 324.0 };
        let mut target_ry = if is_robo { 296.0 } else { 320.0 };

        // Mood physical posture modifiers for the active speaker
        let t_sec = (frame_idx as f32) / (FPS as f32);
        let amp = mouth_open.clamp(0.0, 1.0);
        let mut shake_x = 0i32;
        let mut shake_y = 0i32;
        let mut guest_dy = 0i32;

        match cue.mood {
            ActingMood::RageBeep => {
                if is_nukumi {
                    target_ns = 1.20 * block_scale;
                    target_ny -= 10.0;
                } else if is_robo {
                    target_rs = 1.18 * block_scale;
                }
                shake_x = (((frame_idx * 7) % 9) as i32 - 4) * if state == AirState::Beep { 2 } else { 1 };
                shake_y = ((frame_idx * 11) % 7) as i32 - 3;
            }
            ActingMood::SleepySink => {
                if is_nukumi {
                    target_ny += 24.0;
                    target_ns = 0.94 * block_scale;
                } else if is_robo {
                    target_ry += 20.0;
                    target_rs = 0.94 * block_scale;
                } else if is_guest {
                    guest_dy = 18;
                }
            }
            ActingMood::HypeJump => {
                let hop = (t_sec * 9.5).sin().abs() * (10.0 + 18.0 * amp);
                if is_nukumi {
                    target_ny -= hop;
                } else if is_robo {
                    target_ry -= hop;
                } else if is_guest {
                    guest_dy = -(hop as i32);
                }
            }
            ActingMood::ColdData => {
                if is_robo {
                    target_rs = 1.15 * block_scale;
                    target_ry -= 6.0;
                }
            }
            ActingMood::Calm => {
                let breath = (t_sec * 2.4).sin() * 4.0;
                target_ny += breath;
                target_ry -= breath * 0.7;
            }
        }

        self.nukumi_x += (target_nx - self.nukumi_x) * 0.18;
        self.nukumi_y += (target_ny - self.nukumi_y) * 0.18;
        self.nukumi_scale += (target_ns * ACTOR_BAND_SCALE - self.nukumi_scale) * 0.18;
        self.robo_x += (target_rx - self.robo_x) * 0.18;
        self.robo_y += (target_ry - self.robo_y) * 0.18;
        self.robo_scale += (target_rs * ACTOR_BAND_SCALE - self.robo_scale) * 0.18;

        // 1. Render living themed background + particles + spotlight cone
        render_themed_backdrop(
            buf,
            frame_idx,
            (self.bg_r, self.bg_g, self.bg_b),
            cue.theme,
            state,
            if is_guest {
                640
            } else if is_robo {
                self.robo_x as i32
            } else {
                self.nukumi_x as i32
            },
        );

        // Studio desk
        fill_rect(buf, 0, 470, WIDTH as i32, 250, [20, 24, 38], 228);
        let desk_line = match cue.theme {
            StageTheme::Kotatsu => [217, 119, 6],
            StageTheme::Cyber => [56, 189, 248],
            StageTheme::Ninkyo => [225, 29, 72],
            StageTheme::Breeze => [129, 140, 248],
        };
        fill_rect(buf, 0, 468, WIDTH as i32, 4, desk_line, 255);
        paint_side_columns(buf);
        draw_thinking_columns(buf);

        let blink = (frame_idx % 96) >= 92;
        let voice_bob = (amp * 10.0) as i32;

        // 2. Render ぬくみ with spring scale & mood expression
        let nx = self.nukumi_x as i32 + if is_nukumi { shake_x } else { 0 };
        let ny = self.nukumi_y as i32
            + if is_nukumi {
                shake_y - voice_bob / 2
            } else {
                0
            };
        draw_nukumi(
            buf,
            nx,
            ny,
            self.nukumi_scale,
            is_nukumi,
            blink,
            mouth_open,
            cue.mood,
            frame_idx,
        );

        // 3. Render ロボアンカ with spring scale, ColdData HUD visor & audio equalizer
        let rx = self.robo_x as i32 + if is_robo { shake_x } else { 0 };
        let ry = self.robo_y as i32
            + if is_robo {
                shake_y - voice_bob / 2
            } else {
                0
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
            cue,
            frame_idx,
        );
        draw_brain_credits(buf);

        // 4. Render Center Prop Actor OR Summoned Guest Actor (sliding in from top/bottom wing!)
        if self.prop_presence > 0.05 {
            let py = 452 + ((1.0 - self.prop_presence) * 90.0) as i32;
            draw_desk_prop(buf, 640, py, self.active_prop, frame_idx);
        }
        if self.guest_presence > 0.04 && !self.guest_name.is_empty() {
            let gy = 308 - ((1.0 - self.guest_presence) * 260.0) as i32
                + if is_guest {
                    guest_dy - voice_bob / 2
                } else {
                    0
                };
            let gene = ActorGene::from_name_and_spec(&self.guest_name, &self.guest_gene_spec);
            draw_guest_actor(
                buf,
                640 + if is_guest { shake_x } else { 0 },
                gy,
                (0.92 + 0.16 * self.guest_presence) * ACTOR_BAND_SCALE,
                &gene,
                is_guest,
                blink,
                mouth_open,
                cue.mood,
                frame_idx,
            );
        }

        // 5. BEEP glitch scanbars when 1kHz censor fires
        if state == AirState::Beep {
            for k in 0..5 {
                let gy = ((frame_idx * 37 + k * 131) % 440) as i32 + 20;
                fill_rect(buf, CROP_CENTRE_X - CROP_HALF_W, gy, CROP_HALF_W * 2, 3, [251, 191, 36], 95);
            }
        }

        // 6. Top-left LIVE/BEEP + active theme + blocking HUD pill
        let (badge_bg, badge_txt) = if state == AirState::Beep {
            ([217, 119, 6], "BEEP")
        } else {
            ([220, 38, 38], "LIVE")
        };
        fill_rect(buf, 48, 36, 128, 42, badge_bg, 240);
        draw_ascii(buf, 68, 47, 3, badge_txt, [255, 255, 255]);
        let hud_tag = if cue.blocking == StageBlocking::Standard {
            cue.theme.as_str().to_ascii_uppercase()
        } else {
            format!(
                "{}-{}",
                cue.theme.as_str().to_ascii_uppercase(),
                cue.blocking.as_str().to_ascii_uppercase()
            )
        };
        let pill_w = (hud_tag.len() as i32 * 12 + 32).max(168);
        fill_rect(buf, 184, 36, pill_w, 42, [15, 23, 42], 195);
        draw_ascii(buf, 198, 49, 2, &hud_tag, desk_line);
        draw_llm_panel(buf, &llm_panel_snapshot(), frame_idx);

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

        self.update_motion_metric(buf);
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
    );
}

#[inline]
fn scale_i(v: i32, s: f32) -> i32 {
    ((v as f32) * s).round() as i32
}

#[inline]
fn blend_px(buf: &mut [u8], x: i32, y: i32, c: [u8; 3], alpha: u8) {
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

fn fill_rect(buf: &mut [u8], x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3], alpha: u8) {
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

fn render_themed_backdrop(
    buf: &mut [u8],
    frame_idx: u64,
    base_rgb: (f32, f32, f32),
    theme: StageTheme,
    state: AirState,
    spot_x: i32,
) {
    for y in 0..HEIGHT {
        let fy = (y as f32) / (HEIGHT as f32);
        let r = (base_rgb.0 + 18.0 * fy).clamp(6.0, 240.0) as u8;
        let g = (base_rgb.1 + 20.0 * fy).clamp(6.0, 240.0) as u8;
        let b = (base_rgb.2 + 30.0 * fy).clamp(10.0, 245.0) as u8;
        let row = y * WIDTH * 3;
        for x in 0..WIDTH {
            let p = row + x * 3;
            buf[p] = r;
            buf[p + 1] = g;
            buf[p + 2] = b;
        }
    }

    // Theme-specific moving ambient elements (ensures continuous living motion!)
    match theme {
        StageTheme::Kotatsu => {
            let pulse = (((frame_idx as f32) * 0.08).sin() * 18.0) as i32;
            fill_circle(buf, 640, 390, 240 + pulse, [145, 62, 32], 46);
            for i in 0..10 {
                let px = 180 + (i * 104) + (((frame_idx as f32 * 0.05) + i as f32).sin() * 18.0) as i32;
                let py = 450 - (((frame_idx * 2 + (i as u64) * 43) % 360) as i32);
                fill_circle(buf, px, py, 6 + (i % 3) * 2, [253, 186, 116], 48);
            }
        }
        StageTheme::Cyber => {
            let scroll = ((frame_idx * 2) % 64) as i32;
            for gx in (0..WIDTH as i32).step_by(64) {
                fill_rect(buf, gx, 0, 1, 470, [30, 64, 110], 70);
            }
            for gy in (0..470).step_by(64) {
                let y = (gy + scroll) % 470;
                fill_rect(buf, 0, y, WIDTH as i32, 1, [38, 92, 148], 75);
            }
        }
        StageTheme::Ninkyo => {
            let flash = if state == AirState::Beep { 85 } else { 48 };
            fill_circle(buf, 640, 260, 290, [185, 28, 48], flash);
            for i in 0..12 {
                let px = ((frame_idx * 5 + i * 113) % (WIDTH as u64)) as i32;
                let py = 465 - (((frame_idx * 4 + i * 67) % 430) as i32);
                fill_rect(buf, px, py, 4, 8, [251, 146, 60], 130);
            }
        }
        StageTheme::Breeze => {
            // Studio night window + drifting snow/starlight
            fill_rect(buf, 470, 56, 340, 210, [12, 18, 38], 180);
            fill_rect(buf, 470, 56, 340, 3, [99, 102, 241], 190);
            fill_circle(buf, 742, 112, 24, [254, 249, 195], 210);
            for i in 0..14 {
                let px = ((frame_idx * 2 + i * 97) % (WIDTH as u64)) as i32;
                let py = ((frame_idx * 2 + i * 53) % 460) as i32;
                fill_circle(buf, px, py, 3, [224, 231, 255], 110);
            }
        }
    }

    // Active speaker spotlight cone
    for band in 0..7 {
        let y0 = band * 66;
        let half_w = 70 + band * 22;
        fill_rect(buf, spot_x - half_w, y0, half_w * 2, 66, [255, 248, 220], 11);
    }
}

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
) {
    let dim_alpha = if active { 255 } else { 215 };
    fill_circle(
        buf,
        nx,
        ny + scale_i(125, scale),
        scale_i(96, scale),
        [224, 108, 98],
        dim_alpha,
    );
    fill_circle(buf, nx, ny, scale_i(86, scale), [235, 122, 110], dim_alpha);
    fill_circle(
        buf,
        nx,
        ny + scale_i(6, scale),
        scale_i(68, scale),
        [253, 234, 218],
        dim_alpha,
    );
    let cheek_col = if active && mood == ActingMood::RageBeep {
        [239, 68, 68]
    } else {
        [248, 158, 152]
    };
    fill_circle(
        buf,
        nx - scale_i(38, scale),
        ny + scale_i(18, scale),
        scale_i(13, scale),
        cheek_col,
        190,
    );
    fill_circle(
        buf,
        nx + scale_i(38, scale),
        ny + scale_i(18, scale),
        scale_i(13, scale),
        cheek_col,
        190,
    );

    let eye_y = ny - scale_i(6, scale);
    if blink || (active && mood == ActingMood::SleepySink) {
        fill_rect(
            buf,
            nx - scale_i(34, scale),
            eye_y,
            scale_i(18, scale),
            4,
            [45, 36, 42],
            255,
        );
        fill_rect(
            buf,
            nx + scale_i(16, scale),
            eye_y,
            scale_i(18, scale),
            4,
            [45, 36, 42],
            255,
        );
        if active && mood == ActingMood::SleepySink {
            let zy = ny - scale_i(82, scale) - ((frame_idx % 45) as i32);
            draw_ascii(buf, nx + scale_i(56, scale), zy, 2, "ZZZ", [199, 210, 254]);
        }
    } else {
        fill_circle(
            buf,
            nx - scale_i(25, scale),
            eye_y,
            scale_i(8, scale),
            [42, 34, 40],
            255,
        );
        fill_circle(
            buf,
            nx + scale_i(25, scale),
            eye_y,
            scale_i(8, scale),
            [42, 34, 40],
            255,
        );
        if active && mood == ActingMood::RageBeep {
            // Fierce ninkyo eyebrows!
            fill_rect(
                buf,
                nx - scale_i(36, scale),
                eye_y - scale_i(14, scale),
                scale_i(22, scale),
                5,
                [153, 27, 27],
                255,
            );
            fill_rect(
                buf,
                nx + scale_i(14, scale),
                eye_y - scale_i(14, scale),
                scale_i(22, scale),
                5,
                [153, 27, 27],
                255,
            );
        }
    }

    let nm_h = if active {
        4 + scale_i((mouth_open * 24.0) as i32, scale)
    } else {
        4
    };
    fill_rect(
        buf,
        nx - scale_i(14, scale),
        ny + scale_i(24, scale) - nm_h / 3,
        scale_i(28, scale),
        nm_h.max(3),
        [196, 68, 76],
        255,
    );
}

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
) {
    let led_col = if state == AirState::Beep {
        [251, 191, 36]
    } else if active && cue.mood == ActingMood::ColdData {
        [34, 211, 238]
    } else {
        [56, 189, 248]
    };

    fill_rect(
        buf,
        rx - scale_i(4, scale),
        ry - scale_i(116, scale),
        scale_i(8, scale).max(4),
        scale_i(34, scale),
        [148, 163, 184],
        255,
    );
    fill_circle(
        buf,
        rx,
        ry - scale_i(122, scale),
        scale_i(12, scale),
        led_col,
        255,
    );
    fill_rect(
        buf,
        rx + scale_i(28, scale),
        ry - scale_i(116, scale),
        scale_i(4, scale).max(2),
        scale_i(34, scale),
        [148, 163, 184],
        255,
    );
    fill_circle(
        buf,
        rx + scale_i(30, scale),
        ry - scale_i(122, scale),
        scale_i(6, scale),
        [250, 204, 21],
        255,
    );

    fill_rect(
        buf,
        rx - scale_i(88, scale),
        ry + scale_i(86, scale),
        scale_i(176, scale),
        scale_i(95, scale),
        [42, 96, 118],
        255,
    );
    fill_rect(
        buf,
        rx - scale_i(78, scale),
        ry - scale_i(82, scale),
        scale_i(156, scale),
        scale_i(148, scale),
        [56, 126, 152],
        255,
    );
    fill_rect(
        buf,
        rx - scale_i(62, scale),
        ry - scale_i(58, scale),
        scale_i(124, scale),
        scale_i(54, scale),
        [18, 28, 42],
        255,
    );

    let eye_h = if blink {
        4
    } else if active && cue.mood == ActingMood::ColdData {
        scale_i(9, scale).max(5) // sharp analytical squint!
    } else {
        scale_i(18, scale).max(6)
    };
    fill_rect(
        buf,
        rx - scale_i(42, scale),
        ry - scale_i(38, scale),
        scale_i(26, scale),
        eye_h,
        [103, 232, 249],
        255,
    );
    fill_rect(
        buf,
        rx + scale_i(16, scale),
        ry - scale_i(38, scale),
        scale_i(26, scale),
        eye_h,
        [103, 232, 249],
        255,
    );

    let rm_h = if active {
        6 + scale_i((mouth_open * 24.0) as i32, scale)
    } else {
        6
    };
    fill_rect(
        buf,
        rx - scale_i(38, scale),
        ry + scale_i(18, scale),
        scale_i(76, scale),
        rm_h.max(4),
        [250, 204, 21],
        255,
    );

    // Side pods & chest equalizer
    fill_rect(
        buf,
        rx - scale_i(98, scale),
        ry - scale_i(40, scale),
        scale_i(12, scale),
        scale_i(70, scale),
        [36, 78, 96],
        255,
    );
    fill_rect(
        buf,
        rx + scale_i(86, scale),
        ry - scale_i(40, scale),
        scale_i(12, scale),
        scale_i(70, scale),
        [36, 78, 96],
        255,
    );
    fill_rect(
        buf,
        rx - scale_i(30, scale),
        ry + scale_i(66, scale),
        scale_i(60, scale),
        scale_i(20, scale),
        [30, 60, 78],
        255,
    );
    fill_rect(
        buf,
        rx - scale_i(46, scale),
        ry + scale_i(100, scale),
        scale_i(92, scale),
        scale_i(40, scale),
        [18, 28, 42],
        255,
    );
    for k in 0..4 {
        let h = if active {
            6 + (((frame_idx / 3) as i32 + k * 7) % 24)
        } else {
            6
        };
        fill_rect(
            buf,
            rx - scale_i(36, scale) + k * scale_i(22, scale),
            ry + scale_i(134, scale) - h,
            scale_i(12, scale).max(6),
            h,
            led_col,
            255,
        );
    }

    // ColdData laser HUD panel floating beside ロボアンカ!
    if active && cue.mood == ActingMood::ColdData {
        let hx = rx - scale_i(230, scale);
        let hy = ry - scale_i(92, scale);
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
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        _ => [0; 7],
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
    const X0: i32 = 968;
    const Y0: i32 = 36;
    const W: i32 = 264;
    const H: i32 = 110;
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

/// Vertical crop for short-form viewers: the centre 405px of the 1280px frame. Actors live inside it;
/// the wide columns on either side carry the LLM thinking overlay.
pub const CROP_CENTRE_X: i32 = 640;
pub const CROP_HALF_W: i32 = 203;
const BAND_SQUEEZE: f32 = 0.30;
/// Actors are authored for the full 1280px stage; this shrinks them so their bodies fit the 405px band.
const ACTOR_BAND_SCALE: f32 = 0.8;
const THINK_COL_Y0: i32 = 170;
const THINK_COL_Y1: i32 = 496;
const THINK_COLS: [(i32, i32); 2] = [(24, 413), (866, 1256)];

/// Compresses the stage's authored x-coordinates toward the centre so every actor fits the vertical crop.
fn band_map(x: f32) -> f32 {
    CROP_CENTRE_X as f32 + (x - CROP_CENTRE_X as f32) * BAND_SQUEEZE
}

const SIDE_FILL: [u8; 3] = [8, 10, 18];

/// Replaces the wide backdrop outside the vertical crop with a flat fill, so the studio is drawn
/// only inside the band and the side columns carry just the thinking text.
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
    for y in THINK_COL_Y0..THINK_COL_Y1.min(ov.height as i32) {
        for &(x0, x1) in &THINK_COLS {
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

static CHARACTER_BRAINS: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

/// `(speaker, brain)` pairs read once at startup. Brains are ASCII because the 5x7 font only covers ASCII.
pub fn set_character_brains(pairs: Vec<(String, String)>) {
    let _ = CHARACTER_BRAINS.set(pairs);
}

fn brain_credit_label(speaker: &str) -> Option<&'static str> {
    match speaker {
        "ぬくみ" => Some("NUKUMI"),
        "ロボアンカ" => Some("ROBO-ANKA"),
        _ => None,
    }
}

fn draw_brain_credits(buf: &mut [u8]) {
    let Some(pairs) = CHARACTER_BRAINS.get() else {
        return;
    };
    let color = [148, 163, 184];
    for (speaker, brain) in pairs {
        let Some(label) = brain_credit_label(speaker) else {
            continue;
        };
        let text = format!("C.B. {}: {}", label, brain);
        if !text.is_ascii() {
            continue;
        }
        let width = (text.chars().count() as i32) * 6 * 2;
        let x0 = if speaker == "ぬくみ" {
            12
        } else {
            WIDTH as i32 - 12 - width
        };
        draw_ascii(buf, x0, HEIGHT as i32 - 20, 2, &text, color);
    }
}

fn draw_ascii(buf: &mut [u8], x0: i32, y0: i32, scale: i32, text: &str, c: [u8; 3]) {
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
    fn band_map_keeps_authored_actor_positions_inside_the_vertical_crop() {
        for x in [315.0f32, 385.0, 895.0, 965.0, 235.0, 1045.0] {
            let mapped = band_map(x) as i32;
            assert!(
                (CROP_CENTRE_X - CROP_HALF_W..CROP_CENTRE_X + CROP_HALF_W).contains(&mapped),
                "x={} mapped to {} outside crop",
                x,
                mapped
            );
        }
        assert_eq!(band_map(640.0) as i32, 640);
    }

    #[test]
    fn side_columns_stay_flat_outside_the_vertical_crop() {
        for speaker in ["ロボアンカ", "省エネ電球"] {
            let mut world = StageWorld::new();
            let mut buf = vec![0u8; FRAME_BYTES];
            let cue = SceneCue::infer(speaker, "室温センサーは18.2度なのだ。", AirState::Live, "");
            for frame in 0..90 {
                world.step_and_render(&mut buf, AirState::Live, frame, speaker, 0.5, &cue, None);
            }
            let band_x0 = (CROP_CENTRE_X - CROP_HALF_W) as usize;
            let band_x1 = (CROP_CENTRE_X + CROP_HALF_W) as usize;
            for y in 150..700 {
                for x in (0..band_x0).chain(band_x1..WIDTH) {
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
        let outside = (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
            .filter(|&(x, y)| !(968..1232).contains(&x) || !(36..146).contains(&y))
            .all(|(x, y)| buf[(y * WIDTH + x) * 3..(y * WIDTH + x) * 3 + 3] == [0, 0, 0]);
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

        world.step_and_render(&mut buf_a, AirState::Live, 0, "ぬくみ", 0.5, &cue_data, None);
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

        for f in 1..=14 {
            world.step_and_render(
                &mut buf_b,
                AirState::Live,
                f,
                "省エネ電球",
                0.7,
                &cue_guest,
                None,
            );
        }
        assert!(world.guest_presence > 0.8, "guest must slide onto stage");
        assert!(world.nukumi_x > 700.0 && world.robo_x < 550.0, "swap blocking must cross sides");
        assert!(
            world.last_motion_pct > 0.5,
            "living stage must produce measurable pixel motion"
        );
        assert_ne!(buf_a, buf_b);
    }
}
