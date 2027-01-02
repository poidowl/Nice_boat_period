#!/usr/bin/env python3
"""Shared ledger for air_watch, T44 and deploy_verify. Intervals are [t0,t1).
'sil_*' is a compatibility name for completed nominal pop gaps, never PCM silence.
Only the sender's ACK and air log can establish a start. An audit can supply duration.
"""
from bisect import bisect_left, bisect_right
import json
import os
import re

HOME = os.path.expanduser("~")
W = HOME + "/nukumi_mac_sozai/mini_live_work"
PREP_LOG = HOME + "/nukumi_mac_sozai/nice_boat_run/logs/mini_bunshinkyoku.err.log"
SRC = {
    "ack": ["manzai_ack.jsonl.1", "manzai_ack.jsonl"],
    "air": ["air_log.jsonl.1", "air_log.jsonl"],
    "mimi": ["mimi_kansa.jsonl.1", "mimi_kansa.jsonl"],
    "loop": ["manzai_loop.log.old.jsonl", "manzai_loop.log.jsonl"],
    "timing": ["manzai_sender_timing.jsonl.1", "manzai_sender_timing.jsonl"],
}


def _ts(j):
    if not isinstance(j, dict):
        return None
    t = j.get("ts_ms") or j.get("audited_ts_ms") or j.get("aired_ts_ms")
    if not t and isinstance(j.get("ts"), (int, float)):
        t = j["ts"] * 1000
    return t if isinstance(t, (int, float)) else None


def load(t0, t1, kinds=None, pad_s=180.0, work=W, tail_bytes=None):
    """t0-pad .. t1+pad の行だけ返す（全ローテーション分を読む）。"""
    lo, hi = (t0 - pad_s) * 1000, (t1 + pad_s) * 1000
    out = {}
    for k, names in SRC.items():
        if kinds and k not in kinds:
            continue
        rows, seen = [], set()
        for n in names:
            p = os.path.join(work, n)
            try:
                log = open(p, "rb")
            except FileNotFoundError:
                continue
            with log as f:
                if tail_bytes and os.fstat(f.fileno()).st_size > tail_bytes:
                    f.seek(-tail_bytes, os.SEEK_END)
                    f.readline()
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
            try:
                log = open(p, "rb")
            except FileNotFoundError:
                continue
            with log as f:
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


def _safety_switch(j):
    # main.rs records a gate trip with the reason as subtitle and no speaker.
    return j.get("state") == "NICE_BOAT" and j.get("speaker") == ""


class Scenes(list):
    """Speech starts only. Each cut ends a run, even if the last ACK extends past it."""
    def __init__(self, rows, cuts):
        starts = sorted(rows)
        super().__init__()
        for s in starts:
            dur, seq = rows[s]
            self.append((s / 1000, (s + dur) / 1000 if dur and dur > 0 else None, seq))
        # Several drops can mark one break. If a pop ties a cut to the millisecond,
        # keep that pop but do not assume continuity on either side of it.
        self.breaks = {index(starts, t) for t in cuts for index in (bisect_left, bisect_right)}
        self.last_cut = max(cuts) / 1000 if cuts else None

    def current(self):
        return self[max(self.breaks, default=0):]


def scenes(d, until=float("inf")):
    """(pop_s, nominal_end_s or None, spool_seq or None), as known before until.
    Rust uses the same ts_ms for ACK and air_log. scene_seq is NOT the spool seq.
    Missing duration breaks adjacency. Never infer a four-second line or merge near neighbours.
    """
    limit = until * 1000
    rows = {}
    cuts = set()
    for j in d.get("ack", []):
        start = j.get("aired_ts_ms")
        if j.get("status") == "aired" and start and max(start, j.get("ts_ms") or 0) < limit:
            rows[start] = (j.get("dur_ms"), j.get("seq"))
        # manzai.rs::ack_cleared_for_nice_boat survives rotation of the air log.
        elif (j.get("status") == "dropped" and (j.get("reason") or "").startswith("nice_boat:")
              and 0 < (j.get("ts_ms") or 0) < limit):
            cuts.add(j["ts_ms"])
    durations = {j["scene_seq"]: j["dur_ms"] for j in d.get("mimi", [])
                 if j.get("scene_seq") is not None and j.get("dur_ms")
                 and 0 < (j.get("audited_ts_ms") or 0) < limit}
    for j in d.get("air", []):
        start = j.get("ts_ms")
        if start and start < limit:
            if _safety_switch(j):
                cuts.add(start)
                continue
            dur, seq = rows.get(start, (None, None))
            rows[start] = (dur or j.get("dur_ms") or durations.get(j.get("scene_seq")), seq)
    return Scenes(rows, cuts)


def gaps(sc, t0, t1):
    """Count only completed gaps. A running interval is never counted in successive windows."""
    out = []
    end = None
    breaks = getattr(sc, "breaks", ())
    for i, (s, e, seq) in enumerate(sc):
        if i in breaks:
            end = None
        if s >= t1:
            break
        if end is not None and s >= t0 and s > end:
            out.append((round(s - end, 3), end, s, seq))
        end = max(e, end or e) if e is not None else None
    return out


def published(d, until):
    # Observed just after atomic rename. Old line timestamps bound publication from above only.
    return {j["seq"]: j["published_ms"] / 1000 for j in d.get("loop", [])
            if j.get("seq") and 0 < (j.get("published_ms") or 0) <= (j.get("ts_ms") or 0) < until * 1000}


def pct(v, q):
    if not v:
        return None
    v = sorted(v)
    return v[min(len(v) - 1, int(len(v) * q))]


def reason_key(r, parts=2):
    # Preserve the rejection class, never raw text or the rejected token.
    words = str(r or "").split(":")
    if len(words) > 2 and words[:2] == ["tts", "summit_mc_rejected"]:
        return ":".join(words[:2] + [(words[2].strip().split() or ["?"])[0]])
    return ":".join(words[:parts]) or "?"


def window(d, t0, t1, cov=None):
    sc = scenes(d, t1)
    g = gaps(sc, t0, t1)
    lo, hi = t0 * 1000, t1 * 1000
    aired = [x for x in sc if t0 <= x[0] < t1]
    pub = published(d, t1)
    lat = [s - pub[q] for s, _, q in aired if q in pub and pub[q] <= s]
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
            if lo <= (j.get("ts_ms") or 0) < hi and not _safety_switch(j):
                k = j.get("fact_status") or "none"
                fact[k] = fact.get(k, 0) + 1
    return {
        "from_s": t0, "to_s": t1, "min": round((t1 - t0) / 60.0, 1),
        "lines": len(aired), "lat_n": len(lat),
        "evidence": ("unavailable" if not aired else
                     "partial" if any(e is None for _, e, _ in aired) else
                     "unavailable" if len(sc) in sc.breaks else "observed"),
        "sil_ge5": sum(1 for x in g if x[0] >= 5), "sil_ge8": sum(1 for x in g if x[0] >= 8),
        "max_sil_s": round(max([x[0] for x in g] or [0.0]), 3),
        "air_lost": al, "restart_lost": rl,
        "gen_air_p50": round(pct(lat, .5), 1) if lat else None,
        "gen_air_p90": round(pct(lat, .9), 1) if lat else None,
        "drops": drops, "drops_n": sum(drops.values()) - rl,
        "rejects": rejects, "rejects_n": sum(rejects.values()),
        "fact": fact,
    }


# Read the existing #306 and band records only when explaining an incident.
# elapsed_ms is relative to preparation, not to the previous pop. No extrapolated clock.
_PHASE = re.compile(rb"^\[prep_stage\] seq=(\d+) air_id=\d+ phase=(\w+) elapsed_ms=(\d+)$")
_BAND = re.compile(rb"^\[house_band\] preparation seq=(\d+) mixed_frames=(\d+)$")


def preparation(seqs, path=None, tail_bytes=None):
    out = {}
    if not seqs:
        return out
    try:
        with open(path or PREP_LOG, "rb") as f:
            if tail_bytes and os.fstat(f.fileno()).st_size > tail_bytes:
                f.seek(-tail_bytes, os.SEEK_END)
                f.readline()
            for line in f:
                m = _PHASE.match(line) or _BAND.match(line)
                if m and int(m[1]) in seqs:
                    row = out.setdefault(int(m[1]), {})
                    if m.re is _PHASE:
                        row[m[2].decode()] = int(m[3])
                    else:
                        row["bridge_frames"] = int(m[2])
    except OSError:
        pass
    return out


def _timing_by_seq(d):
    tm = {}
    for j in d.get("timing", []):
        if j.get("seq") and j.get("ts_ms"):
            tm.setdefault(j["seq"], {})[j.get("ev")] = j["ts_ms"] / 1000
    return tm


def trace_gap(d, g_from, g_to, seq=None, prep=None):
    """Explain a single completed inter-line gap. No fabricated timestamps when stages are absent."""
    rec = {"from": g_from, "to": g_to, "seq": seq, "gap_s": round(g_to - g_from, 3),
           "location": "unknown", "stage_s": {}}
    during = [j for j in d.get("loop", []) if g_from * 1000 <= (j.get("ts_ms") or 0) <= g_to * 1000]
    rec["failed_lines"] = sum(j.get("ev") == "line_failed" for j in during)
    rec["rescued"] = any(j.get("ev") == "autonomy_reject_fallback" and j.get("ok") for j in during)
    rec["restart_lost"] = bool(restart_near(d, g_from, g_to))
    rec["drops"] = [reason_key(j.get("reason")) for j in d.get("ack", [])
                    if j.get("status") == "dropped" and g_from * 1000 <= _ts(j) <= g_to * 1000]
    if seq is None:
        return rec
    tm = _timing_by_seq(d).get(seq, {})
    line = next((j for j in reversed(d.get("loop", [])) if j.get("seq") == seq
                 and j.get("ev") in ("line", "mc", "house_band")), {})
    written = published(d, g_to).get(seq)
    picked, start, done = (tm.get(k) for k in ("picked", "synth_start", "synth_end"))
    # queued is recorded BEFORE the optional reply and enqueue. Never call it queue dwell.
    queued = next((j["ts_ms"] / 1000 for j in d.get("ack", [])
                   if j.get("seq") == seq and j.get("status") == "queued" and j.get("ts_ms")), None)
    phase = (prep or {}).get(seq, {})
    rec.update(kind=line.get("ev"), source=line.get("tok_s_src"), published_s=written, picked_s=picked, queued_s=queued,
               queued_to_pop_s=round(g_to - queued, 3) if queued and queued <= g_to else None,
               bridge_frames=phase.get("bridge_frames"), prep_ms=phase.get("prep_ready"),
               audio_ms=phase.get("audio_ready"))
    for lang, before in (("jp", "subtitle_start"), ("en", "jp_subtitle_ready")):
        y = phase.get(lang + "_subtitle_ready")
        x = phase.get(before)
        if x is not None and y is not None and y >= x:
            rec[lang + "_subtitle_ms"] = y - x
    marks = [("pre_pick", g_from)]
    if written and picked and written <= picked:
        marks = [("pre_publish", g_from), ("published_to_pick", written)]
    marks.extend([("pick_to_prep", picked), ("preparation", start),
                  ("prepared_to_queued", done), ("queued_to_pop", queued), ("pop", g_to)])
    for (k, a), (_, b) in zip(marks, marks[1:]):
        if a is not None and b is not None and max(g_from, a) < b <= g_to:
            rec["stage_s"][k] = round(b - max(g_from, a), 3)
    if rec["stage_s"]:
        rec["location"] = max(rec["stage_s"], key=rec["stage_s"].get)
    return rec


def restart_near(d, a, b):
    return [j["ts_ms"] / 1000.0 for j in d.get("ack", []) if j.get("reason") == "restart_lost" and a - 15 <= (j.get("ts_ms") or 0) / 1000.0 <= b + 5]
