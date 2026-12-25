//! 24 kHz 16-bit mono PCM WAV loader, 1 kHz beep splicer (3 ms anti-click fade),
//! and per-frame RMS mouth-opening analyzer for avatar lip-sync.

use std::f64::consts::PI;
use std::sync::OnceLock;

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

/// Length of the recorded gong (銅鑼) ring, in ms. Matches the embedded 1.5 s hit.
pub const GONG_MS: u32 = 1_500;

const GONG_WAV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gong.wav"));

struct GongBank {
    src_sr: u32,
    pcm: Vec<f32>,
}

/// Decode the embedded recording once (no per-call file I/O).
fn gong_bank() -> &'static GongBank {
    static BANK: OnceLock<GongBank> = OnceLock::new();
    BANK.get_or_init(|| {
        let (src_sr, samples) =
            decode_wav_mono16(GONG_WAV).expect("embedded gong.wav must be mono 16-bit PCM");
        let pcm: Vec<f32> = samples.iter().map(|&s| s as f32 / 32767.0).collect();
        GongBank { src_sr, pcm }
    })
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

fn hann(t: i32, half: i32) -> f64 {
    let n = (2 * half + 1) as f64;
    let i = (t + half) as f64;
    0.5 - 0.5 * (2.0 * PI * i / (n - 1.0)).cos()
}

/// Windowed-sinc resampler, used once when the 48 kHz hit is played at another rate.
pub(crate) fn resample_sinc(src: &[f32], src_sr: u32, dst_sr: u32) -> Vec<f32> {
    if src.is_empty() || src_sr == 0 || dst_sr == 0 {
        return Vec::new();
    }
    if src_sr == dst_sr {
        return src.to_vec();
    }
    let ratio = src_sr as f64 / dst_sr as f64;
    let n_out = (src.len() as u64 * dst_sr as u64 / src_sr as u64) as usize;
    let fc = 0.45 * (dst_sr as f64 / src_sr as f64).min(1.0);
    const HALF: i32 = 12;
    let mut out = vec![0f32; n_out];
    for i in 0..n_out {
        let pos = i as f64 * ratio;
        let mid = pos.round() as i32;
        let mut acc = 0.0;
        let mut wsum = 0.0;
        for tap in -HALF..=HALF {
            let idx = mid + tap;
            if idx < 0 || idx >= src.len() as i32 {
                continue;
            }
            let x = pos - idx as f64;
            let w = sinc(2.0 * fc * x) * hann(tap, HALF);
            acc += src[idx as usize] as f64 * w;
            wsum += w;
        }
        out[i] = if wsum.abs() > 1e-12 {
            (acc / wsum) as f32
        } else {
            acc as f32
        };
    }
    out
}

/// Unit-peak gong at `sample_rate`, decoded and resampled once, then reused.
fn gong_unit_at(sample_rate: u32) -> Vec<f32> {
    static AT: OnceLock<(u32, Vec<f32>)> = OnceLock::new();
    fn prepare(sample_rate: u32) -> Vec<f32> {
        let bank = gong_bank();
        let mut out = if sample_rate == 0 {
            Vec::new()
        } else if sample_rate == bank.src_sr {
            bank.pcm.clone()
        } else {
            resample_sinc(&bank.pcm, bank.src_sr, sample_rate)
        };
        let peak = out.iter().fold(0f32, |m, &x| m.max(x.abs())).max(1e-6);
        for x in &mut out {
            *x /= peak;
        }
        out
    }
    if sample_rate == 0 {
        return Vec::new();
    }
    if let Some((sr, samples)) = AT.get() {
        if *sr == sample_rate {
            return samples.clone();
        }
        return prepare(sample_rate);
    }
    let out = prepare(sample_rate);
    let _ = AT.set((sample_rate, out.clone()));
    out
}

/// The recorded gong (銅鑼, P's hit from 2026-12-04), embedded in the binary and
/// peak-normalized to `amplitude` (0..0.95 of full scale). Decoded and resampled
/// once; later calls reuse the cached unit-peak buffer (no file I/O).
pub fn gong_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let mut out = gong_unit_at(sample_rate);
    let gain = amplitude.clamp(0.0, 0.95) as f32;
    for x in &mut out {
        *x *= gain;
    }
    out
}

/// How long the voice-side duck takes to return after the gong no longer needs the room (ms).
/// Instant downward, smooth upward: this avoids chopping the voice on every glottal pulse
/// (which sounded wrong under a loud vowel), while still keeping the gong at full level.
pub const GONG_DUCK_RELEASE_MS: u32 = 80;

/// Length of the synthesized Korean Samulnori strike (꽹과리 + 장구 / Kkwaenggwari + Janggu), in ms.
pub const KKWAENGGWARI_MS: u32 = 950;

/// Synthesize a deterministic Korean Samulnori Kkwaenggwari + Janggu hit ("꽹—덩!":
/// bright small-brass gong with rapid upward pitch-bend shimmer + resonant hourglass-drum thump),
/// peak-normalized to `amplitude` (0..0.95 of full scale).
pub fn kkwaenggwari_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let n = (sample_rate as u64 * KKWAENGGWARI_MS as u64 / 1000) as usize;
    if n == 0 {
        return Vec::new();
    }
    let sr_f = sample_rate as f32;
    let tau = std::f32::consts::TAU;
    let mut raw = vec![0.0f32; n];
    let mut rng: u32 = 0x4B4F_5449; // deterministic metallic strike transient seed
    // Inharmonic Korean brass hand-gong partials (Hz, relative weight, decay rate 1/s)
    let partials: [(f32, f32, f32); 6] = [
        (615.0, 0.52, 3.8),
        (968.0, 0.78, 4.4),
        (1392.0, 0.64, 5.2),
        (1915.0, 0.48, 6.4),
        (2560.0, 0.34, 8.0),
        (3340.0, 0.22, 10.5),
    ];
    let mut ph = [0.0f32; 6];
    let mut janggu_ph = 0.0f32;
    let mut peak = 0.0f32;
    for (i, slot) in raw.iter_mut().enumerate() {
        let t = i as f32 / sr_f;
        // Characteristic Kkwaenggwari upward metallic pitch bend right after hammer strike
        let bend = 1.0 + 0.036 * (1.0 - (-t * 46.0).exp()) * (-t * 4.5).exp();
        let shimmer = 1.0 + 0.16 * (tau * 16.5 * t).sin();
        let mut brass = 0.0f32;
        for (p_idx, &(f0, w, dec)) in partials.iter().enumerate() {
            ph[p_idx] = (ph[p_idx] + tau * f0 * bend / sr_f).rem_euclid(tau);
            brass += ph[p_idx].sin() * w * (-t * dec).exp();
        }
        brass *= shimmer;

        // Janggu hourglass-drum `덩` (Deong) low membrane drop (170 Hz -> 94 Hz) + bamboo-stick click
        let jf = 94.0 + 76.0 * (-t * 28.0).exp();
        janggu_ph = (janggu_ph + tau * jf / sr_f).rem_euclid(tau);
        let drum = janggu_ph.sin() * (-t * 9.5).exp() * 0.72;

        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((rng >> 16) as f32 / 32768.0) - 1.0;
        let stick_attack = (noise * 0.55 + (tau * 1480.0 * t).sin() * 0.45) * (-t * 95.0).exp() * 0.65;

        // Subtle second playful grace tap (`가락`) at 115 ms
        let grace = if t >= 0.115 {
            let tg = t - 0.115;
            (tau * 985.0 * tg).sin() * (-tg * 24.0).exp() * 0.28
        } else {
            0.0
        };

        // Smooth 2 ms attack ramp to avoid zero-sample click
        let atk = (t / 0.002).min(1.0);
        let v = (brass * 0.58 + drum + stick_attack + grace) * atk;
        *slot = v;
        if v.abs() > peak {
            peak = v.abs();
        }
    }
    let gain = if peak > 1e-6 {
        (amplitude.clamp(0.0, 0.95) as f32) / peak
    } else {
        0.0
    };
    for x in &mut raw {
        *x *= gain;
    }
    raw
}

fn mix_ducked_fx(
    samples: &mut Vec<i16>,
    sample_rate: u32,
    start_ms: u32,
    max_tail_ms: u32,
    fx: &[f32],
) -> usize {
    if fx.is_empty() {
        return 0;
    }
    let s_idx = (sample_rate as u64 * start_ms as u64 / 1000) as usize;
    if s_idx > samples.len() {
        return 0;
    }
    let want_end = s_idx + fx.len();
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
    for (j, &g) in fx.iter().enumerate().take(end - s_idx) {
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
    mix_ducked_fx(samples, sample_rate, start_ms, max_tail_ms, &gong)
}

/// Mix the Korean Samulnori Kkwaenggwari + Janggu strike additively into `samples` at `start_ms`
/// with the same smooth voice-ducking envelope as `mix_gong_samples`.
pub fn mix_kkwaenggwari_samples(
    samples: &mut Vec<i16>,
    sample_rate: u32,
    start_ms: u32,
    amplitude: f64,
    max_tail_ms: u32,
) -> usize {
    let fx = kkwaenggwari_samples(sample_rate, amplitude);
    mix_ducked_fx(samples, sample_rate, start_ms, max_tail_ms, &fx)
}

/// Length of the synthesized American Liberty Bell + Broadway Brass Fanfare cue, in ms.
pub const LIBERTY_BELL_MS: u32 = 1020;

/// Synthesize a deterministic American Liberty Bell bronze strike + upbeat major-triad brass
/// fanfare sting ("CLANG! TA-DAA!": C5 bronze bell partials + C-major trumpet triad punch at +85 ms),
/// peak-normalized to `amplitude` (0..0.95 of full scale).
pub fn liberty_bell_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let n = (sample_rate as u64 * LIBERTY_BELL_MS as u64 / 1000) as usize;
    if n == 0 {
        return Vec::new();
    }
    let sr_f = sample_rate as f32;
    let tau = std::f32::consts::TAU;
    let mut raw = vec![0.0f32; n];
    let mut rng: u32 = 0x1776_0704; // July 4, 1776 deterministic clapper transient seed
    // Bronze Liberty Bell inharmonic partials anchored on C5 (523.25 Hz: hum, prime, minor-tierce, fifth, nominal, superquint)
    let bell_partials: [(f32, f32, f32); 6] = [
        (261.63, 0.36, 2.4),
        (523.25, 0.82, 3.1),
        (622.25, 0.44, 4.2),
        (784.88, 0.38, 5.0),
        (1046.50, 0.54, 6.2),
        (1567.98, 0.28, 8.5),
    ];
    // Upbeat 2-step Broadway brass fanfare chord: G4 pickup (0..85 ms) -> bright C-major triad (C5-E5-G5-C6 from 85 ms)
    let brass_chord: [f32; 4] = [523.25, 659.25, 783.99, 1046.50];
    let mut bell_ph = [0.0f32; 6];
    let mut peak = 0.0f32;
    for (i, slot) in raw.iter_mut().enumerate() {
        let t = i as f32 / sr_f;
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((rng >> 16) as f32 / 32768.0) - 1.0;

        let clapper = noise * (-t * 95.0).exp() * 0.35;
        let beat = 1.0 + 0.08 * (tau * 5.5 * t).sin();
        let mut bell = 0.0f32;
        for (p_idx, &(hz, w, dec)) in bell_partials.iter().enumerate() {
            bell_ph[p_idx] = (bell_ph[p_idx] + tau * hz / sr_f).rem_euclid(tau);
            bell += bell_ph[p_idx].sin() * w * (-t * dec).exp();
        }
        let bell_att = (t * 280.0).min(1.0);

        // Brass fanfare ("Pa-PAAAN!"): crisp G4 grace note then bright C-major brass swell
        let mut brass = 0.0f32;
        if t < 0.085 {
            let env = (t * 180.0).min(1.0) * (-(t) * 8.0).exp();
            let f0 = 392.00f32;
            brass += ((tau * f0 * t).sin() * 0.60
                + (tau * f0 * 2.0 * t).sin() * 0.35
                + (tau * f0 * 3.0 * t).sin() * 0.20)
                * env
                * 0.42;
        } else {
            let dt = t - 0.085;
            let vib = 1.0 + 0.004 * (tau * 5.8 * dt).sin() * (dt * 4.0).min(1.0);
            let swell = (dt * 55.0).min(1.0) * (-dt * 3.6).exp();
            for (c_idx, &f0) in brass_chord.iter().enumerate() {
                let wt = if c_idx == 3 { 0.22 } else { 0.28 };
                let f = f0 * vib;
                brass += ((tau * f * dt).sin() * 0.56
                    + (tau * f * 2.0 * dt).sin() * 0.32
                    + (tau * f * 3.0 * dt).sin() * 0.18)
                    * wt
                    * swell;
            }
        }

        let tail_fade = ((LIBERTY_BELL_MS as f32 / 1000.0 - t) * 14.0).clamp(0.0, 1.0);
        let s = (bell * bell_att * beat * 0.58 + clapper + brass * 0.64) * tail_fade;
        *slot = s;
        peak = peak.max(s.abs());
    }
    let gain = (amplitude.clamp(0.0, 0.95) as f32) / peak.max(1e-6);
    for slot in &mut raw {
        *slot *= gain;
    }
    raw
}

/// Mix the American Liberty Bell + Brass Fanfare cue additively into `samples` at `start_ms`
/// with the same smooth voice-ducking envelope as `mix_gong_samples`.
pub fn mix_liberty_bell_samples(
    samples: &mut Vec<i16>,
    sample_rate: u32,
    start_ms: u32,
    amplitude: f64,
    max_tail_ms: u32,
) -> usize {
    let fx = liberty_bell_samples(sample_rate, amplitude);
    mix_ducked_fx(samples, sample_rate, start_ms, max_tail_ms, &fx)
}

/// Length of the synthesized Russian Zvon Bell + Balalaika minor-key flourish cue, in ms.
pub const BALALAIKA_MS: u32 = 1000;

/// Synthesize a deterministic Russian Zvon Cathedral Bell + A-harmonic-minor Balalaika 3-string
/// plucked run & tremolo ("ДЗЫНЬ! Тили-тили-бом!": deep A3/A4 bronze bell + brisk plucked spruce
/// Balalaika run `A4 -> C5 -> E5 -> G#5 -> A5` with final tremolo strum), peak-normalized to `amplitude`.
pub fn balalaika_samples(sample_rate: u32, amplitude: f64) -> Vec<f32> {
    if sample_rate == 0 {
        return Vec::new();
    }
    let n = (sample_rate as u64 * BALALAIKA_MS as u64 / 1000) as usize;
    if n == 0 {
        return Vec::new();
    }
    let sr_f = sample_rate as f32;
    let tau = std::f32::consts::TAU;
    let mut raw = vec![0.0f32; n];
    let mut rng: u32 = 0x041C_0418; // "МИ" (Мишка) deterministic pick transient seed

    // Deep Russian Zvon bronze bell partials anchored on A3 (220 Hz) & A4 (440 Hz) with minor-third C5 overtone
    let zvon_partials: [(f32, f32, f32); 5] = [
        (220.00, 0.50, 2.5),
        (440.00, 0.72, 3.3),
        (523.25, 0.46, 4.1),
        (659.25, 0.36, 5.2),
        (1318.51, 0.24, 7.6),
    ];
    // Brisk A-harmonic-minor Balalaika plucked flourish (onset_s, freq_hz, weight)
    // A4 (0ms) -> C5 (78ms) -> E5 (156ms) -> G#5 (234ms) -> A5 tremolo (312ms, 370ms, 428ms, 486ms)
    let plucks: [(f32, f32, f32); 8] = [
        (0.000, 440.00, 0.85),
        (0.078, 523.25, 0.88),
        (0.156, 659.25, 0.92),
        (0.234, 830.61, 0.95), // G#5 raised harmonic-minor leading tone!
        (0.312, 880.00, 1.00), // A5 resolution + tremolo strums
        (0.370, 880.00, 0.76),
        (0.428, 880.00, 0.64),
        (0.486, 880.00, 0.82),
    ];
    // Warm A-minor accompaniment double-stop on the final resolution at 312 ms (A3 + E4 + C5)
    let chord_hz: [f32; 3] = [220.00, 329.63, 523.25];

    let mut bell_ph = [0.0f32; 5];
    let mut peak = 0.0f32;
    for (i, slot) in raw.iter_mut().enumerate() {
        let t = i as f32 / sr_f;
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((rng >> 16) as f32 / 32768.0) - 1.0;

        let mut bell = 0.0f32;
        for (p_idx, &(hz, w, dec)) in zvon_partials.iter().enumerate() {
            bell_ph[p_idx] = (bell_ph[p_idx] + tau * hz / sr_f).rem_euclid(tau);
            bell += bell_ph[p_idx].sin() * w * (-t * dec).exp();
        }
        let bell_att = (t * 320.0).min(1.0);

        // Triangular spruce-body plucked Balalaika strings (bright odd/even harmonics with fast upper-partial damping)
        let mut strings = 0.0f32;
        for &(t0, f0, wt) in &plucks {
            if t >= t0 {
                let dt = t - t0;
                let pick = noise * (-dt * 140.0).exp() * 0.34;
                let h1 = (tau * f0 * dt).sin() * (-dt * 6.5).exp() * 0.60;
                let h2 = (tau * f0 * 2.002 * dt).sin() * (-dt * 9.5).exp() * 0.38;
                let h3 = (tau * f0 * 3.005 * dt).sin() * (-dt * 14.0).exp() * 0.24;
                let h4 = (tau * f0 * 4.010 * dt).sin() * (-dt * 20.0).exp() * 0.14;
                let p_att = (dt * 600.0).min(1.0);
                strings += (h1 + h2 + h3 + h4 + pick) * p_att * wt;
            }
        }
        if t >= 0.312 {
            let dt = t - 0.312;
            let c_att = (dt * 250.0).min(1.0) * (-dt * 4.4).exp();
            for &cf in &chord_hz {
                strings += ((tau * cf * dt).sin() * 0.55 + (tau * cf * 2.0 * dt).sin() * 0.28) * c_att * 0.32;
            }
        }

        let tail_fade = ((BALALAIKA_MS as f32 / 1000.0 - t) * 14.0).clamp(0.0, 1.0);
        let s = (bell * bell_att * 0.42 + strings * 0.62) * tail_fade;
        *slot = s;
        peak = peak.max(s.abs());
    }
    let gain = (amplitude.clamp(0.0, 0.95) as f32) / peak.max(1e-6);
    for slot in &mut raw {
        *slot *= gain;
    }
    raw
}

/// Mix the Russian Zvon Bell + Balalaika flourish additively into `samples` at `start_ms`
/// with the same smooth voice-ducking envelope as `mix_gong_samples`.
pub fn mix_balalaika_samples(
    samples: &mut Vec<i16>,
    sample_rate: u32,
    start_ms: u32,
    amplitude: f64,
    max_tail_ms: u32,
) -> usize {
    let fx = balalaika_samples(sample_rate, amplitude);
    mix_ducked_fx(samples, sample_rate, start_ms, max_tail_ms, &fx)
}

/// Compute normalized mouth opening `0.0..=1.0` for a PCM audio chunk (`800` samples @ 24 kHz / 30 fps).
pub fn chunk_mouth_open(chunk: &[i16]) -> f32 {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        // SAFETY: the Blood leaf borrows exactly these i16 samples for this call.
        // The pointer is aligned even for an empty slice, which is never read.
        unsafe { station_blood_mouth(chunk.as_ptr(), chunk.len()) }
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    mouth_reference(chunk)
}

// The generated Apple silicon leaf is linked directly into the station.
// No compiler, dynamic library or Blood runtime is needed at deployment.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
core::arch::global_asm!(include_str!("blood_mouth/mouth.s"), options(raw));

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
extern "C" {
    fn station_blood_mouth(ptr: *const i16, len: usize) -> f32;
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
#[test]
fn blood_mouth_matches_rust_bits() {
    let mut state = 12345u32;
    let mut pcm = [0i16; 800];
    for frame in 0..4096 {
        for s in &mut pcm {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *s = (((state >> 16) as i32 - 32768) / (1 + frame % 128)) as i16;
        }
        if frame < 100 { pcm.fill(if frame == 0 { 0 } else { 345 + frame as i16 }); }
        assert_eq!(chunk_mouth_open(&pcm).to_bits(), mouth_reference(&pcm).to_bits());
    }
    for len in [0, 1, 31, 32, 799] {
        assert_eq!(chunk_mouth_open(&pcm[..len]).to_bits(), mouth_reference(&pcm[..len]).to_bits());
    }
}

#[cfg(any(test, not(all(target_os = "macos", target_arch = "aarch64"))))]
fn mouth_reference(chunk: &[i16]) -> f32 {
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
    fn embedded_gong_is_the_recorded_hit_resampled_once_and_not_truncated() {
        let (sr, pcm) = decode_wav_mono16(GONG_WAV).expect("embedded wav");
        assert_eq!(sr, 48_000);
        assert_eq!(pcm.len(), 72_000); // 1.5 s at 48 kHz
        let g = gong_samples(24_000, 0.42);
        assert_eq!(g.len(), 24_000 * GONG_MS as usize / 1000);
        assert_eq!(g, gong_samples(24_000, 0.42));
        // A hit that starts at the end of a short clip still plays in full when the
        // tail cap is GONG_MS (the old 1.2 s cap would have cut the last 300 ms).
        let mut clip = vec![0i16; 240]; // 10 ms of voice, gong starts at the last sample
        let n = mix_gong_samples(&mut clip, 24_000, 10, 0.42, GONG_MS);
        assert_eq!(n, g.len());
        assert_eq!(clip.len(), 240 + g.len());
    }

    #[test]
    fn gong_mix_is_additive_extends_the_tail_and_never_clips() {
        // quiet voice: gong is added on top, voice before the gong untouched
        let mut pcm: Vec<i16> = (0..24_000).map(|i| ((i % 50) as i16 - 25) * 40).collect();
        let before = pcm.clone();
        let n = mix_gong_samples(&mut pcm, 24_000, 500, 0.45, 1_000);
        assert!(n > 0);
        assert_eq!(&pcm[..12_000], &before[..12_000]);
        assert_eq!(pcm.len(), 24_000 + 24_000); // 0.5 s + 1.5 s ring, fits in the +1.0 s tail cap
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

    #[test]
    fn kkwaenggwari_rings_deterministically_and_ducks_voice_without_clipping() {
        let k = kkwaenggwari_samples(24_000, 0.45);
        assert_eq!(k.len(), (24_000 * KKWAENGGWARI_MS / 1000) as usize);
        let peak = k.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!((peak - 0.45).abs() < 0.01, "peak {peak}");
        assert_eq!(k, kkwaenggwari_samples(24_000, 0.45));

        let mut loud = vec![28_000i16; 24_000];
        let touched = mix_kkwaenggwari_samples(&mut loud, 24_000, 100, 0.5, 500);
        assert!(touched > 20_000);
        assert!(loud.iter().all(|s| s.unsigned_abs() <= 32_000));
    }

    #[test]
    fn balalaika_rings_deterministically_and_ducks_voice_without_clipping() {
        let b = balalaika_samples(24_000, 0.45);
        assert_eq!(b.len(), (24_000 * BALALAIKA_MS / 1000) as usize);
        let peak = b.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!((peak - 0.45).abs() < 0.01, "peak {peak}");
        assert_eq!(b, balalaika_samples(24_000, 0.45));

        let mut loud = vec![28_000i16; 24_000];
        let touched = mix_balalaika_samples(&mut loud, 24_000, 100, 0.5, 500);
        assert!(touched > 20_000);
        assert!(loud.iter().all(|s| s.unsigned_abs() <= 32_000));
    }
}
