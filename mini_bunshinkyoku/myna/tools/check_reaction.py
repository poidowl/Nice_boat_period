#!/usr/bin/env python3
"""Observe real MYNA/1 verdicts through the integrated studio and synthetic Genesis FS01."""
import argparse
import json
import math
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import time
from unittest.mock import patch
import wave

import rehearse  # adds the station's scripts directory to sys.path
from genesis_clock_gate import CASES
import check_kokoro as fixture
import sync_genesis as sync


def stage_voice(home, repo, ref):
    """Use the release updater with a public artificial fixture and no operator files."""
    root = home / ".local/share/nukumi-genesis"
    engines = root / "engines"
    reader = root / "reading-v1"
    profile = home / "synthetic"
    for path in (engines, reader, profile, root / "current", root / "kokoro-pairs"):
        path.mkdir(parents=True)
    for name in ("credit.txt", "join.ready"):
        (root / "current" / name).write_text("synthetic fixture")
    sha = sync.run("git", "rev-parse", "--verify", "--end-of-options",
                   ref + "^{commit}", cwd=repo).decode().strip()
    with patch.object(fixture, "REV", sha):
        rules, unit = fixture.artificial_inputs(repo, home)
    for bag in (rules["A"]["targets"], rules["A"]["counts"], rules["U"]["centres"]):
        for symbol, like in (("r", "d"), ("h", "sh"), ("z", "sh")):
            bag[symbol] = bag[like]
    rules["moraPlan"] = {"version": 1, "weights": {
        "p": {"*": [0, 0, 0]}, "u": {"*": [math.log(5)], "roleV": [math.log(2)]}}}
    fixture.pin(profile, rules, unit)
    # The warm worker recognises this public route label. All numbers above
    # come from test/kokoro-fixture.mjs, never from a speaker's profile.
    pair = sync.kokoro_pair()
    config = {k: os.environ[k] for k in ("KOKORO_DIR", "KOKORO_LAWS_SHA256", "KOKORO_UNITS_SHA256")}
    config["credit"] = "VOICEVOX:あいえるたん"
    (root / "kokoro-pairs" / (pair + ".json")).write_text(json.dumps(config))
    # Only the lengths and phrase boundaries matter to the synthetic weights.
    # The station's independent clock probes include repeated vowel holds.
    parser = reader / "parse"
    lines = ['#!/bin/sh', 'case "$(/bin/cat)" in']
    examples = dict(CASES)
    examples["あたった！"] = list("あたった")
    examples["あれ、はずれた。"] = list("あれはずれた")
    for text, names in examples.items():
        notes = [dict(text=s, vowel="cl" if s=="っ" else "a") for s in names]
        phrases = [dict(accent=1, moras=notes)]
        if "、" in text:
            cut = text.index("、")
            phrases = [dict(accent=1, moras=notes[:cut], pause_mora=True),
                       dict(accent=1, moras=notes[cut:])]
        bare = text.rstrip("！。")
        kana = "".join(chr(ord(c)+96) if "ぁ"<=c<="ゖ" else c for c in bare)
        # Accept only known readings, with punctuation folded by the station.
        pattern = "|".join(shlex.quote(s+end) for s in (bare,kana) for end in ("","！","。","!"))
        lines.append(f"{pattern}) printf '%s' {shlex.quote(json.dumps(phrases))} ;;")
    parser.write_text("\n".join([*lines, "*) exit 1 ;;", "esac",""]))
    parser.chmod(0o700)
    sync.stage(engines, repo, sha, "Genesis", sync.GENESIS)
    active = sync.read(engines / "Genesis.json")["active"]
    assert active["commit"] == sha and active.get("kokoro_format", "fs01") == "fs01"
    assert active["kokoro"] == pair and not active["model"]
    return engines


def observe_node(home):
    """Tap only the disposable worker's real JSON inputs and returned KKR1 headers."""
    hook = home / "watch.cjs"
    hook.write_text(r"""
const append = event => require('node:fs').appendFileSync(__dirname + '/trace', JSON.stringify(event)+'\n');
const parse = JSON.parse, write = process.stdout.write;
JSON.parse = function(...args) {
  const obj = parse.apply(this, args);
  if (obj?.myna && Array.isArray(obj.moras)) append({myna:obj.myna});
  return obj;
};
process.stdout.write = function(data,...args) {
  if (Buffer.isBuffer(data) && data.subarray(0,4).toString('ascii') === 'KKR1')
    append({marks:data.readUInt32LE(4), ticks:data.readUInt32LE(8)});
  return write.call(this,data,...args);
};
""")
    node = home / "node"
    node.write_text("#!/bin/sh\nexec " + shlex.join([shutil.which("node"), "--require", str(hook)]) + ' "$@"\n')
    node.chmod(0o700)
    os.environ["PATH"] = str(home) + os.pathsep + os.environ["PATH"]


def exercise(home, exe, tape, work):
    events = work / "selfportrait/events.jsonl"
    events.parent.mkdir(parents=True)
    events.touch()
    (work / "mc_ears.off").touch()
    def emit(t, **kw):
        with events.open("a", encoding="utf8") as f:
            print(json.dumps(dict(t=t, who="Mac", seg="reaction", **kw)), file=f)

    def code(text):
        emit("code", text=text, m=f"0:{len(text)}:0:1")

    def wait_frame(n):
        until = time.monotonic() + 20
        while not tape.exists() or tape.stat().st_size < n * 48:
            if proc.poll() is not None or time.monotonic() > until:
                raise RuntimeError(f"no MYNA frame {n}")
            time.sleep(.04)

    command = [exe, "--work", work, "--out", home / "show.mp4",
               "--duration-sec", "21", "--sw-encode"]
    with (home / "station.log").open("wb") as log:
        proc = subprocess.Popen(command, cwd=home, stdout=log, stderr=log)
        try:
            wait_frame(12)
            emit("start", fmt="coop", coder="maru3", subject="Three cubes",
                 label_ja="箱", label_en="Three cubes", topic_en="Three cubes")
            emit("reset", code=True)
            emit("line", text="# cycle 1: Mac edits")
            emit("desk", meta="0:0", shape="", mark="")
            for name in ("a", "b", "c"):
                code(f"const {name} = new THREE.Mesh();")
                if name != "c":
                    code(f"{name}.position.x = 1;")
                    code(f"scene.add({name});")
            # Stay beyond both the reading threshold and the six-second
            # cooldown. Measure real output frames, not host sleeping time.
            wait_frame(90)
            code("c.position.x = 1;")
            wait_frame(300)
            code("c.rotation.y = 1;")
            emit("end", ok=True)
            assert proc.wait(timeout=24) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def verify(home, exe, tape, work, engines):
    raw = tape.read_bytes()
    audit = [json.loads(s) for s in subprocess.check_output(
        [exe, "--audit"], input=raw, timeout=8).splitlines()]
    assert len(audit)*48 == len(raw) and not any(f & 2 for f in raw[6::48])
    answers = [row for i,row in enumerate(audit) if i and row["on_air"] > audit[i-1]["on_air"]]
    assert len(answers) == 2 and all(r["visible"] and r["answer"] for r in answers), [
        (r["frame"],r["forecast"],r["answer"]) for r in answers]
    expected = [dict(guess=r["forecast"], actual=r["answer"], count=r["support"],
                     seen=r["opportunities"]) for r in answers]
    assert [(v["guess"],v["actual"]) for v in expected] == [(4,4),(3,5)], expected
    log = (home / "station.log").read_text(errors="replace")
    for key in ("hit", "miss"):
        assert log.count("[myna] reaction " + key) == 1, key
    trace = [json.loads(s) for s in (home / "trace").read_text().splitlines()]
    assert [e["myna"] for e in trace if "myna" in e] == expected, trace
    packets = [e for e in trace if "ticks" in e]
    assert len(packets) == 2 and all(p["ticks"] > 0 for p in packets)
    active = sync.read(engines / "Genesis.json")["active"]
    last = sync.read(engines / "last-kokoro.json")
    assert last["id"] == active["id"] and last["state"] == "packet-produced"
    aired = [json.loads(s) for s in (work / "air_log.jsonl").read_text().splitlines()]
    rows = [r for r in aired if r["source"] == "myna"]
    assert [r["subtitle"] for r in rows] == ["当たった！","あれ、外れた。"], rows
    assert [r["myna"] for r in rows] == [
        dict(e, frame=a["frame"]) for e, a in zip(expected, answers)]
    assert all("myna" not in r for r in aired if r["source"] != "myna")
    for row, result in zip(rows, ("hit", "miss")):
        assert log.count(f"[myna] aired {row['scene_id']} {result}") == 1
    spool = work / "mimi_spool"
    for row, packet in zip(rows, packets):
        assert row["speaker"] == "司会" and row["state"] == "LIVE"
        meta = sync.read(spool / f"slot_{row['scene_seq'] % 4}.json")
        assert meta["scene_id"] == row["scene_id"]
        with wave.open(str(spool / meta["wav_file"]), "rb") as wav:
            assert wav.getframerate() == 24000 and wav.getnframes() == 240 * packet["ticks"]
            assert any(wav.readframes(wav.getnframes()))
    audio = subprocess.check_output(["ffmpeg","-v","error","-i",home / "show.mp4",
                                     "-map","0:a:0","-f","s16le","-"],timeout=8)
    assert any(audio)
    print("PASS  embedded Blood → MC → Genesis FS01 → local recording",active["commit"][:9])
    for case, row, v, packet in zip(("hit","miss"),answers,expected,packets):
        print(case, "frame",row["frame"],v, packet)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("studio", type=Path)
    ap.add_argument("lab", type=Path, help="trusted local Genesis Git checkout")
    ap.add_argument("--ref", default="HEAD", help="Genesis commit to stage")
    args = ap.parse_args()
    args.tape = None
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="myna-reaction-") as tmp:
        home = Path(tmp).resolve()
        tape, work = home/"tape.myn", home/"work"
        env = dict(PATH=os.environ["PATH"], HOME=str(home), TMPDIR=str(home),
                   GIT_NO_REPLACE_OBJECTS="1", GIT_CONFIG_NOSYSTEM="1",
                   RUST_NUKUMI="0", BROWSER_SRC="0", MANZAI_BAND="0", NIGHT_ENGLISH="0", NIGHT_SLEEP="0",
                   MINI_MYNA_REACT="1", MINI_MYNA_AUDIT=str(tape), MINI_MYNA_FLAGS="0",
                   NUKUMI_KOKORO="1", KOKORO_FORMAT="fs01", PYTHONDONTWRITEBYTECODE="1")
        with patch.dict(os.environ, env, clear=True):
            exe = rehearse.stage(home, args)
            engines = stage_voice(home, args.lab.resolve(), args.ref)
            observe_node(home)
            try:
                exercise(home, exe, tape, work)
                verify(home, exe, tape, work, engines)
            except Exception:
                print((home/"station.log").read_text(errors="replace")[-1400:])
                raise


if __name__ == "__main__":
    main()
