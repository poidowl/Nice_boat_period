//! Mac (all-in-one) and PC (mid-tower) sprites: silhouette, headroom, lip-sync and mood hooks.
use super::*;

fn blank() -> Vec<u8> {
    vec![0u8; FRAME_BYTES]
}

fn mac(active: bool, blink: bool, mouth: f32, mood: ActingMood) -> Vec<u8> {
    let mut b = blank();
    draw_nukumi(&mut b, NUKUMI_MARK_X as i32, FACING_Y as i32, FACING_SCALE, active, blink, mouth, mood, 7, false);
    b
}

fn pc(active: bool, blink: bool, mouth: f32, state: AirState, mood: ActingMood, frame: u64) -> Vec<u8> {
    let mut b = blank();
    let cue = SceneCue { mood, ..SceneCue::default() };
    draw_robo_anka(&mut b, ROBO_MARK_X as i32, FACING_Y as i32, FACING_SCALE, active, blink, mouth, state, &cue, frame, false);
    b
}

/// (x0, y0, x1, y1) of every non-black pixel.
fn bbox(b: &[u8]) -> (i32, i32, i32, i32) {
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for y in 0..HEIGHT as i32 {
        for x in 0..WIDTH as i32 {
            let i = (y as usize * WIDTH + x as usize) * 3;
            if b[i] | b[i + 1] | b[i + 2] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0, y0, x1, y1)
}

fn diff(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).filter(|(p, q)| p != q).count()
}

#[test]
fn pc_is_taller_than_mac_and_both_clear_the_pills_plate_and_subtitle_card() {
    let m = bbox(&mac(true, false, 0.3, ActingMood::Calm));
    let p = bbox(&pc(true, false, 0.3, AirState::Live, ActingMood::Calm, 3));
    let (mh, ph) = (m.3 - m.1, p.3 - p.1);
    assert!(ph > mh + 60, "tower {ph}px vs all-in-one {mh}px");
    // English flash plate ends at EN_FLASH_Y + 92; the desk line is y 468; the subtitle card starts at 526.
    assert!(p.1 >= EN_FLASH_Y + 92, "PC top {} must sit under the flash plate", p.1);
    assert!(m.1 >= EN_FLASH_Y + 92);
    assert!(p.3 <= 468 && m.3 <= 468, "feet stay on or above the desk line");
    // The two never overlap sideways at their marks.
    assert!(m.2 < p.0, "mac right {} < pc left {}", m.2, p.0);
}

#[test]
fn mouth_bars_follow_mouth_open_only_for_the_active_speaker() {
    assert!(diff(&mac(true, false, 0.0, ActingMood::Calm), &mac(true, false, 1.0, ActingMood::Calm)) > 100);
    assert_eq!(diff(&mac(false, false, 0.0, ActingMood::Calm), &mac(false, false, 1.0, ActingMood::Calm)), 0);
    let p = |a, m| pc(a, false, m, AirState::Live, ActingMood::Calm, 5);
    assert!(diff(&p(true, 0.0), &p(true, 1.0)) > 100);
    assert_eq!(diff(&p(false, 0.0), &p(false, 1.0)), 0);
}

#[test]
fn idle_mac_stays_see_through_and_blink_closes_the_eyes() {
    let on = mac(true, false, 0.0, ActingMood::Calm);
    let off = mac(false, false, 0.0, ActingMood::Calm);
    assert!(diff(&on, &off) > 1000, "idle alpha differs from the active body");
    assert!(diff(&mac(true, false, 0.0, ActingMood::Calm), &mac(true, true, 0.0, ActingMood::Calm)) > 50);
}

#[test]
fn mood_hooks_still_change_the_picture() {
    let calm = mac(true, false, 0.3, ActingMood::Calm);
    assert!(diff(&calm, &mac(true, false, 0.3, ActingMood::RageBeep)) > 100, "RageBeep brows and edge");
    assert!(diff(&calm, &mac(true, false, 0.3, ActingMood::SleepySink)) > 50, "SleepySink closes eyes and floats ZZZ");
    let p = |s, m| pc(true, false, 0.3, s, m, 9);
    let base = p(AirState::Live, ActingMood::Calm);
    assert!(diff(&base, &p(AirState::Live, ActingMood::ColdData)) > 500, "ColdData HUD, squint and cyan lights");
    assert!(diff(&base, &p(AirState::Beep, ActingMood::Calm)) > 100, "BEEP turns the lights amber");
}

#[test]
fn pc_fan_and_rgb_strip_move_only_while_talking() {
    let on = |f| pc(true, false, 0.0, AirState::Live, ActingMood::Calm, f);
    let off = |f| pc(false, false, 0.0, AirState::Live, ActingMood::Calm, f);
    assert!(diff(&on(10), &on(11)) > 50, "fan spins");
    assert_eq!(diff(&off(10), &off(11)), 0, "idle PC is a still picture");
}

/// Offline preview frames as PPM when `MANZAI_PREVIEW_DIR` is set (`cargo test -- --ignored dump_chardesign_previews`).
/// Uses the real stage renderer (camera, desk, C.B. lineup, subtitle card); the card comes from `CARD_PPM_MAC` /
/// `CARD_PPM_PC` when set.
#[test]
#[ignore]
fn dump_chardesign_previews() {
    let Ok(dir) = std::env::var("MANZAI_PREVIEW_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ppm = |buf: &[u8]| {
        let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
        out.extend_from_slice(buf);
        out
    };
    let now = std::time::Instant::now();
    cb_manzai_note("mc", "司会", "", "", now);
    cb_manzai_note("robo", "PC", "Qwen4-35B-A3B UD-Q4_K_XL", "32GB RAM Gefo4060", now);
    cb_manzai_note("maru3", "Mac", "Qwen4-35B-A3B UD-Q3_K_XL", "M6 Mac mini 32GB", now);
    for (name, spk, env) in [
        ("impl_mac_line", "Mac", "CARD_PPM_MAC"),
        ("impl_pc_line", "PC", "CARD_PPM_PC"),
        ("impl_idle", "", ""),
    ] {
        let card = std::env::var(env).ok().and_then(|p| std::fs::read(p).ok()).and_then(|b| SubtitleOverlay::from_pnm_bytes(&b));
        let mut world = StageWorld::new();
        let mut buf = blank();
        // Let the camera ease onto the speaker before the frame we keep.
        for f in 0..90u64 {
            let mouth = if spk.is_empty() { 0.0 } else { 0.5 };
            world.step_and_render(&mut buf, AirState::Live, f, spk, mouth, &SceneCue::default(), card.as_ref(), OTHER_LINE_BRAIN);
        }
        // English flash plate, so the headroom is visible.
        let plate = SubtitleOverlay { width: 396, height: 92, rgb: vec![0; 396 * 92 * 3] };
        draw_en_flash(&mut buf, &plate);
        std::fs::write(dir.join(format!("{name}.ppm")), ppm(&buf)).unwrap();
    }
    // Both on their marks, no camera, flat backdrop: the silhouette sheet.
    let mut b = blank();
    for px in b.chunks_mut(3) {
        px.copy_from_slice(&[11, 14, 22]);
    }
    fill_rect(&mut b, 0, 468, WIDTH as i32, 4, [217, 119, 6], 255);
    let cue = SceneCue::default();
    draw_nukumi(&mut b, 520, FACING_Y as i32, FACING_SCALE, true, false, 0.5, ActingMood::Calm, 12, false);
    draw_robo_anka(&mut b, 800, FACING_Y as i32, FACING_SCALE, false, false, 0.0, AirState::Live, &cue, 12, false);
    std::fs::write(dir.join("impl_pair.ppm"), ppm(&b)).unwrap();
    // Same pair on a light backdrop, so the silhouette can be cut out cleanly.
    let mut l = blank();
    for px in l.chunks_mut(3) {
        px.copy_from_slice(&[235, 235, 235]);
    }
    draw_nukumi(&mut l, 520, FACING_Y as i32, FACING_SCALE, true, false, 0.5, ActingMood::Calm, 12, false);
    draw_robo_anka(&mut l, 800, FACING_Y as i32, FACING_SCALE, false, false, 0.0, AirState::Live, &cue, 12, false);
    std::fs::write(dir.join("impl_pair_light.ppm"), ppm(&l)).unwrap();
    // Every mood on both, for the contact sheet.
    for (i, (mood, state)) in [
        (ActingMood::RageBeep, AirState::Beep),
        (ActingMood::ColdData, AirState::Live),
        (ActingMood::SleepySink, AirState::Live),
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = blank();
        for px in b.chunks_mut(3) {
            px.copy_from_slice(&[11, 14, 22]);
        }
        fill_rect(&mut b, 0, 468, WIDTH as i32, 4, [217, 119, 6], 255);
        let cue = SceneCue { mood, data_tag: "0.01W".into(), ..SceneCue::default() };
        draw_nukumi(&mut b, 520, FACING_Y as i32, FACING_SCALE, true, false, 0.5, mood, 20, false);
        draw_robo_anka(&mut b, 800, FACING_Y as i32, FACING_SCALE, true, false, 0.5, state, &cue, 20, false);
        std::fs::write(dir.join(format!("impl_mood{i}.ppm")), ppm(&b)).unwrap();
    }
}

fn mac_typing_frame(keys: u32, since_ms: u64, frame: u64) -> Vec<u8> {
    let mut b = mac(true, false, 0.0, ActingMood::Calm);
    draw_mac_typing(&mut b, NUKUMI_MARK_X as i32, FACING_Y as i32, FACING_SCALE, keys, since_ms, frame);
    b
}

#[test]
fn mac_typing_puts_a_keyboard_and_two_tapping_hands_in_front_of_her() {
    let still = mac(true, false, 0.0, ActingMood::Calm);
    let typing = mac_typing_frame(5, 1000, 0);
    assert!(diff(&still, &typing) > 2000, "keyboard and hands show");
    // The hands take turns: one tap span later the picture changes, two spans later it is back.
    let f0 = mac_typing_frame(5, 1000, 0);
    let f1 = mac_typing_frame(5, 1000, MAC_TAP_FRAMES);
    let f2 = mac_typing_frame(5, 1000, 2 * MAC_TAP_FRAMES);
    assert!(diff(&f0, &f1) > 100, "the other hand goes down");
    assert_eq!(diff(&f0, &f2), 0);
    // Within one span nothing moves (no jitter).
    assert_eq!(diff(&f0, &mac_typing_frame(5, 1000, MAC_TAP_FRAMES - 1)), 0);
    // The newest line's key lights only for a moment.
    assert!(diff(&mac_typing_frame(5, 0, 0), &f0) > 20, "fresh key lit");
    assert_eq!(diff(&mac_typing_frame(5, MAC_KEY_LIT_MS, 0), &f0), 0);
    // The board stays inside Mac's width and on or above the desk line.
    let (mx0, _, mx1, _) = bbox(&still);
    let (tx0, _, tx1, ty1) = bbox(&typing);
    assert!(tx0 >= mx0 && tx1 <= mx1, "board {tx0}..{tx1} within Mac {mx0}..{mx1}");
    assert!(ty1 <= 468, "board bottom {ty1} above the desk line");
}

#[test]
fn mac_key_for_spreads_over_the_top_two_rows() {
    let mut seen = std::collections::HashSet::new();
    for k in 0..48u32 {
        let (c, r) = mac_key_for(k);
        assert!(c < 12 && r < 2, "{k} -> ({c}, {r})");
        seen.insert((c, r));
    }
    assert!(seen.len() >= 20, "lights move around the board: {}", seen.len());
}

/// Mac typing preview as PPM (`MANZAI_PREVIEW_DIR=... cargo test -- --ignored dump_mac_typing_preview`).
#[test]
#[ignore]
fn dump_mac_typing_preview() {
    let Ok(dir) = std::env::var("MANZAI_PREVIEW_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, keys, since, frame) in [("typing_a", 4u32, 0u64, 0u64), ("typing_b", 4, 400, MAC_TAP_FRAMES), ("typing_c", 5, 0, 0)] {
        let mut b = blank();
        for px in b.chunks_mut(3) {
            px.copy_from_slice(&[11, 14, 22]);
        }
        fill_rect(&mut b, 0, 468, WIDTH as i32, 4, [217, 119, 6], 255);
        draw_nukumi(&mut b, 520, FACING_Y as i32, FACING_SCALE, true, false, 0.0, ActingMood::Calm, 12, false);
        draw_mac_typing(&mut b, 520, FACING_Y as i32, FACING_SCALE, keys, since, frame);
        let mut out = format!("P6\n{} {}\n255\n", WIDTH, HEIGHT).into_bytes();
        out.extend_from_slice(&b);
        std::fs::write(dir.join(format!("{name}.ppm")), out).unwrap();
    }
}
