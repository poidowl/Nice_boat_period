"""オート推論火加減調整システム（SimmerGovernor）の単体テスト。"""
from __future__ import annotations

import json
import time
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import simmer_governor as sg  # noqa: E402


class SimmerGovernorTests(unittest.TestCase):
    def test_ramps_up_gradually_on_idle_wait_and_drops_instantly_on_zero_queue(self):
        with tempfile.TemporaryDirectory() as td:
            gov = sg.SimmerGovernor(td)
            self.assertEqual(gov.level, 0)

            # High wait slack (2.5s idle, queue=3 >= ahead=2) steps up +1 per turn ("ちょろちょろ昇温")
            r1 = gov.observe_turn(2500, 3, ahead=2)
            self.assertEqual(r1["level"], 1)
            self.assertTrue(r1["changed"])

            r2 = gov.observe_turn(2100, 3, ahead=2)
            self.assertEqual(r2["level"], 2)

            # Sweet-spot wait (700ms) holds level steady at 2
            r_hold = gov.observe_turn(700, 2, ahead=2)
            self.assertEqual(r_hold["level"], 2)
            self.assertFalse(r_hold["changed"])

            # Another high-slack turn reaches L3 (強火) and caps at 3
            r3 = gov.observe_turn(1800, 3, ahead=2)
            self.assertEqual(r3["level"], 3)
            r3_cap = gov.observe_turn(3000, 3, ahead=2)
            self.assertEqual(r3_cap["level"], 3)

            # Thin wait (150ms, queue=2) steps down 1 gear (L3 -> L2)
            r_down = gov.observe_turn(150, 2, ahead=2)
            self.assertEqual(r_down["level"], 2)

            # Queue drained to ZERO (待ちゼロ!) -> instant drop straight to L0 (とろ火)!
            r_zero = gov.observe_turn(0, 0, ahead=2)
            self.assertEqual(r_zero["level"], 0)
            self.assertEqual(r_zero["reason"], "zero_queue_drop")

            persisted = json.loads((Path(td) / "simmer_state.json").read_text(encoding="utf-8"))
            self.assertEqual(persisted["level"], 0)

    def test_plan_for_quark_and_qwen_and_retry_safety_fallback(self):
        gov = sg.SimmerGovernor()
        gov.level = 3

        p_quark = gov.plan_for("robo", is_quark=True, attempt=0)
        self.assertTrue(p_quark["think"])
        self.assertEqual(p_quark["candidates"], 3)
        self.assertTrue(p_quark["mac_judge"])

        p_mac = gov.plan_for("maru3", is_quark=False, attempt=0)
        self.assertTrue(p_mac["think"])
        self.assertEqual(p_mac["effort"], "low")

        # Retries (attempt > 0) always drop to L0 fast non-thinking mode
        p_retry_q = gov.plan_for("robo", is_quark=True, attempt=1)
        self.assertEqual(p_retry_q["level"], 0)
        self.assertFalse(p_retry_q["think"])
        self.assertEqual(p_retry_q["candidates"], 1)


if __name__ == "__main__":
    unittest.main()


class SimmerBacklogAndCapTests(unittest.TestCase):
    def test_backlog_does_not_step_up_and_steps_down(self):
        with tempfile.TemporaryDirectory() as td:
            gov = sg.SimmerGovernor(td)
            gov.observe_turn(2500, 3, ahead=2)
            gov.observe_turn(2500, 3, ahead=2)
            self.assertEqual(gov.level, 2)
            # 07:47:04 相当: queue=3, idle_wait 36991 でも backlog なら上げない
            r = gov.observe_turn(36991, 3, ahead=2, backlog=True)
            self.assertEqual(r["level"], 1)
            self.assertEqual(r["reason"], "backlog_step_down")
            gov.observe_turn(36991, 3, ahead=2, backlog=True)
            r = gov.observe_turn(36991, 3, ahead=2, backlog=True)
            self.assertEqual(r["level"], 0)
            self.assertEqual(r["reason"], "backlog_hold")
            # backlog でなければ従来どおり上がる
            r = gov.observe_turn(2500, 3, ahead=2)
            self.assertEqual(r["level"], 1)

    def test_cap_file_limits_level_until_expiry(self):
        with tempfile.TemporaryDirectory() as td:
            gov = sg.SimmerGovernor(td)
            cap = Path(td) / "simmer_cap.json"
            cap.write_text(json.dumps({"max_level": 1, "until_ts_ms": int(time.time() * 1000) + 600_000}))
            for _ in range(4):
                gov.observe_turn(2500, 3, ahead=2)
            self.assertEqual(gov.level, 1)
            self.assertLessEqual(gov.plan_for("robo", is_quark=True)["level"], 1)
            cap.write_text(json.dumps({"max_level": 1, "until_ts_ms": int(time.time() * 1000) - 1}))
            gov.observe_turn(2500, 3, ahead=2)
            self.assertEqual(gov.level, 2)

