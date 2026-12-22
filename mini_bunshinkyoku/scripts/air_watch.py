#!/usr/bin/env python3
"""air_watch.py (2026-12-17, ローカル自律担当): 漫才の放送ラグ（無音・生成→放送の遅れ・air_lost）を自分で見つけて直す見張り。

launchd jp.nukumi.air_watch が 10 秒おきに1回ずつ呼ぶ。M1 のログを読むだけ。
判定（どれか1つで検知）:
  (a) 無音      = 今 − 最後に流れた行の終わり（放送開始 air_log ts_ms + dur_ms。放送時刻は再生開始）      >= SILENCE_S
  (b) 生成→放送 = 直近5行の生成→放送の遅れ（放送時刻 − seq//10）の中央値。ただし「待たされた」行
                  （直前の行の終わりから STALL_GAP_S 以上あいて流れた行）だけ数える。ふつうに行列で
                  順番待ちしているだけの遅れ（音は途切れない）では鳴らさない。               >= LAT_P50_S
  (c) air_lost  = 直近5分の air_lost 件数                                                  >= LOST_N
  (d) simmer レベル（記録用。単独では鳴らさない）
直し方（段階的、それぞれ10分に1回まで）:
  1) ラグ中に simmer >= L2 → <work>/simmer_cap.json に {"max_level": 1, "until_ts_ms": now+10分} を書く。
     simmer_governor は毎ターンこのファイルを読み、有効期限まで level を max_level 以下に抑える。
  2) manzai_spool が空 かつ manzai_loop のログが 60 秒進んでいない → auto_sync と同じやり方で
     kantoku_mini.py の子の manzai_loop.py に SIGTERM（kantoku が約2秒で起動し直す。Python だけ）。
     Rust の送り出し（mini_bunshinkyoku）には触らない。
自動診断（2026-12-17 追加）: 検知したら air_stats.trace_gap で「無音のあいだ次の行がどの段階で待っていたか」を
  manzai_sender_timing.jsonl + spool + manzai_loop ログから数え、記録の diag / where に書く:
  not_written（生成側）/ written_not_picked（送り出しが拾わない）/ picked_not_synth / synth_stalled（合成で止まる）/
  synth_done_not_queued / queued_not_played（再生側）、＋送り出し再起動（restart_lost）と spool の滞留。ログを手で掘らなくてよい。
止め方: ~/nukumi_autofix/air_watch.off を置く（検知と記録は続け、直しだけ止める）。診断だけ止めるのは air_watch_diag.off。
記録: ~/nukumi_autofix/air_watch.jsonl
使い方: air_watch.py            … 1回判定（launchd）
        air_watch.py --backtest 2026-12-17T07:45:00 2026-12-17T07:48:30 [--step 1]
        air_watch.py --diagnose 2026-12-17T08:56:00 2026-12-17T10:10:00 [最小秒数=5]   … その間の無音を全部診断
"""
import json, os, sys, time, subprocess, glob
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

HOME = os.path.expanduser("~")
W = HOME + "/nukumi_mac_sozai/mini_live_work"
D = HOME + "/nukumi_autofix"
LOG = D + "/air_watch.jsonl"
STATE = D + "/air_watch_state.json"
OFF = D + "/air_watch.off"
DIAG_OFF = D + "/air_watch_diag.off"   # 置くと自動診断（場所の推定）だけ止める

SILENCE_S = 15.0
LAT_P50_S = 40.0
STALL_GAP_S = 5.0
LOST_N = 2
RECENT_GAP_WIN_S = 20.0
LOST_WIN_S = 300.0
LOOP_STALL_S = 60.0
COOLDOWN_S = 600.0
CLEAR_S = 60.0

def jst(t):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t)) + " JST"

def parse_jst(s):
    return time.mktime(time.strptime(s[:19].replace("T", " "), "%Y-%m-%d %H:%M:%S"))

def load(paths, tail_bytes=None):
    out = []
    for p in paths:
        if not os.path.exists(p):
            continue
        try:
            sz = os.path.getsize(p)
            with open(p, "rb") as f:
                if tail_bytes and sz > tail_bytes:
                    f.seek(sz - tail_bytes); f.readline()
                for l in f:
                    try:
                        out.append(json.loads(l))
                    except Exception:
                        pass
        except OSError:
            pass
    return out

def sources(backtest):
    tb = None if backtest else 4_000_000
    mimi = load([W + "/mimi_kansa.jsonl.1", W + "/mimi_kansa.jsonl"], tb)
    air = load([W + "/air_log.jsonl.1", W + "/air_log.jsonl"], tb)
    ack = load([W + "/manzai_ack.jsonl.1", W + "/manzai_ack.jsonl"], None if backtest else 6_000_000)
    loop = load([W + "/manzai_loop.log.old.jsonl", W + "/manzai_loop.log.jsonl"], None if backtest else 8_000_000)
    return mimi, air, ack, loop

def build_scenes(mimi, air, ack):
    """流れた行の一覧 [(start_s, end_s, seq or None)] を時刻順に。
    放送時刻（air_log の ts_ms、ack の aired_ts_ms）は再生の「開始」時刻。終わり = 開始 + dur_ms。
    無音 = 次の開始 −（前の開始 + 前の長さ）。
    mimi の audited_ts_ms は同じ行でも air_log より数十 ms〜数秒遅れることがあるので、開始時刻には使わない
    （以前は mimi と air_log を別の行として両方入れ、遅れた mimi の終わりで無音を短く見ていた。07:58:52 の 17.6 秒を見逃した原因）。
    mimi は長さ（dur_ms）の補いと、air_log に無い行の穴埋めだけに使う。"""
    import bisect
    aired = {}   # aired_ts_ms -> seq
    dur = {}     # aired_ts_ms -> dur_ms
    for j in ack:
        if j.get("status") == "aired" and j.get("aired_ts_ms"):
            aired[j["aired_ts_ms"]] = j.get("seq")
            dur[j["aired_ts_ms"]] = j.get("dur_ms") or 0
    akeys = sorted(aired)

    def near(keys, t, tol=1500):
        i = bisect.bisect_left(keys, t)
        best = None
        for k in (i - 1, i):
            if 0 <= k < len(keys) and abs(keys[k] - t) <= tol:
                if best is None or abs(keys[k] - t) < abs(best - t):
                    best = keys[k]
        return best

    md = {}  # scene_seq -> mimi dur
    for j in mimi:
        if j.get("scene_seq") is not None and j.get("dur_ms"):
            md[j["scene_seq"]] = j["dur_ms"]
    sc = {}  # scene key -> (start, end, seq)
    air_starts = []
    for j in air:
        a = j.get("ts_ms")
        if not a:
            continue
        k = a if a in dur else near(akeys, a, 200)
        d = dur.get(k) if k is not None else None
        if not d:
            d = md.get(j.get("scene_seq")) or 4000
        seq = aired.get(k) if k is not None else None
        key = j.get("scene_seq") if j.get("scene_seq") is not None else a
        sc[key] = (a / 1000.0, (a + d) / 1000.0, seq)
        air_starts.append(a)
    air_starts.sort()
    # air_log が回って欠けた古い所は mimi で補うが、同じ行（3 秒以内に air_log の行がある）は足さない
    for j in mimi:
        a = j.get("audited_ts_ms")
        if not a:
            continue
        key = j.get("scene_seq")
        if key is not None and key in sc:
            continue
        i = bisect.bisect_left(air_starts, a)
        if any(0 <= k < len(air_starts) and abs(air_starts[k] - a) <= 3000 for k in (i - 1, i)):
            continue
        k = a if a in dur else near(akeys, a)
        seq = aired.get(k) if k is not None else None
        start = (k if k is not None else a) / 1000.0   # ack の aired_ts_ms があればそれを開始に
        d = j.get("dur_ms") or (dur.get(k) if k is not None else 0) or 4000
        sc[key if key is not None else a] = (start, start + d / 1000.0, seq)
    return sorted(sc.values())

def median(v):
    v = sorted(v)
    return v[len(v) // 2] if v else None

def metrics(now, scenes, lost_ts, simmer_hist, spool_pending=None):
    aired = [x for x in scenes if x[0] <= now]
    m = {"silence_s": None, "recent_gap_s": None, "last_air_end": None, "lat_p50_s": None, "lat_last5_s": [],
         "stalled_in_last5": 0, "air_lost_5m": 0, "simmer": None, "pending_s": None}
    if not aired:
        return m, []
    end = max(x[1] for x in aired)
    m["silence_s"] = round(max(0.0, now - end), 1)
    # 10 秒おきの見回りの間に始まって終わった無音（例 07:58:55〜07:59:13 の 17.6 秒）も拾う:
    # 直近 RECENT_GAP_WIN_S 秒の間に次の行が始まった無音のうち最長のもの。
    rg, rg_at, run_end = 0.0, None, None
    for x in aired:
        if run_end is not None:
            gap = x[0] - run_end
            if gap > rg and x[0] >= now - RECENT_GAP_WIN_S:
                rg, rg_at = gap, run_end
        run_end = x[1] if run_end is None else max(run_end, x[1])
    m["recent_gap_s"] = round(rg, 1)
    m["recent_gap_from"] = jst(rg_at)[11:19] if rg_at else None
    m["last_air_end"] = jst(end)[11:19]
    idx = {id(x): i for i, x in enumerate(scenes)}
    last5 = aired[-5:]
    lats, stalled = [], []
    for x in last5:
        if not x[2]:
            continue
        lat = x[0] - (x[2] // 10) / 1000.0
        lats.append(round(lat, 1))
        i = idx.get(id(x), 0)
        gap = x[0] - scenes[i - 1][1] if i > 0 else 0.0
        if gap >= STALL_GAP_S:
            stalled.append(lat)
    m["lat_last5_s"] = lats
    m["stalled_in_last5"] = len(stalled)
    m["lat_p50_s"] = round(median(stalled), 1) if stalled else None
    m["air_lost_5m"] = sum(1 for t in lost_ts if now - LOST_WIN_S <= t <= now)
    lv = [h for h in simmer_hist if h[0] <= now]
    m["simmer"] = lv[-1][1] if lv else None
    if spool_pending is not None:
        m["pending_s"] = spool_pending
    reasons = []
    if m["silence_s"] >= SILENCE_S:
        reasons.append("silence %.1fs>=%.0f" % (m["silence_s"], SILENCE_S))
    elif m["recent_gap_s"] >= SILENCE_S:
        reasons.append("recent silence %.1fs>=%.0f (from %s)" % (m["recent_gap_s"], SILENCE_S, m["recent_gap_from"]))
    if m["lat_p50_s"] is not None and m["lat_p50_s"] >= LAT_P50_S:
        reasons.append("stalled gen->air p50 %.1fs>=%.0f" % (m["lat_p50_s"], LAT_P50_S))
    if m["air_lost_5m"] >= LOST_N:
        reasons.append("air_lost %d in 5min>=%d" % (m["air_lost_5m"], LOST_N))
    return m, reasons

def simmer_history(loop):
    h = []
    for j in loop:
        if j.get("ev") == "simmer" and j.get("ts_ms") is not None and j.get("level") is not None:
            h.append((j["ts_ms"] / 1000.0, j["level"]))
    return sorted(h)

def backtest(a, b, step):
    mimi, air, ack, loop = sources(True)
    scenes = build_scenes(mimi, air, ack)
    lost = sorted(j["ts_ms"] / 1000.0 for j in loop if j.get("ev") == "air_lost" and j.get("ts_ms"))
    sh = simmer_history(loop)
    t = a
    first = None
    while t <= b:
        m, r = metrics(t, scenes, lost, sh)
        print(jst(t)[11:19], "sil", m["silence_s"], "rgap", m["recent_gap_s"], "lat_p50", m["lat_p50_s"], "last5", m["lat_last5_s"],
              "lost5m", m["air_lost_5m"], "simmer", m["simmer"], "FIRE" if r else "", ";".join(r))
        if r and first is None:
            first = t
        t += step
    print("first fire:", jst(first) if first else None)

def spool_state(now):
    files = glob.glob(W + "/manzai_spool/*.json")
    oldest = None
    for f in files:
        try:
            seq = int(os.path.basename(f)[:-5])
            age = now - (seq // 10) / 1000.0
            oldest = age if oldest is None else max(oldest, age)
        except Exception:
            pass
    return len(files), (round(oldest, 1) if oldest is not None else None)

def loop_last_ts(loop):
    ts = [j["ts_ms"] / 1000.0 for j in loop if isinstance(j.get("ts_ms"), (int, float))]
    return max(ts) if ts else None

def pids(pattern):
    try:
        out = subprocess.run(["pgrep", "-f", pattern], capture_output=True, timeout=5).stdout.decode().split()
        return [int(x) for x in out]
    except Exception:
        return []

def restart_manzai_loop():
    mp = pids("scripts/manzai_loop.py")
    kp = pids("kantoku_mini.py")
    if not mp:
        return "skipped: manzai_loop.py not running (kantoku should start it)"
    if not kp:
        return "skipped: kantoku_mini.py not running; not killing unsupervised manzai_loop"
    mpid = mp[0]
    ppid = subprocess.run(["ps", "-o", "ppid=", "-p", str(mpid)], capture_output=True, timeout=5).stdout.decode().strip()
    if ppid != str(kp[0]):
        return "skipped: manzai_loop %d not supervised by kantoku (ppid %s)" % (mpid, ppid)
    subprocess.run(["kill", "-TERM", str(mpid)], timeout=5)
    time.sleep(8)
    new = pids("scripts/manzai_loop.py")
    return "SIGTERM manzai_loop %d (supervised by kantoku %d); now running: %s" % (mpid, kp[0], new or "not yet")

def write(rec):
    with open(LOG, "a") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")

def _hms(t):
    return time.strftime("%H:%M:%S", time.localtime(t)) if t else None


def diagnose(now, gap_from=None, gap_to=None, seq=None):
    """無音の場所を自動で当てる（air_stats.trace_gap）。gap 未指定なら今続いている無音。結果は1行の説明つき dict。"""
    import air_stats as A
    t0 = (gap_from or now) - 240
    d = A.load(t0, gap_to or now, kinds=("ack", "loop", "timing", "air", "mimi"), pad_s=60)
    if gap_from is None:
        sc = A.scenes(d)
        ended = [x[1] for x in sc if x[0] <= now]
        last_end = max(ended) if ended else now
        gap_from = last_end
        if now - last_end < 5.0:
            # いまは鳴っている -> 直近25秒で終わった無音（10秒おきの見回りの間に起きたもの）を診断
            gs = [g for g in A.gaps(sc, now - 25.0, now) if g[3] is not None]
            if gs:
                g = max(gs)
                gap_from, gap_to, seq = g[1], g[2], g[3]
    spool = []
    if gap_to is None:
        for f in glob.glob(W + "/manzai_spool/*.json"):
            try:
                spool.append(int(os.path.basename(f)[:-5]))
            except ValueError:
                pass
    tr = A.trace_gap(d, gap_from, gap_to or now, seq, spool if gap_to is None else None)
    rs = A.restart_near(d, gap_from, gap_to or now)
    loc = tr.get("location")
    why = A.STAGE_JA.get(loc, "不明")
    if rs:
        why = "送り出しの再起動（restart_lost %s）中の空き / " % ",".join(_hms(x) for x in rs) + why
    if tr.get("seq") and not tr.get("timing_logged"):
        why += "（送り出しの段階記録なし: manzai_sender_timing に seq が無い）"
    if gap_to is None and len(spool) >= 3:
        oldest = min(spool)
        why += " / spool に %d 行たまっている（最古 %.0f 秒前に書かれた）" % (len(spool), now - (oldest // 10) / 1000.0)
    out = {"silence": "%s-%s" % (_hms(gap_from), _hms(gap_to or now)), "silence_s": round((gap_to or now) - gap_from, 1),
           "location": loc, "why": why, "stage_s": tr.get("stage_s"), "next_seq": tr.get("seq"),
           "ongoing": gap_to is None, "spool_files": len(spool) if gap_to is None else None}
    for k in ("written_s", "picked_s", "synth_start_s", "synth_end_s", "queued_s", "aired_s", "last_line_s", "last_loop_ev_s"):
        if tr.get(k):
            out[k[:-2]] = _hms(tr[k])
    if tr.get("last_loop_ev"):
        out["last_loop_ev"] = tr["last_loop_ev"]
    return out


def diagnose_range(a, b, min_s=5.0):
    """a..b のあいだの min_s 秒以上の無音を全部診断して表示（バックテスト）。"""
    import air_stats as A
    d = A.load(a, b, pad_s=300)
    for g, f, to, seq in A.gaps(A.scenes(d), a, b):
        if g >= min_s and seq is not None:
            print(json.dumps(diagnose(to + 1, f, to, seq), ensure_ascii=False))


def main():
    now = time.time()
    st = {}
    if os.path.exists(STATE):
        try:
            st = json.load(open(STATE))
        except Exception:
            st = {}
    mimi, air, ack, loop = sources(False)
    scenes = build_scenes(mimi, air, ack)
    lost = sorted(j["ts_ms"] / 1000.0 for j in loop if j.get("ev") == "air_lost" and j.get("ts_ms"))
    sh = simmer_history(loop)
    nspool, pend = spool_state(now)
    m, reasons = metrics(now, scenes, lost, sh, pend)
    try:
        cur = json.load(open(W + "/simmer_state.json"))
        if isinstance(cur, dict) and cur.get("level") is not None:
            m["simmer"] = cur["level"]
    except Exception:
        pass
    last = loop_last_ts(loop)
    m["loop_age_s"] = round(now - last, 1) if last else None
    m["spool_files"] = nspool
    off = os.path.exists(OFF)
    detected = bool(reasons)
    if detected:
        if not st.get("incident_open"):
            st["incident_open"] = True
            st["incident_start"] = now
            ev = "detect"
        else:
            ev = "ongoing"
        st["last_detect"] = now
    else:
        ev = None
        if st.get("incident_open") and now - st.get("last_detect", 0) >= CLEAR_S:
            st["incident_open"] = False
            ev = "clear"
    actions = []
    if detected and not off:
        # 1) simmer
        if (m["simmer"] or 0) >= 2 and now - st.get("last_r1", 0) >= COOLDOWN_S:
            st["last_r1"] = now
            try:
                cap = {"max_level": 1, "until_ts_ms": int((now + 600.0) * 1000),
                       "set_by": "air_watch", "set_at": jst(now)}
                tmp = W + "/simmer_cap.json.tmp"
                json.dump(cap, open(tmp, "w"), ensure_ascii=False)
                os.replace(tmp, W + "/simmer_cap.json")
                res = "wrote simmer_cap.json max_level=1 until %s" % jst(now + 600.0)
            except Exception as e:
                res = "error: %s" % str(e)[:120]
            actions.append({"remedy": 1, "action": "simmer_force_down", "result": res})
        # 2) stuck loop
        if nspool == 0 and m["loop_age_s"] is not None and m["loop_age_s"] >= LOOP_STALL_S \
                and now - st.get("last_r2", 0) >= COOLDOWN_S:
            st["last_r2"] = now
            try:
                res = restart_manzai_loop()
            except Exception as e:
                res = "error: %s" % str(e)[:120]
            actions.append({"remedy": 2, "action": "restart_manzai_loop", "result": res})
    diag = None
    if detected and not os.path.exists(DIAG_OFF) and (ev == "detect" or now - st.get("last_diag", 0) >= 60):
        st["last_diag"] = now
        try:
            diag = diagnose(now)
        except Exception as e:
            diag = {"error": str(e)[:160]}
    if ev or actions:
        write({"ts": jst(now), "event": ev or "action", "reasons": reasons, "metrics": m, "diag": diag,
               "where": (diag or {}).get("why"),
               "off": off, "actions": actions,
               "incident_start": jst(st["incident_start"]) if st.get("incident_start") else None})
    json.dump(st, open(STATE + ".tmp", "w"), ensure_ascii=False, indent=1)
    os.replace(STATE + ".tmp", STATE)

if __name__ == "__main__":
    if len(sys.argv) >= 4 and sys.argv[1] == "--diagnose":
        diagnose_range(parse_jst(sys.argv[2]), parse_jst(sys.argv[3]), float(sys.argv[4]) if len(sys.argv) > 4 else 5.0)
    elif len(sys.argv) >= 4 and sys.argv[1] == "--backtest":
        step = float(sys.argv[sys.argv.index("--step") + 1]) if "--step" in sys.argv else 10.0
        backtest(parse_jst(sys.argv[2]), parse_jst(sys.argv[3]), step)
    else:
        try:
            main()
        except Exception as e:
            try:
                write({"ts": jst(time.time()), "event": "error", "error": str(e)[:200]})
            except Exception:
                pass
