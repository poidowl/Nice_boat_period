"""共同制作（T-46、役割は P 12/5 16:26、three.js のコードは P 12/5 17:37）のテスト。モデルは偽の返事（台本）。外部への通信なし。
モデルのコードはここでは一度も動かさない（字句の検査と、ファイルに書くところまで）。

    python3 -m unittest test_coop
"""
from __future__ import annotations

import ast
import json
import os
import sys
import tempfile
import time
import unittest
import urllib.error
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import coop_code as cc  # noqa: E402
import manzai_coop as C  # noqa: E402
import manzai_selfportrait as sp  # noqa: E402

BRAINS = {"maru3": ("http://mac:8090/v1", "m", None), "robo": ("http://pc:8080/v1", "m", None)}


def pc(jab, missing, pick=1):
    body = f"JAB: {jab}\nMISSING: {' | '.join(missing) if missing else 'NONE'}\n"
    if missing:
        body += f"PICK: {pick}\n"
    return body


def pc_fix(comment, lines, mode="EDIT"):
    return f"COMMENT: {comment}\n{mode}:\n" + "\n".join(lines) + "\n"


def mac(comment, lines=(), pick=1, agree=None, mode="EDIT"):
    body = f"COMMENT: {comment}\n"
    if agree is True:
        return body + "AGREE: YES\n"
    if agree is False:
        body += "AGREE: NO\n"
    if lines:
        body += f"PICK: {pick}\n{mode}:\n" + "\n".join(lines) + "\n"
    return body


GOAL = [
    "JAB: Your last scene was one lonely cube, PC.\nTHEME: Snowman\nGOAL: A snowman on a snowy hill\n"
    "DONE WHEN: body, head, carrot nose and the head turns\nTITLE_JA: ゆきだるま\nDONE_JA: 体と頭と鼻、頭が動く\nLINES: 20\nAGREE: YES",
    "JAB: Mac, 'snowy hill' with no hill is greedy.\nTHEME: Snowman\nGOAL: A snowman\n"
    "DONE WHEN: body, head, carrot nose and the head turns\nTITLE_JA: ゆきだるま\nDONE_JA: 体と頭と鼻、頭が動く\nLINES: 20\nAGREE: NO",
    "JAB: Fine, but my wording was cleaner.\nTHEME: Snowman\nGOAL: A snowman\n"
    "DONE WHEN: body, head, carrot nose and the head turns\nTITLE_JA: ゆきだるま\nDONE_JA: 体と頭と鼻、頭が動く\nLINES: 20\nAGREE: YES",
]
CODE1 = ["// the body first",
         "const snow = new THREE.MeshStandardMaterial({ color: 0xffffff });",
         "const body = new THREE.Mesh(new THREE.SphereGeometry(0.8, 32, 20), snow);",
         "body.position.set(0, -0.3, 0);",
         "scene.add(body);"]
HEAD = ["@@ insert after 4",
        "const head = new THREE.Mesh(new THREE.SphereGeometry(0.5, 32, 20), snow);",
        "head.position.set(0, 0.85, 0);",
        "scene.add(head);"]
BAD = ["@@ insert after 7", "const sign = new THREE.TextGeometry(1);", "scene.add(sign);"]
NOSE = ["@@ insert after 7",
        "const nose = new THREE.Mesh(new THREE.ConeGeometry(0.07, 0.4, 16), new THREE.MeshStandardMaterial({ color: 0xff8800 }));",
        "nose.position.set(0, 0.85, 0.5);",
        "nose.rotation.x = Math.PI / 2;",
        "scene.add(nose);"]
TURN = ["@@ replace 3", "body.position.set(0, -0.4, 0);",
        "@@ insert after 11",
        "const ground = new THREE.Mesh(new THREE.CircleGeometry(4, 32), new THREE.MeshStandardMaterial({ color: 0xccf0ff }));",
        "ground.rotation.x = -Math.PI / 2;",
        "ground.position.y = -1.1;",
        "scene.add(ground);",
        "const sun = new THREE.DirectionalLight(0xfff2d0, 1.1);",
        "sun.position.set(3, 6, 2);",
        "scene.add(sun);",
        "scene.add(new THREE.AmbientLight(0x88aacc, 0.5));",
        "camera.position.set(0, 1.6, 6);",
        "camera.lookAt(0, 0.4, 0);",
        "return function update(t, dt) { head.rotation.y = Math.sin(t) * 0.4; };"]
# 5 cycles (one rejected edit; Mac keeps going), then PC says NONE and Mac agrees (cycle 6)
CYCLES = [
    (pc("Empty scene, Mac? Very minimal.", ["a body", "a head", "a carrot nose"], 1),
     mac("Someone has to start, PC.", CODE1, 1, mode="CODE")),
    (pc("Mac, one ball is a pebble, not a snowman.", ["a head", "a carrot nose", "movement"], 1),
     mac("Patience, the head is coming.", HEAD, 1)),
    (pc("Mac, the head floats on nothing.", ["a carrot nose", "movement"], 1),
     mac("A name sign will explain it.", BAD, 1)),
    (pc("A sign is out, Mac.", ["a carrot nose", "movement"], 1),
     mac("Fine, a nose.", NOSE, 1)),
    (pc("Mac, that nose points at the sky.", ["movement"], 1),
     mac("It looks up to you.", TURN, 1)),
    (pc("Annoyingly complete, Mac.", None),
     mac("I'll take that as a compliment.", agree=True)),
]


class Script:
    """偽の streamer。台本の返事を一つずつ返し、呼ばれ方（宛先・枠・プロンプト）を覚える。"""

    def __init__(self, replies):
        self.replies = list(replies)
        self.calls = []

    def __call__(self, url, model, system, user, max_tokens, timeout, stats, should_stop=lambda: False, gate=None,
                 slot=None, grace=1.5, max_lines=None):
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


def module(work):
    p = cc.module_path(work)
    return p.read_text() if p.exists() else None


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
    def test_goal_has_japanese_title_and_done(self):
        g = C.parse_goal("```\n" + GOAL[0] + "\n```")
        self.assertEqual((g["theme"], g["goal"], g["agree"]), ("Snowman", "A snowman on a snowy hill", True))
        self.assertEqual((g["title_ja"], g["done_ja"], g["lines"]), ("ゆきだるま", "体と頭と鼻、頭が動く", 20))
        self.assertEqual(C.parse_goal("TITLE_JA: 「" + "あ" * 40 + "」")["title_ja"], "あ" * 16)
        self.assertIs(C.parse_goal("AGREE: NO")["agree"], False)
        self.assertEqual(C.parse_goal("GOAL: 詩を書く write a poem 🙂")["goal"], "write a poem")
        self.assertEqual(C.parse_lines_value("5"), C.LINES_MIN)
        self.assertEqual(C.parse_lines_value("999 lines"), C.line_budget())
        self.assertEqual(C.parse_lines_value("at least 48"), 48)
        self.assertIsNone(C.parse_lines_value("none"))
        self.assertIsNone(C.parse_goal("THEME: x")["lines"])
        cur = {"theme": "t", "goal": "g", "done_when": "d", "title_ja": "", "done_ja": "", "lines": 40}
        self.assertEqual(C.merge_goal(cur, {"goal": "", "lines": None})["lines"], 40)
        self.assertEqual(C.merge_goal(cur, {"goal": "", "lines": 80})["lines"], 80)

    def test_pc_opinion_has_no_code(self):
        r = C.parse_pc(pc("j", ["a", "b", "c"], 2))
        self.assertEqual((r["missing"], r["pick"], r["pick_text"], r["add"], r["none"], r["fumble"]),
                         (["a", "b", "c"], 2, "b", [], False, False))
        n = C.parse_pc("JAB: ok\nMISSING: NONE\nPICK: 1\nEDIT:\n@@ insert after 1\nfetch(1);")
        self.assertTrue(n["none"])
        self.assertEqual(n["add"], [])
        self.assertTrue(C.parse_pc("blah blah")["fumble"])

    def test_mac_edit_code_and_agree(self):
        r = C.parse_mac(mac("ok", HEAD, 2), ["a", "b", "c"])
        self.assertEqual((r["comment"], r["pick"], r["pick_text"], r["mode"], r["agree"], r["fumble"]),
                         ("ok", 2, "b", "edit", None, False))
        self.assertEqual(r["lines"], HEAD)
        r = C.parse_mac(mac("ok", CODE1, 1, mode="CODE"), ["a"])
        self.assertEqual((r["mode"], r["lines"]), ("code", CODE1))
        # everything after EDIT: is code (a line that looks like a key stays code), END stops it
        r = C.parse_mac("COMMENT: c\nPICK: 1\nEDIT:\n@@ insert after 0\nconst x = 1;\nPICK: 2\nEND\nstray", ["a", "b"])
        self.assertEqual(r["lines"], ["@@ insert after 0", "const x = 1;", "PICK: 2"])
        # a bare hunk with no EDIT: header still counts
        self.assertEqual(C.parse_mac("COMMENT: j\nPICK: 1\n@@ delete 1", ["a"])["mode"], "edit")
        yes = C.parse_mac("COMMENT: enough\nAGREE: YES\nPICK: 1\nEDIT:\n@@ delete 1", ["a"], pc_none=True)
        self.assertIs(yes["agree"], True)
        self.assertEqual(yes["lines"], [])
        self.assertTrue(C.parse_mac("COMMENT: x\nAGREE: NO")["fumble"])
        self.assertTrue(C.parse_mac("blah blah")["fumble"])

    def test_edit_code_checks_before_anything_lands(self):
        base = cc.check("\n".join(CODE1)).body
        ok = C.edit_code(base, C.parse_mac(mac("c", HEAD), ["a"]))
        self.assertTrue(ok["ok"])
        self.assertIn("const head", ok["code"])
        self.assertTrue(ok["summary"].startswith("insert after 4 (+3 -0)"))
        self.assertEqual(ok["add"][1], "+ " + HEAD[1][:54])
        for lines, why in ((["@@ insert after 4"] + BAD[1:], "TextGeometry"), (["@@ insert after 4", "fetch(1);"], "fetch"),
                           (["@@ insert after 4", "scene['constructor'] = 1;"], "string"),
                           (["@@ replace 9", "x"], "bad_range"), (["@@ insert after 4", "const s = `${1}`;"], "template")):
            r = C.edit_code(base, C.parse_mac(mac("c", lines), ["a"]))
            self.assertFalse(r["ok"], lines)
            self.assertIn(why, r["reason"])
        self.assertEqual(C.edit_code(base, C.parse_mac("COMMENT: c", ["a"]))["reason"], "no_edit")

    def test_salvage_keeps_passing_lines_when_one_line_is_ng(self):
        # P 12/6 7:02: 1行（window）のNGで追加ぜんぶ捨てると、作品がゼロ行のまま止まる
        lines = ["const sand = new THREE.Mesh(new THREE.PlaneGeometry(10, 10), new THREE.MeshStandardMaterial({ color: 0xd2b48c }));",
                 "sand.rotation.x = -Math.PI / 2;", "scene.add(sand);",
                 "const c = window.makeCanvas();", "c.width = 64;",
                 "const rock = new THREE.Mesh(new THREE.SphereGeometry(0.5, 8, 6), new THREE.MeshStandardMaterial({ color: 0x666666 }));",
                 "scene.add(rock);"]
        m = C.parse_mac(mac("c", lines, mode="CODE"), ["a"])
        self.assertFalse(C.edit_code("", m)["ok"], "salvage is off by default")
        ed = C.edit_code("", m, salvage=True)
        self.assertTrue(ed["ok"], ed)
        self.assertNotIn("window", ed["code"])
        self.assertIn("scene.add(rock);", ed["code"])
        self.assertEqual(ed["salvaged"], ["const c = window.makeCanvas();", "c.width = 64;"],
                         "lines that use the dropped name go too")
        self.assertIn("salvaged", ed["summary"])
        cc.check(ed["code"])
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40)
        mac_res = dict(m, code=ed["code"], add=ed["add"], fumble=False, salvage_feedback=ed["feedback"], reason="")
        C.apply_cycle(p, {"jab": "", "missing": [], "none": False, "fumble": False}, mac_res)
        self.assertEqual(C.code_line_count(p["code"]), 5)
        self.assertTrue(C.has_pending(p))
        self.assertIn("window", C.pc_user(p))
        self.assertFalse(p["turns"][-1]["fumble"])

    def test_truncated_tail_is_auto_closed_not_cut(self):
        lines = ["const a = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial({ color: 0xffffff }));",
                 "scene.add(a);", "const b = new THREE.Group();", "b.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1),",
                 "  new THREE.MeshStandardMaterial({ color: 0x00ff00"]
        m = C.parse_mac(mac("c", lines, mode="CODE"), ["a"])
        ed = C.edit_code("", m)
        self.assertTrue(ed["ok"], ed)                       # 弾かず、括弧を閉じて通す（P 12/6）
        self.assertIn("brackets auto-closed", ed["add"][0])
        self.assertIn("color: 0x00ff00", ed["code"])
        self.assertEqual(ed["code"].split("\n")[-1], "})));")
        cc.check(ed["code"])

    def test_salvage_fails_when_nothing_passes_or_nothing_new(self):
        m = C.parse_mac(mac("c", ["const c = window.body;"], mode="CODE"), ["a"])
        self.assertFalse(C.edit_code("", m, salvage=True)["ok"])
        base = cc.check("const a = 1;\nscene.add(a);").body
        m = C.parse_mac(mac("c", ["@@ insert after 2", "const c = window.body;"]), ["a"])
        self.assertFalse(C.edit_code(base, m, salvage=True)["ok"], "salvaged code equals the live code: no progress")

    def test_empty_piece_still_closes_on_the_time_cap(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40, started_at=time.time() - C.STALL_SECS - 1)
        out = C.apply_cycle(p, {"jab": "", "missing": [], "none": False, "fumble": False},
                            {"fumble": True, "reason": "ng:window@3", "feedback": [], "add": []})
        self.assertEqual(out, "complete")
        self.assertEqual(p["close_why"], "time")

    def test_model_code_is_never_executed_by_python(self):
        for mod in (C, cc):
            tree = ast.parse(Path(mod.__file__).read_text())
            for n in ast.walk(tree):
                if isinstance(n, ast.Call) and isinstance(n.func, ast.Name):
                    self.assertNotIn(n.func.id, ("exec", "eval", "compile", "__import__", "open_code"))
                if isinstance(n, (ast.Import, ast.ImportFrom)):
                    names = [a.name for a in n.names] + ([n.module] if isinstance(n, ast.ImportFrom) and n.module else [])
                    for nm in names:
                        self.assertNotIn(nm.split(".")[0],
                                         ("subprocess", "importlib", "pickle", "socket", "ctypes", "marshal"))

    def test_helper_hands_code_to_the_page_only_as_checked_data(self):
        src = (Path(C.__file__).parent / "browser_src_helper.py").read_text()
        self.assertIn("checked_module(raw)", src)
        self.assertIn('window.applyModule({json.dumps(wrapped, ensure_ascii=True)}', src)
        self.assertIn("--proxy-server=http://127.0.0.1:9", src)
        self.assertIn("--host-resolver-rules=MAP * ~NOTFOUND", src)


class Rules(unittest.TestCase):
    def piece(self, code=""):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", theme="t", code=code)
        return p

    def pc_res(self, none=False, missing=("m",)):
        return {"jab": "j", "missing": [] if none else list(missing), "none": none, "pick": 0 if none else 1,
                "pick_text": "" if none else missing[0], "add": [], "fumble": False}

    def mac_res(self, code="const a = 1;", agree=None, fumble=False):
        return {"comment": "c", "agree": agree, "missing": [], "none": False, "pick": 1, "pick_text": "m",
                "add": [] if agree is True or fumble else ["EDIT new"], "code": None if fumble else code,
                "fumble": fumble}

    def _n_lines(self, n):
        return "\n".join(f"const a{i} = {i};" for i in range(n))

    def test_complete_only_when_pc_says_none_and_mac_agrees_in_the_same_cycle(self):
        p = self.piece()
        p["lines"] = C.LINES_MIN
        self.assertIsNone(C.apply_cycle(p, self.pc_res(), self.mac_res()))
        self.assertEqual(p["code"], "const a = 1;")
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(code="const b = 2;", agree=False)))
        self.assertEqual(p["code"], "const b = 2;")
        p["code"] = self._n_lines(C.LINES_MIN)
        self.assertEqual(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(agree=True, code=None)), "complete")
        self.assertEqual(p["code"], self._n_lines(C.LINES_MIN))

    def test_complete_when_pc_says_none_and_lines_are_met_without_mac_agree(self):
        p = self.piece(self._n_lines(C.LINES_MIN))
        p["lines"] = C.LINES_MIN
        self.assertEqual(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(agree=False, code=None)), "complete")

    def test_fumble_always_records_a_reason(self):
        p = self.piece("const a = 1;")
        C.apply_cycle(p, self.pc_res(), self.mac_res(fumble=True))
        self.assertTrue(p["turns"][-1]["fumble"])
        self.assertTrue(p["turns"][-1]["reason"])
        C.apply_cycle(p, {**self.pc_res(), "fumble": True, "reason": "requestAnimationFrame"},
                      self.mac_res(code="const b = 2;"))
        self.assertTrue(p["turns"][-1]["fumble"])
        self.assertEqual(p["turns"][-1]["reason"], "requestAnimationFrame")
        self.assertEqual(p["code"], "const b = 2;")

    def test_three_fumbles_after_lines_met_completes(self):
        p = self.piece(self._n_lines(C.LINES_MIN))
        p["lines"] = C.LINES_MIN
        p["started_at"] = time.time()
        out = None
        for _ in range(C.MAX_FUMBLES_WHEN_LINES_MET):
            out = C.apply_cycle(p, self.pc_res(), self.mac_res(fumble=True))
        self.assertEqual(out, "complete")
        self.assertEqual(p["close_why"], "fumbles")
        self.assertEqual(p["code"], self._n_lines(C.LINES_MIN))

    def test_time_cap_completes_with_last_passing_code(self):
        p = self.piece("const a = 1;")
        p["started_at"] = time.time() - C.STALL_SECS - 1
        out = C.apply_cycle(p, self.pc_res(), self.mac_res(fumble=True))
        self.assertEqual(out, "complete")
        self.assertEqual(p["close_why"], "time")
        self.assertEqual(p["code"], "const a = 1;")

    def test_stall_clock_resets_when_line_count_grows(self):
        p = self.piece("const a = 1;")
        p["lines"] = 100
        old = time.time() - C.STALL_SECS - 10
        p["started_at"] = old
        p["last_grew_at"] = old
        out = C.apply_cycle(p, self.pc_res(), self.mac_res(code=self._n_lines(5)))
        self.assertIsNone(out)
        self.assertGreater(p["last_grew_at"], time.time() - 2)
        self.assertEqual(C.code_line_count(p["code"]), 5)

    def test_stall_clock_does_not_reset_when_lines_do_not_grow(self):
        p = self.piece("const a = 1;")
        p["last_grew_at"] = time.time() - C.STALL_SECS - 1
        p["started_at"] = p["last_grew_at"]
        out = C.apply_cycle(p, self.pc_res(), self.mac_res(fumble=True))
        self.assertEqual(out, "complete")
        self.assertEqual(p["close_why"], "time")
        self.assertEqual(p["code"], "const a = 1;")

    def test_mac_prompt_asks_for_128_lines(self):
        sys = C.mac_system()
        self.assertIn(f"up to {C.MAC_EDIT_LINES} lines", sys)
        self.assertNotIn("about 150", sys)

    def test_identical_reject_is_never_dropped(self):
        # P 12/6 12:12: 同じ落ちでも pending を捨てない（二重には足さない）
        p = self.piece("const a = 1;")
        rows = [{"no": None, "text": "// const ember = new THREE.Float32Array(12);"},
                {"no": None, "text": "// NG(unbalanced@117): 括弧が合わん"},
                {"no": 1, "text": "const a = 1;"}]
        C.append_feedback(p, rows, "unbalanced@117")
        C.append_feedback(p, rows, "unbalanced@117")
        self.assertTrue(C.has_pending(p))
        groups = C.pending_groups(p)
        self.assertEqual(sum(len(t) for _, t in groups), 2)

    def test_complete_is_blocked_when_code_is_below_the_line_target(self):
        p = self.piece("const a = 1;\nconst b = 2;")
        p["lines"] = C.LINES_MIN
        self.assertEqual(C.code_line_count(p["code"]), 2)
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(agree=True, code=None)))
        self.assertEqual(p["code"], "const a = 1;\nconst b = 2;")

    def test_complete_when_line_target_is_reached(self):
        body = self._n_lines(C.LINES_MIN)
        # 空行は行数に入らない
        p = self.piece("\n".join(body.splitlines()[:10] + [""] + body.splitlines()[10:]))
        p["lines"] = C.LINES_MIN
        self.assertEqual(C.code_line_count(p["code"]), C.LINES_MIN)
        self.assertEqual(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(agree=True, code=None)), "complete")

    def test_line_target_defaults_and_clamps(self):
        self.assertEqual(C.piece_line_target(C.new_piece("maru3")), C.LINES_DEFAULT)
        self.assertEqual(C.clamp_lines(1), C.LINES_MIN)
        self.assertEqual(C.clamp_lines(C.LINES_MAX + 10), C.line_budget())
        self.assertLessEqual(C.line_budget(), C.LINES_MAX)
        self.assertLessEqual(C.line_budget() * C.BYTES_PER_LINE, cc.MAX_BYTES)

    def test_fixed_special_honors_600_line_goal(self):
        p = self.piece(self._n_lines(250))
        p.update(lines=600, special_fixed_title=True, turn=4)
        p["browser_broken"] = False
        p["last_ok_sig"] = cc.sig_of(p["code"].rstrip("\n") + "\n")
        self.assertEqual(C.piece_line_target(p), 600)
        self.assertFalse(C.lines_met(p))
        self.assertIsNone(C.should_close(p))
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(agree=True, code=None)))
        p["code"] = self._n_lines(600)
        p["last_ok_sig"] = cc.sig_of(p["code"].rstrip("\n") + "\n")
        self.assertTrue(C.lines_met(p))
        self.assertEqual(C.should_close(p), "complete")
        self.assertEqual(C.piece_line_target({"lines": 600}), C.LINES_MAX)

    def test_none_on_an_empty_scene_does_not_count(self):
        p = self.piece()
        self.assertIsNone(C.apply_cycle(p, self.pc_res(none=True), self.mac_res(code=None, agree=True)))
        self.assertFalse(p["turns"][-1]["none"])

    def test_a_fumble_changes_nothing(self):
        p = self.piece("const a = 1;")
        C.apply_cycle(p, self.pc_res(), self.mac_res(fumble=True))
        self.assertEqual(p["code"], "const a = 1;")
        self.assertTrue(p["turns"][-1]["fumble"])
        self.assertEqual(p["turns"][-1]["add"], [])

    def test_cycle_cap_closes_the_piece(self):
        p = self.piece()
        out = None
        for _ in range(C.MAX_TURNS):
            out = C.apply_cycle(p, self.pc_res(), self.mac_res())
        self.assertEqual(out, "cap")


class Context(unittest.TestCase):
    def big_code(self):
        lines, i = [], 0
        while len("\n".join(lines)) < cc.MAX_BYTES - 260:
            lines.append(f"const box{i} = new THREE.Mesh(new THREE.BoxGeometry(0.3, 0.3, 0.3), mat);")
            lines.append(f"box{i}.position.set({i % 7 - 3}, {i % 5 * 0.4}, 0); scene.add(box{i});")
            i += 1
        body = "const mat = new THREE.MeshStandardMaterial({ color: 0x4488ff });\n" + "\n".join(lines)
        return cc.check(body).body

    def test_pc_prompt_stays_small_even_when_the_code_is_huge(self):
        code = self.big_code()
        self.assertGreater(len(code), cc.MAX_BYTES - 300)
        p = C.new_piece("maru3")
        p.update(goal="A city of many boxes", done_when="at least forty boxes in rows and a moving light", theme="City",
                 code=code, turns=[{"t": 1, "add": ["EDIT insert after 3 (+12 -0)"] + ["+ " + "x" * 52] * 4}])
        text = C.pc_user(p, "NOTE: in the browser this code did NOT run: x. Fix that first.")
        size = len(C.pc_system()) + len(text)
        self.assertLess(size / 3 + C.PC_TOKENS, 3500, size)
        self.assertNotIn("CODE now (indentation removed)", text)
        # 通った本文は渡さない（途中の行がプロンプトに出てこない）
        mid = [ln for ln in code.splitlines() if ln.startswith("const box50 ")]
        if mid:
            self.assertNotIn(mid[0], text)
        self.assertIn("NAMES:", text)
        self.assertIn("CODE LINES:", text)

    def test_pc_gets_a_summary_and_mac_gets_numbered_code(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", code="const a = 1;\nif (1) {\n    scene.add(a);\n}")
        pc_p = C.pc_user(p)
        self.assertNotIn("scene.add(a);", pc_p)
        self.assertNotIn("CODE now (indentation removed)", pc_p)
        self.assertIn("NAMES: a", pc_p)
        self.assertIn("CODE LINES:", pc_p)
        self.assertIn("  3|     scene.add(a);", C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"}))
        self.assertIn("CODE LINES:", C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"}))
        self.assertIn("Start with CODE:", C.mac_user(C.new_piece("maru3") | {"goal": "g", "done_when": "d"}, {}))

    def test_contract_is_in_the_mac_prompt(self):
        s = C.mac_system()
        for w in ("build(THREE, scene, camera, Math, document, STAGE)", "return function update(t, dt)", "FORBIDDEN",
                  "fillText", "TextGeometry", "fix every other", "STAGE.shader", "STAGE.hex",
                  "masked to X", "@@ replace", "arr[i]", "Skeleton:", "minimum CODE LINES"):
            self.assertIn(w, s)
        self.assertIn("LINES:", C.goal_system("maru3", 1))
        self.assertIn("ライブコンビ漫才コーディング", C.goal_system("maru3", 1) + C.mac_system() + C.pc_system())
        self.assertIn("8 lines", C.goal_system("maru3", 1))

    def test_browser_note_only_for_this_code(self):
        with tempfile.TemporaryDirectory() as td:
            code = cc.check("\n".join(CODE1)).body
            self.assertEqual(C.browser_note(td, code), "")
            cc.status_path(td).parent.mkdir(parents=True)
            cc.status_path(td).write_text(json.dumps({"sig": cc.sig_of(code + "\n"), "state": "dropped",
                                                      "reason": "update_slow"}))
            self.assertIn("too slow", C.browser_note(td, code))
            self.assertEqual(C.browser_note(td, code + "\nscene.add(body);"), "")
            err = "SyntaxError: Unexpected token ';'. Expected ')' to end an argument list."
            cc.status_path(td).write_text(json.dumps({"sig": cc.sig_of(code + "\n"), "state": "rejected",
                                                      "reason": "syntax", "error": err}))
            note = C.browser_note(td, code)
            self.assertIn("it is not valid JavaScript", note)
            self.assertIn(err, note)
            mac_p = C.mac_user({"goal": "g", "done_when": "d", "lines": 40, "turn": 0, "code": code, "feedback": []},
                               {"missing": ["x"], "pick": 1, "pick_text": "x"}, note)
            self.assertIn(err, mac_p)
            self.assertIn("did NOT run", mac_p)


class Lifecycle(Env, unittest.TestCase):
    def test_goal_then_cycles_then_complete_then_next_goal(self):
        sc = Script(GOAL + flat(CYCLES))
        subj, st = self.take(sc)
        self.assertEqual(st["result"], "goal")
        s = C.load_state(self.work)
        self.assertEqual((s["phase"], s["piece"]["title_ja"], s["piece"]["done_ja"], s["piece"]["lines"]),
                         ("build", "ゆきだるま", "体と頭と鼻、頭が動く", 20))
        self.assertIsNone(module(self.work), "nothing to show before Mac's first edit")
        seen = []
        for i in range(6):
            subj, st = self.take(sc)
            seen.append(module(self.work))
            if i == 0:
                self.assertEqual(seen[-1], cc.check("\n".join(CODE1)).body + "\n")
                self.assertNotIn("the body first", seen[-1], "comments are stripped")
        self.assertEqual(st["result"], "complete")
        self.assertEqual(seen[2], seen[1], "the rejected TextGeometry edit changed nothing")
        self.assertNotIn("TextGeometry", seen[3])
        self.assertIn("return function update", seen[4])
        s = C.load_state(self.work)
        self.assertEqual((s["n"], s["phase"], s["piece"]["first"], s["next_actor"]), (1, "goal", "robo", "robo"))
        self.assertEqual(s["last_lines"], 20)
        self.assertEqual(s["last_code"] + "\n", seen[4])
        arch = sorted((self.work / "coop_build" / "archive").glob("*"))
        self.assertEqual([a.suffix for a in arch], [".js", ".json", ".txt"])
        rec = json.loads(arch[1].read_text())
        self.assertEqual((rec["title_ja"], rec["result"]), ("ゆきだるま", "complete"))
        self.assertTrue(rec["turns"][2]["fumble"])
        self.assertIn("TextGeometry", rec["turns"][2]["reason"])
        self.assertEqual(arch[0].read_text(), seen[4])
        # the finished picture stays up during the next goal talk
        self.take(Script(GOAL[:2]), key="robo")
        self.assertEqual(module(self.work), seen[4])

    def test_left_column_has_goal_on_top_then_this_turn(self):
        sc = Script(GOAL + flat(CYCLES[:2]))
        self.take(sc)
        self.take(sc)
        subj, st = self.take(sc)
        ev = [e for e in events(self.work) if e.get("seg") == st["seg"]]
        resets = [i for i, e in enumerate(ev) if e["t"] == "reset" and e.get("code")]
        mac_part = [e["text"] for e in ev[resets[-1] + 1:] if e["t"] == "line" and not e.get("card")]
        self.assertTrue(mac_part[0].startswith("# GOAL: A snowman"))
        self.assertTrue(mac_part[1].startswith("# DONE: body, head"))
        self.assertIn("# NEED:", mac_part)
        self.assertIn("# >> 1. a head", mac_part)
        self.assertIn("# cycle 2: Mac edits", mac_part)
        self.assertIn("# COMMENT: Patience, the head is coming.", mac_part)
        self.assertIn("# @@ insert after 4", mac_part)
        self.assertIn("# EDIT: insert after 4 (+3 -0)", mac_part)
        pc_part = [e["text"] for e in ev[resets[-2] + 1:resets[-1]] if e["t"] == "line" and not e.get("card")]
        self.assertTrue(pc_part[0].startswith("# GOAL:"))
        self.assertIn("# JAB: Mac, one ball is a pebble, not a snowman.", pc_part)
        for e in ev:
            if e["t"] == "line":
                self.assertTrue(e["text"].isascii(), e["text"])
                self.assertNotIn("//", e["text"])
        card = [e["text"] for e in ev if e["t"] == "line" and e.get("card")]
        self.assertIn("-- scene (from the code) --", card)
        self.assertIn("| sphere x2", card)

    def test_desk_events_carry_shape_live_lines_and_the_changed_range(self):
        # P 12/6 11:21: whole-code bars + zoom window. Bars carry shape only; texts are display_line (ASCII, no comments).
        sc = Script(GOAL + flat(CYCLES[:2]))
        self.take(sc)
        self.take(sc)
        before = C.load_state(self.work)["piece"]["code"]
        subj, st = self.take(sc)
        ev = [e for e in events(self.work) if e.get("seg") == st["seg"]]
        desks = [i for i, e in enumerate(ev) if e["t"] == "desk"]
        self.assertGreaterEqual(len(desks), 3, "turn start, edit start, after the edit")
        self.assertEqual(ev[desks[0] - 1]["t"], "start")
        live = [e for e in ev if e["t"] == "code" and e["m"].endswith(":1")]
        self.assertTrue(live, "Mac's streamed code lines go out one by one")
        self.assertTrue(all(i > desks[1] and i < desks[-1] for i, e in enumerate(ev) if e in live))
        after = C.load_state(self.work)["piece"]["code"]
        last = ev[desks[-1]]
        self.assertEqual(last["shape"], C.code_shape(after))
        self.assertEqual(last["shape"].count(",") + 1, len(after.split("\n")))
        spans = C.changed_spans(before, after)
        self.assertTrue(spans)
        self.assertEqual(last["mark"], ",".join(f"{a}-{b}" for a, b in spans))
        self.assertEqual(last["meta"], f"{C.code_line_count(after)}:{sum(b - a for a, b in spans)}")
        tail = [e for e in ev[desks[-1] + 1:] if e["t"] == "code"]
        self.assertTrue(tail and all(e["m"].endswith(":0") for e in tail))
        self.assertLessEqual(len(tail), C.DESK_ZOOM_LINES)
        for e in ev:
            if e["t"] == "code":
                self.assertTrue(e["text"].isascii())
                self.assertNotIn("//", e["text"])

    def test_code_shape_and_changed_spans(self):
        self.assertEqual(C.code_shape(""), "")
        self.assertEqual(C.code_shape("a\n  bb\n\n\tc"), "0:1,2:2,0:0,4:1")
        self.assertEqual(C.line_shape(" " * 99 + "x" * 999), (C.DESK_IND_MAX, C.DESK_LEN_MAX))
        self.assertEqual(C.changed_spans("a\nb\nc", "a\nB\nc\nd"), [(1, 2), (3, 4)])
        self.assertEqual(C.changed_spans("", "x\ny"), [(0, 2)])

    def test_rejected_edit_is_shown_and_counts_as_a_fumble(self):
        sc = Script(GOAL + flat(CYCLES[:3]))
        for _ in range(4):
            subj, st = self.take(sc)
        texts = [e["text"] for e in events(self.work) if e.get("seg") == st["seg"] and e["t"] == "line"]
        self.assertTrue(any(t.startswith("!! edit rejected: ng_text:TextGeometry") for t in texts), texts)
        self.assertTrue(C.load_state(self.work)["piece"]["turns"][-1]["fumble"])

    def test_requests_go_to_each_machines_own_slot_and_pc_stays_short(self):
        sc = Script(GOAL + flat(CYCLES[:1]))
        self.take(sc)
        self.take(sc)
        pc_call, mac_call = sc.calls[-2], sc.calls[-1]
        self.assertEqual((pc_call["url"], pc_call["slot"], pc_call["max"]), (BRAINS["robo"][0], sp.DRAW_SLOT["robo"], C.PC_TOKENS))
        self.assertEqual((mac_call["url"], mac_call["slot"], mac_call["max"]), (BRAINS["maru3"][0], sp.DRAW_SLOT["maru3"], C.MAC_TOKENS))

    def test_mc_summary_comes_from_the_code(self):
        sc = Script(GOAL + flat(CYCLES[:2]))
        for _ in range(3):
            self.take(sc)
        info = C.snapshot(self.work)
        self.assertEqual(info["summary_ja"], "コードには球2つ")
        self.assertEqual(info["lines"], 20)
        # 制作中（2サイクル目以降）の頭は司会が言わない
        self.assertGreater(info["turn"], 0)
        self.assertIsNone(sp.mc_start(sp.Subject.coop("robo", info), {"maru3": "Mac", "robo": "PC"}))
        spoken = dict(info)
        spoken["turn"] = 0
        spoken["last_coop_result"] = ""
        text, kind = sp.mc_start(sp.Subject.coop("robo", spoken), {"maru3": "Mac", "robo": "PC"})
        self.assertEqual(kind, "llm")
        self.assertIn("ライブコンビ漫才コーディング、第", text)
        self.assertIn("いま作っているのは「ゆきだるま」", text)
        self.assertIn("完成の条件は、体と頭と鼻、頭が動く", text)
        self.assertIn("コードは20行以上", text)
        self.assertIn("いまの様子は、コードには球2つ", text)

    def test_cap_is_closed_by_the_mc(self):
        cyc = [(pc("again", ["more"]), mac("ok", ["@@ insert after 0", f"const k{i} = 1;"] if i else CODE1, mode="EDIT" if i else "CODE"))
               for i in range(C.MAX_TURNS)]
        sc = Script(GOAL + flat(cyc))
        self.take(sc)
        for _ in range(C.MAX_TURNS):
            subj, st = self.take(sc)
        self.assertEqual(st["result"], "cap")
        self.assertIn("16回に来たので", sp.mc_end({"subject": subj, "ok": True}, {"maru3": "Mac", "robo": "PC"})[0])

    def test_network_error_keeps_finished_cycles(self):
        sc = Script(GOAL + flat(CYCLES[:1]) + [urllib.error.URLError("down")])
        self.take(sc)
        self.take(sc)
        before = module(self.work)
        subj, st = self.take(sc)
        self.assertFalse(st["ok"])
        self.assertEqual(C.load_state(self.work)["piece"]["turn"], 1)
        self.assertEqual(module(self.work), before)


class Fuse(Env, unittest.TestCase):
    def test_a_take_the_fuse_stopped_is_rolled_back_with_its_code(self):
        sc = Script(GOAL + flat(CYCLES[:2]))
        self.take(sc)
        self.take(sc)
        first = module(self.work)
        self.take(sc)
        self.assertIn("const head", module(self.work))
        seg = C.load_state(self.work)["last_seg"]
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg, "reason": "x"}) + "\n")
        subj, st = self.take(Script(flat([CYCLES[1]])))
        self.assertTrue(st["rolled_back"])
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["turn"], 2)          # rolled back to 1, then this take ran cycle 2 again

    def test_rollback_restores_the_module_file_before_anything_else(self):
        sc = Script(GOAL + flat(CYCLES[:2]))
        for _ in range(3):
            self.take(sc)
        seg = C.load_state(self.work)["last_seg"]
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg}) + "\n")
        first_code = cc.check("\n".join(CODE1)).body + "\n"
        subj, st = self.take(Script([urllib.error.URLError("down")]))   # roll back, then the PC call fails
        self.assertTrue(st["rolled_back"])
        self.assertEqual(module(self.work), first_code)

    def test_a_tripped_completion_is_unarchived(self):
        sc = Script(GOAL + flat(CYCLES))
        for _ in range(7):
            self.take(sc)
        self.assertEqual(len(list((self.work / "coop_build" / "archive").glob("*.js"))), 1)
        seg = C.load_state(self.work)["last_seg"]
        (self.work / "selfportrait" / "blocked.jsonl").write_text(json.dumps({"seg": seg}) + "\n")
        subj, st = self.take(Script([urllib.error.URLError("down")]))
        self.assertTrue(st["rolled_back"])
        self.assertEqual(list((self.work / "coop_build" / "archive").glob("*")), [])
        self.assertEqual(C.load_state(self.work)["phase"], "build")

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

    def test_coop_only_mode_is_coop_every_take(self):
        ks, _ = self.kinds(12, coop=lambda: {"phase": "build", "step": 2}, coop_only=True, viewer="cats",
                           roulette=lambda: [], sumgame=lambda: [], kikaku=True)
        self.assertEqual(ks, ["coop"] * 12)
        r = sp.Rotation(rng=__import__("random").Random(1))
        self.assertIsNone(r.next(coop=None, coop_only=True), "coop off -> nothing, never a self-portrait")
        self.assertIsNone(r.next(down=frozenset({"robo"}), coop=lambda: {}, coop_only=True))

    def test_coop_only_switch(self):
        import tempfile
        with tempfile.TemporaryDirectory() as td:
            self.assertFalse(C.coop_only(td))
            (Path(td) / "coop.only").write_text("")
            self.assertTrue(C.coop_only(td))
        os.environ["MANZAI_COOP_ONLY"] = "1"
        try:
            self.assertTrue(C.coop_only("/nonexistent"))
        finally:
            os.environ.pop("MANZAI_COOP_ONLY")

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


class CpuLoad(Env, unittest.TestCase):
    def tearDown(self):
        C.cpu_load = self._orig_cpu_load
        super().tearDown()

    def setUp(self):
        self._orig_cpu_load = C.cpu_load
        super().setUp()

    def _set_load(self, pct, headroom, ncpu=8):
        load1 = (pct / 100.0) * ncpu
        C.cpu_load = lambda: {"pct": pct, "headroom": headroom, "load1": load1, "ncpu": ncpu}
        return C.cpu_load()

    def test_line_bounds_rise_only_with_headroom(self):
        busy = {"pct": 85, "headroom": False, "load1": 6.8, "ncpu": 8}
        free = {"pct": 25, "headroom": True, "load1": 2.0, "ncpu": 8}
        self.assertEqual(C.raised_lines(40), 50)
        self.assertEqual(C.raised_lines(50), 63)
        self.assertEqual(C.raised_lines(160), 200)
        self.assertEqual(C.raised_lines(250), C.line_budget())
        self.assertEqual(C.raised_lines(C.line_budget()), C.line_budget())
        self.assertEqual(C.raised_lines(C.line_budget() * 2), C.line_budget())
        self.assertLessEqual(C.raised_lines(C.line_budget()), C.line_budget())
        self.assertEqual(C.line_bounds(40, free), (50, 50))
        self.assertEqual(C.line_bounds(40, busy), (C.LINES_MIN, 40))
        self.assertEqual(C.line_bounds(0, free), (C.LINES_MIN, C.LINES_DEFAULT))
        self.assertEqual(C.apply_line_floor(20, 50, 50), 50)
        self.assertEqual(C.apply_line_floor(80, 50, 50), 80)
        self.assertEqual(C.apply_line_floor(0, 50, 50), 50)
        self.assertEqual(C.apply_line_floor(20, C.LINES_MIN, 40), 20)

    def test_cpu_load_is_local_and_has_no_extra_process(self):
        info = C.cpu_load()
        self.assertIn("pct", info)
        self.assertIn("headroom", info)
        self.assertIsInstance(info["ncpu"], int)
        self.assertGreaterEqual(info["ncpu"], 1)
        src = Path(C.__file__).read_text()
        self.assertIn("os.getloadavg()", src)
        self.assertNotIn("subprocess", src)
        self.assertNotIn("launchd", src)

    def test_repaired_growth_and_browser_broken_stall(self):
        old = time.time() - C.STALL_SECS - 10
        p = C.new_piece("maru3")
        p["last_grew_at"] = old
        C.note_growth(p, 10, 40, repaired=True)
        self.assertEqual(p["last_grew_at"], old)
        C.note_growth(p, 10, 40, repaired=False)
        self.assertGreater(p["last_grew_at"], old)
        # Even if last_grew_at is fresh, browser_broken with stale last_ok_at closes the piece
        p["turn"] = 3
        p["browser_broken"] = True
        p["last_ok_at"] = old
        self.assertEqual(C.should_close(p), "time")
        p["browser_broken"] = False
        self.assertIsNone(C.should_close(p))

    def test_mc_start_line_episode_and_recent_60m(self):
        line, kind = C.mc_start_line({"phase": "goal", "n": 61, "step": 1, "recent_60m": 7})
        self.assertEqual(kind, "mc")
        self.assertIn("第62回", line)
        self.assertIn("ここ60分で7作品を作っています", line)
        st = {"finished_ts": [100.0, 3500.0, 3650.0, 3700.0]}
        self.assertEqual(C.recent_finished_count(Path("/nonexistent"), st, window_secs=3600.0, now=3750.0), 3)

    def test_turn_edit_budget_ramps_16_32_64_128(self):
        self.assertEqual([C.turn_edit_budget(i) for i in range(5)], [16, 32, 64, 128, 128])
        u0 = C.mac_user(C.new_piece("maru3") | {"goal": "g", "done_when": "d", "turn": 0}, {})
        self.assertIn("AT MOST 16 lines", u0)
        u2 = C.mac_user(C.new_piece("maru3") | {"goal": "g", "done_when": "d", "turn": 2, "code": "const a = 1;"}, {})
        self.assertIn("up to 64 lines", u2)

    def test_delete_cap_half_of_added_lines(self):
        old = "const a = 1;\nconst b = 2;\nconst c = 3;\nconst d = 4;"
        # 2 added, 1 removed (1 <= 2//2) -> OK
        ok_mac = {"mode": "edit", "lines": ["@@ replace 1", "const a = 10;", "const e = 5;"]}
        self.assertTrue(C.edit_code(old, ok_mac)["ok"])
        # 2 added, 2 removed (2 > 2//2) -> rejected
        ng_mac = {"mode": "edit", "lines": ["@@ replace 1-2", "const a = 10;", "const b = 20;"]}
        r = C.edit_code(old, ng_mac)
        self.assertFalse(r["ok"])
        self.assertTrue(r["reason"].startswith("too_many_deletes:"))
        # 0 added, 1 removed -> rejected
        del_mac = {"mode": "edit", "lines": ["@@ delete 1"]}
        self.assertFalse(C.edit_code(old, del_mac)["ok"])
        # allow_rewrite=True bypasses delete cap for broken-scene recovery
        self.assertTrue(C.edit_code(old, ng_mac, allow_rewrite=True)["ok"])

    def test_goal_prompts_carry_the_load_line(self):
        load = {"pct": 25, "headroom": True, "load1": 2.0, "ncpu": 8}
        sys = C.goal_system("maru3", 1, last_lines=40, load=load)
        user = C.goal_user({"theme": "", "goal": "", "done_when": "", "lines": 0}, 1, last_lines=40, load=load)
        self.assertIn("M1のCPU負荷 25%（余裕あり）", user)
        self.assertIn("前回の行数は40。余裕があるので今回の行数は50以上。", user)
        self.assertIn("CPU load is 25% (headroom)", sys)
        self.assertIn("LINES must be at least 50", sys)
        self.assertIn(f"from 50 to {C.line_budget()}", sys)
        self.assertIn("ライブコンビ漫才コーディング", sys)
        self.assertNotIn("共同制作", sys)
        self.assertNotIn("共同制作", user)
        busy = {"pct": 90, "headroom": False, "load1": 7.2, "ncpu": 8}
        user2 = C.goal_user({"theme": "t", "goal": "g", "done_when": "d", "title_ja": "", "done_ja": "", "lines": 40},
                            2, last_lines=40, load=busy)
        self.assertIn("M1のCPU負荷 90%（余裕なし）", user2)
        self.assertIn("負荷があるので行数は前回と同じか、下げてよい。", user2)
        # 引数なしの既存形も「8 lines」契約。上限は line_budget()
        plain = C.goal_system("maru3", 1)
        self.assertIn("8 lines", plain)
        self.assertIn(f"from 20 to {C.line_budget()}", plain)

    def test_headroom_raises_a_too_low_proposal(self):
        self._set_load(25, True)
        st = C.new_state()
        st["last_lines"] = 40
        C.save_state(self.work, st)
        sc = Script(GOAL)
        self.take(sc)
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["lines"], 50)
        self.assertTrue(any("M1のCPU負荷 25%（余裕あり）" in c["user"] for c in sc.calls), sc.calls[0]["user"])
        self.assertTrue(any("50%" not in c["user"] and "25%" in c["user"] for c in sc.calls))
        for e in events(self.work):
            if e["t"] == "line":
                self.assertTrue(e["text"].isascii(), e["text"])

    def test_loaded_cpu_keeps_or_lowers(self):
        self._set_load(90, False)
        st = C.new_state()
        st["last_lines"] = 40
        C.save_state(self.work, st)
        sc = Script(GOAL)  # LINES: 20 を提案 = 下げてよい
        self.take(sc)
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["lines"], 20)
        self.assertTrue(any("M1のCPU負荷 90%（余裕なし）" in c["user"] for c in sc.calls))
        # 提案が無いときは前回の行数を維持
        st = C.new_state()
        st["last_lines"] = 40
        C.save_state(self.work, st)
        no_lines = [x.replace("LINES: 20\n", "") for x in GOAL]
        sc = Script(no_lines)
        self.take(sc)
        self.assertEqual(C.load_state(self.work)["piece"]["lines"], 40)


class Mc(unittest.TestCase):
    NAMES = {"maru3": "Mac", "robo": "PC"}

    def test_start_lines(self):
        a = sp.mc_start(sp.Subject.coop("maru3", {"phase": "goal", "n": 0, "step": 1}), self.NAMES)
        self.assertEqual(a[1], "mc")
        self.assertIn("ライブコンビ漫才コーディング、第1回", a[0])
        # ゴール決めの 2 回目は言わない
        self.assertIsNone(sp.mc_start(sp.Subject.coop("maru3", {"phase": "goal", "n": 0, "step": 1, "goal_log_n": 1}), self.NAMES))
        self.assertIsNone(sp.mc_start(sp.Subject.coop("maru3", {"phase": "goal", "n": 0, "step": 1, "goal": "x"}), self.NAMES))
        # 制作中の途中サイクルは言わない
        self.assertIsNone(sp.mc_start(sp.Subject.coop("robo", {"phase": "build", "turn": 2, "step": 3, "title_ja": "ゆきだるま"}), self.NAMES))
        # ゴール確定の直後の最初の制作サイクルも言わない
        self.assertIsNone(sp.mc_start(sp.Subject.coop("robo", {"phase": "build", "turn": 0, "step": 3, "last_coop_result": "goal",
                                                                "title_ja": "ゆきだるま"}), self.NAMES))
        b = sp.mc_start(sp.Subject.coop("robo", {"phase": "build", "n": 0, "step": 3, "turn": 0, "last_coop_result": ""}), self.NAMES)
        self.assertEqual(b[1], "mc")
        self.assertIn("ライブコンビ漫才コーディング、第3回", b[0])
        self.assertIn("まだ何もありません", b[0])
        c = sp.mc_start(sp.Subject.coop("robo", {"phase": "build", "step": 4, "turn": 0, "last_coop_result": "",
                                                  "title_ja": "ゆきだるま",
                                                  "done_ja": "鼻がある", "summary_ja": "コードには球2つ"}), self.NAMES)
        self.assertEqual(c[1], "llm")
        self.assertIn("ライブコンビ漫才コーディング、第4回", c[0])
        self.assertIn("「ゆきだるま」", c[0])

    def test_end_lines(self):
        def end(result, ok=True, theme="Snowman", turn=4, **kw):
            s = sp.Subject.coop("maru3", {})
            s.outcome = {"result": result, "theme": theme, "turn": turn, **kw}
            return sp.mc_end({"subject": s, "ok": ok}, self.NAMES)
        t, k = end("goal", title_ja="ゆきだるま", done_ja="鼻がある")
        self.assertIn("「ゆきだるま」", t)
        self.assertIn("鼻がある", t)
        self.assertEqual(k, "llm")
        t, k = end("goal")
        self.assertIn("Snowman", t)
        t, k = end("complete", summary_ja="コードには球3つ")
        for w in ("完成", "PCが足りんもの、なし", "Macも同意", "次のお題", "球3つ"):
            self.assertIn(w, t)
        self.assertEqual(k, "llm")
        self.assertNotIn("トークン", t)
        t, k = end("complete", summary_ja="コードには球3つ",
                    tok_s={"robo": 28.4, "maru3": 41.6})
        self.assertIn("PCは毎秒28.4トークン、Macは毎秒41.6トークン。", t)
        self.assertIn("次のお題を決めます。", t)
        self.assertNotIn("最初の一言", t)
        self.assertNotIn("声が", t)
        self.assertEqual(C.tok_s_clause({"robo": 28.0}), "PCは毎秒28.0トークン。")
        self.assertEqual(C.tok_s_of({"tok_s": 30, "timings": {"predicted_per_second": 40}}), 40)
        self.assertEqual(C.tok_s_of({"tokens": 20, "gen_s": 0.5}), 40)
        piece = C.new_piece("maru3")
        C.record_tok_s(piece, "robo", {"tok_s": 20})
        C.record_tok_s(piece, "robo", {"tok_s": 40})
        C.record_tok_s(piece, "maru3", {"tok_s": 42})
        self.assertEqual(C.piece_tok_s(piece), {"robo": 30, "maru3": 42})
        t, k = end("complete", close_why="time", title_ja="焚き火のキャンプ場")
        self.assertIn("完成", t)
        self.assertIn("焚き火のキャンプ場", t)
        self.assertIn("次のお題", t)
        self.assertNotIn("足りんもの", t)
        self.assertEqual(k, "llm")
        self.assertIsNone(end("turns"))
        t, k = end(None, ok=False)
        self.assertIn("止まって", t)
        self.assertIn("ライブコンビ漫才コーディング", t)

    def test_label_is_kana_and_covered_by_the_glyph_atlas(self):
        s = sp.Subject.coop("maru3", {})
        self.assertEqual(s.label_ja(), "ふたりのものづくり")
        self.assertTrue(sp.glyph_covered(s.label_ja()))
        self.assertTrue(s.label_en().isascii())

    def test_board_context_mentions_the_roles(self):
        b = sp.LiveBoard()
        s = sp.Subject.coop("maru3", {"goal": "A snowman"})
        b.begin(s)
        b.add_line("# JAB: Mac, that nose points at the sky.")
        ctx = b.context_en("robo")
        for w in ("TOGETHER", "A snowman", "Mac writes new code", "never the person", "three.js"):
            self.assertIn(w, ctx)


class Card(unittest.TestCase):
    def test_card_fits_the_card(self):
        p = C.new_piece("maru3")
        p.update(goal="g" * 90, done_when="word " * 40, theme="t",
                 code=Context().big_code())
        rows = C.card_rows(p, "cycle 8/8 Mac edits", [(">>", "1. one"), ("  ", "2. two"), ("  ", "3. three")])
        self.assertLessEqual(len(rows), C.CARD_ROWS)
        self.assertTrue(all(len(r) <= C.CARD_COLS and r.isascii() for r in rows))
        self.assertTrue(rows[0].startswith("# GOAL:"))
        self.assertIn("| box x", "\n".join(rows))

    def test_head_rows(self):
        p = C.new_piece("maru3")
        p.update(goal="A snowman on a hill " * 3, done_when="body head nose " * 4)
        p["lines"] = 20
        rows = C.head_rows(p, [(">>", "1. a nose"), ("  ", "2. a hat")])
        self.assertEqual(rows[-1], "#" + "-" * 30)
        self.assertTrue(all(len(r) <= C.HEAD_COLS + 6 for r in rows))
        self.assertIn("# >> 1. a nose", rows)
        self.assertTrue(any(r.startswith("# LINES:") and "/ 20" in r for r in rows), rows)

    def test_rejected_edit_feedback_is_in_the_next_prompt_not_in_piece_code(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40, code="const a = 1;\nscene.add(a);")
        mac = C.parse_mac(
            "COMMENT: add a url\nEDIT:\n@@ insert after 2\nconst s = 'https://example.com/x.png';\nscene.add(s);",
            ["a texture"],
        )
        ed = C.edit_code(p["code"], mac)
        self.assertFalse(ed["ok"])
        self.assertIn("string_url", ed["reason"])
        self.assertTrue(ed.get("feedback"))
        self.assertIn("URLは使えん", ed["explain"])
        C.append_feedback(p, ed["feedback"], ed["reason"])
        # 作品のコードはきれいなまま
        self.assertEqual(p["code"], "const a = 1;\nscene.add(a);")
        self.assertEqual(C.code_line_count(p["code"]), 2)
        self.assertTrue(C.has_pending(p))
        # Mac の全文に、落ちた行が // と理由のまま残る
        mac_p = C.mac_user(p, {"missing": ["a texture"], "pick": 1, "pick_text": "a texture"})
        self.assertIn("https://example.com/x.png", mac_p)
        self.assertIn("URLは使えん", mac_p)
        self.assertIn("  1| const a = 1;", mac_p)
        self.assertIn("  2| scene.add(a);", mac_p)
        self.assertIn("     // ", mac_p)
        self.assertNotIn("waiting for PC to fix", mac_p)
        self.assertNotIn("Do not retry", mac_p)
        self.assertIn("Fix them if you can", mac_p)
        # PC は画面に乗った新しいコードと、落ちた部分を見てしゃべる。コードは書かない
        pc_p = C.pc_user(p)
        self.assertIn("https://example.com/x.png", pc_p)
        self.assertIn("URLは使えん", pc_p)
        self.assertIn("You do not write code", pc_p)
        self.assertNotIn("YOUR JOB THIS TURN", pc_p)
        self.assertNotIn("EDIT:", C.pc_system())
        # Mac が関係ない行を足しても、直ってない落ちた行は残る
        C.apply_cycle(p, {"jab": "", "missing": ["a texture"], "none": False, "pick": 1, "pick_text": "a texture",
                         "fumble": False},
                     {"code": "const a = 1;\nscene.add(a);\nconst b = 2;", "agree": None, "fumble": False, "add": [],
                      "comment": "", "pick_text": "a texture"})
        self.assertTrue(C.has_pending(p))
        self.assertEqual(p["code"], "const a = 1;\nscene.add(a);\nconst b = 2;")
        self.assertEqual(p["last_on_screen"], ["const b = 2;"])
        self.assertIn("URLは使えん", C.pc_user(p))
        self.assertIn("const b = 2;", C.pc_user(p))
        self.assertIn("https://example.com/x.png", C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"}))
        # 同じ行（// を外したもの）が本文に入ったら、その pending は消える
        C.apply_cycle(p, {"jab": "", "missing": [], "none": False, "fumble": False, "add": [], "comment": ""},
                     {"code": "const a = 1;\nscene.add(a);\nconst b = 2;\nconst s = 'https://example.com/x.png';\nscene.add(s);",
                      "agree": None, "fumble": False, "add": [], "comment": "", "pick_text": ""})
        self.assertFalse(C.has_pending(p))
        self.assertNotIn("feedback", p)
        self.assertNotIn("URLは使えん", C.pc_user(p))
        mac_u = C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"})
        self.assertNotIn("     // ", mac_u)
        self.assertNotIn("Rejected parts", C.pc_user(p))

    def test_pending_rejected_lines_are_all_kept_and_skip_no_edit(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40, code="const a = 1;")
        for i in range(12):
            rows = [{"no": None, "text": f"// const x{i} = {i};"},
                    {"no": None, "text": f"// NG(string_url): 'u{i}'"},
                    {"no": 1, "text": "const a = 1;"}]
            C.append_feedback(p, rows, "string_url")
        comments = [r for r in (p.get("feedback") or []) if r.get("no") is None]
        self.assertEqual(len(comments), 24)
        self.assertTrue(any("x11" in (r.get("text") or "") for r in comments))
        self.assertTrue(any("x0 " in (r.get("text") or "") for r in comments))
        before = list(comments)
        C.append_feedback(p, [{"no": None, "text": "// 何も変わらんかった"}], "no_edit")
        after = [r for r in (p.get("feedback") or []) if r.get("no") is None]
        self.assertEqual([r["text"] for r in after], [r["text"] for r in before])

    def test_mac_and_pc_get_all_108_rejected_lines(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40, code="const a = 1;")
        rows = [{"no": None, "text": f"// const w{i} = {i};"} for i in range(108)] + [{"no": 1, "text": "const a = 1;"}]
        C.append_feedback(p, rows, "unbalanced@9")
        mac_u = C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"})
        pc_u = C.pc_user(p)
        for i in (0, 17, 18, 50, 107):
            self.assertIn(f"const w{i} = {i};", mac_u)
            self.assertIn(f"const w{i} = {i};", pc_u)
        self.assertNotIn("wait for the next fix turn", mac_u)
        self.assertNotIn("wait for the next fix turn", pc_u)
        self.assertNotIn("(... lines omitted ...)", mac_u)

    def test_pending_stays_until_the_uncommented_line_is_in_the_live_code(self):
        p = C.new_piece("maru3")
        p.update(goal="g", done_when="d", lines=40, code="const a = 1;")
        n = 2000
        rows = [{"no": None, "text": f"// const w{i:04d} = {'x' * 40};"} for i in range(n)] + [{"no": 1, "text": "const a = 1;"}]
        C.append_feedback(p, rows, "unbalanced@9")
        self.assertTrue(C.has_pending(p))
        # 全文に全部残る（分割も切り捨てもしない）
        mac_u = C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"})
        self.assertIn("const w0000 = ", mac_u)
        self.assertIn("const w1999 = ", mac_u)
        # 一部だけ本文に入ったら、入った分だけ pending から外れる
        live = "const a = 1;\n" + "\n".join(f"const w{i:04d} = {'x' * 40};" for i in range(10))
        C.apply_cycle(p, {"jab": "", "missing": [], "none": False, "fumble": False},
                     {"code": live, "agree": None, "fumble": False, "add": [], "comment": "", "pick_text": ""})
        mac_u = C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"})
        self.assertIn("| const w0000 = ", mac_u)          # 本文に入った行は番号つき
        self.assertNotIn("     // const w0000 = ", mac_u)  # コメントとしては残らない
        self.assertIn("     // const w0010 = ", mac_u)
        self.assertIn("     // const w1999 = ", mac_u)

    def test_mac_prompt_at_max_size_fits_64k(self):
        code = Context().big_code()
        p = C.new_piece("maru3")
        p.update(goal="A city of many boxes", done_when="at least forty boxes in rows and a moving light",
                 theme="City", code=code, turns=[])
        size = len(C.mac_system()) + len(C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"}))
        self.assertLess(size / 3 + C.MAC_TOKENS, 48000, size)
        self.assertIn("  1| ", C.mac_user(p, {"missing": ["x"], "pick": 1, "pick_text": "x"}))


class CloseRules(Env, unittest.TestCase):
    def _built(self, n_lines=20, target=20, fumbles=0, started_at=None, title="焚き火のキャンプ場"):
        st = C.new_state()
        st["phase"] = "build"
        p = st["piece"]
        p.update(theme="Campfire", goal="g", done_when="d", title_ja=title,
                 lines=target, turn=8,
                 code="\n".join(f"const a{i} = {i};" for i in range(n_lines)))
        p["turns"] = [{"t": i + 1, "fumble": i >= (8 - fumbles),
                       "reason": "unbalanced@117" if i >= (8 - fumbles) else "",
                       "add": [], "none": False, "agree": None, "jab": "", "comment": "",
                       "missing": [], "pick": ""} for i in range(8)]
        if started_at is not None:
            p["started_at"] = started_at
            p["last_grew_at"] = started_at
        C.save_state(self.work, st)

    def test_play_coop_closes_on_time_cap_without_models(self):
        self._built(fumbles=0, started_at=time.time() - C.STALL_SECS - 5)
        script = Script(["SHOULD NOT BE CALLED"])
        subj, st = self.take(script)
        self.assertEqual(st["result"], "complete")
        self.assertEqual(script.calls, [])
        self.assertEqual(C.load_state(self.work)["phase"], "goal")
        line, kind = C.mc_end_line(subj.outcome)
        self.assertIn("完成", line)
        self.assertIn("焚き火のキャンプ場", line)
        self.assertIn("次のお題", line)
        self.assertEqual(kind, "llm")

    def test_play_coop_keeps_going_if_lines_grew_recently(self):
        self._built(fumbles=0, started_at=time.time() - C.STALL_SECS - 5)
        st = C.load_state(self.work)
        st["piece"]["last_grew_at"] = time.time()
        C.save_state(self.work, st)
        script = Script([
            pc("keep going", ["sky", "ground", "light"]),
            mac("on it", ["@@ insert after 20", "const z = 1;"], agree=False),
        ])
        subj, stt = self.take(script)
        self.assertNotEqual(stt.get("result"), "complete")
        self.assertEqual(C.load_state(self.work)["phase"], "build")
        self.assertTrue(script.calls)

    def test_play_coop_resumes_mid_upgrade_piece_without_last_grew_at(self):
        self._built(fumbles=0, started_at=time.time() - C.STALL_SECS - 5)
        st = C.load_state(self.work)
        st["piece"].pop("last_grew_at", None)
        C.save_state(self.work, st)
        script = Script([
            pc("keep going", ["sky", "ground", "light"]),
            mac("on it", ["@@ insert after 20", "const z = 1;"], agree=False),
        ])
        subj, stt = self.take(script)
        self.assertNotEqual(stt.get("result"), "complete")
        self.assertEqual(C.load_state(self.work)["phase"], "build")
        self.assertTrue(C._valid_ts(C.load_state(self.work)["piece"].get("last_grew_at")))

    def test_play_coop_closes_on_repeated_fumbles_when_lines_met(self):
        self._built(fumbles=3, started_at=time.time())
        script = Script(["SHOULD NOT BE CALLED"])
        subj, st = self.take(script)
        self.assertEqual(st["result"], "complete")
        self.assertEqual(script.calls, [])
        self.assertEqual(subj.outcome.get("close_why"), "fumbles")


class PastTitles(Env, unittest.TestCase):
    def _archive(self, n, theme, title_ja="", goal=""):
        d = self.work / "coop_build" / "archive"
        d.mkdir(parents=True, exist_ok=True)
        rec = {"n": n, "result": "cap", "theme": theme, "goal": goal or theme,
               "title_ja": title_ja, "done_when": "", "done_ja": "", "lines": 40,
               "code": "", "turns": [], "goal_log": []}
        slug = theme.lower().replace(" ", "-")
        (d / f"{n:03d}-{slug}.json").write_text(
            json.dumps(rec, ensure_ascii=False), encoding="utf-8")

    def test_recent_past_titles_reads_archive_and_finished(self):
        themes = [
            "Absurd Dictionary", "Tiny Robot Parade", "Floating Lantern Festival",
            "Underwater Coral Reef", "Northern Lights Sky", "Floating Island Village",
            "Underwater Coral Reef", "Solar System Orbit", "Lighthouse on a Cliff",
            "Windmill on a Hill", "Tea Shop Night", "Clock Tower Noon",
            "Paper Plane Flock", "Night Market Stall",
        ]
        for i, theme in enumerate(themes, 1):
            # 14本。同じ Underwater Coral Reef は一度だけ残り、一番古い1本が落ちて12
            ja = {4: "深海サンゴ礁", 7: "海底サンゴ礁", 9: "崖上の灯台", 10: "丘の上の風車"}.get(i, "")
            self._archive(i, theme, ja)
        # archive に無い finished 1本
        st = C.new_state()
        st["finished"] = [{"theme": "Solar System Orbit", "result": "cap", "turns": 8}]
        # 008 が archive にあっても重複は一度だけ
        got = C.recent_past_titles(self.work, st, n=12)
        self.assertEqual(len(got), 12, got)
        self.assertTrue(any("崖上の灯台" in x and "Lighthouse" in x for x in got), got)
        self.assertTrue(any("丘の上の風車" in x for x in got), got)
        self.assertTrue(any("Underwater Coral Reef" in x for x in got), got)
        self.assertEqual(sum("Underwater Coral Reef" in x for x in got), 1, got)
        self.assertTrue(any("Solar System Orbit" in x for x in got), got)
        self.assertTrue(any("Paper Plane Flock" in x for x in got), got)
        self.assertFalse(any("Absurd Dictionary" in x for x in got), got)

    def test_goal_prompts_list_past_and_a_hint(self):
        past = ["崖上の灯台 / Lighthouse on a Cliff", "丘の上の風車 / Windmill on a Hill"]
        sys = C.goal_system("maru3", 1, past_titles=past, seed_hint="a teapot")
        user = C.goal_user({"theme": "", "goal": "", "done_when": "", "lines": 0}, 1,
                           past_titles=past, seed_hint="a teapot")
        self.assertIn("Recent scenes (do not repeat or closely echo these):", sys)
        self.assertIn("崖上の灯台 / Lighthouse on a Cliff", sys)
        self.assertIn("a teapot", sys)
        self.assertIn("これと被らんこと", user)
        self.assertIn("手がかり: a teapot。", user)
        self.assertIn("これまでのお題:", user)
        # last_piece だけでも同じ「Recent scenes」の形。8行契約は維持
        plain = C.goal_system("maru3", 1, last_piece="Windmill on a Hill")
        self.assertIn("Recent scenes (do not repeat or closely echo these): Windmill on a Hill.", plain)
        self.assertIn("8 lines", plain)

    def test_goal_too_close_catches_lighthouse_and_coral(self):
        past = ["崖上の灯台 / Lighthouse on a Cliff", "海底サンゴ礁 / Underwater Coral Reef"]
        self.assertTrue(C.goal_too_close(
            {"theme": "Lighthouse at Dusk", "title_ja": "夕暮れの灯台",
             "goal": "A rotating lighthouse beam sweeping over dark ocean waves"}, past))
        self.assertTrue(C.goal_too_close(
            {"theme": "Underwater Coral Reef", "title_ja": "深海サンゴ礁",
             "goal": "A small coral reef with fish"}, past))
        self.assertFalse(C.goal_too_close(
            {"theme": "Tea Kettle Still Life", "title_ja": "やかん",
             "goal": "A kettle on a wooden table"}, past))

    def test_goal_take_retries_once_when_too_close(self):
        self._archive(9, "Lighthouse on a Cliff", "崖上の灯台",
                      "A lighthouse with rotating beam on a rocky cliff by the sea")
        st = C.new_state()
        st["finished"] = [{"theme": "Lighthouse on a Cliff", "result": "complete", "turns": 13, "lines": 60}]
        st["n"] = 9
        C.save_state(self.work, st)
        close = (
            "JAB: Windmill again?\nTHEME: Lighthouse at Dusk\n"
            "GOAL: A rotating lighthouse beam sweeping over dark ocean waves\n"
            "DONE WHEN: lighthouse, rotating beam, waves, dusk sky\n"
            "TITLE_JA: 夕暮れの灯台\nDONE_JA: 灯台の光が回る\nLINES: 20\nAGREE: YES"
        )
        sc = Script([close, GOAL[0], GOAL[2]])
        self.take(sc)
        s = C.load_state(self.work)
        self.assertEqual(s["piece"]["theme"], "Snowman")
        self.assertEqual(s["piece"]["title_ja"], "ゆきだるま")
        self.assertEqual(len(sc.calls), 3, "call 1 retried once, then partner agreed")
        self.assertIn("今の案は最近のお題と被っとる", sc.calls[1]["user"])
        self.assertIn("これと被らんこと", sc.calls[0]["user"])
        ev = "\n".join(e.get("text", "") for e in events(self.work) if e.get("t") == "line")
        self.assertIn("too close to a recent title", ev)

    def test_timeout_wait_announces_who_task_elapsed_showcase_and_trivia(self):
        import manzai_mc as mc
        ja, en = mc.timeout_wait(
            "robo", "code", 135.0, trivia_idx=0,
            showcase={"n": 3, "theme": "Glowing Swarms", "title_ja": "光の群れ"},
        )
        self.assertIn("PC", ja)
        self.assertIn("コードの執筆", ja)
        self.assertIn("2分", ja)
        self.assertIn("光の群れ", ja)
        self.assertIn("OBS", ja)
        self.assertTrue(all(32 <= ord(c) < 127 for c in en), en)
        self.assertLessEqual(len(en), 140)
        self.assertIn("PC", en)
        self.assertIn("2 min", en)

        ja_short, en_short = mc.timeout_wait(None, "reply", 25.0, trivia_idx=1)
        self.assertIn("MacとPC", ja_short)
        self.assertIn("25秒", ja_short)
        self.assertIn("tokiko", ja_short)
        self.assertIn("25s", en_short)

    def test_show_archive_showcase_cycles_past_works_without_touching_state(self):
        d = C.coop_dir(self.work) / "archive"
        d.mkdir(parents=True, exist_ok=True)
        code1 = "const st = STAGE.canvas2d();\nreturn function update(t, dt) { STAGE.clear(0x112233); };"
        code2 = "const st = STAGE.canvas2d();\nreturn function update(t, dt) { STAGE.clear(0x445566); };"
        (d / "001-a.json").write_text(json.dumps({"n": 1, "result": "complete", "theme": "Alpha", "title_ja": "作品A", "code": code1}), encoding="utf-8")
        (d / "002-b.json").write_text(json.dumps({"n": 2, "result": "complete", "theme": "Beta", "title_ja": "作品B", "code": code2}), encoding="utf-8")
        st0 = C.new_state()
        C.save_state(self.work, st0)

        first = C.show_archive_showcase(self.work)
        self.assertIsNotNone(first)
        self.assertIn(first["theme"], ("Alpha", "Beta"))
        self.assertTrue(cc.module_path(self.work).is_file())

        second = C.show_archive_showcase(self.work, skip_sig=first["sig"])
        self.assertIsNotNone(second)
        self.assertNotEqual(second["sig"], first["sig"])
        # Running state.json was not mutated
        self.assertEqual(C.load_state(self.work)["phase"], st0["phase"])

        # While showcase hold is active, heal_module must NOT clobber the showcase on screen
        live = "const st = STAGE.canvas2d();\nreturn function update(t, dt) { STAGE.clear(0x998877); };"
        st0["piece"]["code"] = live
        C.save_state(self.work, st0)
        shown_body = cc.module_path(self.work).read_text(encoding="utf-8")
        C.heal_module(self.work, st0)
        self.assertEqual(cc.module_path(self.work).read_text(encoding="utf-8"), shown_body)

        # Once hold expires, maybe_expire_showcase snaps back to live piece code
        C._showcase_hold_path(self.work).write_text(json.dumps({"until": 0.0, "sig": second["sig"]}), encoding="utf-8")
        self.assertTrue(C.maybe_expire_showcase(self.work))
        self.assertIn("0x998877", cc.module_path(self.work).read_text(encoding="utf-8"))

    def test_play_coop_invokes_on_timeout_when_streamer_times_out(self):
        st = C.new_state()
        st["phase"] = "build"
        st["piece"]["theme"] = "Neon"
        st["piece"]["goal"] = "Neon scene"
        st["piece"]["done_when"] = "glows"
        st["piece"]["coder"] = "maru3"
        C.save_state(self.work, st)
        seen = []

        def boom_stream(url, model, system, user, tokens, to, stt, should_stop, gate, slot, grace, max_lines=120):
            if len(seen) == 0:
                raise TimeoutError("timed out")
            yield "COMMENT: ok"
            yield "AGREE: NO"

        C.play_coop(
            self.work,
            sp.Subject.coop("robo", C.snapshot(self.work)),
            BRAINS,
            streamer=boom_stream,
            self_review=False,
            on_timeout=lambda k, tk, el: seen.append((k, tk, el)),
        )
        self.assertEqual(len(seen), 1)
        self.assertEqual(seen[0][0], "robo")
        self.assertEqual(seen[0][1], "review")

    def test_pick_goal_hint_generates_wild_curated_and_mashup_seeds(self):
        import random
        rng = random.Random(42)
        picks = [C.pick_goal_hint(rng) for _ in range(40)]
        self.assertTrue(all(p and p.isascii() for p in picks))
        curated = [p for p in picks if p in C.GOAL_HINTS]
        mashups = [p for p in picks if p not in C.GOAL_HINTS]
        self.assertGreater(len(curated), 5)
        self.assertGreater(len(mashups), 5)
        self.assertIn("WILDLY IMAGINATIVE", C.goal_system("maru3", 1))

    def test_show_archive_showcase_skips_browser_rejected_works(self):
        d = C.coop_dir(self.work) / "archive"
        d.mkdir(parents=True, exist_ok=True)
        bdir = self.work / "browser_src"
        bdir.mkdir(parents=True, exist_ok=True)
        (bdir / "metrics.jsonl").write_text("{}\n", encoding="utf-8")  # mark helper live
        bad_code = "const x = 1;\nconst y = 2;\n"
        good_code = "const g = new THREE.BoxGeometry(1, 1, 1);\nscene.add(new THREE.Mesh(g, new THREE.MeshStandardMaterial()));\n"
        bad_sig = C.cc.sig_of(C.cc.check(bad_code).body.rstrip("\n") + "\n")
        good_sig = C.cc.sig_of(C.cc.check(good_code).body.rstrip("\n") + "\n")
        (d / "001-good.json").write_text(json.dumps({
            "n": 1, "theme": "Good Cube", "title_ja": "よい立方体", "result": "complete", "code": good_code,
        }), encoding="utf-8")
        (d / "002-bad.json").write_text(json.dumps({
            "n": 2, "theme": "Broken Const", "title_ja": "壊れコード", "result": "complete", "code": bad_code,
        }), encoding="utf-8")
        orig_wait = C._wait_showcase_status
        C._SHOWCASE_REJECTED.clear()
        try:
            C._wait_showcase_status = lambda w, s, wait_s=1.2: "rejected" if s == bad_sig else "trial"
            picked = C.show_archive_showcase(self.work)
            self.assertIsNotNone(picked)
            self.assertEqual(picked["sig"], good_sig)
            self.assertEqual(picked["theme"], "Good Cube")
        finally:
            C._wait_showcase_status = orig_wait
            C._SHOWCASE_REJECTED.clear()

    def test_endless_special_never_closes_and_cleanly_deactivates(self):
        spec = {
            "endless": True,
            "theme": "Endless Sumo Dohyo Battle",
            "title_ja": "特別企画：無限大相撲",
            "goal": "Two sumo wrestlers battling endlessly on a dohyo ring",
            "done_when": "Endless polish of sumo anatomy, physics, salt, gyoji, and lighting",
            "done_ja": "時間無制限で土俵の力士バトルを磨き続ける",
            "lines": 750,
        }
        sp_path = self.work / "coop_special.json"
        sp_path.write_text(json.dumps(spec, ensure_ascii=False), encoding="utf-8")
        st = C.new_state()
        self.assertTrue(C._apply_special_if_needed(self.work, st))
        p = st["piece"]
        self.assertTrue(p.get("endless"))
        self.assertEqual(p["theme"], "Endless Sumo Dohyo Battle")
        p["turn"] = C.MAX_TURNS + 5
        p["last_grew_at"] = 1.0
        p["code"] = "const a = 1;\n" * 760
        self.assertIsNone(C.should_close(p, now=9999999.0))
        out = C.apply_cycle(p, {"none": True, "missing": [], "fumble": False}, {"code": None, "fumble": False, "agree": True})
        self.assertIsNone(out)
        # Removing coop_special.json cleanly exits endless mode
        sp_path.unlink()
        self.assertTrue(C._apply_special_if_needed(self.work, st))
        self.assertFalse(st["piece"].get("endless"))

    def test_runnable_skeleton_and_open_ended_coding_and_review(self):
        import coop_layers as cl
        import coop_split as cs
        skel = C.CONTRACT.split("Skeleton:\n", 1)[1]
        chk = cc.check(skel)
        self.assertLessEqual(C.code_line_count(skel), C.turn_edit_budget(0))
        self.assertFalse(cs.has_unclosed_canvas_glow(skel))
        rt_ok, rt_err = cl._verify_layer_runtime_node(chk.wrapped())
        self.assertTrue(rt_ok, rt_err)
        piece = C.new_piece("maru3") | {"goal": "g", "done_when": "d", "turn": 0}
        for msg in (C.mac_system(), C.pc_system(), C.mac_user(piece, {}), C.pc_user(piece)):
            for forced in ("35-60%", "4-6", "3-SECOND", "HERO", "VISUAL LOOK TARGET", "real-world"):
                self.assertNotIn(forced, msg)


if __name__ == "__main__":
    unittest.main()
