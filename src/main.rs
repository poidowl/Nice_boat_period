use std::env;
use std::io::{self, Read};
use std::process::ExitCode;

use nice_boat_period::preferences::InputKind;
use nice_boat_period::switcher::{AirEvent, BroadcastState, BroadcastSwitcher, SwitcherConfig};

fn parse_kind(s: &str) -> InputKind {
    match s.to_ascii_lowercase().as_str() {
        "comment" | "viewer_comment" => InputKind::ViewerComment,
        "name" | "viewer_name" => InputKind::ViewerName,
        _ => InputKind::Skit,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut kind = InputKind::Skit;
    let mut speaker = "ロボ".to_string();
    let mut text_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--kind" if i + 1 < args.len() => {
                kind = parse_kind(&args[i + 1]);
                i += 2;
            }
            "--speaker" if i + 1 < args.len() => {
                speaker = args[i + 1].clone();
                i += 2;
            }
            "--text" if i + 1 < args.len() => {
                text_arg = Some(args[i + 1].clone());
                i += 2;
            }
            "-h" | "--help" => {
                println!("nice_boat_period [--kind skit|comment|name] [--speaker NAME] [--text TEXT | stdin]");
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }

    let text = match text_arg {
        Some(t) => t,
        None => {
            let mut buf = String::new();
            let _ = io::stdin().read_to_string(&mut buf);
            buf
        }
    };

    let mut switcher = BroadcastSwitcher::new(SwitcherConfig::default());
    let out = switcher.process(&AirEvent { speaker, text, kind });
    println!("{}", out.to_json());
    if out.state == BroadcastState::NiceBoat {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    }
}
