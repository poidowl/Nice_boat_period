#!/usr/bin/env python3
"""air_stats.py (2026-12-17, ローカル自律担当): 漫才の放送ログから「ある時間帯の放送の質」を数える共通部品。
deploy_verify.py（デプロイ前後10分の比較）、t44_guard.py の自己点検、air_watch.py の診断が使う。読むだけ。

数えるもの（窓 [t0, t1)、時刻は UNIX 秒）:
  lines        流れた行数（ack aired + ack に無い air_log 行 + どちらにも無い mimi 行）
  sil_ge5/ge8  無音（前の行の終わり→次の行の始まり）が 5 秒以上 / 8 秒以上の回数。窓の終わりで続いている無音も数える
  max_sil_s    いちばん長い無音
  air_lost     manzai_loop の ev=air_lost の件数
  restart_lost ack dropped reason=restart_lost の件数
  gen_air_p50/p90  生成（spool に書いた時刻 = seq//10 ms）→放送開始 の秒数
  drops        ack dropped の理由別件数（理由は ':' 区切りの先頭2つまで）
  rejects      manzai_loop の reject / line_failed / autonomy_reject_fallback / mc_llm_skip の種類別件数
  fact         air_log の fact_status 別件数（measured / fabricated / none）。air_log が窓を覆っていなければ None
"""
import bisect, json, os

HOME = os.path.expanduser("~")
W = HOME + "/nukumi_mac_sozai/mini_live_work"
SRC = {
    "ack": ["manzai_ack.jsonl.1", "manzai_ack.jsonl"],
    "air": ["air_log.jsonl.1", "air_log.jsonl"],
    "mimi": ["mimi_kansa.jsonl.1", "mimi_kansa.jsonl"],
    "loop": ["manzai_loop.log.old.jsonl", "manzai_loop.log.jsonl"],
    "timing": ["manzai_sender_timing.jsonl.1", "manzai_sender_timing.jsonl"],
}


def _ts(j):
    t = j.get("ts_ms") or j.get("audited_ts_ms")
    if not t and j.get("ts"):
        t = j["ts"] * 1000
    return t if isinstance(t, (int, float)) else None


def load(t0, t1, kinds=None, pad_s=180.0, work=W):
    """t0-pad .. t1+pad の行だけ返す（全ローテーション分を読む）。"""
    lo, hi = (t0 - pad_s) * 1000, (t1 + pad_s) * 1000
    out = {}
    for k, names in SRC.items():
        if kinds and k not in kinds:
            continue
        rows, seen = [], set()
        for n in names:
            p = os.path.join(work, n)
            if not os.path.exists(p):
                continue
            with open(p, "rb") as f:
                for l in f:
                    if l in seen:      # ローテーションした .1 と今のファイルは重なることがある
                        continue
                    seen.add(l)
                    try:
                        j = json.loads(l)
                    except Exception:
                        continue
                    t = _ts(j)
                    if t is not None and lo <= t <= hi:
                        rows.append(j)
        out[k] = rows
    return out


def coverage(work=W):
    """各ログが覆っている最古時刻（秒）。"""
    cov = {}
    for k, names in SRC.items():
        first = None
        for n in names:
            p = os.path.join(work, n)
            if not os.path.exists(p):
                continue
            with open(p, "rb") as f:
                for l in f:
                    try:
                        t = _ts(json.loads(l))
                    except Exception:
                        continue
                    if t:
                        first = t / 1000.0 if first is None else min(first, t / 1000.0)
                        break
        cov[k] = first
    return cov


def scenes(d):
    """流れた行 [(start_s, end_s, seq)] を時刻順に。開始は再生開始時刻。"""
    sc = []
    starts = []
    for j in d.get("ack", []):
        if j.get("status") == "aired" and j.get("aired_ts_ms"):
            a = j["aired_ts_ms"]
            sc.append((a / 1000.0, (a + (j.get("dur_ms") or 4000)) / 1000.0, j.get("seq")))
            starts.append(a)
    starts.sort()

    def near(t, tol):
        i = bisect.bisect_left(starts, t)
        return any(0 <= k < len(starts) and abs(starts[k] - t) <= tol for k in (i - 1, i))

    md = {j.get("scene_seq"): j.get("dur_ms") for j in d.get("mimi", []) if j.get("dur_ms")}
    extra = []
    for j in d.get("air", []):
        a = j.get("ts_ms")
        if a and not near(a, 1500):
            dur = md.get(j.get("scene_seq")) or 4000
            extra.append((a / 1000.0, (a + dur) / 1000.0, None))
            starts.append(a)
    starts.sort()
    for j in d.get("mimi", []):
        a = j.get("audited_ts_ms")
        if a and not near(a, 3000):
            extra.append((a / 1000.0, (a + (j.get("dur_ms") or 4000)) / 1000.0, None))
    return sorted(sc + extra, key=lambda x: (x[0], x[1]))


def gaps(sc, t0, t1):
    """窓の中で始まった行の直前の無音 [(gap_s, from_s, to_s, seq_that_ended_it)] と、t1 で続いている無音。"""
    out = []
    run_end = None
    for s, e, seq in sc:
        if s >= t1:
            break
        if run_end is not None and s >= t0 and s - run_end > 0:
            out.append((s - run_end, run_end, s, seq))
        run_end = e if run_end is None else max(run_end, e)
    if run_end is not None and run_end < t1 and t1 - run_end > 0:
        out.append((t1 - run_end, run_end, t1, None))   # 窓の終わりでまだ続いている
    return out


def pct(v, q):
    if not v:
        return None
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * q))]


def reason_key(r, parts=2):
    return ":".join(str(r or "").split(":")[:parts]) or "?"


def window(d, t0, t1, cov=None):
    sc = scenes(d)
    g = gaps(sc, t0, t1)
    lo, hi = t0 * 1000, t1 * 1000
    aired = [x for x in sc if t0 <= x[0] < t1]
    lat = [x[0] - (x[2] // 10) / 1000.0 for x in aired if isinstance(x[2], int) and x[2] > 10 ** 12]
    drops, rejects = {}, {}
    rl = 0
    for j in d.get("ack", []):
        if j.get("status") == "dropped" and lo <= (j.get("ts_ms") or 0) < hi:
            k = reason_key(j.get("reason"))
            drops[k] = drops.get(k, 0) + 1
            if j.get("reason") == "restart_lost":
                rl += 1
    al = 0
    for j in d.get("loop", []):
        t = j.get("ts_ms") or 0
        if not (lo <= t < hi):
            continue
        ev = j.get("ev")
        if ev == "air_lost":
            al += 1
        elif ev in ("reject", "line_failed", "autonomy_reject_fallback", "mc_llm_skip"):
            k = ev + ":" + str(j.get("why") or j.get("err") or "")[:30]
            if ev == "autonomy_reject_fallback" and j.get("ok"):
                continue    # 埋められた（失敗ではない）
            rejects[k] = rejects.get(k, 0) + 1
    fact = None
    if cov is None or (cov.get("air") is not None and cov["air"] <= t0):
        fact = {}
        for j in d.get("air", []):
            if lo <= (j.get("ts_ms") or 0) < hi:
                k = j.get("fact_status") or "none"
                fact[k] = fact.get(k, 0) + 1
    return {
        "from_s": t0, "to_s": t1, "min": round((t1 - t0) / 60.0, 1),
        "lines": len(aired),
        "sil_ge5": sum(1 for x in g if x[0] >= 5), "sil_ge8": sum(1 for x in g if x[0] >= 8),
        "max_sil_s": round(max([x[0] for x in g] or [0.0]), 1),
        "air_lost": al, "restart_lost": rl,
        "gen_air_p50": round(pct(lat, .5), 1) if lat else None,
        "gen_air_p90": round(pct(lat, .9), 1) if lat else None,
        "drops": drops, "drops_n": sum(drops.values()) - rl,
        "rejects": rejects, "rejects_n": sum(rejects.values()),
        "fact": fact,
    }


STAGES = ("not_written", "written_not_picked", "picked_not_synth", "synth_stalled", "synth_done_not_queued", "queued_not_played")
STAGE_JA = {
    "not_written": "漫才生成側（次の行がまだ spool に書かれていない）",
    "written_not_picked": "送り出しが spool の行を拾っていない",
    "picked_not_synth": "送り出しが拾ったが音声合成を始めていない",
    "synth_stalled": "送り出しの音声合成で止まっている",
    "synth_done_not_queued": "合成は終わったが再生キューに入っていない",
    "queued_not_played": "再生キューに入ったが流れていない（再生側）",
}


def _timing_by_seq(d):
    tm = {}
    for j in d.get("timing", []):
        s = j.get("seq")
        if isinstance(s, int):
            tm.setdefault(s, {})[j.get("ev")] = j.get("ts_ms") / 1000.0 if j.get("ts_ms") else None
    return tm


def _ack_by_seq(d):
    ak = {}
    for j in d.get("ack", []):
        s = j.get("seq")
        if isinstance(s, int):
            ak.setdefault(s, {})[j.get("status")] = j
    return ak


def trace_gap(d, g_from, g_to, seq=None, spool_seqs=None):
    """無音 [g_from, g_to] のあいだ、次に流れた（または流れるはずの）行がどの段階で待っていたかを数える。
    段階: not_written → written_not_picked → picked_not_synth → synth_stalled → synth_done_not_queued → queued_not_played。
    それぞれの段階にいた時間のうち無音と重なった秒数を出し、いちばん長い段階を「場所」とする。
    seq が無い（まだ無音が続いている）ときは、最後に流れた行より後の最小の seq（spool / timing / loop の line）を次の行とみなす。"""
    tm = _timing_by_seq(d)
    ak = _ack_by_seq(d)
    ongoing = seq is None
    if seq is None:
        aired = [s for s, v in ak.items() if "aired" in v and (v["aired"].get("aired_ts_ms") or 0) / 1000.0 <= g_from + 0.5]
        last = max(aired) if aired else 0
        cand = set(s for s in tm if s > last)
        cand |= set(s for s in (spool_seqs or []) if s > last)
        cand |= set(j["seq"] for j in d.get("loop", []) if j.get("ev") in ("line", "mc") and isinstance(j.get("seq"), int) and j["seq"] > last)
        cand = [s for s in cand if not ({"dropped", "skipped"} & set(ak.get(s, {})))]
        seq = min(cand) if cand else None
    rec = {"from": g_from, "to": g_to, "seq": seq, "ongoing": ongoing}
    if seq is None:
        lines = [j for j in d.get("loop", []) if j.get("ev") in ("line", "mc")]
        last_ev = max((j for j in d.get("loop", []) if j.get("ts_ms")), key=lambda j: j["ts_ms"], default=None)
        rec.update({"location": "not_written", "stage_s": {"not_written": round(g_to - g_from, 1)},
                    "last_line_s": max([j["ts_ms"] / 1000.0 for j in lines if j.get("ts_ms")] or [0]) or None,
                    "last_loop_ev": (last_ev or {}).get("ev"), "last_loop_ev_s": (last_ev or {}).get("ts_ms", 0) / 1000.0 or None})
        return rec
    t = tm.get(seq, {})
    aired = (ak.get(seq, {}).get("aired") or {}).get("aired_ts_ms")
    marks = [("not_written", g_from), ("written_not_picked", (seq // 10) / 1000.0),
             ("picked_not_synth", t.get("picked")), ("synth_stalled", t.get("synth_start")),
             ("synth_done_not_queued", t.get("synth_end")), ("queued_not_played", t.get("queued"))]
    end = aired / 1000.0 if aired else g_to
    stage_s = {}
    # 各段階の [始まり, 次の段階の始まり) と無音の重なり。記録の無い段階は飛ばす（次の段階の始まりまでを前の段階に入れる）
    known = [(k, v) for k, v in marks if v is not None]
    known.sort(key=lambda x: STAGES.index(x[0]))
    for i, (k, v) in enumerate(known):
        nxt = known[i + 1][1] if i + 1 < len(known) else end
        if k == "not_written":
            nxt = (seq // 10) / 1000.0
        ov = max(0.0, min(nxt, g_to) - max(v, g_from))
        if ov > 0:
            stage_s[k] = round(stage_s.get(k, 0) + ov, 1)
    loc = max(stage_s, key=stage_s.get) if stage_s else None
    rec.update({"location": loc, "stage_s": stage_s, "written_s": (seq // 10) / 1000.0,
                "picked_s": t.get("picked"), "synth_start_s": t.get("synth_start"), "synth_end_s": t.get("synth_end"),
                "queued_s": t.get("queued"), "aired_s": aired / 1000.0 if aired else None,
                "timing_logged": bool(t)})
    return rec


def restart_near(d, a, b):
    return [j["ts_ms"] / 1000.0 for j in d.get("ack", []) if j.get("reason") == "restart_lost" and a - 15 <= (j.get("ts_ms") or 0) / 1000.0 <= b + 5]
