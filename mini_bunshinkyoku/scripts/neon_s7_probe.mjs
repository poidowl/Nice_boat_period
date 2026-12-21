// Offline comparison. Supply trusted local checkouts and a previous decoder.
// node scripts/neon_s7_probe.mjs CORE_DIR S6.cjs LINES.json
// Tested with TTS-LABO core@23c63aff and Helium@0b1a58bc
// concepts/helium/results/core_gate_v23.json (14 rows), or a JSON kana array.
// Core simulates 24 kHz with its own FIR. No live mix or Apple ASR here.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [core, before, corpus] = process.argv.slice(2);
assert(core && before && corpus, "Expected CORE_DIR PREVIOUS.cjs LINES.json");
const { evaluateFullEarGate, evaluateBroadcastAirGate } =
  await import(pathToFileURL(resolve(core, "src/unified_gate.mjs")));
const data = JSON.parse(readFileSync(corpus, "utf8"));
const lines = Array.isArray(data) ? data : data.rows.map(r => r.line);
assert(lines.length && lines.every(s => typeof s === "string" && s.trim()), "Empty input");
const previous = readFileSync(before, "utf8");
const current = readFileSync(new URL("../src/kuda/genesis_8519dac.cjs", import.meta.url), "utf8");

function render(source, text) {
  const packet = execFileSync(process.execPath, ["-e", source, "--", text, "A"], {
    maxBuffer: 6 * 1024 * 1024, timeout: 30000,
  });
  const offset = 8 + 4 * packet.readUInt32LE(0);
  assert.equal(packet.readUInt32LE(offset - 4), 2, "Unexpected route");
  assert(packet.length > offset && (packet.length - offset) % (480 * 4) === 0);
  const pcm = new Float32Array((packet.length - offset) / 4);
  let peak = 0, energy = 0;
  for (let i = 0; i < pcm.length; i++) {
    const x = packet.readFloatLE(offset + i * 4);
    pcm[i] = x;
    peak = Math.max(peak, Math.abs(x));
    energy += x * x;
  }
  assert(peak > 0 && peak <= 1, "Invalid decoder samples");
  // Match the comparison protocol at 48 kHz. Rust applies gain after decimation.
  const gain = Math.min(0.15 / Math.sqrt(energy / pcm.length), 0.86 / peak);
  return { header: packet.subarray(0, offset), pcm: pcm.map(x => x * gain) };
}

function measure(gate) {
  return {
    passed: gate.passedCount, total: gate.totalChecks, failed: gate.failedIds,
    events: gate.raw.mimi.rules.SOLO.events,
    blindPct: gate.observations.blindAsr.accuracyPct,
    caressPct: gate.raw.caress.caressScorePct,
    driftDb: gate.raw.sobriety.plateauDriftDb,
  };
}

const rows = [];
for (const text of lines) {
  const a = render(previous, text), b = render(current, text);
  assert.deepEqual(a.header, b.header, text);
  assert.equal(a.pcm.length, b.pcm.length, text);
  const results = {};
  for (const [label, { pcm }] of [["before", a], ["after", b]]) {
    results[label] = {
      wide: measure(evaluateFullEarGate(pcm, 48000, text)),
      core24: measure(evaluateBroadcastAirGate(pcm, 48000, text)),
    };
  }
  rows.push(results);
  console.log(JSON.stringify({ text, ...results }));
}

for (const label of ["before", "after"]) {
  for (const rate of ["wide", "core24"]) {
    const batch = rows.map(r => r[label][rate]);
    const count = id => batch.filter(r => r.failed.includes(id)).length;
    const mean = key => batch.reduce((s, r) => s + r[key], 0) / batch.length;
    console.log(JSON.stringify({
      label, rate, lines: batch.length, mimiFailures: count("MIMI_01"),
      vowelFailures: count("VOWEL_SOBRIETY"), meanPassed: mean("passed"),
      total: batch[0].total, blindPct: mean("blindPct"), caressPct: mean("caressPct"),
    }));
  }
}
