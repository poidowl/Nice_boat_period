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

test("きって keeps a weak vowel before the closure, きて stays devoiced", () => {
  const single = render("きて", [60, 170]);
  const double = render("きって", [60, 170, 280]);
  const vowel = power(double, 120, 170);
  assert(vowel > 10 * power(single, 120, 170));
  assert(vowel > 100 * power(double, 190, 260));
  assert(vowel < power(double, 360, 410));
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

test("the S9 trace and packet preserve the shared long-vowel clock", () => {
  const trace = JSON.parse(run("えっえー", "trace"));
  assert.equal(trace.stationPatch, "S9");
  assert.deepEqual(trace.starts, [6, 12, 17, 22]);
  const pcm = render("えっえー", trace.starts.map(t => t * trace.hopMs));
  assert.equal(pcm.length, trace.wire.length * 480);
});
