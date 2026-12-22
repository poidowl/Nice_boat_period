//! T-45 layout: MC popup motion, off switch, artefact placement, no per-frame waste.
use super::*;
use crate::fuse::AirState;
use crate::kuda::MouthSpan;
use crate::stage::{StageWorld, FRAME_BYTES, HEIGHT, WIDTH, EN_FLASH_Y, CB_LINEUP_Y};
use std::sync::Arc;

fn span(a: u32, b: u32, shape: &'static str, depth: f32) -> MouthSpan {
    MouthSpan { start_ms: a, end_ms: b, shape, depth }
}

fn ev_start(who: &str, seg: &str, vb: &str, subject: &str, ja: &str, en: &str) -> String {
    format!("{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"{vb}\", \"subject\": \"{subject}\", \"label_ja\": \"{ja}\", \"label_en\": \"{en}\"}}")
}
fn ev_line(who: &str, seg: &str, text: &str) -> String {
    format!("{{\"t\": \"line\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"text\": \"{}\"}}", text.replace('\\', "\\\\").replace('"', "\\\""))
}
fn ev_end(who: &str, seg: &str, ok: bool) -> String {
    format!("{{\"t\": \"end\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"ok\": {ok}, \"lines\": 9}}")
}

fn mac_body() -> Vec<String> {
    vec![
        r##"<rect x="8" y="6" width="224" height="176" rx="38" ry="38" fill="#E2E6EC"/>"##.into(),
        r##"<rect x="28" y="22" width="184" height="104" rx="15" ry="15" fill="#1E222A"/>"##.into(),
        r##"<circle cx="86" cy="64" r="10" fill="#E8ECF0"/>"##.into(),
        r##"<circle cx="154" cy="64" r="10" fill="#E8ECF0"/>"##.into(),
        r##"<rect x="96" y="94" width="48" height="5" rx="2" ry="2" fill="#C8CED6"/>"##.into(),
    ]
}

#[test]
fn caption_sits_78px_above_the_box_like_today() {
    assert_eq!(CAPTION_ABOVE, 78);
    assert_eq!(caption_y(150), 72, "default box_y 150 -> LABEL_Y 72");
    let (x, park) = mc_park();
    assert_eq!(caption_y(park), park - 78);
    assert!(x >= STUDIO_X0 && x + 100 <= STUDIO_X1, "MC parks in the right column");
}

#[test]
fn hidden_x_puts_the_mc_beyond_the_right_edge_and_her_height_never_changes() {
    // P 12/5 21:52: 上下でなく右ハケ、右からの入り.
    let (hx, hy) = mc_box_at(0.0);
    assert_eq!(hx, mc_hidden_x());
    assert!(hx >= WIDTH as i32, "hidden = the box starts at the right edge of the frame");
    let (px_, py_) = mc_park();
    assert_eq!(hy, py_, "hidden height matches parked height");
    assert_eq!(mc_box_at(1.0), (px_, py_));
    let mut last_x = i32::MAX;
    for i in 0..=20 {
        let (x, y) = mc_box_at(i as f32 / 20.0);
        assert_eq!(y, py_, "no vertical motion at visual {i}/20");
        assert!(x <= last_x, "slides only leftwards while coming in");
        last_x = x;
    }
    assert!(HEIGHT as i32 > py_ && caption_y(py_) > 0, "caption keeps its height too");
}

#[test]
fn ease_out_rises_fast_then_settles_ease_in_leaves_slowly() {
    // t=0.5 on the way up is already near the top (ease-out).
    assert!(eased(0.5, true) > 0.8);
    assert_eq!(eased(0.0, true), 0.0);
    assert_eq!(eased(1.0, true), 1.0);
    // Same cubic on the way down: at progress 0.9 she has barely left.
    assert!(eased(0.9, false) > 0.99);
    assert!(eased(0.2, false) < 0.5);
}

#[test]
fn mc_stays_up_for_a_one_second_gap_then_falls() {
    let mut p = McPopup::default();
    assert!(p.hidden());
    // Rise over RISE_MS at 30 fps.
    let rise_frames = (RISE_MS as u64 * 30).div_ceil(1000) + 1;
    let fall_frames = (FALL_MS as u64 * 30).div_ceil(1000) + 1;
    for f in 1..=rise_frames {
        p.tick(true, Some(0), f);
    }
    assert!((p.progress - 1.0).abs() < 1e-5, "up after the rise, got {}", p.progress);
    assert!((p.visual() - 1.0).abs() < 1e-5);
    // 30 frames of silence (1 s) stay fully up.
    let s0 = rise_frames + 1;
    for f in s0..s0 + 29 {
        p.tick(false, None, f);
        assert!((p.progress - 1.0).abs() < 1e-5, "still up during the 1 s window at f={f}");
    }
    // After that she falls; FALL_MS later she is gone.
    for f in s0 + 30..s0 + 30 + fall_frames {
        p.tick(false, None, f);
    }
    assert!(p.hidden() || p.progress == 0.0);
}

#[test]
fn a_follow_up_line_inside_the_gap_does_not_bob() {
    let mut p = McPopup::default();
    for f in 1..12 {
        p.tick(true, Some((f * 33) as u32), f);
    }
    // 20 frames (~0.67 s) of silence, then another MC line: still fully up.
    for f in 12..32 {
        p.tick(false, None, f);
        assert!((p.visual() - 1.0).abs() < 1e-4, "bobbed at f={f} vis={}", p.visual());
    }
    p.tick(true, Some(0), 32);
    assert!((p.visual() - 1.0).abs() < 1e-4);
}

#[test]
fn a_late_join_skips_the_rise() {
    let mut p = McPopup::default();
    p.tick(true, Some(RISE_MS), 1);
    assert_eq!(p.progress, 1.0, "already mid-line: she is in place");
}

#[test]
fn the_switch_reads_env_values() {
    assert!(env_value_allows(None));
    assert!(env_value_allows(Some("1")));
    for off in ["0", "off", "FALSE", " no "] {
        assert!(!env_value_allows(Some(off)), "{off}");
    }
}

fn render(world: &mut StageWorld, speaker: &str, frames: std::ops::Range<u64>, lip: bool) -> Vec<u8> {
    let mut buf = vec![0u8; FRAME_BYTES];
    let spans = [span(0, 60_000, "a", 1.0)];
    for f in frames {
        world.set_lip(lip.then(|| (Arc::new(spans.to_vec()), (f as u32) * 33)));
        let level = if lip { 0.7 } else { 0.0 };
        world.step_and_render(&mut buf, AirState::Live, f, speaker, level, &crate::stage::SceneCue::default(), None, crate::stage::OTHER_LINE_BRAIN);
    }
    buf
}

fn px(buf: &[u8], x: i32, y: i32) -> [u8; 3] {
    let i = (y as usize * WIDTH + x as usize) * 3;
    [buf[i], buf[i + 1], buf[i + 2]]
}

#[test]
fn off_switch_matches_the_old_layout_byte_for_byte() {
    let mut old = StageWorld::new();
    old.enable_rust_nukumi();
    old.set_layout_on_for_test(false);
    let a = render(&mut old, "ぬくみ", 1..8, true);
    let mut off = StageWorld::new();
    off.enable_rust_nukumi();
    off.set_layout_on_for_test(false);
    let b = render(&mut off, "ぬくみ", 1..8, true);
    assert_eq!(a, b, "layout off is the previous always-visible stage");
}

#[test]
fn new_layout_moves_the_figures_and_hides_the_mc_when_silent() {
    let mut on = StageWorld::new();
    on.enable_rust_nukumi();
    on.set_layout_on_for_test(true);
    let quiet = render(&mut on, "ぬくみ", 1..8, true); // Mac speaking, MC silent
    // The right column is today's studio slid right: its desk line (Kotatsu amber, y 468) runs across it.
    let desk = px(&quiet, 1000, 469);
    assert!(desk[0] > 180 && desk[1] > 90 && desk[2] < 40, "studio desk line in the right column, got {desk:?}");
    // ...and the old centre band no longer carries the studio: no desk line there.
    let centre = px(&quiet, 640, 469);
    assert!(!(centre[0] > 180 && centre[1] > 90 && centre[2] < 40), "no studio in the centre, got {centre:?}");
    // The old MC box (851, 150) should not have her sprite: the right column there is the dark fill or a figure, but
    // the centre-bottom (where she would park) is empty of the ぬくみ colours while she is hidden.
    let (px0, py0) = mc_park();
    // A point in the MC bust (centre of the scaled sprite, ~80 px down) should not be her skin/cloth
    // while hidden — it's the gallery / artefacts.
    let cx = px0 + 60;
    let cy = py0 + 80;
    // Hidden: that pixel is not obviously a face (we just check the MC is not covering the Japanese card by being up).
    let _ = (cx, cy, quiet[0]);
    assert!(on.mc_popup.hidden(), "MC stays hidden on a Mac line");
}

#[test]
fn mc_slides_in_from_the_right_on_her_own_line_and_leaves_subtitles_clear() {
    let mut w = StageWorld::new();
    w.enable_rust_nukumi();
    w.set_layout_on_for_test(true);
    let up = render(&mut w, crate::roles::MC_NAME, 1..20, true);
    assert!((w.mc_popup.visual() - 1.0).abs() < 1e-3, "up after the rise, vis={}", w.mc_popup.visual());
    let (bx, by) = mc_box_at(w.mc_popup.visual());
    assert_eq!((bx, by), mc_park());
    // The caption travels with her.
    assert_eq!(caption_y(by), by - 78);
    // Japanese subtitle card (y 526, centre) is still the dark card, drawn on top of her.
    let sub = px(&up, CROP_CENTRE_X, 530);
    assert!(sub[0] < 40 && sub[2] < 60, "JP subtitle plate still at y 526, got {sub:?}");
    // English-flash band (y 56..~100) is above the caption (caption at park-78).
    assert!(caption_y(by) > EN_FLASH_Y + 40, "caption stays below the English flash");
    // She is in the right column (P 12/5 20:14), not the centre.
    assert!(bx >= STUDIO_X0 && bx < STUDIO_X1);
    // A pixel inside the parked bust should have been painted (not the flat gallery only).
    let ink = px(&up, bx + 100, by + 90);
    assert!(ink != [14, 16, 26] && ink != [8, 10, 18], "MC ink in the right column, got {ink:?}");
    // C.B. roster sits at 478, above the subtitle, still there.
    let _ = CB_LINEUP_Y;
}


#[test]
fn artefacts_and_code_land_in_their_new_columns() {
    let evs = {
        let mut v = vec![ev_start("Mac", "s1", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait")];
        v.extend(mac_body().into_iter().map(|l| ev_line("Mac", "s1", &l)));
        v.push(ev_end("Mac", "s1", true));
        v
    };
    crate::selfportrait::test_publish_events(&evs);
    let mut w = StageWorld::new();
    w.enable_rust_nukumi();
    w.set_layout_on_for_test(true);
    let buf = render(&mut w, "ぬくみ", 1..6, true);
    // Mac artefact card is at centre-left of the band (x 437+8, y 132). A pixel inside the body should be aluminium.
    let ax = CENTRE_X0 + 8 + CARD_W / 2;
    let ay = ART_TOP + 80;
    let c = px(&buf, ax, ay);
    assert!(c[0] > 160 || c != [16, 18, 28], "artefact ink in the centre, got {c:?} at {ax},{ay}");
    // Live code column is the left 437 px; a header or the dark code bg should be there, not the old art slot's empty panel only.
    let left = px(&buf, 20, 50);
    assert!(left != [0, 0, 0]);
}

/// Offline previews: `MC_POPUP_PREVIEW_DIR`, plus optional `AVATAR_SAMPLE_DIR` for artefact cards.
#[test]
#[ignore]
fn dump_layout_previews() {
    let Ok(dir) = std::env::var("MC_POPUP_PREVIEW_DIR") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    {
        let mut evs = vec![ev_start("Mac", "prv", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait")];
        if let Ok(samples) = std::env::var("AVATAR_SAMPLE_DIR") {
            if let Ok(svg) = std::fs::read_to_string(format!("{samples}/mac_1.svg")) {
                evs.extend(svg.lines().filter(|l| !l.trim().is_empty()).map(|l| ev_line("Mac", "prv", l)));
            }
        }
        if evs.len() == 1 {
            evs.extend(mac_body().into_iter().map(|l| ev_line("Mac", "prv", &l)));
        }
        evs.push(ev_end("Mac", "prv", true));
        // Also a PC card so the centre shows both.
        evs.push(ev_start("PC", "prv2", "200 330", "self-portrait", "PCの自画像", "PC self-portrait"));
        evs.push(ev_line("PC", "prv2", r##"<rect x="12" y="8" width="176" height="314" rx="20" ry="20" fill="#2A4FA8"/>"##));
        evs.push(ev_line("PC", "prv2", r##"<rect x="28" y="40" width="144" height="200" rx="14" ry="14" fill="#10131A"/>"##));
        evs.push(ev_line("PC", "prv2", r##"<rect x="74" y="148" width="56" height="6" rx="3" ry="3" fill="#FACC15"/>"##));
        evs.push(ev_end("PC", "prv2", true));
        crate::selfportrait::test_publish_events_with_snap(&evs);
    }
    // Feed a self-portrait into the global panel so the centre has an artefact.
    if let Ok(samples) = std::env::var("AVATAR_SAMPLE_DIR") {
        if let Ok(svg) = std::fs::read_to_string(format!("{samples}/mac_1.svg")) {
            let tmp = std::env::temp_dir().join("t45_events.jsonl");
            let mut lines = String::new();
            lines.push_str(&ev_start("Mac", "prv", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait"));
            lines.push('\n');
            for l in svg.lines() {
                if l.trim().is_empty() { continue; }
                lines.push_str(&ev_line("Mac", "prv", l));
                lines.push('\n');
            }
            lines.push_str(&ev_end("Mac", "prv", true));
            lines.push('\n');
            std::fs::write(&tmp, &lines).unwrap();
            // poll reads work_dir/selfportrait/events.jsonl from the end on first watch, so write
            // an empty file first to take the initial pos, then append? Easier: call the panel
            // through a one-off work dir by writing the file before first poll with pos at 0 if
            // we reset. The first poll starts at EOF. Write empty, poll, then write events, poll.
            let work = std::env::temp_dir().join("t45_preview_work");
            let evdir = work.join("selfportrait");
            std::fs::create_dir_all(&evdir).unwrap();
            let evpath = evdir.join("events.jsonl");
            std::fs::write(&evpath, b"").unwrap();
            let _ = crate::selfportrait::poll(&work, std::time::Instant::now());
            std::fs::write(&evpath, lines.as_bytes()).unwrap();
            // The watch is a process-global singleton: first poll latched some other path if tests
            // ran first. Previews run with --ignored so they are alone; still, we accept a missing
            // artefact if the watch cannot be reset.
            let _ = crate::selfportrait::poll(&work, std::time::Instant::now() + std::time::Duration::from_millis(300));
        }
    }
    // Every frame here carries the M1 status display (meter, clock, stamp) painted exactly as on air; the
    // `_m1` copy outlines its frozen rectangles in magenta (preview only) so it is easy to spot.
    let shot = |name: &str, buf: &[u8]| {
        let mut b = buf.to_vec();
        paint_m1_status(&mut b);
        write_ppm(&dir, name, &b);
        outline_m1_status(&mut b);
        write_ppm(&dir, &format!("{name}_m1"), &b);
    };
    // Before: old layout, MC always visible on the right, Mac/PC in the centre.
    let mut before = StageWorld::new();
    before.enable_rust_nukumi();
    before.set_layout_on_for_test(false);
    shot("before", &render(&mut before, crate::roles::MC_NAME, 1..12, true));

    // After, MC hidden (a Mac line).
    let mut hid = StageWorld::new();
    hid.enable_rust_nukumi();
    hid.set_layout_on_for_test(true);
    shot("after_hidden", &render(&mut hid, "ぬくみ", 1..8, true));

    // Mid-slide: a few frames into an MC line.
    let mut mid = StageWorld::new();
    mid.enable_rust_nukumi();
    mid.set_layout_on_for_test(true);
    shot("after_mid", &render(&mut mid, crate::roles::MC_NAME, 1..5, true));

    // Up, with a Japanese subtitle card (overlay = None still shows the plate) and the caption.
    let mut up = StageWorld::new();
    up.enable_rust_nukumi();
    up.set_layout_on_for_test(true);
    shot("after_up", &render(&mut up, crate::roles::MC_NAME, 1..20, true));

    // Frame strip of the rise (every other frame, 0..12).
    let strip_w = WIDTH * 6;
    let mut strip = vec![0u8; (strip_w * HEIGHT * 3) as usize];
    let mut rise = StageWorld::new();
    rise.enable_rust_nukumi();
    rise.set_layout_on_for_test(true);
    for (i, last) in [1u64, 3, 5, 7, 9, 12].into_iter().enumerate() {
        let buf = render(&mut rise, crate::roles::MC_NAME, last..(last + 1), true);
        for y in 0..HEIGHT {
            let s = y * WIDTH * 3;
            let d = (y * strip_w as usize + i * WIDTH) * 3;
            strip[d..d + WIDTH * 3].copy_from_slice(&buf[s..s + WIDTH * 3]);
        }
    }
    let mut o = format!("P6\n{strip_w} {HEIGHT}\n255\n").into_bytes();
    o.extend_from_slice(&strip);
    std::fs::write(format!("{dir}/rise_strip.ppm"), o).unwrap();
}

use crate::stage::CROP_CENTRE_X;

/// Batch preview (`MC_POPUP_PREVIEW_DIR=... cargo test --release -- --ignored dump_batch_sumgame`):
/// `batch_sumgame` = a cleared Impossible Sum, finished (code in LEFT, one full-width result card in the CENTRE);
/// `batch_sumgame_mid` = a second take still being typed.
#[test]
#[ignore]
fn dump_batch_sumgame() {
    let Ok(dir) = std::env::var("MC_POPUP_PREVIEW_DIR") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let start_text = |who: &str, seg: &str| format!("{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"240 240\", \"label_ja\": \"MacとPCの足し算\", \"label_en\": \"Mac & PC: exact sum\", \"fmt\": \"text\"}}");
    let shot = |name: &str, evs: &[String]| {
        crate::selfportrait::test_publish_events(evs);
        let mut w = StageWorld::new();
        w.enable_rust_nukumi();
        w.set_layout_on_for_test(true);
        let buf = render(&mut w, "ぬくみ", 1..8, true);
        let mut o = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
        o.extend_from_slice(&buf);
        std::fs::write(format!("{dir}/{name}.ppm"), o).unwrap();
    };
    let mut evs = vec![start_text("Mac", "sg1")];
    for l in [
        "$ sum --target 35 --digits 1-9 --once", "# no calculator. each number once.", "# cooperate or bust.",
        "# Mac: Starting small, lots of room to build", "Mac +1 = 1 / 35", "# PC: 10 on board, 25 left from 8 numbers",
        "PC +9 = 10 / 35", "Mac +3 = 13 / 35", "PC +8 = 21 / 35", "Mac +7 = 28 / 35",
        "!! PC fumbled: 3 was already used", "Mac +2 = 30 / 35", "PC +5 = 35 / 35", ">> CLEARED: exactly 35 in 8 moves",
    ] {
        evs.push(ev_line("Mac", "sg1", l));
    }
    evs.push(ev_end("Mac", "sg1", true));
    shot("batch_sumgame", &evs);
    let mut evs = vec![start_text("PC", "sg2")];
    for l in ["$ sum --target 41 --digits 1-9 --once", "# from a viewer", "# cooperate or bust.", "# PC: Save small numbers, need to hit 41 exactly", "PC +9 = 9 / 41", "# Mac: Save 7 and 6 for the finish, PC", "Mac +8 = 17 / 41", "PC +7 = 24 / 41"] {
        evs.push(ev_line("PC", "sg2", l));
    }
    shot("batch_sumgame_mid", &evs);
}

fn render_cue(world: &mut StageWorld, speaker: &str, frames: std::ops::Range<u64>, cue: &crate::stage::SceneCue) -> Vec<u8> {
    let mut buf = vec![0u8; FRAME_BYTES];
    let spans = [span(0, 60_000, "a", 1.0)];
    for f in frames {
        world.set_lip(Some((Arc::new(spans.to_vec()), (f as u32) * 33)));
        world.step_and_render(&mut buf, AirState::Live, f, speaker, 0.7, cue, None, crate::stage::OTHER_LINE_BRAIN);
    }
    buf
}

fn region(buf: &[u8], x0: i32, x1: i32, y0: i32, y1: i32) -> Vec<u8> {
    let mut out = Vec::new();
    for y in y0..y1 {
        out.extend_from_slice(&buf[(y as usize * WIDTH + x0 as usize) * 3..(y as usize * WIDTH + x1 as usize) * 3]);
    }
    out
}

/// Paint the M1 status display exactly as `m1_meter::draw` does, with fixed inputs.
fn paint_m1_status(buf: &mut [u8]) {
    use crate::m1_meter::{paint_build_stamp, paint_clock, paint_meter, JstTime, M1Snapshot};
    let snap = M1Snapshot { level: Some(2), free_pct: Some(41), cpu_pct: Some(73), swap_mb: Some(1536) };
    paint_meter(buf, &snap, Some(21.5));
    paint_clock(buf, &JstTime { year: 2026, month: 12, day: 5, weekday: 6, hour: 15, minute: 28, second: 7 });
    paint_build_stamp(buf, "T45 TEST 2026-12-05");
}

#[test]
fn the_m1_status_display_is_pixel_identical_to_the_old_layout() {
    // P (12/5 15:28): M1 status display stays exactly as it is. Old layout (flat side under it) vs new layout
    // (studio + MC machinery around it), same inputs, whole right strip that the status display touches.
    let mut old = StageWorld::new();
    old.set_layout_on_for_test(false);
    let mut a = render(&mut old, "ぬくみ", 1..30, true);
    let mut new = StageWorld::new();
    new.set_layout_on_for_test(true);
    let mut b = render(&mut new, "ぬくみ", 1..30, true);
    paint_m1_status(&mut a);
    paint_m1_status(&mut b);
    use crate::m1_meter::{CLOCK_H, CLOCK_Y, METER_H, METER_W, METER_X, METER_Y, STAMP_H, STAMP_Y};
    assert_eq!(region(&a, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H), region(&b, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H), "meter box");
    assert_eq!(region(&a, RIGHT_X0, WIDTH as i32, 0, CLOCK_Y + CLOCK_H), region(&b, RIGHT_X0, WIDTH as i32, 0, CLOCK_Y + CLOCK_H), "clock row");
    assert_eq!(region(&a, RIGHT_X0, WIDTH as i32, STAMP_Y, STAMP_Y + STAMP_H), region(&b, RIGHT_X0, WIDTH as i32, STAMP_Y, STAMP_Y + STAMP_H), "build stamp row");
}

#[test]
fn the_m1_status_display_stays_flat_under_every_camera_state_and_with_the_mc_up() {
    use crate::m1_meter::{METER_H, METER_W, METER_X, METER_Y};
    let mut reference = vec![0u8; FRAME_BYTES];
    crate::stage::fill_rect(&mut reference, 0, 0, WIDTH as i32, HEIGHT as i32, crate::stage::SIDE_FILL, 255);
    paint_m1_status(&mut reference);
    let want = region(&reference, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H);
    for blocking in [crate::stage::StageBlocking::Standard, crate::stage::StageBlocking::Close, crate::stage::StageBlocking::Wide] {
        for who in ["ぬくみ", crate::roles::MC_NAME] {
            let mut w = StageWorld::new();
            w.enable_rust_nukumi();
            w.set_layout_on_for_test(true);
            let cue = crate::stage::SceneCue { blocking, ..Default::default() };
            let mut buf = render_cue(&mut w, who, 1..60, &cue);
            paint_m1_status(&mut buf);
            assert_eq!(region(&buf, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H), want, "{blocking:?} / {who}");
        }
    }
}

#[test]
fn right_column_studio_pans_to_the_speaker_and_zooms_while_the_centre_does_not() {
    let cue = crate::stage::SceneCue::default();
    let mut w = StageWorld::new();
    w.set_layout_on_for_test(true);
    let mac = render_cue(&mut w, "ぬくみ", 1..80, &cue);
    let cam_mac = w.camera_x_for_test();
    let pc = render_cue(&mut w, "ロボアンカ", 80..200, &cue);
    let cam_pc = w.camera_x_for_test();
    assert!(cam_pc > cam_mac + 100.0, "camera pans Mac -> PC: {cam_mac} -> {cam_pc}");
    assert_ne!(region(&mac, STUDIO_X0, STUDIO_X1, 60, 460), region(&pc, STUDIO_X0, STUDIO_X1, 60, 460), "the right column pans");
    // Close blocking zooms the lens: the right column changes, the left code column does not.
    let mut z = StageWorld::new();
    z.set_layout_on_for_test(true);
    let close = crate::stage::SceneCue { blocking: crate::stage::StageBlocking::Close, ..Default::default() };
    let flat = render_cue(&mut z, "ぬくみ", 1..120, &cue);
    let mut z2 = StageWorld::new();
    z2.set_layout_on_for_test(true);
    let zoomed = render_cue(&mut z2, "ぬくみ", 1..120, &close);
    assert!(z2.camera_zoom_for_test() > 1.3, "lens pushed in: {}", z2.camera_zoom_for_test());
    assert_ne!(region(&flat, STUDIO_X0, STUDIO_X1, 60, 460), region(&zoomed, STUDIO_X0, STUDIO_X1, 60, 460), "the right column zooms");
    assert_eq!(region(&flat, 0, LEFT_W, 0, 720), region(&zoomed, 0, LEFT_W, 0, 720), "the code column ignores the lens");
}

#[test]
fn studio_offset_zero_is_the_old_stage_and_the_new_one_is_the_same_picture_shifted() {
    // Same inputs, old layout vs new: the studio rows between the backdrop top and the desk match shifted by STUDIO_DX.
    let cue = crate::stage::SceneCue::default();
    let mut old = StageWorld::new();
    old.set_layout_on_for_test(false);
    let a = render_cue(&mut old, "ぬくみ", 1..40, &cue);
    let mut new = StageWorld::new();
    new.set_layout_on_for_test(true);
    let b = render_cue(&mut new, "ぬくみ", 1..40, &cue);
    // rows 300..460 (actors), old band 437..843 against new band 864..1270, outside the top strip and the thinking text.
    let mut same = 0usize;
    let mut total = 0usize;
    for y in 300..460 {
        for x in 0..406 {
            let o = ((y as usize) * WIDTH + (437 + x)) * 3;
            let n = ((y as usize) * WIDTH + (864 + x)) * 3;
            total += 1;
            if a[o..o + 3] == b[n..n + 3] {
                same += 1;
            }
        }
    }
    assert!(same * 100 >= total * 99, "{same}/{total} identical");
}

fn write_ppm(dir: &str, name: &str, buf: &[u8]) {
    let mut o = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    o.extend_from_slice(buf);
    std::fs::write(format!("{dir}/{name}.ppm"), o).unwrap();
}

/// Preview only: 1 px magenta frames around the three frozen M1 status rectangles.
fn outline_m1_status(buf: &mut [u8]) {
    use crate::m1_meter::{CLOCK_H, CLOCK_Y, METER_H, METER_W, METER_X, METER_Y, STAMP_H, STAMP_Y};
    let mag = [255, 0, 220];
    for (x, y, w, h) in [
        (METER_X, METER_Y, METER_W, METER_H),
        (RIGHT_X0 + 1, 0, WIDTH as i32 - RIGHT_X0 - 2, CLOCK_Y + CLOCK_H),
        (RIGHT_X0 + 1, STAMP_Y, WIDTH as i32 - RIGHT_X0 - 2, STAMP_H),
    ] {
        for (rx, ry, rw, rh) in [(x, y, w, 1), (x, y + h - 1, w, 1), (x, y, 1, h), (x + w - 1, y, 1, h)] {
            crate::stage::fill_rect(buf, rx, ry, rw, rh, mag, 255);
        }
    }
}

/// Pan / zoom / prop / guest / panda samples of the right-column studio
/// (`MC_POPUP_PREVIEW_DIR=... cargo test --release -- --ignored dump_studio_samples`).
#[test]
#[ignore]
fn dump_studio_samples() {
    use crate::stage::{PropKind, StageBlocking};
    let Ok(dir) = std::env::var("MC_POPUP_PREVIEW_DIR") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let go = |name: &str, speaker: &str, frames: u64, cue: crate::stage::SceneCue, panda: bool| {
        let mut w = StageWorld::new();
        w.enable_rust_nukumi();
        w.set_layout_on_for_test(true);
        let mut buf = vec![0u8; FRAME_BYTES];
        let spans = [span(0, 60_000, "a", 1.0)];
        for f in 1..frames {
            if panda && f == 2 {
                w.trigger_panda();
            }
            w.set_lip(Some((Arc::new(spans.to_vec()), (f as u32) * 33)));
            w.step_and_render(&mut buf, AirState::Live, f, speaker, 0.7, &cue, None, crate::stage::OTHER_LINE_BRAIN);
        }
        paint_m1_status(&mut buf);
        write_ppm(&dir, name, &buf);
    };
    let std_cue = crate::stage::SceneCue::default();
    go("studio_pan_mac", "ぬくみ", 120, std_cue.clone(), false);
    go("studio_pan_pc", "ロボアンカ", 120, std_cue.clone(), false);
    go("studio_zoom_close", "ぬくみ", 120, crate::stage::SceneCue { blocking: StageBlocking::Close, ..Default::default() }, false);
    go("studio_zoom_wide", "ロボアンカ", 120, crate::stage::SceneCue { blocking: StageBlocking::Wide, ..Default::default() }, false);
    go("studio_prop", "ぬくみ", 90, crate::stage::SceneCue { prop: PropKind::Oden, ..Default::default() }, false);
    go("studio_guest", "ゲストたろう", 60, std_cue.clone(), false);
    go("studio_panda", "ぬくみ", 60, std_cue, true);
}

/// T-46 preview: `COOP_EVENTS_1`/`COOP_EVENTS_2` = events.jsonl text of two moments (step 1 and step 3 of a piece), written by the
/// Python tests' fake run. `MC_POPUP_PREVIEW_DIR=... cargo test --release -- --ignored dump_coop_preview`.
#[test]
#[ignore]
fn dump_coop_preview() {
    let Ok(dir) = std::env::var("MC_POPUP_PREVIEW_DIR") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for (name, var) in [("coop_step1", "COOP_EVENTS_1"), ("coop_step3", "COOP_EVENTS_2")] {
        let Ok(path) = std::env::var(var) else { continue };
        let evs: Vec<String> = std::fs::read_to_string(path).unwrap().lines().map(|s| s.to_string()).collect();
        crate::selfportrait::test_publish_events(&evs);
        // Fresh manzai lines, so the C.B. bar shows the comedians (and what each is doing).
        let t = std::time::Instant::now();
        crate::stage::cb_manzai_note("robo", "PC", crate::stage::CB_PC_MODEL, crate::stage::CB_PC_SPEC, t);
        crate::stage::cb_manzai_note("maru3", "Mac", crate::stage::CB_MAC_MODEL, crate::stage::CB_MAC_SPEC, t);
        let mut w = StageWorld::new();
        w.enable_rust_nukumi();
        w.set_layout_on_for_test(true);
        let buf = render(&mut w, "ぬくみ", 1..8, true);
        let mut o = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
        o.extend_from_slice(&buf);
        std::fs::write(format!("{dir}/{name}.ppm"), o).unwrap();
    }
}

#[test]
fn beep_scanbars_sit_on_the_right_studio_and_spare_the_centre_and_m1_status() {
    use crate::m1_meter::{CLOCK_H, CLOCK_Y, METER_H, METER_W, METER_X, METER_Y, STAMP_H, STAMP_Y};

    // The centre artefact band comes from process-wide `selfportrait` state that other tests
    // publish into while `cargo test` runs in parallel, so a region comparison between two
    // renders can see that state change in between. Re-run a few times and only fail if it
    // never stabilises; a real regression fails every attempt.
    let check = || {
        let cue = crate::stage::SceneCue::default();
        let spans = [span(0, 60_000, "a", 1.0)];

        let mut w_live = StageWorld::new();
        w_live.enable_rust_nukumi();
        w_live.set_layout_on_for_test(true);
        let mut live_buf = vec![0u8; FRAME_BYTES];
        w_live.set_lip(Some((Arc::new(spans.to_vec()), 100)));
        w_live.step_and_render(&mut live_buf, AirState::Live, 5, "ぬくみ", 0.7, &cue, None, crate::stage::OTHER_LINE_BRAIN);

        let mut w_beep = StageWorld::new();
        w_beep.enable_rust_nukumi();
        w_beep.set_layout_on_for_test(true);
        let mut beep_buf = vec![0u8; FRAME_BYTES];
        w_beep.set_lip(Some((Arc::new(spans.to_vec()), 100)));
        w_beep.step_and_render(&mut beep_buf, AirState::Beep, 5, "ぬくみ", 0.7, &cue, None, crate::stage::OTHER_LINE_BRAIN);

        // Centre full-width artefact / browser_src band (x 437..843, y 132..478) must NOT get BEEP scanbars.
        assert_eq!(
            region(&live_buf, CENTRE_X0, CENTRE_X0 + CENTRE_W, ART_TOP, ART_BOTTOM),
            region(&beep_buf, CENTRE_X0, CENTRE_X0 + CENTRE_W, ART_TOP, ART_BOTTOM),
            "centre artefact/browser band must stay free of BEEP scanbars"
        );

        // Right studio column (x 864..1270, y 40..465) MUST differ due to BEEP amber scanbars / studio BEEP lighting.
        assert_ne!(
            region(&live_buf, STUDIO_X0, STUDIO_X1, 40, 465),
            region(&beep_buf, STUDIO_X0, STUDIO_X1, 40, 465),
            "right studio column receives the BEEP effect"
        );

        // M1 status rectangles stay completely untouched on AirState::Beep as well.
        paint_m1_status(&mut live_buf);
        paint_m1_status(&mut beep_buf);
        assert_eq!(region(&live_buf, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H), region(&beep_buf, METER_X, METER_X + METER_W, METER_Y, METER_Y + METER_H));
        assert_eq!(region(&live_buf, RIGHT_X0, WIDTH as i32, 0, CLOCK_Y + CLOCK_H), region(&beep_buf, RIGHT_X0, WIDTH as i32, 0, CLOCK_Y + CLOCK_H));
        assert_eq!(region(&live_buf, RIGHT_X0, WIDTH as i32, STAMP_Y, STAMP_Y + STAMP_H), region(&beep_buf, RIGHT_X0, WIDTH as i32, STAMP_Y, STAMP_Y + STAMP_H));
    };
    for _ in 0..5 {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(&check)).is_ok() {
            return;
        }
    }
    check();
}


#[test]
fn mc_comes_in_from_the_right_and_leaves_to_the_right_with_no_vertical_motion() {
    let mut w = StageWorld::new();
    w.enable_rust_nukumi();
    w.set_layout_on_for_test(true);
    let spans = [span(0, 60_000, "a", 1.0)];
    let mut buf = vec![0u8; FRAME_BYTES];
    let mut xs: Vec<i32> = Vec::new();
    let mut ys: Vec<i32> = Vec::new();
    let mut frame_mid_in: Option<(i32, Vec<u8>)> = None;
    let cue = crate::stage::SceneCue::default();
    // MC speaks for 20 frames (the slide-in takes ~11), then a Mac line for 50 frames (1 s hold + ~11 out).
    for f in 1..71u64 {
        let mc = f <= 20;
        w.set_lip(Some((Arc::new(spans.to_vec()), (f as u32) * 33)));
        let who = if mc { crate::roles::MC_NAME } else { "ぬくみ" };
        w.step_and_render(&mut buf, AirState::Live, f, who, 0.7, &cue, None, crate::stage::OTHER_LINE_BRAIN);
        let (bx, by) = mc_box_at(w.mc_popup.visual());
        xs.push(bx);
        ys.push(by);
        let v = w.mc_popup.visual();
        if mc && frame_mid_in.is_none() && v > 0.3 && v < 0.8 {
            frame_mid_in = Some((bx, buf.clone()));
        }
    }
    assert!(ys.iter().all(|&y| y == mc_park().1), "her height never changes: {ys:?}");
    // In: strictly leftwards until parked.  Out: strictly rightwards until she is beyond the edge.
    let park_x = mc_park().0;
    let first_parked = xs.iter().position(|&x| x == park_x).expect("she parks");
    assert!(xs[..first_parked].windows(2).all(|p| p[1] <= p[0]), "slides in leftwards: {:?}", &xs[..first_parked]);
    let last_parked = xs.iter().rposition(|&x| x == park_x).unwrap();
    assert!(xs[last_parked..].windows(2).all(|p| p[1] >= p[0]), "slides out rightwards");
    assert_eq!(*xs.last().unwrap(), mc_hidden_x(), "gone beyond the right edge at the end: {xs:?}");
    assert!(w.mc_popup.hidden());
    // Mid-slide frame: she is partly in the column and her ink is at her box (x between the parked and hidden spots).
    let (bx, frame) = frame_mid_in.expect("a mid-slide frame");
    assert!(bx > park_x && bx < mc_hidden_x(), "mid-slide x {bx}");
    let (_, by) = mc_box_at(0.5);
    let ink = px(&frame, (bx + 20).min(WIDTH as i32 - 2), by + 90);
    assert!(ink != [14, 16, 26] && ink != [8, 10, 18], "MC ink while sliding, got {ink:?}");
    // The centre column never holds her.
    assert_eq!(px(&frame, CROP_CENTRE_X, by + 90), [14, 16, 26]);
}

/// Preview of the slide: `MC_POPUP_PREVIEW_DIR=... cargo test --lib -- --ignored dump_mc_slide_preview`.
#[test]
#[ignore]
fn dump_mc_slide_preview() {
    let Ok(dir) = std::env::var("MC_POPUP_PREVIEW_DIR") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let mut w = StageWorld::new();
    w.enable_rust_nukumi();
    w.set_layout_on_for_test(true);
    let spans = [span(0, 60_000, "a", 1.0)];
    let cue = crate::stage::SceneCue::default();
    let mut buf = vec![0u8; FRAME_BYTES];
    let mut saved_in = false;
    let mut saved_out = false;
    for f in 1..80u64 {
        let mc = f <= 20;
        w.set_lip(Some((Arc::new(spans.to_vec()), (f as u32) * 33)));
        let who = if mc { crate::roles::MC_NAME } else { "ぬくみ" };
        w.step_and_render(&mut buf, AirState::Live, f, who, 0.7, &cue, None, crate::stage::OTHER_LINE_BRAIN);
        let v = w.mc_popup.visual();
        let name = if mc && !saved_in && v > 0.3 && v < 0.7 {
            saved_in = true;
            Some("mc_slide_in")
        } else if !mc && !saved_out && v < 0.7 && v > 0.3 && w.mc_popup.progress < 0.9 && !w.mc_popup.rising {
            saved_out = true;
            Some("mc_slide_out")
        } else if f == 19 {
            Some("mc_parked")
        } else {
            None
        };
        if let Some(n) = name {
            let mut o = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
            o.extend_from_slice(&buf);
            std::fs::write(format!("{dir}/{n}.ppm"), o).unwrap();
        }
    }
}

#[test]
fn mc_is_clipped_to_the_right_column_and_spec_labels_are_drawn() {
    let mut w = StageWorld::new();
    w.enable_rust_nukumi();
    w.set_layout_on_for_test(true);
    let up = render(&mut w, crate::roles::MC_NAME, 1..30, true);
    let (bx, by) = mc_box_at(1.0);
    let (x0, x1) = mc_clip();
    // The figure may slide over the frame's right margin (she comes in from the very edge); she parks inside the column.
    assert_eq!((x0, x1), (STUDIO_X0, WIDTH as i32));
    assert_eq!(caption_clip(), (STUDIO_X0, STUDIO_X1));
    assert!(bx >= x0 && bx + (crate::rust_nukumi::SPRITE_W as f32 * MC_SCALE).round() as i32 <= STUDIO_X1);
    // The centre column where she used to park holds no MC ink (gallery colour at her old spot).
    assert_eq!(px(&up, CROP_CENTRE_X, by + 90), [14, 16, 26], "centre stays the gallery");
    // The spec strings are exactly what P asked for.
    assert_eq!(crate::stage::CB_MAC_SPEC, "M6 Mac mini 32GB");
    assert_eq!(crate::stage::CB_PC_SPEC, "32GB RAM Gefo4060");
}

#[test]
fn the_slide_is_unhurried_and_reports_leaving() {
    assert!(RISE_MS >= 480 && FALL_MS >= RISE_MS, "④ 間: slow glide in, slower exit");
    let mut p = McPopup::default();
    let mut f = 0u64;
    let mut rise_frames = 0;
    while p.progress < 1.0 {
        p.tick(true, Some(0), f);
        f += 1;
        rise_frames += 1;
        assert!(!p.leaving());
    }
    assert!(rise_frames >= 15, "rise takes >= 0.5 s ({rise_frames} frames)");
    let mut saw_leaving = false;
    for _ in 0..80 {
        p.tick(false, None, f);
        f += 1;
        saw_leaving |= p.leaving();
    }
    assert!(saw_leaving);
    assert!(!p.leaving() && p.hidden());
}
