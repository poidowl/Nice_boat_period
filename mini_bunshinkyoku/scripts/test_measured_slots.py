import json
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measured_slots as ms  # noqa: E402


class MeasuredSlotsTest(unittest.TestCase):
    def setUp(self):
        self.d = Path(tempfile.mkdtemp())
        (self.d / "browser_src").mkdir()
        self.now = 1_800_000_000.0

    def _frames(self, ts, avg=6.3, mx=12.0):
        (self.d / "browser_src" / "metrics.jsonl").write_text(
            json.dumps({"ts_ms": int(ts * 1000), "frame_avg_ms": avg, "frame_max_ms": mx}) + "\n")

    def test_collects_real_values_with_their_timestamps(self):
        self._frames(self.now - 3)
        (self.d / "manzai_loop.log.jsonl").write_text("\n".join(json.dumps(r) for r in [
            {"ev": "line", "machine": "Mac", "standin": False, "ttft_ms": 874, "tok_s": 68.04,
             "ts_ms": int((self.now - 20) * 1000)},
            {"ev": "line", "machine": "PC", "standin": False, "ttft_ms": 3159, "tok_s": 31.4,
             "ts_ms": int((self.now - 40) * 1000)},
        ]) + "\n")
        (self.d / "power_watts.json").write_text(json.dumps(
            {"ts": self.now - 10, "mac_w": 58.7, "pc_w": 42.8, "total_w": 117.6, "m1_w": 20.5}))
        rows = {r["key"]: r for r in ms.collect(self.d, self.now)}
        self.assertEqual(rows["描画時間"]["value"], "6.3ミリ秒")
        self.assertEqual(rows["描画時間"]["measured_ts"], int(self.now - 3))
        self.assertEqual(rows["Mac応答時間"]["value"], "874ミリ秒")
        self.assertEqual(rows["Mac応答時間"]["measured_ts"], int(self.now - 20))
        self.assertEqual(rows["PC生成速度"]["value"], "31.4トークン毎秒")
        self.assertEqual(rows["合計消費電力"]["value"], "117.6ワット")
        self.assertEqual(rows["合計消費電力"]["measured_ts"], int(self.now - 10))

    def test_skips_stale(self):
        self._frames(self.now - 600)
        (self.d / "power_watts.json").write_text(json.dumps({"ts": self.now - 900, "mac_w": 50.0}))
        self.assertEqual(ms.collect(self.d, self.now), [])

    def test_write_and_off_switch(self):
        self._frames(self.now - 1)
        rows = ms.write_once(self.d, self.now)
        self.assertTrue(rows)
        out = self.d / "measured_metrics.json"
        parsed = [json.loads(l) for l in out.read_text().splitlines()]
        self.assertEqual(parsed[0]["key"], "描画時間")
        self.assertIn("{描画時間}", ms.prompt_note_en(self.d))
        (self.d / ms.OFF_FILE).write_text("")
        self.assertEqual(ms.write_once(self.d, self.now), [])
        self.assertFalse(out.exists())
        self.assertEqual(ms.prompt_note_en(self.d), "")

    def test_translator_note_only_when_slot_present(self):
        self.assertEqual(ms.translator_note("hello"), "")
        self.assertIn("braces", ms.translator_note("drawn in {描画時間}"))

    def test_self_check_disables_after_unfilled_drops(self):
        ack = self.d / "manzai_ack.jsonl"
        ack.write_text("")
        f = ms.Feeder(self.d)
        f._self_check()
        with open(ack, "a") as fh:
            for i in range(3):
                fh.write(json.dumps({"seq": i, "status": "dropped",
                                     "reason": "factcheck:unfilled_placeholder"}) + "\n")
        f._self_check()
        self.assertTrue((self.d / ms.OFF_FILE).exists())



    def test_code_lines_slot_from_aired_good_module(self):
        import os
        g = self.d / "browser_src" / "coop_module.good.js"
        g.write_text("a\nb\nc\n", encoding="utf-8")
        os.utime(g, (self.now - 7, self.now - 7))
        (self.d / "browser_src" / "coop_module.js").write_text("x\n" * 50, encoding="utf-8")
        rows = {r["key"]: r for r in ms.collect(self.d, self.now)}
        self.assertEqual(rows["コード行数"]["value"], "3行")
        self.assertEqual(rows["コード行数"]["measured_ts"], int(self.now - 7))
        self.assertEqual(rows["コードバイト数"]["value"], "6バイト")

if __name__ == "__main__":
    unittest.main()
