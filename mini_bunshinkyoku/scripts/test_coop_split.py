#!/usr/bin/env python3
"""Unit tests for coop_split.py (logic.js + visual.js split architecture)."""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import coop_code as cc  # noqa: E402
import coop_split as cs  # noqa: E402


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


if __name__ == "__main__":
    unittest.main()
