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
import hashlib, json, os, re, subprocess, time, urllib.request, urllib.error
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
MCP_QUEUE_URL = os.environ.get("LIVE_MCP_QUEUE_URL", "http://192.168.50.228:8099/jobs/pending")
MCP_ACK_URL = os.environ.get("LIVE_MCP_ACK_URL", "http://192.168.50.228:8099/jobs/ack")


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


def read_mcp_requests(url=None):
    """GALLERIA cassette-mcp の LAN キュー (/jobs/pending) から保留中の m6/galleria 依頼を取る。"""
    try:
        with urllib.request.urlopen(url or MCP_QUEUE_URL, timeout=4) as r:
            obj = json.loads(r.read().decode("utf-8"))
    except Exception as e:
        la.log(event="mcp_queue_poll_skip", err=str(e)[:200])
        return []
    items = obj.get("jobs", obj) if isinstance(obj, dict) else obj
    out = []
    for r in (items if isinstance(items, list) else []):
        if isinstance(r, dict) and r.get("id"):
            d = dict(r)
            d["_source"] = "mcp"
            out.append(d)
    return out


def ack_mcp_requests(ids, url=None):
    if not ids:
        return
    try:
        body = json.dumps({"ids": list(ids)}, ensure_ascii=False).encode("utf-8")
        req = urllib.request.Request(url or MCP_ACK_URL, data=body, headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=4) as r:
            r.read()
    except Exception as e:
        la.log(event="mcp_queue_ack_skip", err=str(e)[:200])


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
    cmd = ("cd " + R(host) + " && rm -f results/{k}.json outputs/{k}.out outputs/{k}.err && "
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


def fetch_file(host, remote):
    """ssh の標準出力だけを bytes で取る（ssh 自身の標準エラーは混ぜない）。無ければ None。"""
    try:
        p = subprocess.run(["/usr/bin/ssh"] + SSH_OPTS + [REMOTE_HOSTS[host]["ssh"], "cat " + remote],
                           capture_output=True, timeout=180, env=la.ENV)
    except subprocess.TimeoutExpired:
        return None
    return p.stdout if p.returncode == 0 else None


def fetch_stdout(host, key):
    rc, out = ssh(host, "cat " + R(host) + "/outputs/%s.out 2>/dev/null" % key, timeout=120)
    return out if rc == 0 else None


def numbers_only(text):
    """公開してよいのは数値と試験 ID だけ。JSON（1 個）か JSON Lines で、値が数値・真偽・null、
    または error の種類名（英字だけ）のものだけ通す。文字列・配列の文字列・日本語が混ざれば載せない。"""
    def ok_value(v, k=None):
        if v is None or isinstance(v, (bool, int, float)):
            return True
        if isinstance(v, str):
            return k == "error" and re.fullmatch(r"[A-Za-z_]{1,40}", v) is not None
        if isinstance(v, list):
            return all(ok_value(x) for x in v)
        if isinstance(v, dict):
            return all(re.fullmatch(r"[A-Za-z0-9_\-]{1,40}", str(kk)) is not None and ok_value(vv, kk) for kk, vv in v.items())
        return False
    body = (text or "").strip()
    if not body:
        return False, "empty output"
    if len(body.encode("utf-8")) > la.RESULT_MAX_BYTES:
        return False, "output too large"
    try:
        objs = [json.loads(body)]
    except Exception:
        objs = []
        for i, line in enumerate(body.splitlines()):
            if not line.strip():
                continue
            try:
                objs.append(json.loads(line))
            except Exception:
                return False, "line %d is not JSON" % (i + 1)
    for o in objs:
        if not isinstance(o, dict) or not ok_value(o):
            return False, "output has non-numeric content; not published"
    return True, "%d records" % len(objs)



JOB_OUT_MAX = 5 * 2**20  # 公開する全文の上限。超えたら先頭だけ載せて注記する
JOB_ERR_MAX = 64 * 2**10


def all_json_lines(text):
    lines = [l for l in text.splitlines() if l.strip()]
    if not lines:
        return False
    for l in lines:
        try:
            json.loads(l)
        except Exception:
            return False
    return True


def collect_full_output(h, key, j, res):
    """終わった依頼の標準出力の全文を回収し、LIVE_MACHINE の results/jobs/<host>/<id> に置く予約をする。
    run_private_script は数値と試験 ID だけの出力しか載せない。"""
    fo = res.get("full_output")
    private = j.get("action") == "run_private_script"
    if fo is None and not (private and res.get("stdout_saved")):
        return  # 古い部品で走った依頼（全文は残っていない）
    jid = str(j.get("id") or "")
    if not la.SAFE_NAME.fullmatch(jid):
        j["result_file_note"] = "bad job id"
        return
    raw = fetch_file(h, R(h) + "/outputs/%s.out" % key)
    if raw is None:
        j["result_file_note"] = "full stdout not found on %s" % h
        return
    text = raw.decode("utf-8", "replace")
    if private:
        ok, why = numbers_only(text)
        if not ok:
            j["result_file_note"] = "private output not published (numbers-only policy): " + why
            return
    err = b""
    if isinstance(fo, dict) and fo.get("stderr_saved") and not private:
        err = fetch_file(h, R(h) + "/outputs/%s.err" % key) or b""
    note = []
    data = raw
    if len(data) > JOB_OUT_MAX:
        cut = data[:JOB_OUT_MAX]
        nl = cut.rfind(b"\n")
        cut = cut[:nl + 1] if nl > 0 else cut
        note.append("[truncated: full stdout is %d bytes; only the first %d bytes are published here]" % (len(data), len(cut)))
        data = cut
    if isinstance(fo, dict) and fo.get("host_cut_bytes"):
        note.append("[truncated on %s: output exceeded %d bytes]" % (h, fo["host_cut_bytes"]))
    body = data.decode("utf-8", "replace")
    ext = "jsonl" if (all_json_lines(body) and not note and not err.strip()) else "txt"
    if err.strip():
        e = err[:JOB_ERR_MAX].decode("utf-8", "replace")
        body = body + ("" if body.endswith("\n") or not body else "\n") + "----- stderr%s -----\n" % (
            " (first %d bytes)" % JOB_ERR_MAX if len(err) > JOB_ERR_MAX else "") + e
    if note:
        body = body + ("" if body.endswith("\n") or not body else "\n") + "\n".join(note) + "\n"
    path = "results/jobs/%s/%s.%s" % (h, jid, ext)
    j["output_publish"] = {"path": path, "text": body}
    j["result_file"] = path
    j.pop("result_file_note", None)
    if note:
        j["result_file_note"] = "; ".join(note)


def collect_stdout(h, key, j, res):
    saved = res.get("stdout_saved")
    if not saved:
        return
    path = saved.get("path") if isinstance(saved, dict) else None
    if not path or not la.RESULT_PATH.fullmatch(str(path)):
        j["published_stdout"] = "bad path"
        return
    text = fetch_stdout(h, key)
    if text is None:
        j["published_stdout"] = "stdout file missing on %s" % h
        return
    ok, why = numbers_only(text)
    if not ok:
        j["published_stdout"] = "not published: " + why
        return
    pend = j.setdefault("stdout_publish", {})
    pend.update(path=path, text=text, check=why)
    j["published_stdout"] = "pending publish to " + path


def job_status(host, key):
    # 注意: % は + より強く結合するので、文字列をつないでから % を当てる（括弧が無いと 03:40 から毎回 TypeError で止まっていた）
    cmd = ('p=$(cat ' + R(host) + '/jobs/%s.pid 2>/dev/null); if [ -n "$p" ] && kill -0 "$p" 2>/dev/null; then echo alive; else echo dead; tail -8 '
           + R(host) + '/jobs/%s.log 2>/dev/null; fi') % (key, key)
    rc, out = ssh(host, cmd)
    return out


def probe_caps(host, hst):
    """対象機の部品を最新にして、capabilities（VOICEVOX・非公開の声・ブランチ・空き容量）を取る。"""
    ok, err = deploy_parts(host, hst)
    if not ok:
        return None, err
    rc, out = ssh(host, "cd " + R(host) + " && /usr/bin/nice -n 19 python3 live_host_job.py " + host + " --capabilities", timeout=90)
    for line in reversed(out.splitlines()):
        if line.strip().startswith("{"):
            try:
                return json.loads(line), ""
            except Exception:
                break
    return None, "capabilities probe failed: " + la.tail(out, 2)


def missing_needs(req, caps):
    """依頼の needs（例 ["voicevox", "private_voice"]）のうち、いま対象機に無いもの。"""
    needs = req.get("needs") or []
    if not isinstance(needs, list) or not caps:
        return []
    miss = []
    for n in needs:
        if n == "voicevox" and not (caps.get("voicevox") or {}).get("reachable"):
            miss.append(n)
        elif n == "private_voice" and not (caps.get("private_voice") or {}).get("present"):
            miss.append(n)
    return miss


GAP_PATTERNS = (
    ("voicevox", re.compile(r"(ECONNREFUSED[^\n]*50021|50021[^\n]*(refused|refus)|VOICEVOX_URL[^\n]*(not set|missing)|voicevox[^\n]*(unreachable|not running|connection refused))", re.I)),
    ("private_voice", re.compile(r"(NUKUMI_PRIVATE_VOICE_DIR|private_voice)[^\n]*(not set|missing|No such file|ENOENT|not found)", re.I)),
    ("ref", re.compile(r"ref not found on origin")),
    ("script", re.compile(r"script not found in")),
)


def capability_gap(j, caps):
    """失敗した依頼が、機能不足（部品・ブランチ・スクリプトが無い）で落ちたかを見分ける。"""
    if j.get("state") != "done" or j.get("ok"):
        return None
    res = str(j.get("result") or "")
    for name, pat in GAP_PATTERNS:
        if pat.search(res):
            return name
    if caps and "Expected host at" in res:
        return "akina_host_pin"
    return None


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
    mcp_reqs = read_mcp_requests() if override is None else []
    mcp_acked = []
    live_ids = set()
    for r in reqs + mcp_reqs:
        h = host_of(r)
        if h == "m1":
            continue
        rid = str(r.get("id"))
        is_mcp = r.get("_source") == "mcp"
        if not is_mcp:
            live_ids.add((h, rid))
        hh = h if h in REMOTE_HOSTS else "bad"
        key = "%s-%s-%s" % (hh, re.sub(r"[^A-Za-z0-9_.\-]", "_", rid)[:60], head[:7])
        if is_mcp:
            if any(str(j.get("id")) == rid for j in jobs.values()):
                mcp_acked.append(rid)
                continue
        elif key in jobs:
            if jobs[key].get("state") == "superseded":
                jobs[key]["state"] = "pending"
                changed = True
            continue
        clean_r = {k: v for k, v in r.items() if k != "_source"}
        ent = {"key": key, "id": rid, "host": h, "sha": head, "action": clean_r.get("action"), "args": clean_r.get("args") or {},
               "ref": la.request_ref(clean_r),
               "request": clean_r, "created": la.now_jst(), "tries": 0}
        if is_mcp:
            ent["source"] = "mcp"
        if h not in REMOTE_HOSTS:
            ent.update(state="done", ok=False, result="rejected: host %r not in %s" % (h, list(ALL_HOSTS)), at=la.now_jst())
        else:
            err = la.validate_request(clean_r)
            if not err and clean_r.get("action") == "rerun":
                err = "rerun is only for M1, not remote hosts"
            needs = clean_r.get("needs")
            if not err and needs is not None and (not isinstance(needs, list) or any(n not in ("voicevox", "private_voice") for n in needs)):
                err = "needs must be a list of ['voicevox', 'private_voice']"
            if err:
                ent.update(state="done", ok=False, result="rejected: " + err, at=la.now_jst())
            else:
                ent["state"] = "pending"
        jobs[key] = ent
        if is_mcp:
            mcp_acked.append(rid)
        changed = True
    if mcp_acked:
        save(st)
        ack_mcp_requests(mcp_acked)
    if override is None:
        # 依頼が新しい版で別の中身に変わった/消えたら、古い版の未着手分は流さない
        for key, j in jobs.items():
            if j.get("state") != "pending":
                continue
            if str(j.get("id", "")).startswith("test-") or j.get("source") == "mcp":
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
    # 依頼を走らせる前に、各機でできることを確かめる（needs の判定と公開に使う）
    for h in REMOTE_HOSTS:
        hst = hosts.setdefault(h, {})
        off = remote_off(h)
        hst["reachable"] = off is not None
        if off is not None:
            hst["off"] = off
            caps, cerr = probe_caps(h, hst)
            if caps:
                hst["capabilities"] = caps
                hst.pop("capabilities_error", None)
            else:
                hst["capabilities_error"] = cerr
        hst["checked"] = la.now_jst()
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
            if j.get("note") == "paused":
                j.pop("note", None)
            caps = (hosts.get(h) or {}).get("capabilities")
            miss = missing_needs(j["request"], caps)
            if miss:
                if j.get("note") != "waiting" or j.get("waiting_for") != miss:
                    j.update(note="waiting", waiting_for=miss)
                    changed = True
                continue
            if j.get("note") == "waiting":
                j.pop("note", None)
                j.pop("waiting_for", None)
            # 起動の ssh が時間切れでも、向こうで走り終えた結果があれば拾う（再起動で結果を消さない）
            if j.get("launch_attempted"):
                res = poll_job(h, key)
                if res is not None and res.get("state") != "off":
                    j.update(state="done", ok=bool(res.get("ok")), result=res.get("result"), sec=res.get("sec"),
                             at=res.get("at"), started=res.get("started"), machine=res.get("machine"),
                             work_dir=res.get("work_dir"), work_fstype=res.get("work_fstype"))
                    collect_stdout(h, key, j, res)
                    collect_full_output(h, key, j, res)
                    ssh(h, ("rm -f " + R(h) + "/results/%s.json " + R(h) + "/outputs/%s.out " + R(h) + "/outputs/%s.err") % (key, key, key))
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
            collect_stdout(h, key, j, res)
            collect_full_output(h, key, j, res)
            la.log(event="host_job_done", host=h, key=key, ok=j["ok"], sec=j.get("sec"))
            ssh(h, ("rm -f " + R(h) + "/results/%s.json " + R(h) + "/outputs/%s.out " + R(h) + "/outputs/%s.err") % (key, key, key))
            changed = True
    done = sorted([k for k, j in jobs.items() if j["state"] in ("done", "superseded")], key=lambda k: jobs[k].get("at") or jobs[k].get("created") or "")
    for k in done[:-80]:
        del jobs[k]
    save(st)
    if changed or st.get("published_digest") != digest_of(st) or not st.get("published"):
        publish(st)
    return changed


def digest_of(st):
    def stable(c):
        if not isinstance(c, dict):
            return c
        c = {k: v for k, v in c.items() if k != "checked"}
        return c
    pub = {h: dict({k: v for k, v in (st.get("hosts", {}).get(h) or {}).items() if k not in ("checked", "capabilities")},
                   capabilities=stable((st.get("hosts", {}).get(h) or {}).get("capabilities"))) for h in REMOTE_HOSTS}
    body = {"jobs": {k: {x: j.get(x) for x in ("state", "ok", "note", "result", "at")} for k, j in st.get("jobs", {}).items()}, "hosts": pub}
    return hashlib.sha256(json.dumps(body, sort_keys=True, ensure_ascii=False).encode()).hexdigest()


def host_report(st, h):
    jobs = [j for j in st.get("jobs", {}).values() if j["host"] == h]
    jobs.sort(key=lambda j: j.get("at") or j.get("created") or "", reverse=True)
    hs = st.get("hosts", {}).get(h) or {}
    out = []
    for j in jobs[:30]:
        out.append({k: j.get(k) for k in ("id", "key", "sha", "ref", "action", "args", "state", "ok", "sec", "started", "at", "note", "waiting_for", "result", "last_error", "work_dir", "work_fstype",
                                  "result_file", "published_stdout", "result_file_note") if j.get(k) is not None})
    return {"host": h, "label": REMOTE_HOSTS[h]["label"], "updated": la.now_jst(), "reachable_from_m1": hs.get("reachable"),
            "off_switch": "~/nukumi_autofix/live_runner.off", "off": hs.get("off"), "checked": hs.get("checked"),
            "capabilities": hs.get("capabilities"), "capabilities_error": hs.get("capabilities_error"),
            "attention": attention(st, h), "jobs": out}


def attention(st, h):
    """Astra が人を挟まずに読める「止まっている理由」の一覧。"""
    caps = (st.get("hosts", {}).get(h) or {}).get("capabilities")
    out = []
    for j in st.get("jobs", {}).values():
        if j["host"] != h or j.get("state") == "superseded":
            continue
        if j.get("note") == "waiting":
            out.append({"id": j["id"], "kind": "waiting_capability", "missing": j.get("waiting_for"),
                        "next": "機能が揃えば次の回（約2分）で自動で走る"})
            continue
        gap = capability_gap(j, caps)
        if gap:
            out.append({"id": j["id"], "kind": "failed_missing_capability", "missing": gap, "ref": j.get("ref"),
                        "detail": str(j.get("result") or "").strip().splitlines()[-1][:300] if str(j.get("result") or "").strip() else "",
                        "next": "原因が解消したら同じ依頼を新しい id で出し直せば走る"})
        elif j.get("state") == "done" and not j.get("ok") and str(j.get("result") or "").startswith("rejected:"):
            out.append({"id": j["id"], "kind": "rejected", "detail": str(j.get("result"))[:300],
                        "next": "MACHINE_REQUESTS.md の形式に合わせて新しい id で出し直す"})
    return out[:20]


def caps_lines(rep):
    c = rep.get("capabilities")
    if not c:
        return ["- できること: 未取得%s" % (("（%s）" % rep["capabilities_error"]) if rep.get("capabilities_error") else ""), ""]
    vv = c.get("voicevox") or {}
    pv = c.get("private_voice") or {}
    refs = c.get("refs") or {}
    wd = c.get("work_dir") or {}
    return ["- できること（%s 時点）: VOICEVOX %s / 非公開の声 %s / ブランチ %s / 作業場所の空き %s GiB（%s） / node %s" % (
        c.get("checked"),
        ("あり " + str(vv.get("version"))) if vv.get("reachable") else "なし（%s に応答なし）" % vv.get("url"),
        "あり" if pv.get("present") else "なし",
        ", ".join("%s %s" % (b, (s or "なし")[:7]) for b, s in refs.items()),
        wd.get("free_gib"), wd.get("fstype"), c.get("node")), ""]


def render_section(st):
    L = [MARK_BEGIN, "## 他ホストの実行結果（M6 / GALLERIA）", "",
         "LIVE の concepts/live/machine_requests.json で host に m6 か galleria を付けた依頼を、M1 が ssh で各機に実行させて、ここへ書く。書き方は同じブランチの MACHINE_REQUESTS.md。", ""]
    for h in REMOTE_HOSTS:
        rep = host_report(st, h)
        L.append("### %s（%s）— 到達: %s / 停止スイッチ: %s" % (rep["label"], h, "OK" if rep["reachable_from_m1"] else "NG",
                                                         "ON（保留中）" if rep.get("off") else "OFF"))
        L.append("")
        L += caps_lines(rep)
        for a in rep.get("attention") or []:
            L.append("- 止まっている依頼 %s: %s（%s）→ %s" % (la.q(a.get("id")), a.get("kind"), a.get("missing") or a.get("detail") or "", a.get("next")))
        shown = [j for j in rep["jobs"] if j.get("state") != "superseded"]
        if not shown:
            L.append("- まだ依頼なし（結果ファイル: hosts/%s/status.json）" % h)
        for j in shown[:10]:
            state = j.get("state")
            tag = ("OK" if j.get("ok") else "NG") if state == "done" else ("実行中" if state == "running" else ("保留（停止スイッチ）" if j.get("note") == "paused" else "待ち"))
            L.append("- %s %s @%s %s: %s — %s" % (la.q(j.get("id")), j.get("action"), (j.get("sha") or "")[:7], tag, j.get("at") or j.get("started") or "",
                                                 str(j.get("result") or j.get("last_error") or "").strip()[:1200].replace("\n", " / ")))
            if j.get("result_file"):
                L[-1] += " — 全文: " + j["result_file"] + (("（%s）" % j["result_file_note"]) if j.get("result_file_note") else "")
            elif j.get("result_file_note"):
                L[-1] += " — 全文なし: " + j["result_file_note"]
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
         "- ref（別名 branch、省略可）: 実行するコードのブランチ。省略時は LIVE。例 \"AKINA\" で origin/AKINA の先頭を取り出す。commit sha も可。rerun には使えない。",
         "- needs（省略可、M6 / GALLERIA のみ）: [\"voicevox\", \"private_voice\"] のように書くと、それが揃うまで依頼を保留し、揃ったら自動で走らせる。",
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
          "## 各機でできること（毎回自動で更新）", "",
          "hosts/m6/status.json と hosts/galleria/status.json の capabilities に、VOICEVOX の応答と版、非公開の声があるかどうか（中身・ファイル名・数は載せない）、取れるブランチ（LIVE / AKINA / Astra）と sha、使える action、作業場所の空き容量を書く。MACHINE_STATUS.md の「他ホストの実行結果」にも一行で書く。",
          "機能不足で止まっている依頼は、同じ status.json の attention に理由と次の動きを書く。",
          "依頼のスクリプトには環境変数 VOICEVOX_URL（既定 http://127.0.0.1:50021）、NUKUMI_PRIVATE_VOICE_DIR（既定 M6 ~/nukumi-private、GALLERIA /dev/shm/nukumi-private）、LIVE_RELEASE_DIR（取り出した版の場所）、LIVE_WORK_DIR、AKINA_WORKTREE、AKINA_R8_HOST（AKINA voiced 2 が要求する bd06fe1 の akina.cjs）、AKINA_VOICED1_HOST（108a3a6 の akina.cjs）を渡す。argv に \"$AKINA_R8_HOST\" のように書くと、その値に置き換えて渡す。置き場所が違うときは、その機の ~/nukumi_autofix/live_runner_caps.json に VOICEVOX_URL / NUKUMI_PRIVATE_VOICE_DIR / AKINA_WORKTREE を書く。", "",
          "## 研究版 AKINA と非公開パックの頼み方", "", "~~~json", json.dumps({"requests": [
              {"id": "akina-wisp-m6-01", "host": "m6", "ref": "AKINA", "action": "run_live_script",
               "args": {"script": "concepts/akina/voiced/run.mjs", "argv": ["$AKINA_R8_HOST", "concepts/akina/voiced/wisp.akina", "out_wisp"], "timeout_min": 10}},
              {"id": "nukumi-m6-0-500", "host": "m6", "action": "run_private_script", "needs": ["voicevox", "private_voice"],
               "args": {"script": "pilot/local.py", "argv": ["0", "500"], "timeout_min": 120, "stdout": "results/nukumi-1000/m6.jsonl"}},
              {"id": "nukumi-pc-500-1000", "host": "galleria", "action": "run_private_script", "needs": ["voicevox", "private_voice"],
               "args": {"script": "pilot/local.py", "argv": ["500", "1000"], "timeout_min": 120, "stdout": "results/nukumi-1000/pc.jsonl"}},
          ]}, ensure_ascii=False, indent=2), "~~~", "",
          "- ref に \"AKINA\" を付けると、その機で origin/AKINA の先頭を取り出して実行する。concepts/ 以下のパスで指定したスクリプトは、その版の取り出し場所で動く。",
          "- run_private_script は非公開パックの中のスクリプトを、パックの場所で動かす。python はパックの .venv があればそれ、無ければ 3.10 以上の python3。同じスクリプトが既にその機で動いていれば二重に始めない。",
          "- args.stdout を付けた run_private_script は、標準出力を全部 M1 が回収し、数値と試験 ID だけの JSON / JSON Lines であることを確かめてから LIVE_MACHINE の その場所に置く。文字列（error の種類名を除く）が混ざっていれば載せない。既に同じ場所に違う中身があれば上書きしない。",
          "- 終わった依頼（run_live_script など）は、標準出力の全文を results/jobs/<host>/<依頼 id>.txt（全行が JSON なら .jsonl）に置く。要約の result は今までどおり末尾だけ。置き場所は hosts/<host>/status.json の result_file と MACHINE_STATUS.md の各行に書く。5 MB を超えたら先頭 5 MB だけ載せて末尾に注記する。標準エラーがあれば同じファイルの末尾に付ける。",
          "- run_private_script の全文は、数値と試験 ID だけの JSON / JSON Lines のときだけ results/jobs/ に置く。音声・声のデータ・読み規則・参照話者名・文は載せない。",
          "- 標準出力と標準エラーは結果の要約に載る。非公開の中身を標準エラーに出すスクリプトには stdout 保存を使わないこと。", "",
          "## 止めるとき", "",
          "- M1: ~/nukumi_autofix/live_autodeploy.off",
          "- M6 / GALLERIA: その機の ~/nukumi_autofix/live_runner.off（置いている間、その機あての依頼は保留。外せば次の回で走る）", "",
          "仕組み: M6 / GALLERIA には常駐ジョブを置かず、M1 が ssh で部品を配って起動し、結果を回収して push する（書き手は M1 だけ）。", ""]
    return "\n".join(L)


def publish_outputs(st):
    """回収した標準出力の全文を LIVE_MACHINE の results/jobs/<host>/<id> に置く（同じ id の新しい実行は上書き）。"""
    for j in st.get("jobs", {}).values():
        pend = j.get("output_publish")
        if not pend or pend.get("done"):
            continue
        dest = la.STATUS_WT / pend["path"]
        dest.parent.mkdir(parents=True, exist_ok=True)
        # 拡張子が変わった（txt <-> jsonl）ときは古い方を消す
        other = dest.with_suffix(".txt" if dest.suffix == ".jsonl" else ".jsonl")
        if other.exists():
            other.unlink()
        dest.write_text(pend["text"], encoding="utf-8")
        pend["done"] = True
        pend.pop("text", None)


def publish_stdouts(st):
    """回収した標準出力を LIVE_MACHINE の results/ に置く。既に同じ場所に違う中身があれば上書きしない。"""
    for j in st.get("jobs", {}).values():
        pend = j.get("stdout_publish")
        if not pend or pend.get("done"):
            continue
        dest = la.STATUS_WT / pend["path"]
        text = pend["text"]
        if not text.endswith("\n"):
            text += "\n"
        if dest.exists() and dest.read_text(encoding="utf-8") != text:
            j["published_stdout"] = "not published: %s already exists with different content" % pend["path"]
            pend["done"] = True
            continue
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_text(text, encoding="utf-8")
        j["published_stdout"] = "published " + pend["path"] + " (" + pend.get("check", "") + ")"
        pend["done"] = True
        pend.pop("text", None)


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
        publish_stdouts(st)
        publish_outputs(st)
        la.git("add", "hosts", DOC, "MACHINE_STATUS.md", cwd=la.STATUS_WT)
        if (la.STATUS_WT / "results").exists():
            la.git("add", "results", cwd=la.STATUS_WT)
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

