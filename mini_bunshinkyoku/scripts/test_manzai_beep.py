"""漫才のピー音の仕込み（manzai_loop の beep nudge / 攻めた芸風 / 温度）のテスト。

    python3 scripts/test_manzai_beep.py
test_manzai.py のモック（MockLlama など）を借りる。別ファイルにしてあるのは、ほかのブランチが
test_manzai.py の末尾に足しても衝突しないようにするため。
"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_guard as guard  # noqa: E402
import manzai_loop as L  # noqa: E402
import manzai_mc as mc  # noqa: E402
from test_manzai import DECISION, MARU_LINES, MEAS, ROBO_LINES, MockLlama  # noqa: E402

L.apply_cast(L.build_args(["--work", tempfile.gettempdir()]))


class BeepRowdyTest(unittest.TestCase):
    """ピー音の言葉を狙わせる仕込み（確率・スイッチ）と、攻めた芸風の指示。"""

    FUSE_RS = Path(__file__).resolve().parent.parent / "src" / "fuse.rs"

    def _show(self, d, *argv):
        a = L.build_args(["--work", d, "--talk-mode", "topic", "--no-detect-model", *argv])
        L.apply_cast(a)
        show = L.Show(a)
        show.meas = MEAS
        return show

    @staticmethod
    def _hira(s):
        return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in s)

    def _hard_ban_stems(self):
        import re
        src = self.FUSE_RS.read_text(encoding="utf-8")
        body = src.split("const HARD_BAN_RULES", 1)[1].split("];", 1)[0]
        return re.findall(r'\("[a-z_]+",\s*"([^"]+)"\)', body)

    def test_defaults_are_unchanged_where_promised(self):
        a = L.build_args(["--work", "/tmp"])
        self.assertEqual(a.temperature, 0.8)  # Brain.chat の既定と同じ＝今までと変わらない
        self.assertEqual(a.beep_rate, 0.3)
        self.assertFalse(a.no_edgy)
        self.assertEqual(L.build_args(["--work", "/tmp", "--temperature", "0.95", "--beep-rate", "5"]).beep_rate, 1.0)
        with self.assertRaises(SystemExit):
            L.build_args(["--work", "/tmp", "--temperature", "3"])

    def test_beep_count_mirrors_fuse_display_side(self):
        self.assertEqual(guard.beep_count("ワシのシノギは回転寿司や"), 1)
        self.assertEqual(guard.beep_count("カチコミで落とし前や"), 2)
        self.assertEqual(guard.beep_count("スジを通す言うたやろ、スジを通すんや"), 2)
        self.assertEqual(guard.beep_count("殴り込みやで"), 1)
        self.assertEqual(guard.beep_count("ワシのぎょくしょうは固いで"), 0)  # わ+しのぎょ… は数えない
        self.assertEqual(guard.beep_count("ワシの玉将は固いで"), 0)
        self.assertEqual(guard.beep_count("わしのぎょくしょう"), 0)  # わ+しのぎょ…（fuse.rs の「ぎょ」除外と同じ）
        self.assertEqual(guard.beep_count("わしのぎりや"), 0)  # わ+しのぎ…（ワシの義理）は数えない
        self.assertEqual(guard.beep_count("ワシのシノギや"), 1)  # ほんまの シノギ は ワシの の後でも数える
        self.assertEqual(guard.beep_count("ふつうの台詞や"), 0)

    def test_prompt_is_unchanged_without_a_nudge_and_has_one_word_with_it(self):
        with tempfile.TemporaryDirectory() as d:
            show = self._show(d)
            plain, _ = show.prompt_for("maru3", "boke", "回転寿司", "")
            self.assertTrue(plain.startswith("You are"))
            self.assertNotIn("今回だけの役作り", plain)
            self.assertIn("gut-busting boke", plain)
            self.assertNotIn("merciless tsukkomi", plain)  # ボケ担当にはボケの煽りだけ
            tsk, _ = show.prompt_for("robo", "tsukkomi", "回転寿司", "")
            self.assertIn("merciless tsukkomi that would make a Showa-era master flinch", tsk)
            self.assertTrue(plain.endswith(L.RULES_EN))
            # ピー音の言葉は英語の生成文には出さず、関西弁への訳しにだけ足す
            nudged, _ = show.prompt_for("maru3", "boke", "回転寿司", "", "落とし前")
            self.assertEqual(nudged, plain)
            self.assertNotIn("落とし前", nudged)
            ja = L.ja_system_for("maru3", "落とし前")
            self.assertEqual(ja.count("「落とし前」"), 5)
            self.assertIn("ENWORD:", ja)
            for w in L.BEEP_WORDS:
                if w != "落とし前":
                    self.assertNotIn(w, ja)

    def test_prompts_have_no_real_names_and_no_hard_ban_stems(self):
        stems = self._hard_ban_stems()
        self.assertGreater(len(stems), 40)
        texts = [L.EDGY_STYLE, *L.EDGY_ROLE.values(), L.EDGY_STYLE_EN, *L.EDGY_ROLE_EN.values(),
                 L.RULES_EN, L.JA_SYSTEM, *(L.beep_nudge_text(w) for w in L.BEEP_WORDS),
                 *(L.beep_enword_nudge(w) for w in L.BEEP_WORDS)]
        for t in texts:
            h = self._hira(t)
            for st in stems:
                self.assertNotIn(st, t)
                self.assertNotIn(self._hira(st), h)
            for name in ("横山", "島田", "やすし", "きよし", "洋助", "紳助"):
                self.assertNotIn(name, t)
        # ピー音の言葉を使わせる文には、狙う1語以外のピー音の言葉は出てこない
        for w in L.BEEP_WORDS:
            t = L.beep_nudge_text(w)
            self.assertEqual(guard.beep_count(t.replace(w, "")), 0)
        self.assertEqual(guard.beep_count(L.EDGY_STYLE + "".join(L.EDGY_ROLE.values())), 0)

    def test_rate_and_switches(self):
        with tempfile.TemporaryDirectory() as d:
            show = self._show(d, "--beep-rate", "1")
            self.assertEqual(show.beep_rate(), 1.0)
            w1 = show.pick_beep_word("maru3")
            self.assertIn(w1, L.BEEP_WORDS)
            for _ in range(20):  # 連続で同じ言葉にならない
                w2 = show.pick_beep_word("robo")
                self.assertNotEqual(w1, w2)
                w1 = w2
            # コメントへの返事の回は狙わない
            self.assertIsNone(show.pick_beep_word("robo", f"{mc.COMMENT_BLOCK_LABEL}\n..."))
            # スイッチ: ファイル / 環境変数 / 確率0
            (Path(d) / "manzai_beep.off").write_text("")
            self.assertEqual(show.beep_rate(), 0.0)
            self.assertIsNone(show.pick_beep_word("robo"))
            (Path(d) / "manzai_beep.off").unlink()
            old = os.environ.get("MANZAI_BEEP_NUDGE")
            os.environ["MANZAI_BEEP_NUDGE"] = "0"
            try:
                self.assertEqual(show.beep_rate(), 0.0)
            finally:
                os.environ.pop("MANZAI_BEEP_NUDGE") if old is None else os.environ.__setitem__("MANZAI_BEEP_NUDGE", old)
            self.assertEqual(self._show(d, "--beep-rate", "0").beep_rate(), 0.0)

    def test_rate_roughly_matches_over_many_turns(self):
        import random as _r
        with tempfile.TemporaryDirectory() as d:
            show = self._show(d)  # 既定 0.3
            _r.seed(7)
            hits = sum(1 for _ in range(2000) if show.pick_beep_word("robo"))
            self.assertTrue(500 < hits < 700, hits)

    def test_edgy_switches(self):
        with tempfile.TemporaryDirectory() as d:
            show = self._show(d)
            self.assertIn("Mac vs PC", show.prompt_for("robo", "boke", "傘", "")[0])
            (Path(d) / "manzai_edgy.off").write_text("")
            off, _ = show.prompt_for("robo", "boke", "傘", "")
            self.assertEqual(off, L.persona_en("robo") + L.mc.identity_line_en("robo", MEAS) + L.ROLE_HINT_EN["boke"] + L.RULES_EN)
            (Path(d) / "manzai_edgy.off").unlink()
            self.assertIn("Mac vs PC", show.prompt_for("robo", "boke", "傘", "")[0])
            self.assertNotIn("Mac vs PC", self._show(d, "--no-edgy").prompt_for("robo", "boke", "傘", "")[0])

    def test_two_beep_words_in_one_line_are_rejected_and_regenerated(self):
        robo = MockLlama(["ボクがカチコミで落とし前や", "ボクのシノギは電卓です"], DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            try:
                a = L.build_args(["--work", d, "--talk-mode", "topic", "--robo-url", robo.url, "--maru3-url", maru.url, "--no-detect-model",
                                  "--beep-rate", "1"])
                L.apply_cast(a)
                show = L.Show(a)
                show.meas = MEAS
                ok = show.air_llm("robo", "boke", "電卓", "")
            finally:
                robo.close()
                maru.close()
            self.assertTrue(ok)
            files = list((Path(d) / "manzai_spool").glob("*.json"))
            obj = json.loads(files[-1].read_text(encoding="utf-8"))
            self.assertEqual(obj["text"].split("｜")[0], "ボクのシノギは電卓です")
            self.assertEqual(obj.get("en_beep"), "calculations")
            log = [json.loads(x) for x in (Path(d) / "manzai_loop.log.jsonl").read_text(encoding="utf-8").splitlines()]
            self.assertTrue(any(e["ev"] == "reject" and e["why"] == "beep_multi" for e in log))
            self.assertTrue(any(e["ev"] == "beep_nudge" and e["who"] == "robo" for e in log))
            # 英語の生成は既定温度 0.8。ピー音の1語は関西弁への訳し（グァン＝maru）にだけ入る
            body = robo.prompts[-1]
            self.assertEqual(body["temperature"], 0.8)
            self.assertEqual(sum(w in body["messages"][0]["content"] for w in L.BEEP_WORDS), 0)
            ja_sys = [p["messages"][0]["content"] for p in maru.prompts if not p.get("stream", True)]
            self.assertTrue(ja_sys)
            self.assertEqual(sum(w in ja_sys[-1] for w in L.BEEP_WORDS), 1)

    def test_temperature_flag_reaches_the_request(self):
        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            try:
                a = L.build_args(["--work", d, "--talk-mode", "topic", "--robo-url", robo.url, "--maru3-url", maru.url, "--no-detect-model",
                                  "--beep-rate", "0", "--temperature", "0.95"])
                L.apply_cast(a)
                show = L.Show(a)
                show.meas = MEAS
                self.assertIsNotNone(show.gen_line("robo", "boke", "傘", ""))
            finally:
                robo.close()
                maru.close()
            self.assertEqual(robo.prompts[-1]["temperature"], 0.95)
            self.assertNotIn("今回だけの役作り", robo.prompts[-1]["messages"][0]["content"])


if __name__ == "__main__":
    unittest.main(verbosity=1)
