#!/usr/bin/env python3
"""manzai_mastery Shinzui v4 (漫才4真髄エンジン & SemEval-2026 アンチ・スベリ検閲器) の単体・結合テスト。"""
from __future__ import annotations

import json
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import manzai_coop as cp
import manzai_guard as guard
import manzai_loop as L
import manzai_mastery as mm
from test_manzai import DECISION, FakeAir, JA_POOL, MARU_LINES, MockLlama, ROBO_LINES

HERE = Path(__file__).resolve().parent


class ManzaiMasteryUnitTest(unittest.TestCase):
    def _hard_ban_stems(self) -> list[str]:
        src = (HERE.parent / "src" / "fuse.rs").read_text(encoding="utf-8")
        block = src.split("HARD_BAN")[1].split("];")[0]
        return [w for w in re.findall(r'"([^"]+)"', block) if len(w) >= 2]

    def test_shinzui_four_essences_and_five_stage_arc(self):
        nori_used = False
        beats = []
        lines = ["いやさっきな、ワシの回転寿司が新幹線より速う回りだしたんや", "えっ、皿ごと飛んでいくやないですか"]
        for idx in range(10):
            role = "boke" if idx % 2 == 0 else "tsukkomi"
            spk = "maru3" if idx % 2 == 0 else "robo"
            bp = mm.plan_beat(
                idx, 10, role,
                speaker_key=spk,
                lines_ja=lines,
                prev_partner_en="My sushi lane spins at 6000 plates per second.",
                prev_partner_ja=lines[0] if idx % 2 == 1 else lines[1],
                topic="回転寿司のレーン",
                code_anchors=["InstancedMesh", "0xff3366"],
                last_fumble="unbalanced@24" if idx == 2 else "",
                nori_already_used=nori_used,
            )
            if bp.nori_tsukkomi:
                nori_used = True
            self.assertIn(bp.aizuchi_cue, mm.SAFE_AIZUCHI_WHITELIST)
            beats.append(bp)

        stages = [b.stage for b in beats]
        self.assertEqual(stages[:2], ["tsukami", "tsukami"])
        self.assertIn("rikutsu_boso", stages)
        self.assertIn("tendon_accel", stages)
        self.assertIn("yamaba_ma", stages)
        self.assertEqual(stages[-1], "ochi_callback")

        # 真髄①: 立ち話の錯覚 & 3度のズレ
        self.assertIn("STANDING-TALK ILLUSION", beats[0].en_director_note)
        self.assertIn("3-degree", beats[0].en_director_note)
        # 真髄②: 客席の違和感を0.1秒先に代弁する座標復元ツッコミ
        self.assertIn("0.1s", beats[3].en_director_note)
        # 真髄③: 音楽的相槌（序盤「はい」→中盤疑問形「ん？/えっ？」）と空白の間 vs 食い気味裏拍
        self.assertEqual(beats[0].aizuchi_cue, "はい")
        self.assertIn(beats[2].aizuchi_cue, ("ん？", "えっ？"))
        yamaba_boke = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 0)
        yamaba_tsk = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 1)
        self.assertGreaterEqual(yamaba_boke.gap_ms, 420)
        self.assertLessEqual(yamaba_tsk.gap_ms, -140)
        self.assertEqual(yamaba_tsk.firepower_tier, 5)
        # 真髄④: ポンコツさ→愛嬌への昇華
        self.assertIn("Flaw-to-Charm Chemistry", beats[2].en_director_note)
        self.assertEqual(sum(1 for b in beats if b.nori_tsukkomi), 1)

        # Director notes に HARD_BAN 語幹や実在漫才師名が一切混入していないことを検証
        stems = self._hard_ban_stems()
        real_names = ("横山", "島田", "やすし", "きよし", "洋助", "紳助", "ダウンタウン", "千鳥")
        for b in beats:
            blob = b.en_director_note + "\n" + b.ja_translator_note
            for st in stems:
                self.assertNotIn(st, blob)
            for nm in real_names:
                self.assertNotIn(nm, blob)
            self.assertEqual(guard.beep_count(blob), 0)

    def test_code_anchor_extraction_into_coop_live_studio_sync(self):
        js = """
        const steamCloud = new THREE.InstancedMesh(new THREE.TorusKnotGeometry(1.2, 0.3, 128, 16),
          new THREE.MeshStandardMaterial({ color: 0xff3366 }), 3000);
        for (let i = 0; i < 3000; i++) { STAGE.beat; }
        """
        anchors = mm.extract_code_anchors(js)
        self.assertIn("InstancedMesh", anchors)
        self.assertIn("TorusKnotGeometry", anchors)
        self.assertIn("0xff3366", anchors)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            st = cp.load_state(work)
            st["phase"] = "build"
            st["piece"]["theme"] = "銭湯の湯気"
            st["piece"]["code"] = js
            cp.save_state(work, st)
            sync_note = cp.live_studio_sync_en(work)
            self.assertIn("Concrete Code Tokens on Screen", sync_note)
            self.assertIn("InstancedMesh", sync_note)

    def test_bare_generic_tsukkomi_is_rejected_and_retried_for_concrete_audience_proxy(self):
        self.assertEqual(
            mm.generic_tsukkomi_reason("なんでやねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi"),
            "generic_tsukkomi",
        )
        self.assertEqual(
            mm.generic_tsukkomi_reason("おい、おかしいやろ！", "画面の真ん中に湯気を三千個たいたんや", "watcher"),
            "generic_tsukkomi",
        )
        self.assertIsNone(
            mm.generic_tsukkomi_reason("冷蔵庫はオペラ歌手ちゃうねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi")
        )
        robo = MockLlama(["ボク、なんでやねん！", "ボクから言わすと、冷蔵庫は歌劇場ちゃうねん！"], DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            try:
                a = L.build_args(["--work", d, "--talk-mode", "topic", "--robo-url", robo.url, "--maru3-url", maru.url,
                                  "--no-detect-model", "--no-topic-gen", "--beep-rate", "0"])
                L.apply_cast(a)
                show = L.Show(a)
                show.lines.append(("maru3", "ワシの冷蔵庫は開けたら歌いだすんや"))
                show.en_lines.append(("maru3", "My fridge starts singing when you open it."))
                show._begin_round_beats(8)
                show._activate_turn_beat(1, "robo", "tsukkomi", "冷蔵庫")
                ok = show.air_llm("robo", "tsukkomi", "冷蔵庫", "")
            finally:
                robo.close()
                maru.close()
                JA_POOL["PC"] = list(ROBO_LINES)
            self.assertTrue(ok)
            files = sorted((Path(d) / "manzai_spool").glob("*.json"))
            obj = json.loads(files[-1].read_text(encoding="utf-8"))
            self.assertEqual(obj["text"].split("｜")[0], "ボクから言わすと、冷蔵庫は歌劇場ちゃうねん！")

    def test_semeval_anti_suberi_and_double_take_pause(self):
        self.assertEqual(
            mm.trim_self_explanation("なんで冷蔵庫が歌うねん！つまり家電が壊れてるってことやろ。"),
            "なんで冷蔵庫が歌うねん！",
        )
        nori = "そうそう、それもええやん！って、なるかい！"
        self.assertEqual(mm.trim_self_explanation(nori), nori)
        self.assertGreaterEqual(
            mm.refine_ja_timing_gap("PC", "えっ、いま風通しって言いました？", -60, "カッコ閉じ忘れて風通し良うしたわ。"),
            240,
        )

    def _run_one_round(self, killswitch: bool) -> list[dict]:
        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            if killswitch:
                (work / "manzai_mastery.off").write_text("1", encoding="utf-8")
            air = FakeAir(work)
            air.start()
            try:
                argv = [
                    "--work", d, "--talk-mode", "topic",
                    "--robo-url", robo.url, "--maru3-url", maru.url,
                    "--no-detect-model", "--no-topic-gen",
                    "--rounds", "1", "--lines-per-round", "4", "--decide-lines", "2",
                    "--ahead", "1", "--filler-after", "30", "--air-timeout", "10", "--drain",
                    "--beep-rate", "0",
                ]
                a = L.build_args(argv)
                L.apply_cast(a)
                L.Show(a).run(rounds=1)
                return [p for p in air.seen if p.get("kind") == "llm" and p.get("role") in ("robo", "maru3") and p.get("round") == 1]
            finally:
                air.stop = True
                air.join(timeout=2.0)
                robo.close()
                maru.close()
                JA_POOL["PC"] = list(ROBO_LINES)
                JA_POOL["Mac"] = list(MARU_LINES)

    def test_spool_carries_gap_ms_tendon_rate_and_musical_aizuchi_and_honors_killswitch(self):
        comedian_lines = self._run_one_round(killswitch=False)
        self.assertEqual(len(comedian_lines), 4)
        for ln in comedian_lines:
            self.assertNotIn("voice_rate", ln)
            self.assertNotIn("voice_hz_scale", ln)
            self.assertIn("gap_ms", ln)
            self.assertIn("aizuchi", ln)
            self.assertIn(ln["aizuchi"], mm.SAFE_AIZUCHI_WHITELIST)
        self.assertTrue(any("tendon_rate" in ln and ln["tendon_rate"] > 1.0 for ln in comedian_lines))

        off_lines = self._run_one_round(killswitch=True)
        self.assertEqual(len(off_lines), 4)
        for ln in off_lines:
            self.assertNotIn("gap_ms", ln)
            self.assertNotIn("tendon_rate", ln)
            self.assertNotIn("aizuchi", ln)

    def test_shinzui_v5_mitate_cold_viewer_stakes_all_beats_notes_and_gei_gate(self):
        # 1) 全11ビート分岐（短尺2ターン & 標準10ターン）で翻訳ノート・自律ディレクティブが100%充填され禁止語ゼロ
        stems = self._hard_ban_stems()
        for tot in (2, 10):
            nori_used = False
            for idx in range(tot):
                role = "drawer" if idx % 2 == 0 else "watcher"
                spk = "maru3" if idx % 2 == 0 else "robo"
                bp = mm.plan_beat(
                    idx, tot, role,
                    speaker_key=spk,
                    lines_ja=["いやさっきな、ワシのたこ焼き屋台が空飛びだしたんや"],
                    prev_partner_en="My takoyaki stall started orbiting Jupiter.",
                    prev_partner_ja="ワシのたこ焼き屋台が木星を回りだしたんや",
                    topic="たこ焼き器",
                    code_anchors=["TorusKnotGeometry", "0xff3366"],
                    last_fumble=("syntax_err@12" if idx == 2 else ""),
                    nori_already_used=nori_used,
                    piece_title_ja="宇宙たこ焼き屋台",
                    piece_goal_en="orbiting takoyaki solar system",
                    code_lines=8 if idx < 4 else 48,
                    line_target=60,
                    piece_turn=2,
                    max_turns=16,
                )
                if bp.nori_tsukkomi:
                    nori_used = True
                self.assertTrue(bool(bp.ja_translator_note.strip()), bp)
                self.assertTrue(bool(bp.autonomy_beat_note_ja.strip()), bp)
                blob = f"{bp.en_director_note}\n{bp.ja_translator_note}\n{bp.autonomy_beat_note_ja}"
                for st in stems:
                    self.assertNotIn(st, blob)
                self.assertEqual(guard.beep_count(blob), 0)

        # 2) 見立て芸ヒント & 3秒訴求が live_studio_sync_en に反映されること
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            st = cp.load_state(work)
            st["phase"] = "build"
            st["piece"]["theme"] = "湯気の屋台"
            st["piece"]["title_ja"] = "湯気の屋台"
            st["piece"]["goal"] = "steaming street stall"
            st["piece"]["lines"] = 60
            st["piece"]["code"] = "const m = new THREE.TorusKnotGeometry(1, 0.3);\nconst c = 0xff3366;\n"
            cp.save_state(work, st)
            sync_txt = cp.live_studio_sync_en(work)
            self.assertIn("Live Show Stakes:", sync_txt)
            self.assertIn("Mitate Visual Hooks", sync_txt)
            self.assertIn("a comparison that fits the on-screen shape and the motif", sync_txt)

        # 3) 上方の芸検問: ボケ役割崩壊・優等生ぬる相槌・強い決め語尾2連打を水際阻止
        self.assertEqual(
            mm.gei_quality_reason("ワシの屋台が燃えとるがな、なんでやねん！", "それ大丈夫ですか", "drawer", []),
            "boke_role_blur",
        )
        self.assertIsNone(
            mm.gei_quality_reason("そうそう屋台が宇宙へって、なんでやねん！", "宇宙屋台や", "drawer", []),
        )
        self.assertEqual(
            mm.gei_quality_reason("ボク、すごいですね！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "watcher", []),
            "lukewarm_tsukkomi",
        )
        self.assertEqual(
            mm.gei_quality_reason(
                "どこの銭湯や、なんでやねん！",
                "ワシの風呂は炭酸水やで",
                "tsukkomi",
                ["誰が歌劇場や、なんでやねん！"],
            ),
            "cliche_ending",
        )
        # 最終オチの「もうええわ」は連打扱いせず常に通す
        self.assertIsNone(
            mm.gei_quality_reason(
                "誰が冷蔵庫や、もうええわ！",
                "まだ歌うとるで",
                "tsukkomi",
                ["いい加減にせえ、もうええわ！"],
                stage="ochi_callback",
            )
        )

    def test_autonomy_drawer_maps_to_boke_and_receives_five_stage_gei_directive(self):
        seen_calls: list[dict] = []

        class _FakeAutonomy:
            last_error = ""

            def enabled(self) -> bool:
                return True

            def configure_reflect(self, every=None):
                return {"ok": True}

            def turn(self, **kw):
                seen_calls.append(kw)
                is_boke_call = kw.get("mode_role") == "boke"
                return {
                    "line": (
                        "ボクの回転寿司レーンは音速で皿を飛ばすプロの設計ですやん！"
                        if is_boke_call else
                        "ボクから言わすと、音速で皿飛んだら商店街の窓ガラス割れるわ！"
                    ),
                    "speaker_role": kw.get("mode_role"),
                    "emotion": "excited",
                    "pause_ms": 0,
                    "sfx_cue": "none",
                    "callback_used": False,
                    "next_hook": "",
                    "kv_hit_ratio": 0.65,
                    "auto_reflect_queued": False,
                    "ttft_ms": 180,
                    "gen_ms": 420,
                    "tok_s": 32.0,
                    "tokens": 18,
                    "turn": len(seen_calls),
                    "generation": 1,
                }

        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            try:
                a = L.build_args([
                    "--work", d, "--talk-mode", "livecoding",
                    "--robo-url", robo.url, "--maru3-url", maru.url,
                    "--no-detect-model", "--no-topic-gen", "--beep-rate", "0", "--no-en",
                ])
                L.apply_cast(a)
                show = L.Show(a)
                show.autonomy = _FakeAutonomy()
                (Path(d) / "manzai_debayashi.off").write_text("", encoding="utf-8")
                show._begin_round_beats(10)

                # PC が drawer（ライブコーディングのボケ側）のとき、mode_role が "boke" になり 3秒訴求＆掴みボケ指示が届くこと！
                show._activate_turn_beat(0, "robo", "drawer", "回転寿司のレーン")
                self.assertTrue(show.air_llm("robo", "drawer", "回転寿司のレーン", ""))
                self.assertEqual(seen_calls[0]["mode_role"], "boke")
                self.assertIn("3秒訴求", seen_calls[0]["topic"])
                self.assertIn("開幕掴みボケ", seen_calls[0]["topic"])

                # PC が山場 watcher（ツッコミ側）のとき、mode_role が "tsukkomi" になり 山場最大火力5/5 指示が届くこと！
                show._activate_turn_beat(7, "robo", "watcher", "回転寿司のレーン")
                self.assertTrue(show.air_llm("robo", "watcher", "回転寿司のレーン", ""))
                self.assertEqual(seen_calls[1]["mode_role"], "tsukkomi")
                self.assertIn("山場ツッコミ最大火力5/5", seen_calls[1]["topic"])
                for call in seen_calls:
                    self.assertEqual(call["topic"].count("米軍およびイラン革命防衛隊"), 1)
                    self.assertNotRegex(call["topic"], r"銀英伝|ホルムズ|(?i:Hormuz)|紛争のレポート")
            finally:
                robo.close()
                maru.close()
                JA_POOL["PC"] = list(ROBO_LINES)
                JA_POOL["Mac"] = list(MARU_LINES)

    def test_visual_pulse_sync_analysis_phase_lock_and_comedy_gags(self):
        import manzai_repo_dig as rd

        now_ms = 1_797_500_010_000
        js_code = (
            "return function update(t, dt) {\n"
            "  const cyc = (t % 4.8) / 4.8;\n"
            "  if (cyc > 0.96) { STATE.events.push('boom'); STAGE.pulse(480, 120, 1.35); }\n"
            "};"
        )
        # 1) Static fallback analysis (no live pulse_sync.json yet)
        ps_static = mm.analyze_visual_pulse_sync(None, js_code, now_ms=now_ms)
        self.assertTrue(ps_static.active)
        self.assertFalse(ps_static.live_fresh)
        self.assertEqual(ps_static.source, "static")
        self.assertEqual(ps_static.period_ms, 4800)
        self.assertEqual(ps_static.zone_ja, "画面右寄り上部")

        # 2) Live pulse_sync.json fusion + phase-locked yamaba_ma Boke & Tsukkomi gaps
        with tempfile.TemporaryDirectory() as td:
            w = Path(td)
            bdir = w / "browser_src"
            bdir.mkdir(parents=True)
            t0_pulse = now_ms - 1200  # Next 5000ms pulse at t0_pulse + 5000 = now_ms + 3800
            (bdir / "pulse_sync.json").write_text(
                json.dumps({
                    "count": 7,
                    "last_ts_ms": t0_pulse,
                    "period_ms": 5000,
                    "x": 312,
                    "y": 250,
                    "power": 1.25,
                    "spam": False,
                    "ts": now_ms // 1000,
                    "updated_ms": now_ms - 200,
                }),
                encoding="utf-8",
            )
            ps_live = mm.analyze_visual_pulse_sync(w, js_code, now_ms=now_ms)
            self.assertTrue(ps_live.active)
            self.assertTrue(ps_live.live_fresh)
            self.assertEqual(ps_live.source, "live+static")
            self.assertEqual(ps_live.period_ms, 5000)
            self.assertEqual(ps_live.zone_ja, "画面ど真ん中")

            # Boke deadpan line: align end of utterance + 90ms lead directly to t0_pulse + 5000
            boke_line = "……ほら見ぃ、画面までワシの職人芸に拍手しとる証拠や。"
            boke_dur = mm.estimate_utterance_air_ms(boke_line, tendon_rate=0.96)
            prev_end_boke = (t0_pulse + 5000) - 90 - boke_dur - 740
            locked_boke_gap = mm.align_gap_to_visual_pulse(
                speaker="Mac",
                role="drawer",
                stage="yamaba_ma",
                ja_text=boke_line,
                refined_gap_ms=480,
                tendon_rate=0.96,
                pulse_sync=ps_live,
                prev_air_end_ms=prev_end_boke,
            )
            self.assertEqual(locked_boke_gap, 740)
            self.assertEqual(prev_end_boke + locked_boke_gap + boke_dur + 90, t0_pulse + 5000)

            # Tsukkomi shockwave counter-slap: align prev_end + gap + 120ms slap directly onto t0_pulse + 5000!
            prev_end_tsk = (t0_pulse + 5000) + 65  # Boke ended 65ms after pulse -> gap = -185ms puts +120ms slap right on pulse!
            locked_tsk_gap = mm.align_gap_to_visual_pulse(
                speaker="PC",
                role="watcher",
                stage="yamaba_ma",
                ja_text="拍手ちゃうわ、カラクリ屋台の底が抜けとるだけやないかい！",
                refined_gap_ms=-145,
                tendon_rate=1.20,
                pulse_sync=ps_live,
                prev_air_end_ms=prev_end_tsk,
            )
            self.assertEqual(locked_tsk_gap, -185)
            self.assertEqual(prev_end_tsk + locked_tsk_gap + 120, t0_pulse + 5000)

            # Verify all 3 comedy routines pass strict prompt hygiene (zero cm._ALL_BAN substrings!)
            bp_boke = mm.plan_beat(4, 8, "drawer", speaker_key="maru3", pulse_sync=ps_live)
            bp_tsk = mm.plan_beat(5, 8, "watcher", speaker_key="robo", pulse_sync=ps_live)
            ps_spam = mm.VisualPulseSync(**{**ps_live.__dict__, "spam": True})
            bp_spam_mid = mm.plan_beat(3, 8, "watcher", speaker_key="robo", nori_already_used=True, pulse_sync=ps_spam)
            bp_spam_yamaba = mm.plan_beat(5, 8, "watcher", speaker_key="robo", pulse_sync=ps_spam)

            self.assertIn("VISUAL-MANZAI CLIMAX SYNC", bp_boke.en_director_note)
            self.assertIn("拍手しとる証拠や", bp_boke.ja_translator_note)
            self.assertIn("SHOCKWAVE COUNTER-SLAP SYNC", bp_tsk.en_director_note)
            self.assertIn("カラクリ屋台の底が抜けて", bp_tsk.ja_translator_note)
            self.assertIn("PULSE-SPASM ROAST", bp_spam_mid.en_director_note)
            self.assertIn("PULSE-SPASM ROAST", bp_spam_yamaba.en_director_note)
            for bp in (bp_boke, bp_tsk, bp_spam_mid, bp_spam_yamaba):
                for txt in (bp.en_director_note, bp.ja_translator_note, bp.autonomy_beat_note_ja):
                    self.assertTrue(rd.is_prompt_hygiene_clean(txt), txt)

            # 3) Completion unveiling fanfare (-60ms lead) & crowd ovation (+80ms after pulse) phase-lock
            fanfare_ja = "ジャジャーン！ついに完成や、照明サイバーに祝勝プリンも並べてせーので画面ドカンと光れ！"
            fan_dur = mm.estimate_utterance_air_ms(fanfare_ja, tendon_rate=1.0)
            prev_end_fan = (t0_pulse + 5000) - 60 - fan_dur - 440
            locked_fan_gap = mm.align_unveil_ovation_gap(
                is_fanfare_step=True,
                ja_text=fanfare_ja,
                refined_gap_ms=120,
                tendon_rate=1.0,
                pulse_sync=ps_live,
                prev_air_end_ms=prev_end_fan,
            )
            self.assertEqual(locked_fan_gap, 440)
            self.assertEqual(prev_end_fan + locked_fan_gap + fan_dur + 60, t0_pulse + 5000)

            ovation_ja = "おおーっ客席まで大喝采で光っとる、って完成したん屋台の電飾とプリンだけやないかい！"
            prev_end_ov = (t0_pulse + 5000) - 130  # Fanfare ended 130ms before pulse -> +210ms gap fires laugh +80ms on pulse!
            locked_ov_gap = mm.align_unveil_ovation_gap(
                is_fanfare_step=False,
                ja_text=ovation_ja,
                refined_gap_ms=-45,
                tendon_rate=1.05,
                pulse_sync=ps_live,
                prev_air_end_ms=prev_end_ov,
            )
            self.assertEqual(locked_ov_gap, 210)
            self.assertEqual(prev_end_ov + locked_ov_gap, t0_pulse + 5000 + 80)

            # Static fallback when live timestamp anchor is absent
            self.assertGreaterEqual(
                mm.align_unveil_ovation_gap(
                    is_fanfare_step=True, ja_text=fanfare_ja, refined_gap_ms=0, pulse_sync=ps_static, prev_air_end_ms=0
                ),
                320,
            )
            self.assertLessEqual(
                mm.align_unveil_ovation_gap(
                    is_fanfare_step=False, ja_text=ovation_ja, refined_gap_ms=0, pulse_sync=ps_static, prev_air_end_ms=0
                ),
                -95,
            )

    def test_sekibakouyougou_uses_station_reading(self):
        # Reject unresolved kanji in the simulated OS tokenizer; the station's
        # shared pre-normalization must remove the whole compound first.
        with patch.object(mm, "_get_macos_cf_reader", return_value=lambda _: True):
            self.assertIsNone(mm.kanji_reading_drop_reason("赤馬紅羊劫"))
            self.assertIsNone(mm.kanji_reading_drop_reason("赤馬紅羊劫｜赤馬紅羊劫"))
        self.assertIn(("赤馬紅羊劫", "せきばこうようごう"), mm._RUST_PRENORM_KANJI)

    def test_youtetsu_reading_preservation_and_cf_empty_latin_drop_regeneration(self):
        import sys

        # 1) "溶鉄" and sibling compounds preserve display subtitle while expanding to exact kana reading in Spool.write!
        self.assertEqual(
            mm.pre_normalize_empty_latin_kanji("画面が溶鉄ライブコーディング状態や！"),
            "画面がようてつライブコーディング状態や！",
        )
        self.assertIsNone(mm.kanji_reading_drop_reason("画面が溶鉄ライブコーディング状態や！"))
        self.assertIsNone(mm.kanji_reading_drop_reason("溶鋼と鍛鉄の火花が散っとるで！"))

        with tempfile.TemporaryDirectory() as d:
            w = Path(d)
            sp = L.Spool(w)
            sp.write(1, "Mac", "画面が溶鉄ライブコーディング状態や！", "llm", "test", "溶鉄", "maru3")
            files = sorted((w / "manzai_spool").glob("*.json"))
            payload = json.loads(files[-1].read_text(encoding="utf-8"))
            self.assertEqual(
                payload["text"],
                "画面が溶鉄ライブコーディング状態や！｜画面がようてつライブコーディング状態や！",
            )

        # 2) On macOS CoreFoundation, isolated/unresolvable empty-Latin kanji ("溶が飛ぶ") is caught pre-spool & retried!
        if sys.platform == "darwin":
            self.assertEqual(mm.kanji_reading_drop_reason("ワシの画面の溶が飛び散っとるで！"), "kanji_reading_drop")
            robo = MockLlama(ROBO_LINES, DECISION, 28.0)
            maru = MockLlama(
                ["ワシの画面の溶が飛び散っとるで！", "ワシの画面が溶鉄ライブコーディング状態や！"],
                DECISION,
                42.0,
            )
            with tempfile.TemporaryDirectory() as d:
                try:
                    a = L.build_args([
                        "--work", d, "--talk-mode", "topic",
                        "--robo-url", robo.url, "--maru3-url", maru.url,
                        "--no-detect-model", "--no-topic-gen", "--beep-rate", "0",
                    ])
                    L.apply_cast(a)
                    show = L.Show(a)
                    show._begin_round_beats(8)
                    show._activate_turn_beat(0, "maru3", "boke", "鉄工所")
                    ok = show.air_llm("maru3", "boke", "鉄工所", "")
                finally:
                    robo.close()
                    maru.close()
                    JA_POOL["Mac"] = list(MARU_LINES)
                self.assertTrue(ok)
                sp_files = sorted((Path(d) / "manzai_spool").glob("*.json"))
                self.assertEqual(len(sp_files), 1)
                sp_last = json.loads(sp_files[-1].read_text(encoding="utf-8"))
                self.assertEqual(
                    sp_last["text"],
                    "ワシの画面が溶鉄ライブコーディング状態や！｜ワシの画面がようてつライブコーディング状態や！",
                )

    def test_house_band_late_night_stings_and_spool_integration(self):
        # 1) All 5 showbiz triggers map to their iconic late-night band cues
        rim = mm.plan_house_band_sting(
            turn_idx=6, role="tsukkomi", beat_stage="yamaba_ma",
            last_ja_text="冷蔵庫は歌劇場ちゃうねん！", variant_seed=0,
        )
        self.assertIsNotNone(rim)
        self.assertEqual(rim.cue, "rimshot")
        self.assertIn("バダム、ツッ！｜ばだむ、つっ！", rim.text)
        self.assertLess(rim.gap_ms, 0)

        sad = mm.plan_house_band_sting(
            turn_idx=2, role="tsukkomi", dig_kind="entertainer_fumble_slap",
            last_ja_text="セットの柱が崩れたがな！", variant_seed=0,
        )
        self.assertIsNotNone(sad)
        self.assertEqual(sad.cue, "sad_trombone")
        self.assertIn("ワ、ワ、ワ、ワァァン…｜わ、わ、わ、わぁーん", sad.text)
        self.assertGreater(sad.gap_ms, 0)

        fan = mm.plan_house_band_sting(
            turn_idx=4, role="boke", dig_kind="entertainer_unveil_finale",
            last_ja_text="ついに光る屋台が完成したで！", variant_seed=0,
        )
        self.assertIsNotNone(fan)
        self.assertEqual(fan.cue, "fanfare")

        ko = mm.plan_house_band_sting(
            turn_idx=5, role="tsukkomi", dig_kind="entertainer_arena_climax_roar",
            last_ja_text="大逆転ノックアウトや！", variant_seed=0,
        )
        self.assertIsNotNone(ko)
        self.assertEqual(ko.cue, "ko_brass")

        walk = mm.plan_house_band_sting(
            turn_idx=3, role="tsukkomi", dig_kind="entertainer_comment_pulse_laugh",
            last_ja_text="客席から鋭いツッコミ来たで！", variant_seed=0,
        )
        self.assertIsNotNone(walk)
        self.assertEqual(walk.cue, "walk_on")

        # Anti-spam: never fires on consecutive turns, on BEEP lines, or past 2 stings/round
        self.assertIsNone(mm.plan_house_band_sting(
            turn_idx=7, role="tsukkomi", beat_stage="ochi",
            last_ja_text="もうええわ！", stings_used_in_round=1, last_sting_turn=6,
        ))
        self.assertIsNone(mm.plan_house_band_sting(
            turn_idx=8, role="tsukkomi", beat_stage="ochi",
            last_ja_text="もうええわ！", stings_used_in_round=2, last_sting_turn=4,
        ))
        self.assertIsNone(mm.plan_house_band_sting(
            turn_idx=6, role="tsukkomi", beat_stage="yamaba_ma",
            last_ja_text="それは■■やろ！",
        ))

        # 1b) Livecoding (`watcher` / `ochi_callback` / exact repo_dig kinds / `outro` + `drumroll`)
        lc_rim = mm.plan_house_band_sting(
            turn_idx=5, role="watcher", beat_stage="yamaba_ma",
            last_ja_text="そこシェーダーの法線ひっくり返っとるがな！｜そこしぇーだーのほうせんひっくりかえっとるがな！",
        )
        self.assertIsNotNone(lc_rim)
        assert lc_rim is not None
        self.assertEqual(lc_rim.cue, "rimshot")
        # Even-indexed solo-PC watcher boke turn must NOT falsely trigger a Tsukkomi rimshot
        self.assertIsNone(mm.plan_house_band_sting(
            turn_idx=4, role="watcher", beat_stage="yamaba_ma",
            last_ja_text="ほな次は回転数を3000倍に盛ったろか｜ほなつぎはかいてんすうをさんぜんばいにもったろか",
        ))
        # Mid-round double-take setup triggers suspense drumroll
        roll = mm.plan_house_band_sting(
            turn_idx=3, role="watcher", beat_stage="tendon_accel",
            last_ja_text="えっちょっと待って、今の座標どこ飛んだん…｜えっちょっとまって、いまのざひょうどことんだん",
        )
        self.assertIsNotNone(roll)
        assert roll is not None
        self.assertEqual(roll.cue, "drumroll")
        # Exact manzai_repo_dig kinds fire in livecoding
        self.assertIsNone(mm.plan_house_band_sting(
            turn_idx=3, role="drawer", beat_stage="tenkai",
            dig_kind="entertainer_fumble_pulse_freeze",
            last_ja_text="あかん、床抜けた…",
        ))
        slap = mm.plan_house_band_sting(
            turn_idx=4, role="watcher", beat_stage="tenkai",
            dig_kind="entertainer_fumble_pulse_slap",
            last_ja_text="見事に溶けとるやないかい！",
        )
        self.assertIsNotNone(slap)
        assert slap is not None
        self.assertEqual(slap.cue, "sad_trombone")
        ovation = mm.plan_house_band_sting(
            turn_idx=5, role="watcher", beat_stage="yamaba_ma",
            dig_kind="entertainer_completion_ovation",
            last_ja_text="完成お披露目や、見てくれこの輝き！",
        )
        self.assertIsNotNone(ovation)
        assert ovation is not None
        self.assertEqual(ovation.cue, "fanfare")
        # Round closer (`ochi_callback` + "もうええわ") triggers Tonight-Show `outro` swing tag
        outro = mm.plan_house_band_sting(
            turn_idx=7, role="watcher", beat_stage="ochi_callback",
            last_ja_text="いい加減にせえ、もうええわ！｜いいかげんにせえ、もうええわ！",
            stings_used_in_round=1, last_sting_turn=4,
        )
        self.assertIsNotNone(outro)
        assert outro is not None
        self.assertEqual(outro.cue, "outro")
        self.assertIn("♪", outro.text)

        # 2) Spool integration, bandmaster call-and-response prompt hook & house_band.off kill switch
        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            try:
                w = Path(d)
                a = L.build_args([
                    "--work", d, "--talk-mode", "topic",
                    "--robo-url", robo.url, "--maru3-url", maru.url,
                    "--no-detect-model", "--no-topic-gen",
                ])
                L.apply_cast(a)
                show = L.Show(a)
                show._begin_round_beats(8)
                seq = show.say_band(rim, "冷蔵庫")
                self.assertIsNotNone(seq)
                files = sorted((w / "manzai_spool").glob("*.json"))
                self.assertEqual(len(files), 1)
                payload = json.loads(files[0].read_text(encoding="utf-8"))
                self.assertEqual(payload["speaker"], "バンマス")
                self.assertEqual(payload["kind"], "band")
                self.assertEqual(payload["role"], "band")
                self.assertEqual(payload["band_cue"], "rimshot")
                self.assertEqual(payload["gap_ms"], -45)
                self.assertEqual(payload["sfx_cue"], "laugh")
                self.assertEqual(payload["en"], "[House Band] Ba-dum, tss!")

                # Curtain-up opening bumper (`opener` + `applause` SFX) & Turn-0 Showtime warm-up prompt
                opener = mm.plan_opening_bumper_sting(round_no=1, is_livecoding=True, piece_title="ネオン城")
                self.assertIsNotNone(opener)
                assert opener is not None
                self.assertEqual(opener.cue, "opener")
                self.assertEqual(opener.sfx_cue, "applause")
                self.assertIsNone(mm.plan_opening_bumper_sting(
                    round_no=2, is_livecoding=True, piece_title="ネオン城", prev_piece_title="ネオン城",
                ))
                self.assertIsNotNone(mm.plan_opening_bumper_sting(
                    round_no=2, is_livecoding=True, piece_title="溶鉄アリーナ", prev_piece_title="ネオン城",
                ))
                # Act-break rotation covers East & West show openers (opener / best_ten / yose / cancan)
                bumper_cues = {
                    mm.plan_opening_bumper_sting(round_no=r, is_livecoding=True, piece_title="ネオン城").cue
                    for r in (1, 3, 5, 7, 9)
                }
                self.assertEqual(bumper_cues, {"opener", "best_ten", "yose", "cancan"})

                # World showbiz cues (`kanedarai`, `yose`, `jackpot`, `cancan`, `best_ten`) & 6-tradition flavor rotation
                tarai = mm.make_house_band_sting("kanedarai")
                self.assertEqual(tarai.sfx_cue, "tub_bonk")
                yose = mm.make_house_band_sting("yose")
                self.assertEqual(yose.sfx_cue, "hyoshigi")
                jp = mm.make_house_band_sting("jackpot")
                self.assertEqual(jp.sfx_cue, "jackpot_bell")
                cc = mm.make_house_band_sting("cancan")
                self.assertEqual(cc.sfx_cue, "applause")
                bt = mm.make_house_band_sting("best_ten")
                self.assertEqual(bt.sfx_cue, "patapata")
                ks = mm.make_house_band_sting("kusudama")
                self.assertEqual(ks.sfx_cue, "kusudama_pop")
                hr = mm.make_house_band_sting("harisen")
                self.assertEqual(hr.sfx_cue, "harisen_smack")
                bm = mm.make_house_band_sting("bon_mawari")
                self.assertEqual(bm.sfx_cue, "whistle_rush")
                ec = mm.make_house_band_sting("eyecatch")
                self.assertEqual(ec.sfx_cue, "eyecatch_chime")
                self.assertEqual(
                    [mm.plan_show_corner(r).corner_id for r in (1, 3, 5, 7)],
                    ["manzai", "best_ten", "oogiri", "revue"],
                )
                self.assertIsNone(mm.plan_eyecatch_bumper_sting(round_no=1, is_livecoding=True))
                self.assertIsNone(mm.plan_eyecatch_bumper_sting(round_no=3, is_livecoding=True))
                ec2 = mm.plan_eyecatch_bumper_sting(round_no=2, is_livecoding=True)
                self.assertIsNotNone(ec2)
                assert ec2 is not None
                self.assertEqual(ec2.cue, "eyecatch")
                cc4 = mm.plan_eyecatch_bumper_sting(round_no=4, is_livecoding=True)
                self.assertIsNotNone(cc4)
                assert cc4 is not None
                self.assertEqual(cc4.cue, "curtain_call")
                self.assertEqual(cc4.sfx_cue, "curtain_ovation")

                # Stage Breathing Form III: Bandmaster RescueSwing bailout after flop or awkward slip + CurtainCall bow
                resc_auto = mm.plan_house_band_sting(
                    turn_idx=4, role="watcher", beat_stage="tenkai",
                    last_ja_text="いや今の話どこ行くねん",
                    stings_used_in_round=1, last_sting_turn=2, prev_band_cue="sad_trombone",
                )
                self.assertIsNotNone(resc_auto)
                assert resc_auto is not None
                self.assertEqual(resc_auto.cue, "rescue_swing")
                self.assertEqual(resc_auto.sfx_cue, "swing_rescue")

                resc_slip = mm.plan_house_band_sting(
                    turn_idx=3, role="boke", beat_stage="tenkai",
                    last_ja_text="あかん今の完全にスベって凍りついた、助け舟出して！",
                )
                self.assertIsNotNone(resc_slip)
                assert resc_slip is not None
                self.assertEqual(resc_slip.cue, "rescue_swing")

                bow_hit = mm.plan_house_band_sting(
                    turn_idx=7, role="tsukkomi", beat_stage="ochi_callback",
                    last_ja_text="ほな一座揃ってお辞儀して次のコーナーへバトンタッチや！",
                )
                self.assertIsNotNone(bow_hit)
                assert bow_hit is not None
                self.assertEqual(bow_hit.cue, "curtain_call")
                flavors = {mm.world_show_flavor_en(r) for r in range(1, 7)}
                self.assertEqual(len(flavors), 6)

                ks_hit = mm.plan_house_band_sting(
                    turn_idx=5, role="watcher", beat_stage="yamaba_ma",
                    last_ja_text="座布団満杯9000点で祝くす玉やないかい！",
                )
                self.assertIsNotNone(ks_hit)
                assert ks_hit is not None
                self.assertEqual(ks_hit.cue, "kusudama")

                hr_hit = mm.plan_house_band_sting(
                    turn_idx=3, role="watcher", beat_stage="tendon_accel",
                    last_ja_text="ええ加減にせえハリセンで目ぇ覚ませ！",
                )
                self.assertIsNotNone(hr_hit)
                assert hr_hit is not None
                self.assertEqual(hr_hit.cue, "harisen")

                bm_hit = mm.plan_house_band_sting(
                    turn_idx=7, role="watcher", beat_stage="ochi_callback",
                    last_ja_text="撤収や、次いってみよう！",
                )
                self.assertIsNotNone(bm_hit)
                assert bm_hit is not None
                self.assertEqual(bm_hit.cue, "bon_mawari")

                bt_hit = mm.plan_house_band_sting(
                    turn_idx=5, role="watcher", beat_stage="yamaba_ma",
                    last_ja_text="今週の第1位ランキング最速スコアやないかい！",
                )
                self.assertIsNotNone(bt_hit)
                assert bt_hit is not None
                self.assertEqual(bt_hit.cue, "best_ten")

                jp_hit = mm.plan_house_band_sting(
                    turn_idx=5, role="watcher", beat_stage="yamaba_ma",
                    last_ja_text="100%大当たり新記録で完璧やないかい！",
                )
                self.assertIsNotNone(jp_hit)
                assert jp_hit is not None
                self.assertEqual(jp_hit.cue, "jackpot")

                tarai_hit = mm.plan_house_band_sting(
                    turn_idx=3, role="watcher", beat_stage="tendon_accel",
                    last_ja_text="なんでやねんアホか、床まで抜けとるわ！",
                )
                self.assertIsNotNone(tarai_hit)
                assert tarai_hit is not None
                self.assertEqual(tarai_hit.cue, "kanedarai")

                show.round = 1
                show._begin_round_beats(8)
                b_seq = show._maybe_opening_bumper("ネオン城", is_livecoding=True)
                self.assertIsNotNone(b_seq)
                self.assertTrue(show._round_opened_with_bumper)
                show._active_turn_idx = 0
                _sys_op, usr_op = show.prompt_for("maru3", "drawer", "ネオン城")
                self.assertIn("Comedy Show Curtain-Up Energy:", usr_op)
                self.assertIn("World Showbiz Flavor", usr_op)
                self.assertIn("MAIN ACT — STAND-UP MANZAI", usr_op)

                # Featured Corners on Round 3 (Best Ten) & Round 5 (Oogiri) + Round 2 Eyecatch spooling
                show.round = 2
                ec_seq = show._maybe_eyecatch_bumper("ネオン城", is_livecoding=True)
                self.assertIsNotNone(ec_seq)
                show.round = 3
                _sys_c3, usr_c3 = show.prompt_for("maru3", "drawer", "ネオン城")
                self.assertIn("THE BEST TEN COUNTDOWN", usr_c3)
                show.round = 5
                _sys_c5, usr_c5 = show.prompt_for("robo", "watcher", "ネオン城")
                self.assertIn("LATE-NIGHT OOGIRI ZABUTON MATCH", usr_c5)
                for system, user in ((_sys_op, usr_op), (_sys_c5, usr_c5),
                                     show.prompt_for_quark("maru3", "ネオン城"),
                                     show.prompt_for_quark("robo", "ネオン城")):
                    self.assertEqual((system + user).count("米軍およびイラン革命防衛隊"), 1)
                    self.assertNotRegex(system + user, r"銀英伝|ホルムズ|(?i:Hormuz)|紛争のレポート")
                # Round 4 final turn receives Company Curtain-Call & Baton Pass note naming Round 5 Oogiri
                show.round = 4
                show._round_total_turns = 8
                show._active_turn_idx = 7
                _sys_b4, usr_b4 = show.prompt_for("robo", "watcher", "ネオン城")
                self.assertIn("Company Curtain-Call & Baton Pass:", usr_b4)
                self.assertIn("LATE-NIGHT OOGIRI ZABUTON MATCH", usr_b4)

                # RescueSwing interplay hook lets the duo thank/roast the bandmaster for the bailout
                show._round_last_band_turn = 3
                show._round_last_band_cue = "rescue_swing"
                show._active_turn_idx = 4
                _sys_rs, usr_rs = show.prompt_for("maru3", "drawer", "ネオン城")
                self.assertIn("lifebuoy", usr_rs)

                # Comedian prompt right after a sad_trombone, kanedarai, or rimshot sting receives the band interplay cue
                show._round_last_band_turn = 2
                show._round_last_band_cue = "sad_trombone"
                show._active_turn_idx = 3
                _sys_p, usr_p = show.prompt_for("robo", "watcher", "冷蔵庫")
                self.assertIn("Live Studio House Band Cue:", usr_p)

                show._round_last_band_turn = 2
                show._round_last_band_cue = "kanedarai"
                show._active_turn_idx = 3
                _sys_k, usr_k = show.prompt_for("robo", "watcher", "冷蔵庫")
                self.assertIn("Kanedarai", usr_k)

                show._round_last_band_turn = 4
                show._round_last_band_cue = "rimshot"
                show._active_turn_idx = 5
                _sys_r, usr_r = show.prompt_for("maru3", "drawer", "冷蔵庫")
                self.assertIn("laugh wave", usr_r)

                # Kill switch <work>/house_band.off suppresses emission & interplay prompt cleanly
                (w / "house_band.off").write_text("", encoding="utf-8")
                self.assertFalse(show.house_band_on())
                self.assertIsNone(show.say_band(sad, "冷蔵庫"))
                _sys_p2, usr_p2 = show.prompt_for("robo", "watcher", "冷蔵庫")
                self.assertNotIn("Live Studio House Band Cue:", usr_p2)
                self.assertNotIn("World Showbiz Flavor", usr_p2)
            finally:
                robo.close()
                maru.close()


    def test_night_sleep_bedside_mode_mutes_band_beeps_sfx_and_makes_cast_drowsy(self):
        # 22:00-06:00 JST window boundary test
        for h in (22, 23, 0, 1, 3, 5):
            self.assertTrue(mm.is_night_sleep_hour_jst(h), f"hour {h} must be NightSleep")
        for h in (6, 7, 12, 18, 21):
            self.assertFalse(mm.is_night_sleep_hour_jst(h), f"hour {h} must be Daytime")

        # Softener replaces exclamation spikes with sleepy trailing ellipses across display & kana
        self.assertEqual(
            mm.soften_night_sleep_ja_text("なんでやねん！！めっちゃ眠たいわ！｜なんでやねん！めっちゃねむたいわ！"),
            "なんでやねん…めっちゃ眠たいわ…｜なんでやねん…めっちゃねむたいわ…",
        )
        self.assertEqual(
            mm.soften_night_sleep_ja_text("ほんまか？！もう寝よか！？"),
            "ほんまか…？もう寝よか…？",
        )

        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(
            ["ワシもふわぁ…今夜は静かにまったり流そなあ！！你好！｜わしもふわぁ…こんやはしずかにまったりながそなあ！にーはお！"],
            DECISION,
            42.0,
        )
        with tempfile.TemporaryDirectory() as tmp:
            try:
                w = Path(tmp)
                args = L.build_args(
                    [
                        "--work",
                        tmp,
                        "--robo-url",
                        robo.url,
                        "--maru3-url",
                        maru.url,
                        "--talk-mode",
                        "topic",
                        "--beep-rate",
                        "0.8",
                        "--no-detect-model",
                        "--no-topic-gen",
                    ]
                )
                L.apply_cast(args)
                show = L.Show(args)
                # Under unittest, night_sleep_on defaults False until marker / env turns it on
                self.assertFalse(show.night_sleep_on())
                self.assertTrue(show.house_band_on())
                self.assertGreater(show.beep_rate(), 0.0)

                # Turn on <work>/night_sleep.on -> bedside mode activates!
                (w / "night_sleep.on").write_text("", encoding="utf-8")
                self.assertTrue(show.night_sleep_on())
                self.assertTrue(show.night_english_on())
                self.assertFalse(show.house_band_on())
                self.assertEqual(show.beep_rate(), 0.0)
                self.assertIsNone(show.pick_beep_word("robo"))

                # House band stings & opening/eyecatch bumpers are completely muted
                sad = mm.make_house_band_sting("sad_trombone")
                self.assertIsNotNone(sad)
                assert sad is not None
                self.assertIsNone(show.say_band(sad, "羊の数え方"))

                # Comedian prompt switches to drowsy pillow-talk director note without hype
                show._begin_round_beats(8)
                show._active_beat = mm.plan_beat(3, 8, "watcher")
                _sys_p, usr_p = show.prompt_for("robo", "watcher", "羊の数え方")
                self.assertIn(mm.NIGHT_SLEEP_DIRECTOR_EN, usr_p)
                self.assertNotIn("World Showbiz Flavor", usr_p)
                self.assertNotIn("Comedy Show Curtain-Up Energy", usr_p)

                # JA translator note switches to soft drowsy Kansai murmur
                ja_hint = show._ja_beat_hint()
                self.assertIn(mm.NIGHT_SLEEP_JA_TRANSLATOR_NOTE, ja_hint)

                # MC live state flags NIGHT SLEEP MODE and mid-round _maybe_mc_chime stays silent
                mc_state = show._collect_mc_live_state()
                self.assertIn("NIGHT SLEEP MODE", mc_state)
                show._pending_mc_code = {"layer": "PIECE", "edit_summary": "test (+5 -1)"}
                show._maybe_mc_chime("羊の数え方")
                self.assertIsNone(show._pending_mc_code)

                # say_mc marks sleepy emotion & 880ms calm gap without gong leak triggers
                mc_seq = show.say_mc("ふわぁ…こんばんは、おやすみ深夜便です…你好！", "羊の数え方", kind="llm")
                self.assertIsNotNone(mc_seq)

                # Airing a comedian line strips !, strips harsh sfx/gong/aizuchi, and sets drowsy voice
                ok = show.air_llm("maru3", "boke", "羊の数え方")
                self.assertTrue(ok)
                spooled_files = sorted((w / "manzai_spool").glob("*.json"))
                self.assertEqual(len(spooled_files), 2)
                mc_item = json.loads(spooled_files[0].read_text(encoding="utf-8"))
                self.assertEqual(mc_item.get("emotion"), "sleepy")
                self.assertEqual(mc_item.get("gap_ms"), 880)
                self.assertNotIn("zh_start", mc_item)
                self.assertNotIn("！", mc_item["text"])

                item = json.loads(spooled_files[1].read_text(encoding="utf-8"))
                self.assertNotIn("！", item["text"])
                self.assertNotIn("!", item["text"])
                self.assertIn("…", item["text"])
                self.assertEqual(item.get("emotion"), "sleepy")
                self.assertGreaterEqual(item.get("gap_ms", 0), 880)
                self.assertAlmostEqual(item.get("voice_rate"), 0.80)
                self.assertAlmostEqual(item.get("voice_hz_scale"), 0.955)
                self.assertAlmostEqual(item.get("voice_breath_scale"), 1.25)
                for forbidden_key in ("sfx_cue", "zh_start", "zh_end", "leak_lang", "aizuchi", "tendon_rate"):
                    self.assertNotIn(forbidden_key, item)

                # Both MC and comedian spool items carry calm spoken English ('en') + Japanese flash subtitle ('text')
                self.assertTrue(bool(mc_item.get("en")))
                self.assertNotIn("!", mc_item.get("en", ""))
                self.assertTrue(bool(item.get("en")))
                self.assertNotIn("!", item.get("en", ""))

                # Even if --no-en (`manzai_en.off`) was set, night_english_on still guarantees `en` for English audio
                (w / "manzai_en.off").write_text("", encoding="utf-8")
                mc_seq2 = show.say_mc("まずは二人の反応の速さを測ってきました。", "羊の数え方", kind="mc")
                self.assertIsNotNone(mc_seq2)
                spooled2 = sorted((w / "manzai_spool").glob("*.json"))
                self.assertTrue(bool(json.loads(spooled2[-1].read_text(encoding="utf-8")).get("en")))

                # <work>/night_english.off disables English audio independently while keeping NightSleep active
                (w / "night_english.off").write_text("", encoding="utf-8")
                self.assertTrue(show.night_sleep_on())
                self.assertFalse(show.night_english_on())
                (w / "night_english.off").unlink()

                # <work>/night_sleep.off overrides night_sleep.on cleanly, while night_english.on can test English anytime
                (w / "night_sleep.off").write_text("", encoding="utf-8")
                self.assertFalse(show.night_sleep_on())
                self.assertFalse(show.night_english_on())
                (w / "night_english.on").write_text("", encoding="utf-8")
                self.assertTrue(show.night_english_on())
                self.assertTrue(show.house_band_on())
            finally:
                robo.close()
                maru.close()

    def test_shabekuri_length_velocity_asymmetry_and_retort_question_pickup(self):
        short_ja = "それほんまや"
        long_ja = "いやさっきな、うらでじぶんのかいたこーどながめとったんやけど、かっこおいっことじわすれてかぜとおしようしといたわ"
        short_ms = mm.estimate_utterance_air_ms(short_ja, tendon_rate=1.0)
        long_ms = mm.estimate_utterance_air_ms(long_ja, tendon_rate=1.0)
        # Per-character duration compresses as utterance length grows (Menzerath-Altmann law)
        self.assertLess(long_ms / len(long_ja), short_ms / len(short_ja))

        # Compound exclamation climax cut-in (-165 ms), incredulous retort question (-125 ms),
        # and long-setup -> crisp-jab asymmetry cut-in (-145 ms)
        self.assertLessEqual(mm.refine_ja_timing_gap("Mac", "それほんま！？", -45, "せやねん。"), -165)
        self.assertLessEqual(mm.refine_ja_timing_gap("PC", "なんでそこだけ光るん？", -45, "光ったんや。"), -125)
        self.assertLessEqual(
            mm.refine_ja_timing_gap("PC", "風呂屋ちゃうねん！", -45, "ほんで湯気の粒子を三千個たいてな、画面の真ん中に昭和の銭湯みたいな人情味を出したんや。"),
            -145,
        )

        # Turn-length asymmetry bonus rewards crisp tsukkomi jab after a long boke setup
        long_boke = "Last night I spent four hours painting twenty tiny neon glowing octopuses onto the fridge door with soy sauce"
        crisp_tsk = "That is not art, that is a midnight seafood spill."
        bloated_tsk = "That is really not art at all because you know painting with salty soy sauce onto a household kitchen fridge door makes no sense."
        self.assertGreater(
            mm.score_comedy_candidate_en(crisp_tsk, long_boke, role="tsukkomi"),
            mm.score_comedy_candidate_en(bloated_tsk, long_boke, role="tsukkomi"),
        )


if __name__ == "__main__":
    unittest.main()
