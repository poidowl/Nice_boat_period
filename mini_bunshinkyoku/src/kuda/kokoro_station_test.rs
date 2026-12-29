// Exercised in a fresh process with only the generated station fixture.
use super::*;
use mini_bunshinkyoku::kuda::synth::solo;

fn route() -> &'static str {
    if std::env::var("KOKORO_FORMAT").as_deref() == Ok("dm02") {
        "Genesis / AKINA / DM02"
    } else { "Genesis / Kokoro / FS01" }
}
const MIXED: &str = "きって、きょーーと。";

// The normal cargo gate needs no checkout of the external lab or private
// inputs. Run the real station in a clean process, never changing other tests'
// switches, credentials or HOME. An empty model configuration must not speak.
#[test]
fn selected_without_model_cannot_enqueue_a_different_voice() {
    use std::{env, fs, process};
    let home = env::temp_dir().join(format!("kokoro-gate-{}", process::id()));
    fs::create_dir(&home).unwrap();
    let work = home.join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("kokoro.fixture"), "").unwrap();
    let current = home.join(".local/share/nukumi-genesis/current");
    fs::create_dir_all(&current).unwrap();
    for name in ["credit.txt", "join.ready"] {
        fs::write(current.join(name), "fixture").unwrap();
    }
    let result = process::Command::new(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "kokoro_station_test::station_fixture",
        ])
        .env_clear()
        .env("HOME", &home)
        .env("NUKUMI_KOKORO", "1")
        .env("KOKORO_TEST_SCOPE", "mc")
        .env("KOKORO_TEST_CASE", "kokoro_config")
        .output();
    fs::remove_dir_all(&home).unwrap();
    let result = result.unwrap();
    let report = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && report.contains("1 passed"),
        "{report}"
    );
}

#[test]
#[ignore = "scripts/check_kokoro.py supplies an isolated HOME and artificial fixture"]
fn station_fixture() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let work = home.join("work");
    assert!(work.join("kokoro.fixture").is_file());
    let mode = std::env::var("KOKORO_TEST_CASE").unwrap();
    let bank = VoiceBank::load_optional(Path::new("work/voices.json.example"));
    let scope = std::env::var("KOKORO_TEST_SCOPE").unwrap();
    let masked = scope == "mask";
    let text = if std::env::var_os("KOKORO_TEST_MISSING").is_some() {
        // The artificial Kokoro inventory lacks /s/. Use a reading that
        // the explicitly selected legacy renderer can still pronounce.
        "きって、あそい。"
    } else if scope == "alternate" {
        // The legacy renderer merges consecutive long marks. Exercise its
        // successful route with a line it can actually pronounce.
        "きって、きょと。"
    } else {
        MIXED
    };
    let host = synth_utterance(
        9,
        Path::new("scripts"),
        &work,
        &bank,
        if masked {
            AirState::Beep
        } else {
            AirState::Live
        },
        if scope == "other" { "Mac" } else { "司会" },
        text,
        text,
        if masked { &["きって"] } else { &[] },
        "",
        SceneCue::default(),
        "",
        None,
        None,
        "",
        "",
        false,
        true,
        None,
        None,
    );
    // This Result is the enqueue/dropped boundary, not just an inner codec check.
    if mode.starts_with("kokoro_") {
        let err = host
            .err()
            .expect("selected Kokoro failed but the station returned audio");
        assert_eq!(err, format!("summit_mc_rejected: {mode}"));
        return;
    }
    let host = host.unwrap();
    if mode == "existing" {
        assert_ne!(host.voice_track.body, route());
        assert!(!host.samples.is_empty());
        if masked {
            assert_eq!(host.voice_track.windows.len(), 1);
            let (a, b) = host.voice_track.windows[0];
            assert_eq!(
                &host.samples[a..b],
                mini_bunshinkyoku::kuda::synth::soft_pi()
            );
        }
        if scope == "other" {
            assert_eq!(host.voice_track.body, "Genesis / Mac / FS01");
        }
        if scope == "alternate" {
            assert_eq!(host.voice_track.body, "Neon / DM02");
        }
        return;
    }
    assert_eq!(host.voice_track.body, route());
    if mode == "selected" {
        assert!(!host.samples.is_empty());
        return;
    }
    assert_eq!(mode, "enabled");
    let read = |text| solo::live_mc(text, &[], &work).unwrap();
    let line = read(MIXED);
    assert_eq!(line.voice_route, route());
    assert_eq!(line.sr, 24000);
    assert_eq!(line.pcm.len(), 119 * 240);
    assert!(line.pcm.iter().any(|&v| v != 0));
    assert!(line.pcm[44 * 240..56 * 240].iter().all(|&v| v == 0));
    assert_eq!(line.mora_starts_ms, [80, 230, 280, 570, 720, 820, 920]);
    let spans = line
        .mouth
        .iter()
        .map(|m| (m.start_ms, m.end_ms, m.shape))
        .collect::<Vec<_>>();
    assert_eq!(
        spans,
        [
            (80, 130, "i"),
            (130, 230, "i"),
            (230, 280, "n"),
            (280, 330, "t"),
            (330, 430, "e"),
            (570, 620, "o"),
            (620, 720, "o"),
            (720, 820, "o"),
            (820, 920, "o"),
            (920, 970, "t"),
            (970, 1070, "o")
        ]
    );

    assert_eq!(host.voice_track.at(0), route());
    assert_eq!(host.voice_track.at(line.pcm.len() - 1), route());
    assert!(host.voice_track.join_loss.is_none());
    assert!(host.samples == line.pcm);
    assert_eq!(*host.mouth, line.mouth);

    for (text, count) in [
        ("きょー", 2),
        ("きょーー", 3),
        ("きょーーー", 4),
        ("あーー、きょーー", 6),
        ("みゅーー", 3),
        ("あっっけ", 4),
        ("あっ", 2),
        ("あっ、け", 3),
    ] {
        let voice = read(text);
        assert_eq!(voice.voice_route, route(), "{text}");
        assert_eq!(voice.mora_starts_ms.len(), count);
        assert!(voice.mora_starts_ms.windows(2).all(|v| v[0] < v[1]));
    }
    assert_ne!(
        solo::summit_voice_checked(MIXED, &[]).unwrap().voice_route,
        route()
    );
    let masked = solo::live_mc(MIXED, &["きって"], &work).unwrap();
    assert_ne!(masked.voice_route, route());
    assert_eq!(masked.beep_ranges.len(), 1);
    // The missing middle phone must not fall back or yield a partial utterance.
    let missing = solo::live_mc("あふぁい", &[], &work);
    assert_eq!(missing.err().as_deref(), Some("kokoro_render"));
}
