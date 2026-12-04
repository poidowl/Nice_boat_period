#!/usr/bin/env python3
"""Subtitle speaker-name colours: Mac warm silver, PC cyan, 司会 lavender, ぬくみ salmon; BEEP gold stays."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import render_sub_pgm as R  # noqa: E402


class SpeakerColors(unittest.TestCase):
    def test_each_speaker_has_its_own_colour(self):
        cols = {n: R.speaker_rgb(n) for n in ("Mac", "PC", "司会")}
        self.assertEqual(len(set(cols.values())), 3, cols)
        self.assertEqual(R.speaker_rgb("PC"), (155, 231, 255))
        self.assertEqual(R.speaker_rgb("ロボアンカ"), (155, 231, 255))
        self.assertEqual(R.speaker_rgb("ぬくみ"), (255, 158, 150))
        self.assertEqual(R.speaker_rgb("着替えぬくみ"), R.speaker_rgb("司会"))
        self.assertEqual(R.speaker_rgb("司会ぬくみ"), R.speaker_rgb("司会"))
        self.assertEqual(R.speaker_rgb("MacBook"), (155, 231, 255), "only the exact name Mac is silver")

    def test_jxa_uses_the_same_numbers(self):
        import re
        src = open(R.__file__, encoding="utf-8").read()
        self.assertEqual(src.count("function spkRgb(s)"), 2, "both JXA cards")
        blocks = re.findall(r"function spkRgb\(s\) \{(.*?)\n\}", src, re.S)
        want = [R.speaker_rgb(n) for n in ("司会", "Mac", "ぬくみ", "PC")]
        for blk in blocks:
            got = [tuple(round(float(v) * 255) for v in m.split(",")) for m in re.findall(r"return \[([^\]]+)\]", blk)]
            self.assertEqual(len(got), 4)
            for g, w in zip(got, want):
                self.assertTrue(all(abs(x - y) <= 1 for x, y in zip(g, w)), (g, w))

    def test_card_renders_and_beep_keeps_its_gold(self):
        try:
            from PIL import Image  # noqa: F401
        except ImportError:
            self.skipTest("no Pillow")
        def name_px(speaker, state):
            with tempfile.TemporaryDirectory() as td:
                out = os.path.join(td, "c.ppm")
                if not R.render_with_pillow(speaker, "テスト", state, out, "", False):
                    self.skipTest("no font")
                from PIL import Image
                im = Image.open(out).convert("RGB")
                want = R.speaker_rgb(speaker) if state != "BEEP" else (255, 196, 61)
                near = lambda p: all(abs(a - b) <= 12 for a, b in zip(p, want))
                return sum(1 for p in im.crop((0, 0, im.width, 40)).getdata() if near(p))
        self.assertGreater(name_px("Mac", "LIVE"), 20)
        self.assertGreater(name_px("PC", "LIVE"), 20)
        self.assertGreater(name_px("司会", "LIVE"), 20)
        self.assertGreater(name_px("Mac", "BEEP"), 20)


if __name__ == "__main__":
    unittest.main()
