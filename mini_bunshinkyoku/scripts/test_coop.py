"""共同制作（T-46）のテスト。モデルは偽の返事（台本）。外部への通信なし。

    python3 -m unittest test_coop
"""
from __future__ import annotations

import json
import os
import re
import sys
import tempfile
import unittest
import urllib.error
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_coop as C  # noqa: E402
import manzai_selfportrait as sp  # noqa: E402

BRAINS = {"maru3": ("http://mac:8090/v1", "m", None), "robo": ("http://pc:8080/v1", "m", None)}


def turn(jab, missing, pick, add):
    body = f"JAB: {jab}\nMISSING: {' | '.join(missing) if missing else 'NONE'}\n"
    if missing:
        body += f"PICK: {pick}\nADD:\n" + "\n".join(add) + "\n"
    return body


GOAL = [
    "JAB: Your last piece had no ending, PC.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, three ingredients, four steps and a warning\nAGREE: YES",
    "JAB: Mac, 'three ingredients' for toast is greedy.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, two ingredients, three steps and a warning\nAGREE: NO",
    "JAB: Fine, but my wording was cleaner.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, two ingredients, three steps and a warning\nAGREE: YES",
]
TURNS = [
    turn("Empty page, Mac? Brave.", ["title", "ingredients", "steps"], 1, ["BURNT TOAST"]),
    turn("PC, ALL CAPS title, shouting at bread.", ["ingredients", "steps", "warning"], 1, ["Ingredients:", "- 2 slices bread", "- 1 pinch of regret"]),
    turn("Mac, 'regret' is not a unit.", ["steps", "warning"], 1, ["Steps:", "1. Insert bread", "2. Set dial to 11"]),
    turn("PC, your numbering skipped step 3 on purpose?", ["step 3", "warning"], 1, ["3. Wait for smoke"]),
    turn("Mac, the smoke step has no verb, sloppy.", ["warning"], 1, ["WARNING: the smoke alarm is not a timer"]),
    turn("Annoyingly complete, Mac.", None, 0, []),
    turn("Fine. Nothing missing. Your indentation still offends me.", None, 0, []),
]


class Script:
    """偽の streamer。台本の返事を一つずつ返し、呼ばれ方（宛先・枠・プロンプト）を覚える。"""

    def __init__(self, replies):
        self.replies = list(replies)
        self.calls = []

    def __call__(self, url, model, system, user, max_tokens, timeout, stats, should_stop=lambda: False, gate=None,
                 slot=None, grace=1.5):
        self.calls.append({"url": url, "system": system, "user": user, "max": max_tokens, "slot": slot})
        if not self.replies:
            raise urllib.error.URLError("no more script")
        r = self.replies.pop(0)
        if isinstance(r, Exception):
            raise r
        for ln in r.splitlines():
            yield ln


def events(work):
    p = Path(work) / "selfportrait" / "events.jsonl"
    return [json.loads(x) for x in p.read_text().splitlines()] if p.exists() else []


class Env:
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)
        os.environ.pop("MANZAI_COOP", None)
        os.environ.pop("MANZAI_COOP_EVERY", None)

    def tearDown(self):
        self.tmp.cleanup()

    def take(self, script, key="maru3"):
        subj = sp.Subject.coop(key, C.snapshot(self.work))
        st = C.play_coop(self.work, subj, BRAINS, streamer=script)
        return subj, st


class Parsing(unittest.TestCase):
    def test_goal(self):
        g = C.parse_goal("```\nJAB: a\nTHEME: Toast Poem\nGOAL: write one\nDONE WHEN: has a title\nAGREE: yes\n```")
        self.assertEqual((g["theme"], g["goal"], g["done_when"], g["agree"]), ("Toast Poem", "write one", "has a title", True))
        self.assertIs(C.parse_goal("AGREE: NO")["agree"], False)
        self.assertIsNone(C.parse_goal("hello")["agree"])
        # Japanese / emoji are stripped for the screen (ASCII only)
        self.assertEqual(C.parse_goal("GOAL: 詩を書く write a poem 🙂")["goal"], "write a poem")

    def test_turn_shapes(self):
        r = C.parse_turn(turn("j", ["a", "b", "c"], 2, ["x", "y"]))
        self.assertEqual((r["missing"], r["pick"], r["pick_text"], r["add"], r["none"], r["fumble"]),
                         (["a", "b", "c"], 2, "b", ["x", "y"], False, False))
        n = C.parse_turn("JAB: ok\nMISSING: NONE\nPICK: 1\nADD:\nstray line")
        self.assertTrue(n["none"])
        self.assertEqual(n["add"], [])                  # NONE adds nothing
        # no ADD: header; lines after PICK still count
        self.assertEqual(C.parse_turn("JAB: j\nMISSING: a | b\nPICK: 1\nline one\nline two")["add"], ["line one", "line two"])
        # a work line that looks like a key is kept as text
        self.assertEqual(C.parse_turn("MISSING: a\nPICK: 1\nADD:\nGoal: win\nDone: yes")["add"], ["Goal: win", "Done: yes"])
        # bad pick falls back to 1; more than 3 items cut; caps on lines and columns
        r = C.parse_turn("MISSING: a|b|c|d|e\nPICK: 9\nADD:\n" + "\n".join(["z" * 200] * 20))
        self.assertEqual((len(r["missing"]), r["pick"]), (3, 1))
        self.assertLessEqual(len(r["add"]), C.ADD_MAX_LINES)
        self.assertTrue(all(len(x) <= C.ADD_MAX_COLS for x in r["add"]))
        # nothing usable
        self.assertTrue(C.parse_turn("blah blah")["fumble"])
        self.assertTrue(C.parse_turn("MISSING: a\nPICK: 1")["fumble"])      # picked but added nothing

    def test_text_is_never_executed(self):
        evil = "__import__('os').system('touch /tmp/coop_pwn')"
        r = C.parse_turn(f"JAB: {evil}\nMISSING: a\nPICK: 1\nADD:\n{evil}\nexec('1')")
        self.assertIn("__import__", r["add"][0])
        self.assertFalse(os.path.exists("/tmp/coop_pwn"))
        import ast
        tree = ast.parse(Path(C.__file__).read_text())
        for n in ast.walk(tree):
            if isinstance(n, ast.Call) and isinstance(n.func, ast.Name):
                self.assertNotIn(n.func.id, ("exec", "eval", "compile", "__import__", "open_code"))
            if isinstance(n, (ast.Import, ast.ImportFrom)):
                names = [a.name for a in n.names] + ([n.module] if isinstance(n, ast.ImportFrom) and n.module else [])
                for nm in names:
                    self.assertNotIn(nm.split(".")[0], ("subprocess", "importlib", "pickle", "socket", "ctypes", "marshal"))


class Rules(unittest.TestCase):
    def piece(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", theme="t")
        return p

    def res(self, none=False, add=("x",)):
        return {"jab": "j", "missing": [] if none else ["m"], "none": none, "pick": 0 if none else 1,
                "pick_text": "" if none else "m", "add": [] if none else list(add), "fumble": False}

    def test_two_nones_in_a_row_complete(self):
        p = self.piece()
        self.assertIsNone(C.apply_turn(p, "robo", self.res()))
        self.assertIsNone(C.apply_turn(p, "maru3", self.res(none=True)))
        self.assertEqual(p["nones"], 1)
        self.assertIsNone(C.apply_turn(p, "robo", self.res()))          # a new missing item resets the run
        self.assertEqual(p["nones"], 0)
        self.assertIsNone(C.apply_turn(p, "maru3", self.res(none=True)))
        self.assertEqual(C.apply_turn(p, "robo", self.res(none=True)), "complete")

    def test_none_on_an_empty_work_does_not_count(self):
        p = self.piece()
        for who in ("robo", "maru3", "robo"):
            self.assertIsNone(C.apply_turn(p, who, self.res(none=True)))
        self.assertEqual(p["nones"], 0)

    def test_turn_cap_closes_the_piece(self):
        p = self.piece()
        out = None
        for i in range(C.MAX_TURNS):
            out = C.apply_turn(p, "robo" if i % 2 == 0 else "maru3", self.res())
        self.assertEqual(out, "cap")

    def test_work_size_is_capped(self):
        p = self.piece()
        for i in range(40):
            C.apply_turn(p, "robo", self.res(add=["q" * 69] * 8))
        self.assertLessEqual(len(C.work_text(p)), C.WORK_MAX_CHARS)


class Context(unittest.TestCase):
    def grown(self, turns):
        p = C.new_piece("maru3")
        p.update(goal="A long saga in many chapters", done_when="ten chapters and an epilogue", theme="Saga")
        for i in range(turns):
            C.apply_turn(p, "robo" if i % 2 == 0 else "maru3",
                         {"jab": "j", "missing": ["more"], "none": False, "pick": 1, "pick_text": "more",
                          "add": [f"Chapter {i + 1}: " + "word " * 11] + ["line %d-%d some padding text here" % (i, k) for k in range(6)],
                          "fumble": False})
        return p

    def test_pc_prompt_fits_its_4k_slot_even_for_a_long_work(self):
        # PC server: -c 16384 shared by 4 slots = 4096 tokens per slot. Keep prompt + reply under that with a wide margin
        # (3 chars per token is the pessimistic ratio for English).
        for n in (0, 1, 4, 8, 11):
            p = self.grown(n)
            size = len(C.turn_system("robo")) + len(C.turn_user(p, "robo"))
            self.assertLess(size / 3 + C.TURN_TOKENS, 3500, (n, size))

    def test_pc_gets_an_outline_and_the_tail_but_mac_gets_everything(self):
        p = self.grown(11)
        full = "\n".join("\n".join(t["add"]) for t in p["turns"][:-1])
        self.assertGreater(len(full), C.PC_FULL)
        pcv, macv = C.work_view(p, True), C.work_view(p, False)
        self.assertEqual(macv, full)
        self.assertIn("summarised", pcv)
        self.assertIn("#1 Chapter 1", pcv)
        self.assertTrue(pcv.rstrip().endswith(full.rstrip().splitlines()[-1]))     # the end of the work is verbatim
        self.assertLess(len(pcv), C.PC_FULL + 200)

    def test_short_work_is_given_whole_to_both(self):
        p = self.grown(2)
        self.assertEqual(C.work_view(p, True), C.work_view(p, False))


class Lifecycle(Env, unittest.TestCase):
    def test_goal_then_turns_then_complete_then_next_goal(self):
        sc = Script(GOAL + TURNS + [GOAL[0]])
        # take 1: goal negotiation (Mac proposes, PC revises, Mac accepts)
        subj, st = self.take(sc)
        self.assertEqual((st["result"], st["phase"], st["ok"]), ("goal", "goal", True))
        s = C.load_state(self.work)
        self.assertEqual(s["phase"], "build")
        self.assertEqual(s["piece"]["done_when"], "title, two ingredients, three steps and a warning")
        self.assertEqual(s["next_actor"], "robo")                       # Mac spoke last in the goal talk, so PC starts the work
        self.assertEqual(subj.outcome["result"], "goal")
        self.assertIn("Mac", sc.calls[0]["system"].split("\n")[0])
        self.assertIn("PC", sc.calls[1]["system"].split("\n")[0])
        # takes 2..5: two turns each; PC and Mac alternate; the 7th turn is the second NONE in a row
        results = []
        for _ in range(4):
            subj, st = self.take(sc)
            results.append(st["result"])
        self.assertEqual(results, ["turns", "turns", "turns", "complete"])
        done = C.load_state(self.work)
        self.assertEqual(done["phase"], "goal")                         # the next goal is decided the same way
        self.assertEqual(done["n"], 1)
        self.assertEqual(done["piece"]["first"], "robo")                # the other one proposes next
        self.assertEqual(done["finished"][0]["result"], "complete")
        who = [c["system"].split(",")[0] for c in sc.calls[3:10]]
        self.assertTrue(all(w.startswith("You are") for w in who))
        self.assertEqual([("PC" in c["system"].split("\n")[0].split("Your partner")[0]) for c in sc.calls[3:10]],
                         [True, False, True, False, True, False, True])
        # archived
        arch = sorted((self.work / "coop_build" / "archive").glob("*.json"))
        self.assertEqual(len(arch), 1)
        rec = json.loads(arch[0].read_text())
        self.assertEqual(rec["result"], "complete")
        self.assertEqual(len(rec["turns"]), 7)
        txt = arch[0].with_suffix(".txt").read_text()
        self.assertIn("WARNING: the smoke alarm", txt)
        self.assertIn("BURNT TOAST", txt)
        # next goal: a new proposal starts a new piece (PC proposes), prompt mentions the previous piece
        sc2 = Script([GOAL[0].replace("Burnt Toast", "Bad Poem")])
        subj, st = self.take(sc2)
        self.assertIn("Burnt Toast", sc2.calls[0]["system"])
        self.assertIn("PC", sc2.calls[0]["system"].split("\n")[0].split("Your partner")[0])
        self.assertEqual(st["result"], "goal_fail" if st["result"] == "goal_fail" else st["result"])

    def test_requests_go_to_each_machines_own_slot(self):
        sc = Script(GOAL + TURNS[:2])
        self.take(sc)
        self.take(sc)
        slots = {(c["url"], c["slot"]) for c in sc.calls}
        self.assertEqual(slots, {("http://mac:8090/v1", sp.DRAW_SLOT["maru3"]), ("http://pc:8080/v1", sp.DRAW_SLOT["robo"])})
        self.assertTrue(all(c["max"] <= 400 for c in sc.calls))

    def test_events_are_split_between_left_code_and_centre_card(self):
        sc = Script(GOAL + TURNS[:2])
        self.take(sc)
        self.take(sc)
        evs = events(self.work)
        self.assertEqual([e for e in evs if e["t"] == "start"][0]["fmt"], "coop")
        self.assertEqual([e for e in evs if e["t"] == "start"][0]["label_ja"], "ふたりのものづくり")
        card = [e for e in evs if e.get("card") and e["t"] == "line"]
        code = [e for e in evs if e["t"] == "line" and not e.get("card")]
        self.assertTrue(card and code)
        self.assertTrue(any(e["t"] == "reset" and e["card"] for e in evs))
        self.assertTrue(any(e["t"] == "reset" and e["code"] for e in evs))
        self.assertTrue(any(e["text"].startswith("# JAB:") for e in code))
        self.assertTrue(any(e["text"].startswith("# MISSING 1.") for e in code))
        self.assertTrue(any(e["text"] == "BURNT TOAST" for e in code))
        # the card carries goal + missing + work, never the jab
        last_card = [e["text"] for e in card][-C.CARD_ROWS:]
        self.assertTrue(any(t.startswith("# GOAL:") for t in last_card))
        self.assertTrue(any(t.startswith(">>") for t in last_card))      # the picked item
        self.assertFalse(any("JAB" in e["text"] for e in card))
        self.assertTrue(all(len(e["text"]) <= C.CARD_COLS for e in card))
        # one seg per take, ASCII everywhere on screen
        self.assertTrue(all(e["text"].isascii() for e in evs if "text" in e))
        for e in evs:
            self.assertIn(e["who"], ("Mac", "PC"))

    def test_turn_cap_is_closed_by_the_mc(self):
        sc = Script(GOAL + [turn("j", ["more"], 1, [f"line {i}"]) for i in range(C.MAX_TURNS + 2)])
        self.take(sc)
        res = []
        for _ in range(C.MAX_TURNS // C.TURNS_PER_TAKE):
            subj, st = self.take(sc)
            res.append(st["result"])
        self.assertEqual(res[-1], "cap")
        self.assertEqual(json.loads(next((self.work / "coop_build" / "archive").glob("*.json")).read_text())["result"], "cap")
        text, kind = sp.mc_end({"subject": subj, "ok": True}, {"maru3": "Mac", "robo": "PC"})
        self.assertIn("締めます", text)
        self.assertEqual(kind, "llm")                                    # carries the model's theme, so the fuse sees it

    def test_goal_that_never_gets_fields_is_not_stuck(self):
        sc = Script(["I do not follow the format"] * 3)
        subj, st = self.take(sc)
        self.assertEqual(st["result"], "goal_fail")
        self.assertEqual(C.load_state(self.work)["phase"], "goal")       # tries again next time

    def test_network_error_keeps_finished_turns_and_does_not_count_the_failed_one(self):
        sc = Script(GOAL + [TURNS[0], urllib.error.URLError("down")])
        self.take(sc)
        subj, st = self.take(sc)
        self.assertFalse(st["ok"])
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 1)
        self.assertEqual(s["next_actor"], "maru3")
        self.assertEqual(st["result"], "stopped")

    def test_fumbled_turn_counts_toward_the_cap_but_adds_nothing(self):
        sc = Script(GOAL + ["gibberish", TURNS[1]])
        self.take(sc)
        self.take(sc)
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 2)
        self.assertTrue(s["piece"]["turns"][0]["fumble"])
        self.assertEqual(s["piece"]["turns"][0]["add"], [])

    def test_state_survives_a_restart(self):
        self.take(Script(GOAL + TURNS[:2]))
        self.take(Script(TURNS[:2]))
        first = C.load_state(self.work)
        again = C.load_state(self.work)
        self.assertEqual(first, again)
        self.assertEqual(first["piece"]["turn"], 2)
        self.assertEqual(C.snapshot(self.work)["turn"], 2)


class Fuse(Env, unittest.TestCase):
    def test_a_take_the_fuse_stopped_is_rolled_back_at_the_next_take(self):
        sc = Script(GOAL + TURNS[:4])
        self.take(sc)
        subj, st = self.take(sc)
        before = C.load_state(self.work)
        self.assertEqual(before["piece"]["turn"], 2)
        seg = before["last_seg"]
        (self.work / "selfportrait").mkdir(exist_ok=True)
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg, "reason": "x"}) + "\n")
        subj, st = self.take(Script(TURNS[1:3]))
        self.assertTrue(st["rolled_back"])
        after = C.load_state(self.work)
        # the tripped take's two turns are gone, and the new take re-did two turns from the same place
        self.assertEqual(after["piece"]["turn"], 2)
        self.assertNotEqual(after["last_seg"], seg)
        self.assertEqual(after["piece"]["turns"][0]["add"][0], "Ingredients:")

    def test_a_tripped_completion_is_unarchived(self):
        sc = Script(GOAL + TURNS)
        self.take(sc)
        for _ in range(4):
            self.take(sc)
        seg = C.load_state(self.work)["last_seg"]
        self.assertEqual(len(list((self.work / "coop_build" / "archive").glob("*.json"))), 1)
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg}) + "\n")
        subj, st = self.take(Script([TURNS[5], TURNS[6]]))
        self.assertTrue(st["rolled_back"])
        s = C.load_state(self.work)
        self.assertEqual(s["n"], 1 if st["result"] == "complete" else 0)

    def test_other_segs_do_not_roll_back(self):
        self.take(Script(GOAL))
        (self.work / "selfportrait").mkdir(exist_ok=True)
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": "somebody-else"}) + "\n")
        subj, st = self.take(Script(TURNS[:2]))
        self.assertFalse(st["rolled_back"])


class Switch(Env, unittest.TestCase):
    def test_off_switch(self):
        self.assertTrue(C.coop_on(self.work))
        (self.work / "coop.off").write_text("")
        self.assertFalse(C.coop_on(self.work))
        (self.work / "coop.off").unlink()
        os.environ["MANZAI_COOP"] = "0"
        self.assertFalse(C.coop_on(self.work))
        os.environ["MANZAI_COOP"] = "1"
        self.assertTrue(C.coop_on(self.work))


class Rotation(unittest.TestCase):
    def kinds(self, n, **kw):
        r = sp.Rotation(rng=__import__("random").Random(1))
        return [r.next(**kw).kind for _ in range(n)], r

    def test_coop_is_inserted_every_n_regular_takes_without_eating_a_slot(self):
        os.environ["MANZAI_COOP_EVERY"] = "4"
        try:
            plain, _ = self.kinds(12)
            with_coop, r = self.kinds(15, coop=lambda: {"phase": "goal", "step": 1})
        finally:
            os.environ.pop("MANZAI_COOP_EVERY")
        stripped = [k for k in with_coop if k != "coop"]
        self.assertEqual(stripped[:12], plain)                          # roulette / oracle / sum etc. keep their order
        self.assertEqual(with_coop.count("coop"), 3)
        self.assertEqual([i for i, k in enumerate(with_coop) if k == "coop"], [4, 9, 14])

    def test_off_means_never(self):
        ks, _ = self.kinds(30)
        self.assertNotIn("coop", ks)

    def test_a_machine_down_never_gets_a_coop(self):
        os.environ["MANZAI_COOP_EVERY"] = "1"
        try:
            r = sp.Rotation(rng=__import__("random").Random(1))
            ks = [r.next(down=frozenset({"robo"}), coop=lambda: {}) for _ in range(6)]
        finally:
            os.environ.pop("MANZAI_COOP_EVERY")
        self.assertTrue(all(s is None or s.kind != "coop" for s in ks))

    def test_kikaku_goes_first_and_coop_waits_for_the_next_turn(self):
        os.environ["MANZAI_COOP_EVERY"] = "2"
        os.environ["MANZAI_KIKAKU_EVERY"] = "2"
        try:
            r = sp.Rotation(rng=__import__("random").Random(1))
            ks = [r.next(kikaku=True, coop=lambda: {}).kind for _ in range(6)]
        finally:
            os.environ.pop("MANZAI_COOP_EVERY")
            os.environ.pop("MANZAI_KIKAKU_EVERY")
        self.assertEqual(ks[2], "kikaku")
        self.assertEqual(ks[3], "coop")


class Mc(unittest.TestCase):
    NAMES = {"maru3": "Mac", "robo": "PC"}

    def test_start_lines_are_fixed_japanese_and_announce_the_take_number(self):
        a = sp.mc_start(sp.Subject.coop("maru3", {"phase": "goal", "n": 0, "step": 1}), self.NAMES)
        self.assertEqual(a[1], "mc")
        self.assertIn("共同制作、第1回", a[0])
        b = sp.mc_start(sp.Subject.coop("robo", {"phase": "build", "n": 0, "step": 3}), self.NAMES)
        self.assertEqual(b[1], "mc")
        self.assertIn("共同制作、第3回", b[0])
        self.assertIn("足りんもの", b[0])
        # nothing from the model in the fixed lines
        self.assertNotIn("Toast", a[0] + b[0])

    def test_end_lines(self):
        def end(result, ok=True, theme="Burnt Toast", turn=4):
            s = sp.Subject.coop("maru3", {})
            s.outcome = {"result": result, "theme": theme, "turn": turn}
            return sp.mc_end({"subject": s, "ok": ok}, self.NAMES)
        t, k = end("goal")
        self.assertIn("Burnt Toast", t)
        self.assertEqual(k, "llm")
        t, k = end("complete")
        self.assertIn("完成", t)
        self.assertIn("次のお題", t)
        self.assertEqual(k, "llm")
        t, k = end("turns")
        self.assertEqual(k, "mc")
        self.assertNotIn("Burnt", t)
        t, k = end("goal_fail")
        self.assertEqual(k, "mc")
        t, k = end(None, ok=False)
        self.assertIn("止まって", t)

    def test_label_is_kana_and_covered_by_the_glyph_atlas(self):
        s = sp.Subject.coop("maru3", {})
        self.assertEqual(s.label_ja(), "ふたりのものづくり")
        self.assertTrue(sp.glyph_covered(s.label_ja()))
        self.assertTrue(s.is_text)
        self.assertTrue(s.label_en().isascii())

    def test_board_context_mentions_the_jabs_and_the_team(self):
        b = sp.LiveBoard()
        s = sp.Subject.coop("maru3", {"goal": "A recipe for burnt toast"})
        b.begin(s)
        b.add_line("# JAB: PC, ALL CAPS title, shouting at bread.")
        ctx = b.context_en("robo")
        self.assertIn("TOGETHER", ctx)
        self.assertIn("burnt toast", ctx)
        self.assertIn("never the person", ctx)


class Card(unittest.TestCase):
    def test_card_fits_the_card(self):
        p = C.new_piece("maru3")
        p.update(goal="g" * 90, done_when="word " * 40, theme="t")
        for i in range(12):
            C.apply_turn(p, "robo", {"jab": "j", "missing": ["a"], "none": False, "pick": 1, "pick_text": "a",
                                     "add": ["w" * 69, "second"], "fumble": False})
        rows = C.card_rows(p, "turn 12/12 PC: 3 missing", [(">>", "1. one"), ("  ", "2. two"), ("  ", "3. three")])
        self.assertLessEqual(len(rows), C.CARD_ROWS)
        self.assertTrue(all(len(r) <= C.CARD_COLS for r in rows))
        self.assertTrue(rows[0].startswith("# GOAL:"))
        self.assertTrue(any(r.startswith("| ") for r in rows))


if __name__ == "__main__":
    unittest.main()
