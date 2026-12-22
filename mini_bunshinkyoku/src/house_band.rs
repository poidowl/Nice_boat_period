//! Good Old Days American Late-Night Show Live House Band (`バンマス`).
//!
//! Personifies the classic TV variety/talk-show house band into a single charismatic on-stage
//! bandleader avatar (`バンマス`) whose live sound effects — punchline rimshots (*"Ba-dum, tss!"*),
//! fumble sad trombones (*"Wah, wah, wah, waaaah..."*), unveiling brass fanfares, arena KO horn
//! slams, walk-on swing riffs, and suspense drumrolls — are all synthesized directly through the
//! built-in `kuda` physical vocal-tract TTS engine using per-mora `uta_hz` musical pitch contours
//! and log-Hz `crit_damp2` portamento.

use std::path::Path;

use crate::kuda::{parse_moras, KudaOptions, KudaPreset};

/// Canonical on-air speaker name for the single personified House Band avatar.
pub const HOUSE_BAND_SPEAKER: &str = "バンマス";

/// Credit shown in the C.B. lineup and on-air voice badge when the House Band plays.
pub const HOUSE_BAND_BRAIN: &str = "House Band / KUDA Brass";

/// Returns `true` when `speaker` refers to the personified on-stage House Band character.
pub fn is_house_band(speaker: &str) -> bool {
    let s = speaker.trim();
    if s.is_empty() {
        return false;
    }
    s == HOUSE_BAND_SPEAKER
        || s == "生バンド"
        || s == "ハウスバンド"
        || s.contains("バンマス")
        || s.contains("生バンド")
}

/// Pure env-value check (exposed for race-free unit tests without mutating process env).
pub fn band_env_value_allows(val: Option<&str>) -> bool {
    match val {
        Some(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "off" | "false" | "no"
        ),
        None => true,
    }
}

/// Live check for `MANZAI_BAND=0` or `<work>/house_band.off`.
pub fn house_band_enabled(work_dir: &Path) -> bool {
    let env_ok = band_env_value_allows(std::env::var("MANZAI_BAND").ok().as_deref());
    env_ok && !work_dir.join("house_band.off").exists()
}

/// Repertoire of all-time East & West showbiz live band stings voiced via `kuda` TTS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandCue {
    /// Classic punchline rimshot (*"Ba-dum, tss!"* / *"Dadan, chiin!"*).
    Rimshot,
    /// Fumble / flop descending chromatic slide trombone (*"Wah, wah, wah, waaaah..."*).
    SadTrombone,
    /// Completion unveiling major brass fanfare (*"Pa-pa-pa, PAAAN!"*).
    Fanfare,
    /// Arena KO / comeback big-band horn hit (*"Bwa-baba, JAAAN!"*).
    KoBrass,
    /// Viewer comment intrusion / guest walk-on swing riff (*"Shubi-dubap, Yeah!"*).
    WalkOn,
    /// Suspense / double-take setup drumroll sting (*"Drrrrr, JAN!"*).
    Drumroll,
    /// Variety corner sign-off / commercial bumper swing tag (*"Pa-pa-rappa, shubi-dubaa!"*).
    Outro,
    /// Curtain-up comedy show opening bumper (*"Ta-da-da, pa-pa-raa, SHOWTIME!"*).
    Opener,
    /// Showa Dorifu / Shinkigeki falling metal washtub & zukkoke (*"KAAN! Zukooh!"*).
    Kanedarai,
    /// Edo/Showa Yose & Shoten Oogiri debayashi festival groove (*"Tekeretsu-no-pa, YOISHO!"*).
    YoseDebayashi,
    /// 70s Prime-Time Quiz & Vegas Game-Show jackpot bell fanfare (*"Ding-ding-ding, JACKPOT!"*).
    QuizJackpot,
    /// European Music-Hall / Monty Python / Moulin Rouge Can-Can sprint (*"Ta-ri-ra-ri-raan, CAN-CAN!"*).
    VaudevilleCancan,
    /// Showa "The Best Ten" & Quiz Split-Flap ranking reveal fanfare (*"Clack-clack-clack, Number One!"*).
    BestTen,
    /// Showa Variety Golden Kusudama split-open & victory banner fanfare (*"POP! Kusudama Open!"*).
    Kusudama,
    /// Showa Konto & Manzai Giant Pleated Harisen paper-fan smack (*"SPAAN! Harisen Smack!"*).
    Harisen,
    /// Showa Dorifu Revolving-Stage ("Bon-Mawari") teardown whistle rush (*"PEEP-PEEP! Next Act!"*).
    BonMawari,
    /// Classy TV Show Commercial-Break Eyecatch / Station-ID Bumper (*"Pa-pa-ra-PON! Stay tuned!"*).
    Eyecatch,
    /// Bandmaster upbeat Dixieland/Big-Band Rescue Swing rescuing an awkward flop (*"Don't sweat it — swing back!"*).
    RescueSwing,
    /// Grand Company Curtain-Call Bow & Next-Corner Baton-Pass Fanfare (*"Company bow — on to the next corner!"*).
    CurtainCall,
}

impl BandCue {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rimshot => "rimshot",
            Self::SadTrombone => "sad_trombone",
            Self::Fanfare => "fanfare",
            Self::KoBrass => "ko_brass",
            Self::WalkOn => "walk_on",
            Self::Drumroll => "drumroll",
            Self::Outro => "outro",
            Self::Opener => "opener",
            Self::Kanedarai => "kanedarai",
            Self::YoseDebayashi => "yose",
            Self::QuizJackpot => "jackpot",
            Self::VaudevilleCancan => "cancan",
            Self::BestTen => "best_ten",
            Self::Kusudama => "kusudama",
            Self::Harisen => "harisen",
            Self::BonMawari => "bon_mawari",
            Self::Eyecatch => "eyecatch",
            Self::RescueSwing => "rescue_swing",
            Self::CurtainCall => "curtain_call",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag.trim().to_ascii_lowercase().as_str() {
            "rimshot" | "badum" | "tsukkomi" => Some(Self::Rimshot),
            "sad_trombone" | "trombone" | "wahwah" | "fumble" => Some(Self::SadTrombone),
            "fanfare" | "unveil" | "finale" => Some(Self::Fanfare),
            "ko_brass" | "brass" | "ko" | "arena" => Some(Self::KoBrass),
            "walk_on" | "walkon" | "swing" | "comment" => Some(Self::WalkOn),
            "drumroll" | "roll" | "suspense" => Some(Self::Drumroll),
            "outro" | "bumper" | "closing" | "moueewa" => Some(Self::Outro),
            "opener" | "curtain" | "showtime" | "intro" => Some(Self::Opener),
            "kanedarai" | "tarai" | "zukkoke" | "dorifu" => Some(Self::Kanedarai),
            "yose" | "yose_debayashi" | "debayashi" | "shoten" | "zabuton" => Some(Self::YoseDebayashi),
            "jackpot" | "quiz" | "gameshow" | "bingo" => Some(Self::QuizJackpot),
            "cancan" | "vaudeville" | "cabaret" | "galop" => Some(Self::VaudevilleCancan),
            "best_ten" | "bestten" | "patapata" | "solari" | "ranking" => Some(Self::BestTen),
            "kusudama" | "taremaku" | "kusudama_open" | "celebrate" => Some(Self::Kusudama),
            "harisen" | "smack" | "hari" | "slap_fan" => Some(Self::Harisen),
            "bon_mawari" | "bonmawari" | "turntable" | "teardown" | "next_act" => Some(Self::BonMawari),
            "eyecatch" | "eye_catch" | "cm_bumper" | "intermission" | "station_id" => Some(Self::Eyecatch),
            "rescue_swing" | "rescue" | "save_swing" | "bailout" | "donmai" => Some(Self::RescueSwing),
            "curtain_call" | "curtaincall" | "bow" | "ojigi" | "grand_finale" => Some(Self::CurtainCall),
            _ => None,
        }
    }

    /// Infer the musical band cue from an explicit tag first, then from the scat text/kana.
    pub fn infer(explicit_tag: &str, subtitle: &str, spoken_kana: &str) -> Self {
        if let Some(c) = Self::from_tag(explicit_tag) {
            return c;
        }
        for s in [subtitle, spoken_kana] {
            if s.contains("ドンマイ")
                || s.contains("どんまい")
                || s.contains("空気変えて")
                || s.contains("くうきかえて")
                || s.contains("助け舟")
                || s.contains("たすけぶね")
                || s.contains("フォロー演奏")
                || s.contains("ふぉろーえんそう")
            {
                return Self::RescueSwing;
            }
            if s.contains("カーテンコール")
                || s.contains("かーてんこーる")
                || s.contains("一座お辞儀")
                || s.contains("いちざおじぎ")
                || s.contains("次のコーナーへ")
                || s.contains("つぎのこーなーへ")
                || s.contains("バトンタッチ")
                || s.contains("ばとんたっち")
            {
                return Self::CurtainCall;
            }
            if s.contains("アイキャッチ")
                || s.contains("あいきゃっち")
                || s.contains("チャンネルはそのまま")
                || s.contains("ちゃんねるはそのまま")
                || s.contains("パッパラ・ポン")
                || s.contains("ぱっぱら、ぽん")
                || s.contains("後半戦もお楽しみ")
                || s.contains("こうはんせんもおたのしみ")
            {
                return Self::Eyecatch;
            }
            if s.contains("くす玉")
                || s.contains("くすだま")
                || s.contains("パカッ")
                || s.contains("ぱかっ")
            {
                return Self::Kusudama;
            }
            if s.contains("ハリセン")
                || s.contains("はりせん")
                || s.contains("スパーン")
                || s.contains("すぱーん")
            {
                return Self::Harisen;
            }
            if s.contains("盆回り")
                || s.contains("ぼんまわり")
                || s.contains("ピピッ")
                || s.contains("ぴぴっ")
                || s.contains("次いってみよう")
                || s.contains("つぎいってみよう")
            {
                return Self::BonMawari;
            }
            if s.contains("パタパタ")
                || s.contains("ぱたぱた")
                || s.contains("ベストテン")
                || s.contains("第1位")
                || s.contains("だいいちい")
            {
                return Self::BestTen;
            }
            if s.contains("ショータイム")
                || s.contains("しょーたいむ")
                || s.contains("タララッ、パッパラー")
                || s.contains("たららっ、ぱっぱらー")
            {
                return Self::Opener;
            }
            // Match カンカーン before the shorter カーン.
            if s.contains("タリラリ")
                || s.contains("たりらり")
                || s.contains("カンカーン")
                || s.contains("かんかーん")
            {
                return Self::VaudevilleCancan;
            }
            if s.contains("カーン")
                || s.contains("かーん")
                || s.contains("ズコー")
                || s.contains("ずこー")
            {
                return Self::Kanedarai;
            }
            if s.contains("テケレッツ")
                || s.contains("てけれっつ")
                || s.contains("ヨイショ")
                || s.contains("よいしょ")
            {
                return Self::YoseDebayashi;
            }
            if s.contains("ピンポン")
                || s.contains("ぴんぽん")
                || s.contains("ジャックポット")
                || s.contains("じゃっくぽっと")
            {
                return Self::QuizJackpot;
            }
            if s.contains("ワ、ワ")
                || s.contains("わ、わ")
                || s.contains("ワァァ")
                || s.contains("プワ")
                || s.contains("ぷわ")
            {
                return Self::SadTrombone;
            }
            if s.contains("パッパラ")
                || s.contains("ぱっぱら")
                || s.contains("シュビドゥバー")
                || s.contains("しゅびどぅばー")
                || s.contains("ダバダバ")
                || s.contains("だばだば")
            {
                return Self::Outro;
            }
            if s.contains("パッパ")
                || s.contains("ぱっぱ")
                || s.contains("パァァ")
                || s.contains("ファンファーレ")
            {
                return Self::Fanfare;
            }
            if s.contains("ブワッ")
                || s.contains("ぶわっ")
                || s.contains("ジャァァ")
                || s.contains("じゃぁー")
            {
                return Self::KoBrass;
            }
            if s.contains("シュビ")
                || s.contains("しゅび")
                || s.contains("イェー")
                || s.contains("いぇー")
            {
                return Self::WalkOn;
            }
            if s.contains("ドゥル")
                || s.contains("どぅる")
                || s.contains("ドラム")
                || s.contains("ダラララ")
                || s.contains("だららら")
                || s.contains("ジャンッ")
            {
                return Self::Drumroll;
            }
            if s.contains("バダム")
                || s.contains("ばだむ")
                || s.contains("ダダン")
                || s.contains("だだん")
                || s.contains("ツッ")
                || s.contains("チーン")
            {
                return Self::Rimshot;
            }
        }
        Self::Rimshot
    }

    /// Canonical `(display_subtitle, spoken_kana, english_caption)` for direct Rust callers/tests.
    pub const fn canonical_line(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Rimshot => ("♪ バダム、ツッ！", "ばだむ、つっ！", "[House Band] Ba-dum, tss!"),
            Self::SadTrombone => (
                "♪ ワ、ワ、ワ、ワァァン…",
                "わ、わ、わ、わぁーん",
                "[House Band] Wah, wah, wah, waaaah...",
            ),
            Self::Fanfare => (
                "♪ パッパカ、パァァン！",
                "ぱっぱか、ぱぁーん！",
                "[House Band] Pa-pa-pa, PAAAN!",
            ),
            Self::KoBrass => (
                "♪ ブワッ、ババ、ジャァァン！",
                "ぶわっ、ばば、じゃぁーん！",
                "[House Band] Bwa-baba, JAAAN!",
            ),
            Self::WalkOn => (
                "♪ シュビドゥバッ、イェーイ！",
                "しゅびどぅばっ、いぇーい！",
                "[House Band] Shubi-dubap, Yeah!",
            ),
            Self::Drumroll => (
                "♪ ドゥルルルル、ジャンッ！",
                "どぅるるるる、じゃんっ！",
                "[House Band] Drrrrr, JAN!",
            ),
            Self::Outro => (
                "♪ パッパラッパ、シュビドゥバー！",
                "ぱっぱらっぱ、しゅびどぅばー！",
                "[House Band] Pa-pa-rappa, shubi-dubaa!",
            ),
            Self::Opener => (
                "♪ タララッ、パッパラー、ショータイム！",
                "たららっ、ぱっぱらー、しょーたいむ！",
                "[House Band] Ta-da-da, pa-pa-raa, SHOWTIME!",
            ),
            Self::Kanedarai => (
                "♪ カーンッ、ズコーッ！",
                "かーんっ、ずこーっ！",
                "[House Band] KAAN! Zukooh!",
            ),
            Self::YoseDebayashi => (
                "♪ テケレッツノ、パッ、ヨイショー！",
                "てけれっつの、ぱっ、よいしょー！",
                "[House Band] Tekeretsu-no-pa, YOISHO!",
            ),
            Self::QuizJackpot => (
                "♪ ピンポンピンポーン、ジャックポットォ！",
                "ぴんぽんぴんぽーん、じゃっくぽっとぉ！",
                "[House Band] Ding-ding-ding-ding, JACKPOT!",
            ),
            Self::VaudevilleCancan => (
                "♪ タリラリラーン、カンカーン！",
                "たりらりらーん、かんかーん！",
                "[House Band] Ta-ri-ra-ri-raan, CAN-CAN!",
            ),
            Self::BestTen => (
                "♪ パタパタパタッ、今週の第1位ィ！",
                "ぱたぱたぱたっ、こんしゅうのだいいちいぃ！",
                "[House Band] Clack-clack-clack, Number One on The Best Ten!",
            ),
            Self::Kusudama => (
                "♪ パカッ、祝・くす玉オープン！",
                "ぱかっ、しゅく、くすだまおーぷん！",
                "[House Band] POP! Golden Kusudama Grand Opening!",
            ),
            Self::Harisen => (
                "♪ スパーンッ、ハリセン一閃！",
                "すぱーんっ、はりせんいっせん！",
                "[House Band] SPAAN! Giant Harisen Paper-Fan Smack!",
            ),
            Self::BonMawari => (
                "♪ ピピッ、盆回り撤収、次いってみよう！",
                "ぴぴっ、ぼんまわりてっしゅう、つぎいってみよう！",
                "[House Band] PEEP-PEEP! Stage Turntable Rush — Next Act!",
            ),
            Self::Eyecatch => (
                "♪ パッパラ・ポンッ、チャンネルはそのままで！",
                "ぱっぱら、ぽんっ、ちゃんねるはそのままーで！",
                "[House Band] Pa-pa-ra-PON! Don't touch that dial — right back after this!",
            ),
            Self::RescueSwing => (
                "♪ ズンチャッ、ドンマイ、空気変えていこー！",
                "ずんちゃっ、どんまい、くうきかえていこー！",
                "[House Band] Ba-da-bap, don't sweat the flop — swing right back!",
            ),
            Self::CurtainCall => (
                "♪ パッパラー、一座お辞儀で、次のコーナーへ！",
                "ぱっぱらー、いちざおじぎで、つぎのこーなーへ！",
                "[House Band] Pa-pa-raa! Company bow & baton pass to the next corner!",
            ),
        }
    }

    /// Anchor pitch contour (Hz) for this late-night & world variety band sting.
    fn base_contour_hz(self) -> &'static [f64] {
        match self {
            // D3 -> A3 -> D3 tom/snare bounce + C5 bright dental-affricate hi-hat splash
            Self::Rimshot => &[146.83, 220.00, 146.83, 523.25, 523.25],
            // Bb3 -> A3 -> Ab3 -> G3 -> F#3 -> F3 descending chromatic slide trombone
            Self::SadTrombone => &[233.08, 220.00, 207.65, 196.00, 185.00, 174.61],
            // C4 - C4 - E4 - G4 -> C5 Tonight-Show trumpet fanfare
            Self::Fanfare => &[261.63, 261.63, 329.63, 392.00, 523.25, 523.25, 523.25],
            // G3 - Bb3 - Bb3 - D4 - F4 -> G4 punchy big-band horn hit
            Self::KoBrass => &[196.00, 233.08, 233.08, 293.66, 349.23, 392.00, 392.00, 392.00],
            // C4 - E4 - G4 - A4 - A4 -> C5 - D5 - C5 swing 6th/9th walk-on riff
            Self::WalkOn => &[261.63, 329.63, 392.00, 440.00, 440.00, 523.25, 587.33, 523.25],
            // D3 -> Eb3 -> E3 -> F3 -> F#3 -> D4 chromatic drumroll tension into brass hit
            Self::Drumroll => &[146.83, 155.56, 164.81, 174.61, 185.00, 293.66, 293.66, 293.66],
            // G4 - A4 - C5 - G4 -> E4 - F4 - G4 - C5 Tonight-Show sign-off swing tag
            Self::Outro => &[392.00, 440.00, 523.25, 392.00, 329.63, 349.23, 392.00, 523.25],
            // C4 - D4 - E4 -> G4 - A4 - C5 -> D5 - E5 - C5 - C5 Broadway/Tonight-Show Curtain-Up Opener
            Self::Opener => &[261.63, 293.66, 329.63, 392.00, 440.00, 523.25, 587.33, 659.25, 523.25, 523.25],
            // D5 metallic washtub ring -> B3 - G3 - E3 - D3 Showa Dorifu Zukkoke plunge
            Self::Kanedarai => &[587.33, 587.33, 554.37, 246.94, 196.00, 164.81, 146.83],
            // D4 - E4 - G4 - A4 - G4 -> D5 - A4 - C5 - D5 Japanese Yo-pentatonic Yose-bayashi
            Self::YoseDebayashi => &[293.66, 329.63, 392.00, 440.00, 392.00, 587.33, 440.00, 523.25, 587.33, 587.33],
            // C4 - E4 - C4 - E4 - G4 -> E4 - G4 - A4 - C5 - E5 Vegas Game-Show Jackpot Cascade
            Self::QuizJackpot => &[261.63, 329.63, 261.63, 329.63, 392.00, 329.63, 392.00, 440.00, 523.25, 659.25],
            // G4 - A4 - C5 - A4 - G4 -> D5 - D5 - B4 - C5 Offenbach Can-Can Cabaret Sprint
            Self::VaudevilleCancan => &[392.00, 440.00, 523.25, 440.00, 392.00, 587.33, 587.33, 493.88, 523.25],
            // G4 - G4 - G4 - C5 -> E5 - D5 - C5 - D5 - E5 - C5 Showa "The Best Ten" ranking brass fanfare
            Self::BestTen => &[392.00, 392.00, 392.00, 523.25, 659.25, 587.33, 523.25, 587.33, 659.25, 523.25],
            // C4 - F4 - A4 - C5 -> D5 - E5 - C5 - D5 - E5 - C5 Showa Golden Kusudama Open Fanfare
            Self::Kusudama => &[261.63, 349.23, 440.00, 523.25, 587.33, 659.25, 523.25, 587.33, 659.25, 523.25],
            // A4 - E5 - A3 -> A4 - C5 - E5 - C5 Giant Harisen Whip-Crack Horn Stab
            Self::Harisen => &[440.00, 659.25, 220.00, 440.00, 523.25, 659.25, 523.25],
            // G4 - A4 - Bb4 - G4 -> D5 - Bb4 - G4 - D5 - Bb4 - G4 Dorifu Revolving-Stage Teardown Hustle
            Self::BonMawari => &[392.00, 440.00, 466.16, 392.00, 587.33, 466.16, 392.00, 587.33, 466.16, 392.00],
            // C4 - E4 - G4 - A4 -> C5 - A4 - G4 - E5 - D5 - C5 Jazzy Major-6th TV Eyecatch Bumper Tag
            Self::Eyecatch => &[261.63, 329.63, 392.00, 440.00, 523.25, 440.00, 392.00, 659.25, 587.33, 523.25],
            // C4 - E4 - G4 - A4 - Bb4 - B4 -> C5 - G4 - A4 - C5 Chromatic Ragtime/Swing Rescue Turnaround
            Self::RescueSwing => &[261.63, 329.63, 392.00, 440.00, 466.16, 493.88, 523.25, 392.00, 440.00, 523.25],
            // G4 - C5 - D5 - E5 -> F5 - D5 - B4 - G4 - E5 - C5 Broadway/Golden-Age Curtain-Call Finale Cadence
            Self::CurtainCall => &[392.00, 523.25, 587.33, 659.25, 698.46, 587.33, 493.88, 392.00, 659.25, 523.25],
        }
    }

    /// Maps `base_contour_hz` onto the exact non-pause mora count of `spoken_kana` so `score.rs`
    /// drives every mora on key regardless of phrasing variation.
    pub fn melody_for(self, spoken_kana: &str) -> Vec<f64> {
        let base = self.base_contour_hz();
        let mora_count = parse_moras(spoken_kana)
            .into_iter()
            .filter(|m| m != "、")
            .count();
        if mora_count == 0 {
            return base.to_vec();
        }
        if mora_count == base.len() {
            return base.to_vec();
        }
        if mora_count == 1 {
            return vec![*base.last().unwrap_or(&261.63)];
        }
        (0..mora_count)
            .map(|i| {
                let pos = (i * (base.len() - 1)) as f64 / (mora_count - 1) as f64;
                let lo = (pos.floor() as usize).min(base.len() - 1);
                let hi = (lo + 1).min(base.len() - 1);
                let frac = pos - lo as f64;
                // Log-frequency interpolation keeps musical intervals true across extra moras.
                (base[lo].ln() * (1.0 - frac) + base[hi].ln() * frac).exp()
            })
            .collect()
    }
}

/// Tunes `KudaOptions` so the built-in `kuda` vocal-tract TTS engine performs the House Band sting
/// with brassy harmonic ring, chest resonance, and cue-appropriate musical portamento.
pub fn configure_kuda_options(
    opts: &mut KudaOptions,
    explicit_tag: &str,
    subtitle: &str,
    spoken_kana: &str,
) -> BandCue {
    let cue = BandCue::infer(explicit_tag, subtitle, spoken_kana);
    opts.talk_mc = false;
    // `flat_hz` overrides `uta_hz` in `score.rs`; clear it so `uta_hz` drives the melody!
    opts.flat_hz = None;
    opts.clear_artic = Some(true);
    opts.preset = KudaPreset::Genki;
    opts.hz = Some(220.0);
    opts.mucosal_ring = Some(true);
    opts.mucosal_drive = Some(1.32);
    opts.chest_body = Some(1.28);
    opts.uta_hz = Some(cue.melody_for(spoken_kana));

    match cue {
        BandCue::Rimshot => {
            opts.uta_portamento_sec = 0.012;
            opts.rate = Some(0.80);
            opts.pau_s = 0.07;
            opts.smile = Some(0.68);
            opts.rd_base = Some(1.18);
            opts.scoop = Some(0.75);
            opts.flute_vib = Some(0.0);
        }
        BandCue::SadTrombone => {
            // Smooth 85 ms slide-trombone glissando across the descending chromatic fourth.
            opts.uta_portamento_sec = 0.085;
            opts.rate = Some(1.08);
            opts.pau_s = 0.11;
            opts.smile = Some(0.28);
            opts.rd_base = Some(1.52);
            opts.scoop = Some(1.35);
            opts.flute_vib = Some(0.34);
        }
        BandCue::Fanfare => {
            opts.uta_portamento_sec = 0.016;
            opts.rate = Some(0.86);
            opts.pau_s = 0.08;
            opts.smile = Some(0.78);
            opts.rd_base = Some(1.15);
            opts.scoop = Some(0.85);
            opts.flute_vib = Some(0.24);
        }
        BandCue::KoBrass => {
            opts.uta_portamento_sec = 0.018;
            opts.rate = Some(0.84);
            opts.pau_s = 0.07;
            opts.smile = Some(0.72);
            opts.rd_base = Some(1.12);
            opts.scoop = Some(0.90);
            opts.flute_vib = Some(0.22);
        }
        BandCue::WalkOn => {
            opts.uta_portamento_sec = 0.022;
            opts.rate = Some(0.86);
            opts.pau_s = 0.08;
            opts.smile = Some(0.76);
            opts.rd_base = Some(1.22);
            opts.scoop = Some(0.95);
            opts.flute_vib = Some(0.20);
        }
        BandCue::Drumroll => {
            opts.uta_portamento_sec = 0.014;
            opts.rate = Some(0.76);
            opts.pau_s = 0.06;
            opts.smile = Some(0.64);
            opts.rd_base = Some(1.20);
            opts.scoop = Some(0.80);
            opts.flute_vib = Some(0.14);
        }
        BandCue::Outro => {
            opts.uta_portamento_sec = 0.020;
            opts.rate = Some(0.84);
            opts.pau_s = 0.07;
            opts.smile = Some(0.80);
            opts.rd_base = Some(1.16);
            opts.scoop = Some(0.92);
            opts.flute_vib = Some(0.26);
        }
        BandCue::Opener => {
            opts.uta_portamento_sec = 0.018;
            opts.rate = Some(0.84);
            opts.pau_s = 0.06;
            opts.smile = Some(0.84);
            opts.rd_base = Some(1.14);
            opts.scoop = Some(0.94);
            opts.flute_vib = Some(0.28);
        }
        BandCue::Kanedarai => {
            opts.uta_portamento_sec = 0.032;
            opts.rate = Some(0.80);
            opts.pau_s = 0.07;
            opts.smile = Some(0.55);
            opts.rd_base = Some(1.26);
            opts.scoop = Some(1.12);
            opts.flute_vib = Some(0.30);
        }
        BandCue::YoseDebayashi => {
            opts.uta_portamento_sec = 0.016;
            opts.rate = Some(0.88);
            opts.pau_s = 0.06;
            opts.smile = Some(0.82);
            opts.rd_base = Some(1.18);
            opts.scoop = Some(0.88);
            opts.flute_vib = Some(0.22);
        }
        BandCue::QuizJackpot => {
            opts.uta_portamento_sec = 0.015;
            opts.rate = Some(0.86);
            opts.pau_s = 0.06;
            opts.smile = Some(0.88);
            opts.rd_base = Some(1.12);
            opts.scoop = Some(0.96);
            opts.flute_vib = Some(0.30);
        }
        BandCue::VaudevilleCancan => {
            opts.uta_portamento_sec = 0.014;
            opts.rate = Some(0.92);
            opts.pau_s = 0.05;
            opts.smile = Some(0.86);
            opts.rd_base = Some(1.15);
            opts.scoop = Some(0.90);
            opts.flute_vib = Some(0.24);
        }
        BandCue::BestTen => {
            opts.uta_portamento_sec = 0.015;
            opts.rate = Some(0.88);
            opts.pau_s = 0.06;
            opts.smile = Some(0.86);
            opts.rd_base = Some(1.13);
            opts.scoop = Some(0.94);
            opts.flute_vib = Some(0.26);
        }
        BandCue::Kusudama => {
            opts.uta_portamento_sec = 0.018;
            opts.rate = Some(0.86);
            opts.pau_s = 0.06;
            opts.smile = Some(0.90);
            opts.rd_base = Some(1.14);
            opts.scoop = Some(0.96);
            opts.flute_vib = Some(0.28);
        }
        BandCue::Harisen => {
            opts.uta_portamento_sec = 0.012;
            opts.rate = Some(0.92);
            opts.pau_s = 0.05;
            opts.smile = Some(0.76);
            opts.rd_base = Some(1.10);
            opts.scoop = Some(0.95);
            opts.flute_vib = Some(0.18);
        }
        BandCue::BonMawari => {
            opts.uta_portamento_sec = 0.014;
            opts.rate = Some(0.95);
            opts.pau_s = 0.05;
            opts.smile = Some(0.84);
            opts.rd_base = Some(1.16);
            opts.scoop = Some(0.88);
            opts.flute_vib = Some(0.22);
        }
        BandCue::Eyecatch => {
            opts.uta_portamento_sec = 0.018;
            opts.rate = Some(0.88);
            opts.pau_s = 0.06;
            opts.smile = Some(0.90);
            opts.rd_base = Some(1.16);
            opts.scoop = Some(0.88);
            opts.flute_vib = Some(0.28);
        }
        BandCue::RescueSwing => {
            opts.uta_portamento_sec = 0.015;
            opts.rate = Some(0.90);
            opts.pau_s = 0.05;
            opts.smile = Some(0.94);
            opts.rd_base = Some(1.15);
            opts.scoop = Some(0.92);
            opts.flute_vib = Some(0.25);
        }
        BandCue::CurtainCall => {
            opts.uta_portamento_sec = 0.020;
            opts.rate = Some(0.84);
            opts.pau_s = 0.06;
            opts.smile = Some(0.92);
            opts.rd_base = Some(1.18);
            opts.scoop = Some(0.94);
            opts.flute_vib = Some(0.30);
        }
    }
    cue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kuda::{default_speaker_options, synth_utterance_timed};
    use crate::roles::{role_of, Role};

    #[test]
    fn bandmaster_maps_to_guest_role_without_colliding_with_cast_or_mc() {
        assert!(is_house_band(HOUSE_BAND_SPEAKER));
        assert!(is_house_band("生バンド"));
        assert!(is_house_band("ハウスバンド"));
        assert!(!is_house_band("司会"));
        assert!(!is_house_band("Mac"));
        assert!(!is_house_band("PC"));
        assert!(!is_house_band("ぬくみ"));
        assert!(!is_house_band("ロボアンカ"));
        assert!(!is_house_band("コンセントばあちゃん"));
        assert_eq!(role_of(HOUSE_BAND_SPEAKER), Role::Guest);
        assert!(band_env_value_allows(None));
        assert!(band_env_value_allows(Some("1")));
        assert!(!band_env_value_allows(Some("0")));
        assert!(!band_env_value_allows(Some("off")));
    }

    #[test]
    fn all_band_cues_synthesize_pitched_kuda_tts_with_lip_sync() {
        let all = [
            BandCue::Rimshot,
            BandCue::SadTrombone,
            BandCue::Fanfare,
            BandCue::KoBrass,
            BandCue::WalkOn,
            BandCue::Drumroll,
            BandCue::Outro,
            BandCue::Opener,
            BandCue::Kanedarai,
            BandCue::YoseDebayashi,
            BandCue::QuizJackpot,
            BandCue::VaudevilleCancan,
            BandCue::BestTen,
            BandCue::Kusudama,
            BandCue::Harisen,
            BandCue::BonMawari,
            BandCue::Eyecatch,
            BandCue::RescueSwing,
            BandCue::CurtainCall,
        ];
        let mut sad_pcm = Vec::new();
        let mut fanfare_pcm = Vec::new();
        for cue in all {
            let (sub, kana, _en) = cue.canonical_line();
            assert_eq!(BandCue::infer("", sub, kana), cue);
            let mut opts = default_speaker_options(HOUSE_BAND_SPEAKER);
            let resolved = configure_kuda_options(&mut opts, cue.as_str(), sub, kana);
            assert_eq!(resolved, cue);
            assert!(opts.flat_hz.is_none(), "flat_hz must be None so uta_hz sings");
            assert!(opts.uta_hz.as_ref().is_some_and(|u| !u.is_empty()));

            let timed = synth_utterance_timed(kana, &opts, &[]).expect("kuda TTS band sting");
            assert_eq!(timed.sr, 24_000);
            assert!(timed.pcm.len() > 6_000, "{cue:?} too short: {}", timed.pcm.len());
            let peak = timed.pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            assert!(peak > 1_500, "{cue:?} must produce audible brass/scat level");
            assert!(!timed.mouth.is_empty(), "{cue:?} must emit MouthSpan lip-sync");
            if cue == BandCue::SadTrombone {
                sad_pcm = timed.pcm;
            } else if cue == BandCue::Fanfare {
                fanfare_pcm = timed.pcm;
            }
        }
        assert_ne!(sad_pcm, fanfare_pcm, "distinct band cues must render distinct waveforms");
    }
}
