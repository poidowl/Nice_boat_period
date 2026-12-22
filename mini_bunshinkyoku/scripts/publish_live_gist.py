#!/usr/bin/env python3
"""publish_live_gist.py: M1 Mac ローカルの本番ログ要約を非公開 GitHub Gist へ定期反映する。

- ストリームキー・トークン・秘密鍵類は厳格にマスクし、生ログ全文ではなく診断要約だけを送る。
- 初回は非公開（Secret）Gist を作成し、ID を <work>/live_gist_id.txt に保存。2回目以降は同じ Gist を上書き更新。
- --min-interval-sec で更新間隔を制限（既定 180 秒）。
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DEFAULT_WORK = Path.home() / "nukumi_mac_sozai" / "mini_live_work"
DEFAULT_LOGS = Path.home() / "nukumi_mac_sozai" / "nice_boat_run" / "logs"
GH_BIN = Path.home() / ".local" / "bin" / "gh"

_SECRET_PATTERNS = [
    re.compile(r"rtmps?://[^\s'\"\]\|]+", re.I),
    re.compile(r"__NBK_[A-Za-z0-9_-]+"),
    re.compile(r"\b(?:gh[opusr]_[A-Za-z0-9_]{10,}|github_pat_[A-Za-z0-9_]{10,})\b"),
    re.compile(r"\b(?:sk-[A-Za-z0-9_-]{12,}|AIza[A-Za-z0-9_-]{16,})\b"),
    re.compile(r"(?i)(authorization\s*:\s*bearer\s+)\S+"),
    re.compile(r"(?i)((?:stream_?key|api_?key|access_?token|refresh_?token|password|secret)\s*[=:]\s*)[^\s,;\"']+"),
    re.compile(r"https?://[^\s:@]+:[^\s:@]+@[^\s]+"),
]


def sanitize_text(text: str) -> str:
    s = text or ""
    for pat in _SECRET_PATTERNS:
        if pat.groups >= 1:
            s = pat.sub(r"\1[REDACTED]", s)
        else:
            s = pat.sub("[REDACTED]", s)
    return s


def _tail_lines(path: Path, n: int) -> list[str]:
    if not path.is_file():
        return []
    try:
        data = path.read_bytes()
        if len(data) > 256 * 1024:
            data = data[-256 * 1024:]
        lines = data.decode("utf-8", "replace").splitlines()
        return [sanitize_text(x)[:300] for x in lines[-n:]]
    except OSError:
        return []


def _read_json(path: Path):
    if not path.is_file():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8", errors="replace"))
    except (OSError, ValueError):
        return None


def _classify_process_cmd(cmd: str) -> str | None:
    s = (cmd or "").strip()
    if not s or "publish_live_gist.py" in s:
        return None
    for script_name in ("manzai_loop.py", "browser_src_helper.py", "yt_now_bridge.py", "kantoku_mini.py"):
        if script_name in s:
            return script_name
    exe = s.split(None, 1)[0]
    if Path(exe).name == "mini_bunshinkyoku":
        return "mini_bunshinkyoku"
    return None


def _process_summary() -> list[dict]:
    """主要プロセスの PID と稼働時間のみ（コマンドライン引数は出さない）。"""
    out: list[dict] = []
    try:
        res = subprocess.run(["ps", "-axo", "pid=,etime=,command="], capture_output=True, text=True, timeout=5)
        for line in res.stdout.splitlines():
            parts = line.strip().split(None, 2)
            if len(parts) < 3:
                continue
            pid, etime, cmd = parts
            name = _classify_process_cmd(cmd)
            if name:
                out.append({"name": name, "pid": int(pid), "etime": etime})
    except Exception:
        pass
    return out


def _coop_summary(work: Path) -> dict:
    st = _read_json(work / "coop_build" / "state.json")
    if not isinstance(st, dict):
        return {}
    p = st.get("piece") or {}
    code = p.get("code") or ""
    turns = []
    for t in (p.get("turns") or [])[-8:]:
        turns.append({
            "t": t.get("t"),
            "who": t.get("who"),
            "fumble": t.get("fumble"),
            "reason": sanitize_text(str(t.get("reason") or ""))[:80],
            "add": [sanitize_text(str(x))[:100] for x in (t.get("add") or [])[:1]],
        })
    return {
        "coop_on": not (work / "coop.off").exists(),
        "coop_only": (work / "coop.only").exists(),
        "n": st.get("n"),
        "phase": st.get("phase"),
        "theme": sanitize_text(str(p.get("theme") or "")),
        "subject": sanitize_text(str(p.get("subject") or "")),
        "layers_mode": sanitize_text(str(p.get("layers_mode") or "")),
        "title_ja": sanitize_text(str(p.get("title_ja") or "")),
        "turn": p.get("turn"),
        "step": p.get("step"),
        "line_target": p.get("lines"),
        "code_lines": sum(1 for ln in code.splitlines() if ln.strip()),
        "browser_broken": p.get("browser_broken"),
        "last_ok_sig": p.get("last_ok_sig"),
        "last_ok_at": p.get("last_ok_at"),
        "last_grew_at": p.get("last_grew_at"),
        "recent_turns": turns,
        "finished_tail": (st.get("finished") or [])[-6:],
    }


def _manzai_events(work: Path) -> dict:
    lines = _tail_lines(work / "manzai_loop.log.jsonl", 400)
    keep_evs = {"lc_coop", "llm_error", "measure", "brain_down", "brain_up", "reject", "selfportrait"}
    recent = []
    err_count = 0
    for raw in lines:
        try:
            d = json.loads(raw)
        except ValueError:
            continue
        ev = d.get("ev")
        if ev == "llm_error":
            err_count += 1
        if ev in keep_evs:
            slim = {}
            for k in ("ts_ms", "ev", "round", "who", "machine", "err", "phase", "result", "theme", "turn", "turns", "close_why", "code_lines", "line_target", "ok"):
                if k in d:
                    v = d[k]
                    slim[k] = sanitize_text(v)[:120] if isinstance(v, str) else v
            recent.append(slim)
    return {"llm_errors_in_last_400": err_count, "recent_events": recent[-35:]}


def build_snapshot(work: Path, logs_dir: Path, repo_dir: Path | None = None) -> dict:
    head_sha = ""
    if repo_dir and (repo_dir / ".git").exists():
        try:
            head_sha = subprocess.check_output(["git", "-C", str(repo_dir), "rev-parse", "--short", "HEAD"], text=True, timeout=3).strip()
        except Exception:
            pass
    jst = datetime.timezone(datetime.timedelta(hours=9))
    now_str = datetime.datetime.now(jst).isoformat(timespec="seconds")
    metrics_raw = _tail_lines(work / "browser_src" / "metrics.jsonl", 5)
    metrics = []
    for m in metrics_raw:
        try:
            metrics.append(json.loads(m))
        except ValueError:
            pass
    mod_status = _read_json(work / "browser_src" / "module_status.json")
    if isinstance(mod_status, dict) and "error" in mod_status:
        mod_status["error"] = sanitize_text(str(mod_status["error"]))[:200]
    mem = _read_json(work / "coop_build" / "memory.json")
    mem_summary = {}
    if isinstance(mem, dict):
        mem_summary = {
            "ideas_tail": (mem.get("ideas") or [])[-5:],
            "failures_tail": (mem.get("failures") or [])[-5:],
        }
    deployed_sha = ""
    if repo_dir:
        dep_file = repo_dir / "mini_bunshinkyoku" / "target" / "release" / ".deployed_sha"
        if dep_file.is_file():
            try:
                deployed_sha = dep_file.read_text(encoding="utf-8", errors="replace").strip()[:12]
            except OSError:
                pass
    sync_status = _read_json(work / "auto_sync_status.json")
    return {
        "updated_at_jst": now_str,
        "git_head": head_sha,
        "deployed_sha": deployed_sha,
        "auto_sync_status": sync_status if isinstance(sync_status, dict) else None,
        "processes": _process_summary(),
        "coop": _coop_summary(work),
        "coop_memory": mem_summary,
        "browser_module_status": mod_status,
        "browser_metrics_tail": metrics,
        "manzai": _manzai_events(work),
        "mini_err_tail": _tail_lines(logs_dir / "mini_bunshinkyoku.err.log", 25),
        "auto_sync_tail": _tail_lines(logs_dir / "nice_boat_auto_launchd.log", 15),
    }


def _gh_cmd() -> str:
    return str(GH_BIN) if GH_BIN.is_file() else "gh"


def publish_gist(work: Path, payload_text: str) -> str:
    id_file = work / "live_gist_id.txt"
    gh = _gh_cmd()
    gist_id = id_file.read_text(encoding="utf-8").strip() if id_file.is_file() else ""
    with tempfile.TemporaryDirectory() as td:
        fp = Path(td) / "live_snapshot.json"
        fp.write_text(payload_text, encoding="utf-8")
        if gist_id:
            res = subprocess.run([gh, "gist", "edit", gist_id, str(fp)], capture_output=True, text=True, timeout=30)
            if res.returncode == 0:
                return f"https://gist.github.com/{gist_id}"
            raise RuntimeError(f"gh gist edit failed: {res.stderr.strip()[:200]}")
        res = subprocess.run(
            [gh, "gist", "create", "--desc", "Nice_boat minimal live diagnostics snapshot (sanitized)", str(fp)],
            capture_output=True, text=True, timeout=30,
        )
        if res.returncode != 0:
            raise RuntimeError(f"gh gist create failed: {res.stderr.strip()[:200]}")
        url = res.stdout.strip().splitlines()[-1].strip()
        new_id = url.rstrip("/").split("/")[-1]
        if new_id:
            id_file.write_text(new_id + "\n", encoding="utf-8")
        return url


def _self_test() -> int:
    s = sanitize_text("rtmps://a.rtmp.youtube.com:443/live2/secret123 __NBK_abc123 gho_1234567890abcdef stream_key=MYSECRET")
    assert "secret123" not in s and "__NBK_" not in s and "gho_" not in s and "MYSECRET" not in s, s
    assert _classify_process_cmd("/usr/local/bin/python3 /Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku/scripts/manzai_loop.py") == "manzai_loop.py"
    assert _classify_process_cmd("/usr/local/bin/python3 /Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku/scripts/browser_src_helper.py") == "browser_src_helper.py"
    assert _classify_process_cmd("/Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku/target/release/mini_bunshinkyoku --work /tmp/w") == "mini_bunshinkyoku"
    assert _classify_process_cmd("bash -c cd /Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku && sleep 5") is None
    with tempfile.TemporaryDirectory() as td:
        snap = build_snapshot(Path(td), Path(td))
        assert "updated_at_jst" in snap and "coop" in snap and "deployed_sha" in snap
    print("publish_live_gist self-test OK")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", type=Path, default=DEFAULT_WORK)
    ap.add_argument("--logs", type=Path, default=DEFAULT_LOGS)
    ap.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    ap.add_argument("--min-interval-sec", type=int, default=180)
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return _self_test()

    ap_tmp = Path(os.environ.get("NICE_BOAT_TMP_SNAPSHOT", "/tmp/nice_boat_live_snapshot.json"))
    snap = build_snapshot(args.work, args.logs, args.repo)
    text = json.dumps(snap, ensure_ascii=False, indent=2) + "\n"
    if not args.dry_run:
        try:
            tmp_fp = ap_tmp.with_name(f".{ap_tmp.name}.{os.getpid()}.tmp")
            tmp_fp.write_text(text, encoding="utf-8")
            os.chmod(tmp_fp, 0o644)
            os.replace(tmp_fp, ap_tmp)
        except OSError:
            pass
    if args.dry_run:
        print(text[:2000])
        return 0

    ts_file = args.work / "live_gist_last.ts"
    if not args.force and args.min_interval_sec > 0 and ts_file.is_file():
        age = time.time() - ts_file.stat().st_mtime
        if age < args.min_interval_sec:
            return 0

    url = publish_gist(args.work, text)
    ts_file.write_text(str(int(time.time())) + "\n", encoding="utf-8")
    print(f"[live_gist] updated {url}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
