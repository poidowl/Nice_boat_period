//! 88.2 kHz 2x oversampled 4-branch Kelly-Lochbaum digital waveguide synthesizer
//! (`tokiko` Carbon v0.2.4 — Sakura Wood Traverso: Benade porous-wood 2-pole
//! harmonic bore, Coltman air-jet embouchure chiff, delayed flute vibrato,
//! chest/pharyngeal warmth, and 7-stage pre-tract glottal zipper allpass),
//! post-processing, and PCM-16 WAV encoder.

use std::f64::consts::PI as PI64;
use std::sync::OnceLock;

use super::rng::make_rng;
use super::score::{build_score, build_score_from_events, MoraEvent, Score, ScoreOptions, MAX_M, MN, MP, MS};

pub const SR: u32 = 44100;
const SR_F64: f64 = 44100.0;
const WG_SR: f64 = 88200.0;
const MAX_MP: usize = 8;

const LUT_N: usize = 2048;
const EXP_N: usize = 4096;
const EXP_SCALE: f64 = (EXP_N as f64) / 4.0;
const GZ_N: usize = 7;

struct StaticTables {
    cos_half_pi: [f64; LUT_N + 1],
    sin_pi: [f64; LUT_N + 1],
    exp_neg: [f64; EXP_N + 2],
    gz_b0: [f64; GZ_N],
    gz_b1: [f64; GZ_N],
    ap_b0: [f64; 20],
    ap_b1: [f64; 20],
    nasal_a: [f64; MN],
    nasal_k: [f64; MN - 1],
    nasal_j6_inv: f64,
    nos_rad_gain: f64,
    a_nos_const: f64,
}

fn static_tables() -> &'static StaticTables {
    static TABLES: OnceLock<StaticTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut cos_half_pi = [0.0_f64; LUT_N + 1];
        let mut sin_pi = [0.0_f64; LUT_N + 1];
        for i in 0..=LUT_N {
            let x = (i as f64) / (LUT_N as f64);
            cos_half_pi[i] = 0.5 * (1.0 - (PI64 * x).cos());
            sin_pi[i] = (PI64 * x).sin();
        }
        let mut exp_neg = [0.0_f64; EXP_N + 2];
        for (i, slot) in exp_neg.iter_mut().enumerate() {
            *slot = (-(i as f64) / EXP_SCALE).exp();
        }
        let mut gz_b0 = [0.0_f64; GZ_N];
        let mut gz_b1 = [0.0_f64; GZ_N];
        for s in 0..GZ_N {
            let fc = 880.0 * (4650.0_f64 / 880.0).powf((s as f64) / ((GZ_N - 1) as f64));
            let q = 1.40 + 0.35 * ((s % 2) as f64);
            let w0 = 2.0 * PI64 * fc / WG_SR;
            let alpha = w0.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            gz_b0[s] = (1.0 - alpha) / a0;
            gz_b1[s] = (-2.0 * w0.cos()) / a0;
        }
        let mut ap_b0 = [0.0_f64; 20];
        let mut ap_b1 = [0.0_f64; 20];
        for s in 0..20 {
            let fc = 650.0 * (5800.0_f64 / 650.0).powf((s as f64) / 19.0);
            let q = 1.5 + 0.6 * ((((s * 7) % 5) as f64) / 4.0);
            let w0 = 2.0 * PI64 * fc / SR_F64;
            let alpha = w0.sin() / (2.0 * q);
            let a0 = 1.0 + alpha;
            ap_b0[s] = (1.0 - alpha) / a0;
            ap_b1[s] = (-2.0 * w0.cos()) / a0;
        }
        let mut nasal_a = [0.0_f64; MN];
        for (q, slot) in nasal_a.iter_mut().enumerate() {
            *slot = if q < 4 {
                1.3
            } else if q < 11 {
                2.4
            } else if q < 17 {
                1.8
            } else {
                0.55
            };
        }
        let mut nasal_k = [0.0_f64; MN - 1];
        for q in 0..(MN - 1) {
            nasal_k[q] = (nasal_a[q] - nasal_a[q + 1]) / (nasal_a[q] + nasal_a[q + 1]);
        }
        let nasal_j6_inv = 2.0 / (nasal_a[6] + nasal_a[7] + 0.18);
        let nos_rad_gain = (nasal_a[MN - 1] / 3.0).sqrt() * 1.15;
        let a_nos_const = (-2.0 * PI64 * 5600.0 / WG_SR).exp();

        StaticTables {
            cos_half_pi,
            sin_pi,
            exp_neg,
            gz_b0,
            gz_b1,
            ap_b0,
            ap_b1,
            nasal_a,
            nasal_k,
            nasal_j6_inv,
            nos_rad_gain,
            a_nos_const,
        }
    })
}

/// Built-in voice presets matching `KUDA_PRESETS` / `KUDA_PRESET_LEGACY` in `kuda.mjs` (tokiko Carbon v0.2.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KudaPreset {
    /// `Neon` / legacy `kawaii`.
    Kawaii,
    /// `Carbon` (main v0.2.4 Sakura Wood Traverso voice) / `Astra` / legacy `clear`, `sakura`.
    Clear,
    /// Legacy `amae`.
    Amae,
    /// Legacy `genki`.
    Genki,
}

impl KudaPreset {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Neon" | "neon" | "kawaii" | "Kawaii" => Some(Self::Kawaii),
            "Carbon" | "carbon" | "Astra" | "astra" | "clear" | "Clear" | "sakura" | "Sakura" => {
                Some(Self::Clear)
            }
            "amae" | "Amae" => Some(Self::Amae),
            "genki" | "Genki" => Some(Self::Genki),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kawaii => "Neon",
            Self::Clear => "Carbon",
            Self::Amae => "amae",
            Self::Genki => "genki",
        }
    }

    pub fn defaults(self) -> PresetParams {
        let neon = PresetParams {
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
            epi_flare: 0.0,
            phar_open: 1.0,
            mp_len: MP,
            sin_on_nasal: false,
            wall_loss: 0.9980,
            cheek_loss: 0.9970,
            epi_loss: 0.9982,
            orifice_visc: 0.0,
            flesh_yield: 0.0,
            neck_rad: 0.0,
            thorax_rad: 0.0,
            rg_closed: 0.920,
            rg_open_drop: 0.130,
            oq_floor: 0.66,
            closure_sharpness: 1.0,
            return_time_scale: 1.0,
            chink_scale: 1.0,
            sync_asp: false,
            jitter_scale: 1.0,
            epi_sway: 0.0,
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
            flute_mode: 0.0,
            flute_bias: 0.12,
            flute_chiff: 0.0,
            flute_vib: 0.0,
            wood_pole: 0.0,
            visc_alpha: 0.50,
            room_scale: 1.0,
            vowel_contrast: 1.0,
            clear_artic: false,
            homorganic_lab: false,
        };
        match self {
            Self::Kawaii => neon,
            Self::Clear => PresetParams {
                smile: 0.57,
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
                thorax_rad: 0.039,
                rg_closed: 0.954,
                rg_open_drop: 0.140,
                rd_base: 1.40,
                rd_tail: 2.02,
                oq_floor: 0.68,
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
                mucosal_direct: 0.57,
                mucosal_drive: 0.23,
                mucosal_fb: 0.19,
                mucosal_cutoff_hz: 2480.0,
                mucosal_octave: 0.12,
                mucosal_third: 0.04,
                mucosal_attack_ms: 24.0,
                chest_body: 1.37,
                voice_attack_ms: 82.0,
                flute_mode: 0.88,
                flute_bias: 0.22,
                flute_chiff: 1.28,
                flute_vib: 0.86,
                wood_pole: 0.34,
                visc_alpha: 0.91,
                room_scale: 0.05,
                vowel_contrast: 1.02,
                clear_artic: true,
                homorganic_lab: true,
                ..neon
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
                ..neon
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
                ..neon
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
    pub epi_flare: f64,
    pub phar_open: f64,
    pub mp_len: usize,
    pub sin_on_nasal: bool,
    pub wall_loss: f64,
    pub cheek_loss: f64,
    pub epi_loss: f64,
    pub orifice_visc: f64,
    pub flesh_yield: f64,
    pub neck_rad: f64,
    pub thorax_rad: f64,
    pub rg_closed: f64,
    pub rg_open_drop: f64,
    pub oq_floor: f64,
    pub closure_sharpness: f64,
    pub return_time_scale: f64,
    pub chink_scale: f64,
    pub sync_asp: bool,
    pub jitter_scale: f64,
    pub epi_sway: f64,
    pub accent_lung: f64,
    pub agc_depth: f64,
    pub mucosal_ring: bool,
    pub mucosal_detune: f64,
    pub mucosal_direct: f64,
    pub mucosal_drive: f64,
    pub mucosal_fb: f64,
    pub mucosal_cutoff_hz: f64,
    pub mucosal_octave: f64,
    pub mucosal_third: f64,
    pub mucosal_attack_ms: f64,
    pub chest_body: f64,
    pub voice_attack_ms: f64,
    pub flute_mode: f64,
    pub flute_bias: f64,
    pub flute_chiff: f64,
    pub flute_vib: f64,
    pub wood_pole: f64,
    pub visc_alpha: f64,
    pub room_scale: f64,
    pub vowel_contrast: f64,
    pub clear_artic: bool,
    pub homorganic_lab: bool,
}

/// Synthesis options for [`synth_kuda`].
#[derive(Clone, Debug)]
pub struct KudaOptions {
    /// Only enabled at the station MC boundary. Other callers retain native KUDA.
    pub talk_mc: bool,
    pub astra_rings: bool,
    pub preset: KudaPreset,
    pub sr_out: u32,
    pub seed: i64,
    pub flat_hz: Option<f64>,
    pub uta_hz: Option<Vec<f64>>,
    pub uta_portamento_sec: f64,
    pub flat_timing: bool,
    pub bern_s: f64,
    pub pau_s: f64,
    pub initial_lung: f64,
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
    pub epi_flare: Option<f64>,
    pub phar_open: Option<f64>,
    pub mp_len: Option<usize>,
    pub sin_on_nasal: Option<bool>,
    pub wall_loss: Option<f64>,
    pub cheek_loss: Option<f64>,
    pub epi_loss: Option<f64>,
    pub orifice_visc: Option<f64>,
    pub flesh_yield: Option<f64>,
    pub neck_rad: Option<f64>,
    pub thorax_rad: Option<f64>,
    pub rg_closed: Option<f64>,
    pub rg_open_drop: Option<f64>,
    pub oq_floor: Option<f64>,
    pub closure_sharpness: Option<f64>,
    pub return_time_scale: Option<f64>,
    pub chink_scale: Option<f64>,
    pub sync_asp: Option<bool>,
    pub jitter_scale: Option<f64>,
    pub epi_sway: Option<f64>,
    pub accent_lung: Option<f64>,
    pub agc_depth: Option<f64>,
    pub mucosal_ring: Option<bool>,
    pub mucosal_detune: Option<f64>,
    pub mucosal_direct: Option<f64>,
    pub mucosal_drive: Option<f64>,
    pub mucosal_fb: Option<f64>,
    pub mucosal_cutoff_hz: Option<f64>,
    pub mucosal_octave: Option<f64>,
    pub mucosal_third: Option<f64>,
    pub mucosal_attack_ms: Option<f64>,
    pub chest_body: Option<f64>,
    pub voice_attack_ms: Option<f64>,
    pub flute_mode: Option<f64>,
    pub flute_bias: Option<f64>,
    pub flute_chiff: Option<f64>,
    pub flute_vib: Option<f64>,
    pub wood_pole: Option<f64>,
    pub visc_alpha: Option<f64>,
    pub room_scale: Option<f64>,
    pub vowel_contrast: Option<f64>,
    pub clear_artic: Option<bool>,
    pub homorganic_lab: Option<bool>,
    pub manzai_artic: Option<bool>,
    pub tract_scale: Option<f64>,
}

impl Default for KudaOptions {
    fn default() -> Self {
        Self {
            astra_rings: false,
            talk_mc: false,
            preset: KudaPreset::Clear,
            sr_out: 24000,
            seed: 2024,
            flat_hz: None,
            uta_hz: None,
            uta_portamento_sec: 0.035,
            flat_timing: false,
            bern_s: 3.58,
            pau_s: 0.24,
            initial_lung: 0.94,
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
            epi_flare: None,
            phar_open: None,
            mp_len: None,
            sin_on_nasal: None,
            wall_loss: None,
            cheek_loss: None,
            epi_loss: None,
            orifice_visc: None,
            flesh_yield: None,
            neck_rad: None,
            thorax_rad: None,
            rg_closed: None,
            rg_open_drop: None,
            oq_floor: None,
            closure_sharpness: None,
            return_time_scale: None,
            chink_scale: None,
            sync_asp: None,
            jitter_scale: None,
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
            flute_mode: None,
            flute_bias: None,
            flute_chiff: None,
            flute_vib: None,
            wood_pole: None,
            visc_alpha: None,
            room_scale: None,
            vowel_contrast: None,
            clear_artic: None,
            homorganic_lab: None,
            manzai_artic: None,
            tract_scale: None,
        }
    }
}

/// Output of [`synth_kuda`].
#[derive(Clone, Debug)]
pub struct KudaOutput {
    pub voice_route: &'static str,
    pub samples: Vec<f32>,
    pub sr: u32,
    pub wav: Vec<u8>,
    pub events: Vec<MoraEvent>,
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
    let nb0 = b0 / a0;
    let nb1 = b1 / a0;
    let nb2 = b2 / a0;
    let na1 = a1 / a0;
    let na2 = a2 / a0;

    let mut cur = buf.to_vec();
    for _stage in 0..2 {
        let mut x1 = 0.0_f64;
        let mut x2 = 0.0_f64;
        let mut y1 = 0.0_f64;
        let mut y2 = 0.0_f64;
        for sample in &mut cur {
            let x0 = *sample as f64;
            let y0 = nb0 * x0 + nb1 * x1 + nb2 * x2 - na1 * y1 - na2 * y2;
            x2 = x1;
            x1 = x0;
            y2 = y1;
            y1 = y0;
            *sample = y0 as f32;
        }
    }
    cur
}

/// RAII guard that enables Flush-To-Zero (FTZ) and Denormals-Are-Zero (DAZ)
/// on x86_64 for the duration of waveguide synthesis, preventing 100-cycle
/// x86 microcode stalls when waveguide/IIR states decay during silence.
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

#[inline(always)]
fn lookup_exp_neg(tbl: &[f64; EXP_N + 2], x_e: f64) -> f64 {
    if x_e < (EXP_N as f64) {
        let idx = x_e as usize;
        let frac = x_e - (idx as f64);
        tbl[idx] + (tbl[idx + 1] - tbl[idx]) * frac
    } else {
        (-x_e / EXP_SCALE).exp()
    }
}

fn build_closure_lut(exp_val: f64) -> [f64; LUT_N + 1] {
    let e = (exp_val * 10000.0).round() / 10000.0;
    let mut lut = [0.0_f64; LUT_N + 1];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = 1.0 - ((i as f64) / (LUT_N as f64)).powf(e);
    }
    lut
}

fn run_allpass_group4(
    raw_out: &mut [f32],
    b0: &[f64; 20],
    b1: &[f64; 20],
    base: usize,
    with_dc: bool,
) {
    let c0 = b0[base];
    let d0 = b1[base];
    let c1 = b0[base + 1];
    let d1 = b1[base + 1];
    let c2 = b0[base + 2];
    let d2 = b1[base + 2];
    let c3 = b0[base + 3];
    let d3 = b1[base + 3];
    let mut dc_x = 0.0_f64;
    let mut dc_y = 0.0_f64;
    let (mut x0_1, mut x0_2, mut y0_1, mut y0_2) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut x1_1, mut x1_2, mut y1_1, mut y1_2) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut x2_1, mut x2_2, mut y2_1, mut y2_2) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut x3_1, mut x3_2, mut y3_1, mut y3_2) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let dc_on = if with_dc { 1.0 } else { 0.0 };
    for s in raw_out.iter_mut() {
        let rx = *s as f64;
        let dc_val = rx - dc_x + 0.993 * dc_y;
        dc_x = rx;
        dc_y = dc_val;
        let v0 = rx + dc_on * (dc_val - rx);
        let v1 = c0 * (v0 - y0_2) + d0 * (x0_1 - y0_1) + x0_2;
        x0_2 = x0_1;
        x0_1 = v0;
        y0_2 = y0_1;
        y0_1 = v1;
        let v2 = c1 * (v1 - y1_2) + d1 * (x1_1 - y1_1) + x1_2;
        x1_2 = x1_1;
        x1_1 = v1;
        y1_2 = y1_1;
        y1_1 = v2;
        let v3 = c2 * (v2 - y2_2) + d2 * (x2_1 - y2_1) + x2_2;
        x2_2 = x2_1;
        x2_1 = v2;
        y2_2 = y2_1;
        y2_1 = v3;
        let v4 = c3 * (v3 - y3_2) + d3 * (x3_1 - y3_1) + x3_2;
        x3_2 = x3_1;
        x3_1 = v3;
        y3_2 = y3_1;
        y3_1 = v4;
        *s = v4 as f32;
    }
}

fn score_options(opts: &KudaOptions) -> ScoreOptions {
    let p = opts.preset.defaults();
    ScoreOptions {
        rate: opts.rate.unwrap_or(p.rate),
        pau_s: opts.pau_s,
        flat_hz: opts.flat_hz,
        uta_hz: opts.uta_hz.clone(),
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
        epi_flare: opts.epi_flare.unwrap_or(p.epi_flare),
        phar_open: opts.phar_open.unwrap_or(p.phar_open),
        vowel_contrast: opts.vowel_contrast.unwrap_or(p.vowel_contrast),
        chink_scale: opts.chink_scale.unwrap_or(p.chink_scale),
        epi_sway: opts.epi_sway.unwrap_or(p.epi_sway),
        accent_lung: opts.accent_lung.unwrap_or(p.accent_lung),
        flute_vib: opts.flute_vib.unwrap_or(p.flute_vib),
        clear_artic: opts.clear_artic.unwrap_or(p.clear_artic),
        homorganic_lab: opts.homorganic_lab.unwrap_or(p.homorganic_lab),
        manzai_artic: opts.manzai_artic.unwrap_or(false),
        initial_lung: opts.initial_lung,
    }
}

/// Synthesize Japanese speech waveform and WAV buffer from text (`tokiko` Carbon v0.2.4).
pub fn synth_kuda(text: &str, opts: &KudaOptions) -> KudaOutput {
    let mut sc = build_score(text, &score_options(opts));
    if opts.astra_rings {
        rings(&mut sc, opts.seed);
    }
    synth_kuda_from_score(text, sc, opts, None)
}

/// Physical 4-branch Kelly-Lochbaum waveguide synthesis for `solo::duo` (`Mac / Summit` & `PC / Summit`),
/// locked 1-to-1 to `solo.rs`'s exact `MoraEvent` timeline and Yasukiyo Keihan horizontal terrace F0 contour,
/// with anatomical vocal-tract length scaling (`Mac`: 244 Hz / 0.96x open Kansai tract, `PC`: 162 Hz / 0.87x 14.1cm baritone tract).
pub fn render_duo_waveguide(
    events: &[MoraEvent],
    summit_rows: &[[u8; 52]],
    target_n_24k: usize,
    is_pc: bool,
    rate: f64,
    seed: i64,
) -> Option<Vec<f32>> {
    render_duo_waveguide_role(events, summit_rows, target_n_24k, if is_pc { 1 } else { 0 }, rate, seed)
}

pub fn render_mc_waveguide(
    events: &[MoraEvent],
    summit_rows: &[[u8; 52]],
    target_n_24k: usize,
) -> Option<Vec<f32>> {
    render_duo_waveguide_role(events, summit_rows, target_n_24k, 2, 1.0, 2026)
}

fn render_duo_waveguide_role(
    events: &[MoraEvent],
    summit_rows: &[[u8; 52]],
    target_n_24k: usize,
    role_id: u8,
    rate: f64,
    seed: i64,
) -> Option<Vec<f32>> {
    let is_pc = role_id == 1;
    let is_mc = role_id == 2;
    if events.is_empty() || summit_rows.is_empty() || target_n_24k == 0 {
        return None;
    }
    let rows_len = summit_rows.len();
    let total_t = (rows_len as f64) * 0.01;
    let n_200 = rows_len * 2;
    let default_hz = if is_pc { 164.0 } else if is_mc { 236.0 } else { 246.0 };
    let shift_mult = if is_mc { 0.82 } else { 2.0_f64.powf((if is_pc { 0.25 } else { 0.20 }) / 12.0) };

    // Extract 100 Hz Yasukiyo Keihan F0 from `summit_rows` and interpolate smoothly across unvoiced gaps
    let raw_100: Vec<f64> = summit_rows
        .iter()
        .map(|r| (u16::from_le_bytes([r[0], r[1]]) as f64 / 32.0) * shift_mult)
        .collect();
    let mut filled_100 = vec![default_hz; rows_len];
    let first_voiced = raw_100.iter().copied().find(|&f| f > 60.0).unwrap_or(default_hz);
    let mut last_f = first_voiced;
    for i in 0..rows_len {
        if raw_100[i] > 60.0 {
            last_f = raw_100[i].clamp(75.0, 560.0);
            filled_100[i] = last_f;
        } else {
            let next_f = raw_100[i + 1..].iter().copied().find(|&f| f > 60.0).unwrap_or(last_f);
            filled_100[i] = 0.5 * (last_f + next_f);
        }
    }
    let mut f0_200 = vec![default_hz; n_200 + 2];
    for t in 0..(n_200 + 2) {
        let pos = ((t as f64 + 0.5) * 0.5 - 0.5).clamp(0.0, (rows_len - 1) as f64);
        let i0 = pos as usize;
        let i1 = (i0 + 1).min(rows_len - 1);
        let u = pos - (i0 as f64);
        f0_200[t] = filled_100[i0] + (filled_100[i1] - filled_100[i0]) * u;
    }

    let rate_inv = (1.0 / rate.clamp(0.72, 1.85)).clamp(0.54, 1.40);
    let mut k_opts = KudaOptions {
        preset: KudaPreset::Kawaii,
        sr_out: 24_000,
        seed: seed.max(1),
        hz: Some(default_hz),
        rate: Some(rate_inv),
        scoop: Some(0.0), // solo.rs already provides exact Keihan/question F0 contour
        sin_on_nasal: Some(false),
        mucosal_ring: Some(false),
        voice_attack_ms: Some(0.0),
        flute_mode: Some(0.0),
        flute_chiff: Some(0.0),
        flute_vib: Some(0.0),
        wood_pole: Some(0.0),
        room_scale: Some(0.0), // zero room hiss -> dead-silent sokuon `Q` valleys
        agc_depth: Some(0.20),
        sync_asp: Some(true),
        vowel_contrast: Some(1.03),
        clear_artic: Some(false),
        homorganic_lab: Some(false),
        manzai_artic: Some(true),
        ..Default::default()
    };
    if is_mc {
        // MC (着替えぬくみ / 司会): 232-240 Hz warm broadcast announcer tract (`tract_scale = 0.94`)
        k_opts.tract_scale = Some(0.94);
        k_opts.smile = Some(0.52);
        k_opts.epi_len = Some(5);
        k_opts.epi_area = Some(0.31);
        k_opts.phar_open = Some(1.24);
        k_opts.mp_len = Some(4);
        k_opts.wall_loss = Some(0.9988);
        k_opts.cheek_loss = Some(0.9982);
        k_opts.epi_loss = Some(0.9988);
        k_opts.flesh_yield = Some(0.05);
        k_opts.neck_rad = Some(0.045);
        k_opts.rg_closed = Some(0.940);
        k_opts.rg_open_drop = Some(0.136);
        k_opts.rd_base = Some(1.30);
        k_opts.rd_tail = Some(1.94);
        k_opts.oq_floor = Some(0.63);
        k_opts.closure_sharpness = Some(1.45);
        k_opts.return_time_scale = Some(0.84);
        k_opts.chink_scale = Some(0.42);
        k_opts.asp = Some(0.020);
        k_opts.asp_mid = Some(0.075);
        k_opts.jitter_scale = Some(0.30);
        k_opts.epi_sway = Some(0.028);
        k_opts.accent_lung = Some(0.075);
        k_opts.chest_body = Some(0.65);
        k_opts.visc_alpha = Some(0.72);
    } else if is_pc {
        // PC (ロボアンカ): 162-164 Hz baritone + 0.87x tract_scale (~14.1 cm vocal tract) + rich chest resonance
        k_opts.tract_scale = Some(0.87);
        k_opts.smile = Some(0.42);
        k_opts.epi_len = Some(5);
        k_opts.epi_area = Some(0.33);
        k_opts.phar_open = Some(1.18);
        k_opts.mp_len = Some(4);
        k_opts.wall_loss = Some(0.9984);
        k_opts.cheek_loss = Some(0.9975);
        k_opts.epi_loss = Some(0.9985);
        k_opts.flesh_yield = Some(0.04);
        k_opts.neck_rad = Some(0.035);
        k_opts.rg_closed = Some(0.932);
        k_opts.rg_open_drop = Some(0.134);
        k_opts.rd_base = Some(1.26);
        k_opts.rd_tail = Some(1.90);
        k_opts.oq_floor = Some(0.62);
        k_opts.closure_sharpness = Some(1.38);
        k_opts.return_time_scale = Some(0.86);
        k_opts.chink_scale = Some(0.52);
        k_opts.asp = Some(0.022);
        k_opts.asp_mid = Some(0.088);
        k_opts.jitter_scale = Some(0.38);
        k_opts.epi_sway = Some(0.030);
        k_opts.accent_lung = Some(0.065);
        k_opts.chest_body = Some(0.95);
        k_opts.visc_alpha = Some(0.68);
    } else {
        // Mac (丸三つぬくみ): 244-246 Hz grounded Kansai register + 0.96x tract_scale (~12.8 cm crisp stage tract)
        k_opts.tract_scale = Some(0.96);
        k_opts.smile = Some(0.54);
        k_opts.epi_len = Some(4);
        k_opts.epi_area = Some(0.33);
        k_opts.phar_open = Some(1.08);
        k_opts.mp_len = Some(3);
        k_opts.wall_loss = Some(0.9982);
        k_opts.cheek_loss = Some(0.9973);
        k_opts.epi_loss = Some(0.9984);
        k_opts.flesh_yield = Some(0.03);
        k_opts.neck_rad = Some(0.020);
        k_opts.rg_closed = Some(0.928);
        k_opts.rg_open_drop = Some(0.132);
        k_opts.rd_base = Some(1.32);
        k_opts.rd_tail = Some(1.98);
        k_opts.oq_floor = Some(0.64);
        k_opts.closure_sharpness = Some(1.30);
        k_opts.return_time_scale = Some(0.90);
        k_opts.chink_scale = Some(0.58);
        k_opts.asp = Some(0.024);
        k_opts.asp_mid = Some(0.095);
        k_opts.jitter_scale = Some(0.45);
        k_opts.epi_sway = Some(0.038);
        k_opts.accent_lung = Some(0.065);
        k_opts.chest_body = Some(0.35);
        k_opts.visc_alpha = Some(0.64);
    }

    const WARM_S: f64 = 0.22;
    const TAIL_S: f64 = 0.12;
    const WARM_200: usize = 44; // 0.22s @ 200Hz
    const TAIL_200: usize = 24; // 0.12s @ 200Hz
    let mut shifted_events = events.to_vec();
    for ev in &mut shifted_events {
        ev.a += WARM_S;
        ev.c_end += WARM_S;
        ev.e += WARM_S;
    }
    let mut padded_f0 = Vec::with_capacity(WARM_200 + f0_200.len() + TAIL_200);
    let f_head = f0_200.first().copied().unwrap_or(default_hz);
    let f_tail = f0_200.last().copied().unwrap_or(default_hz);
    padded_f0.extend(std::iter::repeat_n(f_head, WARM_200));
    padded_f0.extend_from_slice(&f0_200);
    padded_f0.extend(std::iter::repeat_n(f_tail, TAIL_200));
    let f0_200_sm = super::score::smooth1(&padded_f0, 28.0);

    let warm_24k = (WARM_S * 24_000.0).round() as usize;
    let tail_24k = (TAIL_S * 24_000.0).round() as usize;
    let total_24k = warm_24k + target_n_24k + tail_24k;
    let sc_opts = score_options(&k_opts);
    let sc = build_score_from_events(shifted_events, total_t + WARM_S + TAIL_S, &f0_200_sm, &sc_opts);
    let out = synth_kuda_from_score("", sc, &k_opts, Some(total_24k));
    if out.samples.len() >= warm_24k + target_n_24k {
        let mut sliced = out.samples[warm_24k..warm_24k + target_n_24k].to_vec();
        let sr = 24_000.0_f64;
        // Cleanly damp residual allpass/tract ring inside Pau (`、`) pockets and pre/post silence
        // with smooth raised-cosine ramps so comma breath pockets stay quiet (< -43 dBFS) without clicks.
        let mut rest_spans: Vec<(f64, f64)> = Vec::new();
        for ev in events {
            if ev.kind == super::text::MoraKind::Pau && (ev.e - ev.a) > 0.024 {
                rest_spans.push((ev.a, ev.e));
            }
        }
        for w in events.windows(2) {
            if w[0].kind != super::text::MoraKind::Pau
                && w[1].kind != super::text::MoraKind::Pau
                && (w[1].a - w[0].e) > 0.030
            {
                rest_spans.push(((w[0].e - 0.014).max(w[0].c_end + 0.020), w[1].a));
            }
        }
        for (ra, re) in rest_spans {
            let i0 = ((ra.max(0.0) * sr).round() as usize).min(sliced.len());
            let i1 = ((re.max(0.0) * sr).round() as usize).min(sliced.len());
            if i1 <= i0 {
                continue;
            }
            let fi = ((0.008 * sr).round() as usize).min((i1 - i0) / 3);
            let fo = ((0.005 * sr).round() as usize).min((i1 - i0) / 3);
            for idx in i0..i1 {
                let g = if idx < i0 + fi && fi > 0 {
                    0.5 * (1.0 + (PI64 * ((idx - i0) as f64) / (fi as f64)).cos())
                } else if idx + fo > i1 && fo > 0 {
                    0.5 * (1.0 + (PI64 * ((i1 - idx) as f64) / (fo as f64)).cos())
                } else {
                    0.0
                };
                sliced[idx] = ((sliced[idx] as f64) * g) as f32;
            }
        }
        if let (Some(first_ev), Some(last_ev)) = (
            events.iter().find(|e| e.kind != super::text::MoraKind::Pau),
            events.iter().rev().find(|e| e.kind != super::text::MoraKind::Pau),
        ) {
            let head_end = (((first_ev.a - 0.006).max(0.0) * sr).round() as usize).min(sliced.len());
            let head_fade = ((0.008 * sr).round() as usize).min(sliced.len().saturating_sub(head_end));
            for sample in &mut sliced[..head_end] {
                *sample = 0.0;
            }
            for k in 0..head_fade {
                let w = 0.5 * (1.0 - (PI64 * (k as f64) / (head_fade.max(1) as f64)).cos());
                sliced[head_end + k] = ((sliced[head_end + k] as f64) * w) as f32;
            }
            let tail_start = (((last_ev.e + 0.016) * sr).round() as usize).min(sliced.len());
            let tail_fade = ((0.012 * sr).round() as usize).min(sliced.len().saturating_sub(tail_start));
            for k in 0..tail_fade {
                let w = 0.5 * (1.0 + (PI64 * (k as f64) / (tail_fade.max(1) as f64)).cos());
                sliced[tail_start + k] = ((sliced[tail_start + k] as f64) * w) as f32;
            }
            for sample in &mut sliced[(tail_start + tail_fade)..] {
                *sample = 0.0;
            }
        }
        Some(sliced)
    } else {
        None
    }
}

fn synth_kuda_from_score(
    text: &str,
    sc: Score,
    opts: &KudaOptions,
    exact_out_len: Option<usize>,
) -> KudaOutput {
    let _ftz_guard = ScopedFlushDenormals::new();
    let tbl = static_tables();
    let p = opts.preset.defaults();

    let asp = opts.asp.unwrap_or(p.asp);
    let asp_mid = opts.asp_mid.unwrap_or(p.asp_mid);
    let bern_s = opts.bern_s;
    let closure_sharpness = opts.closure_sharpness.unwrap_or(p.closure_sharpness);
    let closure_exponent = bern_s * closure_sharpness;
    let return_time_scale = opts.return_time_scale.unwrap_or(p.return_time_scale);
    let mp_len = opts.mp_len.unwrap_or(p.mp_len).clamp(1, MAX_MP);
    let sin_on_nasal = opts.sin_on_nasal.unwrap_or(p.sin_on_nasal);
    let wall_loss = opts.wall_loss.unwrap_or(p.wall_loss);
    let cheek_loss = opts.cheek_loss.unwrap_or(p.cheek_loss);
    let epi_loss = opts.epi_loss.unwrap_or(p.epi_loss);
    let orifice_visc = opts.orifice_visc.unwrap_or(p.orifice_visc);
    let flesh_yield = opts.flesh_yield.unwrap_or(p.flesh_yield);
    let neck_rad = opts.neck_rad.unwrap_or(p.neck_rad);
    let thorax_rad = opts.thorax_rad.unwrap_or(p.thorax_rad);
    let rg_closed = opts.rg_closed.unwrap_or(p.rg_closed);
    let rg_open_drop = opts.rg_open_drop.unwrap_or(p.rg_open_drop);
    let oq_floor = opts.oq_floor.unwrap_or(p.oq_floor);
    let sync_asp = opts.sync_asp.unwrap_or(p.sync_asp);
    let jitter_scale = opts.jitter_scale.unwrap_or(p.jitter_scale);
    let agc_depth = opts.agc_depth.unwrap_or(p.agc_depth);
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
    let voice_attack_ms = opts.voice_attack_ms.unwrap_or(p.voice_attack_ms);
    let flute_mode = opts.flute_mode.unwrap_or(p.flute_mode);
    let flute_bias = opts.flute_bias.unwrap_or(p.flute_bias);
    let flute_chiff = opts.flute_chiff.unwrap_or(p.flute_chiff);
    let wood_pole = opts.wood_pole.unwrap_or(p.wood_pole);
    let visc_alpha = opts.visc_alpha.unwrap_or(p.visc_alpha);
    let one_minus_visc = 1.0 - visc_alpha;
    let room_scale = opts.room_scale.unwrap_or(p.room_scale);
    let clear_artic = opts.clear_artic.unwrap_or(p.clear_artic);
    let sr_out = opts.sr_out;

    let t_scale = opts.tract_scale.unwrap_or(1.0).clamp(0.75, 1.20);
    let sr_int = if (t_scale - 1.0).abs() < 1e-6 {
        SR_F64
    } else {
        (SR_F64 * t_scale).round()
    };
    let wg_sr = 2.0 * sr_int;
    let n = sc.n;
    let m_cur = sc.m_cur;
    let extra_epi = sc.epi_len - 4;
    let pir_j = sc.pir_j;
    let vel_j = sc.vel_j;
    let sin_j = sc.sin_j;
    let big_n = ((n as f64 * sc.fpz * sr_int).trunc() as usize).max(1);

    let closure_lut = build_closure_lut(closure_exponent);
    let mut rng = make_rng(opts.seed);

    let mut r_buf = [0.0_f64; MAX_M];
    let mut l_buf = [0.0_f64; MAX_M];
    let mut rn_buf = [0.0_f64; MAX_M];
    let mut ln_buf = [0.0_f64; MAX_M];
    let (mut r, mut rn) = (&mut r_buf, &mut rn_buf);
    let (mut l, mut ln) = (&mut l_buf, &mut ln_buf);

    let mut nr_buf = [0.0_f64; MN];
    let mut nl_buf = [0.0_f64; MN];
    let mut nrn_buf = [0.0_f64; MN];
    let mut nln_buf = [0.0_f64; MN];
    let (mut nr, mut nrn) = (&mut nr_buf, &mut nrn_buf);
    let (mut nl, mut nln) = (&mut nl_buf, &mut nln_buf);

    const SIN_DELAY_LEN: usize = 2 * MS - 1;
    let mut sin_ring = [0.0_f64; SIN_DELAY_LEN];
    let mut sin_idx = 0usize;
    let sin_round_gain = 0.992_f64.powi(SIN_DELAY_LEN as i32) * 0.90;

    let pir_delay_len = 2 * mp_len - 1;
    let mut pir_ring = [0.0_f64; 2 * MAX_MP];
    let mut pir_idx = 0usize;
    let p_step: f64 = if mp_len == 5 {
        0.935
    } else if mp_len > 3 {
        0.965
    } else {
        0.95
    };
    let p_end: f64 = if mp_len == 5 {
        0.12
    } else if mp_len > 3 {
        0.88
    } else {
        0.85
    };
    let pir_round_gain = p_step.powi(pir_delay_len as i32) * p_end;
    let pir_mouth = if mp_len == 5 { 0.008 } else { 0.25 };

    let mut a_cur = [0.0_f64; MAX_M];
    let mut d_a = [0.0_f64; MAX_M];
    let mut k = [0.0_f64; MAX_M];
    let mut k_base = [0.0_f64; MAX_M];
    let mut dk = [0.0_f64; MAX_M];
    let mut sec_loss = [wall_loss; MAX_M];
    let mut cyc_r = [0.0_f64; 10];

    let mut ph = 0.0_f64;
    let mut lp_ret1 = 0.0_f64;
    let mut lp_ret2 = 0.0_f64;
    let mut cyc_jit = 0.0_f64;
    let mut cyc_shim = 0.0_f64;
    let mut cyc_muc = 0.0_f64;
    let mut cyc_tp = 0.0_f64;
    let mut rad_lip_state = 0.0_f64;
    let mut rad_nos_state = 0.0_f64;
    let mut nasal_wake = 0_i32;
    let mut visc_lp1 = 0.0_f64;
    let mut visc_lp2 = 0.0_f64;
    let mut hp1 = 0.0_f64;
    let mut hp2 = 0.0_f64;
    let mut lp_a1 = 0.0_f64;
    let mut lp_a2 = 0.0_f64;
    let mut w_prev = 0.0_f64;
    let mut hp1_prev = 0.0_f64;
    let mut m_hp = 0.0_f64;
    let mut m_w_prev = 0.0_f64;
    let mut m_lp1 = 0.0_f64;
    let mut m_lp2 = 0.0_f64;
    let mut m_lp3 = 0.0_f64;
    let mut f_lp4 = 0.0_f64;
    let mut f_lp5 = 0.0_f64;
    let mut muc_lp2 = 0.0_f64;
    let mut p_oral = 0.0_f64;
    let (mut s_h1, mut s_h2, mut s_h3, mut s_w0, mut s_w1, mut s_w2, mut s_l1, mut s_l2) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut p_h1, mut p_h2, mut p_h3, mut p_w0, mut p_w1, mut p_w2, mut p_l1, mut p_l2) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut b_hp, mut b_w_prev, mut b_lp1, mut b_lp2) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut wall_lp1, mut wall_lp2) = (0.0_f64, 0.0_f64);

    let (mut thx_y1, mut thx_y2) = (0.0_f64, 0.0_f64);
    let thx_w0 = 2.0 * PI64 * 138.0 / wg_sr;
    let thx_r = (-thx_w0 / 2.4).exp();
    let thx_a1 = 2.0 * thx_r * thx_w0.cos();
    let thx_a2 = -thx_r * thx_r;
    let thx_gain = (1.0 - thx_r) * (1.0 - 2.0 * thx_r * (2.0 * thx_w0).cos() + thx_r * thx_r).sqrt();

    let (mut flesh_phar, mut flesh_oral, mut flesh_sub_ph, mut flesh_sub_or) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);

    let nasal_loss = if sin_on_nasal { 0.9780 } else { 0.9920 };
    let frame_step_inv = 1.0 / (sc.fpz * sr_int);
    let a_nos_const = if (sr_int - SR_F64).abs() < 1e-6 {
        tbl.a_nos_const
    } else {
        (-2.0 * PI64 * 5600.0 / wg_sr).exp()
    };
    let one_minus_a_nos = 1.0 - a_nos_const;
    let two_pi_over_wg = -2.0 * PI64 / wg_sr;

    let mut muc_buf = vec![0.0_f64; 4096];
    let mut gz_x1 = [0.0_f64; GZ_N];
    let mut gz_x2 = [0.0_f64; GZ_N];
    let mut gz_y1 = [0.0_f64; GZ_N];
    let mut gz_y2 = [0.0_f64; GZ_N];
    let mut muc_write = 0usize;
    let mut muc_last = 0.0_f64;
    let mut muc_lp = 0.0_f64;
    let mut muc_exc_env = 0.0_f64;
    let mut muc_delay_sm = 0.0_f64;
    let muc_alpha = if mucosal_ring {
        1.0 - (-2.0 * PI64 * mucosal_cutoff_hz / wg_sr).exp()
    } else {
        0.0
    };
    let muc_filter_delay = if mucosal_ring {
        (0.15 + (1.0 - muc_alpha) / muc_alpha.max(0.08)).min(12.0)
    } else {
        0.0
    };
    let muc_exc_rise = if mucosal_attack_ms > 0.0 {
        1.0 / (mucosal_attack_ms * 0.001 * wg_sr)
    } else {
        1.0
    };
    let mut body_low = 0.0_f64;
    let body_alpha = if chest_body > 0.0 {
        1.0 - (-2.0 * PI64 * 385.0 / wg_sr).exp()
    } else {
        0.0
    };
    let mut attack_phase = if voice_attack_ms > 0.0 { 0.0 } else { 1.0 };
    let attack_rise = if voice_attack_ms > 0.0 {
        1.0 / (voice_attack_ms * 0.001 * wg_sr)
    } else {
        1.0
    };

    let mut cur_f0_idx: isize = -1;
    let mut sharp_tract = true;
    let (mut f0_base, mut df0) = (0.0_f64, 0.0_f64);
    let (mut vo_base, mut dvo) = (0.0_f64, 0.0_f64);
    let (mut rd_base_v, mut drd) = (0.0_f64, 0.0_f64);
    let (mut chink_base, mut dchink) = (0.0_f64, 0.0_f64);
    let (mut p_lung_base, mut dp_lung) = (0.0_f64, 0.0_f64);
    let (mut vel_base, mut dvel) = (0.0_f64, 0.0_f64);
    let (mut sib_alv_base, mut dsib_alv) = (0.0_f64, 0.0_f64);
    let (mut sib_pal_base, mut dsib_pal) = (0.0_f64, 0.0_f64);
    let (mut broad_base, mut dbroad) = (0.0_f64, 0.0_f64);
    let (mut glot_base, mut dglot) = (0.0_f64, 0.0_f64);
    let (mut burst_base, mut dburst) = (0.0_f64, 0.0_f64);
    let (mut lab_pop_base, mut dlab_pop) = (0.0_f64, 0.0_f64);
    let (mut stop_base, mut dstop) = (0.0_f64, 0.0_f64);
    let (mut sigh_base, mut dsigh) = (0.0_f64, 0.0_f64);
    let mut f_j: i32 = 0;
    let (mut a_r_base, mut da_r) = (0.0_f64, 0.0_f64);
    let (mut lip_gain_base, mut dlip_gain) = (0.0_f64, 0.0_f64);

    let j_split_phar = 10 + extra_epi;
    let j_split_oral = 24 + extra_epi;
    let j_burst_front = (27 + extra_epi) as i32;
    let j_flesh_ph = 8 + extra_epi;
    let j_flesh_or = 20 + extra_epi;
    let j_wall_ph = 5 + extra_epi;

    let mut raw_out = vec![0.0_f32; big_n];

    for (i, out_slot) in raw_out.iter_mut().enumerate() {
        let f_pos = (i as f64) * frame_step_inv;
        let f0_idx = (f_pos as usize).min(n - 1);
        let frac = f_pos - (f0_idx as f64);

        if (f0_idx as isize) != cur_f0_idx {
            cur_f0_idx = f0_idx as isize;
            let f1_idx = if f0_idx + 1 < n { f0_idx + 1 } else { n - 1 };
            let row0 = &sc.a_tr[f0_idx];
            let row1 = &sc.a_tr[f1_idx];
            sharp_tract = false;
            for j in 0..m_cur {
                let a0 = row0[j];
                let a1 = row1[j];
                let diff = a1 - a0;
                d_a[j] = diff;
                if diff.abs() > 0.10 * (a0 + a1) || a0 < 0.08 || a1 < 0.08 {
                    sharp_tract = true;
                }
            }
            if !sharp_tract {
                for j in 0..(m_cur - 1) {
                    let a0a = row0[j];
                    let a0b = row0[j + 1];
                    let a1a = row1[j];
                    let a1b = row1[j + 1];
                    let k0 = (a0a - a0b) / (a0a + a0b);
                    k_base[j] = k0;
                    dk[j] = ((a1a - a1b) / (a1a + a1b)) - k0;
                }
            }
            let lip0 = row0[m_cur - 1].max(0.015);
            let lip1 = row1[m_cur - 1].max(0.015);
            lip_gain_base = (lip0 / 3.0).sqrt();
            dlip_gain = (lip1 / 3.0).sqrt() - lip_gain_base;
            let r_lip0 = (lip0 / PI64).sqrt();
            let r_lip1 = (lip1 / PI64).sqrt();
            let f_rad0 = (4100.0 / r_lip0.max(0.24)).min(18000.0);
            let f_rad1 = (4100.0 / r_lip1.max(0.24)).min(18000.0);
            a_r_base = (two_pi_over_wg * f_rad0).exp();
            da_r = (two_pi_over_wg * f_rad1).exp() - a_r_base;

            f0_base = sc.f0_fr[f0_idx];
            df0 = sc.f0_fr[f1_idx] - f0_base;
            vo_base = sc.vo_sm[f0_idx];
            dvo = sc.vo_sm[f1_idx] - vo_base;
            rd_base_v = sc.rd_sm[f0_idx];
            drd = sc.rd_sm[f1_idx] - rd_base_v;
            chink_base = sc.chink_sm[f0_idx];
            dchink = sc.chink_sm[f1_idx] - chink_base;
            p_lung_base = sc.p_lung_sm[f0_idx];
            dp_lung = sc.p_lung_sm[f1_idx] - p_lung_base;
            vel_base = sc.vel_sm[f0_idx];
            dvel = sc.vel_sm[f1_idx] - vel_base;
            sib_alv_base = sc.sib_alv_fric_sm[f0_idx];
            dsib_alv = sc.sib_alv_fric_sm[f1_idx] - sib_alv_base;
            sib_pal_base = sc.sib_pal_fric_sm[f0_idx];
            dsib_pal = sc.sib_pal_fric_sm[f1_idx] - sib_pal_base;
            broad_base = sc.broad_fric_sm[f0_idx];
            dbroad = sc.broad_fric_sm[f1_idx] - broad_base;
            glot_base = sc.glot_fric_sm[f0_idx];
            dglot = sc.glot_fric_sm[f1_idx] - glot_base;
            burst_base = sc.burst_sm[f0_idx];
            dburst = sc.burst_sm[f1_idx] - burst_base;
            lab_pop_base = sc.lab_pop_sm[f0_idx];
            dlab_pop = sc.lab_pop_sm[f1_idx] - lab_pop_base;
            stop_base = sc.stop_sm[f0_idx];
            dstop = sc.stop_sm[f1_idx] - stop_base;
            sigh_base = sc.sigh_sm[f0_idx];
            dsigh = sc.sigh_sm[f1_idx] - sigh_base;
            f_j = sc.fric_j_tr[f0_idx];
        }

        let row0 = &sc.a_tr[f0_idx];
        if sharp_tract || orifice_visc > 0.0 {
            for j in 0..m_cur {
                a_cur[j] = row0[j] + d_a[j] * frac;
            }
            if sharp_tract {
                for j in 0..(m_cur - 1) {
                    k[j] = (a_cur[j] - a_cur[j + 1]) / (a_cur[j] + a_cur[j + 1]);
                }
            } else {
                for j in 0..(m_cur - 1) {
                    k[j] = k_base[j] + dk[j] * frac;
                }
            }
            if orifice_visc > 0.0 {
                for j in (pir_j + 1)..(m_cur - 1) {
                    let base_l = if j < j_split_phar || j > j_split_oral {
                        wall_loss
                    } else {
                        cheek_loss
                    };
                    let amin = a_cur[j].min(a_cur[j + 1]);
                    sec_loss[j] = if amin < 0.75 {
                        base_l * (1.0 - orifice_visc * (0.75 - amin) / (amin + 0.10))
                    } else {
                        base_l
                    };
                }
            }
        } else {
            a_cur[pir_j] = row0[pir_j] + d_a[pir_j] * frac;
            a_cur[pir_j + 1] = row0[pir_j + 1] + d_a[pir_j + 1] * frac;
            a_cur[vel_j] = row0[vel_j] + d_a[vel_j] * frac;
            a_cur[vel_j + 1] = row0[vel_j + 1] + d_a[vel_j + 1] * frac;
            a_cur[sin_j] = row0[sin_j] + d_a[sin_j] * frac;
            a_cur[sin_j + 1] = row0[sin_j + 1] + d_a[sin_j + 1] * frac;
            for j in 0..(m_cur - 1) {
                k[j] = k_base[j] + dk[j] * frac;
            }
        }

        let f0 = f0_base + df0 * frac;
        let vo = vo_base + dvo * frac;
        let rd = rd_base_v + drd * frac;
        let chink_amp = chink_base + dchink * frac;
        let p_lung = p_lung_base + dp_lung * frac;
        let vel_a = vel_base + dvel * frac;
        let sib_alv_f = sib_alv_base + dsib_alv * frac;
        let sib_pal_f = sib_pal_base + dsib_pal * frac;
        let broad_f = broad_base + dbroad * frac;
        let glot_f = glot_base + dglot * frac;
        let burst = burst_base + dburst * frac;
        let lab_pop = lab_pop_base + dlab_pop * frac;
        let stop_w = stop_base + dstop * frac;
        let sigh = sigh_base + dsigh * frac;

        p_oral = p_oral * (1.0 - 0.008 * stop_w - 0.025 * (1.0 - stop_w))
            + 0.008 * stop_w * p_lung.min(1.0);
        let burst_drive = burst * 0.48 + (1.0 - stop_w) * p_oral * 0.06;

        let oq = (0.49 + 0.16 * rd).clamp(oq_floor, 0.86);
        let rkp = ((22.0 + 13.0 * rd) * 0.01).clamp(0.32, 0.55);
        let te = oq;
        let ta_base = 0.0096 + 0.0092 * (rd - 1.1).max(0.0) + 0.022 * sigh;

        let a_r = a_r_base + da_r * frac;
        let one_minus_a_r = 1.0 - a_r;
        let lip_gain = lip_gain_base + dlip_gain * frac;
        let vel_pos = vel_a.max(0.0);
        let vel_gate = (vel_pos / 0.12).min(1.0);

        let pir_denom_inv = 2.0 / (a_cur[pir_j] + a_cur[pir_j + 1] + pir_mouth);
        let vel_denom_inv = 2.0 / (a_cur[vel_j] + a_cur[vel_j + 1] + vel_pos);
        let sin_denom_inv = 2.0 / (a_cur[sin_j] + a_cur[sin_j + 1] + 0.18);

        let mut tp = ((oq / (1.0 + rkp)) * (1.0 + 0.10 * jitter_scale * cyc_tp))
            .clamp(0.28, oq - 0.08);
        let mut ta1 = (ta_base * (1.0 + 0.34 * jitter_scale * cyc_muc)).clamp(0.0090, 0.046);
        let mut f0_jit = (f0 * (1.0 + 0.0148 * jitter_scale * cyc_jit)).max(70.0);
        let mut period_ticks = wg_sr / f0_jit;
        let mut a_ta1 = lookup_exp_neg(
            &tbl.exp_neg,
            EXP_SCALE / (ta1 * return_time_scale * period_ticks),
        );
        let mut a_ta2 = lookup_exp_neg(
            &tbl.exp_neg,
            EXP_SCALE / (0.0049 * return_time_scale * period_ticks),
        );

        let breath_mult = 1.0 + 2.1 * sigh + 0.34 * (rd - 1.45).max(0.0);
        let fwd_frac = if (sib_alv_f + sib_pal_f) > 0.15 {
            0.95
        } else {
            0.72
        };
        let has_turb = if f_j > (pir_j as i32) { 0.50 } else { 0.0 };
        let inj_valid = if f_j >= 0 && f_j < ((m_cur - 1) as i32) {
            1.0
        } else {
            0.0
        };
        let inj_j = if f_j >= 0 && f_j < ((m_cur - 1) as i32) {
            f_j as usize
        } else {
            0
        };

        let mut sample_out = 0.0_f64;

        for _sub in 0..2 {
            ph += 1.0 / period_ticks;
            if ph >= 1.0 {
                ph -= 1.0;
                for slot in &mut cyc_r {
                    *slot = rng.random_f64();
                }
                cyc_jit = 0.40 * cyc_jit + 0.91 * ((cyc_r[0] + cyc_r[1] + cyc_r[2] - 1.5) * 0.85);
                cyc_muc = 0.30 * cyc_muc + 0.95 * ((cyc_r[3] + cyc_r[4] + cyc_r[5] - 1.5) * 0.85);
                cyc_tp = 0.30 * cyc_tp + 0.95 * ((cyc_r[6] + cyc_r[7] + cyc_r[8] - 1.5) * 0.85);
                cyc_shim = 0.46 * cyc_shim + 0.88 * (cyc_r[9] - 0.5) * 0.068;

                tp = ((oq / (1.0 + rkp)) * (1.0 + 0.10 * jitter_scale * cyc_tp))
                    .clamp(0.28, oq - 0.08);
                ta1 = (ta_base * (1.0 + 0.34 * jitter_scale * cyc_muc)).clamp(0.0090, 0.046);
                f0_jit = (f0 * (1.0 + 0.0148 * jitter_scale * cyc_jit)).max(70.0);
                period_ticks = wg_sr / f0_jit;
                a_ta1 = lookup_exp_neg(
                    &tbl.exp_neg,
                    EXP_SCALE / (ta1 * return_time_scale * period_ticks),
                );
                a_ta2 = lookup_exp_neg(
                    &tbl.exp_neg,
                    EXP_SCALE / (0.0049 * return_time_scale * period_ticks),
                );
            }

            let att_env = if voice_attack_ms > 0.0 {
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
                attack_phase = (attack_phase + delta_att).clamp(min_poise, 1.0);
                attack_phase * attack_phase * (3.0 - 2.0 * attack_phase)
            } else {
                1.0
            };

            let gp = if ph < te {
                let bern = if ph < tp {
                    let x_lut = (ph / tp) * (LUT_N as f64);
                    let idx_l = (x_lut as usize).min(LUT_N - 1);
                    tbl.cos_half_pi[idx_l]
                        + (tbl.cos_half_pi[idx_l + 1] - tbl.cos_half_pi[idx_l])
                            * (x_lut - (idx_l as f64))
                } else {
                    let denom = (te - tp).max(1.0e-6);
                    let u = (ph - tp) / denom;
                    let x_cl = u * (LUT_N as f64);
                    let idx_c = if x_cl < (LUT_N as f64) {
                        x_cl as usize
                    } else {
                        LUT_N - 1
                    };
                    let raw_bern = closure_lut[idx_c]
                        + (closure_lut[idx_c + 1] - closure_lut[idx_c]) * (x_cl - (idx_c as f64));
                    let modal_bern = if flute_mode > 0.0 {
                        let cos_drop = 1.0
                            - (tbl.cos_half_pi[idx_c]
                                + (tbl.cos_half_pi[idx_c + 1] - tbl.cos_half_pi[idx_c])
                                    * (x_cl - (idx_c as f64)));
                        let c_blend = 0.26 * flute_mode;
                        (1.0 - c_blend) * raw_bern + c_blend * 1.48 * cos_drop
                    } else {
                        raw_bern
                    };
                    if voice_attack_ms > 0.0 {
                        (1.0 - u * u) * (1.0 - att_env) + modal_bern * att_env
                    } else {
                        modal_bern
                    }
                };
                let x_sin = (ph / te) * (LUT_N as f64);
                let idx_s = (x_sin as usize).min(LUT_N - 1);
                let sin_v = tbl.sin_pi[idx_s]
                    + (tbl.sin_pi[idx_s + 1] - tbl.sin_pi[idx_s]) * (x_sin - (idx_s as f64));
                bern + chink_amp * sin_v
            } else {
                0.0
            };

            let vot_soft = if voice_attack_ms > 0.0 {
                1.0 - att_env
            } else {
                0.0
            };
            let a_ta1_eff = if vot_soft > 0.001 {
                a_ta1 + (0.962 - a_ta1) * (1.50 * vot_soft).min(1.0)
            } else {
                a_ta1
            };
            let a_ta2_eff = if vot_soft > 0.001 {
                a_ta2 + (0.934 - a_ta2) * (1.50 * vot_soft).min(1.0)
            } else {
                a_ta2
            };
            lp_ret1 = (1.0 - a_ta1_eff) * gp + a_ta1_eff * lp_ret1;
            lp_ret2 = (1.0 - a_ta2_eff) * lp_ret1 + a_ta2_eff * lp_ret2;

            let lx_cl = (l[0] * 1.3).clamp(-3.0, 3.0);
            let lx2 = lx_cl * lx_cl;
            let p_load = lx_cl * (27.0 + lx2) / (27.0 + 9.0 * lx2);
            let onset_scale = if voice_attack_ms > 0.0 {
                0.14 + 0.86 * att_env
            } else {
                1.0
            };
            let u_glot = vo
                * onset_scale
                * p_lung
                * (1.0 + jitter_scale * cyc_shim)
                * lp_ret2
                * (1.0 - 0.08 * p_load);

            let w = rng.uniform_f64(-1.0, 1.0);
            let h1 = 0.72 * (hp1 + w - w_prev);
            w_prev = w;
            hp1 = h1;
            let h2 = 0.72 * (hp2 + h1 - hp1_prev);
            hp1_prev = h1;
            hp2 = h2;
            lp_a1 = 0.14 * h2 + 0.86 * lp_a1;
            lp_a2 = 0.14 * lp_a1 + 0.86 * lp_a2;

            let wm = rng.uniform_f64(-1.0, 1.0);
            let mh = 0.92 * (m_hp + wm - m_w_prev);
            m_w_prev = wm;
            m_hp = mh;
            m_lp1 = 0.14 * mh + 0.86 * m_lp1;
            m_lp2 = 0.14 * m_lp1 + 0.86 * m_lp2;
            m_lp3 = 0.14 * m_lp2 + 0.86 * m_lp3;

            f_lp4 = 0.088 * m_lp3 + 0.912 * f_lp4;
            f_lp5 = 0.088 * f_lp4 + 0.912 * f_lp5;
            let abduct_floor = if sync_asp && voice_attack_ms > 0.0 {
                0.15 + 0.80 * (1.0 - att_env)
            } else {
                0.03
            };
            let open_mod = if sync_asp {
                abduct_floor + (1.0 - abduct_floor) * lp_ret2.min(1.3)
            } else {
                0.26 + 0.74 * lp_ret2.min(1.4)
            };
            let vot_breath = if sync_asp && voice_attack_ms > 0.0 {
                1.0 + 3.20 * (1.0 - 0.55 * flute_mode) * (1.0 - att_env)
            } else {
                1.0
            };
            let vo_h = if sync_asp { 1.0 - 0.76 * vo } else { 1.0 - vo };
            let glot_h = if flute_mode > 0.0 {
                vo_h * glot_f
                    * (1.50 - 0.22 * flute_mode)
                    * ((1.0 - 0.45 * flute_mode) * (0.72 * m_lp3 + 0.28 * lp_a2)
                        + 0.75 * flute_mode * f_lp5)
            } else {
                vo_h * glot_f * 1.50 * (0.72 * m_lp3 + 0.28 * lp_a2)
            };
            let sustain_quiet = 1.0 - 0.66 * flute_mode * att_env;
            let raw_jet = vo
                * p_lung
                * open_mod
                * breath_mult
                * vot_breath
                * sustain_quiet
                * (asp * lp_a2 * 0.44 + asp_mid * m_lp3 * 0.78);
            let bore_chiff = if flute_chiff > 0.0 {
                let s_n = (lp_ret2 * 0.909).clamp(0.0, 1.0);
                let flank = 0.22 + 2.75 * s_n * (1.0 - s_n);
                let att_w = 1.0 - att_env;
                let stop_release = stop_w * (1.0 - stop_w) * 2.2;
                flute_chiff
                    * vo
                    * p_lung
                    * (1.0 - 0.70 * stop_w)
                    * flank
                    * (0.10 + 2.50 * att_w * att_w + stop_release)
                    * f_lp5
                    * 0.092
            } else {
                0.0
            };
            let glot_jet = raw_jet + 0.26 * bore_chiff + glot_h;

            let u_air = if flute_mode > 0.0 {
                let g_jet = 1.72;
                let x_c = (g_jet * (lp_ret2 - 0.33) + flute_bias).clamp(-3.0, 3.0);
                let x_c2 = x_c * x_c;
                let t_x = x_c * (27.0 + x_c2) / (27.0 + 9.0 * x_c2);
                let z_c = (-0.33 * g_jet + flute_bias).clamp(-3.0, 3.0);
                let z_c2 = z_c * z_c;
                let t_z = z_c * (27.0 + z_c2) / (27.0 + 9.0 * z_c2);
                let shaped_pulse = (t_x - t_z) * 0.90;
                let u_flute = vo
                    * onset_scale
                    * p_lung
                    * (1.0 + jitter_scale * cyc_shim)
                    * shaped_pulse
                    * (1.0 - 0.08 * p_load);
                (1.0 - flute_mode) * u_glot + flute_mode * u_flute
            } else {
                u_glot
            };

            let mut src_flow = u_air + glot_jet;
            if mucosal_ring {
                let f0_clamp = f0.max(70.0);
                let wood_delay_comp = if wood_pole > 0.0 {
                    wood_pole * 0.55 * muc_filter_delay
                } else {
                    0.0
                };
                let target_d1 = ((wg_sr / f0_clamp) * mucosal_detune
                    - (muc_filter_delay + wood_delay_comp))
                    .clamp(8.0, 4000.0);
                muc_delay_sm = if muc_delay_sm > 0.0 {
                    muc_delay_sm
                        + (if flute_mode > 0.0 { 0.012 } else { 0.008 })
                            * (target_d1 - muc_delay_sm)
                } else {
                    target_d1
                };
                let d1 = muc_delay_sm;

                let pos1 = (muc_write as f64) + 4096.0 - d1;
                let fl1 = pos1 as usize;
                let i1a = fl1 & 4095;
                let t1 =
                    muc_buf[i1a] + (muc_buf[(i1a + 1) & 4095] - muc_buf[i1a]) * (pos1 - (fl1 as f64));

                let pos2 = (muc_write as f64) + 4096.0 - d1 * 0.5;
                let fl2 = pos2 as usize;
                let i2a = fl2 & 4095;
                let t2 =
                    muc_buf[i2a] + (muc_buf[(i2a + 1) & 4095] - muc_buf[i2a]) * (pos2 - (fl2 as f64));

                let pos3 = (muc_write as f64) + 4096.0 - d1 * (1.0 / 3.0);
                let fl3 = pos3 as usize;
                let i3a = fl3 & 4095;
                let t3 =
                    muc_buf[i3a] + (muc_buf[(i3a + 1) & 4095] - muc_buf[i3a]) * (pos3 - (fl3 as f64));

                let inharm = 1.0 - flute_mode;
                let ret = t1 + inharm * (mucosal_octave * (t2 - t1) + mucosal_third * (t3 - t1));
                let vib = 0.85 * ret + 0.15 * muc_last;
                muc_last = ret;
                muc_lp += muc_alpha * (vib - muc_lp);
                muc_lp2 += (if wood_pole > 0.0 {
                    muc_alpha * 1.35
                } else {
                    1.0
                }) * (muc_lp - muc_lp2);
                let bore_out = if wood_pole > 0.0 {
                    (1.0 - wood_pole) * muc_lp + wood_pole * muc_lp2
                } else {
                    muc_lp
                };
                muc_exc_env = (muc_exc_env
                    + if vo > 0.16 && stop_w < 0.5 {
                        muc_exc_rise
                    } else {
                        -4.0 * muc_exc_rise
                    })
                .clamp(0.0, 1.0);
                let fb = 0.68 + mucosal_fb * vo.min(1.0) * (1.0 - stop_w);
                muc_buf[muc_write] = (mucosal_drive * src_flow + bore_chiff) * muc_exc_env + fb * bore_out;
                muc_write = (muc_write + 1) & 4095;
                let conical_harm = flute_mode * (mucosal_octave * t2 + mucosal_third * t3);
                src_flow = mucosal_direct * src_flow + (1.0 + 0.14 * wood_pole) * bore_out + conical_harm;
            }
            if chest_body > 0.0 {
                body_low += body_alpha * (src_flow - body_low);
                src_flow += chest_body * vo.min(1.0) * (1.0 - 0.5 * stop_w) * body_low;
            }
            if mucosal_ring {
                let mut gx = src_flow;
                for s in 0..GZ_N {
                    let b0 = tbl.gz_b0[s];
                    let b1 = tbl.gz_b1[s];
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
            rn[0] = src_flow + rg * l[0];

            let tw = rng.uniform_f64(-1.0, 1.0);
            let sy1 = 0.67 * (s_h1 + tw - s_w0);
            s_w0 = tw;
            s_h1 = sy1;
            let sy2 = 0.67 * (s_h2 + sy1 - s_w1);
            s_w1 = sy1;
            s_h2 = sy2;
            let sy3 = 0.67 * (s_h3 + sy2 - s_w2);
            s_w2 = sy2;
            s_h3 = sy3;
            s_l1 = 0.26 * sy3 + 0.74 * s_l1;
            s_l2 = 0.26 * s_l1 + 0.74 * s_l2;

            let py1 = 0.75 * (p_h1 + tw - p_w0);
            p_w0 = tw;
            p_h1 = py1;
            let py2 = 0.75 * (p_h2 + py1 - p_w1);
            p_w1 = py1;
            p_h2 = py2;
            let py3 = 0.75 * (p_h3 + py2 - p_w2);
            p_w2 = py2;
            p_h3 = py3;
            p_l1 = 0.20 * py3 + 0.80 * p_l1;
            p_l2 = 0.20 * p_l1 + 0.80 * p_l2;

            let bh = 0.94 * (b_hp + tw - b_w_prev);
            b_w_prev = tw;
            b_hp = bh;
            b_lp1 = 0.11 * bh + 0.89 * b_lp1;
            b_lp2 = 0.15 * b_lp1 + 0.85 * b_lp2;

            let sib_dip = sib_alv_f * (s_l2 * 1.22) + sib_pal_f * (p_l2 * 1.28);
            let burst_noise = if f_j == j_burst_front {
                b_lp2 * 0.88 + p_l2 * 0.24 + s_l2 * 0.14
            } else {
                b_lp2 * 1.22
            };
            let turb_dipole =
                has_turb * (sib_dip + broad_f * (b_lp2 * 1.85) + burst_drive * burst_noise) * inj_valid;

            for j in 0..pir_j {
                let w_s = k[j] * (r[j] - l[j + 1]);
                rn[j + 1] = (r[j] + w_s) * epi_loss;
                ln[j] = (l[j + 1] + w_s) * epi_loss;
            }
            {
                let pa = r[pir_j];
                let pb = l[pir_j + 1];
                let pc = pir_ring[pir_idx];
                let pj = (a_cur[pir_j] * pa + a_cur[pir_j + 1] * pb + pir_mouth * pc) * pir_denom_inv;
                ln[pir_j] = (pj - pa) * wall_loss;
                rn[pir_j + 1] = (pj - pb) * wall_loss;
                pir_ring[pir_idx] = (pj - pc) * pir_round_gain;
                pir_idx += 1;
                if pir_idx == pir_delay_len {
                    pir_idx = 0;
                }
            }
            if orifice_visc > 0.0 {
                for j in (pir_j + 1)..vel_j {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    let s_l = sec_loss[j];
                    rn[j + 1] = (r[j] + w_s) * s_l;
                    ln[j] = (l[j + 1] + w_s) * s_l;
                }
            } else {
                for j in (pir_j + 1)..j_split_phar {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    rn[j + 1] = (r[j] + w_s) * wall_loss;
                    ln[j] = (l[j + 1] + w_s) * wall_loss;
                }
                for j in j_split_phar..vel_j {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    rn[j + 1] = (r[j] + w_s) * cheek_loss;
                    ln[j] = (l[j + 1] + w_s) * cheek_loss;
                }
            }
            {
                let pa = r[vel_j];
                let pb = l[vel_j + 1];
                let pc = nl[0];
                let pj = (a_cur[vel_j] * pa + a_cur[vel_j + 1] * pb + vel_pos * pc) * vel_denom_inv;
                ln[vel_j] = (pj - pa) * cheek_loss;
                rn[vel_j + 1] = (pj - pb) * cheek_loss;
                nrn[0] = vel_gate * (pj - pc) * nasal_loss;
            }
            if !sin_on_nasal {
                let pa = r[sin_j];
                let pb = l[sin_j + 1];
                let pc = sin_ring[sin_idx];
                let pj = (a_cur[sin_j] * pa + a_cur[sin_j + 1] * pb + 0.18 * pc) * sin_denom_inv;
                ln[sin_j] = (pj - pa) * cheek_loss;
                rn[sin_j + 1] = (pj - pb) * cheek_loss;
                sin_ring[sin_idx] = (pj - pc) * sin_round_gain;
                sin_idx += 1;
                if sin_idx == SIN_DELAY_LEN {
                    sin_idx = 0;
                }
            } else {
                let w_s = k[sin_j] * (r[sin_j] - l[sin_j + 1]);
                rn[sin_j + 1] = (r[sin_j] + w_s) * cheek_loss;
                ln[sin_j] = (l[sin_j + 1] + w_s) * cheek_loss;
            }
            if orifice_visc > 0.0 {
                for j in (sin_j + 1)..(m_cur - 1) {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    let s_l = sec_loss[j];
                    rn[j + 1] = (r[j] + w_s) * s_l;
                    ln[j] = (l[j + 1] + w_s) * s_l;
                }
            } else {
                for j in (sin_j + 1)..=j_split_oral {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    rn[j + 1] = (r[j] + w_s) * cheek_loss;
                    ln[j] = (l[j + 1] + w_s) * cheek_loss;
                }
                for j in (j_split_oral + 1)..(m_cur - 1) {
                    let w_s = k[j] * (r[j] - l[j + 1]);
                    rn[j + 1] = (r[j] + w_s) * wall_loss;
                    ln[j] = (l[j + 1] + w_s) * wall_loss;
                }
            }
            rn[inj_j + 1] += fwd_frac * turb_dipole;
            ln[inj_j] -= (1.0 - fwd_frac) * turb_dipole;

            let mut p_rad_nos = 0.0_f64;
            if vel_gate > 0.0 {
                nasal_wake = 2800;
            }
            if nasal_wake > 0 {
                nasal_wake -= 1;
                if sin_on_nasal {
                    for q in 0..6 {
                        let wn = tbl.nasal_k[q] * (nr[q] - nl[q + 1]);
                        nrn[q + 1] = (nr[q] + wn) * nasal_loss;
                        nln[q] = (nl[q + 1] + wn) * nasal_loss;
                    }
                    {
                        let pa = nr[6];
                        let pb = nl[7];
                        let pc = sin_ring[sin_idx];
                        let pj =
                            (tbl.nasal_a[6] * pa + tbl.nasal_a[7] * pb + 0.18 * pc) * tbl.nasal_j6_inv;
                        nln[6] = (pj - pa) * nasal_loss;
                        nrn[7] = (pj - pb) * nasal_loss;
                        sin_ring[sin_idx] = (pj - pc) * sin_round_gain;
                        sin_idx += 1;
                        if sin_idx == SIN_DELAY_LEN {
                            sin_idx = 0;
                        }
                    }
                    for q in 7..(MN - 1) {
                        let wn = tbl.nasal_k[q] * (nr[q] - nl[q + 1]);
                        nrn[q + 1] = (nr[q] + wn) * nasal_loss;
                        nln[q] = (nl[q + 1] + wn) * nasal_loss;
                    }
                } else {
                    for q in 0..(MN - 1) {
                        let wn = tbl.nasal_k[q] * (nr[q] - nl[q + 1]);
                        nrn[q + 1] = (nr[q] + wn) * nasal_loss;
                        nln[q] = (nl[q + 1] + wn) * nasal_loss;
                    }
                }
                let n_inc = nr[MN - 1];
                rad_nos_state = one_minus_a_nos * n_inc + a_nos_const * rad_nos_state;
                let n_refl = -0.988 * rad_nos_state;
                nln[MN - 1] = n_refl;
                p_rad_nos = (n_inc + n_refl) * tbl.nos_rad_gain;
                std::mem::swap(&mut nr, &mut nrn);
                std::mem::swap(&mut nl, &mut nln);
            }

            let p_inc = r[m_cur - 1];
            rad_lip_state = one_minus_a_r * p_inc + a_r * rad_lip_state;
            let p_refl = -0.992 * rad_lip_state;
            ln[m_cur - 1] = p_refl;
            let p_rad_lip = (p_inc + p_refl) * lip_gain + lab_pop * b_lp2 * 0.30;

            if flesh_yield > 0.0 {
                let p_ph = 0.5 * (r[j_flesh_ph] + l[j_flesh_ph]);
                let p_or = 0.5 * (r[j_flesh_or] + l[j_flesh_or]);
                flesh_phar = 0.074 * p_ph + 0.926 * flesh_phar;
                flesh_sub_ph = 0.025 * p_ph + 0.975 * flesh_sub_ph;
                flesh_oral = 0.074 * p_or + 0.926 * flesh_oral;
                flesh_sub_or = 0.025 * p_or + 0.975 * flesh_sub_or;
                let d_ph = flesh_yield * (flesh_phar - flesh_sub_ph);
                let d_or = flesh_yield * (flesh_oral - flesh_sub_or);
                rn[j_flesh_ph] -= d_ph;
                ln[j_flesh_ph] -= d_ph;
                rn[j_flesh_or] -= d_or;
                ln[j_flesh_or] -= d_or;
            }

            let p_phar = 0.5 * (r[j_wall_ph] + l[j_wall_ph]);
            let w_alp = if mucosal_ring { 0.029 } else { 0.020 };
            wall_lp1 += w_alp * (p_phar - wall_lp1);
            wall_lp2 += w_alp * (wall_lp1 - wall_lp2);
            let p_thx = if thorax_rad > 0.0 {
                let thx_exc = vo * p_lung * (0.12 * w_prev + 0.88 * (u_glot * u_glot - 0.12));
                let thx_y0 = thx_gain * thx_exc + thx_a1 * thx_y1 + thx_a2 * thx_y2;
                thx_y2 = thx_y1;
                thx_y1 = thx_y0;
                thorax_rad * thx_y0
            } else {
                0.0
            };
            let vo_neck = if mucosal_ring { vo * vo * vo } else { vo };
            let thx_gate = if mucosal_ring { vo * vo } else { 1.0 };
            let p_wall = (stop_w * 0.048 * vo + neck_rad * (1.0 - stop_w) * vo_neck) * wall_lp2
                + p_thx * thx_gate;

            std::mem::swap(&mut r, &mut rn);
            std::mem::swap(&mut l, &mut ln);

            let p_tot = p_rad_lip + p_rad_nos + p_wall;
            visc_lp1 = visc_alpha * p_tot + one_minus_visc * visc_lp1;
            visc_lp2 = visc_alpha * visc_lp1 + one_minus_visc * visc_lp2;
            sample_out += 0.5 * visc_lp2;
        }

        *out_slot = sample_out as f32;
    }

    let (pk, sq) = if clear_artic {
        // Zero post-waveguide allpass & zero post-waveguide AGC: only far-field spherical radiation DC zero
        let mut dc_x = 0.0_f64;
        let mut dc_y = 0.0_f64;
        let mut pk_v = 0.0_f64;
        let mut sq_v = 0.0_f64;
        for s in raw_out.iter_mut() {
            let x = *s as f64;
            let y = x - dc_x + 0.996 * dc_y;
            dc_x = x;
            dc_y = y;
            *s = y as f32;
            let a = y.abs();
            if a > pk_v {
                pk_v = a;
            }
            sq_v += y * y;
        }
        (pk_v, sq_v)
    } else {
        for grp in 0..5 {
            run_allpass_group4(&mut raw_out, &tbl.ap_b0, &tbl.ap_b1, grp * 4, grp == 0);
        }
        let win = (0.065 * sr_int).trunc() as usize;
        let mut rms_arr = vec![0.0_f64; big_n];
        let mut sq_sum = 0.0_f64;
        for i in 0..big_n {
            let v = raw_out[i] as f64;
            sq_sum += v * v;
            if i >= win {
                let old = raw_out[i - win] as f64;
                sq_sum -= old * old;
            }
            let denom = (i + 1).min(win) as f64;
            rms_arr[i] = (sq_sum.max(0.0) / denom).sqrt();
        }
        let mut v_rms_list = Vec::new();
        for t in 0..n {
            if sc.voiced_bool[t] && sc.sigh_sm[t] < 0.2 {
                let idx = ((((t as f64) + 0.5) * sc.fpz * sr_int).trunc() as usize).min(big_n - 1);
                v_rms_list.push(rms_arr[idx]);
            }
        }
        v_rms_list.sort_by(|a, b| a.total_cmp(b));
        let ref_rms = if !v_rms_list.is_empty() {
            v_rms_list[((v_rms_list.len() as f64) * 0.65).floor() as usize]
        } else {
            0.1
        };
        let mut g_sm = 1.0_f64;
        let mut pk_v = 0.0_f64;
        let mut sq_v = 0.0_f64;
        for (i, s) in raw_out.iter_mut().enumerate() {
            let f_idx = (((i as f64) * frame_step_inv) as usize).min(n - 1);
            let act = (sc.vo_sm[f_idx] + 0.85 * sc.fric_sm[f_idx]).min(1.0);
            let active = act * (1.0 - 0.72 * sc.sigh_sm[f_idx]);
            let ratio = (ref_rms / (rms_arr[i] + 0.24 * ref_rms)).clamp(0.76, 1.65);
            g_sm = 0.9985 * g_sm + 0.0015 * (1.0 + agc_depth * active * (ratio - 1.0));
            let y = (*s as f64) * g_sm;
            *s = y as f32;
            let a = y.abs();
            if a > pk_v {
                pk_v = a;
            }
            sq_v += y * y;
        }
        (pk_v, sq_v)
    };

    let raw_rms = (sq / (big_n as f64)).sqrt();
    let g_norm = if pk > 1.0e-9 {
        (0.85 / pk).min(0.082 / raw_rms.max(1.0e-6))
    } else {
        0.0
    };
    let edge_fade = ((0.15 * sr_int).trunc() as usize).min(big_n / 4);
    let mut out44 = vec![0.0_f32; big_n];
    let mut room_lp1 = 0.0_f64;
    let mut room_lp2 = 0.0_f64;
    for i in 0..big_n {
        let rn_v = rng.uniform_f64(-1.0, 1.0);
        room_lp1 = 0.90 * room_lp1 + 0.10 * rn_v;
        room_lp2 = 0.82 * room_lp2 + 0.18 * room_lp1;
        let w_room = if i < edge_fade {
            (i as f64) / (edge_fade as f64)
        } else if big_n - 1 - i < edge_fade {
            ((big_n - 1 - i) as f64) / (edge_fade as f64)
        } else {
            1.0
        };
        out44[i] = ((raw_out[i] as f64) * g_norm + 0.0018 * room_scale * w_room * room_lp2) as f32;
    }

    let need_resample = ((sr_out as f64) - sr_int).abs() > 0.5 || exact_out_len.is_some();
    let samples = if need_resample {
        let src = if (sr_out as f64) < sr_int {
            apply_anti_alias_lpf(&out44, sr_int, (sr_out as f64) * 0.46)
        } else {
            out44
        };
        let n_out = exact_out_len
            .unwrap_or_else(|| (((big_n as f64) * (sr_out as f64) / sr_int).round() as usize).max(1));
        let mut res = vec![0.0_f32; n_out];
        let ratio = if exact_out_len.is_some() {
            (big_n as f64) / (n_out.max(1) as f64)
        } else {
            sr_int / (sr_out as f64)
        };
        for (i, slot) in res.iter_mut().enumerate() {
            let p_idx = (i as f64) * ratio;
            let k0 = (p_idx as usize).min(big_n - 1);
            let k1 = (k0 + 1).min(big_n - 1);
            let fr = (p_idx - (k0 as f64)).clamp(0.0, 1.0) as f32;
            *slot = src[k0] + (src[k1] - src[k0]) * fr;
        }
        res
    } else {
        out44
    };

    let mut voice_route = opts.preset.as_str();
    let mut samples = samples;
    if opts.talk_mc && sr_out == 24_000 && opts.uta_hz.is_none() {
        if let Some(talk) = talk::voice(&sc, &samples, text) {
            samples = talk;
            voice_route = "Astra Talk / KOE1";
        }
    }
    super::score::breath::inhale(&mut samples, sr_out, &sc.auto_breaths);
    let wav = encode_wav(&samples, sr_out);
    KudaOutput {
        voice_route,
        samples,
        sr: sr_out,
        wav,
        events: sc.events,
    }
}

// LABO Rings. A damped response to voicing onset, pitch changes and a
// small seeded disturbance. Keep KUDA's mora, closure and noise timing.
fn rings(sc: &mut super::score::Score, seed: i64) {
    let mut rng = make_rng(seed ^ 0x41535452);
    let dt = sc.fpz;
    let w = 2.0 * PI64 * 4.7;
    let (mut pos, mut vel, mut breath, mut gate) = (0.0, 0.0, 0.0, 0.0);
    let mut previous = 0.0_f64;
    for i in 0..sc.n {
        let hz = sc.f0_fr[i];
        let voiced = sc.voiced_bool[i] && hz > 0.0;
        let delta = if voiced && previous > 0.0 {
            (12.0 * (hz / previous).log2()).clamp(-0.6, 0.6)
        } else { 0.0 };
        if voiced && previous == 0.0 {
            vel -= 16.0;
        }
        previous = if voiced { hz } else { 0.0 };
        let drive = rng.uniform_f64(-0.85, 0.85) - 1.4 * delta;
        vel += dt * (w*w*(drive - pos) - 0.92*w*vel);
        pos += dt * vel;
        gate += (if voiced { 1.0 } else { 0.0 } - gate) * (dt / 0.025);
        let effort = pos.tanh() * gate;
        breath += (effort - breath) * (dt / 0.042);
        if voiced {
            // Lift the register towards the sustained /a/ experiment.
            sc.f0_fr[i] = (hz * 2.0_f64.powf((1.8 + 1.35 * effort) / 12.0)).min(580.0);
        }
        sc.p_lung_sm[i] *= 1.0 + 0.16 * breath;
        sc.rd_sm[i] = (sc.rd_sm[i] - 0.24 * gate - 0.17 * effort).max(0.94);
        sc.chink_sm[i] *= 1.0 + 0.28 * gate - 0.32 * breath;
    }
}

#[path = "talk.rs"]
mod talk;
pub use talk::{soft_pi::soft_pi, solo};
