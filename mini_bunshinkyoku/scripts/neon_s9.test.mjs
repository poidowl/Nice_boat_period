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

// Compare Hann-windowed band powers within one audio segment.
function bands(pcm, fromMs, durationMs) {
  const n = durationMs * 48;
  const window = Float64Array.from(pcm.subarray(fromMs * 48, fromMs * 48 + n),
    (x, i) => x * (1 - Math.cos(2 * Math.PI * i / (n - 1))));
  return (lo, hi) => {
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
  };
}

test("the fourth ら keeps its tap and the room floor fades after the vowel", () => {
  const pcm = render("なななな、らららら。", [60, 190, 320, 450, 800, 910, 1020, 1130]);
  assert.equal(pcm.length, 1350 * 48);
  const tap = power(pcm, 1150, 1157, true);
  const vowel = power(pcm, 1165, 1205, true);
  assert(tap > vowel && tap < 7 * vowel);
  assert(power(pcm, 1295, 1345, true) < power(pcm, 1270, 1290, true));
  assert(power(pcm, 1340, 1350) < power(pcm, 1295, 1310) / 50);
});

test("さ retains more relative upper-band energy than し alongside an oral resonance", () => {
  const pcm = render("さしすせそ。", [60, 290, 470, 700, 930]);
  function ratio(start) {
    const band = bands(pcm, start, 70);
    return band(2400, 3600) / band(6000, 8500);
  }
  const sa = ratio(85);
  assert(sa > 0.1 && sa < 1);
  assert(ratio(315) > 1);
});

test("う concentrates more energy around 1.7 kHz than い", () => {
  function ratio(line) {
    const band = bands(render(line, [60, 130]), 90, 80);
    return band(1350, 1890) / band(1900, 2350);
  }
  assert(ratio("うー。") > 4 * ratio("いー。"));
});

test("お and こ concentrate more energy below 1.1 kHz than あ", () => {
  function ratio(line, starts, fromMs) {
    const band = bands(render(line, starts), fromMs, 100);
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

test("commas leave a quiet gap without moving the next clause", () => {
  // Measure the rendered pause between the two groups of four, not the
  // final vowel. Leave room for adjacent consonant windows on both sides.
  for (const [line, starts, from, to] of [
    ["らららら、らららら。", [60, 170, 280, 390, 720, 830, 940, 1050], 565, 695],
    ["なななな、らららら。", [60, 190, 320, 450, 800, 910, 1020, 1130], 645, 775],
    ["あした、すきなところへいこう。",
      [60, 150, 330, 710, 900, 1070, 1200, 1370, 1540, 1650, 1750, 1840, 1990], 555, 680],
    ["ほしのひかりが、しずかなみずうみにうつる。",
      [60, 230, 450, 590, 720, 890, 1000, 1350, 1570, 1710, 1880, 2010, 2150, 2270, 2350,
        2490, 2630, 2720, 2900], 1195, 1325],
  ]) {
    const pcm = render(line, starts);
    if (line.startsWith("ほし")) {
      // Both /i/ nuclei are fully voiced. Limit their level difference
      // to 5 dB even when the first one lands near a pitch peak.
      const ratio = power(pcm, 360, 450) / power(pcm, 910, 1000);
      assert(Math.abs(10 * Math.log10(ratio)) < 5, line);
    }
    const rms = Math.sqrt(power(pcm, from, to));
    assert(rms < 0.0003, `${line} ${from}–${to} ms RMS ${rms}`);
  }
});

test("the S14 trace and packet preserve the shared long-vowel clock", () => {
  const trace = JSON.parse(run("えっえー", "trace"));
  assert.equal(trace.stationPatch, "S14");
  assert.deepEqual(trace.starts, [6, 12, 17, 22]);
  const pcm = render("えっえー", trace.starts.map(t => t * trace.hopMs));
  assert.equal(pcm.length, trace.wire.length * 480);
});

test("fullwidth commas keep the station comma clock, route and PCM", () => {
  for (const line of ["えっ，そう？", "あー，きょう", "あ，い，う"]) {
    const packet = run(line, "A");
    assert.deepEqual(packet, run(line.replaceAll("，", "、"), "A"));
    assert.equal(packet.readUInt32LE(4 + 4 * packet.readUInt32LE(0)), 2);
  }
});

test("a question after an ellipsis keeps the rise and a single sentence pause", () => {
  for (const [line, question] of [
    ["ほんと…？", "ほんと？"], ["えっ……？", "えっ？"],
    ["おーい...?", "おーい?"], ["なに…？つぎは？", "なに？つぎは？"],
  ]) {
    assert.ok(run(line, "A").equals(run(question, "A")), line);
  }
  const last = line => JSON.parse(run(line, "trace")).events.at(-1);
  const rising = last("ほんと…？"), falling = last("ほんと…");
  assert.ok(rising.f0End > rising.f0 && falling.f0End < falling.f0);
});

test("trailing middle dots cannot hide a clause-final っ", () => {
  for (const line of ["あっ・・・", "えっ・・？", "おっっ・、まって", "あっ・っ・", "おっ・っ、そうか"]) {
    assert.ok(run(line, "A").equals(run(line.replaceAll("・", ""), "A")), line);
  }
  render("あっ・っ・", [60, 120, 170]);
  render("あっ・あ", [60, 120, 180]);
});

test("geminated は and へ retain /h/ while particles still use /wa/ and /e/", () => {
  const phones = line => JSON.parse(run(line, "trace")).events.map(e => e.sym);
  assert.deepEqual(phones("バッハ"), ["b", "a", "h", "a"]);
  assert.deepEqual(phones("バッハはどう").slice(0, 6), ["b", "a", "h", "a", "w", "a"]);
  assert.deepEqual(phones("あっはっは"), ["a", "h", "a", "h", "a"]);
  assert.deepEqual(phones("えっへー"), ["e", "h", "e"]);
  assert.deepEqual(phones("わたしは").slice(-2), ["w", "a"]);
  assert.deepEqual(phones("ここへ").slice(-2), ["o", "e"]);
  render("マッハ", [60, 170, 240]);
  render("えっへー", [60, 120, 190, 330]);
});

test("kw and gw keep the glide inside one mora", () => {
  for (const [base, stop] of [["く", "k"], ["ぐ", "g"]]) {
    for (const [small, vowel] of Object.entries({ぁ:"a", ぃ:"i", ぇ:"e", ぉ:"o"})) {
      const line = base + small;
      const trace = JSON.parse(run(line, "trace"));
      assert.deepEqual(trace.starts, [6], line);
      assert.deepEqual(trace.events.map(e => e.sym), [stop, "w", vowel], line);
    }
  }
  render("クォーター", [60, 220, 300, 440]);
  render("グァム", [60, 220]);
});

test("small e glides and voiced chi combinations stay on one mora", () => {
  for (const [base, consonant] of Object.entries({き:"k", ぎ:"g", に:"n", ひ:"h", み:"m", り:"r", び:"b", ぴ:"p"})) {
    const trace = JSON.parse(run(base + "ぇ", "trace"));
    assert.deepEqual(trace.starts, [6]);
    assert.deepEqual(trace.events.map(e => e.sym), [consonant, "y", "e"]);
  }
  for (const small of "ゃゅぇょ") {
    assert.ok(run("ぢ" + small, "three").equals(run("じ" + small, "three")), small);
  }
  render("ヒェー！", [60, 240]);
  render("ヂェット", [60, 170, 280]);
});

test("standalone laughter keeps every h without changing adjacent particles", () => {
  const phones = line => JSON.parse(run(line, "trace")).events.map(e => e.sym).join("");
  assert.equal(phones("あはは"), "ahaha");
  assert.equal(phones("ワハハ"), "wahaha");
  assert.equal(phones("ははは"), "hahaha");
  assert.equal(phones("えへへー"), "ehehe");
  assert.equal(phones("へへへ"), "hehehe");
  assert.ok(phones("あはは、ぼくは").endsWith("wa"));
  assert.ok(phones("えへへ、ここへ").endsWith("oe"));
  assert.ok(phones("ぼくははじめて").includes("kuwaha"));
});

test("long laughter retains the old clock if restoring h would exceed 30 s", () => {
  const packet = execFileSync(process.execPath, ["-e", decoder, "--", "は".repeat(180), "three"],
    {maxBuffer: 6 * 1024 * 1024});
  assert.equal(packet.readUInt32LE(0), 180);
  assert.equal(packet.readUInt32LE(4 + 4 * 180), 3);
  assert.ok(packet.length - (8 + 4 * 180) <= 30 * 48000 * 4);
});

test("a question after an exclamation keeps one rising sentence boundary", () => {
  for (const [line, question] of [
    ["ほんと！？", "ほんと？"], ["えっ!!?", "えっ?"], ["おーい…！?", "おーい?"],
    ["なに!？つぎは！", "なに？つぎは！"],
  ]) {
    for (const mode of ["three", "A"]) {
      assert.ok(run(line, mode).equals(run(question, mode)), line);
    }
  }
  const last = line => JSON.parse(run(line, "trace")).events.at(-1);
  const rising = last("ほんと！？"), falling = last("ほんと！！");
  assert.ok(rising.f0End > rising.f0 && falling.f0End < falling.f0);
});

test("スィ and ズィ keep the alveolar fricative and share one mora", () => {
  for (const [line, onset, count] of [
    ["スィーツ", "s", 3], ["ずぃー", "z", 2], ["ズィッパー", "z", 4],
    ["あっすぃーと", "s", 5],
  ]) {
    const trace = JSON.parse(run(line, "trace"));
    const mark = trace.marks.find(m => m.k === (onset === "s" ? "すぃ" : "ずぃ"));
    assert.deepEqual(trace.events.slice(mark.begin, mark.end).map(e => e.sym), [onset, "i"]);
    assert.equal(trace.starts.length, count);
    render(line, trace.starts.map(t => t * trace.hopMs));
    const three = run(line, "three");
    assert.equal(three.readUInt32LE(0), count);
    assert.equal(three.readUInt32LE(4 + 4 * count), 3);
  }
  assert.equal(JSON.parse(run("スイーツ", "trace")).starts.length, 4);
});

test("a final っ after a pause retains its own silent beat", () => {
  for (const [line, count, holds] of [
    ["あ、っ", 2, 1], ["えっ…っ", 3, 1], ["あいう、っっ", 5, 2],
    ["あーっ！っっ", 5, 2], ["オッ、ッ・ッ！", 4, 2],
  ]) {
    const t = JSON.parse(run(line, "trace"));
    assert.equal(t.starts.length, count, line);
    assert.deepEqual(t.marks.slice(-holds).map(m => m.k), Array(holds).fill("っ"));
    assert.deepEqual(t.events.slice(-holds).map(e => [e.sym, e.ms]), Array(holds).fill(["sil", 50]));
    const packet = run(line, "three");
    assert.equal(packet.readUInt32LE(0), count);
    assert.equal(packet.readUInt32LE(4 + 4 * count), 3);
    assert.deepEqual(t.starts, t.starts.map((_, i) => packet.readUInt32LE(4 + i * 4)));
  }
  render("あ、っ", [60, 370]);
  assert.throws(() => execFileSync(process.execPath, ["-e", decoder, "--", "っ、っ", "three"],
    { stdio: "pipe" }), err => err.stderr.toString().includes("resolveDemonDm02: empty text"));
});
