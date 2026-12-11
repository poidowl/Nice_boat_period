#!/usr/bin/env python3
"""test_coop_arena.py: ローカルLLM自律設計＆実戦バトルアリーナ基盤の単体・統合テスト。"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import coop_arena as ca
import coop_code as cc
import manzai_coop as mc


class CoopArenaUnitTest(unittest.TestCase):
    def test_starter_bundle_passes_coop_code_check(self):
        bundled = ca.bundle_arena(
            ca.STARTER_ENGINE,
            ca.STARTER_FIGHTER1,
            ca.STARTER_FIGHTER2,
            ca.STARTER_VISUAL,
            ca.STARTER_SHADER,
        )
        chk = cc.check(bundled)
        self.assertFalse(chk.repaired)
        self.assertIn("STAGE.canvas2d()", chk.body)
        self.assertIn("return function update(t, dt)", chk.body)
        self.assertIn("STAGE.telemetry(", chk.body)
        self.assertIn("stepArena(STATE, STAGE, t, stepDt, _safeP1, _safeP2)", chk.body)
        self.assertIn("renderVisual(STATE, ctx, STAGE, t, stepDt)", chk.body)

    def test_two_phase_rotation_and_engine_lock(self):
        piece = {"turn": 0, "design_turns": 6, "arena_spec": ""}
        # Turn 0: spec が空なので設計会議ターン
        self.assertEqual(ca.target_module_for_turn(piece, 0), ("design", "spec"))
        # spec が入ったら Turn 1..5 は engine/visual/engine/shader/engine
        piece["arena_spec"] = "1. CONCEPT\n2. API\n3. RULES\n" + ("detail " * 20)
        seq_design = [ca.target_module_for_turn(piece, t) for t in range(1, 6)]
        self.assertEqual(
            seq_design,
            [
                ("design", "engine"),
                ("design", "visual"),
                ("design", "engine"),
                ("design", "shader"),
                ("design", "engine"),
            ],
        )
        # Turn 6 以降は battle フェーズ！ engine は二度とターゲットにならない（凍結保証）
        seq_battle = [ca.target_module_for_turn(piece, t) for t in range(6, 16)]
        self.assertTrue(all(ph == "battle" for ph, _ in seq_battle))
        self.assertFalse(any(tgt == "engine" for _, tgt in seq_battle))
        self.assertEqual(
            [tgt for _, tgt in seq_battle[:5]],
            ["fighter1", "fighter2", "fighter1", "fighter2", "visual"],
        )

    def test_anticheat_rejects_state_stage_and_opponent_access(self):
        base = dict(
            engine_code=ca.STARTER_ENGINE,
            fighter1_code=ca.STARTER_FIGHTER1,
            fighter2_code=ca.STARTER_FIGHTER2,
            visual_code=ca.STARTER_VISUAL,
            shader_code=ca.STARTER_SHADER,
        )
        # STATE をいじるチート
        cheat1 = "function thinkP1(me, opp, world) { STATE.arena.p2.hp = 0; return { move: 0, action: 'idle' }; }"
        ok, _, rsn = ca.validate_arena_edit("fighter1", cheat1, **base)
        self.assertFalse(ok)
        self.assertIn("cheat_forbidden_STATE", rsn)

        # 相手関数 thinkP2 を呼ぶチート
        cheat2 = "function thinkP1(me, opp, world) { const o = thinkP2(opp, me, world); return { move: 0, action: o.action }; }"
        ok, _, rsn = ca.validate_arena_edit("fighter1", cheat2, **base)
        self.assertFalse(ok)
        self.assertIn("cheat_access_thinkP2", rsn)

        # fighter2 が ctx に触るチート
        cheat3 = "function thinkP2(me, opp, world) { ctx.clearRect(0, 0, 10, 10); return { move: 0, action: 'idle' }; }"
        ok, _, rsn = ca.validate_arena_edit("fighter2", cheat3, **base)
        self.assertFalse(ok)
        self.assertIn("cheat_forbidden_ctx", rsn)

        # 合法な AI 強化はパス
        fair_f1 = (
            "function thinkP1(me, opp, world) {\n"
            "  const dir = opp.x >= me.x ? 1 : -1;\n"
            "  if (world.dist > 80) return { move: dir, action: 'dash' };\n"
            "  if (me.energy >= 20) return { move: 0, action: 'strike' };\n"
            "  return { move: -dir, action: 'guard' };\n"
            "}"
        )
        ok, bundled, rsn = ca.validate_arena_edit("fighter1", fair_f1, **base)
        self.assertTrue(ok, rsn)
        self.assertIn("action: 'strike'", bundled)

    def test_engine_and_shader_validation(self):
        base = dict(
            engine_code=ca.STARTER_ENGINE,
            fighter1_code=ca.STARTER_FIGHTER1,
            fighter2_code=ca.STARTER_FIGHTER2,
            visual_code=ca.STARTER_VISUAL,
            shader_code=ca.STARTER_SHADER,
        )
        # thinkP2 を呼ばない不公平なエンジンは拒否
        bad_eng = "function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) { thinkP1({}, {}, {}); }"
        ok, _, rsn = ca.validate_arena_edit("engine", bad_eng, **base)
        self.assertFalse(ok)
        self.assertEqual(rsn, "engine_must_call_both_fighters")

        # uTex がないシェーダーは拒否
        bad_shd = "STAGE.shader('void main(){ gl_FragColor = vec4(1.0); }');"
        ok, _, rsn = ca.validate_arena_edit("shader", bad_shd, **base)
        self.assertFalse(ok)
        self.assertEqual(rsn, "missing_uTex_in_shader")

    def test_battle_prompt_shows_locked_engine_but_hides_opponent_code(self):
        piece = {
            "theme": "Self-Designed Coding Arena",
            "goal": "Design and fight",
            "turn": 10,
            "design_turns": 10,
            "arena_spec": "1. CONCEPT: Energy duel\n2. API: strike/guard/dash\n3. WIN: KO at 0 HP",
            "engine_code": ca.STARTER_ENGINE,
            "fighter1_code": "function thinkP1(me, opp, world) { /* RED_SECRET */ return { move: 1, action: 'idle' }; }",
            "fighter2_code": "function thinkP2(me, opp, world) { /* BLUE_SECRET */ return { move: -1, action: 'idle' }; }",
            "visual_code": ca.STARTER_VISUAL,
            "shader_code": ca.STARTER_SHADER,
        }
        p1_prompt = ca.arena_user_prompt(piece, "battle", "fighter1", "upgrade tactics", coder_label="Mac")
        self.assertIn("LOCKED REFEREE ENGINE", p1_prompt)
        self.assertIn("RED_SECRET", p1_prompt)
        self.assertNotIn("BLUE_SECRET", p1_prompt)

        p2_prompt = ca.arena_user_prompt(piece, "battle", "fighter2", "counter red", coder_label="PC")
        self.assertIn("LOCKED REFEREE ENGINE", p2_prompt)
        self.assertIn("BLUE_SECRET", p2_prompt)
        self.assertNotIn("RED_SECRET", p2_prompt)

    def test_nodejs_runtime_execution_and_telemetry(self):
        if not shutil.which("node"):
            self.skipTest("node not installed")
        bundled = ca.bundle_arena(
            ca.STARTER_ENGINE,
            ca.STARTER_FIGHTER1,
            ca.STARTER_FIGHTER2,
            ca.STARTER_VISUAL,
            ca.STARTER_SHADER,
        )
        # 実 index.html と同じ new Function("THREE", "scene", "camera", "Math", "document", "STAGE", src) で実行
        harness = (
            "const ctx = {\n"
            "  fillStyle: '', strokeStyle: '', lineWidth: 1,\n"
            "  fillRect(){}, clearRect(){}, beginPath(){}, moveTo(){}, lineTo(){},\n"
            "  arc(){}, ellipse(){}, stroke(){}, fill(){}, save(){}, restore(){}, translate(){}, rotate(){}\n"
            "};\n"
            "let lastTelem = null;\n"
            "const STAGE = {\n"
            "  W: 640, H: 360,\n"
            "  canvas2d(){ return { ctx: ctx, W: 640, H: 360 }; },\n"
            "  hex(n){ return '#' + n.toString(16).padStart(6, '0'); },\n"
            "  rgba(n, a){ return 'rgba(0,0,0,' + a + ')'; },\n"
            "  shader(){},\n"
            "  pulse(){},\n"
            "  telemetry(o){ lastTelem = o; }\n"
            "};\n"
            "const fn = new Function('THREE', 'scene', 'camera', 'Math', 'document', 'STAGE', "
            + json.dumps(bundled)
            + ");\n"
            "const upd = fn({}, {}, {}, Math, {}, STAGE);\n"
            "if (typeof upd !== 'function') process.exit(2);\n"
            "for (let i = 0; i < 180; i++) { upd(i / 60, 1 / 60); }\n"
            "if (!lastTelem) process.exit(3);\n"
            "console.log(JSON.stringify(lastTelem));\n"
        )
        proc = subprocess.run(["node", "-e", harness], capture_output=True, text=True, timeout=10)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        out = json.loads(proc.stdout.strip())
        self.assertEqual(out["bout"], 1)
        self.assertGreater(out["roundTime"], 2.0)
        self.assertEqual(out["p1Hp"], 100)
        self.assertEqual(out["p2Hp"], 100)

    def test_live_stats_read_and_losing_fighter_coaching(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            bdir = work / "browser_src"
            bdir.mkdir(parents=True, exist_ok=True)
            import time as _time
            (bdir / "arena_stats.json").write_text(
                json.dumps({
                    "bout": 6,
                    "roundTime": 18.4,
                    "p1Wins": 1,
                    "p2Wins": 4,
                    "p1Hp": 32,
                    "p2Hp": 85,
                    "p1Energy": 14,
                    "p2Energy": 66,
                    "p1Hits": 5,
                    "p2Hits": 14,
                    "p1Blocks": 1,
                    "p2Blocks": 6,
                    "p1Whiffs": 9,
                    "p2Whiffs": 2,
                    "ts": int(_time.time()),
                }),
                encoding="utf-8",
            )
            st = ca.read_arena_stats(work)
            self.assertIsNotNone(st)
            p1_note = ca.format_arena_stats_for_prompt(st, "fighter1")
            self.assertIn("COACHING ALERT (RED IS LOSING 1-4)", p1_note)
            self.assertIn("hits=5", p1_note)
            p2_note = ca.format_arena_stats_for_prompt(st, "fighter2")
            self.assertIn("COACHING NOTE (BLUE LEADS 4-1)", p2_note)
            banter = ca.format_arena_stats_for_banter(st)
            self.assertIn("Red(Mac) 1 - 4 Blue(PC)", banter)
            self.assertIn("Blue(PC) LEADS", banter)

            # 0-0 停滞時は engine へバランス診断が出る
            stale_note = ca.format_arena_stats_for_prompt(
                {"bout": 1, "roundTime": 20.0, "p1Wins": 0, "p2Wins": 0, "p1Hp": 100, "p2Hp": 100},
                "engine",
            )
            self.assertIn("ENGINE BALANCE DIAGNOSTIC", stale_note)

    def test_special_json_arena_init_archive_and_carryover(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            (work / "coop_special.json").write_text(
                json.dumps({
                    "theme": "Self-Designed Coding Battle Arena",
                    "goal": "Design a fair coding battle system, lock engine.js, and fight!",
                    "arena": True,
                    "design_turns": 4,
                    "max_turns": 10,
                }),
                encoding="utf-8",
            )
            st = mc.load_state(work)
            changed = mc._apply_special_if_needed(work, st)
            self.assertTrue(changed)
            p = st["piece"]
            self.assertTrue(p.get("arena"))
            self.assertFalse(p.get("split"))
            self.assertEqual(p.get("design_turns"), 4)
            self.assertEqual(p.get("arena_phase"), "design")
            self.assertEqual(p.get("arena_spec"), "")
            self.assertIn("stepArena", p.get("code") or "")

            # 設計書と AI を更新してアーカイブ
            p["arena_spec"] = "1. CONCEPT: Tactical duel\n2. API: strike/guard/dash\n3. WIN: First to 0 HP loses."
            p["fighter1_code"] = "function thinkP1(me, opp, world) { return { move: 1, action: 'strike' }; }"
            arch = mc.archive_piece(work, st, "complete")
            self.assertIsNotNone(arch)

            # 次シーズンでアーカイブから復元できること
            loaded = mc._load_archived_arena(work, p["theme"])
            self.assertIsNotNone(loaded)
            self.assertIn("Tactical duel", loaded["arena_spec"])
            self.assertIn("action: 'strike'", loaded["fighter1_code"])


if __name__ == "__main__":
    unittest.main()
