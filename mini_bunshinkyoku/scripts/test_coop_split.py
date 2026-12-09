#!/usr/bin/env python3
"""Unit tests for coop_split.py (logic.js + visual.js split architecture)."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import coop_code as cc  # noqa: E402
import coop_split as cs  # noqa: E402
import manzai_coop as mc  # noqa: E402


class TestCoopSplit(unittest.TestCase):
    def test_starter_logic_and_visual_bundle_passes_coop_code_check(self):
        bundled = cs.bundle_split(cs.STARTER_LOGIC, cs.STARTER_VISUAL)
        chk = cc.check(bundled)
        self.assertIn("stepLogic", chk.body)
        self.assertIn("renderVisual", chk.body)
        self.assertIn("return function update", chk.body)

    def test_validate_module_edit_protects_missing_entrypoint_and_syntax(self):
        ok, body, rsn = cs.validate_module_edit("logic", cs.STARTER_LOGIC, cs.STARTER_VISUAL)
        self.assertTrue(ok, rsn)
        self.assertIn("stepLogic", body)

        ok_bad, _, rsn_bad = cs.validate_module_edit("logic", "const x = 1;", cs.STARTER_VISUAL)
        self.assertFalse(ok_bad)
        self.assertEqual(rsn_bad, "missing_stepLogic")

        ok_vbad, _, rsn_vbad = cs.validate_module_edit("visual", "const y = 2;", cs.STARTER_LOGIC)
        self.assertFalse(ok_vbad)
        self.assertEqual(rsn_vbad, "missing_renderVisual")

        dup_v = cs.STARTER_VISUAL + "\nfunction renderVisual(STATE, ctx, STAGE, t, dt) {}\n"
        ok_vdup, _, rsn_vdup = cs.validate_module_edit("visual", dup_v, cs.STARTER_LOGIC)
        self.assertFalse(ok_vdup)
        self.assertEqual(rsn_vdup, "duplicate_renderVisual")

        # Unclosed braces in logic.js must be rejected so they can never swallow visual.js / return update
        ok_unbal, _, rsn_unbal = cs.validate_module_edit(
            "logic", "function stepLogic(STATE, t, dt) { if (t > 0) {", cs.STARTER_VISUAL,
        )
        self.assertFalse(ok_unbal)
        self.assertEqual(rsn_unbal, "unbalanced_module_braces")

    def test_target_module_alternates_logic_and_visual(self):
        self.assertEqual(cs.target_module_for_turn(0), "logic")
        self.assertEqual(cs.target_module_for_turn(1), "visual")
        self.assertEqual(cs.target_module_for_turn(2), "shader")
        self.assertEqual(cs.target_module_for_turn(3), "logic")

    def test_starter_shader_bundles_and_validates(self):
        ok, body, rsn = cs.validate_module_edit("shader", cs.STARTER_SHADER, cs.STARTER_LOGIC, cs.STARTER_VISUAL)
        self.assertTrue(ok, rsn)
        self.assertIn("STAGE.shader(", body)
        self.assertIn("STAGE.pulse(", body)
        # Shader without uTex would occlude the entire 2D canvas and must be rejected
        bad_sh = "STAGE.shader('void main() {', '  gl_FragColor = vec4(0.02, 0.01, 0.06, 1.0);', '}');"
        ok_b, _, rsn_b = cs.validate_module_edit("shader", bad_sh, cs.STARTER_LOGIC, cs.STARTER_VISUAL)
        self.assertFalse(ok_b)
        self.assertEqual(rsn_b, "missing_uTex_in_shader")

    def test_martial_starter_bundles_and_validates(self):
        bundled = cs.bundle_split(cs.MARTIAL_STARTER_LOGIC, cs.MARTIAL_STARTER_VISUAL, cs.STARTER_SHADER)
        chk = cc.check(bundled)
        self.assertFalse(getattr(chk, "repaired", False))
        self.assertIn("stepLogic", chk.body)
        self.assertIn("renderVisual", chk.body)
        self.assertIn("_drawArm", chk.body)
        self.assertIn("return function update", chk.body)
        ok_l, _, rsn_l = cs.validate_module_edit("logic", cs.MARTIAL_STARTER_LOGIC, cs.MARTIAL_STARTER_VISUAL, cs.STARTER_SHADER)
        ok_v, _, rsn_v = cs.validate_module_edit("visual", cs.MARTIAL_STARTER_VISUAL, cs.MARTIAL_STARTER_LOGIC, cs.STARTER_SHADER)
        self.assertTrue(ok_l, rsn_l)
        self.assertTrue(ok_v, rsn_v)

    def test_special_series_rotates_and_archives_split_modules(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            spec = {
                "split": True,
                "starter": "martial",
                "max_turns": 3,
                "series": [
                    {"theme": "Capoeira Sunset Roda", "goal": "Capoeira duel at sunset", "title_ja": "夕暮れカポエイラ"},
                    {"theme": "Kokugikan Sumo", "goal": "Sumo wrestling bout", "title_ja": "国技館大相撲", "starter": "sumo"},
                ],
            }
            (work / "coop_special.json").write_text(json.dumps(spec), encoding="utf-8")
            st = mc.new_state()
            self.assertTrue(mc._apply_special_if_needed(work, st))
            p0 = st["piece"]
            self.assertEqual(p0["theme"], "Capoeira Sunset Roda")
            self.assertEqual(p0["starter"], "martial")
            self.assertEqual(p0["max_turns"], 3)
            self.assertFalse(p0["endless"])
            self.assertIn("_drawArm", p0["visual_code"])
            # Already active: second call is a no-op
            self.assertFalse(mc._apply_special_if_needed(work, st))
            # Does not close early via should_close
            self.assertIsNone(mc.should_close(p0))
            # Advance 3 cycles -> completes with series_turns
            pc_ok = {"jab": "", "missing": ["polish"], "none": False, "pick": 1, "pick_text": "polish", "fumble": False}
            mac_ok = {"comment": "ok", "idea": "", "agree": False, "pick": 1, "pick_text": "polish", "add": ["+ x"], "code": p0["code"], "fumble": False, "reason": ""}
            self.assertIsNone(mc.apply_cycle(p0, pc_ok, mac_ok))
            self.assertIsNone(mc.apply_cycle(p0, pc_ok, mac_ok))
            self.assertEqual(mc.apply_cycle(p0, pc_ok, mac_ok), "complete")
            self.assertEqual(p0.get("close_why"), "series_turns")
            mc.finish_piece(work, st, "complete")
            self.assertEqual(st.get("special_series_idx"), 1)
            arch_dir = work / "coop_build" / "archive"
            self.assertTrue(any(f.name.endswith("-logic.js") for f in arch_dir.iterdir()))
            self.assertTrue(any(f.name.endswith("-visual.js") for f in arch_dir.iterdir()))
            self.assertTrue(any(f.name.endswith("-shader.js") for f in arch_dir.iterdir()))
            # Next special apply advances to entry 1 (sumo starter)
            self.assertTrue(mc._apply_special_if_needed(work, st))
            p1 = st["piece"]
            self.assertEqual(p1["theme"], "Kokugikan Sumo")
            self.assertEqual(p1["starter"], "sumo")
            self.assertIn("_drawSumo", p1["visual_code"])


if __name__ == "__main__":
    unittest.main()
