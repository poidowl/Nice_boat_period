#!/usr/bin/env node
// Minimal CLI bridge for vendor/kuda.mjs (zero npm dependencies).
// Usage: node scripts/kuda_say.mjs <speaker> <kana_text> <out_wav> [beep_reading_csv]
import fs from "node:fs";
import { synthKuda } from "../vendor/kuda.mjs";

const [, , speaker = "ぬくみ", kanaText = "", outWav = "/tmp/out.wav", beepCsv = ""] = process.argv;

function kataToHira(str) {
  return Array.from(str).map((ch) => {
    const code = ch.charCodeAt(0);
    return code >= 0x30a1 && code <= 0x30f6 ? String.fromCharCode(code - 0x60) : ch;
  }).join("");
}

function splitMoras(hira) {
  const small = new Set(["ゃ", "ゅ", "ょ", "ぁ", "ぃ", "ぅ", "ぇ", "ぉ", "ゎ"]);
  const chars = Array.from(kataToHira(hira)).filter((c) => /[ぁ-んーっ]/.test(c));
  const out = [];
  for (const ch of chars) {
    if (small.has(ch) && out.length > 0) {
      out[out.length - 1] += ch;
    } else {
      out.push(ch);
    }
  }
  return out;
}

const opts = { srOut: 24000, seed: 42 };
if (speaker.includes("ロボ")) {
  opts.preset = "genki";
  opts.flatHz = 212;
} else if (speaker.includes("視聴者")) {
  opts.preset = "amae";
} else {
  opts.preset = "kawaii";
}

const spokenInput = kataToHira(kanaText);
const res = synthKuda(spokenInput, opts);
fs.writeFileSync(outWav, Buffer.from(res.wav));

const spokenEvents = (res.events || []).filter((ev) => ev && ev.raw && ev.kind !== "pause");
const eventMoras = spokenEvents.map((ev) => kataToHira(ev.raw));

const beepTargets = beepCsv
  .split(",")
  .map((s) => s.trim())
  .filter(Boolean);

const beepRangesMs = [];
for (const target of beepTargets) {
  const needle = splitMoras(target);
  if (needle.length === 0) continue;
  for (let i = 0; i + needle.length <= eventMoras.length; i++) {
    let ok = true;
    for (let j = 0; j < needle.length; j++) {
      if (eventMoras[i + j] !== needle[j]) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const sMs = Math.max(0, Math.floor(spokenEvents[i].a * 1000) - 18);
      const eMs = Math.ceil(spokenEvents[i + needle.length - 1].e * 1000) + 28;
      beepRangesMs.push([sMs, eMs]);
    }
  }
}

process.stdout.write(
  JSON.stringify({
    sr: res.sr,
    samples: res.samples.length,
    duration_ms: Math.round((res.samples.length * 1000) / res.sr),
    beep_ranges_ms: beepRangesMs,
  }) + "\n"
);
