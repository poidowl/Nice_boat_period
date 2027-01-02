"""Offline checks for livecoding's one-line viewing interval."""

import json
import struct
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace as Obj
from unittest.mock import Mock, patch

import manzai_loop as ml
import sheep_gallery as gallery


class GalleryTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = w = Path(tmp.name)
        for d in ("sheep_gallery", "coop_build", "browser_src"):
            (w / d).mkdir()
        self.switch = w / "black_sheep_cover.off"
        self.state = w / "coop_build/state.json"
        self.state.write_text(
            json.dumps({"n": 9, "finished": [{"n": 9, "code_lines": 17, "finished_at": time.time()}]})
        )
        (w / "sheep_gallery/gallery.mjs").touch()
        (w / "browser_src/coop_module.good.js").touch()
        self.frame = w / "browser_src/frame.bin"
        self.frame.write_bytes(struct.pack("<4sIQIIQ", b"BSRC", 2, 1, 4, 4, 0) + bytes(48) + b"abc" * 16)
        self.loop = Obj(
            work=w,
            stop=ml.Stopper(w),
            beat=Mock(),
            log=Mock(),
            last_seq=[],
            seq_meta={},
            round=1,
            spool=ml.Spool(w),
            night_english_on=lambda: False,
            night_sleep_on=lambda: False,
        )
        self.subject = Obj(kind="coop", outcome={"result": "complete"})
        clock = patch.object(gallery.time, "gmtime", return_value=Obj(tm_hour=10))
        clock.start()
        self.addCleanup(clock.stop)

    def test_same_piece_late_render_and_next_piece(self):
        t = gallery.prepare(self.loop, self.subject)
        t.good.touch()
        self.assertTrue(t.valid(self.loop))
        self.state.write_text('{"n":10}')
        self.assertFalse(t.valid(self.loop))
        t.done.set()
        gallery.wait_for_viewers(self.loop, t)
        self.assertFalse(self.switch.exists())

    def test_manual_disable_preserved(self):
        self.switch.touch()
        self.assertIsNone(gallery.prepare(self.loop, self.subject))
        gallery.restore(self.work)
        self.assertTrue(self.switch.exists())

    def test_no_mid_build_or_overnight_interruption(self):
        self.subject.outcome["result"] = "turns"
        self.assertIsNone(gallery.prepare(self.loop, self.subject))
        self.subject.outcome["result"] = "cap"
        self.loop.night_sleep_on = lambda: True
        self.assertIsNone(gallery.prepare(self.loop, self.subject))
        self.assertFalse(self.switch.exists())

    def test_live_image_only(self):
        content = ml._live_canvas_multimodal_content(self.work, "test", full_only=True)
        self.assertEqual([part["type"] for part in content], ["text", "image_url", "text"])
        self.assertEqual(content[-1]["text"], "test")
        self.frame.unlink()
        self.assertEqual(ml._live_canvas_multimodal_content(self.work, "test", full_only=True), "test")

    def test_only_recent_aired_dialogue(self):
        now = time.time()
        line = {"state": "LIVE", "source": "manzai_llm", "speaker": "PC", "ts": now, "subtitle": "例"}
        rows = [
            dict(line, ts=now - 65),
            line,
            dict(line, state="BEEP"),
            dict(line, speaker="黒羊"),
            dict(line, source="chat"),
        ]
        (self.work / "air_log.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
        self.assertEqual(gallery.recent(self.work), ["例"])

    def test_wait_for_speech_end_then_quiet(self):
        t = gallery.prepare(self.loop, self.subject)
        wav = self.work / "live_onair/sheep_gallery/gallery-9-555.wav"
        self.assertTrue(self.switch.exists())
        start = time.time()

        def acknowledge(seq):
            self.loop.spool.acks[seq] = {"aired_ts_ms": start * 1000, "dur_ms": 5520}
            return "aired"

        self.loop.spool.status = acknowledge
        with (
            patch.object(gallery, "generate", return_value=("ええ色やな。", wav)),
            patch.object(gallery, "wait_until", return_value=True) as wait,
        ):
            now = time.monotonic()
            gallery.present(self.loop, t, "test", None)
            self.assertEqual(wait.call_count, 2)
            self.assertAlmostEqual(wait.call_args_list[0].args[2] - now, 5.52, delta=0.3)
            self.assertAlmostEqual(wait.call_args_list[1].args[2] - time.monotonic(), 12, delta=0.3)
        self.assertTrue(t.done.is_set())
        gallery.wait_for_viewers(self.loop, t)
        self.assertFalse(self.switch.exists())
        [f] = self.loop.spool.dir.glob("*.json")
        row = json.loads(f.read_text())
        self.assertEqual((row["speaker"], row["wav"]), ("黒羊", str(wav.relative_to(self.work))))

    def test_no_stock_line_if_model_unavailable(self):
        t = gallery.prepare(self.loop, self.subject)
        with (
            patch.object(gallery, "generate", side_effect=TimeoutError),
            patch.object(gallery, "wait_until") as wait,
        ):
            gallery.present(self.loop, t, "test", None)
            wait.assert_called_once()
        self.assertTrue(t.done.is_set())
        self.assertFalse(self.loop.last_seq)

    def test_reject_external_endpoint_and_multiline(self):
        with self.assertRaises(ValueError):
            gallery.react("https://example.org", "model", [])
        self.assertIsNone(gallery.checked("あかんなあ\n二行やで"))


if __name__ == "__main__":
    unittest.main()
