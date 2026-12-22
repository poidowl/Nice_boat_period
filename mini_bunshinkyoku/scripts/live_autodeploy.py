#!/usr/bin/env python3
"""live_autodeploy.py — TTS-LABO の LIVE ブランチを人手なしで 取得→実機テスト→本番の版へ昇格 する見張り番。

launchd jp.nukumi.live_autodeploy が約120秒ごとに ~/nukumi_autofix/ぬくみLLM_live_autodeploy 経由で起動する。

1 回の起動でやること（ロック付き・何も無ければすぐ終わる）:
  1. origin/LIVE と origin/LIVE_MACHINE を ~/ttslabo_live_deploy/src（Carbon の作業フォルダとは別の clone）へ fetch。
  2. LIVE の先頭 sha が未処理なら releases/<sha> に detach worktree で展開し、concepts/live/test_*.mjs / test_*.py を
     taskpolicy -b + nice 19 で実行。落ちたら 1 回だけやり直し、2 回落ちたら「詰まり」とみなす。
  3. 通れば current シンボリックリンクを rename で原子的に差し替え（直前の版は previous に残す＝即ロールバック可）。
     落ちれば current はそのまま（最後に通った版のまま）。
  4. 結果を GitHub の commit status（context=live-autodeploy）と、別ブランチ LIVE_MACHINE の MACHINE_STATUS.md /
     status.json に書く（LIVE には一切コミットしない＝Carbon の LIVE と分岐させない・自分のコミットで再起動しない）。
  5. 漫才へ一言（manzai_inject/ の既存差し込み口）: 通過・失敗とその公開できる理由。
  6. LIVE の concepts/live/machine_requests.json にある「決まった名前の作業」だけを実行し、結果を MACHINE_STATUS に書く。

止める: ~/nukumi_autofix/live_autodeploy.off を置く。
外部（cassette-mcp 等）からの操作: --status-json / --enqueue '<json>'（同じホワイトリスト・同じ検証）。
"""
import fcntl, json, os, re, shutil, subprocess, sys, time, datetime, hashlib
from pathlib import Path

HOME = Path.home()
BASE = HOME / "ttslabo_live_deploy"
SRC = BASE / "src"
REL = BASE / "releases"
CUR = BASE / "current"
PREV = BASE / "previous"
STATUS_WT = BASE / "status_wt"
DATA = BASE / "data"
QUEUE = BASE / "queue"
VENV = BASE / "venv"
AUTOFIX = HOME / "nukumi_autofix"
LOG = AUTOFIX / "live_autodeploy.jsonl"
STATE = AUTOFIX / "live_autodeploy_state.json"
OFF = AUTOFIX / "live_autodeploy.off"
LOCK = AUTOFIX / "live_autodeploy.lock"
STATUS_COPY = AUTOFIX / "live_status.json"
INJECT = HOME / "nukumi_mac_sozai/mini_live_work/manzai_inject"
CARBON_REPO = HOME / "TTS-LABO"
REPO_URL = "https://github.com/poidowl/TTS-LABO.git"
GH_REPO = "poidowl/TTS-LABO"
BR = "LIVE"
STATUS_BR = "LIVE_MACHINE"
CONTEXT = "live-autodeploy"
GIT = "/usr/local/bin/git"
NODE = "/usr/local/bin/node"
PY = "/usr/local/bin/python3"
GH = str(HOME / ".local/bin/gh")
LOWPRIO = ["/usr/sbin/taskpolicy", "-b", "/usr/bin/nice", "-n", "19"]
TEST_TIMEOUT = 900
KEEP_RELEASES = 6
JST = datetime.timezone(datetime.timedelta(hours=9))
ENV = dict(os.environ, PATH="/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:" + str(HOME / ".local/bin"),
           GIT_TERMINAL_PROMPT="0", LANG="ja_JP.UTF-8")
BT = chr(96)

# ---- machine_requests ホワイトリスト（任意コマンドは受けない）----
PIP_ALLOW = {"numpy", "scipy", "soundfile", "librosa", "pyworld", "praat-parselmouth", "huggingface_hub"}
HF_ALLOW = {"Lami/Lux-Japanese-Speech-Corpus"}
SAFE_NAME = re.compile(r"^[A-Za-z0-9_.\-]{1,80}$")
SAFE_PATH = re.compile(r"^[A-Za-z0-9_.\-/]{1,200}$")
REF_BRANCH = re.compile(r"[A-Za-z0-9][A-Za-z0-9._/\-]{0,99}")
REF_SHA = re.compile(r"[0-9a-f]{7,40}")
SCRIPT_BARE = re.compile(r"[A-Za-z0-9_]+\.(mjs|py)")
SCRIPT_PATH = re.compile(r"concepts/[A-Za-z0-9_.\-/]+\.(mjs|py)")
ARGV_TOKEN = re.compile(r"\$?[A-Za-z0-9_.=:,+\-/]{1,200}")
PRIVATE_SCRIPT = re.compile(r"[A-Za-z0-9_\-/]+\.(py|mjs|cjs|js)")
RESULT_PATH = re.compile(r"results/[A-Za-z0-9_.\-]+(/[A-Za-z0-9_.\-]+)*")
RESULT_MAX_BYTES = 4 * 2**20
# run_private_script の標準出力の全文（live_host_job が結果ファイルに入れる）
PRIVATE_STDOUT = {}
TIMEOUT_MAX_MIN = 180
# 依頼の ref で取り出した版（do_request がスクリプトの場所を決めるのに使う）
RELEASE_REF = {}


def request_ref(r):
    """依頼の ref（別名 branch）。省略時は LIVE。"""
    v = r.get("ref", r.get("branch"))
    return "LIVE" if v in (None, "") else str(v)


def script_relpath(s):
    """run_live_script の script を、リポジトリ内の相対パスにする。裸の名前は concepts/live/ 直下。"""
    s = str(s or "")
    if ".." in s or "//" in s:
        return None
    if SCRIPT_BARE.fullmatch(s):
        return "concepts/live/" + s
    if SCRIPT_PATH.fullmatch(s):
        return s
    return None
ACTIONS = {
    "npm_install": "そのコミットの package.json で npm ci/install（--ignore-scripts、リポジトリ内のみ）",
    "pip_install": "~/ttslabo_live_deploy/venv に許可リストのパッケージを入れる: " + ", ".join(sorted(PIP_ALLOW)),
    "fetch_hf_dataset": "Hugging Face のデータセットのファイルを ~/ttslabo_live_deploy/data/ に取る（許可: " + ", ".join(sorted(HF_ALLOW)) + "）",
    "run_live_script": "リポジトリ内の .mjs/.py を低優先度で実行し出力末尾を返す（script は concepts/live/ 直下の名前、または concepts/ 以下のパス。ref で AKINA など別ブランチの版を指定できる。最長180分）",
    "rerun": "指定 sha（省略時は LIVE 先頭）をもう一度テスト→昇格する",
    "run_private_script": "M6 / GALLERIA の非公開パック（NUKUMI_PRIVATE_VOICE_DIR）の中の .py/.mjs/.cjs を、そのパックの場所で低優先度で実行する。args.stdout を付ければ標準出力を全部ファイルに保存し、M1 が LIVE_MACHINE の results/<stdout> に数値と試験 ID だけを載せる",
}


def q(s):
    return BT + str(s) + BT


def now_jst():
    return datetime.datetime.now(JST).strftime("%Y-%m-%d %H:%M:%S JST")


def log(**kw):
    kw = dict({"time_jst": now_jst()}, **kw)
    with LOG.open("a", encoding="utf-8") as f:
        f.write(json.dumps(kw, ensure_ascii=False) + "\n")


def load_state():
    try:
        return json.loads(STATE.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save_state(st):
    tmp = STATE.with_suffix(".tmp")
    tmp.write_text(json.dumps(st, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STATE)


def run(cmd, cwd=None, timeout=300, low=False):
    if low:
        cmd = LOWPRIO + cmd
    try:
        p = subprocess.run(cmd, cwd=cwd, env=ENV, capture_output=True, text=True, timeout=timeout)
        return p.returncode, (p.stdout or "") + (p.stderr or "")
    except subprocess.TimeoutExpired as e:
        out = (e.stdout or b"")
        out = out.decode("utf-8", "replace") if isinstance(out, bytes) else (out or "")
        return 124, out + "\n[timeout %ss]" % timeout


def git(*a, cwd=SRC, timeout=120):
    return run([GIT] + list(a), cwd=str(cwd), timeout=timeout)


def tail(s, n=40):
    return "\n".join((s or "").strip().splitlines()[-n:])


# ---------------- GitHub commit status ----------------
def gh_status(st, sha, state, desc):
    desc = desc.replace("\n", " ")[:140]
    key = "%s|%s|%s" % (sha, state, desc if state == "failure" else "")
    posted = st.setdefault("posted", {})
    if state == "failure" and key in posted:
        return
    if state != "failure" and posted.get("last:" + sha) == state + desc:
        return
    rc, out = run([GH, "api", "repos/%s/statuses/%s" % (GH_REPO, sha), "-f", "state=" + state,
                   "-f", "context=" + CONTEXT, "-f", "description=" + desc,
                   "-f", "target_url=https://github.com/%s/blob/%s/MACHINE_STATUS.md" % (GH_REPO, STATUS_BR)], timeout=60)
    if rc == 0:
        posted[key] = now_jst()
        posted["last:" + sha] = state + desc
    log(event="gh_status", sha=sha, state=state, description=desc, ok=rc == 0, err=None if rc == 0 else tail(out, 3))


# ---------------- on-air（既存の漫才差し込み口）----------------
def onair(text):
    """manzai_inject/ に置く。漫才側の検問が英数字・ファイル名を落とすので、日本語だけで書く。"""
    try:
        INJECT.mkdir(parents=True, exist_ok=True)
        ts = int(time.time() * 1000)
        fp = hashlib.sha256(text.encode()).hexdigest()[:12]
        final = INJECT / ("%013d_live_%s.json" % (ts, fp))
        tmp = INJECT / (".%s.tmp" % final.name)
        tmp.write_text(json.dumps({"text": text, "from": "自動配備", "to": "both"}, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, final)
        log(event="onair_inject", text=text, file=final.name)
        return text
    except Exception as e:
        log(event="onair_inject_error", err=str(e))
        return None


def public_reason(out):
    if re.search(r"ERR_MODULE_NOT_FOUND|Cannot find module|ModuleNotFoundError|No module named", out):
        return "missing_module", "部品が足りへん"
    if "[timeout" in out:
        return "timeout", "時間切れ"
    if re.search(r"AssertionError|assert", out):
        return "assertion", "判定で落ちた"
    if re.search(r"SyntaxError", out):
        return "syntax", "書き間違い"
    return "error", "エラーで停止"


def detail_reason(out):
    m = re.search(r"Cannot find (?:module|package) '([^']+)'(?: imported from (\S+))?", out)
    if m:
        def rel(p):
            p = p.split("/releases/")[-1]
            return p.split("/", 1)[-1] if "/" in p else p
        return "missing module %s (imported from %s)" % (rel(m.group(1)), rel(m.group(2) or "?"))
    m = re.search(r"No module named '([^']+)'", out)
    if m:
        return "python module missing: %s" % m.group(1)
    last = [l for l in (out or "").strip().splitlines() if l.strip()]
    return (last[-1] if last else "unknown error")[:200]


# ---------------- release / tests / promote ----------------
def ensure_src():
    BASE.mkdir(exist_ok=True)
    for d in (REL, DATA, QUEUE):
        d.mkdir(exist_ok=True)
    if not (SRC / ".git").exists():
        rc, out = run([GIT, "clone", "--no-checkout", REPO_URL, str(SRC)], timeout=600)
        if rc:
            raise RuntimeError("clone failed: " + tail(out, 3))


def fetch():
    rc, out = git("fetch", "--prune", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (BR, BR), timeout=180)
    if rc:
        raise RuntimeError("fetch LIVE failed: " + tail(out, 3))
    git("fetch", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (STATUS_BR, STATUS_BR), timeout=180)
    return git("rev-parse", "refs/remotes/origin/" + BR)[1].strip()


def make_release(sha):
    d = REL / sha
    if d.exists():
        return d
    rc, out = git("worktree", "add", "--detach", "--force", str(d), sha, timeout=300)
    if rc:
        git("worktree", "prune")
        raise RuntimeError("worktree add failed: " + tail(out, 3))
    return d


def discover_tests(d):
    live = d / "concepts/live"
    return sorted(live.glob("test_*.mjs")) + sorted(live.glob("test_*.py"))


def run_tests(d):
    tests = discover_tests(d)
    if not tests:
        return False, "no tests found under concepts/live/test_*", []
    results, ok_all, outs = [], True, []
    py = str(VENV / "bin/python") if (VENV / "bin/python").exists() else PY
    for t in tests:
        cmd = [NODE, str(t)] if t.suffix == ".mjs" else [py, str(t)]
        t0 = time.time()
        rc, out = run(cmd, cwd=str(d), timeout=TEST_TIMEOUT, low=True)
        results.append({"test": str(t.relative_to(d)), "rc": rc, "sec": round(time.time() - t0, 1), "tail": tail(out, 25)})
        outs.append(out)
        ok_all = ok_all and rc == 0
    return ok_all, "\n".join(outs), results


def promote(d):
    old = os.path.realpath(CUR) if CUR.is_symlink() else None
    tmp = BASE / ".current.tmp"
    if tmp.is_symlink() or tmp.exists():
        tmp.unlink()
    os.symlink(str(d), str(tmp))
    os.replace(str(tmp), str(CUR))  # 原子的差し替え
    if old and old != os.path.realpath(d):
        tmp2 = BASE / ".previous.tmp"
        if tmp2.is_symlink() or tmp2.exists():
            tmp2.unlink()
        os.symlink(old, str(tmp2))
        os.replace(str(tmp2), str(PREV))
    if os.path.realpath(CUR) != os.path.realpath(d):
        raise RuntimeError("current symlink does not point at new release")
    return old


def prune_releases():
    keep = {os.path.realpath(CUR), os.path.realpath(PREV)}
    rels = sorted([p for p in REL.iterdir() if p.is_dir()], key=lambda p: p.stat().st_mtime, reverse=True)
    for p in rels[KEEP_RELEASES:]:
        if os.path.realpath(p) not in keep:
            git("worktree", "remove", "--force", str(p))
    git("worktree", "prune")


# ---------------- machine_requests ----------------
def validate_request(r):
    if not isinstance(r, dict):
        return "request is not an object"
    a = r.get("action")
    args = r.get("args") or {}
    if a not in ACTIONS:
        return "action %r not in whitelist %s" % (a, sorted(ACTIONS))
    if not isinstance(args, dict):
        return "args must be an object"
    if a == "pip_install":
        pk = args.get("packages")
        if not isinstance(pk, list) or not pk:
            return "pip_install needs args.packages (list)"
        for p in pk:
            base = re.split(r"[=<>]", str(p))[0].lower()
            if base not in PIP_ALLOW or not re.fullmatch(r"[A-Za-z0-9_.\-]+(==[0-9A-Za-z.]+)?", str(p)):
                return "package %r not allowed (allow: %s)" % (p, sorted(PIP_ALLOW))
    if a == "fetch_hf_dataset":
        if args.get("repo") not in HF_ALLOW:
            return "dataset repo %r not allowed (allow: %s)" % (args.get("repo"), sorted(HF_ALLOW))
        fl = args.get("files")
        if not isinstance(fl, list) or not fl or len(fl) > 50:
            return "fetch_hf_dataset needs args.files (1..50 paths)"
        for f in fl:
            if not SAFE_PATH.fullmatch(str(f)) or ".." in str(f) or str(f).startswith("/"):
                return "bad file path %r" % f
    if a == "run_live_script":
        s = str(args.get("script") or "")
        if script_relpath(s) is None:
            return "script must be a bare name like foo.mjs (under concepts/live/) or a repo path like concepts/akina/voiced/run.mjs"
        av = args.get("argv") or []
        if not isinstance(av, list) or len(av) > 20 or any(not ARGV_TOKEN.fullmatch(str(x)) or ".." in str(x) for x in av):
            return "argv must be a list of up to 20 simple tokens (letters, digits, _ . = : , + - /)"
        try:
            m = int(args.get("timeout_min") or 30)
        except Exception:
            return "timeout_min must be an integer"
        if not 1 <= m <= TIMEOUT_MAX_MIN:
            return "timeout_min must be 1..%d" % TIMEOUT_MAX_MIN
    ref = request_ref(r)
    if ref != "LIVE":
        if not (REF_BRANCH.fullmatch(ref) or REF_SHA.fullmatch(ref)) or ".." in ref or "//" in ref or ref.endswith(("/", ".", ".lock")):
            return "ref %r is not a branch name or commit sha" % ref
        if a == "rerun":
            return "ref is only for actions that run code from the repo (rerun always tests LIVE)"
    if a == "run_private_script":
        s = str(args.get("script") or "")
        if not PRIVATE_SCRIPT.fullmatch(s) or ".." in s or s.startswith("/") or "//" in s:
            return "script must be a relative path inside the private pack, like pilot/local.py"
        av = args.get("argv") or []
        if not isinstance(av, list) or len(av) > 20 or any(not ARGV_TOKEN.fullmatch(str(x)) or ".." in str(x) for x in av):
            return "argv must be a list of up to 20 simple tokens (letters, digits, _ . = : , + - /)"
        try:
            m = int(args.get("timeout_min") or 30)
        except Exception:
            return "timeout_min must be an integer"
        if not 1 <= m <= TIMEOUT_MAX_MIN:
            return "timeout_min must be 1..%d" % TIMEOUT_MAX_MIN
        so = args.get("stdout")
        if so is not None and (not RESULT_PATH.fullmatch(str(so)) or ".." in str(so) or str(so).endswith("/")):
            return "stdout must be a path under results/, like results/nukumi-1000/m6.jsonl"
        if r.get("host", "m1") not in ("m6", "galleria"):
            return "run_private_script runs only on host m6 or galleria (M1 is for transfer and summary only)"
        if request_ref(r) != "LIVE":
            return "ref is not used by run_private_script (the private pack is not in git)"
    if a == "rerun":
        s = args.get("sha")
        if s is not None and not re.fullmatch(r"[0-9a-f]{7,40}", str(s)):
            return "sha must be hex"
    rid = r.get("id")
    if rid is not None and not SAFE_NAME.fullmatch(str(rid)):
        return "id must match [A-Za-z0-9_.-]{1,80}"
    h = r.get("host", "m1")
    if h not in ("m1", "m6", "galleria"):
        return "host %r not in ['m1', 'm6', 'galleria']" % (h,)
    return None


def do_request(r, release):
    a, args = r["action"], r.get("args") or {}
    if a == "npm_install":
        if not (release / "package.json").exists():
            return False, "no package.json at repo root"
        cmd = ["/usr/local/bin/npm", "ci" if (release / "package-lock.json").exists() else "install", "--ignore-scripts", "--no-audit", "--no-fund"]
        rc, out = run(cmd, cwd=str(release), timeout=1200, low=True)
        return rc == 0, tail(out, 20)
    if a == "pip_install":
        if not (VENV / "bin/python").exists():
            rc, out = run([PY, "-m", "venv", str(VENV)], timeout=300)
            if rc:
                return False, tail(out, 10)
        rc, out = run([str(VENV / "bin/python"), "-m", "pip", "install", "--disable-pip-version-check"] + [str(p) for p in args["packages"]], timeout=1800, low=True)
        return rc == 0, tail(out, 15)
    if a == "fetch_hf_dataset":
        free = shutil.disk_usage(str(BASE)).free
        if free < 15e9:
            return False, "disk free %.1f GB < 15 GB on M1; not downloading" % (free / 1e9)
        dest = DATA / args["repo"].replace("/", "__")
        dest.mkdir(parents=True, exist_ok=True)
        got = []
        for f in args["files"]:
            out_p = dest / f
            out_p.parent.mkdir(parents=True, exist_ok=True)
            url = "https://huggingface.co/datasets/%s/resolve/main/%s" % (args["repo"], f)
            rc, out = run(["/usr/bin/curl", "-fL", "--retry", "3", "--max-filesize", "4000000000", "-o", str(out_p) + ".part", url], timeout=3600, low=True)
            if rc:
                return False, "download failed %s: %s" % (f, tail(out, 3))
            os.replace(str(out_p) + ".part", str(out_p))
            got.append("%s (%d bytes)" % (f, out_p.stat().st_size))
        return True, "saved under %s: %s" % (dest, "; ".join(got))
    if a == "run_live_script":
        rel = script_relpath(args["script"])
        sp = release / rel
        if not sp.exists():
            return False, "script not found in %s: %s" % (RELEASE_REF.get(str(release), "this commit"), rel)
        interp = [NODE] if sp.suffix == ".mjs" else [str(VENV / "bin/python") if (VENV / "bin/python").exists() else PY]
        # concepts/ 以下のパス指定は、その版の取り出し場所で動かす（譜面などを相対パスで渡せる）。
        # 裸の名前（concepts/live/ 直下）は今までどおり script_work で動かす。
        if "/" in str(args["script"]):
            work = release
        else:
            work = BASE / "script_work"
            work.mkdir(exist_ok=True)
        rc, out = run(interp + [str(sp)] + [str(x) for x in args.get("argv") or []], cwd=str(work),
                      timeout=int(args.get("timeout_min") or 30) * 60, low=True)
        return rc == 0, "rc=%d\n%s" % (rc, tail(out, 30))
    return False, "unhandled"


def handle_requests(st, sha, release, report):
    """LIVE の concepts/live/machine_requests.json を処理。"""
    reqs = []
    f = release / "concepts/live/machine_requests.json"
    if f.exists():
        try:
            obj = json.loads(f.read_text(encoding="utf-8"))
            items = obj.get("requests", obj) if isinstance(obj, dict) else obj
            for i, r in enumerate(items if isinstance(items, list) else []):
                if isinstance(r, dict):
                    r = dict(r)
                    r.setdefault("id", "req%d" % i)
                reqs.append(r)
        except Exception as e:
            report["requests"].append({"id": "machine_requests.json", "ok": False, "result": "JSON parse error: %s" % e})
            return ["machine_requests.json is not valid JSON"]
    done = st.setdefault("requests_done", {})
    stuck = []
    for r in reqs:
        rid = "repo:%s" % (r.get("id") if isinstance(r, dict) else "?")
        if isinstance(r, dict) and r.get("host", "m1") != "m1":
            # 他ホスト宛て（m6 / galleria / 不正な host）は live_hosts が扱う。ここでは実行しない。
            h = r.get("host")
            report["requests"].append({"id": rid, "ok": h in ("m6", "galleria"),
                                       "result": ("host=%s: M1 が ssh で実行させる（結果は下の「他ホストの実行結果」と hosts/%s/status.json）" % (h, h))
                                       if h in ("m6", "galleria") else "rejected: host %r not in ['m1', 'm6', 'galleria']" % (h,)})
            continue
        err = validate_request(r)
        if err:
            report["requests"].append({"id": rid, "ok": False, "result": "rejected: " + err})
            stuck.append("request %s rejected: %s" % (rid, err))
            continue
        if r["action"] == "rerun":
            continue
        dk = hashlib.sha256(json.dumps(r, sort_keys=True).encode()).hexdigest()[:16]
        if dk in done:
            report["requests"].append(dict(done[dk], id=rid, note="already done; change id/args to run again"))
            continue
        t0 = time.time()
        ok, res = do_request(r, release)
        ent = {"id": rid, "action": r["action"], "ok": ok, "sec": round(time.time() - t0, 1), "result": res, "at": now_jst()}
        done[dk] = ent
        report["requests"].append(ent)
        log(event="machine_request", sha=sha, **ent)
        if not ok:
            stuck.append("request %s (%s) failed" % (rid, r["action"]))
    return stuck


# ---------------- MACHINE_STATUS (branch LIVE_MACHINE) ----------------
def write_status(st, report):
    hist = st.setdefault("history", [])
    hist.insert(0, {k: report.get(k) for k in ("sha", "result", "time_jst", "reason", "on_air")})
    del hist[20:]
    STATUS_COPY.write_text(json.dumps(dict(report, history=hist, current=st.get("current"), previous=st.get("previous")), ensure_ascii=False, indent=1), encoding="utf-8")
    try:
        if not (STATUS_WT / ".git").exists():
            has = git("rev-parse", "--verify", "--quiet", "refs/remotes/origin/" + STATUS_BR)[0] == 0
            if has:
                git("worktree", "add", "-B", STATUS_BR, str(STATUS_WT), "refs/remotes/origin/" + STATUS_BR)
            else:
                git("worktree", "add", "--detach", str(STATUS_WT), "refs/remotes/origin/" + BR)
                git("checkout", "--orphan", STATUS_BR, cwd=STATUS_WT)
                git("rm", "-rf", "--quiet", ".", cwd=STATUS_WT)
        else:
            git("fetch", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (STATUS_BR, STATUS_BR))
            if git("rev-parse", "--verify", "--quiet", "refs/remotes/origin/" + STATUS_BR)[0] == 0:
                git("reset", "--hard", "refs/remotes/origin/" + STATUS_BR, cwd=STATUS_WT)
        md = render_md(st, report, hist)
        try:
            import live_hosts
            md = live_hosts.keep_section(md)
        except Exception as e:
            log(event="host_section_keep_error", err=str(e))
        (STATUS_WT / "MACHINE_STATUS.md").write_text(md, encoding="utf-8")
        (STATUS_WT / "status.json").write_text(json.dumps(dict(report, history=hist, current=st.get("current"), previous=st.get("previous")), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        git("add", "MACHINE_STATUS.md", "status.json", cwd=STATUS_WT)
        if git("diff", "--cached", "--quiet", cwd=STATUS_WT)[0] == 0:
            return
        git("-c", "user.name=live-autodeploy (M1 bot)", "-c", "user.email=live-autodeploy@users.noreply.github.com",
            "commit", "-q", "-m", "[machine-status][automated] %s %s" % (report["sha"][:7], report["result"]), cwd=STATUS_WT)
        rc, out = git("push", "origin", "HEAD:refs/heads/" + STATUS_BR, cwd=STATUS_WT, timeout=120)
        log(event="status_push", ok=rc == 0, err=None if rc == 0 else tail(out, 3))
        # Carbon が git show origin/LIVE_MACHINE:MACHINE_STATUS.md で読めるよう、遠隔追跡 ref だけ更新（作業ツリー・ブランチは触らない）
        run([GIT, "fetch", "--quiet", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (STATUS_BR, STATUS_BR)], cwd=str(CARBON_REPO), timeout=120)
    except Exception as e:
        log(event="status_write_error", err=str(e))


def render_md(st, r, hist):
    L = ["# MACHINE_STATUS（M1 の live-autodeploy が自動で書いています。手で編集しない）", "",
         "- 更新: %s" % r["time_jst"],
         "- テストした LIVE の版: %s — %s" % (q(r["sha"]), r.get("subject", "")),
         "- 結果: **%s**%s" % (r["result"], ("（理由: %s）" % r["reason"]) if r.get("reason") else ""),
         "- 本番の版（current）: %s　直前の安定版（previous）: %s" % (q((st.get("current") or "-")[:7]), q((st.get("previous") or "-")[:7])),
         "- 漫才への一言: %s" % (r.get("on_air") or "なし"),
         "- 配信への接続（current の声が本当に鳴るか）: 同じブランチの ONAIR_HOOKUP.md を見る", ""]
    L.append("## テスト（M1 実機、taskpolicy -b / nice 19、失敗時は1回だけ再実行）")
    for t in r.get("tests", []):
        L += ["", "### %s rc=%s (%ss)" % (q(t["test"]), t["rc"], t["sec"]), "", "~~~", t["tail"], "~~~"]
    L += ["", "## machine_requests", ""]
    if r.get("requests"):
        for x in r["requests"]:
            L += ["- %s %s: %s" % (q(x.get("id")), "OK" if x.get("ok") else "NG", str(x.get("result", ""))[:1500].replace("\n", " / "))]
    else:
        L.append("- なし")
    L += ["", "使える action（LIVE に %s をコミット。形式: %s。任意コマンドは不可）:" % (
        q("concepts/live/machine_requests.json"),
        q('{"requests":[{"id":"r1","action":"pip_install","args":{"packages":["scipy"]}}]}')), ""]
    for k, v in ACTIONS.items():
        L.append("- %s: %s" % (q(k), v))
    L += ["", "## 直近の履歴", ""]
    for h in hist[:10]:
        L.append("- %s %s %s %s" % (h.get("time_jst"), q((h.get("sha") or "")[:7]), h.get("result"), h.get("reason") or ""))
    L += ["", "詰まり（2 回続けてテスト失敗・許可外の依頼・取得できない依存・昇格失敗・見張り番自体のエラー）は GitHub の commit status "
          + q("live-autodeploy") + " = failure になり、Grok Bot が拾います。", ""]
    return "\n".join(L)


# ---------------- main cycle ----------------
def process(st, sha, why):
    subj = git("log", "-1", "--format=%s (%cd)", "--date=iso", sha)[1].strip()
    gh_status(st, sha, "pending", "testing on M1 (%s)" % why)
    report = {"sha": sha, "subject": subj, "time_jst": now_jst(), "result": "running", "tests": [], "requests": [], "reason": None, "on_air": None}
    try:
        d = make_release(sha)
    except Exception as e:
        report.update(result="watcher_error", reason=str(e)[:300])
        gh_status(st, sha, "failure", "watcher error: " + str(e)[:110])
        st["last_processed"] = sha
        write_status(st, report)
        log(event="process", sha=sha, result="watcher_error", err=str(e))
        return
    stuck = handle_requests(st, sha, d, report)
    ok, out, results = run_tests(d)
    attempts = 1
    if not ok:
        attempts = 2
        ok, out, results = run_tests(d)
    report["tests"] = results
    report["attempts"] = attempts
    if ok:
        try:
            old = promote(d)
            if old and os.path.realpath(old) != os.path.realpath(d):
                st["previous"] = Path(old).name
            st["current"] = sha
            report["result"] = "promoted"
            report["on_air"] = onair("ライブブランチの新版がテストを通って本番入りしたで")
            gh_status(st, sha, "success", "tested on M1 (%d tests) and promoted to current" % len(results))
        except Exception as e:
            report.update(result="promote_failed", reason=str(e)[:300])
            gh_status(st, sha, "failure", "promote failed: " + str(e)[:110])
    else:
        kind, pub = public_reason(out)
        det = detail_reason(out)
        report.update(result="test_failed", reason=det, reason_kind=kind)
        report["on_air"] = onair("ライブブランチの新版は%sでテスト落ち、番組は前の版のままや" % pub)
        gh_status(st, sha, "failure", "tests failed twice on M1: " + det[:100])
    if stuck:
        gh_status(st, sha, "failure", "; ".join(stuck)[:140])
        report["reason"] = ((report.get("reason") or "") + " | " + "; ".join(stuck)).strip(" |")
    st["last_processed"] = sha
    st["last_result"] = report["result"]
    write_status(st, report)
    log(event="process", sha=sha, why=why, result=report["result"], attempts=attempts, reason=report.get("reason"),
        tests=[{"test": t["test"], "rc": t["rc"], "sec": t["sec"]} for t in results], current=st.get("current"), previous=st.get("previous"))
    prune_releases()


def take_queue():
    items = []
    for f in sorted(QUEUE.glob("*.json")):
        try:
            items.append(json.loads(f.read_text(encoding="utf-8")))
        except Exception:
            pass
        f.unlink()
    return items


def cycle():
    if OFF.exists():
        return
    st = load_state()
    ensure_src()
    head = fetch()
    queue = take_queue()
    targets = []
    if head and head != st.get("last_processed"):
        targets.append((head, "new commit"))
    for item in queue:
        err = validate_request(item)
        if err:
            log(event="queue_rejected", item=item, err=err)
            continue
        if item.get("host", "m1") != "m1":
            log(event="queue_remote_host_ignored", item=item, note="host m6/galleria requests go through LIVE machine_requests.json")
            continue
        if item["action"] == "rerun":
            s = (item.get("args") or {}).get("sha") or head
            full = git("rev-parse", "--verify", "--quiet", s + "^{commit}")[1].strip()
            if full and full not in [t[0] for t in targets]:
                targets.append((full, "rerun requested"))
        else:
            rel = make_release(head)
            ok, res = do_request(item, rel)
            ent = {"id": "mcp:%s" % item.get("id", "q"), "action": item["action"], "ok": ok, "result": res, "at": now_jst()}
            st.setdefault("mcp_requests", []).insert(0, ent)
            del st["mcp_requests"][20:]
            log(event="mcp_request", sha=head, **ent)
            if not ok:
                gh_status(st, head, "failure", "MCP request %s failed: %s" % (item["action"], res[:80]))
    for sha, why in targets:
        process(st, sha, why)
        save_state(st)
    save_state(st)
    try:
        import live_hosts
        live_hosts.process(head)
    except Exception as e:
        log(event="host_requests_error", err=str(e))


def main():
    AUTOFIX.mkdir(exist_ok=True)
    if len(sys.argv) > 1 and sys.argv[1] == "--status-json":
        st = load_state()
        try:
            s = json.loads(STATUS_COPY.read_text(encoding="utf-8"))
        except Exception:
            s = {}
        lines = LOG.read_text(encoding="utf-8").splitlines()[-15:] if LOG.exists() else []
        print(json.dumps({"off": OFF.exists(), "current": st.get("current"), "previous": st.get("previous"),
                          "last_processed": st.get("last_processed"), "last_result": st.get("last_result"),
                          "status": s, "mcp_requests": st.get("mcp_requests", [])[:5],
                          "log_tail": [json.loads(l) for l in lines if l.strip()],
                          "actions": ACTIONS}, ensure_ascii=False))
        return
    if len(sys.argv) > 2 and sys.argv[1] == "--host-test":
        # 試験用: LIVE を触らず、いまの LIVE 先頭に対して渡した依頼（JSON）を M6 / GALLERIA に流す。結果は通常どおり LIVE_MACHINE へ。
        import live_hosts
        obj = json.loads(sys.argv[2])
        with open(LOCK, "w") as lk:
            fcntl.flock(lk, fcntl.LOCK_EX)
            ensure_src()
            head = fetch()
            live_hosts.process(head, override=obj)
        print(json.dumps(live_hosts.load().get("jobs", {}), ensure_ascii=False, indent=1))
        return
    if len(sys.argv) > 2 and sys.argv[1] == "--enqueue":
        try:
            item = json.loads(sys.argv[2])
        except Exception as e:
            print(json.dumps({"ok": False, "error": "bad json: %s" % e}))
            sys.exit(2)
        err = validate_request(item)
        if err:
            print(json.dumps({"ok": False, "error": err, "actions": sorted(ACTIONS)}))
            sys.exit(2)
        QUEUE.mkdir(parents=True, exist_ok=True)
        name = "%d_%s.json" % (time.time() * 1000, hashlib.sha256(sys.argv[2].encode()).hexdigest()[:8])
        tmp = QUEUE / ("." + name)
        tmp.write_text(json.dumps(item, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, QUEUE / name)
        print(json.dumps({"ok": True, "queued": name, "note": "picked up within ~2 min; see live_status"}))
        return
    with open(LOCK, "w") as lk:
        try:
            fcntl.flock(lk, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            return
        try:
            cycle()
        except Exception as e:
            log(event="watcher_error", err=str(e))
            st = load_state()
            try:
                head = git("rev-parse", "refs/remotes/origin/" + BR)[1].strip()
                if re.fullmatch(r"[0-9a-f]{40}", head):
                    gh_status(st, head, "failure", "live-autodeploy watcher error: " + str(e)[:100])
                    save_state(st)
            except Exception:
                pass


if __name__ == "__main__":
    main()
