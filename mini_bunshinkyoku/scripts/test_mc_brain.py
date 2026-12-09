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


if __name__ == "__main__":
    unittest.main()
