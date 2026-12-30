// One snapshot per line. The reading stays on stdin. Only the active release
// may read the configured pair and produce a KKR1 packet.
"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { pathToFileURL } = require("node:url");
const sha = () => createHash("sha256");
const root = path.join(require("node:os").homedir(), ".local/share/nukumi-genesis/engines");
const entry = "concepts/genesis/kokoro/runtime.mjs";

// Same digest as sync_genesis.release_id, including any optional sieve.
// Reject extra files and links before importing the staged module.
function checkRelease(active) {
  const dir = path.join(fs.realpathSync(path.join(root, "Genesis")), active.id);
  if (fs.realpathSync(dir) !== dir) throw Error();
  const files = [];
  const visit = (prefix) => {
    for (const item of fs.readdirSync(path.join(dir, prefix), { withFileTypes: true })) {
      const name = prefix + item.name;
      if (item.isDirectory()) visit(name + "/");
      else if (item.isFile()) files.push(name);
      else throw Error();
    }
  };
  visit("");
  const hash = sha();
  for (const name of files.sort()) {
    const bytes = fs.readFileSync(path.join(dir, name));
    hash.update(name + "\0").update(sha().update(bytes).digest());
  }
  if (hash.digest("hex") !== active.id || files.includes("model.json") !== active.model)
    throw Error();
  const spec = JSON.parse(fs.readFileSync(path.join(dir, "release.json"), "utf8"));
  if (spec.abi !== 1 || typeof spec.clock_probe !== "string" ||
      !Array.isArray(spec.files) || !spec.files.includes(spec.clock_probe) ||
      !spec.files.includes(entry)) throw Error();
  return dir;
}

// Reserved launcher exit codes. Never copy an exception into the station log.
let failure = 40; // active pointer or staged release
const pin = (s) => typeof s === "string" && /^[0-9a-f]{64}$/.test(s);
function snapshot() {
  const { active } = JSON.parse(fs.readFileSync(path.join(root, "Genesis.json"), "utf8"));
  if (!active || active.manifest !== true || !pin(active.id) ||
      typeof active.model !== "boolean" || typeof active.commit !== "string" ||
      !/^[0-9a-f]{40}$/.test(active.commit)) throw Error();
  return active;
}
async function launch(line) {
  const active = snapshot();
  // The sync selector can advance while the current line is rendering.
  // Look up only the immutable approval for this line's active snapshot.
  let marker = "";
  if (!pin(active.kokoro)) throw Error();
  const profile = path.join(root, "..", "kokoro-pairs", active.kokoro + ".json");
  const stat = fs.lstatSync(profile, { throwIfNoEntry: false });
  if (stat) {
    if (!stat.isFile() || stat.uid !== process.getuid() || (stat.mode & 0o077)) throw Error();
    const data = JSON.parse(fs.readFileSync(profile, "utf8"));
    if (data.credit === "VOICEVOX:満別花丸") marker = "FS01-HANAMARU";
    else if (data.credit === "VOICEVOX:春日部つむぎ") marker = "FS01-TSUMUGI";
    else if (data.credit === "VOICEVOX:あいえるたん") marker = "FS01-AIERU";
    else throw Error();
    if (!path.isAbsolute(data.KOKORO_DIR) ||
        (process.env.KOKORO_FORMAT || "fs01") !== "fs01" || active.model) throw Error();
    for (const k of ["KOKORO_DIR", "KOKORO_LAWS_SHA256", "KOKORO_UNITS_SHA256"]) process.env[k] = data[k];
  }
  if (line !== undefined && marker !== "FS01-AIERU") return reply(Buffer.alloc(0));
  const { KOKORO_LAWS_SHA256: laws, KOKORO_UNITS_SHA256: units } = process.env;
  if (!pin(laws) || !pin(units) ||
      active.kokoro !== sha().update(laws + ":" + units).digest("hex")) {
    process.exitCode = 41; // pair not approved for this release
    return;
  }
  const dir = checkRelease(active);
  // The CLI checks both private files' bytes as it reads them. No paths,
  // voice fingerprints, text or audio in the diagnostic. No playback claim.
  const report = (code) => {
    if (code !== 0 || !process.stdout.bytesWritten) return;
    const file = path.join(root, ".kokoro-" + process.pid);
    try {
      const info = {
        id: active.id, commit: active.commit, model: active.model,
        renderer: "Kokoro", state: "packet-produced", time: Date.now(),
      };
      fs.writeFileSync(file, JSON.stringify(info), { mode: 0o600, flag: "wx" });
      fs.renameSync(file, path.join(root, "last-kokoro.json"));
    } catch {} // Diagnostics are best effort.
  };
  const file = path.join(dir, "source", entry);
  if (line !== undefined) {
    // Revalidate the active release and private bytes for every line.
    // Reuse only the parsed, hash-bound pair and the module's JIT state.
    const runtime = await import(pathToFileURL(file).href);
    if (!runtime.loadPrivate || !runtime.renderLine) return reply(Buffer.alloc(0));
    const key = active.id + ":" + active.kokoro;
    if (cache?.key !== key) {
      cache = {key, voice: runtime.loadPrivate(process.env)};
    } else {
      for (const [name, pin] of [["voice.laws.json", laws], ["units.json", units]]) {
        const data = fs.readFileSync(path.join(process.env.KOKORO_DIR, name));
        if (sha().update(data).digest("hex") !== pin) throw Error();
      }
    }
    let result;
    const envelope = JSON.parse(line);
    const reading = envelope.reading ?? envelope;
    if (envelope.caption && !reading.myna) {
      // Optional across rolling upgrades. Only import from the verified release.
      try {
        const title = await import(pathToFileURL(path.join(path.dirname(file), "title.mjs")).href);
        result = title.renderTitle(reading, envelope.caption, cache.voice)
          ?? title.renderWords?.(reading, envelope.caption, cache.voice);
      } catch { /* preserve the original station reading */ }
    }
    try { result ??= runtime.renderLine(reading, cache.voice); }
    catch (e) { return reply(Buffer.from([e.message === "Reading analysis unavailable" ? 2 : 1])); }
    // KKR1, identical to the one-shot CLI on the little-endian station.
    const {marks, pcm} = result;
    const header = Buffer.alloc(12 + 24 * marks.length);
    header.write(result.english ? "KKE1" : result.phones ? "KKT1" : "KKR1");
    header.writeUInt32LE(marks.length, 4);
    header.writeUInt32LE(pcm.length / 480, 8);
    let pos = 12;
    for (const {from,to,start,cEnd,centre,end} of marks)
      for (const n of [from,to,start,cEnd,centre,end]) pos = header.writeUInt32LE(n, pos);
    reply(Buffer.concat([header, Buffer.from(pcm.buffer, pcm.byteOffset, pcm.byteLength)]));
    report(0);
    return;
  }
  process.once("exit", report);
  const mode = process.env.KOKORO_FORMAT || "fs01";
  if (mode !== "fs01" && mode !== "dm02") throw Error();
  if (mode === "dm02" && (active.kokoro_format !== "dm02" || active.model)) throw Error();
  if (mode === "fs01" && active.kokoro_format === "dm02") throw Error();
  const args = mode === "dm02" ? ["--dm02"] : active.model ? ["--sieve", path.join(dir, "model.json")] : [];
  process.argv = [process.execPath, file, ...args];
  failure = 42; // runtime load
  if (marker) fs.writeSync(2, marker);
  await import(pathToFileURL(file).href);
}
let cache;
function reply(bytes) {
  const size = Buffer.alloc(4);
  size.writeUInt32LE(bytes.length);
  process.stdout.write(size);
  process.stdout.write(bytes);
}
async function serve() {
  for await (const line of require("node:readline").createInterface({input:process.stdin})) {
    await launch(line);
    if (process.exitCode) process.exit(process.exitCode);
  }
}
// The score worker uses the same verified module as render-connected.cjs.
if (typeof scoreWorker !== "undefined") {
  let id;
  module.exports = () => {
    const active = snapshot();
    if (id !== active.id) {
      const dir = checkRelease(active);
      cache = require(path.join(dir,"source/concepts/genesis/on_air/sparkless-connected.cjs"));
      id = active.id;
    }
    return cache;
  };
} else if (typeof warm !== "undefined" && warm) serve().catch(() => process.exit(failure));
else launch().catch(() => { process.exitCode = failure; });
