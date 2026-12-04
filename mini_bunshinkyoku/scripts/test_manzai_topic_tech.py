import random
import re
import unittest

import manzai_topics as tp


class TechHintTest(unittest.TestCase):
    def test_tech_hints_have_no_latin_or_digits(self):
        for h in tp.TECH_HINTS:
            self.assertIsNone(re.search(r"[A-Za-z0-9Ａ-Ｚａ-ｚ０-９]", h), h)

    def test_pick_hint_mixes_tech_about_half(self):
        rng = random.Random(1)
        picks = [tp.pick_hint(rng) for _ in range(2000)]
        tech = sum(1 for p in picks if p in tp.TECH_HINTS)
        self.assertTrue(800 < tech < 1200, tech)
        self.assertTrue(all(p in tp.TECH_HINTS or p in tp.CATEGORY_HINTS for p in picks))

    def test_rate_zero_and_one(self):
        rng = random.Random(2)
        self.assertTrue(all(tp.pick_hint(rng, 0.0) in tp.CATEGORY_HINTS for _ in range(200)))
        self.assertTrue(all(tp.pick_hint(rng, 1.0) in tp.TECH_HINTS for _ in range(200)))

    def test_hint_reaches_prompt(self):
        _, user = tp.build_prompt(20, ["ガチャガチャ"], [], "最新テクノロジー")
        self.assertIn("最新テクノロジー", user)


if __name__ == "__main__":
    unittest.main()
