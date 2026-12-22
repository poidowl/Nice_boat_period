"""Offline end-to-end check. Argument is a local TTS-LABO Git checkout."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import sync_genesis as sync

CRATE = Path(__file__).resolve().parents[1]
REV = "3c90748f193e0cfe36aaed9ad45f294dddb898aa"


def build():
    env = {k: v for k, v in os.environ.items() if not k.startswith("KOKORO_")}
    env.update(RUSTFLAGS="-D warnings")
    built = subprocess.run(
        ["cargo", "test", "--offline", "--bin", "mini_bunshinkyoku",
         "--no-run", "--message-format=json-render-diagnostics"],
        env=env, cwd=CRATE, stdout=subprocess.PIPE, check=True)
    return next(item["executable"] for item in map(json.loads, built.stdout.splitlines())
                if item.get("executable") and item["target"]["name"] == "mini_bunshinkyoku")


def artificial_inputs(repo, home):
    # Use only the public test generator at REV, never the working tree.
    fixture = sync.release_blob(repo, REV, "test/kokoro-fixture.mjs")
    (home/"fixture.mjs").write_bytes(fixture)
    js = """import { rules, unit } from './fixture.mjs'
const { U, A } = rules
for (const [phone, like] of [['ky','k'], ['o','e'], ['u','a'], ['m','d'], ['y','d']]) {
  for (const bag of [U.centres, A.targets, A.counts]) bag[phone] = bag[like]
}
A.memory.glide = { k: Array(7).fill(0) }
U.centres.m = 3
U.centres.y = 2
process.stdout.write(JSON.stringify([rules, unit]))
"""
    return json.loads(sync.run("node", "--input-type=module", "-e", js, cwd=home))


def pin(folder, rules, unit):
    def save(name, value):
        data = json.dumps(value, separators=(",", ":")).encode()
        (folder/name).write_bytes(data)
        return hashlib.sha256(data).hexdigest()

    laws = save("voice.laws.json", rules)
    units = save("units.json", dict(model=laws, unit=unit))
    os.environ.update(KOKORO_DIR=str(folder), KOKORO_LAWS_SHA256=laws, KOKORO_UNITS_SHA256=units)


def fault_path(home, fault):
    """Corrupt the real CLI output only in this fixture's child process."""
    shim = home/"fault"
    shim.mkdir(exist_ok=True)
    hook = shim/"damage.cjs"
    hook.write_text("""const fs = require("node:fs");
const write = process.stdout.write.bind(process.stdout);
process.stdout.write = (packet, ...rest) => {
  if (Buffer.isBuffer(packet) && packet.toString("ascii", 0, 4) === "KKR1") {
    fs.writeFileSync(__dirname + "/hit", "1", { flag: "wx" });
    switch (FAULT) {
      case "truncated": packet = packet.subarray(0, -1); break;
      case "clock": packet.writeUInt32LE(0, 28); break;
      case "pcm": packet.writeFloatLE(NaN, packet.length - 4); break;
      case "nonzero": process.exitCode = 1; break;
      case "timeout": setInterval(() => {}, 1000); break;
      default: throw Error();
    }
  }
  return write(packet, ...rest);
};
""".replace("FAULT", json.dumps(fault)))
    node = shim/"node"
    command = shlex.join([shutil.which("node"), "--require", str(hook)])
    node.write_text(f'#!/bin/sh\nexec {command} "$@"\n')
    node.chmod(0o700)
    return str(shim) + os.pathsep + os.environ["PATH"]


def check(repo, binary, home):
    case = unittest.TestCase()
    root = home/".local/share/nukumi-genesis"
    engines = root/"engines"
    work, private = home/"work", home/"fixture"
    for directory in (engines, root/"current", work, private):
        directory.mkdir(parents=True)
    for name in ("credit.txt", "join.ready"):
        (root/"current"/name).write_text("fixture")
    for name in ("kokoro.fixture", "mc_ears.off"):
        (work/name).touch()

    def stage():
        return sync.stage(engines, repo, REV, "Genesis", sync.GENESIS)["changed"]

    def station(expected, scope="mc", **settings):
        env = dict(os.environ, KOKORO_TEST_CASE=expected, KOKORO_TEST_SCOPE=scope)
        for key, value in settings.items():
            if value is None:
                env.pop(key, None)
            else:
                env[key] = value
        proc = subprocess.run(
            [binary, "--ignored", "--exact", "kokoro_station_test::station_fixture"],
            env=env, cwd=CRATE, stdout=subprocess.PIPE, timeout=60)
        if proc.returncode or b"1 passed" not in proc.stdout:
            raise RuntimeError(f"{scope} expected {expected}\n" +
                               proc.stdout.decode(errors="replace")[-1800:])

    pointer = engines/"Genesis.json"
    last = engines/"last-kokoro.json"
    with case.assertRaises(ValueError):
        stage()
    case.assertFalse(pointer.exists())
    rules, unit = artificial_inputs(repo, home)
    pin(private, rules, unit)
    case.assertTrue(stage())
    original = pointer.read_bytes()
    active = sync.read(pointer)["active"]
    release = engines/"Genesis"/active["id"]
    case.assertEqual(active["commit"], REV)
    case.assertTrue(active["manifest"])
    case.assertFalse(active["model"])
    case.assertFalse(any(f.name in {"voice.laws.json", "units.json"} for f in release.rglob("*")))
    case.assertFalse(stage())
    case.assertEqual(original, pointer.read_bytes())
    station("existing")  # No switch even with a valid active release.
    case.assertFalse(last.exists())
    os.environ["NUKUMI_KOKORO"] = "1"
    station("enabled")
    report = sync.read(last)
    case.assertEqual(report["id"], active["id"])
    case.assertEqual(report["state"], "packet-produced")
    case.assertEqual(set(report), {"id", "commit", "renderer", "model", "time", "state"})
    print("PASS  real CLI, 8 probes, Rust MC, masks, long vowels, closures, lip sync", flush=True)

    # Finite counterexample search against the actual Rust enqueue boundary.
    # The oracle is a decision table. Only one of the eight rows owns the line.
    count = 0
    for enabled, scope, fault in itertools.product(
            ("0", "1"), ("mc", "mask", "other", "alternate"), ("none", "pin", "phone")):
        settings = {"NUKUMI_KOKORO": enabled}
        if fault == "pin":
            settings["KOKORO_LAWS_SHA256"] = "0"*64
        if fault == "phone":
            settings["KOKORO_TEST_MISSING"] = "1"
        expected = "existing"
        if (enabled, scope) == ("1", "mc"):
            expected = {"none": "selected", "pin": "kokoro_pair_mismatch",
                        "phone": "kokoro_render"}[fault]
        switch = work/"neon_b.off"
        if scope == "alternate":
            switch.touch()
        last.unlink(missing_ok=True)
        try:
            station(expected, scope, **settings)
            case.assertEqual(last.exists(), expected == "selected")
        except (RuntimeError, AssertionError) as exc:
            raise AssertionError(f"counterexample: {enabled} {scope} {fault}") from exc
        finally:
            switch.unlink(missing_ok=True)
        count += 1
    print(f"PASS  finite station model: {count} cases, no counterexample", flush=True)

    last.unlink(missing_ok=True)
    for name in ("NUKUMI_GENESIS", "KOE_MC_AKINA", "KOE_MC_WHISPER"):
        station("existing", **{name: "0", "KOKORO_DIR": None})
    for switch in (root/"kokoro.off", root/"off", root/"path.off", root/"join.off",
                   engines/"off", work/"maxi.off", work/"neon.off",
                   work/"neon_three.off", work/"neon_8519dac.off"):
        switch.touch()
        station("existing", KOKORO_DIR=None)
        switch.unlink()
    for param in ("KOKORO_DIR", "KOKORO_LAWS_SHA256", "KOKORO_UNITS_SHA256"):
        station("kokoro_config", **{param: None})
    station("kokoro_config", KOKORO_DIR="relative")
    station("kokoro_pair_mismatch", KOKORO_UNITS_SHA256="0"*64)
    for file, reason in ((root/"current"/"join.ready", "kokoro_not_ready"),
                         (root/"current"/"credit.txt", "kokoro_not_ready"),
                         (pointer, "kokoro_release")):
        saved = file.read_bytes()
        file.unlink()
        station(reason)
        file.write_bytes(saved)
    extra = release/"unexpected.js"
    extra.touch()
    station("kokoro_release")
    extra.unlink()
    for filename in ("voice.laws.json", "units.json"):
        file = private/filename
        content = file.read_bytes()
        file.write_bytes(content + b"\n")
        station("kokoro_private_voice")
        with case.assertRaises(ValueError):
            stage()
        case.assertEqual(original, pointer.read_bytes())
        file.write_bytes(content)
    case.assertFalse(last.exists())
    for fault in ("truncated", "clock", "pcm", "nonzero", "timeout"):
        reason = {"nonzero": "kokoro_node", "timeout": "kokoro_timeout"}.get(fault, "kokoro_packet")
        station(reason, PATH=fault_path(home, fault))
        (home/"fault"/"hit").unlink()  # Must have intercepted a real KKR1.
    case.assertEqual(original, pointer.read_bytes())
    station("selected")  # A rejection does not poison the next line.
    print("PASS  strict refusal, damaged KKR1, nonzero exit, timeout and recovery", flush=True)
    scales = private/"units.json"

    # Candidate and active files have different paths. The old, verified
    # Kokoro still speaks after a failed update, but processes switched early
    # to the rejected pair must drop the line instead of changing speakers.
    candidate = home/"candidate"
    candidate.mkdir()
    cl = rules["A"]["targets"].pop("cl")
    with patch.dict(os.environ, {}):
        pin(candidate, rules, unit)
        with case.assertRaisesRegex(RuntimeError, "station-probe"):
            stage()
        case.assertEqual(original, pointer.read_bytes())
        station("kokoro_pair_mismatch")
    rules["A"]["targets"]["cl"] = cl
    station("selected")
    case.assertEqual(sync.read(last)["id"], active["id"])
    scales.write_bytes(scales.read_bytes() + b"\n")
    os.environ["KOKORO_UNITS_SHA256"] = hashlib.sha256(scales.read_bytes()).hexdigest()
    station("kokoro_pair_mismatch")  # Even whitespace changes require a new verified binding.
    case.assertTrue(stage())
    other = sync.read(pointer)["active"]
    case.assertEqual(other["id"], active["id"])
    case.assertNotEqual(other["kokoro"], active["kokoro"])
    with case.assertRaises(ValueError):
        sync.sync(engines, "", rollback=True)
    case.assertEqual(other, sync.read(pointer)["active"])
    case.assertFalse((engines/"hold").exists())
    print("PASS  opt-in, priority, bad pins, closure failure, same-code pair rotation", flush=True)

    # Exercise the optional correction and switch back to the previous version.
    sieve = dict(format="nukumi-sieve-1", center=[0]*16, contour=[-18]*16,
                 axes=[[0]*16], bounds=[[0], [0]], tolerance=[1]*16)
    (engines/"approved-model.json").write_text(json.dumps(sieve))
    case.assertTrue(stage())
    current = sync.read(pointer)["active"]
    case.assertTrue(current["model"])
    case.assertNotEqual(current["id"], other["id"])
    station("enabled")
    case.assertEqual(sync.read(last)["id"], current["id"])
    case.assertTrue(sync.sync(engines, "", rollback=True))
    case.assertEqual(sync.read(pointer)["active"], other)
    case.assertTrue((engines/"hold").exists())
    case.assertTrue(sync.sync(engines, ""))
    case.assertFalse((engines/"cache.git").exists())
    station("enabled")
    case.assertEqual(sync.read(last)["id"], other["id"])
    print("PASS  optional sieve, atomic switch, verified rollback and hold", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lab", type=Path)
    repo = parser.parse_args().lab.resolve()
    binary = build()
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="kokoro-check-") as tmp:
        home = Path(tmp).resolve()
        env = dict(PATH=os.environ["PATH"], HOME=str(home), TMPDIR=str(home),
                   GIT_NO_REPLACE_OBJECTS="1", GIT_CONFIG_NOSYSTEM="1")
        with patch.dict(os.environ, env, clear=True):
            check(repo, binary, home)


if __name__ == "__main__":
    main()
