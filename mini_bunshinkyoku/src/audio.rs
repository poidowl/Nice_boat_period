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
