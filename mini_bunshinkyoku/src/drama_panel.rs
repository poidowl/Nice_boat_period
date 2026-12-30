//! The mixer never reads disk or shows arbitrary model text.
use crate::stage::{draw_ascii, fill_rect};
use std::{
    path::PathBuf,
    sync::{Mutex, Once},
    time::Duration,
};

static PANEL: Mutex<Option<Vec<String>>> = Mutex::new(None);
pub(crate) fn start(dir: PathBuf) {
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("drama-monitor".into())
            .spawn(move || loop {
                let p = dir.join("genesis_drama.panel");
                let rows = std::fs::read_to_string(p).ok().and_then(|s| parse(&s));
                if let Ok(mut slot) = PANEL.lock() {
                    *slot = rows;
                }
                std::thread::sleep(Duration::from_millis(500));
            });
    });
}
fn parse(s: &str) -> Option<Vec<String>> {
    let rows: Vec<String> = s.lines().map(str::to_owned).collect();
    if rows.len() != 9
        || rows[0].split_whitespace().count() != 4
        || !rows[0].split_whitespace().all(|v| v.parse::<u32>().is_ok())
        || rows[1..].iter().any(|r| {
            r.len() > 26
                || r.is_empty()
                || !r.split_whitespace().all(|v| {
                    matches!(
                        v,
                        "-" | "MARU3"
                            | "ROBO"
                            | "COLOR"
                            | "MOTION"
                            | "SHAPE"
                            | "PICK"
                            | "UP"
                            | "ECHO"
                            | "TURN"
                            | "CUE"
                            | "CONTROL"
                            | "WAITING"
                            | "MATCH"
                            | "OTHER"
                    )
                })
        })
    {
        return None;
    }
    Some(rows)
}

pub(crate) fn draw(
    buf: &mut [u8],
    who: &str,
    shape: &str,
    beat: Option<crate::rust_nukumi::Chord>,
) {
    let guard = PANEL.try_lock().ok();
    let mut rows = guard
        .as_ref()
        .and_then(|v| v.as_ref())
        .into_iter()
        .flatten()
        .map(String::as_str);
    let mut counts = rows.next().unwrap_or("0 0 0 0").split_whitespace();
    let mut next = || rows.next().unwrap_or("-");
    let first = next();
    let (mac, pc) = if first == "ROBO" {
        let b = next();
        (next(), b)
    } else {
        (next(), next())
    };
    let (target, action, arm, mc, result) = (next(), next(), next(), next(), next());
    let mint = [101, 235, 202];
    let gold = [255, 195, 100];
    let pale = [230, 238, 254];
    let dim = [152, 174, 209];
    fill_rect(buf, 0, 0, 437, 720, [10, 18, 34], 255);
    draw_ascii(buf, 24, 27, 3, "GENESIS   DRAMA", pale);
    let actor = match crate::roles::role_of(who) {
        crate::roles::Role::Mc => "MC",
        crate::roles::Role::Maru3 => "MAC",
        crate::roles::Role::Robo => "PC",
        _ => "-",
    };
    let face = beat
        .map(|b| format!("{b:?}").to_ascii_uppercase())
        .unwrap_or_else(|| "-".into());
    for (y, label, value) in [
        (84, "ON AIR", actor),
        (119, "MOUTH", shape),
        (154, "FACE CUE", &face),
    ] {
        draw_ascii(buf, 25, y, 2, label, dim);
        draw_ascii(
            buf,
            164,
            y,
            2,
            &value
                .to_ascii_uppercase()
                .chars()
                .take(20)
                .collect::<String>(),
            mint,
        );
    }
    for y in [192, 486] {
        fill_rect(buf, 24, y, 384, 2, [50, 72, 100], 255);
    }
    draw_ascii(
        buf,
        24,
        218,
        2,
        if result == "-" {
            "WAITING FOR A SCENE"
        } else if result == "WAITING" {
            "OPEN SCENE"
        } else {
            "LAST SCENE"
        },
        gold,
    );
    for (i, (label, value)) in [
        ("MAC", mac),
        ("PC", pc),
        ("EDIT", target),
        ("MC PLAN", if arm == "CONTROL" { "DEFAULT" } else { action }),
        ("MC SAID", mc),
        ("TRIAL", arm),
        ("REPLY", result),
    ]
    .iter()
    .enumerate()
    {
        let y = 257 + 32 * i as i32;
        draw_ascii(buf, 24, y, 2, label, dim);
        draw_ascii(buf, 142, y, 2, value, if i == 6 { mint } else { pale });
    }
    draw_ascii(buf, 24, 513, 2, "TOPIC MATCHES / REPLIES", pale);
    for (i, label) in ["WITH CUE", "CONTROL"].iter().enumerate() {
        let n = counts.next().unwrap_or("0").parse::<u32>().unwrap_or(0);
        let d = counts.next().unwrap_or("0").parse::<u32>().unwrap_or(0);
        let y = 556 + 54 * i as i32;
        draw_ascii(buf, 24, y, 2, label, dim);
        draw_ascii(buf, 150, y, 2, &format!("{n} / {d}"), pale);
        fill_rect(buf, 24, y + 23, 384, 6, [39, 58, 85], 255);
        if d > 0 {
            fill_rect(
                buf,
                24,
                y + 23,
                (384 * u64::from(n.min(d)) / u64::from(d)) as i32,
                6,
                if i == 0 { mint } else { gold },
                255,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_stays_left() {
        let s = "2 3 1 3\nROBO\nCOLOR MOTION SHAPE\nCOLOR\nMOTION\nPICK UP\nCUE\nMOTION\nMATCH";
        assert!(parse(&s.replace("COLOR", "SECRET")).is_none());
        *PANEL.lock().unwrap() = Some(parse(s).unwrap());
        let mut f = vec![0; 1280 * 720 * 3];
        draw(&mut f, "司会", "a", Some(crate::rust_nukumi::Chord::Joy));
        assert!(f
            .chunks_exact(1280 * 3)
            .all(|r| r[437 * 3..].iter().all(|x| *x == 0)));
        assert!(f.contains(&235));
    }
}
