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
        # 行番号がちゃんと付いており、EDIT: @@ replace が正確に指せること
        self.assertIn("  1| function thinkP2", p2_prompt)

    def test_nodejs_runtime_execution_ko_and_shockwave_pulses(self):
        if not shutil.which("node"):
            self.skipTest("node not installed")
        bundled = ca.bundle_arena(
            ca.STARTER_ENGINE,
            ca.STARTER_FIGHTER1,
            ca.STARTER_FIGHTER2,
            ca.STARTER_VISUAL,
            ca.STARTER_SHADER,
        )
        chk = cc.check(bundled)
        # 実 index.html と同じ wrapped ソースを new Function("THREE", "scene", "camera", "Math", "document", "STAGE", src) で実行
        harness = (
            "const ctx = {\n"
            "  fillStyle: '', strokeStyle: '', lineWidth: 1, lineCap: 'round', globalCompositeOperation: 'source-over',\n"
            "  fillRect(){}, strokeRect(){}, clearRect(){}, beginPath(){}, moveTo(){}, lineTo(){},\n"
            "  arc(){}, ellipse(){}, stroke(){}, fill(){}, save(){}, restore(){}, translate(){}, rotate(){}\n"
            "};\n"
            "let lastTelem = null, pulses = 0;\n"
            "const STAGE = {\n"
            "  W: 640, H: 360,\n"
            "  canvas2d(){ return { ctx: ctx, W: 640, H: 360 }; },\n"
            "  hex(n){ return '#' + n.toString(16).padStart(6, '0'); },\n"
            "  rgba(n, a){ return 'rgba(0,0,0,' + a + ')'; },\n"
            "  glow(){},\n"
            "  shader(){},\n"
            "  pulse(){ pulses++; },\n"
            "  telemetry(o){ lastTelem = o; }\n"
            "};\n"
            "const fn = new Function('THREE', 'scene', 'camera', 'Math', 'document', 'STAGE', "
            + json.dumps(chk.wrapped())
            + ");\n"
            "const upd = fn({}, {}, {}, Math, {}, STAGE);\n"
            "if (typeof upd !== 'function') process.exit(2);\n"
            "for (let i = 0; i < 900; i++) { upd(i / 60, 1 / 60); }\n"
            "if (!lastTelem) process.exit(3);\n"
            "console.log(JSON.stringify({ telem: lastTelem, pulses: pulses }));\n"
        )
        proc = subprocess.run(["node", "-e", harness], capture_output=True, text=True, timeout=10)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        res = json.loads(proc.stdout.strip())
        out = res["telem"]
        # 棒立ちではなく開幕から実戦が回り、ヒット・衝撃波 pulse・KO勝利が発生していること！
        self.assertGreaterEqual(out["p1Wins"] + out["p2Wins"], 1)
        self.assertGreater(out["p1Hits"] + out["p2Hits"], 5)
        self.assertGreater(res["pulses"], 0)

    def test_engine_lock_audit_and_anti_washout_guards(self):
        # ダメージ処理も勝敗もない壊れた engine.js だと design_turns(4) 到達時に最大2ターン緊急延長される
        dead_eng = "function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) { thinkP1({}, {}, {}); thinkP2({}, {}, {}); }"
        piece = {"turn": 4, "design_turns": 4, "arena_spec": "1. Rules\n" * 10, "engine_code": dead_eng}
        self.assertEqual(ca.target_module_for_turn(piece, 4), ("design", "engine"))
        self.assertEqual(ca.target_module_for_turn(piece, 5), ("design", "engine"))
        # 最大延長を超えたら battle へ移行し、一度 battle に入ったら二度と engine は開かない
        self.assertEqual(ca.target_module_for_turn(piece, 6)[0], "battle")
        piece["arena_phase"] = "battle"
        self.assertEqual(ca.target_module_for_turn(piece, 4)[0], "battle")

        # visual.js で STAGE.glow(true) を閉じ忘れた場合は拒否されること
        base = dict(
            engine_code=ca.STARTER_ENGINE,
            fighter1_code=ca.STARTER_FIGHTER1,
            fighter2_code=ca.STARTER_FIGHTER2,
            visual_code=ca.STARTER_VISUAL,
            shader_code=ca.STARTER_SHADER,
        )
        bad_vis = "function renderVisual(STATE, ctx, STAGE, t, dt) { STAGE.glow(true); ctx.fillRect(0, 0, 10, 10); }"
        ok, _, rsn = ca.validate_arena_edit("visual", bad_vis, **base)
        self.assertFalse(ok)
        self.assertIn("unclosed_STAGE_glow", rsn)

        # 行番号プレフィックス付きの編集行がきれいに剥がされること
        cleaned = ca.sanitize_edit_lines(["@@ replace 1-2", "  1| const a = 1;", " 12 | return a;"])
        self.assertEqual(cleaned, ["@@ replace 1-2", "const a = 1;", "return a;"])

    def test_should_close_does_not_kill_arena_on_stall(self):
        piece = {
            "arena": True,
            "split": False,
            "endless": False,
            "max_turns": 24,
            "lines": 850,
            "code": ca.bundle_arena(
                ca.STARTER_ENGINE, ca.STARTER_FIGHTER1, ca.STARTER_FIGHTER2,
                ca.STARTER_VISUAL, ca.STARTER_SHADER,
            ),
            "started_at": 1000.0,
            "last_grew_at": 1000.0,
        }
        # 30分経過しても行数目標や5分停滞で勝手に途中終了しないこと！
        self.assertIsNone(mc.should_close(piece, now=2800.0))

    def test_live_stats_read_losing_coaching_and_manzai_rivalry_sync(self):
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
                    "p1Blocks": 0,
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
            self.assertIn("high whiff count", p1_note)
            self.assertIn("zero blocks", p1_note)
            p2_note = ca.format_arena_stats_for_prompt(st, "fighter2")
            self.assertIn("COACHING NOTE (BLUE LEADS 4-1)", p2_note)
            banter = ca.format_arena_stats_for_banter(st)
            self.assertIn("Red(Mac) 1 - 4 Blue(PC)", banter)
            self.assertIn("Blue(PC) LEADS", banter)
            verdict = ca.crown_season_verdict_ja(st, lap=1)
            self.assertIn("青コーナーPC", verdict)

            # 漫才プロンプト同期ブロック（live_studio_sync_en）と active_coder にもスコア＆コーナー対決が乗ること
            (work / "coop_special.json").write_text(
                json.dumps({
                    "theme": "Self-Designed Coding Battle Arena",
                    "goal": "Design & fight!",
                    "arena": True,
                    "design_turns": 4,
                    "max_turns": 12,
                }),
                encoding="utf-8",
            )
            state = mc.load_state(work)
            mc._apply_special_if_needed(work, state)
            state["piece"]["arena_spec"] = "1. GAME CONCEPT: High-voltage parry & guard-break karate\n2. PLAYER API: jab/heavy/parry\n" + ("x " * 30)
            state["piece"]["turn"] = 5  # turn 5 (design_turns=4 -> battle index 1 -> fighter2 = Blue/PC!)
            state["piece"]["arena_phase"] = "battle"
            mc.save_state(work, state)

            self.assertEqual(mc.active_coder(work), "robo")
            sync_en = mc.live_studio_sync_en(work)
            self.assertIn("[LIVE MARTIAL-ARTS ARENA SYNC]", sync_en)
            self.assertIn("REFEREE ENGINE IS LOCKED", sync_en)
            self.assertIn("Red(Mac) 1 - 4 Blue(PC)", sync_en)

    def test_special_json_arena_init_archive_and_season2_rule_revision(self):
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

            # 設計書と AI を更新してシーズン1完走＆アーカイブ
            p["arena_spec"] = "1. CONCEPT: Tactical duel\n2. API: strike/guard/dash\n3. WIN: First to 0 HP loses." + (" more" * 15)
            p["fighter1_code"] = "function thinkP1(me, opp, world) { return { move: 1, action: 'strike' }; }"
            mc.finish_piece(work, st, "complete")
            mc.save_state(work, st)

            # 次シーズン開始時: 前シーズンのコードは引き継ぎつつ、prev_arena_spec に旧仕様が入り Turn 0 で新ルール改定会議(spec)が開かれること！
            st2 = mc.load_state(work)
            changed2 = mc._apply_special_if_needed(work, st2)
            self.assertTrue(changed2)
            p2 = st2["piece"]
            self.assertEqual(p2["lap"], 2)
            self.assertEqual(p2["arena_spec"], "")
            self.assertIn("Tactical duel", p2["prev_arena_spec"])
            self.assertEqual(ca.target_module_for_turn(p2, 0), ("design", "spec"))
            self.assertIn("PREVIOUS SEASON SPEC", ca.spec_design_user(p2))
            self.assertIn("action: 'strike'", p2["fighter1_code"])

    def test_legacy_hot_heal_and_step3_hall_of_fame(self):
        # 稼働中の旧2丸棒立ちスターター(STAGE.w / ダメージ0)が次ターンで即座に新スパーリング骨格へヒールされること
        legacy = {
            "arena": True,
            "engine_code": "function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) { const w = STAGE.w; thinkP1({},{},{}); thinkP2({},{},{}); }",
            "fighter1_code": "function thinkP1(me, opp, world) {\n  return { move: world.dist > 90 ? 1 : 0, action: 'idle' };\n}",
            "fighter2_code": "function thinkP2(me, opp, world) {\n  return { move: world.dist > 90 ? -1 : 0, action: 'idle' };\n}",
            "visual_code": "function renderVisual(STATE, ctx, STAGE, t, dt) { ctx.arc(p1.x, p1.y, 18, 0, 6.28); }",
            "shader_code": "",
        }
        self.assertTrue(ca.heal_legacy_arena_piece(legacy))
        self.assertTrue(ca.engine_is_battle_ready(legacy["engine_code"]))
        self.assertIn("_drawFighterBody", legacy["visual_code"])
        chk = cc.check(legacy["code"])
        self.assertFalse(chk.repaired)

        # Step 3: 歴代王者殿堂入り＆通算ベルト集計
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            p = {
                "arena": True,
                "lap": 1,
                "theme": "Self-Designed Coding Battle Arena",
                "arena_spec": "1. GAME CONCEPT: Counter-parry martial arts",
                "engine_code": ca.STARTER_ENGINE,
                "fighter1_code": "function thinkP1(me, opp, world) { /* CHAMP_RED */ return { move: 1, action: 'strike' }; }",
                "fighter2_code": ca.STARTER_FIGHTER2,
            }
            hof = ca.record_hall_of_fame(work, p, {"p1Wins": 5, "p2Wins": 2, "p1Hits": 30, "p2Hits": 14})
            self.assertEqual(hof["red_belts"], 1)
            self.assertEqual(hof["blue_belts"], 0)
            self.assertTrue((work / "coop_build" / "fighters" / "season-001-red-champ.js").is_file())
            banner = ca.format_hall_of_fame_banner(work)
            self.assertIn("ALL-TIME CHAMPIONSHIP BELTS: Red(Mac) 1 - 0 Blue(PC)", banner)
            verdict = ca.crown_season_verdict_ja({"p1Wins": 5, "p2Wins": 2}, lap=1, belt_record=hof)
            self.assertIn("赤Mac 1冠 対 青PC 0冠", verdict)

            # 殿堂入り王者のスカウティングレポート（赤＝防衛戦、青＝王座挑戦）
            scout_red = ca.format_champion_scouting_for_prompt(work, "fighter1")
            scout_blue = ca.format_champion_scouting_for_prompt(work, "fighter2")
            self.assertIn("TITLE DEFENSE", scout_red)
            self.assertIn("TITLE CHALLENGE", scout_blue)
            self.assertIn("strike", scout_blue)

    def test_preflight_runtime_sandbox_and_stamina_nan_armor(self):
        if not shutil.which("node"):
            self.skipTest("node not installed")
        base = dict(
            engine_code=ca.STARTER_ENGINE,
            fighter1_code=ca.STARTER_FIGHTER1,
            fighter2_code=ca.STARTER_FIGHTER2,
            visual_code=ca.STARTER_VISUAL,
            shader_code=ca.STARTER_SHADER,
        )
        # 1. Chrome に送る前に TypeError (undefined.boom) を Node 事前サンドボックスで即拒否できること！
        crashing_f1 = "function thinkP1(me, opp, world) { return { move: opp.missingObj.boom, action: 'idle' }; }"
        ok, _, rsn = ca.validate_arena_edit("fighter1", crashing_f1, **base)
        self.assertFalse(ok)
        self.assertIn("runtime_error:", rsn)

        # 2. engine が stamina だけ渡して fighter が me.energy を読んだり、NaN 座標が発生してもランナー装甲で自動回復して動くこと！
        quirky_eng = (
            "function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) {\n"
            "  if (!STATE.arena) {\n"
            "    STATE.arena = { bout: 1, roundTime: 0, winner: 0, p1: { x: 0 / 0, y: 200, hp: 100, stamina: 55, wins: 0 }, p2: { x: 420, y: 200, hp: 100, stamina: 55, wins: 0 }, events: [] };\n"
            "  }\n"
            "  const a = STATE.arena;\n"
            "  const c1 = thinkP1({ x: a.p1.x, hp: a.p1.hp, stamina: a.p1.stamina }, { x: a.p2.x, hp: a.p2.hp, stamina: a.p2.stamina }, {});\n"
            "  const c2 = thinkP2({ x: a.p2.x, hp: a.p2.hp, stamina: a.p2.stamina }, { x: a.p1.x, hp: a.p1.hp, stamina: a.p1.stamina }, {});\n"
            "  if (c1.action === 'strike') { a.p2.hp = a.p2.hp - 10; }\n"
            "  if (c2.action === 'strike') { a.p1.hp = a.p1.hp - 10; }\n"
            "  if (a.p1.hp <= 0) { a.p2.wins = a.p2.wins + 1; a.p1.hp = 100; }\n"
            "}"
        )
        energy_reader_f1 = "function thinkP1(me, opp, world) { return { move: 1, action: (me.energy >= 50 && world.dist > 10) ? 'strike' : 'idle' }; }"
        ok2, _, rsn2 = ca.validate_arena_edit(
            "engine", quirky_eng,
            fighter1_code=energy_reader_f1,
            fighter2_code=ca.STARTER_FIGHTER2,
            visual_code=ca.STARTER_VISUAL,
            shader_code=ca.STARTER_SHADER,
        )
        self.assertTrue(ok2, rsn2)

    def test_arena_climax_sticky_ledger_24key_budget_and_corner_lighting(self):
        import browser_src_helper as bsh
        import coop_code as cc

        # 1) Bundled arena passes check & sets 1.55 KO pulse and 1.35 comeback pulse
        bundled = ca.bundle_arena(
            ca.STARTER_ENGINE, ca.STARTER_FIGHTER1, ca.STARTER_FIGHTER2, ca.STARTER_VISUAL, ca.STARTER_SHADER
        )
        chk = cc.check(bundled)
        self.assertIn("1.55", chk.body)
        self.assertIn("1.35", chk.body)
        self.assertIn("if (++n >= 17) break;", chk.wrapped())

        # 2) Simulate 0.5s helper polling across a dramatic Blue (PC) 56-HP deficit -> comeback hit -> KO -> Bout #2 reset!
        tracker = bsh.new_arena_climax_tracker()
        now_ms = 1_797_600_000_000

        # Poll 1: Blue (p2) falls behind 32 HP vs Red (p1) 88 HP (deficit = 56 HP)
        s1 = bsh.update_arena_climax_ledger(
            tracker,
            {"bout": 1, "winner": 0, "p1Wins": 1, "p2Wins": 0, "p1Hp": 88, "p2Hp": 32, "p2Action": "guard"},
            {"last_ts_ms": now_ms, "power": 1.05},
            now_ms=now_ms,
        )
        self.assertNotIn("last_comeback_side", s1)

        # Poll 2: Blue lands a huge counter-combo flipping HP to 24 vs 32!
        s2 = bsh.update_arena_climax_ledger(
            tracker,
            {"bout": 1, "winner": 0, "p1Wins": 1, "p2Wins": 0, "p1Hp": 24, "p2Hp": 32, "p2Action": "strike"},
            {"last_ts_ms": now_ms + 500, "power": 1.35},
            now_ms=now_ms + 500,
        )
        self.assertEqual(s2["last_comeback_side"], 2)
        self.assertEqual(s2["last_comeback_deficit"], 56)

        # Poll 3: Blue finishes the Comeback KO (winner=2, p2Wins=1), then Poll 4 resets to Bout #2 (winner=0, 100-100)!
        bsh.update_arena_climax_ledger(
            tracker,
            {"bout": 1, "winner": 2, "p1Wins": 1, "p2Wins": 1, "p1Hp": 0, "p2Hp": 28, "p2Action": "strike"},
            {"last_ts_ms": now_ms + 1000, "power": 1.55},
            now_ms=now_ms + 1000,
        )
        s4 = bsh.update_arena_climax_ledger(
            tracker,
            {"bout": 2, "winner": 0, "p1Wins": 1, "p2Wins": 1, "p1Hp": 100, "p2Hp": 100, "p2Action": "idle"},
            {"last_ts_ms": now_ms + 1000, "power": 1.55},
            now_ms=now_ms + 2600,
        )
        # Sticky KO survives Bout #2 reset!
        self.assertEqual(s4["last_ko_winner"], 2)
        self.assertEqual(s4["last_ko_bout"], 1)
        self.assertTrue(s4["last_ko_comeback"])
        self.assertEqual(s4["p2Action"], "idle")

        with tempfile.TemporaryDirectory() as td:
            w = Path(td)
            bdir = w / "browser_src"
            bdir.mkdir(parents=True)
            bsh.write_arena_stats(bdir, s4)
            bsh.write_pulse_sync(bdir, {"count": 4, "last_ts_ms": now_ms + 1000, "period_ms": 4400, "x": 460, "y": 220, "power": 1.55, "spam": False})
            ac_blue = ca.analyze_arena_climax(w, {"arena": True}, now_ms=now_ms + 3000)
            self.assertTrue(ac_blue["active"])
            self.assertEqual(ac_blue["kind"], "ko_comeback")
            self.assertEqual(ac_blue["side"], 2)
            self.assertEqual((ac_blue["theme"], ac_blue["prop"], ac_blue["corner_ja"]), ("cyber", "watt", "青コーナーPC"))
            self.assertEqual(ac_blue["ring_zone_ja"], "青コーナー側ロープ際")

            # Red Corner clean KO snapshot maps to crimson `ninkyo` + `stove`
            ac_red = ca.analyze_arena_climax(
                w, {"arena": True},
                stats={"bout": 3, "winner": 1, "p1Wins": 2, "p2Wins": 1, "p1Hp": 64, "p2Hp": 0},
                now_ms=now_ms + 4000,
            )
            self.assertTrue(ac_red["active"])
            self.assertEqual(ac_red["kind"], "ko_finish")
            self.assertEqual((ac_red["theme"], ac_red["prop"], ac_red["corner_ja"]), ("ninkyo", "stove", "赤コーナーMac"))


if __name__ == "__main__":
    unittest.main()
