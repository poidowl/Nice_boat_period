"""Offline end-to-end check. Argument is a local TTS-LABO Git checkout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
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

    def station(enabled, **settings):
        env = dict(os.environ, KOKORO_TEST_CASE="enabled" if enabled else "fallback")
        env.update(settings)
        proc = subprocess.run(
            [binary, "--ignored", "--exact", "kokoro_station_test::station_fixture"],
            env=env, cwd=CRATE, stdout=subprocess.PIPE, timeout=60)
        if proc.returncode or b"1 passed" not in proc.stdout:
            raise RuntimeError(proc.stdout.decode(errors="replace")[-1800:])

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
    station(False)  # No switch even with a valid active release.
    case.assertFalse(last.exists())
    os.environ["NUKUMI_KOKORO"] = "1"
    station(True)
    report = sync.read(last)
    case.assertEqual(report["id"], active["id"])
    case.assertEqual(report["state"], "packet-produced")
    case.assertEqual(set(report), {"id", "commit", "renderer", "model", "time", "state"})
    print("PASS  real CLI, 8 probes, Rust MC, masks, long vowels, closures, lip sync", flush=True)

    last.unlink()
    station(False, KOKORO_LAWS_SHA256="0"*64)
    station(False, NUKUMI_GENESIS="0")
    station(False, KOE_MC_AKINA="0")
    station(False, KOE_MC_WHISPER="0")
    # The launcher must check the release and the pinned files on every line.
    extra = release/"unexpected.js"
    extra.touch()
    station(False)
    extra.unlink()
    scales = private/"units.json"
    content = scales.read_bytes()
    scales.write_bytes(content + b"\n")
    station(False)
    with case.assertRaises(ValueError):
        stage()
    case.assertEqual(original, pointer.read_bytes())
    scales.write_bytes(content)
    for switch in (root/"kokoro.off", engines/"off", work/"maxi.off", work/"neon_b.off"):
        switch.touch()
        station(False)
        switch.unlink()
    case.assertFalse(last.exists())

    # Same code, incompatible artificial pair. Even passing author tests must
    # not let a missing closure into the active pointer.
    cl = rules["A"]["targets"].pop("cl")
    pin(private, rules, unit)
    station(False)
    with case.assertRaisesRegex(RuntimeError, "station-probe"):
        stage()
    case.assertEqual(original, pointer.read_bytes())
    rules["A"]["targets"]["cl"] = cl
    pin(private, rules, unit)
    scales.write_bytes(scales.read_bytes() + b"\n")
    os.environ["KOKORO_UNITS_SHA256"] = hashlib.sha256(scales.read_bytes()).hexdigest()
    station(False)  # Even whitespace changes require a new verified binding.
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
    station(True)
    case.assertEqual(sync.read(last)["id"], current["id"])
    case.assertTrue(sync.sync(engines, "", rollback=True))
    case.assertEqual(sync.read(pointer)["active"], other)
    case.assertTrue((engines/"hold").exists())
    case.assertTrue(sync.sync(engines, ""))
    case.assertFalse((engines/"cache.git").exists())
    station(True)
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
