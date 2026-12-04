//! Who is speaking, as a stage role, and the per-speaker mouth switch.
//!
//! Three characters can talk on screen and each mouth must move only on its own lines:
//!
//! * `ぬくみ` → [`Role::Maru3`]: the simple three-circle ぬくみ on the centre stage.
//! * `ロボアンカ` (or anything with `ロボ`) → [`Role::Robo`].
//! * `司会` → [`Role::Mc`]: the Rust outfit ぬくみ in the right column (着替えぬくみ, the MC).
//!
//! The MC name must not contain `ぬくみ`; older code matches that substring for the centre ぬくみ
//! and for her voice. `司会ぬくみ` / `着替えぬくみ` are still read as the MC, because MC is
//! checked first here. Empty speaker (between lines) and `局` are [`Role::Station`]; any other
//! name is a summoned [`Role::Guest`].
//!
//! Kill switch (`MOUTH_SPLIT=0` at start, or the file `<work>/mouth_split.off`, checked about
//! once a second): the old single mouth comes back. The Rust ぬくみ then moves her mouth on
//! `ぬくみ` lines together with the centre ぬくみ, and `司会` lines move both of them.
//!
//! Manzai cast: the two local-LLM comedians speak under their own on-air names (defaults
//! [`DEFAULT_ROBO_NAME`] `PC` drawn as ロボアンカ, [`DEFAULT_MARU3_NAME`] `Mac` drawn as the centre ぬくみ).
//! Those names deliberately contain neither `ロボ` nor `ぬくみ`, so they are mapped here through a
//! small cast table: the defaults are always known, and each spool line's `role` field registers
//! its speaker name ([`register_cast`]) so renamed comedians keep the right mouth and voice.
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

/// The MC speaker name written by the manzai orchestrator and the templates.
pub const MC_NAME: &str = "司会";
/// Default on-air name of the PC comedian (drawn and voiced as ロボアンカ). No stage name: just `PC`.
pub const DEFAULT_ROBO_NAME: &str = "PC";
/// Default on-air name of the Mac comedian (drawn and voiced as the centre ぬくみ). Just `Mac`.
pub const DEFAULT_MARU3_NAME: &str = "Mac";

static CAST: RwLock<Vec<(String, Role)>> = RwLock::new(Vec::new());
const CAST_MAX: usize = 16;

/// Remember that `name` is drawn/voiced as `role` (manzai comedians only: Robo / Maru3).
pub fn register_cast(name: &str, role: Role) {
    let name = name.trim();
    if name.is_empty() || !matches!(role, Role::Robo | Role::Maru3) {
        return;
    }
    if let Ok(mut cast) = CAST.write() {
        if let Some(e) = cast.iter_mut().find(|(n, _)| n == name) {
            e.1 = role;
            return;
        }
        if cast.len() >= CAST_MAX {
            cast.remove(0);
        }
        cast.push((name.to_string(), role));
    }
}

/// Role of a manzai comedian's on-air name, if it is one.
/// Every known comedian stage name (defaults + registered), longest first.
pub fn cast_names() -> Vec<String> {
    let mut v = vec![DEFAULT_ROBO_NAME.to_string(), DEFAULT_MARU3_NAME.to_string()];
    if let Ok(c) = CAST.read() {
        for (n, _) in c.iter() {
            if !v.contains(n) {
                v.push(n.clone());
            }
        }
    }
    v.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
    v
}

pub fn cast_role(name: &str) -> Option<Role> {
    let name = name.trim();
    if name == DEFAULT_ROBO_NAME {
        return Some(Role::Robo);
    }
    if name == DEFAULT_MARU3_NAME {
        return Some(Role::Maru3);
    }
    CAST.read()
        .ok()
        .and_then(|c| c.iter().find(|(n, _)| n == name).map(|(_, r)| *r))
}

/// The legacy speaker name whose voice a speaker uses (`ロボアンカ` / `ぬくみ` for the manzai
/// comedians, the name itself otherwise).
pub fn voice_key(speaker: &str) -> &str {
    match cast_role(speaker) {
        Some(Role::Robo) => "ロボアンカ",
        Some(Role::Maru3) => "ぬくみ",
        _ => speaker,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Centre-stage three-circle ぬくみ (`ぬくみ`).
    Maru3,
    /// ロボアンカ.
    Robo,
    /// Right-column Rust ぬくみ, the MC (`司会`).
    Mc,
    /// Summoned guest (any other name).
    Guest,
    /// Nobody / the station itself (empty speaker, `局`).
    Station,
}

/// Map a speaker name to its stage role. MC first, so `司会ぬくみ` is not read as the centre ぬくみ.
pub fn role_of(speaker: &str) -> Role {
    let s = speaker.trim();
    if let Some(r) = cast_role(s) {
        return r;
    }
    if s.is_empty() || s == "局" {
        Role::Station
    } else if s.contains(MC_NAME) || s == "着替えぬくみ" {
        Role::Mc
    } else if s.contains("ロボ") {
        Role::Robo
    } else if s.contains("ぬくみ") {
        Role::Maru3
    } else {
        Role::Guest
    }
}

/// Which mouths move for the line on air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mouths {
    /// Centre ぬくみ is the active (lit, mouth-moving) actor.
    pub maru3: bool,
    pub robo: bool,
    pub guest: bool,
    /// The Rust ぬくみ (right column) follows this line's voice.
    pub mc: bool,
}

/// Mouth routing for `role`. With `split` off this is the old behaviour (one ぬくみ mouth).
pub fn mouths_for(role: Role, split: bool) -> Mouths {
    let legacy_nukumi = matches!(role, Role::Maru3 | Role::Station | Role::Mc);
    if split {
        Mouths {
            maru3: matches!(role, Role::Maru3 | Role::Station),
            robo: role == Role::Robo,
            guest: role == Role::Guest,
            mc: role == Role::Mc,
        }
    } else {
        Mouths {
            maru3: legacy_nukumi,
            robo: role == Role::Robo,
            guest: role == Role::Guest,
            mc: legacy_nukumi,
        }
    }
}

static OFF_FILE: OnceLock<PathBuf> = OnceLock::new();

/// Where the live kill-switch file lives (`<work>/mouth_split.off`).
pub fn set_mouth_split_off_file(path: PathBuf) {
    let _ = OFF_FILE.set(path);
}

/// `MOUTH_SPLIT=0` (or off/false/no) at start keeps the old single mouth for the whole run.
pub fn mouth_split_env_allows() -> bool {
    match std::env::var("MOUTH_SPLIT") {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"),
        Err(_) => true,
    }
}

/// Env allows it and the off file is absent. Cheap enough for a once-a-second check.
pub fn mouth_split_on_now() -> bool {
    mouth_split_env_allows() && !OFF_FILE.get().is_some_and(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_from_names() {
        assert_eq!(role_of("司会"), Role::Mc);
        assert_eq!(role_of("司会ぬくみ"), Role::Mc);
        assert_eq!(role_of("着替えぬくみ"), Role::Mc);
        assert_eq!(role_of("ぬくみ"), Role::Maru3);
        assert_eq!(role_of("ロボアンカ"), Role::Robo);
        assert_eq!(role_of("ロボ"), Role::Robo);
        assert_eq!(role_of(""), Role::Station);
        assert_eq!(role_of(" 局 "), Role::Station);
        assert_eq!(role_of("デ量"), Role::Guest);
        // Manzai comedians: plain `PC` / `Mac`, matched exactly (no substring), so nothing else
        // that merely mentions a PC or a Mac turns into ロボアンカ / ぬくみ.
        assert_eq!(role_of("PC"), Role::Robo);
        assert_eq!(role_of(" Mac "), Role::Maru3);
        assert_eq!(voice_key("PC"), "ロボアンカ");
        assert_eq!(voice_key("Mac"), "ぬくみ");
        assert_eq!(role_of("MacBook"), Role::Guest);
        assert_eq!(role_of("PC98"), Role::Guest);
        assert_eq!(role_of("mac"), Role::Guest);
        assert_eq!(role_of("省エネ電球"), Role::Guest);
    }

    #[test]
    fn split_routes_each_mouth_to_its_own_role() {
        let mc = mouths_for(Role::Mc, true);
        assert!(mc.mc && !mc.maru3 && !mc.robo && !mc.guest);
        let m3 = mouths_for(Role::Maru3, true);
        assert!(m3.maru3 && !m3.mc);
        let r = mouths_for(Role::Robo, true);
        assert!(r.robo && !r.mc && !r.maru3);
        let idle = mouths_for(Role::Station, true);
        assert!(idle.maru3 && !idle.mc);
    }

    #[test]
    fn kill_switch_restores_single_nukumi_mouth() {
        let m3 = mouths_for(Role::Maru3, false);
        assert!(m3.maru3 && m3.mc);
        let mc = mouths_for(Role::Mc, false);
        assert!(mc.maru3 && mc.mc && !mc.guest);
        let r = mouths_for(Role::Robo, false);
        assert!(r.robo && !r.mc);
    }

    #[test]
    fn manzai_cast_names_map_to_their_drawn_characters() {
        for n in [DEFAULT_ROBO_NAME, DEFAULT_MARU3_NAME] {
            assert!(!n.contains("ロボ") && !n.contains("ぬくみ") && !n.contains(MC_NAME));
        }
        assert_eq!(role_of(DEFAULT_ROBO_NAME), Role::Robo);
        assert_eq!(role_of(DEFAULT_MARU3_NAME), Role::Maru3);
        assert_eq!(voice_key(DEFAULT_ROBO_NAME), "ロボアンカ");
        assert_eq!(voice_key(DEFAULT_MARU3_NAME), "ぬくみ");
        assert_eq!(role_of("テスト芸人ぱぴぷ"), Role::Guest);
        register_cast("テスト芸人ぱぴぷ", Role::Robo);
        assert_eq!(role_of("テスト芸人ぱぴぷ"), Role::Robo);
        register_cast("テスト芸人ぱぴぷ", Role::Maru3);
        assert_eq!(role_of("テスト芸人ぱぴぷ"), Role::Maru3);
        // Only comedian roles can be registered.
        register_cast("テストかかし", Role::Mc);
        assert_eq!(role_of("テストかかし"), Role::Guest);
        assert_eq!(voice_key("ゲストさん"), "ゲストさん");
    }
}
