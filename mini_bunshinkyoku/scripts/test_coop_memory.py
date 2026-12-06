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


if __name__ == "__main__":
    unittest.main()
