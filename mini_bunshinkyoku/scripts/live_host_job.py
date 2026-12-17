#!/usr/bin/env python3
"""live_host_job.py — M6 / GALLERIA（PC）側で 1 件の machine_request を実行する部品。

M1 の live_autodeploy（live_hosts.py）が ssh でこのファイルを ~/nukumi_live_runner/ に配り、
切り離して起動する（M6/GALLERIA に常駐ジョブは置かない）。
  python3 live_host_job.py <host> <key> <sha> <request.json>
  python3 live_host_job.py <host> --capabilities        … この機で何ができるか（VOICEVOX・非公開の声・使えるブランチ等）を JSON で出す
- LIVE の sha を ~/TTS-LABO から git archive で ~/nukumi_live_runner/releases/<sha> に取り出す（同期中の作業ツリーは触らない・汚さない）。
  依頼に "ref"（例 "AKINA"）があれば、そのブランチの先頭（または commit sha）を origin から取ってきて、その版を取り出す。
- ホワイトリストの検証と実行は M1 と同じ live_autodeploy.py の validate_request / do_request をそのまま使う。
- 最低優先度（nice 19、macOS は taskpolicy -b、Linux は ionice -c3）で実行。
- 結果は ~/nukumi_live_runner/results/<key>.json に原子的に書く。M1 が取りに来る。
- 止める: ~/nukumi_autofix/live_runner.off
"""
import json, os, re, shutil, subprocess, sys, time, urllib.request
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
    """path が載っているファイルシステムの種類。Linux は findmnt、macOS（findmnt が無い）は df + mount。"""
    try:
        if Path("/usr/bin/findmnt").exists() or shutil.which("findmnt"):
            p = subprocess.run(["findmnt", "-no", "FSTYPE", "-T", str(path)], capture_output=True, text=True, timeout=30)
            return (p.stdout or "").strip()
        dev = subprocess.run(["/bin/df", "-P", str(path)], capture_output=True, text=True, timeout=30).stdout.splitlines()[-1].split()[0]
        for line in subprocess.run(["/sbin/mount"], capture_output=True, text=True, timeout=30).stdout.splitlines():
            m = re.match(r"(\S+) on (.+) \(([^,)]+)", line)
            if m and m.group(1) == dev:
                return m.group(3).strip()
        return "unknown"
    except Exception as e:
        return "unknown (%s)" % type(e).__name__


# ---------------- 実行環境（VOICEVOX・非公開の声）と capabilities ----------------
# 置き場所は ~/nukumi_autofix/live_runner_caps.json で上書きできる（ツナギが別の場所に置いた場合）:
#   {"VOICEVOX_URL": "http://127.0.0.1:50021", "NUKUMI_PRIVATE_VOICE_DIR": "/path/to/dir"}
CAPS_CONF = HOME / "nukumi_autofix" / "live_runner_caps.json"
REF_BRANCHES = ("LIVE", "AKINA", "Astra")


def caps_conf():
    try:
        c = json.loads(CAPS_CONF.read_text(encoding="utf-8"))
        return c if isinstance(c, dict) else {}
    except Exception:
        return {}


def voicevox_url():
    return str(caps_conf().get("VOICEVOX_URL") or os.environ.get("VOICEVOX_URL") or "http://127.0.0.1:50021").rstrip("/")


def private_voice_dir():
    # 既定の置き場所は LOCAL.md のとおり M6 ~/nukumi-private、GALLERIA /dev/shm/nukumi-private
    default = Path("/dev/shm/nukumi-private") if ON_GALLERIA else HOME / "nukumi-private"
    return Path(str(caps_conf().get("NUKUMI_PRIVATE_VOICE_DIR") or os.environ.get("NUKUMI_PRIVATE_VOICE_DIR") or default)).expanduser()


def akina_worktree():
    return Path(str(caps_conf().get("AKINA_WORKTREE") or (HOME / "TTS-LABO-AKINA"))).expanduser()


def job_env(release):
    """依頼のスクリプトに渡す環境変数。"""
    env = {"VOICEVOX_URL": voicevox_url(), "NUKUMI_PRIVATE_VOICE_DIR": str(private_voice_dir()),
           "LIVE_RELEASE_DIR": str(release), "LIVE_WORK_DIR": str(RUN / "script_work"),
           "AKINA_WORKTREE": str(akina_worktree()), "PYTHONDONTWRITEBYTECODE": "1"}
    pinned = ensure_pinned_hosts()
    if pinned.get("bd06fe1"):
        env["AKINA_R8_HOST"] = pinned["bd06fe1"]
    if pinned.get("108a3a6"):
        env["AKINA_VOICED1_HOST"] = pinned["108a3a6"]
    return env


def http_get(url, timeout=4):
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return r.read().decode("utf-8", "replace")


def dir_summary(d):
    d = Path(d)
    if not d.is_dir():
        return {"dir": str(d), "present": False, "files": 0, "bytes": 0}
    # 中身・ファイル名・数は載せない（あるかどうかだけ）
    present = d.is_dir() and any(f.is_file() for f in d.rglob("*"))
    return {"dir": str(d), "present": bool(present)}


def git_out(*a, timeout=120):
    return la.run([GIT, "-C", str(REPO)] + list(a), timeout=timeout)


def resolve_ref(ref):
    """ref（ブランチ名か commit sha）を origin から取ってきて commit sha にする。"""
    if la.REF_SHA.fullmatch(ref):
        if git_out("cat-file", "-e", ref + "^{commit}")[0] != 0:
            git_out("fetch", "--quiet", "origin", ref, timeout=180)
        rc, out = git_out("rev-parse", "--verify", "--quiet", ref + "^{commit}")
    else:
        git_out("fetch", "--quiet", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (ref, ref), timeout=180)
        rc, out = git_out("rev-parse", "--verify", "--quiet", "refs/remotes/origin/%s^{commit}" % ref)
        if rc:
            rc, out = git_out("rev-parse", "--verify", "--quiet", "refs/heads/%s^{commit}" % ref)
    sha = out.strip().splitlines()[-1] if out.strip() else ""
    if rc or not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise RuntimeError("ref not found on origin: %s" % ref)
    return sha


# AKINA voiced が要求する、固定された本体 akina.cjs（Nice_boat_period の commit と SHA-256）。
# 手元の Nice_boat_period_minimal にあればそこから、無ければ GitHub の公開 raw から取り、SHA-256 が合う物だけを
# 作業場所の akina_hosts/ に置く（GALLERIA は /dev/shm の中）。
PINNED_HOSTS = {
    "bd06fe1": "0c6ca47e6e9c41e39b31efaa0dda96293cbaf5f7a012b8d8d48d7cc2acc8c997",
    "108a3a6": "bd832530f0ff6795d977b0dc2272fc3bb2e8f8532f9baf309c62125f0fc1ff1e",
}
HOST_SRC = "mini_bunshinkyoku/src/kuda/akina.cjs"


def sha256_file(p):
    import hashlib
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def ensure_pinned_hosts():
    out = {}
    d = RUN / "akina_hosts"
    local_repo = HOME / "Nice_boat_period_minimal"
    for pin, want in PINNED_HOSTS.items():
        dst = d / ("akina_%s.cjs" % pin)
        if dst.exists() and sha256_file(dst) == want:
            out[pin] = str(dst)
            continue
        data = None
        if (local_repo / ".git").exists():
            try:
                pr = subprocess.run([GIT, "-C", str(local_repo), "show", "%s:%s" % (pin, HOST_SRC)], capture_output=True, timeout=60)
                if pr.returncode == 0:
                    data = pr.stdout
            except Exception:
                data = None
        if data is None or __import__("hashlib").sha256(data).hexdigest() != want:
            try:
                with urllib.request.urlopen("https://raw.githubusercontent.com/poidowl/Nice_boat_period/%s/%s" % (pin, HOST_SRC), timeout=30) as r:
                    data = r.read()
            except Exception:
                data = None
        if data is not None and __import__("hashlib").sha256(data).hexdigest() == want:
            d.mkdir(parents=True, exist_ok=True)
            tmp = d / (".akina_%s.tmp" % pin)
            tmp.write_bytes(data)
            os.replace(tmp, dst)
            out[pin] = str(dst)
        else:
            out[pin] = None
    return out


def capabilities(host):
    url = voicevox_url()
    vv = {"url": url, "reachable": False, "version": None}
    try:
        vv["version"] = json.loads(http_get(url + "/version"))
        vv["reachable"] = True
    except Exception as e:
        vv["error"] = type(e).__name__
    refs = {}
    rc, out = git_out("ls-remote", "--heads", "origin", timeout=60)
    if rc == 0:
        remote = {l.split()[1][len("refs/heads/"):]: l.split()[0] for l in out.splitlines() if len(l.split()) == 2}
        for b in REF_BRANCHES:
            refs[b] = remote.get(b)
    try:
        du = shutil.disk_usage(str(RUN if RUN.exists() else RUN.parent))
        free = {"path": str(RUN), "free_gib": round(du.free / 2**30, 2), "fstype": fstype(RUN if RUN.exists() else RUN.parent)}
    except Exception as e:
        free = {"path": str(RUN), "error": str(e)}
    node_v = la.run([str(NODE), "--version"], timeout=20)[1].strip()
    wt = akina_worktree()
    wt_sha = None
    if wt.is_dir():
        rc, out = la.run([GIT, "-C", str(wt), "rev-parse", "HEAD"], timeout=30)
        wt_sha = out.strip() if rc == 0 else None
    try:
        shm = shutil.disk_usage("/dev/shm") if Path("/dev/shm").is_dir() else None
        shm_free = round(shm.free / 2**30, 2) if shm else None
    except Exception:
        shm_free = None
    return {
        "akina_worktree": {"dir": str(wt), "present": wt.is_dir(), "sha": wt_sha},
        "akina_pinned_hosts": ensure_pinned_hosts(),
        "tmpfs_free_gib": shm_free,
        "host": host, "machine": os.uname().nodename, "checked": la.now_jst(),
        "runner_off": OFF.exists(),
        "voicevox": vv,
        "private_voice": dir_summary(private_voice_dir()),
        "refs": refs,
        "actions": sorted(la.ACTIONS),
        "script_roots": ["concepts/live/<name>.mjs|.py", "concepts/**/<name>.mjs|.py"],
        "timeout_max_min": la.TIMEOUT_MAX_MIN,
        "job_env": ["VOICEVOX_URL", "NUKUMI_PRIVATE_VOICE_DIR", "LIVE_RELEASE_DIR", "LIVE_WORK_DIR", "AKINA_WORKTREE", "AKINA_R8_HOST", "AKINA_VOICED1_HOST"],
        "work_dir": free,
        "node": node_v, "python": sys.version.split()[0],
        "caps_conf": str(CAPS_CONF) if CAPS_CONF.exists() else None,
    }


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


def private_python(pack):
    """非公開パック用の python。パックの .venv があればそれ、無ければ 3.10 以上の python3。"""
    v = pack / ".venv" / "bin" / "python"
    if v.exists():
        return str(v)
    for c in (PY, "python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3", str(HOME / ".local/bin/python3")):
        rc, out = la.run([str(c), "-c", "import sys; print(sys.version_info[0]*100+sys.version_info[1])"], timeout=20)
        try:
            if rc == 0 and int(out.strip().splitlines()[-1]) >= 310:
                return str(c)
        except Exception:
            pass
    return str(PY)


def private_running(pack, script):
    """同じスクリプトが既にこの機で動いていれば、その pid（二重に走らせない）。"""
    rc, out = la.run(["/bin/ps", "-axo", "pid=,command="], timeout=20)
    me = str(os.getpid())
    for line in out.splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) == 2 and parts[0] != me and script in parts[1] and "live_host_job" not in parts[1]:
            cwd_ok = True
            if sys.platform.startswith("linux"):
                try:
                    cwd_ok = os.path.realpath("/proc/%s/cwd" % parts[0]) == os.path.realpath(str(pack))
                except Exception:
                    cwd_ok = False
            if cwd_ok:
                return parts[0]
    return None


def run_private(req, key):
    args = req.get("args") or {}
    pack = private_voice_dir()
    if not pack.is_dir():
        return False, "private pack missing: NUKUMI_PRIVATE_VOICE_DIR %s" % pack
    sp = (pack / args["script"]).resolve()
    if pack.resolve() not in sp.parents or not sp.is_file():
        return False, "script not found in private pack: %s" % args["script"]
    busy = private_running(pack, args["script"])
    if busy:
        return False, "already running on this host: %s (pid %s); not started twice" % (args["script"], busy)
    if sp.suffix == ".py":
        interp = [private_python(pack), "-B"]
    else:
        interp = [str(NODE)]
    env = dict(la.ENV, **job_env(pack))
    env.setdefault("OPENBLAS_NUM_THREADS", "1")
    env.setdefault("OMP_NUM_THREADS", "1")
    old_umask = os.umask(0o077)
    try:
        cmd = LOW + interp + [str(sp)] + [str(x) for x in args.get("argv") or []]
        try:
            p = subprocess.run(cmd, cwd=str(pack), env=env, capture_output=True, text=True,
                               timeout=int(args.get("timeout_min") or 30) * 60)
            rc, out, err = p.returncode, p.stdout or "", p.stderr or ""
        except subprocess.TimeoutExpired as e:
            rc = 124
            out = e.stdout.decode("utf-8", "replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
            err = (e.stderr.decode("utf-8", "replace") if isinstance(e.stderr, bytes) else (e.stderr or "")) + "\n[timeout]"
    finally:
        os.umask(old_umask)
    if args.get("stdout"):
        od = RUN / "outputs"
        od.mkdir(parents=True, exist_ok=True)
        (od / ("%s.out" % key)).write_text(out, encoding="utf-8")
        la.PRIVATE_STDOUT[key] = {"path": args["stdout"], "lines": out.count("\n")}
    FULL_OUT["private_stdout"] = out
    summary = "rc=%d stdout_lines=%d" % (rc, out.count("\n"))
    if not args.get("stdout"):
        summary += "\n" + la.tail(out, 30)
    if err.strip():
        summary += "\nstderr: " + la.tail(err, 8)
    return rc == 0, summary


def run_with_env(req, d):
    la.RELEASE_REF[str(d)] = "%s@%s" % (ref_of(req), d.name[:7])
    saved = dict(la.ENV)
    env = job_env(d)
    la.ENV.update(env)
    # argv の "$AKINA_R8_HOST" などは、その環境変数の値に置き換える（依頼側が置き場所を知らなくていいように）
    args = req.get("args")
    if isinstance(args, dict) and isinstance(args.get("argv"), list):
        req = dict(req, args=dict(args, argv=[env.get(x[1:], x) if isinstance(x, str) and x.startswith("$") else x for x in args["argv"]]))
    try:
        return la.do_request(req, d)
    finally:
        la.ENV.clear()
        la.ENV.update(saved)


def ref_of(req):
    return la.request_ref(req)


# 標準出力の全文を残す（結果の要約は今までどおり末尾だけ）。M1 が回収して LIVE_MACHINE の results/jobs/ に置く。
FULL_OUT = {}
FULL_OUT_MAX = 64 * 2**20


def _dec(x):
    if isinstance(x, bytes):
        return x.decode("utf-8", "replace")
    return x or ""


def install_full_capture():
    """la.run / la.tail を包んで、tail で切られる前の全文と、標準出力だけを覚える。"""
    orig_run, orig_tail = la.run, la.tail

    def run(cmd, cwd=None, timeout=300, low=False):
        c = list(cmd)
        if low:
            c = la.LOWPRIO + c
        try:
            p = subprocess.run(c, cwd=cwd, env=la.ENV, capture_output=True, text=True, timeout=timeout)
            rc, so, se, comb = p.returncode, p.stdout or "", p.stderr or "", (p.stdout or "") + (p.stderr or "")
        except subprocess.TimeoutExpired as e:
            rc, so, se = 124, _dec(e.stdout), _dec(e.stderr)
            comb = so + "\n[timeout %ss]" % timeout
        FULL_OUT.setdefault("runs", []).append({"comb": comb, "stdout": so, "stderr": se})
        return rc, comb

    def tail(s, n=40):
        FULL_OUT.setdefault("tails", []).append(s or "")
        return orig_tail(s, n)

    la.run, la.tail = run, tail


def full_output(action, res):
    """この依頼の標準出力の全文。(本文, 標準エラー) を返す。"""
    runs = FULL_OUT.get("runs") or []
    if action == "rerun":
        tails = FULL_OUT.get("tails") or []
        return "\n".join(tails) if tails else str(res), ""
    if runs:
        tails = FULL_OUT.get("tails") or []
        if tails:
            last = tails[-1]
            for r in reversed(runs):
                if r["comb"] == last:
                    return r["stdout"], r["stderr"]
        return runs[-1]["stdout"], runs[-1]["stderr"]
    return str(res), ""


def save_full_output(key, action, res):
    try:
        text, err = full_output(action, res)
        text = text or ""
        od = RUN / "outputs"
        od.mkdir(parents=True, exist_ok=True)
        data = text.encode("utf-8")
        meta = {"bytes": len(data), "lines": text.count("\n") + (0 if (not text or text.endswith("\n")) else 1)}
        if len(data) > FULL_OUT_MAX:
            data = data[:FULL_OUT_MAX]
            meta["host_cut_bytes"] = FULL_OUT_MAX
        (od / ("%s.out" % key)).write_bytes(data)
        if err and err.strip():
            (od / ("%s.err" % key)).write_text(err, encoding="utf-8")
            meta["stderr_saved"] = True
        return meta
    except Exception as e:
        return {"error": str(e)[:200]}


def write_result(key, obj):
    RES.mkdir(parents=True, exist_ok=True)
    tmp = RES / (".%s.tmp" % key)
    tmp.write_text(json.dumps(obj, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    os.replace(tmp, RES / ("%s.json" % key))


def main():
    if len(sys.argv) == 3 and sys.argv[2] == "--capabilities":
        host = sys.argv[1]
        if host not in HOSTS:
            sys.exit(2)
        configure(host)
        print(json.dumps(capabilities(host), ensure_ascii=False))
        return
    host, key, sha, reqf = sys.argv[1:5]
    if host not in HOSTS or not la.SAFE_NAME.fullmatch(key):
        sys.exit(2)
    req = json.loads(Path(reqf).read_text(encoding="utf-8"))
    (RUN / "jobs").mkdir(parents=True, exist_ok=True)
    (RUN / "jobs" / ("%s.pid" % key)).write_text(str(os.getpid()))
    ref = la.request_ref(req) if isinstance(req, dict) else "LIVE"
    base = {"key": key, "id": req.get("id"), "host": host, "sha": sha, "action": req.get("action"),
            "args": req.get("args") or {}, "machine": os.uname().nodename, "ref": ref}
    if OFF.exists():
        write_result(key, dict(base, state="off", ok=False, result="live_runner.off present on %s" % host, at=la.now_jst()))
        return
    configure(host)
    install_full_capture()
    gerr = galleria_guard()
    if gerr:
        write_result(key, dict(base, state="done", ok=False, result=gerr, at=la.now_jst(), live_sha=sha))
        return
    t0 = time.time()
    started = la.now_jst()
    code_sha = sha
    try:
        err = la.validate_request(req)
        if not err and ref != "LIVE" and req.get("action") != "rerun":
            code_sha = resolve_ref(ref)
        if err:
            ok, res = False, "rejected: " + err
        elif req.get("host", "m1") != host:
            ok, res = False, "request host %r is not %s" % (req.get("host"), host)
        elif req["action"] == "pip_install":
            make_release(code_sha)
            perr = ensure_pip()
            if perr:
                ok, res = False, perr
            else:
                ok, res = run_with_env(req, REL / code_sha)
        elif req["action"] == "run_private_script":
            ok, res = run_private(req, key)
        elif req["action"] == "rerun":
            d = make_release(sha)
            ok, out, results = la.run_tests(d)
            res = "\n".join("%s rc=%s (%ss)\n%s" % (t["test"], t["rc"], t["sec"], t["tail"]) for t in results) or out
        else:
            d = make_release(code_sha)
            ok, res = run_with_env(req, d)
    except Exception as e:
        ok, res = False, "runner error: %s" % e
    if key in la.PRIVATE_STDOUT:
        base["stdout_saved"] = la.PRIVATE_STDOUT[key]
    elif req.get("action") == "run_private_script":
        # 非公開パックの出力は、数値だけと確かめられたときしか公開しない（M1 側で検査）
        base["full_output"] = save_full_output(key, "run_private_script", FULL_OUT.get("private_stdout", ""))
        base["full_output"]["private"] = True
    else:
        base["full_output"] = save_full_output(key, req.get("action"), locals().get("res", ""))
    write_result(key, dict(base, state="done", ok=bool(ok), sec=round(time.time() - t0, 1), started=started,
                           result=str(res)[-6000:], at=la.now_jst(), node=str(NODE), python=str(PY), live_sha=sha,
                           code_sha=code_sha, work_dir=str(RUN), work_fstype=fstype(RUN)))


if __name__ == "__main__":
    main()
