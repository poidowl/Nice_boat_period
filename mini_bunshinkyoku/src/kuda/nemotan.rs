//! Spoken broadcast mask. Discard the full Fuse interval before inserting
//! Soft Pi or the legacy cue. Never mix the censored PCM back into the transition.
use mini_bunshinkyoku::audio::SAMPLE_RATE;
use mini_bunshinkyoku::kuda::{synth_utterance_timed, KudaOptions, KudaPreset, TimedUtterance};

const MS: usize = SAMPLE_RATE as usize / 1000;

fn melody(base_hz: f64) -> Vec<f64> {
    let octave = 2.0 * base_hz;
    // ね・も・た・ん
    [0., 2., 0., -2.]
        .map(|st| octave * 2f64.powf(st / 12.))
        .to_vec()
}

fn fade(samples: &mut [i16], from_start: bool) {
    let n = samples.len().min(6 * MS);
    for i in 0..n {
        let j = if from_start { i } else { samples.len() - 1 - i };
        let w = (std::f64::consts::FRAC_PI_2 * i as f64 / n as f64)
            .sin()
            .powi(2);
        samples[j] = (samples[j] as f64 * w).round() as i16;
    }
}

fn mask_voice(opts: &KudaOptions) -> Result<KudaOptions, String> {
    let base = opts
        .flat_hz
        .or(opts.hz)
        .unwrap_or(opts.preset.defaults().hz);
    if !base.is_finite() || base <= 0. {
        return Err("invalid_mask_pitch".into());
    }
    // Kawaii is the internal name of Neon. Keep the resolved voice bank
    // and per-line overrides, including PC's extra aspiration. Flat pitch
    // would take precedence over the four notes in the score builder.
    if opts.preset == KudaPreset::Kawaii {
        let p = opts.preset.defaults();
        let mut voice = opts.clone();
        voice.flat_hz = None;
        voice.uta_hz = Some(melody(base));
        voice.rate = Some(0.90);
        voice.rd_base = Some((opts.rd_base.unwrap_or(p.rd_base) + 0.36).min(2.05));
        voice.oq_floor = Some(opts.oq_floor.unwrap_or(p.oq_floor).max(0.76));
        voice.talk_mc = false;
        voice.astra_rings = false;
        return Ok(voice);
    }
    Ok(KudaOptions {
        uta_hz: Some(melody(base)),
        uta_portamento_sec: 0.028,
        hz: Some(base),
        rate: Some(0.90),
        rd_base: Some(1.88),
        oq_floor: Some(0.78),
        chink_scale: Some(0.48),
        asp: Some(0.040),
        asp_mid: Some(0.110),
        smile: Some(0.62),
        ..KudaOptions::default()
    })
}

fn cue(opts: &KudaOptions) -> Result<TimedUtterance, String> {
    let voice = mask_voice(opts)?;
    let mut tag = synth_utterance_timed("ねもたん", &voice, &[])?;
    let end = tag.mouth.last().ok_or("missing_mask_mouth")?.end_ms;
    tag.pcm.truncate((end as usize + 46) * MS);
    tag.pcm.truncate(tag.pcm.len() / MS * MS);
    let peak = tag.pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    if tag.sr != SAMPLE_RATE
        || peak == 0
        || tag.mora_starts_ms.len() != 4
        || tag.pcm.len() < end as usize * MS
    {
        return Err("invalid_mask_recording".into());
    }
    let rms =
        (tag.pcm.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / tag.pcm.len() as f64).sqrt();
    let gain = (1800. / rms).min(12000. / peak as f64);
    for s in &mut tag.pcm {
        *s = (*s as f64 * gain).round() as i16;
    }
    fade(&mut tag.pcm, true);
    fade(&mut tag.pcm, false);
    Ok(tag)
}

fn soft_cue() -> TimedUtterance {
    use mini_bunshinkyoku::kuda::{synth::soft_pi, MouthSpan};
    TimedUtterance {
        voice_route: "Soft Pi / KOE1",
        sr: SAMPLE_RATE,
        pcm: soft_pi().to_vec(),
        beep_ranges: Vec::new(),
        mora_starts_ms: vec![0],
        mouth: vec![
            MouthSpan {
                start_ms: 0,
                end_ms: 85,
                shape: "n",
                depth: 1.,
            },
            MouthSpan {
                start_ms: 85,
                end_ms: 1100,
                shape: "i",
                depth: 1.,
            },
            MouthSpan {
                start_ms: 1100,
                end_ms: 1180,
                shape: "-",
                depth: 0.,
            },
        ],
    }
}

pub(super) fn replace(
    line: &mut TimedUtterance,
    opts: &KudaOptions,
    legacy: bool,
) -> Result<Vec<(usize, usize)>, String> {
    if line.sr != SAMPLE_RATE || line.beep_ranges.is_empty() {
        return Err("beep_splice_miss".into());
    }
    line.beep_ranges.sort_unstable();
    let mut spans: Vec<(u32, u32)> = Vec::new();
    for &(a, b) in &line.beep_ranges {
        if a >= b || b as usize * MS > line.pcm.len() {
            return Err("beep_splice_zero".into());
        }
        if let Some(last) = spans.last_mut() {
            if a <= last.1 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        spans.push((a, b));
    }
    let tag = if legacy { cue(opts)? } else { soft_cue() };
    let mut windows = Vec::new();
    let mut removed = 0;
    for &(a, b) in &spans {
        let start = a as usize * MS - removed + windows.len() * tag.pcm.len();
        windows.push((start, start + tag.pcm.len()));
        removed += (b - a) as usize * MS;
    }
    let dur = (tag.pcm.len() / MS) as u32;
    // Work backwards so earlier cuts still use original coordinates.
    for &(a, b) in spans.iter().rev() {
        let (lo, hi) = (a as usize * MS, b as usize * MS);
        fade(&mut line.pcm[..lo], false);
        fade(&mut line.pcm[hi..], true);
        line.pcm.splice(lo..hi, tag.pcm.iter().copied());
        let after = a + dur;
        let remap = |t: u32| {
            if t < a {
                t
            } else if t >= b {
                after + (t - b)
            } else {
                a + (((t - a) as u64 * dur as u64) / (b - a) as u64) as u32
            }
        };
        // Flash still indexes the original masked text. The mouth follows
        // the replacement audio, never the original phonemes.
        for t in &mut line.mora_starts_ms {
            *t = remap(*t);
        }
        line.mouth.retain_mut(|s| {
            if s.end_ms <= a {
                return true;
            }
            if s.start_ms >= b {
                s.start_ms = remap(s.start_ms);
                s.end_ms = remap(s.end_ms);
                return true;
            }
            if s.start_ms < a {
                s.end_ms = a;
                return true;
            }
            if s.end_ms > b {
                s.start_ms = after;
                s.end_ms = remap(s.end_ms);
                return true;
            }
            false
        });
        line.mouth.extend(tag.mouth.iter().cloned().map(|mut s| {
            s.start_ms += a;
            s.end_ms += a;
            s
        }));
    }
    line.mouth.sort_by_key(|s| s.start_ms);
    line.beep_ranges.clear();
    Ok(windows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mini_bunshinkyoku::audio::encode_wav_mono16;
    #[test]
    fn repeated_soft_pi_masks_track_the_final_pcm() {
        let opts = KudaOptions::default();
        let mut t = synth_utterance_timed("あかとあかです", &opts, &["あか"]).unwrap();
        for &(a, b) in &t.beep_ranges {
            t.pcm[a as usize * MS..b as usize * MS].fill(i16::MIN);
        }
        let windows = replace(&mut t, &opts, false).unwrap();
        assert_eq!(windows.len(), 2);
        assert!(!t.pcm.contains(&i16::MIN));
        assert!(t.mouth.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        assert!(t.mora_starts_ms.windows(2).all(|w| w[0] <= w[1]));
        for (a, b) in windows {
            assert_eq!(b - a, 1180 * MS);
            assert_eq!(&t.pcm[a..b], soft_cue().pcm.as_slice());
        }
        assert!(replace(&mut t, &opts, false).is_err());
    }

    #[test]
    fn neon_duo_keep_voice_and_transpose_after_overrides() {
        use mini_bunshinkyoku::kuda::{apply_voice_override, VoiceBank};
        let bank = VoiceBank::load_optional(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("work/voices.json.example")
                .as_path(),
        );
        for (speaker, base) in [("Mac", 296.), ("PC", 140.)] {
            let mut opts = bank.options_for(speaker);
            let v = mask_voice(&opts).unwrap();
            assert_eq!(v.preset, KudaPreset::Kawaii);
            assert_eq!(v.uta_hz, Some(melody(base)));
            assert_eq!(
                (v.asp, v.asp_mid, v.smile),
                (opts.asp, opts.asp_mid, opts.smile)
            );
            let tag = cue(&opts).unwrap();
            assert_eq!(tag.mora_starts_ms.len(), 4);
            assert!(tag.pcm.iter().all(|s| s.unsigned_abs() <= 12000));
            if let Ok(dir) = std::env::var("NEMO_PREVIEW") {
                let mut demo =
                    synth_utterance_timed("きょうの、おやつは、ぷりんです。", &opts, &["ぷりん"])
                        .unwrap();
                replace(&mut demo, &opts, true).unwrap();
                for (label, t) in [("solo", &tag), ("line", &demo)] {
                    std::fs::write(
                        format!("{dir}/{speaker}-{label}.wav"),
                        encode_wav_mono16(t.sr, &t.pcm),
                    )
                    .unwrap();
                }
                println!("{speaker} {:?}", tag.mouth);
            }
            opts.flat_hz = Some(base);
            apply_voice_override(&mut opts, 1.15, 1.05, 0.8);
            let raised = mask_voice(&opts).unwrap();
            assert_eq!(raised.flat_hz, None);
            assert_eq!(raised.uta_hz, Some(melody(base * 1.05)));
            assert_eq!(raised.asp_mid, opts.asp_mid);
        }
    }
    #[test]
    fn falsetto_intervals_and_splice() {
        let notes = melody(180.);
        assert_eq!(notes[0], 360.);
        assert!(notes[1] > notes[0] && notes[2] == notes[0] && notes[3] < notes[2]);
        let opts = KudaOptions {
            flat_hz: Some(180.),
            ..Default::default()
        };
        let tag = cue(&opts).unwrap();
        let mut t = synth_utterance_timed("きょうはあかとあかです", &opts, &["あか"]).unwrap();
        assert_eq!(t.beep_ranges.len(), 2);
        let ranges = t.beep_ranges.clone();
        let old_len = t.pcm.len();
        let mut removed = 0;
        for &(a, b) in &ranges {
            t.pcm[a as usize * MS..b as usize * MS].fill(i16::MIN);
            removed += (b - a) as usize * MS;
        }
        t.beep_ranges.push(ranges[0]);
        t.beep_ranges.reverse();
        replace(&mut t, &opts, true).unwrap();
        assert_eq!(t.pcm.len(), old_len - removed + 2 * tag.pcm.len());
        assert!(!t.pcm.contains(&i16::MIN));
        let a = ranges[0].0 as usize * MS;
        assert!(t.pcm[a..a + tag.pcm.len()] == tag.pcm);
        assert!(t.mouth.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        assert!(t.mora_starts_ms.windows(2).all(|w| w[0] <= w[1]));
        assert!(t.mouth.last().unwrap().end_ms as usize * MS < t.pcm.len());
        assert!(replace(&mut t, &opts, true).is_err());
        if let Ok(dir) = std::env::var("NEMO_PREVIEW") {
            for (name, base) in [("low", 136.), ("mid", 180.), ("high", 296.)] {
                let v = KudaOptions {
                    hz: Some(base),
                    ..Default::default()
                };
                let m = cue(&v).unwrap();
                println!("{name} {:?} {:?}", m.mora_starts_ms, m.mouth);
                std::fs::write(format!("{dir}/{name}.wav"), encode_wav_mono16(m.sr, &m.pcm))
                    .unwrap();
                let mut demo =
                    synth_utterance_timed("きょうの、おやつは、ぷりんです。", &v, &["ぷりん"])
                        .unwrap();
                replace(&mut demo, &v, true).unwrap();
                std::fs::write(
                    format!("{dir}/demo-{name}.wav"),
                    encode_wav_mono16(demo.sr, &demo.pcm),
                )
                .unwrap();
            }
        }
    }
}
