#!/usr/bin/env python3
"""Unit tests for mc_brain.py (司会ぬくみ LLM 脳)."""
from __future__ import annotations

import sys
import unittest
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import mc_brain as mb  # noqa: E402


class FakeGate:
    def __init__(self):
        self.entered = 0

    @contextmanager
    def manzai(self):
        self.entered += 1
        yield


class TestMcBrain(unittest.TestCase):
    def test_persona_core_is_calm_alluring_and_keeps_the_hard_rules(self):
        for system in (mb.MC_SYSTEM_BASE, mb.MC_SYSTEM_EN):
            self.assertEqual(system.count("紛争のレポート"), 1)
            self.assertNotRegex(system, r"銀英伝|ホルムズ|(?i:Hormuz)|米軍|イラン|革命防衛隊")
        base = mb.MC_SYSTEM_BASE
        for word in ("ぬくみの芯", "低め", "余白", "妖艶", "毒", "「！」は使っても1文に1つまで"):
            self.assertIn(word, base)
        # The hard rules stay as they were.
        for word in ("絶対ルール", "55文字以内", "IPアドレス", "変数名", "噛み砕いて"):
            self.assertIn(word, base)
        self.assertLess(base.index("ぬくみの芯"), base.index("絶対ルール"))
        self.assertNotIn("lively", mb.MC_SYSTEM_EN)
        self.assertIn("at most one exclamation", mb.MC_SYSTEM_EN)

    def test_exclamations_are_calmed_to_at_most_one(self):
        self.assertEqual(mb.calm_exclaims("ほんまに！！"), "ほんまに！")
        self.assertEqual(mb.calm_exclaims("Mac！また！やりよった！"), "Mac、また、やりよった！")
        self.assertEqual(mb.calm_exclaims("ふふ、また懲りへんのね。"), "ふふ、また懲りへんのね。")
        self.assertEqual(mb.clean_mc_line("司会：PCがまた燃えとる！！！見てや！！"), "PCがまた燃えとる、見てや！")

    def test_clean_mc_line_strips_prefixes_quotes_and_emojis(self):
        self.assertEqual(mb.clean_mc_line("司会：「あんたらラーメン屋やのにピアノ降らせすぎやで！」"), "あんたらラーメン屋やのにピアノ降らせすぎやで！")
        self.assertEqual(mb.clean_mc_line("ぬくみ: ほな次いこか😂"), "ほな次いこか")
        self.assertEqual(mb.clean_mc_line("それ関数 recursion やんか"), "それ関数 リカーション やんか")
        self.assertEqual(mb.clean_mc_line("そのpromiseって何や"), "そのプロミスって何や")
        self.assertEqual(mb.clean_mc_line("English only line"), "")
        self.assertEqual(mb.clean_mc_line("短"), "")

    def test_narrate_action_uses_pc_gate_and_disables_thinking(self):
        gate = FakeGate()
        seen = []

        def fake_req(url, payload, timeout):
            seen.append((url, payload))
            return "おっ、裏のPythonがキューの余裕を見て火加減を強火に上げましたで！", {"gen_ms": 3200, "tok_s": 17.2}

        brain = mb.McBrain(
            "http://192.168.50.228:8081/v1",
            "qwen4-35b-a3b-gsq-rco-iq3_s",
            pc_gate=gate,
            min_gap_s=0.0,
            requester=fake_req,
        )
        out = brain.narrate_action(
            "オート火加減調整システムが強火へ切り替え",
            "裏のPythonが音声キューの余裕を検知して推論レベルを上げた。",
        )
        self.assertEqual(out, "おっ、裏のPythonがキューの余裕を見て火加減を強火に上げましたで！")
        self.assertEqual(gate.entered, 1)
        self.assertEqual(seen[0][1]["chat_template_kwargs"], {"enable_thinking": False})
        self.assertTrue(brain.last_meta["ok"])

    def test_error_triggers_cooldown_and_graceful_none(self):
        calls = 0

        def boom(url, payload, timeout):
            nonlocal calls
            calls += 1
            raise TimeoutError("pc 8081 restarting")

        brain = mb.McBrain(
            "http://192.168.50.228:8081/v1",
            "qwen4-35b-a3b-gsq-rco-iq3_s",
            cooldown_s=60.0,
            requester=boom,
        )
        self.assertIsNone(brain.review_piece(title_ja="爆走盆栽花火樹", fumbles=1))
        self.assertEqual(calls, 1)
        # During cooldown, should return None immediately without calling endpoint again
        self.assertIsNone(brain.review_piece(title_ja="爆走盆栽花火樹", fumbles=1))
        self.assertEqual(calls, 1)

    def test_timeout_quip_skips_when_waiting_for_pc(self):
        brain = mb.McBrain(
            "http://192.168.50.228:8081/v1",
            "qwen4-35b-a3b-gsq-rco-iq3_s",
            requester=lambda u, p, t: ("呼ばれたらあかん", {}),
        )
        self.assertIsNone(brain.timeout_quip("robo", "line", title_ja="重力ピンボール網"))

    def test_classify_trouble_and_timeout_wait_with_error_and_showcase(self):
        import manzai_mc as mc
        ja_ref, en_ref = mc.classify_trouble("URLError: [Errno 61] Connection refused")
        self.assertIn("モデル載せ替え", ja_ref)
        self.assertIn("connection refused", en_ref)

        ja_503, _ = mc.classify_trouble("HTTP Error 503: Loading model")
        self.assertIn("読み込み中", ja_503)

        ja_404, _ = mc.classify_trouble("HTTP Error 404: Model not found")
        self.assertIn("404", ja_404)

        ja_to, _ = mc.classify_trouble("TimeoutError: timed out")
        self.assertIn("タイムアウト", ja_to)

        ja, en = mc.timeout_wait(
            "maru3", "reply", 42.0, trivia_idx=0,
            showcase={"n": 10, "theme": "Space Ramen", "title_ja": "宇宙ラーメン丼"},
            error="URLError: [Errno 61] Connection refused",
        )
        self.assertIn("Mac", ja)
        self.assertIn("接続拒否", ja)
        self.assertIn("宇宙ラーメン丼", ja)
        self.assertIn("42秒", ja)
        self.assertTrue(all(32 <= ord(c) < 127 for c in en), en)

        self.assertIn("モデル載せ替え", mc.standin_start("robo", "maru3", error="Connection refused"))
        self.assertIn("Gemma-4-27B", mc.standin_end("maru3", new_model="Gemma-4-27B"))

    def test_narrate_code_change_sends_layer_and_diff_snippets(self):
        gate = FakeGate()
        seen = []

        def fake_req(url, payload, timeout):
            seen.append(payload)
            return "ムエタイのリングに飛び膝蹴りの軌跡と汗の飛沫が加わって、一気に迫力が増しましたで！", {"gen_ms": 540, "tok_s": 68.0, "cache_n": 318}

        brain = mb.McBrain(
            "http://192.168.50.228:8081/v1",
            "qwen4-35b-a3b-gsq-rco-iq3_s",
            pc_gate=gate,
            min_gap_s=0.0,
            requester=fake_req,
        )
        out = brain.narrate_code_change(
            title_ja="世界格闘技②ムエタイ",
            layer="visual",
            edit_summary="[visual.js] 160L (+42 -3)",
            added_lines=["function drawKneeArc(ctx, x, y) {", "  spawnSweatSparks(x, y, 12);", "}"],
            code_lines=320,
        )
        self.assertIn("飛び膝蹴り", out)
        self.assertEqual(gate.entered, 1)
        user_msg = seen[0]["messages"][-1]["content"]
        self.assertIn("描画・見た目", user_msg)
        self.assertIn("drawKneeArc", user_msg)
        self.assertIn("世界格闘技②ムエタイ", user_msg)

    def test_nanbeige_think_stripping_and_banter_chime_and_host_gate(self):
        import tempfile
        import manzai_loop as L

        # Nanbeige <think>...</think> blocks before JA:/EN: must never cause silent drops
        raw_think = (
            "<think>\nLet me summarize the diff in Kansai dialect and English.\n</think>\n"
            "JA: NanbeigeとQuarkの息もピッタリで、膝蹴りの火花が一気に派手になりましたで！\n"
            "EN: added lightning sparks on knee impact"
        )
        seen = []
        brain = mb.McBrain(
            "http://127.0.0.1:8082/v1",
            "Nanbeige4.1-3B",
            min_gap_s=0.0,
            requester=lambda u, p, t: (seen.append(p) or raw_think, {"gen_ms": 420}),
        )
        ja, en = brain.narrate_code_change_bilingual(
            title_ja="ムエタイ闘技場",
            layer="shader",
            edit_summary="[shader.js] +18",
            recent_banter=["PC: 青い稲妻足せや！", "Mac: 任せとき、ビカビカにしたるわ！"],
        )
        self.assertIsNotNone(ja)
        self.assertIn("ナンベイジ", ja)
        self.assertIn("クオーク", ja)
        self.assertEqual(en, "added lightning sparks on knee impact")
        self.assertIn("青い稲妻足せや", seen[-1]["messages"][-1]["content"])

        chime = brain.chime_banter(
            ["PC: 昔の作品でも同じミスしとったやろ！", "Mac: うるさいわ、今回は60フレーム余裕や！"],
            title_ja="ムエタイ闘技場",
            latest_diff="[SHADER] added lightning sparks",
            quark_insight="[roast_ep2] Remember Ep#2 overlap fumble!",
        )
        self.assertIsNotNone(chime)

        # Host-aware pc_gate: M1 localhost MC must NOT lock PC (:8080 on 192.168.50.228), while same-host PC (:8081) MUST lock it
        with tempfile.TemporaryDirectory() as td:
            a_m1 = L.build_args(["--work", td, "--robo-url", "http://192.168.50.228:8080/v1",
                                 "--mc-url", "http://127.0.0.1:8082/v1", "--no-detect-model"])
            s_m1 = L.Show(a_m1)
            self.assertIsNone(s_m1.mc_brain.pc_gate)

            a_pc = L.build_args(["--work", td, "--robo-url", "http://192.168.50.228:8080/v1",
                                 "--mc-url", "http://192.168.50.228:8081/v1", "--no-detect-model"])
            s_pc = L.Show(a_pc)
            self.assertIs(s_pc.mc_brain.pc_gate, s_pc.brains["robo"].gate)

    def test_live_diffs_effect_explanation_and_arena_tags(self):
        # 生の行数統計 `[visual.js] 160L (+42 -3)` は出さず、コード内容から『作用』を説明する
        fb1 = mb.fallback_en_diff_summary(
            layer="visual",
            edit_summary="[visual.js] 160L (+42 -3)",
            added_lines=["spawnSpark(hitX, hitY);", "STATE.flash = 0.8;"],
        )
        self.assertNotIn("160L", fb1)
        self.assertNotIn("visual.js", fb1)
        self.assertIn("spark", fb1.lower())

        fb2 = mb.fallback_en_diff_summary(
            layer="arena:battle:fighter1",
            edit_summary="[battle:fighter1.js] 45L (+12 -2)",
            added_lines=["if (opp.action === 'heavy') return { move: -dir, action: 'dodge' };"],
        )
        self.assertIn("Red(Mac) AI", fb2)
        self.assertIn("dodge", fb2.lower())

        # LLM が誤って生の統計行を EN: に返しても、作用解説へフォールバックする
        def fake_req(url, payload, timeout):
            return "JA: カウンターで衝撃波が飛び散るド派手な演出が入ったで！\nEN: [visual.js] 180L (+20 -1)", {"gen_ms": 500}

        brain = mb.McBrain("http://127.0.0.1:8081/v1", "nanbeige", requester=fake_req, min_gap_s=0.0)
        ja, en = brain.narrate_code_change_bilingual(
            title_ja="自作ルールAIガチバトル",
            layer="arena:battle:fighter2",
            edit_summary="[battle:fighter2.js] 52L (+10 -1)",
            added_lines=["if (me.energy >= 24) return { move: 0, action: 'heavy' };"],
            force=True,
        )
        self.assertIsNotNone(ja)
        self.assertNotIn("180L", en)
        self.assertIn("Blue(PC) AI", en)

    def test_narrate_idea_and_review_piece_reads_concrete_idea(self):
        seen = []

        def fake_req(url, payload, timeout):
            seen.append(payload["messages"][-1]["content"])
            return "おっ、壁に当たったら火花と衝撃波を散らすって思いつきをメモ帳に保存しましたで！", {"gen_ms": 420}

        brain = mb.McBrain("http://127.0.0.1:8083/v1", "gemma4-26b", requester=fake_req, min_gap_s=0.0)
        out = brain.narrate_idea("Add wall-bounce sparks and shockwave rings on edge impact", title_ja="自作ルールAIガチバトル R2")
        self.assertIn("火花", out)
        self.assertIn("wall-bounce sparks", seen[0])

        out2 = brain.review_piece(
            title_ja="自作ルールAIガチバトル R2",
            ideas=["Add neon trail behind dashes"],
        )
        self.assertIsNotNone(out2)
        self.assertIn("neon trail behind dashes", seen[1])

    def test_blocks_unverified_numeric_claims_while_allowing_idioms_and_tech_names(self):
        # Idioms & tech model names must NOT be blocked
        for ok_line in (
            "M6のQwen4とGemmaが一気に火花を散らして万全の仕上がりやで！",
            "ワシら二人の3DビジュアルとWebGL2のシェーダーが一番冴えとるわ。",
            "十分すぎる手応えで、ステージの空気まで一変しましたね…",
        ):
            self.assertFalse(mb.has_unverified_numeric_claim(ok_line), ok_line)

        # Raw unverified numbers / counts / wattages / unfilled slots MUST be blocked before air
        for bad_line in (
            "裏で180行も書き足して60フレーム張り付いとるで！",
            "待機電力0.01Wで3回連続クリアとは恐れ入るわ。",
            "もう二十回もやり直しとるやんか。",
            "現在の負荷は{電力}やで。",
        ):
            self.assertTrue(mb.has_unverified_numeric_claim(bad_line), bad_line)

        # McBrain._ask returns None on numeric fabrication, while bilingual still returns clean English LIVE DIFFS
        brain = mb.McBrain(
            "http://127.0.0.1:8081/v1",
            "qwen4-35b",
            min_gap_s=0.0,
            requester=lambda u, p, t: ("JA: 180行のコード追加で60fps達成や！\nEN: Added dynamic water caustics", {"gen_ms": 310}),
        )
        ja, en = brain.narrate_code_change_bilingual(
            title_ja="リアル追求",
            layer="visual",
            added_lines=["ctx.drawImage(STATE.visual.bg, 0, 0);"],
            force=True,
        )
        self.assertIsNone(ja)
        self.assertEqual(brain.last_meta.get("err"), "numeric_claim_blocked")
        self.assertEqual(en, "Added dynamic water caustics")


if __name__ == "__main__":
    unittest.main()
