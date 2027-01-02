#!/usr/bin/env python3
"""T-44 の既存 launchd ジョブ用。5分ごとに判定し、ローカルの変更は15分後に自己点検する。

A: 描画の譲り、B: 自律台詞の代打、C: 振り返りの譲り。送出間隔は共通の
air_stats で記録する。音楽を含み得る間隔をこれらの機能の失敗とはみなさない。
--selfcheck-backtest は記録を読むだけ。guard_selfcheck.off は自動復帰だけ止める。
"""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import air_stats as A

D = Path.home() / "nukumi_autofix"
STATE = D / "t44_guard_state.json"
LOG = D / "t44_guard.jsonl"
LEDGER = D / "guard_rollbacks.jsonl"
SC_OFF = D / "guard_selfcheck.off"
DEPLOY_TS = float(os.environ.get("T44_DEPLOY_TS") or 0)
SC_AFTER = 900
HOLD_S = 3600
SWITCHES = {"A": "selfportrait_v1yield.off", "B": "autonomy_reject_fallback.off"}
C_SWITCH = "~/cassette-mcp/reflect_cut.off"


def window_metrics(a, b):
    """開始判定・自己点検とも [a,b) の同じ母集団を使う。欠測はゼロ改善と扱わない。"""
    d = A.load(a, b, kinds=("ack", "loop", "air", "mimi"), work=A.W)
    cov = A.coverage(work=A.W)
    w = A.window(d, a, b, cov)
    ev = [j for j in d["loop"] if a * 1000 <= (j.get("ts_ms") or 0) < b * 1000]
    tt = [j["ttft_ms"] for j in ev if j.get("ev") == "line" and j.get("who") == "maru3"
          and not j.get("standin") and j.get("machine") == "Mac"
          and isinstance(j.get("ttft_ms"), (int, float)) and j["ttft_ms"] > 0]
    fb = [j for j in ev if j.get("ev") == "autonomy_reject_fallback" and isinstance(j.get("ok"), bool)]
    # 古い窓がローテーションで欠けた場合や、直近の判定周期に記録が途絶えた場合は観測のみ。
    covered = (w["evidence"] == "observed" and w["lines"] >= 2 and all(cov.get(k) is not None and cov[k] <= a for k in ("ack", "loop"))
               and any(j["ts_ms"] >= (b - 300) * 1000 for j in ev)
               and any(j.get("status") == "aired" and (b - 300) * 1000 <= (j.get("aired_ts_ms") or 0) < b * 1000
                       for j in d["ack"]))
    hrs = max(1e-6, (b - a) / 3600)

    def rate(n):
        return round(n / hrs, 2)

    return {
        "covered": covered, "hours": round(hrs, 2), "lines": w["lines"], "scenes": w["lines"],
        "ge5_h": rate(w["sil_ge5"]), "ge8_h": rate(w["sil_ge8"]), "max_sil_s": w["max_sil_s"],
        "m3_ttft_p50": A.pct(tt, .5), "m3_ttft_p90": A.pct(tt, .9),
        "m3_slow4_h": rate(sum(t >= 4000 for t in tt)),
        "standin_h": rate(sum(1 for j in ev if j.get("ev") == "line" and j.get("standin"))),
        "robo_failed_h": rate(sum(j.get("ev") == "line_failed" and j.get("who") == "robo" for j in ev)),
        "draw_ev_h": rate(sum(j.get("ev") in ("lc_coop", "selfportrait") for j in ev)),
        "fb_n": len(fb), "fb_ok": sum(j["ok"] for j in fb),
    }


def jst(t):
    return time.strftime("%Y-%m-%d %H:%M:%S JST", time.localtime(t))


def append(path, rec):
    with open(path, "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def held(st, switch, now):
    return now < (st.get("hold") or {}).get(switch, 0)


def record_rb(st, guard, switch, host, judged, why, cur, ref, now):
    rec = {"id": "%s-%d" % (guard, int(now)), "guard": guard, "switch": switch, "host": host,
           "at": jst(now), "at_ts": now, "why": why, "judged": judged,
           "evidence": {"current_1h": cur, "reference": ref}}
    st.setdefault("rollbacks", []).append(rec)
    del st["rollbacks"][:-50]
    append(LEDGER, dict(rec, event="rollback"))


def improved(pre, post, direction):
    if pre is None or post is None:
        return None
    if direction == "down":
        return pre > 0 and post < pre * 0.8
    return post > pre * 1.25


def judge_rb(rb):
    t = rb["at_ts"]
    pre, post = window_metrics(t - SC_AFTER, t), window_metrics(t + 60, t + SC_AFTER)
    if not pre["covered"] or not post["covered"]:
        return "no_data", {}, {}
    vals = {k: [pre.get(k), post.get(k)] for k in rb["judged"]}
    res = {k: improved(*vals[k], direction) for k, direction in rb["judged"].items()}
    if any(v is True for v in res.values()):
        return "confirmed", vals, res
    if all(v is None for v in res.values()):
        return "no_data", vals, res
    return "false_rollback", vals, res


def selfcheck(st, now, actions):
    for rb in st.get("rollbacks", []):
        if rb.get("checked") or now < rb["at_ts"] + SC_AFTER + 30:
            continue
        # 手動の .off や、所有を確認できない旧履歴では復帰処理をしない。
        name = SWITCHES.get(rb["guard"])
        if not rb.get("judged") or not name or rb.get("host"):
            rb["checked"] = "not_checkable"
            continue
        path = Path(A.W) / name
        verdict, vals, res = judge_rb(rb)
        act = None
        if verdict == "false_rollback":
            marker = "t44_guard %s %s\n" % (rb["at"], rb["why"])
            if SC_OFF.exists():
                act = "kept (guard_selfcheck.off)"
            elif (str(path) == rb["switch"] and not path.is_symlink() and path.is_file()
                  and path.read_bytes() == marker.encode()):
                path.unlink()
                st.setdefault("hold", {})[str(path)] = now + HOLD_S
                act = "re-enabled (hold until %s)" % jst(now + HOLD_S)
                actions.append("RE-ENABLE %s (%s)" % (rb["guard"], act))
            else:
                act = "switch absent or replaced"
        rb["checked"] = verdict
        append(LEDGER, {"event": "selfcheck", "id": rb["id"], "at": jst(now), "result": verdict,
                        "pre_post": vals, "improved": res, "action": act})


def selfcheck_backtest():
    with open(STATE) as f:
        st = json.load(f)
    for rb in st.get("rollbacks", []):
        if rb.get("judged"):
            print(rb["at"], rb["why"], "->", *judge_rb(rb))


def guard_c(st, cur, now, actions):
    # C に固有の信号は振り返りの停止・失敗。A と同じ TTFT を根拠に二重に切らない。
    st["c_current"] = cur
    st["c_ge8_seen"] = cur["ge8_h"]
    if held(st, C_SWITCH, now):
        return
    ssh = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=6", "galleria"]
    cmd = ("if test -e " + C_SWITCH + "; then echo OFF; exit; fi; "
           "python3 -c \"import json,urllib.request; "
           "d=json.load(urllib.request.urlopen('http://localhost:8099/api/autonomy/status',timeout=10)); "
           "print((d.get('last_reflection') or {}).get('at_jst',''))\" || exit 1; "
           "tail -n 40 /tmp/reflect_cut.jsonl")
    r = subprocess.run(ssh + [cmd], capture_output=True, timeout=25, check=True, text=True)
    lines = r.stdout.splitlines()
    if not lines:
        return
    st.pop("c_error", None)
    if lines[0] == "OFF":
        st["c_state"] = "OFF"
        return
    st["c_state"] = "ON"
    last = lines[0].strip()
    st["c_last_reflection"] = last
    recs = []
    for line in lines[1:]:
        try:
            row = json.loads(line)
            if isinstance(row, dict):
                recs.append(row)
        except ValueError:
            continue
    errors = sum(bool(x.get("error")) for x in recs[-20:])
    try:
        stale = now - time.mktime(time.strptime(last[:19], "%Y-%m-%d %H:%M:%S")) > 900
    except ValueError:
        stale = False
    if not stale and errors < 5:
        return
    why = "reflections stale" if stale else "reflect_cut errors"
    # noclobber：読取後に手動停止が入った場合は上書きしない。
    cmd = "set -C; echo 't44_guard %s %s' > %s" % (jst(now), why, C_SWITCH)
    subprocess.run(ssh + [cmd], capture_output=True, timeout=20, check=True)
    st["c_state"] = "OFF"
    actions.append("ROLLBACK C (%s)" % why)
    record_rb(st, "C", C_SWITCH, "galleria", {}, why, cur, {"errors": errors}, now)


def guard_ab(st, cur, now, actions):
    if not cur["covered"]:
        return
    bl = st.get("baseline") or {}
    changes = []
    # 旧 baseline からはループ由来の同一尺度だけを参照する。
    if bl.get("covered", True) and cur["draw_ev_h"] > 0:
        if ((cur["m3_ttft_p90"] or 0) > (bl.get("m3_ttft_p90") or float("inf")) * 1.25
                and cur["m3_slow4_h"] > bl["m3_slow4_h"]):
            changes.append(("A", "maru3 ttft p90 worse", {"m3_ttft_p90": "down"}))
        elif bl.get("draw_ev_h", 0) >= 10 and cur["draw_ev_h"] < 0.4 * bl["draw_ev_h"]:
            changes.append(("A", "drawing starved", {"draw_ev_h": "up"}))
    # B は実際に試みた代打が失敗した場合に限る。間隔の拡大だけで代打を止めない。
    if cur["fb_n"] >= 6 and cur["fb_ok"] < 0.3 * cur["fb_n"]:
        changes.append(("B", "fallback mostly fails", {"robo_failed_h": "down"}))
    for guard, why, judged in changes:
        path = Path(A.W) / SWITCHES[guard]
        if held(st, str(path), now):
            actions.append("HELD %s (%s)" % (guard, why))
            continue
        try:
            with path.open("x") as f:
                f.write("t44_guard %s %s\n" % (jst(now), why))
        except FileExistsError:
            continue
        record_rb(st, guard, str(path), None, judged, why, cur, bl, now)
        actions.append("ROLLBACK %s (%s)" % (guard, why))


def main():
    now = time.time()
    try:
        with open(STATE) as f:
            st = json.load(f)
    except FileNotFoundError:
        st = {}
    dep = float(st.get("deploy_ts") or DEPLOY_TS or 0)
    if not dep or now <= dep + 60:
        return
    if "baseline" not in st:
        st["baseline"] = window_metrics(dep - 3600, dep)
    st["deploy_ts"] = dep
    cur = window_metrics(max(dep + 60, now - 3600), now)
    st["current"], st["at"] = cur, jst(now)
    actions = []
    try:
        selfcheck(st, now, actions)
    except (OSError, ValueError) as e:
        st["selfcheck_error"] = type(e).__name__
    if now - dep >= 1800 and cur["covered"]:
        guard_ab(st, cur, now, actions)
        try:
            guard_c(st, cur, now, actions)
        except (OSError, subprocess.SubprocessError, ValueError) as e:
            st["c_error"] = type(e).__name__
    st.setdefault("history", []).extend({"at": st["at"], "action": a} for a in actions)
    tmp = Path(str(STATE) + ".tmp")
    with open(tmp, "w") as f:
        json.dump(st, f, ensure_ascii=False, indent=1)
    os.replace(tmp, STATE)
    append(LOG, {"at": st["at"], "cur": cur, "actions": actions})


if __name__ == "__main__":
    if sys.argv[1:] == ["--selfcheck-backtest"]:
        selfcheck_backtest()
    elif len(sys.argv) == 1:
        main()
    else:
        raise SystemExit("usage: t44_guard.py [--selfcheck-backtest]")
