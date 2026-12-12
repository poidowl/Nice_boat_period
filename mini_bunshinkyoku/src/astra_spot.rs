//! One short ident on the station's live work tree. No changes to the voice bank.
use super::{AirState, InputSource, UtteranceMeta};
use std::{collections::VecDeque, fs::OpenOptions, path::Path};

pub const TAG: &str = "astra_rings_01";
const LINES: [&str; 2] = [
    "いつもの声です。こちら文心局。聞こえてる？｜いつものこえです。こちらぶんしんきょく。きこえてる？",
    "新しい声です。こちら文心局。聞こえてる？｜あたらしいこえです。こちらぶんしんきょく。きこえてる？",
];

pub fn station_work(work: &Path) -> bool {
    let station = std::env::var_os("MINI_LIVE_WORK_DIR").map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join("nukumi_mac_sozai/mini_live_work")));
    station.and_then(|p| p.canonicalize().ok()).is_some_and(|p| work.canonicalize().ok().as_ref() == Some(&p))
}

pub fn queue_once(
    work: &Path,
    pending: &mut VecDeque<(String, String, InputSource, &'static str, UtteranceMeta)>,
) {
    // Claim before queueing. Never replay an interrupted promo after STOP or a restart.
    if work.join("astra.off").exists() || OpenOptions::new().write(true).create_new(true)
        .open(work.join("astra_rings_01.claimed")).is_err() {
        return;
    }
    for (i, text) in LINES.iter().enumerate() {
        let mut m = UtteranceMeta::empty(TAG, "文心局の声くらべ");
        m.script_id = TAG.to_owned();
        m.line_no = i as u8 + 1;
        pending.push_back(("ぬくみ".into(), text.to_string(), InputSource::Skit, TAG, m));
    }
    eprintln!("[astra] queued one voice comparison");
}

pub fn enabled(tag: &str, line: u8, state: AirState) -> bool {
    tag == TAG && line == 2 && state == AirState::Live
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gate_and_factcheck_utterance, GateOutcome, MeasurementBank, VoiceBank, synth_utterance_timed};

    #[test]
    fn one_spot_normal_gate_then_restore() {
        let dir = std::env::temp_dir().join(format!("astra-{}-{:?}",std::process::id(),std::time::SystemTime::now()));
        std::fs::create_dir(&dir).unwrap();
        let mut q = VecDeque::new();
        queue_once(&dir, &mut q);
        queue_once(&dir, &mut q);
        assert_eq!(q.len(), 2);
        assert!(!enabled("shelf",2,AirState::Live));
        assert!(!enabled(TAG,2,AirState::Beep));
        let bank = VoiceBank::from_json_str(include_str!("../work/voices.json.example"));
        for (speaker,text,src,tag,m) in q {
            let check = gate_and_factcheck_utterance(&speaker,&text,src,tag,&MeasurementBank::new());
            let GateOutcome::Speak {state,spoken_kana,beep_readings,..} = check.outcome else {panic!("spot blocked")};
            assert_eq!(state,AirState::Live);
            let mut opts = bank.options_for(&speaker);
            opts.astra_rings = enabled(tag,m.line_no,state);
            assert_eq!(opts.astra_rings,m.line_no==2);
            let out = synth_utterance_timed(&spoken_kana,&opts,&beep_readings).unwrap();
            assert_eq!(out.sr,24000);
            assert!(!out.mouth.is_empty() && out.beep_ranges.is_empty());
            assert!(out.pcm.len()>24000 && out.pcm.len()<240000);
            assert!(out.pcm.iter().any(|x| x.unsigned_abs()>1000));
            assert!(!bank.options_for(&speaker).astra_rings);
        }
        std::fs::remove_file(dir.join("astra_rings_01.claimed")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
