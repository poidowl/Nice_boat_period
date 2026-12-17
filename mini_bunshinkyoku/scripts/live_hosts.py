"""live_hosts.py — LIVE の machine_requests.json のうち "host": "m6" / "galleria" 宛ての依頼を、M1 が ssh で実行させる。

live_autodeploy.py の cycle() から毎回呼ばれる（同じロックの中）。M1 が唯一の書き手:
  1. origin/LIVE の concepts/live/machine_requests.json を読み、host が m6 / galleria の依頼だけ拾う。
  2. 依頼 id + LIVE sha で重複排除。未実行なら、対象機の ~/nukumi_live_runner/ に部品（live_host_job.py と
     live_autodeploy.py）を配り、切り離して起動する（対象機に常駐ジョブは置かない。同期中の ~/TTS-LABO は汚さない）。
  3. 終わった結果を取りに行き、LIVE_MACHINE の hosts/<host>/status.json と MACHINE_STATUS.md の
     「他ホストの実行結果」節、MACHINE_REQUESTS.md（書き方）に書く。LIVE には一切コミットしない。
  4. 対象機に届かない等で始められなかった依頼は、諦めずに次の回で再試行する（最大 30 回）。
止める: 各機の ~/nukumi_autofix/live_runner.off（依頼は保留され、外せば次の回で走る）。
試験: live_autodeploy.py --host-test '<json>'  … LIVE を触らず、いまの LIVE 先頭に対して依頼を流す（id は test- 始まり）。
"""
import hashlib, json, os, re, subprocess, time
from pathlib import Path

import live_autodeploy as la

REMOTE_HOSTS = {
    "m6": {"ssh": "m6-builder", "label": "M6 Mac mini", "run": "~/nukumi_live_runner"},
    # GALLERIA は USB 起動。作業場所は tmpfs（/dev/shm）。USB には書かない。
    "galleria": {"ssh": "galleria", "label": "GALLERIA（PC）", "run": "/dev/shm/nukumi_live_runner"},
}
ALL_HOSTS = ("m1",) + tuple(REMOTE_HOSTS)
SSH_OPTS = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=8"]
SCRIPTS = Path(__file__).resolve().parent
STATE = la.AUTOFIX / "live_hosts_state.json"
MAX_START_TRIES = 30
MARK_BEGIN = "<!-- live-hosts:begin -->"
MARK_END = "<!-- live-hosts:end -->"
DOC = "MACHINE_REQUESTS.md"


def load():
    try:
        return json.loads(STATE.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save(st):
    tmp = STATE.with_suffix(".tmp")
    tmp.write_text(json.dumps(st, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STATE)


def ssh(host, cmd, timeout=60, stdin=None):
    try:
        p = subprocess.run(["/usr/bin/ssh"] + SSH_OPTS + [REMOTE_HOSTS[host]["ssh"], cmd], input=stdin,
                           capture_output=True, timeout=timeout, env=la.ENV)
        return p.returncode, (p.stdout or b"").decode("utf-8", "replace") + (p.stderr or b"").decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return 124, "[ssh timeout %ss]" % timeout


def put(host, data, remote_path, timeout=60):
    rp = remote_path
    cmd = 'mkdir -p "$(dirname %s)" && cat > %s.tmp && mv %s.tmp %s' % (rp, rp, rp, rp)
    return ssh(host, cmd, timeout=timeout, stdin=data)


def host_of(r):
    h = r.get("host", "m1") if isinstance(r, dict) else "m1"
    return h if isinstance(h, str) else json.dumps(h)


def read_requests(sha, override=None):
    if override is not None:
        obj = override
    else:
        rc, out = la.git("show", "%s:concepts/live/machine_requests.json" % sha)
        if rc:
            return [], None
        try:
            obj = json.loads(out)
        except Exception as e:
            return [], "machine_requests.json is not valid JSON: %s" % e
    items = obj.get("requests", obj) if isinstance(obj, dict) else obj
    reqs = []
    for i, r in enumerate(items if isinstance(items, list) else []):
        if isinstance(r, dict):
            r = dict(r)
            r.setdefault("id", "req%d" % i)
            reqs.append(r)
    return reqs, None


def R(host):
    return REMOTE_HOSTS[host]["run"]


def deploy_parts(host, hst):
    files = {n: (SCRIPTS / n).read_bytes() for n in ("live_host_job.py", "live_autodeploy.py")}
    digest = hashlib.sha256(b"".join(files[n] for n in sorted(files))).hexdigest()[:16]
    if hst.get("parts") == digest:
        rc, out = ssh(host, "test -f " + R(host) + "/live_host_job.py && test -f " + R(host) + "/live_autodeploy.py && echo yes")
        if rc == 0 and "yes" in out:
            return True, ""
    for n, b in files.items():
        rc, out = put(host, b, "" + R(host) + "/" + n)
        if rc:
            return False, "deploy %s failed: %s" % (n, la.tail(out, 2))
    rc, out = ssh(host, "mkdir -p ~/nukumi_autofix " + R(host) + "/results " + R(host) + "/jobs")
    if rc:
        return False, "mkdir failed: %s" % la.tail(out, 2)
    hst["parts"] = digest
    return True, ""


def start_job(host, key, sha, req):
    rc, out = put(host, json.dumps(req, ensure_ascii=False).encode("utf-8"), "" + R(host) + "/jobs/%s.json" % key)
    if rc:
        return False, "put request failed: " + la.tail(out, 2)
    cmd = ("cd " + R(host) + " && rm -f results/{k}.json && "
           "nohup /usr/bin/nice -n 19 python3 live_host_job.py {h} {k} {s} jobs/{k}.json > jobs/{k}.log 2>&1 < /dev/null & "
           "echo started").format(k=key, h=host, s=sha)
    rc, out = ssh(host, cmd)
    return rc == 0 and "started" in out, la.tail(out, 2)


def poll_job(host, key):
    rc, out = ssh(host, "cat " + R(host) + "/results/%s.json 2>/dev/null" % key)
    if rc == 0 and out.strip().startswith("{"):
        try:
            return json.loads(out)
        except Exception:
            return None
    return None


def job_status(host, key):
    rc, out = ssh(host, 'p=$(cat ' + R(host) + '/jobs/%s.pid 2>/dev/null); if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then echo alive; else echo dead; tail -8 ' + R(host) + '/jobs/%s.log 2>/dev/null; fi' % (key, key))
    return out


def remote_off(host):
    rc, out = ssh(host, "test -e ~/nukumi_autofix/live_runner.off && echo off || echo on")
    if rc:
        return None
    return "off" in out


def process(head, override=None):
    st = load()
    jobs = st.setdefault("jobs", {})
    hosts = st.setdefault("hosts", {})
    changed = False
    reqs, perr = read_requests(head, override)
    if perr:
        la.log(event="host_requests_parse_error", err=perr)
    live_ids = set()
    for r in reqs:
        h = host_of(r)
        if h == "m1":
            continue
        rid = str(r.get("id"))
        live_ids.add((h, rid))
        hh = h if h in REMOTE_HOSTS else "bad"
        key = "%s-%s-%s" % (hh, re.sub(r"[^A-Za-z0-9_.\-]", "_", rid)[:60], head[:7])
        if key in jobs:
            if jobs[key].get("state") == "superseded":
                jobs[key]["state"] = "pending"
                changed = True
            continue
        ent = {"key": key, "id": rid, "host": h, "sha": head, "action": r.get("action"), "args": r.get("args") or {},
               "request": r, "created": la.now_jst(), "tries": 0}
        if h not in REMOTE_HOSTS:
            ent.update(state="done", ok=False, result="rejected: host %r not in %s" % (h, list(ALL_HOSTS)), at=la.now_jst())
        else:
            err = la.validate_request(r)
            if err:
                ent.update(state="done", ok=False, result="rejected: " + err, at=la.now_jst())
            else:
                ent["state"] = "pending"
        jobs[key] = ent
        changed = True
    if override is None:
        # 依頼が新しい版で別の中身に変わった/消えたら、古い版の未着手分は流さない
        for key, j in jobs.items():
            if j.get("state") != "pending":
                continue
            if str(j.get("id", "")).startswith("test-"):
                continue
            if j["sha"] == head:
                if (j["host"], j["id"]) not in live_ids:
                    j.update(state="superseded", note="removed from machine_requests.json")
                    changed = True
                continue
            same = [r for r in reqs if host_of(r) == j["host"] and str(r.get("id")) == j["id"]]
            if not same or json.dumps(same[0], sort_keys=True) != json.dumps(j["request"], sort_keys=True):
                j.update(state="superseded", note="superseded by LIVE " + head[:7])
                changed = True
    for key, j in sorted(jobs.items(), key=lambda kv: kv[1].get("created", "")):
        h = j["host"]
        if h not in REMOTE_HOSTS:
            continue
        hst = hosts.setdefault(h, {})
        if j["state"] == "pending":
            off = remote_off(h)
            if off is None:
                j["tries"] += 1
                j["last_error"] = "ssh unreachable at " + la.now_jst()
                if j["tries"] >= MAX_START_TRIES:
                    j.update(state="done", ok=False, result="gave up: %s unreachable" % h, at=la.now_jst())
                hst["reachable"] = False
                changed = True
                continue
            hst["reachable"] = True
            hst["off"] = off
            if off:
                if j.get("note") != "paused":
                    j["note"] = "paused"
                    changed = True
                continue
            j.pop("note", None)
            # 起動の ssh が時間切れでも、向こうで走り終えた結果があれば拾う（再起動で結果を消さない）
            if j.get("launch_attempted"):
                res = poll_job(h, key)
                if res is not None and res.get("state") != "off":
                    j.update(state="done", ok=bool(res.get("ok")), result=res.get("result"), sec=res.get("sec"),
                             at=res.get("at"), started=res.get("started"), machine=res.get("machine"),
                             work_dir=res.get("work_dir"), work_fstype=res.get("work_fstype"))
                    ssh(h, "rm -f " + R(h) + "/results/%s.json" % key)
                    la.log(event="host_job_done", host=h, key=key, ok=j["ok"], sec=j.get("sec"), note="late collect")
                    changed = True
                    continue
                if res is None and job_status(h, key).split(chr(10))[0].strip() == "alive":
                    j.update(state="running", started=j.get("started") or la.now_jst(), started_ts=j.get("started_ts") or time.time())
                    changed = True
                    continue
            j["launch_attempted"] = True
            ok, err = deploy_parts(h, hst)
            if ok:
                ok, err = start_job(h, key, j["sha"], j["request"])
            if ok:
                j.update(state="running", started=la.now_jst(), started_ts=time.time())
                la.log(event="host_job_start", host=h, key=key, sha=j["sha"], action=j["action"])
            else:
                j["tries"] += 1
                j["last_error"] = err
                if j["tries"] >= MAX_START_TRIES:
                    j.update(state="done", ok=False, result="gave up starting: %s" % err, at=la.now_jst())
            changed = True
        elif j["state"] == "running":
            res = poll_job(h, key)
            if res is None:
                if time.time() - j.get("started_ts", time.time()) > 90:
                    info = job_status(h, key)
                    if info.split("\n")[0].strip() == "dead":
                        j["crashes"] = j.get("crashes", 0) + 1
                        if j["crashes"] <= 2:
                            j.update(state="pending", last_error="job died without result (retry %d): %s" % (j["crashes"], info[-400:]))
                        else:
                            j.update(state="done", ok=False, result="job died without result 3 times: " + info[-600:], at=la.now_jst())
                        la.log(event="host_job_died", host=h, key=key, crashes=j["crashes"])
                        changed = True
                        continue
                try:
                    tmin = int((j.get("args") or {}).get("timeout_min") or 30)
                except Exception:
                    tmin = 30
                limit = 60 * (tmin + 15)
                if time.time() - j.get("started_ts", time.time()) > limit:
                    info = job_status(h, key)
                    if "alive" not in info.split("\n")[0]:
                        j.update(state="done", ok=False, result="no result and job not running: " + info[-500:], at=la.now_jst())
                        changed = True
                continue
            if res.get("state") == "off":
                j.update(state="pending", note="paused")
                changed = True
                continue
            j.update(state="done", ok=bool(res.get("ok")), result=res.get("result"), sec=res.get("sec"),
                     at=res.get("at"), started=res.get("started", j.get("started")), machine=res.get("machine"),
                     work_dir=res.get("work_dir"), work_fstype=res.get("work_fstype"))
            la.log(event="host_job_done", host=h, key=key, ok=j["ok"], sec=j.get("sec"))
            ssh(h, "rm -f " + R(h) + "/results/%s.json" % key)
            changed = True
    for h in REMOTE_HOSTS:
        hst = hosts.setdefault(h, {})
        off = remote_off(h)
        hst["reachable"] = off is not None
        if off is not None:
            hst["off"] = off
        hst["checked"] = la.now_jst()
    done = sorted([k for k, j in jobs.items() if j["state"] in ("done", "superseded")], key=lambda k: jobs[k].get("at") or jobs[k].get("created") or "")
    for k in done[:-80]:
        del jobs[k]
    save(st)
    if changed or st.get("published_digest") != digest_of(st) or not st.get("published"):
        publish(st)
    return changed


def digest_of(st):
    pub = {h: {k: v for k, v in (st.get("hosts", {}).get(h) or {}).items() if k not in ("checked",)} for h in REMOTE_HOSTS}
    body = {"jobs": {k: {x: j.get(x) for x in ("state", "ok", "note", "result", "at")} for k, j in st.get("jobs", {}).items()}, "hosts": pub}
    return hashlib.sha256(json.dumps(body, sort_keys=True, ensure_ascii=False).encode()).hexdigest()


def host_report(st, h):
    jobs = [j for j in st.get("jobs", {}).values() if j["host"] == h]
    jobs.sort(key=lambda j: j.get("at") or j.get("created") or "", reverse=True)
    hs = st.get("hosts", {}).get(h) or {}
    out = []
    for j in jobs[:30]:
        out.append({k: j.get(k) for k in ("id", "key", "sha", "action", "args", "state", "ok", "sec", "started", "at", "note", "result", "last_error", "work_dir", "work_fstype") if j.get(k) is not None})
    return {"host": h, "label": REMOTE_HOSTS[h]["label"], "updated": la.now_jst(), "reachable_from_m1": hs.get("reachable"),
            "off_switch": "~/nukumi_autofix/live_runner.off", "off": hs.get("off"), "checked": hs.get("checked"), "jobs": out}


def render_section(st):
    L = [MARK_BEGIN, "## 他ホストの実行結果（M6 / GALLERIA）", "",
         "LIVE の concepts/live/machine_requests.json で host に m6 か galleria を付けた依頼を、M1 が ssh で各機に実行させて、ここへ書く。書き方は同じブランチの MACHINE_REQUESTS.md。", ""]
    for h in REMOTE_HOSTS:
        rep = host_report(st, h)
        L.append("### %s（%s）— 到達: %s / 停止スイッチ: %s" % (rep["label"], h, "OK" if rep["reachable_from_m1"] else "NG",
                                                         "ON（保留中）" if rep.get("off") else "OFF"))
        L.append("")
        shown = [j for j in rep["jobs"] if j.get("state") != "superseded"]
        if not shown:
            L.append("- まだ依頼なし（結果ファイル: hosts/%s/status.json）" % h)
        for j in shown[:10]:
            state = j.get("state")
            tag = ("OK" if j.get("ok") else "NG") if state == "done" else ("実行中" if state == "running" else ("保留（停止スイッチ）" if j.get("note") == "paused" else "待ち"))
            L.append("- %s %s @%s %s: %s — %s" % (la.q(j.get("id")), j.get("action"), (j.get("sha") or "")[:7], tag, j.get("at") or j.get("started") or "",
                                                 str(j.get("result") or j.get("last_error") or "").strip()[:1200].replace("\n", " / ")))
        L.append("- 詳細: hosts/%s/status.json" % h)
        L.append("")
    bad = [j for j in st.get("jobs", {}).values() if j["host"] not in REMOTE_HOSTS]
    for j in bad[:5]:
        L.append("- %s: %s" % (la.q(j.get("id")), j.get("result")))
    L.append(MARK_END)
    return "\n".join(L)


def render_doc():
    ex = {"requests": [
        {"id": "m6-loop-001", "host": "m6", "action": "run_live_script", "args": {"script": "test_live_loop.mjs", "timeout_min": 10}},
        {"id": "pc-fs01-001", "host": "galleria", "action": "run_live_script", "args": {"script": "fs01_d_metric.mjs", "argv": [], "timeout_min": 10}},
        {"id": "m1-pip-001", "action": "pip_install", "args": {"packages": ["scipy"]}},
    ]}
    L = ["# MACHINE_REQUESTS — クラウド LLM（Astra など）から M1 / M6 / GALLERIA に計算を頼む書き方", "",
         "LIVE ブランチの concepts/live/machine_requests.json にコミットすると、M1 の自動配備（約 2 分おき）が拾って実行し、結果をこの LIVE_MACHINE ブランチに書く。人の手はいらない。LIVE には機械側からコミットしない。", "",
         "## 形式", "", "~~~json", json.dumps(ex, ensure_ascii=False, indent=2), "~~~", "",
         "- host（省略可）: \"m1\"（既定）/ \"m6\" / \"galleria\"（PC）。それ以外は拒否して結果に理由を書く。",
         "- id: 依頼の名前（英数と _. - の 80 文字まで）。同じ id ＋ 同じ LIVE の版は一度だけ実行する。もう一度走らせたいときは id を変えるか、新しい版でコミットする。",
         "- action: 使える作業は下の表。任意のコマンドは受け付けない。M6 / GALLERIA でも同じ表の作業だけを同じ検査で通す。", "",
         "| action | 内容 |", "|---|---|"]
    for k, v in la.ACTIONS.items():
        L.append("| %s | %s |" % (la.q(k), v))
    L += ["", "rerun を M6 / GALLERIA に宛てた場合は、その機で concepts/live/test_* を実行して結果を返す（本番の版の差し替えは M1 だけが行う）。", "",
          "## 結果の置き場所", "",
          "- M1: MACHINE_STATUS.md の machine_requests 節と status.json",
          "- M6: hosts/m6/status.json と MACHINE_STATUS.md の「他ホストの実行結果」節",
          "- GALLERIA（PC）: hosts/galleria/status.json と同上",
          "- GALLERIA は USB メモリから起動しているので、GALLERIA での実行場所（コードの展開・venv・pip/npm のキャッシュ・HF のダウンロード・結果）はすべて RAM ディスク /dev/shm/nukumi_live_runner に置く。pip_install で入れた物は再起動で消えるが、次の依頼のときに自動で作り直す。作業場所が tmpfs でなければ実行を拒否する。各結果の work_dir / work_fstype に実行場所とファイルシステムの種類を書く。",
          "- 各機とも最低優先度（nice 19）で実行する。届かなかったときは次の回で自動で再試行する。", "",
          "## 止めるとき", "",
          "- M1: ~/nukumi_autofix/live_autodeploy.off",
          "- M6 / GALLERIA: その機の ~/nukumi_autofix/live_runner.off（置いている間、その機あての依頼は保留。外せば次の回で走る）", "",
          "仕組み: M6 / GALLERIA には常駐ジョブを置かず、M1 が ssh で部品を配って起動し、結果を回収して push する（書き手は M1 だけ）。", ""]
    return "\n".join(L)


def publish(st):
    try:
        if not (la.STATUS_WT / ".git").exists():
            return
        la.git("fetch", "origin", "+refs/heads/%s:refs/remotes/origin/%s" % (la.STATUS_BR, la.STATUS_BR))
        la.git("reset", "--hard", "refs/remotes/origin/" + la.STATUS_BR, cwd=la.STATUS_WT)
        for h in REMOTE_HOSTS:
            d = la.STATUS_WT / "hosts" / h
            d.mkdir(parents=True, exist_ok=True)
            (d / "status.json").write_text(json.dumps(host_report(st, h), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        (la.STATUS_WT / DOC).write_text(render_doc(), encoding="utf-8")
        mdp = la.STATUS_WT / "MACHINE_STATUS.md"
        md = mdp.read_text(encoding="utf-8") if mdp.exists() else "# MACHINE_STATUS\n"
        mdp.write_text(splice(md, render_section(st)), encoding="utf-8")
        la.git("add", "hosts", DOC, "MACHINE_STATUS.md", cwd=la.STATUS_WT)
        st["published_digest"] = digest_of(st)
        if la.git("diff", "--cached", "--quiet", cwd=la.STATUS_WT)[0] == 0:
            st["published"] = True
            save(st)
            return
        la.git("-c", "user.name=live-autodeploy (M1 bot)", "-c", "user.email=live-autodeploy@users.noreply.github.com",
               "commit", "-q", "-m", "[machine-status][automated] host results (m6/galleria)", cwd=la.STATUS_WT)
        rc, out = la.git("push", "origin", "HEAD:refs/heads/" + la.STATUS_BR, cwd=la.STATUS_WT, timeout=120)
        st["published"] = rc == 0
        save(st)
        la.log(event="host_status_push", ok=rc == 0, err=None if rc == 0 else la.tail(out, 3))
    except Exception as e:
        la.log(event="host_status_write_error", err=str(e))


def splice(md, section):
    if MARK_BEGIN in md and MARK_END in md:
        a = md.index(MARK_BEGIN)
        b = md.index(MARK_END) + len(MARK_END)
        return md[:a] + section + md[b:]
    return md.rstrip("\n") + "\n\n" + section + "\n"


def keep_section(md):
    """live_autodeploy が MACHINE_STATUS.md を書き直すとき、他ホストの節を残す。"""
    try:
        p = la.STATUS_WT / "MACHINE_STATUS.md"
        if p.exists():
            old = p.read_text(encoding="utf-8")
            if MARK_BEGIN in old and MARK_END in old:
                return splice(md, old[old.index(MARK_BEGIN):old.index(MARK_END) + len(MARK_END)])
    except Exception:
        pass
    return md

