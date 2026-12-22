// Exercised in a fresh process with only the generated station fixture.
use super::*;
use mini_bunshinkyoku::kuda::synth::solo;

const ROUTE: &str = "Genesis / Kokoro / FS01";
const MIXED: &str = "きって、きょーーと。";

#[test]
#[ignore = "scripts/check_kokoro.py supplies an isolated HOME and artificial fixture"]
fn station_fixture() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let work = home.join("work");
    assert!(work.join("kokoro.fixture").is_file());
    let mode = std::env::var("KOKORO_TEST_CASE").unwrap();
    let read = |text| solo::live_mc(text, &[], &work).unwrap();
    let line = read(MIXED);
    if mode == "fallback" {
        assert_ne!(line.voice_route, ROUTE);
        assert!(!line.pcm.is_empty());
        assert_eq!(line.mora_starts_ms.len(), 7);
        return;
    }
    assert_eq!(mode, "enabled");
    assert_eq!(line.voice_route, ROUTE);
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

    let bank = VoiceBank::load_optional(Path::new("work/voices.json.example"));
    let host = synth_utterance(
        9,
        Path::new("scripts"),
        &work,
        &bank,
        AirState::Live,
        "司会",
        MIXED,
        MIXED,
        &[],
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
    )
    .unwrap();
    assert_eq!(host.voice_track.at(0), ROUTE);
    assert_eq!(host.voice_track.at(line.pcm.len() - 1), ROUTE);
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
        assert_eq!(voice.voice_route, ROUTE, "{text}");
        assert_eq!(voice.mora_starts_ms.len(), count);
        assert!(voice.mora_starts_ms.windows(2).all(|v| v[0] < v[1]));
    }
    assert_ne!(
        solo::summit_voice_checked(MIXED, &[]).unwrap().voice_route,
        ROUTE
    );
    let masked = solo::live_mc(MIXED, &["きって"], &work).unwrap();
    assert_ne!(masked.voice_route, ROUTE);
    assert_eq!(masked.beep_ranges.len(), 1);
    // A trailing syllable after a phone absent from the fixture must survive.
    let missing = read("あふぁい");
    assert_ne!(missing.voice_route, ROUTE);
    assert_eq!(missing.mora_starts_ms.len(), 3);
    assert!(!missing.pcm.is_empty());
}
