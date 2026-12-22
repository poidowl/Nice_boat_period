// Exercise the embedded S14 program with independent pre-effects channel taps.
// Re-run the same station processing on the sum of only the three kept signals.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import test from "node:test";

const decoder = readFileSync(new URL("../src/kuda/genesis_8519dac.cjs", import.meta.url), "utf8");

function reference(source) {
  function tap(anchor, addition) {
    assert.equal(source.split(anchor).length, 2, anchor);
    source = source.replace(anchor, addition);
  }
  tap("const vt = makeTractChain(sr);", `$&
  const periodic = makeTractChain(sr), breath = makeTractChain(sr);
  const upper = makeCloudChain(sr), kept = new Float32Array(totalSamples);`);
  const update = /updateTractChain\(vt, ([^;]+)\);/g;
  assert.equal(source.match(update).length, 2);
  source = source.replaceAll(update,
    "$& updateTractChain(periodic, $1); updateTractChain(breath, $1);");
  tap("const cloudOut = stepAirChain(cloudCh, cloudExc);", `$&
    const lift = 1 + 0.001 * (f0Inst - 290);
    const core = stepTractChain(periodic, ePer) * lift;
    const air = stepTractChain(breath, nAsp + nLo + nExh) * lift;
    const high = stepAirChain(upper, -0.52 * eLF * (1 + shimCur) * perScale * invCloudPer * cloudGain);
    kept[baseIdx + s] = core + air + high;`);
  tap("out[baseIdx + s] +=\n          stepTractChain(vt, 0.0) +", `
    kept[baseIdx + s] = stepTractChain(periodic, 0) + stepTractChain(breath, 0) + stepAirChain(upper, 0);
    $&`);
  // All seven paths, including burst and OLA, ran up to this point.
  tap("softenTransients(out, sr);", "out.set(kept); $&");
  return source;
}

function run(program, line, mode, route, stats) {
  const chunks = [];
  runInNewContext(program, {Buffer, stats, process: {
    argv: ["node", line, mode], stdout: {write: chunk => chunks.push(chunk)},
  }});
  const [header, pcm] = chunks;
  assert.equal(header.readUInt32LE(header.length - 4), route);
  return {clock: header.subarray(0, -4), pcm};
}

test("S14T equals vt_per + vt_breath + cloud_per through station processing", () => {
  const taps = reference(decoder);
  for (const line of ["ほしのひかり、すこしずつ、ちかづいてきたよ。", "さしすせそ、かきくけこ、たちつてと。"]) {
    const expected = run(taps, line, "A", 2);
    const full = run(decoder, line, "A", 2);
    const trial = run(decoder, line, "three", 3);
    assert.deepEqual(trial.clock, full.clock);
    assert.equal(trial.pcm.length, expected.pcm.length);
    assert.equal(trial.pcm.length, full.pcm.length);
    assert(!trial.pcm.equals(full.pcm));
    let error = 0;
    for (let i = 0; i < trial.pcm.length; i += 4) {
      error = Math.max(error, Math.abs(trial.pcm.readFloatLE(i) - expected.pcm.readFloatLE(i)));
    }
    assert(error < 1e-6, `maximum absolute error ${error}`);
  }
});

test("S14T skips three noise transforms per voiced sample without shifting the RNG", () => {
  const counted = decoder
    .replace("const rng = makeRng(baseSeed);",
      "const next = makeRng(baseSeed), rng = () => { stats.draws++; return next(); };")
    .replace("const gauss = () => {", "$& stats.gauss++;")
    .replace("const cloudOut = stepAirChain(cloudCh, cloudExc);", "$& stats.voiced++;");
  const full = { draws: 0, gauss: 0, voiced: 0 }, trial = { ...full };
  const line = "すずしいかぜ、ぱっとふいた。";
  run(counted, line, "A", 2, full);
  run(counted, line, "three", 3, trial);
  assert.ok(full.voiced > 0 && full.draws > 0);
  assert.equal(trial.voiced, full.voiced);
  assert.equal(trial.draws, full.draws);
  assert.equal(full.gauss - trial.gauss, 3 * full.voiced);
});
