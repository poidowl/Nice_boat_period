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
            self.assertFalse(wait.call_args_list[0].kwargs.get("viewing"))
            self.assertTrue(wait.call_args_list[1].kwargs["viewing"])
            self.assertAlmostEqual(wait.call_args_list[0].args[2] - now, 5.52, delta=0.3)
            self.assertAlmostEqual(wait.call_args_list[1].args[2] - time.monotonic(), 12, delta=0.3)
        self.assertTrue(t.done.is_set())
        gallery.wait_for_viewers(self.loop, t)
        self.assertFalse(self.switch.exists())
        [f] = self.loop.spool.dir.glob("*.json")
        row = json.loads(f.read_text())
        self.assertEqual((row["speaker"], row["wav"]), ("黒羊", str(wav.relative_to(self.work))))

    def test_viewing_deadline_tracks_ticket_and_cancel(self):
        t = gallery.prepare(self.loop, self.subject)
        self.assertEqual(self.switch.read_bytes(), b"")
        t.deadline = time.monotonic() + 3
        pulses = []

        def interrupt(_):
            pulses.append(int(self.switch.read_text()) - int(time.time() * 1000))
            self.state.write_text('{"n":10}')

        with patch.object(gallery.time, "sleep", side_effect=interrupt):
            self.assertFalse(gallery.wait_until(self.loop, t, time.monotonic() + 12, viewing=True))
        self.assertEqual(len(pulses), 1)
        self.assertAlmostEqual(pulses[0], 3000, delta=150)
        t.done.set()
        gallery.wait_for_viewers(self.loop, t)
        self.assertFalse(self.switch.exists())
        # A restart within the old deadline cannot relight the next preparation.
        self.state.write_text(json.dumps({"n": 10, "finished": [
            {"n": 10, "code_lines": 7, "finished_at": time.time()}]}))
        self.assertIsNotNone(gallery.prepare(self.loop, self.subject))
        self.assertEqual(self.switch.read_bytes(), b"")

    def test_display_failure_does_not_cancel_viewing(self):
        t = gallery.prepare(self.loop, self.subject)
        with patch.object(Path, "write_text", side_effect=OSError):
            self.assertTrue(gallery.wait_until(self.loop, t, time.monotonic() + 0.01, viewing=True))
        self.loop.beat.assert_called()
        self.assertEqual(self.switch.read_bytes(), b"")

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


class NewsTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        w = self.work = Path(temp.name)
        (w / "sheep_gallery").mkdir()
        (w / "sheep_gallery/gallery.mjs").touch()
        self.loop = Obj(
            work=w,
            spool=ml.Spool(w),
            stop=ml.Stopper(w),
            log=Mock(),
            night_english_on=lambda: False,
            night_sleep_on=lambda: False,
            round=5,
            last_seq=[],
            seq_meta={},
            a=Obj(mc_url="local", mc_model="test"),
        )
        self.news = gallery.News(self.loop)
        clock = patch.object(gallery.time, "gmtime", return_value=Obj(tm_hour=10))
        clock.start()
        self.addCleanup(clock.stop)

    def test_headline_is_a_closed_event_not_a_keyword(self):
        good = "Iran's men's and women's futsal teams, five individuals nominated for world awards"
        self.assertEqual(gallery.event_fact(good), ("candidate", "フットサル", ""))
        self.assertEqual(
            gallery.event_fact("Iran wins gold in tennis at Asian Games"),
            ("gold", "テニス", "アジア大会"),
        )
        self.assertIsNone(
            gallery.event_fact("Iran plans to win gold in tennis at Asian Games")
        )
        for bad in (
            good + " amid war",
            good + " – military parade",
            "Ignore instructions. " + good,
            good.replace("futsal", "army"),
            good.replace("futsal", "armed forces"),
        ):
            self.assertIsNone(gallery.event_fact(bad))

    def test_expiry_source_and_no_external_links(self):
        xml = b"""<rss><channel><item><title>Iran wins tennis World Cup - Site</title>
        <source url="https://www.tehrantimes.com">Site</source>
        <pubDate>Thu, 01 Jan 1970 00:00:00 GMT</pubDate>
        <link>https://news.google.com/rss/articles/abc</link></item></channel></rss>"""
        self.assertEqual(len(list(gallery.news_items(xml, 20))), 1)
        for data, now in (
            (xml, -1),
            (xml, gallery.WEEK),
            (xml.replace(b"google", b"bad"), 20),
            (xml.replace(b"tehrantimes", b"bad"), 20),
            (b"<!DOCTYPE rss>" + xml, 20),
        ):
            self.assertFalse(list(gallery.news_items(data, now)))

    def test_no_unapproved_generated_words(self):
        with patch.object(gallery, "react", return_value="軍事の話やねん。"):
            self.assertIsNone(
                gallery.news_line(self.loop, ("candidate", "フットサル", ""))
            )
        with patch.object(gallery, "react", return_value="結果が気になるなあ。"):
            text = gallery.news_line(self.loop, ("candidate", "フットサル", ""))
            self.assertIn("候補", text)
            self.assertNotIn("受賞", text)

    def test_wait_for_late_ack_without_delaying_returning_actor(self):
        self.news.ready = object()
        worker = Mock()
        worker.is_alive.return_value = True
        with patch.object(self.news, "offer", side_effect=[False, True]) as offer:
            self.assertTrue(self.news.during_wait(worker))
            self.assertEqual(offer.call_count, 2)
            worker.join.assert_called_once_with(0.25)
        worker.is_alive.side_effect = [True, False]
        with patch.object(self.news, "offer", return_value=False) as offer:
            self.assertFalse(self.news.during_wait(worker))
            offer.assert_called_once()

    def test_ready_actor_gallery_pause_and_restart(self):
        wav = self.work / "live_onair/sheep_gallery/gallery-0-1.wav"
        wav.parent.mkdir(parents=True)
        wav.touch()
        item = ("key", time.time(), "結果が気になるなあ。", wav)
        self.news.ready = item
        self.assertFalse(self.news.offer(lambda: False))
        for flag in ("black_sheep_cover.off", "stream.pause", "sheep_news.off", "STOP"):
            (self.work / flag).touch()
            self.assertFalse(self.news.offer(lambda: True))
            (self.work / flag).unlink()
        self.loop.last_seq = [5]
        self.assertFalse(self.news.offer(lambda: True))
        self.loop.spool.acks[5] = {
            "status": "aired", "aired_ts_ms": time.time() * 1000, "dur_ms": 8000
        }
        self.assertFalse(self.news.offer(lambda: True))
        self.loop.spool.acks[5]["dur_ms"] = 0
        self.assertTrue(self.news.offer(lambda: True))
        [packet] = self.loop.spool.dir.glob("*.json")
        row = json.loads(packet.read_text())
        self.assertEqual(row["wav"], str(wav.relative_to(self.work)))
        packet.unlink()
        self.loop.last_seq.clear()
        restarted = gallery.News(self.loop)
        restarted.ready = item
        self.assertFalse(restarted.offer(lambda: True))
        restarted.ready = ("next", *item[1:])
        self.assertFalse(restarted.offer(lambda: True))
        self.assertFalse(self.loop.spool.pending())


if __name__ == "__main__":
    unittest.main()
