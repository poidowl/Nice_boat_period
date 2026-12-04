#!/usr/bin/env python3
"""伏字の ■ は伏せた言葉の文字数に合わせる（描画と折り返し）。"""
from __future__ import annotations

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import render_sub_pgm as R

try:
    from PIL import Image, ImageFont
    _font = next((p for p in R.FONT_CANDIDATES if os.path.exists(p)), None)
    HAVE_FONT = _font is not None
except Exception:  # noqa: BLE001
    HAVE_FONT = False
    _font = None


class WrapKeepsMaskTogetherTest(unittest.TestCase):
    def test_a_run_of_squares_is_not_split_across_rows(self):
        # 14 字で折り返すとき、行末にかかった 5 つの ■ は次の行へ一塊で送る。
        rows = R.wrap_jp("abcdefghij■■■■■おわり", 14, 4)
        joined = "".join(ch for row in rows for ch in row if ch == "■")
        self.assertEqual(joined, "■■■■■")
        self.assertTrue(any("■■■■■" in row for row in rows))
        # どの行の中でも ■ の並びが途切れない
        for row in rows:
            compact = "".join(ch for ch in row if ch == "■" or True)
            if "■" in row:
                start, end = row.find("■"), row.rfind("■")
                self.assertEqual(row[start:end + 1], "■" * (end - start + 1))


class RenderMaskWidthTest(unittest.TestCase):
    @unittest.skipUnless(HAVE_FONT, "Pillow と CJK フォントが要る")
    def test_gold_box_grows_with_the_number_of_squares(self):
        def box_width(n: int) -> int:
            td = tempfile.mkdtemp(prefix="beep_mask_")
            out = os.path.join(td, f"{n}.ppm")
            text = "それ、" + ("■" * n) + "やで"
            self.assertTrue(R.render_with_pillow("ぬくみ", text, "BEEP", out, "", False))
            im = Image.open(out)
            # 金色の縁 (251, 191, 36) の左右端
            gold = []
            for y in range(im.size[1]):
                for x in range(im.size[0]):
                    if im.getpixel((x, y))[:3] == (251, 191, 36):
                        gold.append(x)
            self.assertTrue(gold, n)
            return max(gold) - min(gold)

        w1, w3, w5 = box_width(1), box_width(3), box_width(5)
        self.assertGreater(w3, w1)
        self.assertGreater(w5, w3)
        # だいたい文字幅に比例（箱の左右の余白は同じ）
        self.assertAlmostEqual((w5 - w1) / (w3 - w1), 2.0, delta=0.35)


if __name__ == "__main__":
    unittest.main()
