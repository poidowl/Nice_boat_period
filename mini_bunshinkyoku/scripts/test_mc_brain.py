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


if __name__ == "__main__":
    unittest.main()
