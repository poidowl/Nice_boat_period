#!/usr/bin/env python3
"""coop_visual.py のユニットテスト。"""
from __future__ import annotations

import json
import tempfile
import time
import unittest
from pathlib import Path

import coop_code as cc
import coop_visual as cv


class AnalyzeRunnableTest(unittest.TestCase):
    def test_valid_scene_with_update_return(self):
        code = (
            "const m = new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshStandardMaterial());\n"
            "scene.add(m);\n"
            "return function update(t, dt) {\n"
            "  m.rotation.y += dt;\n"
            "};\n"
        )
        info = cv.analyze_runnable(code)
        self.assertTrue(info["has_return"])
        self.assertEqual(info["dead_after_return"], 0)
        self.assertEqual(info["scene_adds"], 1)

    def test_missing_top_level_return(self):
        code = (
            "function helper() { return 1; }\n"
            "const m = new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshStandardMaterial());\n"
            "scene.add(m);\n"
        )
        info = cv.analyze_runnable(code)
        self.assertFalse(info["has_return"])
        self.assertEqual(info["dead_after_return"], 0)

    def test_dead_code_after_return_detected(self):
        code = (
            "const m = new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshStandardMaterial());\n"
            "scene.add(m);\n"
            "return function update(t, dt) {\n"
            "  m.rotation.y += dt;\n"
            "};\n"
            "const extra = new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshStandardMaterial());\n"
            "scene.add(extra);\n"
        )
        info = cv.analyze_runnable(code)
        self.assertTrue(info["has_return"])
        self.assertEqual(info["dead_after_return"], 2)


class VisualHealthTest(unittest.TestCase):
    def _write_status(self, work: Path, code: str, state: str, reason: str = "", error: str = ""):
        p = cc.status_path(work)
        p.parent.mkdir(parents=True, exist_ok=True)
        sig = cc.sig_of(code.rstrip("\n") + "\n")
        p.write_text(json.dumps({"sig": sig, "state": state, "reason": reason, "error": error}), encoding="utf-8")

    def test_visual_hint_reports_missing_return_and_broken_rewrite(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            code = "const x = 1;\nscene.add(new THREE.Group());\n"
            self._write_status(work, code, "rejected", "syntax", "Unexpected end of input")
            piece = {"code": code, "turn": 3}
            cv.note_browser_status(work, piece)
            self.assertTrue(piece["browser_broken"])
            hint = cv.visual_hint(work, piece)
            self.assertIn("Unexpected end of input", hint)
            self.assertIn("no top-level `return function update", hint)
            self.assertIn("Rewrite cleanly from scratch using CODE:", hint)

    def test_should_close_visual_completes_when_confirmed_ok_and_polished(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            code = "scene.add(new THREE.Group());\nreturn function update(t, dt) {};\n"
            self._write_status(work, code, "ok")
            piece = {"code": code, "turn": cv.VISUAL_POLISH_TURNS}
            cv.note_browser_status(work, piece, now=1000.0)
            self.assertFalse(piece["browser_broken"])
            self.assertEqual(cv.should_close_visual(piece, True, 990.0, 300.0, now=1010.0), "complete")
            # Not enough turns yet -> keep polishing
            piece["turn"] = cv.VISUAL_POLISH_TURNS - 1
            self.assertIsNone(cv.should_close_visual(piece, True, 990.0, 300.0, now=1010.0))

    def test_should_close_visual_stalls_when_broken_too_long(self):
        piece = {"code": "const a = 1;", "turn": 2, "browser_broken": True, "last_ok_at": 100.0}
        self.assertEqual(cv.should_close_visual(piece, False, 100.0, 300.0, now=405.0), "time")
        self.assertIsNone(cv.should_close_visual(piece, False, 100.0, 300.0, now=200.0))

    def test_repair_brackets_drops_dangling_truncated_tail(self):
        src = (
            "for (var i = 0; i < 10; i++) {\n"
            "  var x = i * 2;\n"
            "  var y = (Math.random() - 0.5) *\n"
        )
        chk = cc.check(src)
        self.assertNotIn("(Math.random() - 0.5) *", chk.body)
        self.assertIn("var x = i * 2;", chk.body)
        self.assertTrue(chk.body.rstrip().endswith("};"))


    def test_analyze_runnable_detects_stage_shader_and_canvas2d(self):
        code = (
            "const st = STAGE.canvas2d();\n"
            "STAGE.shader('void main() { gl_FragColor = vec4(1.0); }');\n"
            "return function update(t, dt) { STAGE.fade(0.2); };\n"
        )
        info = cv.analyze_runnable(code)
        self.assertTrue(info["has_return"])
        self.assertTrue(info["uses_shader"])
        self.assertTrue(info["uses_canvas2d"])

    def test_browser_note_formats_shader_compile_error(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            code = "STAGE.shader('void main() { syntax_err }');\nreturn function update(t, dt) {};\n"
            self._write_status(work, code, "rejected", "shader_compile", "ERROR: 0:3: 'syntax_err' : undeclared identifier")
            note = cv.browser_note(work, code)
            self.assertIn("GLSL fragment shader failed to compile", note)
            self.assertIn("syntax_err", note)


if __name__ == "__main__":
    unittest.main()
