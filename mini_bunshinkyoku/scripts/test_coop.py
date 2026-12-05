"""共同制作（T-46、役割は P 12/5 16:26）のテスト。モデルは偽の返事（台本）。外部への通信なし。

    python3 -m unittest test_coop
"""
from __future__ import annotations

import ast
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


def pc(jab, missing, pick=1):
    body = f"JAB: {jab}\nMISSING: {' | '.join(missing) if missing else 'NONE'}\n"
    if missing:
        body += f"PICK: {pick}\n"
    return body


def mac(comment, add, pick=1, agree=None):
    body = f"COMMENT: {comment}\n"
    if agree is True:
        return body + "AGREE: YES\n"
    if agree is False:
        body += "AGREE: NO\n"
    if add:
        body += f"PICK: {pick}\nADD:\n" + "\n".join(add) + "\n"
    return body


GOAL = [
    "JAB: Your last piece had no ending, PC.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, two ingredients, three steps and a warning\nAGREE: YES",
    "JAB: Mac, 'three ingredients' for toast is greedy.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, two ingredients, three steps and a warning\nAGREE: NO",
    "JAB: Fine, but my wording was cleaner.\nTHEME: Burnt Toast\nGOAL: A recipe for burnt toast\n"
    "DONE WHEN: title, two ingredients, three steps and a warning\nAGREE: YES",
]
# 5 writing cycles, then PC says NONE and Mac agrees (cycle 6)
CYCLES = [
    (pc("Empty page, Mac? Brave.", ["title", "ingredients", "steps"], 1),
     mac("Someone has to start, PC.", ["BURNT TOAST"], 1)),
    (pc("Mac, ALL CAPS title, shouting at bread.", ["ingredients", "steps", "warning"], 1),
     mac("It's a warning already.", ["Ingredients:", "- 2 slices bread", "- 1 pinch of regret"], 1)),
    (pc("Mac, 'regret' is not a unit.", ["steps", "warning"], 1),
     mac("It's a flavour, keep up.", ["Steps:", "1. Insert bread", "2. Set dial to 11"], 1)),
    (pc("Your numbering skipped step 3 on purpose?", ["step 3", "warning"], 1),
     mac("I was saving the good part.", ["3. Wait for smoke"], 1)),
    (pc("The smoke step has no verb, sloppy.", ["warning"], 1),
     mac("The smoke is the verb.", ["WARNING: the smoke alarm is not a timer"], 1)),
    (pc("Annoyingly complete, Mac.", None),
     mac("I'll take that as a compliment.", [], agree=True)),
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


def flat(cycles):
    out = []
    for a, b in cycles:
        out += [a, b]
    return out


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
        self.assertEqual(C.parse_goal("GOAL: 詩を書く write a poem 🙂")["goal"], "write a poem")

    def test_pc_opinion_has_no_add(self):
        r = C.parse_pc(pc("j", ["a", "b", "c"], 2))
        self.assertEqual((r["missing"], r["pick"], r["pick_text"], r["add"], r["none"], r["fumble"]),
                         (["a", "b", "c"], 2, "b", [], False, False))
        n = C.parse_pc("JAB: ok\nMISSING: NONE\nPICK: 1\nADD:\nstray line that must be ignored")
        self.assertTrue(n["none"])
        self.assertEqual(n["add"], [])
        r = C.parse_pc("MISSING: a|b|c|d|e\nPICK: 9")
        self.assertEqual((len(r["missing"]), r["pick"]), (3, 1))
        self.assertTrue(C.parse_pc("blah blah")["fumble"])
        # NEXT: as a suggestion
        r = C.parse_pc("JAB: j\nMISSING: a title | a rhyme\nNEXT: 2 a rhyme")
        self.assertEqual((r["pick"], r["pick_text"]), (2, "a rhyme"))

    def test_mac_write_and_agree(self):
        r = C.parse_mac("COMMENT: ok\nPICK: 2\nADD:\nGoal: to be done\n  and the end.\n", ["a", "b", "c"])
        self.assertEqual((r["comment"], r["pick"], r["pick_text"], r["add"], r["agree"], r["fumble"]),
                         ("ok", 2, "b", ["Goal: to be done", "  and the end."], None, False))
        # no ADD: header; lines after PICK still count
        self.assertEqual(C.parse_mac("COMMENT: j\nPICK: 1\nline one\nline two", ["a"])["add"], ["line one", "line two"])
        yes = C.parse_mac("COMMENT: enough\nAGREE: YES\nPICK: 1\nADD:\nshould not land", ["a"], pc_none=True)
        self.assertIs(yes["agree"], True)
        self.assertEqual(yes["add"], [])
        no = C.parse_mac("COMMENT: not yet\nAGREE: NO\nPICK: 1\nADD:\nmore line", ["a"], pc_none=True)
        self.assertIs(no["agree"], False)
        self.assertEqual(no["add"], ["more line"])
        # DONE: YES is accepted as agree
        self.assertIs(C.parse_mac("COMMENT: x\nDONE: YES")["agree"], True)
        # caps
        r = C.parse_mac("COMMENT: x\nPICK: 1\nADD:\n" + "\n".join(["z" * 200] * 20), ["a"])
        self.assertLessEqual(len(r["add"]), C.ADD_MAX_LINES)
        self.assertTrue(all(len(x) <= C.ADD_MAX_COLS for x in r["add"]))
        self.assertTrue(C.parse_mac("COMMENT: x\nAGREE: NO")["fumble"])
        self.assertTrue(C.parse_mac("blah blah")["fumble"])

    def test_text_is_never_executed(self):
        evil = "__import__('os').system('touch /tmp/coop_pwn')"
        r = C.parse_mac(f"COMMENT: {evil}\nPICK: 1\nADD:\n{evil}\nexec('1')", ["a"])
        self.assertIn("__import__", r["add"][0])
        self.assertFalse(os.path.exists("/tmp/coop_pwn"))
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

    def pc_res(self, none=False, missing=("m",)):
        return {"jab": "j", "missing": [] if none else list(missing), "none": none, "pick": 0 if none else 1,
                "pick_text": "" if none else missing[0], "add": [], "fumble": False}

    def mac_res(self, add=("x",), agree=None):
        return {"comment": "c", "agree": agree, "missing": [], "none": False, "pick": 1 if add else 0,
                "pick_text": "m" if add else "", "add": [] if agree is True else list(add), "fumble": False}

    def test_complete_only_when_pc_says_none_and_mac_agrees_in_the_same_cycle(self):
        p = self.piece()
        self.assertIsNone(C.apply_cycle(p, self.pc_res(), self.mac_res()))
        self.assertEqual(p["turns"][-1]["who"], "maru3")
        self.assertEqual(p["turns"][-1]["add"], ["x"])
        # PC says NONE, Mac disagrees and keeps writing
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(add=("more",), agree=False)))
        self.assertEqual(p["turns"][-1]["add"], ["more"])
        self.assertIs(p["turns"][-1]["agree"], False)
        # same cycle: NONE + YES
        self.assertEqual(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(add=(), agree=True)), "complete")
        self.assertEqual(p["turns"][-1]["add"], [])

    def test_none_on_an_empty_work_does_not_count(self):
        p = self.piece()
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(add=(), agree=True)))
        self.assertNotEqual(p["turns"][-1].get("none") and "complete", "complete")
        # apply_cycle returns None (not complete) because the work was empty
        p2 = self.piece()
        self.assertIsNone(C.apply_cycle(p2, self.pc_res(none=True), self.mac_res(add=(), agree=True)))
        # after a real add, NONE+YES completes
        p3 = self.piece()
        C.apply_cycle(p3, self.pc_res(), self.mac_res())
        self.assertEqual(C.apply_cycle(p3, self.pc_res(none=True), self.mac_res(add=(), agree=True)), "complete")

    def test_pc_never_writes_even_if_apply_turn_is_called_as_pc(self):
        p = self.piece()
        C.apply_turn(p, "robo", {**self.pc_res(), "add": ["PC MUST NOT WRITE"]})
        self.assertEqual(C.work_lines(p), [])
        C.apply_turn(p, "maru3", self.mac_res())
        self.assertEqual(C.work_lines(p), ["x"])
        self.assertTrue(all(t["who"] == "maru3" for t in p["turns"]))

    def test_cycle_cap_closes_the_piece(self):
        p = self.piece()
        out = None
        for _ in range(C.MAX_TURNS):
            out = C.apply_cycle(p, self.pc_res(), self.mac_res())
        self.assertEqual(out, "cap")
        self.assertEqual(p["turn"], C.MAX_TURNS)

    def test_work_size_is_capped(self):
        p = self.piece()
        for _ in range(40):
            C.apply_cycle(p, self.pc_res(), self.mac_res(add=["q" * 69] * 8))
        self.assertLessEqual(len(C.work_text(p)), C.WORK_MAX_CHARS)


class Context(unittest.TestCase):
    def grown(self, cycles):
        p = C.new_piece("maru3")
        p.update(goal="A long saga in many chapters", done_when="ten chapters and an epilogue", theme="Saga")
        for i in range(cycles):
            C.apply_cycle(p,
                          {"jab": "j", "missing": ["more"], "none": False, "pick": 1, "pick_text": "more",
                           "add": [], "fumble": False},
                          {"comment": "c", "agree": None, "pick": 1, "pick_text": "more",
                           "add": [f"Chapter {i + 1}: " + "word " * 11] + [f"line {i}-{k} some padding text here and a bit more words" for k in range(7)],
                           "fumble": False})
        return p

    def test_pc_prompt_fits_its_4k_slot_even_for_a_long_work(self):
        for n in (0, 1, 4, 7):
            p = self.grown(n)
            size = len(C.pc_system()) + len(C.pc_user(p))
            self.assertLess(size / 3 + C.PC_TOKENS, 3500, (n, size))
            size_m = len(C.mac_system()) + len(C.mac_user(p, {"jab": "j", "missing": ["more"], "none": False, "pick": 1, "pick_text": "more"}))
            self.assertLess(size_m / 3 + C.MAC_TOKENS, 8000, (n, size_m))

    def test_pc_gets_an_outline_and_the_tail_but_mac_gets_everything(self):
        p = self.grown(8)
        full = C.work_text(p)
        self.assertGreater(len(full), C.PC_FULL)
        pcv, macv = C.work_view(p, True), C.work_view(p, False)
        self.assertEqual(macv, full)          # under MAC_FULL, Mac sees every line including the last add
        self.assertIn("summarised", pcv)
        self.assertIn("#1 Chapter 1", pcv)
        # last add is attached separately for PC, so the window is earlier cycles
        self.assertLess(len(pcv), C.PC_FULL + 200)

    def test_short_work_is_given_whole_to_both(self):
        p = self.grown(2)
        # PC's work_view drops the last add (attached separately); Mac's includes it
        self.assertEqual(C.work_view(p, False), C.work_text(p))
        earlier = "\n".join(p["turns"][0]["add"])
        self.assertEqual(C.work_view(p, True), earlier)


class Lifecycle(Env, unittest.TestCase):
    def test_goal_then_cycles_then_complete_then_next_goal(self):
        sc = Script(GOAL + flat(CYCLES) + [GOAL[0]])
        subj, st = self.take(sc)
        self.assertEqual((st["result"], st["phase"], st["ok"]), ("goal", "goal", True))
        s = C.load_state(self.work)
        self.assertEqual(s["phase"], "build")
        self.assertEqual(s["piece"]["done_when"], "title, two ingredients, three steps and a warning")
        self.assertEqual(s["next_actor"], "robo")
        self.assertEqual(subj.outcome["result"], "goal")
        # each build take is one cycle: 5 writes + 1 agree = 6 takes
        results = []
        for _ in range(6):
            subj, st = self.take(sc)
            results.append(st["result"])
        self.assertEqual(results, ["turns"] * 5 + ["complete"])
        done = C.load_state(self.work)
        self.assertEqual(done["phase"], "goal")
        self.assertEqual(done["n"], 1)
        self.assertEqual(done["piece"]["first"], "robo")
        self.assertEqual(done["finished"][0]["result"], "complete")
        self.assertEqual(done["finished"][0]["turns"], 6)
        # only Mac's lines are in the work
        arch = sorted((self.work / "coop_build" / "archive").glob("*.json"))
        self.assertEqual(len(arch), 1)
        rec = json.loads(arch[0].read_text())
        self.assertEqual(rec["result"], "complete")
        self.assertEqual(len(rec["turns"]), 6)
        self.assertTrue(all(t["who"] == "maru3" for t in rec["turns"]))
        txt = arch[0].with_suffix(".txt").read_text()
        self.assertIn("WARNING: the smoke alarm", txt)
        self.assertIn("BURNT TOAST", txt)
        self.assertNotIn("Empty page", txt)          # PC jab is not part of the work
        # next goal: the other one proposes, prompt mentions the previous piece
        sc2 = Script([GOAL[0].replace("Burnt Toast", "Bad Poem")])
        subj, st = self.take(sc2)
        self.assertIn("Burnt Toast", sc2.calls[0]["system"])
        self.assertIn("PC", sc2.calls[0]["system"].split("\n")[0].split("Your partner")[0])

    def test_requests_go_to_each_machines_own_slot_and_pc_stays_short(self):
        sc = Script(GOAL + flat(CYCLES[:1]))
        self.take(sc)
        self.take(sc)
        # last two calls of the build take: PC then Mac
        build = sc.calls[-2:]
        self.assertEqual(build[0]["url"], "http://pc:8080/v1")
        self.assertEqual(build[0]["slot"], sp.DRAW_SLOT["robo"])
        self.assertLessEqual(build[0]["max"], 100)
        self.assertEqual(build[1]["url"], "http://mac:8090/v1")
        self.assertEqual(build[1]["slot"], sp.DRAW_SLOT["maru3"])
        self.assertLessEqual(build[1]["max"], 400)
        self.assertIn("YOU DO NOT WRITE THE WORK", build[0]["system"])
        self.assertIn("only one who writes", build[1]["system"])
        self.assertTrue(all(c["max"] <= 400 for c in sc.calls))

    def test_events_split_left_by_speaker_and_card_has_the_work(self):
        sc = Script(GOAL + flat(CYCLES[:1]))
        self.take(sc)
        self.take(sc)
        evs = events(self.work)
        self.assertEqual([e for e in evs if e["t"] == "start"][0]["fmt"], "coop")
        self.assertEqual([e for e in evs if e["t"] == "start"][0]["label_ja"], "ふたりのものづくり")
        # the build take is the second start..end
        ends = [i for i, e in enumerate(evs) if e["t"] == "end"]
        build = evs[ends[0] + 1:]
        code = [e for e in build if e["t"] == "line" and not e.get("card")]
        card = [e for e in build if e.get("card") and e["t"] == "line"]
        resets = [e for e in build if e["t"] == "reset" and e.get("code")]
        self.assertGreaterEqual(len(resets), 2)                       # once for PC, once for Mac
        # after the last code reset, left column is Mac only
        last_reset = max(i for i, e in enumerate(build) if e["t"] == "reset" and e.get("code"))
        mac_left = [e["text"] for e in build[last_reset:] if e["t"] == "line" and not e.get("card")]
        self.assertTrue(any(t.startswith("# COMMENT:") for t in mac_left))
        self.assertTrue(any(t == "BURNT TOAST" for t in mac_left))
        self.assertFalse(any(t.startswith("# JAB:") for t in mac_left))
        # PC's jab was on the left earlier in the take
        earlier = [e["text"] for e in build[:last_reset] if e["t"] == "line" and not e.get("card")]
        self.assertTrue(any(t.startswith("# JAB:") for t in earlier))
        self.assertTrue(any(t.startswith("# MISSING 1.") for t in earlier))
        # card: goal + missing + work, never the jab
        last_card = [e["text"] for e in card][-C.CARD_ROWS:]
        self.assertTrue(any(t.startswith("# GOAL:") for t in last_card))
        self.assertTrue(any(t.startswith(">>") or t.startswith("| ") for t in last_card))
        self.assertFalse(any("JAB" in e["text"] for e in card))
        self.assertTrue(all(len(e["text"]) <= C.CARD_COLS for e in card))
        self.assertTrue(all(e["text"].isascii() for e in evs if "text" in e))

    def test_cycle_cap_is_closed_by_the_mc(self):
        one = (pc("j", ["more"], 1), mac("ok", [f"line"], 1))
        sc = Script(GOAL + flat([one] * (C.MAX_TURNS + 2)))
        self.take(sc)
        res = []
        for _ in range(C.MAX_TURNS):
            subj, st = self.take(sc)
            res.append(st["result"])
        self.assertEqual(res[-1], "cap")
        self.assertEqual([x for x in res if x == "cap"], ["cap"])
        self.assertEqual(json.loads(next((self.work / "coop_build" / "archive").glob("*.json")).read_text())["result"], "cap")
        text, kind = sp.mc_end({"subject": subj, "ok": True}, {"maru3": "Mac", "robo": "PC"})
        self.assertIn("締めます", text)
        self.assertIn("8回", text)
        self.assertEqual(kind, "llm")

    def test_mac_can_refuse_a_none_and_keep_writing(self):
        refuse = (pc("Looks done to me.", None),
                  mac("No, it still needs a warning.", ["WARNING: hot"], 1, agree=False))
        then = (pc("Fine, now it is done.", None),
                mac("Agreed.", [], agree=True))
        sc = Script(GOAL + flat([CYCLES[0], refuse, then]))
        self.take(sc)
        self.take(sc)          # first add
        subj, st = self.take(sc)
        self.assertEqual(st["result"], "turns")
        s = C.load_state(self.work)
        self.assertIn("WARNING: hot", C.work_text(s["piece"]))
        self.assertIs(s["piece"]["turns"][-1]["agree"], False)
        subj, st = self.take(sc)
        self.assertEqual(st["result"], "complete")

    def test_goal_that_never_gets_fields_is_not_stuck(self):
        sc = Script(["I do not follow the format"] * 3)
        subj, st = self.take(sc)
        self.assertEqual(st["result"], "goal_fail")
        self.assertEqual(C.load_state(self.work)["phase"], "goal")

    def test_network_error_keeps_finished_cycles_and_does_not_count_the_failed_one(self):
        # error on Mac's call after PC already spoke
        sc = Script(GOAL + [CYCLES[0][0], urllib.error.URLError("down")])
        self.take(sc)
        subj, st = self.take(sc)
        self.assertFalse(st["ok"])
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 0)
        self.assertEqual(st["result"], "stopped")

    def test_fumbled_cycle_counts_toward_the_cap_but_adds_nothing(self):
        sc = Script(GOAL + ["gibberish", "also gibberish", *flat([CYCLES[1]])])
        self.take(sc)
        self.take(sc)          # fumble cycle
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 1)
        self.assertTrue(s["piece"]["turns"][0]["fumble"])
        self.assertEqual(s["piece"]["turns"][0]["add"], [])
        self.take(sc)
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 2)
        self.assertIn("Ingredients:", C.work_text(s["piece"]))

    def test_state_survives_a_restart(self):
        self.take(Script(GOAL + flat(CYCLES[:1])))
        self.take(Script(flat(CYCLES[:1])))
        first = C.load_state(self.work)
        again = C.load_state(self.work)
        self.assertEqual(first, again)
        self.assertEqual(first["piece"]["turn"], 1)
        self.assertEqual(C.snapshot(self.work)["turn"], 1)
        self.assertEqual(C.snapshot(self.work)["cap"], 8)


class Fuse(Env, unittest.TestCase):
    def test_a_take_the_fuse_stopped_is_rolled_back_at_the_next_take(self):
        sc = Script(GOAL + flat(CYCLES[:3]))
        self.take(sc)
        subj, st = self.take(sc)
        before = C.load_state(self.work)
        self.assertEqual(before["piece"]["turn"], 1)
        seg = before["last_seg"]
        (self.work / "selfportrait").mkdir(exist_ok=True)
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg, "reason": "x"}) + "\n")
        subj, st = self.take(Script(flat([CYCLES[1]])))
        self.assertTrue(st["rolled_back"])
        after = C.load_state(self.work)
        self.assertEqual(after["piece"]["turn"], 1)
        self.assertNotEqual(after["last_seg"], seg)
        self.assertEqual(after["piece"]["turns"][0]["add"][0], "Ingredients:")

    def test_a_tripped_completion_is_unarchived(self):
        sc = Script(GOAL + flat(CYCLES))
        self.take(sc)
        for _ in range(6):
            self.take(sc)
        self.assertEqual(len(list((self.work / "coop_build" / "archive").glob("*.json"))), 1)
        seg = C.load_state(self.work)["last_seg"]
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg}) + "\n")
        # after rollback the piece is mid-build again (5 writes, waiting for the NONE+YES cycle)
        subj, st = self.take(Script(flat([CYCLES[-1]])))
        self.assertTrue(st["rolled_back"])
        s = C.load_state(self.work)
        self.assertEqual(s["n"], 1 if st["result"] == "complete" else 0)
        if st["result"] == "complete":
            # rolled back the tripped archive, then completed again in this take
            self.assertEqual(len(list((self.work / "coop_build" / "archive").glob("*.json"))), 1)

    def test_other_segs_do_not_roll_back(self):
        self.take(Script(GOAL))
        (self.work / "selfportrait").mkdir(exist_ok=True)
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": "somebody-else"}) + "\n")
        subj, st = self.take(Script(flat(CYCLES[:1])))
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
        self.assertEqual(stripped[:12], plain)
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
        self.assertIn("PCが", b[0])
        self.assertIn("Macが", b[0])
        self.assertIn("足りんもの", b[0])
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
        self.assertIn("PCが足りんもの、なし", t)
        self.assertIn("Macも同意", t)
        self.assertIn("次のお題", t)
        self.assertEqual(k, "llm")
        t, k = end("turns")
        self.assertEqual(k, "mc")
        self.assertIn("回", t)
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

    def test_board_context_mentions_the_roles(self):
        b = sp.LiveBoard()
        s = sp.Subject.coop("maru3", {"goal": "A recipe for burnt toast"})
        b.begin(s)
        b.add_line("# JAB: Mac, ALL CAPS title, shouting at bread.")
        ctx = b.context_en("robo")
        self.assertIn("TOGETHER", ctx)
        self.assertIn("burnt toast", ctx)
        self.assertIn("only Mac writes", ctx)
        self.assertIn("never the person", ctx)


class Card(unittest.TestCase):
    def test_card_fits_the_card(self):
        p = C.new_piece("maru3")
        p.update(goal="g" * 90, done_when="word " * 40, theme="t")
        for _ in range(8):
            C.apply_cycle(p,
                          {"jab": "j", "missing": ["a"], "none": False, "pick": 1, "pick_text": "a", "add": [], "fumble": False},
                          {"comment": "c", "agree": None, "pick": 1, "pick_text": "a", "add": ["w" * 69, "second"], "fumble": False})
        rows = C.card_rows(p, "cycle 8/8 Mac writes", [(">>", "1. one"), ("  ", "2. two"), ("  ", "3. three")])
        self.assertLessEqual(len(rows), C.CARD_ROWS)
        self.assertTrue(all(len(r) <= C.CARD_COLS for r in rows))
        self.assertTrue(rows[0].startswith("# GOAL:"))
        self.assertTrue(any(r.startswith("| ") for r in rows))


if __name__ == "__main__":
    unittest.main()
