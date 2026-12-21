// Offline comparison. Supply trusted local checkouts and a previous decoder.
// node scripts/neon_s7_probe.mjs CORE_DIR PREVIOUS.cjs LINES.json
// Use --attacks in place of LINES.json for the S11 transient sweep.
// Tested with TTS-LABO core@23c63aff and Helium@0b1a58bc
// concepts/helium/results/core_gate_v23.json (14 rows), or scripts/testdata/neon_core_20.json.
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
function attackLines() {
  const fixture = name => JSON.parse(readFileSync(new URL(`./testdata/${name}.json`, import.meta.url), "utf8"));
  const kana = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわがぎぐげござじずぜぞだでどばびぶべぼぱぴぷぺぽ";
  return [
    ...fixture("neon_core_20"), ...fixture("neon_attack_lines"),
    ...["った。", "っか。", "っぱ。", "。"].flatMap(end => Array.from(kana, c => c + end)),
  ];
}

const data = corpus === "--attacks" ? attackLines() : JSON.parse(readFileSync(corpus, "utf8"));
const lines = Array.isArray(data) ? data : data.rows.map(r => r.line);
assert(lines.length && lines.every(s => typeof s === "string" && s.trim()), "Empty input");
const previous = readFileSync(before, "utf8");
const current = readFileSync(new URL("../src/kuda/genesis_8519dac.cjs", import.meta.url), "utf8");

function run(source, text, mode) {
  return execFileSync(process.execPath, ["-e", source, "--", text, mode], {
    maxBuffer: 6 * 1024 * 1024, timeout: 30000,
  });
}

function render(source, text) {
  const packet = run(source, text, "A");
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
  const starts = Array.from({length: packet.readUInt32LE(0)}, (_, i) => packet.readUInt32LE(4 + i * 4));
  assert(starts.every((t, i) => t * 480 < pcm.length && (!i || t > starts[i - 1])), text);
  return { starts, pcm: pcm.map(x => x * gain) };
}

// From S8 onward, keep every gesture time. Only S7 -> S8+ may
// move downstream onsets for a 50 -> 20 ms medial singleton closure.
// Repeated っ can contain 50 ms gaps too. Exclude them using the score.
function checkClock(a, b, text) {
  const old = JSON.parse(run(previous, text, "trace"));
  const now = JSON.parse(run(current, text, "trace"));
  assert.equal(old.hopMs, 10);
  assert.equal(now.hopMs, old.hopMs);
  assert.deepEqual(a.starts, old.starts, text);
  assert.deepEqual(b.starts, now.starts, text);
  assert.deepEqual(old.marks, now.marks, text);
  assert.equal(old.events.length, now.events.length, text);
  if (old.stationPatch !== "S7") {
    assert.deepEqual(now.ticks, old.ticks, text);
    assert.deepEqual(b.starts, a.starts, text);
    assert.equal(a.pcm.length, b.pcm.length, text);
  }
  const cuts = [];
  for (const [i, event] of old.events.entries()) {
    const next = now.events[i];
    assert.equal(next.sym, event.sym, text);
    const singleton = old.stationPatch === "S7" && event.sym === "sil" && event.ms === 50 &&
      old.marks.some(m => m.begin === i && !m.gem && m.end > i + 1) &&
      ["k", "t", "p", "ch", "ts"].includes(old.events[i + 1]?.sym);
    assert.equal(next.ms, singleton ? 20 : event.ms, text);
    if (singleton) cuts.push(old.ticks[i]);
  }
  const adjusted = a.starts.map(t => t - 3 * cuts.filter(start => start < t).length);
  assert.deepEqual(adjusted, b.starts, text);
  assert.equal(a.pcm.length - b.pcm.length, cuts.length * 3 * 480, text);
  return cuts.length;
}

function measure(gate) {
  return {
    passed: gate.passedCount, total: gate.totalChecks, failed: gate.failedIds,
    events: gate.raw.mimi.rules.SOLO.events,
    blindPct: gate.observations.blindAsr.accuracyPct,
    expected: gate.raw.blindAsr.expectedTokens,
    decoded: gate.raw.blindAsr.decodedTokens,
    f2MinusMudDb: gate.raw.blindAsr.f2MinusMudDb,
    vowelSpanDb: gate.raw.blindAsr.cochlearVowelSpanDb,
    yodelChimera: gate.raw.yodelChimera,
    caressPct: gate.raw.caress.caressScorePct,
    diffCosine: gate.raw.link.diffCosine,
    consDryScratchDb: gate.raw.mirror.invariants.consDryScratchDb,
    driftDb: gate.raw.sobriety.plateauDriftDb,
    medianD: gate.observations.cinderella.medianD,
    yata: gate.raw.yata.falsifiers.filter(f => f.triggered).map(f => f.id),
  };
}

// A peak can straddle a 5 ms frame. Test all five integer-ms alignments
// at both rates, counting each input only once. Keep Core unmodified.
if (corpus === "--attacks") {
  const { evaluateMimi01 } = await import(pathToFileURL(resolve(core, "src/mimi_audit.mjs")));
  const { decimate48kTo24kAir } = await import(pathToFileURL(resolve(core, "src/core_blindspots.mjs")));
  const failures = { before: 0, after: 0 };
  for (const text of lines) {
    const a = render(previous, text), b = render(current, text);
    assert.deepEqual(a.starts, b.starts, text);
    assert.equal(a.pcm.length, b.pcm.length, text);
    for (const [label, { pcm }] of [["before", a], ["after", b]]) {
      const air = decimate48kTo24kAir(pcm, 48000).samples24k;
      let worst;
      for (const [samples, sr] of [[pcm, 48000], [air, 24000]]) {
        for (let ms = 0; ms < 5; ms++) {
          const peak = evaluateMimi01(samples.subarray(ms * sr / 1000), sr).rules.SOLO.events[0];
          if (peak && (!worst || peak.violationDb > worst.violationDb))
            worst = { sr, offsetMs: ms, peakMs: ms + peak.peakMs, violationDb: peak.violationDb };
        }
      }
      if (worst) {
        failures[label]++;
        console.log(JSON.stringify({ label, text, ...worst }));
      }
    }
  }
  console.log(JSON.stringify({ lines: lines.length, failures }));
  process.exitCode = failures.after ? 1 : 0;
} else {
  compareGates();
}

function compareGates() {
  const rows = [];
  for (const text of lines) {
    const a = render(previous, text), b = render(current, text);
    const shorterClosures = checkClock(a, b, text);
    const results = {};
    for (const [label, { pcm }] of [["before", a], ["after", b]]) {
      results[label] = {
        wide: measure(evaluateFullEarGate(pcm, 48000, text)),
        core24: measure(evaluateBroadcastAirGate(pcm, 48000, text)),
      };
    }
    rows.push(results);
    console.log(JSON.stringify({ text, shorterClosures, ...results }));
  }

  for (const label of ["before", "after"]) {
    for (const rate of ["wide", "core24"]) {
      const batch = rows.map(r => r[label][rate]);
      const count = id => batch.filter(r => r.failed.includes(id)).length;
      // A count deficit proves at least that many misses. Counts alone
      // cannot locate substitutions or catch a loss offset by an insertion.
      const qs = tokens => tokens.filter(t => t === "Q").length;
      const mean = key => batch.reduce((s, r) => s + r[key], 0) / batch.length;
      console.log(JSON.stringify({
        label, rate, lines: batch.length, mimiFailures: count("MIMI_01"),
        yodelFailures: rate === "core24" ? count("MANIFOLD_YODEL_CHIM") : undefined,
        survivalFailures: rate === "core24" ? count("ONAIR_24K_SURVIVAL") : undefined,
        apparitionFailures: rate === "core24" ? count("SPECTRAL_APPARITION") : undefined,
        cinderellaFailures: count("CINDERELLA_GLASSBOX"), caressFailures: count("AIR_CARESS_1D"),
        blindPasses: batch.length - count("BLIND_PHONEME_ASR"),
        meanMedianD: batch.every(r => Number.isFinite(r.medianD)) ? mean("medianD") : null,
        meanF2MinusMudDb: mean("f2MinusMudDb"),
        linkFailures: count("CROSS_BAND_LINK_01"), meanDiffCosine: mean("diffCosine"),
        mirrorCoreFailures: count("MIRROR_31_CORE"), mirrorDiagFailures: count("MIRROR_31_DIAG"),
        f86Failures: batch.filter(r => r.yata.some(id => id.startsWith("F86_"))).length,
        f80Failures: batch.filter(r => r.yata.some(id => id.startsWith("F80_"))).length,
        f88Failures: batch.filter(r => r.yata.some(id => id.startsWith("F88_"))).length,
        excessQMin: batch.reduce((n, r) => n + Math.max(0, qs(r.decoded) - qs(r.expected)), 0),
        spuriousQOnPlainLines: batch.filter(r => !r.expected.includes("Q"))
          .reduce((n, r) => n + qs(r.decoded), 0),
        missingQMin: batch.reduce((n, r) => n + Math.max(0, qs(r.expected) - qs(r.decoded)), 0),
        vowelFailures: count("VOWEL_SOBRIETY"), meanPassed: mean("passed"),
        total: batch[0].total, blindPct: mean("blindPct"), caressPct: mean("caressPct"),
      }));
    }
  }
}
