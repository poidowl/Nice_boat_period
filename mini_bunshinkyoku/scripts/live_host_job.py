#!/usr/bin/env python3
"""live_host_job.py — M6 / GALLERIA（PC）側で 1 件の machine_request を実行する部品。

M1 の live_autodeploy（live_hosts.py）が ssh でこのファイルを ~/nukumi_live_runner/ に配り、
切り離して起動する（M6/GALLERIA に常駐ジョブは置かない）。
  python3 live_host_job.py <host> <key> <sha> <request.json>
- LIVE の sha を ~/TTS-LABO から git archive で ~/nukumi_live_runner/releases/<sha> に取り出す（同期中の作業ツリーは触らない・汚さない）。
- ホワイトリストの検証と実行は M1 と同じ live_autodeploy.py の validate_request / do_request をそのまま使う。
- 最低優先度（nice 19、macOS は taskpolicy -b、Linux は ionice -c3）で実行。
- 結果は ~/nukumi_live_runner/results/<key>.json に原子的に書く。M1 が取りに来る。
- 止める: ~/nukumi_autofix/live_runner.off
"""
import json, os, shutil, subprocess, sys, time
from pathlib import Path


def _on_galleria():
    import socket
    return socket.gethostname().lower().startswith("galleria")



HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
if _on_galleria():
    # import 時の .pyc も USB ではなく tmpfs に書く
    os.environ["PYTHONPYCACHEPREFIX"] = "/dev/shm/nukumi_live_runner/cache/pyc"
import live_autodeploy as la  # noqa: E402

HOME = Path.home()
ON_GALLERIA = _on_galleria()
# GALLERIA は USB ディスク（/dev/sda1）から起動しているので、作業場所は RAM ディスク（tmpfs）の /dev/shm に置く。
# M6 は内蔵 SSD なのでホームのまま。
RUN = Path("/dev/shm/nukumi_live_runner") if ON_GALLERIA else HOME / "nukumi_live_runner"
REL = RUN / "releases"
RES = RUN / "results"
REPO = HOME / "TTS-LABO"
OFF = HOME / "nukumi_autofix" / "live_runner.off"
HOSTS = ("m6", "galleria")


def find(cands):
    for c in cands:
        if Path(c).exists():
            return c
    return None


NODE = find([HOME / ".local/bin/node", Path("/usr/local/bin/node"), Path("/opt/homebrew/bin/node"), Path("/usr/bin/node")]) or "node"
NPM = find([HOME / ".local/bin/npm", Path("/usr/local/bin/npm"), Path("/opt/homebrew/bin/npm"), Path("/usr/bin/npm")]) or "npm"
PY = sys.executable or "/usr/bin/python3"
GIT = find([Path("/usr/bin/git"), Path("/usr/local/bin/git")]) or "git"
LOW = []
if sys.platform == "darwin" and Path("/usr/sbin/taskpolicy").exists():
    LOW += ["/usr/sbin/taskpolicy", "-b"]
LOW += ["/usr/bin/nice", "-n", "19"]
if sys.platform.startswith("linux") and Path("/usr/bin/ionice").exists():
    LOW += ["/usr/bin/ionice", "-c", "3"]


def configure(host):
    la.BASE = RUN
    la.REL = REL
    la.DATA = RUN / "data"
    la.VENV = RUN / "venv"
    la.NODE = NODE
    la.PY = PY
    la.GIT = GIT
    la.LOWPRIO = LOW
    if ON_GALLERIA:
        for sub in ("tmp", "cache/pip", "cache/npm", "cache/hf"):
            (RUN / sub).mkdir(parents=True, exist_ok=True)
        os.environ.update(TMPDIR=str(RUN / "tmp"), PIP_CACHE_DIR=str(RUN / "cache/pip"),
                          npm_config_cache=str(RUN / "cache/npm"), HF_HOME=str(RUN / "cache/hf"),
                          XDG_CACHE_HOME=str(RUN / "cache"), PYTHONPYCACHEPREFIX=str(RUN / "cache/pyc"))
    la.ENV = dict(os.environ, PATH=str(HOME / ".local/bin") + ":/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin",
                  GIT_TERMINAL_PROMPT="0")
    orig = la.run

    def run_npm(cmd, cwd=None, timeout=300, low=False):
        cmd = [NPM if c == "/usr/local/bin/npm" else c for c in cmd]
        return orig(cmd, cwd=cwd, timeout=timeout, low=low)
    la.run = run_npm
    la._host = host


def make_release(sha):
    d = REL / sha
    if (d / ".live_runner_ready").exists():
        return d
    REL.mkdir(parents=True, exist_ok=True)
    tmp = REL / (".%s.tmp" % sha)
    if tmp.exists():
        shutil.rmtree(tmp)
    tmp.mkdir()
    tar = REL / (".%s.tar" % sha)
    rc, out = la.run([GIT, "-C", str(REPO), "archive", "--format=tar", "-o", str(tar), sha], timeout=300)
    if rc:
        la.run([GIT, "-C", str(REPO), "fetch", "--quiet", "origin", "LIVE"], timeout=180)
        rc, out = la.run([GIT, "-C", str(REPO), "archive", "--format=tar", "-o", str(tar), sha], timeout=300)
    if rc:
        raise RuntimeError("git archive %s failed: %s" % (sha[:7], la.tail(out, 3)))
    rc, out = la.run(["/usr/bin/tar", "-xf", str(tar), "-C", str(tmp)], timeout=300)
    tar.unlink()
    if rc:
        raise RuntimeError("tar extract failed: %s" % la.tail(out, 3))
    (tmp / ".live_runner_ready").write_text(sha)
    if d.exists():
        shutil.rmtree(d)
    os.replace(tmp, d)
    rels = sorted([p for p in REL.iterdir() if p.is_dir() and not p.name.startswith(".")], key=lambda p: p.stat().st_mtime, reverse=True)
    for p in rels[4:]:
        shutil.rmtree(p, ignore_errors=True)
    return d


def ensure_pip():
    """venv が無い/pip が無いホスト（GALLERIA は ensurepip が無い）でも pip_install が通るように、
    pip 本体（pip.pyz）を取ってきて venv の python で動かす。システムの python には何も入れない。"""
    vpy = la.VENV / "bin/python"
    if not vpy.exists():
        la.run([PY, "-m", "venv", str(la.VENV)], timeout=300)
    if not vpy.exists():
        shutil.rmtree(la.VENV, ignore_errors=True)
        (la.VENV / "bin").mkdir(parents=True)
        os.symlink(PY, str(vpy))
    if la.run([str(vpy), "-m", "pip", "--version"], timeout=60)[0] == 0:
        return None
    pyz = RUN / "pip.pyz"
    if not pyz.exists():
        rc, out = la.run(["/usr/bin/curl", "-fsSL", "--retry", "3", "-o", str(pyz) + ".part", "https://bootstrap.pypa.io/pip/pip.pyz"], timeout=300)
        if rc:
            return "cannot fetch pip.pyz: " + la.tail(out, 3)
        os.replace(str(pyz) + ".part", str(pyz))
    site = la.run([str(vpy), "-c", "import sysconfig; print(sysconfig.get_paths()['purelib'])"], timeout=60)[1].strip().splitlines()[-1]
    Path(site).mkdir(parents=True, exist_ok=True)
    (Path(site) / "pip_pyz_boot.pth").write_text("import sys; sys.path.insert(0, %r)" % str(pyz) + chr(10))
    rc, out = la.run([str(vpy), "-m", "pip", "--version"], timeout=60)
    return None if rc == 0 else "pip bootstrap failed: " + la.tail(out, 3)


def fstype(path):
    p = subprocess.run(["findmnt", "-no", "FSTYPE", "-T", str(path)], capture_output=True, text=True, timeout=30)
    return (p.stdout or "").strip()


def galleria_guard():
    """GALLERIA: 作業場所が tmpfs でなければ実行しない（USB への書き込みを構造的に不可能にする）。"""
    if not ON_GALLERIA:
        return None
    RUN.mkdir(parents=True, exist_ok=True)
    bad = []
    for d in (RUN, RUN / "tmp", RUN / "cache"):
        d.mkdir(parents=True, exist_ok=True)
        ft = fstype(d)
        if ft != "tmpfs":
            bad.append("%s is %s" % (d, ft or "unknown"))
    if bad:
        return "refused: work dir not on tmpfs: " + "; ".join(bad)
    used = sum(f.stat().st_size for f in RUN.rglob("*") if f.is_file())
    free = shutil.disk_usage(str(RUN)).free
    if used > 6 * 2**30 or free < 2 * 2**30:
        # 古い release と キャッシュを捨てて作り直せるようにする
        for sub in ("releases", "cache"):
            shutil.rmtree(RUN / sub, ignore_errors=True)
    return None


def write_result(key, obj):
    RES.mkdir(parents=True, exist_ok=True)
    tmp = RES / (".%s.tmp" % key)
    tmp.write_text(json.dumps(obj, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    os.replace(tmp, RES / ("%s.json" % key))


def main():
    host, key, sha, reqf = sys.argv[1:5]
    if host not in HOSTS or not la.SAFE_NAME.fullmatch(key):
        sys.exit(2)
    req = json.loads(Path(reqf).read_text(encoding="utf-8"))
    (RUN / "jobs").mkdir(parents=True, exist_ok=True)
    (RUN / "jobs" / ("%s.pid" % key)).write_text(str(os.getpid()))
    base = {"key": key, "id": req.get("id"), "host": host, "sha": sha, "action": req.get("action"),
            "args": req.get("args") or {}, "machine": os.uname().nodename}
    if OFF.exists():
        write_result(key, dict(base, state="off", ok=False, result="live_runner.off present on %s" % host, at=la.now_jst()))
        return
    configure(host)
    gerr = galleria_guard()
    if gerr:
        write_result(key, dict(base, state="done", ok=False, result=gerr, at=la.now_jst(), live_sha=sha))
        return
    t0 = time.time()
    started = la.now_jst()
    try:
        err = la.validate_request(req)
        if err:
            ok, res = False, "rejected: " + err
        elif req.get("host", "m1") != host:
            ok, res = False, "request host %r is not %s" % (req.get("host"), host)
        elif req["action"] == "pip_install":
            make_release(sha)
            perr = ensure_pip()
            if perr:
                ok, res = False, perr
            else:
                ok, res = la.do_request(req, REL / sha)
        elif req["action"] == "rerun":
            d = make_release(sha)
            ok, out, results = la.run_tests(d)
            res = "\n".join("%s rc=%s (%ss)\n%s" % (t["test"], t["rc"], t["sec"], t["tail"]) for t in results) or out
        else:
            d = make_release(sha)
            ok, res = la.do_request(req, d)
    except Exception as e:
        ok, res = False, "runner error: %s" % e
    write_result(key, dict(base, state="done", ok=bool(ok), sec=round(time.time() - t0, 1), started=started,
                           result=str(res)[-6000:], at=la.now_jst(), node=str(NODE), python=str(PY), live_sha=sha,
                           work_dir=str(RUN), work_fstype=fstype(RUN)))


if __name__ == "__main__":
    main()
