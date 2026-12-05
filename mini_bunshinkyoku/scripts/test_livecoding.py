"""ライブコーディング実況（T-39）のテスト。外部への通信なし（ローカルの偽サーバーだけ）。

    python3 -m unittest test_livecoding
"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_loop as L  # noqa: E402
import manzai_selfportrait as sp  # noqa: E402
import test_manzai as TM  # noqa: E402
import yt_now_bridge as bridge  # noqa: E402
from test_selfportrait import LlamaServer, SAMPLE, read_events  # noqa: E402

FORBIDDEN_ON_AIR = ("关亡婆", "デ量")
MAC_SPEC_SVG = "\n".join(
    ['<svg viewBox="0 0 240 210">']
    + [(f'<{t} ' + " ".join(f'{k}="{v}"' for k, v in a.items()) + "/>") for t, a in sp.REF["maru3"]]
    + ["</svg>"])


def pc_spec_svg() -> str:
    out = ['<svg viewBox="0 0 200 330">']
    for t, a in sp.REF["robo"]:
        a = dict(a)
        xf = a.pop("transform", None)
        s = f"<{t} " + " ".join(f'{k}="{v}"' for k, v in a.items())
        if xf:
            s += f' transform="rotate({xf[0]} {xf[1]} {xf[2]}) rotate({xf[3]} {xf[4]} {xf[5]})"'
        out.append(s + "/>")
    return "\n".join(out + ["</svg>"])


class RotationTest(unittest.TestCase):
    def test_self_then_partner_then_free_alternating_mac_and_pc(self):
        r = sp.Rotation(rng=__import__("random").Random(1))
        got = [r.next() for _ in range(12)]
        self.assertEqual([s.drawer for s in got], ["maru3", "robo"] * 6)
        self.assertEqual([s.kind for s in got[:4]], ["self", "self", "partner", "partner"])
        self.assertEqual([s.kind for s in got[4:6]], ["textshow", "textshow"])
        self.assertTrue(all(s.kind == "free" for s in got[6:]))
        self.assertEqual(got[2].spec_key, "robo", "Mac draws PC from PC's sheet")
        self.assertEqual(got[2].viewbox, (200, 330))
        self.assertEqual(got[3].viewbox, (240, 210))
        self.assertEqual(got[4].title_ja, "確率占いの機械")
        self.assertEqual(got[4].label_ja(), "Macが書いた占い")
        self.assertEqual(got[5].label_en(), "a luck oracle, written by PC")
        frees = [s.title_en for s in got[6:]]
        self.assertEqual(len(set(frees)), len(frees), "no repeats inside a short run")
        # 6 per drawer, then the cycle starts again with the self-portrait
        self.assertEqual([s.kind for s in (r.next(), r.next())], ["self", "self"])

    def test_viewer_subject_takes_the_next_turn_without_eating_the_cycle(self):
        r = sp.Rotation()
        s = r.next(viewer="回転寿司")
        self.assertEqual((s.kind, s.drawer, s.title_ja, s.viewbox, s.spec_key), ("viewer", "maru3", "回転寿司", (240, 240), None))
        self.assertEqual(s.header_en, "viewer request", "the raw viewer text never goes to the header")
        self.assertEqual((r.next().kind, r.next().kind), ("self", "self"))

    def test_down_machine_is_skipped(self):
        r = sp.Rotation()
        self.assertEqual(r.next(down={"maru3"}).drawer, "robo")
        self.assertIsNone(r.next(down={"maru3", "robo"}))

    def test_pick_free_uses_the_model_choice_and_falls_back_on_garbage_or_repeats(self):
        r = sp.Rotation(rng=__import__("random").Random(1))
        # skip self+partner+textshow for both drawers
        for _ in range(6):
            r.next()
        s = r.next(pick_free=lambda k, rec: ("a sunflower", "ひまわり", "yellow is nice"))
        self.assertEqual((s.kind, s.drawer, s.title_en, s.title_ja), ("free", "maru3", "a sunflower", "ひまわり"))
        self.assertTrue(s.chosen)
        self.assertEqual(s.reason, "yellow is nice")
        self.assertEqual(s.label_ja(), "Macが描いたひまわり")
        self.assertEqual(s.label_en(), "sunflower, drawn by Mac")
        t, k = sp.mc_start(s, {"maru3": "Mac", "robo": "PC"})
        self.assertEqual(k, "llm", "model-chosen titles must go through the fuse")
        self.assertIn("ひまわり", t)
        # a repeat of the just-chosen subject falls back to the catalog
        s2 = r.next(pick_free=lambda k, rec: ("a sunflower", "ひまわり"))
        self.assertEqual(s2.drawer, "robo")
        self.assertFalse(s2.chosen)
        self.assertNotEqual((s2.title_en, s2.title_ja), ("a sunflower", "ひまわり"))
        self.assertIn((s2.title_en, s2.title_ja), sp.FREE_SUBJECTS)
        # garbage / missing chat → fallback, cycle still free
        s3 = r.next(pick_free=lambda k, rec: None)
        self.assertFalse(s3.chosen)
        self.assertIn((s3.title_en, s3.title_ja), sp.FREE_SUBJECTS)
        def boom(k, rec):
            raise RuntimeError("down")
        s4 = r.next(pick_free=boom)
        self.assertFalse(s4.chosen)
        # viewer still wins and does not call pick_free
        called = []
        s5 = r.next(viewer="回転寿司", pick_free=lambda k, rec: called.append(1) or ("a cat face", "ネコの顔"))
        self.assertEqual(s5.kind, "viewer")
        self.assertEqual(called, [])
        # self/partner still ignore pick_free once the cycle wraps
        r2 = sp.Rotation(rng=__import__("random").Random(1))
        first = r2.next(pick_free=lambda k, rec: ("a rocket", "ロケット"))
        self.assertEqual(first.kind, "self")
        self.assertFalse(first.chosen)

    def test_parse_choice_accepts_json_and_rejects_junk(self):
        self.assertEqual(
            sp.parse_choice('{"ja":"とけい","en":"alarm clock","reason":"I know the time."}'),
            ("alarm clock", "とけい", "I know the time."),
        )
        self.assertEqual(
            sp.parse_choice('```json\n{"ja":"ペンギン","en":"a penguin"}\n```'),
            ("a penguin", "ペンギン", ""),
        )
        self.assertIsNone(sp.parse_choice("sure, a duck"))
        self.assertIsNone(sp.parse_choice('{"ja":"自画像","en":"self-portrait"}'))
        self.assertIsNone(sp.parse_choice('{"ja":"相方のPC","en":"portrait of PC"}'))
        self.assertIsNone(sp.parse_choice('{"ja":"あ","en":"x"}'), "en too short")
        self.assertTrue(sp.choice_is_recent("an alarm clock", "目覚まし", [("alarm clock", "とけい")]))
        self.assertTrue(sp.choice_is_recent("flying fish", "とびうお", [("a flying fish", "とびうお")]))
        self.assertFalse(sp.choice_is_recent("a rocket", "ロケット", [("alarm clock", "とけい")]))
        prompt = sp.choose_system("maru3", [("alarm clock", "とけい")], "a self-portrait of Mac", "a rubber duck")
        self.assertIn("240x240", prompt)
        self.assertIn("You are Mac", prompt)
        self.assertIn("Do not repeat these recent subjects: alarm clock / とけい", prompt)
        self.assertNotIn("http://", prompt)
        for w in FORBIDDEN_ON_AIR:
            self.assertNotIn(w, prompt)
        # catalog free announce stays kind=mc
        t, k = sp.mc_start(sp.Subject.free("robo", "a penguin", "ペンギン"), {"maru3": "Mac", "robo": "PC"})
        self.assertEqual(k, "mc")


    def test_textshow_oracle_is_announced_as_llm_and_uses_wrote(self):
        s = sp.Subject.textshow("maru3")
        self.assertEqual(s.kind, "textshow")
        self.assertEqual(s.label_ja(), "Macが書いた占い")
        self.assertEqual(s.label_en(), "a luck oracle, written by Mac")
        t, k = sp.mc_start(s, {"maru3": "Mac", "robo": "PC"})
        self.assertEqual(k, "llm")
        self.assertIn("確率占いの機械", t)
        sys_t = s.system()
        self.assertIn("OUTPUT:", sys_t)
        self.assertIn("ワシ", sys_t)
        self.assertNotIn("http://", sys_t)
        for w in FORBIDDEN_ON_AIR:
            self.assertNotIn(w, t)
            self.assertNotIn(w, sys_t)
        self.assertEqual(sp.LiveBoard._what(s), "a text bit: Probability Oracle")
        rec = {"subject": s, "ok": True, "shapes": 0, "lines": 18, "score": None}
        t, k = sp.mc_end(rec, {"maru3": "Mac", "robo": "PC"})
        self.assertEqual(k, "mc")
        self.assertIn("書いた占い", t)
        self.assertIn("出来上がり", t)
        self.assertNotIn("図形", t)


class SubjectPromptTest(unittest.TestCase):
    def test_prompts(self):
        partner = sp.Subject.partner_portrait("maru3").system()
        self.assertIn("DRAW YOUR PARTNER PC", partner)
        self.assertIn('<svg viewBox="0 0 200 330">', partner)
        self.assertIn("YOUR PARTNER'S BODY", partner)
        self.assertIn("fan rim", partner)
        self.assertNotIn("MY BODY", partner)
        free = sp.Subject.free("robo", "a rubber duck", "アヒル").system()
        self.assertIn("DRAW a rubber duck", free)
        self.assertIn('<svg viewBox="0 0 240 240">', free)
        self.assertNotIn("MY BODY", free)
        self.assertEqual(sp.Subject.self_portrait("robo").system(), sp.system_for("robo"))
        self.assertIn("DRAW YOURSELF", sp.system_for("maru3"))
        for s in (partner, free, sp.Subject.viewer("maru3", "回転寿司").system()):
            self.assertNotIn("http://", s)
            self.assertNotIn("xmlns", s)
            self.assertNotIn("{", s.replace("{SPEC}", ""), "no unfilled template field")

    def test_free_subjects_are_plain(self):
        for en, ja in sp.FREE_SUBJECTS:
            self.assertTrue(en.isascii() and len(en) <= 32, en)
            for w in FORBIDDEN_ON_AIR:
                self.assertNotIn(w, ja)


class ScoreTest(unittest.TestCase):
    def test_exact_sheet_scores_full_and_drift_does_not(self):
        self.assertEqual(sp.score(MAC_SPEC_SVG.split("\n"), "maru3"), (12, 12))
        self.assertEqual(sp.score(pc_spec_svg().split("\n"), "robo"), (38, 38))
        moved = MAC_SPEC_SVG.replace('cx="86"', 'cx="96"').replace("#E2E6EC", "#FFFFFF")
        self.assertEqual(sp.score(moved.split("\n"), "maru3"), (10, 12))
        self.assertEqual(sp.score([], "robo"), (0, 38))

    def test_real_runs_from_t38(self):
        runs = Path("/workspace/t38_selfportrait/runs")
        if not runs.exists():
            self.skipTest("no T-38 runs on this machine")
        for f in (runs / "mac_1.svg", runs / "pc_1.svg"):
            k = "maru3" if f.name.startswith("mac") else "robo"
            m, t = sp.score(f.read_text(encoding="utf-8", errors="replace").splitlines(), k)
            self.assertEqual(m, t, f.name)


class LiveBoardTest(unittest.TestCase):
    def test_context_for_drawer_and_watcher(self):
        b = sp.LiveBoard()
        self.assertIn("about to start", b.context_en("maru3"))
        b.begin(sp.Subject.self_portrait("maru3"))
        for line in MAC_SPEC_SVG.split("\n")[:4] + ["<!-- my big round body -->"]:
            b.add_line(line)
        me, other = b.context_en("maru3"), b.context_en("robo")
        self.assertIn("Mac is drawing a self-portrait of Mac", me)
        self.assertIn("3 of 12 shapes", me)
        self.assertIn("<!-- my big round body -->", me)
        self.assertIn("You are the one drawing", me)
        self.assertIn("You are watching Mac draw", other)
        self.assertEqual(len([x for x in me.split("\n") if x.startswith("<")]), sp.LiveBoard.TAIL)
        self.assertEqual(b.drawer(), "maru3")
        last = b.end(True, MAC_SPEC_SVG.split("\n"))
        self.assertEqual(last["score"], (12, 12))
        self.assertIsNone(b.drawer())
        after = b.context_en("robo")
        self.assertIn("just finished", after)
        self.assertIn("12 of 12 shapes match", after)
        evs = b.pop_events()
        self.assertEqual([e for e, _ in evs], ["start", "end"])
        self.assertEqual(b.pop_events(), [])

    def test_free_progress_has_no_reference(self):
        b = sp.LiveBoard()
        b.begin(sp.Subject.free("robo", "a penguin", "ペンギン"))
        b.add_line('<circle cx="120" cy="120" r="80" fill="#111111"/>')
        self.assertIn("1 shapes drawn so far", b.context_en("maru3"))
        self.assertIsNone(b.end(True, [])["score"])

    def test_mc_lines(self):
        names = {"maru3": "Mac", "robo": "PC"}
        t, k = sp.mc_start(sp.Subject.partner_portrait("robo"), names)
        self.assertEqual((t, k), ("続いては、PCが相方のMacを描きます。", "mc"))
        t, k = sp.mc_start(sp.Subject.viewer("maru3", "回転寿司"), names)
        self.assertEqual(k, "llm", "viewer text on air goes through the fuse")
        self.assertIn("回転寿司", t)
        t, _ = sp.mc_end({"subject": sp.Subject.self_portrait("robo"), "shapes": 38, "score": (30, 38), "ok": True}, names)
        self.assertTrue(t.startswith("PCが描いたPCが描き上がりました。"), t)
        self.assertIn("38個中30個", t)
        t, _ = sp.mc_end({"subject": sp.Subject.partner_portrait("maru3"), "shapes": 38, "score": (38, 38), "ok": True}, names)
        self.assertTrue(t.startswith("Macが描いたPCが描き上がりました。"), t)
        t, _ = sp.mc_end({"subject": sp.Subject.free("robo", "a penguin", "ペンギン"), "shapes": 9, "score": None, "ok": True}, names)
        self.assertTrue(t.startswith("PCが描いたペンギンが描き上がりました。"), t)
        self.assertIn("9個", t)
        self.assertEqual(sp.Subject.partner_portrait("maru3").label_en(), "PC, drawn by Mac")
        self.assertEqual(sp.Subject.self_portrait("maru3").label_ja(), "Macが描いたMac")
        self.assertEqual(sp.Subject.free("maru3", "a rubber duck", "アヒルのおもちゃ").label_ja(), "Macが描いたアヒル")
        for s in (t, L.LC_INTRO, sp.mc_viewer_subject("x")):
            for w in FORBIDDEN_ON_AIR:
                self.assertNotIn(w, s)

    def test_highlights_prefer_remarks_and_cap(self):
        lines = (
            ['<svg viewBox="0 0 240 210">']
            + [f'<circle cx="{i}" cy="10" r="2" fill="#111111"/>' for i in range(8)]
            + ["<!-- first note -->", '<rect x="1" y="2" width="3" height="4" fill="#ABCDEF"/>',
               "<!-- second note -->", "</svg>"]
        )
        h = sp.highlights(lines, n=4)
        self.assertEqual(len(h), 4)
        self.assertIn("<!-- first note -->", h)
        self.assertIn("<!-- second note -->", h)
        self.assertIn('<rect x="1" y="2" width="3" height="4" fill="#ABCDEF"/>', h)
        self.assertNotIn('<circle cx="0" cy="10" r="2" fill="#111111"/>', h, "early shapes are dropped first")
        # remarks and the filler shapes stay in the order they were drawn
        self.assertLess(h.index("<!-- first note -->"), h.index("<!-- second note -->"))
        self.assertTrue(all(len(x) <= 90 for x in h))
        long = "<!-- " + ("x" * 120) + " -->"
        self.assertTrue(sp.highlights([long], n=1)[0].endswith("…"))
        self.assertEqual(sp.highlights([], n=4), [])

    def test_watcher_sees_partners_previous_and_own_last_finished(self):
        """T-40: 待っている側は、いまの絵に加えて、相方の前回と自分の前回をネタにできる。"""
        b = sp.LiveBoard()
        # Mac finishes a self-portrait
        b.begin(sp.Subject.self_portrait("maru3"))
        mac_lines = MAC_SPEC_SVG.split("\n")[:5] + ["<!-- my big round body -->"]
        for line in mac_lines:
            b.add_line(line)
        b.end(True, mac_lines)
        # PC finishes a free duck
        duck = ['<svg viewBox="0 0 240 240">', "<!-- beak. it is orange. trust me -->",
                '<ellipse cx="205" cy="95" rx="18" ry="8" fill="#F97316"/>']
        b.begin(sp.Subject.free("robo", "a rubber duck", "アヒルのおもちゃ"))
        for line in duck:
            b.add_line(line)
        b.end(True, duck)
        # PC starts drawing Mac (partner portrait). Mac is waiting.
        b.begin(sp.Subject.partner_portrait("robo"))
        b.add_line('<svg viewBox="0 0 240 210">')
        b.add_line("<!-- tiny feet first -->")
        watcher, drawer = b.context_en("maru3"), b.context_en("robo")
        # (a) what the partner is drawing now
        self.assertIn("PC is drawing a portrait of Mac", watcher)
        self.assertIn("<!-- tiny feet first -->", watcher)
        self.assertIn("You are watching PC draw", watcher)
        # (b) the partner's previous finished drawing
        self.assertIn("PC's previous picture: a rubber duck", watcher)
        self.assertIn("<!-- beak. it is orange. trust me -->", watcher)
        # (c) the watcher's own last finished drawing, with the score
        self.assertIn("Your previous picture: a self-portrait of Mac", watcher)
        self.assertIn("match the sheet", watcher)
        self.assertIn("<!-- my big round body -->", watcher)
        self.assertIn("EARLIER", watcher)
        self.assertIn("compare, brag, or get back", watcher)
        # drawer gets only a one-line note of their own previous (no highlight dump)
        self.assertIn("Your previous picture: a rubber duck", drawer)
        self.assertNotIn("<!-- beak. it is orange. trust me -->", drawer)
        self.assertNotIn("EARLIER", drawer)
        self.assertNotIn("self-portrait of Mac", drawer, "the drawer is not handed the partner's last picture")
        # compact: at most HIGHLIGHTS lines of code/remarks per past drawing in the watcher prompt
        earlier = watcher.split("EARLIER", 1)[1]
        past_code = [x for x in earlier.splitlines() if x.startswith("<") or x.startswith("<!--")]
        self.assertLessEqual(len(past_code), 2 * sp.LiveBoard.HIGHLIGHTS, past_code)
        for w in FORBIDDEN_ON_AIR:
            self.assertNotIn(w, watcher)
            self.assertNotIn(w, drawer)
        # a fresh board (loop restart) has no memory
        fresh = sp.LiveBoard()
        fresh.begin(sp.Subject.self_portrait("robo"))
        fresh.add_line('<svg viewBox="0 0 200 330">')
        self.assertNotIn("EARLIER", fresh.context_en("maru3"))
        self.assertNotIn("Your previous picture", fresh.context_en("robo"))

    def test_just_finished_does_not_repeat_itself_in_earlier(self):
        b = sp.LiveBoard()
        mac_lines = MAC_SPEC_SVG.split("\n") + ["<!-- chin light -->"]
        b.begin(sp.Subject.self_portrait("maru3"))
        for line in mac_lines:
            b.add_line(line)
        last = b.end(True, mac_lines)
        self.assertEqual(last["score"], (12, 12))
        self.assertIn("<!-- chin light -->", last["highlights"])
        after = b.context_en("robo")
        self.assertIn("just finished", after)
        self.assertIn("12 of 12 shapes match", after)
        self.assertIn("Key lines:", after)
        self.assertNotIn("EARLIER", after, "the just-finished picture is not also listed as earlier")
        # the drawer of the just-finished picture also doesn't see it twice
        mine = b.context_en("maru3")
        self.assertNotIn("EARLIER", mine)
        self.assertEqual(mine.count("self-portrait of Mac"), 1)


def lc_show(work: Path, robo_url: str, maru_url: str, *extra) -> L.Show:
    a = L.build_args(["--work", str(work), "--talk-mode", "livecoding", "--robo-url", robo_url, "--maru3-url", maru_url,
                      "--no-detect-model", *extra])
    L.apply_cast(a)
    return L.Show(a)


class ModeTest(unittest.TestCase):
    def test_default_is_livecoding_and_off_switches_fall_back_to_topics(self):
        with tempfile.TemporaryDirectory() as d:
            a = L.build_args(["--work", d, "--no-detect-model"])
            self.assertEqual((a.talk_mode, a.drawing_gap), ("livecoding", 10.0))
            show = L.Show(a, brains={k: L.Brain(k, "http://127.0.0.1:9/v1", "m", n) for k, n in (("robo", "PC"), ("maru3", "Mac"))})
            self.assertTrue(show.livecoding_on())
            (Path(d) / "selfportrait.off").write_text("")
            self.assertFalse(show.livecoding_on(), "<work>/selfportrait.off brings the topic manzai back")
            a0 = L.build_args(["--work", d, "--no-detect-model", "--selfportrait-every", "0"])
            (Path(d) / "selfportrait.off").unlink()
            self.assertFalse(L.Show(a0, brains=show.brains).livecoding_on())
            at = L.build_args(["--work", d, "--no-detect-model", "--talk-mode", "topic"])
            self.assertFalse(L.Show(at, brains=show.brains).livecoding_on())

    def test_prompt_swaps_the_topic_for_the_drawing(self):
        with tempfile.TemporaryDirectory() as d:
            show = lc_show(Path(d), "http://127.0.0.1:9/v1", "http://127.0.0.1:9/v1")
            show.board.begin(sp.Subject.self_portrait("robo"))
            show.board.add_line('<svg viewBox="0 0 200 330">')
            show.board.add_line("<!-- fan first, obviously -->")
            sys_d, user_d = show.prompt_for("robo", "drawer", "x")
            sys_w, user_w = show.prompt_for("maru3", "watcher", "x")
            self.assertNotIn("The topic is", user_d)
            self.assertIn("LIVE CODING", user_d)
            self.assertIn("<!-- fan first, obviously -->", user_w)
            self.assertIn("You are the one drawing", user_d)
            self.assertIn("You are watching PC draw", user_w)
            self.assertIn(L.ROLE_HINT_EN["drawer"], sys_d)
            self.assertIn(L.ROLE_HINT_EN["watcher"], sys_w)
            self.assertIn(L.EDGY_ROLE_EN["tsukkomi"], sys_w)
            self.assertIn(L.RULES_EN, sys_d, "same output rules (one English sentence) as before")
            # the combo opening (role None) keeps its topic
            _, u0 = show.prompt_for("robo", None, "コンビ名")
            self.assertIn("The topic is 「コンビ名」", u0)


class WorkerTest(unittest.TestCase):
    def test_draws_continuously_alternating_and_stops_on_the_off_switch(self):
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            srv = LlamaServer(SAMPLE)
            try:
                a = L.build_args(["--work", d, "--talk-mode", "livecoding", "--drawing-first", "0", "--drawing-gap", "0.05",
                                  "--no-detect-model"])
                show = L.Show(a, brains={"robo": L.Brain("robo", srv.url, "m", "PC"),
                                         "maru3": L.Brain("maru3", srv.url, "m", "Mac")})
                for b in show.brains.values():
                    b.gate.grace = 0
                t0 = time.monotonic()
                show.maybe_livecoding()
                self.assertLess(time.monotonic() - t0, 0.5, "the manzai loop is not blocked")
                th = show._lc_thread
                show.maybe_livecoding()
                self.assertIs(show._lc_thread, th, "one drawing thread")
                deadline = time.monotonic() + 15
                while time.monotonic() < deadline:
                    p = work / "selfportrait" / "events.jsonl"
                    if p.exists() and len([e for e in read_events(work) if e["t"] == "end"]) >= 4:
                        break
                    time.sleep(0.05)
                (work / "selfportrait.off").write_text("")
                th.join(10)
                self.assertFalse(th.is_alive(), "the off switch ends the drawing thread")
            finally:
                srv.close()
            starts = [e for e in read_events(work) if e["t"] == "start"]
            self.assertGreaterEqual(len(starts), 4)
            self.assertEqual([e["who"] for e in starts[:4]], ["Mac", "PC", "Mac", "PC"])
            self.assertEqual([e["vb"] for e in starts[:4]], ["240 210", "200 330", "200 330", "240 210"])
            self.assertEqual([e["subject"] for e in starts[:4]],
                             ["self-portrait", "self-portrait", "portrait of PC", "portrait of Mac"])
            logs = [json.loads(x) for x in (work / "manzai_loop.log.jsonl").read_text().splitlines()]
            sps = [x for x in logs if x["ev"] == "selfportrait"]
            self.assertGreaterEqual(len(sps), 4)
            self.assertEqual(sps[0]["score"], [2, 12], "SAMPLE has two of Mac's sheet shapes")
            kinds = [e for e, _ in show.board.pop_events()]
            self.assertEqual(kinds[:4], ["start", "end", "start", "end"])


class LiveCodingRoundTest(unittest.TestCase):
    def _run(self, drop_text: str | None):
        robo = TM.MockLlama(TM.ROBO_LINES, TM.DECISION, 28.0)
        maru = TM.MockLlama(TM.MARU_LINES, TM.DECISION, 42.0)
        TM.JA_POOL["PC"], TM.JA_POOL["Mac"] = list(TM.ROBO_LINES), list(TM.MARU_LINES)
        d = tempfile.mkdtemp()
        work = Path(d)
        bridge.write_inject_atomic(work, "お題：回転寿司", "t1", ts_ms=1)
        bridge.write_inject_atomic(work, "PCがんばれ", "t2", ts_ms=2)
        air = TM.FakeAir(work, drop_text=drop_text)
        air.start()
        show = lc_show(work, robo.url, maru.url, "--rounds", "1", "--lines-per-round", "4", "--decide-lines", "2",
                       "--ahead", "1", "--filler-after", "30", "--air-timeout", "10", "--drain", "--inject")
        show.maybe_livecoding = lambda: None  # 絵のスレッドは別のテスト。ここは板の様子だけ置く
        show.board.begin(sp.Subject.self_portrait("maru3"))
        for line in MAC_SPEC_SVG.split("\n")[:3]:
            show.board.add_line(line)
        try:
            show.run(rounds=1)
            # 視聴者のお題の行の返事を拾う（ラウンドの次の頭でやることを一回だけ）
            deadline = time.monotonic() + 5
            while show._viewer_pending and time.monotonic() < deadline:
                show.lc_tick("x")
                time.sleep(0.05)
        finally:
            air.stop = True
            air.join(2)
            robo.close()
            maru.close()
        return show, air, robo, maru

    def test_round_talks_about_the_drawing_and_a_viewer_topic_becomes_the_next_subject(self):
        show, air, robo, maru = self._run(None)
        mcs = [o for o in air.seen if o["role"] == "mc"]
        texts = [o["text"] for o in mcs]
        self.assertFalse(any("お題は「" in t for t in texts), texts)
        self.assertIn(L.LC_INTRO, texts)
        self.assertTrue(any(t.startswith("続いては、Macが自分の姿をコードで描きます。") for t in texts), texts)
        vs = [o for o in mcs if "次の絵のお題にします" in o["text"]]
        self.assertTrue(vs and vs[0]["kind"] == "llm" and "回転寿司" in vs[0]["text"], texts)
        self.assertTrue(any("宛てのコメントです" in t for t in texts), "plain comments are still read")
        self.assertEqual(list(show._viewer_subjects), ["回転寿司"])
        talk = [o for o in air.seen if o["round"] == 1 and o["role"] in ("robo", "maru3")]
        self.assertEqual([o["role"] for o in talk], ["maru3", "robo", "maru3", "robo"], "the drawer (Mac) leads")
        self.assertTrue(all(o["topic"].startswith("ライブコーディング") for o in talk))
        for m, me in ((maru, "drawer"), (robo, "watcher")):
            turns = [p for p in m.prompts if "write the next line only" in p["messages"][1]["content"]
                     and "The topic is 「コンビ名" not in p["messages"][1]["content"]]
            self.assertTrue(turns)
            for p in turns:
                u = p["messages"][1]["content"]
                self.assertNotIn("The topic is", u)
                self.assertIn("LIVE CODING", u)
                self.assertIn("2 of 12 shapes", u)
                self.assertIn("You are the one drawing" if me == "drawer" else "You are watching Mac draw", u)
        self.assertFalse(any("お題のくじ" in p["messages"][1]["content"] for m in (robo, maru) for p in m.prompts),
                         "no topic generation calls in live-coding mode")
        for o in air.seen:
            for w in FORBIDDEN_ON_AIR:
                self.assertNotIn(w, o["text"])

    def test_a_viewer_topic_that_is_dropped_by_the_fuse_is_never_drawn(self):
        show, air, _, _ = self._run("回転寿司")
        self.assertEqual(list(show._viewer_subjects), [])
        logs = [json.loads(x) for x in (show.work / "manzai_loop.log.jsonl").read_text().splitlines()]
        rej = [x for x in logs if x["ev"] == "lc_viewer_subject"]
        self.assertEqual([(x["ok"], x.get("status")) for x in rej], [(False, "dropped")])


if __name__ == "__main__":
    unittest.main()
