// node --test scripts/neon_s9.test.mjs
// Exercise the same node -e packet used by Rust, without an external Core checkout.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";

const decoder = readFileSync(new URL("../src/kuda/genesis_8519dac.cjs", import.meta.url), "utf8");
const run = (line, mode) => execFileSync(process.execPath, ["-e", decoder, "--", line, mode]);

function render(line, expectedMs) {
  const packet = run(line, "A");
  const count = packet.readUInt32LE(0);
  const offsets = Array.from({ length: count }, (_, i) => packet.readUInt32LE(4 + 4 * i) * 10);
  assert.deepEqual(offsets, expectedMs, line);
  assert.equal(packet.readUInt32LE(4 + 4 * count), 2);
  const payload = packet.subarray(8 + 4 * count);
  assert.equal(payload.length % (480 * 4), 0);
  const pcm = Float32Array.from({ length: payload.length / 4 }, (_, i) => payload.readFloatLE(4 * i));
  assert(pcm.every(x => Number.isFinite(x) && Math.abs(x) <= 1));
  return pcm;
}

// Second differences emphasize rapid changes. Compare windows on the same
// signal so neither the output volume nor a specific random peak is pinned.
function power(pcm, fromMs, toMs, high = false) {
  let sum = 0;
  for (let i = fromMs * 48; i < toMs * 48; i++) {
    const x = high ? pcm[i] - 2 * pcm[i - 1] + pcm[i - 2] : pcm[i];
    sum += x * x;
  }
  return sum / ((toMs - fromMs) * 48);
}

test("きって voices the whole short vowel, きて only its tail", () => {
  const single = render("きて", [60, 170]);
  const double = render("きって", [60, 170, 280]);
  const vowel = power(double, 120, 170);
  assert(power(double, 120, 135) > 10 * power(single, 120, 135));
  assert(power(single, 145, 165) > 10 * power(single, 120, 135));
  assert(vowel > power(single, 120, 170));
  assert(vowel > 100 * power(double, 190, 260));
  assert(vowel < power(double, 360, 410));
});

test("あした and すきな have a 30 ms nucleus without moving the next closure", () => {
  const line = "あした、すきなところへいこう。";
  const trace = JSON.parse(run(line, "trace"));
  const pcm = render(line, [60, 150, 330, 710, 900, 1070, 1200, 1370, 1540, 1650, 1750, 1840, 1990]);
  assert.equal(pcm.length, 2150 * 48);
  for (const [mora, sym, start] of [["し", "i", 28], ["す", "u", 85]]) {
    const k = trace.marks.find(m => m.k === mora).end - 1;
    assert.equal(trace.events[k].sym, sym);
    assert.equal(trace.ticks[k], start);
    assert.deepEqual(trace.events[k + 1], { ms: 20, sym: "sil" });
    const rows = trace.wire.slice(start, trace.ticks[k + 1]);
    assert.deepEqual(rows.map(r => r.f0 > 0), [false, false, true, true, true]);
    assert(rows.slice(0, 2).every(r => r.constr === 5 / 15 && r.driveDb < -57));
    assert(rows.slice(2).every(r => r.constr === 0 && r.driveDb > -41 && r.driveDb < -34));
    const t = start * 10;
    const nucleus = power(pcm, t + 25, t + 45);
    assert(nucleus > 10 * power(pcm, t, t + 15));
    assert(nucleus > 100 * power(pcm, t + 55, t + 65));
  }
});

test("です and ます keep a fully unvoiced す at a comma and at sentence end", () => {
  const { marks, events, ticks, wire } = JSON.parse(run("です、わかります。", "trace"));
  const endings = marks.filter(m => m.k === "す");
  assert.equal(endings.length, 2);
  for (const { end } of endings) {
    assert.equal(events[end - 1].sym, "u");
    const rows = wire.slice(ticks[end - 1], ticks[end]);
    assert.equal(rows.length, 5);
    assert(rows.every(r => r.f0 === 0 && r.driveDb < -57));
  }
});

test("あっ eases into the vowel without filling the 110 ms closure", () => {
  const pcm = render("あっというまに、あさになったね。",
    [60, 120, 230, 380, 470, 560, 700, 1050, 1140, 1370, 1510, 1610, 1720, 1860]);
  const body = power(pcm, 90, 110);
  assert(power(pcm, 70, 90) < 1.2 * body);
  assert(body > 100 * power(pcm, 150, 200));
});

test("only /tt/ shifts the treble from the burst into aspiration", () => {
  for (const [text, starts, gem] of [
    ["まて", [60, 200], false], ["まって", [60, 170, 280], true],
    ["あっって", [60, 120, 170, 280], true],
  ]) {
    const pcm = render(text, starts);
    const t = starts.at(-1) + (gem ? 0 : 20);
    const burst = power(pcm, t - 2.5, t + 2.5, true);
    const tail = power(pcm, t + 30, t + 45, true);
    assert(gem ? tail > burst : burst > tail, text);
  }
});

test("えっ before a comma has a sustained nucleus and a quiet gap", () => {
  const pcm = render("えっ、ほんまに。", [60, 120, 360, 530, 580, 720]);
  const centre = power(pcm, 75, 100, true);
  // The onset and offset ramps used to leave a narrow peak near 85 ms.
  assert(centre < 2 * power(pcm, 100, 115, true));
  assert(power(pcm, 75, 100) > 100 * power(pcm, 155, 180));
});

test("お and こ concentrate more energy below 1.1 kHz than あ", () => {
  // Hann-windowed power in two bands of a steady 100 ms vowel.
  function ratio(line, starts, fromMs) {
    const pcm = render(line, starts);
    const n = 4800;
    const window = Float64Array.from(pcm.subarray(fromMs * 48, fromMs * 48 + n),
      (x, i) => x * (1 - Math.cos(2 * Math.PI * i / (n - 1))));
    function band(lo, hi) {
      let sum = 0;
      for (let f = lo; f < hi; f += 10) {
        const w = 2 * Math.PI * f / 48000;
        let re = 0, im = 0;
        for (let i = 0; i < n; i++) {
          re += window[i] * Math.cos(w * i);
          im += window[i] * Math.sin(w * i);
        }
        sum += re * re + im * im;
      }
      return sum;
    }
    return band(800, 1100) / band(1100, 1500);
  }
  const open = ratio("あー。", [60, 130], 90);
  assert(ratio("おー。", [60, 130], 90) > 2 * open);
  assert(ratio("こー。", [60, 190], 150) > 2 * open);
});

test("まっさ and まっしろ build up friction inside the same 21 hops", () => {
  for (const [line, sym] of [["まっさ", "s"], ["まっしろ", "sh"], ["まさ", "s"], ["ましろ", "sh"]]) {
    const { starts, ticks, events, wire } = JSON.parse(run(line, "trace"));
    const k = events.findIndex(e => e.sym === sym);
    const rows = wire.slice(ticks[k], ticks[k + 1]);
    assert(rows.every(r => r.f0 === 0 && r.driveDb > -60));
    const full = rows.at(-1).driveDb;
    if (!line.includes("っ")) {
      assert(rows.every(r => r.driveDb === full));
      continue;
    }
    assert.deepEqual(starts.slice(0, 3), [6, 17, 27]);
    assert.equal(rows.length, 21);
    assert(rows.slice(0, 8).every(r => r.driveDb < full - 13));
    assert(rows[8].driveDb > full - 8 && rows[8].driveDb < full - 6);
    assert(rows.slice(9).every(r => r.driveDb === full));
    const pcm = render(line, starts.map(t => t * 10));
    assert(power(pcm, 270, 350, true) > 4 * power(pcm, 190, 240, true));
  }
});

test("a comma eases into a fricative without borrowing time from either clause", () => {
  for (const next of ["すきな", "しろい", "ほほ", "あさ"]) {
    const { events, ticks, wire, starts } = JSON.parse(run("あした、" + next, "trace"));
    const k = events.findIndex(e => e.sym === "br");
    assert.deepEqual(ticks.slice(k - 1, k + 3), [52, 58, 65, 71]);
    assert.equal(starts[3], 71);
    const pause = wire.slice(52, 71);
    assert(pause.every(r => r.f0 === 0));
    const audible = pause.flatMap((r, i) => r.driveDb > -80 ? [i] : []);
    const [start, count] = next === "あさ" ? [6, 7] : [4, 13];
    assert.deepEqual(audible, Array.from({ length: count }, (_, i) => start + i));
    if (next !== "あさ") {
      assert(pause[4].driveDb < pause[6].driveDb && pause[16].driveDb < pause[12].driveDb);
      assert(pause[6].driveDb > -37 && pause[6].driveDb < -35);
    }
  }
});

test("the S11 trace and packet preserve the shared long-vowel clock", () => {
  const trace = JSON.parse(run("えっえー", "trace"));
  assert.equal(trace.stationPatch, "S11");
  assert.deepEqual(trace.starts, [6, 12, 17, 22]);
  const pcm = render("えっえー", trace.starts.map(t => t * trace.hopMs));
  assert.equal(pcm.length, trace.wire.length * 480);
});
