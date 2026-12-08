"""Unit tests for manzai_telemetry.py (token totals + SwitchBot API v1.1 wattage)."""
from __future__ import annotations

import base64
import hashlib
import hmac
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import manzai_telemetry as mt  # noqa: E402


class TestTokenTotals(unittest.TestCase):
    def test_record_tokens_accumulates_and_persists(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            self.assertEqual(mt.load_token_totals(work), {"mac": 0, "pc": 0})
            mt.record_tokens(work, "maru3", 120)
            mt.record_tokens(work, "robo", 45)
            mt.record_tokens(work, "mac", 80)
            mt.record_tokens(work, "pc", 55)
            # Ignores invalid / non-positive / unknown keys
            self.assertIsNone(mt.record_tokens(work, "maru3", 0))
            self.assertIsNone(mt.record_tokens(work, "maru3", -10))
            self.assertIsNone(mt.record_tokens(work, "mc", 10))

            self.assertEqual(mt.load_token_totals(work), {"mac": 200, "pc": 100})
            raw = json.loads((work / "token_totals.json").read_text(encoding="utf-8"))
            self.assertEqual(raw["mac"], 200)
            self.assertEqual(raw["pc"], 100)
            self.assertGreater(raw["updated_at_ms"], 0)


class TestSwitchBotTelemetry(unittest.TestCase):
    def test_compute_watts_derives_m1_from_total_minus_mac_pc(self):
        res = mt.compute_watts(mac_w=18.4, pc_w=124.2, total_w=151.7, now_ts=1700000000.0)
        self.assertEqual(res["mac_w"], 18.4)
        self.assertEqual(res["pc_w"], 124.2)
        self.assertEqual(res["total_w"], 151.7)
        self.assertEqual(res["m1_w"], 9.1)

    def test_compute_watts_clamps_negative_subtraction_spike_to_zero(self):
        res = mt.compute_watts(mac_w=25.0, pc_w=140.0, total_w=160.0, now_ts=1700000000.0)
        self.assertEqual(res["m1_w"], 0.0)

    def test_compute_watts_prefers_direct_m1_plug(self):
        res = mt.compute_watts(mac_w=20.0, pc_w=100.0, total_w=140.0, m1_direct_w=11.5, now_ts=1700000000.0)
        self.assertEqual(res["m1_w"], 11.5)

    def test_make_auth_headers_hmac_sha256(self):
        h = mt.make_auth_headers("tok123", "sec456", t_ms=1700000000000, nonce="n-1")
        expected = base64.b64encode(
            hmac.new(b"sec456", b"tok1231700000000000n-1", hashlib.sha256).digest()
        ).decode("ascii")
        self.assertEqual(h["Authorization"], "tok123")
        self.assertEqual(h["t"], "1700000000000")
        self.assertEqual(h["nonce"], "n-1")
        self.assertEqual(h["sign"], expected)

    def test_load_switchbot_config_supports_short_and_prefixed_keys(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            (work / "switchbot.env").write_text(
                '# comment\n'
                'export TOKEN="abc"\n'
                "SECRET='xyz'\n"
                'MAC_PLUG_ID=M111\n'
                'SWITCHBOT_PC_ID=P222\n'
                'TOTAL_PLUG_ID=T333\n'
                'SWITCHBOT_POLL_SEC=45\n',
                encoding="utf-8",
            )
            cfg = mt.load_switchbot_config(work=work)
            self.assertIsNotNone(cfg)
            self.assertEqual(cfg["token"], "abc")
            self.assertEqual(cfg["secret"], "xyz")
            self.assertEqual(cfg["mac_id"], "M111")
            self.assertEqual(cfg["pc_id"], "P222")
            self.assertEqual(cfg["total_id"], "T333")
            self.assertEqual(cfg["poll_sec"], 45.0)

    def test_poll_once_writes_power_watts_json(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            cfg = {
                "token": "t",
                "secret": "s",
                "mac_id": "ID_MAC",
                "pc_id": "ID_PC",
                "total_id": "ID_TOT",
                "m1_id": "",
            }
            fake = {"ID_MAC": 19.2, "ID_PC": 115.8, "ID_TOT": 144.0}
            res = mt.poll_once(cfg, work=work, fetcher=lambda dev, _t, _s: fake[dev])
            self.assertIsNotNone(res)
            self.assertEqual(res["m1_w"], 9.0)
            saved = json.loads((work / "power_watts.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["mac_w"], 19.2)
            self.assertEqual(saved["pc_w"], 115.8)
            self.assertEqual(saved["total_w"], 144.0)
            self.assertEqual(saved["m1_w"], 9.0)


if __name__ == "__main__":
    unittest.main()
