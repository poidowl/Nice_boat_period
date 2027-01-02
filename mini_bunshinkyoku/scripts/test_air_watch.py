"""Air timing, bounded interventions and recovery. No station, SSH, signal or speaker."""
import contextlib
import io
import itertools
import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import air_stats as A
import air_watch as W
import deploy_verify as V
import manzai_loop as M
import t44_guard as G


def pop(seq, t, dur=1):
    return dict(seq=seq, status="aired", ts_ms=int(t * 1000), aired_ts_ms=int(t * 1000), dur_ms=dur * 1000)


def underflow(t=110):
    return {"ack": [pop(1, t - 10), pop(2, t - 2, 4)], "loop": [
        dict(ev="line", seq=2, who="robo", tok_s_src="autonomy", gen_ms=7000, simmer=0,
             request_ms=(t - 12)*1000, reply_ms=(t - 5)*1000, ts_ms=(t - 4)*1000)]}


class LedgerTest(unittest.TestCase):
    def test_safety_event_sequences(self):
        # All five-event streams. Compare with an independent sequential model;
        # a dropped line is a boundary only for ack_cleared_for_nice_boat.
        for events in itertools.product(("pop", "air", "unknown", "cut", "cleared", "drop"), repeat=5):
            d = dict(air=[], ack=[], loop=[])
            lines = missing = gaps = 0
            last = None
            for i, event in enumerate(events):
                t = 100 + i * 10
                if event == "cut":
                    d["air"].append(dict(ts_ms=t*1000, state="NICE_BOAT", speaker="", scene_seq=i))
                elif event in ("cleared", "drop"):
                    reason = "nice_boat:fuse" if event == "cleared" else "tts:rejected"
                    d["ack"].append(dict(seq=i, ts_ms=t*1000, status="dropped", reason=reason))
                elif event == "pop":
                    d["ack"].append(pop(i, t))
                else:
                    row = dict(ts_ms=t*1000, state="LIVE", speaker="", scene_seq=i)
                    if event == "air":
                        row["dur_ms"] = 1000
                    d["air"].append(row)
                if event in ("cut", "cleared"):
                    last = None
                elif event != "drop":
                    gaps += last in ("pop", "air")
                    lines += 1
                    missing += event == "unknown"
                    last = event
            d["ack"].reverse()
            w = A.window(d, 100, 150)
            evidence = "partial" if missing else "unavailable" if last is None else "observed"
            self.assertEqual((w["lines"], w["evidence"], w["sil_ge8"]), (lines, evidence, gaps), events)
            m = W.snapshot(150, d)
            self.assertEqual(m["open_gap_s"] is None, last in (None, "unknown"), events)
            self.assertFalse(W.decide(150, dict(m, stale_pid=1, spool_files=0), {}, False)[1], events)

    def test_cut_invalidates_nominal_tail_and_trial(self):
        d = underflow()
        d["ack"][1] = pop(2, 108, 100)
        d["air"] = [dict(ts_ms=109000, state="NICE_BOAT", speaker="", scene_seq=9)]
        d["mimi"] = [dict(scene_seq=9, audited_ts_ms=109500, dur_ms=1000)]
        self.assertEqual(W.snapshot(109, d)["cause"], "autonomy")  # exclusive upper bound
        self.assertIsNone(W.snapshot(110, d)["cause"])
        self.assertEqual(A.window(d, 100, 110)["fact"], {})
        self.assertEqual(A.window(d, 109, 110)["evidence"], "unavailable")
        self.assertFalse(W.tick(110, d, {}, False)["actions"])
        d["loop"].append(dict(ev="line", ts_ms=115000, seq=3))
        d["ack"].extend([pop(3, 120), pop(4, 130)])
        self.assertEqual(A.gaps(A.scenes(d), 109, 140), [(9, 121, 130, 4)])
        self.assertEqual(W.snapshot(140, d)["open_gap_s"], 9)
        for cause in ("autonomy", "stopped"):
            st = {"trial": dict(at=105, cause=cause)}
            self.assertEqual(W.review(410, st, d)["result"], "unconfirmed")
        # Same millisecond: keep the pop, but it cannot establish continuity.
        d["air"][0]["ts_ms"] = 108000
        self.assertEqual(len(A.scenes(d)), 4)
        self.assertEqual(A.gaps(A.scenes(d), 90, 140), [(9, 121, 130, 4)])
        d["air"][0]["speaker"] = "mc"
        self.assertEqual(W.snapshot(110, d)["cause"], "autonomy")

    def test_rotation_and_late_audit(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "manzai_ack.jsonl"
            (Path(str(p) + ".1")).write_text(json.dumps(pop(1, 100)) + "\n")
            p.write_text(json.dumps(pop(1, 100)) + "\n" + json.dumps(pop(2, 109.2)) + "\n{")
            d = A.load(90, 120, work=tmp)
        self.assertEqual(A.scenes(d), [(100, 101, 1), (109.2, 110.2, 2)])
        self.assertEqual(A.window(d, 90, 120)["sil_ge8"], 1)
        d["air"] = [{"ts_ms": 108000, "scene_seq": 7}, {"ts_ms": 109200, "scene_seq": 8}]
        d["mimi"] = [{"audited_ts_ms": 119000, "scene_seq": 7, "dur_ms": 3000}]
        self.assertEqual(A.scenes(d, 112)[1], (108, None, None))
        self.assertEqual(A.window(d, 90, 112)["evidence"], "partial")
        self.assertEqual(A.scenes(d, 120)[1], (108, 111, None))
        self.assertEqual(A.gaps(A.scenes(d), 90, 120), [(7, 101, 108, None)])
        self.assertEqual(A.window(d, 90, 120)["sil_ge8"], 0)
        d.update(air=[], ack=[])
        self.assertEqual(A.window(d, 90, 120)["evidence"], "unavailable")
        self.assertEqual(W.snapshot(120, d)["evidence"], "unavailable")

    def test_no_future_leak_or_fake_latency(self):
        d = underflow()
        d["ack"][1]["ts_ms"] = 111000
        self.assertEqual(A.scenes(d, 110), [(100, 101, 1)])
        self.assertIsNone(W.snapshot(110, d)["cause"])
        self.assertIsNone(A.window(d, 90, 120)["gen_air_p50"])
        d["loop"][0]["published_ms"] = 105500
        self.assertEqual(A.window(d, 90, 120)["gen_air_p50"], 2.5)
        self.assertEqual(A.window(d, 90, 108)["sil_ge5"], 0)

    def test_three_distinct_phases_and_not_music_silence(self):
        d = underflow()
        d["ack"].append(dict(seq=2, status="queued", ts_ms=106000))
        d["timing"] = [dict(seq=2, ev=k, ts_ms=t, spool_written_ms=1)
                       for k, t in [("picked", 100000), ("synth_start", 101000), ("synth_end", 105990)]]
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "prep"
            p.write_text("".join(f"[prep_stage] seq=2 air_id=7 phase={name} elapsed_ms={ms}\n" for name, ms in
                                 [("audio_ready", 1300), ("subtitle_start", 1400), ("jp_subtitle_ready", 4100),
                                  ("en_subtitle_ready", 4250), ("prep_ready", 4251)])
                         + "[house_band] preparation seq=2 mixed_frames=30\n")
            r = A.trace_gap(d, 101, 108, 2, A.preparation({2}, p))
        self.assertEqual((r["audio_ms"], r["jp_subtitle_ms"], r["en_subtitle_ms"], r["bridge_frames"]),
                         (1300, 2700, 150, 30))
        self.assertEqual(r["queued_to_pop_s"], 2)
        self.assertIsNone(r["published_s"])

    def test_sheep_cover_neither_fakes_nor_hides_a_script_ack(self):
        d = underflow()
        d["air"] = [dict(ts_ms=t, state="LIVE", source="sheep_cover", speaker="黒羊", dur_ms=5000)
                    for t in [113000, 119000]]
        def action(at):
            m = W.snapshot(at, d)
            m.update(spool_files=0, stale_pid=9)
            return W.decide(at, m, {}, False)[1]
        self.assertIsNone(action(183.999))
        self.assertEqual(action(184), "restart_manzai_loop")
        d["air"][0]["source"] = "other"
        self.assertIsNone(action(184))
        d["air"][0]["source"] = "sheep_cover"
        d["air"][0].pop("dur_ms")
        self.assertIsNone(action(184))
        d["air"].pop(0)
        d["ack"].clear()
        self.assertIsNone(action(184))

    def test_non_supply_causes(self):
        for fields in [dict(reply_ms=100010), dict(day=False), dict(standin=True),
                       dict(who="maru3", simmer=0), dict(ev="house_band"), dict(ev="mc")]:
            d = underflow()
            d["loop"][0].update(fields)
            self.assertIsNone(W.tick(110, d, {}, False)["metrics"]["cause"])
        for j in [dict(ev="line_failed"), dict(ev="air_lost")]:
            d = underflow()
            d["loop"].append(dict(j, ts_ms=104000))
            self.assertFalse(W.tick(110, d, {}, False)["actions"])
        d = underflow()
        d["ack"].append(dict(seq=3, status="dropped", reason="tts:kokoro_timeout", ts_ms=104000))
        self.assertFalse(W.tick(110, d, {}, False)["actions"])
        before = dict(min=10, lines=80, sil_ge8=0, max_sil_s=0, drops_n=0, rejects_n=0)
        self.assertFalse(V.judge(before, dict(before, lines=10, sil_ge8=6, max_sil_s=35))[0])

    def test_finite_policy(self):
        # Cross all actionable boundaries. Mutate no files and signal no processes.
        for observed, off, cooling, pending, heartbeat, confirmed, gap, age, spool in itertools.product(
                *([(False, True)] * 6), (0, 59.999, 60), (None, 0, 59.999, 60), (None, 0, 1)):
            m = W.snapshot(110, underflow())
            m.update(evidence="observed" if observed else "unavailable", open_gap_s=gap, cause=None,
                     loop_age_s=age, last_ack=confirmed, sender_pending=pending, stale_pid=9 if heartbeat else None, spool_files=spool)
            action = W.decide(110, m, {"last_r2": 100} if cooling else {}, off)[1]
            ok = observed and confirmed and not (off or cooling or pending) and heartbeat and gap == age == 60 and spool == 0
            self.assertEqual(action, "restart_manzai_loop" if ok else None)
        for cause, level, off, manual, cooling, lost, known in itertools.product(
                (None, "autonomy", "simmer"), range(4), *([(False, True)] * 5)):
            m = W.snapshot(110, underflow())
            m.update(cause=cause, simmer=level, cap_busy=manual, air_lost_5m=int(lost),
                     evidence="observed" if known else "unavailable")
            action = W.decide(110, m, {"last_r1": 100} if cooling else {}, off)[1]
            ok = (known and not (off or manual or cooling or lost)
                  and (cause == "autonomy" or cause == "simmer" and level >= 2))
            self.assertEqual(action, "simmer_cap" if ok else None)

    def test_pid_is_not_recovery(self):
        for loop_ok, ack_ok in itertools.product((False, True), repeat=2):
            st = {}
            W.remember(110, st, "restart_manzai_loop", {})
            d = {"loop": [dict(ts_ms=122000, ev="line", seq=2)] if loop_ok else [],
                 "ack": [pop(2, 130)] if ack_ok else []}
            self.assertIsNone(W.review(169, st, d))
            self.assertEqual(W.review(170, st, d)["result"],
                             "resumed" if loop_ok and ack_ok else "unconfirmed")
            self.assertNotIn("trial", st)

    def test_cycle(self):
        for used, missed in itertools.product((False, True), repeat=2):
            st = {}
            self.assertEqual(W.tick(110, underflow(), st, False)["actions"][0]["action"], "simmer_cap")
            self.assertFalse(W.tick(120, underflow(), st, False)["actions"])
            quiet = {"ack": [pop(3, 175, 6)], "loop": [{"ts_ms": 175000}]}
            self.assertEqual(W.tick(180, quiet, st, False)["event"], "clear")
            later = underflow(410)
            later["loop"][0]["overlap_ms"] = 400 if used else 0
            if not missed:
                later["ack"].insert(1, pop(4, 402, 5))
            rec = W.tick(410, later, st, False)
            self.assertEqual(rec["review"]["result"],
                             "unconfirmed" if not used else "not_fewer" if missed else "fewer")
            self.assertNotIn("trial", st)
            self.assertFalse(W.tick(709, underflow(709), st, False)["actions"])
            self.assertTrue(W.tick(710, underflow(710), st, False)["actions"])
        st = {}
        W.tick(110, underflow(), st, False)
        self.assertEqual(W.tick(410, {"ack": [], "loop": []}, st, False)["review"]["result"], "unconfirmed")


class EntryTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.w = Path(tmp.name)
        ctx = contextlib.ExitStack()
        self.addCleanup(ctx.close)
        ctx.enter_context(mock.patch.multiple(W, W=self.w, STATE=self.w/"state", LOG=self.w/"log",
                                              OFF=self.w/"off", DIAG_OFF=self.w/"diag"))
        ctx.enter_context(mock.patch.multiple(A, W=str(self.w), PREP_LOG=self.w/"prep"))
        ctx.enter_context(mock.patch.multiple(G, STATE=self.w/"guard", LOG=self.w/"history",
                                              SC_OFF=self.w/"manual", LEDGER=self.w/"ledger"))
        ctx.enter_context(mock.patch.object(W.subprocess, "run", side_effect=AssertionError("no subprocess")))
        ctx.enter_context(mock.patch.object(Path, "home", return_value=self.w))
        ctx.enter_context(mock.patch.dict(os.environ, {"NIGHT_SLEEP": "0"}))
        ctx.enter_context(contextlib.redirect_stdout(io.StringIO()))

    def save(self, data):
        for k, rows in data.items():
            (self.w/A.SRC[k][-1]).write_text("".join(json.dumps(j)+"\n" for j in rows))

    def show(self):
        a = M.build_args(["--work", str(self.w), "--talk-mode", "topic", "--no-mc", "--no-detect-model"])
        M.apply_cast(a)
        return M.Show(a)

    def test_launch_and_expiry(self):
        show = self.show()
        self.save(underflow())
        with mock.patch.object(time, "time", return_value=110):
            W.main()
            live = json.loads(W.LOG.read_text())
            self.assertEqual(live["actions"][0]["action"], W.tick(110, underflow(), {}, False)["actions"][0]["action"])
            self.assertTrue(show.simmer.supply_relief())
            self.assertIsNone(show.simmer.cap_level())
        with mock.patch.object(time, "time", return_value=410):
            self.assertFalse(show.simmer.supply_relief())

    def test_terminal_recheck_and_cue(self):
        show = self.show()
        show.voice.on = False
        show.en_on = lambda: True
        show._collect_measured_facts = lambda: ([], 0)
        show._accept_ja = lambda k, text: (text, "")
        show.gen_with_filler = lambda *a: dict(text="こんにちは", direct_ja="こんにちは", brain=show.brains["robo"],
            tok_s_src="autonomy", ttft_ms=500, tok_s=2, gen_ms=7200, pause_ms=10, standin=False)
        W.replace(self.w/"simmer_cap.json", {"set_by":"air_watch","cause":"autonomy",
                  "until_ts_ms": int((time.time()+120)*1000)})
        for mode in ("late", "active", "night", "unknown", "early", "disabled"):
            q = show.spool._last_seq or 1
            show.spool._last_seq = q
            show.last_seq = [q]
            show.seq_meta[q] = (time.monotonic(), show.round)
            show._active_pulse_sync = mock.Mock(active=mode=="active")
            show.night_sleep_on = lambda: mode == "night"
            if mode == "disabled":
                (self.w/"manzai_lag_fix.off").touch()
            # The ACK arrives *during* the translation, after the queue was sampled.
            def translation(text):
                time.sleep(.02)
                if mode != "unknown":
                    with show.spool.ack_path.open("a") as log:
                        print(json.dumps(pop(q, time.time()-(0 if mode=="early" else 4))), file=log)
                return "hello"
            show._translate_mc_en = translation
            self.assertTrue(show.air_llm("robo", "boke", "test"))
            line = next(j for j in map(json.loads,show.log_path.read_text().splitlines())
                        if j.get("seq") == show.spool._last_seq)
            self.assertEqual(line["overlap_ms"], 10 if mode == "late" else 0, mode)

    def test_simmer_only_when_generation_overran(self):
        self.show()
        d = underflow()
        d["loop"][0].update(who="maru3", tok_s_src="llama_timings", simmer=2, reply_ms=100500)
        self.assertIsNone(W.snapshot(110, d)["cause"])
        d["loop"][0].update(reply_ms=102000)
        self.save(d)
        W.replace(self.w/"simmer_state.json", {"level":2})
        with mock.patch.object(time, "time", return_value=110):
            W.main()
            self.assertEqual(M.sg.SimmerGovernor(self.w).cap_level(), 1)
            self.assertFalse(M.sg.SimmerGovernor(self.w).supply_relief())

    def test_live_stall_and_missing(self):
        self.show()
        self.save({"ack": [pop(1, 100)], "loop": [dict(ts_ms=101000)]})
        with mock.patch.object(time, "time", return_value=162), mock.patch.object(
                W, "restart_manzai_loop", return_value="simulated") as restart:
            W.main()
            restart.assert_not_called()
            (self.w/"manzai_inject_alive").write_text('{"ts_ms":100500,"pid":99}')
            W.OFF.touch()
            W.main()
            restart.assert_not_called()
            W.OFF.unlink()
            W.main()
            W.main()
            restart.assert_called_once_with(99)

    def test_same_line_and_original_pause_after_expiry(self):
        show = self.show()
        show.voice.on = False
        show.en_on = lambda: True
        show._collect_measured_facts = lambda: ([], 0)
        show._accept_ja = lambda k, text: (text, "")
        show._translate_mc_en = lambda text: time.sleep(.03) or "hello"
        show.gen_with_filler = lambda *a: dict(text="こんにちは", direct_ja="こんにちは", brain=show.brains["robo"],
            tok_s_src="autonomy", ttft_ms=500, tok_s=2, gen_ms=7200, pause_ms=20, standin=False)
        words = []
        original_sleep = time.sleep
        for enabled in (True, False):
            seq = show.spool._last_seq or 1
            show.spool._last_seq = seq
            show.spool.acks[seq] = pop(seq, time.time()-4)
            W.replace(self.w/"simmer_cap.json", {"set_by":"air_watch","cause":"autonomy",
                      "until_ts_ms": int((time.time() + (30 if enabled else -1)) * 1000)})
            waits = []
            with mock.patch.object(time, "sleep", side_effect=lambda t: (waits.append(t), original_sleep(t))[-1]):
                self.assertTrue(show.air_llm("robo", "boke", "test"))
            self.assertEqual(.02 in waits, not enabled)
            q = show.spool._last_seq
            obj = json.loads((show.spool.dir/f"{q:016d}.json").read_text())
            obj.pop("seq")
            words.append(obj)
            line = next(j for j in map(json.loads,show.log_path.read_text().splitlines()) if j.get("seq")==q)
            self.assertLessEqual(line["published_ms"], line["ts_ms"])
            self.assertEqual(line["overlap_ms"], 20 if enabled else 0)
        self.assertEqual(words[0], words[1])

    def test_one_slot_only(self):
        show = self.show()
        show._wait_one = lambda q: show.last_seq.remove(q)
        for n, active, band, expired, stale in itertools.product((3, 4), *([(False, True)]*4)):
            show._active_pulse_sync = mock.Mock(active=active)
            show.last_seq = list(range(1, n+1))
            show.seq_meta = {q: (time.monotonic() - (22 if stale else 0), show.round) for q in show.last_seq}
            show.inflight = {q: ("robo", "boke", "ボクや") for q in show.last_seq if not (q == 2 and band)}
            show.spool.acks[1] = {"status": "queued"}
            used = show._pace(supply=not expired)
            self.assertEqual(used, n == 3 and not (active or band or expired or stale))
            self.assertEqual(len(show.last_seq), 3 if used else 2)

    def test_t44_rollback_review_and_hold(self):
        st, actions = {}, []
        cur = dict(covered=True, draw_ev_h=0, fb_n=6, fb_ok=0)
        G.guard_ab(st, cur, 1000, actions)
        switch = self.w/G.SWITCHES["B"]
        self.assertTrue(switch.exists())
        with mock.patch.object(G, "window_metrics", side_effect=[
                dict(covered=True, robo_failed_h=10), dict(covered=True, robo_failed_h=11)]):
            G.selfcheck(st, 2000, actions)
        self.assertFalse(switch.exists())
        G.guard_ab(st, cur, 2001, actions)
        self.assertFalse(switch.exists())
        G.guard_ab(st, cur, 2000+G.HOLD_S, actions)
        self.assertTrue(switch.exists())

    def test_t44_and_deploy_share_switch_boundary(self):
        d = dict(ack=[pop(1, 5000), pop(2, 8898), pop(3, 8901, 10), pop(4, 9450)],
                 loop=[dict(ts_ms=5000000), dict(ts_ms=9450000)],
                 air=[dict(ts_ms=8902000, state="NICE_BOAT", speaker="")])
        W.replace(G.STATE, {"deploy_ts": 5000, "baseline": {}})
        for missing in (False, True):
            if missing:
                d["air"].append(dict(ts_ms=8901500, state="LIVE", speaker="mc"))
            self.save(d)
            with mock.patch.object(G, "guard_ab") as ab, mock.patch.object(G, "guard_c") as c, \
                    mock.patch.object(time, "time", return_value=9500):
                G.main()
                w = W.read(G.STATE)["current"]
                verdict, _, _, after, _ = V.evaluate(8900, d, A.coverage(work=self.w))
            self.assertEqual((ab.called, c.called, w["covered"]), (not missing,)*3)
            self.assertEqual(after["evidence"], "partial" if missing else "observed")
            self.assertEqual(verdict, "inconclusive" if missing else "not_worse")
            self.assertEqual(after["sil_ge5"], 0)

    def test_t44_live_and_manual_switch(self):
        now = 9200
        d = underflow(now)
        d["ack"].insert(0, pop(5, 5200))
        d["loop"].insert(0, {"ts_ms":5200000})
        self.save(d)
        W.replace(G.STATE, {"deploy_ts": 5000, "baseline": {"ge8_h":0}})
        with mock.patch.object(G, "guard_c") as remote, mock.patch.object(time, "time", return_value=now):
            G.main()
            cur = W.read(G.STATE)["current"]
            self.assertEqual((cur["ge5_h"],cur["ge8_h"]), (1,0))
            self.assertEqual(remote.call_args.args[1],cur)
            actions, st = [], {}
            G.guard_ab(st, dict(cur, ge8_h=40), now, actions)
            self.assertFalse(actions)
            G.guard_ab(st, dict(cur, fb_n=6, fb_ok=0), now, actions)
            switch = self.w/G.SWITCHES["B"]
            self.assertTrue(switch.exists())
            switch.write_text("manual")
            with mock.patch.object(G, "judge_rb", return_value=("false_rollback", {}, {})):
                G.selfcheck(st, now+1000, actions)
            self.assertEqual(switch.read_text(), "manual")


if __name__ == "__main__":
    unittest.main()
