// Standalone contract for the optional station-local profile. No voice data.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { createHash } = require("node:crypto");
const { runInNewContext } = require("node:vm");
const home = fs.mkdtempSync(path.join(os.tmpdir(), "duo-profile-"));
const dir = path.join(home, ".local/share/nukumi-genesis/duo-pairs");
const selector = path.join(dir, "selected");
const code = fs.readFileSync(path.join(__dirname, "../src/kuda/duo_profile.cjs"), "utf8");
const read = runInNewContext(code + "\nreadDuoProfile", {
  require, process: { env: { HOME: home }, getuid: () => process.getuid() },
});
function setPair(pair) {
  const raw = JSON.stringify(pair);
  const key = createHash("sha256").update(raw).digest("hex");
  const file = path.join(dir, key + ".json");
  fs.writeFileSync(file, raw, { mode: 0o600 });
  fs.writeFileSync(selector, key + "\n", { mode: 0o600 });
  return file;
}
try {
  assert.equal(read(), null);
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  const rows = Array.from({ length: 3 }, () => Array(10).fill(0));
  const pair = { schema: 1, profiles: { Mac: rows, PC: rows } };
  const file = setPair(pair);
  assert.equal(JSON.stringify(read()), JSON.stringify(pair.profiles));
  fs.chmodSync(file, 0o644);
  assert.equal(read(), null);
  fs.chmodSync(file, 0o600);
  fs.appendFileSync(file, " ");
  assert.equal(read(), null);
  setPair({ schema: 1, profiles: { Mac: rows, PC: rows.slice(1) } });
  assert.equal(read(), null);
  setPair({ schema: 1, profiles: { Mac: [Array(10).fill(11), ...rows.slice(1)], PC: rows } });
  assert.equal(read(), null);
  setPair(pair);
  assert.ok(read());
  fs.renameSync(selector, selector + ".prev");
  fs.symlinkSync(selector + ".prev", selector);
  assert.equal(read(), null);
} finally {
  fs.rmSync(home, { recursive: true, force: true });
}
