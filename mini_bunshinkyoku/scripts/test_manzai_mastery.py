#!/usr/bin/env python3
"""manzai_mastery Shinzui v4 (漫才4真髄エンジン & SemEval-2026 アンチ・スベリ検閲器) の単体・結合テスト。"""
from __future__ import annotations

import json
from pathlib import Path
import re
import sys
import tempfile
import unittest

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
            self.assertIn("Street-Level Mitate Visual Hooks", sync_txt)
            self.assertIn("konnyaku", sync_txt)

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
            finally:
                robo.close()
                maru.close()
                JA_POOL["PC"] = list(ROBO_LINES)
                JA_POOL["Mac"] = list(MARU_LINES)


if __name__ == "__main__":
    unittest.main()
