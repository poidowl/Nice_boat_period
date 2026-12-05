//! Self-portrait panel: whitelist, fuse, raster and the no-per-frame-work contract.
use super::*;
use super::{ART_H, ART_Y0, TermKind};

fn ev(t: &str, who: &str, seg: &str, text: Option<&str>) -> String {
    match text {
        Some(x) => format!(
            "{{\"t\": \"{t}\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"text\": \"{}\"}}",
            x.replace('\\', "\\\\").replace('"', "\\\"")
        ),
        None => format!("{{\"t\": \"{t}\", \"who\": \"{who}\", \"seg\": \"{seg}\"}}"),
    }
}

#[test]
fn whitelist_accepts_the_spec_shapes() {
    let w = Who::Mac;
    assert_eq!(parse_line("<svg viewBox=\"0 0 240 210\">", w), Line::Head);
    assert_eq!(parse_line("<think></think><svg viewBox=\"0 0 240 210\">", w), Line::Head);
    assert_eq!(parse_line("</svg>", w), Line::End);
    assert!(matches!(parse_line("<!-- my big round body -->", w), Line::Remark(_)));
    assert!(matches!(
        parse_line("<rect x=\"8\" y=\"6\" width=\"224\" height=\"176\" rx=\"38\" ry=\"38\" fill=\"#E2E6EC\"/>", w),
        Line::Elem(Elem { shape: Shape::Rect { .. }, fill: [226, 230, 236], .. })
    ));
    assert!(matches!(parse_line("<circle cx=\"86\" cy=\"64\" r=\"10\" fill=\"#E8ECF0\"/>", w), Line::Elem(_)));
    let blade = "<ellipse cx=\"111\" cy=\"56\" rx=\"11\" ry=\"3\" fill=\"#565E6E\" transform=\"rotate(51 94 56) rotate(25 111 56)\"/>";
    assert!(matches!(parse_line(blade, Who::Pc), Line::Elem(_)));
    // The PC viewBox is not the Mac's.
    assert_eq!(parse_line("<svg viewBox=\"0 0 240 210\">", Who::Pc), Line::Reject);
}

#[test]
fn whitelist_rejects_everything_else() {
    let w = Who::Pc;
    for bad in [
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 330\">",
        "<script>alert(1)</script>",
        "<rect x=\"1\" y=\"1\" width=\"9\" height=\"9\" fill=\"#ff0000\" onload=\"x\"/>",
        "<image href=\"file:///etc/passwd\" x=\"0\" y=\"0\"/>",
        "<rect x=\"1\" y=\"1\" width=\"9\" height=\"9\" fill=\"url(#a)\"/>",
        "<text x=\"1\" y=\"9\" fill=\"#ffffff\">hi</text>",
        "<circle cx=\"5\" cy=\"5\" r=\"99999\" fill=\"#00ff00\"/>",
        "<rect x=\"1e3\" y=\"1\" width=\"9\" height=\"9\" fill=\"#ff0000\"/>",
        "<rect x=\"1\" x=\"2\" width=\"9\" height=\"9\" fill=\"#ff0000\"/>",
        "<rect x=\"1\" y=\"1\" width=\"9\" height=\"9\"/>",
        "<path d=\"M0 0 L9 9\" fill=\"#ff0000\"/>",
        "<rect x=\"1\" y=\"1\" width=\"9\" height=\"9\" fill=\"#ff0000\" transform=\"matrix(1 0 0 1 0 0)\"/>",
        "<rect x=\"1\" y=\"1\" width=\"9\" height=\"9\" fill=\"#ff0000\"",
        "<!-- <b>no</b> -->",
    ] {
        assert_eq!(parse_line(bad, w), Line::Reject, "{bad}");
    }
}

#[test]
fn a_line_that_trips_the_fuse_fires_nice_boat_and_drops_the_drawing() {
    let mut p = Panel::new();
    assert_eq!(p.apply_event(&ev("start", "Mac", "s1", None)), None);
    assert_eq!(p.apply_event(&ev("line", "Mac", "s1", Some("<rect x=\"8\" y=\"6\" width=\"224\" height=\"176\" rx=\"38\" ry=\"38\" fill=\"#E2E6EC\"/>"))), None);
    assert_eq!(p.mac.elems.len(), 1);
    // The namespace line the pipeline now supplies would trip the URL ban if a model typed it: NICE_BOAT.
    let r = p.apply_event(&ev("line", "Mac", "s1", Some("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 240 210\">")));
    assert!(r.as_deref().is_some_and(|s| s.starts_with("selfportrait:hard_ban")), "{r:?}");
    assert!(p.mac.elems.is_empty(), "the drawing is thrown away");
    assert!(!p.is_drawing());
    // Later lines of the same take are ignored, even clean ones.
    assert_eq!(p.apply_event(&ev("line", "Mac", "s1", Some("<circle cx=\"86\" cy=\"64\" r=\"10\" fill=\"#E8ECF0\"/>"))), None);
    assert!(p.mac.elems.is_empty());
    // Comments go through the fuse as well: no exemption for remarks.
    p.apply_event(&ev("start", "PC", "s2", None));
    let r = p.apply_event(&ev("line", "PC", "s2", Some("<!-- see http://example.com -->")));
    assert!(r.is_some(), "a remark trips the fuse like any line");
}

#[test]
fn mild_english_in_a_remark_is_masked_not_nice_boat() {
    let mut p = Panel::new();
    p.apply_event(&ev("start", "PC", "s3", None));
    assert_eq!(p.apply_event(&ev("line", "PC", "s3", Some("<!-- this fan is shit -->"))), None);
    let last = &p.rows.last().unwrap().0;
    assert!(last.contains("s**t"), "{last}");
}

#[test]
fn lines_paint_incrementally_and_only_a_start_repaints_everything() {
    let mut p = Panel::new();
    let base = p.redraws;
    p.apply_event(&ev("start", "Mac", "a", None));
    assert_eq!(p.redraws, base + 1);
    let before = p.image().to_vec();
    p.apply_event(&ev("line", "Mac", "a", Some("<rect x=\"8\" y=\"6\" width=\"224\" height=\"176\" rx=\"38\" ry=\"38\" fill=\"#E2E6EC\"/>")));
    assert_eq!(p.redraws, base + 1, "an element does not trigger a full repaint");
    let changed = before.iter().zip(p.image()).filter(|(a, b)| a != b).count();
    assert!(changed > 20_000, "the shell was painted ({changed})");
    // Rejected lines show in the code but draw nothing in the art area.
    let art_before: Vec<u8> = p.image()[..(CODE_Y0 * PANEL_W * 3) as usize].to_vec();
    p.apply_event(&ev("line", "Mac", "a", Some("<path d=\"M0 0\" fill=\"#ff0000\"/>")));
    let art_after = &p.image()[..(CODE_Y0 * PANEL_W * 3) as usize];
    let diff = art_before.iter().zip(art_after).filter(|(a, b)| a != b).count();
    assert!(diff < 2000, "only the header text may change ({diff})");
}

#[test]
fn shapes_stay_inside_their_slot() {
    let mut p = Panel::new();
    p.apply_event(&ev("start", "Mac", "b", None));
    let code_before: Vec<u8> = p.image()[(CODE_Y0 * PANEL_W * 3) as usize..].to_vec();
    // A huge circle is clipped to the Mac canvas: it never covers the code or the PC slot.
    p.apply_event(&ev("line", "Mac", "b", Some("<circle cx=\"120\" cy=\"100\" r=\"400\" fill=\"#FF0000\"/>")));
    let img = p.image();
    let (ox, oy, s) = Who::Mac.slot();
    let red = |x: i32, y: i32| {
        let i = ((y * PANEL_W + x) * 3) as usize;
        img[i] == 255 && img[i + 1] == 0
    };
    assert!(red(ox as i32 + 50, oy as i32 + 50));
    assert!(!red((ox + 240.0 * s) as i32 + 6, oy as i32 + 50), "PC slot untouched");
    let code_after = &img[(CODE_Y0 * PANEL_W * 3) as usize..];
    let reds = code_after.chunks(3).zip(code_before.chunks(3)).filter(|(a, b)| a != b && a[0] == 255 && a[1] == 0).count();
    assert_eq!(reds, 0, "code area untouched by the shape");
}

#[test]
fn wraps_long_lines_with_an_indent() {
    let l = "<rect x=\"44\" y=\"172\" width=\"36\" height=\"32\" rx=\"7\" ry=\"7\" fill=\"#C4CAD3\"/>";
    let rows = wrap_rows(l);
    assert!(rows.len() >= 2);
    assert!(rows.iter().all(|r| r.chars().count() <= CODE_COLS), "{rows:?}");
    assert!(rows[1].starts_with("  "));
    assert_eq!(CODE_COLS, 46);
    assert!(CODE_ROWS >= 20);
}

#[test]
fn json_reader_handles_escapes() {
    let line = r##"{"t": "line", "who": "PC", "seg": "x", "text": "<rect fill=\"#FFFFFF\"/> \u3042 \\"}"##;
    assert_eq!(json_str(line, "text").as_deref(), Some("<rect fill=\"#FFFFFF\"/> \u{3042} \\"));
    assert_eq!(json_str(line, "who").as_deref(), Some("PC"));
}

#[test]
fn foreign_or_stale_lines_are_ignored() {
    let mut p = Panel::new();
    p.apply_event(&ev("start", "Mac", "m1", None));
    // A line for another take or the other body does not draw.
    p.apply_event(&ev("line", "PC", "m1", Some("<circle cx=\"86\" cy=\"64\" r=\"10\" fill=\"#E8ECF0\"/>")));
    p.apply_event(&ev("line", "Mac", "old", Some("<circle cx=\"86\" cy=\"64\" r=\"10\" fill=\"#E8ECF0\"/>")));
    assert!(p.mac.elems.is_empty() && p.pc.elems.is_empty());
    p.apply_event(&ev("end", "Mac", "m1", None));
    assert!(!p.is_drawing());
    assert!(p.is_visible(), "the finished drawing stays up");
}

/// Offline previews (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_selfportrait`): replays the real
/// model outputs in `T38_RUNS` (mac_*.svg / pc_*.svg) through the panel and writes PPMs of the 437x720 column.
#[test]
#[ignore]
fn dump_selfportrait_previews() {
    let (Ok(dir), Ok(runs)) = (std::env::var("T38_PREVIEW_DIR"), std::env::var("T38_RUNS")) else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    for n in 1..=3 {
        let mac = std::fs::read_to_string(format!("{runs}/mac_{n}.svg")).unwrap_or_default();
        let pc = std::fs::read_to_string(format!("{runs}/pc_{n}.svg")).unwrap_or_default();
        let mut p = Panel::new();
        p.apply_event(&ev("start", "Mac", "m", None));
        for l in mac.lines() {
            if let Some(r) = p.apply_event(&ev("line", "Mac", "m", Some(l))) {
                println!("T38 mac_{n} NICE_BOAT {r}");
            }
        }
        p.apply_event(&ev("end", "Mac", "m", None));
        std::fs::write(format!("{dir}/panel_mac_done_{n}.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
        p.apply_event(&ev("start", "PC", "p", None));
        let pl: Vec<&str> = pc.lines().collect();
        for (i, l) in pl.iter().enumerate() {
            if let Some(r) = p.apply_event(&ev("line", "PC", "p", Some(l))) {
                println!("T38 pc_{n} NICE_BOAT {r}");
            }
            if i + 1 == pl.len() * 3 / 5 {
                std::fs::write(format!("{dir}/panel_pc_mid_{n}.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
            }
        }
        p.apply_event(&ev("end", "PC", "p", None));
        std::fs::write(format!("{dir}/panel_both_done_{n}.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
        println!("T38 run {n}: mac {} elems, pc {} elems", p.mac.elems.len(), p.pc.elems.len());
    }
}

/// Full on-air frame with the panel, through the real stage renderer and the real `poll` path
/// (`T38_PREVIEW_DIR=... T38_RUNS=... cargo test --release -- --ignored dump_selfportrait_frame`).
#[test]
#[ignore]
fn dump_selfportrait_frame() {
    use crate::fuse::AirState;
    use crate::stage::{SceneCue, StageWorld, FRAME_BYTES, HEIGHT, OTHER_LINE_BRAIN, WIDTH};
    let (Ok(dir), Ok(runs)) = (std::env::var("T38_PREVIEW_DIR"), std::env::var("T38_RUNS")) else { return };
    let work = std::env::temp_dir().join(format!("t38_frame_{}", std::process::id()));
    std::fs::create_dir_all(work.join("selfportrait")).unwrap();
    let path = events_path(&work);
    std::fs::write(&path, "").unwrap();
    let t0 = std::time::Instant::now();
    poll(&work, t0); // the watcher starts at the end of the file
    let mac = std::fs::read_to_string(format!("{runs}/mac_1.svg")).unwrap();
    let pc = std::fs::read_to_string(format!("{runs}/pc_1.svg")).unwrap();
    let mut evs = vec![ev("start", "Mac", "m", None)];
    evs.extend(mac.lines().map(|l| ev("line", "Mac", "m", Some(l))));
    evs.push(ev("end", "Mac", "m", None));
    evs.push(ev("start", "PC", "p", None));
    let pl: Vec<&str> = pc.lines().collect();
    evs.extend(pl[..pl.len() * 3 / 5].iter().map(|l| ev("line", "PC", "p", Some(l))));
    std::fs::write(&path, evs.join("\n") + "\n").unwrap();
    let r = poll(&work, t0 + std::time::Duration::from_secs(1));
    assert!(r.nice_boat.is_none(), "{r:?}");
    let mut world = StageWorld::new();
    let mut buf = vec![0u8; FRAME_BYTES];
    for f in 0..90u64 {
        world.step_and_render(&mut buf, AirState::Live, f * 2, "PC", 0.5, &SceneCue::default(), None, OTHER_LINE_BRAIN);
    }
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    out.extend_from_slice(&buf);
    std::fs::write(format!("{dir}/onair_frame_pc_mid.ppm"), out).unwrap();
    let _ = std::fs::remove_dir_all(&work);
}

// ------------------------------------------------------------------------------------------------ T-39 live coding

fn band_ink(img: &[u8], y0: i32, y1: i32) -> u32 {
    let mut ink = 0u32;
    for y in y0..y1 {
        for x in 0..PANEL_W {
            let i = ((y * PANEL_W + x) * 3) as usize;
            let (r, g, b) = (img[i], img[i + 1], img[i + 2]);
            // SIDE is [8, 10, 18]; caption ink is much lighter.
            if (r as u16) + (g as u16) + (b as u16) > 80 {
                ink += 1;
            }
        }
    }
    ink
}

fn ev_start(who: &str, seg: &str, vb: &str, subject: &str) -> String {
    ev_start_labels(who, seg, vb, subject, "", "")
}

fn ev_start_labels(who: &str, seg: &str, vb: &str, subject: &str, ja: &str, en: &str) -> String {
    format!(
        "{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"{vb}\", \"subject\": \"{subject}\", \"label_ja\": \"{ja}\", \"label_en\": \"{en}\"}}"
    )
}

fn ev_start_text(who: &str, seg: &str, ja: &str, en: &str) -> String {
    format!(
        "{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"240 240\", \"subject\": \"luck oracle\", \"label_ja\": \"{ja}\", \"label_en\": \"{en}\", \"fmt\": \"text\"}}"
    )
}


#[test]
fn start_event_sets_the_take_canvas_and_the_header_subject() {
    let mut p = Panel::new();
    // Mac draws its partner: PC's tall canvas in Mac's slot.
    assert_eq!(p.apply_event(&ev_start_labels("Mac", "a", "200 330", "portrait of PC", "Macが描いたPC", "PC, drawn by Mac")), None);
    assert_eq!(p.mac.vb, (200, 330));
    assert_eq!(p.mac.label_ja, "Macが描いたPC");
    assert_eq!(p.mac.label_en, "PC, drawn by Mac");
    assert!(p.header().contains("Macが描いたPC"), "{}", p.header());
    assert!(p.header().contains("PC, drawn by Mac"), "{}", p.header());
    assert_eq!(p.apply_event(&ev("line", "Mac", "a", Some("<svg viewBox=\"0 0 200 330\">"))), None);
    assert_eq!(p.rows.last().unwrap().1, RowKind::Code, "header for the partner canvas is accepted");
    p.apply_event(&ev("line", "Mac", "a", Some("<rect x=\"22\" y=\"8\" width=\"156\" height=\"314\" rx=\"10\" ry=\"10\" fill=\"#1C1E26\"/>")));
    assert_eq!(p.mac.elems.len(), 1);
    // The drawer's own header is now the wrong canvas for this take.
    assert_eq!(parse_line_vb("<svg viewBox=\"0 0 240 210\">", p.mac.vb), Line::Reject);
    p.apply_event(&ev("end", "Mac", "a", None));
    assert_eq!(p.header(), "Mac & PC live coding (SVG)");
    // Free subject 240x240 on PC; bad vb falls back to the drawer's body.
    p.apply_event(&ev_start("PC", "b", "240 240", "a rubber duck"));
    assert_eq!(p.pc.vb, (240, 240));
    assert_eq!(p.mac.elems.len(), 1, "the other slot keeps its last picture");
    p.apply_event(&ev_start("PC", "c", "9999 1", "x"));
    assert_eq!(p.pc.vb, (200, 330));
    assert_eq!(parse_vb(Some("240 240 1"), Who::Mac), (240, 210));
    assert_eq!(parse_vb(None, Who::Pc), (200, 330));
}

#[test]
fn every_canvas_fits_inside_its_own_slot_box() {
    for who in [Who::Mac, Who::Pc] {
        for vb in [(240, 210), (200, 330), (240, 240), (50, 600), (600, 50)] {
            let (ox, oy, s) = who.place(vb);
            let (bx, bw) = who.slot_box();
            assert!(ox >= bx - 0.01 && ox + vb.0 as f32 * s <= bx + bw + 0.01, "{who:?} {vb:?}");
            assert!(oy >= (ART_Y0 + 20) as f32 && oy + vb.1 as f32 * s <= (ART_Y0 + ART_H) as f32, "{who:?} {vb:?}");
        }
    }
    // The two boxes never overlap.
    let (mx, mw) = Who::Mac.slot_box();
    let (px, _) = Who::Pc.slot_box();
    assert!(mx + mw < px);
}

#[test]
fn a_subject_that_trips_the_fuse_fires_nice_boat_before_anything_is_drawn() {
    let mut p = Panel::new();
    let r = p.apply_event(&ev_start("PC", "v", "240 240", "see http://example.com"));
    assert!(r.as_deref().is_some_and(|s| s.starts_with("selfportrait:")), "{r:?}");
    assert!(!p.is_drawing());
    // The take's lines are ignored afterwards.
    assert_eq!(p.apply_event(&ev("line", "PC", "v", Some("<circle cx=\"86\" cy=\"64\" r=\"10\" fill=\"#E8ECF0\"/>"))), None);
    assert!(p.pc.elems.is_empty());
    // A mild word in a subject is masked in the header, like a remark.
    p.apply_event(&ev_start("Mac", "w", "240 240", "a shit cake"));
    assert!(p.header().contains("s**t"), "{}", p.header());
    // Non-ASCII never reaches the header font.
    assert_eq!(subject_label("\u{304a}\u{306b}\u{304e}\u{308a} duck"), "???? duck");
}

#[test]
fn bilingual_slot_captions_say_who_drew_what() {
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels("Mac", "a", "200 330", "portrait of PC", "Macが描いたPC", "PC, drawn by Mac"));
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels("PC", "b", "240 210", "portrait of Mac", "PCが描いたMac", "Mac, drawn by PC"));
    assert_eq!(p.mac.label_ja, "Macが描いたPC");
    assert_eq!(p.pc.label_ja, "PCが描いたMac");
    assert!(p.header().contains("PCが描いたMac"), "{}", p.header());
    let r = p.apply_event(&ev_start_labels("Mac", "v", "240 240", "viewer request", "see http://example.com", "duck, drawn by Mac"));
    assert!(r.as_deref().is_some_and(|s| s.starts_with("selfportrait:")), "{r:?}");
}

#[test]
fn portrait_mode_does_not_repeat_the_slot_caption_at_the_top() {
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels(
        "Mac", "a", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait",
    ));
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels(
        "PC", "b", "200 330", "self-portrait", "PCの自画像", "PC self-portrait",
    ));
    let img = p.image();
    let top = band_ink(img, 0, ART_Y0 - 1);
    assert_eq!(top, 0, "top of the panel must stay empty while drawing, got {top} ink px");
    let slots = band_ink(img, ART_Y0, ART_Y0 + 44);
    assert!(slots > 200, "slot captions should be drawn, got {slots}");
    p.apply_event(&ev("end", "PC", "b", None));
    let top2 = band_ink(p.image(), 0, ART_Y0 - 1);
    assert_eq!(top2, 0, "idle title must not come back after end, got {top2}");
}

#[test]
fn partner_and_free_slot_captions_stay_on_the_slots() {
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels("Mac", "a", "200 330", "portrait of PC", "Macが描いたPC", "PC, drawn by Mac"));
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels("PC", "b", "240 240", "an onigiri", "PCが描いたおにぎり", "Onigiri, drawn by PC"));
    assert_eq!(p.mac.label_ja, "Macが描いたPC");
    assert_eq!(p.pc.label_ja, "PCが描いたおにぎり");
    assert_eq!(p.pc.label_en, "Onigiri, drawn by PC");
    assert_eq!(band_ink(p.image(), 0, ART_Y0 - 1), 0);
    assert!(band_ink(p.image(), ART_Y0, ART_Y0 + 44) > 200);
}

/// Preview of bilingual drawer labels and the 3-line outfit caption
/// (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_labels_preview`).
#[test]
#[ignore]
fn dump_labels_preview() {
    use crate::nukumi_outfit::{draw_outfit_name, look_by_key, LABEL_BAND_H, LABEL_Y};
    use crate::rust_nukumi::{BOX_X, BOX_Y};
    use crate::stage::{HEIGHT, WIDTH};
    let Ok(dir) = std::env::var("T38_PREVIEW_DIR") else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    let feed_svg = |p: &mut Panel, who: &str, seg: &str, path: &str, fallback: &str| {
        if let Ok(runs) = std::env::var("T38_RUNS") {
            if let Ok(svg) = std::fs::read_to_string(format!("{runs}/{path}")) {
                for l in svg.lines() {
                    p.apply_event(&ev("line", who, seg, Some(l)));
                }
                return;
            }
        }
        p.apply_event(&ev("line", who, seg, Some(fallback)));
    };
    let mac_body = "<rect x=\"8\" y=\"6\" width=\"224\" height=\"176\" rx=\"38\" ry=\"38\" fill=\"#E2E6EC\"/>";
    let pc_body = "<rect x=\"22\" y=\"8\" width=\"156\" height=\"314\" rx=\"10\" ry=\"10\" fill=\"#1C1E26\"/>";
    let onigiri = "<ellipse cx=\"120\" cy=\"140\" rx=\"70\" ry=\"62\" fill=\"#F5F0E6\"/><rect x=\"95\" y=\"175\" width=\"50\" height=\"28\" fill=\"#2A2A2A\"/>";

    // 1a. Self-portrait round: both bodies, no title at the very top of the panel.
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels("Mac", "a", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait"));
    feed_svg(&mut p, "Mac", "a", "mac_1.svg", mac_body);
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels("PC", "b", "200 330", "self-portrait", "PCの自画像", "PC self-portrait"));
    feed_svg(&mut p, "PC", "b", "pc_1.svg", pc_body);
    std::fs::write(format!("{dir}/panel_self.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();

    // 1b. Partner round.
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels("Mac", "a", "200 330", "portrait of PC", "Macが描いたPC", "PC, drawn by Mac"));
    feed_svg(&mut p, "Mac", "a", "pc_1.svg", pc_body);
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels("PC", "b", "240 210", "portrait of Mac", "PCが描いたMac", "Mac, drawn by PC"));
    feed_svg(&mut p, "PC", "b", "mac_1.svg", mac_body);
    std::fs::write(format!("{dir}/panel_partner.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
    std::fs::write(format!("{dir}/panel_labels.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();

    // 1c. Free subject (おにぎり) after a self-portrait remains in the other slot.
    let mut p = Panel::new();
    p.apply_event(&ev_start_labels("Mac", "a", "240 210", "self-portrait", "Macの自画像", "Mac self-portrait"));
    feed_svg(&mut p, "Mac", "a", "mac_1.svg", mac_body);
    p.apply_event(&ev("end", "Mac", "a", None));
    p.apply_event(&ev_start_labels("PC", "c", "240 240", "an onigiri", "PCが描いたおにぎり", "Onigiri, drawn by PC"));
    p.apply_event(&ev("line", "PC", "c", Some(onigiri)));
    std::fs::write(format!("{dir}/panel_free.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();

    // 2. Right-column outfit caption on a dark column, just above ぬくみ's box.
    let mut buf = vec![8u8; WIDTH * HEIGHT * 3];
    // Hint the ぬくみ box so the finger's target is visible.
    for y in BOX_Y..BOX_Y + 40 {
        for x in BOX_X..BOX_X + 420 {
            let i = ((y as usize) * WIDTH + x as usize) * 3;
            buf[i] = 30; buf[i + 1] = 34; buf[i + 2] = 48;
        }
    }
    let tabi = look_by_key("tabi").expect("tabi");
    let band = draw_outfit_name(&mut buf, BOX_X, BOX_Y, tabi.name, tabi.name_en).unwrap();
    std::fs::write(format!("{dir}/onair_outfit_caption.ppm"), ppm(&buf, WIDTH as i32, HEIGHT as i32)).unwrap();
    // Tight crop around the caption + a sliver of the box it points at.
    let cx0 = band.0.max(0);
    let cy0 = (band.1 - 8).max(0);
    let cx1 = (band.0 + band.2).min(WIDTH as i32);
    let cy1 = (BOX_Y + 36).min(HEIGHT as i32);
    let cw = cx1 - cx0;
    let ch = cy1 - cy0;
    let mut crop = vec![0u8; (cw * ch * 3) as usize];
    for y in 0..ch {
        for x in 0..cw {
            let s = (((cy0 + y) as usize) * WIDTH + (cx0 + x) as usize) * 3;
            let d = ((y * cw + x) * 3) as usize;
            crop[d..d + 3].copy_from_slice(&buf[s..s + 3]);
        }
    }
    std::fs::write(format!("{dir}/outfit_caption_crop.ppm"), ppm(&crop, cw, ch)).unwrap();
    let _ = (LABEL_Y, LABEL_BAND_H);
}


#[test]
fn text_show_start_uses_written_by_and_skips_the_svg_whitelist() {
    let mut p = Panel::new();
    assert_eq!(
        p.apply_event(&ev_start_text("Mac", "t1", "Macが書いた占い", "a luck oracle, written by Mac")),
        None
    );
    assert!(p.text_mode);
    assert!(p.header().contains("Macが書いた占い"), "{}", p.header());
    assert!(p.header().contains("written by Mac"), "{}", p.header());
    assert!(p.rows[0].0.contains("writes luck oracle"), "{}", p.rows[0].0);

    p.apply_event(&ev("line", "Mac", "t1", Some("# 確率占いの機械 v2.0")));
    p.apply_event(&ev("line", "Mac", "t1", Some("FINAL LUCK SCORE: 0.003%")));
    p.apply_event(&ev("line", "Mac", "t1", Some("OUTPUT:")));
    p.apply_event(&ev("line", "Mac", "t1", Some("「その確率、ワシが出したくないな。」")));
    assert_eq!(p.mac.elems.len(), 0, "text lines must not become SVG");
    assert!(p.term_lines.iter().any(|(t, _)| t.contains("その確率")), "{:?}", p.term_lines);
    assert_eq!(p.term_lines.last().map(|x| x.1), Some(TermKind::Punch));

    // Punchline ink in the art box (CJK, not the ASCII code strip).
    let img = p.image();
    let mut ink = 0u32;
    for y in ART_Y0 + 4..ART_Y0 + ART_H - 4 {
        for x in 10..PANEL_W - 10 {
            let i = ((y * PANEL_W + x) * 3) as usize;
            let (r, g, b) = (img[i], img[i + 1], img[i + 2]);
            // Terminal text is light; the art background is dark ~14,18,28.
            if r as u16 + g as u16 + b as u16 > 200 {
                ink += 1;
            }
        }
    }
    assert!(ink > 200, "expected punchline / terminal ink, got {ink}");

    p.apply_event(&ev("end", "Mac", "t1", None));
    assert!(!p.is_drawing());
    assert!(p.text_mode, "finished show stays on the panel");
    assert!(p.header().contains("Macが書いた占い"), "header stays after end: {}", p.header());
    let top = band_ink(p.image(), 0, ART_Y0 - 1);
    assert!(top > 200, "text-show caption stays at the top of the panel, got {top}");

    // A later SVG start leaves text mode.
    p.apply_event(&ev_start_labels("PC", "b", "240 210", "portrait of Mac", "PCが描いたMac", "Mac, drawn by PC"));
    assert!(!p.text_mode);
    assert!(p.term_lines.is_empty());
}

#[test]
fn text_show_line_still_trips_the_fuse() {
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("PC", "t2", "PCが書いた占い", "a luck oracle, written by PC"));
    let r = p.apply_event(&ev("line", "PC", "t2", Some("kill yourself today")));
    assert!(r.is_some(), "expected a NICE_BOAT reason, got {r:?}");
    assert!(!p.text_mode);
    assert!(p.term_lines.is_empty());
}

/// Offline preview of the Probability Oracle text show (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_textshow_preview`).
#[test]
#[ignore]
fn dump_textshow_preview() {
    let Ok(dir) = std::env::var("T38_PREVIEW_DIR") else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("Mac", "play1", "Macが書いた占い", "a luck oracle, written by Mac"));
    let show = r#"$ python3 omikuji_v2.py
# 確率占いの機械 v2.0
[BOOT] Oracle engine loaded.
[BOOT] Luck sensor: OK
[BOOT] Ego module: CRITICAL
> INSERT COIN (¥100)
> COIN ACCEPTED. WELCOME, MORTAL.
CALCULATING YOUR FATE...
  過去30日の運気  12%
  昨夜の寝不足    -8%
  ラッキーカラー  灰色 → +3%
  直感補正        44%
  自己過信バグ    +9999%
[WARNING] ego module exceeded buffer.
[WARNING] clipping to reality...
  補正後  0.003%
RECALCULATING WITH MERCY...
   mercy not found.
FINAL LUCK SCORE: 0.003%
  +------------------+
  |  判定: 凶        |
  |  確信度: 99.997% |
  +------------------+
OUTPUT:
「その確率、ワシが出したくないな。」
[SESSION COMPLETE]"#;
    for l in show.lines() {
        p.apply_event(&ev("line", "Mac", "play1", Some(l)));
    }
    p.apply_event(&ev("end", "Mac", "play1", None));
    std::fs::write(format!("{dir}/textshow_preview.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
}


#[test]
fn roulette_spin_take_shows_gold_picks_and_still_trips_the_fuse() {
    let mut p = Panel::new();
    assert_eq!(
        p.apply_event(&ev_start_text("Mac", "s1", "コメントルーレット", "Comment Roulette")),
        None
    );
    assert!(p.text_mode);
    assert!(p.header().contains("コメントルーレット"), "{}", p.header());
    for l in [
        "$ comment-roulette --pick 3",
        "# no edits. no second try.",
        "POOL: 8 orders (1 from viewers)",
        "SPIN 1/3 ......",
        ">> 1. a snail",
        "SPIN 2/3 ......",
        ">> 2. ラーメン",
        "# Mac draws all 3 in one picture",
    ] {
        assert_eq!(p.apply_event(&ev("line", "Mac", "s1", Some(l))), None, "{l}");
    }
    let picks: Vec<_> = p.term_lines.iter().filter(|(_, k)| *k == TermKind::Punch).collect();
    assert_eq!(picks.len(), 2, "{:?}", p.term_lines);
    assert!(picks[1].0.contains("ラーメン"));
    assert_eq!(p.mac.elems.len(), 0, "spin lines are text, never SVG");
    // The next SVG take leaves the terminal.
    let spin_top = band_ink(p.image(), 0, ART_Y0 - 1);
    assert!(spin_top > 200, "roulette spin caption stays at the top, got {spin_top}");
    p.apply_event("{\"t\": \"start\", \"who\": \"Mac\", \"seg\": \"d1\", \"vb\": \"240 240\", \"subject\": \"comment roulette\", \"label_ja\": \"Macが描いた注文絵\", \"label_en\": \"orders, drawn by Mac\"}");
    assert!(!p.text_mode);
    assert!(p.term_lines.is_empty());
    assert!(p.header().contains("注文絵"), "{}", p.header());
    assert_eq!(band_ink(p.image(), 0, ART_Y0 - 1), 0, "drawing take must not repeat the slot caption at the top");
    assert!(band_ink(p.image(), ART_Y0, ART_Y0 + 44) > 200, "roulette drawing caption sits on the slot");

    // A bad pick line (a viewer order that trips the fuse) → NICE_BOAT, nothing kept.
    let mut q = Panel::new();
    q.apply_event(&ev_start_text("PC", "s2", "コメントルーレット", "Comment Roulette"));
    let r = q.apply_event(&ev("line", "PC", "s2", Some(">> 1. kill yourself today")));
    assert!(r.is_some(), "expected NICE_BOAT, got {r:?}");
    assert!(!q.text_mode);
    assert!(q.term_lines.is_empty());
}


#[test]
fn impossible_sum_take_colours_moves_miscounts_and_the_verdict_and_still_trips_the_fuse() {
    let mut p = Panel::new();
    assert_eq!(p.apply_event(&ev_start_text("Mac", "su1", "MacとPCの足し算", "Mac & PC: exact sum")), None);
    assert!(p.text_mode);
    assert!(p.header().contains("MacとPCの足し算"), "{}", p.header());
    for l in [
        "$ sum --target 57 --cap 9 --moves 12",
        "# no calculator. no erasing.",
        "# cooperate or bust.",
        "# Mac: ok 48 left, you take 9",
        "Mac +9 = 9 / 57",
        "PC +9 = 18 / 57",
        "!! miscount: Mac said 28, real total 27",
        "!! Mac fumbled: no number from 1 to 9",
        ">> CLEARED: exactly 57 in 8 moves",
    ] {
        assert_eq!(p.apply_event(&ev("line", "Mac", "su1", Some(l))), None, "{l}");
    }
    let kinds: Vec<TermKind> = p.term_lines.iter().map(|x| x.1).collect();
    assert_eq!(kinds[0], TermKind::Code, "the command line");
    assert_eq!(kinds[1], TermKind::Comment);
    assert_eq!(kinds[4], TermKind::Code, "a move line is plain");
    assert_eq!(kinds[6], TermKind::Output, "miscount is amber");
    assert_eq!(kinds[7], TermKind::Output, "fumble is amber");
    assert_eq!(kinds[8], TermKind::Punch, "the verdict is gold");
    assert_eq!(p.mac.elems.len(), 0, "text only, never SVG");
    assert_eq!(p.pc.elems.len(), 0);
    // A remark that trips the fuse → NICE_BOAT, nothing kept.
    let mut q = Panel::new();
    q.apply_event(&ev_start_text("PC", "su2", "MacとPCの足し算", "Mac & PC: exact sum"));
    let r = q.apply_event(&ev("line", "PC", "su2", Some("# PC: kill yourself today")));
    assert!(r.is_some(), "expected NICE_BOAT, got {r:?}");
    assert!(!q.text_mode);
    assert!(q.term_lines.is_empty());
}


#[test]
fn planning_meeting_take_colours_the_ballot_and_still_trips_the_fuse() {
    let mut p = Panel::new();
    assert_eq!(p.apply_event(&ev_start_text("Mac", "kk1", "MacとPCのかいぎ", "Mac & PC: planning")), None);
    assert!(p.text_mode);
    assert!(p.header().contains("MacとPCのかいぎ"), "{}", p.header());
    for l in [
        "$ kikaku --brief uncertain,text,cooperate",
        "# winner goes to the workshop. not built live.",
        "# Mac pitches",
        "A1 Silent Movie Subs [corner]",
        "# Alternate subtitles; CUT if they clash",
        "# votes",
        "# Mac: B1 B3 -- locked room and the sum",
        ">> TALLY: B1:2 B3:2",
        ">> TIE: pick the lighter one",
        ">> WINNER: B3 Impossible Sum",
        "# already in the lineup: Impossible Sum",
        ">> FILED: sent to the workshop list",
    ] {
        assert_eq!(p.apply_event(&ev("line", "Mac", "kk1", Some(l))), None, "{l}");
    }
    let kinds: Vec<TermKind> = p.term_lines.iter().map(|x| x.1).collect();
    assert_eq!(kinds[0], TermKind::Code, "the command line");
    assert_eq!(kinds[1], TermKind::Comment);
    assert_eq!(kinds[3], TermKind::Code, "a pitch line is plain");
    assert_eq!(kinds[7], TermKind::Punch, "the tally is gold");
    assert_eq!(kinds[9], TermKind::Punch, "the winner is gold");
    assert_eq!(kinds[11], TermKind::Punch, "filed is gold");
    assert_eq!(p.mac.elems.len(), 0, "text only, never SVG");
    assert_eq!(p.pc.elems.len(), 0);
    let mut q = Panel::new();
    q.apply_event(&ev_start_text("PC", "kk2", "MacとPCのかいぎ", "Mac & PC: planning"));
    let r = q.apply_event(&ev("line", "PC", "kk2", Some("# PC: kill yourself today")));
    assert!(r.is_some(), "expected NICE_BOAT, got {r:?}");
    assert!(!q.text_mode);
    assert!(q.term_lines.is_empty());
}

#[test]
fn planning_meeting_captions_fit_the_narrowest_slot() {
    for (ja, en) in [("MacとPCのかいぎ", "Mac & PC: planning")] {
        let wj = crate::nukumi_outfit::text_width(ja);
        let we = crate::nukumi_outfit::text_width(en);
        assert!(wj <= 193, "{ja} is {wj}px");
        assert!(we <= 193, "{en} is {we}px");
        for ch in ja.chars().chain(en.chars()) {
            assert!(crate::nukumi_outfit::text_width(&ch.to_string()) > 0 || ch == ' ', "no glyph for {ch}");
        }
    }
}

/// Offline preview of Comment Roulette (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_roulette_preview`):
/// the spin take, then the drawing with real M6 SVG lines from the play session.
#[test]
#[ignore]
fn dump_roulette_preview() {
    let Ok(dir) = std::env::var("T38_PREVIEW_DIR") else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("Mac", "sp", "コメントルーレット", "Comment Roulette"));
    for l in [
        "$ comment-roulette --pick 3",
        "# no edits. no second try.",
        "POOL: 8 orders (2 from viewers)",
        "SPIN 1/3 ......",
        ">> 1. viewer order",
        "SPIN 2/3 ......",
        ">> 2. ラーメン",
        "SPIN 3/3 ......",
        ">> 3. a snail / カタツムリ",
        "# Mac draws all 3 in one picture",
    ] {
        p.apply_event(&ev("line", "Mac", "sp", Some(l)));
    }
    p.apply_event(&ev("end", "Mac", "sp", None));
    std::fs::write(format!("{dir}/roulette_spin.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();

    let mac = r##"<svg viewBox="0 0 240 240">
<rect x="0" y="0" width="240" height="240" fill="#FFF5E6"/>
<!-- cat body -->
<ellipse cx="70" cy="185" rx="42" ry="38" fill="#FF9944"/>
<!-- cat head -->
<circle cx="70" cy="130" r="30" fill="#FF9944"/>
<!-- left ear -->
<ellipse cx="50" cy="105" rx="10" ry="16" fill="#FFBB77" transform="rotate(-15 50 105)"/>
<!-- right ear -->
<ellipse cx="90" cy="105" rx="10" ry="16" fill="#FFBB77" transform="rotate(15 90 105)"/>
<!-- crown -->
<rect x="50" y="92" width="40" height="12" fill="#FFD700" rx="2"/>
<!-- ramen bowl -->
<ellipse cx="180" cy="150" rx="45" ry="30" fill="#EE4444"/>
<!-- ramen noodles -->
<ellipse cx="180" cy="130" rx="38" ry="18" fill="#FFEEAA"/>
<!-- eating person head -->
<circle cx="180" cy="80" r="22" fill="#FFD5A8"/>
<!-- snail shell -->
<circle cx="120" cy="60" r="20" fill="#CC8844"/>
<!-- snail"##;
    let pc = r##"<svg viewBox="0 0 240 240">
<!-- dark space background -->
<rect x="0" y="0" width="240" height="240" rx="15" fill="#0B0B3A"/>
<!-- moon in space -->
<circle cx="55" cy="45" r="20" fill="#F5E6B8"/>
<!-- planet ring -->
<ellipse cx="190" cy="38" rx="22" ry="7" fill="#8B6FC0"/>
<!-- planet body -->
<circle cx="190" cy="38" r="14" fill="#C9A0FF"/>
<!-- scarf wrap around neck -->
<ellipse cx="120" cy="175" rx="55" ry="12" fill="#E84393"/>
<!-- scarf hanging end -->
<rect x="155" y="175" width="14" height="55" rx="7" fill="#E84393"/>
<!-- lucky star -->
<ellipse cx="120" cy="100" rx="40" ry="16" fill="#FFD700" transform="rotate(0 120 100)"/>
<ellipse cx="120" cy="100" rx="40" ry="16" fill="#FFD700" transform="rotate(60 120 100)"/>
<ellipse cx="120" cy="100" rx="40" ry="16" fill="#FFD700" transform="rotate(120 120 100)"/>
<!-- star"##;
    p.apply_event("{\"t\": \"start\", \"who\": \"Mac\", \"seg\": \"d1\", \"vb\": \"240 240\", \"subject\": \"comment roulette\", \"label_ja\": \"Macが描いた注文絵\", \"label_en\": \"orders, drawn by Mac\"}");
    for l in mac.lines() {
        p.apply_event(&ev("line", "Mac", "d1", Some(l)));
    }
    p.apply_event(&ev("end", "Mac", "d1", None));
    p.apply_event("{\"t\": \"start\", \"who\": \"PC\", \"seg\": \"d2\", \"vb\": \"240 240\", \"subject\": \"comment roulette\", \"label_ja\": \"PCが描いた注文絵\", \"label_en\": \"orders, drawn by PC\"}");
    for l in pc.lines() {
        p.apply_event(&ev("line", "PC", "d2", Some(l)));
    }
    p.apply_event(&ev("end", "PC", "d2", None));
    std::fs::write(format!("{dir}/roulette_draw.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
}


#[test]
fn roulette_slot_captions_fit_the_narrowest_slot_for_both_drawers() {
    // PC's slot is the narrowest (193px); the JA and EN captions must both fit in it.
    for (ja, en) in [("Macが描いた注文絵", "orders, drawn by Mac"), ("PCが描いた注文絵", "orders, drawn by PC")] {
        let wj = crate::nukumi_outfit::text_width(ja);
        let we = crate::nukumi_outfit::text_width(en);
        assert!(wj <= 193, "{ja} is {wj}px");
        assert!(we <= 193, "{en} is {we}px");
        for ch in ja.chars().chain(en.chars()) {
            assert!(crate::nukumi_outfit::text_width(&ch.to_string()) > 0 || ch == ' ', "no glyph for {ch}");
        }
    }
}

/// Offline preview of the Impossible Sum (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_sumgame_preview`):
/// two real M6 play takes, one cleared (with a slip) and one STUCK.
#[test]
#[ignore]
fn dump_sumgame_preview() {
    let Ok(dir) = std::env::var("T38_PREVIEW_DIR") else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("Mac", "sg1", "MacとPCの足し算", "Mac & PC: exact sum"));
    for l in [
        "$ sum --target 35 --digits 1-9 --once",
        "# no calculator. each number once.",
        "# cooperate or bust.",
        "# Mac: Starting small, lots of room to build",
        "Mac +1 = 1 / 35",
        "# PC: 10 on board, 25 left from 8 numbers",
        "PC +9 = 10 / 35",
        "# Mac: 13 done, need 22 from five numbers",
        "Mac +3 = 13 / 35",
        "# PC: 14 left, can make it with 6+8 or 7+... wait",
        "PC +8 = 21 / 35",
        "# Mac: 18 left, need 7 from 2 4 5 6",
        "Mac +7 = 28 / 35",
        "# PC: need exactly 4 next, hope you have it",
        "!! PC fumbled: 3 was already used",
        "# Mac: 5 left, need 5 exactly next move",
        "Mac +2 = 30 / 35",
        "# PC: Perfect, I got it!",
        "PC +5 = 35 / 35",
        ">> CLEARED: exactly 35 in 8 moves",
    ] {
        p.apply_event(&ev("line", "Mac", "sg1", Some(l)));
    }
    p.apply_event(&ev("end", "Mac", "sg1", None));
    std::fs::write(format!("{dir}/sumgame_cleared.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("PC", "sg2", "MacとPCの足し算", "Mac & PC: exact sum"));
    for l in [
        "$ sum --target 41 --digits 1-9 --once",
        "# from a viewer",
        "# cooperate or bust.",
        "# PC: Save small numbers, need to hit 41 exactly",
        "PC +9 = 9 / 41",
        "# Mac: Save 7 and 6 for the finish, PC",
        "Mac +8 = 17 / 41",
        "# PC: 3 left, need 17 so save 5 and 6",
        "PC +7 = 24 / 41",
        "# Mac: Need 14 from 1-2-4-5-6, two numbers",
        "Mac +3 = 27 / 41",
        "# PC: Need 10 from {1,2,5,6}, no pair works",
        "PC +4 = 31 / 41",
        ">> STUCK: 1 2 5 6 cannot make 10",
    ] {
        p.apply_event(&ev("line", "PC", "sg2", Some(l)));
    }
    p.apply_event(&ev("end", "PC", "sg2", None));
    std::fs::write(format!("{dir}/sumgame_stuck.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
}

/// Offline preview of the Planning Meeting (`T38_PREVIEW_DIR=... cargo test --release -- --ignored dump_kikaku_preview`).
#[test]
#[ignore]
fn dump_kikaku_preview() {
    let Ok(dir) = std::env::var("T38_PREVIEW_DIR") else { return };
    let ppm = |img: &[u8], w: i32, h: i32| {
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend_from_slice(img);
        out
    };
    let mut p = Panel::new();
    p.apply_event(&ev_start_text("Mac", "kk1", "MacとPCのかいぎ", "Mac & PC: planning"));
    for l in [
        "$ kikaku --brief uncertain,text,cooperate",
        "# winner goes to the workshop. not built live.",
        "# pitch 3 each, then vote.",
        "# Mac pitches",
        "A1 Ghost Story Relay [format]",
        "# We alternate sentences building one story;",
        "A2 Blind Map Coords [corner]",
        "# I describe a maze verbally; PC navigates",
        "A3 Two-Word Cinema [gag]",
        "# We each type two words per turn building a",
        "# PC pitches",
        "B1 Chain Reaction Poem [format]",
        "# Alternate one word per line to build a",
        "B2 Simultaneous Confessions [gag]",
        "# We each write a secret without seeing the",
        "B3 Blind Recipe Duel [corner]",
        "# One gives instructions, other follows",
        "# votes",
        "# Mac: A3 B3 -- Two-word cinema plus blind cooking? Chaos",
        "# PC: A1 B3 -- Your ghost stories always end with me dead.",
        ">> TALLY: A1:1 A3:1 B3:2",
        ">> WINNER: B3 Blind Recipe Duel",
        ">> FILED: sent to the workshop list",
    ] {
        p.apply_event(&ev("line", "Mac", "kk1", Some(l)));
    }
    p.apply_event(&ev("end", "Mac", "kk1", None));
    std::fs::write(format!("{dir}/kikaku_preview.ppm"), ppm(p.image(), PANEL_W, PANEL_H)).unwrap();
}

// ------------------------------------------------------------------------------------------------ T-46 coop build (fmt=coop)

fn ev_start_coop(who: &str, seg: &str) -> String {
    format!(
        "{{\"t\": \"start\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"vb\": \"240 240\", \"subject\": \"Coop Build\", \"label_ja\": \"ふたりのものづくり\", \"label_en\": \"Mac & PC: build\", \"fmt\": \"coop\"}}"
    )
}

fn ev_card(who: &str, seg: &str, text: &str) -> String {
    format!("{{\"t\": \"line\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"text\": \"{}\", \"card\": true}}", text.replace('"', "\\\""))
}

fn ev_reset(who: &str, seg: &str, card: bool, code: bool) -> String {
    format!("{{\"t\": \"reset\", \"who\": \"{who}\", \"seg\": \"{seg}\", \"card\": {card}, \"code\": {code}}}")
}

#[test]
fn coop_lines_go_to_one_side_only() {
    let mut p = Panel::new();
    assert_eq!(p.apply_event(&ev_start_coop("PC", "c1")), None);
    assert!(p.text_mode && p.coop_mode);
    let rows0 = p.rows.len();
    assert_eq!(p.apply_event(&ev("line", "PC", "c1", Some("# JAB: Mac, that title is shouting"))), None);
    assert_eq!(p.apply_event(&ev("line", "PC", "c1", Some("Ingredients:"))), None);
    assert_eq!(p.rows.len(), rows0 + 2, "code lines land in the left column");
    assert!(p.term_lines.is_empty(), "and not on the card");
    assert_eq!(p.rows.last().unwrap().0, "Ingredients:");
    assert_eq!(p.apply_event(&ev_card("PC", "c1", "# GOAL: a recipe for burnt toast")), None);
    assert_eq!(p.apply_event(&ev_card("PC", "c1", ">> 1. a title")), None);
    assert_eq!(p.term_lines.len(), 2, "card lines land on the centre card");
    assert_eq!(p.rows.len(), rows0 + 2, "and not in the code column");
    assert_eq!(p.term_lines[0].1, TermKind::Comment);
    assert_eq!(p.term_lines[1].1, TermKind::Punch);
    // the card text does not keep the old "await punch" state that text shows use
    assert!(!p.await_punch);
}

#[test]
fn coop_reset_clears_the_card_or_the_code_and_is_ignored_elsewhere() {
    let mut p = Panel::new();
    p.apply_event(&ev_start_coop("Mac", "c2"));
    p.apply_event(&ev("line", "Mac", "c2", Some("line a")));
    p.apply_event(&ev_card("Mac", "c2", "card a"));
    p.apply_event(&ev_reset("Mac", "c2", false, true));
    assert!(p.rows.is_empty() && p.term_lines.len() == 1);
    p.apply_event(&ev("line", "Mac", "c2", Some("line b")));
    p.apply_event(&ev_reset("Mac", "c2", true, false));
    assert!(p.term_lines.is_empty() && p.rows.len() == 1);
    // a reset of another seg does nothing
    p.apply_event(&ev_card("Mac", "c2", "card b"));
    p.apply_event(&ev_reset("Mac", "other", true, true));
    assert_eq!(p.term_lines.len(), 1);
    assert_eq!(p.rows.len(), 1);
    // a plain text take ignores reset events
    p.apply_event(&ev_start_text("PC", "t9", "PCが書いた占い", "a luck oracle, written by PC"));
    p.apply_event(&ev("line", "PC", "t9", Some("# hello")));
    p.apply_event(&ev_reset("PC", "t9", true, true));
    assert_eq!(p.term_lines.len(), 1);
}

#[test]
fn a_coop_card_line_or_code_line_that_trips_the_fuse_is_nice_boat_and_ends_the_take() {
    for card in [true, false] {
        let mut p = Panel::new();
        p.apply_event(&ev_start_coop("Mac", "c3"));
        p.apply_event(&ev("line", "Mac", "c3", Some("fine line")));
        p.apply_event(&ev_card("Mac", "c3", "fine card"));
        let bad = "see http://example.com for more";
        let r = if card { p.apply_event(&ev_card("Mac", "c3", bad)) } else { p.apply_event(&ev("line", "Mac", "c3", Some(bad))) };
        assert!(r.as_deref().is_some_and(|s| s.starts_with("selfportrait:")), "{r:?}");
        assert_eq!(p.aborted_seg.as_deref(), Some("c3"), "the poller reads this to write blocked.jsonl");
        assert!(p.term_lines.is_empty() && p.rows.is_empty() && !p.coop_mode, "everything of the take is dropped");
        // later lines of the same take are ignored
        assert_eq!(p.apply_event(&ev_card("Mac", "c3", "later")), None);
        assert!(p.term_lines.is_empty());
    }
}

#[test]
fn the_blocked_file_names_the_take_and_never_the_text() {
    let l = blocked_line("1764900000000-maru3-coop", "hard_ban:external_url");
    assert_eq!(l, "{\"seg\": \"1764900000000-maru3-coop\", \"reason\": \"hard_ban:external_url\"}\n");
    let l = blocked_line("a\"b\\c\nd", "x\"y");
    assert!(!l.contains('\\') && l.matches('"').count() == 8 && l.ends_with("}\n"), "{l}");
    let dir = std::env::temp_dir().join(format!("coop_blocked_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("selfportrait")).unwrap();
    append_blocked(&dir, "s1", "r1");
    append_blocked(&dir, "s2", "r2");
    let got = std::fs::read_to_string(dir.join("selfportrait").join("blocked.jsonl")).unwrap();
    assert_eq!(got.lines().count(), 2);
    assert!(got.contains("\"s2\""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_coop_caption_fits_its_card_and_a_full_card_row_fits_the_card() {
    // 193 px is the width of a slot caption (T-40); the kana label has to fit it.
    assert!(crate::nukumi_outfit::text_width("ふたりのものづくり") <= 193, "{}", crate::nukumi_outfit::text_width("ふたりのものづくり"));
    assert!(crate::nukumi_outfit::text_width("Mac & PC: build") <= 193);
    // CARD_COLS (40) of digits / capitals (the widest ASCII, ~9 px) still fits inside the one full-width text card (382 - 16 px).
    let inner = GALLERY_CARD_W * 2 + 8 - 16;
    let digits = "0123456789".repeat(4);
    assert!(crate::nukumi_outfit::text_width(&digits) <= inner, "{}", crate::nukumi_outfit::text_width(&digits));
    // Whatever arrives, a coop card row is clipped to the card by pixel width (never spills into the next column).
    let wide = "W".repeat(60);
    let c = clip_to_width(&wide, inner);
    assert!(crate::nukumi_outfit::text_width(&c) <= inner && !c.is_empty() && c.len() < 60, "{c}");
    assert_eq!(clip_to_width("short", inner), "short");
}

#[test]
fn the_coop_card_is_published_as_the_text_card_and_the_code_stays_in_the_left_column() {
    let evs = vec![
        ev_start_coop("PC", "c4"),
        ev("line", "PC", "c4", Some("# JAB: Mac, sloppy")),
        ev("line", "PC", "c4", Some("BURNT TOAST")),
        ev_card("PC", "c4", "# GOAL: a recipe for burnt toast"),
        ev_card("PC", "c4", "| BURNT TOAST"),
    ];
    let mut p = Panel::new();
    for e in &evs {
        p.apply_event(e);
    }
    let g = p.gallery_snap();
    assert!(g.text.is_some(), "centre card exists");
    assert!(g.mac.is_none() && g.pc.is_none());
    assert_eq!(p.term_lines.len(), 2);
    assert!(p.rows.iter().any(|(t, _)| t == "BURNT TOAST"));
}

#[test]
fn extended_font_has_kanji_and_long_headings_fit() {
    use crate::nukumi_outfit::{draw_ui_text_fit, text_width};
    for ch in "漫才灯台虹転跳壊猫魚…！？".chars() {
        assert!(text_width(&ch.to_string()) > 0, "no glyph for {ch}");
    }
    let (w, h) = (437, 40);
    let mut img = vec![0u8; (w * h * 3) as usize];
    let long = "虹色に光る回転ドーナツと跳ねる三つの球と夕焼けの空の大きな部屋と壊れた時計";
    let drawn = draw_ui_text_fit(&mut img, w, h, 10, 4, long, [255, 255, 255], w - 20);
    assert!(drawn <= w - 20, "heading drawn {drawn}px, max {}", w - 20);
    assert!(img.iter().any(|&b| b > 0));
}

#[test]
fn coop_head_event_changes_the_heading_and_hard_ban_shows_beeeep() {
    let mut p = Panel::new();
    p.apply_event("{\"t\": \"start\", \"who\": \"Mac\", \"seg\": \"c\", \"label_ja\": \"\\u304a\\u984c\\u3092\\u6c7a\\u3081\\u3068\\u308b\\u3068\\u3053\\u308d\", \"label_en\": \"x\", \"fmt\": \"coop\"}");
    assert_eq!(p.header_pair().0, "お題を決めとるところ");
    p.apply_event("{\"t\": \"head\", \"who\": \"Mac\", \"seg\": \"c\", \"label_ja\": \"\\u706f\\u53f0\"}");
    assert_eq!(p.header_pair().0, "灯台");
    // another seg is ignored
    p.apply_event("{\"t\": \"head\", \"who\": \"Mac\", \"seg\": \"zzz\", \"label_ja\": \"\\u732b\"}");
    assert_eq!(p.header_pair().0, "灯台");
}

/// Full on-air coop frame (heading, MC, spec labels) as PPM for a visual check
/// (`BJOB_PREVIEW_DIR=... BJOB_HEAD=... cargo test --lib -- --ignored dump_binary_job_preview`).
#[test]
#[ignore]
fn dump_binary_job_preview() {
    use crate::fuse::AirState;
    use crate::kuda::MouthSpan;
    use crate::stage::{SceneCue, StageWorld, FRAME_BYTES, HEIGHT, OTHER_LINE_BRAIN, WIDTH};
    let Ok(dir) = std::env::var("BJOB_PREVIEW_DIR") else { return };
    let name = std::env::var("BJOB_NAME").unwrap_or_else(|_| "frame".into());
    let head = std::env::var("BJOB_HEAD").unwrap_or_else(|_| "ふたりのものづくり".into());
    let work = std::env::temp_dir().join(format!("bjob_frame_{}", std::process::id()));
    std::fs::create_dir_all(work.join("selfportrait")).unwrap();
    let path = events_path(&work);
    std::fs::write(&path, "").unwrap();
    let t0 = std::time::Instant::now();
    poll(&work, t0);
    let esc = |s: &str| {
        s.chars().map(|c| if (c as u32) < 128 { c.to_string() } else { format!("\\u{:04x}", c as u32) }).collect::<String>()
    };
    let mut evs = vec![format!(
        "{{\"t\": \"start\", \"who\": \"Mac\", \"seg\": \"c1\", \"vb\": \"240 210\", \"subject\": \"a piece built together\", \"label_ja\": \"{}\", \"label_en\": \"Mac & PC: building\", \"fmt\": \"coop\"}}",
        esc(&head)
    )];
    for l in ["# GOAL: a red ball bouncing on a plane", "# DONE WHEN: it keeps bouncing", "# LINES >= 60  now 42/60", "cycle 3/12 PC: 2 missing"] {
        evs.push(format!("{{\"t\": \"line\", \"who\": \"Mac\", \"seg\": \"c1\", \"text\": \"{l}\", \"card\": true}}"));
    }
    for l in ["const scene = new THREE.Scene();", "const ball = new THREE.Mesh(geo, mat);", "scene.add(ball);", "function tick(t) { ball.position.y = Math.abs(Math.sin(t)); }"] {
        evs.push(ev("line", "Mac", "c1", Some(l)));
    }
    std::fs::write(&path, evs.join("\n") + "\n").unwrap();
    let r = poll(&work, t0 + std::time::Duration::from_secs(1));
    assert!(r.nice_boat.is_none(), "{r:?}");
    crate::stage::cb_manzai_note("robo", "PC", crate::stage::CB_PC_MODEL, crate::stage::CB_PC_SPEC, std::time::Instant::now());
    crate::stage::cb_manzai_note("maru3", "Mac", crate::stage::CB_MAC_MODEL, crate::stage::CB_MAC_SPEC, std::time::Instant::now());
    if std::env::var("BJOB_TOK").is_ok() {
        crate::stage::char_tok_s_note("maru3", "Mac", 38.4);
        crate::stage::char_tok_s_note("robo", "PC", 16.2);
    }
    let mut world = StageWorld::new();
    world.enable_rust_nukumi();
    world.set_layout_on_for_test(true);
    let spans = vec![MouthSpan { start_ms: 0, end_ms: 60_000, shape: "a", depth: 1.0 }];
    let mut buf = vec![0u8; FRAME_BYTES];
    // BJOB_PRE=<speaker> settles the camera on that speaker first (ぬくみ = Mac, ロボアンカ = PC); BJOB_MC=0 leaves the MC down.
    let pre = std::env::var("BJOB_PRE").unwrap_or_default();
    let mc_up = std::env::var("BJOB_MC").map(|v| v != "0").unwrap_or(true);
    let mut f = 1u64;
    if !pre.is_empty() {
        while f < 160 {
            world.set_lip(Some((std::sync::Arc::new(spans.clone()), (f * 33) as u32)));
            world.step_and_render(&mut buf, AirState::Live, f, &pre, 0.6, &SceneCue::default(), None, OTHER_LINE_BRAIN);
            f += 1;
        }
    }
    let end = f + 60;
    while f < end {
        world.set_lip(Some((std::sync::Arc::new(spans.clone()), (f * 33) as u32)));
        let who = if mc_up { crate::roles::MC_NAME } else if pre.is_empty() { "" } else { pre.as_str() };
        world.step_and_render(&mut buf, AirState::Live, f, who, 0.6, &SceneCue::default(), None, OTHER_LINE_BRAIN);
        f += 1;
    }
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    out.extend_from_slice(&buf);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/{name}.ppm"), out).unwrap();
    let _ = std::fs::remove_dir_all(&work);
}
