//! Public TTS lab notebook. Rasterize on the control thread, never in the mixer.
//! Newest first, one JSON record per page. DEV = work in progress, TEST =
//! measured result, CODE = excerpt verified against the running build.
use super::{check_english, draw_text, fill, json_str, PollResult, Verdict, PANEL_W};
use crate::nukumi_outfit::draw_ui_text_fit;
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::SystemTime,
};

const H: i32 = 310;
const W: i32 = PANEL_W;
const PAGE_FRAMES: u64 = 9 * crate::stage::FPS as u64;
const AKINA: &str = include_str!("kuda/akina.cjs");
const GENESIS: &str = include_str!("kuda/genesis.rs");
const NEMOTAN: &str = include_str!("kuda/nemotan.rs");
const TALK: &str = include_str!("kuda/talk.rs");
const SOLO: &str = include_str!("kuda/solo.rs");
const DEFAULT: &str = include_str!("../work/tts_live.jsonl");
const MINT: [u8; 3] = [89, 233, 188];
const MUTED: [u8; 3] = [156, 180, 211];
type Sig = Option<(u64, SystemTime)>;
static WATCH: Mutex<Option<(Sig, Sig, bool)>> = Mutex::new(None);
static PAGES: Mutex<Option<Arc<Vec<Vec<u8>>>>> = Mutex::new(None);

fn signature(p: &Path) -> Sig {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

pub(super) fn poll(work: &Path, res: &mut PollResult) {
    let path = work.join("tts_live.jsonl");
    let rev = work.join("tts_rev");
    let sig = (
        signature(&path),
        signature(&rev),
        work.join("tts_live.off").exists(),
    );
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if *watch == Some(sig) {
        return;
    }
    let mut pages = Vec::new();
    if !sig.2 {
        let raw = match sig.0 {
            None => DEFAULT.to_owned(),
            Some((len, _)) if len <= 16384 => match std::fs::read_to_string(&path) {
                Ok(s) => s,
                Err(_) => return,
            },
            _ => String::new(),
        };
        let id = if sig.1.is_some_and(|(n, _)| n <= 16) {
            std::fs::read_to_string(&rev).unwrap_or_default()
        } else {
            String::new()
        };
        pages = render(&raw, id.trim(), res);
    }
    *PAGES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(pages));
    *watch = Some(sig);
}

fn render(raw: &str, rev: &str, res: &mut PollResult) -> Vec<Vec<u8>> {
    let mut pages = Vec::new();
    for line in raw.lines().take(8) {
        let get = |key| json_str(line, key).unwrap_or_default();
        let kind = get("kind");
        let fields = ["title", "detail", "en", "code", "result"].map(get);
        let [title, detail, en, code, result] = &fields;
        if !matches!(kind.as_str(), "CODE" | "DEV" | "TEST")
            || fields.iter().any(|s| {
                s.trim().is_empty() || s.chars().count() > 60 || s.chars().any(char::is_control)
            })
            || !code.is_ascii()
            || code.len() > 42
            || !en.is_ascii()
            || en.len() > 42
        {
            continue;
        }
        match check_english(&fields.join(" ")) {
            Verdict::Block { reason } => {
                res.nice_boat.get_or_insert(format!("tts_live:{reason}"));
                continue;
            }
            Verdict::Beep { .. } => continue,
            Verdict::Allow => {}
        }
        let (file, source) = match get("file").as_str() {
            "akina" => ("akina", AKINA),
            "Genesis" | "genesis" => ("genesis", GENESIS),
            "nemotan" => ("nemotan", NEMOTAN),
            "solo" => ("solo", SOLO),
            "" | "talk" => ("talk", TALK),
            _ => continue,
        };
        let loc = source.lines().position(|l| l.trim() == code).map(|i| i + 1);
        if kind == "CODE" && loc.is_none() {
            continue;
        }
        let mut img = vec![0; (W * H * 3) as usize];
        fill(&mut img, 0, 0, W, H, [8, 10, 18]);
        fill(&mut img, 12, 12, 413, 290, [14, 24, 41]);
        fill(&mut img, 12, 12, 413, 3, MINT);
        draw_text(&mut img, 24, 26, "ASTRA  /  TTS LAB", MINT);
        let tag = match kind.as_str() {
            "TEST" => "TEST RUN",
            "DEV" => "IN DEV",
            _ => "IN BUILD",
        };
        draw_text(
            &mut img,
            410 - tag.len() as i32 * 9,
            26,
            tag,
            [255, 203, 111],
        );
        let jp = |img: &mut [u8], y, t: &str, c| {
            draw_ui_text_fit(img, W, H, 24, y, t, c, 389);
        };
        jp(&mut img, 56, title, [247, 250, 255]);
        jp(&mut img, 88, detail, [210, 224, 246]);
        draw_text(&mut img, 24, 120, en, MUTED);
        fill(&mut img, 22, 150, 393, 62, [6, 14, 26]);
        let label = loc
            .map(|n| match file {
                "akina" => format!("JS   kuda/akina.cjs   L{n}"),
                _ => format!("RUST   kuda/{file}.rs   L{n}"),
            })
            .unwrap_or_else(|| "RUST   /   EXPERIMENT".into());
        draw_text(&mut img, 29, 156, &label, [112, 174, 231]);
        draw_text(&mut img, 29, 182, code, [196, 233, 255]);
        jp(&mut img, 225, result, MINT);
        if (7..=12).contains(&rev.len()) && rev.bytes().all(|b| b.is_ascii_hexdigit()) {
            draw_text(&mut img, 24, 264, &format!("TTS GIT  {rev}"), MUTED);
        }
        pages.push(img);
    }
    let n = pages.len();
    for (i, img) in pages.iter_mut().enumerate() {
        draw_text(img, 343, 264, &format!("{:02} / {:02}", i + 1, n), MUTED);
    }
    pages
}

pub(super) fn draw(buf: &mut [u8], frame: u64) {
    let Some(pages) = PAGES.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    if pages.is_empty() {
        return;
    }
    // Share the top panel with LIVE LLM I/O. Advance only on TTS slots.
    let slot = frame / PAGE_FRAMES;
    let page = if super::LIVE_IO_TRACE.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        if slot % 2 == 1 {
            return;
        }
        slot / 2
    } else {
        slot
    };
    let img = &pages[(page % pages.len() as u64) as usize];
    let width = W as usize * 3;
    for (dst, src) in buf
        .chunks_exact_mut(crate::stage::WIDTH * 3)
        .zip(img.chunks_exact(width))
    {
        dst[..width].copy_from_slice(src);
    }
    let progress = (frame % PAGE_FRAMES + 1) * 413 / PAGE_FRAMES;
    let start = (299 * crate::stage::WIDTH + 12) * 3;
    for y in 0..3 {
        let p = start + y * crate::stage::WIDTH * 3;
        if let Some(row) = buf.get_mut(p..p + 3 * progress as usize) {
            for px in row.chunks_exact_mut(3) {
                px.copy_from_slice(&MINT);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_pages_and_changelog_fit() {
        let mut res = PollResult::default();
        let pages = render(DEFAULT, "98fe455", &mut res);
        assert_eq!(res.nice_boat, None);
        assert_eq!(
            pages.len(),
            DEFAULT.lines().filter(|l| !l.is_empty()).count()
        );
        let entries: Vec<_> = ["LOGIC", "VISUAL", "SHADER"]
            .iter()
            .map(|layer| super::super::ChangelogEntry {
                ts: "12:30".into(),
                layer: layer.to_string(),
                lines: 12,
                delta: String::new(),
                text_ja: String::new(),
                text: "Preview of the latest code changes".into(),
            })
            .collect();
        let img = super::super::rasterize_changelog(&entries, None);
        let top = (W * H * 3) as usize;
        assert!(img[..top].chunks_exact(3).all(|v| v == super::super::SIDE));
        if let Ok(dir) = std::env::var("TTS_CAPTURE") {
            for (i, page) in pages.iter().enumerate() {
                let mut rgb = img.clone();
                rgb[..top].copy_from_slice(page);
                std::fs::write(format!("{dir}/{i}.rgb"), rgb).unwrap();
            }
        }
    }
    #[test]
    fn no_stale_code_or_malformed_notes() {
        let mut res = PollResult::default();
        assert!(render("{}", "", &mut res).is_empty());
        let line = r#"{"kind":"CODE","title":"試作","detail":"確認","en":"Test","code":"not_in_this_build();","result":"比較"}"#;
        assert!(render(&line, "", &mut res).is_empty());
        assert_eq!(render(&line.replace("CODE", "DEV"), "", &mut res).len(), 1);
    }
}
