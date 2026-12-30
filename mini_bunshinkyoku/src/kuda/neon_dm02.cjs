// poidowl/TTS-LABO Neon 7360a16f4d32380d3e8e73c7b888f43520f34ee3
// neon/dm01 DM02 decoder, glottal phase and resolver. Encoder omitted.
// Station changes: reject skipped kana and export timing. One process per line.
/*
MIT License

Copyright (c) 2026 poidowl

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
"use strict";
const marks=[], starts=[];
let scoreEvents;
/**
 * neon/dm01/dm02_body_codec.mjs
 *
 * DM02 — Pure Physical `demon`-Instrument Format (`8 B / 10 ms = 6.4 kbps`).
 *
 * Subtraction-first ("削ぎ落とし") format design:
 *   Instead of encoding arbitrary 69-D spectra (which lets clumsy resolvers write non-demon
 *   chest buzz, dark /e/, vertical trenches, and smears sharp formant bells via global PCA),
 *   DM02 hardwires `demon`'s measured physical vocal instrument directly into the decoder:
 *     - Fixed effort/jaw-coupled LF flute glottis (`H1` dominance + measured `DEMON_GLOTTAL_PHASE`)
 *     - Fixed Klatt-Klatt breathy high-teen female formant bandwidth laws `B1(F1), B2(F2)`
 *     - Fixed upper anatomy: `F4` (~4.2 kHz angel bell), `F5` (~5.65 kHz sheen), Fant higher-pole
 *       correction, and `demon`'s invariant `7.25 kHz` piriform fossa canyon + `8.5–15 kHz` studio air
 *     - Pitch-synchronous glottal open-phase aspiration (voice + air fused in every glottal cycle)
 *     - Built-in articulatory inertia (`τ ≈ 18 ms` physical vocal-tract mass/spring dynamics)
 *
 *   Each 8-byte row (`10 ms`) exposes ONLY physiological gestures inside `demon`'s anatomy:
 *     [0..1] f0Q16         : 0 (unvoiced/silence) or 1..65535 -> [215..420 Hz]
 *     [2]    driveU8       : 0 (silence) or 1..255 -> [-84..-20 dB]
 *     [3]    f1U8          : jaw opening [260..1050 Hz]
 *     [4]    f2U8          : tongue frontness [950..3100 Hz]
 *     [5]    f3U8          : lip/anterior cavity [2500..3800 Hz]
 *     [6]    nasalU8       : velopharyngeal nasal coupling [0..1]
 *     [7]    constrPlaceU8 : low 4b = oral constriction [0..1], high 4b = place [0..1]
 *
 * Zero neural weights. Zero recorded audio. Zero external dependencies. Deterministic JS.
 */

const DEMON_GLOTTAL_PHASE = Object.freeze([0,1.363,2.547,-2.682,-0.583,1.42,-1.112,2.045,-2.734,0.256,2.484,-2.637]);

const DM02_MAGIC = "DM02";
const DM02_VERSION = 1;
const DM02_HEADER_BYTES = 16;
const DM02_ROW_BYTES = 8;
const DM02_SR = 48000;
const DM02_HOP = 480; // 10 ms @ 48 kHz
const DM02_WIN = 960; // 20 ms Hann window (50% OLA)

const DM02_F0_MIN = 215.0;
const DM02_F0_MAX = 420.0;
const DM02_DRIVE_MIN = -84.0;
const DM02_DRIVE_MAX = -20.0;
const DM02_F1_MIN = 260.0;
const DM02_F1_MAX = 1050.0;
const DM02_F2_MIN = 950.0;
const DM02_F2_MAX = 3100.0;
const DM02_F3_MIN = 2500.0;
const DM02_F3_MAX = 3800.0;

// Canonical minimal phoneme gestures (ONLY textbook IPA vocal-tract coordinates — zero EQ!)
const DM02_GESTURES = Object.freeze({
  a:  Object.freeze({ f1: 950, f2: 1710, f3: 3200, nasal: 0.00, constr: 0.00, place: 0.30 }),
  i:  Object.freeze({ f1: 495, f2: 2980, f3: 3680, nasal: 0.00, constr: 0.00, place: 0.90 }),
  u:  Object.freeze({ f1: 500, f2: 1680, f3: 3560, nasal: 0.00, constr: 0.00, place: 0.25 }),
  e:  Object.freeze({ f1: 720, f2: 2790, f3: 3560, nasal: 0.00, constr: 0.00, place: 0.78 }),
  o:  Object.freeze({ f1: 650, f2: 1180, f3: 2780, nasal: 0.00, constr: 0.00, place: 0.15 }),
  N:  Object.freeze({ f1: 350, f2: 1380, f3: 2850, nasal: 0.85, constr: 0.15, place: 0.35 }),
  m:  Object.freeze({ f1: 305, f2: 1180, f3: 2880, nasal: 0.96, constr: 0.25, place: 0.05 }),
  n:  Object.freeze({ f1: 455, f2: 1920, f3: 3150, nasal: 0.45, constr: 0.12, place: 0.70 }),
  g:  Object.freeze({ f1: 645, f2: 2280, f3: 3380, nasal: 0.00, constr: 0.34, place: 0.42 }),
  d:  Object.freeze({ f1: 390, f2: 2240, f3: 3260, nasal: 0.00, constr: 0.62, place: 0.70 }),
  b:  Object.freeze({ f1: 360, f2: 1180, f3: 2880, nasal: 0.00, constr: 0.78, place: 0.08 }),
  r:  Object.freeze({ f1: 430, f2: 2450, f3: 3420, nasal: 0.00, constr: 0.95, place: 0.70 }),
  k:  Object.freeze({ f1: 420, f2: 2050, f3: 3150, nasal: 0.00, constr: 1.00, place: 0.38 }),
  t:  Object.freeze({ f1: 380, f2: 2260, f3: 3280, nasal: 0.00, constr: 1.00, place: 0.72 }),
  p:  Object.freeze({ f1: 360, f2: 1250, f3: 2900, nasal: 0.00, constr: 1.00, place: 0.12 }),
  s:  Object.freeze({ f1: 340, f2: 2340, f3: 3320, nasal: 0.00, constr: 1.00, place: 0.96 }),
  sh: Object.freeze({ f1: 340, f2: 2780, f3: 3480, nasal: 0.00, constr: 1.00, place: 0.83 }),
  ch: Object.freeze({ f1: 340, f2: 2780, f3: 3480, nasal: 0.00, constr: 1.00, place: 0.83 }),
  ts: Object.freeze({ f1: 340, f2: 2300, f3: 3320, nasal: 0.00, constr: 1.00, place: 0.95 }),
  h:  Object.freeze({ f1: 480, f2: 1960, f3: 3200, nasal: 0.00, constr: 0.95, place: 0.14 }),
  y:  Object.freeze({ f1: 410, f2: 2860, f3: 3560, nasal: 0.00, constr: 0.00, place: 0.88 }),
  w:  Object.freeze({ f1: 440, f2: 1120, f3: 2820, nasal: 0.00, constr: 0.00, place: 0.12 }),
  z:  Object.freeze({ f1: 380, f2: 2300, f3: 3320, nasal: 0.00, constr: 0.58, place: 0.94 }),
  j:  Object.freeze({ f1: 380, f2: 2760, f3: 3480, nasal: 0.00, constr: 0.58, place: 0.84 }),
});

const TWO_PI = Math.PI * 2;
const FFT_N = 1024;
const clamp = (x, lo, hi) => (x < lo ? lo : x > hi ? hi : x);
const mix = (a, b, u) => a + (b - a) * u;
const dbToLin = (db) => Math.pow(10, db / 20);
const bell = (x, c, w) => Math.exp(-0.5 * ((x - c) / w) ** 2);

const HANN_960 = new Float64Array(DM02_WIN);
let W1 = 0;
let W2 = 0;
for (let i = 0; i < DM02_WIN; i++) {
  const w = 0.5 - 0.5 * Math.cos((TWO_PI * i) / DM02_WIN);
  HANN_960[i] = w;
  W1 += w;
  W2 += w * w;
}
// Exact Parseval OLA scaling for 20ms Hann window @ 10ms hop, FFT_N=1024:
//   E[out_k^2] = (W2 / hop) * (2 * M^2 / FFT_N^2) = A^2  ==>  M = A * FFT_N * sqrt(hop / (2 * W2))
const PARSEVAL_OLA_SCALE = FFT_N * Math.sqrt(DM02_HOP / (2 * W2));

function makeRng(seed = 20260419) {
  let s = (seed >>> 0) || 1;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function fftInPlace(re, im, inverse = false) {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      let tmp = re[i]; re[i] = re[j]; re[j] = tmp;
      tmp = im[i]; im[i] = im[j]; im[j] = tmp;
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (inverse ? 2 : -2) * Math.PI / len;
    const wLenRe = Math.cos(ang);
    const wLenIm = Math.sin(ang);
    const half = len >> 1;
    for (let i = 0; i < n; i += len) {
      let wRe = 1;
      let wIm = 0;
      for (let j = 0; j < half; j++) {
        const uRe = re[i + j];
        const uIm = im[i + j];
        const vRe = re[i + j + half] * wRe - im[i + j + half] * wIm;
        const vIm = re[i + j + half] * wIm + im[i + j + half] * wRe;
        re[i + j] = uRe + vRe;
        im[i + j] = uIm + vIm;
        re[i + j + half] = uRe - vRe;
        im[i + j + half] = uIm - vIm;
        const nextWRe = wRe * wLenRe - wIm * wLenIm;
        wIm = wRe * wLenIm + wIm * wLenRe;
        wRe = nextWRe;
      }
    }
  }
  if (inverse) {
    const invN = 1 / n;
    for (let i = 0; i < n; i++) { re[i] *= invN; im[i] *= invN; }
  }
}

function clampDemonBodyF0(f0Hz) {
  if (!Number.isFinite(f0Hz) || f0Hz <= 0) return 0;
  let f = f0Hz;
  while (f < DM02_F0_MIN) f *= 2;
  while (f > DM02_F0_MAX) f *= 0.5;
  return clamp(f, DM02_F0_MIN, DM02_F0_MAX);
}

// ---------------------------------------------------------------------------
// Fixed Physical Vocal-Tract Math (`demon`'s Locked Body!)
// ---------------------------------------------------------------------------
function poleDb(f, F, B) {
  const bHalf = B * 0.5;
  const r2 = F * F + bHalf * bHalf;
  const dRe = F * F - f * f + bHalf * bHalf;
  const dIm = f * B;
  return 20 * Math.log10(r2 / (Math.hypot(dRe, dIm) + 1e-12));
}

// Precompute damped Fant Higher-Pole Correction (short high-teen female tube L ≈ 13.8 cm -> F_n = (2n-1)*635 Hz, n=6..30)
// Evaluating HPC on fEff = min(f, 5600) with real acoustic damping avoids undamped pole singularities at 6985/8255/9525 Hz!
function fantHpcDb(f) {
  const fc = Math.min(f, 5600.0);
  const fc2 = fc * fc;
  let sum = 0;
  for (let n = 6; n <= 30; n++) {
    const Fn = (2 * n - 1) * 635.0;
    const Fn2 = Fn * Fn;
    const Bn = 0.16 * Fn;
    sum += 20 * Math.log10(Fn2 / Math.hypot(Fn2 - fc2, fc * Bn));
  }
  return sum;
}

/**
 * Evaluate `demon`'s FIXED harmonic body transfer function (dB relative to H1 = 0 dB)
 * from ONLY physiological coordinates `(f0, driveDb, F1, F2, F3, nasal, constr, place)`.
 */
function evalDemonBodyHarmDb(f, f0, driveDb, F1, F2, F3, nasal, constr, place) {
  const evalAt = (freq) => {
    const soft = clamp((-25.5 - driveDb) / 12.0, 0, 1.5);
    const jaw = clamp((F1 - 710.0) / 240.0, 0, 1.2);
    const back = clamp((2780.0 - F2) / 1300.0, 0, 1.2);
    // Orthogonal physical regimes (strictly 0 on all of m/e/g/a -> zero whack-a-mole!):
    //   round  : protruded lip-rounding horn on back /o/ (F2 < 1500, non-nasal)
    //   closeV : high narrow oral roof on close /u, i/ (F1 < 600, non-nasal)
    const nonNas = clamp((0.25 - nasal) / 0.25, 0, 1.0);
    const round = clamp((1500.0 - F2) / 420.0, 0, 1.0) * nonNas;
    const closeV = clamp((600.0 - F1) / 105.0, 0, 1.0) * nonNas;
    const oct = Math.log2(Math.max(freq, f0) / f0);

    // 1. Fixed `demon` LF flute glottis + lip radiation + damped Fant higher-pole correction:
    //    Effort & jaw openness naturally increase open-quotient H1 prominence (Klatt & Klatt 1990!)
    const h1Lift = 1.6 + 3.4 * soft + 6.9 * jaw;
    const tilt = 11.4 + 0.5 * soft;
    // Above 6.2 kHz, periodic glottal harmonics fade smoothly into turbulent studio air!
    const hiHarmFade = freq > 6100.0 ? -18.0 * clamp((freq - 6100.0) / 2400.0, 0, 1.5) : 0;
    const glottis = h1Lift * Math.exp(-oct / 0.44) - tilt * oct + 0.72 * fantHpcDb(freq) + hiHarmFade;

    // 2. Klatt-Klatt breathy high-teen female bandwidth laws (zero per-vowel tuning!):
    const B1 = (185.0 + 145.0 * jaw) * (1.0 + 0.45 * nasal + 0.30 * constr + 0.22 * soft);
    const B2 = (145.0 + 275.0 * back) * (1.0 - 0.32 * round) * (1.0 + 0.55 * nasal + 0.42 * constr + 0.25 * soft);
    const B3 = (210.0 + 150.0 * back) * (1.0 + 0.45 * nasal + 0.35 * constr);

    // 3. 3 moving oral poles + FIXED demon upper anatomy:
    //    - Subglottal tracheal coupling (narrow ~1255 Hz zero carves H4 without eating H3 + ~1560 Hz pole!)
    //    - Fixed F4 (~4.22 kHz), F5 (~5.66 kHz), 3.52 kHz hypo-zero, and 7.25 kHz piriform canyon
    let vt =
      poleDb(freq, F1, B1) +
      poleDb(freq, F2, B2) +
      poleDb(freq, F3, B3) +
      poleDb(freq, 4220.0, 520.0) +
      poleDb(freq, 5660.0, 280.0) -
      0.48 * poleDb(freq, 3520.0, 520.0) -
      0.85 * poleDb(freq, 7250.0, 920.0) -
      0.46 * poleDb(freq, 1255.0, 150.0) +
      0.38 * poleDb(freq, 1560.0, 260.0);

    // 4. Orthogonal lip-rounding horn (/o/) and high-front palatal roof damping (/i/):
    //    Strictly 0 on all of m/e/g/a!
    if (round > 0.01) {
      vt -= round * 15.5 * clamp((freq - 1550.0) / 1600.0, 0, 1.0);
    }
    const highFrontH = closeV * clamp((F2 - 2200.0) / 550.0, 0, 1.0);
    if (highFrontH > 0.01) {
      vt -= highFrontH * 11.0 * bell(freq, 1850.0, 620.0);
    }

    // 5. Velopharyngeal nasal side-branch (m, n, N):
    if (nasal > 0.01) {
      const fNz = mix(690.0, 1020.0, clamp(place, 0, 1));
      vt += nasal * (-0.58 * poleDb(freq, fNz, 220.0) - 4.0 * clamp((freq - 850.0) / 1500.0, 0, 1));
    }
    // 6. Oral constriction antiresonance (soft voiced velar/alveolar/labial glides g, d, b):
    //    Velar/oral touch naturally shadows >2.55 kHz while preserving H3/F1 resonance!
    if (constr > 0.01) {
      vt += constr * (-10.5 * clamp((freq - 2550.0) / 950.0, 0, 1));
    }
    return glottis + vt;
  };
  return evalAt(f) - evalAt(f0);
}

function polePhase(f, F, B) {
  const bHalf = B * 0.5;
  return -Math.atan2(f * B, F * F - f * f + bHalf * bHalf);
}

/**
 * Analytical minimum-phase response of `demon`'s vocal tract (`F1..F5`), coupling H1..H20
 * coherently to the same living glottal closure pulse instead of random-phase additive oscillators.
 */
function evalDemonBodyMinPhase(freq, driveDb, F1, F2, F3, nasal, constr) {
  const soft = clamp((-25.5 - driveDb) / 12.0, 0, 1.5);
  const jaw = clamp((F1 - 710.0) / 240.0, 0, 1.2);
  const back = clamp((2780.0 - F2) / 1300.0, 0, 1.2);
  const nonNas = clamp((0.25 - nasal) / 0.25, 0, 1.0);
  const round = clamp((1500.0 - F2) / 420.0, 0, 1.0) * nonNas;
  const B1 = (185.0 + 145.0 * jaw) * (1.0 + 0.45 * nasal + 0.30 * constr + 0.22 * soft);
  const B2 = (145.0 + 275.0 * back) * (1.0 - 0.32 * round) * (1.0 + 0.55 * nasal + 0.42 * constr + 0.25 * soft);
  const B3 = (210.0 + 150.0 * back) * (1.0 + 0.45 * nasal + 0.35 * constr);
  return (
    polePhase(freq, F1, B1) +
    polePhase(freq, F2, B2) +
    polePhase(freq, F3, B3) +
    polePhase(freq, 4220.0, 520.0) +
    polePhase(freq, 5660.0, 280.0)
  );
}

/**
 * Physiological glottal-chink aperiodicity fraction α ∈ [0, 0.86] (`1.0–6.2 kHz`):
 * Splits vocal-tract formant power Parseval-conservatively between coherent vocal-fold harmonics
 * `sqrt(1 - α)` and vocal-tract-filtered breath turbulence `sqrt(α)` (zero LTAS drift!).
 * Calibrated directly to REAL demon cycle-to-cycle residual (/e/: -9 dB mid, /a/: -6/-1 dB mid).
 */
function evalDemonBodyChinkAlpha(freq, F1, nasal, constr) {
  if (freq <= 950.0) return 0.0;
  const jaw = clamp((F1 - 710.0) / 240.0, 0, 1.2);
  const nonNas = clamp(1.0 - 0.88 * nasal, 0.12, 1.0);
  const uMid = clamp((freq - 950.0) / 850.0, 0, 1.0);
  const uHi = clamp((freq - 2600.0) / 3400.0, 0, 1.0);
  const aBase = 0.045 * uMid + 0.10 * uHi * uHi;
  const aJaw = jaw * (0.14 * uMid + 0.48 * clamp((freq - 1750.0) / 1400.0, 0, 1.0));
  const aCon = constr * 0.55 * uMid;
  // Preserve delicate F4 (~4.2 kHz) angel-bell harmonics even on open /a/ (REAL hi HNR = 12.4–17.7 dB!)
  const hiCap = 0.72 - 0.18 * clamp((freq - 3800.0) / 1600.0, 0, 1.0);
  return clamp((aBase + aJaw + aCon) * nonNas, 0.0, hiCap);
}

/**
 * Evaluate `demon`'s FIXED studio aerodynamic/aspiration PSD per 1024-FFT bin (dB relative to voiced driveDb!)
 * directly matching her invariant measured high-frequency floor:
 *   < 1.5 kHz : purged crystal quiet (-76..-70 dB/bin -> HNR<1k ≈ +4 dB!)
 *   2.0–4.5k  : mild mouth-cavity aspiration tinted by (F2, F3) (-61..-55 dB/bin)
 *   5.0–6.3k  : fixed laryngeal breath cloud (-48.5 dB/bin rel driveDb)
 *   6.7–7.9k  : fixed 7.25 kHz piriform fossa canyon (-72.5 dB/bin rel driveDb)
 *   8.5–13.0k : fixed studio condenser angel-air revival (-57.5 dB/bin rel driveDb)
 *   13.0–15.6k: smooth organic air dome roll-off (-63..-72 dB/bin)
 */
function evalDemonBodyVoicedAirPsdDb(freq, driveDb, F1, F2, F3, nasal, constr, place) {
  const nasalCut = -18.5 * clamp((nasal - 0.15) / 0.55, 0, 1);
  const loPurge = -24.0 * clamp((1650.0 - freq) / 1050.0, 0, 1);
  // Orthogonal aerodynamic couplings (strictly 0 on all of m/e/g/a!):
  const nonNas = clamp((0.25 - nasal) / 0.25, 0, 1.0);
  const round = clamp((1620.0 - F2) / 480.0, 0, 1.0) * nonNas * clamp((850.0 - F1) / 120.0, 0, 1.0);
  const closeV = clamp((600.0 - F1) / 105.0, 0, 1.0) * nonNas;
  const highFront = closeV * clamp((F2 - 2450.0) / 450.0, 0, 1.0);
  const closeBack = closeV * clamp((2250.0 - F2) / 550.0, 0, 1.0);
  const softAirLift = 1.6 * clamp((-27.5 - driveDb) / 10.0, 0, 1.0) * (1.0 - round);
  const roundAirCut = -21.0 * round * clamp((freq - 1850.0) / 1500.0, 0, 1.0);
  const closeBackAirDim = -6.5 * closeBack * clamp((freq - 4200.0) / 1800.0, 0, 1.0);
  const palatalAirLift = highFront * (7.8 * bell(freq, 5450.0, 1050.0) + 3.8 * bell(freq, 10400.0, 2200.0));

  // Subtle oral-cavity coloring of aspiration in 1.6-4.6 kHz (breathy turbulence passes through F2/F3!)
  const oralColor =
    (freq > 1400 && freq < 5000)
      ? 0.24 * clamp(poleDb(freq, F2, 340.0), -10, 12) + 0.14 * clamp(poleDb(freq, F3, 420.0), -8, 10)
      : 0;

  // Fixed `demon` studio high-band architecture (invariant across e, g, a!):
  // Baseline = driveDb - 61.5 dB/bin -> cloud55 = -46.5, canyon72 = -76.5, angelAir = -56.8!
  const cloud55 = 15.2 * bell(freq, 5600.0, 820.0);           // 4.8–6.4 kHz breath cloud (-46.3 dB/bin)
  const canyon72 = -15.5 * bell(freq, 7350.0, 680.0);         // 7.25 kHz piriform fossa canyon (-77 dB/bin!)
  const angelAir = 5.4 * bell(freq, 11400.0, 2100.0) + 1.8 * bell(freq, 9500.0, 850.0); // 8.8–13.5 kHz (-56.5 dB/bin)
  // Zero-mean 13.8 cm upper-tube standing-wave air ripples (>8.2 kHz): natural silky horizontal air bands!
  const tubeRipple = freq > 8200.0 ? 2.2 * Math.sin(TWO_PI * (freq - 8200.0) / 1450.0) * clamp((freq - 8200.0) / 1200.0, 0, 1) : 0;
  const backHiSoft = -9.5 * clamp((2200.0 - F2) / 650.0, 0, 1) * clamp((freq - 12200.0) / 2200.0, 0, 1);
  const topRoll = freq > 13000.0 ? -15.5 * Math.pow(clamp((freq - 13000.0) / 2800.0, 0, 1), 1.35) : 0;
  // Soft voiced-stop constriction adds natural velar/alveolar frication turbulence near place
  const constrTurbulence = constr > 0.30
    ? 9.5 * (constr - 0.30) * bell(freq, mix(1800.0, 4200.0, place), 950.0)
    : 0;

  return driveDb - 61.5 + loPurge + oralColor + cloud55 + canyon72 + angelAir + tubeRipple + backHiSoft + topRoll + constrTurbulence + nasalCut + softAirLift + roundAirCut + closeBackAirDim + palatalAirLift;
}

/**
 * Evaluate `demon`'s FIXED unvoiced consonant relative spectral shape (dB) from `(place, F2)`
 * through the exact same `7.25 kHz` piriform fossa canyon & `15.6 kHz` studio mic!
 * Note: `decodeDm02` Parseval-normalizes total unvoiced bin power directly to `driveDb`, making
 * clipping slaps mathematically impossible regardless of consonant place or vowel coarticulation.
 */
function evalDemonBodyUnvoicedPsdDb(freq, driveDb, F2, place) {
  // Place continuum measured directly from REAL demon (/k/ before o, /k/ before u, /r/ before i, /sh, s/):
  //   < 0.26     : back-velar /k/ before rounded /o/, or /h, p/ -> 0.5k pop + 1.1k peak, deep >2.2k rolloff!
  //   0.26..0.58 : velar /k/ before /u, a, e, i/ -> proud 1.85-2.35k burst + 4.1k valley + 5.6k/10.2k demon air
  //   0.58..0.80 : alveolar tap/stop /r, t/ -> 0.5k pop + crisp 3.3k burst + 5.6k/10.2k demon air
  //   >= 0.80    : sibilants /sh, ch/ (~3.9k hush) .. /s, ts/ (~5.6k silk) with 7.3k canyon & gentle >11k rolloff
  const isSib = clamp((place - 0.78) / 0.10, 0, 1);
  const isBack = clamp((0.26 - place) / 0.16, 0, 1);
  const loPopGain = isBack > 0.4 ? 13.5 : 9.5;
  const loPop = (1.0 - isSib) * loPopGain * bell(freq, 520.0, 340.0) - isSib * 24.0 * clamp((2200.0 - freq) / 1800.0, 0, 1);

  let centerHz, bwHz, peakGain;
  if (place < 0.26) {
    centerHz = clamp(F2 * 0.96, 950.0, 1550.0);
    bwHz = 420.0;
    peakGain = 9.5;
  } else if (place < 0.58) {
    // Velar /k/ burst tracks front cavity gently (~1.95 kHz before /u, a/, ~2.35 kHz before /e, i/)
    centerHz = clamp(mix(2050.0, F2 * 0.94, 0.42), 1920.0, 2550.0);
    bwHz = 500.0;
    peakGain = 17.5;
  } else if (place < 0.80) {
    centerHz = mix(2950.0, 3650.0, (place - 0.58) / 0.22);
    bwHz = 620.0;
    peakGain = 14.5;
  } else {
    // Silky studio female sibilants: postalveolar /sh, ch/ (~3.9 kHz) -> alveolar /s, ts/ (~5.6 kHz)
    centerHz = mix(3850.0, 5600.0, (place - 0.80) / 0.20);
    bwHz = 1200.0;
    peakGain = 16.5;
  }

  const mainPeak = peakGain * bell(freq, centerHz, bwHz);
  const backCut = -24.0 * isBack * clamp((freq - 1750.0) / 1400.0, 0, 1.15);
  // Real demon /k/ carves an oral anti-resonance valley around 4.2 kHz, then revives gently in her 5.6k & 10.2k studio air
  const midValley = -(1.0 - isSib) * (1.0 - isBack) * 14.0 * bell(freq, 4200.0, 720.0)
    - (1.0 - isSib) * 15.5 * clamp((freq - 2700.0) / 3400.0, 0, 1.0);
  const airSheen = (1.0 - isBack) * (
    (10.5 - 4.0 * isSib) * bell(freq, 5600.0, 820.0) +
    (4.2 - 1.0 * isSib) * bell(freq, 10200.0, 1950.0)
  );
  const canyon72 = -15.5 * bell(freq, 7300.0, 680.0);
  const topStart = isSib > 0.3 ? 11200.0 : 13200.0;
  const topRoll = freq > topStart ? -18.0 * clamp((freq - topStart) / 2600.0, 0, 1.2) : 0;

  return driveDb - 26.0 + loPop + mainPeak + backCut + midValley + airSheen + canyon72 + topRoll;
}

// ---------------------------------------------------------------------------
// Binary Pack / Parse (`8 B / 10 ms = 6.4 kbps`)
// ---------------------------------------------------------------------------
function buildDm02Bytes(rows, sr = DM02_SR, hop = DM02_HOP) {
  const nRows = rows.length;
  const buf = Buffer.alloc(DM02_HEADER_BYTES + nRows * DM02_ROW_BYTES);
  buf.write(DM02_MAGIC, 0, 4, "ascii");
  buf.writeUInt16LE(DM02_VERSION, 4);
  buf.writeUInt32LE(sr, 6);
  buf.writeUInt16LE(hop, 10);
  buf.writeUInt32LE(nRows, 12);

  for (let i = 0; i < nRows; i++) {
    const r = rows[i] || {};
    const off = DM02_HEADER_BYTES + i * DM02_ROW_BYTES;
    const f0 = clampDemonBodyF0(r.f0 ?? 0);
    const driveDb = r.driveDb ?? -96;
    const isSilent = driveDb <= DM02_DRIVE_MIN + 0.5 && f0 === 0;

    if (isSilent) continue; // all-zero row = studio silence

    const f0Q = f0 > 0
      ? clamp(Math.round(1 + ((f0 - DM02_F0_MIN) / (DM02_F0_MAX - DM02_F0_MIN)) * 65534), 1, 65535)
      : 0;
    const driveU8 = clamp(Math.round(1 + ((clamp(driveDb, DM02_DRIVE_MIN, DM02_DRIVE_MAX) - DM02_DRIVE_MIN) / (DM02_DRIVE_MAX - DM02_DRIVE_MIN)) * 254), 1, 255);
    const f1U8 = clamp(Math.round(((clamp(r.f1 ?? 550, DM02_F1_MIN, DM02_F1_MAX) - DM02_F1_MIN) / (DM02_F1_MAX - DM02_F1_MIN)) * 255), 0, 255);
    const f2U8 = clamp(Math.round(((clamp(r.f2 ?? 1900, DM02_F2_MIN, DM02_F2_MAX) - DM02_F2_MIN) / (DM02_F2_MAX - DM02_F2_MIN)) * 255), 0, 255);
    const f3U8 = clamp(Math.round(((clamp(r.f3 ?? 3200, DM02_F3_MIN, DM02_F3_MAX) - DM02_F3_MIN) / (DM02_F3_MAX - DM02_F3_MIN)) * 255), 0, 255);
    const nasalU8 = clamp(Math.round(clamp(r.nasal ?? 0, 0, 1) * 255), 0, 255);
    const constrQ = clamp(Math.round(clamp(r.constr ?? 0, 0, 1) * 15), 0, 15);
    const placeQ = clamp(Math.round(clamp(r.place ?? 0.5, 0, 1) * 15), 0, 15);

    buf.writeUInt16LE(f0Q, off);
    buf[off + 2] = driveU8;
    buf[off + 3] = f1U8;
    buf[off + 4] = f2U8;
    buf[off + 5] = f3U8;
    buf[off + 6] = nasalU8;
    buf[off + 7] = (placeQ << 4) | constrQ;
  }
  return buf;
}

function parseDm02Bytes(buf) {
  if (!Buffer.isBuffer(buf) || buf.length < DM02_HEADER_BYTES) {
    throw new Error("DM02: invalid buffer");
  }
  const magic = buf.toString("ascii", 0, 4);
  if (magic !== DM02_MAGIC) throw new Error(`DM02: bad magic ${magic}`);
  const version = buf.readUInt16LE(4);
  const sr = buf.readUInt32LE(6);
  const hop = buf.readUInt16LE(10);
  const nRows = buf.readUInt32LE(12);
  const rows = new Array(nRows);

  for (let i = 0; i < nRows; i++) {
    const off = DM02_HEADER_BYTES + i * DM02_ROW_BYTES;
    const f0Q = buf.readUInt16LE(off);
    const driveU8 = buf[off + 2];
    const f0 = f0Q > 0 ? DM02_F0_MIN + ((f0Q - 1) / 65534) * (DM02_F0_MAX - DM02_F0_MIN) : 0;
    const driveDb = driveU8 > 0 ? DM02_DRIVE_MIN + ((driveU8 - 1) / 254) * (DM02_DRIVE_MAX - DM02_DRIVE_MIN) : -96;
    const f1 = DM02_F1_MIN + (buf[off + 3] / 255) * (DM02_F1_MAX - DM02_F1_MIN);
    const f2 = DM02_F2_MIN + (buf[off + 4] / 255) * (DM02_F2_MAX - DM02_F2_MIN);
    const f3 = DM02_F3_MIN + (buf[off + 5] / 255) * (DM02_F3_MAX - DM02_F3_MIN);
    const nasal = buf[off + 6] / 255;
    const cp = buf[off + 7];
    const constr = (cp & 0x0f) / 15;
    const place = ((cp >> 4) & 0x0f) / 15;
    rows[i] = { f0, driveDb, f1, f2, f3, nasal, constr, place };
  }
  return { version, sr, hop, rows };
}

/**
 * Build a DM02 binary from a dead-simple gesture list:
 *   e.g. [{ ms: 45, sym: "m", f0: 325 }, { ms: 95, sym: "e", f0: 312 }, ...]
 * The writer supplies ZERO EQ, ZERO glottal tilt, ZERO air, ZERO bandwidths, ZERO coarticulation!
 */
function buildDm02FromGestures(events, options = {}) {
  const leadMs = options.leadMs ?? 40;
  const tailMs = options.tailMs ?? 60;
  const defaultF0 = options.f0 ?? 285;
  const defaultDrive = options.driveDb ?? -27.0;
  const rows = [];
  for (let i = 0; i < Math.round(leadMs / 10); i++) rows.push({ f0: 0, driveDb: -96 });

  for (const ev of events) {
    const nF = Math.max(1, Math.round((ev.ms ?? 80) / 10));
    const g = DM02_GESTURES[ev.sym] || DM02_GESTURES.a;
    const isSil = ev.sym === "sil" || ev.sym === "_";
    const isUnv = ev.unvoiced ?? (g.constr >= 0.92 && !ev.voiced);
    for (let j = 0; j < nF; j++) {
      if (isSil) {
        rows.push({ f0: 0, driveDb: -96 });
      } else {
        const u = nF > 1 ? j / (nF - 1) : 0.5;
        const f0 = isUnv ? 0 : (ev.f0End !== undefined ? mix(ev.f0 ?? defaultF0, ev.f0End, u) : (ev.f0 ?? defaultF0));
        const driveDb = ev.driveDb ?? (isUnv ? -45.0 : defaultDrive);
        rows.push({
          f0,
          driveDb,
          f1: ev.f1 ?? g.f1,
          f2: ev.f2 ?? g.f2,
          f3: ev.f3 ?? g.f3,
          nasal: ev.nasal ?? g.nasal,
          constr: ev.constr ?? g.constr,
          place: ev.place ?? g.place,
        });
      }
    }
  }
  for (let i = 0; i < Math.round(tailMs / 10); i++) rows.push({ f0: 0, driveDb: -96 });
  return buildDm02Bytes(rows, DM02_SR, DM02_HOP);
}

function pctArr(arr, q) {
  if (!arr.length) return 0;
  const s = arr.slice().sort((a, b) => a - b);
  return s[clamp(Math.floor((s.length - 1) * q), 0, s.length - 1)];
}

/**
 * Decode DM02 (`8 B / 10 ms`) strictly through `demon`'s locked physical vocal instrument!
 *
 * Pass 1: Physical Articulatory Inertia + Breath/Glottal Mechanics (INSIDE THE FORMAT!)
 *   - Mass-spring vocal-tract smoothing (`F1, F2, F3, nasal, constr`) makes synthetic step-cuts
 *     physically impossible — every mouth transition glides smoothly and diagonally!
 *   - Automatic nasal/constriction acoustic pressure law (nasals swell softly -6 dB, intervocalic
 *     soft stops dip -2.0 dB instead of digging vertical trenches!).
 *   - If input is flat robot pitch/drive (tofu/monotone), applies `demon`'s natural high-teen
 *     opening-to-settling breath & pitch arc automatically!
 * Pass 2: Sample-accurate HNM through `demon`'s fixed LF flute glottis, fixed upper anatomy,
 *         4.7 kHz crystal bell harmonics, and glottal-cycle pitch-synchronous studio air!
 */
function decodeDm02(buf, options = {}) {
  const { sr, hop, rows } = parseDm02Bytes(buf);
  const nRows = rows.length;
  const totalSamples = nRows * hop;
  const out = new Float32Array(totalSamples);
  const rng = makeRng(options.seed ?? 20260419);

  const fVoiced = new Uint8Array(nRows);
  const fUnvoiced = new Uint8Array(nRows);
  const fF0 = new Float64Array(nRows);
  const fDrive = new Float64Array(nRows);
  const f1Arr = new Float64Array(nRows);
  const f2Arr = new Float64Array(nRows);
  const f3Arr = new Float64Array(nRows);
  const nasArr = new Float64Array(nRows);
  const conArr = new Float64Array(nRows);
  const plcArr = new Float64Array(nRows);

  const voicedDrives = [];
  const voicedF0St = [];
  for (let i = 0; i < nRows; i++) {
    const r = rows[i];
    fVoiced[i] = r.f0 > 0 && r.driveDb > DM02_DRIVE_MIN + 1 ? 1 : 0;
    fUnvoiced[i] = !fVoiced[i] && r.driveDb > DM02_DRIVE_MIN + 2 ? 1 : 0;
    fF0[i] = r.f0;
    fDrive[i] = r.driveDb;
    f1Arr[i] = r.f1;
    f2Arr[i] = r.f2;
    f3Arr[i] = r.f3;
    nasArr[i] = r.nasal;
    conArr[i] = r.constr;
    plcArr[i] = r.place;
    if (fVoiced[i]) {
      voicedDrives.push(r.driveDb);
      voicedF0St.push(12 * Math.log2(r.f0 / 285));
    }
  }

  // Detect whether writer supplied already-living WTW contours or dumb/flat gesture steps
  const driveSpread = pctArr(voicedDrives, 0.85) - pctArr(voicedDrives, 0.15);
  const f0SpreadSt = pctArr(voicedF0St, 0.85) - pctArr(voicedF0St, 0.15);
  const flatDriveAmt = clamp((4.5 - driveSpread) / 3.5, 0, 1);
  const flatPitchAmt = clamp((1.6 - f0SpreadSt) / 1.2, 0, 1);

  // -------------------------------------------------------------------------
  // Pass 1: Physical Vocal-Tract Inertia & Breath Dynamics (THE FORMAT LAWS!)
  // -------------------------------------------------------------------------
  // 1A) Physical jaw/tongue/velum inertia across every contiguous voiced span:
  //     Smooths vowels smoothly while preserving crisp bilabial/velar release transitions!
  const smoothSpan = (arr, passes, alpha = 0.22) => {
    const tmp = new Float64Array(nRows);
    for (let p = 0; p < passes; p++) {
      tmp.set(arr);
      for (let i = 0; i < nRows; i++) {
        if (!fVoiced[i]) continue;
        const l = i > 0 && fVoiced[i - 1] ? arr[i - 1] : arr[i];
        const r = i + 1 < nRows && fVoiced[i + 1] ? arr[i + 1] : arr[i];
        tmp[i] = alpha * l + (1 - 2 * alpha) * arr[i] + alpha * r;
      }
      arr.set(tmp);
    }
  };
  smoothSpan(f1Arr, 1, 0.22);
  smoothSpan(f2Arr, 2, 0.22);
  smoothSpan(f3Arr, 1, 0.22);
  smoothSpan(nasArr, 1, 0.16);
  smoothSpan(conArr, 1, 0.16);
  smoothSpan(fF0, 2, 0.22);

  // 1A-bis) Anticipatory unvoiced stop coarticulation:
  //         Real oral stops (/k, t, p, r/) shape their front cavity to match the upcoming vowel!
  //         A velar /k/ before rounded /o/ (F2 < 1400) naturally shifts back-velar (place ~0.16).
  for (let i = 0; i < nRows; i++) {
    if (!fUnvoiced[i]) continue;
    let nextF2 = 0;
    for (let k = 1; k <= 5 && i + k < nRows; k++) {
      if (fVoiced[i + k]) { nextF2 = f2Arr[i + k]; break; }
    }
    if (nextF2 > 0 && plcArr[i] < 0.78) {
      f2Arr[i] = nextF2;
      if (plcArr[i] >= 0.28 && plcArr[i] <= 0.56 && nextF2 < 1380) {
        plcArr[i] = 0.16;
      }
    }
  }

  // 1B) Physiological aerodynamics & prosody law per voiced span:
  //     - Nasals naturally radiate -7.8 dB less acoustic power than open vowels (nasal side-branch physics!)
  //     - Soft oral constriction naturally reduces radiation by -10.5 dB * constr (~-3 dB soft velar dip, never a vertical cut!)
  //     - Onset/offset breath swell & organic laryngeal spin-down (prevents synthetic laser-cut endings!)
  //     - If the writer gave flat pitch (dumb monotone input), apply demon's buoyant opening-to-settling diagonal glide!
  const releaseBurst = new Float64Array(nRows);
  for (let a = 0, b; a < nRows; a = b) {
    if (!fVoiced[a]) {
      if (fUnvoiced[a]) {
        b = a + 1;
        while (b < nRows && fUnvoiced[b]) b++;
        const uLen = b - a;
        if (plcArr[a] >= 0.80) {
          // Physical female sibilant silk envelope (gentle attack/decay & aerodynamic -48.5 dB ceiling -> zero click slaps!)
          for (let i = a; i < b; i++) {
            const k = i - a;
            const env = uLen > 2 ? (k === 0 || k === uLen - 1 ? -4.0 : 0.0) : 0.0;
            fDrive[i] = clamp(Math.min(fDrive[i], -48.5) + env, -74, -46.5);
          }
        } else if (flatDriveAmt > 0.05 && uLen >= 2) {
          // Natural unvoiced stop burst decay when writer passed flat gesture drive (e.g. /k/: -41 -> -52 dB)
          for (let i = a; i < b; i++) {
            const k = i - a;
            fDrive[i] = clamp(fDrive[i] + flatDriveAmt * (k === 0 ? 3.5 : -6.5 * (k / Math.max(1, uLen - 1))), -74, -34);
          }
        }
        continue;
      }
      b = a + 1;
      continue;
    }
    b = a + 1;
    while (b < nRows && fVoiced[b]) b++;
    const len = b - a;

    for (let i = a; i < b; i++) {
      const j = i - a;
      const rem = b - 1 - i;
      const u = len > 1 ? j / (len - 1) : 0.5;

      // Natural aerodynamic radiation loss from nasal/oral constriction & onset/offset breath ramp
      // Applied smoothly when writer passed flat/raw gesture drive (`flatDriveAmt > 0`)!
      if (flatDriveAmt > 0.05) {
        const nasLoss = -7.8 * Math.pow(nasArr[i], 1.15);
        const conLoss = -10.5 * conArr[i] * (1 - nasArr[i]);
        const jawRad = 0.6 * clamp((f1Arr[i] - 630) / 280, -0.5, 1.0);
        const onRamp = j < 4 ? -19.0 * Math.pow(1 - j / 4, 1.85) : 0;
        const offRamp = rem < 2 ? -4.5 * Math.pow(1 - rem / 2, 1.35) : 0;
        const breathArc = 1.6 * Math.exp(-u / 0.45) - 1.8 * Math.pow(u, 1.35);
        fDrive[i] = clamp(fDrive[i] + flatDriveAmt * (nasLoss + conLoss + jawRad + onRamp + offRamp + breathArc), -78, -21);
      }

      // Natural aerodynamic micro-burst when an oral constriction releases into an open vowel (g/d/b -> V)
      if (i > a && conArr[i - 1] > 0.18 && conArr[i] < conArr[i - 1] - 0.08) {
        releaseBurst[i] = clamp((conArr[i - 1] - conArr[i]) * 2.2, 0, 1);
      }

      // Natural high-teen diagonal F0 sweep if writer gave flat monotone pitch!
      if (flatPitchAmt > 0.05) {
        // Gentle buoyant entry (~328 Hz on nasal/opening) sweeping diagonally down to warm settling (~260 Hz)
        const targetHz = mix(326.0, 258.0, Math.pow(u, 0.95)) + (nasArr[i] > 0.5 && u < 0.25 ? 10.0 * (1 - u / 0.25) : 0);
        fF0[i] = clampDemonBodyF0(mix(fF0[i], targetHz, flatPitchAmt));
      }
    }

    // Physiological 20 ms laryngeal spin-down tail into trailing silence (makes vertical laser cuts impossible!)
    if (flatDriveAmt > 0.05 && b < nRows && !fVoiced[b] && !fUnvoiced[b]) {
      const tailSteps = Math.min(2, nRows - b);
      for (let t = 0; t < tailSteps; t++) {
        const idx = b + t;
        if (fVoiced[idx] || fUnvoiced[idx]) break;
        fVoiced[idx] = 1;
        fF0[idx] = fF0[b - 1];
        fDrive[idx] = clamp(fDrive[b - 1] - (t === 0 ? 11.0 : 24.0), -78, -24);
        f1Arr[idx] = f1Arr[b - 1];
        f2Arr[idx] = f2Arr[b - 1];
        f3Arr[idx] = f3Arr[b - 1];
        nasArr[idx] = nasArr[b - 1];
        conArr[idx] = conArr[b - 1];
        plcArr[idx] = plcArr[b - 1];
      }
      b += tailSteps;
    }
  }
  smoothSpan(fDrive, 1, 0.14);
  smoothSpan(fF0, 1, 0.20);

  // -------------------------------------------------------------------------
  // Pass 2: Precompute Exact Harmonic Amplitudes, Vocal-Tract Minimum Phases &
  //         Parseval-Conserving Glottal-Chink Split through `demon`'s Fixed Body
  // -------------------------------------------------------------------------
  const MAX_H = 44; // Up to ~10.5 kHz
  const frameHarmAmp = new Array(nRows);
  const frameHarmPh = new Array(nRows);
  const frameMaxK = new Int32Array(nRows);
  const frameNormScale = new Float64Array(nRows);
  const zeroPh = new Float64Array(MAX_H + 1);

  for (let i = 0; i < nRows; i++) {
    if (fVoiced[i]) {
      const f0 = fF0[i];
      const drive = fDrive[i];
      const maxK = Math.min(MAX_H, Math.floor(10500 / Math.max(DM02_F0_MIN, f0)));
      frameMaxK[i] = maxK;
      const amps = new Float64Array(MAX_H + 1);
      const phs = new Float64Array(MAX_H + 1);
      // Compute relative harmonic transfer through `demon`'s FIXED physical body, then RMS-normalize so total harmonic power = drive!
      let powSum = 0;
      const relLin = new Float64Array(maxK + 1);
      for (let k = 1; k <= maxK; k++) {
        const relDb = evalDemonBodyHarmDb(f0 * k, f0, drive, f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i], plcArr[i]);
        const a = dbToLin(relDb);
        relLin[k] = a;
        powSum += 0.5 * a * a;
      }
      const normScale = dbToLin(drive) / Math.sqrt(Math.max(powSum, 1e-18));
      frameNormScale[i] = normScale;
      const baseVtPh = evalDemonBodyMinPhase(f0, drive, f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i]);
      for (let k = 1; k <= maxK; k++) {
        const fk = f0 * k;
        const alpha = evalDemonBodyChinkAlpha(fk, f1Arr[i], nasArr[i], conArr[i]);
        // Parseval split: periodic part gets sqrt(1 - alpha); exact complement alpha enters formant-filtered chink breath!
        amps[k] = relLin[k] * normScale * Math.sqrt(1.0 - alpha);
        if (k <= 4) {
          phs[k] = DEMON_GLOTTAL_PHASE[k - 1];
        } else {
          const gBase = k <= 12 ? DEMON_GLOTTAL_PHASE[k - 1] : -0.7;
          phs[k] = gBase + evalDemonBodyMinPhase(fk, drive, f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i]) - baseVtPh;
        }
      }
      frameHarmAmp[i] = amps;
      frameHarmPh[i] = phs;
    } else {
      frameMaxK[i] = 0;
      frameNormScale[i] = 0;
      frameHarmAmp[i] = new Float64Array(MAX_H + 1);
      frameHarmPh[i] = zeroPh;
    }
  }

  // -------------------------------------------------------------------------
  // Pass 3: Living Vocal-Fold Oscillator (Cycle-Accurate Mucosal Jitter/Shimmer +
  //         Minimum-Phase Coherent Harmonics + Parseval-Fused Formant Breath +
  //         Natural Aerodynamic Studio Air OLA)
  // -------------------------------------------------------------------------
  const gauss = () => {
    const u1 = Math.max(1e-9, rng());
    const u2 = rng();
    return Math.sqrt(-2.0 * Math.log(u1)) * Math.cos(TWO_PI * u2);
  };

  const wPhCur = new Float64Array(MAX_H + 1);
  const wPhTgt = new Float64Array(MAX_H + 1);
  const wAmpCur = new Float64Array(MAX_H + 1);
  const wAmpTgt = new Float64Array(MAX_H + 1);
  const ph1Buf = new Float64Array(hop);
  const shimBuf = new Float64Array(hop);
  const wrapMask = new Uint8Array(hop);

  const halfN = FFT_N >> 1;
  const fftRe = new Float64Array(FFT_N);
  const fftIm = new Float64Array(FFT_N);
  const binLin = new Float64Array(halfN);
  const airStreak = new Float64Array(halfN); // Persistent AR(1) horizontal breath filament modulation (>4.5 kHz)
  const zeroAmps = new Float64Array(MAX_H + 1);

  let phi1 = rng() * TWO_PI;
  let jitTgt = 0;
  let jitCur = 0;
  let shimTgt = 0;
  let shimCur = 0;

  // Locate active utterance span for living interior studio velvet floor (-75.5 dB, matches REAL -74..-78 dB!)
  let firstAct = nRows, lastAct = -1;
  for (let i = 0; i < nRows; i++) {
    if (fVoiced[i] || fUnvoiced[i]) {
      if (i < firstAct) firstAct = i;
      if (i > lastAct) lastAct = i;
    }
  }

  const invHop = 1 / hop;
  const chinkBins = new Float64Array(halfN);

  for (let i = 0; i < nRows; i++) {
    const baseIdx = i * hop;
    const v0 = fVoiced[i] === 1;
    const v1 = i + 1 < nRows && fVoiced[i + 1] === 1;
    const f0Start = v0 ? fF0[i] : (v1 ? fF0[i + 1] : 285);
    const f0End = v1 ? fF0[i + 1] : f0Start;
    const aStart = frameHarmAmp[i];
    const aEnd = i + 1 < nRows ? frameHarmAmp[i + 1] : zeroAmps;
    const pStart = v0 ? frameHarmPh[i] : (v1 ? frameHarmPh[i + 1] : zeroPh);
    const pEnd = v1 ? frameHarmPh[i + 1] : pStart;
    const maxActiveK = Math.max(frameMaxK[i], i + 1 < nRows ? frameMaxK[i + 1] : 0);

    const phi1Start = phi1;
    const dPhi1_0 = (TWO_PI * f0Start) / sr;
    const dPhi1_1 = (TWO_PI * f0End) / sr;
    const ddPhi1 = (dPhi1_1 - dPhi1_0) * invHop;

    const isOnset = !v0 && v1;
    const isRelease = v0 && !v1;
    const onsetStartS = isOnset ? hop - 192 : 0;
    const jawCur = v0 ? clamp((f1Arr[i] - 710.0) / 240.0, 0, 1.2) : (v1 ? clamp((f1Arr[i + 1] - 710.0) / 240.0, 0, 1.2) : 0);
    const nasCur = v0 ? nasArr[i] : (v1 ? nasArr[i + 1] : 0);
    const softCur = v0 ? clamp((-29.0 - fDrive[i]) / 12.0, 0, 1.0) : 0;

    // 3A) Integrate SINGLE living glottal clock (0.44% elastic mucosal jitter + 0.25 dB correlated shimmer)
    let ph1 = phi1Start;
    let dPh1 = dPhi1_0;
    const jitScale = (1.0 + 0.45 * jawCur + 0.25 * softCur) * (1.0 - 0.35 * nasCur);
    const shimScale = (1.0 + 0.40 * jawCur + 0.25 * softCur) * (1.0 - 0.35 * nasCur);
    wrapMask.fill(0);
    if (!v0 && !v1) {
      jitTgt *= 0.5;
      shimTgt *= 0.5;
    }
    for (let s = 0; s < hop; s++) {
      jitCur += (jitTgt - jitCur) * 0.045;
      shimCur += (shimTgt - shimCur) * 0.045;
      ph1Buf[s] = ph1;
      shimBuf[s] = shimCur;
      ph1 += dPh1 * (1.0 + jitCur);
      dPh1 += ddPhi1;
      if (ph1 >= TWO_PI) {
        ph1 -= TWO_PI;
        wrapMask[s] = 1;
        // Elastic mucosal fold period jitter (REAL lag1_r ≈ -0.45) + warm subglottal shimmer (lag1_r ≈ +0.62)
        jitTgt = clamp(-0.45 * jitTgt + 0.893 * 0.0036 * jitScale * gauss(), -0.015, 0.015);
        shimTgt = clamp(0.62 * shimTgt + 0.785 * 0.028 * shimScale * gauss(), -0.10, 0.10);
      }
    }
    phi1 = ph1;

    // 3B) Coherent minimum-phase harmonics (H1..maxActiveK) riding on the living glottal clock
    if (v0 || v1) {
      for (let k = 1; k <= maxActiveK; k++) {
        const a0 = aStart[k];
        const a1 = aEnd[k];
        if (a0 < 1e-6 && a1 < 1e-6) continue;
        const ph0 = pStart[k];
        const ph1End = pEnd[k];
        const hFreq = 0.5 * (f0Start + f0End) * k;
        // Calibrated per-harmonic mucosal phase wander (REAL: R2=0.98, R3=0.95, R5..12=0.57 on /e/, 0.36 on /a/)
        const sigPh = k === 1 ? 0.0
          : k === 2 ? 0.09
          : k === 3 ? 0.18
          : k === 4 ? (0.42 + 0.35 * jawCur)
          : clamp((0.58 + 0.62 * jawCur) * clamp((hFreq - 900.0) / 1400.0, 0.35, 1.0)
              + (hFreq > 5200.0 ? 0.45 * clamp((hFreq - 5200.0) / 2600.0, 0, 1.0) : 0), 0.25, 1.65) * (1.0 - 0.55 * nasCur);
        const sigAmp = k <= 2 ? 0.0 : clamp(0.042 * clamp((hFreq - 800.0) / 2200.0, 0, 1.0) * (1.0 + 0.45 * jawCur), 0, 0.09);

        let wpc = wPhCur[k];
        let wpt = wPhTgt[k];
        let wac = wAmpCur[k];
        let wat = wAmpTgt[k];

        for (let s = 0; s < hop; s++) {
          if (wrapMask[s] && k >= 2) {
            wpt = clamp(0.56 * wpt + 0.828 * sigPh * gauss(), -3.14, 3.14);
            wat = sigAmp > 0 ? clamp(0.58 * wat + 0.815 * sigAmp * gauss(), -0.22, 0.22) : 0;
          }
          wpc += (wpt - wpc) * 0.04;
          wac += (wat - wac) * 0.04;
          const u = isOnset ? (s < onsetStartS ? 0 : (s - onsetStartS) / 192)
            : isRelease ? s * invHop
            : s * invHop;
          const amp = (a0 * (1 - u) + a1 * u) * (1.0 + shimBuf[s] + wac);
          if (amp > 1e-7) {
            const basePh = ph0 + (ph1End - ph0) * u;
            out[baseIdx + s] += amp * Math.sin(k * ph1Buf[s] + basePh + wpc);
          }
        }
        wPhCur[k] = wpc;
        wPhTgt[k] = wpt;
        wAmpCur[k] = wac;
        wAmpTgt[k] = wat;
      }
    }

    // 3C) Parseval-Exact Fused Formant-Filtered Glottal-Chink Breath + Studio Air / Unvoiced / Velvet Floor OLA
    const isInteriorSilence = !v0 && fUnvoiced[i] === 0 && i > firstAct && i < lastAct;
    if (v0 || fUnvoiced[i] === 1 || isInteriorSilence) {
      fftRe.fill(0);
      fftIm.fill(0);
      const rBurst = releaseBurst[i];
      const burstCenter = clamp(f2Arr[i] * 0.95, 1600, 3400);
      let maxBin = 3;
      let powSum = 0;

      // Precompute vocal-tract continuous harmonic transfer on every 2nd bin (94 Hz grid) for exact Parseval chink fusion!
      if (v0) {
        const f0i = fF0[i];
        const drvi = fDrive[i];
        const nSc = frameNormScale[i];
        const invBinsPerHarm = sr / Math.max(f0i * FFT_N, sr);
        const hiBin = Math.min(halfN - 1, Math.ceil((6500.0 * FFT_N) / sr));
        const loBin = Math.max(3, Math.floor((940.0 * FFT_N) / sr));
        chinkBins.fill(0, 0, hiBin + 2);
        for (let bin = loBin; bin <= hiBin; bin += 2) {
          const freq = (bin * sr) / FFT_N;
          const alpha = evalDemonBodyChinkAlpha(freq, f1Arr[i], nasArr[i], conArr[i]);
          if (alpha > 1e-4) {
            const aCont = dbToLin(evalDemonBodyHarmDb(freq, f0i, drvi, f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i], plcArr[i])) * nSc;
            chinkBins[bin] = alpha * 0.5 * aCont * aCont * invBinsPerHarm;
          }
        }
        for (let bin = loBin + 1; bin < hiBin; bin += 2) {
          chinkBins[bin] = 0.5 * (chinkBins[bin - 1] + chinkBins[bin + 1]);
        }
      }

      for (let bin = 3; bin < halfN; bin++) {
        const freq = (bin * sr) / FFT_N;
        if (freq > 15800) break;
        maxBin = bin;

        if (v0) {
          let psdDb = evalDemonBodyVoicedAirPsdDb(freq, fDrive[i], f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i], plcArr[i]);
          if (rBurst > 0.05) psdDb += rBurst * 6.5 * bell(freq, burstCenter, 680.0);
          let airLin = dbToLin(psdDb);
          // Feathery horizontal breath-filament AR(1) modulation (>4.5 kHz, mean-square neutral!)
          if (freq > 4500) {
            airStreak[bin] = 0.74 * airStreak[bin] + 0.26 * (rng() * 2 - 1) * 1.15;
            airLin *= clamp(1.0 + airStreak[bin], 0.42, 1.75) * 0.96;
          }
          const pChink = freq <= 6500 ? chinkBins[bin] : 0;
          binLin[bin] = Math.sqrt(airLin * airLin + pChink);
        } else if (fUnvoiced[i] === 1) {
          const lin = dbToLin(evalDemonBodyUnvoicedPsdDb(freq, fDrive[i], f2Arr[i], plcArr[i]));
          binLin[bin] = lin;
          powSum += lin * lin;
        } else {
          // Warm velvet studio room-air stillness during stop closures/pauses (-75.5 dB total RMS!)
          const pink = 1.0 / Math.pow(Math.max(freq, 220.0) / 500.0, 0.45);
          const canyon = freq > 6500 && freq < 8200 ? 0.45 : 1.0;
          const lin = pink * canyon;
          binLin[bin] = lin;
          powSum += lin * lin;
        }
      }

      // Exact Parseval power scaling:
      //   - Voiced air + chink breath uses direct calibrated Parseval per-bin power
      //   - Unvoiced consonants normalize total bin power strictly to `fDrive[i]` (zero clipping slaps!)
      //   - Interior pauses normalize strictly to -75.5 dB (eliminates dead -120 dB digital vacuum!)
      const scale = v0
        ? PARSEVAL_OLA_SCALE
        : PARSEVAL_OLA_SCALE * dbToLin(fUnvoiced[i] === 1 ? fDrive[i] : -75.5) / Math.sqrt(Math.max(powSum, 1e-18));

      for (let bin = 3; bin <= maxBin; bin++) {
        const mag = binLin[bin] * scale;
        const theta = rng() * TWO_PI;
        const vr = mag * Math.cos(theta);
        const vi = mag * Math.sin(theta);
        fftRe[bin] = vr;
        fftIm[bin] = vi;
        fftRe[FFT_N - bin] = vr;
        fftIm[FFT_N - bin] = -vi;
      }
      fftInPlace(fftRe, fftIm, true);

      const startOut = baseIdx - (DM02_WIN >> 1);
      const dPhMod = (TWO_PI * f0Start) / sr;
      let phMod = phi1Start - dPhMod * (DM02_WIN >> 1);
      for (let s = 0; s < DM02_WIN; s++) {
        const dst = startOut + s;
        if (dst >= 0 && dst < totalSamples) {
          const gAng = phMod - 2.0;
          // Natural silky glottal open-phase modulation (HF_psync ≈ 2.3–3.3x matching REAL demon; kills 9.3x vocoder buzz!)
          const pSync = v0 ? (0.994 + 0.14 * Math.cos(gAng) + 0.03 * Math.cos(2 * gAng)) : 1.0;
          out[dst] += fftRe[s] * HANN_960[s] * pSync;
        }
        phMod += dPhMod;
      }
    }
  }

  for (let i = 0; i < totalSamples; i++) {
    const v = out[i];
    if (Math.abs(v) > 0.85) out[i] = Math.tanh(v * 0.95) * 0.92;
  }
  return out;
}
/**
 * neon/dm01/demon_dm02_resolver.mjs
 *
 * Ultra-Thin Zero-EQ Japanese Text -> DM02 (`8 B / 10 ms = 6.4 kbps`) Resolver.
 *
 * Design proof:
 *   Because `DM02` (`dm02_body_codec.mjs`) locks `demon`'s entire physical vocal anatomy,
 *   LF flute glottis, subglottal trachea, piriform canyon, studio air, and articulatory
 *   inertia INSIDE the format, this resolver contains:
 *     - ZERO EQ / spectral curves
 *     - ZERO glottal tilt / HNR / bandwidth tuning
 *     - ZERO aspiration / air / noise rules
 *   It performs ONLY pure kana -> Japanese phoneme gesture timing + simple phrase F0 contour!
 *
 * Zero neural weights. Zero recorded audio. Zero external dependencies. Deterministic JS.
 */



const KANA_MAP = Object.freeze({
  あ:["a"], い:["i"], う:["u"], え:["e"], お:["o"],
  か:["k","a"], き:["k","i"], く:["k","u"], け:["k","e"], こ:["k","o"],
  さ:["s","a"], し:["sh","i"], す:["s","u"], せ:["s","e"], そ:["s","o"],
  た:["t","a"], ち:["ch","i"], つ:["ts","u"], て:["t","e"], と:["t","o"],
  な:["n","a"], に:["n","i"], ぬ:["n","u"], ね:["n","e"], の:["n","o"],
  は:["h","a"], ひ:["h","i"], ふ:["h","u"], へ:["h","e"], ほ:["h","o"],
  ま:["m","a"], み:["m","i"], む:["m","u"], め:["m","e"], も:["m","o"],
  や:["y","a"], ゆ:["y","u"], よ:["y","o"],
  ら:["r","a"], り:["r","i"], る:["r","u"], れ:["r","e"], ろ:["r","o"],
  わ:["w","a"], を:["o"], ん:["N"],
  が:["g","a"], ぎ:["g","i"], ぐ:["g","u"], げ:["g","e"], ご:["g","o"],
  ざ:["z","a"], じ:["j","i"], ず:["z","u"], ぜ:["z","e"], ぞ:["z","o"],
  だ:["d","a"], ぢ:["j","i"], づ:["z","u"], で:["d","e"], ど:["d","o"],
  ば:["b","a"], び:["b","i"], ぶ:["b","u"], べ:["b","e"], ぼ:["b","o"],
  ぱ:["p","a"], ぴ:["p","i"], ぷ:["p","u"], ぺ:["p","e"], ぽ:["p","o"],
  きゃ:["k","y","a"], きゅ:["k","y","u"], きょ:["k","y","o"],
  しゃ:["sh","a"], しゅ:["sh","u"], しょ:["sh","o"],
  ちゃ:["ch","a"], ちゅ:["ch","u"], ちょ:["ch","o"],
  にゃ:["n","y","a"], にゅ:["n","y","u"], にょ:["n","y","o"],
  ひゃ:["h","y","a"], ひゅ:["h","y","u"], ひょ:["h","y","o"],
  みゃ:["m","y","a"], みゅ:["m","y","u"], みょ:["m","y","o"],
  りゃ:["r","y","a"], りゅ:["r","y","u"], りょ:["r","y","o"],
  ぎゃ:["g","y","a"], ぎゅ:["g","y","u"], ぎょ:["g","y","o"],
  じゃ:["j","a"], じゅ:["j","u"], じょ:["j","o"],
  びゃ:["b","y","a"], びゅ:["b","y","u"], びょ:["b","y","o"],
  ぴゃ:["p","y","a"], ぴゅ:["p","y","u"], ぴょ:["p","y","o"],
});

const UNVOICED_STOPS = new Set(["k", "t", "p", "ch", "ts"]);
const VOWELS = new Set(["a", "i", "u", "e", "o", "N"]);
const CONS_MS = Object.freeze({
  k: 30, t: 25, p: 20, ch: 45, ts: 45,
  s: 65, sh: 70, h: 45,
  r: 20, m: 55, n: 45, g: 45, d: 35, b: 35, z: 45, j: 50, y: 30, w: 30,
});

function toHiragana(text) {
  return String(text || "").replace(/[\u30a1-\u30f6]/g, (ch) =>
    String.fromCharCode(ch.charCodeAt(0) - 0x60)
  );
}

function kanaToMoras(text) {
  const s = toHiragana(text).trim();
  const moras = [];
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "、" || ch === "," || ch === " ") {
      moras.push({ type: "pause", ms: 130 });
      continue;
    }
    if (ch === "。" || ch === "." || ch === "！" || ch === "!" || ch === "？" || ch === "?") {
      moras.push({ type: "pause", ms: ch === "？" || ch === "?" ? 140 : 180, question: ch === "？" || ch === "?" });
      continue;
    }
    if (ch === "ー") {
      const previous = moras[moras.length - 1];
      if (previous?.type === "mora") previous.long = (previous.long || 0) + 1;
      continue;
    }
    if (ch === "っ") {
      moras.push({ type: "sokuon", ms: 70 });
      continue;
    }
    const pair = s.slice(i, i + 2);
    if (KANA_MAP[pair]) {
      moras.push({ type: "mora", syms: KANA_MAP[pair] });
      i++;
    } else if (KANA_MAP[ch]) {
      moras.push({ type: "mora", syms: KANA_MAP[ch] });
    } else throw Error("unsupported kana");
  }
  return moras;
}

/**
 * Resolve Japanese text into `8 B / 10 ms` DM02 bytes using ZERO EQ / ZERO HNR / ZERO air rules!
 * @param {string} text
 * @param {{ speed?: number, flat?: boolean, leadMs?: number, tailMs?: number }} [options]
 */
function resolveDemonDm02(text, options = {}) {
  const speed = options.speed ?? 1.0;
  const flat = Boolean(options.flat);
  const moras = kanaToMoras(text);
  if (!moras.length) throw new Error("resolveDemonDm02: empty text");

  // Split into breath phrases at pauses so phrase declination & question lift apply cleanly
  const phrases = [[]];
  for (const m of moras) {
    if (m.type === "pause") {
      if (m.question && phrases[phrases.length - 1].length) phrases[phrases.length - 1].isQuestion = true;
      phrases.push({ pauseMs: m.ms });
      phrases.push([]);
    } else {
      phrases[phrases.length - 1].push(m);
    }
  }

  const events = [];
  const scaleMs = (ms) => Math.max(10, Math.round(ms / speed / 10) * 10);

  for (const ph of phrases) {
    if (!Array.isArray(ph)) {
      events.push({ ms: scaleMs(ph.pauseMs), sym: "sil" });
      continue;
    }
    const moraItems = ph.filter((x) => x.type === "mora");
    const nM = moraItems.length;
    if (!nM) continue;
    let mIdx = 0;

    for (const item of ph) {
      marks.push({index:events.length, long:item.long});
      if (item.type === "sokuon") {
        events.push({ ms: scaleMs(item.ms), sym: "sil" });
        continue;
      }
      const u0 = nM > 1 ? mIdx / nM : 0;
      const u1 = nM > 1 ? (mIdx + 1) / nM : 1;
      const isLast = mIdx === nM - 1;
      // Simple textbook Japanese phrase declination (325 -> 252 Hz, gentle rising tail on '？')
      let f0A = 326 - 74 * Math.pow(u0, 0.85);
      let f0B = 326 - 74 * Math.pow(u1, 0.85);
      if (ph.isQuestion && isLast) f0B = Math.min(365, f0A + 62);
      // Slight breath fade on phrase-final vowel (pure loudness arc, zero spectral EQ!)
      const vDrive = isLast ? -31.5 : (-26.0 - 6.5 * u0);

      const syms = item.syms;
      for (let s = 0; s < syms.length; s++) {
        const sym = syms[s];
        const isV = VOWELS.has(sym);
        // Natural voiceless stop hold gap (50 ms) before k/t/p/ch/ts when not phrase-initial
        if (!isV && UNVOICED_STOPS.has(sym) && mIdx > 0 && s === 0) {
          events.push({ ms: scaleMs(55), sym: "sil" });
        }
        const baseMs = isV
          ? (item.long ? 70 * (1 + item.long) : isLast ? 95 : sym === "u" || sym === "i" ? 60 : 80)
          : (CONS_MS[sym] ?? 40);
        const ev = { ms: scaleMs(baseMs), sym };
        if (!flat) {
          if (isV || (!UNVOICED_STOPS.has(sym) && sym !== "s" && sym !== "sh" && sym !== "h" && sym !== "r")) {
            ev.f0 = isV ? f0A : f0A + 4;
            ev.f0End = isV ? f0B : f0A;
            ev.driveDb = sym === "m" ? vDrive - 7.5
              : sym === "n" || sym === "N" ? vDrive - 5.5
              : sym === "g" || sym === "d" || sym === "b" ? vDrive - 5.5
              : vDrive;
          } else {
            ev.driveDb = sym === "r" ? -45.0 : -42.0;
          }
        }
        events.push(ev);
      }
      mIdx++;
    }
  }

  let tick = 6;
  const times = events.map(ev => {
    const start = tick;
    tick += Math.max(1, Math.round((ev.ms ?? 80)/10));
    return start;
  });
  times.push(tick);
  for (let i=0; i<marks.length; i++) {
    const m = marks[i];
    starts.push(times[m.index]);
    if (m.long) {
      let end = marks[i+1]?.index ?? events.length;
      while (end > m.index && events[end-1].sym === 'sil') end--;
      // Keep the same two slots for one hold; every further hold adds a slot.
      for (let k = 1; k <= m.long; k++) {
        starts.push(times[m.index] + Math.floor((times[end] - times[m.index]) * k / (1 + m.long)));
      }
    }
  }
  scoreEvents = events;
  return buildDm02FromGestures(events, {
    leadMs: options.leadMs ?? 60,
    tailMs: options.tailMs ?? 80,
  });
}

function synthesizeDemonDm02(text, options = {}) {
  const dm02 = resolveDemonDm02(text, options);
  const pcm = decodeDm02(dm02, { seed: options.seed ?? 20260419 });
  return { dm02, pcm, sr: DM02_SR, hop: DM02_HOP };
}

const {pcm} = synthesizeDemonDm02(process.argv[1]);
let mixed = null;
if (process.argv[2] === 'B') {
  try { mixed = genesisB(scoreEvents, pcm); }
  catch { process.exit(2); } // station retries A in isolation
}
const output = mixed ?? pcm;
const head = Buffer.alloc(8+4*starts.length);
head.writeUInt32LE(mixed ? 1 : 0, 4+4*starts.length);
head.writeUInt32LE(starts.length);
starts.forEach((s,i)=>head.writeUInt32LE(s,4+4*i));
process.stdout.write(head);
process.stdout.write(Buffer.from(output.buffer,output.byteOffset,output.byteLength));
