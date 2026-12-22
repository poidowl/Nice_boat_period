"""Stage TTS-LABO releases independently from the broadcast checkout (macOS/Linux)."""
import argparse
import array
import fcntl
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

from genesis_clock_gate import verify_probe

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


def run(*cmd, cwd, data=None, timeout=30):
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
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


def verify_genesis(folder):
    # Only tests declared by the same commit and staged with the renderer.
    if (folder/"release.json").exists():
        _, tests = manifest((folder/"release.json").read_bytes())
        run("node", "--test", *["source/" + t for t in tests], cwd=folder, timeout=60)
        probe = json.loads((folder/"release.json").read_bytes()).get("clock_probe")
        if probe is not None:
            verify_probe(run, folder, probe)
    smoke(folder)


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
    digest = hashlib.sha256()
    for name, blob in sorted(blobs.items()):
        digest.update(name.encode()+b"\0"+hashlib.sha256(blob).digest())
    key = digest.hexdigest()
    pointer = root/(branch+".json")
    state = read(pointer)
    active = state.get("active", {})
    if branch == "Genesis" and active.get("manifest") and "release.json" not in blobs:
        raise ValueError("Genesis runtime manifest disappeared; retain active release")
    versions = root/branch
    versions.mkdir(exist_ok=True)
    dest = versions/key
    if active.get("id") == key and all((dest/name).is_file() and (dest/name).read_bytes() == blob
                                        for name, blob in blobs.items()):
        return dict(head=sha, version=key, changed=False)
    with tempfile.TemporaryDirectory(dir=versions) as tmp:
        folder = Path(tmp)
        for name, blob in blobs.items():
            (folder/name).parent.mkdir(parents=True, exist_ok=True)
            (folder/name).write_bytes(blob)
        if branch == "Genesis":
            verify_genesis(folder)
        else:
            run("node", "--test", "test/dm01_codec.test.mjs", cwd=folder)
        if branch == "Genesis" and (
            {f.relative_to(folder).as_posix() for f in folder.rglob("*") if f.is_file() or f.is_symlink()} != set(blobs)
            or any((folder/name).is_symlink() or (folder/name).read_bytes() != blob
                   for name, blob in blobs.items())
        ):
            raise ValueError("Genesis tests changed staged content")
        if not dest.exists():
            folder.rename(dest)
        elif not all((dest/name).read_bytes() == blob for name, blob in blobs.items()):
            raise ValueError("release content mismatch")
    candidate = dict(id=key, commit=sha, model="model.json" in blobs)
    if branch == "Genesis" and "release.json" in blobs:
        candidate["manifest"] = True
    publish(pointer, dict(active=candidate, previous=active, time=int(time.time())))
    return dict(head=sha, version=key, changed=True)


def sync(root, remote, rollback=False):
    root.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (root/"sync.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
        hold = root/"hold"
        if rollback:
            path = root/"Genesis.json"
            state = read(path)
            old = state.get("previous")
            if not old:
                raise ValueError("no previous release; use off for the embedded renderer")
            verify_genesis(root/"Genesis"/old["id"])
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
    args = parser.parse_args()
    os.umask(0o077)
    directory = Path.home()/".local/share/nukumi-genesis/engines"
    remote = os.environ.get("NUKUMI_LAB_REMOTE", "https://github.com/poidowl/TTS-LABO.git")
    if not sync(directory, remote, args.rollback):
        raise SystemExit(1)
