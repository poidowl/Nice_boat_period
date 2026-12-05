//! T-43 avatar transform: partner take -> sprite, kai-style mouth, revert rule, off switch, no per-frame work.
use super::*;
use crate::fuse::AirState;
use crate::selfportrait::{Panel, AVATAR_MIN_ELEMS};
use crate::stage::{StageWorld, FRAME_BYTES};
use std::sync::Arc;

fn span(a: u32, b: u32, shape: &'static str, depth: f32) -> MouthSpan {
    MouthSpan { start_ms: a, end_ms: b, shape, depth }
}

/// A drawing that follows the pipeline's SPEC for `who`'s body (body, head/eyes, and the drawn mouth).
fn drawing(who: Who, n_extra: usize) -> Vec<String> {
    let mut v = Vec::new();
    match who {
        Who::Mac => {
            v.push(r##"<rect x="8" y="6" width="224" height="176" rx="38" ry="38" fill="#E2E6EC"/>"##.to_string());
            v.push(r##"<rect x="28" y="22" width="184" height="104" rx="15" ry="15" fill="#1E222A"/>"##.to_string());
            v.push(r##"<circle cx="86" cy="64" r="10" fill="#E8ECF0"/>"##.to_string());
            v.push(r##"<circle cx="154" cy="64" r="10" fill="#E8ECF0"/>"##.to_string());
            v.push(r##"<rect x="96" y="94" width="48" height="5" rx="2" ry="2" fill="#C8CED6"/>"##.to_string());
        }
        Who::Pc => {
            v.push(r##"<rect x="12" y="8" width="176" height="314" rx="20" ry="20" fill="#2A4FA8"/>"##.to_string());
            v.push(r##"<rect x="28" y="40" width="144" height="200" rx="14" ry="14" fill="#10131A"/>"##.to_string());
            v.push(r##"<circle cx="70" cy="110" r="12" fill="#38BDF8"/>"##.to_string());
            v.push(r##"<circle cx="130" cy="110" r="12" fill="#38BDF8"/>"##.to_string());
            v.push(r##"<rect x="74" y="148" width="56" height="6" rx="3" ry="3" fill="#FACC15"/>"##.to_string());
        }
    }
    for i in 0..n_extra {
        let x = 30 + (i as i32 * 9) % 120;
        v.push(format!(r##"<circle cx="{x}" cy="190" r="4" fill="#A3E635"/>"##));
    }
    v
}

fn ev_start(who: &str, seg: &str, vb: &str, subject: &str) -> String {
    format!("{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"{vb}\", \"subject\": \"{subject}\", \"label_ja\": \"\", \"label_en\": \"\"}}")
}
fn ev_line(who: &str, seg: &str, text: &str) -> String {
    format!("{{\"t\": \"line\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"text\": \"{}\"}}", text.replace('\\', "\\\\").replace('"', "\\\""))
}
fn ev_end(who: &str, seg: &str, ok: bool) -> String {
    format!("{{\"t\": \"end\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"ok\": {ok}, \"lines\": 9}}")
}

/// Run one take through the panel and return the avatar commands it produced.
fn take(p: &mut Panel, drawer: &str, vb: &str, subject: &str, body: &[String], ok: bool) -> Vec<AvatarCmd> {
    let seg = format!("{drawer}-{subject}");
    p.apply_event(&ev_start(drawer, &seg, vb, subject));
    for l in body {
        p.apply_event(&ev_line(drawer, &seg, l));
    }
    p.apply_event(&ev_end(drawer, &seg, ok));
    p.take_avatar_cmds()
}

fn install_cmd(who: Who) -> AvatarCmd {
    let mut p = Panel::new();
    let (drawer, vb, subj) = match who {
        Who::Pc => ("Mac", "200 330", "portrait of PC"),
        Who::Mac => ("PC", "240 210", "portrait of Mac"),
    };
    let cmds = take(&mut p, drawer, vb, subj, &drawing(who, 10), true);
    cmds.into_iter().find(|c| matches!(c, AvatarCmd::Install { .. })).expect("a clean partner portrait installs")
}

// ---------------------------------------------------------------------------------------------- panel -> cmds

#[test]
fn a_clean_partner_portrait_installs_on_the_portrayed_figure() {
    let mut p = Panel::new();
    let cmds = take(&mut p, "Mac", "200 330", "portrait of PC", &drawing(Who::Pc, 10), true);
    assert!(matches!(cmds[0], AvatarCmd::TakeStart { drawer: Who::Mac, own_portrait: false }), "{cmds:?}");
    assert!(matches!(&cmds[1], AvatarCmd::Install { figure: Who::Pc, vb: (200, 330), elems, .. } if elems.len() >= AVATAR_MIN_ELEMS));
    assert_eq!(cmds.len(), 2);
    // The other direction.
    let cmds = take(&mut p, "PC", "240 210", "portrait of Mac", &drawing(Who::Mac, 10), true);
    assert!(matches!(&cmds[1], AvatarCmd::Install { figure: Who::Mac, vb: (240, 210), .. }), "{cmds:?}");
}

#[test]
fn only_clean_complete_partner_portraits_transform() {
    let mut p = Panel::new();
    // The writer did not finish (ok:false), too few shapes, a free canvas, a self-portrait, a text show: no install.
    let none = |cmds: Vec<AvatarCmd>| !cmds.iter().any(|c| matches!(c, AvatarCmd::Install { .. }));
    assert!(none(take(&mut p, "Mac", "200 330", "portrait of PC", &drawing(Who::Pc, 10), false)));
    assert!(none(take(&mut p, "Mac", "200 330", "portrait of PC", &drawing(Who::Pc, 0), true)), "5 shapes is a stub");
    assert!(none(take(&mut p, "Mac", "240 240", "portrait of PC", &drawing(Who::Pc, 10), true)), "wrong canvas");
    assert!(none(take(&mut p, "Mac", "240 210", "self-portrait", &drawing(Who::Mac, 10), true)));
    assert!(none(take(&mut p, "Mac", "240 240", "luck oracle", &[], true)));
    assert!(none(take(&mut p, "Mac", "240 240", "comment roulette", &drawing(Who::Pc, 10), true)));
}

#[test]
fn a_take_that_trips_the_fuse_never_installs_and_still_fires_nice_boat() {
    let mut p = Panel::new();
    p.apply_event(&ev_start("Mac", "s", "200 330", "portrait of PC"));
    for l in drawing(Who::Pc, 10) {
        p.apply_event(&ev_line("Mac", "s", &l));
    }
    // The same trip the panel's own tests use: a namespace URL line.
    let r = p.apply_event(&ev_line("Mac", "s", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 330">"#));
    assert!(r.is_some(), "the fuse is unchanged: NICE_BOAT");
    p.apply_event(&ev_end("Mac", "s", true));
    assert!(!p.take_avatar_cmds().iter().any(|c| matches!(c, AvatarCmd::Install { .. })));
}

#[test]
fn own_portrait_start_is_flagged_for_the_revert() {
    let mut p = Panel::new();
    let cmds = take(&mut p, "PC", "200 330", "self-portrait", &drawing(Who::Pc, 10), true);
    assert!(matches!(cmds[0], AvatarCmd::TakeStart { drawer: Who::Pc, own_portrait: true }), "{cmds:?}");
}

// ---------------------------------------------------------------------------------------------- mouth

#[test]
fn kai_style_mouth_follows_the_vowel_table_with_a_lead() {
    let spans = [span(0, 200, "a", 1.0), span(200, 400, "i", 1.0), span(400, 500, "n", 1.0), span(500, 700, "o", 0.5)];
    // 45 ms lead: at t=160 we are already reading 205 ms = "i".
    assert_eq!(mouth_target(true, &spans, Some(100), 0.0), 1.0);
    assert_eq!(mouth_target(true, &spans, Some(160), 0.0), 0.35);
    assert_eq!(mouth_target(true, &spans, Some(380), 0.0), 0.0, "ん closes");
    assert!((mouth_target(true, &spans, Some(560), 0.0) - 0.4).abs() < 1e-6, "お x depth .5");
    // Past the last span plus the 120 ms tail: closed. Not speaking: closed whatever the timeline says.
    assert_eq!(mouth_target(true, &spans, Some(900), 0.0), 0.0);
    assert_eq!(mouth_target(false, &spans, Some(100), 0.9), 0.0);
    // No timeline: the volume opens it.
    assert_eq!(mouth_target(true, &[], None, 0.0), 0.0);
    assert!(mouth_target(true, &[], None, 0.5) > 0.5);
    assert_eq!(mouth_target(true, &[], None, 2.0), 1.0);
}

// ---------------------------------------------------------------------------------------------- state

#[test]
fn rasterised_once_however_many_frames() {
    let mut av = Avatars::default();
    av.apply(install_cmd(Who::Pc));
    let mut buf = vec![0u8; FRAME_BYTES];
    for _ in 0..60 {
        assert!(av.draw(&mut buf, Who::Pc, 640, 268, 0.9, 255, 0.0));
    }
    assert_eq!(av.rasterised, 1, "one raster per install, then only blits");
    assert!(!av.draw(&mut buf, Who::Mac, 640, 268, 1.0, 255, 0.0), "the other figure is untouched");
}

#[test]
fn reverts_on_the_owners_next_self_portrait() {
    let mut av = Avatars::default();
    av.apply(install_cmd(Who::Pc));
    av.apply(install_cmd(Who::Mac));
    av.apply(AvatarCmd::TakeStart { drawer: Who::Mac, own_portrait: true });
    assert!(!av.has(Who::Mac), "Mac's own self-portrait brings the real Mac back");
    assert!(av.has(Who::Pc), "PC's figure is not Mac's to revert");
    av.apply(AvatarCmd::TakeStart { drawer: Who::Pc, own_portrait: true });
    assert!(!av.any());
}

#[test]
fn reverts_after_keep_takes_further_take_starts() {
    let mut av = Avatars::default();
    av.apply(install_cmd(Who::Pc));
    for i in 0..KEEP_TAKES {
        assert!(av.has(Who::Pc), "still transformed before take start #{i}");
        av.apply(AvatarCmd::TakeStart { drawer: Who::Mac, own_portrait: false });
    }
    assert!(!av.has(Who::Pc));
    // A new install restarts the count.
    av.apply(install_cmd(Who::Pc));
    av.apply(AvatarCmd::TakeStart { drawer: Who::Pc, own_portrait: false });
    assert!(av.has(Who::Pc));
}

#[test]
fn the_switch_reads_env_values() {
    assert!(env_value_allows(None));
    assert!(env_value_allows(Some("1")));
    for off in ["0", "off", "FALSE", " no "] {
        assert!(!env_value_allows(Some(off)), "{off}");
    }
}

// ---------------------------------------------------------------------------------------------- on stage

fn render(world: &mut StageWorld, speaker: &str, frames: std::ops::Range<u64>, spans: &[MouthSpan], lip_t0: u32) -> Vec<u8> {
    let mut buf = vec![0u8; FRAME_BYTES];
    for f in frames {
        let lip = (!spans.is_empty()).then(|| (Arc::new(spans.to_vec()), lip_t0 + (f as u32) * 33));
        let level = if lip.is_some() { 0.7 } else { 0.0 };
        world.set_lip(lip);
        world.step_and_render(&mut buf, AirState::Live, f, speaker, level, &crate::stage::SceneCue::default(), None, crate::stage::OTHER_LINE_BRAIN);
    }
    buf
}

fn px(buf: &[u8], x: i32, y: i32) -> [u8; 3] {
    let i = (y as usize * crate::stage::WIDTH + x as usize) * 3;
    [buf[i], buf[i + 1], buf[i + 2]]
}

#[test]
fn the_pc_figure_is_replaced_by_the_drawing_and_its_mouth_opens_on_its_own_lines() {
    let mut world = StageWorld::new();
    world.avatars.apply(install_cmd(Who::Pc));
    let long_a = [span(0, 60_000, "a", 1.0)];
    let speak = render(&mut world, "ロボアンカ", 1..20, &long_a, 0);
    // Where the PC canvas point (100, 60) lands: the stage anchor is the camera-relative PC mark.
    let k = 0.9f32;
    let (rx, ry) = crate::stage::pc_anchor(&world);
    let ox = rx - (100.0 * k).round() as i32;
    let oy = ry - (126.0 * k).round() as i32;
    let at = |cx: f32, cy: f32| ((ox as f32 + cx * k) as i32, (oy as f32 + cy * k) as i32);
    let (bx, by) = at(20.0, 30.0);
    assert_eq!(px(&speak, bx, by), [0x2A, 0x4F, 0xA8], "the body is the drawn blue case, not the procedural PC");
    // The jaw is open: the dark interior sits in the mouth box (centre of the canvas box 74..130, 148..154+).
    let (mx, my) = at(102.0, 160.0);
    assert_eq!(px(&speak, mx, my), [0x5a, 0x14, 0x20], "あ opens the mouth");
    // Silent frames (no sound on the line): the drawn bar, closed, no interior.
    let mut world2 = StageWorld::new();
    world2.avatars.apply(install_cmd(Who::Pc));
    let quiet = render(&mut world2, "ロボアンカ", 1..20, &[], 0);
    assert_eq!(pc_anchor_of(&world2), pc_anchor_of(&world));
    let (qx, qy) = at(102.0, 150.0);
    assert_eq!(px(&quiet, qx, qy), [0xFA, 0xCC, 0x15], "closed jaw: the drawn bar");
}

fn pc_anchor_of(w: &StageWorld) -> (i32, i32) {
    crate::stage::pc_anchor(w)
}

#[test]
fn off_switch_and_expiry_bring_back_the_procedural_figures() {
    let mut on = StageWorld::new();
    on.avatars.apply(install_cmd(Who::Pc));
    let a = render(&mut on, "ロボアンカ", 1..6, &[], 0);
    let mut off = StageWorld::new();
    off.avatars.apply(install_cmd(Who::Pc));
    off.set_avatar_on_for_test(false);
    let b = render(&mut off, "ロボアンカ", 1..6, &[], 0);
    let mut plain = StageWorld::new();
    let c = render(&mut plain, "ロボアンカ", 1..6, &[], 0);
    assert_ne!(a, b, "transform changes the picture");
    assert_eq!(b, c, "switched off = byte-identical to a stage that never had an avatar");
}

/// Preview PNGs/PPMs (offline): AVATAR_PREVIEW_DIR out, AVATAR_SAMPLE_DIR holds mac_*.svg / pc_*.svg.
#[test]
#[ignore]
fn dump_avatar_previews() {
    let (Ok(out), Ok(samples)) = (std::env::var("AVATAR_PREVIEW_DIR"), std::env::var("AVATAR_SAMPLE_DIR")) else { return };
    std::fs::create_dir_all(&out).unwrap();
    let open = [span(0, 60_000, "a", 1.0)];
    for (who, drawer, vb, subj, file, speaker) in [
        (Who::Pc, "Mac", "200 330", "portrait of PC", "pc_1.svg", "ロボアンカ"),
        (Who::Mac, "PC", "240 210", "portrait of Mac", "mac_1.svg", "ぬくみ"),
    ] {
        let svg = std::fs::read_to_string(format!("{samples}/{file}")).unwrap();
        let body: Vec<String> = svg.lines().map(|s| s.to_string()).collect();
        let mut p = Panel::new();
        let cmds = take(&mut p, drawer, vb, subj, &body, true);
        let cmd = cmds.into_iter().find(|c| matches!(c, AvatarCmd::Install { .. })).expect("sample installs");
        let tag = if who == Who::Pc { "pc" } else { "mac" };
        let shot = |name: &str, world: &mut StageWorld, spans: &[MouthSpan]| {
            let buf = render(world, speaker, 1..24, spans, 0);
            let mut o = format!("P6\n{} {}\n255\n", crate::stage::WIDTH, crate::stage::HEIGHT).into_bytes();
            o.extend_from_slice(&buf);
            std::fs::write(format!("{out}/{tag}_{name}.ppm"), o).unwrap();
        };
        shot("normal", &mut StageWorld::new(), &[]);
        let mut w = StageWorld::new();
        w.avatars.apply(cmd.clone());
        shot("transformed_closed", &mut w, &[]);
        let mut w = StageWorld::new();
        w.avatars.apply(cmd);
        shot("transformed_open", &mut w, &open);
    }
}
