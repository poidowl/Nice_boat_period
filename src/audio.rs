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

/// Overwrite `[start_ms, end_ms)` in a standard 44-byte-header mono 16-bit PCM WAV with a 1kHz beep.
pub fn splice_beep_into_wav(wav: &mut [u8], start_ms: u32, end_ms: u32, freq_hz: f64, amplitude: f64) -> Result<usize, &'static str> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("invalid_wav_header");
    }
    let channels = u16::from_le_bytes([wav[22], wav[23]]);
    let sample_rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    let bits_per_sample = u16::from_le_bytes([wav[34], wav[35]]);
    if channels != 1 || bits_per_sample != 16 || sample_rate == 0 {
        return Err("unsupported_pcm_format");
    }
    if end_ms <= start_ms {
        return Ok(0);
    }

    let pcm = &mut wav[44..];
    let total_samples = pcm.len() / 2;
    let start_idx = (((sample_rate as u64) * (start_ms as u64) / 1000) as usize).min(total_samples);
    let end_idx = (((sample_rate as u64) * (end_ms as u64) / 1000) as usize).min(total_samples);
    let amp = amplitude.clamp(0.0, 0.95) * (i16::MAX as f64);

    for i in start_idx..end_idx {
        let t = ((i - start_idx) as f64) / (sample_rate as f64);
        let sample = (amp * (2.0 * PI * freq_hz * t).sin()).round() as i16;
        let bytes = sample.to_le_bytes();
        pcm[i * 2] = bytes[0];
        pcm[i * 2 + 1] = bytes[1];
    }
    Ok(end_idx - start_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_wav_and_splices_beep_range() {
        // 500ms silent WAV at 24kHz (VOICEVOX standard)
        let mut wav = generate_beep_wav(24_000, 500, 1000.0, 0.0);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(wav.len(), 44 + 12_000 * 2);

        let replaced = splice_beep_into_wav(&mut wav, 100, 250, 1000.0, 0.4).unwrap();
        assert_eq!(replaced, 3_600);

        // Before 100ms remains silent, inside [100ms, 250ms) has non-zero beep energy
        let before_peak = wav[44..44 + 2400 * 2].iter().copied().max().unwrap();
        assert_eq!(before_peak, 0);
        let inside_nonzero = wav[44 + 2400 * 2..44 + 6000 * 2].iter().any(|&b| b != 0);
        assert!(inside_nonzero);
    }
}
