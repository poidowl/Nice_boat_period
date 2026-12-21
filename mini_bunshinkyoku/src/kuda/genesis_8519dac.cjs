// poidowl/TTS-LABO Neon 8519daca9ea1b210b6d79d41be56f2f95d1f6e28
// neon/dm01/{dm02_body_codec,demon_dm02_resolver}.mjs. Decoder only.
// Station S14: restore some upper air. Keep S13 quiet pauses and vowel trim.
// Station additions: reject unknown kana, observe event indices, export timing + optional trace.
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
const { DM02_SR,DM02_HOP,buildDm02FromGestures,decodeDm02,parseDm02Bytes } = (()=>{
/**
 * neon/dm01/dm02_body_codec.mjs
 *
 * DM02 — Pure Physical `demon`-Instrument Format (`8 B / 10 ms = 6.4 kbps`).
 *
 * Subtraction-first ("削ぎ落とし") format design:
 *   Instead of encoding arbitrary 69-D spectra (which lets clumsy resolvers write non-demon
 *   chest buzz, dark /e/, vertical trenches, and smears sharp formant bells via global PCA),
 *   DM02 hardwires `demon`'s measured physical vocal instrument directly into the decoder:
 *     - Fixed effort/jaw-coupled exact Newton-solved Fant (1995) LF glottal derivative & Ug(tau) flow
 *     - Fixed 5-pole DF2T cascade vocal tract (F1..F5 + trachea/nasal/piriform zeros)
 *     - Fixed upper anatomy: `F4` (~4.2 kHz angel bell), `F5` (~4.88 kHz), Fant higher-pole
 *       correction, and `demon`'s invariant `7.25 kHz` piriform fossa canyon + `8.5–15 kHz` studio air
 *     - Pitch-synchronous glottal open-phase aspiration (voice + air fused in every glottal cycle)
 *     - Built-in local articulatory inertia & laryngeal aerodynamics (zero utterance-global drive switches)
 *
 *   Each 8-byte row (`10 ms`) exposes ONLY physiological gestures inside `demon`'s anatomy:
 *     [0..1] f0Q16         : 0 (unvoiced/silence) or 1..65535 -> [215..420 Hz]
 *     [2]    driveU8       : 0 (silence) or 1..255 -> [-84..-20 dB]
 *     [3]    f1U8          : jaw opening [260..1050 Hz]
 *     [4]    f2U8          : tongue frontness [950..3100 Hz]
 *     [5]    f3U8          : lip/anterior cavity [2500..3800 Hz]
 *     [6]    nasalU8       : velopharyngeal nasal coupling [0..1]
 *     [7]    constrPlaceU8 : high 4b = place [0..1]; low 4b = voiced constriction [0..1] OR
 *                            unvoiced manner on f0Q16 === 0 && driveU8 > 0 (14..15 plosive,
 *                            11..13 affricate, 8..10 sibilant/fricative, 4..7 aspirate, 0..3 soft exhale)
 *
 * Zero neural weights. Zero recorded audio. Zero external dependencies. Deterministic JS.
 */

const DM02_MAGIC = "DM02";
const DM02_VERSION = 1;
const DM02_HEADER_BYTES = 16;
const DM02_ROW_BYTES = 8;
const DM02_SR = 48000;
const DM02_HOP = 480; // 10 ms @ 48 kHz
const DM02_WIN = 960; // 20 ms sine window (50% OLA)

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
// Unvoiced 4-bit manner nibbles (round(constr*15)): 14..15 plosive, 11..13 affricate, 8..10 fricative, 4..7 aspirate, 0..3 exhale
const DM02_GESTURES = Object.freeze({
  a:  Object.freeze({ f1: 950, f2: 1710, f3: 3200, nasal: 0.00, constr: 0.00, place: 0.30 }),
  i:  Object.freeze({ f1: 475, f2: 3060, f3: 3680, nasal: 0.00, constr: 0.00, place: 0.90 }),
  u:  Object.freeze({ f1: 485, f2: 2050, f3: 3080, nasal: 0.00, constr: 0.00, place: 0.25 }),
  e:  Object.freeze({ f1: 720, f2: 2790, f3: 3420, nasal: 0.00, constr: 0.00, place: 0.78 }),
  o:  Object.freeze({ f1: 650, f2: 1180, f3: 2780, nasal: 0.00, constr: 0.00, place: 0.15 }),
  N:  Object.freeze({ f1: 350, f2: 1380, f3: 2850, nasal: 0.85, constr: 0.15, place: 0.35 }),
  m:  Object.freeze({ f1: 305, f2: 1180, f3: 2880, nasal: 0.96, constr: 0.25, place: 0.05 }),
  n:  Object.freeze({ f1: 455, f2: 1920, f3: 3150, nasal: 0.45, constr: 0.12, place: 0.70 }),
  g:  Object.freeze({ f1: 645, f2: 2280, f3: 3380, nasal: 0.00, constr: 0.34, place: 0.42 }),
  d:  Object.freeze({ f1: 390, f2: 2240, f3: 3260, nasal: 0.00, constr: 0.62, place: 0.70 }),
  b:  Object.freeze({ f1: 360, f2: 1180, f3: 2880, nasal: 0.00, constr: 0.78, place: 0.08 }),
  r:  Object.freeze({ f1: 430, f2: 2450, f3: 3420, nasal: 0.00, constr: 0.55, place: 0.70 }),
  k:  Object.freeze({ f1: 420, f2: 2050, f3: 3150, nasal: 0.00, constr: 1.00, place: 0.40 }),
  t:  Object.freeze({ f1: 380, f2: 2260, f3: 3280, nasal: 0.00, constr: 1.00, place: 0.73 }),
  p:  Object.freeze({ f1: 360, f2: 1250, f3: 2900, nasal: 0.00, constr: 1.00, place: 0.13 }),
  ch: Object.freeze({ f1: 340, f2: 2780, f3: 3480, nasal: 0.00, constr: 0.80, place: 0.80 }),
  ts: Object.freeze({ f1: 340, f2: 2300, f3: 3320, nasal: 0.00, constr: 0.80, place: 0.93 }),
  s:  Object.freeze({ f1: 340, f2: 2340, f3: 3320, nasal: 0.00, constr: 0.60, place: 0.93 }),
  sh: Object.freeze({ f1: 340, f2: 2780, f3: 3480, nasal: 0.00, constr: 0.60, place: 0.80 }),
  f:  Object.freeze({ f1: 400, f2: 1650, f3: 3050, nasal: 0.00, constr: 0.60, place: 0.13 }),
  h:  Object.freeze({ f1: 480, f2: 1960, f3: 3200, nasal: 0.00, constr: 0.33, place: 0.20 }),
  br: Object.freeze({ f1: 520, f2: 1750, f3: 2950, nasal: 0.00, constr: 0.13, place: 0.20 }),
  y:  Object.freeze({ f1: 410, f2: 2860, f3: 3560, nasal: 0.00, constr: 0.00, place: 0.88 }),
  w:  Object.freeze({ f1: 440, f2: 1120, f3: 2820, nasal: 0.00, constr: 0.00, place: 0.12 }),
  z:  Object.freeze({ f1: 380, f2: 2300, f3: 3320, nasal: 0.00, constr: 0.58, place: 0.94 }),
  j:  Object.freeze({ f1: 380, f2: 2760, f3: 3480, nasal: 0.00, constr: 0.58, place: 0.84 }),
  v:  Object.freeze({ f1: 380, f2: 1220, f3: 2900, nasal: 0.00, constr: 0.53, place: 0.13 }),
});
const DEFAULT_UNVOICED_SYMS = new Set(["k", "t", "p", "ch", "ts", "s", "sh", "f", "h", "br"]);

const TWO_PI = Math.PI * 2;
const FFT_N = 1024;
const clamp = (x, lo, hi) => (x < lo ? lo : x > hi ? hi : x);
const mix = (a, b, u) => a + (b - a) * u;
const dbToLin = (db) => Math.pow(10, db / 20);
const bell = (x, c, w) => Math.exp(-0.5 * ((x - c) / w) ** 2);

// S1: adjacent random-phase blocks add in expected power. At half-hop,
// sin²(x) + sin²(x + π/2) = 1, avoiding a 100 Hz variance ripple.
function sineWindow(n) {
  return Float64Array.from({length: n}, (_, i) => Math.sin(Math.PI * i / n));
}
const UNVOICED_WINDOW = sineWindow(DM02_WIN);
// Share one sample clock across the release and VOT.
// The 45 ms curve has zero slope at both ends. Gains are empirical dB.
const T_STOP_MIX = [0.55, 0.20, 0.05];
function stopEnvelope(startDb, endDb) {
  const duration = 4.5 * DM02_HOP;
  return Float64Array.from({length: duration + 1}, (_, n) => {
    const u = n / duration;
    return dbToLin(startDb + (endDb - startDb) * u * u * (3 - 2 * u));
  });
}
// S7 trial with the smooth band split. /p/ and /k/ target さんぽ and
// あるいていく. A steep /t/ tail isolated its burst, while -9 dB at
// release cost a っ in Core BlindASR. These are corpus choices only.
const P_HIGH = stopEnvelope(-10, -11);
const K_HIGH = stopEnvelope(-3, -7);
const T_HIGH = stopEnvelope(-8.75, -10);
// /tt/ follows 110 ms of closure. Keep S9's subdued attack but let
// the aspiration rise another 3 dB to distinguish a soft /tt/ from
// a pause (e.g. そっと). The ordinary /t/ envelope is unchanged.
const TT_HIGH = stopEnvelope(-18, 1);
const W2 = DM02_WIN / 2; // exact sum of squared sine samples
// E[out_k^2] = (W2 / hop) * (2 * M^2 / FFT_N^2) for stationary independent blocks.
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

// Output Safety: C^1/C^2 Odd-Symmetric Soft Clipper (F7)
function softClipC1(v, threshold = 0.85, headroom = 0.10) {
  if (!Number.isFinite(v)) return 0;
  const av = Math.abs(v);
  if (av <= threshold) return v;
  return (v < 0 ? -1 : 1) * (threshold + headroom * Math.tanh((av - threshold) / headroom));
}

// F1: Exact Fant (1995) LF Glottal Flow Derivative E(tau) & Flow Ug(tau)
//     Standard acoustic negative-GCI polarity: E(Te) = -1.0 before RMS norm
const LF_MAX_H = 64;
const LF_AM_BASE = 0.70; // Calibrated chink floor for U_g^2 aspiration AM (centers G4 cleanly inside [0.16, 0.28])
const LF_CACHE = new Map();

function solveLf(RdIn) {
  const Rd = clamp(RdIn, 0.35, 2.50);
  const Ra = (-1.0 + 4.8 * Rd) / 100.0;
  const Rk = (22.4 + 11.8 * Rd) / 100.0;
  const RgDen = 4.0 * Math.max(0.015, (0.11 * Rd) / (0.5 + 1.2 * Rk) - Ra);
  const Rg = clamp(Rk / RgDen, 0.55, 2.2);
  const Tp = 1.0 / (2.0 * Rg);
  const Te = Math.min(0.95, Tp * (1.0 + Rk));
  const Ta = Math.max(0.005, Ra);
  const D = 1.0 - Te;
  const wg = Math.PI / Tp;

  // 1. Return-phase decay eps solving eps * Ta = 1 - exp(-eps * D)
  let eps = (1.0 - Math.exp(-D / Ta)) / Ta;
  for (let it = 0; it < 8; it++) {
    const eD = Math.exp(-eps * D);
    const f = eps * Ta - 1.0 + eD;
    const df = Ta - D * eD;
    if (Math.abs(df) < 1e-14) break;
    eps -= f / df;
  }
  const eD = Math.exp(-eps * D);
  const invEpsTa = 1.0 / Math.max(1e-12, eps * Ta);
  const Aret = -invEpsTa * ((1.0 - eD) / eps - D * eD);

  // 2. Open-phase growth alpha enforcing exact zero-mean flow integral = 0
  const se = Math.sin(wg * Te);
  const ce = Math.cos(wg * Te);
  let alpha = 3.5 / Rd - 1.5;
  for (let it = 0; it < 10; it++) {
    const em = Math.exp(-alpha * Te);
    const N = -(alpha * se - wg * ce + wg * em);
    const M = se * (alpha * alpha + wg * wg);
    const Np = -(se - wg * Te * em);
    const Mp = 2.0 * alpha * se;
    const Aop = N / M;
    const dAop = (Np * M - N * Mp) / (M * M);
    if (Math.abs(dAop) < 1e-14) break;
    const step = (Aop + Aret) / dAop;
    alpha -= clamp(step, -4.0, 4.0);
    if (Math.abs(step) < 1e-12) break;
  }

  const E0 = -1.0 / (Math.exp(alpha * Te) * se);
  const a2w2 = alpha * alpha + wg * wg;
  const UgMax = (E0 * wg * (Math.exp(alpha * Tp) + 1.0)) / a2w2;
  const exp2 = Math.exp(2.0 * alpha * Te);
  const t1 = Math.abs(alpha) < 1e-6 ? Te : (exp2 - 1.0) / (2.0 * alpha);
  const t2 =
    (exp2 * (2.0 * alpha * Math.cos(2.0 * wg * Te) + 2.0 * wg * Math.sin(2.0 * wg * Te)) - 2.0 * alpha) /
    (4.0 * a2w2);
  const Pop = 0.5 * E0 * E0 * (t1 - t2);
  const Pret = invEpsTa * invEpsTa * ((1.0 - eD * eD) / (2.0 * eps) - (2.0 * eD * (1.0 - eD)) / eps + D * eD * eD);
  const Erms = Math.sqrt(Math.max(1e-18, Pop + Pret));
  const invErms = 1.0 / Erms;
  const invUgMax = 1.0 / Math.max(1e-12, UgMax);

  const lf = {
    Rd, Tp, Te, Ta, D, wg, eps, eD, invEpsTa, alpha, E0, a2w2, Erms, invErms, invUgMax,
    amRms: 0.44,
    exhAmRms: 0.65,
    harmAmp: new Float64Array(LF_MAX_H + 1),
    harmDb: new Float64Array(LF_MAX_H + 1),
  };

  // Exact RMS of flow-squared aspiration AM & linear-flow F6 exhale AM envelopes
  const NS = 64;
  let amSq = 0;
  let exhAmSq = 0;
  for (let i = 0; i < NS; i++) {
    const u = evalLfUg((i + 0.5) / NS, lf);
    const m = LF_AM_BASE + (1.0 - LF_AM_BASE) * u * u;
    amSq += m * m;
    const em = 0.50 + 0.50 * u;
    exhAmSq += em * em;
  }
  lf.amRms = Math.sqrt(amSq / NS);
  lf.exhAmRms = Math.sqrt(exhAmSq / NS);

  // Exact analytical Fourier cosine harmonic amplitudes A_k (sum 0.5 * A_k^2 = 1.0)
  const expATe = Math.exp(alpha * Te);
  for (let k = 1; k <= LF_MAX_H; k++) {
    const wk = TWO_PI * k;
    const bp = wg - wk;
    const bm = -wg - wk;
    const dp = alpha * alpha + bp * bp;
    const dm = alpha * alpha + bm * bm;
    const cbp = Math.cos(bp * Te), sbp = Math.sin(bp * Te);
    const cbm = Math.cos(bm * Te), sbm = Math.sin(bm * Te);
    const numPRe = expATe * cbp - 1.0, numPIm = expATe * sbp;
    const numMRe = expATe * cbm - 1.0, numMIm = expATe * sbm;
    const pRe = (numPRe * alpha + numPIm * bp) / dp;
    const pIm = (numPIm * alpha - numPRe * bp) / dp;
    const mRe = (numMRe * alpha + numMIm * bm) / dm;
    const mIm = (numMIm * alpha - numMRe * bm) / dm;
    const opRe = 0.5 * E0 * (pIm - mIm);
    const opIm = -0.5 * E0 * (pRe - mRe);

    const cTe = Math.cos(wk * Te), sTe = Math.sin(wk * Te);
    const denR = eps * eps + wk * wk;
    const r1Re = ((cTe - eD) * eps - sTe * wk) / denR;
    const r1Im = (-sTe * eps - (cTe - eD) * wk) / denR;
    const r2Re = (eD / wk) * sTe;
    const r2Im = -(eD / wk) * (1.0 - cTe);
    const retRe = -invEpsTa * (r1Re + r2Re);
    const retIm = -invEpsTa * (r1Im + r2Im);

    const ak = 2.0 * Math.hypot(opRe + retRe, opIm + retIm) * invErms;
    lf.harmAmp[k] = ak;
    lf.harmDb[k] = 20.0 * Math.log10(Math.max(1e-12, ak));
  }
  return lf;
}

function getLfCached(Rd) {
  const key = Math.round(clamp(Rd, 0.35, 2.50) * 200);
  let lf = LF_CACHE.get(key);
  if (!lf) {
    lf = solveLf(key / 200);
    LF_CACHE.set(key, lf);
  }
  return lf;
}

function evalLfE(tau, lf) {
  if (tau <= lf.Te) {
    return lf.E0 * Math.exp(lf.alpha * tau) * Math.sin(lf.wg * tau) * lf.invErms;
  }
  return -lf.invEpsTa * (Math.exp(-lf.eps * (tau - lf.Te)) - lf.eD) * lf.invErms;
}

function evalLfUg(tau, lf) {
  if (tau <= lf.Te) {
    const wt = lf.wg * tau;
    const u = (lf.E0 / lf.a2w2) * (Math.exp(lf.alpha * tau) * (lf.alpha * Math.sin(wt) - lf.wg * Math.cos(wt)) + lf.wg);
    return clamp(u * lf.invUgMax, 0.0, 1.0);
  }
  const u = lf.invEpsTa * ((Math.exp(-lf.eps * (tau - lf.Te)) - lf.eD) / lf.eps - (1.0 - tau) * lf.eD);
  return clamp(u * lf.invUgMax, 0.0, 1.0);
}

function evalLfHarmDbCont(lf, kReal) {
  if (kReal <= 1.0) return lf.harmDb[1];
  if (kReal >= LF_MAX_H) return lf.harmDb[LF_MAX_H] - 12.0 * Math.log2(kReal / LF_MAX_H);
  const k0 = Math.floor(kReal);
  const u = kReal - k0;
  return lf.harmDb[k0] * (1.0 - u) + lf.harmDb[k0 + 1] * u;
}

// S8 trial: halve weak-voice opening, retaining the modal floor. Use
// the same increment in harmonic calibration, onset and cycle updates.
const RELAX_RD = 0.50;
function computeModalRd(driveDb, F1, nasal, constr) {
  const soft = clamp((-25.5 - driveDb) / 12.0, 0.0, 1.5);
  const jaw = clamp((F1 - 710.0) / 240.0, 0.0, 1.2);
  // S4: tighten at the source, retain the modal floor and reduce
  // the adjustment as the voice relaxes at a phrase ending.
  const tighten = 0.06 * clamp(1 - soft, 0, 1);
  return clamp(0.775 - tighten + 0.035 * soft + 0.025 * jaw + 0.02 * nasal + 0.03 * constr, 0.71, 1.00);
}

// F2: 48 kHz Direct Form II Transposed (DF2T) Biquad Primitives & Shared Cascade
function makeBiquad() {
  return { b0: 1, b1: 0, b2: 0, a1: 0, a2: 0, z1: 0, z2: 0 };
}

function setIdentity(bq) {
  bq.b0 = 1; bq.b1 = 0; bq.b2 = 0; bq.a1 = 0; bq.a2 = 0;
}

function stepBiquad(bq, x) {
  const y = bq.b0 * x + bq.z1;
  bq.z1 = bq.b1 * x - bq.a1 * y + bq.z2;
  bq.z2 = bq.b2 * x - bq.a2 * y;
  return y;
}

function biquadMag2(bq, cosW, cos2W) {
  const num =
    bq.b0 * bq.b0 + bq.b1 * bq.b1 + bq.b2 * bq.b2 +
    2.0 * (bq.b0 * bq.b1 + bq.b1 * bq.b2) * cosW +
    2.0 * (bq.b0 * bq.b2) * cos2W;
  const den =
    1.0 + bq.a1 * bq.a1 + bq.a2 * bq.a2 +
    2.0 * (bq.a1 + bq.a1 * bq.a2) * cosW +
    2.0 * bq.a2 * cos2W;
  return Math.max(1e-18, num) / Math.max(1e-18, den);
}

function setRes(bq, F, B, sr = DM02_SR) {
  const fc = clamp(F, 120.0, sr * 0.44);
  const bw = clamp(B, 75.0, 3200.0);
  const r = Math.exp((-Math.PI * bw) / sr);
  const a1 = -2.0 * r * Math.cos((TWO_PI * fc) / sr);
  const a2 = r * r;
  bq.b0 = 1.0 + a1 + a2;
  bq.b1 = 0.0;
  bq.b2 = 0.0;
  bq.a1 = a1;
  bq.a2 = a2;
}

function setPeak(bq, F, Q, gainDb, sr = DM02_SR) {
  if (Math.abs(gainDb) < 0.02) {
    setIdentity(bq);
    return;
  }
  const A = Math.pow(10, gainDb / 40.0);
  const w0 = (TWO_PI * clamp(F, 120.0, sr * 0.45)) / sr;
  const cw = Math.cos(w0);
  const al = Math.sin(w0) / (2.0 * Math.max(0.25, Q));
  const invA0 = 1.0 / (1.0 + al / A);
  bq.b0 = (1.0 + al * A) * invA0;
  bq.b1 = -2.0 * cw * invA0;
  bq.b2 = (1.0 - al * A) * invA0;
  bq.a1 = bq.b1;
  bq.a2 = (1.0 - al / A) * invA0;
}

function setHighShelf1(bq, fc, gainDb, sr = DM02_SR) {
  if (Math.abs(gainDb) < 0.02) {
    setIdentity(bq);
    return;
  }
  const g = Math.pow(10, gainDb / 20.0);
  const K = Math.tan((Math.PI * clamp(fc, 60.0, sr * 0.45)) / sr);
  const Km = K * Math.sqrt(g);
  const invA0 = 1.0 / (Km + 1.0);
  bq.b0 = (Km + g) * invA0;
  bq.b1 = (Km - g) * invA0;
  bq.b2 = 0.0;
  bq.a1 = (Km - 1.0) * invA0;
  bq.a2 = 0.0;
}

function setLowShelf1(bq, fc, gainDb, sr = DM02_SR) {
  if (Math.abs(gainDb) < 0.02) {
    setIdentity(bq);
    return;
  }
  const g = Math.pow(10, gainDb / 20.0);
  const K = Math.tan((Math.PI * clamp(fc, 60.0, sr * 0.45)) / sr);
  const Km = K / Math.sqrt(g);
  const invA0 = 1.0 / (Km + 1.0);
  bq.b0 = (g * Km + 1.0) * invA0;
  bq.b1 = (g * Km - 1.0) * invA0;
  bq.b2 = 0.0;
  bq.a1 = (Km - 1.0) * invA0;
  bq.a2 = 0.0;
}

function setHighShelf2(bq, fc, gainDb, Q, sr = DM02_SR) {
  if (Math.abs(gainDb) < 0.02) {
    setIdentity(bq);
    return;
  }
  const A = Math.pow(10, gainDb / 40.0);
  const w0 = (TWO_PI * clamp(fc, 60.0, sr * 0.45)) / sr;
  const cw = Math.cos(w0);
  const al = Math.sin(w0) / (2.0 * Math.max(0.25, Q));
  const sq = 2.0 * Math.sqrt(A) * al;
  const invA0 = 1.0 / ((A + 1.0) - (A - 1.0) * cw + sq);
  bq.b0 = A * ((A + 1.0) + (A - 1.0) * cw + sq) * invA0;
  bq.b1 = -2.0 * A * ((A - 1.0) + (A + 1.0) * cw) * invA0;
  bq.b2 = A * ((A + 1.0) + (A - 1.0) * cw - sq) * invA0;
  bq.a1 = 2.0 * ((A - 1.0) - (A + 1.0) * cw) * invA0;
  bq.a2 = ((A + 1.0) - (A - 1.0) * cw - sq) * invA0;
}

function setHP2(bq, fc, Q = Math.SQRT1_2, sr = DM02_SR) {
  const w0 = (TWO_PI * clamp(fc, 40.0, sr * 0.45)) / sr;
  const cw = Math.cos(w0);
  const al = Math.sin(w0) / (2.0 * Q);
  const invA0 = 1.0 / (1.0 + al);
  const c = (1.0 + cw) * 0.5 * invA0;
  bq.b0 = c;
  bq.b1 = -2.0 * c;
  bq.b2 = c;
  bq.a1 = -2.0 * cw * invA0;
  bq.a2 = (1.0 - al) * invA0;
}

function setLP2(bq, fc, Q = Math.SQRT1_2, sr = DM02_SR) {
  const w0 = (TWO_PI * clamp(fc, 40.0, sr * 0.45)) / sr;
  const cw = Math.cos(w0);
  const al = Math.sin(w0) / (2.0 * Q);
  const invA0 = 1.0 / (1.0 + al);
  const c = (1.0 - cw) * 0.5 * invA0;
  bq.b0 = c;
  bq.b1 = 2.0 * c;
  bq.b2 = c;
  bq.a1 = -2.0 * cw * invA0;
  bq.a2 = (1.0 - al) * invA0;
}

function setBandpass(bq, fc, bw, sr = DM02_SR) {
  const f = clamp(fc, 120.0, sr * 0.44);
  const q = clamp(f / Math.max(80.0, bw), 0.5, 18.0);
  const w0 = (TWO_PI * f) / sr;
  const cw = Math.cos(w0);
  const al = Math.sin(w0) / (2.0 * q);
  const invA0 = 1.0 / (1.0 + al);
  bq.b0 = al * invA0;
  bq.b1 = 0.0;
  bq.b2 = -al * invA0;
  bq.a1 = -2.0 * cw * invA0;
  bq.a2 = (1.0 - al) * invA0;
}

function makeTractChain(sr = DM02_SR) {
  const ch = {
    f1: makeBiquad(),
    f2: makeBiquad(),
    f3: makeBiquad(),
    f4: makeBiquad(),
    f5: makeBiquad(),
    glTilt: makeBiquad(),
    glH1: makeBiquad(),
    prox: makeBiquad(),
    hpc: makeBiquad(),
    trachZ: makeBiquad(),
    trachP: makeBiquad(),
    hypo: makeBiquad(),
    nasZ: makeBiquad(),
    nasSh: makeBiquad(),
    closeV: makeBiquad(),
    piri: makeBiquad(),
    roundSh: makeBiquad(),
    conSh: makeBiquad(),
    midWarm: makeBiquad(),
    stages: null,
  };
  // Fixed upper-anatomy / close-mic stages for this sample rate (clean 5-pole low-phase-dispersion cascade!)
  setRes(ch.f5, 4880.0, 290.0, sr);
  setLowShelf1(ch.prox, 220.0, 4.5, sr);
  setHighShelf2(ch.hpc, 5150.0, 14.5, 0.72, sr);
  setPeak(ch.piri, 7420.0, 3.2, -16.8, sr);
  ch.stages = [
    ch.f1, ch.f2, ch.f3, ch.f4, ch.f5,
    ch.glTilt, ch.glH1, ch.prox, ch.hpc,
    ch.trachZ, ch.trachP, ch.hypo,
    ch.nasZ, ch.nasSh, ch.closeV, ch.piri, ch.roundSh, ch.conSh, ch.midWarm,
  ];
  return ch;
}

function updateTractChain(ch, driveDb, f0, F1, F2, F3, nasal, constr, place, sr = DM02_SR) {
  const soft = clamp((-25.5 - driveDb) / 12.0, 0.0, 1.5);
  const jaw = clamp((F1 - 710.0) / 240.0, 0.0, 1.2);
  const back = clamp((2780.0 - F2) / 1300.0, 0.0, 1.2);
  const nonNas = clamp((0.25 - nasal) / 0.25, 0.0, 1.0);
  const round = clamp((1500.0 - F2) / 420.0, 0.0, 1.0) * nonNas;
  const closeV = clamp((600.0 - F1) / 105.0, 0.0, 1.0) * nonNas;
  const highFrontH = closeV * clamp((F2 - 2450.0) / 450.0, 0.0, 1.0);
  const closeBackU = closeV * (1.0 - highFrontH);
  const softMelt = clamp((-30.5 - driveDb) / 11.0, 0.0, 1.0) * (1.0 - highFrontH);

  // Strictly orthogonal consonant-place acoustic indicators (all 0.000 on /m, e, g, a/!)
  const alvNas = clamp((place - 0.45) / 0.25, 0.0, 1.0) * clamp(nasal / 0.35, 0.0, 1.0);
  const labOcc = clamp((constr - 0.35) / 0.35, 0.0, 1.0) * clamp((0.25 - place) / 0.18, 0.0, 1.0) * nonNas;
  const alvStop =
    clamp((constr - 0.54) / 0.12, 0.0, 1.0) *
    clamp((place - 0.55) / 0.15, 0.0, 1.0) *
    clamp((0.80 - place) / 0.08, 0.0, 1.0) *
    nonNas;

  // Physical female cascade bandwidths (dual-anchored 2.5-3.2 kHz warmth + clean G5/G6/G8/G9!)
  const B1 = (140.0 + 82.0 * jaw + 22.0 * closeV) * (1.0 + 0.35 * nasal + 0.24 * constr + 0.14 * soft);
  // S10: ease the extra rounding bandwidth and the shelf together.
  const B2 =
    (102.0 + 46.0 * back) *
    (1.0 + 0.35 * round) *
    (1.0 - 0.20 * alvStop) *
    (1.0 + 0.38 * nasal + 0.26 * constr + 0.14 * soft);
  const B3 = (126.0 + 26.0 * back) * (1.0 + 0.28 * nasal + 0.20 * constr + 0.08 * soft);

  // Model lip extension as a joint F1/F2 shift. Fade it out for the
  // closed /w/ glide and consonants. Use the same tract to normalize.
  // Keep /u/ distinct from /i/ without pulling /w/ toward a vowel.
  const openOral = clamp(1 - constr * 4, 0, 1);
  const oralClose = closeBackU * clamp((F2 - 1400) / 400, 0, 1) * openOral;
  const oralRound = round * openOral * (1 - closeV);
  setRes(ch.f1, F1 - 120 * oralRound - 35 * oralClose - 120 * highFrontH * openOral, B1, sr);
  setRes(ch.f2, F2 - 270 * oralRound - 300 * oralClose, B2, sr);
  setRes(ch.f3, F3, B3, sr);
  setRes(ch.f4, 4200.0 + 35.0 * (1.0 - back), 350.0, sr);

  // Effort-coupled glottal spectral tilt (Fant 1995) + F0-tracking H1 glottal formant
  setHighShelf1(ch.glTilt, 605.0, -15.6 - 5.2 * soft * (1.0 - 0.65 * alvNas), sr);
  // S10 trial: back off the extra H1 boost as the jaw opens (4.5 dB
  // trim at jaw=1). Keep the tilt, nasal branch and S8 Rd floor intact.
  const oralTrim = (2.5 + 2 * jaw) * nonNas * clamp(1 - constr * 4, 0, 1);
  setPeak(ch.glH1, clamp(f0, DM02_F0_MIN, DM02_F0_MAX), 1.32, 5.2 + 3.2 * soft + 7.3 * jaw - 4.0 * alvNas - oralTrim, sr);

  // Tracheal & hypopharyngeal anti-resonances (+ alveolar nasal FN2 ~ 1350 Hz)
  setPeak(ch.trachZ, 1255.0, 1.10, -0.15 * (1.0 - 0.50 * nasal) * (1.0 - alvNas), sr);
  setPeak(ch.trachP, mix(1560.0, 1350.0, alvNas), mix(1.10, 1.15, alvNas), mix(0.25 * (1.0 - 0.50 * jaw), 26.5, alvNas), sr);
  setPeak(ch.hypo, 3540.0, 3.4, (-6.5 - 1.1 * soft - 1.7 * back * (1.0 - alvStop)) * (1.0 - 0.50 * closeBackU), sr);

  // Nasal side-branch
  if (nasal > 0.01) {
    const fNz = mix(690.0, 1020.0, clamp(place, 0.0, 1.0)) - 100.0 * alvNas;
    setPeak(ch.nasZ, fNz, 1.15, (-8.8 + 2.8 * alvNas) * nasal, sr);
    setHighShelf1(ch.nasSh, 1050.0, (-4.5 + 2.7 * alvNas) * nasal, sr);
  } else {
    setIdentity(ch.nasZ);
    setIdentity(ch.nasSh);
  }

  // Close-vowel oral-roof valley (/i, u/ only; strictly 0 on m/e/g/a)
  if (closeV > 0.01) {
    setPeak(ch.closeV, 1680.0, 0.90, -closeV * (3.8 + 6.4 * highFrontH), sr);
  } else {
    setIdentity(ch.closeV);
  }

  // Lip rounding (/o/) & soft effort shelf + place-aware voiced constriction shadow + epilaryngeal 2.58 kHz warmth
  const roundGain = -13.5 * round - 4.2 * softMelt * (1.0 - alvStop);
  setHighShelf1(ch.roundSh, round > 0.15 ? 2080.0 : 2150.0, roundGain, sr);
  const conFc = mix(3100.0, 1200.0, labOcc);
  const conGain = mix(-7.5, -2.5, alvStop) * constr - 10.5 * labOcc;
  setHighShelf1(ch.conSh, conFc, conGain, sr);
  setPeak(ch.midWarm, 2580.0, 1.20, (-2.0 - 4.3 * soft - 1.0 * back * (1.0 - alvStop)) * (1.0 - 0.72 * highFrontH) + 7.5 * alvStop, sr);
}

function stepTractChain(ch, x) {
  const st = ch.stages;
  let y = x;
  for (let i = 0; i < st.length; i++) y = stepBiquad(st[i], y);
  return y;
}

function evalChainMag2(ch, freq, sr = DM02_SR) {
  const w = (TWO_PI * freq) / sr;
  const cw = Math.cos(w);
  const c2w = 2.0 * cw * cw - 1.0;
  const st = ch.stages;
  let m2 = 1.0;
  for (let i = 0; i < st.length; i++) m2 *= biquadMag2(st[i], cw, c2w);
  return m2;
}

// F4: Coherent Supraglottal 5.26-6.30 kHz Cloud Chain (LF + U_g^2 Noise)
//     + 6th-Order 9.95-12.35 kHz Anterior Studio Angel Air (ZERO 7.2-8.5 kHz Canyon Leak!)
//     + Synchronized Analytical Voiced High-Band PSD for evalDemonBodyVoicedAirPsdDb / encodeDm02
const BUTTER4_Q1 = 0.541196100146197;
const BUTTER4_Q2 = 1.3065629648763766;
const BUTTER6_Q1 = 0.5176380902050415;
const BUTTER6_Q2 = 0.7071067811865476;
const BUTTER6_Q3 = 1.9318516525781366;

// Supraglottal 5.26-6.30 kHz laryngeal cloud resonator (4th-order HPF/LPF, softened 7.45 kHz piriform notch)
function makeCloudChain(sr = DM02_SR) {
  const hp1 = makeBiquad(), hp2 = makeBiquad();
  const cloud = makeBiquad(), piri = makeBiquad();
  const lp1 = makeBiquad(), lp2 = makeBiquad();
  setHP2(hp1, 5260.0, BUTTER4_Q1, sr);
  setHP2(hp2, 5260.0, BUTTER4_Q2, sr);
  setPeak(cloud, 5800.0, 2.2, 6.2, sr);
  setPeak(piri, 7450.0, 2.4, -18.2, sr);
  setLP2(lp1, 6300.0, BUTTER4_Q1, sr);
  setLP2(lp2, 6300.0, BUTTER4_Q2, sr);
  return { stages: [hp1, hp2, cloud, piri, lp1, lp2] };
}

// High-band anterior studio air chain (6th-order HPF @ 8.95 kHz, LPF4 @ 10.85 kHz -> crisp angel air, jerk < 3.0!)
function makeHiAirChain(sr = DM02_SR) {
  const hp1 = makeBiquad(), hp2 = makeBiquad(), hp3 = makeBiquad();
  const angel = makeBiquad();
  const lp1 = makeBiquad(), lp2 = makeBiquad();
  setHP2(hp1, 8950.0, BUTTER6_Q1, sr);
  setHP2(hp2, 8950.0, BUTTER6_Q2, sr);
  setHP2(hp3, 8950.0, BUTTER6_Q3, sr);
  setPeak(angel, 9850.0, 1.45, 2.5, sr);
  setLP2(lp1, 10850.0, BUTTER4_Q1, sr);
  setLP2(lp2, 10850.0, BUTTER4_Q2, sr);
  return { stages: [hp1, hp2, hp3, angel, lp1, lp2] };
}

function stepAirChain(ac, x) {
  const st = ac.stages;
  let y = x;
  for (let i = 0; i < st.length; i++) y = stepBiquad(st[i], y);
  return y;
}

const _evalCloudCh = makeCloudChain(DM02_SR);
let _cloudNoiPow = 0;
for (let b = 1; b < (FFT_N >> 1); b++) {
  _cloudNoiPow += evalChainMag2(_evalCloudCh, (b * DM02_SR) / FFT_N, DM02_SR);
}
const CLOUD_NOI_RMS = Math.sqrt(_cloudNoiPow / (FFT_N >> 1));
const _lfRefCloud = getLfCached(0.84);
let _cloudPerPow = 0;
for (let k = 1; k <= 36; k++) {
  const hm = _lfRefCloud.harmAmp[k];
  _cloudPerPow += 0.5 * hm * hm * evalChainMag2(_evalCloudCh, k * 290.0, DM02_SR);
}
const CLOUD_PER_RMS = Math.sqrt(Math.max(1e-18, _cloudPerPow));
const _evalHiAirCh = makeHiAirChain(DM02_SR);
let _hiAirPowSum = 0;
for (let b = 1; b < (FFT_N >> 1); b++) {
  _hiAirPowSum += evalChainMag2(_evalHiAirCh, (b * DM02_SR) / FFT_N, DM02_SR);
}
const HI_AIR_CHAIN_RMS = Math.sqrt(_hiAirPowSum / (FFT_N >> 1));

// Analytical full-band canyon profile (>4.85 kHz) bridging makeCloudChain (5.55 kHz cloud) + 7.35 kHz piriform canyon + makeHiAirChain (11.1 kHz angel air)
function makeFullAirEvalChain(sr = DM02_SR) {
  const hp1 = makeBiquad(), hp2 = makeBiquad();
  const cloud = makeBiquad(), piri = makeBiquad(), angel = makeBiquad();
  const lp1 = makeBiquad(), lp2 = makeBiquad();
  setHP2(hp1, 4850.0, BUTTER4_Q1, sr);
  setHP2(hp2, 4850.0, BUTTER4_Q2, sr);
  setPeak(cloud, 5550.0, 2.6, 12.2, sr);
  setPeak(piri, 7350.0, 2.4, -21.2, sr);
  setPeak(angel, 11100.0, 1.45, 1.2, sr);
  setLP2(lp1, 11800.0, BUTTER4_Q1, sr);
  setLP2(lp2, 11800.0, BUTTER4_Q2, sr);
  return { stages: [hp1, hp2, cloud, piri, angel, lp1, lp2] };
}

const _evalAirCh = makeFullAirEvalChain(DM02_SR);
function evalAirChainMag2(freq, sr = DM02_SR) {
  return evalChainMag2(_evalAirCh, freq, sr);
}

let _airPowSum = 0;
for (let b = 1; b < (FFT_N >> 1); b++) {
  _airPowSum += evalAirChainMag2((b * DM02_SR) / FFT_N, DM02_SR);
}
const AIR_CHAIN_RMS = Math.sqrt(_airPowSum / (FFT_N >> 1));

function computeAirGainDb(driveDb, F1, F2, nasal, constr, withPalLift = true) {
  const nonNas = clamp((0.25 - nasal) / 0.25, 0.0, 1.0);
  const closeV = clamp((600.0 - F1) / 105.0, 0.0, 1.0) * nonNas;
  const highFront = closeV * clamp((F2 - 2450.0) / 450.0, 0.0, 1.0);
  const closeBack = closeV * clamp((2300.0 - F2) / 550.0, 0.0, 1.0);
  // Decoupled from nonNas so nasalized /no/ gets full dark HF suppression; strictly 0 on /e, g, a/ (F2 >= 1710)!
  const roundAir = clamp((1550.0 - F2) / 420.0, 0.0, 1.0) * clamp((850.0 - F1) / 120.0, 0.0, 1.0);
  const nasalCut = -17.5 * clamp((nasal - 0.15) / 0.55, 0.0, 1.0);
  const roundCut = -20.5 * roundAir;
  const darkCut = Math.max(-23.0, nasalCut + roundCut * (1.0 - 0.45 * nasal));
  const jawSoftAir = -3.8 * clamp((F1 - 760.0) / 200.0, 0.0, 1.0);
  const softMelt = clamp((-30.5 - driveDb) / 10.5, 0.0, 1.0) * (1.0 - highFront) * (1.0 - 0.5 * roundAir);
  const effortCut = -7.5 * softMelt;
  const palLift = withPalLift ? 5.5 * highFront : 0.0;
  const closeBackCut = -5.5 * closeBack;
  const conBoost = constr > 0.30 ? 2.5 * (constr - 0.30) : 0.0;
  const closeLift = withPalLift ? highFront * clamp(1 - constr * 4, 0, 1) : 0;
  return driveDb - 32.2 + closeLift + darkCut + jawSoftAir + effortCut + palLift + closeBackCut + conBoost;
}

const _evalCh = makeTractChain(DM02_SR);

/**
 * Evaluate `demon`'s FIXED harmonic body transfer function (dB relative to H1 = 0 dB)
 * from ONLY physiological coordinates `(f0, driveDb, F1, F2, F3, nasal, constr, place)`.
 * Analytically exact match to the 48 kHz LF + DF2T cascade vocal tract!
 */
function evalDemonBodyHarmDb(f, f0, driveDb, F1, F2, F3, nasal, constr, place) {
  const f0Safe = Math.max(DM02_F0_MIN, f0);
  const Rd = computeModalRd(driveDb, F1, nasal, constr);
  const lf = getLfCached(Rd);
  updateTractChain(_evalCh, driveDb, f0Safe, F1, F2, F3, nasal, constr, place, DM02_SR);
  const m1 = evalChainMag2(_evalCh, f0Safe, DM02_SR);
  const mf = evalChainMag2(_evalCh, f, DM02_SR);
  const lfRelDb = evalLfHarmDbCont(lf, f / f0Safe) - lf.harmDb[1];
  return lfRelDb + 10.0 * Math.log10((mf + 1e-18) / (m1 + 1e-18));
}

/**
 * Physiological glottal-chink aperiodicity fraction α ∈ [0, 0.72] (`1.0–6.2 kHz`):
 * Preserved calibrated diagnostic & jaw-coupling law (100% API/contract compatible).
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
  const hiCap = 0.72 - 0.18 * clamp((freq - 3800.0) / 1600.0, 0, 1.0);
  return clamp((aBase + aJaw + aCon) * nonNas, 0.0, hiCap);
}

/**
 * Evaluate `demon`'s FIXED studio anterior air PSD per 1024-FFT bin (dB relative to voiced driveDb!)
 * Analytically matched to `makeCloudChain()` (5.26-6.30 kHz, with /i/ palatal lift) + `makeHiAirChain()`
 * (9.95-12.35 kHz, with frequency-decoupled /i/ palLift above 8 kHz) across the 7.35 kHz piriform canyon.
 */
function evalDemonBodyVoicedAirPsdDb(freq, driveDb, F1, F2, F3, nasal, constr, place) {
  const gCloud = computeAirGainDb(driveDb, F1, F2, nasal, constr, true);
  const gHiAir = computeAirGainDb(driveDb, F1, F2, nasal, constr, false);
  const palW = clamp((8800.0 - freq) / 1600.0, 0.0, 1.0);
  const airRmsDb = gHiAir + (gCloud - gHiAir) * palW;
  const binOff = -20.0 * Math.log10(AIR_CHAIN_RMS) - 10.0 * Math.log10(FFT_N * 0.5);
  return airRmsDb + binOff + 10.0 * Math.log10(evalAirChainMag2(freq, DM02_SR) + 1e-18);
}

/**
 * Evaluate `demon`'s FIXED 5-manner unvoiced consonant relative spectral shape (dB) from
 * `(place, F2, constr, F3, isAffBurst)`.
 *
 * Wire-compatible 4-bit unvoiced manner codes (low nibble `constr = (cp & 0x0f)/15`):
 *   - Manner 0 (`constr < 0.25`, 0..3)   : Soft closure / residual exhale (`br`)
 *   - Manner 1 (`0.25 <= constr < 0.50`) : Glottal / palatal aspiration (`/h/`, devoiced `/i, u/`)
 *   - Manner 2 (`0.50 <= constr < 0.70`) : Fricatives & sibilants (`/f, sh, s/`; anterior `/s/` canyon-exempt!)
 *   - Manner 3 (`0.70 <= constr < 0.90`) : Affricates (`/ch, ts/`; frame-0 stop pop + clean sibilant tail)
 *   - Manner 4 (`constr >= 0.90`)        : Plosive stop bursts (`/p, k, t/`; legacy `place >= 0.78` routes to sibilant)
 * Note: 4-argument calls `(freq, driveDb, F2, place)` default `constr = 1.0` for 100% backward compatibility.
 */
function evalDemonBodyUnvoicedPsdDb(freq, driveDb, F2, place, constr = 1.0, F3 = 3200.0, isAffBurst = false) {
  // Manner 0: Soft closure / residual exhale (0..3)
  if (constr < 0.25) {
    const f2c = clamp(F2, 1000.0, 2800.0);
    const warm = 6.0 * bell(freq, 460.0, 320.0) + 5.5 * bell(freq, f2c, 680.0);
    const hiRoll = freq > 2200.0 ? -18.0 * clamp((freq - 2200.0) / 2800.0, 0.0, 1.4) : 0.0;
    const piri = -8.0 * bell(freq, 7350.0, 750.0);
    return driveDb - 26.0 + warm + hiRoll + piri;
  }

  // Manner 1: Glottal / palatal aspiration (/h/, devoiced /i, u/) — ZERO backCut, ZERO loPop, ZERO midValley
  if (constr < 0.50) {
    const f2c = clamp(F2, 1100.0, 3100.0);
    const f3c = clamp(F3, 2500.0, 3800.0);
    const loCut = -14.0 * clamp((950.0 - freq) / 750.0, 0.0, 1.2);
    const pk2 = 14.5 * bell(freq, f2c, 480.0);
    const pk3 = 13.0 * bell(freq, f3c, 580.0);
    const pk4 = 7.5 * bell(freq, 4450.0, 880.0);
    const piri = -10.0 * bell(freq, 7350.0, 720.0);
    const topRoll = freq > 9200.0 ? -18.0 * clamp((freq - 9200.0) / 3200.0, 0.0, 1.3) : 0.0;
    return driveDb - 26.0 + loCut + pk2 + pk3 + pk4 + piri + topRoll;
  }

  // Manner 2 (Fricatives /s, sh, f/), Manner 3 (Affricates /ch, ts/), and legacy DM02 v1 sibilants (constr >= 0.90 && place >= 0.78)
  if (constr < 0.90 || place >= 0.78) {
    if (place < 0.55) {
      // Bilabial / labiodental fricative /f/
      const fc = clamp(mix(1900.0, F2, 0.45), 1400.0, 2900.0);
      const loCut = -14.0 * clamp((1100.0 - freq) / 850.0, 0.0, 1.1);
      const pk = 12.0 * bell(freq, fc, 950.0) + 6.0 * bell(freq, 4200.0, 1200.0);
      const piri = -10.0 * bell(freq, 7350.0, 720.0);
      const topRoll = freq > 7500.0 ? -18.0 * clamp((freq - 7500.0) / 3200.0, 0.0, 1.2) : 0.0;
      return driveDb - 26.0 + loCut + pk + piri + topRoll;
    }

    const isAntS = clamp((place - 0.84) / 0.08, 0.0, 1.0);
    // Anterior /s, ts/: STRICTLY EXEMPT from posterior 7.25 kHz piriform fossa canyon; clean >9.0 kHz ultrasonic rolloff!
    const sPeak = 22.0 * bell(freq, 7000.0, 950.0);
    const sLoCut = -34.0 * clamp((4800.0 - freq) / 2800.0, 0.0, 1.35);
    const sTop = freq > 8600.0 ? -34.0 * clamp((freq - 8600.0) / 1800.0, 0.0, 1.5) : 0.0;
    // /s, ts/: share the fixed window power with a lower oral resonance.
    const sBody = 20 - 10 * ((freq - 2950) / 700) ** 2;
    const sCurve = Math.max(sPeak + sLoCut + sTop, sBody);

    // Postalveolar /sh, ch/: clean 4.18 kHz peak, zero loPop mud, clean 2.54/3.20 kHz restraint
    const shPeak = 22.0 * bell(freq, 4180.0, 620.0) + 4.5 * bell(freq, 5300.0, 700.0);
    const shLoCut = -34.0 * clamp((3340.0 - freq) / 1850.0, 0.0, 1.35);
    const shHiRoll = freq > 5600.0 ? -20.0 * clamp((freq - 5600.0) / 2600.0, 0.0, 1.3) : 0.0;
    const shPiri = -10.0 * bell(freq, 7350.0, 700.0);
    const shCurve = shPeak + shLoCut + shHiRoll + shPiri;

    let sib = mix(shCurve, sCurve, isAntS);
    if (isAffBurst) {
      const affFc = mix(3200.0, 5100.0, isAntS);
      sib += 11.5 * bell(freq, 620.0, 340.0) + 9.0 * bell(freq, affFc, 950.0);
    }
    return driveDb - 26.0 + sib;
  }

  // Manner 4: Plosive stop bursts (/p, k, t/)
  const isBack = clamp((0.26 - place) / 0.14, 0.0, 1.0);
  const isAlv = clamp((place - 0.56) / 0.12, 0.0, 1.0);
  const velarMask = (1.0 - isBack) * (1.0 - isAlv);
  const loPopGain = isBack > 0.4 ? 14.5 : isAlv > 0.5 ? 5.0 : 11.5;
  const loPop = loPopGain * bell(freq, 480.0, 360.0);

  let centerHz, bwHz, peakGain;
  if (place < 0.26) {
    centerHz = clamp(mix(1050.0, F2 * 0.55, 0.35), 920.0, 1450.0);
    bwHz = 380.0;
    peakGain = 11.5;
  } else if (place < 0.58) {
    centerHz = clamp(mix(2000.0, F2 * 0.94, 0.45), 1880.0, 2600.0);
    bwHz = 480.0;
    peakGain = 18.5;
  } else {
    centerHz = mix(3400.0, 3780.0, clamp((place - 0.58) / 0.22, 0.0, 1.0));
    bwHz = 520.0;
    peakGain = 19.5;
  }

  const mainPeak = peakGain * bell(freq, centerHz, bwHz);
  const backCut = -26.0 * isBack * clamp((freq - 1650.0) / 1200.0, 0.0, 1.25);
  const midValley =
    -velarMask * 10.5 * bell(freq, 4100.0, 720.0) -
    velarMask * 9.0 * clamp((freq - 2700.0) / 3100.0, 0.0, 1.0);
  const alvLoCut = -isAlv * 12.0 * clamp((2800.0 - freq) / 1350.0, 0.0, 1.0);
  const airSheen =
    (1.0 - isBack) *
    (velarMask * (10.5 * bell(freq, 5800.0, 900.0) + 2.5 * bell(freq, 10200.0, 2100.0)) +
      isAlv * (2.5 * bell(freq, 5400.0, 900.0)));
  const canyon72 = -mix(9.0, 11.5, isAlv) * bell(freq, 7450.0, 680.0);
  const topStart = isAlv > 0.5 ? 8800.0 : 11400.0;
  const topRoll = freq > topStart ? -18.0 * clamp((freq - topStart) / 2600.0, 0.0, 1.2) : 0.0;

  return driveDb - 26.0 + loPop + mainPeak + backCut + midValley + alvLoCut + airSheen + canyon72 + topRoll;
}

// Binary Pack / Parse (`8 B / 10 ms = 6.4 kbps`)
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
  if (version !== DM02_VERSION) {
    throw new Error(`DM02: unsupported version ${version}`);
  }
  const sr = buf.readUInt32LE(6);
  const hop = buf.readUInt16LE(10);
  if (sr < 8000 || sr > 192000 || hop < 1 || hop > sr) {
    throw new Error(`DM02: invalid header sr=${sr} hop=${hop}`);
  }
  const nRows = buf.readUInt32LE(12);
  const maxRowsInBuf = Math.floor((buf.length - DM02_HEADER_BYTES) / DM02_ROW_BYTES);
  if (nRows > maxRowsInBuf) {
    throw new Error(
      `DM02: truncated payload (header nRows=${nRows}, available rows=${maxRowsInBuf}, bytes=${buf.length})`
    );
  }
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

  const isEventUnvoiced = (ev) => {
    if (ev.unvoiced !== undefined) return Boolean(ev.unvoiced);
    if (ev.voiced !== undefined) return !ev.voiced;
    return DEFAULT_UNVOICED_SYMS.has(ev.sym);
  };

  for (let ei = 0; ei < events.length; ei++) {
    const ev = events[ei];
    const nF = Math.max(1, Math.round((ev.ms ?? 80) / 10));
    const g = DM02_GESTURES[ev.sym] || DM02_GESTURES.a;
    const isSil = ev.sym === "sil" || ev.sym === "_";
    const isUnv = isEventUnvoiced(ev);

    let constrVal = ev.constr ?? g.constr;
    if (isUnv && ev.constr === undefined && !DEFAULT_UNVOICED_SYMS.has(ev.sym)) {
      // Devoiced high vowel (/i, u/) -> Manner 1 glottal/palatal aspiration (5/15); devoiced /r/ -> tap burst (14/15)
      constrVal = ev.sym === "r" ? 14 / 15 : 5 / 15;
    }

    // Smooth F0 neighbor inheritance when a voiced consonant (e.g. default-voiced /r/) omits ev.f0
    let evF0A = ev.f0;
    let evF0B = ev.f0End;
    if (!isSil && !isUnv && evF0A === undefined) {
      let prevF0 = null;
      for (let p = ei - 1; p >= 0; p--) {
        const pe = events[p];
        if (pe.sym === "sil" || pe.sym === "_") break;
        if (!isEventUnvoiced(pe) && (pe.f0End !== undefined || pe.f0 !== undefined)) {
          prevF0 = pe.f0End ?? pe.f0;
          break;
        }
      }
      let nextF0 = null;
      for (let q = ei + 1; q < events.length; q++) {
        const qe = events[q];
        if (qe.sym === "sil" || qe.sym === "_") break;
        if (!isEventUnvoiced(qe) && qe.f0 !== undefined) {
          nextF0 = qe.f0;
          break;
        }
      }
      if (prevF0 !== null && nextF0 !== null) {
        evF0A = prevF0;
        evF0B = evF0B ?? nextF0;
      } else if (prevF0 !== null) {
        evF0A = prevF0;
      } else if (nextF0 !== null) {
        evF0A = nextF0;
      } else {
        evF0A = defaultF0;
      }
    }

    // A partly devoiced vowel still occupies one gesture. Retain its
    // original pitch trajectory and switch from aspiration to voicing
    // inside the slot. Always leave at least one hop for the nucleus.
    const leadHops = Math.min(nF - 1, Math.round((ev.devoicedLeadMs ?? 0) / 10));
    for (let j = 0; j < nF; j++) {
      if (isSil) {
        // Fade the breath into the neighboring silence without moving any tick.
        const d = events[ei + 1]?.sym === "br" ? nF - j : j + 1;
        if (d * 10 <= (ev.breathMs ?? 0)) {
          rows.push({ ...DM02_GESTURES.br, f0: 0, driveDb: -36 - 2 * (d * 10 / ev.breathMs) ** 2 });
        } else rows.push({ f0: 0, driveDb: -96 });
      } else {
        const u = nF > 1 ? j / (nF - 1) : 0.5;
        const aspirated = j < leadHops;
        const f0 = isUnv || aspirated ? 0 : (evF0B !== undefined ? mix(evF0A ?? defaultF0, evF0B, u) : (evF0A ?? defaultF0));
        const driveDb = ev.driveDb ?? (isUnv ? (constrVal < 0.25 ? -56.0 : -45.0) : defaultDrive);
        // /ss, shsh/: build up from a quiet constriction over two hops.
        const hold = ev.fricativeHoldMs ? clamp((ev.fricativeHoldMs / 10 + 1 - j) / 2, 0, 1) : 0;
        rows.push({
          f0,
          driveDb: aspirated ? -58 : driveDb - 14 * hold,
          f1: ev.f1 ?? g.f1,
          f2: ev.f2 ?? g.f2,
          f3: ev.f3 ?? g.f3,
          nasal: ev.nasal ?? g.nasal,
          constr: aspirated ? 5 / 15 : constrVal,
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

// A brief spike can fit inside a single 2.5 ms frame. Trim only the
// part above the local treble envelope, with a 2 ms shoulder either side.
function smoothTreble(out, sr) {
  const hop = Math.round(sr / 2000);
  const band = new Float32Array(out.length);
  const hp = makeBiquad();
  setHP2(hp, 2800, Math.SQRT1_2, sr);
  for (let i = 0; i < out.length; i++) band[i] = stepBiquad(hp, out[i]);
  hp.z1 = hp.z2 = 0;
  const power = new Float64Array(Math.ceil(out.length / hop));
  for (let i = out.length - 1; i >= 0; i--) {
    const x = stepBiquad(hp, band[i]);
    band[i] = x;
    power[Math.floor(i / hop)] += x * x;
  }
  // Overlap 1 ms energy windows by half to catch peaks straddling a boundary.
  for (let i = 0; i + 1 < power.length; i++) power[i] = (power[i] + power[i + 1]) * 0.5;
  const gain = new Float64Array(power.length).fill(1);
  // Compare with the local 15 ms median and the louder 20–40 ms
  // flank. Take the larger correction once, capped at 7 dB.
  const window = new Float64Array(29);
  const db = power.map(x => 10 * Math.log10(x / hop + 1e-10));
  for (let i = 14; i + 15 < power.length; i++) {
    if (power[i] < hop * 1e-8) continue;
    window.set(power.subarray(i - 14, i + 15));
    let excess = 10 * Math.log10(power[i] / Math.max(hop * 1e-9, window.sort()[14])) - 5;
    if (i >= 80 && i + 80 < power.length) {
      let head = 0, tail = 0;
      for (let j = 40; j < 80; j += 2) {
        head += db[i - j];
        tail += db[i + j];
      }
      excess = Math.max(excess, db[i] - Math.max(head, tail) / 20 - 11);
    }
    if (excess <= 0) continue;
    const reduction = 1 - dbToLin(-Math.min(7, 1.4 * excess));
    for (let k = -4; k <= 4; k++) {
      gain[i + k] = Math.min(gain[i + k], 1 - reduction * (0.5 + 0.5 * Math.cos(Math.PI * k / 5)));
    }
  }
  for (let i = 0; i < out.length; i++) {
    const t = i / hop - 1, j = Math.floor(t);
    out[i] += band[i] * (mix(gain[Math.max(0, j)], gain[Math.min(gain.length - 1, j + 1)], t - j) - 1);
  }
}

// S9 trial: soften brief upper-band peaks while leaving sustained
// frication and the low band alone. A forward/backward split keeps the
// correction in phase. The extra 3.2 kHz filter is detector-only.
function softenTransients(out, sr) {
  const chunk = Math.round(sr / 400); // 2.5 ms
  const n = Math.ceil(out.length / chunk);
  const hi = new Float32Array(out.length);
  const hp = makeBiquad(), detector = makeBiquad();
  setHP2(detector, 3200, Math.SQRT1_2, sr);
  setHP2(hp, 2300, Math.SQRT1_2, sr);
  for (let i = 0; i < out.length; i++) hi[i] = stepBiquad(hp, out[i]);
  hp.z1 = hp.z2 = 0;
  const energy = new Float64Array(n);
  for (let i = out.length - 1; i >= 0; i--) {
    hi[i] = stepBiquad(hp, hi[i]);
    const h = stepBiquad(detector, hi[i]);
    energy[Math.floor(i / chunk)] += h * h;
  }
  // Compare the log envelope with the louder flank (15–45 ms away).
  // Trial knee at +8 dB, at most 7 dB of reduction. Overlapping
  // corrections share one smooth envelope rather than adding up.
  const db = energy.map(p => 10 * Math.log10(p / chunk + 1e-10));
  const gain = new Float64Array(n).fill(1);
  for (let i = 0; i < n; i++) {
    if (db[i] < -80) continue;
    let left = 0, right = 0;
    for (let k = 6; k < 18; k++) {
      left += db[Math.max(0, i - k)];
      right += db[Math.min(n - 1, i + k)];
    }
    const excess = db[i] - Math.max(left, right) / 12 - 8;
    if (excess <= 0) continue;
    const reduction = 1 - dbToLin(-Math.min(7, excess));
    for (let j = Math.max(0, i - 4); j <= Math.min(n - 1, i + 4); j++) {
      const d = Math.max(0, Math.abs(i - j) - 1);
      gain[j] = Math.min(gain[j], 1 - reduction * (0.5 + 0.5 * Math.cos(Math.PI * d / 4)));
    }
  }
  for (let i = 0; i < out.length; i++) {
    const t = i / chunk - 0.5, j = Math.floor(t);
    out[i] += hi[i] * (mix(gain[Math.max(0, j)], gain[Math.min(n - 1, j + 1)], t - j) - 1);
  }
}

/**
 * Decode DM02 (`8 B / 10 ms`) strictly through `demon`'s locked physical vocal instrument!
 *
 * Pass 1: Local Articulatory Inertia, Laryngeal Aerodynamics, Microprosody & Coarticulation (F8-F11)
 *   - Occlusion-aware asymmetric vocal-tract smoothing (`F1, F2, F3, nasal, constr`) + causal
 *     nasal-release & post-unvoiced CV formant locus glides (zero UTAU CV seams, zero global drive state!)
 *   - Local deficit nasal/constriction aerodynamics, local onset adduction, local 20 ms open-silence
 *     spin-down tail (strictly exempting airtight stop closures), and span-seeded 15-20 Hz edge F0 flutter
 *   - Universal laryngeal microprosody (voiced obstruent F0 dip & post-voiceless-stop F0 onset lift)
 * Pass 2: Analytical Parseval gain calibration of shared 48 kHz DF2T cascade + F6 exhale
 * Pass 3: Coherent 48 kHz LF glottal derivative + flow-modulated aspiration + F6 creak/exhale +
 *         5-pole cascade vocal tract + cloud/angel air + place-tracking release bursts + voiced fricatives
 *         + wire-compatible 5-manner unvoiced consonant engine
 * Pass 4: Continuous velvet room floor / airtight stop occlusion -> 20 Hz DC blocker -> C^1 soft clipper
 */
function decodeDm02(buf, options = {}) {
  const { sr, hop, rows } = parseDm02Bytes(buf);
  const nRows = rows.length;
  const totalSamples = nRows * hop;
  // Live PCM budget. Reject before allocating or rendering, never truncate speech.
  if (totalSamples > sr * 30) process.exit(42);
  const out = new Float32Array(totalSamples);
  const baseSeed = (options.seed ?? 20260419) >>> 0;
  const rng = makeRng(baseSeed);
  const floorRng = makeRng((baseSeed ^ 0x9e3779b9) >>> 0);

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
      voicedF0St.push(12 * Math.log2(r.f0 / 285));
    }
  }

  // F7 + M1 Advisory #1: Classify airtight voiceless stop closures on raw silent spans <= 12 rows (<= 120 ms)
  // immediately preceding a plosive/affricate unvoiced frame (constr >= 0.70); purely local predicate!
  const isStopClosure = new Uint8Array(nRows);
  const shortClosure = new Uint8Array(nRows);
  const longRelease = new Uint8Array(nRows);
  for (let a = 0; a < nRows; ) {
    if (fVoiced[a] || fUnvoiced[a]) { a++; continue; }
    let b = a + 1;
    while (b < nRows && !fVoiced[b] && !fUnvoiced[b]) b++;
    const spanLen = b - a;
    // S9: the resolver leaves 2 hops before /t/, 11 before /tt/.
    // Lead and post-breath silence are at most 10 hops on their own.
    // Extra written っ extend the gap beyond the 12-hop floor classifier.
    if (spanLen >= 11 && b < nRows) longRelease[b] = 1;
    if (
      a > 0 &&
      b < nRows &&
      spanLen <= 12 &&
      fUnvoiced[b] === 1 &&
      rows[b].constr >= 0.70
    ) {
      for (let k = a; k < b; k++) isStopClosure[k] = 1;
      // Only ordinary 20 ms medial stops, never the 110 ms geminate gap.
      if (spanLen === 2 && fVoiced[a - 1] && rows[b].constr >= 0.90)
        shortClosure.fill(1, a, b);
    }
    a = b;
  }

  // Monotone-pitch rescue gate ONLY (preserved verbatim for FLAT285 / { flat: true }; zero drive globals!)
  const f0SpreadSt = pctArr(voicedF0St, 0.85) - pctArr(voicedF0St, 0.15);
  const flatPitchAmt = clamp((1.6 - f0SpreadSt) / 1.2, 0, 1);

  // Snapshot unmodified input arrays BEFORE Pass 1A smoothing/coarticulation
  const rawDrive = Float64Array.from(fDrive);
  const rawF1 = Float64Array.from(f1Arr);
  const rawF2 = Float64Array.from(f2Arr);
  const rawF3 = Float64Array.from(f3Arr);
  const rawNas = Float64Array.from(nasArr);
  const rawCon = Float64Array.from(conArr);
  const rawPlc = Float64Array.from(plcArr);

  // Pass 1: Local Vocal-Tract Inertia, Coarticulation, Aerodynamics & Microprosody
  // 1A) Physical jaw/tongue/velum inertia across contiguous voiced spans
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
  // Occlusion-aware asymmetric F2 smoothing: blocks non-physical backward vowel -> closure F2 bleed!
  const smoothSpanF2 = (passes, alpha = 0.22) => {
    const tmp = new Float64Array(nRows);
    for (let p = 0; p < passes; p++) {
      tmp.set(f2Arr);
      for (let i = 0; i < nRows; i++) {
        if (!fVoiced[i]) continue;
        const l = i > 0 && fVoiced[i - 1] ? f2Arr[i - 1] : f2Arr[i];
        const blockRight =
          i + 1 < nRows &&
          fVoiced[i + 1] &&
          ((rawNas[i] > 0.25 && rawNas[i + 1] < 0.15) || (rawCon[i] > 0.45 && rawCon[i + 1] < 0.15));
        const r = i + 1 < nRows && fVoiced[i + 1] && !blockRight ? f2Arr[i + 1] : f2Arr[i];
        tmp[i] = alpha * l + (1 - 2 * alpha) * f2Arr[i] + alpha * r;
      }
      f2Arr.set(tmp);
    }
  };
  // Crisp nasal-release smoothing: prevents nasalization smearing forward into oral vowel (e.g. /n/ -> /o/)
  const smoothSpanNas = (passes, alpha = 0.16) => {
    const tmp = new Float64Array(nRows);
    for (let p = 0; p < passes; p++) {
      tmp.set(nasArr);
      for (let i = 0; i < nRows; i++) {
        if (!fVoiced[i]) continue;
        const blockLeft = i > 0 && fVoiced[i - 1] && rawNas[i] < 0.15 && rawNas[i - 1] > 0.30;
        const l = i > 0 && fVoiced[i - 1] && !blockLeft ? nasArr[i - 1] : nasArr[i];
        const r = i + 1 < nRows && fVoiced[i + 1] ? nasArr[i + 1] : nasArr[i];
        tmp[i] = alpha * l + (1 - 2 * alpha) * nasArr[i] + alpha * r;
      }
      nasArr.set(tmp);
    }
  };
  smoothSpan(f1Arr, 1, 0.22);
  smoothSpanF2(1, 0.18);
  smoothSpan(f3Arr, 1, 0.22);
  smoothSpanNas(1, 0.16);
  smoothSpan(conArr, 1, 0.16);
  smoothSpan(fF0, 2, 0.22);

  // Causal nasal-release F2 glide (/m/->/e/, /n/->/o/) + velar /g/ forward coarticulation (F11 + Adv #4)
  for (let i = 1; i < nRows; i++) {
    if (!fVoiced[i] || !fVoiced[i - 1]) continue;
    if (rawNas[i - 1] > 0.30 && rawNas[i] < 0.15) {
      f2Arr[i] = clamp(mix(rawF2[i - 1], f2Arr[i], 0.62), DM02_F2_MIN, DM02_F2_MAX);
      if (i + 1 < nRows && fVoiced[i + 1] && rawNas[i + 1] < 0.15) {
        f2Arr[i + 1] = clamp(mix(rawF2[i - 1], f2Arr[i + 1], 0.88), DM02_F2_MIN, DM02_F2_MAX);
      }
    } else if (
      rawCon[i - 1] < 0.15 &&
      rawNas[i - 1] < 0.15 &&
      rawNas[i] < 0.15 &&
      rawCon[i] >= 0.25 &&
      rawCon[i] <= 0.45 &&
      rawPlc[i] >= 0.30 &&
      rawPlc[i] <= 0.55
    ) {
      const prevF2 = rawF2[i - 1];
      f2Arr[i] = clamp(mix(f2Arr[i], prevF2, 0.55), DM02_F2_MIN, DM02_F2_MAX);
      if (
        i + 1 < nRows &&
        fVoiced[i + 1] &&
        rawCon[i + 1] >= 0.25 &&
        rawCon[i + 1] <= 0.45 &&
        rawPlc[i + 1] >= 0.30 &&
        rawPlc[i + 1] <= 0.55
      ) {
        f2Arr[i + 1] = clamp(mix(f2Arr[i + 1], prevF2, 0.25), DM02_F2_MIN, DM02_F2_MAX);
      }
    }
  }

  // 1A-bis) Anticipatory unvoiced coarticulation (k <= 10 frames):
  //         Plosives (/k, t, p/) and glottal/labial aspirates (/h, f/) track upcoming vowel F2 & F3!
  //         Velar /k/ before rounded /o/ (F2 < 1380) naturally shifts back-velar (place ~ 0.16).
  for (let i = 0; i < nRows; i++) {
    if (!fUnvoiced[i]) continue;
    let nextF2 = 0, nextF3 = 0;
    for (let k = 1; k <= 10 && i + k < nRows; k++) {
      if (fVoiced[i + k]) {
        nextF2 = f2Arr[i + k];
        nextF3 = f3Arr[i + k];
        break;
      }
    }
    if (nextF2 > 0) {
      const isPlo = conArr[i] >= 0.90 && plcArr[i] < 0.78;
      const isAspLab = conArr[i] >= 0.25 && conArr[i] < 0.70 && plcArr[i] <= 0.22;
      if (isPlo || isAspLab) {
        f2Arr[i] = nextF2;
        f3Arr[i] = nextF3;
        if (isPlo && plcArr[i] >= 0.28 && plcArr[i] <= 0.56 && nextF2 < 1380) {
          plcArr[i] = 0.16;
        }
      }
    }
  }

  // 1A-ter) F9 Post-unvoiced CV formant locus glides (reads pre-overwrite rawPlc[a - 1] & rawCon[a - 1]!)
  for (let a = 0, b; a < nRows; a = b) {
    if (!fVoiced[a]) { b = a + 1; continue; }
    b = a + 1;
    while (b < nRows && fVoiced[b]) b++;
    const len = b - a;
    if (a > 0 && fUnvoiced[a - 1] === 1 && rawCon[a - 1] >= 0.50 && len >= 2) {
      const refK = Math.min(b - 1, a + 2);
      const inF2Move = Math.abs(rawF2[refK] - rawF2[a]);
      const inF1Move = Math.abs(rawF1[refK] - rawF1[a]);
      const wCv = clamp((160.0 - inF2Move) / 120.0, 0.0, 1.0) * clamp((80.0 - inF1Move) / 60.0, 0.0, 1.0);
      if (wCv > 0.02) {
        const plc = clamp(rawPlc[a - 1], 0.0, 1.0);
        const f1Loc = 370.0;
        let f2Loc = clamp(920.0 + 1880.0 * Math.pow(plc, 1.05), 950.0, 2800.0);
        if (plc >= 0.26 && plc <= 0.56) {
          f2Loc = clamp(mix(f2Loc, rawF2[a], 0.40) + 180.0, 1150.0, 2750.0);
        }
        const f3Loc = mix(2680.0, 3420.0, plc);
        const nGlide = Math.min(5, len);
        for (let j = 0; j < nGlide; j++) {
          const idx = a + j;
          const taper = 1.0 - j / 5.0;
          const b1 = wCv * 0.58 * Math.exp(-j / 2.0) * taper;
          const b2 = wCv * 0.78 * Math.exp(-j / 2.2) * taper;
          const b3 = wCv * 0.50 * Math.exp(-j / 2.2) * taper;
          f1Arr[idx] = clamp(mix(f1Arr[idx], f1Loc, b1), DM02_F1_MIN, DM02_F1_MAX);
          f2Arr[idx] = clamp(mix(f2Arr[idx], f2Loc, b2), DM02_F2_MIN, DM02_F2_MAX);
          f3Arr[idx] = clamp(mix(f3Arr[idx], f3Loc, b3), DM02_F3_MIN, DM02_F3_MAX);
        }
      }
    }
  }

  // 1B) Strictly local physiological aerodynamics, microprosody, tap floor & release bursts (NO flatDriveAmt!)
  const unvMannerOf = (con, plc) => {
    if (con < 0.25) return 0;
    if (con < 0.50) return 1;
    if (con < 0.70 || (con >= 0.90 && plc >= 0.78)) return 2;
    if (con < 0.90) return 3;
    return 4;
  };
  const unvRunIdx = new Int32Array(nRows);
  const releaseBurst = new Float64Array(nRows);
  const releasePlace = new Float64Array(nRows);
  const releaseIsAlvNas = new Uint8Array(nRows);
  const spanIsSynth = new Uint8Array(nRows);

  for (let a = 0, b; a < nRows; a = b) {
    if (!fVoiced[a]) {
      if (fUnvoiced[a]) {
        b = a + 1;
        while (b < nRows && fUnvoiced[b]) b++;
        // Process contiguous same-manner sub-runs inside [a, b)
        for (let sa = a, sb; sa < b; sa = sb) {
          const m = unvMannerOf(rawCon[sa], rawPlc[sa]);
          sb = sa + 1;
          while (sb < b && unvMannerOf(rawCon[sb], rawPlc[sb]) === m) sb++;
          // Release and drive share the same local clock, including
          // transitions without a silent frame between manners.
          for (let i = sa; i < sb; i++) unvRunIdx[i] = i - sa;
          const uLen = sb - sa;
          if (m === 4) {
            // Plosive stop burst: smooth local aerodynamic decay (WTW-guarded across full unvoiced run!) + cool /t/ ceiling
            const maxDrv = rawPlc[sa] >= 0.58 ? -45.0 : -38.0;
            if (uLen >= 2) {
              const rawDrop = rawDrive[sa] - rawDrive[b - 1];
              const wBurst = clamp((6.0 - rawDrop) / 5.0, 0.0, 1.0);
              for (let i = sa; i < sb; i++) {
                const k = i - sa;
                const delta = wBurst * (3.0 * Math.exp(-k / 0.85) - 8.5 * (1.0 - Math.exp(-k / 1.35)));
                fDrive[i] = clamp(fDrive[i] + delta, -74.0, maxDrv);
              }
            } else {
              fDrive[sa] = clamp(fDrive[sa], -74.0, maxDrv);
            }
          } else if (m === 3) {
            // S8: ち・つ had a 5 dB step above their own frication.
            // Use the tail ceiling from the release, keeping the stop spectrum.
            const sibCeil = -47.5;
            const nextIsV = sb < nRows && fVoiced[sb] === 1;
            for (let i = sa; i < sb; i++) {
              const k = i - sa;
              if (k === 0) {
                fDrive[i] = clamp(fDrive[i], -68.0, sibCeil);
              } else {
                const tailFade = uLen >= 3 && k === uLen - 1 ? (nextIsV ? -8.5 : -3.5) : 0.0;
                fDrive[i] = clamp(Math.min(fDrive[i], sibCeil) + tailFade, -74.0, sibCeil);
              }
            }
          } else if (m === 2) {
            // Fricative / Sibilant (/s, sh, f/): silk attack/decay ceiling (gradual alveolar approach/release prevents /s/ canyon spill!)
            const prevIsV = sa > 0 && fVoiced[sa - 1] === 1;
            const nextIsV = sb < nRows && fVoiced[sb] === 1;
            for (let i = sa; i < sb; i++) {
              const k = i - sa;
              const isAnt = plcArr[i] >= 0.85;
              // S9: keep the /s/ edges tapered but share the /sh/ body
              // ceiling. Quiet frication was being read as a closure.
              const ceil = plcArr[i] >= 0.55 ? -47.5 : -50.0;
              const antFade = uLen >= 5 ? -16.5 : -8.5;
              const antFade2 = uLen >= 6 ? -12.5 : 0.0;
              const edgeEnv =
                uLen >= 3
                  ? k === 0
                    ? (prevIsV && isAnt ? antFade : -4.0)
                    : k === 1 && prevIsV && isAnt && uLen >= 6
                      ? antFade2
                      : k === uLen - 1
                        ? (nextIsV && isAnt ? antFade : -4.0)
                        : k === uLen - 2 && nextIsV && isAnt && uLen >= 6
                          ? antFade2
                          : 0.0
                  : 0.0;
              fDrive[i] = clamp(Math.min(fDrive[i], ceil) + edgeEnv, -74.0, ceil);
            }
          } else if (m === 1) {
            // Glottal / palatal aspiration (/h/, devoiced /i, u/, WTW VOT): sustained breath (preserve already-quiet WTW VOT!)
            for (let i = sa; i < sb; i++) {
              const k = i - sa;
              const edgeEnv = uLen >= 3 ? (k === 0 ? -2.5 : k === uLen - 1 ? -1.5 : 0.0) : 0.0;
              const isVotTail = sa > a && unvMannerOf(rawCon[sa - 1], rawPlc[sa - 1]) === 4;
              fDrive[i] = isVotTail
                ? clamp(fDrive[i], -74.0, -45.0)
                : clamp(Math.min(fDrive[i], -45.0) + edgeEnv, -74.0, -45.0);
            }
          } else {
            // Manner 0 soft closure / residual exhale
            for (let i = sa; i < sb; i++) {
              // Pre-fricative inhale (-38..-36) needs more headroom than a quiet exhale (-42.5).
              fDrive[i] = rawDrive[i] > -41 ? Math.min(rawDrive[i] - 8, -43.5) : clamp(fDrive[i] - 7.5, -78, -52);
            }
          }
        }
        // Local intra-unvoiced-span upward slew guard (prevents chaos drive step clicks without touching frame a!)
        for (let i = a + 1; i < b; i++) {
          if (fDrive[i] > fDrive[i - 1] + 14.0) fDrive[i] = fDrive[i - 1] + 14.0;
        }
        continue;
      }
      b = a + 1;
      continue;
    }

    b = a + 1;
    while (b < nRows && fVoiced[b]) b++;
    const len = b - a;

    // Strictly local span metadata (zero global state!)
    let spanMinDrv = Infinity, spanMaxDrv = -Infinity;
    for (let i = a; i < b; i++) {
      if (rawDrive[i] < spanMinDrv) spanMinDrv = rawDrive[i];
      if (rawDrive[i] > spanMaxDrv) spanMaxDrv = rawDrive[i];
    }
    const spanSpread = spanMaxDrv - spanMinDrv;
    const localFlatSpan = clamp((3.5 - spanSpread) / 2.5, 0.0, 1.0);

    // Local onset hardness detector (strictly 0 on already-ramped WTW where early rise >= 2.2 dB!)
    const prevIsUnv = a > 0 && fUnvoiced[a - 1] === 1;
    const prevDrv = prevIsUnv ? rawDrive[a - 1] : -80.0;
    const peakEarlyRise = Math.max(
      rawDrive[Math.min(b - 1, a + 1)] - rawDrive[a],
      rawDrive[Math.min(b - 1, a + 2)] - rawDrive[a]
    );
    const entryJump = rawDrive[a] - prevDrv;
    const wOn =
      clamp((rawDrive[a] + 50.0) / 12.0, 0.0, 1.0) *
      clamp((2.2 - peakEarlyRise) / 1.8, 0.0, 1.0) *
      clamp((entryJump - 4.0) / 8.0, 0.0, 1.0);
    // An isolated short vowel leading into a closure (あっ) has no
    // consonant to mask the attack. Ease in until its last hop to
    // avoid a brief treble spike between the two quiet intervals.
    const shortAttack = !prevIsUnv && isStopClosure[b] && len <= 6;
    const nOn = shortAttack ? Math.max(1, len - 1)
      : Math.min(prevIsUnv || rawNas[a] > 0.30 ? 3 : 4, Math.max(1, Math.floor(len * 0.65)));
    // In a short voiced island between silences (えっ、でっか) the
    // two ramps would compress most of the vowel into one sharp peak.
    // Keep the closure silent and distribute the energy inside the vowel.
    const isolated = !prevIsUnv && len <= 11 && b < nRows && !fUnvoiced[b];
    const onDepth = isolated && len <= 6 ? 7 : prevIsUnv ? 12.5 : rawNas[a] > 0.30 ? 13.0 : 18.0;

    // Local offset hardness detector (strictly 0 on already-faded WTW where late drop >= 2.2 dB!)
    const nextIsSil = b < nRows && !fVoiced[b] && !fUnvoiced[b];
    const nextIsStopClo = nextIsSil && isStopClosure[b] === 1;
    const peakLateDrop = Math.max(
      rawDrive[Math.max(a, b - 2)] - rawDrive[b - 1],
      rawDrive[Math.max(a, b - 3)] - rawDrive[b - 1]
    );
    const wOff =
      clamp((rawDrive[b - 1] + 52.0) / 12.0, 0.0, 1.0) *
      clamp((2.2 - peakLateDrop) / 1.8, 0.0, 1.0);
    const isQuietOpenEnd = nextIsSil && !nextIsStopClo && rawDrive[b - 1] <= -35.5 && rawDrive[b - 1] >= -40.5;
    const slowEnd = !isolated && isQuietOpenEnd && len >= 8;
    const nOff = slowEnd ? 7 : 4;
    const offDepth = isolated ? (len <= 6 ? 1 : 4) : slowEnd ? 12.5 : 9.0;
    if (wOn > 0.25 || wOff > 0.25) {
      for (let i = a; i < b; i++) spanIsSynth[i] = 1;
    }

    // F9 universal microprosody weight (1 - flatPitchAmt)
    const mpScale = 1.0 - flatPitchAmt;
    const prevStopLift =
      a > 0 && fUnvoiced[a - 1] === 1
        ? (rawCon[a - 1] >= 0.70 ? 1.0 : rawCon[a - 1] >= 0.50 ? 0.45 : 0.0)
        : 0.0;

    for (let i = a; i < b; i++) {
      const j = i - a;
      const rem = b - 1 - i;
      const u = len > 1 ? j / (len - 1) : 0.5;

      // 1) Deficit-based local nasal/constriction attenuation (±5 frames open-vowel reference!)
      let addLoss = 0.0;
      if (nasArr[i] > 0.06 || conArr[i] > 0.10) {
        let vowRef = -999.0;
        const loK = Math.max(a, i - 5);
        const hiK = Math.min(b - 1, i + 5);
        for (let k = loK; k <= hiK; k++) {
          if (rawNas[k] < 0.15 && rawCon[k] < 0.15 && rawDrive[k] > vowRef) vowRef = rawDrive[k];
        }
        if (vowRef > -90.0) {
          const targetLoss = 7.8 * Math.pow(nasArr[i], 1.15) + 9.5 * conArr[i] * (1.0 - nasArr[i]);
          const alreadyAtten = Math.max(0.0, vowRef - rawDrive[i]);
          addLoss = -Math.max(0.0, targetLoss - alreadyAtten);
        }
      }

      // 2) Local onset adduction ramp, offset damping/quiet-end melt & span-local breathArc / jawRad
      const onRamp = j < nOn ? -onDepth * wOn * Math.pow(1.0 - j / nOn, 1.75) : 0.0;
      const offRamp = rem < nOff && len >= 6 ? -offDepth * wOff * Math.pow(1.0 - rem / nOff, 1.55) : 0.0;
      const jawRad = localFlatSpan * 0.6 * clamp((f1Arr[i] - 630.0) / 280.0, -0.5, 1.0);
      const breathArc = localFlatSpan * (1.6 * Math.exp(-u / 0.45) - 1.8 * Math.pow(u, 1.35));
      fDrive[i] = clamp(fDrive[i] + addLoss + onRamp + offRamp + jawRad + breathArc, -78.0, -21.0);

      // 3) Place-tracking oral stop/tap release burst & alveolar nasal release transient (F11)
      if (i > a && rawNas[i - 1] < 0.25 && conArr[i - 1] > 0.18 && conArr[i] < conArr[i - 1] - 0.08) {
        releaseBurst[i] = (isolated ? 0.5 : 1) * clamp((conArr[i - 1] - conArr[i]) * 2.2, 0.0, 1.0);
        releasePlace[i] = rawPlc[i - 1];
      } else if (i > a && rawNas[i - 1] > 0.30 && rawNas[i] < 0.15 && rawPlc[i - 1] > 0.50) {
        releaseBurst[i] = 0.55;
        releasePlace[i] = rawPlc[i - 1];
        releaseIsAlvNas[i] = 1;
      }

      // 4) Preserved monotone-pitch rescue (FLAT285 / { flat: true })
      if (flatPitchAmt > 0.05) {
        const targetHz = mix(326.0, 258.0, Math.pow(u, 0.95)) + (nasArr[i] > 0.5 && u < 0.25 ? 10.0 * (1 - u / 0.25) : 0);
        fF0[i] = clampDemonBodyF0(mix(fF0[i], targetHz, flatPitchAmt));
      }

      // 5) F9 Universal laryngeal microprosody (voiced obstruent dip & post-voiceless-stop onset lift)
      if (mpScale > 0.05) {
        let df0 = 0.0;
        const obsW =
          clamp((rawCon[i] - 0.18) / 0.16, 0.0, 1.0) *
          clamp((0.25 - rawNas[i]) / 0.15, 0.0, 1.0);
        if (obsW > 0.01) {
          df0 -= (4.5 + 1.5 * clamp((rawCon[i] - 0.34) / 0.45, 0.0, 1.0)) * obsW;
        }
        if (prevStopLift > 0.01 && j < 5) {
          df0 += 9.5 * prevStopLift * Math.exp(-j / 2.8);
        }
        if (Math.abs(df0) > 1e-4) {
          fF0[i] = clampDemonBodyF0(fF0[i] + mpScale * df0);
        }
      }
    }

    // Zero-mean slow intra-vowel chest-breath micro-swell on sustained flat vowel plateaus (>= 80 ms, <= 220 ms)
    const swellScale = 1.0 - localFlatSpan;
    if (swellScale > 0.05) {
      for (let p = a; p < b; ) {
        if (rawNas[p] >= 0.20 || rawCon[p] >= 0.20) { p++; continue; }
        let q = p + 1;
        while (
          q < b &&
          rawNas[q] < 0.20 &&
          rawCon[q] < 0.20 &&
          Math.abs(rawDrive[q] - rawDrive[p]) < 0.35
        ) q++;
        const pLen = q - p;
        if (pLen >= 8 && pLen <= 22) {
          for (let k = p; k < q; k++) {
            const up = (k - p) / (pLen - 1);
            const arc = 0.55 * Math.sin(Math.PI * up) - 0.35 - 0.32 * (2.0 * up - 1.0);
            fDrive[k] = clamp(fDrive[k] + swellScale * arc, -78.0, -21.0);
          }
        }
        p = q;
      }
    }

    // F11 Short intervocalic voiced /r/ tap subglottal aerodynamic floor (prevents excessive >11 dB tap dip)
    for (let s = a + 1; s < b - 1; ) {
      if (rawCon[s] >= 0.45 && rawNas[s] < 0.20) {
        let e = s + 1;
        while (e < b && rawCon[e] >= 0.45 && rawNas[e] < 0.20) e++;
        if (e < b && e - s <= 3) {
          const refVDrive = Math.max(fDrive[s - 1], fDrive[e]);
          const floorDrv = refVDrive - 11.0;
          for (let k = s; k < e; k++) {
            if (fDrive[k] < floorDrv) fDrive[k] = floorDrv;
          }
        }
        s = e;
      } else {
        s++;
      }
    }

    // Local intra-span voiced drive upward-slew guard (max +14 dB / 10 ms physiological pressure build)
    for (let i = a + 1; i < b; i++) {
      if (fDrive[i] > fDrive[i - 1] + 14.0) fDrive[i] = fDrive[i - 1] + 14.0;
    }

    // F8 Local 20 ms organic laryngeal spin-down tail into OPEN trailing silence (strictly NEVER into stop closure!)
    if (nextIsSil && !nextIsStopClo && fDrive[b - 1] > -56.0) {
      let freeSil = 0;
      while (b + freeSil < nRows && !fVoiced[b + freeSil] && !fUnvoiced[b + freeSil] && !isStopClosure[b + freeSil]) {
        freeSil++;
      }
      const maxTail = b + freeSil < nRows ? Math.max(0, freeSil - 1) : freeSil;
      const tailSteps = Math.min(2, maxTail);
      const endDrv = fDrive[b - 1];
      for (let t = 0; t < tailSteps; t++) {
        const idx = b + t;
        fVoiced[idx] = 1;
        spanIsSynth[idx] = spanIsSynth[b - 1];
        fF0[idx] = clampDemonBodyF0(fF0[b - 1] - (t + 1) * 2.5);
        fDrive[idx] = clamp(endDrv - (t === 0 ? 9.5 : 20.0), -78.0, -24.0);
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

  // 1C) F8 Concatenation-invariant span-seeded 15-20 Hz edge F0 micro-flutter (applied AFTER smoothSpan(fF0))
  const edgeAmt = new Float64Array(nRows);
  const seedBase = (options.seed ?? 20260419) >>> 0;
  for (let a = 0, b; a < nRows; a = b) {
    if (!fVoiced[a]) { b = a + 1; continue; }
    b = a + 1;
    while (b < nRows && fVoiced[b]) b++;
    const len = b - a;
    for (let i = a; i < b; i++) {
      const j = i - a, rem = b - 1 - i;
      edgeAmt[i] = Math.max(j < 4 ? (4 - j) / 4 : 0, rem < 4 ? (4 - rem) / 4 : 0);
    }
    if (len < 6) continue;
    // WTW edge roughness guard: avoids double-fluttering already-living WTW contours (protects G1/G2/G3/G14!)
    let sqEdge = 0, cntEdge = 0;
    for (let i = a + 1; i + 1 < b; i++) {
      const j = i - a, rem = b - 1 - i;
      if (j < 6 || rem < 6) {
        const d2 = 12.0 * Math.log2(fF0[i] / Math.sqrt(fF0[i - 1] * fF0[i + 1]));
        sqEdge += d2 * d2;
        cntEdge++;
      }
    }
    const inEdgeRms = cntEdge > 0 ? Math.sqrt(sqEdge / cntEdge) : 0;
    const synthW = spanIsSynth[a] ? 1.0 : 0.12;
    const wFlt = clamp((0.18 - inEdgeRms) / 0.14, 0.0, 1.0) * synthW;
    if (wFlt <= 0.02) continue;

    // Local deterministic hash strictly from span features + decode seed (bit-exact concatenation invariance!)
    let h =
      (seedBase ^
        Math.imul(Math.round(fF0[a] * 10), 2654435761) ^
        Math.imul(Math.round(f2Arr[a]), 2246822519) ^
        Math.imul(len, 3266489917)) >>>
      0;
    const nextU = () => {
      h = (h + 0x6d2b79f5) >>> 0;
      let t = Math.imul(h ^ (h >>> 15), 1 | h);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const isPostStop = a > 0 && fUnvoiced[a - 1] === 1 && rawCon[a - 1] >= 0.70;
    const phOn = isPostStop ? 0.0 : (nextU() - 0.5) * 0.7;
    const phOff = (nextU() - 0.5) * 0.7;
    const ampSt = 0.64 * wFlt;
    const perOn = 3.2 + 0.4 * nextU();
    const perOff = 3.2 + 0.4 * nextU();

    for (let i = a; i < b; i++) {
      const j = i - a, rem = b - 1 - i;
      let dSt = 0.0;
      if (j < 4) {
        const w = Math.exp(-j / 2.2) * (1.0 - j / 4.0);
        const osc = Math.cos((TWO_PI * j) / perOn + phOn);
        dSt += ampSt * w * (isPostStop && j <= 2 ? Math.max(0.0, osc) * 0.36 : osc);
      }
      if (rem < 4 && len >= 9) {
        const w = Math.exp(-rem / 2.2) * (1.0 - rem / 4.0);
        dSt += ampSt * w * Math.cos((TWO_PI * rem) / perOff + phOff);
      }
      if (Math.abs(dSt) > 1e-4) {
        fF0[i] = clampDemonBodyF0(fF0[i] * Math.pow(2.0, dSt / 12.0));
      }
    }
  }

  // Pass 2: Exact Analytical Parseval Calibration of Glottal Excitation Gain
  //         for Shared 48 kHz DF2T Cascade Vocal Tract
  const halfN = FFT_N >> 1;
  const kExhHp = Math.tan((Math.PI * 380.0) / sr);
  const exhHpG = 1.0 / (1.0 + kExhHp);
  const exhHpA1 = (1.0 - kExhHp) / (1.0 + kExhHp);
  const exhLp1 = makeBiquad(), exhLp2 = makeBiquad();
  setLP2(exhLp1, 820.0, BUTTER4_Q1, sr);
  setLP2(exhLp2, 820.0, BUTTER4_Q2, sr);
  let exhHpX1 = 0, exhHpY1 = 0;
  const exhPsdBin = new Float64Array(halfN);
  let exhPowSum = 0;
  for (let b = 1; b < halfN; b++) {
    const w = (TWO_PI * b) / FFT_N;
    const cw = Math.cos(w), c2w = 2.0 * cw * cw - 1.0;
    const hpM2 = (2.0 * exhHpG * exhHpG * (1.0 - cw)) / Math.max(1e-18, 1.0 + exhHpA1 * exhHpA1 - 2.0 * exhHpA1 * cw);
    const lpM2 = biquadMag2(exhLp1, cw, c2w) * biquadMag2(exhLp2, cw, c2w);
    const p = hpM2 * lpM2;
    exhPsdBin[b] = p;
    exhPowSum += p;
  }
  const invExhRms = 1.0 / Math.sqrt(Math.max(1e-12, exhPowSum / halfN));
  const exhMaxBin = Math.min(halfN, Math.ceil((5500.0 * FFT_N) / sr));
  const invExhPowSum = 1.0 / Math.max(1e-18, exhPowSum);

  const frameExcGain = new Float64Array(nRows);
  const frameExhGain = new Float64Array(nRows);
  const normCh = makeTractChain(sr);
  const frameCloudInvPerRms = new Float64Array(nRows);
  const normCloudCh = makeCloudChain(sr);
  const cloudInvMin = 0.55 / CLOUD_PER_RMS;
  const cloudInvMax = 1.35 / CLOUD_PER_RMS;

  for (let i = 0; i < nRows; i++) {
    frameCloudInvPerRms[i] = 1.0 / CLOUD_PER_RMS;
    if (fVoiced[i] && fDrive[i] > DM02_DRIVE_MIN + 1) {
      const f0 = fF0[i];
      const f0Safe = Math.max(DM02_F0_MIN, f0);
      const drive = fDrive[i];
      const relaxF = clamp((-37.5 - drive) / 12.5, 0.0, 1.0);
      const creakF = relaxF * clamp((270.0 - f0) / 30.0, 0.0, 1.0) * (1.0 - 0.8 * nasArr[i]);
      const RdBase = computeModalRd(drive, f1Arr[i], nasArr[i], conArr[i]) + RELAX_RD * relaxF;
      updateTractChain(normCh, drive, f0, f1Arr[i], f2Arr[i], f3Arr[i], nasArr[i], conArr[i], plcArr[i], sr);
      const maxK = Math.min(44, Math.floor(11000.0 / f0Safe));
      const cLoK = Math.max(1, Math.floor(4600.0 / f0Safe));
      const cHiK = Math.min(LF_MAX_H, Math.ceil(7200.0 / f0Safe));
      let cloudPerPow = 0;
      let powSum = 0;
      if (creakF > 1e-4) {
        const lfEven = getLfCached(clamp(RdBase - 0.02 * creakF, 0.68, 2.15));
        const lfOdd = getLfCached(clamp(RdBase + 0.02 * creakF, 0.68, 2.15));
        const invCycPow = 1.0 / (1.0 + 0.002516 * creakF * creakF);
        const wEven = 0.5 * (1.0 + 0.004 * creakF) * (1.0 + 0.05 * creakF) * (1.0 + 0.05 * creakF) * invCycPow;
        const wOdd = 0.5 * (1.0 - 0.004 * creakF) * (1.0 - 0.05 * creakF) * (1.0 - 0.05 * creakF) * invCycPow;
        for (let k = 1; k <= maxK; k++) {
          const he = lfEven.harmAmp[k], ho = lfOdd.harmAmp[k];
          const hm2 = wEven * he * he + wOdd * ho * ho;
          powSum += 0.5 * hm2 * evalChainMag2(normCh, f0 * k, sr);
          if (k >= cLoK && k <= cHiK) cloudPerPow += 0.5 * hm2 * evalChainMag2(normCloudCh, f0 * k, sr);
        }
      } else {
        const lf = getLfCached(RdBase);
        for (let k = 1; k <= maxK; k++) {
          const hm = lf.harmAmp[k];
          const hm2 = hm * hm;
          powSum += 0.5 * hm2 * evalChainMag2(normCh, f0 * k, sr);
          if (k >= cLoK && k <= cHiK) cloudPerPow += 0.5 * hm2 * evalChainMag2(normCloudCh, f0 * k, sr);
        }
      }
      // S4: recover half the weak vowel deficit below -35 dB (up to
      // 3 dB) at excitation only. Leave relaxation and noise timing alone.
      const lift = rawCon[i] < 0.25 && rows[i].f0 > 0
        ? clamp((-35 - drive) * 0.5, 0, 3) : 0;
      // Ease loud front vowels where F1 approaches the fundamental.
      const front = clamp((f2Arr[i] - 2300) / 650, 0, 1) * clamp((600 - f1Arr[i]) / 110, 0, 1);
      const trim = 5 * front * clamp((drive + 33) / 8, 0, 1);
      const drvLin = dbToLin(drive + lift - trim);
      frameExcGain[i] = drvLin / Math.sqrt(Math.max(powSum, 1e-18));
      frameCloudInvPerRms[i] = clamp(1.0 / Math.sqrt(Math.max(cloudPerPow, 1e-18)), cloudInvMin, cloudInvMax);
      // Exact analytical F6 breathy exhale Parseval integral: sum_b w_exh[b] * |H_VT(f_b)|^2
      if (relaxF > 1e-4) {
        let exhPow = 0;
        for (let b = 1; b < exhMaxBin; b++) {
          exhPow += exhPsdBin[b] * evalChainMag2(normCh, (b * sr) / FFT_N, sr);
        }
        frameExhGain[i] = drvLin / Math.sqrt(Math.max(exhPow * invExhPowSum, 1e-18));
      }
    }
  }

  // Pass 3: Coherent 48 kHz LF Glottal Source (F1) + Flow-Modulated Aspiration
  //         (F3) + F6 Creak/Exhale -> Shared DF2T Cascade Vocal Tract (F2)
  //         + Breathy 5.26-6.30 kHz Cloud & 9.95-12.35 kHz Angel Air (F4)
  //         + Place-Tracking Release Bursts & Voiced Fricatives (F11)
  //         + 5-Manner Unvoiced Consonant Engine (F10)
  const gauss = () => {
    const u1 = Math.max(1e-9, rng());
    const u2 = rng();
    return Math.sqrt(-2.0 * Math.log(u1)) * Math.cos(TWO_PI * u2);
  };

  // Shared 5-pole oral cascade + breathy 5.26-6.30 kHz supraglottal cloud + 6th-order 9.95-12.35 kHz studio angel air
  const vt = makeTractChain(sr);
  const cloudCh = makeCloudChain(sr);
  const airCh = makeHiAirChain(sr);
  const invCloudNoiRms = 1.0 / CLOUD_NOI_RMS;
  const invCloudPerRms = 1.0 / CLOUD_PER_RMS;
  const invHiAirRms = 1.0 / HI_AIR_CHAIN_RMS;

  // Strouhal glottal-chink aspiration bandpass (1st-order 950 Hz HPF + 1-pole 3200 Hz LPF, unit RMS)
  const kAspHp = Math.tan((Math.PI * 950.0) / sr);
  const aspHpG = 1.0 / (1.0 + kAspHp);
  const aspHpA1 = (1.0 - kAspHp) / (1.0 + kAspHp);
  const aAspLp = 1.0 - Math.exp((-TWO_PI * 3200.0) / sr);
  let aspHpX1 = 0, aspHpY1 = 0, aspLpY1 = 0;
  let aspPowSum = 0;
  for (let b = 1; b < (FFT_N >> 1); b++) {
    const w = (TWO_PI * b) / FFT_N;
    const cw = Math.cos(w);
    const hpM2 = (2.0 * aspHpG * aspHpG * (1.0 - cw)) / Math.max(1e-18, 1.0 + aspHpA1 * aspHpA1 - 2.0 * aspHpA1 * cw);
    const lpM2 = (aAspLp * aAspLp) / Math.max(1e-18, 1.0 + (1.0 - aAspLp) * (1.0 - aAspLp) - 2.0 * (1.0 - aAspLp) * cw);
    aspPowSum += hpM2 * lpM2;
  }
  const invAspRms = 1.0 / Math.sqrt(Math.max(1e-12, aspPowSum / (FFT_N >> 1)));

  // Low-band glottal airflow breath (< 900 Hz, 1-pole unit-RMS LPF, pre-cascade for G10 HIR 0-1k)
  const loAspA = Math.exp((-TWO_PI * 900.0) / sr);
  const loAspG = Math.sqrt(1.0 - loAspA * loAspA);
  let loAspY1 = 0;

  // F11 Place-tracking RMS-normalized oral/nasal release burst + labial secondary lip-parting puff
  const relBp = makeBiquad();
  const relBpHi = makeBiquad();
  const lipRoll = makeBiquad();
  setBandpass(relBp, 2400.0, 750.0, sr);
  setBandpass(relBpHi, 2850.0, 1300.0, sr);
  const invRelHiRms = 1.0 / Math.sqrt((Math.PI * 1300.0) / sr);

  // F11 Strictly-gated 4th-order DF2T bandpass for voiced sibilant fricatives (/z, j/)
  const vFricBp1 = makeBiquad();
  const vFricBp2 = makeBiquad();
  setBandpass(vFricBp1, 5500.0, 1300.0, sr);
  setBandpass(vFricBp2, 5500.0, 1300.0, sr);
  let invVfRms = 1.0 / Math.sqrt((0.5 * Math.PI * 1300.0) / sr);

  // Keep the 12 ms Hann shape and its smooth edges. Cap its center gain
  // at that of a same-length sine window (sqrt(3/4), -1.25 dB vs #171).
  const BURST_WIN = 576;
  const BURST_OFF = (DM02_WIN - BURST_WIN) >> 1;
  const BURST_WINDOW = Float64Array.from({length: BURST_WIN},
    (_, i) => 0.5 - 0.5 * Math.cos(TWO_PI * i / BURST_WIN));
  const BURST_OLA_COMP = Math.sqrt(DM02_WIN / BURST_WIN);
  let lastBurst = -2;
  let alveolarScale = 1, stopHigh = K_HIGH;
  const highRe = new Float64Array(FFT_N), highIm = new Float64Array(FFT_N);
  // S7 listening trial: ease from dry to attenuated across 2–3.2 kHz.
  // These are amplitudes of the same complex bin, so weights sum to one.
  const stopHighWeight = Float64Array.from({length: halfN}, (_, k) => {
    const u = clamp((k * sr / FFT_N - 2000) / 1200, 0, 1);
    return u * u * (3 - 2 * u);
  });

  const fftRe = new Float64Array(FFT_N);
  const fftIm = new Float64Array(FFT_N);
  const binLin = new Float64Array(halfN);

  // Living elastic mucosal glottal clock + F6 cycle-wrap state
  let phi1 = rng() * TWO_PI;
  let jitTgt = 0, jitCur = 0;
  let shimTgt = 0, shimCur = 0;
  let cycleIdx = 0;
  let cycGain = 1.0;
  let cycDtScale = 1.0;
  let curLf = getLfCached(0.92);
  let airSlow = 0;
  // S10 trial: ~5 ms correlation at 48 kHz. Normalize the innovation
  // to keep unit variance before clamping the upper-band envelope.
  const airMemory = 0.996;
  const airStep = Math.sqrt(1 - airMemory * airMemory);

  // Slew-smoothed physiological vocal-tract parameters (click-proof on chaos bytes!)
  let tractInit = false;
  let sF0 = 285.0, sDrv = -30.0, sF1 = 600.0, sF2 = 2000.0, sF3 = 3200.0;
  let sNas = 0.0, sCon = 0.0, sPlc = 0.5;
  const aSl = 0.16; // ~2.1 ms physiological slew @ K_UPD = 16 samples

  const invHop = 1.0 / hop;
  const invTwoPi = 1.0 / TWO_PI;

  // S7: limit rapid F2 rises between open frames (e.g. を→よ), leaving
  // normal vowel attacks free to follow drive. 350 Hz/hop is empirical.
  const openFrame = i => fVoiced[i] && conArr[i] < 0.15 && nasArr[i] < 0.15;
  // smoothSpanF2 spreads one step over three hops. Protect its two
  // shoulders too, without ever linking across a closure or a pause.
  const glide = j => j > 0 && j < nRows && openFrame(j - 1) && openFrame(j)
    && f2Arr[j] - f2Arr[j - 1] > 350;
  const cloudDb = new Float64Array(nRows + 1);
  const airDb = new Float64Array(nRows + 1);
  for (let i = 0; i < nRows; i++) {
    if (!fVoiced[i]) continue;
    const target = cloud => computeAirGainDb(fDrive[i], f1Arr[i], f2Arr[i], nasArr[i], conArr[i], cloud);
    const linked = i > 0 && openFrame(i - 1) && openFrame(i)
      && (glide(i - 1) || glide(i) || glide(i + 1));
    cloudDb[i] = Math.min(target(true), linked ? cloudDb[i - 1] + 4 : Infinity);
    airDb[i] = Math.min(target(false), linked ? airDb[i - 1] + 4 : Infinity);
  }

  for (let i = 0; i < nRows; i++) {
    const baseIdx = i * hop;
    const v0 = fVoiced[i] === 1;
    const v1 = i + 1 < nRows && fVoiced[i + 1] === 1;
    const isOnset = !v0 && v1;
    const isRelease = v0 && !v1;
    // Ease frication out as voicing rises. Retain 4 ms of overlap for
    // affricates, /t/, long stop closures and quiet stop releases.
    const join = v1 && fUnvoiced[i] && (conArr[i] < 0.70 ||
      (rawPlc[i] < 0.55 && rawDrive[i + 1] > -35 && !longRelease[i - unvRunIdx[i]]));
    const onsetLen = fUnvoiced[i] ? (join ? 96 : 192) : hop;
    const onsetStartS = isOnset ? hop - onsetLen : 0;

    if (v0 || v1) {
      const f0A = v0 ? fF0[i] : fF0[i + 1];
      const f0B = v1 ? fF0[i + 1] : f0A;
      const drvA = v0 ? fDrive[i] : fDrive[i + 1];
      const drvB = v1 ? fDrive[i + 1] : drvA;
      const f1A = v0 ? f1Arr[i] : f1Arr[i + 1];
      const f1B = v1 ? f1Arr[i + 1] : f1A;
      const f2A = v0 ? f2Arr[i] : f2Arr[i + 1];
      const f2B = v1 ? f2Arr[i + 1] : f2A;
      const f3A = v0 ? f3Arr[i] : f3Arr[i + 1];
      const f3B = v1 ? f3Arr[i + 1] : f3A;
      const nasA = v0 ? nasArr[i] : nasArr[i + 1];
      const nasB = v1 ? nasArr[i + 1] : nasA;
      const conA = v0 ? conArr[i] : conArr[i + 1];
      const conB = v1 ? conArr[i + 1] : conA;
      const plcA = v0 ? plcArr[i] : plcArr[i + 1];
      const plcB = v1 ? plcArr[i + 1] : plcA;
      const edgeA = v0 ? edgeAmt[i] : 1.0;
      const edgeB = v1 ? edgeAmt[i + 1] : 1.0;
      const egA = v0 ? frameExcGain[i] : 0.0;
      const egB = v1 ? frameExcGain[i + 1] : 0.0;
      const exgA = v0 ? frameExhGain[i] : 0.0;
      const exgB = v1 ? frameExhGain[i + 1] : 0.0;
      const invCpA = v0 ? frameCloudInvPerRms[i] : invCloudPerRms;
      const invCpB = v1 ? frameCloudInvPerRms[i + 1] : invCpA;

      const airDbA = cloudDb[i], airDbB = cloudDb[i + 1];
      const hiAirDbA = airDb[i], hiAirDbB = airDb[i + 1];
      const cloudLinA = v0 ? dbToLin(airDbA + 1.15) : 0.0;
      const cloudLinB = v1 ? dbToLin(airDbB + 1.15) : 0.0;
      // S5 noise trim: upper air -4 dB relative to S4 (-0.95).
      const airLinA = v0 ? dbToLin(hiAirDbA - 4.95) * invHiAirRms : 0.0;
      const airLinB = v1 ? dbToLin(hiAirDbB - 4.95) * invHiAirRms : 0.0;

      // F11 Place-tracking RMS-normalized release burst configuration
      const rBurst = v0 ? releaseBurst[i] : 0.0;
      const rPlace = v0 ? releasePlace[i] : 0.5;
      const rIsAlvNas = v0 ? releaseIsAlvNas[i] === 1 : false;
      let invRelRms = 1.0;
      let relGainDb = -17.5;
      let relLabialHi = false;
      if (rBurst > 0.05) {
        let relFc = 2200.0;
        let relBw = 900.0;
        if (rIsAlvNas) {
          relFc = 1950.0;
          relBw = 750.0;
          relGainDb = -20.5;
        } else if (rPlace < 0.25) {
          relFc = 1100.0;
          relBw = 750.0;
          relGainDb = -16.5;
          relLabialHi = true;
          // S8: both lip bursts contribute to the 5 ms spike in おぼえてる.
          // Roll off their sum above the upper edge of the low resonance.
          lipRoll.z1 = lipRoll.z2 = 0;
          setLP2(lipRoll, relFc + relBw / 2, Math.SQRT1_2, sr);
        } else if (rPlace < 0.58) {
          relFc = clamp(f2A * 0.92, 1600.0, 2750.0);
          relBw = 900.0;
          relGainDb = -17.5;
        } else {
          relFc = mix(3000.0, 3550.0, clamp((rPlace - 0.58) / 0.20, 0.0, 1.0));
          relBw = 1100.0;
          // DM02 place 11: trim the tap in ところ and the /d/ in だけ
          // separately. Keep the pre-release turbulence and /z, j/ intact.
          const tap = rawCon[i - 1] === 8 / 15 && rPlace === 11 / 15;
          const stop = rawCon[i - 1] === 9 / 15 && rPlace === 11 / 15;
          relGainDb = tap ? -23.5 : stop ? -21.5 : -18.5;
        }
        setBandpass(relBp, relFc, relBw, sr);
        invRelRms = 1.0 / Math.sqrt((Math.PI * relBw) / sr);
      }

      if (!tractInit) {
        sF0 = f0A; sDrv = drvA; sF1 = f1A; sF2 = f2A; sF3 = f3A;
        sNas = nasA; sCon = conA; sPlc = plcA;
        updateTractChain(vt, sDrv, sF0, sF1, sF2, sF3, sNas, sCon, sPlc, sr);
        const RdInit = computeModalRd(sDrv, sF1, sNas, sCon);
        const relInit = clamp((-37.5 - sDrv) / 12.5, 0.0, 1.0);
        curLf = getLfCached(RdInit + RELAX_RD * relInit);
        cycGain = 1.0;
        cycDtScale = 1.0;
        tractInit = true;
      }

      for (let s = 0; s < hop; s++) {
        const uFrame = s * invHop;
        let uEnv;
        if (isOnset) {
          if (s < onsetStartS) uEnv = 0.0;
          else {
            const r = 0.5 - 0.5 * Math.cos((Math.PI * (s - onsetStartS)) / onsetLen);
            uEnv = fUnvoiced[i] === 1 ? r : r * Math.sqrt(r);
          }
        } else if (isRelease) {
          // Constant-dB-rate exponential damping + 1.5 ms cos toe to 0 (eliminates ShmE cliff!)
          const toe = uFrame > 0.85 ? 0.5 + 0.5 * Math.cos((Math.PI * (uFrame - 0.85)) / 0.15) : 1.0;
          uEnv = Math.exp(-2.1 * uFrame) * toe;
        } else {
          uEnv = uFrame;
        }

        const f0Inst = f0A + (f0B - f0A) * uFrame;
        const drvInst = drvA + (drvB - drvA) * uFrame;
        const f1Inst = f1A + (f1B - f1A) * uFrame;
        const f2Inst = f2A + (f2B - f2A) * uFrame;
        const f3Inst = f3A + (f3B - f3A) * uFrame;
        const nasInst = nasA + (nasB - nasA) * uFrame;
        const conInst = conA + (conB - conA) * uFrame;
        const plcInst = plcA + (plcB - plcA) * uFrame;
        const edgeInst = edgeA + (edgeB - edgeA) * uFrame;
        const invCloudPer = invCpA + (invCpB - invCpA) * uFrame;

        // Strictly gated voiced sibilant fricative (/z, j/) OR coronal alveolar stop (/d/) pre-release turbulence
        // (0.000 on all vowels, nasals, /g, b, r, v/!)
        const vFricAmt =
          clamp((conInst - 0.35) / 0.25, 0.0, 1.0) *
          clamp((plcInst - 0.76) / 0.08, 0.0, 1.0) *
          clamp((0.20 - nasInst) / 0.20, 0.0, 1.0);
        const vAlvAmt =
          clamp((conInst - 0.54) / 0.08, 0.0, 1.0) *
          clamp((plcInst - 0.58) / 0.12, 0.0, 1.0) *
          clamp((0.80 - plcInst) / 0.08, 0.0, 1.0) *
          clamp((0.20 - nasInst) / 0.20, 0.0, 1.0);

        // Slew-smoothed vocal-tract & voiced-fricative coefficient update every K_UPD = 16 samples (0.333 ms)
        if ((s & 15) === 0) {
          sF0 += (f0Inst - sF0) * aSl;
          sDrv += (drvInst - sDrv) * aSl;
          sF1 += (f1Inst - sF1) * aSl;
          sF2 += (f2Inst - sF2) * aSl;
          sF3 += (f3Inst - sF3) * aSl;
          sNas += (nasInst - sNas) * aSl;
          sCon += (conInst - sCon) * aSl;
          sPlc += (plcInst - sPlc) * aSl;
          updateTractChain(vt, sDrv, sF0, sF1, sF2, sF3, sNas, sCon, sPlc, sr);
          if (vFricAmt > 0.005 || vAlvAmt > 0.005) {
            const isAlvOnly = vFricAmt <= 0.005;
            const isZ = clamp((sPlc - 0.88) / 0.05, 0.0, 1.0);
            const vfFc = isAlvOnly ? 2950.0 : mix(4150.0, 5200.0, isZ);
            const vfBw = isAlvOnly ? 1100.0 : mix(1000.0, 850.0, isZ);
            setBandpass(vFricBp1, vfFc, vfBw, sr);
            setBandpass(vFricBp2, vfFc, vfBw, sr);
            invVfRms = 1.0 / Math.sqrt((0.5 * Math.PI * vfBw) / sr);
          }
        }

        const softInst = clamp((-25.5 - drvInst) / 12.0, 0.0, 1.5);
        const jawInst = clamp((f1Inst - 710.0) / 240.0, 0.0, 1.2);

        // Living elastic mucosal jitter & shimmer smoothing
        jitCur += (jitTgt - jitCur) * 0.055;
        shimCur += (shimTgt - shimCur) * 0.055;

        const dPhi = (TWO_PI * f0Inst) / sr;
        const dTau = dPhi * cycDtScale * (1.0 + jitCur) * invTwoPi;
        const tau = phi1 * invTwoPi;

        // 2x midpoint sub-sample anti-aliased Fant LF derivative E(tau) & exact flow Ug(tau)
        let tM = tau - 0.25 * dTau; if (tM < 0.0) tM += 1.0;
        let tP = tau + 0.25 * dTau; if (tP >= 1.0) tP -= 1.0;
        const eLF = 0.5 * (evalLfE(tM, curLf) + evalLfE(tP, curLf));
        const ug = evalLfUg(tau, curLf);

        // Smooth excitation envelope
        const eg = isOnset ? egB * uEnv : isRelease ? egA * uEnv : egA + (egB - egA) * uFrame;

        // F6: Strictly gated below -37.5 dB (0.00% overlap with > -37 dB loud 'めが'!)
        const relax = clamp((-37.5 - drvInst) / 12.5, 0.0, 1.0);
        // S8: cap exhale power at a trial 3%. On quiet tails Core picked
        // two periods even with alternating creak off. Keep the pulse clock.
        const exhMix = Math.min(0.03, 0.68 * Math.pow(relax, 1.45));
        const perScale = Math.sqrt(Math.max(0.20, 1.0 - exhMix));

        // Periodic glottal derivative excitation
        const ePer = eLF * (1.0 + shimCur) * cycGain * perScale * eg;

        // F3: Vowel-independent flow-modulated glottal-chink aspiration (U_g^2 AM) through shared cascade H_VT(z)
        const flowMod = (LF_AM_BASE + (1.0 - LF_AM_BASE) * ug * ug) / curLf.amRms;
        const wAsp = gauss() * flowMod;
        const aspHpY = aspHpG * (wAsp - aspHpX1) + aspHpA1 * aspHpY1;
        aspHpX1 = wAsp;
        aspHpY1 = aspHpY;
        aspLpY1 += aAspLp * (aspHpY - aspLpY1);
        const aspRatio = (0.226 + 0.012 * jawInst + 0.145 * softInst + 0.015 * conInst) * clamp(1.0 - 0.78 * nasInst, 0.16, 1.0) * clamp(1.0 - 1.35 * relax, 0.0, 1.0);
        // S11 trial: slightly less noise through the resonant tract.
        // Increasing it here also increased the pharyngeal comb.
        const nAsp = 0.85 * aspLpY1 * invAspRms * aspRatio * perScale * eg;

        // Low-band glottal airflow breath (< 900 Hz, pre-cascade -> G10 HIR 0-1k in [25.5, 30.0] dB)
        loAspY1 = loAspG * (gauss() * (0.45 + 0.95 * ug)) + loAspA * loAspY1;
        const loRatio = (0.086 + 0.020 * softInst) * (1.0 - 0.45 * nasInst) * (1.0 - 0.80 * relax);
        const nLo = loAspY1 * loRatio * perScale * eg;

        // F6: Phrase-final 380-820 Hz breathy F1/F2 exhale (4th-order LPF -> steep HF darkening!)
        let nExh = 0.0;
        if (exhMix > 1e-4) {
          const exg = isOnset ? exgB * uEnv : isRelease ? exgA * uEnv : exgA + (exgB - exgA) * uFrame;
          const wExh = gauss() * (0.50 + 0.50 * ug) / curLf.exhAmRms;
          const ehpY = exhHpG * (wExh - exhHpX1) + exhHpA1 * exhHpY1;
          exhHpX1 = wExh;
          exhHpY1 = ehpY;
          const elpY = stepBiquad(exhLp2, stepBiquad(exhLp1, ehpY));
          const r2 = relax * relax;
          nExh = elpY * invExhRms * Math.sqrt(exhMix) * (0.94 + 0.06 * r2 * r2) * exg;
        }

        // Couple the voiced body gently to pitch, leaving release and air independent.
        const vtOut = stepTractChain(vt, ePer + nAsp + nLo + nExh) * (1 + 0.001 * (f0Inst - 290));

        // F4: Breathy supraglottal 5.26-6.30 kHz cloud + 6th-order 8.95-10.85 kHz anterior organic angel air
        airSlow = airMemory * airSlow + airStep * gauss();
        const slowMod = clamp(1.0 + 0.45 * airSlow, 0.55, 1.55);
        const cloudGain = isOnset ? cloudLinB * uEnv : isRelease ? cloudLinA * uEnv : cloudLinA + (cloudLinB - cloudLinA) * uFrame;
        const cloudMod = (0.86 + 0.20 * ug) * 1.10;
        // Keep periodic excitation fixed as the cloud noise rises from 0.48.
        const cloudExc =
          (-0.52 * eLF * (1.0 + shimCur) * perScale * invCloudPer +
            0.54 * gauss() * cloudMod * slowMod * invCloudNoiRms) *
          cloudGain;
        const cloudOut = stepAirChain(cloudCh, cloudExc);

        const airMod = slowMod * (0.48 + 0.96 * ug) * 1.11;
        const airGain = isOnset ? airLinB * uEnv : isRelease ? airLinA * uEnv : airLinA + (airLinB - airLinA) * uFrame;
        const airOut = stepAirChain(airCh, gauss() * airMod * airGain);

        // F11 RMS-normalized place-tracking release burst (g/d/b/r/n -> V)
        let relOut = 0.0;
        if (rBurst > 0.05) {
          const bEnv = uFrame < 0.70 ? Math.sin((Math.PI * uFrame) / 0.70) : 0.0;
          const relScale = 0.5 * rBurst * dbToLin(drvInst + relGainDb);
          relOut = stepBiquad(relBp, gauss()) * invRelRms * bEnv * relScale;
          if (relLabialHi) {
            const bEnvHi = uFrame < 0.60 ? Math.sin((Math.PI * uFrame) / 0.60) : 0.0;
            relOut += stepBiquad(relBpHi, gauss()) * invRelHiRms * bEnvHi * relScale * 0.596; // -4.5 dB crisp lip-parting puff
            relOut = stepBiquad(lipRoll, relOut);
          }
        }

        // F11 Voiced sibilant fricative (/z, j/) & coronal stop (/d/) flow-modulated turbulence
        let vFricOut = 0.0;
        if (vFricAmt > 0.005) {
          const vfIn = gauss() * (0.60 + 0.80 * ug) * 0.88;
          vFricOut = stepBiquad(vFricBp2, stepBiquad(vFricBp1, vfIn)) * invVfRms * vFricAmt * dbToLin(drvInst - 15.5);
        } else if (vAlvAmt > 0.005) {
          const vfIn = gauss() * (0.65 + 0.70 * ug) * 0.88;
          vFricOut = stepBiquad(vFricBp2, stepBiquad(vFricBp1, vfIn)) * invVfRms * vAlvAmt * dbToLin(drvInst - 19.5);
        }

        out[baseIdx + s] += vtOut + cloudOut + airOut + relOut + vFricOut;

        // Advance living mucosal clock & latch LF/F6 parameters STRICTLY at cycle wrap (phi >= TWO_PI -> C^0 exact!)
        phi1 += dPhi * cycDtScale * (1.0 + jitCur);
        if (phi1 >= TWO_PI) {
          phi1 -= TWO_PI;
          cycleIdx++;
          const alt = (cycleIdx & 1) === 0 ? 1.0 : -1.0;
          const creakGate = relax * clamp((270.0 - f0Inst) / 30.0, 0.0, 1.0) * (1.0 - 0.8 * nasInst);
          const cycRmsNorm = 1.0 / Math.sqrt(1.0 + 0.002516 * creakGate * creakGate);
          cycGain = (1.0 + alt * 0.05 * creakGate) * cycRmsNorm;
          cycDtScale = 1.0 / (1.0 + alt * 0.004 * creakGate);
          const RdModal = computeModalRd(drvInst, f1Inst, nasInst, conInst);
          const RdCyc = clamp(RdModal + RELAX_RD * relax + (-alt) * 0.02 * creakGate, 0.68, 2.15);
          curLf = getLfCached(RdCyc);

          const jitScale = (1.0 + 0.25 * jawInst + 0.20 * softInst) * (1.0 - 0.30 * nasInst) * (1.0 + 0.85 * edgeInst);
          const shimScale = (1.0 + 0.25 * jawInst + 0.20 * softInst) * (1.0 - 0.30 * nasInst) * (1.0 - 0.25 * edgeInst);
          jitTgt = clamp(0.25 * jitTgt + 0.893 * 0.0038 * jitScale * gauss(), -0.026, 0.026);
          shimTgt = clamp(0.62 * shimTgt + 0.785 * 0.028 * shimScale * gauss(), -0.10, 0.10);
        }
      }
    } else {
      // Natural zero-input exponential ring-down of vocal-tract & air filters (never hard-zero states mid-ring!)
      jitTgt *= 0.5;
      shimTgt *= 0.5;
      cycGain = 1.0;
      cycDtScale = 1.0;
      tractInit = false;
      for (let s = 0; s < hop; s++) {
        out[baseIdx + s] +=
          stepTractChain(vt, 0.0) +
          stepAirChain(cloudCh, 0.0) +
          stepAirChain(airCh, 0.0) +
          stepBiquad(vFricBp2, stepBiquad(vFricBp1, 0.0)) * 0.0;
      }
    }

    // 3C) F10 5-Manner Unvoiced Consonants STFT OLA (fUnvoiced === 1, 0.0 ms frame-aligned)
    if (fUnvoiced[i] === 1) {
      fftRe.fill(0);
      fftIm.fill(0);
      const conI = conArr[i];
      const plcI = plcArr[i];
      const runIdx = unvRunIdx[i];
      const atSpanStart = runIdx === 0;
      const isPlo = conI >= 0.90 && plcI < 0.78;
      const isPloBurst = isPlo && atSpanStart;
      const isPloVot = isPlo && !atSpanStart;
      const isAffBurst = conI >= 0.70 && conI < 0.90 && atSpanStart;
      const useBurstWin = isPloBurst;
      // Use the same alveolar boundary as the drive ceiling above.
      const alveolar = isPlo && plcI >= 0.58;
      if (isPloBurst) {
        // Latch place at release so overlapping windows cannot disagree.
        // Use raw place: /k/ before /o/ can otherwise look bilabial.
        if (alveolar) stopHigh = longRelease[i] ? TT_HIGH : T_HIGH;
        else stopHigh = rawPlc[i] < 0.25 ? P_HIGH : K_HIGH;
        alveolarScale = 1;
      }
      if (alveolar && atSpanStart) {
        // Match the whole release to a soft following vowel, including
        // the first hop. A later fade alone misses the early VOT peak.
        // Bound lookahead to 100 ms and never look across a pause.
        let j = i + 1;
        while (j < nRows && j - i < 10 && fUnvoiced[j] &&
               conArr[j] >= 0.90 && plcArr[j] >= 0.58 && plcArr[j] < 0.78) j++;
        const nextDrive = j < nRows && rows[j].f0 > 0 ? rawDrive[j] : -35;
        alveolarScale = dbToLin(clamp(nextDrive + 35, -8, 0));
      }
      let stopMix = 0.55;
      if (alveolar && isPloVot) {
        // Retain some stop energy through the /tt/ aspiration (trial mix).
        stopMix = stopHigh === TT_HIGH ? 0.36 : T_STOP_MIX[Math.min(runIdx - 1, T_STOP_MIX.length - 1)];
      }

      let maxBin = 3;
      let powSum = 0;
      for (let bin = 3; bin < halfN; bin++) {
        const freq = (bin * sr) / FFT_N;
        if (freq > 15800) break;
        maxBin = bin;
        let psdDb;
        if (isPloVot) {
          // Interpolate in dB, not linear power.
          const dPlo = evalDemonBodyUnvoicedPsdDb(freq, fDrive[i], f2Arr[i], plcI, 1.0, f3Arr[i], false);
          const dAsp = evalDemonBodyUnvoicedPsdDb(freq, fDrive[i], f2Arr[i], plcI, 0.35, f3Arr[i], false);
          psdDb = stopMix * dPlo + (1 - stopMix) * dAsp;
        } else {
          psdDb = evalDemonBodyUnvoicedPsdDb(freq, fDrive[i], f2Arr[i], plcI, conI, f3Arr[i], isAffBurst);
        }
        const lin = dbToLin(psdDb);
        binLin[bin] = lin;
        powSum += lin * lin;
      }
      const scale =
        PARSEVAL_OLA_SCALE *
        (useBurstWin ? BURST_OLA_COMP : 1.0) *
        dbToLin(fDrive[i] - (join ? 8 : fVoiced[i - 1] ? 10 : 0)) /
        Math.sqrt(Math.max(powSum, 1e-18));

      for (let bin = 3; bin <= maxBin; bin++) {
        // Apply after power normalization so lower bands keep their level.
        const mag = binLin[bin] * scale;
        if (mag < 1e-12) continue;
        const theta = rng() * TWO_PI;
        const vr = mag * Math.cos(theta);
        const vi = mag * Math.sin(theta);
        fftRe[bin] = vr;
        fftIm[bin] = vi;
        fftRe[FFT_N - bin] = vr;
        fftIm[FFT_N - bin] = -vi;
      }
      // br also spans the shoulders of a pause before a fricative.
      // Consume the same noise phases, but leave this gap to the room floor.
      if (conI < 0.25) continue;
      if (isPlo) {
        // Split the same realization. No extra random phases, no global
        // EQ. Adjacent overlapping frames use identical gain at each dst.
        highRe.fill(0);
        highIm.fill(0);
        for (let k = 3; k <= maxBin; k++) {
          const w = stopHighWeight[k];
          if (w === 0) continue;
          highRe[k] = highRe[FFT_N - k] = fftRe[k] * w;
          highIm[k] = fftIm[k] * w;
          highIm[FFT_N - k] = -highIm[k];
          fftRe[k] -= highRe[k];
          fftIm[k] -= highIm[k];
          fftRe[FFT_N - k] = fftRe[k];
          fftIm[FFT_N - k] = -fftIm[k];
        }
        fftInPlace(highRe, highIm, true);
      }
      fftInPlace(fftRe, fftIm, true);
      if (isPlo) {
        for (let s = 0; s < DM02_WIN; s++) {
          const age = runIdx * hop + s - (DM02_WIN >> 1);
          fftRe[s] += highRe[s] * alveolarScale * stopHigh[clamp(age, 0, stopHigh.length - 1)];
        }
      }


      const startOut = baseIdx - (DM02_WIN >> 1);
      if (useBurstWin) {
        lastBurst = i;
        for (let s = 0; s < BURST_WIN; s++) {
          const dst = startOut + BURST_OFF + s;
          if (dst >= 0 && dst < totalSamples) out[dst] += fftRe[BURST_OFF + s] * BURST_WINDOW[s];
        }
      } else {
        // Taper the outer half-window next to voicing. Interior OLA pairs stay intact.
        const isAntSib = conI >= 0.50 && plcI >= 0.82;
        const trimSibLeft = isAntSib && i > 0 && fVoiced[i - 1] === 1;
        const trimSibRight = join || (v1 && isAntSib);
        for (let s = 0; s < DM02_WIN; s++) {
          let w = UNVOICED_WINDOW[s];
          // Fade the first half with zero slope when there is no full
          // preceding window. Keep the sine pairs inside the fricative.
          if (s < hop && (lastBurst === i - 1 || !fUnvoiced[i - 1])) w *= w;
          if (trimSibLeft && s < hop) {
            const uL = (hop - s) / 144.0;
            w *= uL >= 1.0 ? 0.0 : 0.5 + 0.5 * Math.cos(Math.PI * uL);
          }
          if (trimSibRight && s >= hop) {
            const uR = (s - hop) / 144.0;
            w *= uR >= 1.0 ? 0.0 : 0.5 + 0.5 * Math.cos(Math.PI * uR);
          }
          const dst = startOut + s;
          if (dst >= 0 && dst < totalSamples) out[dst] += fftRe[s] * w;
        }
      }
    }
  }

  // Pass 4 (F7): Full-Buffer Continuous 2-Component Velvet Room Floor &
  //              Airtight Voiceless Stop Occlusion + 20 Hz DC Blocker -> C^1 Soft Clipper
  softenTransients(out, sr);
  smoothTreble(out, sr);
  const floorGauss = () => {
    const u1 = Math.max(1e-9, floorRng());
    const u2 = floorRng();
    return Math.sqrt(-2.0 * Math.log(u1)) * Math.cos(TWO_PI * u2);
  };
  const roomLow = makeBiquad();
  setLP2(roomLow, 140.0, Math.SQRT1_2, sr);
  const roomLowInvGain = 1.0 / Math.sqrt((140.0 * Math.PI) / (Math.SQRT2 * sr));
  roomLow.b0 *= roomLowInvGain;
  roomLow.b1 *= roomLowInvGain;
  roomLow.b2 *= roomLowInvGain;

  const roomAirA = Math.exp((-TWO_PI * 2600.0) / sr);
  const roomAirG = Math.sqrt(1.0 - roomAirA * roomAirA);
  let roomAirY1 = 0;

  // Keep a low-frequency floor under short closures without lifting hiss.
  const gLowShort = dbToLin(-72);
  const gLowPause = dbToLin(-81.0), gLowClose = dbToLin(-85.5);
  const gAirPause = dbToLin(-88.0), gAirClose = dbToLin(-112.0), gAirVoiced = dbToLin(-104.0);
  const occSlew = 1.0 / Math.max(1, Math.round(0.004 * sr)); // 4 ms smooth crossfade
  const edgeFadeN = Math.max(1, Math.round(0.002 * sr));     // 2 ms startup fade-in
  let occLin = 0, lowTarget = gLowClose;
  let voiLin = 0;

  const dcR = Math.exp((-TWO_PI * 20.0) / sr);
  // Fade the room floor over the resolver's 80 ms tail. Keep the hiss
  // at its voiced level as the last vowel dies away.
  const tailN = 8 * hop;
  let dcX1 = 0;
  let dcY1 = 0;

  for (let i = 0; i < totalSamples; i++) {
    const rowIdx = Math.min(nRows - 1, Math.floor(i / hop));
    const occTgt = !fVoiced[rowIdx] && !fUnvoiced[rowIdx] && isStopClosure[rowIdx] ? 1.0 : 0.0;
    if (occLin < occTgt) occLin = Math.min(1.0, occLin + occSlew);
    else if (occLin > occTgt) occLin = Math.max(0.0, occLin - occSlew);
    const occ = 0.5 - 0.5 * Math.cos(Math.PI * occLin);

    const voiTgt = fVoiced[rowIdx] === 1 ? 1.0 : 0.0;
    if (voiLin < voiTgt) voiLin = Math.min(1.0, voiLin + occSlew);
    else if (voiLin > voiTgt) voiLin = Math.max(0.0, voiLin - occSlew);
    const voiDuck = 0.5 - 0.5 * Math.cos(Math.PI * voiLin);

    const wLow = stepBiquad(roomLow, floorGauss());
    roomAirY1 = roomAirG * floorGauss() + roomAirA * roomAirY1;
    if (occTgt) lowTarget = shortClosure[rowIdx] ? gLowShort : gLowClose;
    const gLow = gLowPause + (lowTarget - gLowPause) * occ;
    const gAirBase = gAirPause + (gAirClose - gAirPause) * occ;
    const gAir = gAirBase + (gAirVoiced - gAirBase) * voiDuck;
    const edge = i < edgeFadeN ? 0.5 - 0.5 * Math.cos((Math.PI * i) / edgeFadeN) : 1.0;

    // Mandatory F7 stage order: room floor -> 20 Hz DC blocker -> C^1 soft clipper (ceiling 0.95 < 0.96!)
    const tail = i < totalSamples - tailN ? 1 : 0.5 - 0.5 * Math.cos(Math.PI * (totalSamples - 1 - i) / tailN);
    const x = out[i] + edge * tail * (wLow * gLow + roomAirY1 * (tail < 1 ? gAirVoiced : gAir));
    const y = x - dcX1 + dcR * dcY1;
    dcX1 = x;
    dcY1 = y;
    out[i] = softClipC1(y);
  }
  return out;
}


return {DM02_SR,DM02_HOP,buildDm02FromGestures,decodeDm02,parseDm02Bytes};
})();
const marks=[];
let scoreEvents;
/**
 * neon/dm01/demon_dm02_resolver.mjs — Ultra-Thin Zero-EQ Japanese -> DM02 Resolver (M3)
 * Pure symbolic phonology + causal multi-AP Tokyo prosody. Zero weights/audio/deps.
 */


const KANA_MAP = Object.freeze({
  あ:["a"],い:["i"],う:["u"],え:["e"],お:["o"],か:["k","a"],き:["k","i"],く:["k","u"],け:["k","e"],こ:["k","o"],
  さ:["s","a"],し:["sh","i"],す:["s","u"],せ:["s","e"],そ:["s","o"],た:["t","a"],ち:["ch","i"],つ:["ts","u"],て:["t","e"],と:["t","o"],
  な:["n","a"],に:["n","i"],ぬ:["n","u"],ね:["n","e"],の:["n","o"],は:["h","a"],ひ:["h","i"],ふ:["h","u"],へ:["h","e"],ほ:["h","o"],
  ま:["m","a"],み:["m","i"],む:["m","u"],め:["m","e"],も:["m","o"],や:["y","a"],ゆ:["y","u"],よ:["y","o"],
  ら:["r","a"],り:["r","i"],る:["r","u"],れ:["r","e"],ろ:["r","o"],わ:["w","a"],を:["o"],ん:["N"],
  が:["g","a"],ぎ:["g","i"],ぐ:["g","u"],げ:["g","e"],ご:["g","o"],ざ:["z","a"],じ:["j","i"],ず:["z","u"],ぜ:["z","e"],ぞ:["z","o"],
  だ:["d","a"],ぢ:["j","i"],づ:["z","u"],で:["d","e"],ど:["d","o"],ば:["b","a"],び:["b","i"],ぶ:["b","u"],べ:["b","e"],ぼ:["b","o"],
  ぱ:["p","a"],ぴ:["p","i"],ぷ:["p","u"],ぺ:["p","e"],ぽ:["p","o"],
  きゃ:["k","y","a"],きゅ:["k","y","u"],きょ:["k","y","o"],しゃ:["sh","a"],しゅ:["sh","u"],しょ:["sh","o"],
  ちゃ:["ch","a"],ちゅ:["ch","u"],ちょ:["ch","o"],にゃ:["n","y","a"],にゅ:["n","y","u"],にょ:["n","y","o"],
  ひゃ:["h","y","a"],ひゅ:["h","y","u"],ひょ:["h","y","o"],みゃ:["m","y","a"],みゅ:["m","y","u"],みょ:["m","y","o"],
  りゃ:["r","y","a"],りゅ:["r","y","u"],りょ:["r","y","o"],ぎゃ:["g","y","a"],ぎゅ:["g","y","u"],ぎょ:["g","y","o"],
  じゃ:["j","a"],じゅ:["j","u"],じょ:["j","o"],びゃ:["b","y","a"],びゅ:["b","y","u"],びょ:["b","y","o"],
  ぴゃ:["p","y","a"],ぴゅ:["p","y","u"],ぴょ:["p","y","o"],
  ふぁ:["f","a"],ふぃ:["f","i"],ふぇ:["f","e"],ふぉ:["f","o"],てぃ:["t","i"],でぃ:["d","i"],とぅ:["t","u"],どぅ:["d","u"],
  しぇ:["sh","e"],じぇ:["j","e"],ちぇ:["ch","e"],つぁ:["ts","a"],つぃ:["ts","i"],つぇ:["ts","e"],つぉ:["ts","o"],
  ゔぁ:["v","a"],ゔぃ:["v","i"],ゔ:["v","u"],ゔぇ:["v","e"],ゔぉ:["v","o"],うぃ:["w","i"],うぇ:["w","e"],うぉ:["w","o"],
});

const KANJI_RULES = (
  "今日:きょう|明日:あした|昨日:きのう|一緒:いっしょ|天気:てんき|元気:げんき|綺麗:きれい|" +
  "静か:しずか|温か:あたたか|暖か:あたたか|夜空:よぞら|夕方:ゆうがた|湖:みずうみ|木の葉:きのは|" +
  "分身局:ぶんしんきょく|寿司:すし|刺身:さしみ|餡パン:あんぱん|蜜柑:みかん|本当:ほんとう|" +
  "時間:じかん|言葉:ことば|音楽:おんがく|世界:せかい|先生:せんせい|学校:がっこう|電車:でんしゃ|" +
  "電話:でんわ|部屋:へや|散歩:さんぽ|お茶:おちゃ|空:そら|海:うみ|山:やま|川:かわ|雨:あめ|雪:ゆき|" +
  "花:はな|星:ほし|月:つき|風:かぜ|水:みず|木:き|葉:は|目:め|耳:みみ|口:くち|手:て|足:あし|" +
  "声:こえ|音:おと|心:こころ|人:ひと|子:こ|私:わたし|僕:ぼく|君:きみ|皆:みんな|今:いま|朝:あさ|" +
  "昼:ひる|夜:よる|春:はる|夏:なつ|秋:あき|冬:ふゆ|本:ほん|歌:うた|話:はなし|喋:しゃべ|遊:あそ|" +
  "眠:ねむ|読:よ|食べ:たべ|食:た|飲み:のみ|飲:の|見:み|聞:き|行:い|来:く|帰:かえ|言:い|思:おも|" +
  "知:し|出:で|入:はい|待:ま|持:も|買:か|書:か|作:つく|走:はし|歩:ある|笑:わら|光:ひか|降:ふ|" +
  "吹:ふ|揺:ゆ|晴:は|良:い|好:す|大:おお|小:ちい|新:あたら|高:たか|長:なが|早:はや|速:はや|" +
  "多:おお|少:すく|白:しろ|黒:くろ|赤:あか|青:あお|楽:たの|嬉:うれ|優:やさ|可愛:かわい|日:ひ"
).split("|").map((p) => p.split(":")).sort((a, b) => b[0].length - a[0].length);

const VOWELS = new Set(["a", "i", "u", "e", "o", "N"]);
const UNVOICED_STOPS = new Set(["k", "t", "p", "ch", "ts"]);
const FRICATIVES = new Set(["s", "sh", "f", "h"]);
const VOICELESS = new Set(["k", "t", "p", "ch", "ts", "s", "sh", "f", "h"]);
const LABIALS = new Set(["p", "b", "m"]);
const CORONALS = new Set(["t", "d", "n", "r", "ts", "ch", "j", "z", "s", "sh"]);
const CASE_PARTICLES = new Set(["が", "を", "に", "で", "と", "も", "の"]);
const NON_PARTICLE_NEXT = new Set(["ん", "ー", "っ", "が", "を", "に", "へ", "の"]);
const CONS_MS = Object.freeze({
  k:55,t:50,p:35,ch:65,ts:65,s:135,sh:130,f:85,h:80,
  r:20,m:45,n:40,N:80,g:35,d:30,b:30,z:45,j:50,v:40,y:25,w:25,
});
const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);

function normalizeJa(text) {
  let s = String(text ?? "").trim();
  if (!s) return "";
  for (const [k, v] of KANJI_RULES) if (s.includes(k)) s = s.replaceAll(k, v);
  // The station already treats U+2026 as a sentence pause. Keep all morae.
  return s.replace(/[\u30a1-\u30f6]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0x60))
    .replaceAll("…", "。")
    // splitClauses keeps the first pause. Give a trailing question its pitch.
    .replace(/[。.]+(?=[?？])/g, "");
}

function kanaToMoras(text) {
  const s = normalizeJa(text);
  if (!s) return [];
  const moras = [];
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "、" || ch === "，" || ch === "," || /\s/.test(ch)) moras.push({ type: "pause", kind: "comma" });
    else if (ch === "。" || ch === "." || ch === "！" || ch === "!" || ch === "？" || ch === "?")
      moras.push({ type: "pause", kind: "sent", question: ch === "？" || ch === "?" });
    else if (ch === "ー") { if (moras.at(-1)?.type === "mora") moras.at(-1).long = (moras.at(-1).long || 0) + 1; }
    else if (ch === "'" || ch === "’") { if (moras.at(-1)?.type === "mora") moras.at(-1).acc = true; }
    else if (ch === "っ") moras.push({ type: "sokuon" });
    else if (ch === "・") moras.push({ type: "bound" });
    else {
      const pair = s.slice(i, i + 2);
      if (KANA_MAP[pair]) { moras.push({ type: "mora", k: pair, syms: [...KANA_MAP[pair]] }); i++; }
      else if (KANA_MAP[ch]) moras.push({ type: "mora", k: ch, syms: [...KANA_MAP[ch]] });
      else throw Error("unsupported kana");
    }
  }
  return moras;
}

function splitClauses(moras) {
  const clauses = [];
  let cur = { items: [], isComma: false, isQuestion: false, pauseAfter: null };
  for (const m of moras) {
    if (m.type === "pause") {
      if (cur.items.some((x) => x.type === "mora")) {
        Object.assign(cur, { isQuestion: Boolean(m.question), isComma: m.kind === "comma", pauseAfter: m.kind });
        clauses.push(cur);
        cur = { items: [], isComma: false, isQuestion: false, pauseAfter: null };
      }
    } else cur.items.push(m);
  }
  if (cur.items.some((x) => x.type === "mora")) clauses.push(cur);
  return clauses;
}

function buildClauseAps(items) {
  const aps = [[]];
  let pendGem = 0, lastMora = null;
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    if (it.type === "bound") { if (aps.at(-1).length) aps.push([]); continue; }
    if (it.type === "sokuon") { pendGem++; if (lastMora) lastMora.preGem = true; continue; }
    const nextK = items.slice(i + 1).find((x) => x.type === "mora")?.k ?? "";
    const curAp = aps.at(-1);
    const m = { k: it.k, syms: [...it.syms], long: it.long || 0, acc: Boolean(it.acc), gem: pendGem };
    pendGem = 0;
    const isOhayo = m.k === "は" && lastMora?.k === "お" && nextK === "よ";
    const isTopic = (m.k === "は" || m.k === "へ") && !m.gem && !isOhayo && curAp.length >= 1 && !NON_PARTICLE_NEXT.has(nextK);
    if (isTopic) m.syms = m.k === "は" ? ["w", "a"] : ["e"];
    curAp.push(m);
    lastMora = m;
    const rem = items.slice(i + 1).filter((x) => x.type === "mora").length;
    const isCase = CASE_PARTICLES.has(m.k) && curAp.length >= 1 && nextK !== "ん" && nextK !== "ー" && !(m.k === "で" && nextK === "す");
    if ((isTopic || isCase) && rem >= 2) aps.push([]);
  }
  const cleanAps = aps.filter((ap) => ap.length);
  for (const ap of cleanAps) {
    for (let j = 0; j + 1 < ap.length; j++) {
      const a = ap[j], b = ap[j + 1], v = a.syms.at(-1);
      const isTeIi = (a.k === "て" || a.k === "で") && ap[j + 2]?.k === "い";
      const sameV = b.syms.length === 1 && b.k !== "い" && b.syms[0] === v;
      if (!a.long && !b.long && !b.acc && !b.gem && ((v === "o" && b.k === "う") || (v === "e" && b.k === "い" && !isTeIi) || sameV)) {
        a.long = 1; ap.splice(j + 1, 1);
      }
    }
  }
  const flatMoras = cleanAps.flat();
  let prevDev = false;
  for (let i = 0; i < flatMoras.length; i++) {
    const m = flatMoras[i], nxt = flatMoras[i + 1], nx = nxt ? nxt.syms[0] : "";
    if (m.syms[0] === "N") {
      m.syms = [LABIALS.has(nx) ? "m" : CORONALS.has(nx) ? "n" : "N"];
      prevDev = false; continue;
    }
    const lastV = m.syms.at(-1);
    const isPoliteEnd = !nxt && m.k === "す" && (flatMoras[i - 1]?.k === "で" || flatMoras[i - 1]?.k === "ま");
    const canPair = Boolean(nxt) && VOICELESS.has(nx) && !(flatMoras.length <= 2 && i === flatMoras.length - 1);
    const dev = m.syms.length === 2 && VOICELESS.has(m.syms[0]) && (lastV === "i" || lastV === "u") && !m.long && !m.acc && !prevDev && (canPair || isPoliteEnd);
    m.devoiced = dev; prevDev = dev;
  }
  return cleanAps;
}

function buildApPitchNodes(ap, apPeak, totM, isLastAp, cl) {
  const M = ap.length, pNode = new Array(M + 1), accIdx = ap.findIndex((m) => m.acc);
  if (accIdx === 0) {
    pNode[0] = apPeak + 6; pNode[1] = apPeak - 8;
    for (let j = 2; j <= M; j++) pNode[j] = Math.max(232, apPeak - 58 - (j - 2) * 8);
  } else if (accIdx > 0) {
    pNode[0] = apPeak - 46;
    for (let j = 1; j <= accIdx + 1; j++) pNode[j] = pNode[0] + ((apPeak + 6 - pNode[0]) * j) / (accIdx + 1);
    for (let j = accIdx + 2; j <= M; j++) pNode[j] = Math.max(232, apPeak - 36 - (j - accIdx - 2) * 9);
  } else if (M === 1) {
    pNode[0] = apPeak - 6; pNode[1] = Math.max(236, apPeak - 24);
  } else if (M === 2 && totM <= 2) {
    pNode[0] = 322; pNode[1] = 302; pNode[2] = 262;
  } else {
    const nuc = Math.min(M - 1, M <= 3 ? 1 : 2);
    pNode[0] = apPeak - 18; pNode[1] = apPeak + 3;
    for (let j = 2; j <= M; j++) pNode[j] = j <= nuc ? apPeak - 3 * (j - 1) : Math.max(232, apPeak - 20 - (j - nuc - 1) * 8);
  }
  if (isLastAp) {
    if (cl.isQuestion) { pNode[M - 1] = Math.min(pNode[M - 1], 282); pNode[M] = Math.min(362, pNode[M - 1] + 54); }
    else if (cl.isComma) pNode[M] = clamp(pNode[M - 1] - 10, 248, 276);
    else if (totM > 2) pNode[M] = Math.max(232, Math.min(pNode[M], pNode[M - 1] - 16));
  }
  return pNode;
}

function resolveDemonDm02(text, options = {}) {
  const speed = options.speed ?? 1.0, flat = Boolean(options.flat);
  const clauses = splitClauses(kanaToMoras(text));
  if (!clauses.length) throw new Error("resolveDemonDm02: empty text");
  const scaleMs = (ms) => Math.max(10, Math.round(ms / speed / 10) * 10);
  const events = [];

  for (let ci = 0; ci < clauses.length; ci++) {
    const cl = clauses[ci], aps = buildClauseAps(cl.items);
    const totM = aps.reduce((a, ap) => a + ap.length, 0);
    const prevSent = ci > 0 && clauses[ci - 1].pauseAfter === "sent";
    const clTop = ci === 0 ? 354 : prevSent ? 348 - ((ci * 7) % 16) : 300 - ((ci * 11) % 24);
    let cm = 0;
    for (let ai = 0; ai < aps.length; ai++) {
      const ap = aps[ai], M = ap.length, apPeak = Math.max(240, clTop - ai * 26);
      const pNode = buildApPitchNodes(ap, apPeak, totM, ai === aps.length - 1, cl);
      for (let j = 0; j < M; j++) {
        const m = ap[j], isClLast = ai === aps.length - 1 && j === M - 1, isApLast = j === M - 1;
        const uCl = totM > 1 ? cm / (totM - 1) : 0;
        const baseDrv = -26.2 - ai * 1.5 - 8.2 * Math.pow(uCl, 1.12) + 2.8 * Math.sin(Math.PI * Math.pow(uCl, 0.72));
        // S8 trial: sustain declarative endings at -36 dB instead of
        // dropping to -41.5 or below. Leave questions and short calls alone.
        const vDrv = totM <= 2 ? (cl.isComma ? (cm === 0 ? -27.8 : -30.0) : (cm === 0 ? -26.2 : -29.0))
          : isClLast ? (cl.isQuestion ? clamp(baseDrv, -33.5, -28.5) : cl.isComma ? Math.min(baseDrv - 2.5, -36.5) : -36.0)
          : (cm === totM - 2 && !cl.isQuestion && !cl.isComma ? baseDrv - 2.6 : baseDrv);
        const p0 = pNode[j], p1 = pNode[j + 1], syms = m.syms;
        const firstUnv = !VOWELS.has(syms[0]) && VOICELESS.has(syms[0]);
        const begin = events.length;
        // Each additional written っ keeps its 50 ms hold.
        // The final っ keeps the original geminate rendering.
        const extraGem = Math.max(0, m.gem - 1);
        for (let g = 0; g < extraGem; g++) events.push({ ms: scaleMs(50), sym: "sil" });
        for (let s = 0; s < syms.length; s++) {
          const sym = syms[s], isV = VOWELS.has(sym);
          if (s === 0 && UNVOICED_STOPS.has(sym) && (m.gem || cm > 0)) events.push({ ms: scaleMs(m.gem ? 110 : 20), sym: "sil" });
          if (isV && m.devoiced) {
            // S9 keeps all 50 ms weakly voiced before っ. Between
            // voiceless consonants keep just the last 30 ms (S10 trial).
            // Final す in です/ます stays fully devoiced, even at a comma.
            // Ease the drop into the next stop after an affricate.
            const loss = syms[0] === "ch" || syms[0] === "ts" ? 12.5 : 11;
            const cue = m.preGem ? { f0: p0, f0End: p1, driveDb: vDrv - 12 }
              : isClLast ? { voiced: false, driveDb: -58 }
              : { f0: p0, f0End: p1, driveDb: vDrv - loss, devoicedLeadMs: scaleMs(20) };
            events.push({ ms: scaleMs(50), sym, ...cue });
            continue;
          }
          const isGemFric = m.gem && s === 0 && FRICATIVES.has(sym);
          const durMs = isV ? (sym === "N" ? (m.long ? 130 : 80) : m.long ? 150 : m.preGem ? 55 : isClLast ? 115 : isApLast ? 95 : 85)
            : isGemFric ? (sym === "s" || sym === "sh" ? 205 : 140) : (CONS_MS[sym] ?? 40);
          // Preserve extra written holds. Reuse the normal 150−85 ms extension.
          const extraMs = s === syms.length-1 ? Math.max(0, m.long-1) * (150-85) : 0;
          const ev = { ms: scaleMs(durMs + extraMs), sym };
          if (isGemFric && (sym === "s" || sym === "sh")) ev.fricativeHoldMs = scaleMs(80);
          if (!flat) {
            if (isV || !VOICELESS.has(sym)) {
              const split = syms.length > 1 && !firstUnv ? (s === 0 ? [p0, p0 + (p1 - p0) * 0.25] : [p0 + (p1 - p0) * 0.25, p1]) : [p0, p1];
              ev.f0 = split[0]; ev.f0End = split[1]; ev.driveDb = vDrv;
            } else ev.driveDb = -44.2;
          }
          events.push(ev);
        }
        marks.push({begin,end:events.length,k:m.k,gem:Boolean(m.gem),gemCount:m.gem,long:m.long});
        cm++;
      }
    }
    // Keep 50 ms per final っ, skipping silent ・ boundaries.
    for (let j=cl.items.length-1; j>=0 && cl.items[j].type!=="mora"; j--) {
      if (cl.items[j].type!=="sokuon") continue;
      marks.push({begin:events.length,end:events.length+1,k:"っ",gem:false,long:0});
      events.push({ms:scaleMs(50),sym:"sil"});
    }
    if (ci + 1 < clauses.length && cl.pauseAfter) {
      if (cl.pauseAfter === "comma") {
        const next = clauses[ci + 1].items.find(x => x.type !== "bound");
        const inhale = FRICATIVES.has(next?.syms?.[0]);
        events.push(
          { ms: scaleMs(60), sym: "sil", breathMs: inhale ? scaleMs(20) : 0 },
          { ms: scaleMs(70), sym: "br", driveDb: inhale ? -36 : -42.5 },
          { ms: scaleMs(60), sym: "sil", breathMs: inhale ? scaleMs(40) : 0 }
        );
      } else events.push({ ms: scaleMs(90), sym: "sil" }, { ms: scaleMs(70), sym: "br", driveDb: -42.5 }, { ms: scaleMs(100), sym: "sil" });
    }
  }
  scoreEvents=events;
  return buildDm02FromGestures(events, { leadMs: options.leadMs ?? 60, tailMs: options.tailMs ?? 80 });
}

function synthesizeDemonDm02(text, options = {}) {
  const dm02 = resolveDemonDm02(text, options);
  const pcm = decodeDm02(dm02, { seed: options.seed ?? 20260419 });
  return { dm02, pcm, sr: DM02_SR, hop: DM02_HOP };
}

// Read the exact gesture clock. Never infer mora positions from rendered loudness.
const {pcm,dm02}=synthesizeDemonDm02(process.argv[1]);
const ticks=[6]; // default leadMs=60
for (const e of scoreEvents) ticks.push(ticks.at(-1)+Math.max(1,Math.round((e.ms??80)/10)));
if ((ticks.at(-1)+8)*DM02_HOP!==pcm.length) throw Error("DM02 clock mismatch");
const starts=[];
for (const m of marks) {
  let start=ticks[m.begin], end=ticks[m.end];
  // A geminate shares the closure/frication with the next mora.
  if(m.gem){
    const extra = Math.max(0, m.gemCount - 1);
    // Extra closures have distinct onsets; project the last geminate just
    // as before, so a single っ preserves the old waveform and clock.
    for (let g=0; g<extra; g++) starts.push(ticks[m.begin+g]);
    const gemBegin=m.begin+extra;
    start=ticks[gemBegin];
    starts.push(start);
    // Without a consonant, っ and the long vowel share one gesture.
    // Split all slots together: two independent midpoints would collide.
    if (gemBegin + 1 === m.end && m.long) {
      const slots = m.long + 2;
      for (let k=1; k<slots; k++) starts.push(start+Math.floor((end-start)*k/slots));
      continue;
    }
    const first=ticks[gemBegin+1];
    start=scoreEvents[gemBegin].sym==="sil" ? first : Math.floor((start+first)/2);
  }
  starts.push(start);
  // No acoustic boundaries inside a sustained vowel. Project each written
  // slot onto equal fractions of the vowel, keeping the original midpoint for one.
  const vowel=ticks[m.end-1];
  for(let k=1;k<=m.long;k++) starts.push(vowel+Math.floor((end-vowel)*k/(m.long+1)));
}
if(starts.some((t,i)=>i && t<=starts[i-1])) throw Error("invalid mora clock");
if(process.argv[2]==="trace"){
  console.log(JSON.stringify({source:"poidowl/TTS-LABO@8519dac",stationPatch:"S14",seed:20260419,hopMs:10,
    starts,marks,ticks,events:scoreEvents,wire:parseDm02Bytes(dm02).rows,
    limits:"Before decoder smoothing. Unattributed tuning constants have unknown provenance."}));
}else{
  const head=Buffer.alloc(8+4*starts.length);
  head.writeUInt32LE(starts.length);
  starts.forEach((t,i)=>head.writeUInt32LE(t,4+i*4));
  head.writeUInt32LE(2,4+4*starts.length);
  process.stdout.write(head);
  process.stdout.write(Buffer.from(pcm.buffer,pcm.byteOffset,pcm.byteLength));
}
