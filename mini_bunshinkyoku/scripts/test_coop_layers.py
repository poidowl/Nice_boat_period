#!/usr/bin/env python3
"""Unit tests for coop_layers.py + manzai_coop.py auto-layers hardening."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import coop_code as cc  # noqa: E402
import coop_layers as cl  # noqa: E402
import coop_visual as cv  # noqa: E402
import manzai_coop as mc  # noqa: E402
import publish_live_gist as plg  # noqa: E402


class TestCoopLayersHardening(unittest.TestCase):
    def test_rejects_duplicate_host_st_canvas2d_and_return_update_in_js_layer(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Kintsugi tea bowl")

        # 1. Layer attempting `const st = STAGE.canvas2d()` or `return function update` is rejected
        bad_st = (
            "const st = STAGE.canvas2d();\n"
            "function layer_logic(ctx, STATE, t, dt, STAGE) { STATE.x = t; }\n"
        )
        ok, _, rsn = cl.validate_layer_edit(plan, "logic", bad_st, codes)
        self.assertFalse(ok)
        self.assertIn(rsn, ("js_layer_must_not_call_canvas2d_or_shader", "forbidden_host_redecl:st"))

        bad_ret = (
            "function layer_logic(ctx, STATE, t, dt, STAGE) { STATE.x = t; }\n"
            "return function update(t, dt) {};\n"
        )
        ok_r, _, rsn_r = cl.validate_layer_edit(plan, "logic", bad_ret, codes)
        self.assertFalse(ok_r)
        self.assertEqual(rsn_r, "forbidden_return_update_in_layer")

        # 2. Even if an in-flight legacy state.json ALREADY had `const st = ...` saved in another layer,
        #    bundle_auto_layers omits conflicting host aliases so editing a different layer does NOT crash with SyntaxError!
        legacy_codes = dict(codes)
        legacy_codes["visual"] = (
            "const W = 390;\n"
            "function layer_visual(ctx, STATE, t, dt, STAGE) {\n"
            "  ctx.fillStyle = STAGE.hex(0x336699);\n"
            "  ctx.fillRect(10, 10, W - 20, 40);\n"
            "}\n"
        )
        bundled_legacy = cl.bundle_auto_layers(plan, legacy_codes)
        chk = cc.check(bundled_legacy)
        rt_ok, rt_err = cl._verify_layer_runtime_node(chk.wrapped())
        self.assertTrue(rt_ok, rt_err)

    def test_cross_layer_duplicate_top_level_decl_rejected(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Mechanical watch")
        codes["logic"] = (
            "const GEAR_COUNT = 12;\n"
            "function layer_logic(ctx, STATE, t, dt, STAGE) { STATE.gears = GEAR_COUNT; }\n"
        )
        dup_vis = (
            "const GEAR_COUNT = 8;\n"
            "function layer_visual(ctx, STATE, t, dt, STAGE) { ctx.fillRect(0, 0, GEAR_COUNT, 10); }\n"
        )
        ok, _, rsn = cl.validate_layer_edit(plan, "visual", dup_vis, codes)
        self.assertFalse(ok)
        self.assertEqual(rsn, "cross_layer_duplicate_decl:GEAR_COUNT")

    def test_raw_glsl_auto_wrapped_and_duplicate_glsl_var_rejected(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Glass prism")

        # Raw GLSL without STAGE.shader(...) is cleanly normalized into STAGE.shader('...', ...)
        raw_glsl = """
        varying vec2 vUv;
        uniform float uTime;
        uniform sampler2D uTex;
        void main() {
          vec3 col = texture2D(uTex, vUv).rgb;
          col *= 0.96 + 0.04 * sin(uTime);
          gl_FragColor = vec4(col, 1.0);
        }
        """
        norm = cl.normalize_shader_layer(raw_glsl)
        self.assertIn("STAGE.shader(", norm)
        ok, bundled, rsn = cl.validate_layer_edit(plan, "shader", raw_glsl, codes)
        self.assertTrue(ok, rsn)
        self.assertIn("STAGE.shader(", bundled)

        # Duplicate GLSL variable redefinition (`'ang' : redefinition` on WebGL) is caught statically!
        dup_glsl = """STAGE.shader(
          'varying vec2 vUv;',
          'uniform sampler2D uTex;',
          'void main() {',
          '  float ang = 0.5;',
          '  vec3 col = texture2D(uTex, vUv).rgb * ang;',
          '  float ang = 1.0;',
          '  gl_FragColor = vec4(col * ang, 1.0);',
          '}'
        );"""
        ok_d, _, rsn_d = cl.validate_layer_edit(plan, "shader", dup_glsl, codes)
        self.assertFalse(ok_d)
        self.assertEqual(rsn_d, "shader_duplicate_glsl_var:ang")

    def test_offscreen_canvas_caching_passes_and_infinite_loop_rejected(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Cedar ramen counter")

        cached_vis = """function layer_visual(ctx, STATE, t, dt, STAGE) {
  if (!STATE.visual) STATE.visual = {};
  if (!STATE.visual.bg) {
    const bg = document.createElement('canvas');
    bg.width = 390;
    bg.height = 338;
    const bctx = bg.getContext('2d');
    bctx.fillStyle = STAGE.hex(0x2a1b12);
    bctx.fillRect(0, 0, 390, 338);
    STATE.visual.bg = bg;
  }
  ctx.drawImage(STATE.visual.bg, 0, 0);
  ctx.fillStyle = STAGE.rgba(0xffcc88, 0.5);
  ctx.beginPath();
  ctx.arc(195 + Math.sin(t) * 20, 170, 24, 0, Math.PI * 2);
  ctx.fill();
}"""
        ok, _, rsn = cl.validate_layer_edit(plan, "visual", cached_vis, codes)
        self.assertTrue(ok, rsn)

        if cl._resolve_node_bin():
            hang_vis = """function layer_visual(ctx, STATE, t, dt, STAGE) {
  let k = 0;
  while (k >= 0) { k = k + 1; }
}"""
            ok_h, _, rsn_h = cl.validate_layer_edit(plan, "visual", hang_vis, codes)
            self.assertFalse(ok_h)
            self.assertEqual(rsn_h, "runtime_hang_infinite_loop")

    def test_sanitize_layer_edit_lines_strips_pipe_and_colon_line_numbers(self):
        raw = [
            "@@ replace 1-2",
            "   1: function layer_logic(ctx, STATE, t, dt, STAGE) {",
            "  2|   STATE.ok = 1;",
            "   3: }",
        ]
        cleaned = cl.sanitize_layer_edit_lines(raw)
        self.assertEqual(
            cleaned,
            [
                "@@ replace 1-2",
                "function layer_logic(ctx, STATE, t, dt, STAGE) {",
                "  STATE.ok = 1;",
                "}",
            ],
        )

    def test_auto_layers_completes_on_max_turns_and_visual_hint_avoids_60_line_wipe(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            spec = {
                "theme": "Real Until Impossible #1",
                "goal": cl.AUTO_LAYERS_PROMPT_JA,
                "title_ja": "リアル追求",
                "layers": "auto",
                "lines": 600,
                "max_turns": 4,
            }
            (work / "coop_special.json").write_text(json.dumps(spec, ensure_ascii=False), encoding="utf-8")
            st = mc.new_state()
            self.assertTrue(mc._apply_special_if_needed(work, st))
            p = st["piece"]
            self.assertEqual(p["layers_mode"], "auto")
            self.assertEqual(p["coder"], "maru3")
            p["layer_plan"] = [dict(x) for x in cl.DEFAULT_PLAN]
            p["layer_codes"] = cl.init_layer_codes(p["layer_plan"], "Pocket watch")
            p["code"] = cl.bundle_auto_layers(p["layer_plan"], p["layer_codes"])
            p["browser_broken"] = True
            p["turn"] = 3

            # visual_hint must NOT tell auto_layers to rewrite into 60-100 lines or add return function update
            vhint = cv.visual_hint(work, p)
            self.assertNotIn("60-100 complete runnable lines", vhint)
            self.assertNotIn("no top-level `return function update", vhint)

            # Reaching max_turns (turn 4) with valid code returns "complete" (series_turns), not "cap"!
            p["browser_broken"] = False
            pc_ok = {"jab": "", "missing": ["polish"], "none": False, "pick": 1, "pick_text": "polish", "fumble": False}
            mac_ok = {"comment": "ok", "idea": "", "agree": False, "pick": 1, "pick_text": "polish",
                      "add": ["+ x"], "code": p["code"], "fumble": False, "reason": ""}
            out = mc.apply_cycle(p, pc_ok, mac_ok)
            self.assertEqual(out, "complete")
            self.assertEqual(p.get("close_why"), "series_turns")

            # And if "cap" ever occurs (e.g. 0-line piece), mc_end_line uses custom max_turns instead of hardcoded 16
            cap_line, _ = mc.mc_end_line({"result": "cap", "title_ja": "リアル追求", "max_turns": 24})
            self.assertIn("24回に来たので", cap_line)

    def test_auto_injects_missing_glsl_uniforms_and_catches_undeclared_vars_and_heavy_canvas2d(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Watch escapement")

        # 1. Shader referencing built-in uRes & uDt without declaring them is auto-healed!
        missing_ures = """STAGE.shader(
          'varying vec2 vUv;',
          'uniform float uTime;',
          'uniform sampler2D uTex;',
          'void main() {',
          '  vec2 px = 1.0 / uRes;',
          '  vec3 col = texture2D(uTex, clamp(vUv + px * sin(uTime + uDt), 0.002, 0.998)).rgb;',
          '  gl_FragColor = vec4(col, 1.0);',
          '}'
        );"""
        healed = cl.normalize_shader_layer(missing_ures)
        self.assertIn("uniform vec2 uRes;", healed)
        self.assertIn("uniform float uDt;", healed)
        ok_u, bundled_u, rsn_u = cl.validate_layer_edit(plan, "shader", missing_ures, codes)
        self.assertTrue(ok_u, rsn_u)
        self.assertIn("uniform vec2 uRes;", bundled_u)

        # 2. Shader with custom helper function, comma-separated vars, for-loop, and swizzles passes
        helper_glsl = """STAGE.shader(
          'varying vec2 vUv;',
          'uniform float uTime;',
          'uniform sampler2D uTex;',
          'float vignette(vec2 p, float strength) {',
          '  float dx = p.x - 0.5, dy = p.y - 0.5;',
          '  return 1.0 - strength * (dx * dx + dy * dy);',
          '}',
          'void main() {',
          '  vec3 acc = vec3(0.0);',
          '  for (int i = 0; i < 3; i++) {',
          '    acc += texture2D(uTex, vUv).rgb / 3.0;',
          '  }',
          '  gl_FragColor = vec4(acc * vignette(vUv, 0.35 + 0.02 * sin(uTime)), 1.0);',
          '}'
        );"""
        ok_h, _, rsn_h = cl.validate_layer_edit(plan, "shader", helper_glsl, codes)
        self.assertTrue(ok_h, rsn_h)

        # 3. Shader referencing truly undeclared GLSL variable (`lum`) is rejected statically before Chrome!
        undecl_glsl = """STAGE.shader(
          'varying vec2 vUv;',
          'uniform sampler2D uTex;',
          'void main() {',
          '  vec3 col = texture2D(uTex, vUv).rgb;',
          '  gl_FragColor = vec4(col * lum, 1.0);',
          '}'
        );"""
        ok_bad, _, rsn_bad = cl.validate_layer_edit(plan, "shader", undecl_glsl, codes)
        self.assertFalse(ok_bad)
        self.assertEqual(rsn_bad, "shader_undeclared_glsl_id:lum")

        # 4. Steady-state per-frame Canvas2D heavy draw loop is rejected, while offscreen STATE.bg caching passes!
        if cl._resolve_node_bin():
            heavy_every_frame = """function layer_visual(ctx, STATE, t, dt, STAGE) {
  ctx.fillStyle = STAGE.hex(0x334455);
  for (let y = 0; y < 40; y++) {
    for (let x = 0; x < 40; x++) {
      ctx.fillRect(x * 8, y * 8, 6, 6);
    }
  }
}"""
            ok_hv, _, rsn_hv = cl.validate_layer_edit(plan, "visual", heavy_every_frame, codes)
            self.assertFalse(ok_hv)
            self.assertIn("canvas2d_heavy_per_frame", rsn_hv)

            heavy_cached_once = """function layer_visual(ctx, STATE, t, dt, STAGE) {
  if (!STATE.visual) STATE.visual = {};
  if (!STATE.visual.bg) {
    const bg = document.createElement('canvas');
    bg.width = 390; bg.height = 338;
    const bctx = bg.getContext('2d');
    bctx.fillStyle = STAGE.hex(0x334455);
    for (let y = 0; y < 50; y++) {
      for (let x = 0; x < 50; x++) {
        bctx.fillRect(x * 7, y * 6, 5, 5);
      }
    }
    STATE.visual.bg = bg;
  }
  ctx.drawImage(STATE.visual.bg, 0, 0);
  ctx.fillStyle = STAGE.hex(0xffaa44);
  ctx.fillRect(20, 20, 40, 12);
}"""
            ok_ok, _, rsn_ok = cl.validate_layer_edit(plan, "visual", heavy_cached_once, codes)
            self.assertTrue(ok_ok, rsn_ok)

        # 5. Operator-authored coop_special.json piece uses kind='mc' so Python-measured stats never get false fabrication tags
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            spec = {"theme": "Real Craft", "goal": cl.AUTO_LAYERS_PROMPT_JA, "title_ja": "硝子細工", "layers": "auto", "lines": 600}
            (work / "coop_special.json").write_text(json.dumps(spec, ensure_ascii=False), encoding="utf-8")
            st = mc.new_state()
            mc._apply_special_if_needed(work, st)
            mc.save_state(work, st)
            snap = mc.snapshot(work)
            self.assertTrue(snap["special_fixed_title"])
            _, start_kind = mc.mc_start_line(snap)
            self.assertEqual(start_kind, "mc")
            _, end_kind = mc.mc_end_line({
                "result": "complete", "title_ja": "硝子細工", "turn": 8, "code_lines": 612,
                "special_fixed_title": True, "retro": {"turns": 8, "code_lines": 612, "fumble_count": 0},
            })
            self.assertEqual(end_kind, "mc")

    def test_publish_live_gist_process_classification(self):
        self.assertEqual(
            plg._classify_process_cmd("/usr/local/bin/python3 /Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku/scripts/manzai_loop.py"),
            "manzai_loop.py",
        )
        self.assertEqual(
            plg._classify_process_cmd("/Users/yy/Nice_boat_period_minimal/mini_bunshinkyoku/target/release/mini_bunshinkyoku"),
            "mini_bunshinkyoku",
        )

    def test_starter_layers_render_immediate_stage_preview_without_pitch_black_turn(self):
        plan = [dict(x) for x in cl.DEFAULT_PLAN]
        codes = cl.init_layer_codes(plan, "Espresso extraction")
        # Logic starter stays lightweight state-only; visual starter renders an animated horizon + hero preview (<30L)
        self.assertNotIn("fillRect", codes["logic"])
        self.assertIn("fillRect", codes["visual"])
        self.assertIn("ellipse", codes["visual"])
        vis_ne = sum(1 for ln in codes["visual"].splitlines() if ln.strip())
        self.assertLess(vis_ne, 30, "starter visual must stay well below 45-line layer_shrunk guard")

        # Editing logic on Turn 2 keeps the visual underpainting alive and passes Node runtime check
        new_logic = (
            "function layer_logic(ctx, STATE, t, dt, STAGE) {\n"
            "  if (!STATE.logic) STATE.logic = { pressure: 0 };\n"
            "  STATE.logic.pressure = 0.5 + 0.5 * Math.sin(t * 2.0);\n"
            "}\n"
        )
        ok, bundled, rsn = cl.validate_layer_edit(plan, "logic", new_logic, codes)
        self.assertTrue(ok, rsn)
        self.assertIn("ellipse", bundled)

        # Custom-named layers without a literal 'visual' name still assign preview to one JS layer
        custom_plan = [
            {"name": "physics", "role": "forces", "owner": "Mac", "kind": "js"},
            {"name": "aquarium", "role": "jellyfish hero", "owner": "Mac", "kind": "js"},
        ]
        custom_codes = cl.init_layer_codes(custom_plan, "Bioluminescent jellyfish")
        self.assertNotIn("fillRect", custom_codes["physics"])
        self.assertIn("ellipse", custom_codes["aquarium"])
        self.assertNotEqual(
            cl._subject_preview_palette("Espresso extraction"),
            cl._subject_preview_palette("Deep sea submarine"),
        )


if __name__ == "__main__":
    unittest.main()
