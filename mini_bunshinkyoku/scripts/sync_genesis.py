"""Stage TTS-LABO releases independently from the broadcast checkout (macOS/Linux)."""
import argparse
import array
import fcntl
from functools import partial
import hashlib
import json
import math
import os
import re
from pathlib import Path
import struct
import subprocess
import tempfile
import time

from genesis_clock_gate import KOKORO_ENTRY, verify_probe

GENESIS = {name: "concepts/genesis/on_air/" + name
           for name in ("render.cjs", "sparkless.cjs", "sieve.cjs")}
RELEASE_PATH = "concepts/genesis/on_air/release.json"
MAX_RELEASE_FILES = 128
MAX_RELEASE_BYTES = 16 * 1024 * 1024
NEON = {path: path for path in (
    "neon/dm01/demon_dm01_resolver.mjs", "neon/dm01/dm01_codec.mjs",
    "neon/dm01/demon_manifold_pca.mjs", "concepts/koe-script/src/koe_script.mjs",
    "concepts/koe-script/src/voice_css.mjs", "src/air_caress.mjs", "src/wav.mjs",
    "test/dm01_codec.test.mjs")}


def publish(path, value):
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(value, indent=2) + "\n")
    temp.replace(path)


def read(path):
    return json.loads(path.read_text()) if path.exists() else {}


def run(*cmd, cwd, data=None, timeout=30, private=False):
    # Neither git, release tests, nor unrelated renderers need these pins.
    if private:
        keys = ("PATH", "HOME", "TMPDIR", "KOKORO_DIR", "KOKORO_LAWS_SHA256", "KOKORO_UNITS_SHA256")
        env = {k: os.environ[k] for k in keys if k in os.environ}
    else:
        env = {k: v for k, v in os.environ.items() if not k.startswith("KOKORO_")}
        env.update(GIT_TERMINAL_PROMPT="0")
        env.pop("NODE_OPTIONS", None)
    result = subprocess.run(cmd, cwd=cwd, input=data, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, timeout=timeout, env=env)
    if result.returncode:
        raise RuntimeError(f"{cmd[0]} {cmd[1]} exited {result.returncode}")
    return result.stdout


def smoke(folder):
    # Two pitched spans with a rest exercise the station's phase reset.
    rows = bytearray(132*50)
    for i in range(50):
        if 20 <= i < 26:
            continue
        struct.pack_into("<HBBHBB", rows, i*132, 1080, 168, i*4, 2160, 144, 0)
        rows[i*132+105] = 90
    code = struct.pack("<4sIII", b"FS01", 48000, 24000, 50)+rows
    model = ["model.json"] if (folder/"model.json").exists() else []
    pcm = run("node", "render.cjs", *model, cwd=folder, data=code, timeout=3)
    if len(pcm) != 24000*4:
        raise ValueError("wrong PCM length")
    values = array.array("f", pcm)
    if not all(map(math.isfinite, values)) or max(values)-min(values) <= 1e-6 or max(map(abs, values)) >= 100:
        raise ValueError("bad PCM")


def manifest(raw):
    """A branch may declare its executable dependency closure, not a checkout."""
    if len(raw) > 65536:
        raise ValueError("oversized release manifest")
    spec = json.loads(raw)
    if not isinstance(spec, dict) or set(spec) not in ({"abi", "files", "tests"}, {"abi", "files", "tests", "clock_probe"}) or type(spec["abi"]) is not int or spec["abi"] != 1:
        raise ValueError("unsupported Genesis release manifest")
    files, tests = spec["files"], spec["tests"]
    if (not isinstance(files, list) or not isinstance(tests, list)
            or not 1 <= len(files) <= MAX_RELEASE_FILES or not 1 <= len(tests) <= 16):
        raise ValueError("invalid Genesis release file/test list")
    for name in files:
        if (not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9_-]+(?:/[A-Za-z0-9_.-]+)+\.(?:cjs|mjs|js)", name)
                or any(x in (".", "..") for x in name.split("/"))
                or not name.startswith(("concepts/genesis/", "concepts/akina/neon/", "test/"))):
            raise ValueError("invalid Genesis runtime path")
    if len(set(files)) != len(files) or any(not isinstance(t, str) or t not in files or not t.endswith((".cjs", ".mjs")) for t in tests) or len(set(tests)) != len(tests):
        raise ValueError("invalid Genesis release tests")
    probe = spec.get("clock_probe")
    if any(name.startswith("concepts/genesis/kokoro/") for name in files) or probe is not None:
        if not isinstance(probe, str) or probe not in files:
            raise ValueError("Kokoro release requires an actual station clock probe")
    return files, tests


def release_blob(repo, sha, path):
    # Reject symlinks/submodules and enforce a size ceiling before reading.
    entry = run("git", "ls-tree", sha, "--", path, cwd=repo).decode().strip()
    if not entry:
        return None
    mode, kind, oid = entry.split("\t", 1)[0].split()
    if mode not in ("100644", "100755") or kind != "blob":
        raise ValueError("non-regular Genesis runtime file")
    size = int(run("git", "cat-file", "-s", oid, cwd=repo))
    if size > MAX_RELEASE_BYTES:
        raise ValueError("oversized Genesis runtime file")
    return run("git", "cat-file", "blob", oid, cwd=repo)


def release_dependencies(repo, sha):
    raw = release_blob(repo, sha, RELEASE_PATH)
    if raw is None:
        return {}
    paths, _ = manifest(raw)
    blobs = {"release.json": raw}
    total = len(raw)
    for path in paths:
        blob = release_blob(repo, sha, path)
        if blob is None:
            raise ValueError("missing Genesis runtime dependency: " + path)
        total += len(blob)
        if total > MAX_RELEASE_BYTES:
            raise ValueError("oversized Genesis runtime package")
        blobs["source/" + path] = blob
    return blobs


def selected_pair(root):
    """Only the operator selects a private profile. Keep old profiles for in-flight lines."""
    profiles = root.parent/"kokoro-pairs"
    selector = profiles/"selected"
    if not selector.exists():
        return
    key = selector.read_text().strip()
    if not re.fullmatch("[0-9a-f]{64}", key):
        raise ValueError("invalid private selection")
    profile = profiles/(key + ".json")
    if profile.is_symlink() or profile.stat().st_mode & 0o077 or profile.stat().st_uid != os.getuid():
        raise ValueError("unsafe private profile")
    data = json.loads(profile.read_text())
    if (root/"approved-model.json").exists():
        raise ValueError("private profile requires plain FS01")
    if (data.get("credit") not in ("VOICEVOX:満別花丸", "VOICEVOX:春日部つむぎ", "VOICEVOX:あいえるたん")
            or os.environ.get("KOKORO_FORMAT", "fs01") != "fs01"):
        raise ValueError("unexpected FS01 credit or format")
    os.environ.update({k: data[k] for k in ("KOKORO_DIR", "KOKORO_LAWS_SHA256", "KOKORO_UNITS_SHA256")})
    if kokoro_pair() != key:
        raise ValueError("private selection mismatch")


def kokoro_pair():
    """Local binding only. The trusted pins must come from outside the release."""
    directory = Path(os.environ.get("KOKORO_DIR", ""))
    laws = os.environ.get("KOKORO_LAWS_SHA256", "")
    units = os.environ.get("KOKORO_UNITS_SHA256", "")
    error = "Kokoro private pair unavailable or mismatched"
    if not directory.is_absolute() or not all(re.fullmatch("[0-9a-f]{64}", p) for p in (laws, units)):
        raise ValueError(error)
    try:
        def checked(name, pin):
            file = directory/name
            if not file.is_file():
                raise ValueError(error)
            data = file.read_bytes()
            if hashlib.sha256(data).hexdigest() != pin:
                raise ValueError(error)
            return data

        checked("voice.laws.json", laws)
        scales = json.loads(checked("units.json", units))
        if not isinstance(scales, dict) or scales.get("model") != laws:
            raise ValueError(error)
    except (OSError, ValueError):
        raise ValueError(error) from None
    return hashlib.sha256((laws + ":" + units).encode("ascii")).hexdigest()


# The station owns these checks. A candidate cannot opt out by omitting tests
# from its release manifest. All inputs are synthetic, never a broadcast clip.
DM02_CHECK = r"""
import assert from 'node:assert/strict';
import {buildDm02Bytes, separateDm02, decodeDm02} from './source/concepts/akina/neon/codec.mjs';
function vowel(f0) {
  return {f0,driveDb:-30,f1:650,f2:1500,f3:3200,nasal:0,constr:0.4,place:0.8};
}
const rows = (f0,tail) => buildDm02Bytes([
  ...Array(18).fill(vowel(f0)), ...Array(6).fill({...vowel(f0),driveDb:-45}),
  ...Array(6).fill({...vowel(f0),f0:0,constr:1}),
  ...Array(24).fill({f0:0,driveDb:-96}), ...Array(24).fill(vowel(tail))
]);
const a = separateDm02(rows(240,240),{seed:3});
const b = separateDm02(rows(360,360),{seed:3});
assert.notDeepEqual(a.stems.vt_per,b.stems.vt_per);
for (const key of ['vt_breath','cloud_noi','air_noi','vfric_rel','unv_ola']) {
  const x=a.stems[key], y=b.stems[key];
  assert(x.length===a.out.length && x.some(v=>v!==0));
  assert(x.every((v,i)=>Number.isFinite(v) && v===y[i]));
}
assert.deepEqual(a.out.slice(0,20*480),decodeDm02(rows(240,360),{seed:3}).slice(0,20*480));
"""


def verify_independent_dm02(folder):
    run("node", "--input-type=module", "-e", DM02_CHECK, cwd=folder, timeout=10)
    # Require the actual CLI to reject an invalid fitted voice. The clock
    # probe then tests the approved pair. A symbolic fallback is not allowed.
    with tempfile.TemporaryDirectory() as tmp:
        raw = b'{"A":null,"P":false}'
        laws = hashlib.sha256(raw).hexdigest()
        units = json.dumps({"model": laws, "unit": {}}).encode()
        (Path(tmp)/"voice.laws.json").write_bytes(raw)
        (Path(tmp)/"units.json").write_bytes(units)
        env = dict(PATH=os.environ["PATH"], HOME=tmp, KOKORO_DIR=tmp,
                   KOKORO_LAWS_SHA256=laws, KOKORO_UNITS_SHA256=hashlib.sha256(units).hexdigest())
        result = subprocess.run(["node", "source/" + KOKORO_ENTRY, "--dm02"],
            input=json.dumps({"text":"きょー、あっけ","moras":["キョ","ー","ア","ッ","ケ"]}).encode(),
            cwd=folder, env=env, capture_output=True, timeout=10)
        if result.returncode != 1 or result.stdout or result.stderr.strip() not in (
                b"Kokoro rejected: render", b"Kokoro rejected: voice"):
            raise ValueError("DM02 must require the fitted voice")


def audition_status(root, active, sha, key, pair, mode):
    # Local pin only during an explicit listening comparison. Neon and upstream
    # fetches continue. Remove the pin under sync.lock to resume promotion.
    pin = root/"dm02-audition.id"
    if not pin.exists():
        return None
    keep = pin.read_text().strip()
    if (not re.fullmatch("[0-9a-f]{64}", keep) or active.get("id") != keep
            or active.get("kokoro_format") != "dm02" or mode != "dm02"
            or not pair or active.get("kokoro") != pair
            or not release_matches(root/"Genesis"/keep, keep)):
        raise ValueError("invalid DM02 audition binding")
    return dict(head=sha, version=keep, candidate=key, changed=False, audition=True)


def verify_genesis(folder):
    checked_rules = False
    # Only tests declared by the same commit and staged with the renderer.
    if (folder/"release.json").exists():
        data = (folder/"release.json").read_bytes()
        files, tests = manifest(data)
        # Keep the station reader deadline even under macOS background scheduling.
        # Do not start competing test workers while checking this release.
        run("node", "--test", "--test-concurrency=1", *["source/" + t for t in tests], cwd=folder, timeout=60)
        probe = json.loads(data).get("clock_probe")
        if probe is not None:
            wanted = os.environ.get("KOKORO_FORMAT", "fs01")
            if wanted not in ("fs01", "dm02") or (wanted == "dm02" and (folder/"model.json").is_file()):
                raise ValueError("incompatible Kokoro format")
            if wanted == "dm02" and KOKORO_ENTRY in files:
                verify_independent_dm02(folder)
            verify_probe(partial(run, private=True), folder, probe, kokoro=KOKORO_ENTRY in files, dm02=wanted == "dm02")
            checked_rules = KOKORO_ENTRY in files
    smoke(folder)
    return checked_rules


def release_id(blobs):
    digest = hashlib.sha256()
    for name, blob in sorted(blobs.items()):
        digest.update(name.encode()+b"\0"+hashlib.sha256(blob).digest())
    return digest.hexdigest()


def release_matches(folder, key):
    """Check the whole tree, including the optional sieve and any extra files."""
    if folder.is_symlink() or not folder.is_dir():
        return False
    blobs = {}
    for path in folder.rglob("*"):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            return False
        if path.is_file():
            blobs[path.relative_to(folder).as_posix()] = path.read_bytes()
    return release_id(blobs) == key


def verify_previous(root, old):
    key = old.get("id")
    if not isinstance(key, str) or not re.fullmatch("[0-9a-f]{64}", key):
        raise ValueError("invalid previous release")
    folder = root/"Genesis"/key
    if not release_matches(folder, key) or bool(old.get("model")) != (folder/"model.json").is_file():
        raise ValueError("previous release changed")
    pair = kokoro_pair() if (folder/"source"/KOKORO_ENTRY).is_file() else None
    if pair and old.get("kokoro_format", "fs01") != os.environ.get("KOKORO_FORMAT", "fs01"):
        raise ValueError("restore the intended Kokoro format first")
    if old.get("kokoro") and old["kokoro"] != pair:
        raise ValueError("restore the previously verified Kokoro pair first")
    verify_genesis(folder)
    if not release_matches(folder, key) or (pair and kokoro_pair() != pair):
        raise ValueError("previous release changed during verification")
    if pair:
        # Pre-adapter releases only acquire a binding after full verification.
        old["kokoro"] = pair


def stage(root, repo, ref, branch, files):
    sha = run("git", "rev-parse", ref, cwd=repo).decode().strip()
    blobs = {name: run("git", "show", f"{sha}:{src}", cwd=repo) for name, src in files.items()}
    if branch == "Genesis":
        # Pin the station's band adjustment with the exact renderer under test.
        blobs["band.cjs"] = Path(__file__).with_name("band.cjs").read_bytes()
        blobs.update(release_dependencies(repo, sha))
    model = root/"approved-model.json"
    if branch == "Genesis" and model.exists():
        if model.stat().st_size > 65536:
            raise ValueError("oversized model")
        blobs["model.json"] = model.read_bytes()
    key = release_id(blobs)
    pair = kokoro_pair() if "source/" + KOKORO_ENTRY in blobs else None
    pointer = root/(branch+".json")
    state = read(pointer)
    active = state.get("active", {})
    if branch == "Genesis" and active.get("manifest") and "release.json" not in blobs:
        raise ValueError("Genesis runtime manifest disappeared; retain active release")
    versions = root/branch
    versions.mkdir(exist_ok=True)
    dest = versions/key
    if branch == "Genesis" and active.get("kokoro") and not pair:
        raise ValueError("Kokoro entry disappeared; retain active release")
    # Missing configuration must not silently select a different renderer.
    # Explicit choices use the same release and clock checks in either direction.
    mode = os.environ.get("KOKORO_FORMAT") if pair else None
    if pair and mode is None and active.get("kokoro_format", "fs01") != "fs01":
        raise ValueError("missing Kokoro format selection")
    if mode is None:
        mode = "fs01"
    if branch == "Genesis":
        pinned = audition_status(root, active, sha, key, pair, mode)
        if pinned is not None:
            return pinned
    if (active.get("id") == key and active.get("kokoro") == pair
            and active.get("kokoro_format", "fs01") == mode
            and active.get("model") == ("model.json" in blobs)
            and bool(active.get("manifest")) == ("release.json" in blobs)
            and release_matches(dest, key)):
        return dict(head=sha, version=key, changed=False)
    with tempfile.TemporaryDirectory(dir=versions) as tmp:
        folder = Path(tmp)
        for name, blob in blobs.items():
            (folder/name).parent.mkdir(parents=True, exist_ok=True)
            (folder/name).write_bytes(blob)
        if branch == "Genesis":
            checked_rules = verify_genesis(folder)
        else:
            run("node", "--test", "test/dm01_codec.test.mjs", cwd=folder)
        if branch == "Genesis" and not release_matches(folder, key):
            raise ValueError("Genesis tests changed staged content")
        if not dest.exists():
            folder.rename(dest)
        elif not release_matches(dest, key):
            raise ValueError("release content mismatch")
    candidate = dict(id=key, commit=sha, model="model.json" in blobs)
    if branch == "Genesis" and "release.json" in blobs:
        candidate["manifest"] = True
    if pair:
        if kokoro_pair() != pair:
            raise ValueError("Kokoro pair changed during staging")
        candidate["kokoro"] = pair
        if mode == "dm02":
            candidate["kokoro_format"] = mode
        if checked_rules is True:
            candidate["rules"] = "ON"
    publish(pointer, dict(active=candidate, previous=active, time=int(time.time())))
    return dict(head=sha, version=key, changed=True)


def sync(root, remote, rollback=False, *, pair_only=False):
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (root/"sync.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
        hold = root/"hold"
        selected_pair(root)
        if rollback or pair_only:
            if pair_only and (rollback or hold.exists() or (root/"off").exists() or (root/"approved-model.json").exists()):
                raise ValueError("private switch unavailable")
            if (root/"dm02-audition.id").exists():
                raise ValueError("release the DM02 audition pin before rollback")
            path = root/"Genesis.json"
            state = read(path)
            old = state.get("previous")
            if pair_only:
                active, key = state["active"], kokoro_pair()
                if active.get("kokoro") == key:
                    return True
                # Only the previously verified pair on this exact FS01 release.
                if (not old or not active.get("kokoro") or active.get("model")
                        or active.get("kokoro_format", "fs01") != "fs01"
                        or dict(active, kokoro=key) != old):
                    raise ValueError("use regular sync for a new release or pair")
            if not old:
                raise ValueError("no previous release; use off for the embedded renderer")
            verify_previous(root, old)
            if rollback:
                hold.touch()
            publish(path, dict(active=old, previous=state["active"], time=int(time.time())))
            return True
        if hold.exists() or (root/"off").exists():
            return True
        repo = root/"cache.git"
        if not repo.exists():
            run("git", "init", "--bare", "cache.git", cwd=root)
        status = {}
        for branch, files in (("Genesis", GENESIS), ("Neon", NEON)):
            ref = "refs/heads/"+branch
            try:
                run("git", "fetch", "--quiet", "--depth=1", "--no-tags", remote,
                    "+"+ref+":"+ref, cwd=repo, timeout=45)
                status[branch] = stage(root, repo, ref, branch, files)
            except Exception as exc:
                status[branch] = dict(error=type(exc).__name__ if isinstance(exc, subprocess.TimeoutExpired)
                                      else str(exc)[:180])
            publish(root/"status.json", dict(time=int(time.time()), branches=status))
        return all("error" not in item for item in status.values())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rollback", action="store_true")
    parser.add_argument("--pair-only", action="store_true",
                        help="activate the selected current/previous FS01 pair locally without fetching")
    args = parser.parse_args()
    os.umask(0o077)
    directory = Path.home()/".local/share/nukumi-genesis/engines"
    remote = os.environ.get("NUKUMI_LAB_REMOTE", "https://github.com/poidowl/TTS-LABO.git")
    if not sync(directory, remote, args.rollback, pair_only=args.pair_only):
        raise SystemExit(1)
