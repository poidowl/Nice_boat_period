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
        let size = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(wav.len());
        if id == b"fmt " && end - start >= 16 {
            let ch = u16::from_le_bytes([wav[start + 2], wav[start + 3]]);
            let rate = u32::from_le_bytes([wav[start + 4], wav[start + 5], wav[start + 6], wav[start + 7]]);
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
pub const GONG_MS: u32 = 2500;

/// Length of the original (pre-gong-jaan) layer; it is zero-padded to `GONG_MS`.
const GONG_OLD_MS: u32 = 1_800;

#[inline]
fn xorshift32(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

#[inline]
fn rand_f32(state: &mut u32) -> f32 {
    (xorshift32(state) as f32) / (u32::MAX as f32)
}

fn normalize_unit_peak(out: &mut [f32]) {
    let peak = out.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
    if peak > 1e-6 {
        let scale = 1.0 / peak;
        for s in out {
            *s *= scale;
        }
    }
}

/// Original 1.8s gong (temple-bell-like partials). Peak-normalized to 1.0; not padded.
fn gong_old_layer(sample_rate: u32) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let n = (sample_rate as u64 * GONG_OLD_MS as u64 / 1000) as usize;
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
    normalize_unit_peak(&mut out);
    out
}

/// Carbon's 2.5s bloom gong. Peak-normalized to 1.0.
fn gong_new_layer(sample_rate: u32) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let num_samples = ((sample_rate as u64 * GONG_MS as u64) / 1000) as usize;
    if num_samples == 0 {
        return Vec::new();
    }

    let mut rng: u32 = 0xC046_2026; // 固定seed（毎回完全に同一波形）
    let sr = sample_rate as f32;
    let tau = core::f32::consts::TAU;

    // 1. 低域〜中低域の円盤基本モード（打った瞬間の「ドン・ボワァン」）
    let f0 = 108.0_f32;
    let body_ratios: [(f32, f32, f32); 6] = [
        // (周波数比, 振幅重み, 減衰時定数[秒])
        (1.000, 1.00, 1.45),
        (1.378, 0.65, 1.25),
        (1.734, 0.48, 1.05),
        (2.291, 0.35, 0.90),
        (2.837, 0.25, 0.78),
        (3.512, 0.18, 0.65),
    ];
    let mut body_phases = [0.0_f32; 6];

    // 2. 高域の密な非調和モード群（0.3〜0.8秒で膨らむ「シャ～」のブルーム層）
    const SHIMMER_MODES: usize = 48;
    let mut shimmer_freqs = [0.0_f32; SHIMMER_MODES];
    let mut shimmer_amps = [0.0_f32; SHIMMER_MODES];
    let mut shimmer_rises = [0.0_f32; SHIMMER_MODES];
    let mut shimmer_decays = [0.0_f32; SHIMMER_MODES];
    let mut shimmer_phases = [0.0_f32; SHIMMER_MODES];

    for m in 0..SHIMMER_MODES {
        // 1.0kHz 〜 6.0kHz に対数っぽく密に分布させる
        let frac = (m as f32 + rand_f32(&mut rng) * 0.85) / (SHIMMER_MODES as f32);
        let freq = 1000.0 * (6.0_f32).powf(frac);
        shimmer_freqs[m] = freq;

        // 2.5kHz〜4kHz あたりが一番きらびやかに響くよう重み付け
        let band_shape = 1.0 / (1.0 + ((freq - 2800.0) / 1800.0).powi(2));
        shimmer_amps[m] = (0.4 + 0.6 * rand_f32(&mut rng)) * band_shape;

        // 高域ほど少し遅れて膨らみ（0.22〜0.48sの時定数 → 0.35〜0.75s付近でピーク）、ゆっくり消える
        shimmer_rises[m] = 0.22 + 0.26 * frac;
        shimmer_decays[m] = 1.15 - 0.45 * frac;
        shimmer_phases[m] = rand_f32(&mut rng) * tau;
    }

    let mut out = vec![0.0_f32; num_samples];

    for (i, sample) in out.iter_mut().enumerate() {
        let t = (i as f32) / sr;

        // 打撃直後のわずかなピッチ沈み込み（大振幅時の膜張力シフト）+ うねり
        let pitch_bend = 1.0 + 0.035 * (-t / 0.055).exp() + 0.004 * (tau * 5.2 * t).sin();

        // --- 低域コアの合成 ---
        let attack = 1.0 - (-t / 0.003).exp(); // 3msソフトアタック（クリック防止）
        let mut body_val = 0.0_f32;
        for (k, &(ratio, weight, decay)) in body_ratios.iter().enumerate() {
            let freq = f0 * ratio * pitch_bend;
            body_phases[k] = (body_phases[k] + tau * freq / sr) % tau;
            let env = attack * (-t / decay).exp();
            body_val += weight * env * body_phases[k].sin();
        }

        // 打撃瞬間のマレット接触ノイズ（「ゴンッ」のアタック感、最初の十数msだけ）
        let strike_noise = (rand_f32(&mut rng) * 2.0 - 1.0) * (-t / 0.012).exp() * 0.35;

        // --- 高域ブルーム（シャ～）の合成 ---
        // 低域の揺れが薄板を歪ませて高域をFM変調する（金属のザラッとした煌めき）
        let fm_mod = 1.0 + 0.012 * body_val;
        let mut shimmer_val = 0.0_f32;
        for m in 0..SHIMMER_MODES {
            let freq = shimmer_freqs[m] * fm_mod;
            if freq >= sr * 0.47 {
                continue; // エイリアシング防止
            }
            shimmer_phases[m] = (shimmer_phases[m] + tau * freq / sr) % tau;

            // (1 - exp(-t/rise))^2 * exp(-t/decay) で 0.3〜0.8秒かけて膨らむ包絡線
            let rise_term = 1.0 - (-t / shimmer_rises[m]).exp();
            let env = (rise_term * rise_term) * (-t / shimmer_decays[m]).exp();
            shimmer_val += shimmer_amps[m] * env * shimmer_phases[m].sin();
        }

        // 終端 150ms のスムーズなフェードアウト（ブツ切り防止）
        let total_sec = (GONG_MS as f32) / 1000.0;
        let tail_fade = ((total_sec - t) / 0.15).clamp(0.0, 1.0);

        *sample = (body_val * 0.85 + strike_noise + shimmer_val * 0.32) * tail_fade;
    }

    normalize_unit_peak(&mut out);
    out
}

/// Layered gong (P's idea): the original 1.8s synthesis and Carbon's 2.5s bloom,
/// each peak-normalized, summed start-aligned (old layer zero-padded to `GONG_MS`),
/// then peak-normalized to `amplitude` (0..0.95 of full scale). Deterministic
/// (fixed-seed xorshift, no RNG state).
pub fn gong_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let amplitude = amplitude.clamp(0.0, 0.95) as f32;
    let num_samples = ((sample_rate as u64 * GONG_MS as u64) / 1000) as usize;
    if num_samples == 0 || amplitude <= 0.0 {
        return vec![0.0; num_samples];
    }

    let old = gong_old_layer(sample_rate);
    let new = gong_new_layer(sample_rate);
    let mut out = vec![0.0_f32; num_samples];
    for (i, s) in out.iter_mut().enumerate() {
        if i < old.len() {
            *s += old[i];
        }
        if i < new.len() {
            *s += new[i];
        }
    }

    let peak = out.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
    if peak > 1e-6 {
        let scale = amplitude / peak;
        for s in &mut out {
            *s *= scale;
        }
    }
    out
}

/// Mix the gong additively into `samples` starting at `start_ms`, extending the clip with silence
/// first if the ring would run past its end (by at most `max_tail_ms`). The gong level is lowered
/// just enough that voice + gong never exceeds the clip ceiling, so nothing clips. Returns the
/// number of samples the gong touched.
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
    // Largest gong gain k (<= 1) with |voice + k*gong| <= CEIL wherever the voice itself is below it.
    let mut k = 1.0f32;
    for (j, &g) in gong.iter().enumerate().take(end - s_idx) {
        let v = samples[s_idx + j] as f32;
        let gv = g * full;
        if gv == 0.0 || v.abs() >= CEIL {
            continue;
        }
        if (v + gv).abs() > CEIL && v.signum() == gv.signum() {
            k = k.min((CEIL - v.abs()) / gv.abs());
        }
    }
    let k = k.max(0.0);
    for (j, &g) in gong.iter().enumerate().take(end - s_idx) {
        let i = s_idx + j;
        let m = samples[i] as f32 + k * g * full;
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
        let Ok(path) = std::env::var("GONG_PREVIEW_WAV") else { return };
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
        let rms = |a: &[f32]| (a.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / a.len() as f64).sqrt();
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
        assert_eq!(pcm.len(), 24_000 + 24_000); // 0.5 s + 2.5 s ring, capped at +1.0 s tail
        assert!(pcm[12_000..14_400].iter().zip(&before[12_000..14_400]).any(|(a, b)| a != b));
        // loud voice near full scale: the gong is turned down so the sum stays under the ceiling
        let mut loud: Vec<i16> = (0..24_000).map(|i| if i % 2 == 0 { 30_000 } else { -30_000 }).collect();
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
    fn splices_beep_and_computes_mouth_opening() {
        let mut pcm = vec![0i16; 24_000];
        let n = splice_beep_samples(&mut pcm, 24_000, 100, 300, 1000.0, 0.4);
        assert_eq!(n, 4_800);
        assert_eq!(pcm[2_400], 0); // faded start
        assert!(chunk_mouth_open(&pcm[0..800]) == 0.0);
        assert!(chunk_mouth_open(&pcm[3_200..4_000]) > 0.5);
    }
}
