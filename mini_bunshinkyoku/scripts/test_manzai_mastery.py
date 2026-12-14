#!/usr/bin/env python3
"""manzai_mastery (5段階構成ディレクター & SemEval-2026 アンチ・スベリ検閲器) の単体・結合テスト。"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import tempfile
import unittest

import manzai_coop as cp
import manzai_guard as guard
import manzai_loop as L
import manzai_mastery as mm
from test_manzai import DECISION, FakeAir, MARU_LINES, MockLlama, ROBO_LINES

HERE = Path(__file__).resolve().parent


class ManzaiMasteryUnitTest(unittest.TestCase):
    def _hard_ban_stems(self) -> list[str]:
        src = (HERE.parent / "src" / "fuse.rs").read_text(encoding="utf-8")
        block = src.split("HARD_BAN")[1].split("];")[0]
        return [w for w in re.findall(r'"([^"]+)"', block) if len(w) >= 2]

    def test_five_stage_arc_and_firepower_ladder(self):
        nori_used = False
        beats = []
        lines = ["ワシの回転寿司は新幹線より速いんや", "ちょっと待て、皿ごと飛んでいくやろ"]
        for idx in range(10):
            role = "boke" if idx % 2 == 0 else "tsukkomi"
            bp = mm.plan_beat(
                idx, 10, role,
                lines_ja=lines,
                topic="回転寿司のレーン",
                code_anchors=["InstancedMesh", "0xff3366"],
                nori_already_used=nori_used,
            )
            if bp.nori_tsukkomi:
                nori_used = True
            beats.append(bp)

        stages = [b.stage for b in beats]
        self.assertEqual(stages[:2], ["tsukami", "tsukami"])
        self.assertIn("rikutsu_boso", stages)
        self.assertIn("tendon_accel", stages)
        self.assertIn("yamaba_ma", stages)
        self.assertEqual(stages[-1], "ochi_callback")

        # 序盤ツッコミは火力 Tier 2 に抑え、山場ツッコミで最大火力 Tier 5 + -145ms 食い気味を解放する
        self.assertEqual(beats[1].firepower_tier, 2)
        yamaba_boke = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 0)
        yamaba_tsk = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 1)
        self.assertGreaterEqual(yamaba_boke.gap_ms, 420)
        self.assertLessEqual(yamaba_tsk.gap_ms, -140)
        self.assertEqual(yamaba_tsk.firepower_tier, 5)
        self.assertGreaterEqual(yamaba_tsk.tendon_rate, 1.18)

        # 1ラウンドに1回だけ1文内ノリツッコミ急反転が入る
        nori_beats = [b for b in beats if b.nori_tsukkomi]
        self.assertEqual(len(nori_beats), 1)
        self.assertIn("って、", nori_beats[0].ja_translator_note)

        # オチで序盤の具体名詞フック（「回転寿司」）を伏線回収する
        self.assertIn("回転寿司", beats[-1].en_director_note)

    def test_director_prompts_contain_zero_hard_ban_or_beep_words_or_real_names(self):
        stems = self._hard_ban_stems()
        self.assertGreater(len(stems), 40)
        for tot in (2, 4, 8, 12):
            for idx in range(tot):
                for role in ("boke", "tsukkomi", "drawer", "watcher"):
                    bp = mm.plan_beat(idx, tot, role, lines_ja=["炊飯器が歌う"], topic="炊飯器", code_anchors=["ShaderMaterial"])
                    for txt in (bp.en_director_note, bp.ja_translator_note):
                        for st in stems:
                            self.assertNotIn(st, txt)
                        for name in ("横山", "島田", "やすし", "きよし", "洋助", "紳助"):
                            self.assertNotIn(name, txt)
                        self.assertEqual(guard.beep_count(txt), 0, txt)

    def test_semeval_anti_suberi_trims_post_punchline_self_explanation_only(self):
        # オチ後の「つまり〜」「要するに〜」「（笑）」「なんちゃって」を外科切除
        self.assertEqual(
            mm.trim_self_explanation("なんで冷蔵庫が歌うねん！つまり家電が壊れてるってことやろ。"),
            "なんで冷蔵庫が歌うねん！",
        )
        self.assertEqual(
            mm.trim_self_explanation("お前が一番おかしいわ！要するに計算ミスやろ。"),
            "お前が一番おかしいわ！",
        )
        self.assertEqual(
            mm.trim_self_explanation("そんなシェーダーあるかい！（笑）"),
            "そんなシェーダーあるかい！",
        )
        self.assertEqual(
            mm.trim_en_self_explanation("Your shader looks like a haunted bathhouse! That's funny because fog is too thick."),
            "Your shader looks like a haunted bathhouse!",
        )
        # ノリツッコミや通常の二段ツッコミは絶対に削らない
        nori = "そうそう、それもええやん！って、なるかい！"
        self.assertEqual(mm.trim_self_explanation(nori), nori)
        two_part = "ちょっと待て！なんで銭湯にシェーダーあんねん！"
        self.assertEqual(mm.trim_self_explanation(two_part), two_part)

    def test_three_consecutive_cliche_endings_trigger_retry_without_polite_false_positive(self):
        self.assertIsNone(
            mm.ending_cliche_reason("ボクは冷蔵庫を見ています", ["ボクは温度を測っています", "ボクは記録しています"])
        )
        self.assertIsNone(
            mm.ending_cliche_reason("それはなんでやねん！", ["ほんまなんでやねん！"])
        )
        self.assertEqual(
            mm.ending_cliche_reason("お前それはなんでやねん！", ["いやなんでやねん！", "だからなんでやねん！"]),
            "cliche_ending",
        )

    def test_code_anchors_and_coop_sync_injection(self):
        code = (
            "const sentoCurtain = new THREE.Mesh(\n"
            "  new THREE.TorusKnotGeometry(1.8, 0.4, 128, 24),\n"
            "  STAGE.shader({ color: 0xff3366 })\n"
            ");\n"
            "for (let i = 0; i < 360; i++) { scene.add(sentoCurtain); }\n"
        )
        anchors = mm.extract_code_anchors(code, max_items=6)
        self.assertIn("TorusKnotGeometry", anchors)
        self.assertIn("STAGE.shader", anchors)
        self.assertIn("0xff3366", anchors)
        self.assertIn("loop=360", anchors)
        self.assertIn("sentoCurtain", anchors)

        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            st = cp.new_state()
            st["phase"] = "build"
            st["piece"].update(theme="Sento Neon", goal="A glowing bathhouse", done_when="curtain glows",
                               turn=2, lines=40, code=code)
            cp.save_state(work, st)
            sync = cp.live_studio_sync_en(work)
            self.assertIn("Concrete Code Tokens on Screen:", sync)
            self.assertIn("TorusKnotGeometry", sync)
            (work / "manzai_mastery.off").write_text("", encoding="utf-8")
            self.assertNotIn("Concrete Code Tokens on Screen:", cp.live_studio_sync_en(work))

    def test_spool_carries_gap_ms_and_tendon_rate_without_polluting_voice_rate_and_honors_killswitch(self):
        robo = MockLlama(ROBO_LINES * 3, DECISION, 28.0)
        maru = MockLlama(MARU_LINES * 3, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            air = FakeAir(work)
            air.start()
            try:
                a = L.build_args([
                    "--work", str(work), "--talk-mode", "topic",
                    "--robo-url", robo.url, "--maru3-url", maru.url,
                    "--rounds", "1", "--lines-per-round", "8", "--decide-lines", "2",
                    "--ahead", "1", "--filler-after", "30", "--air-timeout", "10", "--drain",
                ])
                L.apply_cast(a)
                L.Show(a).run(rounds=1)
            finally:
                air.stop = True
                air.join(2)
                robo.close()
                maru.close()

            rnd = [o for o in air.seen if o["kind"] == "llm" and o["round"] == 1 and o["role"] in ("robo", "maru3")]
            self.assertEqual(len(rnd), 8)
            # voice_rate / voice_hz_scale は従来どおり一切混入しない
            self.assertFalse(any("voice_rate" in o or "voice_hz_scale" in o for o in rnd))
            # gap_ms と中盤〜山場の tendon_rate が自動付与される
            self.assertTrue(all(isinstance(o.get("gap_ms"), int) for o in rnd), rnd)
            self.assertTrue(any(o.get("gap_ms", 0) <= -120 for o in rnd), rnd)
            self.assertTrue(any(o.get("gap_ms", 0) >= 400 for o in rnd), rnd)
            self.assertTrue(any(o.get("tendon_rate", 1.0) >= 1.10 for o in rnd), rnd)

        # キルスイッチ manzai_mastery.off で gap_ms / tendon_rate の注入が完全停止する
        robo2 = MockLlama(ROBO_LINES * 2, DECISION, 28.0)
        maru2 = MockLlama(MARU_LINES * 2, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d2:
            work2 = Path(d2)
            (work2 / "manzai_mastery.off").write_text("", encoding="utf-8")
            air2 = FakeAir(work2)
            air2.start()
            try:
                a2 = L.build_args([
                    "--work", str(work2), "--talk-mode", "topic",
                    "--robo-url", robo2.url, "--maru3-url", maru2.url,
                    "--rounds", "1", "--lines-per-round", "4", "--decide-lines", "2",
                    "--ahead", "1", "--filler-after", "30", "--air-timeout", "10", "--drain",
                ])
                L.apply_cast(a2)
                L.Show(a2).run(rounds=1)
            finally:
                air2.stop = True
                air2.join(2)
                robo2.close()
                maru2.close()
            rnd2 = [o for o in air2.seen if o["kind"] == "llm" and o["round"] == 1]
            self.assertFalse(any("gap_ms" in o or "tendon_rate" in o for o in rnd2))


if __name__ == "__main__":
    unittest.main()
