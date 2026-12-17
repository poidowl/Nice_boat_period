/* TTS-LABO AKINA 0.12, procedural whisper grammar, FS01 + Sparkless.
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
var FS01_ATOMS = 10;
var FS01_RES_BANDS = 12;
var FS01_HEADER_BYTES = 16;
var FS01_ROW_BYTES = 52;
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
  FS01_RES_EDGES[i] = 400 * Math.pow(30, i / 12) - 200;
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
      buf[off + 40 + b] = lvl > 0 ? packFs01Level(lvl) : 0;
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
  const levels = Array(12);
  for (let j = 0; j < 12; j++) {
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
  phaseReset
} = {}) {
  let uniform = stream(seed);
  let inPhrase = false;
  const spectrum = bank(centres2);
  const rows = [];
  for (let t = 0; t < curve.length; t++) {
    const r = curve[t];
    if (r.every((x) => x === 0)) {
      rows.push({ atoms: [], resLevels: Array(12).fill(0) });
      inPhrase = false;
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
    const peaks = [];
    for (let k = 2; k <= ceiling; k++) {
      const u = -Math.log(uniform());
      const w = 0.72 + 0.28 * Math.min(1, k / 33) + 0.23 * Math.exp(-Math.pow((k - 68) / 50, 2));
      peaks.push({ k, s: z[k] * Math.pow(u, dispersion) * w * w });
    }
    peaks.sort((a, b) => b.s - a.s);
    const atoms = [], occupied = /* @__PURE__ */ new Set();
    if (detail > 0)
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
    for (let j = atoms.length; j < 10; j++) {
      uniform();
      uniform();
    }
    const resLevels = residual(z).map((x) => x * scale * air);
    rows.push({ atoms, resLevels });
  }
  return buildFs01Bytes(rows);
}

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
      const unit4 = route[i + j];
      unit4.prior = unit4.e.edge;
      unit4.schedule = unit4.e.len;
      unit4.e = best[j];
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
  focus: 0.16,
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
var FS01_ATOMS2 = 10;
var FS01_RES_BANDS2 = 12;
var FS01_HEADER_BYTES2 = 16;
var FS01_ROW_BYTES2 = 52;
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
  FS01_RES_EDGES2[i] = 400 * Math.pow(30, i / 12) - 200;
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
      const q = u8[off + 40 + b];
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
        const gain2 = lvl > 0 ? lvl * FS01_WIN2 / Math.sqrt(2 * bins.length) : 0;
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

// rulehost.mjs
var import_strict3 = __toESM(require("node:assert/strict"), 1);
var import_node_fs = __toESM(require("node:fs"), 1);
var import_node_path = __toESM(require("node:path"), 1);
var import_node_os = __toESM(require("node:os"), 1);
// Ridges: [centre Hz, width Hz, relative amplitude]. Shared air follows each vowel.
var voice = {
  ridges: {
    a: [[1e3, 155, 1], [1700, 175, 0.68], [3900, 350, 0.43]],
    i: [[490, 110, 0.58], [3040, 200, 0.46], [3940, 260, 1], [5450, 450, 0.46]],
    u: [[575, 120, 0.85], [900, 135, 0.34], [1800, 195, 0.69], [3400, 330, 0.32]],
    e: [[790, 175, 0.8], [2640, 190, 0.78], [3790, 260, 1]],
    o: [[730, 135, 1], [1120, 145, 0.88], [3100, 260, 0.16]],
    N: [[390, 140, 0.48], [730, 135, 1], [1650, 190, 0.36], [4200, 280, 0.25]]
  },
  loudness: { a: 1, i: 0.86, u: 0.72, e: 1, o: 0.82, N: 0.58, cl: 0 },
  air: [[4800, 350, 0.54], [5600, 350, 0.36], [7800, 650, 0.32], [9900, 720, 0.23]],
  airShare: { a: 0.64, i: 0.9, u: 0.54, e: 0.7, o: 0.32, N: 0.26 },
  hiss: { s: 9400, z: 9e3, ts: 9600, sh: 7150, ch: 7100, j: 7e3, f: 5800 },
  advance: 0.22,
  release: 8
};
var centres = Array.from({ length: 52 }, (_, i) => 950 * Math.expm1(i * Math.log1p(12e3 / 950) / 51));
var unit3 = (x) => Math.max(0, Math.min(1, x));
function smooth2(x) {
  x = unit3(x);
  return x * x * (3 - 2 * x);
}
function shape(peaks, level2) {
  const row = centres.map((f) => peaks.reduce((sum2, [hz, width, height]) => sum2 + height * Math.exp(-0.5 * ((f - hz) / width) ** 2), 0));
  const scale = 0.055 * level2 / (Math.hypot(...row) || 1);
  return row.map((v) => v * scale);
}
var silence = centres.map(() => 0);
function blend(a, b, t) {
  return a.map((v, i) => v + (b[i] - v) * t);
}
function grammar(src2, phones2, profile, params) {
  const vowels2 = { cl: silence };
  for (const [v, p] of Object.entries(profile.ridges))
    vowels2[v] = shape([...p, ...profile.air.map(([f, w, x]) => [f, w, x * profile.airShare[v]])], profile.loudness[v]);
  const curve = [], trace2 = [];
  const rest = (n) => {
    for (let i = 0; i < n; i++) curve.push(silence);
  };
  rest(5);
  for (const op of parse(src2, phones2)) {
    if (op.op === "rest") {
      rest(op.n);
      continue;
    }
    let prior = silence, closed = false;
    for (const [i, g] of op.g.entries()) {
      const [c, v] = phones2[g], next = phones2[op.g[i + 1]]?.[0];
      const weak = /^[iu]$/.test(v) && /^(k|s|sh|t|ch|ts|h|f|p)$/.test(c) && /^(k|s|sh|t|ch|ts|h|f|p)$/.test(next);
      const target = vowels2[v].map((x) => x * (weak ? 0.22 : 1));
      const stop = /^(k|p|t|b|d|g|ch|ts)$/.test(c);
      const hiss = profile.hiss[c];
      const from = curve.length;
      const dur2 = v === "cl" ? 9 : v === "N" ? 9 : hiss ? 14 : c === "r" ? 10 : c ? 12 : 10;
      const n = Math.max(6, Math.round(dur2 / op.rate));
      const burst = shape([[c === "k" ? v === "i" ? 3550 : 2350 : c === "p" || c === "b" ? 1300 : 6600, 950, 1], [5100, 1800, 0.52]], /^[bdg]$/.test(c) ? 0.35 : 0.83);
      const friction = hiss ? shape([[hiss, 1250, 1], [hiss * 0.79, 850, 0.52]], c === "f" ? 0.74 : /^(sh|ch|j)$/.test(c) ? 1.55 : 1.18) : silence;
      const glide = g.length === 2 && "\u30E3\u30E5\u30E7".includes(g[1]);
      for (let j = 0; j < n; j++) {
        const t = (j + 0.5) / n;
        const reach = smooth2((t - 0.48 + profile.advance) / 0.68);
        const towards = glide ? blend(vowels2.i, target, smooth2((t - 0.58) / 0.4)) : target;
        let row;
        if (v === "cl") row = blend(prior, silence, smooth2(t / 0.35));
        else if (stop || hiss) {
          const cutoff = stop ? 0.32 : 0.43;
          const fire = stop ? closed ? 0.12 : 0.43 : 0.18;
          const opening = closed ? 0.36 : stop && hiss ? 0.67 : hiss ? 0.62 : 0.49;
          const lift = smooth2((t - opening) / (0.82 - opening));
          const air = hiss ? smooth2((t - fire) / 0.14) * (1 - smooth2((t - opening) / 0.18)) : Math.exp(-((t - fire) ** 2) / 9e-3);
          row = prior.map((p, k) => p * (1 - smooth2(t / cutoff)) + (hiss ? friction : burst)[k] * air + towards[k] * lift);
        } else if (c === "m" || c === "n" || c === "r") {
          const contact = c === "r" ? smooth2((t - 0.29) / 0.13) * (1 - smooth2((t - 0.48) / 0.14)) : smooth2(t / 0.28) * (1 - smooth2((t - 0.49) / 0.28));
          const nasal = c === "m" ? vowels2.N.map((x) => x * 0.7) : vowels2.N;
          row = blend(blend(prior, towards, reach), c === "r" ? silence : nasal, contact * 0.99);
        } else if (c === "h") {
          row = blend(prior, blend(shape(profile.air, 0.67), towards, smooth2((t - 0.4) / 0.48)), smooth2(t / 0.32));
        } else if (c === "w" || c === "y") {
          row = blend(blend(prior, c === "w" ? vowels2.o : vowels2.i, smooth2(t / 0.39)), target, smooth2((t - 0.44) / 0.51));
        } else row = blend(prior, target, smooth2((t - 0.18) / 0.52)).map((x) => x * (1 - 0.32 * Math.sin(Math.PI * t) ** 2));
        curve.push(row.map((x) => x * op.level));
      }
      trace2.push({ r: g, from, n });
      prior = target;
      closed = v === "cl";
    }
    for (let j = 1; j <= profile.release; j++) curve.push(prior.map((x) => op.level * x * (1 - smooth2(j / profile.release))));
  }
  rest(5);
  return { koe: emit(curve, centres, params), trace: trace2 };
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
for (let i = 0; i < y.length; i++) out.writeInt16LE(Math.round(y[i] * gain * 32767), 4 + 4 * marks.length + 2 * i);
process.stdout.write(out);
