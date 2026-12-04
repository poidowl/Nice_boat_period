//! 24 kHz 16-bit mono PCM WAV loader, 1 kHz beep splicer (3 ms anti-click fade),
//! and per-frame RMS mouth-opening analyzer for avatar lip-sync.

use std::f64::consts::PI;

pub const SAMPLE_RATE: u32 = 24_000;

/// Encode `i16` mono PCM samples into a 44-byte header RIFF WAVE byte buffer.
pub fn encode_wav_mono16(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() as u32).saturating_mul(2);
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(2);
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Parse a mono 16-bit PCM RIFF WAVE byte buffer into `i16` samples.
pub fn decode_wav_mono16(wav: &[u8]) -> Result<(u32, Vec<i16>), &'static str> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("invalid_wav_header");
    }
    let mut pos = 12usize;
    let mut sr: Option<u32> = None;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size =
            u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(wav.len());
        if id == b"fmt " && end - start >= 16 {
            let ch = u16::from_le_bytes([wav[start + 2], wav[start + 3]]);
            let rate = u32::from_le_bytes([
                wav[start + 4],
                wav[start + 5],
                wav[start + 6],
                wav[start + 7],
            ]);
            let bits = u16::from_le_bytes([wav[start + 14], wav[start + 15]]);
            if ch != 1 || bits != 16 || rate == 0 {
                return Err("expected_mono_16bit_pcm");
            }
            sr = Some(rate);
        } else if id == b"data" {
            data_slice = Some(&wav[start..end]);
        }
        let adv = size + (size & 1);
        pos = match start.checked_add(adv) {
            Some(next) if next > pos => next,
            _ => break,
        };
    }

    match (sr, data_slice) {
        (Some(rate), Some(bytes)) => {
            let mut out = Vec::with_capacity(bytes.len() / 2);
            for pair in bytes.chunks_exact(2) {
                out.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            Ok((rate, out))
        }
        _ => Err("missing_wav_chunks"),
    }
}

/// Overwrite `[start_ms, end_ms)` in-place with a 1000 Hz sine tone and 3 ms linear boundary fades.
pub fn splice_beep_samples(
    samples: &mut [i16],
    sample_rate: u32,
    start_ms: u32,
    end_ms: u32,
    freq_hz: f64,
    amplitude: f64,
) -> usize {
    if end_ms <= start_ms || samples.is_empty() || sample_rate == 0 {
        return 0;
    }
    let s_idx = (((sample_rate as u64) * (start_ms as u64) / 1000) as usize).min(samples.len());
    let e_idx = (((sample_rate as u64) * (end_ms as u64) / 1000) as usize).min(samples.len());
    let len = e_idx.saturating_sub(s_idx);
    if len == 0 {
        return 0;
    }
    let amp = amplitude.clamp(0.0, 0.95) * (i16::MAX as f64);
    let fade = (((sample_rate as u64) * 3 / 1000) as usize).min(len / 2);
    for rel in 0..len {
        let env = if fade > 0 && rel < fade {
            (rel as f64) / (fade as f64)
        } else if fade > 0 && rel + fade >= len {
            ((len - 1 - rel) as f64) / (fade as f64)
        } else {
            1.0
        };
        let t = (rel as f64) / (sample_rate as f64);
        samples[s_idx + rel] = (amp * env * (2.0 * PI * freq_hz * t).sin()).round() as i16;
    }
    len
}

/// Length of the synthesized gong (銅鑼) ring, in ms.
pub const GONG_MS: u32 = 1_800;

/// A synthesized gong (銅鑼, the comedy "ジャーン"): inharmonic partials with per-partial decay,
/// a slight downward pitch sag, slow beating from detuned pairs and a short noise strike.
/// Peak-normalized to `amplitude` (0..0.95 of full scale). Deterministic (no RNG state).
pub fn gong_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let n = (sample_rate as u64 * GONG_MS as u64 / 1000) as usize;
    let sr = sample_rate as f64;
    // (frequency ratio, level, decay time constant s)
    const PARTIALS: &[(f64, f64, f64)] = &[
        (1.00, 1.00, 0.95),
        (1.52, 0.70, 0.75),
        (2.00, 0.45, 0.60),
        (2.41, 0.55, 0.50),
        (2.94, 0.40, 0.40),
        (3.56, 0.32, 0.32),
        (4.21, 0.26, 0.25),
        (5.43, 0.20, 0.18),
        (6.79, 0.14, 0.12),
        (8.12, 0.10, 0.09),
    ];
    let f0 = 196.0;
    let mut out = vec![0f32; n];
    let mut seed: u32 = 0x2545_F491;
    let mut lp = 0f64;
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / sr;
        let attack = (t / 0.004).min(1.0);
        // pitch sags ~2% over the first 0.4 s (struck metal relaxing)
        let sag = 1.0 - 0.02 * (1.0 - (-t / 0.4).exp());
        let mut v = 0.0;
        for (k, &(ratio, level, tau)) in PARTIALS.iter().enumerate() {
            let f = f0 * ratio * sag;
            let beat = 1.0 + 0.35 * (2.0 * PI * (0.9 + 0.37 * k as f64) * t).cos();
            v += level * (-t / tau).exp() * beat * (2.0 * PI * f * t + k as f64 * 0.7).sin();
        }
        // noise strike, low-passed, ~25 ms
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let white = (seed as f64 / u32::MAX as f64) * 2.0 - 1.0;
        lp += 0.35 * (white - lp);
        v += 1.6 * lp * (-t / 0.025).exp();
        *o = (v * attack) as f32;
    }
    let peak = out.iter().fold(0f32, |m, &x| m.max(x.abs())).max(1e-6);
    let gain = (amplitude.clamp(0.0, 0.95) as f32) / peak;
    for o in &mut out {
        *o *= gain;
    }
    out
}

/// How long the voice-side duck takes to return after the gong no longer needs the room (ms).
/// Instant downward, smooth upward: this avoids chopping the voice on every glottal pulse
/// (which sounded wrong under a loud vowel), while still keeping the gong at full level.
pub const GONG_DUCK_RELEASE_MS: u32 = 80;

/// Mix the gong additively into `samples` starting at `start_ms`, extending the clip with silence
/// first if the ring would run past its end (by at most `max_tail_ms`). The gong stays at the
/// requested amplitude. Where voice + gong would exceed the clip ceiling, the voice is ducked
/// with a one-pole release (`GONG_DUCK_RELEASE_MS`) so the reduction holds across a vowel
/// instead of switching on and off each sample. Returns the number of samples the gong touched.
pub fn mix_gong_samples(
    samples: &mut Vec<i16>,
    sample_rate: u32,
    start_ms: u32,
    amplitude: f64,
    max_tail_ms: u32,
) -> usize {
    let gong = gong_samples(sample_rate, amplitude);
    if gong.is_empty() {
        return 0;
    }
    let s_idx = (sample_rate as u64 * start_ms as u64 / 1000) as usize;
    if s_idx > samples.len() {
        return 0;
    }
    let want_end = s_idx + gong.len();
    let max_end = samples.len() + (sample_rate as u64 * max_tail_ms as u64 / 1000) as usize;
    let end = want_end.min(max_end);
    if end > samples.len() {
        samples.resize(end, 0);
    }
    const CEIL: f32 = 32_000.0;
    let full = i16::MAX as f32;
    let rel = if sample_rate == 0 {
        1.0
    } else {
        let tau = (sample_rate as f32) * (GONG_DUCK_RELEASE_MS as f32) / 1000.0;
        1.0 - (-1.0 / tau.max(1.0)).exp()
    };
    let mut env = 1.0f32;
    for (j, &g) in gong.iter().enumerate().take(end - s_idx) {
        let i = s_idx + j;
        let gv = g * full;
        let v = samples[i] as f32;
        let need = if v.abs() < 1.0 {
            1.0
        } else if (v + gv).abs() <= CEIL {
            1.0
        } else {
            let room = (CEIL - gv.abs()).max(0.0);
            (room / v.abs()).clamp(0.0, 1.0)
        };
        if need < env {
            env = need;
        } else {
            env += (need - env) * rel;
        }
        let m = v * env + gv;
        samples[i] = m.round().clamp(-(i16::MAX as f32), i16::MAX as f32) as i16;
    }
    end - s_idx
}

/// Compute normalized mouth opening `0.0..=1.0` for a PCM audio chunk (`800` samples @ 24 kHz / 30 fps).
pub fn chunk_mouth_open(chunk: &[i16]) -> f32 {
    if chunk.is_empty() {
        return 0.0;
    }
    let mut sq_sum = 0.0f64;
    for &s in chunk {
        let v = (s as f64) / 32768.0;
        sq_sum += v * v;
    }
    let rms = (sq_sum / (chunk.len() as f64)).sqrt() as f32;
    if rms < 0.012 {
        0.0
    } else {
        ((rms - 0.012) * 7.5).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the gong as a WAV to `GONG_PREVIEW_WAV` (offline preview only).
    #[test]
    #[ignore]
    fn dump_gong_preview() {
        let Ok(path) = std::env::var("GONG_PREVIEW_WAV") else {
            return;
        };
        let mut pcm = vec![0i16; 4_800];
        mix_gong_samples(&mut pcm, SAMPLE_RATE, 100, 0.42, GONG_MS);
        std::fs::write(path, encode_wav_mono16(SAMPLE_RATE, &pcm)).unwrap();
    }

    #[test]
    fn gong_rings_and_decays_and_peaks_at_the_requested_level() {
        let g = gong_samples(24_000, 0.5);
        assert_eq!(g.len(), 24_000 * GONG_MS as usize / 1000);
        let peak = g.iter().fold(0f32, |m, &x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 1e-3, "peak {peak}");
        let rms = |a: &[f32]| {
            (a.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
        };
        let head = rms(&g[..4_800]);
        let tail = rms(&g[g.len() - 4_800..]);
        assert!(head > 0.05 && tail < head * 0.25, "head {head} tail {tail}");
        assert_eq!(g, gong_samples(24_000, 0.5)); // deterministic
    }

    #[test]
    fn gong_mix_is_additive_extends_the_tail_and_never_clips() {
        // quiet voice: gong is added on top, voice before the gong untouched
        let mut pcm: Vec<i16> = (0..24_000).map(|i| ((i % 50) as i16 - 25) * 40).collect();
        let before = pcm.clone();
        let n = mix_gong_samples(&mut pcm, 24_000, 500, 0.45, 1_000);
        assert!(n > 0);
        assert_eq!(&pcm[..12_000], &before[..12_000]);
        assert_eq!(pcm.len(), 24_000 + 24_000); // 0.5 s + 1.8 s ring, capped at +1.0 s tail
        assert!(pcm[12_000..14_400]
            .iter()
            .zip(&before[12_000..14_400])
            .any(|(a, b)| a != b));
        // loud voice near full scale: the sum stays under the ceiling; the gong is still mixed in
        let mut loud: Vec<i16> = (0..24_000)
            .map(|i| if i % 2 == 0 { 30_000 } else { -30_000 })
            .collect();
        mix_gong_samples(&mut loud, 24_000, 0, 0.9, 0);
        assert_eq!(loud.len(), 24_000);
        assert!(loud.iter().all(|&s| s.unsigned_abs() <= 32_000));
        assert!(loud.iter().any(|&s| s != 30_000 && s != -30_000));
        // start past the end does nothing
        let mut short = vec![0i16; 100];
        assert_eq!(mix_gong_samples(&mut short, 24_000, 10_000, 0.5, 500), 0);
        assert_eq!(short.len(), 100);
    }

    #[test]
    fn gong_stays_audible_on_the_tail_even_when_the_voice_is_loud() {
        // Kuda peak-normalizes speech to ~0.85 of full scale. A global gong gain k
        // computed from one such peak (the old mixer) would also silence the tail.
        let sr = 24_000u32;
        let voice_n = sr as usize; // 1 s
        let mut pcm: Vec<i16> = (0..voice_n)
            .map(|i| if i % 2 == 0 { 27_852 } else { -27_852 })
            .collect();
        // Start the gong 100 ms before the voice ends so the strike overlaps speech
        // and the peak still falls in the silent tail (not 1 s into a decayed ring).
        let n = mix_gong_samples(&mut pcm, sr, 900, 0.42, 1_200);
        assert!(n > 0);
        assert!(pcm.len() > voice_n);
        assert!(pcm.iter().all(|&s| s.unsigned_abs() <= 32_000));
        // 100 ms into the ring the peak has decayed from 0.42 FS, but it must stay
        // clearly louder than the ~2.5k a global-k mixer would leave (k ≈ 0.30 from
        // a 0.85 FS vowel, applied to the whole tail).
        let tail_peak = pcm[voice_n..]
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(
            tail_peak > 7_000,
            "gong tail peak {tail_peak} too quiet (global-k would be ~2.5k)"
        );
    }

    #[test]
    fn loud_vowel_is_ducked_smoothly_not_chopped_on_each_cycle() {
        // A 180 Hz vowel at kuda's ~0.85 FS peak: per-sample clamping would pin hundreds
        // of samples to the ceiling and inject harsh AM at the glottal rate. The smoothed
        // duck should hold a nearly steady voice gain, leave the gong audible, and stay
        // under the ceiling without sitting on the rail.
        let sr = 24_000u32;
        let n = sr as usize * 2;
        let mut pcm: Vec<i16> = (0..n)
            .map(|i| {
                let t = i as f64 / sr as f64;
                (27_852.0 * (2.0 * std::f64::consts::PI * 180.0 * t).sin()).round() as i16
            })
            .collect();
        mix_gong_samples(&mut pcm, sr, 200, 0.42, 0);
        assert!(pcm.iter().all(|&s| s.unsigned_abs() <= 32_000));
        let rail = pcm.iter().filter(|s| s.unsigned_abs() >= 32_000).count();
        assert!(rail < 40, "too many samples pinned to the ceiling: {rail}");
        let gong_add_peak = {
            // Residual vs the original sine, around the strike (200–280 ms)
            let orig: Vec<i16> = (0..n)
                .map(|i| {
                    let t = i as f64 / sr as f64;
                    (27_852.0 * (2.0 * std::f64::consts::PI * 180.0 * t).sin()).round() as i16
                })
                .collect();
            let a = (sr as usize) * 200 / 1000;
            let b = (sr as usize) * 280 / 1000;
            pcm[a..b]
                .iter()
                .zip(&orig[a..b])
                .map(|(m, v)| (*m as i32 - *v as i32).unsigned_abs())
                .max()
                .unwrap_or(0)
        };
        // Full-level gong peak is ~13762; a held duck should keep most of that.
        assert!(gong_add_peak > 10_000, "gong add peak {gong_add_peak}");
    }

    #[test]
    fn splices_beep_and_computes_mouth_opening() {
        let mut pcm = vec![0i16; 24_000];
        let n = splice_beep_samples(&mut pcm, 24_000, 100, 300, 1000.0, 0.4);
        assert_eq!(n, 4_800);
        assert_eq!(pcm[2_400], 0); // faded start
        assert!(chunk_mouth_open(&pcm[0..800]) == 0.0);
        assert!(chunk_mouth_open(&pcm[3_200..4_000]) > 0.5);
    }
}
