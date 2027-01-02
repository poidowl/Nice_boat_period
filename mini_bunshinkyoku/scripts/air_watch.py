#!/usr/bin/env python3
"""One jp.nukumi.air_watch tick. --backtest replays the same decision without writes.
--diagnose FROM TO [min_s] joins existing sender, #306 and house-band records.
All gaps are nominal. A gap alone cannot justify a restart or a rollback.
"""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import air_stats as A

W = Path(A.W)
D = Path.home() / "nukumi_autofix"
LOG = D / "air_watch.jsonl"
STATE = D / "air_watch_state.json"
OFF = D / "air_watch.off"
DIAG_OFF = D / "air_watch_diag.off"

STALL_GAP_S = 5
RECENT_GAP_WIN_S = 20
LOOP_STALL_S = 60
COOLDOWN_S = 600
CLEAR_S = 60
LOST_WIN_S = 300


def jst(t):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t)) + " JST"


def parse_jst(s):
    return time.mktime(time.strptime(s[:19].replace("T", " "), "%Y-%m-%d %H:%M:%S"))


def snapshot(now, d):
    """Use only evidence already present at this tick, including audit and terminal times."""
    # A safety cut cancels both the previous nominal end and any pending diagnosis.
    sc = A.scenes(d, now).current()
    gaps = A.gaps(sc, now - LOST_WIN_S, now)
    loop = [j for j in d["loop"] if now - LOST_WIN_S <= j["ts_ms"] / 1000 < now]
    ack = [j for j in d["ack"] if now - LOST_WIN_S <= A._ts(j) / 1000 < now]
    last = max((j["ts_ms"] / 1000 for j in loop), default=None)
    lost = sum(j.get("ev") == "air_lost" for j in loop)
    end = max((e for _, e, _ in sc if e is not None), default=None)
    known = bool(sc and sc[-1][1] is not None)
    # A mixer filler has a duration but no script ACK. Preserve the last real
    # ACK only across a fully timed run of these clips. The gap still starts
    # after the last clip, and any other unacknowledged scene blocks a restart.
    covers = {j.get("ts_ms") for j in d.get("air", []) if j.get("source") == "sheep_cover"
              and j.get("state") == "LIVE" and j.get("speaker") == "黒羊" and j.get("dur_ms")}
    last_script = next((round(t * 1000) for t, _, _ in reversed(sc) if round(t * 1000) not in covers), None)
    last_ack = known and last_script is not None and any(
        j.get("status") == "aired" and j.get("dur_ms") and j.get("aired_ts_ms") == last_script for j in ack)
    ongoing = round(max(0, now - end), 3) if known else None
    recent = max((g for g in gaps if g[2] >= now - RECENT_GAP_WIN_S), default=None)
    lines = {j["seq"]: j for j in loop if j.get("ev") == "line" and j.get("seq")}
    pub = A.published({"loop": loop}, now)
    stalled = {s for g, _, _, s in gaps if g >= STALL_GAP_S}
    latency = [(s, round(t - pub[s], 3)) for t, _, s in sc[-5:] if s in pub and pub[s] <= t]
    p50 = A.pct([x for s, x in latency if s in stalled], .5)
    # A request still outstanding at nominal end is positive supply evidence.
    # Mere late pickup, an intentional pause, translation or a band cue is not.
    turns = {}
    turn = None
    for j in loop:
        if j.get("ev") == "autonomy_turn":
            turn = j
        elif j.get("ev") == "line" and j.get("who") == "robo":
            if turn and j.get("gen_ms") and turn.get("gen_ms") == j["gen_ms"]:
                turns[j["seq"]] = turn["ts_ms"]
            turn = None
    sample = {"autonomy": 0, "simmer": 0}
    for t, _, seq in sc:
        row = lines.get(seq)
        if t >= now - LOST_WIN_S and row and not row.get("standin") and row.get("day", True):
            sample["autonomy" if row.get("tok_s_src") == "autonomy" else "simmer"] += 1
    misses = []
    for gap, f, t, s in gaps:
        row = lines.get(s)
        if gap < STALL_GAP_S or not row or row.get("standin") or not row.get("day", True):
            continue
        stop = row["ts_ms"]
        if not f * 1000 < stop <= t * 1000:
            continue
        if any(j.get("status") in ("skipped", "dropped") and f * 1000 <= A._ts(j) <= t * 1000 for j in ack):
            continue
        if any(j.get("ev") in ("line_failed", "air_lost") and f * 1000 <= j["ts_ms"] <= t * 1000 for j in loop):
            continue
        is_pc = row.get("tok_s_src") == "autonomy" and row.get("who") == "robo"
        first, last_reply = row.get("request_ms"), row.get("reply_ms")
        if "reply_ms" not in row and is_pc and s in turns:  # old logs only
            first, last_reply = turns[s] - row["gen_ms"], turns[s]
        if not (first and last_reply and first <= f * 1000 < last_reply <= stop):
            continue
        if is_pc:
            misses.append((t, "autonomy"))
        elif (row.get("simmer") or 0) >= 2:
            misses.append((t, "simmer"))
    # Discard terminals in any order. A pending sender is not a dead producer.
    pending = {j.get("seq") for j in ack if j.get("status") == "queued"}
    pending -= {j.get("seq") for j in ack if j.get("status") in ("aired", "skipped", "dropped")}
    level = next((j["level"] for j in reversed(loop) if j.get("ev") == "simmer" and "level" in j), None)
    m = {"evidence": "observed" if known else "unavailable", "open_gap_s": ongoing,
         "recent_gap_s": recent[0] if recent else None, "lat_p50_s": p50,
         "air_lost_5m": lost, "simmer": level, "loop_age_s": round(now - last, 3) if last else None,
         "sender_pending": bool(pending), "last_ack": last_ack, "sample": sample,
         "supply_misses": {k: sum(c == k for _, c in misses) for k in ("autonomy", "simmer")},
         "cause": misses[-1][1] if misses and misses[-1][0] >= now - RECENT_GAP_WIN_S else None}
    if recent and recent[0] >= STALL_GAP_S:
        m["gap"] = recent
    return m


def decide(now, m, st, off):
    """Shared by live and replay. No effects. A failed write must not start a cooldown."""
    reasons = []
    if (m["open_gap_s"] or 0) >= STALL_GAP_S:
        reasons.append("open_gap")
    if (m["recent_gap_s"] or 0) >= STALL_GAP_S:
        reasons.append("pop_gap")
    if (m["lat_p50_s"] or 0) >= 40:
        reasons.append("stalled_publication")
    if m["air_lost_5m"] >= 2:
        reasons.append("air_lost")
    if off or not reasons or m["evidence"] != "observed" or m["loop_age_s"] is None:
        return reasons, None
    if st.get("trial"):
        return reasons, None
    if m["loop_age_s"] >= LOOP_STALL_S:
        # A stale in-process heartbeat must corroborate a stale loop. A missing
        # spool directory, a live beater or a missing log is not evidence of a hang.
        if (m.get("spool_files") == 0 and m["last_ack"] and not m["sender_pending"] and m.get("stale_pid")
                and (m["open_gap_s"] or 0) >= LOOP_STALL_S
                and now - st.get("last_r2", -COOLDOWN_S) >= COOLDOWN_S):
            return reasons, "restart_manzai_loop"
    elif (m["cause"] and m["loop_age_s"] <= RECENT_GAP_WIN_S and not m["air_lost_5m"] and not m.get("cap_busy")
          and now - st.get("last_r1", -COOLDOWN_S) >= COOLDOWN_S):
        if m["cause"] == "autonomy" or (m["simmer"] or 0) >= 2:
            return reasons, "simmer_cap"
    return reasons, None


def remember(now, st, action, m):
    if action == "simmer_cap":
        st["last_r1"] = now
        cause = m["cause"]
        st["trial"] = {"at": now, "before": m["supply_misses"][cause],
                       "before_n": m["sample"][cause], "cause": cause}
    elif action == "restart_manzai_loop":
        st["last_r2"] = now
        st["trial"] = {"at": now, "cause": "stopped"}


def review(now, st, d):
    trial = st.get("trial")
    if not trial:
        return None
    t = trial["at"]
    duration = LOOP_STALL_S if trial["cause"] == "stopped" else LOST_WIN_S
    if now < t + duration:
        return None
    del st["trial"]
    sc = A.scenes(d, t + duration)
    if sc.last_cut is not None and sc.last_cut >= t:
        return dict(trial, result="unconfirmed")
    if trial["cause"] == "stopped":
        # A replacement PID alone does not establish that the loop is airing again.
        issued = {j.get("seq") for j in d["loop"] if j.get("ev") in ("mc", "line")
                  and t < j["ts_ms"] / 1000 < t + duration}
        resumed = any(seq is not None and seq in issued and at > t
                      for at, _, seq in sc)
        return dict(trial, result="resumed" if resumed else "unconfirmed")
    after = snapshot(t + duration, d)
    heard = {seq for start, _, seq in sc if start >= t}
    lines = [j for j in d["loop"] if t <= j["ts_ms"] / 1000 < t + LOST_WIN_S
             and j.get("ev") == "line" and j.get("seq") in heard]
    sample = [j for j in lines if (j.get("tok_s_src") == "autonomy") == (trial["cause"] == "autonomy")]
    # Absence of traffic (or an old producer that did not apply the hint) is not success.
    used = sum(bool(j.get("lead_used")) for j in lines)
    overlap = sum(j.get("overlap_ms", 0) for j in sample)
    applied = (used or overlap) if trial["cause"] == "autonomy" else any(
        j.get("reason") == "cap_file" and t <= j["ts_ms"] / 1000 < t + LOST_WIN_S for j in d["loop"])
    verified = (sample and applied and after["evidence"] == "observed"
                and after["loop_age_s"] is not None and after["loop_age_s"] < LOOP_STALL_S
                and not after["air_lost_5m"] and after["open_gap_s"] < STALL_GAP_S)
    n = after["supply_misses"][trial["cause"]]
    total = after["sample"][trial["cause"]]
    return dict(trial, lead_used=used, overlap_ms=overlap, after=n, after_n=total,
                result=("unconfirmed" if not verified else
                        "fewer" if n * trial["before_n"] < trial["before"] * total else "not_fewer"))


def read(path, missing=None):
    try:
        return json.loads(path.read_text())
    except FileNotFoundError:
        return missing


def replace(path, obj):
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(obj, ensure_ascii=False))
    os.replace(tmp, path)


def live_inputs(now, m):
    spool = W / "manzai_spool"
    m["spool_files"] = sum(f.name.endswith(".json") for f in spool.iterdir()) if spool.is_dir() else None
    m["simmer"] = read(W / "simmer_state.json", {}).get("level", m["simmer"])
    m["cap_busy"] = read(W / "simmer_cap.json", {}).get("until_ts_ms", 0) > now * 1000
    pulse = read(W / "manzai_inject_alive", {})
    if pulse.get("pid") and 0 < pulse.get("ts_ms", 0) <= (now - LOOP_STALL_S) * 1000:
        m["stale_pid"] = pulse["pid"]


def pids(pattern):
    try:
        out = subprocess.run(["pgrep", "-f", pattern], capture_output=True, timeout=5).stdout.decode().split()
        return [int(x) for x in out]
    except Exception:
        return []


def restart_manzai_loop(stale_pid):
    mp = pids("scripts/manzai_loop.py")
    kp = pids("kantoku_mini.py")
    if not mp:
        return "skipped: manzai_loop.py not running (kantoku should start it)"
    if not kp:
        return "skipped: kantoku_mini.py not running; not killing unsupervised manzai_loop"
    if mp != [stale_pid] or len(kp) != 1:
        return "skipped: heartbeat and supervised process do not match"
    mpid = stale_pid
    ppid = subprocess.run(["ps", "-o", "ppid=", "-p", str(mpid)], capture_output=True, timeout=5).stdout.decode().strip()
    if ppid != str(kp[0]):
        return "skipped: manzai_loop %d not supervised by kantoku (ppid %s)" % (mpid, ppid)
    pulse = read(W / "manzai_inject_alive", {})
    if (pulse.get("pid") != mpid or time.time() - pulse.get("ts_ms", 0) / 1000 < LOOP_STALL_S
            or disabled() or any((W / "manzai_spool").iterdir())):
        return "skipped: activity resumed or disabled"
    subprocess.run(["kill", "-TERM", str(mpid)], timeout=5, check=True)
    time.sleep(8)
    new = pids("scripts/manzai_loop.py")
    return "SIGTERM manzai_loop %d (supervised by kantoku %d); now running: %s" % (mpid, kp[0], new or "not yet")


def write(rec):
    with open(LOG, "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def tick(now, d, st, off, live=False):
    m = snapshot(now, d)
    if live:
        live_inputs(now, m)
    check = review(now, st, d)
    reasons, action = decide(now, m, st, off)
    event = None
    if reasons:
        event = "ongoing" if st.get("incident_open") else "detect"
        st.update(incident_open=True, last_detect=now)
    elif (st.get("incident_open") and now - st.get("last_detect", 0) >= CLEAR_S
          and m["evidence"] == "observed" and m["loop_age_s"] is not None):
        event = "clear"
        st["incident_open"] = False
    if m["evidence"] == "unavailable" and st.get("evidence") != "unavailable":
        event = "unavailable"
    st["evidence"] = m["evidence"]
    actions = []
    if action:
        result = "would_apply"
        if live:
            if action == "simmer_cap":
                cap = {"until_ts_ms": int((now + LOST_WIN_S) * 1000),
                       "set_by": "air_watch", "cause": m["cause"], "set_at": jst(now)}
                if m["cause"] == "simmer":
                    cap["max_level"] = 1
                replace(W / "simmer_cap.json", cap)
                result = "limited until " + jst(now + LOST_WIN_S)
            else:
                result = restart_manzai_loop(m["stale_pid"])
        if not result.startswith("skipped"):
            remember(now, st, action, m)
        actions.append({"action": action, "result": result})
    diag = None
    if "gap" in m and (not live or not DIAG_OFF.exists()):
        _, f, t, s = m.pop("gap")
        phases = A.preparation({s}, tail_bytes=256_000) if live else {}
        diag = A.trace_gap(d, f, t, s, phases)
    return {"ts": jst(now), "event": event or ("review" if check else None), "reasons": reasons,
            "metrics": m, "diag": diag, "where": (diag or {}).get("location"),
            "off": off, "actions": actions, "review": check}


def backtest(a, b, step):
    # Historical spool, heartbeat and manual caps cannot be reconstructed from seq.
    if step <= 0:
        raise ValueError("step must be positive")
    from bisect import bisect_left
    data = A.load(a - LOST_WIN_S, b, work=W)
    for rows in data.values():
        rows.sort(key=A._ts)
    stamps = {k: [A._ts(j) / 1000 for j in rows] for k, rows in data.items()}
    st = {}
    t = a
    while t <= b:
        d = {k: rows[bisect_left(stamps[k], t - LOST_WIN_S - 180):bisect_left(stamps[k], t)]
             for k, rows in data.items()}
        rec = tick(t, d, st, disabled())
        if rec["event"]:
            print(json.dumps(rec, ensure_ascii=False))
        t += step


def diagnose_range(a, b, min_s=5.0):
    d = A.load(a, b, work=W)
    rows = [g for g in A.gaps(A.scenes(d, b), a, b) if g[0] >= min_s]
    phases = A.preparation({g[-1] for g in rows})
    for _, f, t, s in rows:
        print(json.dumps(A.trace_gap(d, f, t, s, phases), ensure_ascii=False))


def disabled():
    return OFF.exists() or (W / "manzai.off").exists() or (W / "manzai_lag_fix.off").exists()


def main():
    now = time.time()
    st = read(STATE, {})
    d = A.load(now - LOST_WIN_S, now, pad_s=180, work=W, tail_bytes=512_000)
    off = disabled()
    rec = tick(now, d, st, off, live=True)
    if rec["event"] or rec["actions"] or rec["review"]:
        write(rec)
    replace(STATE, st)


if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "--diagnose":
        diagnose_range(parse_jst(sys.argv[2]), parse_jst(sys.argv[3]), float(sys.argv[4]) if len(sys.argv) > 4 else 5.0)
    elif len(sys.argv) >= 4 and sys.argv[1] == "--backtest":
        step = float(sys.argv[sys.argv.index("--step") + 1]) if "--step" in sys.argv else 10.0
        backtest(parse_jst(sys.argv[2]), parse_jst(sys.argv[3]), step)
    elif len(sys.argv) == 1:
        try:
            main()
        except Exception as e:
            try:
                write({"ts": jst(time.time()), "event": "error", "error": str(e)[:200]})
            except Exception:
                pass
    else:
        raise SystemExit("usage: air_watch.py [--backtest FROM TO [--step N] | --diagnose FROM TO [min_s]]")
