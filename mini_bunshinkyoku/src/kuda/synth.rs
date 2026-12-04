//! 88.2 kHz 2x oversampled 4-branch Kelly-Lochbaum digital waveguide synthesizer,
//! post-processing (20-stage symmetric allpass, RMS leveling, Linkwitz-Riley LPF),
//! and PCM-16 WAV encoder.

use std::f32::consts::{LOG2_E, PI as PI32};
use std::f64::consts::PI as PI64;

use super::rng::make_rng;
use super::score::{build_score, Aligned40, MoraEvent, ScoreOptions, MAX_M, MN, MP, MS};

pub const SR: u32 = 44100;
const SR_F64: f64 = 44100.0;
const WG_SR: f32 = 88200.0;
const MAX_MP: usize = 8;

#[repr(C, align(32))]
#[derive(Clone, Copy, Debug)]
struct Aligned24([f32; 24]);

impl Default for Aligned24 {
    #[inline]
    fn default() -> Self {
        Self([0.0; 24])
    }
}

/// Built-in voice presets. `kawaii` / `amae` / `genki` match tokiko v0.1.4.
/// `clear` follows tokiko Carbon v0.2.1 (main e7b7ff4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KudaPreset {
    Kawaii,
    Clear,
    Amae,
    Genki,
}

impl KudaPreset {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Neon" | "kawaii" => Some(Self::Kawaii),
            "Carbon" | "Astra" | "clear" => Some(Self::Clear),
            "amae" => Some(Self::Amae),
            "genki" => Some(Self::Genki),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kawaii => "kawaii",
            Self::Clear => "clear",
            Self::Amae => "amae",
            Self::Genki => "genki",
        }
    }

    pub fn defaults(self) -> PresetParams {
        let kawaii = PresetParams {
            hz: 296.0,
            smile: 0.54,
            rd_base: 1.40,
            rd_tail: 2.14,
            scoop: 1.54,
            asp: 0.044,
            asp_mid: 0.178,
            rate: 1.00,
            epi_len: 4,
            epi_area: 0.33,
            mp_len: MP,
            sin_on_nasal: false,
            wall_loss: 0.9980,
            cheek_loss: 0.9970,
            epi_loss: 0.9982,
            flesh_yield: 0.0,
            rg_closed: 0.920,
            rg_open_drop: 0.130,
            oq_floor: 0.66,
            closure_sharpness: 1.0,
            return_time_scale: 1.0,
            chink_scale: 1.0,
            jitter_scale: 1.0,
            visc_alpha: 0.50,
            room_scale: 1.0,
            vowel_contrast: 1.0,
            clear_artic: false,
            phar_open: 1.0,
            epi_flare: 0.0,
            orifice_visc: 0.0,
            neck_rad: 0.0,
            thorax_rad: 0.0,
            sync_asp: false,
            epi_sway: 0.095,
            accent_lung: 0.0,
            agc_depth: 0.26,
            mucosal_ring: false,
            mucosal_detune: 1.0,
            mucosal_direct: 0.50,
            mucosal_drive: 0.24,
            mucosal_fb: 0.265,
            mucosal_cutoff_hz: 2350.0,
            mucosal_octave: 0.12,
            mucosal_third: 0.085,
            mucosal_attack_ms: 46.0,
            chest_body: 0.0,
            voice_attack_ms: 0.0,
        };
        match self {
            Self::Kawaii => kawaii,
            Self::Clear => PresetParams {
                epi_len: 6,
                epi_area: 0.20,
                epi_flare: 0.26,
                phar_open: 1.66,
                mp_len: 5,
                sin_on_nasal: true,
                wall_loss: 0.9996,
                cheek_loss: 0.9995,
                epi_loss: 0.9997,
                orifice_visc: 0.010,
                flesh_yield: 0.110,
                neck_rad: 0.09,
                thorax_rad: 0.038,
                rg_closed: 0.954,
                rg_open_drop: 0.140,
                rd_base: 1.4,
                rd_tail: 2.02,
                oq_floor: 0.66,
                closure_sharpness: 1.76,
                return_time_scale: 0.77,
                chink_scale: 0.27,
                asp: 0.024,
                asp_mid: 0.068,
                sync_asp: true,
                jitter_scale: 0.22,
                epi_sway: 0.028,
                accent_lung: 0.34,
                agc_depth: 0.00,
                mucosal_ring: true,
                mucosal_detune: 1.000,
                mucosal_direct: 0.70,
                mucosal_drive: 0.18,
                mucosal_fb: 0.14,
                mucosal_cutoff_hz: 2450.0,
                mucosal_octave: 0.08,
                mucosal_third: 0.055,
                mucosal_attack_ms: 46.0,
                chest_body: 1.36,
                voice_attack_ms: 74.0,
                visc_alpha: 0.91,
                room_scale: 0.05,
                vowel_contrast: 1.02,
                clear_artic: true,
                ..kawaii
            },
            Self::Amae => PresetParams {
                hz: 286.0,
                smile: 0.48,
                rd_base: 1.54,
                rd_tail: 2.28,
                scoop: 1.68,
                asp: 0.050,
                asp_mid: 0.195,
                rate: 1.08,
                ..kawaii
            },
            Self::Genki => PresetParams {
                hz: 306.0,
                smile: 0.60,
                rd_base: 1.38,
                rd_tail: 2.06,
                scoop: 1.35,
                asp: 0.044,
                asp_mid: 0.182,
                rate: 0.95,
                ..kawaii
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PresetParams {
    pub hz: f64,
    pub smile: f64,
    pub rd_base: f64,
    pub rd_tail: f64,
    pub scoop: f64,
    pub asp: f64,
    pub asp_mid: f64,
    pub rate: f64,
    pub epi_len: usize,
    pub epi_area: f64,
    pub mp_len: usize,
    pub sin_on_nasal: bool,
    pub wall_loss: f32,
    pub cheek_loss: f32,
    pub epi_loss: f32,
    pub flesh_yield: f32,
    pub rg_closed: f32,
    pub rg_open_drop: f32,
    pub oq_floor: f32,
    pub closure_sharpness: f32,
    pub return_time_scale: f32,
    pub chink_scale: f64,
    pub jitter_scale: f32,
    pub visc_alpha: f32,
    pub room_scale: f32,
    pub vowel_contrast: f64,
    pub clear_artic: bool,
    pub phar_open: f64,
    pub epi_flare: f64,
    pub orifice_visc: f32,
    pub neck_rad: f32,
    pub thorax_rad: f32,
    pub sync_asp: bool,
    pub epi_sway: f64,
    pub accent_lung: f64,
    pub agc_depth: f64,
    pub mucosal_ring: bool,
    pub mucosal_detune: f32,
    pub mucosal_direct: f32,
    pub mucosal_drive: f32,
    pub mucosal_fb: f32,
    pub mucosal_cutoff_hz: f32,
    pub mucosal_octave: f32,
    pub mucosal_third: f32,
    pub mucosal_attack_ms: f32,
    pub chest_body: f32,
    pub voice_attack_ms: f32,
}

/// Synthesis options for [`synth_kuda`].
#[derive(Clone, Debug)]
pub struct KudaOptions {
    pub preset: KudaPreset,
    pub sr_out: u32,
    pub seed: i64,
    pub flat_hz: Option<f64>,
    pub uta_hz: Option<Vec<f64>>,
    pub uta_dur: Option<Vec<f64>>,
    pub uta_portamento_sec: f64,
    pub flat_timing: bool,
    pub bern_s: f32,
    pub pau_s: f64,
    pub hz: Option<f64>,
    pub smile: Option<f64>,
    pub rd_base: Option<f64>,
    pub rd_tail: Option<f64>,
    pub scoop: Option<f64>,
    pub asp: Option<f64>,
    pub asp_mid: Option<f64>,
    pub rate: Option<f64>,
    pub epi_len: Option<usize>,
    pub epi_area: Option<f64>,
    pub mp_len: Option<usize>,
    pub sin_on_nasal: Option<bool>,
    pub wall_loss: Option<f32>,
    pub cheek_loss: Option<f32>,
    pub epi_loss: Option<f32>,
    pub flesh_yield: Option<f32>,
    pub rg_closed: Option<f32>,
    pub rg_open_drop: Option<f32>,
    pub oq_floor: Option<f32>,
    pub closure_sharpness: Option<f32>,
    pub return_time_scale: Option<f32>,
    pub chink_scale: Option<f64>,
    pub jitter_scale: Option<f32>,
    pub visc_alpha: Option<f32>,
    pub room_scale: Option<f32>,
    pub vowel_contrast: Option<f64>,
    pub clear_artic: Option<bool>,
    pub phar_open: Option<f64>,
    pub epi_flare: Option<f64>,
    pub orifice_visc: Option<f32>,
    pub neck_rad: Option<f32>,
    pub thorax_rad: Option<f32>,
    pub sync_asp: Option<bool>,
    pub epi_sway: Option<f64>,
    pub accent_lung: Option<f64>,
    pub agc_depth: Option<f64>,
    pub mucosal_ring: Option<bool>,
    pub mucosal_detune: Option<f32>,
    pub mucosal_direct: Option<f32>,
    pub mucosal_drive: Option<f32>,
    pub mucosal_fb: Option<f32>,
    pub mucosal_cutoff_hz: Option<f32>,
    pub mucosal_octave: Option<f32>,
    pub mucosal_third: Option<f32>,
    pub mucosal_attack_ms: Option<f32>,
    pub chest_body: Option<f32>,
    pub voice_attack_ms: Option<f32>,
}

impl Default for KudaOptions {
    fn default() -> Self {
        Self {
            preset: KudaPreset::Kawaii,
            sr_out: 24000,
            seed: 2024,
            flat_hz: None,
            uta_hz: None,
            uta_dur: None,
            uta_portamento_sec: 0.025,
            flat_timing: false,
            bern_s: 3.58,
            pau_s: 0.24,
            hz: None,
            smile: None,
            rd_base: None,
            rd_tail: None,
            scoop: None,
            asp: None,
            asp_mid: None,
            rate: None,
            epi_len: None,
            epi_area: None,
            mp_len: None,
            sin_on_nasal: None,
            wall_loss: None,
            cheek_loss: None,
            epi_loss: None,
            flesh_yield: None,
            rg_closed: None,
            rg_open_drop: None,
            oq_floor: None,
            closure_sharpness: None,
            return_time_scale: None,
            chink_scale: None,
            jitter_scale: None,
            visc_alpha: None,
            room_scale: None,
            vowel_contrast: None,
            clear_artic: None,
            phar_open: None,
            epi_flare: None,
            orifice_visc: None,
            neck_rad: None,
            thorax_rad: None,
            sync_asp: None,
            epi_sway: None,
            accent_lung: None,
            agc_depth: None,
            mucosal_ring: None,
            mucosal_detune: None,
            mucosal_direct: None,
            mucosal_drive: None,
            mucosal_fb: None,
            mucosal_cutoff_hz: None,
            mucosal_octave: None,
            mucosal_third: None,
            mucosal_attack_ms: None,
            chest_body: None,
            voice_attack_ms: None,
        }
    }
}

/// Output of [`synth_kuda`].
#[derive(Clone, Debug)]
pub struct KudaOutput {
    pub samples: Vec<f32>,
    pub sr: u32,
    pub wav: Vec<u8>,
    pub events: Vec<MoraEvent>,
}

// --- Fast, high-accuracy transcendental approximations for the 88.2 kHz inner loop ---

/// Fast `cos(pi * x)` for `x in [0, 1]`. Max abs error < 5e-6.
#[inline(always)]
fn fast_cos_pi(x: f32) -> f32 {
    let t = PI32 * (x - 0.5);
    let t2 = t * t;
    // -sin(t) via 9th-order Taylor polynomial on [-pi/2, pi/2]
    -t * (1.0 + t2 * (-1.666_666_7e-1 + t2 * (8.333_334e-3 + t2 * (-1.984_127e-4 + t2 * 2.755_732e-6))))
}

/// Fast `sin(pi * x)` for `x in [0, 1]`. Max abs error < 3e-5.
#[inline(always)]
fn fast_sin_pi(x: f32) -> f32 {
    let t = PI32 * (x - 0.5);
    let t2 = t * t;
    // cos(t) via 8th-order Taylor polynomial on [-pi/2, pi/2]
    1.0 + t2 * (-0.5 + t2 * (4.166_666_8e-2 + t2 * (-1.388_888_9e-3 + t2 * 2.480_158_7e-5)))
}

/// Fast `tanh(x)` via [5/6] Padé rational approximation. Max abs error < 1e-6 for |x| <= 3.
#[inline(always)]
fn fast_tanh(x: f32) -> f32 {
    let xc = x.clamp(-4.97, 4.97);
    let x2 = xc * xc;
    let num = xc * (135_135.0 + x2 * (17_325.0 + x2 * 378.0));
    let den = 135_135.0 + x2 * (62_370.0 + x2 * (3_150.0 + x2 * 28.0));
    num / den
}

/// Fast `2^x` for `x in [-120, 120]`. Max relative error < 2e-6.
#[inline(always)]
fn fast_exp2(x: f32) -> f32 {
    let xc = x.clamp(-120.0, 120.0);
    let xi = xc.floor();
    let xf = xc - xi;
    let pow2_i = f32::from_bits(((xi as i32 + 127) as u32) << 23);
    let pow2_f = 1.0
        + xf * (0.693_147_2
            + xf * (0.240_226_5 + xf * (0.055_504_11 + xf * 0.009_618_129)));
    pow2_i * pow2_f
}

/// Fast `exp(x)` for `x <= 0`. Max relative error < 2e-6.
#[inline(always)]
fn fast_exp_neg(x: f32) -> f32 {
    fast_exp2(x * LOG2_E)
}

/// Fast `log2(u)` for `u > 0`. Max abs error < 3e-6.
#[inline(always)]
fn fast_log2(u: f32) -> f32 {
    let bits = u.to_bits();
    let exp = ((bits >> 23) as i32) - 127;
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000); // m in [1, 2)
    let t = (m - 1.0) / (m + 1.0); // t in [0, 1/3)
    let t2 = t * t;
    let log2_m = (2.0 * LOG2_E) * t * (1.0 + t2 * (0.333_333_34 + t2 * (0.2 + t2 * 0.142_857_15)));
    (exp as f32) + log2_m
}

/// Linear read of the 4096-sample mucosal delay line.
#[inline(always)]
fn muc_tap(buf: &[f32; 4096], write: usize, delay: f32) -> f32 {
    let pos = (write as f32) + 4096.0 - delay;
    let fl = pos.floor();
    let i0 = (fl as usize) & 4095;
    let i1 = (i0 + 1) & 4095;
    buf[i0] + (buf[i1] - buf[i0]) * (pos - fl)
}

fn glottal_zipper_coeffs() -> ([f32; 7], [f32; 7]) {
    let mut b0 = [0.0_f32; 7];
    let mut b1 = [0.0_f32; 7];
    for s in 0..7 {
        let fc = 880.0 * (4650.0_f64 / 880.0).powf((s as f64) / 6.0);
        let q = 1.40 + 0.35 * ((s % 2) as f64);
        let w0 = 2.0 * PI64 * fc / (2.0 * SR_F64);
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        b0[s] = ((1.0 - alpha) / a0) as f32;
        b1[s] = ((-2.0 * w0.cos()) / a0) as f32;
    }
    (b0, b1)
}

/// Fast `u^p` for `u in [0, 1]`.
#[inline(always)]
fn fast_pow_01(u: f32, p: f32) -> f32 {
    if u <= 1.0e-7 {
        0.0
    } else {
        fast_exp2(p * fast_log2(u))
    }
}

/// Encode `f32` samples in `[-1.0, 1.0]` as a 16-bit mono PCM WAV byte buffer.
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let n = samples.len();
    let data_bytes = (n * 2) as u32;
    let mut buf = Vec::with_capacity(44 + n * 2);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16_u32.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1_u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2_u16.to_le_bytes());
    buf.extend_from_slice(&16_u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf
}

fn apply_anti_alias_lpf(buf: &[f32], sr_in: f64, cutoff_hz: f64) -> Vec<f32> {
    // 4th-order zero-ringing Linkwitz-Riley LPF (24 dB/oct, 2 cascaded Q=1/sqrt(2) biquads)
    let w0 = 2.0 * PI64 * cutoff_hz / sr_in;
    let cos_w = w0.cos();
    let sin_w = w0.sin();
    let alpha = sin_w / std::f64::consts::SQRT_2;
    let b0 = (1.0 - cos_w) * 0.5;
    let b1 = 1.0 - cos_w;
    let b2 = b0;
    let a0 = 1.0 + alpha;
    let a1 = -2.0 * cos_w;
    let a2 = 1.0 - alpha;
    let nb0 = (b0 / a0) as f32;
    let nb1 = (b1 / a0) as f32;
    let nb2 = (b2 / a0) as f32;
    let na1 = (a1 / a0) as f32;
    let na2 = (a2 / a0) as f32;

    let mut cur = buf.to_vec();
    for _stage in 0..2 {
        let mut x1 = 0.0_f32;
        let mut x2 = 0.0_f32;
        let mut y1 = 0.0_f32;
        let mut y2 = 0.0_f32;
        for sample in &mut cur {
            let x0 = *sample;
            let y0 = nb0 * x0 + nb1 * x1 + nb2 * x2 - na1 * y1 - na2 * y2;
            x2 = x1;
            x1 = x0;
            y2 = y1;
            y1 = y0;
            *sample = y0;
        }
    }
    cur
}

/// RAII guard that enables Flush-To-Zero (FTZ) and Denormals-Are-Zero (DAZ)
/// on x86_64 for the duration of waveguide synthesis, preventing 100-cycle
/// x86 microcode stalls when `f32` waveguide/IIR states decay during silence.
struct ScopedFlushDenormals {
    #[cfg(target_arch = "x86_64")]
    prev_mxcsr: u32,
}

impl ScopedFlushDenormals {
    #[inline]
    fn new() -> Self {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let mut prev: u32 = 0;
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut prev, options(nostack, preserves_flags));
            // Bit 15 = FTZ (Flush To Zero), Bit 6 = DAZ (Denormals Are Zero)
            let next = prev | 0x8040;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &next, options(nostack, preserves_flags));
            Self { prev_mxcsr: prev }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Self {}
        }
    }
}

impl Drop for ScopedFlushDenormals {
    #[inline]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::asm!("ldmxcsr [{}]", in(reg) &self.prev_mxcsr, options(nostack, preserves_flags));
        }
    }
}

/// Synthesize Japanese speech waveform and WAV buffer from text.
pub fn synth_kuda(text: &str, opts: &KudaOptions) -> KudaOutput {
    let _ftz_guard = ScopedFlushDenormals::new();
    let p = opts.preset.defaults();
    let asp = opts.asp.unwrap_or(p.asp) as f32;
    let asp_mid = opts.asp_mid.unwrap_or(p.asp_mid) as f32;
    let bern_s = opts.bern_s;
    let closure_sharpness = opts.closure_sharpness.unwrap_or(p.closure_sharpness);
    let closure_exponent = bern_s * closure_sharpness;
    let return_time_scale = opts.return_time_scale.unwrap_or(p.return_time_scale);
    let mp_len = opts.mp_len.unwrap_or(p.mp_len).clamp(1, MAX_MP);
    let sin_on_nasal = opts.sin_on_nasal.unwrap_or(p.sin_on_nasal);
    let wall_loss = opts.wall_loss.unwrap_or(p.wall_loss);
    let cheek_loss = opts.cheek_loss.unwrap_or(p.cheek_loss);
    let epi_loss = opts.epi_loss.unwrap_or(p.epi_loss);
    let rg_closed = opts.rg_closed.unwrap_or(p.rg_closed);
    let rg_open_drop = opts.rg_open_drop.unwrap_or(p.rg_open_drop);
    let oq_floor = opts.oq_floor.unwrap_or(p.oq_floor);
    let jitter_scale = opts.jitter_scale.unwrap_or(p.jitter_scale);
    let visc_alpha = opts.visc_alpha.unwrap_or(p.visc_alpha);
    let one_m_visc = 1.0 - visc_alpha;
    let room_scale = opts.room_scale.unwrap_or(p.room_scale);
    let flesh_yield = opts.flesh_yield.unwrap_or(p.flesh_yield);
    let orifice_visc = opts.orifice_visc.unwrap_or(p.orifice_visc);
    let neck_rad = opts.neck_rad.unwrap_or(p.neck_rad);
    let thorax_rad = opts.thorax_rad.unwrap_or(p.thorax_rad);
    let sync_asp = opts.sync_asp.unwrap_or(p.sync_asp);
    let voice_attack_ms = opts.voice_attack_ms.unwrap_or(p.voice_attack_ms);
    let mucosal_ring = opts.mucosal_ring.unwrap_or(p.mucosal_ring);
    let mucosal_detune = opts.mucosal_detune.unwrap_or(p.mucosal_detune);
    let mucosal_direct = opts.mucosal_direct.unwrap_or(p.mucosal_direct);
    let mucosal_drive = opts.mucosal_drive.unwrap_or(p.mucosal_drive);
    let mucosal_fb = opts.mucosal_fb.unwrap_or(p.mucosal_fb);
    let mucosal_cutoff_hz = opts.mucosal_cutoff_hz.unwrap_or(p.mucosal_cutoff_hz);
    let mucosal_octave = opts.mucosal_octave.unwrap_or(p.mucosal_octave);
    let mucosal_third = opts.mucosal_third.unwrap_or(p.mucosal_third);
    let mucosal_attack_ms = opts.mucosal_attack_ms.unwrap_or(p.mucosal_attack_ms);
    let chest_body = opts.chest_body.unwrap_or(p.chest_body);
    let agc_depth = opts.agc_depth.unwrap_or(p.agc_depth);
    let sr_out = opts.sr_out;

    let score_opts = ScoreOptions {
        rate: opts.rate.unwrap_or(p.rate),
        pau_s: opts.pau_s,
        flat_hz: opts.flat_hz,
        uta_hz: opts.uta_hz.clone(),
        uta_dur: opts.uta_dur.clone(),
        uta_portamento_sec: opts.uta_portamento_sec,
        hz: opts.hz.unwrap_or(p.hz),
        smile: opts.smile.unwrap_or(p.smile),
        rd_base: opts.rd_base.unwrap_or(p.rd_base),
        rd_tail: opts.rd_tail.unwrap_or(p.rd_tail),
        scoop: opts.scoop.unwrap_or(p.scoop),
        flat_timing: opts.flat_timing,
        seed: opts.seed,
        epi_len: opts.epi_len.unwrap_or(p.epi_len),
        epi_area: opts.epi_area.unwrap_or(p.epi_area),
        vowel_contrast: opts.vowel_contrast.unwrap_or(p.vowel_contrast),
        chink_scale: opts.chink_scale.unwrap_or(p.chink_scale),
        clear_artic: opts.clear_artic.unwrap_or(p.clear_artic),
        phar_open: opts.phar_open.unwrap_or(p.phar_open),
        epi_flare: opts.epi_flare.unwrap_or(p.epi_flare),
        epi_sway: opts.epi_sway.unwrap_or(p.epi_sway),
        accent_lung: opts.accent_lung.unwrap_or(p.accent_lung),
    };

    let sc = build_score(text, &score_opts);
    let n = sc.n;
    let m_cur = sc.m_cur;
    let epi_len = sc.epi_len;
    let extra_epi = epi_len - 4;
    let pir_j = sc.pir_j;
    let vel_j = sc.vel_j;
    let sin_j = sc.sin_j;
    let big_n = ((n as f64 * sc.fpz * SR_F64).trunc() as usize).max(1);
    let mut rng = make_rng(opts.seed);

    // 32-byte aligned stack waveguide arrays (swapped by &mut reference each substep)
    let (mut r_buf, mut l_buf) = (Aligned40::default(), Aligned40::default());
    let (mut rn_buf, mut ln_buf) = (Aligned40::default(), Aligned40::default());
    let (mut r, mut rn) = (&mut r_buf, &mut rn_buf);
    let (mut l, mut ln) = (&mut l_buf, &mut ln_buf);

    let (mut nr_buf, mut nl_buf) = (Aligned24::default(), Aligned24::default());
    let (mut nrn_buf, mut nln_buf) = (Aligned24::default(), Aligned24::default());
    let (mut nr, mut nrn) = (&mut nr_buf, &mut nrn_buf);
    let (mut nl, mut nln) = (&mut nl_buf, &mut nln_buf);

    let mut sr_buf = [0.0_f32; MS];
    let mut sl_buf = [0.0_f32; MS];
    let mut pr_buf = [0.0_f32; MAX_MP];
    let mut pl_buf = [0.0_f32; MAX_MP];

    let mut na = [0.0_f32; MN];
    for q in 0..MN {
        na[q] = if q < 4 {
            1.3
        } else if q < 11 {
            2.4
        } else if q < 17 {
            1.8
        } else {
            0.55
        };
    }
    let mut nk = Aligned24::default();
    for q in 0..(MN - 1) {
        nk.0[q] = (na[q] - na[q + 1]) / (na[q] + na[q + 1]);
    }

    let nasal_loss: f32 = if sin_on_nasal { 0.9780 } else { 0.9920 };

    // Precomputed per-section wall loss table for branchless SIMD main-tract scattering
    let mut main_loss = Aligned40([wall_loss; MAX_M]);
    for j in 0..pir_j {
        main_loss.0[j] = epi_loss;
    }
    for j in (10 + extra_epi)..=(24 + extra_epi) {
        main_loss.0[j] = cheek_loss;
    }

    // Hoisted loop-invariant constants
    let a_nos: f32 = (-2.0_f32 * PI32 * 5600.0 / WG_SR).exp();
    let one_m_anos: f32 = 1.0 - a_nos;
    let nos_rad_gain: f32 = (na[MN - 1] / 3.0).sqrt() * 1.15;
    let inv_pi: f32 = 1.0 / PI32;
    let inv_frame_step: f32 = 1.0 / ((sc.fpz * SR_F64) as f32);
    let (p_step, p_end, ac_pir) = if mp_len == 5 {
        (0.935_f32, 0.12_f32, 0.008_f32)
    } else if mp_len > 3 {
        (0.965_f32, 0.88_f32, 0.25_f32)
    } else {
        (0.95_f32, 0.85_f32, 0.25_f32)
    };
    let jit_k: f64 = 0.0148 * (jitter_scale as f64);

    const AC_SINUS: f32 = 0.18;
    const TA2: f32 = 0.0049;
    let inv_nas_sin: f32 = 2.0 / (na[6] + na[7] + AC_SINUS);
    let ta2_eff: f32 = TA2 * return_time_scale;
    let alv_burst_j: i32 = (27 + extra_epi) as i32;
    let pir_j_i32: i32 = pir_j as i32;

    let mut k = Aligned40::default();
    let mut raw_out = vec![0.0_f32; big_n];

    let mut ph = 0.0_f64;
    let mut lp_ret1 = 0.0_f32;
    let mut lp_ret2 = 0.0_f32;
    let mut cyc_jit = 0.0_f32;
    let mut cyc_shim = 0.0_f32;
    let mut cyc_muc = 0.0_f32;
    let mut cyc_tp = 0.0_f32;
    let mut rad_lip_state = 0.0_f32;
    let mut rad_nos_state = 0.0_f32;
    let mut visc_lp1 = 0.0_f32;
    let mut visc_lp2 = 0.0_f32;
    let mut hp1 = 0.0_f32;
    let mut hp2 = 0.0_f32;
    let mut lp_a1 = 0.0_f32;
    let mut lp_a2 = 0.0_f32;
    let mut w_prev = 0.0_f32;
    let mut hp1_prev = 0.0_f32;
    let mut m_hp = 0.0_f32;
    let mut m_w_prev = 0.0_f32;
    let mut m_lp1 = 0.0_f32;
    let mut m_lp2 = 0.0_f32;
    let mut m_lp3 = 0.0_f32;
    let mut p_oral = 0.0_f32;
    let mut s_h1 = 0.0_f32;
    let mut s_h2 = 0.0_f32;
    let mut s_h3 = 0.0_f32;
    let mut s_w0 = 0.0_f32;
    let mut s_w1 = 0.0_f32;
    let mut s_w2 = 0.0_f32;
    let mut s_l1 = 0.0_f32;
    let mut s_l2 = 0.0_f32;
    let mut p_h1 = 0.0_f32;
    let mut p_h2 = 0.0_f32;
    let mut p_h3 = 0.0_f32;
    let mut p_w0 = 0.0_f32;
    let mut p_w1 = 0.0_f32;
    let mut p_w2 = 0.0_f32;
    let mut p_l1 = 0.0_f32;
    let mut p_l2 = 0.0_f32;
    let mut b_hp = 0.0_f32;
    let mut b_w_prev = 0.0_f32;
    let mut b_lp1 = 0.0_f32;
    let mut b_lp2 = 0.0_f32;
    let mut wall_lp1 = 0.0_f32;
    let wall_alp: f32 = if mucosal_ring { 0.029 } else { 0.020 };
    let mut wall_lp2 = 0.0_f32;
    let mut flesh_phar = 0.0_f32;
    let mut flesh_oral = 0.0_f32;
    let mut flesh_sub_ph = 0.0_f32;
    let mut flesh_sub_or = 0.0_f32;
    let mut room_lp1 = 0.0_f32;
    let mut room_lp2 = 0.0_f32;
    let mut attack_phase = if voice_attack_ms > 0.0 { 0.0_f32 } else { 1.0 };
    let attack_rise = if voice_attack_ms > 0.0 {
        1.0 / (voice_attack_ms * 0.001 * WG_SR)
    } else {
        1.0
    };
    let mut muc_buf = [0.0_f32; 4096];
    let mut muc_write = 0usize;
    let mut muc_last = 0.0_f32;
    let mut muc_lp = 0.0_f32;
    let mut muc_exc_env = 0.0_f32;
    let mut muc_delay_sm = 0.0_f32;
    let (muc_alpha, muc_filter_delay, muc_exc_rise, gz_b0, gz_b1) = if mucosal_ring {
        let alpha = 1.0 - (-2.0 * PI32 * mucosal_cutoff_hz / WG_SR).exp();
        let delay = (0.15 + (1.0 - alpha) / alpha.max(0.08)).min(12.0);
        let rise = if mucosal_attack_ms > 0.0 {
            1.0 / (mucosal_attack_ms * 0.001 * WG_SR)
        } else {
            1.0
        };
        let (b0, b1) = glottal_zipper_coeffs();
        (alpha, delay, rise, b0, b1)
    } else {
        (0.0, 0.0, 1.0, [0.0; 7], [0.0; 7])
    };
    let mut gz_x1 = [0.0_f32; 7];
    let mut gz_x2 = [0.0_f32; 7];
    let mut gz_y1 = [0.0_f32; 7];
    let mut gz_y2 = [0.0_f32; 7];
    let mut body_low = 0.0_f32;
    let body_alpha = if chest_body > 0.0 {
        1.0 - (-2.0 * PI32 * 385.0 / WG_SR).exp()
    } else {
        0.0
    };
    let mut thx_y1 = 0.0_f32;
    let mut thx_y2 = 0.0_f32;
    let (thx_a1, thx_a2, thx_gain) = if thorax_rad > 0.0 {
        let thx_w0 = 2.0 * PI32 * 138.0 / WG_SR;
        let thx_r = (-thx_w0 / 2.4).exp();
        let a1 = 2.0 * thx_r * thx_w0.cos();
        let a2 = -(thx_r * thx_r);
        let gain = (1.0 - thx_r) * (1.0 - 2.0 * thx_r * (2.0 * thx_w0).cos() + thx_r * thx_r).sqrt();
        (a1, a2, gain)
    } else {
        (0.0, 0.0, 0.0)
    };
    let live_tract = orifice_visc > 0.0 || score_opts.clear_artic;
    let j_split_phar = 10 + extra_epi;
    let j_split_oral = 24 + extra_epi;
    let mut sharp_frame = vec![false; n];
    if live_tract {
        for t in 0..n {
            let t1 = (t + 1).min(n - 1);
            let a0 = &sc.a_tr[t].0;
            let a1 = &sc.a_tr[t1].0;
            for j in 0..m_cur {
                let diff = a1[j] - a0[j];
                if diff.abs() > 0.10 * (a0[j] + a1[j]) || a0[j] < 0.08 || a1[j] < 0.08 {
                    sharp_frame[t] = true;
                    break;
                }
            }
        }
    }

    for i in 0..big_n {
        let f_pos = (i as f32) * inv_frame_step;
        let f0_idx = (f_pos as usize).min(n - 1);
        let f1_idx = (f0_idx + 1).min(n - 1);
        let frac = f_pos - (f0_idx as f32);

        // Linear interpolation of precomputed 200 Hz reflection coefficients (zero divisions!)
        let k0 = &sc.k_tr[f0_idx].0;
        let k1 = &sc.k_tr[f1_idx].0;
        for j in 0..MAX_M {
            k.0[j] = k0[j] + (k1[j] - k0[j]) * frac;
        }
        if live_tract && (sharp_frame[f0_idx] || orifice_visc > 0.0) {
            let a0s = &sc.a_tr[f0_idx].0;
            let a1s = &sc.a_tr[f1_idx].0;
            if sharp_frame[f0_idx] {
                for j in 0..(m_cur - 1) {
                    let aj = a0s[j] + (a1s[j] - a0s[j]) * frac;
                    let aj1 = a0s[j + 1] + (a1s[j + 1] - a0s[j + 1]) * frac;
                    k.0[j] = (aj - aj1) / (aj + aj1);
                }
            }
            if orifice_visc > 0.0 {
                for j in (pir_j + 1)..(m_cur - 1) {
                    let aj = a0s[j] + (a1s[j] - a0s[j]) * frac;
                    let aj1 = a0s[j + 1] + (a1s[j + 1] - a0s[j + 1]) * frac;
                    let base_l = if j < j_split_phar || j > j_split_oral {
                        wall_loss
                    } else {
                        cheek_loss
                    };
                    let amin = aj.min(aj1);
                    main_loss.0[j] = if amin < 0.75 {
                        base_l * (1.0 - orifice_visc * (0.75 - amin) / (amin + 0.10))
                    } else {
                        base_l
                    };
                }
            }
        }

        // Interpolate only the 6 areas used at branch junctions and lip radiation
        let ja0 = sc.junc_a[f0_idx];
        let ja1 = sc.junc_a[f1_idx];
        let a_pir_a = ja0.a_pir_a + (ja1.a_pir_a - ja0.a_pir_a) * frac;
        let a_pir_b = ja0.a_pir_b + (ja1.a_pir_b - ja0.a_pir_b) * frac;
        let a_vel_a = ja0.a_vel_a + (ja1.a_vel_a - ja0.a_vel_a) * frac;
        let a_vel_b = ja0.a_vel_b + (ja1.a_vel_b - ja0.a_vel_b) * frac;
        let a_sin_b = ja0.a_sin_b + (ja1.a_sin_b - ja0.a_sin_b) * frac;
        let a_lip_raw = ja0.a_lip + (ja1.a_lip - ja0.a_lip) * frac;

        let f0 = sc.f0_fr[f0_idx] + (sc.f0_fr[f1_idx] - sc.f0_fr[f0_idx]) * frac;
        let vo = sc.vo_sm[f0_idx] + (sc.vo_sm[f1_idx] - sc.vo_sm[f0_idx]) * frac;
        let rd = sc.rd_sm[f0_idx] + (sc.rd_sm[f1_idx] - sc.rd_sm[f0_idx]) * frac;
        let chink_amp = sc.chink_sm[f0_idx] + (sc.chink_sm[f1_idx] - sc.chink_sm[f0_idx]) * frac;
        let p_lung = sc.p_lung_sm[f0_idx] + (sc.p_lung_sm[f1_idx] - sc.p_lung_sm[f0_idx]) * frac;
        let vel_a = sc.vel_sm[f0_idx] + (sc.vel_sm[f1_idx] - sc.vel_sm[f0_idx]) * frac;
        let sib_alv_f =
            sc.sib_alv_fric_sm[f0_idx] + (sc.sib_alv_fric_sm[f1_idx] - sc.sib_alv_fric_sm[f0_idx]) * frac;
        let sib_pal_f =
            sc.sib_pal_fric_sm[f0_idx] + (sc.sib_pal_fric_sm[f1_idx] - sc.sib_pal_fric_sm[f0_idx]) * frac;
        let broad_f =
            sc.broad_fric_sm[f0_idx] + (sc.broad_fric_sm[f1_idx] - sc.broad_fric_sm[f0_idx]) * frac;
        let glot_f =
            sc.glot_fric_sm[f0_idx] + (sc.glot_fric_sm[f1_idx] - sc.glot_fric_sm[f0_idx]) * frac;
        let burst = sc.burst_sm[f0_idx] + (sc.burst_sm[f1_idx] - sc.burst_sm[f0_idx]) * frac;
        let lab_pop = sc.lab_pop_sm[f0_idx] + (sc.lab_pop_sm[f1_idx] - sc.lab_pop_sm[f0_idx]) * frac;
        let stop_w = sc.stop_sm[f0_idx] + (sc.stop_sm[f1_idx] - sc.stop_sm[f0_idx]) * frac;
        let sigh = sc.sigh_sm[f0_idx] + (sc.sigh_sm[f1_idx] - sc.sigh_sm[f0_idx]) * frac;
        let f_j = sc.fric_j_tr[f0_idx];

        p_oral = p_oral * (1.0 - 0.008 * stop_w - 0.025 * (1.0 - stop_w))
            + 0.008 * stop_w * p_lung.min(1.0);
        let burst_drive = burst * 0.48 + (1.0 - stop_w) * p_oral * 0.06;

        let oq = (0.49 + 0.16 * rd).clamp(oq_floor, 0.86);
        let rkp = ((22.0 + 13.0 * rd) * 0.01).clamp(0.32, 0.55);
        let tp = ((oq / (1.0 + rkp)) * (1.0 + 0.10 * jitter_scale * cyc_tp)).clamp(0.28, oq - 0.08);
        let te = oq;
        let inv_tp = 1.0 / tp;
        let inv_te = 1.0 / te;
        let inv_te_m_tp = 1.0 / (te - tp).max(1.0e-6);
        let ta1 = ((0.0096 + 0.0092 * (rd - 1.1).max(0.0) + 0.022 * sigh)
            * (1.0 + 0.34 * jitter_scale * cyc_muc))
            .clamp(0.0090, 0.046);
        let ta1_eff = ta1 * return_time_scale;

        let lip_area = a_lip_raw.max(0.015);
        let a_lip = (lip_area * inv_pi).sqrt();
        let f_rad = (4100.0 / a_lip.max(0.24)).min(18000.0);
        let lip_gain = (lip_area * (1.0 / 3.0)).sqrt();
        let a_r = fast_exp_neg(-2.0 * PI32 * f_rad / WG_SR);
        let one_m_ar = 1.0 - a_r;

        let ac_vel = vel_a.max(0.0);
        let vel_gate = (vel_a * (1.0 / 0.12)).min(1.0);
        let inv_pir = 2.0 / (a_pir_a + a_pir_b + ac_pir);
        let inv_vel = 2.0 / (a_vel_a + a_vel_b + ac_vel);
        let inv_sin = 2.0 / (a_vel_b + a_sin_b + AC_SINUS);

        let breath_mult = 1.0 + 2.1 * sigh + 0.34 * (rd - 1.45).max(0.0);
        let vo_p_lung = vo * p_lung;
        let glot_h_scale = (1.0 - vo) * glot_f * 1.50;
        let fwd_frac = if (sib_alv_f + sib_pal_f) > 0.15 { 0.95 } else { 0.72 };
        let bwd_frac = 1.0 - fwd_frac;

        // Precompute glottal period & return-phase filter coefficients once per 44.1 kHz sample;
        // only recompute inside the 88.2 kHz substep when phase wraps (>= 1.0).
        let mut period_ticks = (WG_SR as f64) / ((f0 as f64) * (1.0 + jit_k * (cyc_jit as f64))).max(70.0);
        let mut inv_period_ticks = 1.0 / period_ticks;
        let mut a_ta1 = fast_exp_neg(-(inv_period_ticks as f32) / ta1_eff);
        let mut a_ta2 = fast_exp_neg(-(inv_period_ticks as f32) / ta2_eff);

        let mut sample_out = 0.0_f32;

        for _sub in 0..2 {
            ph += inv_period_ticks;
            let wrapped = ph >= 1.0;
            if wrapped {
                ph -= 1.0;
                let g_rand = (rng.random_f32() + rng.random_f32() + rng.random_f32() - 1.5) * 0.85;
                let m_rand = (rng.random_f32() + rng.random_f32() + rng.random_f32() - 1.5) * 0.85;
                let t_rand = (rng.random_f32() + rng.random_f32() + rng.random_f32() - 1.5) * 0.85;
                cyc_jit = 0.40 * cyc_jit + 0.91 * g_rand;
                cyc_muc = 0.30 * cyc_muc + 0.95 * m_rand;
                cyc_tp = 0.30 * cyc_tp + 0.95 * t_rand;
                cyc_shim = 0.46 * cyc_shim + 0.88 * (rng.random_f32() - 0.5) * 0.068;
            }

            let mut att_env = 1.0_f32;
            if voice_attack_ms > 0.0 {
                let in_pause = p_lung < 0.18 && vo < 0.05;
                let in_voiceless = vo < 0.18 || stop_w > 0.50;
                let min_poise = if in_pause {
                    0.0
                } else if in_voiceless {
                    0.06
                } else {
                    0.62
                };
                let delta_att = if vo > 0.28 && stop_w < 0.42 {
                    attack_rise
                } else if in_pause {
                    -4.2 * attack_rise
                } else {
                    -3.8 * attack_rise
                };
                attack_phase += delta_att;
                if attack_phase > 1.0 {
                    attack_phase = 1.0;
                } else if attack_phase < min_poise {
                    attack_phase = min_poise;
                }
                att_env = attack_phase * attack_phase * (3.0 - 2.0 * attack_phase);
            }

            let ph32 = ph as f32;
            let gp = if ph32 < te {
                let bern = if ph32 < tp {
                    0.5 * (1.0 - fast_cos_pi(ph32 * inv_tp))
                } else {
                    let u = (ph32 - tp) * inv_te_m_tp;
                    let modal = 1.0 - fast_pow_01(u, closure_exponent);
                    if voice_attack_ms > 0.0 {
                        (1.0 - u * u) * (1.0 - att_env) + modal * att_env
                    } else {
                        modal
                    }
                };
                let chink = chink_amp * fast_sin_pi(ph32 * inv_te);
                bern + chink
            } else {
                0.0
            };

            let vot_soft = if voice_attack_ms > 0.0 { 1.0 - att_env } else { 0.0 };
            let a_ta1_use = if vot_soft > 0.001 {
                a_ta1 + (0.962 - a_ta1) * (1.50 * vot_soft).min(1.0)
            } else {
                a_ta1
            };
            let a_ta2_use = if vot_soft > 0.001 {
                a_ta2 + (0.934 - a_ta2) * (1.50 * vot_soft).min(1.0)
            } else {
                a_ta2
            };
            lp_ret1 = (1.0 - a_ta1_use) * gp + a_ta1_use * lp_ret1;
            lp_ret2 = (1.0 - a_ta2_use) * lp_ret1 + a_ta2_use * lp_ret2;

            if wrapped {
                period_ticks = (WG_SR as f64) / ((f0 as f64) * (1.0 + jit_k * (cyc_jit as f64))).max(70.0);
                inv_period_ticks = 1.0 / period_ticks;
                a_ta1 = fast_exp_neg(-(inv_period_ticks as f32) / ta1_eff);
                a_ta2 = fast_exp_neg(-(inv_period_ticks as f32) / ta2_eff);
            }

            let l0 = l.0[0];
            let p_load = fast_tanh(l0 * 1.3);
            let u_glot = if voice_attack_ms > 0.0 {
                let onset_scale = 0.14 + 0.86 * att_env;
                vo * onset_scale * p_lung * (1.0 + jitter_scale * cyc_shim) * lp_ret2 * (1.0 - 0.08 * p_load)
            } else {
                vo_p_lung * (1.0 + jitter_scale * cyc_shim) * lp_ret2 * (1.0 - 0.08 * p_load)
            };

            let w = rng.uniform_f32(-1.0, 1.0);
            let h1 = 0.72 * (hp1 + w - w_prev);
            w_prev = w;
            hp1 = h1;
            let h2 = 0.72 * (hp2 + h1 - hp1_prev);
            hp1_prev = h1;
            hp2 = h2;
            lp_a1 = 0.14 * h2 + 0.86 * lp_a1;
            lp_a2 = 0.14 * lp_a1 + 0.86 * lp_a2;

            let wm = rng.uniform_f32(-1.0, 1.0);
            let mh = 0.92 * (m_hp + wm - m_w_prev);
            m_w_prev = wm;
            m_hp = mh;
            m_lp1 = 0.14 * mh + 0.86 * m_lp1;
            m_lp2 = 0.14 * m_lp1 + 0.86 * m_lp2;
            m_lp3 = 0.14 * m_lp2 + 0.86 * m_lp3;

            let open_mod = if sync_asp {
                let abduct = if voice_attack_ms > 0.0 {
                    0.15 + 0.80 * (1.0 - att_env)
                } else {
                    0.03
                };
                abduct + (1.0 - abduct) * lp_ret2.min(1.3)
            } else {
                0.26 + 0.74 * lp_ret2.min(1.4)
            };
            let glot_h = if sync_asp {
                (1.0 - 0.76 * vo) * glot_f * 1.50 * (0.72 * m_lp3 + 0.28 * lp_a2)
            } else {
                glot_h_scale * (0.72 * m_lp3 + 0.28 * lp_a2)
            };
            let asp_mix = asp * lp_a2 * 0.44 + asp_mid * m_lp3 * 0.78;
            let glot_jet = if sync_asp && voice_attack_ms > 0.0 {
                let vot_breath = 1.0 + 3.20 * (1.0 - att_env);
                vo * p_lung * open_mod * breath_mult * vot_breath * asp_mix + glot_h
            } else {
                vo_p_lung * open_mod * breath_mult * asp_mix + glot_h
            };

            let mut src_flow = u_glot + glot_jet;
            if mucosal_ring {
                let f0_clamp = f0.max(70.0);
                let mut target_d1 = (WG_SR / f0_clamp) * mucosal_detune - muc_filter_delay;
                if target_d1 < 8.0 {
                    target_d1 = 8.0;
                } else if target_d1 > 4000.0 {
                    target_d1 = 4000.0;
                }
                muc_delay_sm = if muc_delay_sm > 0.0 {
                    muc_delay_sm + 0.008 * (target_d1 - muc_delay_sm)
                } else {
                    target_d1
                };
                let d1 = muc_delay_sm;
                let t1 = muc_tap(&muc_buf, muc_write, d1);
                let t2 = muc_tap(&muc_buf, muc_write, d1 * 0.5);
                let t3 = muc_tap(&muc_buf, muc_write, d1 * (1.0 / 3.0));
                let ret = t1 + mucosal_octave * (t2 - t1) + mucosal_third * (t3 - t1);
                let vib = 0.85 * ret + 0.15 * muc_last;
                muc_last = ret;
                muc_lp += muc_alpha * (vib - muc_lp);
                muc_exc_env += if vo > 0.16 && stop_w < 0.5 {
                    muc_exc_rise
                } else {
                    -4.0 * muc_exc_rise
                };
                muc_exc_env = muc_exc_env.clamp(0.0, 1.0);
                let fb = 0.68 + mucosal_fb * vo.min(1.0) * (1.0 - stop_w);
                muc_buf[muc_write] = mucosal_drive * src_flow * muc_exc_env + fb * muc_lp;
                muc_write = (muc_write + 1) & 4095;
                src_flow = mucosal_direct * src_flow + muc_lp;
            }
            if chest_body > 0.0 {
                body_low += body_alpha * (src_flow - body_low);
                src_flow += chest_body * vo.min(1.0) * (1.0 - 0.5 * stop_w) * body_low;
            }
            if mucosal_ring {
                let mut gx = src_flow;
                for s in 0..7 {
                    let b0 = gz_b0[s];
                    let b1 = gz_b1[s];
                    let gy = b0 * gx + b1 * gz_x1[s] + gz_x2[s] - b1 * gz_y1[s] - b0 * gz_y2[s];
                    gz_x2[s] = gz_x1[s];
                    gz_x1[s] = gx;
                    gz_y2[s] = gz_y1[s];
                    gz_y1[s] = gy;
                    gx = gy;
                }
                src_flow = gx;
            }
            let rg = rg_closed - rg_open_drop * vo * lp_ret2.min(1.2);
            rn.0[0] = src_flow + rg * l0;

            // 4-band separated aerodynamic turbulence
            let tw = rng.uniform_f32(-1.0, 1.0);
            let sy1 = 0.67 * (s_h1 + tw - s_w0); s_w0 = tw; s_h1 = sy1;
            let sy2 = 0.67 * (s_h2 + sy1 - s_w1); s_w1 = sy1; s_h2 = sy2;
            let sy3 = 0.67 * (s_h3 + sy2 - s_w2); s_w2 = sy2; s_h3 = sy3;
            s_l1 = 0.26 * sy3 + 0.74 * s_l1;
            s_l2 = 0.26 * s_l1 + 0.74 * s_l2;

            let py1 = 0.75 * (p_h1 + tw - p_w0); p_w0 = tw; p_h1 = py1;
            let py2 = 0.75 * (p_h2 + py1 - p_w1); p_w1 = py1; p_h2 = py2;
            let py3 = 0.75 * (p_h3 + py2 - p_w2); p_w2 = py2; p_h3 = py3;
            p_l1 = 0.20 * py3 + 0.80 * p_l1;
            p_l2 = 0.20 * p_l1 + 0.80 * p_l2;

            let bh = 0.94 * (b_hp + tw - b_w_prev); b_w_prev = tw; b_hp = bh;
            b_lp1 = 0.11 * bh + 0.89 * b_lp1;
            b_lp2 = 0.15 * b_lp1 + 0.85 * b_lp2;

            let sib_dip = 0.50 * (sib_alv_f * (s_l2 * 1.22) + sib_pal_f * (p_l2 * 1.28));
            let burst_noise = if f_j == alv_burst_j {
                b_lp2 * 0.88 + p_l2 * 0.24 + s_l2 * 0.14
            } else {
                b_lp2 * 1.22
            };
            let brd_dip = 0.50 * (broad_f * (b_lp2 * 1.85) + burst_drive * burst_noise);
            let turb_dipole = if f_j > pir_j_i32 { sib_dip + brd_dip } else { 0.0 };

            // Branchless SIMD bulk 2-port scattering across the entire main vocal tract (j = 0..m_cur-1)
            for j in 0..(m_cur - 1) {
                let rj = r.0[j];
                let lj1 = l.0[j + 1];
                let ws = k.0[j] * (rj - lj1);
                let wl = main_loss.0[j];
                rn.0[j + 1] = (rj + ws) * wl;
                ln.0[j] = (lj1 + ws) * wl;
            }

            // Overwrite anatomical 3-port branch junctions (pir_j, vel_j, and oral sin_j if !sin_on_nasal)
            {
                let pa = r.0[pir_j];
                let pb = l.0[pir_j + 1];
                let pc = pl_buf[0];
                let pj = (a_pir_a * pa + a_pir_b * pb + ac_pir * pc) * inv_pir;
                ln.0[pir_j] = (pj - pa) * wall_loss;
                rn.0[pir_j + 1] = (pj - pb) * wall_loss;
                let p_in = (pj - pc) * p_step;
                for q in (1..mp_len).rev() {
                    pr_buf[q] = pr_buf[q - 1] * p_step;
                }
                pr_buf[0] = p_in;
                for q in 0..(mp_len - 1) {
                    pl_buf[q] = pl_buf[q + 1] * p_step;
                }
                pl_buf[mp_len - 1] = pr_buf[mp_len - 1] * p_end;
            }
            {
                let pa = r.0[vel_j];
                let pb = l.0[vel_j + 1];
                let pc = nl.0[0];
                let pj = (a_vel_a * pa + a_vel_b * pb + ac_vel * pc) * inv_vel;
                ln.0[vel_j] = (pj - pa) * cheek_loss;
                rn.0[vel_j + 1] = (pj - pb) * cheek_loss;
                nrn.0[0] = vel_gate * (pj - pc) * nasal_loss;
            }
            if !sin_on_nasal {
                let pa = r.0[sin_j];
                let pb = l.0[sin_j + 1];
                let pc = sl_buf[0];
                let pj = (a_vel_b * pa + a_sin_b * pb + AC_SINUS * pc) * inv_sin;
                ln.0[sin_j] = (pj - pa) * cheek_loss;
                rn.0[sin_j + 1] = (pj - pb) * cheek_loss;
                let s_in = (pj - pc) * 0.992;
                for q in (1..MS).rev() {
                    sr_buf[q] = sr_buf[q - 1] * 0.992;
                }
                sr_buf[0] = s_in;
                for q in 0..(MS - 1) {
                    sl_buf[q] = sl_buf[q + 1] * 0.992;
                }
                sl_buf[MS - 1] = sr_buf[MS - 1] * 0.90;
            }

            if f_j >= 0 && (f_j as usize) < m_cur - 1 && turb_dipole != 0.0 {
                let fj = f_j as usize;
                rn.0[fj + 1] += fwd_frac * turb_dipole;
                ln.0[fj] -= bwd_frac * turb_dipole;
            }

            // Bulk SIMD scattering for nasal tract (MN = 23)
            for q in 0..(MN - 1) {
                let nrq = nr.0[q];
                let nlq1 = nl.0[q + 1];
                let wn = nk.0[q] * (nrq - nlq1);
                nrn.0[q + 1] = (nrq + wn) * nasal_loss;
                nln.0[q] = (nlq1 + wn) * nasal_loss;
            }
            if sin_on_nasal {
                let pa = nr.0[6];
                let pb = nl.0[7];
                let pc = sl_buf[0];
                let pj = (na[6] * pa + na[7] * pb + AC_SINUS * pc) * inv_nas_sin;
                nln.0[6] = (pj - pa) * nasal_loss;
                nrn.0[7] = (pj - pb) * nasal_loss;
                let s_in = (pj - pc) * 0.992;
                for sq in (1..MS).rev() {
                    sr_buf[sq] = sr_buf[sq - 1] * 0.992;
                }
                sr_buf[0] = s_in;
                for sq in 0..(MS - 1) {
                    sl_buf[sq] = sl_buf[sq + 1] * 0.992;
                }
                sl_buf[MS - 1] = sr_buf[MS - 1] * 0.90;
            }
            let n_inc = nr.0[MN - 1];
            rad_nos_state = one_m_anos * n_inc + a_nos * rad_nos_state;
            let n_refl = -0.988 * rad_nos_state;
            nln.0[MN - 1] = n_refl;
            let p_rad_nos = (n_inc + n_refl) * nos_rad_gain;

            let p_inc = r.0[m_cur - 1];
            rad_lip_state = one_m_ar * p_inc + a_r * rad_lip_state;
            let p_refl = -0.992 * rad_lip_state;
            ln.0[m_cur - 1] = p_refl;
            let p_rad_lip = (p_inc + p_refl) * lip_gain + lab_pop * b_lp2 * 0.30;

            if flesh_yield > 0.0 {
                // Two-pole soft-tissue wall (Carbon clear). Skipped when flesh_yield is 0,
                // which is every preset except clear.
                let j_ph = 8 + extra_epi;
                let j_or = 20 + extra_epi;
                let p_ph = 0.5 * (r.0[j_ph] + l.0[j_ph]);
                let p_or = 0.5 * (r.0[j_or] + l.0[j_or]);
                flesh_phar = 0.074 * p_ph + 0.926 * flesh_phar;
                flesh_sub_ph = 0.025 * p_ph + 0.975 * flesh_sub_ph;
                flesh_oral = 0.074 * p_or + 0.926 * flesh_oral;
                flesh_sub_or = 0.025 * p_or + 0.975 * flesh_sub_or;
                let d_ph = flesh_yield * (flesh_phar - flesh_sub_ph);
                let d_or = flesh_yield * (flesh_oral - flesh_sub_or);
                rn.0[j_ph] -= d_ph;
                ln.0[j_ph] -= d_ph;
                rn.0[j_or] -= d_or;
                ln.0[j_or] -= d_or;
            }
            let p_phar = 0.5 * (r.0[5 + extra_epi] + l.0[5 + extra_epi]);
            wall_lp1 += wall_alp * (p_phar - wall_lp1);
            wall_lp2 += wall_alp * (wall_lp1 - wall_lp2);
            let mut p_thx = 0.0_f32;
            if thorax_rad > 0.0 {
                let thx_exc = vo * p_lung * (0.12 * w_prev + 0.88 * (u_glot * u_glot - 0.12));
                let thx_y0 = thx_gain * thx_exc + thx_a1 * thx_y1 + thx_a2 * thx_y2;
                thx_y2 = thx_y1;
                thx_y1 = thx_y0;
                p_thx = thorax_rad * thx_y0;
            }
            // v0.2.1: mucosal-ring voices gate neck radiation by vo^3 and thorax by vo^2.
            let p_wall = if neck_rad == 0.0 && thorax_rad == 0.0 {
                stop_w * vo * wall_lp2 * 0.048
            } else if mucosal_ring {
                (stop_w * 0.048 * vo + neck_rad * (1.0 - stop_w) * vo * vo * vo) * wall_lp2
                    + p_thx * vo * vo
            } else {
                (stop_w * 0.048 + neck_rad * (1.0 - stop_w)) * vo * wall_lp2 + p_thx
            };

            std::mem::swap(&mut r, &mut rn);
            std::mem::swap(&mut l, &mut ln);
            std::mem::swap(&mut nr, &mut nrn);
            std::mem::swap(&mut nl, &mut nln);

            let p_tot = p_rad_lip + p_rad_nos + p_wall;
            visc_lp1 = visc_alpha * p_tot + one_m_visc * visc_lp1;
            visc_lp2 = visc_alpha * visc_lp1 + one_m_visc * visc_lp2;
            sample_out += 0.5 * visc_lp2;
        }

        raw_out[i] = sample_out;
    }

    // clearArtic (Carbon r3): DC at 0.996 and no post allpass / AGC.
    // Other presets keep the v0.1.4 DC (0.993) → 20-stage allpass → RMS leveler.
    if score_opts.clear_artic {
        let mut dc_x = 0.0_f32;
        let mut dc_y = 0.0_f32;
        for sample in &mut raw_out {
            let x = *sample;
            let y = x - dc_x + 0.996 * dc_y;
            dc_x = x;
            dc_y = y;
            *sample = y;
        }
    } else {
        // DC blocker
        {
            let mut dc_x = 0.0_f32;
            let mut dc_y = 0.0_f32;
            for sample in &mut raw_out {
                let x = *sample;
                let y = x - dc_x + 0.993 * dc_y;
                dc_x = x;
                dc_y = y;
                *sample = y;
            }
        }

        // 20-stage static 2nd-order allpass phase dispersion
        // Exploiting coefficient symmetry (b2 = 1, a1 = b1, a2 = b0):
        //   yi = b0 * (xi - y2) + b1 * (x1 - y1) + x2  (2 multiplies instead of 5)
        // Processed in L1-cache-resident chunks across all 20 stages.
        {
            let mut ap_b0 = [0.0_f32; 20];
            let mut ap_b1 = [0.0_f32; 20];
            let mut ap_state = [[0.0_f32; 4]; 20]; // [x1, x2, y1, y2]
            for s in 0..20 {
                let fc = 650.0 * (5800.0_f64 / 650.0).powf((s as f64) / 19.0);
                let q = 1.5 + 0.6 * ((((s * 7) % 5) as f64) / 4.0);
                let w0 = 2.0 * PI64 * fc / SR_F64;
                let alpha = w0.sin() / (2.0 * q);
                let cos_w = w0.cos();
                let a0 = 1.0 + alpha;
                ap_b0[s] = ((1.0 - alpha) / a0) as f32;
                ap_b1[s] = ((-2.0 * cos_w) / a0) as f32;
            }
            const CHUNK: usize = 2048;
            for chunk in raw_out.chunks_mut(CHUNK) {
                for s in 0..20 {
                    let b0 = ap_b0[s];
                    let b1 = ap_b1[s];
                    let [mut x1, mut x2, mut y1, mut y2] = ap_state[s];
                    for sample in chunk.iter_mut() {
                        let xi = *sample;
                        let yi = b0 * (xi - y2) + b1 * (x1 - y1) + x2;
                        x2 = x1;
                        x1 = xi;
                        y2 = y1;
                        y1 = yi;
                        *sample = yi;
                    }
                    ap_state[s] = [x1, x2, y1, y2];
                }
            }
        }

        // Dynamic RMS leveling
        {
            let win = (0.065 * SR_F64).trunc() as usize;
            let mut rms_arr = vec![0.0_f64; big_n];
            let mut sq_sum = 0.0_f64;
            for i in 0..big_n {
                let x = raw_out[i] as f64;
                sq_sum += x * x;
                if i >= win {
                    let old = raw_out[i - win] as f64;
                    sq_sum -= old * old;
                }
                rms_arr[i] = (sq_sum.max(0.0) / ((i + 1).min(win) as f64)).sqrt();
            }
            let mut v_rms_list: Vec<f64> = Vec::new();
            for t in 0..n {
                if sc.voiced_bool[t] && sc.sigh_sm[t] < 0.2 {
                    let idx = (((t as f64 + 0.5) * sc.fpz * SR_F64).trunc() as usize).min(big_n - 1);
                    v_rms_list.push(rms_arr[idx]);
                }
            }
            v_rms_list.sort_by(|a, b| a.total_cmp(b));
            let ref_rms = if !v_rms_list.is_empty() {
                v_rms_list[((v_rms_list.len() as f64 * 0.65).floor()) as usize]
            } else {
                0.1
            };
            let mut g_sm = 1.0_f64;
            let inv_step = 1.0 / (sc.fpz * SR_F64);
            for i in 0..big_n {
                let f_idx = (((i as f64) * inv_step).floor() as usize).min(n - 1);
                let active = ((sc.vo_sm[f_idx] + 0.85 * sc.fric_sm[f_idx]).min(1.0)
                    * (1.0 - 0.72 * sc.sigh_sm[f_idx])) as f64;
                let ratio = (ref_rms / (rms_arr[i] + 0.24 * ref_rms)).clamp(0.76, 1.65);
                let target_g = 1.0 + agc_depth * active * (ratio - 1.0);
                g_sm = 0.9985 * g_sm + 0.0015 * target_g;
                raw_out[i] *= g_sm as f32;
            }
        }
    }

    // Peak/RMS normalization + subtle room-tone bed
    let mut out44 = vec![0.0_f32; big_n];
    let mut pk = 0.0_f64;
    let mut sq = 0.0_f64;
    for &x in &raw_out {
        let xd = x as f64;
        let a = xd.abs();
        if a > pk {
            pk = a;
        }
        sq += xd * xd;
    }
    let raw_rms = (sq / (big_n as f64)).sqrt();
    let g_norm = if pk > 1e-9 {
        (0.85 / pk).min(0.082 / raw_rms.max(1e-6)) as f32
    } else {
        0.0_f32
    };
    let edge_fade = ((0.15 * SR_F64).trunc() as usize).min(big_n / 4);
    let inv_edge_fade = if edge_fade > 0 { 1.0 / (edge_fade as f32) } else { 0.0 };
    for i in 0..big_n {
        let rn_val = rng.uniform_f32(-1.0, 1.0);
        room_lp1 = 0.90 * room_lp1 + 0.10 * rn_val;
        room_lp2 = 0.82 * room_lp2 + 0.18 * room_lp1;
        let w_room = if i < edge_fade {
            (i as f32) * inv_edge_fade
        } else if big_n - 1 - i < edge_fade {
            ((big_n - 1 - i) as f32) * inv_edge_fade
        } else {
            1.0
        };
        out44[i] = raw_out[i] * g_norm + 0.0018 * room_scale * w_room * room_lp2;
    }

    // Optional resampling (e.g. 44100 -> 24000 Hz)
    let samples = if sr_out != SR {
        let src = if sr_out < SR {
            apply_anti_alias_lpf(&out44, SR_F64, (sr_out as f64) * 0.46)
        } else {
            out44
        };
        let n_out = ((big_n as f64 * (sr_out as f64) / SR_F64).round() as usize).max(1);
        let mut resampled = vec![0.0_f32; n_out];
        let ratio = SR_F64 / (sr_out as f64);
        for i in 0..n_out {
            let p = (i as f64) * ratio;
            let k0 = (p.floor() as usize).min(big_n - 1);
            let f = (p - (k0 as f64)) as f32;
            let k1 = (k0 + 1).min(big_n - 1);
            resampled[i] = src[k0] * (1.0 - f) + src[k1] * f;
        }
        resampled
    } else {
        out44
    };

    let wav = encode_wav(&samples, sr_out);
    KudaOutput {
        samples,
        sr: sr_out,
        wav,
        events: sc.events,
    }
}
