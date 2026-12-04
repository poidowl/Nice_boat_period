"""中国語の字を鳴らしたフレーズ以降を残して1文字ずつ出す字幕（render_sub_pgm.py --hold）のテスト。

    python3 -m unittest test_zh_sub_hold     # 外部への通信なし。Pillow と CJK フォントが無い環境では飛ばす
"""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import render_sub_pgm as R  # noqa: E402

try:
    from PIL import Image
except ImportError:  # pragma: no cover
    Image = None

HAVE_FONT = Image is not None and any(os.path.exists(p) for p in R.FONT_CANDIDATES)
TEXT = "角行って顶上の動きする駒やんか、ほんまに分からんわ、もうええわ"
ZH_AT = TEXT.index("顶")


def lit(im, box=None):
    px = im.load()
    x0, y0, x1, y1 = box or (0, R.HOLD_Y, im.width, im.height)
    return sum(1 for y in range(y0, y1) for x in range(x0, x1) if max(px[x, y]) > 200)


def colour_counts(im):
    px = im.load()
    red = gold = 0
    for y in range(R.HOLD_Y, im.height):
        for x in range(im.width):
            r, g, b = px[x, y]
            if r > 220 and g < 90 and b < 90:
                red += 1
            elif r > 220 and 170 < g < 230 and b < 110:
                gold += 1
    return red, gold


@unittest.skipUnless(HAVE_FONT, "Pillow と CJK フォントが要る")
class HoldRenderTest(unittest.TestCase):
    def render(self, text, counts, speaker="ぬくみ"):
        td = tempfile.mkdtemp(prefix="zh_hold_")
        self.addCleanup(lambda: __import__("shutil").rmtree(td, ignore_errors=True))
        self.assertTrue(R.render_hold(td, speaker, "LIVE", text, counts))
        return [Image.open(os.path.join(td, f"{i:04d}.ppm")).convert("RGB") for i in range(len(counts))]

    def test_one_card_per_step_same_size_and_only_growing(self):
        counts = [4, 5, 6, 10, 20, len(TEXT)]
        cards = self.render(TEXT, counts)
        self.assertEqual(len(cards), len(counts))
        self.assertTrue(all(c.size == (R.CARD_W, R.CARD_H) for c in cards))
        sizes = [lit(c) for c in cards]
        self.assertEqual(sizes, sorted(sizes))
        self.assertTrue(all(a < b for a, b in zip(sizes, sizes[1:])), sizes)

    def test_nothing_is_erased_or_moved_when_a_character_is_added(self):
        cards = self.render(TEXT, [ZH_AT, ZH_AT + 1, ZH_AT + 2, len(TEXT)])
        for before, after in zip(cards, cards[1:]):
            pb, pa = before.load(), after.load()
            for y in range(R.HOLD_Y, R.CARD_H):
                for x in range(R.CARD_W):
                    if max(pb[x, y]) > 200:
                        self.assertGreater(max(pa[x, y]), 100, (x, y))  # 前に出ていた字の画素は残る

    def test_chinese_character_is_red_with_gold_edge_only_once_shown(self):
        before, after = self.render(TEXT, [ZH_AT, ZH_AT + 1])
        self.assertEqual(colour_counts(before), (0, 0))
        red, gold = colour_counts(after)
        self.assertGreater(red, 50)
        self.assertGreater(gold, 30)

    def test_header_is_the_usual_speaker_card(self):
        card = self.render("这个ええやろ", [1])[0]
        ref = os.path.join(tempfile.mkdtemp(prefix="zh_hold_ref_"), "ref.ppm")
        self.assertTrue(R.render_with_pillow("ぬくみ", "", "LIVE", ref, "", True))
        a, b = card.load(), Image.open(ref).convert("RGB").load()
        for y in range(R.HOLD_Y):
            for x in range(R.CARD_W):
                self.assertEqual(a[x, y], b[x, y])

    def test_short_text_is_one_centred_row_like_a_flash_phrase(self):
        card = self.render("这个ええ", [4])[0]
        px = card.load()
        xs = [x for y in range(R.HOLD_Y, R.HOLD_Y + 40) for x in range(R.CARD_W) if max(px[x, y]) > 200]
        self.assertTrue(xs)
        self.assertAlmostEqual((min(xs) + max(xs)) / 2, R.CARD_W / 2, delta=24)

    def test_no_length_is_cut_off_at_the_bottom_and_very_long_text_scrolls_the_oldest_row(self):
        for n in (1, 7, 10, 14, 20, 30, 45, 60, 70, 80):
            text = ("这个ええやろ、" * 12)[:n]
            card = self.render(text, [n])[0]
            px = card.load()
            for y in range(R.CARD_H - 2, R.CARD_H):
                self.assertFalse(any(max(px[x, y]) > 200 for x in range(R.CARD_W)), (n, y))
            self.assertGreater(lit(card), 0)

    def test_counts_are_clamped(self):
        cards = self.render("这个ええ", [0, 99])
        self.assertEqual(lit(cards[0]), 0)
        self.assertGreater(lit(cards[1]), 0)


class HoldFallbackTest(unittest.TestCase):
    def test_without_pillow_it_declines_so_the_usual_phrases_stay(self):
        saved = {k: sys.modules.get(k) for k in ("PIL", "PIL.Image")}
        sys.modules["PIL"] = None  # import PIL → ImportError
        try:
            with tempfile.TemporaryDirectory() as td:
                self.assertFalse(R.render_hold(td, "ぬくみ", "LIVE", "这个ええ", [1]))
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v

    def test_cli_exit_code_is_3_when_it_cannot_render(self):
        with tempfile.TemporaryDirectory() as td:
            r = subprocess.run([sys.executable, os.path.join(os.path.dirname(R.__file__), "render_sub_pgm.py"),
                                "--hold", td, "ぬくみ", "LIVE", ""], capture_output=True)
            self.assertEqual(r.returncode, 3)  # 空の字幕は描かない


if __name__ == "__main__":
    unittest.main()
