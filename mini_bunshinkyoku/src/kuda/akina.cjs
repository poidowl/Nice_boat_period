/* TTS-LABO AKINA 0.12, procedural voiced grammar, FS01 + Sparkless.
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
var __create = Object.create;
var __defProp = Object.defineProperty;
var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
var __getOwnPropNames = Object.getOwnPropertyNames;
var __getProtoOf = Object.getPrototypeOf;
var __hasOwnProp = Object.prototype.hasOwnProperty;
var __copyProps = (to, from, except, desc) => {
  if (from && typeof from === "object" || typeof from === "function") {
    for (let key of __getOwnPropNames(from))
      if (!__hasOwnProp.call(to, key) && key !== except)
        __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
  }
  return to;
};
var __toESM = (mod, isNodeMode, target) => (target = mod != null ? __create(__getProtoOf(mod)) : {}, __copyProps(
  // If the importer is in node compatibility mode or this is not an ESM
  // file that has been converted to a CommonJS file using a Babel-
  // compatible transform (i.e. "__esModule" has not been set), then set
  // "default" to the CommonJS "module.exports" for node compatibility.
  isNodeMode || !mod || !mod.__esModule ? __defProp(target, "default", { value: mod, enumerable: true }) : target,
  mod
));

// ../AKINA/v12/AKINA12/engine/score.mjs
var import_strict = __toESM(require("node:assert/strict"), 1);
var kana = (s) => s.normalize("NFKC").replace(/[ぁ-ゖ]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 96)).replaceAll("\u30F2", "\u30AA").replaceAll("\u30C2", "\u30B8").replaceAll("\u30C5", "\u30BA");
var vowels = { a: "\u30A2", i: "\u30A4", u: "\u30A6", e: "\u30A8", o: "\u30AA" };
function parseReading(s, phones2) {
  const k = kana(s).replace(/[\s・]/g, "");
  let g = [];
  for (let i = 0; i < k.length; i++) {
    let a = k[i];
    if (a === "\u30FC") a = vowels[phones2[g.at(-1)]?.[1]];
    else if (i + 1 < k.length && Object.hasOwn(phones2, k.slice(i, i + 2))) {
      a = k.slice(i, i + 2);
      i++;
    }
    (0, import_strict.default)(a && Object.hasOwn(phones2, a), "\u672A\u5BFE\u5FDC\u306E\u8AAD\u307F " + k.slice(i, i + 3));
    g.push(a);
  }
  (0, import_strict.default)(g.length && g.length <= 200, "1\u301C200\u30E2\u30FC\u30E9");
  (0, import_strict.default)(g[0] !== "\u30F3", "\u3093\u3067\u59CB\u307E\u308B\u53E5\u306F\u672A\u5BFE\u5FDC\u3067\u3059");
  (0, import_strict.default)(
    g[0] !== "\u30C3" && g.at(-1) !== "\u30C3" && !g.join("").includes("\u30C3\u30C3"),
    "\u4FC3\u97F3\u306E\u4F4D\u7F6E"
  );
  return g;
}
function parse(s, phones2) {
  (0, import_strict.default)(s.length <= 32e3, "\u5165\u529B\u304C\u9577\u3059\u304E\u307E\u3059");
  const lines = s.split(/\r?\n/).map((x) => x.split("#")[0].trim()).filter(Boolean);
  const header = lines.shift();
  const contextual = header === "AKINA 0.12";
  const flowing = contextual || header === "AKINA 0.11";
  const spelling = flowing || header === "AKINA 0.10";
  const tied = spelling || header === "AKINA 0.9";
  const carryMode = tied || header === "AKINA 0.8";
  const modern = carryMode || header === "AKINA 0.7";
  (0, import_strict.default)(modern || header === "AKINA 0.6", "AKINA 0.12");
  let scope = contextual ? "AUTO" : null;
  let bind = tied, carry2 = 0, lean = 0, toward, rhythm = 0;
  let rate = 1, gap = 14, aim2 = 1, level2 = 1;
  const ops = [];
  for (const line2 of lines) {
    const [op, ...args] = line2.split(/\s+/);
    if (toward && op !== "SAY")
      throw Error("TOWARD\u306E\u76F4\u5F8C\u306BSAY\u3092\u66F8\u3044\u3066\u304F\u3060\u3055\u3044");
    if (op === "CONTEXT") {
      (0, import_strict.default)(contextual && args.length === 1, "CONTEXT \u306F 0.12 \u306E\u6307\u793A\u3067\u3059");
      (0, import_strict.default)(
        ["SHORT", "LONG", "AUTO"].includes(args[0]),
        "CONTEXT \u306F SHORT\u3001LONG\u3001AUTO \u306E\u3044\u305A\u308C\u304B"
      );
      scope = args[0];
    } else if (op === "TOWARD" && modern) {
      (0, import_strict.default)(args.length === 1 || args.length === 2, line2);
      const g = parseReading(args[0], phones2);
      const amount = Number(args[1] ?? 1);
      (0, import_strict.default)(
        g.length === 1 && Number.isFinite(amount) && amount >= 0 && amount <= 2,
        line2
      );
      toward = { g: g[0], amount };
    } else if (op === "SPELL" && spelling) {
      const text = args.join("").normalize("NFKC");
      (0, import_strict.default)(
        /^[あいうえおアイウエオ]+$/.test(text),
        "SPELL\u306F\u4E94\u3064\u306E\u6BCD\u97F3\u3067\u66F8\u3044\u3066\u304F\u3060\u3055\u3044"
      );
      const g = parseReading(text, phones2);
      (0, import_strict.default)(
        g.every((x) => "\u30A2\u30A4\u30A6\u30A8\u30AA".includes(x)),
        "SPELL\u306F\u6BCD\u97F3\u306E\u307F"
      );
      ops.push({
        op: "say",
        g,
        rate,
        aim: aim2,
        level: level2,
        lean: 0,
        rhythm: 0,
        bind: false,
        spell: true
      });
    } else if (op === "SAY") {
      const text0 = args.join("").normalize("NFKC").replaceAll("\u301C", "~");
      if (text0.includes("~")) {
        (0, import_strict.default)(flowing, "~\u306F AKINA 0.11 \u4EE5\u964D\u3067\u4F7F\u3048\u307E\u3059");
        const s2 = text0.replaceAll("\u30FB", "");
        (0, import_strict.default)(
          !/^~|~$|[、。,!！?？.~]~|~[、。,!！?？.~]/u.test(s2),
          "~\u306E\u4E21\u5074\u306B\u304B\u306A\u3092\u66F8\u3044\u3066\u304F\u3060\u3055\u3044"
        );
      }
      const parts = text0.replace(/([、。,!！?？.])+/gu, "$1").split(/([、。,!！?？.~])/u);
      (0, import_strict.default)(
        parts.filter((_, i) => i % 2 === 0).join("").trim(),
        line2
      );
      const last = parts.findLastIndex((v, i) => !(i % 2) && !!v);
      for (let i = 0; i < parts.length; i += 2) {
        const text = parts[i];
        if (!text) continue;
        if (!text.replace(/[・\s]/g, "")) throw Error("\u8AAD\u307F\u3092\u5165\u308C\u3066\u304F\u3060\u3055\u3044");
        const g = parseReading(text, phones2);
        const point2 = i === last ? toward : void 0;
        if (point2)
          (0, import_strict.default)(
            "aiueo".includes(phones2[g.at(-1)][1]),
            "TOWARD\u306F\u6BCD\u97F3\u3067\u7D42\u308F\u308B\u8AAD\u307F\u3067\u4F7F\u3048\u307E\u3059"
          );
        ops.push({
          op: "say",
          bind,
          g,
          rate,
          aim: aim2,
          level: level2,
          lean,
          rhythm,
          toward: point2
        });
        if (parts[i + 1] && parts[i + 2]) {
          if (parts[i + 1] === "~") {
            ops.push({ op: "rest", n: 0, tie: true, rate, scope });
            continue;
          }
          const comma = /[、,]/.test(parts[i + 1]);
          const rest = { op: "rest", n: comma ? gap : 23 };
          if (carry2 && comma) rest.carry = carry2;
          ops.push(rest);
        }
      }
      toward = void 0;
    } else {
      const n = Number(args[0]);
      (0, import_strict.default)(args.length === 1 && Number.isFinite(n), line2);
      if (op === "CLOSURE" && tied) {
        (0, import_strict.default)(n === 0 || n === 1, line2);
        bind = Boolean(n);
      } else if (op === "CARRY" && carryMode) {
        (0, import_strict.default)(n >= 0 && n <= 1, line2);
        carry2 = n;
      } else if (op === "RHYTHM" && modern) {
        (0, import_strict.default)(n >= 0 && n <= 1, line2);
        rhythm = n;
      } else if (op === "LEAN" && modern) {
        (0, import_strict.default)(n >= 0 && n <= 2, line2);
        lean = n;
      } else if (op === "REST") {
        (0, import_strict.default)(Number.isInteger(n) && n >= 0 && n <= 2e3, line2);
        ops.push({ op: "rest", n });
      } else if (op === "GAP") {
        (0, import_strict.default)(Number.isInteger(n) && n >= 1 && n <= 80, line2);
        gap = n;
      } else if (op === "RATE") {
        (0, import_strict.default)(n >= 0.65 && n <= 1.45, line2);
        rate = n;
      } else if (op === "AIM") {
        (0, import_strict.default)(n >= 0 && n <= 2, line2);
        aim2 = n;
      } else if (op === "LEVEL") {
        (0, import_strict.default)(n >= 0 && n <= 2, line2);
        level2 = n;
      } else throw Error("\u4E0D\u660E\u306A\u547D\u4EE4 " + op);
    }
  }
  (0, import_strict.default)(
    ops.some((x) => x.op === "say"),
    "SAY\u307E\u305F\u306FSPELL\u304C\u5FC5\u8981"
  );
  (0, import_strict.default)(
    ops.reduce((x, p) => x + (p.g?.length ?? 0), 0) <= 500 && ops.reduce((x, p) => x + (p.n ?? 0), 0) <= 6e3
  );
  (0, import_strict.default)(!toward, "TOWARD\u306E\u5F8C\u306BSAY\u304C\u5FC5\u8981\u3067\u3059");
  const plan2 = [];
  for (let k = 0; k < ops.length; k++) {
    if (!ops[k].tie) {
      plan2.push(ops[k]);
      continue;
    }
    const left = plan2.at(-1), right = ops[++k];
    (0, import_strict.default)(
      left?.op === "say" && right?.op === "say",
      "~\u306E\u4E21\u5074\u306B\u304B\u306A\u3092\u66F8\u3044\u3066\u304F\u3060\u3055\u3044"
    );
    (left.ties ??= []).push(left.g.length);
    left.scope = ops[k - 1].scope;
    left.g.push(...right.g);
    left.toward = right.toward;
    (0, import_strict.default)(left.g.length <= 200, "\u3064\u306A\u3044\u3060\u53E5\u306F200\u30E2\u30FC\u30E9\u4EE5\u5185\u3067\u3059");
  }
  return plan2;
}

// ../AKINA/v12/AKINA12/engine/power.mjs
function sharpen(z, exponent = 0, radius = 5) {
  if (!exponent) return z;
  const s = new Float64Array(z.length + 1);
  for (let i = 0; i < z.length; i++) s[i + 1] = s[i] + z[i];
  let t = 0;
  for (let i = 1; i < z.length; i++) {
    const w = Math.max(2, Math.round(radius * (1 + i * 0.012))), a = Math.max(1, i - w), b = Math.min(z.length, i + w + 1);
    z[i] *= Math.pow(
      (z[i] + 1e-13) / ((s[b] - s[a]) / (b - a) + 1e-13),
      exponent
    );
    t += z[i];
  }
  const scale = s[z.length] / Math.max(1e-14, t);
  for (let i = 1; i < z.length; i++) z[i] *= scale;
  return z;
}

// ../AKINA/v12/AKINA12/engine/codec.mjs
var FS01_SR = 48e3;
var FS01_HOP = 480;
var FS01_WIN = 2 * FS01_HOP;
var FS01_ATOMS = 24;
var FS01_RES_BANDS = 36;
var FS01_HEADER_BYTES = 16;
var FS01_ROW_BYTES = 132;
var FS01_ENC_FFT = 2048;
var TWO_PI = 2 * Math.PI;
var FS01_HANN = new Float64Array(FS01_WIN);
var FS01_SQRT_HANN = new Float64Array(FS01_WIN);
var FS01_T = new Float64Array(FS01_WIN);
var hannSumSq = 0;
for (let n = 0; n < FS01_WIN; n++) {
  const w = 0.5 - 0.5 * Math.cos(TWO_PI * n / FS01_WIN);
  FS01_HANN[n] = w;
  FS01_SQRT_HANN[n] = Math.sqrt(w);
  FS01_T[n] = (n - FS01_HOP) / FS01_SR;
  hannSumSq += w * w;
}
var HANN_POWER_NORM = 2 / (FS01_WIN * hannSumSq);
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
function packFs01Level(a) {
  const v = Math.round(40 * Math.log10(Math.max(1e-8, a)) + 210);
  return v <= 0 ? 0 : v >= 255 ? 255 : v;
}
function unpackFs01Level(q) {
  return q > 0 ? Math.pow(10, (q - 210) / 40) : 0;
}
function packFs01Freq(hz) {
  if (!(hz > 0)) return 0;
  const q = Math.round(hz * 4);
  return q <= 0 ? 0 : q >= 65535 ? 65535 : q;
}
function packFs01Phase(rad) {
  let q = Math.round(rad * 128 / Math.PI) % 256;
  if (q < 0) q += 256;
  return q & 255;
}
var M15 = 15;
var M64 = 64;
var TW960_COS = new Float64Array(M15 * M64);
var TW960_SIN = new Float64Array(M15 * M64);
for (let r = 0; r < M15; r++) {
  for (let c = 0; c < M64; c++) {
    const ang = TWO_PI * r * c / FS01_WIN;
    TW960_COS[r * M64 + c] = Math.cos(ang);
    TW960_SIN[r * M64 + c] = Math.sin(ang);
  }
}
var W15_COS = new Float64Array(M15 * M15);
var W15_SIN = new Float64Array(M15 * M15);
for (let p = 0; p < M15; p++) {
  for (let q = 0; q < M15; q++) {
    const ang = TWO_PI * p * q / M15;
    W15_COS[p * M15 + q] = Math.cos(ang);
    W15_SIN[p * M15 + q] = Math.sin(ang);
  }
}
function buildFs01Bytes(rows, sampleCount = rows.length * FS01_HOP) {
  const n = rows.length;
  const totalBytes = FS01_HEADER_BYTES + n * FS01_ROW_BYTES;
  const buf = new Uint8Array(totalBytes);
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  buf[0] = 70;
  buf[1] = 83;
  buf[2] = 48;
  buf[3] = 49;
  view.setUint32(4, FS01_SR, true);
  view.setUint32(8, sampleCount >>> 0, true);
  view.setUint32(12, n >>> 0, true);
  for (let i = 0; i < n; i++) {
    const off = FS01_HEADER_BYTES + i * FS01_ROW_BYTES;
    const row = rows[i];
    const atoms = row.atoms || [];
    for (let k = 0; k < FS01_ATOMS; k++) {
      const a = atoms[k];
      if (a && a.mag > 6e-6 && a.freqHz > 0) {
        view.setUint16(off + k * 4, packFs01Freq(a.freqHz), true);
        buf[off + k * 4 + 2] = packFs01Level(a.mag);
        buf[off + k * 4 + 3] = packFs01Phase(a.phaseRad || 0);
      }
    }
    const res = row.resLevels || [];
    for (let b = 0; b < FS01_RES_BANDS; b++) {
      const lvl = res[b] || 0;
      buf[off + 96 + b] = lvl > 0 ? packFs01Level(lvl) : 0;
    }
  }
  return buf;
}
var FS01_PERCEPT_W = new Float64Array(402);
for (let k = 0; k <= 401; k++) {
  const hz = k * FS01_SR / FS01_ENC_FFT;
  FS01_PERCEPT_W[k] = 1 + 2.2 * Math.min(1, Math.pow(hz / 2200, 1.15)) * (1 / (1 + Math.pow(hz / 7800, 2)));
}

// ../AKINA/v12/AKINA12/engine/air.mjs
function stream(seed = 29) {
  let state = seed >>> 0;
  return () => {
    state = Math.imul(state, 1664525) + 1013904223 >>> 0;
    return (state + 0.5) / 4294967296;
  };
}
var tau = 2 * Math.PI;
function bank(f) {
  const n = f.length, idx = [], frac = [], gain2 = Array(n).fill(0);
  let j = 0;
  for (let k = 1; k < 240; k++) {
    while (j + 1 < n - 1 && f[j + 1] < 50 * k) j++;
    const r = (50 * k - f[j]) / (f[j + 1] - f[j]);
    idx[k] = j;
    frac[k] = r;
    gain2[j] += 1 - r;
    gain2[j + 1] += r;
  }
  return (p) => {
    const y2 = p.map((x, b) => x * x / gain2[b]);
    const z = new Float64Array(241);
    for (let k = 1; k < 240; k++)
      z[k] = (1 - frac[k]) * y2[idx[k]] + frac[k] * y2[idx[k] + 1];
    return z;
  };
}
function residual(z) {
  const levels = Array(36);
  for (let j = 0; j < 36; j++) {
    let q = 0;
    for (const k of FS01_RES_BIN_RANGES[j]) q += z[k];
    levels[j] = Math.sqrt(q);
  }
  return levels;
}
function emit(curve, centres2, {
  seed = 1785,
  detail = 1,
  scale = 1,
  dispersion = 1,
  focus = 0,
  radius = 5,
  spread = 2,
  coherence = 0,
  budget = 1,
  ceiling = 186,
  air = 1,
  localRows,
  phaseReset, phonation
} = {}) {
  let clock = 0, previous = 0;
  const phaseBank = new Float64Array(26);
  const prevFreqBank = new Float64Array(26);
  let prevPicked = new Set();
  const prevRes = new Float64Array(36);
  let uniform = stream(seed);
  let inPhrase = false;
  const spectrum = bank(centres2);
  const rows = [];
  for (let t = 0; t < curve.length; t++) {
    const r = curve[t];
    if (r.every((x) => x === 0)) {
      const tailRes = Array(36).fill(0);
      let anyTail = false;
      for (let b = 0; b < 36; b++) {
        prevRes[b] *= 0.62;
        if (prevRes[b] > 1e-4) { tailRes[b] = prevRes[b]; anyTail = true; }
        else prevRes[b] = 0;
      }
      rows.push({ atoms: [], resLevels: tailRes });
      previous = 0;
      prevFreqBank.fill(0);
      prevPicked.clear();
      if (!anyTail) inPhrase = false;
      continue;
    }
    const start = localRows?.[t];
    if (start) {
      const key = (seed ^ Math.imul(start, 2654435769)) >>> 0;
      uniform = stream(key ^ key >>> 16);
      inPhrase = true;
    } else if (!inPhrase) {
      uniform = stream(seed);
      for (let i = 0; i < 4 * (ceiling - 1); i++) uniform();
      inPhrase = true;
    }
    const z = sharpen(spectrum(r), focus, radius);
    // Route existing band power to common-phase partials on voiced rows.
    // Keep independent peaks in transitions and frication.
    const atoms = [];
    const note = phonation?.[t];
    if (note?.share) {
      const {hz, share} = note;
      const maxOrder = 24;
      previous = hz;
      // Advance continuous phase for ALL harmonics using exact quantized FS01 frequencies (0.000 rad OLA click!)
      for (let h = 1; h <= maxOrder; h++) {
        const qHz = packFs01Freq(h * hz) * 0.25;
        const fPrev = prevFreqBank[h] > 0 ? prevFreqBank[h] : qHz;
        phaseBank[h] = (phaseBank[h] + tau * 0.005 * (fPrev + qHz)) % tau;
        prevFreqBank[h] = qHz;
      }
      for (let h = 1; h <= maxOrder && h*hz < 5100; h++) {
        let power = 0;
        const lock = share * Math.min(1, Math.max(0, (5150 - h*hz) / 1850));
        for (let k = Math.ceil((h-.5)*hz/50); k < Math.ceil((h+.5)*hz/50); k++) {
          if (k < 1 || k >= z.length) continue;
          const take = z[k]*lock;
          power += take;
          z[k] -= take;
        }
        if (power > 1e-10) {
          const mag = Math.sqrt(2*power)*scale*budget;
          // Gentle natural glottal phase dispersion (no harsh metallic buzz)
          const disp = (h === 1 ? 0 : h === 2 ? -0.52 : h === 3 ? -0.95 : 0.26 * (h - 3) * (h - 3) + 1.05 * Math.sin(h * 2.399963));
          atoms.push({h, freqHz: packFs01Freq(h * hz) * 0.25, mag, phaseRad: (phaseBank[h] + disp) % tau});
        }
      }
      // Lock H1 & H2 in slots 0..1 + apply +2.5 dB (1.33x) slot hysteresis to eliminate 100 Hz harmonic chatter!
      if (atoms.length > 24) {
        const pinned = atoms.filter(a => a.h <= 2);
        const restAtoms = atoms.filter(a => a.h > 2).sort((a,b) => {
          const sa = a.mag * (prevPicked.has(a.h) ? 1.33 : 1.0);
          const sb = b.mag * (prevPicked.has(b.h) ? 1.33 : 1.0);
          return sb - sa;
        });
        const keep = restAtoms.slice(0, Math.max(0, 24 - pinned.length));
        const drop = restAtoms.slice(Math.max(0, 24 - pinned.length));
        for (const a of drop) {
          const k = Math.round(a.freqHz/50);
          if (k >= 1 && k < z.length) z[k] += .5*(a.mag/(scale*budget))**2;
        }
        atoms.length = 0;
        atoms.push(...pinned, ...keep);
        atoms.sort((a,b)=>a.freqHz-b.freqHz);
      }
      prevPicked = new Set(atoms.map(a => a.h));
    } else {
      previous = 0;
      prevFreqBank.fill(0);
      prevPicked.clear();
    }
    const bound = atoms.length;
    const peaks = [];
    for (let k = 2; k <= ceiling; k++) {
      const u = -Math.log(uniform());
      const w = 0.72 + 0.28 * Math.min(1, k / 33) + 0.23 * Math.exp(-Math.pow((k - 68) / 50, 2));
      peaks.push({ k, s: z[k] * Math.pow(u, dispersion) * w * w });
    }
    peaks.sort((a, b) => b.s - a.s);
    const occupied = /* @__PURE__ */ new Set();
    if (false)
      for (const { k, s } of peaks) {
        if (atoms.length === 10 || s <= 1e-10) break;
        if (occupied.has(k)) continue;
        const h = spread;
        let power = 0;
        for (let l = -h; l <= h; l++) {
          if (k + l < 1) continue;
          const take = detail * (1 - Math.abs(l) / (h + 1));
          power += z[k + l] * take;
          z[k + l] *= 1 - take;
          occupied.add(k + l);
        }
        const f = 50 * (k + uniform() - 0.5);
        let phase = tau * uniform();
        if (coherence > 0 && rows.length > 0 && !start && !phaseReset?.[t]) {
          const last = rows.at(-1).atoms.filter((a) => Math.abs(a.freqHz - f) < 60).sort((a, b) => Math.abs(a.freqHz - f) - Math.abs(b.freqHz - f))[0];
          if (last)
            phase = last.phaseRad + tau * 5e-3 * (last.freqHz + f) + (phase - Math.PI) * (1 - coherence);
        }
        atoms.push({
          freqHz: f,
          mag: Math.sqrt(2 * power) * scale * budget,
          phaseRad: phase
        });
      }
    for (let j = atoms.length-bound; j < 10; j++) {
      uniform();
      uniform();
    }
    const resLevels = residual(z).map((x, bi) => {
      const vShare = note?.share || 0;
      const voicedClean = vShare > 0 ? (bi <= 5 ? (1 - 0.94 * vShare) : bi <= 14 ? (1 - 0.86 * vShare) : bi <= 17 ? (1 - 0.62 * vShare) : 1.0) : 1.0;
      let target = x * scale * air * voicedClean * (bi >= 33 ? 0.22 : bi >= 30 ? 0.56 : bi >= 27 ? 0.82 : bi >= 24 ? 0.92 : 1.0);
      if (bi >= 18) {
        const prev = prevRes[bi];
        if (prev > 1e-5) {
          const maxUp = prev * 1.95 + 0.0025;
          const maxDn = prev * 0.42;
          if (target > maxUp) target = maxUp;
          else if (target < maxDn) target = maxDn;
        } else if (target > 0.006) {
          target = 0.006 + (target - 0.006) * 0.45;
        }
      }
      prevRes[bi] = target;
      return target;
    });
    rows.push({ atoms, resLevels });
  }
  return buildFs01Bytes(rows);
}

// ../AKINA/clear15/checkrepo/src/engines/hitofude.mjs
var FP = 5;
var K2V = {};
for (const [row, cons] of [
  ["\u30A2\u30A4\u30A6\u30A8\u30AA", ""],
  ["\u30AB\u30AD\u30AF\u30B1\u30B3", "k"],
  ["\u30B5\u30B7\u30B9\u30BB\u30BD", "s"],
  ["\u30BF\u30C1\u30C4\u30C6\u30C8", "t"],
  ["\u30CA\u30CB\u30CC\u30CD\u30CE", "n"],
  ["\u30CF\u30D2\u30D5\u30D8\u30DB", "h"],
  ["\u30DE\u30DF\u30E0\u30E1\u30E2", "m"],
  ["\u30E4\u30FB\u30E6\u30FB\u30E8", "y"],
  ["\u30E9\u30EA\u30EB\u30EC\u30ED", "r"],
  ["\u30EF\u30FB\u30FB\u30FB\u30F2", "w"],
  ["\u30AC\u30AE\u30B0\u30B2\u30B4", "g"],
  ["\u30B6\u30B8\u30BA\u30BC\u30BE", "z"],
  ["\u30C0\u30C2\u30C5\u30C7\u30C9", "d"],
  ["\u30D0\u30D3\u30D6\u30D9\u30DC", "b"],
  ["\u30D1\u30D4\u30D7\u30DA\u30DD", "p"]
]) {
  const chars = Array.from(row);
  const vs = ["a", "i", "u", "e", "o"];
  for (let i = 0; i < 5; i++) if (chars[i] !== "\u30FB") K2V[chars[i]] = [cons, vs[i]];
}
Object.assign(K2V, {
  "\u30B7": ["sh", "i"],
  "\u30C1": ["ch", "i"],
  "\u30C4": ["ts", "u"],
  "\u30B8": ["j", "i"],
  "\u30C2": ["j", "i"],
  "\u30C5": ["z", "u"],
  "\u30D5": ["f", "u"],
  "\u30F4": ["b", "u"],
  "\u30F2": ["", "o"]
});
var SMALL = { "\u30E3": "a", "\u30E5": "u", "\u30E7": "o", "\u30A1": "a", "\u30A3": "i", "\u30A5": "u", "\u30A7": "e", "\u30A9": "o" };
var PALC = { s: "sh", z: "j", t: "ch", d: "j" };
var PAUSE = new Set(Array.from("\u3001\u3002\uFF0C\uFF0E,.!\uFF01?\uFF1F\u2026 \u3000"));
var PLACE = {
  p: "lab",
  b: "lab",
  m: "lab",
  f: "lab",
  w: "lab",
  t: "alv",
  d: "alv",
  n: "alv",
  s: "alv",
  z: "alv",
  ts: "alv",
  r: "alv",
  sh: "pal",
  ch: "pal",
  j: "pal",
  y: "pal",
  k: "vel",
  g: "vel",
  h: "glot",
  "": null
};
var MANNER = {
  p: "stop",
  b: "stop",
  t: "stop",
  d: "stop",
  k: "stop",
  g: "stop",
  m: "nas",
  n: "nas",
  s: "fric",
  z: "fric",
  sh: "fric",
  j: "fric",
  ch: "affr",
  ts: "affr",
  f: "fric",
  h: "h",
  r: "tap",
  y: "glide",
  w: "glide",
  "": null
};
var VOICELESS = /* @__PURE__ */ new Set(["k", "s", "sh", "t", "ch", "ts", "h", "f", "p"]);
var VOICED_OBS = /* @__PURE__ */ new Set(["g", "d", "b", "z", "j"]);
var KOTOBA_PRM = {
  alpha: 1.15,
  alpha3: 1.3,
  T: 30,
  Tvc: 30,
  Tvv: 40,
  Tpal: 40,
  undershoot: 80,
  f1on: 280,
  f1drop: true,
  smooth: 30,
  ou_long: true,
  ei_long: true,
  vdl: -4,
  rdl: -4,
  VT: { a: [850, 1400, 2800], i: [330, 2750, 3300], u: [380, 1300, 2650], e: [520, 2350, 3e3], o: [650, 1050, 2850] },
  LE: { lab: [0.75, 280], alv: [0.4, 1250], pal: [0.3, 1850], velF: [0.95, 300], velB: [1.05, 350] },
  gl: { y: [300, 2700, 3300], w: [360, 800, 2600] },
  nasT: { m: [280, 1100, 2500], n: [280, 1600, 2700], N: [300, 1300, 2600] },
  alvF2: 2350,
  alvF3: 3e3,
  sc: 6e3,
  shc: 3600,
  fg: 2.2,
  fvg: 0.15,
  ndl: -1.2,
  asp: 3,
  bg: 3,
  r3: 2e3,
  rtrack: true,
  rate: 1,
  fin: 1.5,
  pau: 0.35,
  qn: 0.1,
  sil: -30,
  qlev: -18,
  decl: 1.5,
  devmax: 0.045,
  Nlev: -1,
  fend: -6,
  fend_at: 0.16,
  CDUR: { "": 0, k: 70, g: 50, s: 100, z: 70, sh: 100, j: 70, t: 60, d: 40, ch: 80, ts: 80, n: 50, h: 70, f: 70, m: 50, y: 60, r: 25, w: 55, b: 40, p: 70 },
  VDUR: { a: 90, e: 90, i: 80, o: 90, u: 85 },
  VL: { a: 0, e: -0.5, i: -0.8, o: -0.3, u: -0.3 },
  CL: {
    k: [-12, -5],
    t: [-12, -5],
    p: [-12, -5],
    ch: [-12, -4],
    ts: [-12, -4],
    g: [-4, -2],
    d: [-4, -2],
    b: [-4, -2],
    s: [-3, -3],
    sh: [-3, -3],
    z: [-3, -2],
    j: [-3, -2],
    h: [-2.4, -1.6],
    f: [-2.4, -1.6],
    m: [-1.5, -1.5],
    n: [-1.5, -1.5],
    r: [-1, -1],
    w: [-0.5, -0.5],
    y: [-0.5, -0.5]
  },
  TAILT: { "stop-vl": -6, Q: -6, "fric-vl": -1, "h-vl": -1, stop: -2 },
  HEAD0: { h: -4, f: -4, r: -2, y: -1, w: -1 }
};
function toKata(s) {
  let out2 = "";
  for (const ch of s) {
    const code = ch.codePointAt(0);
    out2 += code >= 12353 && code <= 12438 ? String.fromCodePoint(code + 96) : ch;
  }
  return out2;
}
var HA_LEXICAL_END = /* @__PURE__ */ new Set(["\u30CF\u30CF", "\u30C1\u30C1\u30CF\u30CF", "\u30B3\u30CE\u30CF", "\u30BD\u30CE\u30CF", "\u30A2\u30CE\u30CF", "\u30C9\u30CE\u30CF", "\u30A4\u30ED\u30CF", "\u30A2\u30ED\u30CF", "\u30E4\u30DE\u30CF", "\u30CA\u30CF"]);
var HA_LAUGH_RE = /^(?:[アワウガエオ]|キャ|ギャ|ニャ)?ハ{2,}$/;
var NO_TO_MO_U_RE = /^(?:ウエ(?![ンイ])|ウチ|ウシロ|ウラ|ウミ|ウタ(?![ンイ])|ウン|ウワサ|ウワギ|ウゴキ|ウサギ|ウナギ)/;
var NO_ONLY_U_RE = /^(?:ウデ|ウソ|ウマ|ウシ)/;
function tokenizeKana(text, extraCuts = null) {
  const ms = [];
  const cuts = /* @__PURE__ */ new Set();
  let moraIdx = 0;
  if (extraCuts) for (const c of extraCuts) cuts.add(c);
  const kata = toKata(text).replace(/([アカサタナハマヤラワガザダバパ])ァ/g, "$1\u30FC").replace(/([イキシチニヒミリギジヂビピ])ィ/g, "$1\u30FC").replace(/([ウクスツヌフムユルグズヅブプ])ゥ/g, "$1\u30FC").replace(/([エケセテネヘメレゲゼデベペ])ェ/g, "$1\u30FC").replace(/([オコソトノホモヨロゴゾドボポ])ォ/g, "$1\u30FC");
  for (const ch of kata) {
    if (ch === "'" || ch === "\u2019") continue;
    if (ch === "/" || ch === "|") {
      if (moraIdx > 0) cuts.add(moraIdx);
      continue;
    }
    if (PAUSE.has(ch)) {
      if (ms.length && ms[ms.length - 1] !== "\u3001") ms.push("\u3001");
    } else if (SMALL[ch] && ms.length && !["\u3001", "\u30C3", "\u30F3", "\u30FC"].includes(ms[ms.length - 1])) {
      ms[ms.length - 1] += ch;
    } else {
      ms.push(ch);
      moraIdx++;
    }
  }
  while (ms.length && ms[ms.length - 1] === "\u3001") ms.pop();
  return { ms, cuts };
}
function parseKana(t, pv) {
  if (t === "\u30FC") return ["", pv, false];
  const chars = Array.from(t);
  if (chars.length === 2 && SMALL[chars[1]]) {
    const [c2] = K2V[chars[0]] || ["", pv];
    const v2 = SMALL[chars[1]];
    if (c2 === "sh" || c2 === "ch" || c2 === "j") return [c2, v2, false];
    if ("\u30E3\u30E5\u30E7".includes(chars[1])) {
      if (PALC[c2]) return [PALC[c2], v2, false];
      return [c2, v2, true];
    }
    return [c2 || "w", v2, false];
  }
  const [c, v] = K2V[t] || ["", pv];
  return [c, v, false];
}
function fi(s) {
  return Math.round(s * 1e3 / FP);
}
function linspace(a, b, k) {
  if (k <= 0) return [];
  if (k === 1) return [a];
  const st = (b - a) / (k - 1), out2 = new Array(k);
  for (let i = 0; i < k; i++) out2[i] = a + i * st;
  out2[k - 1] = b;
  return out2;
}
function clampSlice(n, a, b) {
  const s = a == null ? 0 : a < 0 ? Math.max(0, n + a) : Math.min(n, a);
  const e = b == null ? n : b < 0 ? Math.max(0, n + b) : Math.min(n, b);
  return [s, e < s ? s : e];
}
function setslice(L, a, b, vals) {
  const [s, e] = clampSlice(L.length, a, b);
  if (typeof vals !== "object" || vals === null) {
    for (let i = s; i < e; i++) L[i] = vals;
  } else {
    for (let i = s; i < e; i++) L[i] = vals[i - s];
  }
}
function interp(x, xp, fp) {
  const n = x.length;
  if (!xp.length) return new Array(n).fill(0);
  const out2 = new Array(n), last = xp.length - 1;
  let j = 0;
  for (let i = 0; i < n; i++) {
    const v = x[i];
    if (v < xp[0]) {
      out2[i] = fp[0];
      continue;
    }
    if (v >= xp[last]) {
      out2[i] = fp[last];
      continue;
    }
    while (j + 1 <= last && xp[j + 1] <= v) j++;
    out2[i] = v === xp[j] ? fp[j] : fp[j] + (fp[j + 1] - fp[j]) / (xp[j + 1] - xp[j]) * (v - xp[j]);
  }
  return out2;
}
function smooth1(x, ms) {
  const k = Math.max(1, Math.trunc(ms / FP)), n = x.length;
  if (k <= 1 || n === 0) return Array.from(x);
  const N = n + 2 * k, a = new Float64Array(N);
  for (let i = 0; i < k; i++) {
    a[i] = x[0];
    a[k + n + i] = x[n - 1];
  }
  for (let i = 0; i < n; i++) a[k + i] = x[i];
  const off = Math.floor((k - 1) / 2), out2 = new Array(n), inv = 1 / k;
  for (let i = 0; i < n; i++) {
    const j = i + k + off;
    let s = 0;
    for (let m = 0; m < k; m++) {
      const q = j - m;
      if (q >= 0 && q < N) s += a[q] * inv;
    }
    out2[i] = s;
  }
  return out2;
}
function tracksFromKana(text, pre = 0.6, post = 0.1, params = null) {
  const P = Object.assign({}, KOTOBA_PRM, params || {});
  const { ms, cuts } = tokenizeKana(text, P.phraseCuts || null);
  const chunks = [];
  let curChunk = [], mOrd = 0;
  for (let j = 0; j < ms.length; j++) {
    if (ms[j] === "\u3001") {
      if (curChunk.length) {
        chunks.push(curChunk);
        curChunk = [];
      }
      continue;
    }
    if (cuts.has(mOrd) && curChunk.length) {
      chunks.push(curChunk);
      curChunk = [];
    }
    curChunk.push(j);
    mOrd++;
  }
  if (curChunk.length) chunks.push(curChunk);
  for (const idxs of chunks) {
    if (P.ha_wa !== false && idxs.length >= 2 && ms[idxs[idxs.length - 1]] === "\u30CF") {
      const prev = ms[idxs[idxs.length - 2]];
      const chunkStr = idxs.map((i) => ms[i]).join("");
      if (prev !== "\u30C3" && !HA_LEXICAL_END.has(chunkStr) && !HA_LAUGH_RE.test(chunkStr)) {
        ms[idxs[idxs.length - 1]] = "\u30EF";
      }
    }
    if (P.ou_long) {
      let pv2 = null;
      for (let k = 0; k < idxs.length; k++) {
        const idx = idxs[k], t = ms[idx];
        if (t === "\u30A6" && pv2 === "o") {
          const prev = k > 0 ? ms[idxs[k - 1]] : "", prev2 = k > 1 ? ms[idxs[k - 2]] : "";
          const tail = idxs.slice(k).map((i) => ms[i]).join("");
          const blocked = prev === "\u30F2" || k >= 2 && (prev === "\u30CE" && (NO_TO_MO_U_RE.test(tail) || NO_ONLY_U_RE.test(tail)) || prev2 !== "\u30F3" && (prev === "\u30C8" || prev === "\u30E2") && NO_TO_MO_U_RE.test(tail));
          if (!blocked) ms[idx] = "\u30FC";
        } else if (P.ei_long && t === "\u30A4" && pv2 === "e") {
          ms[idx] = "\u30FC";
        }
        pv2 = ms[idx] === "\u30C3" || ms[idx] === "\u30F3" ? null : parseKana(ms[idx], pv2 || "a")[1];
      }
    }
  }
  const ml = [];
  let pv = "a";
  for (let j = 0; j < ms.length; j++) {
    const t = ms[j], fin = j + 1 === ms.length || ms[j + 1] === "\u3001";
    if (t === "\u3001" || t === "\u30C3" || t === "\u30F3") {
      ml.push({ t, cd: 0, vd: 0, final: fin, dev: false, kind: t === "\u3001" ? "pau" : t === "\u30C3" ? "Q" : "N", c: "", v: null, pal: false });
    } else {
      const [c, v, pal] = parseKana(t, pv);
      pv = v;
      ml.push({ t, cd: 0, vd: 0, final: fin, dev: false, kind: "CV", c, v, pal });
    }
  }
  for (let j = 0; j < ml.length; j++) {
    const q = ml[j];
    if (q.kind !== "CV") continue;
    const nx = j + 1 < ml.length ? ml[j + 1] : null;
    const nvl = nx !== null && (nx.kind === "CV" && VOICELESS.has(nx.c) || nx.kind === "Q");
    q.dev = !P.no_dev && (q.v === "i" || q.v === "u") && VOICELESS.has(q.c) && (nvl || q.final && q.c === "s");
  }
  const cd_s = P.cd_s ?? 1, vd_s = P.vd_s ?? 1;
  for (const q of ml) {
    if (q.kind === "pau") {
      q.cd = 0;
      q.vd = P.pau;
      continue;
    }
    if (q.kind === "Q" || q.kind === "N") {
      q.cd = 0;
      q.vd = P.qn * (q.final && q.kind === "Q" ? 1.3 : 1);
      continue;
    }
    let v = P.VDUR[q.v] / 1e3 * P.rate * vd_s;
    if (q.dev) v = Math.min(v, P.devmax);
    if (q.final) v *= P.fin;
    q.cd = P.CDUR[q.c] / 1e3 * P.rate * cd_s;
    q.vd = v;
  }
  if (P.vd_ms) {
    let k = 0;
    for (const q of ml) {
      if (q.kind === "pau") continue;
      if (k < P.vd_ms.length && P.vd_ms[k] != null) q.vd = P.vd_ms[k] / 1e3;
      k++;
    }
  }
  const seq = [];
  let tt = pre;
  for (const q of ml) {
    const a = tt, b = a + q.cd, e = b + q.vd;
    tt = e;
    seq.push(Object.assign({}, q, { a, b: q.kind === "Q" ? e : q.kind === "N" || q.kind === "pau" ? a : b, e }));
  }
  const n = fi(tt + post) + 1;
  const al = P.alpha, al3 = P.alpha3;
  const sc = (f) => [f[0] * al, f[1] * al, f[2] * al3];
  const vt = (s) => sc(P.VT[s.v]);
  const onset2 = (c, V, v, pal) => {
    const pl = PLACE[c], mn = MANNER[c];
    if (mn === "glide") return sc(P.gl[c]);
    if (pl === null) return V.slice();
    let f2 = V[1];
    if (pl !== "glot") {
      const [k, cc] = P.LE[pl !== "vel" ? pl : v === "i" || v === "e" ? "velF" : "velB"];
      f2 = k * V[1] + cc * al;
    }
    let f1 = V[0];
    if (P.f1drop) {
      if (["stop", "nas", "tap", "affr"].includes(mn)) f1 = Math.min(V[0], P.f1on * al);
      else if (mn === "fric") f1 = Math.min(V[0], (P.f1on + 80) * al);
    }
    let f3 = V[2];
    if (pl === "lab") f3 = V[2] - 250 * al3;
    else if (pl === "vel") f3 = v === "i" || v === "e" ? Math.max(f2 + 400 * al, V[2] - 200 * al3) : Math.min(V[2], f2 + 900 * al);
    else if (pl === "alv") f3 = 0.5 * V[2] + 0.5 * 2900 * al3;
    else if (pl === "pal") f3 = Math.max(V[2], 3300 * al3);
    let O = [f1, f2, f3];
    if (pal) {
      const I = sc(P.VT.i);
      O = [0.5 * O[0] + 0.5 * I[0], 0.5 * O[1] + 0.5 * I[1], 0.5 * O[2] + 0.5 * I[2]];
    }
    return O;
  };
  const body = (c, V, v, O) => {
    const mn = MANNER[c];
    if (mn === "fric" || mn === "affr") return c === "f" ? O : [Math.min(V[0], 300 * al), O[1], O[2]];
    if (mn === "stop") {
      const B = O.slice();
      if (PLACE[c] === "alv") {
        B[1] = P.alvF2 * al;
        B[2] = Math.max(O[2], P.alvF3 * al3);
      }
      B[0] = Math.min(V[0], 260 * al);
      return B;
    }
    if (mn === "nas") {
      const B = sc(P.nasT[c]);
      if (c === "n" && v === "i") B[1] = 2200 * al;
      return B;
    }
    if (mn === "h") return V.slice();
    if (c === "r" && P.rtrack) return [350 * al, 1500 * al, P.r3];
    return O;
  };
  const kp = [];
  let cur = sc(P.VT.a), first = true;
  for (let j = 0; j < seq.length; j++) {
    const s = seq[j];
    if (s.kind === "pau") continue;
    if (s.kind === "Q" || s.kind === "N") {
      let nx = null;
      for (let q = j + 1; q < seq.length; q++) if (seq[q].kind === "CV") {
        nx = seq[q];
        break;
      }
      const adj = nx !== null && seq[j + 1] === nx && Boolean(nx.c);
      if (s.kind === "N") {
        let B;
        if (adj) {
          const pl = PLACE[nx.c];
          B = sc(P.nasT[pl === "lab" ? "m" : pl === "alv" || pl === "pal" ? "n" : "N"]);
          if (pl === "vel") B[1] = onset2(nx.c, vt(nx), nx.v, nx.pal)[1];
        } else B = sc(P.nasT.N);
        kp.push([s.a + P.Tvc / 1e3, ...B], [s.e, ...B]);
      } else if (adj) {
        const V2 = vt(nx), B = body(nx.c, V2, nx.v, onset2(nx.c, V2, nx.v, nx.pal));
        kp.push([s.a + P.Tvc / 1e3, ...B], [s.e, ...B]);
      }
      continue;
    }
    const c = s.c, v = s.v;
    let V = vt(s);
    if (P.undershoot && s.e - s.b < P.undershoot / 1e3) {
      const r = Math.max(0.4, (s.e - s.b) / (P.undershoot / 1e3));
      V = [cur[0] + (V[0] - cur[0]) * r, cur[1] + (V[1] - cur[1]) * r, cur[2] + (V[2] - cur[2]) * r];
    }
    if (c) {
      const O = onset2(c, V, v, s.pal), B = body(c, V, v, O);
      if (!first && s.b > s.a) kp.push([s.a, ...B]);
      kp.push([s.a + Math.min(P.Tvc / 1e3, (s.b - s.a) * 0.5), ...B]);
      kp.push([Math.max(s.b - 5e-3, s.a), ...B]);
      kp.push([s.b, ...O]);
      const Tt = (P.T + (s.pal || MANNER[c] === "glide" ? P.Tpal : 0)) / 1e3;
      kp.push([Math.min(s.b + Tt, s.e), ...V]);
    } else {
      kp.push([s.a + P.Tvv / 2e3, ...V]);
    }
    const nxc = j + 1 < seq.length && seq[j + 1].kind === "CV" && seq[j + 1].c ? seq[j + 1].c : "";
    kp.push([s.e - (nxc ? P.Tvc / 1e3 : P.Tvv / 2e3), ...V]);
    cur = V.slice();
    first = false;
  }
  let Tr;
  if (!kp.length) {
    Tr = [new Array(n).fill(cur[0]), new Array(n).fill(cur[1]), new Array(n).fill(cur[2])];
  } else {
    kp.sort((a, b) => a[0] - b[0]);
    const tfr = new Array(n);
    for (let i = 0; i < n; i++) tfr[i] = i * FP / 1e3;
    const xp = kp.map((q) => q[0]);
    Tr = [0, 1, 2].map((j) => smooth1(interp(tfr, xp, kp.map((q) => q[j + 1])), P.smooth));
  }
  const G1 = new Array(n).fill(1);
  const dl = new Array(n).fill(0);
  const rawBands = [];
  for (const s of seq) {
    const i0 = fi(s.a), ib = fi(s.b), ie = fi(s.e);
    if (s.kind === "Q") {
      setslice(dl, i0, ie, -6);
      continue;
    }
    if (s.kind === "N") {
      setslice(G1, i0, ie, 0.87);
      setslice(dl, i0, ie, P.ndl);
      continue;
    }
    if (s.kind !== "CV" || ib <= i0) continue;
    const c = s.c, v = s.v, nc = ib - i0;
    if (c === "m" || c === "n") {
      setslice(G1, i0, ib, 0.87);
      setslice(dl, i0, ib, P.ndl);
    }
    const fp_ = ["s", "z", "sh", "j"].includes(c) ? [i0, ib] : c === "ch" || c === "ts" ? [i0 + Math.floor(nc / 2), ib] : null;
    if (fp_) {
      const cen = ["s", "z", "ts"].includes(c) ? P.sc : P.shc;
      rawBands.push([fp_[0], fp_[1], cen, P.fg + cen / 2500]);
      const [s0, e0] = clampSlice(n, fp_[0], fp_[1]), gm = VOICED_OBS.has(c) ? 0.45 : P.fvg;
      for (let i = s0; i < e0; i++) G1[i] *= gm;
    }
    if (c === "h" || c === "f") {
      setslice(G1, i0, ib, 0.4);
      if (v === "i" && c === "h") rawBands.push([i0, ib, 3400, 2]);
      else if (c === "f") rawBands.push([i0, ib, 1750, 1.08]);
      else rawBands.push([i0, ib, Math.round(vt(s)[1]), 1.25]);
    }
    if (["k", "g", "t", "d", "p", "b", "ch", "ts"].includes(c)) {
      const ce = i0 + (c === "ch" || c === "ts" ? Math.floor(nc / 2) : Math.max(1, nc - P.asp));
      if (VOICED_OBS.has(c)) {
        setslice(G1, i0, ce, 0.8);
        setslice(dl, i0, ce, P.vdl);
      } else setslice(dl, i0, ce, -6);
      const cen = c === "k" || c === "g" ? v === "i" || v === "e" ? 3e3 : 1900 : ["t", "d", "ch", "ts"].includes(c) ? 4500 : 1200;
      if (!VOICED_OBS.has(c)) rawBands.push([ce, Math.min(ce + 2, ib + 1), cen, P.bg + cen / 2500]);
      if (c !== "ch" && c !== "ts") setslice(G1, ce, ib, VOICED_OBS.has(c) ? 1 : 0.4);
    }
    if (c === "r") setslice(dl, i0, ib, P.rdl);
  }
  const nxcls = (nx) => {
    if (!nx || nx.kind === "pau") return "end";
    if (nx.kind !== "CV") return nx.kind;
    return nx.c ? MANNER[nx.c] + (VOICELESS.has(nx.c) ? "-vl" : "") : "V";
  };
  let L = new Array(n).fill(P.sil);
  for (let j = 0; j < seq.length; j++) {
    const s = seq[j], ia = fi(s.a), ib = fi(s.a + s.cd), ie = fi(s.e);
    const nx = j + 1 < seq.length ? seq[j + 1] : null;
    if (s.kind === "pau") continue;
    if (s.kind === "Q") {
      setslice(L, ia, ie, P.qlev);
      continue;
    }
    if (s.kind === "N") {
      setslice(L, ia, ie, P.Nlev);
    } else {
      if (P.CL[s.c] && ib > ia) {
        const [c1, c2] = P.CL[s.c], im = ia + Math.trunc(0.7 * (ib - ia));
        setslice(L, ia, im, c1);
        setslice(L, im, ib, c2);
      }
      const lv = P.VL[s.v] + (s.dev ? -6 : 0);
      setslice(L, ib, ie, lv);
      if (P.HEAD0[s.c] !== void 0) {
        const k = Math.min(8, ie - ib);
        setslice(L, ib, ib + k, linspace(lv + P.HEAD0[s.c], lv, k));
      } else {
        const k = Math.min(3, ie - ib);
        if (k > 0) setslice(L, ib, ib + k, linspace(Math.min(ib > 0 ? L[ib - 1] : P.sil, lv - 3), lv, k));
      }
    }
    const cls = nxcls(nx);
    if (cls === "end") {
      const k = s.kind === "CV" ? ie - ib : ie - ia, h = Math.trunc(k * P.fend_at);
      if (k - h > 0) setslice(L, ie - k + h, ie, linspace(L[ie - k + h], P.fend, k - h));
    } else if (P.TAILT[cls] !== void 0) {
      const lv = L[ie - 1], k = Math.min(12, ie - ib);
      setslice(L, ie - k, ie, linspace(lv, lv + P.TAILT[cls] * 1.5, k));
    }
  }
  const dc = linspace(0, 1, n);
  for (let i = 0; i < n; i++) L[i] -= P.decl * dc[i];
  L = smooth1(L, 10);
  let mx = -Infinity;
  for (let i = 0; i < n; i++) if (L[i] > mx) mx = L[i];
  const loud = L.map((v) => v - mx);
  const vo = new Array(n).fill(false);
  for (const s of seq) {
    if (s.kind === "pau" || s.kind === "Q") continue;
    if (s.kind === "N" || !VOICELESS.has(s.c)) setslice(vo, fi(s.a), fi(s.a + s.cd), true);
    if (!s.dev) setslice(vo, fi(s.a + s.cd), fi(s.e), true);
  }
  return {
    fp_ms: FP,
    n,
    F1: Tr[0],
    F2: Tr[1],
    F3: Tr[2],
    G1: smooth1(G1, 10),
    dl: smooth1(dl, 10),
    loud,
    voiced: vo,
    bands: rawBands.map(([a, b, c, g]) => [a * FP / 1e3, b * FP / 1e3, c, g]),
    moras: seq.map((s) => ({ t: s.t, kind: s.kind, c: s.c, v: s.v, a: s.a, b: s.b, e: s.e }))
  };
}
var PART = new Set(Array.from("\u30E2\u30CB\u30AC\u30F2\u30C7\u30D8\u30C6"));
var _cs = new Float64Array(0);

// ../AKINA/v12/AKINA12/engine/spell.mjs
var dot = (x, y2) => x.reduce((s, v, j) => s + v * y2[j], 0);
function unit(x) {
  const n = Math.hypot(...x);
  if (!n) throw Error("\u6BCD\u97F3\u306E\u5F62\u3092\u53D6\u5F97\u3067\u304D\u307E\u305B\u3093");
  return x.map((v) => v / n);
}
var encode = (x) => unit(x).map((v) => Math.log(v + 0.015));
var lerp = (x, y2, t) => x.map((v, j) => v + t * (y2[j] - v));
function axes(targets) {
  const means = Object.values(targets).map(encode);
  const centre = means[0].map(
    (_, i) => means.reduce((s, x) => s + x[i], 0) / means.length
  );
  const basis = [];
  for (const row of means.slice(0, -1)) {
    let x = row.map((v, j) => v - centre[j]);
    for (const b of basis) {
      const q = dot(b, x);
      x = x.map((v, j) => v - q * b[j]);
    }
    if (Math.hypot(...x) > 1e-8) basis.push(unit(x));
  }
  return { centre, basis };
}
function articulate(phrase, atlas, nuclei) {
  const { centre, basis } = axes(atlas.targets);
  const target = nuclei.map(
    ({ v }) => lerp(centre, encode(atlas.targets[v]), 1.35)
  );
  let p = 0;
  for (let i = 0; i < phrase.length; i++) {
    const t = i + 0.5;
    while (p + 1 < nuclei.length && nuclei[p + 1].anchor <= t) p++;
    const q = Math.min(p + 1, nuclei.length - 1);
    const span = nuclei[q].anchor - nuclei[p].anchor;
    const u = span ? (t - nuclei[p].anchor) / span : 0;
    const f = Math.min(1, Math.max(0, (u - 0.24) / 0.52));
    const aim2 = lerp(target[p], target[q], f * f * (3 - 2 * f));
    const a = phrase[i], amp = Math.hypot(...a);
    if (amp < 1e-5) continue;
    const y2 = encode(a);
    const delta = aim2.map((v, j) => 0.96 * (v - y2[j]));
    for (const b of basis) {
      const step = dot(b, delta);
      for (let j = 0; j < y2.length; j++) y2[j] += step * b[j];
    }
    phrase[i] = unit(y2.map((v) => Math.max(0, Math.exp(v) - 0.015))).map(
      (v) => v * amp
    );
  }
}

// ../AKINA/v12/AKINA12/engine/rhythm.mjs
var hard = /* @__PURE__ */ new Set([
  "k",
  "s",
  "sh",
  "t",
  "ts",
  "ch",
  "h",
  "f",
  "p",
  "ky",
  "hy",
  "py"
]);
var kind = (x) => x === "#" ? "end" : x === "" ? "v" : hard.has(x) ? "h" : "g";
var before = (v) => v === "cl" ? "cl" : v === "#" ? "edge" : v === "N" ? "n" : "mid";
function clock(p, table, i) {
  const [c, v] = p[i], last = i + 1 === p.length;
  const left = i ? p[i - 1][1] : "#", right = last ? "#" : p[i + 1][0];
  function value(...keys) {
    for (let k = keys.length - 1; k >= 0; k--) {
      const item = table[keys[k]];
      if (item) return item[1];
    }
    throw Error("\u767A\u58F0\u6642\u9593\u306E\u8868\u304C\u4E0D\u8DB3\u3057\u3066\u3044\u307E\u3059");
  }
  const c1 = "c." + c, c2 = c1 + "." + before(left);
  const onset2 = c ? value("c", c1, c2, c2 + "." + v) : 0;
  const closed = v === "cl" || v === "N";
  const brief = (v === "i" || v === "u") && hard.has(c) && hard.has(right);
  const root = "v." + (closed ? v : last ? "end" : brief ? "brief" : "keep");
  const pos = root + "." + kind(right);
  const end = pos + "." + v, exact = end + "." + right;
  const body = closed ? value("v", root, pos) : value("v", root, pos, end, exact, exact + "." + kind(c));
  return [onset2, body];
}
function intervals(reading, a) {
  const g = reading.map(a.phone);
  const p = g.map((_, i) => clock(g, a.timing, i));
  return p.map(
    ([onset2, body], i) => i ? 0.5 * (p[i - 1][1] + body) + onset2 : 0
  );
}

// ../AKINA/v12/AKINA12/engine/shape.mjs
function clarify(phrase, a, centres2, weight) {
  for (const { v, anchor, range } of centres2) {
    const target = a.targets?.[v];
    if (!target) continue;
    const width = Math.min(3, range);
    for (let j = -width; j < width; j++) {
      const k = anchor + j, x = phrase[k];
      if (!x) continue;
      const amp = Math.hypot(...x);
      if (amp < 1e-5) continue;
      const w = weight * (0.5 + Math.cos(Math.PI * (j + 0.5) / width) * 0.5);
      if (!w) continue;
      const y2 = x.map((u, i) => u * (1 - w) + target[i] * amp * w);
      const k1 = amp / Math.hypot(...y2);
      phrase[k] = y2.map((u) => u * k1);
    }
  }
}

// ../AKINA/v12/AKINA12/engine/path.mjs
var import_strict2 = __toESM(require("node:assert/strict"), 1);
function indexAtlas(a, env) {
  const dim = a.centres.length;
  (0, import_strict2.default)(a.format === "whisper/0.5" && dim >= 32 && dim <= 128);
  if (a.tie?.bytes) {
    const off = a.tie.offset;
    const width = a.tie.V.length * a.tie.C.length * 23 * dim;
    (0, import_strict2.default)(
      Number.isSafeInteger(off) && off >= 0 && a.tie.bytes === 2 * width && off + a.tie.bytes === env.length,
      "Invalid trajectory bank"
    );
    a.tie.data = env.subarray(off);
    env = env.subarray(0, off);
  }
  const pool = [];
  if (a.compressed) {
    const stride = dim + 1;
    const tab = Float64Array.from(
      { length: 256 },
      (_, i) => unpackFs01Level(i)
    );
    let count = 0;
    for (const e of a.edges) {
      const off = e[4] * stride, m = e[12];
      (0, import_strict2.default)(
        m >= 1 && m <= e[5] && e[4] === count && off + m * stride <= env.length && env[off] === 0 && env[off + (m - 1) * stride] === e[5] - 1
      );
      e[4] = pool.length;
      count += m;
      let left = off;
      for (let t = 0; t < e[5]; t++) {
        if (left + stride < off + m * stride && env[left + stride] <= t)
          left += stride;
        const right = left + stride < off + m * stride ? left + stride : left;
        const z = right === left ? 0 : (t - env[left]) / (env[right] - env[left]);
        const row = new Float32Array(dim);
        for (let b = 1; b <= dim; b++) {
          const u = tab[env[left + b]];
          row[b - 1] = u + z * (tab[env[right + b]] - u);
        }
        pool.push(row);
      }
    }
    (0, import_strict2.default)(count * stride === env.length);
  }
  const phone = (g) => g === "#" ? ["#", "#"] : a.phones[g];
  const subset = /* @__PURE__ */ new Map();
  const read2 = a.compressed ? (t) => pool[t] : (t) => Float64Array.from(
    env.subarray(t * dim, t * dim + dim),
    unpackFs01Level
  );
  function local2(start, end) {
    const v = Array(dim).fill(0);
    for (let i = start; i < end; i++)
      read2(i).forEach((x, j) => {
        v[j] += x * x / (end - start);
      });
    const amp = Math.sqrt(v.reduce((a2, b) => a2 + b, 0));
    return { amp, dir: v.map((x) => Math.sqrt(x) / (amp + 5e-6)) };
  }
  const closures = /* @__PURE__ */ new Map();
  let preceding;
  let ix = 0;
  for (const [
    prev,
    l,
    r,
    next,
    t,
    len,
    probe,
    luk,
    ruk,
    i,
    n,
    file
  ] of a.edges) {
    (0, import_strict2.default)(
      t >= 0 && len > 0 && t + len <= (a.compressed ? pool.length : env.length / dim)
    );
    const penalty = a.penalty?.[ix] ?? [0, 0];
    ix += 1;
    const e = {
      edge: ix - 1,
      penalty,
      prev,
      l,
      r,
      next,
      t,
      len,
      probe,
      luk,
      ruk,
      i,
      n,
      file
    };
    if (preceding?.r === "\u30C3" && l === "\u30C3" && preceding.next === r && preceding.t + preceding.len === t && preceding.probe === probe && preceding.file === file && preceding.i + 1 === i) {
      const contact = phone(preceding.l)[1] + r;
      if (!closures.has(contact)) closures.set(contact, []);
      closures.get(contact).push([preceding, e]);
    }
    preceding = e;
    if (probe === 4) continue;
    const key = r === "#" ? "/" + phone(l)[1] : r;
    if (!subset.has(key)) subset.set(key, []);
    subset.get(key).push(e);
  }
  return { ...a, phone, read: read2, subset, local: local2, closures };
}
var voiceless = /* @__PURE__ */ new Set([
  "k",
  "s",
  "sh",
  "t",
  "ch",
  "ts",
  "h",
  "f",
  "p",
  "ky",
  "hy",
  "py"
]);
var dur = {
  k: 5,
  t: 4,
  g: 4,
  d: 4,
  n: 6,
  s: 8,
  sh: 9,
  j: 7,
  h: 7,
  b: 5,
  f: 7,
  m: 6,
  r: 4,
  ch: 7,
  y: 6,
  w: 5,
  z: 6,
  ts: 6,
  p: 5,
  "": 0,
  "#": 0
};
var vd = { a: 6, i: 5, u: 4, e: 6, o: 6, N: 7, cl: 6, "#": 0 };
var clamp = (x, a, b) => Math.max(a, Math.min(b, x));
function diff(a, b) {
  const d = Math.log((a.amp + 5e-3) / (b.amp + 5e-3));
  let dot2 = 0;
  for (let i = 0; i < a.dir.length; i++) dot2 += a.dir[i] * b.dir[i];
  return 0.85 * clamp(d * d, 0, 3) + 4.4 * (1 - dot2);
}
function plan(g, a, {
  bind = false,
  aim: aim2 = 1,
  link = 1,
  prefer = 1,
  natural = true,
  center = 1,
  carrier = 0.85,
  tail = 1,
  match = 1,
  onset: onset2 = 1,
  vc = 0,
  articulate: articulate2 = 0,
  source = 0,
  fricative = 0
} = {}) {
  const { subset, phone, local: local2 } = a;
  const seq = ["#", "#", ...g, "#", "#"];
  const v = (g2) => phone(g2)[1], c = (g2) => phone(g2)[0];
  const weak = (i) => ["i", "u"].includes(v(seq[i])) && voiceless.has(c(seq[i])) && voiceless.has(c(seq[i + 1]));
  const n = g.length;
  let layers = [];
  for (let j = 0; j <= n; j++) {
    let cost = function(e) {
      const left = e.l, el = v(left);
      if (end && e.r !== "#") return 1e5;
      if (!end && left === "#" !== init) return 1e4;
      let score = articulate2 * ((L || init ? 0 : e.penalty[0]) + (R || end ? 0 : e.penalty[1]));
      if (el !== v(l)) {
        score += source;
        if (el === "cl" || v(l) === "cl") score += 7;
        else
          score += ["t", "k", "d", "p", "b", "g", "s", "sh", "ch"].includes(
            c(r)
          ) ? 1.75 : 4.6;
      }
      if (!init && left !== l)
        score += match * (c(left) === c(l) ? 0.25 : 0.74);
      if (!init && L !== e.luk) score += 0.7;
      if (!end && R !== e.ruk) score += 1.2;
      if (!end) {
        const lastE = e.next === "#";
        if (last !== lastE) score += tail * (last ? 1.95 : 1.45);
        if (e.next !== next)
          score += aim2 * (c(e.next) === c(next) ? 0.22 : 0.65);
        if (v(e.next) !== v(next)) score += aim2 * 0.3;
      }
      if (!init && v(prev) !== v(e.prev)) score += 0.14;
      if (e.probe && natural) score += e.probe === 2 ? carrier * 0.7 : carrier;
      const fric = ["s", "sh", "h", "f", "hy"].includes(c(r));
      if (init && e.probe) score += fric ? fricative : 0;
      const drift = Math.log(Math.max(1, e.len) / step);
      score += center * 1.6 * drift * drift;
      if (e.len < 2) score += 2;
      score += 0.18 * Math.abs(e.i / e.n - j / n);
      if (e.i === 1 !== (j === 1)) score += onset2 * 0.25;
      return score;
    };
    const [prev, l, r, next] = seq.slice(j, j + 4);
    const pool = subset.get(r === "#" ? "/" + v(l) : r);
    (0, import_strict2.default)(pool?.length, "no transition " + l + ">" + r);
    const L = weak(j + 1), R = weak(j + 2), init = l === "#", end = r === "#", last = next === "#" && !end;
    const lc = L ? 3 : vd[v(l)], rc = R ? 3 : vd[v(r)];
    const vowelPair = !c(r) && !init && v(r) !== "cl" && v(r) !== "N";
    const step = end ? 14 : (init ? 3 : lc / 2) + (dur[c(r)] ?? 7) + (last ? 6 : rc / 2) + (vowelPair ? vc : 0);
    const cand = pool.map((e) => ({ e, score: cost(e) })).sort((a2, b) => a2.score - b.score);
    let best = cand[0].score;
    if (best >= 1e4) throw Error("uncovered initial " + r);
    const layer = cand.filter((p) => p.score < best + 4.8).slice(0, 22);
    for (const t of layer) {
      const e = t.e;
      const m = Math.min(3, e.len);
      e.start ??= local2(e.t, e.t + m);
      e.end ??= local2(e.t + e.len - m, e.t + e.len);
      t.target = step;
      t.left = l;
      t.right = r;
      if (!j) {
        t.total = t.score;
        continue;
      }
      t.total = Infinity;
      for (const s of layers[j - 1]) {
        const same = s.e.t + s.e.len === e.t && s.e.file === e.file && s.e.probe === e.probe;
        const join = same ? -0.8 * prefer : link * diff(s.e.end, e.start);
        const value = t.score + s.total + join;
        if (value < t.total) {
          t.total = value;
          t.from = s;
        }
      }
    }
    layers.push(layer);
  }
  let a0 = layers.at(-1).reduce((x, y2) => y2.total < x.total ? y2 : x);
  const out2 = [];
  while (a0) {
    const { from, ...info } = a0;
    out2.unshift(info);
    a0 = from;
  }
  if (bind) bindClosures(out2, a);
  return out2;
}
function bindClosures(route, atlas) {
  const sustained = (g) => ["s", "sh", "h", "f", "hy"].includes(atlas.phone(g)[0]);
  for (let i = 1; i + 2 < route.length; i++) {
    const x = route[i], y2 = route[i + 1];
    if (x.right !== "\u30C3") continue;
    const key = atlas.phone(x.left)[1] + y2.right;
    const pool = atlas.closures.get(key);
    if (!pool) {
      x.unbound = true;
      continue;
    }
    if (y2.e.l === "\u30C3" && sustained(x.e.next) === sustained(y2.right)) continue;
    const before2 = route[i - 1].e.end, after = route[i + 2].e.start;
    let best, score = Infinity;
    for (const pair of pool) {
      if (pair[1].next === "#" && route[i + 2].right !== "#") continue;
      const [u, v] = pair;
      for (const part of pair) {
        const k = Math.min(3, part.len);
        part.start ??= atlas.local(part.t, part.t + k);
        part.end ??= atlas.local(part.t + part.len - k, part.t + part.len);
      }
      const cost = diff(before2, u.start) + diff(v.end, after) + Math.abs(Math.log(u.len / x.e.len)) + Math.abs(Math.log(v.len / y2.e.len)) + (u.l !== x.left ? 0.7 : 0) + (v.next !== route[i + 2].right ? 1 : 0);
      if (cost < score) {
        best = pair;
        score = cost;
      }
    }
    if (!best) {
      x.unbound = true;
      continue;
    }
    for (let j = 0; j < 2; j++) {
      const unit3 = route[i + j];
      unit3.prior = unit3.e.edge;
      unit3.schedule = unit3.e.len;
      unit3.e = best[j];
    }
  }
}

// ../AKINA/v12/AKINA12/engine/tie.mjs
var bound = (x, min, max) => Math.min(max, Math.max(min, x));
var mix = (a, b, x) => a.map((y2, i) => y2 + x * (b[i] - y2));
var ease = (x) => x * x * (3 - 2 * x);
function read(p, t) {
  const u = bound(t, 0, p.length - 1), i = Math.floor(u);
  return mix(p[i], p[Math.ceil(u)], u - i);
}
function context(p) {
  if (!p.context || p.context === "SHORT") return 0;
  if (p.context === "LONG") return 1;
  return bound(((p.before - 2) * 3 + (p.after - 3) * 2) / 13, 0, 1);
}
function measured(m, v, g, w) {
  const offset = (v * m.C.length + g) * 23 * 52;
  const mem = m.data;
  const readAt = (j) => {
    const a = unpackFs01Level(mem[offset + j]);
    if (w === 0) return a;
    const b = unpackFs01Level(mem[m.bytes / 2 + offset + j]);
    return w === 1 ? b : a + w * (b - a);
  };
  return Array.from(
    { length: 23 },
    (_, t) => Array.from({ length: 52 }, (_2, k) => readAt(52 * t + k))
  );
}
function tie(rows, trace2, local2, a, opt) {
  for (let i = trace2.length - 1; i >= 0; i--) {
    const e = trace2[i], p = e.tie;
    if (!p) continue;
    const m = a.tie;
    if (!m) throw Error("~\u306E\u767A\u58F0\u8868\u304C\u3042\u308A\u307E\u305B\u3093");
    const v = a.phone(e.l)[1], k = m.V.indexOf(v), g = m.C.indexOf(e.r);
    if (k < 0 || g < 0) throw Error("\u672A\u5BFE\u5FDC\u306E\u3064\u306A\u304E " + e.l + "~" + e.r);
    const rate = p.rate * (opt.tempo ?? 1);
    const start = e.from, was = e.n;
    const left = Math.round(8 / rate);
    const right = bound(
      Math.round(was - 3.5 / rate),
      Math.max(2, Math.round(m.on[g] * 0.35 / rate)),
      Math.round(20 / rate)
    );
    const span = Math.round(7 * 256 / 240 / rate);
    const n = left + span + right;
    const src2 = rows.slice(start, start + was);
    const orig = Array.from(
      { length: n },
      (_, t) => read(src2, (t + 0.5) * was / n - 0.5)
    );
    const weight = context(p);
    if (p.context) p.weight = weight;
    const curve = measured(m, k, g, weight);
    const mode = opt.bridgeMode ?? "both";
    const lift = 0.7;
    const gesture = orig.map((row, t) => {
      if (mode === "trim" || t === 0 || t === n - 1) return row;
      const at = t + 0.5;
      const u = at < left ? 7 * at / left : at < left + span ? 7 + 7 * (at - left) / span : 14 + 8 * (at - left - span) / right;
      const to = read(curve, u).map((x) => x * e.level);
      const fade = ease(
        bound(Math.min(at, n - at) / Math.max(2, 3.5 / rate), 0, 1)
      );
      return mix(row, to, fade * lift);
    });
    rows.splice(start, was, ...gesture);
    if (opt.localRows) {
      const signs = Array(n);
      signs[0] = local2[start];
      local2.length = Math.max(local2.length, start + was);
      local2.splice(start, was, ...signs);
    }
    for (let j = i + 1; j < trace2.length; j++) trace2[j].from += n - was;
    e.n = n;
    Object.assign(p, {
      vowel: v,
      next: e.r,
      left,
      span,
      right,
      originalRows: was
    });
  }
}

// ../AKINA/v12/AKINA12/engine/motion.mjs
var lerp2 = (a, b, t) => a.map((x, j) => x + t * (b[j] - x));
var smooth = (t) => t * t * (3 - 2 * t);
var stretch = (curve, n) => {
  if (curve.length === n) return curve;
  return Array.from({ length: n }, (_, i) => {
    const pos = (curve.length - 1) * i / Math.max(n - 1, 1), lo = Math.floor(pos);
    return lerp2(curve[lo], curve[Math.min(curve.length - 1, lo + 1)], pos - lo);
  });
};
var pad = (n, k) => Array.from({ length: n }, () => Array(k).fill(0));
function motion(src2, a, options = {}) {
  const {
    balance = 0.45,
    ease: ease2 = 0.6,
    soft = 0.13,
    length = 0.1,
    tempo = 1,
    pads = 1
  } = options;
  const ops = parse(src2, a.phones);
  const localRows = [];
  const dim = a.centres.length;
  const total = pad(4 * pads, dim);
  const trace2 = [];
  for (const op of ops) {
    if (op.op === "rest") {
      if (op.carry && trace2.length) {
        const last = trace2.at(-1);
        last.comma = { amount: op.carry, gap: op.n };
      }
      total.push(...pad(op.n, dim));
      continue;
    }
    const reading = op.g.slice();
    if (options.long)
      for (let k = 1; k < reading.length; k++) {
        if (reading[k] === "\u30A6" && (reading[k - 1].endsWith("\u30E7") || reading[k - 1] === "\u30E8"))
          reading[k] = "\u30AA";
      }
    const route = plan(reading, a, { ...options, aim: op.aim, bind: op.bind });
    const wish = op.rhythm ? intervals(reading, a) : [];
    const joined = [], nuclei = [];
    for (let k = 0; k < route.length; k++) {
      const { e, target, left, right } = route[k];
      let c = Array.from(
        { length: e.len },
        (_, i) => Array.from(a.read(e.t + i), (v) => v * op.level)
      );
      const count = route[k].schedule ?? e.len;
      const local2 = (count + (target - count) * length) / tempo;
      const goal = wish[k] || local2;
      const rows = Math.max(0.65 * local2, Math.min(1.65 * local2, goal));
      const countRows = Math.max(
        1,
        Math.round(
          !op.rhythm ? (count + (target - count) * length) / (op.rate * tempo) : (local2 + op.rhythm * (rows - local2)) / op.rate
        )
      );
      const min = 12 / (op.rate * tempo);
      const n = !op.spell ? countRows : Math.max(
        countRows,
        Math.round(k === 0 || right === "#" ? min / 2 : min)
      );
      c = stretch(c, n);
      if (k) {
        const prev = route[k - 1].e;
        const consecutive = prev.t + prev.len === e.t && prev.file === e.file && prev.probe === e.probe;
        if (!consecutive) {
          const m = Math.min(joined.length, c.length, 3);
          const p = joined.length;
          const anchorA = joined[p - m], anchorB = c[m - 1];
          const A = prev.end.amp, B = e.start.amp;
          const d = Math.min(
            0.55,
            Math.max(-0.55, 0.5 * Math.log((A + 1e-3) / (B + 1e-3)))
          );
          for (let j = 0; j < m; j++) {
            const x = balance * d * smooth(1 - j / m);
            joined[p - 1 - j] = joined[p - 1 - j].map((y2) => y2 * Math.exp(-x));
            c[j] = c[j].map((y2) => y2 * Math.exp(x));
          }
          if (m > 1)
            for (let j = 1; j < m; j++) {
              const t = j / (2 * m - 1);
              joined[p - m + j] = lerp2(
                joined[p - m + j],
                lerp2(anchorA, anchorB, smooth(t)),
                ease2 * j / (m - 1)
              );
              c[m - 1 - j] = lerp2(
                c[m - 1 - j],
                lerp2(anchorB, anchorA, smooth(t)),
                ease2 * j / (m - 1)
              );
            }
        }
      }
      if (options.localRows) {
        const offset = total.length + joined.length;
        localRows[offset] = e.edge + 1 + 10007 * k;
      }
      trace2.push({
        ...op.ties?.includes(k) ? {
          tie: {
            rate: op.rate,
            ...op.scope ? { context: op.scope, before: k, after: reading.length - k } : {}
          }
        } : {},
        ...op.spell ? { spell: true } : {},
        l: left,
        r: right,
        from: total.length + joined.length,
        n,
        prior: route[k].prior,
        unbound: route[k].unbound,
        src: e.t,
        n0: e.len,
        probe: e.probe,
        edge: e.edge,
        donorNext: e.next,
        next: reading[k + 1] ?? "#",
        weak: e.ruk,
        level: op.level,
        lean: op.lean,
        toward: k === reading.length - 1 ? op.toward : void 0
      });
      joined.push(...c);
      if ((!e.ruk || op.spell) && right !== "#")
        nuclei.push({
          v: a.phone(right)[1],
          anchor: joined.length,
          range: Math.max(1, Math.floor(n / 2))
        });
    }
    if (options.shape) clarify(joined, a, nuclei, options.shape);
    if (op.spell) articulate(joined, a, nuclei);
    total.push(...joined);
  }
  total.push(...pad(5 * pads, dim));
  tie(total, trace2, localRows, a, options);
  const curve = total.map(
    (x, i) => !i || i + 1 === total.length || x.every((v) => v === 0) ? x : lerp2(x, lerp2(total[i - 1], total[i + 1], 0.5), soft)
  );
  return { curve, trace: trace2, localRows };
}

// ../AKINA/v12/AKINA12/engine/point.mjs
var clamp2 = (x, lo, hi) => Math.min(hi, Math.max(lo, x));
function destination(g, a) {
  if (!g || g === "#") return -1;
  const [c, v] = a.phone(g);
  if (v === "N" || v === "cl") return -2;
  const all = a.anticipation.targets;
  const j = all.findIndex(([k]) => k === g);
  if (j >= 0) return j;
  return c ? all.findIndex(([, cc]) => c === cc) : -2;
}
var weights = Array.from({ length: 256 }, (_, q) => unpackFs01Level(q) ** 2);
var db = 40 / Math.LN10;
function changeRow(buf, r, a, delta) {
  const at = 16 + 52 * r;
  const items = [];
  const knots = a.centres;
  function atHz(f) {
    let lo = 0;
    for (; lo < knots.length - 2 && knots[lo + 1] < f; lo++) {
    }
    const t = clamp2((f - knots[lo]) / (knots[lo + 1] - knots[lo]), 0, 1);
    return delta[lo] * (1 - t) + delta[lo + 1] * t;
  }
  function add(p, w, d) {
    const q = buf[p];
    if (q) items.push({ p, q, w, d, energy: w * weights[q] });
  }
  for (let i = at; i < at + 40; i += 4) {
    const f = (buf[i] + 256 * buf[i + 1]) / 4;
    if (f) add(i + 2, 0.5, atHz(f));
  }
  for (let j = 0; j < 12; j++) {
    const band = FS01_RES_BIN_RANGES[j];
    let avg = 0;
    for (const k of band) avg += Math.exp(2 * atHz(k * 50));
    add(at + 40 + j, 0.85 ** 2, 0.5 * Math.log(avg / band.length));
  }
  if (items.length < 2) return false;
  const power = items.reduce((s, x) => s + x.energy, 0);
  const next = items.reduce((s, x) => s + x.energy * Math.exp(2 * x.d), 0);
  const normal = 0.5 * Math.log(power / next);
  let gap = -power;
  for (const x of items) {
    x.z = clamp2(x.q + db * (x.d + normal), 1, 255);
    x.out = Math.round(x.z);
    gap += x.w * weights[x.out];
  }
  for (let step = 0; step < items.length && Math.abs(gap) > 2e-3 * power; step++) {
    let best, off = 0, error = Math.abs(gap);
    for (const x of items) {
      const z = x.out - Math.sign(gap);
      if (z < 1 || z > 255 || Math.abs(x.z - z) >= 1 || x.locked) continue;
      const diff2 = x.w * (weights[z] - weights[x.out]);
      if (Math.abs(gap + diff2) < error) {
        best = x;
        off = diff2;
        error = Math.abs(gap + diff2);
      }
    }
    if (!best) break;
    best.out -= Math.sign(gap);
    best.locked = true;
    gap += off;
  }
  let changed = false;
  for (const x of items) {
    if (x.q !== x.out) changed = true;
    buf[x.p] = x.out;
  }
  return changed;
}
function point(koe2, trace2, a, { direction: direction2 = 1 } = {}) {
  const model = a.anticipation;
  for (let k = 0; k < trace2.length; k++) {
    let update = function(row, lag, elapsed, src2, depth) {
      if (lag < 18 || lag > 83 || elapsed < 10) return;
      const t = clamp2((80 - lag) / 10, 0, 7);
      const j = Math.floor(t), h = Math.min(j + 1, 7), f = t - j;
      const scale = gain2 * depth * direction2 / model.units;
      const delta = diff2[to][j].map((x, u) => {
        const one = x - (src2 < 0 ? 0 : diff2[src2][j][u]);
        const two = diff2[to][h][u] - (src2 < 0 ? 0 : diff2[src2][h][u]);
        return clamp2((one + f * (two - one)) * scale, -0.81, 0.81);
      });
      if (changeRow(koe2, row, a, delta)) touched.push(row);
    };
    const e = trace2[k];
    const stop = !!e.toward;
    const gain2 = stop ? e.toward.amount : e.lean;
    if (stop && gain2 && e.weak)
      throw Error("\u8A9E\u5C3E\u6BCD\u97F3\u304C\u77ED\u3044\u305F\u3081TOWARD\u3092\u9069\u7528\u3067\u304D\u307E\u305B\u3093");
    if (!gain2 && !stop || e.r === "#" || e.weak || !direction2) continue;
    if (!model) throw Error("\u5148\u56DE\u308A\u8868\u306E\u5165\u3063\u305F\u30D7\u30ED\u30D5\u30A1\u30A4\u30EB\u304C\u5FC5\u8981\u3067\u3059");
    const v = model.v.indexOf(a.phone(e.r)[1]);
    const to = destination(stop ? e.toward.g : e.next, a);
    const from = destination(e.donorNext, a);
    if (v < 0 || to < 0 || !stop && (from < 0 || to === from)) {
      if (stop) throw Error("\u3053\u306E\u7D44\u307F\u5408\u308F\u305B\u306B\u306FTOWARD\u3092\u4F7F\u3048\u307E\u305B\u3093");
      continue;
    }
    if (!gain2) continue;
    const [until, since] = model.steps[e.edge];
    const end = e.from + e.n;
    const diff2 = model.delta[v];
    const touched = [];
    for (let i = Math.max(e.from, end - 7); i < end; i++) {
      const offset = (end - 1 - i) * 10 * e.n0 / e.n;
      const depth = stop ? 0.84 : i === end - 1 ? 0.54 : 0.84;
      update(i, until + offset, since - offset, from, depth);
    }
    if (stop) {
      const tail = trace2[k + 1];
      if (!tail || tail.r !== "#" || tail.l !== e.r)
        throw Error("TOWARD\u306F\u53E5\u306E\u672B\u5C3E\u3060\u3051\u3067\u3059");
      const [last, duration] = model.steps[tail.edge];
      for (let j = 0; j < tail.n; j++) {
        const offset = (tail.n - 1 - j) * 10 * tail.n0 / tail.n;
        update(tail.from + j, last + offset, duration - offset, -1, 0.84);
      }
      if (!touched.length && e.toward.amount > 0 && e.level > 0)
        throw Error("\u3053\u306E\u8AAD\u307F\u3068\u901F\u3055\u3067\u306F\u52D5\u304B\u305B\u308B\u6BCD\u97F3\u533A\u9593\u304C\u3042\u308A\u307E\u305B\u3093");
    }
    if (touched.length) e.edited = touched;
  }
  return koe2;
}

// ../AKINA/v12/AKINA12/engine/pause.mjs
var norm = (x) => Math.hypot(...x);
function unit2(x) {
  const n = Math.max(1e-12, norm(x));
  return x.map((v) => v / n);
}
var mix2 = (a, b, w) => a.map((v, i) => v + w * (b[i] - v));
function direction(table, u) {
  const i = Math.floor(u);
  return unit2(mix2(table[i], table[Math.ceil(u)], u - i));
}
function level(table, u) {
  const i = Math.floor(u);
  return Math.exp((table[i] + (u - i) * (table[Math.ceil(u)] - table[i])) / 32);
}
function onset(c) {
  const key = c === "sh" ? "s" : c.replace(/(.)y$/, "$1");
  return ["", "k", "s", "n", "m", "r", "w", "h"].indexOf(key);
}
function aim(koe2, row, atlas, u, dest, amount) {
  const model = atlas.carry;
  const base2 = direction(model.any, u);
  const goal = direction(model.after[dest], u);
  const d = base2.map(
    (x, i) => amount * Math.log((goal[i] + 0.015) / (x + 0.015))
  );
  return changeRow(koe2, row, atlas, d);
}
function carry(koe2, curve, trace2, a, opt) {
  for (const [i, e] of trace2.entries()) {
    const p = e.comma;
    if (!p?.amount) continue;
    if (!a.carry || !a.anticipation) throw Error("\u3064\u306A\u304E\u306E\u6E2C\u5B9A\u8868\u304C\u3042\u308A\u307E\u305B\u3093");
    const t = e.from + e.n;
    const next = trace2[i + 1];
    if (e.r !== "#" || !next || next.l !== "#" || next.from !== t + p.gap)
      throw Error("\u8AAD\u70B9\u306E\u4F4D\u7F6E\u3092\u7279\u5B9A\u3067\u304D\u307E\u305B\u3093");
    const v = a.phone(e.l)[1];
    const index = "aiueo".indexOf(v);
    const length = Math.min(p.gap - 1, 15);
    if (length < 1 || e.level === 0 || index < 0) {
      p.skip = !length ? "\u77ED\u3044\u9593" : !e.level ? "\u7121\u97F3" : "\u64A5\u97F3\u307E\u305F\u306F\u4FC3\u97F3";
      continue;
    }
    const stop = t + 0.5 + a.anticipation.steps[e.edge][0] / 10 * (e.n / e.n0);
    const head = Math.max(e.from - 1, Math.floor(stop - 6));
    const src2 = curve.slice(head, Math.min(t, head + 5));
    const root = Math.sqrt(src2.reduce((s, x) => s + norm(x) ** 2, 0) / src2.length);
    if (!(root > 1e-6)) {
      p.skip = "\u8A9E\u5C3E\u306E\u5F37\u3055\u4E0D\u8DB3";
      continue;
    }
    const span = Math.max(t + length + 7 - stop, 4);
    const at = (k) => {
      const z = k + 0.5 - stop;
      return Math.max(0, Math.min(13, 3 + (z < 0 ? z / 2 : 10 * z / span)));
    };
    const table = a.carry.level[v] ?? a.carry.level.any;
    const volume = (k) => root * level(table, at(k));
    const tail = curve[t - 1];
    const start = unit2(tail);
    const first = volume(t - 1);
    const ext = [];
    for (let j = 0; j < length; j++) {
      const to = direction(a.carry.before[index], at(t + j));
      const dir = unit2(mix2(start, to, Math.min(1, (j + 1) / 3)));
      const want = volume(t + j);
      const near = norm(tail) * want / Math.max(1e-6, first);
      const w = Math.min(1, (j + 1) / (length + 1) * 2);
      const mag = Math.min(root * 0.72, near + w * (want - near));
      const fade = Math.sin(Math.min(1, (length - j) / 4) * Math.PI / 2);
      ext.push(dir.map((x) => x * mag * fade * p.amount));
    }
    const seed = (opt.seed ?? 1785) ^ Math.imul(e.edge + 1, 73244475);
    const tmp = emit(ext, a.centres, { ...opt, localRows: void 0, seed });
    const c = a.phone(next.r)[0];
    const dest = onset(c);
    let edits = 0;
    for (let j = 0; j < length; j++) {
      const k = t + j, off = 16 + 52 * k;
      if (koe2.subarray(off, off + 52).some(Boolean))
        throw Error("\u8AAD\u70B9\u3068\u767A\u58F0\u304C\u91CD\u306A\u3063\u3066\u3044\u307E\u3059");
      koe2.set(tmp.subarray(16 + j * 52, 68 + j * 52), off);
      const u = at(k);
      const amount = (opt.purpose ?? 1) * p.amount * Math.max(0, Math.min((u - 3) / 2, 1));
      if (dest >= 0 && amount && aim(koe2, k, a, u, dest, amount)) edits++;
    }
    Object.assign(p, { start: t, end: t + length, vowel: v, onset: c, edits });
  }
}

// ../AKINA/v12/AKINA12/engine/gestures.mjs
function compile(src2, atlas, params = {}) {
  const { curve, trace: trace2, localRows } = motion(src2, atlas, params);
  if (curve.length < 2 || curve.length > 15e3)
    throw new Error("\u5168\u9577\u304C\u7BC4\u56F2\u5916\u3067\u3059");
  const phaseReset = [];
  for (const e of trace2) if (e.tie) {
    const { left, right, span } = e.tie;
    phaseReset[e.from + left + right + span] = true;
  }
  const koe2 = emit(curve, atlas.centres, { ...params, localRows, phaseReset });
  carry(koe2, curve, trace2, atlas, params);
  point(koe2, trace2, atlas, params);
  return { koe: koe2, trace: trace2, rows: curve.length };
}

// ../AKINA/v12/AKINA12/engine/settings.json
var settings_default = {
  focus: 0.0,
  spread: 3,
  scale: 1.13,
  soft: 0.08,
  coherence: 0.34,
  tempo: 0.96,
  dispersion: 0.45,
  length: 0.3,
  center: 4,
  vc: 0,
  tail: 1.5,
  match: 1,
  link: 1,
  prefer: 0.6,
  articulate: 2.3,
  source: 5,
  fricative: 2.25,
  long: true,
  shape: 0.18
};

// ../AKINA/v12/AKINA12/playback/codec.mjs
var FS01_SR2 = 48e3;
var FS01_HOP2 = 480;
var FS01_WIN2 = 2 * FS01_HOP2;
var FS01_ATOMS2 = 24;
var FS01_RES_BANDS2 = 36;
var FS01_HEADER_BYTES2 = 16;
var FS01_ROW_BYTES2 = 132;
var FS01_ENC_FFT2 = 2048;
var TWO_PI2 = 2 * Math.PI;
var FS01_HANN2 = new Float64Array(FS01_WIN2);
var FS01_SQRT_HANN2 = new Float64Array(FS01_WIN2);
var FS01_T2 = new Float64Array(FS01_WIN2);
var hannSumSq2 = 0;
for (let n = 0; n < FS01_WIN2; n++) {
  const w = 0.5 - 0.5 * Math.cos(TWO_PI2 * n / FS01_WIN2);
  FS01_HANN2[n] = w;
  FS01_SQRT_HANN2[n] = Math.sqrt(w);
  FS01_T2[n] = (n - FS01_HOP2) / FS01_SR2;
  hannSumSq2 += w * w;
}
var HANN_POWER_NORM2 = 2 / (FS01_WIN2 * hannSumSq2);
var FS01_RES_EDGES2 = new Float64Array(FS01_RES_BANDS2 + 1);
for (let i = 0; i <= FS01_RES_BANDS2; i++) {
  FS01_RES_EDGES2[i] = 400 * Math.pow(30, i / 36) - 200;
}
var FS01_RES_BIN_RANGES2 = [];
for (let b = 0; b < FS01_RES_BANDS2; b++) {
  const lo = FS01_RES_EDGES2[b];
  const hi = FS01_RES_EDGES2[b + 1];
  const bins = [];
  for (let k = 0; k <= FS01_HOP2; k++) {
    const hz = k * FS01_SR2 / FS01_WIN2;
    if (hz >= lo && hz < hi) bins.push(k);
  }
  FS01_RES_BIN_RANGES2.push(Int32Array.from(bins));
}
function unpackFs01Level2(q) {
  return q > 0 ? Math.pow(10, (q - 210) / 40) : 0;
}
var M152 = 15;
var M642 = 64;
var TW960_COS2 = new Float64Array(M152 * M642);
var TW960_SIN2 = new Float64Array(M152 * M642);
for (let r = 0; r < M152; r++) {
  for (let c = 0; c < M642; c++) {
    const ang = TWO_PI2 * r * c / FS01_WIN2;
    TW960_COS2[r * M642 + c] = Math.cos(ang);
    TW960_SIN2[r * M642 + c] = Math.sin(ang);
  }
}
var W15_COS2 = new Float64Array(M152 * M152);
var W15_SIN2 = new Float64Array(M152 * M152);
for (let p = 0; p < M152; p++) {
  for (let q = 0; q < M152; q++) {
    const ang = TWO_PI2 * p * q / M152;
    W15_COS2[p * M152 + q] = Math.cos(ang);
    W15_SIN2[p * M152 + q] = Math.sin(ang);
  }
}
function parseFs01Bytes(buf) {
  const u8 = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  if (u8.byteLength < FS01_HEADER_BYTES2) {
    throw new Error("Truncated FS01 header");
  }
  const view = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  if (u8[0] !== 70 || u8[1] !== 83 || u8[2] !== 48 || u8[3] !== 49) {
    throw new Error("Invalid FS01 magic");
  }
  const sr = view.getUint32(4, true);
  const sampleCount = view.getUint32(8, true);
  const rowCount = view.getUint32(12, true);
  if (sr !== FS01_SR2 || sampleCount === 0 || rowCount !== Math.ceil(sampleCount / FS01_HOP2)) {
    throw new Error("Invalid FS01 header");
  }
  if (u8.byteLength !== FS01_HEADER_BYTES2 + rowCount * FS01_ROW_BYTES2) {
    throw new Error("Invalid FS01 payload size");
  }
  const rows = new Array(rowCount);
  for (let i = 0; i < rowCount; i++) {
    const off = FS01_HEADER_BYTES2 + i * FS01_ROW_BYTES2;
    const atoms = new Array(FS01_ATOMS2);
    for (let k = 0; k < FS01_ATOMS2; k++) {
      const freqQ = view.getUint16(off + k * 4, true);
      const magQ = u8[off + k * 4 + 2];
      const phQ = u8[off + k * 4 + 3];
      atoms[k] = {
        freqQ,
        magQ,
        phQ,
        freqHz: freqQ * 0.25,
        mag: unpackFs01Level2(magQ),
        phaseRad: phQ * TWO_PI2 / 256
      };
    }
    const resCodes = new Uint8Array(FS01_RES_BANDS2);
    const resLevels = new Float64Array(FS01_RES_BANDS2);
    for (let b = 0; b < FS01_RES_BANDS2; b++) {
      const q = u8[off + 96 + b];
      resCodes[b] = q;
      resLevels[b] = unpackFs01Level2(q);
    }
    rows[i] = { atoms, resCodes, resLevels };
  }
  return { sr, sampleCount, rowCount, rows };
}
var FS01_PERCEPT_W2 = new Float64Array(402);
for (let k = 0; k <= 401; k++) {
  const hz = k * FS01_SR2 / FS01_ENC_FFT2;
  FS01_PERCEPT_W2[k] = 1 + 2.2 * Math.min(1, Math.pow(hz / 2200, 1.15)) * (1 / (1 + Math.pow(hz / 7800, 2)));
}

// ../AKINA/v12/AKINA12/playback/spark.mjs
var TWO_PI3 = 2 * Math.PI;
var M153 = 15;
var M643 = 64;
var TW_C = new Float64Array(M153 * M643);
var TW_S = new Float64Array(M153 * M643);
for (let r = 0; r < M153; r++) {
  for (let c = 0; c < M643; c++) {
    const a = TWO_PI3 * r * c / FS01_WIN2;
    TW_C[r * M643 + c] = Math.cos(a);
    TW_S[r * M643 + c] = Math.sin(a);
  }
}
var W15_C = new Float64Array(M153 * M153);
var W15_S = new Float64Array(M153 * M153);
for (let p = 0; p < M153; p++) {
  for (let q = 0; q < M153; q++) {
    const a = TWO_PI3 * p * q / M153;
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
    const ang = TWO_PI3 / len;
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
  const midRe = new Float64Array(FS01_WIN2);
  const midIm = new Float64Array(FS01_WIN2);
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
function decodeFs01Sparkless(buf, options = {}) {
  const {
    residualScale = 0.85,
    glottalDepth = 0.58,
    seed = 108,
    atomsOnly = false,
    restartAfterRest = false,
    rowLocal = false
  } = options;
  const { sampleCount, rowCount, rows } = parseFs01Bytes(buf);
  const y2 = new Float64Array(rowCount * FS01_HOP2 + FS01_HOP2);
  const norm2 = new Float64Array(rowCount * FS01_HOP2 + FS01_HOP2);
  let rng = makeXoshiro(seed);
  let inPhrase = false;
  const specRe = new Float64Array(FS01_WIN2);
  const specIm = new Float64Array(FS01_WIN2);
  const resRe = new Float64Array(FS01_WIN2);
  const resIm = new Float64Array(FS01_WIN2);
  const toneBuf = new Float64Array(FS01_WIN2);
  for (let i = 0; i < rowCount; i++) {
    const row = rows[i];
    if (rowLocal && row.atoms.some((a) => a.freqQ)) {
      let h = (2166136261 ^ seed) >>> 0;
      for (const atom of row.atoms) {
        h = Math.imul(h ^ atom.freqQ, 16777619);
        h = Math.imul(h ^ atom.phQ, 16777619);
      }
      rng = makeXoshiro(h);
      inPhrase = true;
    } else if (restartAfterRest) {
      if (row.atoms.every((a) => !a.magQ || !a.freqQ) && row.resLevels.every((v) => !v)) {
        inPhrase = false;
      } else if (!inPhrase) {
        rng = makeXoshiro(seed);
        for (const bins of FS01_RES_BIN_RANGES2)
          for (let j = 0; j < 4 * bins.length; j++) rng();
        inPhrase = true;
      }
    }
    toneBuf.fill(0);
    let h1Atom = null;
    let totalAtomPow = 0;
    for (let k = 0; k < FS01_ATOMS2; k++) {
      const a = row.atoms[k];
      if (a.magQ === 0 || a.freqQ === 0) continue;
      totalAtomPow += 0.5 * a.mag * a.mag;
      if (a.freqHz >= 85 && a.freqHz <= 380 && (!h1Atom || a.mag > h1Atom.mag)) {
        h1Atom = a;
      }
      const amp = a.mag;
      const omega = TWO_PI3 * a.freqHz;
      const step = omega / FS01_SR2;
      const cStep = Math.cos(step);
      const sStep = Math.sin(step);
      const phi0 = omega * FS01_T2[0] + a.phaseRad;
      let c = Math.cos(phi0);
      let s = Math.sin(phi0);
      for (let n = 0; n < FS01_WIN2; n++) {
        toneBuf[n] += amp * c;
        const nc = c * cStep - s * sStep;
        s = s * cStep + c * sStep;
        c = nc;
      }
    }
    let hasRes = false;
    if (!atomsOnly && residualScale > 0) {
      specRe.fill(0);
      specIm.fill(0);
      for (let b = 0; b < FS01_RES_BANDS2; b++) {
        const bins = FS01_RES_BIN_RANGES2[b];
        const lvl = row.resLevels[b] * residualScale;
        const gain2 = (lvl > 0 && bins.length > 0) ? lvl * FS01_WIN2 / Math.sqrt(2 * bins.length) : 0;
        if (gain2 > 0) hasRes = true;
        for (let j = 0; j < bins.length; j++) {
          const ang = TWO_PI3 * rng();
          if (gain2 > 0) {
            const k = bins[j];
            const re = gain2 * Math.cos(ang);
            const im = gain2 * Math.sin(ang);
            specRe[k] = re;
            specIm[k] = im;
            if (k > 0 && k < FS01_HOP2) {
              specRe[FS01_WIN2 - k] = re;
              specIm[FS01_WIN2 - k] = -im;
            }
          }
        }
      }
      if (hasRes) {
        ifft960(specRe, specIm, resRe, resIm);
        const voicedRatio = h1Atom ? 0.5 * h1Atom.mag * h1Atom.mag / Math.max(1e-12, totalAtomPow) : 0;
        if (glottalDepth > 0 && h1Atom && h1Atom.mag > 8e-3 && voicedRatio > 0.12) {
          const d = glottalDepth * Math.min(1, (voicedRatio - 0.12) / 0.25);
          const rmsInv = 1 / Math.sqrt(
            (1 - d) * (1 - d) + 0.75 * (1 - d) * d + 35 / 128 * d * d
          );
          const omega = TWO_PI3 * h1Atom.freqHz;
          const step = omega / FS01_SR2;
          const cStep = Math.cos(step);
          const sStep = Math.sin(step);
          const phi0 = omega * FS01_T2[0] + h1Atom.phaseRad;
          let c = Math.cos(phi0);
          let s = Math.sin(phi0);
          for (let n = 0; n < FS01_WIN2; n++) {
            const u = 0.5 + 0.5 * c;
            resRe[n] *= (1 - d + d * u * u) * rmsInv;
            const nc = c * cStep - s * sStep;
            s = s * cStep + c * sStep;
            c = nc;
          }
        }
      }
    }
    const base2 = i * FS01_HOP2;
    for (let n = 0; n < FS01_WIN2; n++) {
      y2[base2 + n] += toneBuf[n] * FS01_HANN2[n] + (hasRes ? resRe[n] * FS01_SQRT_HANN2[n] : 0);
      norm2[base2 + n] += FS01_HANN2[n];
    }
  }
  const padFront = FS01_HOP2 >> 1;
  const out2 = new Float32Array(sampleCount);
  for (let i = 0; i < sampleCount; i++) {
    const idx = padFront + i;
    out2[i] = y2[idx] / Math.max(norm2[idx], 0.5);
  }
  return out2;
}

// directV.mjs
var import_strict3 = __toESM(require("node:assert/strict"), 1);
var import_node_fs = __toESM(require("node:fs"), 1);
var import_node_path = __toESM(require("node:path"), 1);
var import_node_os = __toESM(require("node:os"), 1);
// Station voice. The Japanese articulation planner supplies moving centres.
var voice = {
  pitchHz: 305, accentHz: 60, fallHz: 48, periodicShare: .97,
  // Moving ridges: [bandwidth Hz, relative amplitude].
  widths: [95, 135, 220],
  levels: [1, 0.72, 0.31],
  alpha: 1.15,
  alpha3: 1.3,
  loudness: { a: 1, i: 0.86, u: 0.72, e: 1, o: 0.82, N: 0.58, cl: 0 },
  air: [[4500, 550, 0.22], [6600, 800, 0.18]],
  airShare: { a: 0.38, i: 0.48, u: 0.30, e: 0.40, o: 0.18, N: 0.14 },
  hiss: { s: 6200, z: 6000, ts: 6400, sh: 4600, ch: 4400, j: 4400, f: 3600, k: 2900, t: 4600, p: 1700, h: 2700 },
  airLevel: 0.088,
  frictionLevel: 0.10
};
var centres = Array.from({ length: 52 }, (_, i) => 950 * Math.expm1(i * Math.log1p(12e3 / 950) / 51));
const hzToErbD = (hz) => 21.4 * Math.log10(1 + 0.00437 * Math.max(0, hz));
const clampD = (x, lo, hi) => (x < lo ? lo : x > hi ? hi : x);
const softMaxD = (a, b, k = 55) => 0.5 * (a + b + Math.sqrt((a - b) * (a - b) + k * k));

function shape(peaks, level2) {
  const row = centres.map((f) => peaks.reduce((sum2, [hz, width, height]) => {
    const x = (f - hz) / width;
    return sum2 + height * Math.exp(-0.5 * x * x);
  }, 0));
  const scale = 0.055 * level2 / (Math.hypot(...row) || 1);
  return row.map((v) => v * scale);
}

// Demon-resolver ERB pole-zero vocal tract + continuous glottal slope (-8.2 dB/oct) + Sundberg F0-F1 tracking + living wisp micro-motion
function shapeDemonVoiced(f0, F1in, F2in, F3in, G1scale, level2, tSec, uMora, tailAmt, isNasal, smile) {
  const wA = 0.6 * Math.sin(6.2831853 * 1.25 * tSec + 0.7) + 0.4 * Math.sin(6.2831853 * 2.6 * tSec + 2.1);
  const wB = 0.6 * Math.sin(6.2831853 * 1.65 * tSec + 1.4) + 0.4 * Math.sin(6.2831853 * 3.5 * tSec + 3.9);
  const wC = 0.6 * Math.sin(6.2831853 * 2.15 * tSec + 2.8) + 0.4 * Math.sin(6.2831853 * 4.4 * tSec + 0.5);
  const wispLift = clampD(0.5 + 0.25 * wA, 0, 1);

  let effF1 = clampD(F1in + 7 * wA, 220, 1050);
  let effF2 = clampD(F2in * (1 + 0.055 * smile) + 26 * wB, 720, 3150);
  let effF3 = clampD(F3in * (1 + 0.045 * smile) + 40 * wC, 2100, 3950);
  const effF4 = clampD(4050 + 50 * wA - 35 * wC, 3650, 4750);

  let g1Boost = 0;
  if (f0 > 250) {
    const f1Floor = 1.07 * f0 + 24;
    if (f1Floor > effF1 * 0.82) {
      effF1 = softMaxD(effF1, f1Floor, 55);
      effF2 = softMaxD(effF2, effF1 + 330, 75);
      g1Boost = Math.min(3.5, 2.8 * Math.log2(Math.max(1, effF1 / Math.max(180, F1in))));
    }
  }

  const e1 = hzToErbD(clampD(effF1, 175, 1450));
  const e2 = hzToErbD(clampD(effF2, 520, 3350));
  const e3 = hzToErbD(clampD(Math.max(effF2 + 280, effF3), 1650, 4150));
  const e4 = hzToErbD(clampD(Math.max(effF3 + 380, effF4), 2900, 4850));

  const bw1 = 1.28 * (1 + 0.05 * wA);
  const bw2 = 1.32 * (1 + 0.06 * wB);
  const bw3 = 1.58 * (1 + 0.06 * wC);
  const G1 = (13.2 + g1Boost) * clampD(G1scale, 0.35, 1.35);
  const G2 = isNasal ? 4.5 : 15.2 + 2.5 * smile;
  const G3 = isNasal ? 3.5 : 8.8 + 1.2 * wispLift + 3.5 * smile;

  const row = centres.map((f) => {
    if (f < 80) return 0;
    const r = f / Math.max(80, f0);
    const erbH = hzToErbD(f);
    const oct = Math.log2(Math.max(1, r));
    const h1Warm = 3.8 * Math.exp(-0.5 * Math.pow((r - 1.0) / 0.32, 2));
    const subF1 = effF1 > 460 && f < effF1 * 0.72
      ? -clampD((effF1 - 460) * 0.011, 0, 3.8) * (1 - f / (effF1 * 0.72))
      : 0;
    const hiCut = -6.0 * clampD((f - 3000) / 1500, 0, 1) - 18.0 * clampD((f - 4400) / 1600, 0, 1);
    const glottalDb = -10.5 - 6.4 * oct + h1Warm + subF1 + hiCut;

    const p1 = G1 * Math.exp(-0.5 * Math.pow((erbH - e1) / bw1, 2));
    const p2 = G2 * Math.exp(-0.5 * Math.pow((erbH - e2) / bw2, 2)) * clampD((4900 - f) / 1500, 0.25, 1);
    const p3 = G3 * Math.exp(-0.5 * Math.pow((erbH - e3) / bw3, 2)) * clampD((5400 - f) / 1500, 0.12, 1);
    const p4 = 4.0 * Math.exp(-0.5 * Math.pow((erbH - e4) / 1.9, 2)) * clampD((5800 - f) / 1600, 0.06, 1);

    const mid12 = 0.5 * (e1 + e2), sep12 = Math.max(0.5, e2 - e1);
    const v12 = -clampD((sep12 - 2.4) * 1.35, 0, 5.2) * Math.exp(-0.5 * Math.pow((erbH - mid12) / Math.max(1.1, 0.34 * sep12), 2));
    const mid23 = 0.5 * (e2 + e3), sep23 = Math.max(0.5, e3 - e2);
    const v23 = -clampD((sep23 - 2.2) * 1.25, 0, 4.8) * Math.exp(-0.5 * Math.pow((erbH - mid23) / Math.max(1.1, 0.34 * sep23), 2));

    const nasalTerm = isNasal
      ? 6.5 * Math.exp(-0.5 * Math.pow((erbH - hzToErbD(270)) / 1.45, 2)) - 12.0 * Math.exp(-0.5 * Math.pow((erbH - hzToErbD(1280)) / 2.5, 2))
      : 0;

    let lin = Math.pow(10, (glottalDb + p1 + p2 + p3 + p4 + v12 + v23 + nasalTerm) / 20);
    // Demon-resolver rising & swaying smoke-wisp filaments (3.0-7.6 kHz, 揺れながら登るたなびき)
    if (f > 2100 && !isNasal) {
      const jawOpen = clampD((effF1 - 320) / 520, 0, 1);
      const tongueFront = clampD((effF2 - 960) / 1850, 0, 1);
      const sylRise = Math.pow(clampD(uMora, 0, 1), 0.85);
      const sylArch = Math.sin(Math.PI * clampD(uMora, 0.04, 0.96));
      const wispPresence = clampD(0.24 + 0.30 * tongueFront + 0.16 * jawOpen + 0.28 * sylArch + 0.20 * wA - 0.70 * tailAmt, 0, 1);
      const plumeCeil = clampD(3600 + 1100 * tongueFront + 600 * jawOpen + 900 * sylRise + 520 * wA - 1400 * tailAmt, 2400, 7200);
      const c1 = clampD(Math.max(2550, effF2 * 1.15) + 140 * wB, 2450, 3700);
      const c2 = clampD(effF3 * 1.08 + 200 * wC, 2900, 5100);
      const c3 = clampD(4200 + 1650 * sylRise + 640 * wA + 420 * tongueFront - 340 * wB, 3800, 7500);
      const fn = Math.log2(Math.max(1, f / 1000));
      const diagSwirl = 3.2 * Math.sin(6.2831853 * (1.05 * tSec - 1.65 * fn) + 1.1) + 2.2 * Math.sin(6.2831853 * (1.75 * tSec - 2.45 * fn) + 2.7);
      const f1W = (10.5 + 2.0 * wA) * Math.exp(-0.5 * Math.pow((f - c1) / (220 + 60 * (0.5 + 0.5 * wA)), 2));
      const f2W = (11.5 + 2.2 * wC) * Math.exp(-0.5 * Math.pow((f - c2) / (280 + 85 * (0.5 - 0.5 * wB)), 2));
      const tendril = (5.2 + 8.5 * wispPresence) * Math.exp(-0.5 * Math.pow((f - c3) / (340 + 110 * (0.5 + 0.5 * wC)), 2))
        + (1.2 + 5.2 * Math.pow(wispPresence, 1.4)) * Math.exp(-0.5 * Math.pow((f - (6200 + 850 * sylRise + 460 * wC)) / 1050, 2));
      const val1 = -8.0 * Math.exp(-0.5 * Math.pow((f - 0.5 * (c1 + c2)) / 220, 2));
      const val2 = -6.0 * Math.exp(-0.5 * Math.pow((f - 0.5 * (c2 + c3)) / 360, 2));
      const loC = -36 * clampD((2450 - f) / 1200, 0, 1);
      const hiC = -(20 - 7.0 * wispPresence) * clampD((f - plumeCeil) / 3200, 0, 1);
      const nyq = -26 * clampD((f - 7600) / 2800, 0, 1);
      const wispDb = -41.5 + f1W + f2W + tendril + val1 + val2 + diagSwirl + loC + hiC + nyq - 16 * tailAmt * clampD((f - 1800) / 2200, 0, 1);
      lin += Math.pow(10, wispDb / 20);
    }
    return lin;
  });
  const scale = 0.055 * level2 / (Math.hypot(...row) || 1);
  return row.map((v) => v * scale);
}
var articulation = { CDUR: { "": 0, k: 70, g: 50, s: 100, z: 70, sh: 100, j: 70, t: 60, d: 40, ch: 80, ts: 80, n: 50, h: 70, f: 70, m: 50, y: 60, r: 25, w: 55, b: 40, p: 70 }, T: 20, Tvc: 30, Tvv: 40, Tpal: 40, smooth: 25, rate: 1.12, fin: 1.22 };
function grammar(src2, phones2, profile, params, style = articulation) {
  const phonation = [];
  const curve = [], trace2 = [];
  const silence = centres.map(() => 0);
  const rest = (n) => {
    for (let i = 0; i < n; i++) curve.push(silence);
  };
  rest(5);
  for (const op of parse(src2, phones2)) {
    if (op.op === "rest") {
      rest(op.n);
      continue;
    }
    const p = tracksFromKana(op.g.join(""), 0.04, 0.08, { ...style, alpha: profile.alpha, alpha3: profile.alpha3, rate: style.rate * op.rate });
    if (p.moras.length !== op.g.length) throw Error("Mora mismatch");
    const origin = curve.length;
    let last = 0;
    for (const [i2, m] of p.moras.entries()) {
      const centre = Math.max(last + 2, Math.round((m.b + m.e) * 50));
      trace2.push({ r: op.g[i2], from: origin + last, n: centre - last });
      last = centre;
    }
    let i = 0;
    for (let t = 0; t < p.n; t += 2) {
      const time = (t + 1) / 200;
      while (i + 1 < p.moras.length && time > p.moras[i].e) i++;
      const m = p.moras[i], v = phones2[op.g[i]][1];
      // Smooth only inside a voiced interval. Fricatives, rests, devoiced
      // vowels and geminate closures have no pitch of their own.
      const voiced = j => j>=0 && j<p.n && p.voiced[j];
      const voicedHere = voiced(t) && v !== "cl";
      const x = i + (time-m.a)/Math.max(.01,m.e-m.a);
      const end = Math.max(0,1-(p.moras.at(-1).e-time)/.19);
      const asking = /[?？]$/.test(src2.trim()) && op.g.at(-1)==="カ";
      const baseHz = profile.pitchHz + profile.accentHz*Math.exp(-(((x-1.65)/1.65)**2))
        + 12*Math.sin(1.34*x) - Math.min(33,2.4*x) + (asking?52:-profile.fallHz)*end*end;
      // Organic human laryngeal micro-vibrato (5.1 Hz) + slow breath-pressure drift (1.6 / 2.8 Hz)
      const vibEnv = 0.55 + 0.45 * Math.sin(6.2831853 * 0.85 * time + 0.4);
      const microPitch = 1
        + 0.0044 * vibEnv * Math.sin(6.2831853 * 5.15 * time + 0.9)
        + 0.0038 * Math.sin(6.2831853 * 1.63 * time + 2.1)
        + 0.0022 * Math.sin(6.2831853 * 2.87 * time + 0.3);
      const hz = baseHz * microPitch;
      const edgeEnv = voicedHere ? (.40+.20*voiced(t-2)+.20*voiced(t+2)+.10*voiced(t-4)+.10*voiced(t+4)) : 0;
      const share = voicedHere ? profile.periodicShare : 0;
      const air = (profile.airShare[v] || 0)*(1-.30*share);
      const airPeaks = profile.air.map(([f, w, x]) => [f, w, x * air * profile.airLevel]);
      const shimmerDb = 0.42 * Math.sin(6.2831853 * 3.7 * time + 1.2) + 0.28 * Math.sin(6.2831853 * 6.3 * time + 0.5);
      const inConsBand = p.bands.some(([a, b]) => time >= a - 0.015 && time <= b + 0.015);
      const lvl = (profile.loudness[v] || 0) * 10 ** ((p.loud[t] + shimmerDb) / 20) * (voicedHere ? (0.35 + 0.65 * edgeEnv) : 1);
      phonation[curve.length] = {hz,share};
      // Lift oral resonance through the vowel, easing out before the next mora.
      const progress = clampD((time - m.b) / Math.max(.02, m.e - m.b), 0, 1);
      const smile = voicedHere && !inConsBand && v !== "N"
        ? Math.sin(Math.PI * progress) ** 2 * edgeEnv
        : 0;
      const oral = voicedHere
        ? shapeDemonVoiced(hz, p.F1[t], p.F2[t], p.F3[t], p.G1[t], lvl, time, progress, end, v === "N", smile)
        : (inConsBand
            ? shape([
                [p.F1[t], profile.widths[0] * 1.12, profile.levels[0] * p.G1[t] * 0.35],
                [p.F2[t], profile.widths[1] * 1.16, profile.levels[1] * 0.42],
                [p.F3[t], profile.widths[2] * 1.10, profile.levels[2] * 0.22],
                ...airPeaks
              ], lvl * 0.45)
            : centres.map(() => 0));
      for (const [a, b, hz, gain2] of p.bands) {
        const distance = Math.max(a - time, time - b, 0);
        if (distance > 0.015) continue;
        // Keep short releases intact. Sustained frication follows the
        // constriction and opens into the next vowel as the constriction releases.
        const sustained = b-a >= .045;
        const u = Math.max(0, Math.min(1, (time-a)/Math.max(.005,b-a)));
        const turn = sustained ? Math.sin(Math.PI*u)**2 : 0;
        const release = Math.tanh((u-.5)*(b-a)/.011);
        const edge = Math.exp(-((distance / .008) ** 2));
        const centre = profile.hiss[m.c] || hz;
        const aim = Math.max(-1, Math.min(1, (p.F2[t]-1600)/1200));
        // The upper ridge keeps the consonant identity. Move a lower
        // resonance through the constriction towards the vowel tract.
        const lower = Math.min(centre*.76, 3400+p.F2[t]*.68);
        // Drive sustained frication from the local breath budget. Look
        // across the release for the vowel level, not the closure minimum.
        const endFrame = Math.min(p.n-1,Math.round(b*200));
        const drive = Math.max(...p.loud.slice(Math.max(0,endFrame-8),endFrame+18));
        const pressure = (.42 + .30*10**(drive/20)) * (sustained ? .85 : 1);
        const hiss = shape([[centre, 1000, 1], [hz, 730, .78],
          [lower + 1250*release + 350*aim, 680, turn]],
          gain2 * profile.frictionLevel * edge * pressure);
        const carry = (p.voiced[t] ? .88 : .19) + .08*turn;
        for (let k = 0; k < oral.length; k++) oral[k] = oral[k]*carry + hiss[k];
      }
      curve.push(oral.map((x) => x * op.level));
    }
  }
  rest(5);
  return { koe: emit(curve, centres, { ...params, focus: 0.16, phonation }), trace: trace2 };
}
var base = process.env.AKINA_ATLAS || import_node_path.default.join(import_node_os.default.homedir(), ".config", "akina", "voice");
var local = !!process.env.AKINA_ATLAS || import_node_fs.default.existsSync(base + ".json") || import_node_fs.default.existsSync(base + ".env");
var phones = { "\u30A2": ["", "a"], "\u30F3": ["", "N"], "\u30C3": ["", "cl"], "\u30AB": ["k", "a"], "\u30AD": ["k", "i"], "\u30AF": ["k", "u"], "\u30B1": ["k", "e"], "\u30B3": ["k", "o"], "\u30A4": ["", "i"], "\u30A8": ["", "e"], "\u30A6": ["", "u"], "\u30AA": ["", "o"], "\u30B5": ["s", "a"], "\u30B7": ["sh", "i"], "\u30B9": ["s", "u"], "\u30BB": ["s", "e"], "\u30BD": ["s", "o"], "\u30BF": ["t", "a"], "\u30C1": ["ch", "i"], "\u30C4": ["ts", "u"], "\u30C6": ["t", "e"], "\u30C8": ["t", "o"], "\u30CA": ["n", "a"], "\u30CB": ["n", "i"], "\u30CC": ["n", "u"], "\u30CD": ["n", "e"], "\u30CE": ["n", "o"], "\u30CF": ["h", "a"], "\u30EF": ["w", "a"], "\u30D2": ["h", "i"], "\u30D5": ["f", "u"], "\u30D8": ["h", "e"], "\u30DB": ["h", "o"], "\u30DE": ["m", "a"], "\u30DF": ["m", "i"], "\u30E0": ["m", "u"], "\u30E1": ["m", "e"], "\u30E2": ["m", "o"], "\u30E4": ["y", "a"], "\u30E6": ["y", "u"], "\u30E8": ["y", "o"], "\u30E9": ["r", "a"], "\u30EA": ["r", "i"], "\u30EB": ["r", "u"], "\u30EC": ["r", "e"], "\u30ED": ["r", "o"], "\u30AC": ["g", "a"], "\u30AE": ["g", "i"], "\u30B0": ["g", "u"], "\u30B2": ["g", "e"], "\u30B4": ["g", "o"], "\u30B6": ["z", "a"], "\u30B8": ["j", "i"], "\u30BA": ["z", "u"], "\u30BC": ["z", "e"], "\u30BE": ["z", "o"], "\u30C0": ["d", "a"], "\u30C7": ["d", "e"], "\u30C9": ["d", "o"], "\u30D0": ["b", "a"], "\u30D3": ["b", "i"], "\u30D6": ["b", "u"], "\u30D9": ["b", "e"], "\u30DC": ["b", "o"], "\u30D1": ["p", "a"], "\u30D4": ["p", "i"], "\u30D7": ["p", "u"], "\u30DA": ["p", "e"], "\u30DD": ["p", "o"], "\u30F4": ["b", "u"], "\u30AD\u30E3": ["k", "a"], "\u30AD\u30E5": ["k", "u"], "\u30AD\u30E7": ["k", "o"], "\u30AE\u30E3": ["g", "a"], "\u30AE\u30E5": ["g", "u"], "\u30AE\u30E7": ["g", "o"], "\u30B7\u30E3": ["sh", "a"], "\u30B7\u30E5": ["sh", "u"], "\u30B7\u30E7": ["sh", "o"], "\u30B8\u30E3": ["j", "a"], "\u30B8\u30E5": ["j", "u"], "\u30B8\u30E7": ["j", "o"], "\u30C1\u30E3": ["ch", "a"], "\u30C1\u30E5": ["ch", "u"], "\u30C1\u30E7": ["ch", "o"], "\u30CB\u30E3": ["n", "a"], "\u30CB\u30E5": ["n", "u"], "\u30CB\u30E7": ["n", "o"], "\u30D2\u30E3": ["h", "a"], "\u30D2\u30E5": ["h", "u"], "\u30D2\u30E7": ["h", "o"], "\u30D3\u30E3": ["b", "a"], "\u30D3\u30E5": ["b", "u"], "\u30D3\u30E7": ["b", "o"], "\u30D4\u30E3": ["p", "a"], "\u30D4\u30E5": ["p", "u"], "\u30D4\u30E7": ["p", "o"], "\u30DF\u30E3": ["m", "a"], "\u30DF\u30E5": ["m", "u"], "\u30DF\u30E7": ["m", "o"], "\u30EA\u30E3": ["r", "a"], "\u30EA\u30E5": ["r", "u"], "\u30EA\u30E7": ["r", "o"], "\u30D5\u30A1": ["f", "a"], "\u30D5\u30A3": ["f", "i"], "\u30D5\u30A7": ["f", "e"], "\u30D5\u30A9": ["f", "o"], "\u30C6\u30A3": ["t", "i"], "\u30C7\u30A3": ["d", "i"], "\u30C8\u30A5": ["t", "u"], "\u30C9\u30A5": ["d", "u"], "\u30A6\u30A3": ["w", "i"], "\u30A6\u30A7": ["w", "e"], "\u30A6\u30A9": ["w", "o"], "\u30B7\u30A7": ["sh", "e"], "\u30B8\u30A7": ["j", "e"], "\u30C1\u30A7": ["ch", "e"], "\u30C4\u30A1": ["ts", "a"], "\u30C4\u30A3": ["ts", "i"], "\u30C4\u30A7": ["ts", "e"], "\u30C4\u30A9": ["ts", "o"] };
var line = process.argv[2].replace(/[…・　 ]+/gu, "\u3001").replace(/^[、。！？,.!?]+/u, "");
(0, import_strict3.default)(/^[ぁ-ゖァ-ヴー、。！？,.!?]+$/u.test(line));
var src = "AKINA 0.12\nGAP 5\nSAY " + line;
var { koe, trace } = local ? compile(src, indexAtlas(JSON.parse(import_node_fs.default.readFileSync(base + ".json", "utf8")), import_node_fs.default.readFileSync(base + ".env")), settings_default) : grammar(src, phones, voice, settings_default);
var y = decodeFs01Sparkless(koe, { restartAfterRest: true, rowLocal: false });
var marks = trace.filter((t) => t.r !== "#").flatMap((t) => [t.from, t.from + t.n]);
// Genesis 01. Keep the original compiler available when the local bank is offline.
function genesisPacket(reading, count) {
  if (process.env.NUKUMI_GENESIS === "0" || !count) return null;
  const fs = require("fs"), home = require("os").homedir();
  const dir = home + "/.local/share/nukumi-genesis";
  const script = dir + (fs.existsSync(dir+"/current/join.ready") && !fs.existsSync(dir+"/join.off") ? "/current/station2.py" : "/current/station.py");
  if (!fs.existsSync(dir+"/current/credit.txt") || !fs.existsSync(script) || fs.existsSync(dir + "/off")) return null;
  const job = require("child_process").spawnSync(
    home + "/ttslabo_live_deploy/venv/bin/python", ["-B",script],
    { input:reading, timeout:5000, killSignal:"SIGKILL", maxBuffer:16*1024*1024,
      env:{...process.env,PATH:"/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin"} });
  const stamp = (state) => {
    try { fs.writeFileSync(dir+"/"+state+".stamp", String(Date.now()), {mode:0o600}); } catch {}
  };
  const buf = job.stdout, head = 4+8*count;
  if (job.status !== 0 || !buf || buf.length<=head || buf.readUInt32LE(0)!==count*2
      || (buf.length-head)%960) { stamp("fallback"); return null; }
  let prev = 0;
  for(let i=0;i<count;i++){
    const a=buf.readUInt32LE(4+i*8), b=buf.readUInt32LE(8+i*8);
    if(a<prev || b<=a || b>=(buf.length-head)/960) return null;
    prev=b;
  }
  const metric = /(?:^|\n)JOIN (\d+) (\d+) (\d+) (\d+)\s*$/.exec(String(job.stderr));
  if (metric && +metric[3]) process.stderr.write(metric.slice(1,3).join(" ")+" ");
  stamp("render");
  return buf;
}
const packet = genesisPacket(line,marks.length/2);
if(packet) {
  process.stderr.write("GENESIS01");
  process.stdout.write(packet);
} else {
var out = Buffer.alloc(4 + 4 * marks.length + 2 * y.length);
out.writeUInt32LE(marks.length);
marks.forEach((t, i) => out.writeUInt32LE(t, 4 + 4 * i));
var peak = 0;
var sum = 0;
for (const x of y) {
  peak = Math.max(peak, Math.abs(x));
  sum += x * x;
}
(0, import_strict3.default)(Number.isFinite(sum) && peak > 1e-5);
var gain = Math.min(0.82 / peak, 0.063 / Math.sqrt(sum / y.length));
var rfSeed = 20261217 >>> 0, rfLp = 0;
for (let i = 0; i < y.length; i++) {
  rfSeed = (Math.imul(rfSeed, 1664525) + 1013904223) >>> 0;
  const wn = (rfSeed / 4294967296 - 0.5) * 2;
  rfLp += 0.08 * (wn - rfLp);
  const s = y[i] * gain + rfLp * 0.0022; // ~-55 dB warm room air (zero digital vacuum, zero audible hiss)
  const cl = s > 0.98 ? 0.98 : s < -0.98 ? -0.98 : s;
  out.writeInt16LE(Math.round(cl * 32767), 4 + 4 * marks.length + 2 * i);
}
process.stdout.write(out);

}
