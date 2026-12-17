// LIVE current -> 24 kHz WAVs for the on-air bridge (live_onair.py).
// Runs LIVE's own submit/lease/compute/complete/runShowEpisode in a throwaway workDir.
// runShowEpisode's own aired_ledger there is SIMULATED (fixed sample clock) and is discarded:
// the real AIR_START/AIR_END are written only by live_onair.py from manzai_ack "aired".
// usage: node live_onair_render.mjs <releaseDir> <outDir> <prefix>
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import { pathToFileURL } from "node:url";

const [releaseDir, outDir, prefix] = process.argv.slice(2);
const L = await import(pathToFileURL(path.join(releaseDir, "concepts/live/live_loop.mjs")).href);
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "live_onair_render_"));
try {
  const ticket = {
    schema: "live/0.2", run: "L001",
    question: "同じ録音のFS01往復で実効次元の時間変化はどこで変わるか",
    factor: "roundtrip", input_manifest: "pilot-035",
    conditions: ["raw", "raw_fs01", "cleaned", "cleaned_fs01"],
    prediction: "差は母音中央より子音境界に集中する",
    counterexample: "母音中央で同等以上に変わる",
    seed: 17, mode: "offline",
  };
  const sub = L.submitTicket(tmp, ticket);
  const lease = L.leaseTask(tmp, { machineId: "m1-onair" });
  const result = L.executeLeasedComputation(lease);
  L.completeTask(tmp, { dedupKey: lease.dedupKey, attemptId: lease.attemptId, machineId: "m1-onair", result });
  const wavs = new Map();
  const ep = L.runShowEpisode(tmp, {
    programId: "bunshin-live-onair",
    sessionStartIso: new Date().toISOString(),
    onPrepared24k(id, wav) { wavs.set(id, Buffer.from(wav)); },
  });
  fs.mkdirSync(outDir, { recursive: true });
  const turns = [];
  for (const t of ep.airedTurns || []) {
    const buf = wavs.get(t.uttId);
    if (!buf) throw new Error("no 24k wav for " + t.uttId);
    const name = prefix + "_" + t.uttId.replace(/[^A-Za-z0-9_.-]/g, "_") + ".wav";
    const dst = path.join(outDir, name);
    fs.writeFileSync(dst + ".tmp", buf);
    fs.renameSync(dst + ".tmp", dst);
    const { when, ...rest } = t.ledger; // simulated timing dropped on purpose
    turns.push({
      utterance_id: t.uttId, wav: name, wav_sha256: crypto.createHash("sha256").update(buf).digest("hex"),
      wav_bytes: buf.length, sim_samples_48k: when.total_generated_samples_48k, ...rest,
    });
  }
  process.stdout.write(JSON.stringify({ mode: ep.mode, run: ep.run, candidateStatus: ep.candidateStatus || null, dedup: sub.dedupKey || null, turns }));
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}
