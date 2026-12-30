// Genesis FS01 (24 atoms, 36 residual bands). Sparkless v2 from
// poidowl/TTS-LABO 3b165e8, with the station's phrase-local noise sequence.
function sparklessV2() {
const clamp = (x,lo,hi) => Math.min(hi,Math.max(lo,x));
var FS01_SR = 48e3;
var FS01_HOP = 480;
var FS01_WIN = 2 * FS01_HOP;
var FS01_ATOMS = 24;
var FS01_RES_BANDS = 36;
var FS01_HEADER_BYTES = 16;
var FS01_ROW_BYTES = 132;
var TWO_PI = 2 * Math.PI;
var FS01_HANN = new Float64Array(FS01_WIN);
var FS01_SQRT_HANN = new Float64Array(FS01_WIN);
var FS01_T = new Float64Array(FS01_WIN);
for (let n = 0; n < FS01_WIN; n++) {
  const w = 0.5 - 0.5 * Math.cos(TWO_PI * n / FS01_WIN);
  FS01_HANN[n] = w;
  FS01_SQRT_HANN[n] = Math.sqrt(w);
  FS01_T[n] = (n - FS01_HOP) / FS01_SR;
}
var FS01_RES_EDGES = new Float64Array(FS01_RES_BANDS + 1);
for (let i = 0; i <= FS01_RES_BANDS; i++) {
  FS01_RES_EDGES[i] = 400 * Math.pow(30, i / 36) - 200;
}
var FS01_RES_BIN_RANGES = [];
for (let b = 0; b < FS01_RES_BANDS; b++) {
  const lo = FS01_RES_EDGES[b];
  const hi = FS01_RES_EDGES[b + 1];
  const bins = [];
  for (let k = 0; k <= FS01_HOP; k++) {
    const hz = k * FS01_SR / FS01_WIN;
    if (hz >= lo && hz < hi) bins.push(k);
  }
  FS01_RES_BIN_RANGES.push(Int32Array.from(bins));
}
function unpackFs01Level2(q) {
  return q > 0 ? Math.pow(10, (q - 210) / 40) : 0;
}
function parseFs01Bytes(buf) {
  const u8 = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  if (u8.byteLength < FS01_HEADER_BYTES) {
    throw new Error("Truncated FS01 header");
  }
  const view = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  if (u8[0] !== 70 || u8[1] !== 83 || u8[2] !== 48 || u8[3] !== 49) {
    throw new Error("Invalid FS01 magic");
  }
  const sr = view.getUint32(4, true);
  const sampleCount = view.getUint32(8, true);
  const rowCount = view.getUint32(12, true);
  if (sr !== FS01_SR || sampleCount === 0 || rowCount !== Math.ceil(sampleCount / FS01_HOP)) {
    throw new Error("Invalid FS01 header");
  }
  if (u8.byteLength !== FS01_HEADER_BYTES + rowCount * FS01_ROW_BYTES) {
    throw new Error("Invalid FS01 payload size");
  }
  const rows = new Array(rowCount);
  for (let i = 0; i < rowCount; i++) {
    const off = FS01_HEADER_BYTES + i * FS01_ROW_BYTES;
    const atoms = new Array(FS01_ATOMS);
    for (let k = 0; k < FS01_ATOMS; k++) {
      const freqQ = view.getUint16(off + k * 4, true);
      const magQ = u8[off + k * 4 + 2];
      const phQ = u8[off + k * 4 + 3];
      atoms[k] = {
        freqQ,
        magQ,
        phQ,
        freqHz: freqQ * 0.25,
        mag: unpackFs01Level2(magQ),
        phaseRad: phQ * TWO_PI / 256
      };
    }
    const resCodes = new Uint8Array(FS01_RES_BANDS);
    const resLevels = new Float64Array(FS01_RES_BANDS);
    for (let b = 0; b < FS01_RES_BANDS; b++) {
      const q = u8[off + 96 + b];
      resCodes[b] = q;
      resLevels[b] = unpackFs01Level2(q);
    }
    rows[i] = { atoms, resCodes, resLevels };
  }
  return { sr, sampleCount, rowCount, rows };
}

var M153 = 15;
var M643 = 64;
var TW_C = new Float64Array(M153 * M643);
var TW_S = new Float64Array(M153 * M643);
for (let r = 0; r < M153; r++) {
  for (let c = 0; c < M643; c++) {
    const a = TWO_PI * r * c / FS01_WIN;
    TW_C[r * M643 + c] = Math.cos(a);
    TW_S[r * M643 + c] = Math.sin(a);
  }
}
var W15_C = new Float64Array(M153 * M153);
var W15_S = new Float64Array(M153 * M153);
for (let p = 0; p < M153; p++) {
  for (let q = 0; q < M153; q++) {
    const a = TWO_PI * p * q / M153;
    W15_C[p * M153 + q] = Math.cos(a);
    W15_S[p * M153 + q] = Math.sin(a);
  }
}
function fft64Inv(re, im) {
  const N = 64;
  for (let i = 1, j = 0; i < N; i++) {
    let bit = N >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      let t = re[i];
      re[i] = re[j];
      re[j] = t;
      t = im[i];
      im[i] = im[j];
      im[j] = t;
    }
  }
  for (let len = 2; len <= N; len <<= 1) {
    const half = len >> 1;
    const ang = TWO_PI / len;
    const wRe = Math.cos(ang);
    const wIm = Math.sin(ang);
    for (let i = 0; i < N; i += len) {
      let uRe = 1;
      let uIm = 0;
      for (let j = 0; j < half; j++) {
        const a = i + j;
        const b = a + half;
        const tRe = re[b] * uRe - im[b] * uIm;
        const tIm = re[b] * uIm + im[b] * uRe;
        re[b] = re[a] - tRe;
        im[b] = im[a] - tIm;
        re[a] += tRe;
        im[a] += tIm;
        const nr = uRe * wRe - uIm * wIm;
        uIm = uRe * wIm + uIm * wRe;
        uRe = nr;
      }
    }
  }
  for (let i = 0; i < N; i++) {
    re[i] /= N;
    im[i] /= N;
  }
}
function ifft960(inRe, inIm, outRe, outIm) {
  const midRe = new Float64Array(FS01_WIN);
  const midIm = new Float64Array(FS01_WIN);
  const bufRe = new Float64Array(M643);
  const bufIm = new Float64Array(M643);
  for (let n0 = 0; n0 < M153; n0++) {
    for (let n1 = 0; n1 < M643; n1++) {
      const idx = n1 * M153 + n0;
      bufRe[n1] = inRe[idx];
      bufIm[n1] = inIm[idx];
    }
    fft64Inv(bufRe, bufIm);
    const base2 = n0 * M643;
    for (let k1 = 0; k1 < M643; k1++) {
      const wr = TW_C[base2 + k1];
      const wi = TW_S[base2 + k1];
      midRe[base2 + k1] = bufRe[k1] * wr - bufIm[k1] * wi;
      midIm[base2 + k1] = bufRe[k1] * wi + bufIm[k1] * wr;
    }
  }
  const scale = 1 / M153;
  for (let k1 = 0; k1 < M643; k1++) {
    for (let k0 = 0; k0 < M153; k0++) {
      let sr = 0;
      let si = 0;
      const wBase = k0 * M153;
      for (let n0 = 0; n0 < M153; n0++) {
        const mr = midRe[n0 * M643 + k1];
        const mi = midIm[n0 * M643 + k1];
        sr += mr * W15_C[wBase + n0] - mi * W15_S[wBase + n0];
        si += mr * W15_S[wBase + n0] + mi * W15_C[wBase + n0];
      }
      const k = k0 * M643 + k1;
      outRe[k] = sr * scale;
      outIm[k] = si * scale;
    }
  }
}
function makeXoshiro(seed = 108) {
  let s0 = seed >>> 0 ^ 2654435769;
  let s1 = Math.imul(s0 ^ 2246822507, 3266489909) >>> 0;
  let s2 = Math.imul(s1 ^ 668265263, 374761393) >>> 0;
  let s3 = Math.imul(s2 ^ 2654435769, 2246822507) >>> 0;
  return () => {
    const t = s1 << 9 >>> 0;
    let r = Math.imul(s1, 5) >>> 0;
    r = (r << 7 | r >>> 25) >>> 0;
    r = Math.imul(r, 9) >>> 0;
    s2 ^= s0;
    s3 ^= s1;
    s1 ^= s2;
    s0 ^= s3;
    s2 ^= t;
    s3 = (s3 << 11 | s3 >>> 21) >>> 0;
    return (r >>> 0) / 4294967296;
  };
}
const PLOSIVE_ATTACK_ENV = new Float64Array(FS01_WIN);
{
  let origE = 0;
  let shapedE = 0;
  for (let n = 0; n < FS01_WIN; n++) {
    let e = 1.0;
    if (n < 360) {
      const u = n / 360;
      e = 0.26 + 0.74 * (0.5 - 0.5 * Math.cos(Math.PI * u));
    }
    PLOSIVE_ATTACK_ENV[n] = e;
    const w2 = FS01_HANN[n]; // FS01_SQRT_HANN[n]^2
    origE += w2;
    shapedE += w2 * e * e;
  }
  const norm = Math.sqrt(origE / Math.max(1e-12, shapedE));
  for (let n = 0; n < FS01_WIN; n++) PLOSIVE_ATTACK_ENV[n] *= norm;
}

/**
 * Estimate fundamental atom (H1) in 70..650 Hz using harmonic-series confirmation,
 * subharmonic (H2-misdetection) rejection, and strictly causal temporal continuity.
 */
function detectFundamentalH1(atoms, prevH1Hz) {
  let bestAtom = null;
  let bestScore = -1;

  for (let k = 0; k < FS01_ATOMS; k++) {
    const c = atoms[k];
    if (c.magQ === 0 || c.freqQ === 0) continue;
    const f = c.freqHz;
    if (f < 70 || f > 650) continue;

    // Harmonic-series support (2f..5f) & subharmonic check (f/2 -> rejects H2 when H1 exists!)
    let harmSupport = 0;
    let hasSubharmonic = false;
    for (let j = 0; j < FS01_ATOMS; j++) {
      if (j === k) continue;
      const o = atoms[j];
      if (o.magQ === 0 || o.freqQ === 0) continue;
      const ratio = o.freqHz / f;
      if (ratio >= 0.46 && ratio <= 0.54 && o.mag > c.mag * 0.22) {
        hasSubharmonic = true;
      } else if (ratio >= 1.92 && ratio <= 2.08) {
        harmSupport += 0.55 * o.mag;
      } else if (ratio >= 2.90 && ratio <= 3.10) {
        harmSupport += 0.35 * o.mag;
      } else if (ratio >= 3.88 && ratio <= 4.12) {
        harmSupport += 0.22 * o.mag;
      } else if (ratio >= 4.86 && ratio <= 5.14) {
        harmSupport += 0.15 * o.mag;
      }
    }

    let score = c.mag + harmSupport;
    if (hasSubharmonic) score *= 0.35;
    if (prevH1Hz > 0) {
      const octDiff = Math.abs(Math.log2(f / prevH1Hz));
      if (octDiff < 0.28) score *= 1.18;
      else if (octDiff > 0.85 && octDiff < 1.15) score *= 0.72; // resist sudden octave jumps
    }

    if (score > bestScore) {
      bestScore = score;
      bestAtom = c;
    }
  }
  return bestAtom;
}

// Optional FS01 interpolation for coherent, ordered harmonics only.
// Position u is measured in hops from the left centre. All original centres
// are rendered by the stock oscillator. No extra phase state across gaps.
function fs01Slope(a,b) {
  return a * b > 0 ? 2 * a * b / (a+b) : 0;
}

function linkAtoms(rows, i) {
  if (i < 0 || i + 1 >= rows.length) return null;
  const x = rows[i].atoms, y = rows[i+1].atoms;
  // Stay on a local pitch trajectory. Never bridge potential octave switches.
  const p = x[0], q = y[0];
  if (Math.min(p.freqHz,q.freqHz)<70 || Math.max(p.freqHz,q.freqHz)>850 ||
      Math.max(p.freqHz,q.freqHz)>Math.SQRT2*Math.min(p.freqHz,q.freqHz)) return null;
  const pairs = new Array(FS01_ATOMS);
  const pitch = TWO_PI * FS01_HOP / FS01_SR;
  for (let k = 0; k < FS01_ATOMS; ++k) {
    const a = x[k], b = y[k], h = k+1;
    // Frequencies are quantized independently to 1/4 Hz. The worst error
    // between round(h*f) and h*round(f) is (h+1)/2 code steps.
    if (a.magQ && b.magQ && a.freqQ && b.freqQ &&
        Math.max(a.freqHz,b.freqHz) <= 12000 &&
        Math.abs(a.freqQ - h*p.freqQ) <= (h+1)*0.5 &&
        Math.abs(b.freqQ - h*q.freqQ) <= (h+1)*0.5) {
      // Remove the trapezoidal phase advance used by encode132. Only
      // interpolate the remaining rotation on its short arc.
      const diff = b.phaseRad-a.phaseRad-0.5*pitch*(a.freqHz+b.freqHz);
      const dp = Math.atan2(Math.sin(diff),Math.cos(diff));
      if (Math.abs(dp)<Math.PI/2) {
        pairs[k] = {a, da:b.mag-a.mag, dp, start:pitch*a.freqHz,
          bend:0.5*pitch*(b.freqHz-a.freqHz)};
      }
    }
    if (k === 0 && !pairs[0]) return null;
  }
  return pairs;
}

function addLinks(y, offset, before, links, after) {
  const H = FS01_HOP;
  for (let k=0; k<FS01_ATOMS; ++k) {
    const e = links[k];
    if (!e) continue;
    const left = before && before[k], right = after && after[k];
    const {a, da, dp, start, bend} = e;
    // Shape-preserving cubic Hermite slopes on a uniform 10 ms grid.
    // At a broken link they become zero, as in the fallback Hann envelope.
    const am = left ? fs01Slope(left.da,da) : 0;
    const ap = right ? fs01Slope(da,right.da) : 0;
    const pm = left ? fs01Slope(left.dp,dp) : 0;
    const pp = right ? fs01Slope(dp,right.dp) : 0;
    const A1 = am, A2 = 3*da - 2*am - ap, A3 = am + ap - 2*da;
    const P1 = start + pm, P2 = bend + 3*dp - 2*pm - pp, P3 = pm + pp - 2*dp;

    // A cubic phase has a constant third forward difference. Re-anchor
    // at short intervals to keep the oscillator close to direct evaluation.
    const d1=P1/H, d2=P2/(H*H), d3=P3/(H*H*H);
    const c3=Math.cos(6*d3), s3=Math.sin(6*d3);
    for (let j=1; j<H; j+=48) {
      const phi = a.phaseRad + j*(d1+j*(d2+j*d3));
      const first = d1+(2*j+1)*d2+(3*j*(j+1)+1)*d3;
      const second = 2*d2+6*(j+1)*d3;
      let c=Math.cos(phi), s=Math.sin(phi);
      let c1=Math.cos(first), s1=Math.sin(first);
      let c2=Math.cos(second), s2=Math.sin(second);
      const end=Math.min(j+48,H);
      for (let n=j; n<end; ++n) {
        const u=n/H;
        y[offset+n]+=(a.mag+u*(A1+u*(A2+u*A3)))*c;
        const nc=c*c1-s*s1, nc1=c1*c2-s1*s2, nc2=c2*c3-s2*s3;
        s=s*c1+c*s1; c=nc;
        s1=s1*c2+c1*s2; c1=nc1;
        s2=s2*c3+c2*s3; c2=nc2;
      }
    }
  }
}

function decodeFs01Sparkless(buf, options = {}) {
  const {
    residualScale = 0.85,
    glottalDepth = 0.58,
    seed = 108,
    atomsOnly = false,
    fricativeGuard = true,
    plosiveGuard = true,
    fricativeFrames,
    restartAfterRest = true,
    connectHarmonics = false,
    interiorBreathSwingDb = null,
  } = options;

  const { sampleCount, rowCount, rows } = parseFs01Bytes(buf);
  const y = new Float64Array(rowCount * FS01_HOP + FS01_HOP);
  const norm = new Float64Array(rowCount * FS01_HOP + FS01_HOP);
  let rng = makeXoshiro(seed), inPhrase = false;
  const specRe = new Float64Array(FS01_WIN);
  const specIm = new Float64Array(FS01_WIN);
  const resRe = new Float64Array(FS01_WIN);
  const resIm = new Float64Array(FS01_WIN);
  const toneBuf = new Float64Array(FS01_WIN);

  // Optional separate control. The default leaves residual synthesis intact.
  if (interiorBreathSwingDb !== null &&
      (!Number.isFinite(interiorBreathSwingDb) || interiorBreathSwingDb < 0)) {
    throw new RangeError("interiorBreathSwingDb must be null or a nonnegative number");
  }
  const cap = interiorBreathSwingDb === null ? 1 : 1 - 10 ** (-interiorBreathSwingDb / 20);
  const inspectLinks = connectHarmonics || cap < 1;
  let past = null, links = null, future = inspectLinks ? linkAtoms(rows,0) : null;
  let prevH1Hz = 0;
  let prevDepth = 0;
  let prevResRms = 0;

  for (let i = 0; i < rowCount; i++) {
    const row = rows[i];
    if (inspectLinks) {
      past = links;
      links = future;
      future = linkAtoms(rows,i+1);
      if (connectHarmonics && links) addLinks(y,(i+1)*FS01_HOP,past,links,future);
    }
    if (restartAfterRest) {
      if (row.atoms.every((a) => !a.magQ || !a.freqQ) && row.resLevels.every((v) => !v)) {
        inPhrase = false;
      } else if (!inPhrase) {
        rng = makeXoshiro(seed);
        for (const bins of FS01_RES_BIN_RANGES)
          for (let j = 0; j < 4 * bins.length; j++) rng();
        inPhrase = true;
      }
    }
    toneBuf.fill(0);
    let totalAtomPow = 0;

    for (let k = 0; k < FS01_ATOMS; k++) {
      const a = row.atoms[k];
      if (a.magQ === 0 || a.freqQ === 0) continue;
      totalAtomPow += 0.5 * a.mag * a.mag;
      const skipL = connectHarmonics && past && past[k];
      const skipR = connectHarmonics && links && links[k];
      const amp = a.mag;
      const omega = TWO_PI * a.freqHz;
      const step = omega / FS01_SR;
      const cStep = Math.cos(step);
      const sStep = Math.sin(step);
      const phi0 = omega * FS01_T[0] + a.phaseRad;
      let c = Math.cos(phi0);
      let s = Math.sin(phi0);
      for (let n = 0; n < FS01_WIN; n++) {
        if (n === FS01_HOP || !(n < FS01_HOP ? skipL : skipR)) toneBuf[n] += amp * c;
        if (skipR && n === FS01_HOP) break;
        const nc = c * cStep - s * sStep;
        s = s * cStep + c * sStep;
        c = nc;
      }
    }

    const h1Atom = detectFundamentalH1(row.atoms, prevH1Hz);
    const voicedPow = h1Atom ? 0.5 * h1Atom.mag * h1Atom.mag : 0;
    const voicedRatio = totalAtomPow > 1e-12 ? voicedPow / totalAtomPow : 0;
    const isVoicedRow = Boolean(h1Atom && h1Atom.mag > 0.006 && voicedRatio > 0.06);
    if (isVoicedRow) prevH1Hz = h1Atom.freqHz;
    else prevH1Hz = 0;

    let hasRes = false;
    let curResPow = 0;
    let hiResPow = 0;
    if (!atomsOnly && residualScale > 0) {
      specRe.fill(0);
      specIm.fill(0);
      for (let b = 0; b < FS01_RES_BANDS; b++) {
        const bins = FS01_RES_BIN_RANGES[b];
        const lvl = row.resLevels[b] * residualScale;
        curResPow += lvl * lvl;
        if (b >= 21) hiResPow += lvl * lvl; // same edge as band 7 of 12
        const gain = lvl > 0 && bins.length ? (lvl * FS01_WIN) / Math.sqrt(2 * bins.length) : 0;
        if (gain > 0) hasRes = true;
        for (let j = 0; j < bins.length; j++) {
          const ang = TWO_PI * rng();
          if (gain > 0) {
            const k = bins[j];
            const re = gain * Math.cos(ang);
            const im = gain * Math.sin(ang);
            specRe[k] = re;
            specIm[k] = im;
            if (k > 0 && k < FS01_HOP) {
              specRe[FS01_WIN - k] = re;
              specIm[FS01_WIN - k] = -im;
            }
          }
        }
      }
      if (hasRes) {
        ifft960(specRe, specIm, resRe, resIm);

        // 1) Smooth whisper-boundary + voiced-fricative (/z, j, v/) glottal-cycle lock
        let targetD = 0;
        if (glottalDepth > 0 && isVoicedRow) {
          // C1 smoothstep over voicedRatio [0.06 .. 0.34] (zero abrupt whisper-edge toggle)
          const uV = clamp((voicedRatio - 0.06) / 0.28, 0.0, 1.0);
          const smoothV = uV * uV * (3.0 - 2.0 * uV);
          const magW = clamp((h1Atom.mag - 0.006) / 0.012, 0.0, 1.0);
          let fricRelax = 1.0;
          if (fricativeGuard && totalAtomPow > 1e-10) {
            // Normal breathy vowels: hiResPow/totalAtomPow ~ 0.003..0.02 -> fricRelax = 1.0 (untouched!)
            // Strong voiced fricatives (/z, j/): >= 0.08 -> relaxes lock smoothly to avoid choppy hiss
            const hiFricRatio = hiResPow / totalAtomPow;
            if (hiFricRatio > 0.05) {
              fricRelax = 1.0 / (1.0 + (hiFricRatio - 0.05) / 0.14);
            }
          }
          targetD = glottalDepth * smoothV * magW * fricRelax;
        }
        const originalDepth = isVoicedRow ? (0.76 * targetD + 0.24 * prevDepth) : 0;
        prevDepth = originalDepth;

        if (originalDepth > 1e-4 && h1Atom) {
          // Do not change the trigger, plosive branch or temporal state. A
          // residual frame spans both adjacent intervals, so require both.
          let d = originalDepth;
          if (d > cap && past && links && h1Atom === row.atoms[0]) {
            const weakest = Math.min(past[0].a.mag,h1Atom.mag,rows[i+1].atoms[0].mag);
            const v = clamp(Math.min((weakest-0.006)/0.012,(voicedRatio-0.06)/0.28),0,1);
            const smooth = v*v*(3-2*v);
            d -= smooth * (d-cap);
          }
          // Exact unit-RMS normalization for env(theta) = (1 - d) + d * (0.5 + 0.5*cos(theta))^2
          const rmsInv = 1.0 / Math.sqrt((1 - d) * (1 - d) + 0.75 * (1 - d) * d + (35 / 128) * d * d);
          const omega = TWO_PI * h1Atom.freqHz;
          const step = omega / FS01_SR;
          const cStep = Math.cos(step);
          const sStep = Math.sin(step);
          const phi0 = omega * FS01_T[0] + h1Atom.phaseRad;
          let c = Math.cos(phi0);
          let s = Math.sin(phi0);
          for (let n = 0; n < FS01_WIN; n++) {
            const u = 0.5 + 0.5 * c;
            resRe[n] *= ((1 - d) + d * u * u) * rmsInv;
            const nc = c * cStep - s * sStep;
            s = s * cStep + c * sStep;
            c = nc;
          }
        } else if (plosiveGuard && !fricativeFrames?.has(i)) {
          // 2) Causal plosive attack-shaping guard on sharp unvoiced bursts (/p, t, k/) after silence
          const curResRms = Math.sqrt(curResPow);
          if (prevResRms < 0.0025 && curResRms > 0.008 && curResRms > prevResRms * 5.0) {
            for (let n = 0; n < FS01_WIN; n++) {
              resRe[n] *= PLOSIVE_ATTACK_ENV[n];
            }
          }
        }
      } else {
        prevDepth = 0;
      }
    } else {
      prevDepth = 0;
    }
    prevResRms = Math.sqrt(curResPow);

    const base2 = i * FS01_HOP;
    for (let n = 0; n < FS01_WIN; n++) {
      y[base2 + n] += toneBuf[n] * FS01_HANN[n] + (hasRes ? resRe[n] * FS01_SQRT_HANN[n] : 0);
      norm[base2 + n] += FS01_HANN[n];
    }
  }
  const padFront = FS01_HOP >> 1;
  const out2 = new Float32Array(sampleCount);
  for (let i = 0; i < sampleCount; i++) {
    const idx = padFront + i;
    out2[i] = y[idx] / Math.max(norm[idx], 0.5);
  }
  return out2;
}


return decodeFs01Sparkless;
}

module.exports = sparklessV2()
