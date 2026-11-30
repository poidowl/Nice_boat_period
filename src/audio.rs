//! Zero-dependency 16-bit PCM WAV 1kHz beep generator and in-place range splicer.
//!
//! Designed to pair with VOICEVOX `/audio_query` mora timings so beep words can be
//! overwritten sample-accurately without spawning external ffmpeg/sox processes.

use std::f64::consts::PI;

/// Generate a mono 16-bit PCM WAV buffer containing a clean sine tone (default 1000 Hz).
pub fn generate_beep_wav(sample_rate: u32, duration_ms: u32, freq_hz: f64, amplitude: f64) -> Vec<u8> {
    let num_samples = ((sample_rate as u64) * (duration_ms as u64) / 1000) as usize;
    let data_bytes = (num_samples * 2) as u32;
    let amp = amplitude.clamp(0.0, 0.95) * (i16::MAX as f64);

    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes());  // PCM format
    out.extend_from_slice(&1u16.to_le_bytes());  // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes());  // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for i in 0..num_samples {
        let t = (i as f64) / (sample_rate as f64);
        let sample = (amp * (2.0 * PI * freq_hz * t).sin()).round() as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Locate `fmt ` and `data` chunk offsets in a RIFF WAVE buffer (handles LIST/JUNK/fact chunks).
fn find_wav_chunks(wav: &[u8]) -> Result<(usize, usize, usize), &'static str> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("invalid_wav_header");
    }
    let mut pos = 12usize;
    let mut fmt_off = None;
    let mut data_off_len = None;
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(size).min(wav.len());
        if id == b"fmt " && payload_end - payload_start >= 16 {
            fmt_off = Some(payload_start);
        } else if id == b"data" {
            data_off_len = Some((payload_start, payload_end - payload_start));
        }
        // Chunks are word-aligned (padded to even byte boundary)
        let advance = size + (size & 1);
        pos = match payload_start.checked_add(advance) {
            Some(next) if next > pos => next,
            _ => break,
        };
    }
    match (fmt_off, data_off_len) {
        (Some(f), Some((d_off, d_len))) => Ok((f, d_off, d_len)),
        _ => Err("missing_fmt_or_data_chunk"),
    }
}

/// Compute playback duration in milliseconds from a RIFF WAVE buffer's `fmt ` byte rate and `data` size.
pub fn wav_duration_ms(wav: &[u8]) -> Option<u64> {
    let (fmt_off, _data_off, data_len) = find_wav_chunks(wav).ok()?;
    let byte_rate = u32::from_le_bytes([
        wav[fmt_off + 8],
        wav[fmt_off + 9],
        wav[fmt_off + 10],
        wav[fmt_off + 11],
    ]);
    if byte_rate == 0 {
        return None;
    }
    Some((data_len as u64).saturating_mul(1000) / (byte_rate as u64))
}

/// Overwrite `[start_ms, end_ms)` in a mono 16-bit PCM WAV with a 1kHz beep + 3ms anti-click fade.
pub fn splice_beep_into_wav(
    wav: &mut [u8],
    start_ms: u32,
    end_ms: u32,
    freq_hz: f64,
    amplitude: f64,
) -> Result<usize, &'static str> {
    let (fmt_off, data_off, data_len) = find_wav_chunks(wav)?;
    let channels = u16::from_le_bytes([wav[fmt_off + 2], wav[fmt_off + 3]]);
    let sample_rate = u32::from_le_bytes([
        wav[fmt_off + 4],
        wav[fmt_off + 5],
        wav[fmt_off + 6],
        wav[fmt_off + 7],
    ]);
    let bits_per_sample = u16::from_le_bytes([wav[fmt_off + 14], wav[fmt_off + 15]]);
    if channels != 1 || bits_per_sample != 16 || sample_rate == 0 {
        return Err("unsupported_pcm_format");
    }
    if end_ms <= start_ms {
        return Ok(0);
    }

    let pcm = &mut wav[data_off..data_off + data_len];
    let total_samples = pcm.len() / 2;
    let start_idx = (((sample_rate as u64) * (start_ms as u64) / 1000) as usize).min(total_samples);
    let end_idx = (((sample_rate as u64) * (end_ms as u64) / 1000) as usize).min(total_samples);
    let len = end_idx.saturating_sub(start_idx);
    if len == 0 {
        return Ok(0);
    }

    let amp = amplitude.clamp(0.0, 0.95) * (i16::MAX as f64);
    let fade_samples = (((sample_rate as u64) * 3 / 1000) as usize).min(len / 2);

    for rel in 0..len {
        let i = start_idx + rel;
        let t = (rel as f64) / (sample_rate as f64);
        let env = if fade_samples > 0 && rel < fade_samples {
            (rel as f64) / (fade_samples as f64)
        } else if fade_samples > 0 && rel + fade_samples >= len {
            ((len - 1 - rel) as f64) / (fade_samples as f64)
        } else {
            1.0
        };
        let sample = (amp * env * (2.0 * PI * freq_hz * t).sin()).round() as i16;
        let bytes = sample.to_le_bytes();
        pcm[i * 2] = bytes[0];
        pcm[i * 2 + 1] = bytes[1];
    }
    Ok(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_wav_and_splices_beep_range_with_fade() {
        let mut wav = generate_beep_wav(24_000, 500, 1000.0, 0.0);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 12_000 * 2);

        let replaced = splice_beep_into_wav(&mut wav, 100, 250, 1000.0, 0.4).unwrap();
        assert_eq!(replaced, 3_600);

        let before_peak = wav[44..44 + 2400 * 2].iter().copied().max().unwrap();
        assert_eq!(before_peak, 0);
        // First and last samples of the spliced region are faded to 0 (no click)
        let first_s = i16::from_le_bytes([wav[44 + 2400 * 2], wav[44 + 2400 * 2 + 1]]);
        let last_s = i16::from_le_bytes([wav[44 + 5999 * 2], wav[44 + 5999 * 2 + 1]]);
        assert_eq!(first_s, 0);
        assert_eq!(last_s, 0);
        let inside_nonzero = wav[44 + 2500 * 2..44 + 5900 * 2].iter().any(|&b| b != 0);
        assert!(inside_nonzero);
    }

    #[test]
    fn handles_extra_junk_chunk_before_data() {
        let base = generate_beep_wav(24_000, 200, 1000.0, 0.0);
        let mut wav = Vec::new();
        wav.extend_from_slice(&base[0..36]); // RIFF + WAVE + fmt
        wav.extend_from_slice(b"JUNK");
        wav.extend_from_slice(&8u32.to_le_bytes());
        wav.extend_from_slice(&[0u8; 8]);
        wav.extend_from_slice(&base[36..]); // data chunk
        let new_riff_len = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&new_riff_len.to_le_bytes());

        let replaced = splice_beep_into_wav(&mut wav, 50, 150, 1000.0, 0.4).unwrap();
        assert_eq!(replaced, 2_400);
        assert_eq!(wav_duration_ms(&wav), Some(200));
    }
}
