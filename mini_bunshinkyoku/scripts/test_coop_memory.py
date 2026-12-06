#!/usr/bin/env python3
"""coop_memory.py と manzai_coop の IDEA / 失敗ログ / self-review 統合テスト。"""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import coop_memory as cm
import manzai_coop as C


class CoopMemoryTest(unittest.TestCase):
    def test_record_idea_and_failure_and_prompt_block(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            self.assertTrue(cm.record_idea(work, "Lighthouse", "Use additive glow cones for fog beams", turn=1))
            # Duplicate idea ignored
            self.assertFalse(cm.record_idea(work, "Lighthouse", "use additive glow cones for fog beams", turn=2))
            self.assertTrue(cm.record_failure(work, "Lighthouse", "too_many_deletes:4>1", "removed 4 > 1", snippet="@@ delete 1-4"))
            blk = cm.prompt_block(work)
            self.assertIn("Your Past Ideas", blk)
            self.assertIn("additive glow cones", blk)
            self.assertIn("Past Failures", blk)
            self.assertIn("too_many_deletes:4>1", blk)

    def test_write_parser_extracts_idea(self):
        raw = (
            "COMMENT: Adding glowing buoys.\n"
            "IDEA: Bobbing buoys synced with wave sine phase\n"
            "PICK: 1\n"
            "CODE:\n"
            "scene.add(new THREE.Group());\n"
            "return function update(t, dt) {};\n"
        )
        r = C.parse_mac(raw, ["add buoys"])
        self.assertEqual(r["idea"], "Bobbing buoys synced with wave sine phase")
        self.assertFalse(r["fumble"])

    def test_review_user_includes_failure_and_past_lessons(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            cm.record_failure(work, "Alley", "ng:window@3", "window is forbidden")
            u = cm.review_user(
                {"goal": "Rainy alley"},
                ["@@ delete 1-4"],
                "edit",
                "too_many_deletes:4>0",
                "removed 4 > 0",
                work=work,
                budget=32,
            )
            self.assertIn("SELF-REVIEW BEFORE SUBMIT", u)
            self.assertIn("too_many_deletes:4>0", u)
            self.assertIn("ng:window@3", u)
            self.assertIn("32 lines", u)

    def test_retrospective_saved_and_woven_into_goal_and_mc(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            cm.record_idea(work, "Old", "Glowing fireflies orbiting trees", turn=1)
            piece = {
                "theme": "Night Forest",
                "title_ja": "夜の森",
                "turn": 3,
                "lines": 180,
                "last_ok_sig": "abc123",
                "browser_broken": False,
                "turns": [
                    {"t": 1, "fumble": False, "reason": "", "idea": "Layered fog planes"},
                    {"t": 2, "fumble": True, "reason": "too_many_deletes:4>1", "idea": ""},
                ],
            }
            retro = cm.record_retrospective(work, piece, "complete", close_why="complete", code_lines=185)
            self.assertEqual(retro["fumble_count"], 1)
            self.assertEqual(retro["ideas"], ["Layered fog planes"])
            self.assertTrue(cm.retrospectives_path(work).is_file())
            hint = cm.goal_idea_hint(work)
            self.assertIn("Glowing fireflies orbiting trees", hint)
            mc_line, kind = C.mc_end_line({
                "result": "complete", "title_ja": "夜の森", "turn": 3, "code_lines": 185,
                "close_why": "complete", "retro": retro, "tok_s": {"maru3": 40.0, "robo": 12.0},
            })
            self.assertEqual(kind, "llm")
            self.assertIn("完成です。「夜の森」", mc_line)
            self.assertIn("途中で1回つまずきましたが立て直しました", mc_line)
            self.assertIn("裏で思いつきを練り込んで次のお題を決めます", mc_line)

    def test_mac_chatter_and_pc_comment_reply(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            C.write_mac_chatter(work, "PC your ferris wheel looks like a donut!")
            ch = C.read_mac_chatter(work)
            self.assertEqual(ch, ["PC your ferris wheel looks like a donut!"])
            u = C.mac_user(C.new_piece("robo") | {"goal": "g", "done_when": "d"}, {}, chatter_lines=ch)
            self.assertIn("// [Mac]: PC your ferris wheel looks like a donut!", u)
            self.assertIn("// [PC]:", u)
            rep = C.extract_code_reply(["const a = 1;", "// [PC]: Adding spokes right now, relax!", "scene.add(a);"])
            self.assertEqual(rep, "Adding spokes right now, relax!")


if __name__ == "__main__":
    unittest.main()
