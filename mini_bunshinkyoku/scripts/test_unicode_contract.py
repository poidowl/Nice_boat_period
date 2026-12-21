"""Offline preflight: actual translator, direct guard, final spool and all scalar classes."""
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import manzai_guard as guard
import manzai_loop as L


class UnicodeContractTest(unittest.TestCase):
    def test_every_codepoint(self):
        for cp in range(0x110000):
            expected = cp != 0xfffd and not 0xd800 <= cp <= 0xdfff
            if guard.valid_unicode_text(chr(cp)) != expected:
                self.fail(f"predicate mismatch at U+{cp:04X}")

    def test_old_counterexample_and_clean_text(self):
        broken = "故障した洗濯機の子守\ufffdやがな"
        # Language-mix allowed is independent of Unicode validity.
        self.assertEqual(guard.reject_reason(broken, [], None, allow_mix=True), "unicode_corruption")
        self.assertEqual(guard.clean_line(broken), "")
        self.assertEqual(guard.clean_line("正常な台詞。\n" + broken), "")
        self.assertEqual(guard.clean_line("子守唄やがな"), "子守唄やがな")
        self.assertTrue(guard.valid_unicode_text("溶鉄、gentle、中文、한글、🫡"))

    def test_translate_rejects_invalid_utf8_and_literal_unicode(self):
        with tempfile.TemporaryDirectory() as d, patch.dict(os.environ, {"NUKUMI_WORK": d}):
            b = L.Brain("maru3", "http://invalid.example/v1", "test", "Mac")
            b.work = Path(d)
            def payload(t):
                return json.dumps({"choices": [{"message": {"content": t}}]}).encode()
            for data, reason in [
                (b'{"choices":[{"message":{"content":"broken\xff"}}]}', "invalid_utf8"),
                (payload("子守\ufffdやがな"), "unicode_corruption"),
                (payload("子守\ud800やがな"), "unicode_corruption"),
            ]:
                with patch.object(L.urllib.request, "urlopen", return_value=io.BytesIO(data)):
                    self.assertEqual(b.translate_ja("lullaby", "maru3"), "")
                    self.assertEqual(b.last_ja_error, reason)
            with patch.object(L.urllib.request, "urlopen", return_value=io.BytesIO(payload("子守唄やがな"))):
                self.assertEqual(b.translate_ja("lullaby", "maru3"), "子守唄やがな")
                self.assertEqual(b.last_ja_error, "")

    def test_show_uses_existing_translation_fallback_and_rejects_direct_output(self):
        from types import SimpleNamespace
        from unittest.mock import Mock
        show = L.Show.__new__(L.Show)
        with tempfile.TemporaryDirectory() as d:
            show.work = Path(d)
            show.a = SimpleNamespace(en_timeout=2, max_chars=60)
            show.down = set()
            show.lines = []
            show.log = Mock()
            show._ja_beat_hint = lambda extra: ""
            show.brains = {
                "maru3": SimpleNamespace(label="Mac", translate_ja=lambda *a, **k: "故障した洗濯機の子守\ufffdやがな"),
                "robo": SimpleNamespace(label="PC", translate_ja=lambda *a, **k: "子守唄やがな"),
            }
            self.assertEqual(show._ja_pack("lullaby", "maru3", None, None), ("子守唄やがな", ""))
            show.log.assert_any_call("unicode_reject", stage="translate", machine="Mac", why="unicode_corruption")
            self.assertEqual(show._accept_ja("maru3", "子守\ufffdや"), (None, "unicode_corruption"))
            show.brains["robo"].translate_ja = lambda *a, **k: "子守\ufffd"
            self.assertEqual(show._ja_pack("lullaby", "maru3", None, None), ("", ""))

    def test_spool_is_fail_closed_for_all_route_kinds(self):
        with tempfile.TemporaryDirectory() as d:
            sp = L.Spool(Path(d))
            for speaker, kind in (("Mac", "llm"), ("PC", "llm"), ("司会", "mc"), ("バンマス", "band")):
                self.assertIsNone(sp.write(1, speaker, "子守\ufffd", kind, "test", "topic"))
                self.assertIsNone(sp.write(1, speaker, "子守唄", kind, "test", "topic", extra={"en": "a\ufffd"}))
            with patch.object(guard, "tts_reading", return_value="こもり\ufffd"):
                self.assertIsNone(sp.write(1, "Mac", "子守唄", "llm", "test", "topic"))
            self.assertFalse(list(sp.dir.iterdir()))
            seq = sp.write(1, "Mac", "子守唄やで", "llm", "test", "topic", extra={"en": "lullaby"})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text())
            self.assertTrue(obj["text"].startswith("子守唄やで"))
            self.assertEqual(obj["en"], "lullaby")


if __name__ == "__main__":
    unittest.main()
