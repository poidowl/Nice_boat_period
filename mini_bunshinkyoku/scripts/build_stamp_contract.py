"""Build the selected Git revision, then verify the executable's actual HUD label."""
import argparse
import datetime as dt
import os
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

CRATE = Path(__file__).resolve().parents[1]
JST = dt.timezone(dt.timedelta(hours=9))


def git(*args):
    return subprocess.check_output(["git", "-C", str(CRATE), *args], text=True).strip()


def metadata(revision):
    if not re.fullmatch(r"[0-9a-f]{40}", revision) or git("rev-parse", "HEAD") != revision:
        raise ValueError("deployment revision does not match checkout HEAD")
    short = git("rev-parse", "--short=7", revision)
    epoch = git("log", "-1", "--format=%ct", revision)
    if not re.fullmatch(r"[0-9a-f]{7,12}", short) or not revision.startswith(short) or not epoch.isdecimal():
        raise ValueError("invalid Git identity")
    pr = ""
    for subject in git("log", "--first-parent", "--format=%s", "-80").splitlines():
        match = re.search(r"^Merge pull request #([0-9]+) from|^Merge #([0-9]+):|\(#([0-9]+)\)$", subject.strip())
        if match:
            pr = str(int(next(x for x in match.groups() if x is not None)))
            break
    date = dt.datetime.fromtimestamp(int(epoch), JST).strftime("%m/%d %H:%M JST")
    display = (f"#{pr} · " if pr else "") + f"{short} · {date}"
    env = dict(BUILD_STAMP_PR=pr, BUILD_STAMP_SHA=short,
               BUILD_STAMP_EPOCH=epoch, BUILD_STAMP_REVISION=revision)
    return env, revision + "\n" + display + "\n"


def accepts(returncode, observed, expected):
    return returncode == 0 and bool(expected) and observed == expected


MYNA_ABI = b"MYNA/1 1280x720@30 rgb24 s16le/24000/1\n"
SIDECARS = ("yosouya_kouzu", "mimi_kansa", "daihon_kobo")


def check(revision, binary, blood=False):
    _, expected = metadata(revision)
    result = subprocess.run([str(Path(binary).resolve()), "--build-stamp"],
                            capture_output=True, text=True, timeout=10)
    if not accepts(result.returncode, result.stdout, expected):
        raise ValueError(f"build stamp mismatch: expected {expected!r}, got {result.stdout!r}")
    if blood:
        probe = subprocess.run([str(Path(binary).resolve()), "--probe"],
                               capture_output=True, timeout=5)
        if probe.returncode or probe.stdout != MYNA_ABI:
            raise ValueError("selected Blood sender missing or incompatible")
        # A valid marker alone does not prove that the observation path works.
        header = bytearray(48)
        header[:10] = b"MYN\x01\x01\x02\x00\x00\x12\x01"
        ledger = subprocess.run([str(Path(binary).resolve()), "--audit"],
                                capture_output=True, input=bytes(header), timeout=5)
        row = json.loads(ledger.stdout)
        if ledger.returncode or not isinstance(row, dict) or any(
                row.get(k) != v for k, v in {"frame": 1, "actor": 1, "op": 1, "observed": 1, "ja_flash": 0}.items()):
            raise ValueError("invalid MYNA/1 operation replay")
    print("[build_stamp] verified", expected.splitlines()[-1])


def stage_blood(target, env):
    # Never replace a Cargo-managed application with a different executable.
    # Sidecars stay in release/. The integrated executable stays in myna/.
    if not target or Path(target).resolve() == (CRATE / "target").resolve():
        raise ValueError("select a separate --target-dir for Blood staging")
    opts = {**os.environ, **env, "CARGO_TARGET_DIR": str(Path(target).resolve())}
    bins = [arg for name in SIDECARS for arg in ("--bin", name)]
    subprocess.run(["cargo", "build", "--release", "--quiet", *bins],
                   cwd=CRATE, env=opts, check=True)
    subprocess.run(["bash", "myna/build.sh"], cwd=CRATE, env=opts, check=True)


def install(revision, source, dest, blood=False):
    """Check a staged copy before replacing any existing executable."""
    source, dest = Path(source), Path(dest)
    names = ("mini_bunshinkyoku", *SIDECARS)
    dest.mkdir(parents=True, exist_ok=True)
    staged = []
    try:
        for name in names:
            tmp = dest / (name + ".new")
            staged.append((tmp, dest / name))
            origin = source.parent / "myna" if blood and name == names[0] else source
            shutil.copy2(origin / name, tmp)
        check(revision, staged[0][0], blood=blood)
        for tmp, target in reversed(staged):
            os.replace(tmp, target)
    finally:
        for tmp, _ in staged:
            tmp.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="action", required=True)
    for action in ("build", "check", "install"):
        s = sub.add_parser(action)
        s.add_argument("revision")
        # An older auto-sync process can still be running when it checks
        # out this script. Do not let it install Rust and restart twice.
        mode = s.add_mutually_exclusive_group(required=True)
        mode.add_argument("--rust", action="store_true")
        mode.add_argument("--blood", action="store_true")
        if action == "build":
            s.add_argument("--target-dir")
        elif action == "check":
            s.add_argument("binary")
        else:
            s.add_argument("source")
            s.add_argument("dest")
    a = parser.parse_args()
    try:
        if a.action == "build":
            env, _ = metadata(a.revision)
            if a.blood:
                stage_blood(a.target_dir, env)
                return 0
            cmd = ["cargo", "build", "--release", "--quiet"]
            if a.target_dir:
                cmd += ["--target-dir", a.target_dir]
            subprocess.run(cmd, cwd=CRATE, env={**os.environ, **env}, check=True)
        elif a.action == "check":
            check(a.revision, a.binary, a.blood)
        else:
            install(a.revision, a.source, a.dest, a.blood)
        return 0
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        print(f"[build_stamp] REJECT: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
