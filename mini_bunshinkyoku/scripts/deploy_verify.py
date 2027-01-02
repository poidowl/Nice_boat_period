#!/usr/bin/env python3
"""deploy_verify.py (2026-12-17, ローカル自律担当): auto_sync がデプロイしたら、その前10分と後10分の放送を自動で比べる。

launchd jp.nukumi.deploy_verify が 60 秒おきに呼ぶ（~/nukumi_autofix/ぬくみLLM_deploy_verify 経由）。
  1) mini_bunshinkyoku/target/release/.deployed_sha が変わったら「デプロイ」として覚える（時刻 = そのファイルの mtime）。
  2) デプロイから10分たったら air_stats.window() で 前 [t-10分, t) と 後 [t, t+10分) を数える。
     後の窓にほかのデプロイが入ったら confounded と書く（判定は出すが revert はしない）。後の窓が5分未満なら inconclusive。
  3) コミットごとに1行 ~/nukumi_autofix/deploy_verdicts.jsonl に書く（verdict = worse / not_worse / inconclusive）。
  4) worse で、かつ次を全部満たすときだけ自動で git revert して push（auto_sync がそれをデプロイする）:
       - そのデプロイに入ったコミットが全部 Python だけ（src/ Cargo.toml build.rs assets/ を触っていない）
       - 全部のコミットのメッセージに trailer「Autorevert: ok」がある
       - ローカルの作業ツリーで、戻すファイルに未保存の変更がない / ローカル HEAD == origin/minimal
       - ~/nukumi_autofix/autorevert.off が無い、直近30分に自動 revert していない
     Rust のコミットは記録だけ。revert は別の worktree（/tmp）で作るので作業ツリーには触らない。

「明らかに悪化」（保守的。10分あたりに直して比べる）:
  sil   : 8秒以上の名目間隔が 前+2 回以上ふえ、かつ 後の最長間隔 >= 15 秒
  lost  : air_lost + restart_lost が 前+3 件以上
  starve: 流れた行数が 前の 60% 未満（前が 1分あたり5行以上のとき）
  lat   : 公開→pop p90 が max(前×2, 前+15秒) を超える
  drops : 落ちた行 + reject が 前の3倍超 かつ 15件以上
  worse = lost または drops が悪化し、かつ2つ以上。名目上の間のみで revert しない

止め方: ~/nukumi_autofix/deploy_verify.off（全部止める） / ~/nukumi_autofix/autorevert.off（判定は続け、revert だけ止める）
使い方: deploy_verify.py               … 1回（launchd）
        deploy_verify.py --backtest [-v] [sha ...]   … 今日の reflog からデプロイ時刻を出して判定だけ表示（revert しない）
        deploy_verify.py --at 07:44:00 ...           … その時刻をデプロイと見なして判定（感度の確認）
"""
import json, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import air_stats as A  # noqa: E402

HOME = os.path.expanduser("~")
REPO = os.environ.get("MINI_REPO_DIR", HOME + "/Nice_boat_period_minimal")
BR = "minimal"
DEPLOYED = REPO + "/mini_bunshinkyoku/target/release/.deployed_sha"
D = HOME + "/nukumi_autofix"
STATE = D + "/deploy_verify_state.json"
OUT = D + "/deploy_verdicts.jsonl"
OFF = D + "/deploy_verify.off"
REVERT_OFF = D + "/autorevert.off"
WIN = 600.0
MIN_WIN = 300.0
RUST_RE = ("mini_bunshinkyoku/src/", "mini_bunshinkyoku/Cargo.toml", "mini_bunshinkyoku/build.rs", "mini_bunshinkyoku/assets/")


def jst(t):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t)) + " JST"


def git(*a, cwd=None, check=False):
    r = subprocess.run(["git"] + list(a), cwd=cwd or REPO, capture_output=True, text=True, timeout=120)
    if check and r.returncode != 0:
        raise RuntimeError("git %s: %s" % (" ".join(a[:2]), (r.stderr or r.stdout).strip()[:200]))
    return r


def commit_info(sha):
    msg = git("log", "-1", "--format=%B", sha).stdout
    files = [f for f in git("show", "--name-only", "--format=", sha).stdout.splitlines() if f]
    trailer = any(l.strip().lower() == "autorevert: ok" for l in msg.splitlines())
    full = git("rev-parse", sha).stdout.strip()
    return {"sha": full[:7], "full": full, "subject": msg.splitlines()[0][:120] if msg else "",
            "files": files, "rust": any(f.startswith(RUST_RE) for f in files), "autorevert_ok": trailer}


def is_inert(f):
    """放送に効かないファイル（docs/ と .md）。それだけのデプロイ（spec_changes.md の自動再生成など）は判定もせず、
    ほかのデプロイの confounded にも数えない。"""
    return f.startswith("mini_bunshinkyoku/docs/") or f.endswith(".md")


def per10(w, k):
    v = w.get(k) or 0
    return v * 10.0 / max(w["min"], 0.1)


def judge(b, a):
    sig = []
    if per10(a, "sil_ge8") >= per10(b, "sil_ge8") + 2 and a["max_sil_s"] >= 15:
        sig.append("sil")
    if per10(a, "air_lost") + per10(a, "restart_lost") >= per10(b, "air_lost") + per10(b, "restart_lost") + 3:
        sig.append("lost")
    lb, la = per10(b, "lines") / 10.0, per10(a, "lines") / 10.0
    if lb >= 5 and la < 0.6 * lb:
        sig.append("starve")
    if b.get("gen_air_p90") is not None and a.get("gen_air_p90") is not None \
            and a["gen_air_p90"] > max(2 * b["gen_air_p90"], b["gen_air_p90"] + 15):
        sig.append("lat")
    db, da = per10(b, "drops_n") + per10(b, "rejects_n"), per10(a, "drops_n") + per10(a, "rejects_n")
    if da > 3 * db and (a["drops_n"] + a["rejects_n"]) >= 15:
        sig.append("drops")
    # A programme transition or a bridge can produce both sil and starve.
    worse = len(sig) >= 2 and ("lost" in sig or "drops" in sig)
    return worse, sig


def slim(w):
    return {k: w[k] for k in ("min", "lines", "evidence", "lat_n", "sil_ge5", "sil_ge8", "max_sil_s", "air_lost", "restart_lost",
                              "gen_air_p50", "gen_air_p90", "drops_n", "rejects_n", "drops", "rejects", "fact")}


def evaluate(t, data=None, cov=None, others=()):
    """前 [t-10分, t) と 後 [t, t+10分) を比べる。後の窓にほかのデプロイが入ったら confounded（判定は出すが revert しない）。"""
    b0, a1 = t - WIN, min(t + WIN, time.time())
    cov = cov or A.coverage()
    d = data or A.load(b0, a1)
    bw, aw = A.window(d, b0, t, cov), A.window(d, t, a1, cov)
    conf = [x for x in others if t < x < t + WIN]
    note = ("confounded: %d other deploy(s) inside the after window" % len(conf)) if conf else ""
    if a1 - t < MIN_WIN:
        return "inconclusive", [], bw, aw, "after window only %.0fs" % (a1 - t)
    if cov.get("ack") is None or cov["ack"] > b0:
        return "inconclusive", [], bw, aw, "ack log does not cover the before window"
    if bw["evidence"] != "observed" or aw["evidence"] != "observed":
        return "inconclusive", [], bw, aw, "incomplete playout evidence"
    worse, sig = judge(bw, aw)
    return ("worse" if worse else "not_worse"), sig, bw, aw, note


def write(rec):
    with open(OUT, "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def autorevert(infos, why, st):
    if os.path.exists(REVERT_OFF):
        return "skipped: autorevert.off"
    if any(i["rust"] for i in infos):
        return "skipped: deploy touches Rust (record only)"
    if not all(i["autorevert_ok"] for i in infos):
        return "skipped: not every commit in this deploy has trailer 'Autorevert: ok'"
    if time.time() - st.get("last_revert", 0) < 1800:
        return "skipped: auto-reverted within the last 30 min"
    git("fetch", "--quiet", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (BR, BR))
    head, orig = git("rev-parse", "HEAD").stdout.strip(), git("rev-parse", "origin/" + BR).stdout.strip()
    if head != orig:
        return "postponed: local HEAD != origin/%s (auto_sync mid-flight or local commits)" % BR
    files = sorted({f for i in infos for f in i["files"]})
    dirty = [l[3:] for l in git("status", "--porcelain", "--", *files).stdout.splitlines() if l.strip()]
    if dirty:
        return "skipped: files to revert have uncommitted local edits: %s" % ", ".join(dirty)[:200]
    wt = "/tmp/deploy_verify_wt_%d" % os.getpid()
    try:
        git("worktree", "add", "--detach", wt, "origin/" + BR, check=True)
        shas = [i["full"] for i in infos]
        r = git("revert", "--no-commit", *reversed(shas), cwd=wt)
        if r.returncode != 0:
            git("revert", "--abort", cwd=wt)
            return "failed: revert conflict: %s" % (r.stderr or r.stdout).strip()[:160]
        msg = "revert(auto): %s — deploy_verify judged the deploy clearly worse (%s)\n\n%s\nAutorevert-of: %s\n" % (
            ", ".join(i["sha"] for i in infos), why, "\n".join("Reverts %s %s" % (i["sha"], i["subject"]) for i in infos),
            " ".join(i["sha"] for i in infos))
        git("commit", "-q", "-m", msg, cwd=wt, check=True)
        p = git("push", "origin", "HEAD:" + BR, cwd=wt)
        if p.returncode != 0:
            return "failed: push rejected: %s" % (p.stderr or "").strip()[:160]
        st["last_revert"] = time.time()
        st.setdefault("reverted", []).extend(i["full"] for i in infos)
        return "reverted as %s (pushed; auto_sync deploys it)" % git("rev-parse", "--short", "HEAD", cwd=wt).stdout.strip()
    finally:
        git("worktree", "remove", "--force", wt)


def run_once():
    if os.path.exists(OFF):
        return
    now = time.time()
    st = json.load(open(STATE)) if os.path.exists(STATE) else {}
    try:
        sha = open(DEPLOYED).read().strip()
        mt = os.path.getmtime(DEPLOYED)
    except OSError:
        return
    deploys = st.setdefault("deploys", [])
    if not deploys:
        deploys.append({"sha": sha, "t": mt, "prev": None, "done": True, "first_seen": True})
    elif deploys[-1]["sha"] != sha:
        prev = deploys[-1]["sha"]
        files = [f for f in git("diff", "--name-only", prev, sha).stdout.splitlines() if f]
        inert = bool(files) and all(is_inert(f) for f in files)
        deploys.append({"sha": sha, "t": mt, "prev": prev, "done": inert, "inert": inert})
    del deploys[:-40]
    for i, dp in enumerate(deploys):
        if dp.get("done") or now < dp["t"] + WIN + 20:
            continue
        verdict, sig, bw, aw, note = evaluate(dp["t"], others=[x["t"] for x in deploys if not x.get("inert")])
        rng = ("%s..%s" % (dp["prev"], dp["sha"])) if dp.get("prev") else dp["sha"]
        shas = [s for s in git("rev-list", "--reverse", rng).stdout.split() if s][-30:] or [dp["sha"]]
        infos = [commit_info(s) for s in shas]
        action = None
        if verdict == "worse" and note.startswith("confounded"):
            action = "skipped: confounded (another deploy inside the after window)"
        elif verdict == "worse":
            action = autorevert(infos, "+".join(sig), st)
            if action.startswith("postponed") and now < dp["t"] + 3 * WIN:
                continue    # 次の回にもう一度
        for inf in infos:
            write({"at": jst(now), "deploy_at": jst(dp["t"]), "sha": inf["sha"], "subject": inf["subject"],
                   "rust": inf["rust"], "autorevert_ok": inf["autorevert_ok"], "commits_in_deploy": len(infos),
                   "verdict": verdict, "signals": sig, "note": note, "action": action,
                   "before": slim(bw), "after": slim(aw)})
        dp["done"] = True
    json.dump(st, open(STATE + ".tmp", "w"), ensure_ascii=False, indent=1)
    os.replace(STATE + ".tmp", STATE)


def reflog_deploys(day):
    """今日の HEAD の動き（commit / fast-forward）からデプロイ時刻を推定。Rust はその後の restart_lost の時刻、Python は +60秒。"""
    out = []
    for l in git("reflog", "--date=unix", "--format=%H %gd %gs", "HEAD").stdout.splitlines():
        p = l.split(" ", 2)
        if len(p) < 3:
            continue
        try:
            t = float(p[1].split("{")[1].rstrip("}"))
        except Exception:
            continue
        if time.strftime("%Y-%m-%d", time.localtime(t)) != day:
            continue
        out.append((t, p[0]))
    out.sort()
    # 同じ時刻（auto_sync の1回で一緒に入った）をまとめる
    groups = []
    for t, sha in out:
        if groups and t - groups[-1][0] < 30:
            groups[-1][1].append(sha)
        else:
            groups.append([t, [sha]])
    return groups


def backtest(only, verbose=False):
    day = time.strftime("%Y-%m-%d")
    groups = reflog_deploys(day)
    cov = A.coverage()
    t_lo = min(g[0] for g in groups) - WIN
    data = A.load(t_lo, time.time())
    rl = sorted(j["ts_ms"] / 1000.0 for j in data["ack"] if j.get("reason") == "restart_lost")
    times = []
    for t, shas in groups:
        infos = [commit_info(s) for s in shas]
        if all(f and all(is_inert(x) for x in i["files"]) for i in infos for f in [i["files"]]):
            continue
        rust = any(i["rust"] for i in infos)
        dt = next((x for x in rl if t <= x <= t + 300), t + 60) if rust else t + 60
        times.append((dt, shas, rust))
    for i, (t, shas, rust) in enumerate(times):
        short = [s[:7] for s in shas]
        if only and not any(s.startswith(o) or o.startswith(s[:7]) for s in short for o in only):
            continue
        v, sig, bw, aw, note = evaluate(t, data, cov, others=[x[0] for x in times])
        print("%s %-16s %-4s %-12s sig=%s %s" % (jst(t)[11:19], ",".join(short), "RUST" if rust else "py", v, sig, note))
        if verbose:
            print("    before", json.dumps(slim(bw), ensure_ascii=False)[:600])
            print("    after ", json.dumps(slim(aw), ensure_ascii=False)[:600])


def backtest_at(t_jst):
    """任意の時刻をデプロイと見なして判定（感度の確認用）。"""
    t = time.mktime(time.strptime(time.strftime("%Y-%m-%d ") + t_jst, "%Y-%m-%d %H:%M:%S"))
    v, sig, bw, aw, note = evaluate(t)
    print(t_jst, v, sig, note)
    print("    before", json.dumps(slim(bw), ensure_ascii=False)[:600])
    print("    after ", json.dumps(slim(aw), ensure_ascii=False)[:600])


if __name__ == "__main__":
    if len(sys.argv) >= 2 and sys.argv[1] == "--backtest":
        backtest([x for x in sys.argv[2:] if x != "-v"], "-v" in sys.argv)
    elif len(sys.argv) >= 3 and sys.argv[1] == "--at":
        for x in sys.argv[2:]:
            backtest_at(x)
    else:
        try:
            run_once()
        except Exception as e:
            write({"at": jst(time.time()), "event": "error", "error": str(e)[:300]})
