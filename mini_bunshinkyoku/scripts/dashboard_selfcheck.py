#!/usr/bin/env python3
"""dashboard_selfcheck.py (2026-12-17, ローカル自律担当): LAN ダッシュボード（GALLERIA cassette-mcp :8099 /dashboard）が
ブラウザで描画できるかを M1 から 5 分おきに自動で確かめ、壊れていたら最後に正常だった版へ自動で戻す。

launchd jp.nukumi.dashboard_selfcheck が 300 秒おきに呼ぶ（~/nukumi_autofix/ぬくみLLM_dashboard_selfcheck 経由）。
  1) GET /dashboard と GET /api/lan を取る。
  2) ページの <script> を node（nice -n 19）で、document/fetch を差し替えて実行する（/tmp/dash_test.js と同じ方式）。
  3) 合格 = node が正常終了 かつ issues-list に「Fetch error」が無い かつ grid にカードが描画されている。
     合格なら、その html を ~/nukumi_autofix/dashboard_lastgood.html に保存。
  4) 不合格なら ~/nukumi_autofix/dashboard_selfcheck.jsonl に JS エラーを記録し、
     GALLERIA の壊れた ~/cassette-mcp/dashboard.html を dashboard.html.broken.<日時> に退避してから
     lastgood を scp で戻し、もう一度確かめる（結果も同じ jsonl に書く）。
     /api/lan 自体が取れない・壊れているときは html のせいではないので戻さない（記録だけ）。
     戻した直後にまた壊れていたら（＝lastgood でも描けない）繰り返し戻さない。

止め方: ~/nukumi_autofix/dashboard_selfcheck.off を置く（全部止める）。
使い方: dashboard_selfcheck.py            … 1回（launchd）
        dashboard_selfcheck.py --dry-run  … 確かめて表示するだけ（保存も復元もしない）
        dashboard_selfcheck.py --html F --lan F  … URL の代わりにファイルで試す（保存も復元もしない）
"""
import fcntl, json, os, re, subprocess, sys, tempfile, time, urllib.request

HOME = os.path.expanduser("~")
D = HOME + "/nukumi_autofix"
BASE = os.environ.get("DASH_BASE_URL", "http://192.168.50.228:8099")
REMOTE = "galleria"
REMOTE_HTML = "cassette-mcp/dashboard.html"
LASTGOOD = D + "/dashboard_lastgood.html"
LOG = D + "/dashboard_selfcheck.jsonl"
STATE = D + "/dashboard_selfcheck_state.json"
OFF = D + "/dashboard_selfcheck.off"
LOCK = D + "/dashboard_selfcheck.lock"
NODE = "/usr/local/bin/node"

HARNESS_HEAD = r"""
const fs = require('fs');
const els = {};
function mkEl(id) { return { id, innerHTML: '', textContent: '', className: '', style: {}, children: [],
  appendChild(c) { this.children.push(c); }, setAttribute() {}, addEventListener() {}, classList: { add() {}, remove() {}, toggle() {} } }; }
global.document = { getElementById: id => els[id] || (els[id] = mkEl(id)), querySelector: () => mkEl('q'),
  querySelectorAll: () => [], createElement: () => mkEl('n'), addEventListener() {}, body: mkEl('body') };
global.window = global; global.location = { href: '', reload() {} };
const _st = setTimeout;
global.setInterval = () => 0; global.setTimeout = (f, ms) => { const t = _st(() => { try { f(); } catch (e) { errs.push(String(e && e.stack || e)); } }, Math.min(ms || 0, 1000)); return t; };
const LAN = fs.readFileSync(process.argv[3], 'utf8');
global.fetch = async () => ({ ok: true, status: 200, json: async () => JSON.parse(LAN), text: async () => LAN });
const errs = [];
process.on('uncaughtException', e => { errs.push('uncaught: ' + String(e && e.stack || e)); finish(1); });
process.on('unhandledRejection', e => { errs.push('unhandled: ' + String(e && e.stack || e)); });
function finish(code) {
  const issues = String((els['issues-list'] || {}).innerHTML || '');
  const grid = String((els['grid'] || {}).innerHTML || '');
  console.log('__RESULT__' + JSON.stringify({ issues, grid_len: grid.length, cards: (grid.match(/class="card/g) || []).length, errs }));
  process.exit(code || 0);
}
"""
HARNESS_TAIL = r"""
setTimeout(() => finish(0), 1500);
"""


def jst(t=None):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t or time.time())) + " JST"


def log(rec):
    rec = dict(rec)
    rec["at"] = jst()
    with open(LOG, "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def http_get(path):
    req = urllib.request.Request(BASE + path, headers={"Cache-Control": "no-store"})
    with urllib.request.urlopen(req, timeout=15) as r:
        return r.read().decode("utf-8")


def extract_scripts(html):
    return "\n;\n".join(re.findall(r"<script(?![^>]*\bsrc=)[^>]*>(.*?)<\/script>", html, flags=re.S | re.I))


def render(html, lan_text):
    """Run the page JS in node with stubs. Returns dict(ok, error, issues, grid_len, cards)."""
    js = extract_scripts(html)
    if not js.strip():
        return {"ok": False, "error": "no <script> in dashboard html", "issues": "", "grid_len": 0, "cards": 0}
    with tempfile.TemporaryDirectory(prefix="dashchk_") as td:
        jp, lp = os.path.join(td, "page.js"), os.path.join(td, "lan.json")
        with open(jp, "w") as f:
            f.write(HARNESS_HEAD + "\ntry {\n" + js + "\n} catch (e) { errs.push('load: ' + String(e && e.stack || e)); finish(1); }\n" + HARNESS_TAIL)
        with open(lp, "w") as f:
            f.write(lan_text)
        try:
            p = subprocess.run(["/usr/bin/nice", "-n", "19", NODE, jp, jp, lp], capture_output=True, text=True, timeout=60)
        except subprocess.TimeoutExpired:
            return {"ok": False, "error": "node timeout", "issues": "", "grid_len": 0, "cards": 0}
    res = None
    for line in p.stdout.splitlines():
        if line.startswith("__RESULT__"):
            res = json.loads(line[len("__RESULT__"):])
    stderr = (p.stderr or "").strip()
    if res is None:
        return {"ok": False, "error": ("node exit %s: " % p.returncode) + stderr[-1500:], "issues": "", "grid_len": 0, "cards": 0}
    issues = res["issues"]
    errs = list(res.get("errs") or [])
    if p.returncode != 0 and stderr:
        errs.append(stderr[-1500:])
    ok = p.returncode == 0 and "Fetch error" not in issues and res["cards"] > 0 and not errs
    err = ""
    if not ok:
        m = re.search(r"Fetch error:\s*([^<]*)", issues)
        err = "; ".join(errs) or (("Fetch error: " + m.group(1).strip()) if m else "") or \
              ("grid not rendered (len %d)" % res["grid_len"])
    return {"ok": ok, "error": err[:2000], "issues": re.sub(r"<[^>]+>", " ", issues)[:500],
            "grid_len": res["grid_len"], "cards": res["cards"]}


def sh(cmd, timeout=60, inp=None):
    return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, input=inp)


def remote_sha():
    r = sh(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", REMOTE, "sha1sum ~/" + REMOTE_HTML])
    return r.stdout.split()[0] if r.returncode == 0 and r.stdout.strip() else None


def file_sha(path):
    import hashlib
    return hashlib.sha1(open(path, "rb").read()).hexdigest()


def restore_lastgood():
    ts = time.strftime("%Y%m%d_%H%M%S")
    bak = REMOTE_HTML + ".broken." + ts
    r = sh(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", REMOTE, "cp -p ~/%s ~/%s" % (REMOTE_HTML, bak)])
    if r.returncode != 0:
        return False, "backup failed: " + (r.stderr or r.stdout).strip()[:300], bak
    r = sh(["scp", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-p", LASTGOOD, "%s:%s" % (REMOTE, REMOTE_HTML)])
    if r.returncode != 0:
        return False, "scp failed: " + (r.stderr or r.stdout).strip()[:300], bak
    return True, "restored", bak


def load_state():
    try:
        return json.load(open(STATE))
    except Exception:
        return {}


def save_state(s):
    tmp = STATE + ".tmp"
    json.dump(s, open(tmp, "w"), ensure_ascii=False)
    os.replace(tmp, STATE)


def check_live():
    try:
        html = http_get("/dashboard")
    except Exception as e:
        return None, None, {"ok": False, "error": "GET /dashboard failed: %s: %s" % (type(e).__name__, e), "lan_problem": True}
    try:
        lan = http_get("/api/lan")
        json.loads(lan)
    except Exception as e:
        return html, None, {"ok": False, "error": "GET /api/lan failed: %s: %s" % (type(e).__name__, e), "lan_problem": True}
    return html, lan, render(html, lan)


def main():
    args = sys.argv[1:]
    dry = "--dry-run" in args
    if os.path.exists(OFF) and not dry:
        return 0
    if "--html" in args:
        html = open(args[args.index("--html") + 1]).read()
        lan = open(args[args.index("--lan") + 1]).read() if "--lan" in args else http_get("/api/lan")
        r = render(html, lan)
        print(json.dumps(r, ensure_ascii=False))
        return 0 if r["ok"] else 1
    os.makedirs(D, exist_ok=True)
    lk = open(LOCK, "w")
    try:
        fcntl.flock(lk, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        return 0
    st = load_state()
    html, lan, r = check_live()
    if dry:
        print(json.dumps(r, ensure_ascii=False))
        return 0 if r["ok"] else 1
    if r["ok"]:
        tmp = LASTGOOD + ".tmp"
        with open(tmp, "w") as f:
            f.write(html)
        os.replace(tmp, LASTGOOD)
        if st.get("last") != "pass":
            log({"result": "pass", "grid_len": r["grid_len"], "cards": r["cards"], "note": "recovered" if st.get("last") else "first pass"})
        st.update(last="pass", last_pass=jst(), fails_in_row=0)
        save_state(st)
        return 0
    st["fails_in_row"] = int(st.get("fails_in_row") or 0) + 1
    rec = {"result": "fail", "error": r["error"], "issues": r.get("issues", ""), "grid_len": r.get("grid_len"),
           "lan_problem": bool(r.get("lan_problem"))}
    if html is not None:
        broken = D + "/dashboard_broken_" + time.strftime("%Y%m%d_%H%M%S") + ".html"
        with open(broken, "w") as f:
            f.write(html)
        rec["broken_copy"] = broken
    if r.get("lan_problem") or html is None:
        rec["action"] = "none (not an html render fault)"
    elif not os.path.exists(LASTGOOD):
        rec["action"] = "none (no last-good copy yet)"
    elif st.get("restored_sha") and remote_sha() == st.get("restored_sha"):
        rec["action"] = "none (already restored last-good, still failing; needs a fix)"
    else:
        ok, msg, bak = restore_lastgood()
        rec["action"] = msg
        rec["remote_backup"] = "~/" + bak
        if ok:
            time.sleep(1)
            _, _, r2 = check_live()
            rec["recheck"] = "pass" if r2["ok"] else "fail"
            rec["recheck_error"] = r2.get("error", "")
            st["restored_sha"] = file_sha(LASTGOOD)
            if r2["ok"]:
                st["fails_in_row"] = 0
    log(rec)
    st["last"] = "fail"
    save_state(st)
    return 1


if __name__ == "__main__":
    sys.exit(main())
