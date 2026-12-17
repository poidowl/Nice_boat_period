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
        sys_p, user = tp.build_prompt(20, ["ガチャガチャ"], [], "最新テクノロジー")
        self.assertIn("最新テクノロジー", user)
        self.assertIn("プチ修羅場", sys_p + user)

    def test_all_manzai_loop_topics_pass_format_and_prompt_hygiene(self):
        import manzai_loop as ml
        import manzai_repo_dig as rd
        import manzai_selfportrait as sp
        self.assertIn("閉まらん自動ドア", ml.TOPICS)
        self.assertIn("熱すぎるたこ焼き", ml.TOPICS)
        for t in ml.TOPICS:
            self.assertIsNone(tp.format_reason(t), f"bad topic format: {t} -> {tp.format_reason(t)}")
            self.assertTrue(rd.is_prompt_hygiene_clean(t), f"hygiene hit in topic: {t}")
        free_sys = sp.choose_system("maru3", [])
        self.assertIn("65-80%", free_sys)
        self.assertIn("65-80%", sp.TASK_FREE)


if __name__ == "__main__":
    unittest.main()
