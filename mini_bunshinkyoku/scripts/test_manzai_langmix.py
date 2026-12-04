"""言語混じり（中国語・英字の行を流す、マシン別の数、銅鑼とパンダの位置）のテスト。

    python3 -m unittest test_manzai_langmix     # 外部への通信なし
"""
from __future__ import annotations

import json
import time
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import test_manzai as T  # noqa: E402  （MockLlama / FakeAir と、お題生成オフの設定を借りる）
import manzai_guard as guard  # noqa: E402
import manzai_loop as L  # noqa: E402

ZH_LINE = "ワシの冷蔵庫は这个ええやろ"
LATIN_LINE = "ワシの名前が already 載っとるがな"


class GuardTest(unittest.TestCase):
    def test_zh_span_finds_first_and_last_chinese_char(self):
        self.assertEqual(guard.zh_span(ZH_LINE), (7, 9))
        self.assertEqual(guard.zh_span("満足やな、顶上やで"), (5, 6))  # JIS 外の1文字
        self.assertEqual(guard.zh_span("ほな我们いこか"), (2, 4))  # 簡体字の表
        self.assertEqual(guard.zh_span("それ可以やろ"), (2, 4))  # 中国語の言い回し（字は JIS 内）
        self.assertEqual(guard.zh_span("ワシ사랑やで"), (2, 4))  # ハングル
        self.assertIsNone(guard.zh_span("ワシの冷蔵庫は歌いだすんや"))
        self.assertIsNone(guard.zh_span("PCとMacでええ感じや"))
        # has_leak / has_non_jis_kanji と同じ基準
        for s in (ZH_LINE, "満足やな、顶上やで", "それ可以やろ", "ワシの冷蔵庫は歌いだすんや"):
            self.assertEqual(guard.has_zh(s), guard.has_leak(s) or guard.has_non_jis_kanji(s), s)

    def test_allow_mix_lets_chinese_and_latin_through_but_keeps_other_reasons(self):
        self.assertIn(guard.reject_reason(ZH_LINE, [], None), ("lang_leak", "non_jis_kanji"))
        self.assertEqual(guard.reject_reason(LATIN_LINE, [], None), "latin")
        self.assertIsNone(guard.reject_reason(ZH_LINE, [], None, allow_mix=True))
        self.assertIsNone(guard.reject_reason(LATIN_LINE, [], None, allow_mix=True))
        self.assertIsNone(guard.reject_reason("満足やな、顶上やで", [], None, allow_mix=True))
        # 一人称の取り違え・かな無し・繰り返しは今まで通り落とす
        self.assertEqual(guard.reject_reason("ボクは already 寝とるで", [], None, who="maru3", allow_mix=True), "pronoun")
        self.assertEqual(guard.reject_reason("这个我们", [], None, allow_mix=True), "no_kana")
        self.assertEqual(guard.reject_reason(ZH_LINE, [ZH_LINE], None, allow_mix=True), "repeat")

    def test_banned_name_is_always_regenerated(self):
        for name in ("关亡婆", "関亡婆"):
            line = f"ワシは{name}に会うたで"
            self.assertEqual(guard.reject_reason(line, [], None, allow_mix=True), "banned_name")
            self.assertEqual(guard.reject_reason(line, [], None), "banned_name")


class ShowLangMixTest(unittest.TestCase):
    def _run(self, mac_lines, *extra, env=None, off_file=False):
        robo = T.MockLlama([], T.DECISION, 28.0)
        maru = T.MockLlama([], T.DECISION, 42.0)
        maru.by_char["Mac"] = list(mac_lines)
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        work = Path(d.name)
        if off_file:
            (work / "manzai_langmix.off").write_text("", encoding="utf-8")
        old = {k: os.environ.get(k) for k in (env or {})}
        os.environ.update(env or {})
        air = T.FakeAir(work)
        air.start()
        try:
            a = L.build_args(["--work", str(work), "--robo-url", robo.url, "--maru3-url", maru.url,
                              "--no-mc", "--no-detect-model", "--ahead", "1", "--air-timeout", "5",
                              "--retries", "1", *extra])
            L.apply_cast(a)
            show = L.Show(a)
            for _ in range(len(mac_lines)):
                show.air_llm("maru3", "boke", "冷蔵庫")

            t0 = time.monotonic()
            while show.spool.pending() and time.monotonic() - t0 < 3:
                time.sleep(0.05)
        finally:
            air.stop = True
            air.join(2)
            robo.close()
            maru.close()
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        log = [json.loads(x) for x in show.log_path.read_text(encoding="utf-8").splitlines()]
        return show, work, air, log

    def test_mixed_lines_air_with_gong_position_and_counts_per_machine(self):
        show, work, air, log = self._run([ZH_LINE, LATIN_LINE, "ワシの冷蔵庫は歌いだすんや"])
        llm = [o for o in air.seen if o["kind"] == "llm"]
        texts = [o["text"].split("｜")[0] for o in llm]
        self.assertIn(ZH_LINE, texts)
        self.assertIn(LATIN_LINE, texts)
        zh = next(o for o in llm if o["text"].startswith(ZH_LINE))
        self.assertAlmostEqual(zh["zh_start"], 7 / len(ZH_LINE), places=3)
        self.assertAlmostEqual(zh["zh_end"], 9 / len(ZH_LINE), places=3)
        for o in llm:
            if not o["text"].startswith(ZH_LINE):
                self.assertNotIn("zh_start", o)  # 英字だけの行は銅鑼なし
        stats = json.loads((work / L.LANG_STATS_NAME).read_text(encoding="utf-8"))
        self.assertEqual(stats["machines"]["Mac"], {"lines": 3, "latin": 1, "zh": 1})
        self.assertNotIn("PC", stats["machines"])
        mix = [e for e in log if e["ev"] == "lang_mix"]
        self.assertEqual(len(mix), 2)
        self.assertTrue(all(e["machine"] == "Mac" for e in mix))
        self.assertFalse([e for e in log if e["ev"] == "reject"])
        self.assertFalse(list(work.glob("*.tmp")))

    def test_standin_lines_count_for_the_machine_that_wrote_them(self):
        robo = T.MockLlama([], T.DECISION, 28.0)
        robo.by_char["PC"] = [ZH_LINE.replace("ワシ", "ボク")]
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        work = Path(d.name)
        air = T.FakeAir(work)
        air.start()
        try:
            a = L.build_args(["--work", str(work), "--robo-url", robo.url, "--maru3-url", "http://127.0.0.1:9/v1",
                              "--no-mc", "--no-detect-model", "--ahead", "1", "--air-timeout", "5"])
            L.apply_cast(a)
            show = L.Show(a)
            show.down.add("maru3")  # Mac が落ちて PC が代役
            r = show.gen_line("robo", "boke", "冷蔵庫")
            self.assertIsNotNone(r)
            show.note_lang(r["brain"].label, r["text"])
        finally:
            air.stop = True
            air.join(2)
            robo.close()
        stats = json.loads((work / L.LANG_STATS_NAME).read_text(encoding="utf-8"))
        self.assertEqual(stats["machines"]["PC"]["zh"], 1)

    def test_off_switches_restore_regeneration(self):
        for kw in ({"off_file": True}, {"env": {"MANZAI_LANG_MIX": "0"}}, {"extra": ("--no-lang-mix",)}):
            with self.subTest(kw=kw):
                show, work, air, log = self._run([ZH_LINE, ZH_LINE, ZH_LINE, ZH_LINE], *kw.get("extra", ()),
                                                 env=kw.get("env"), off_file=kw.get("off_file", False))
                self.assertFalse(show.lang_mix_on())
                llm = [o for o in air.seen if o["kind"] == "llm"]
                self.assertFalse([o for o in llm if ZH_LINE in o["text"]])
                self.assertTrue([e for e in log if e["ev"] == "reject" and e["why"] in ("lang_leak", "non_jis_kanji")])
                self.assertFalse([o for o in llm if "zh_start" in o])

    def test_spool_keeps_only_numeric_zh_fields(self):
        with tempfile.TemporaryDirectory() as d:
            sp = L.Spool(Path(d))
            seq = sp.write(1, "Mac", ZH_LINE, "llm", "x", "t", "maru3",
                           {"zh_start": 0.4, "zh_end": 1.7, "zh_text": "这个", "voice_rate": 1.0})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(obj["zh_start"], 0.4)
            self.assertEqual(obj["zh_end"], 1.0)
            self.assertNotIn("zh_text", obj)
            seq = sp.write(1, "Mac", ZH_LINE, "llm", "x", "t", "maru3", {"zh_start": "0.4", "zh_end": True})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertNotIn("zh_start", obj)
            self.assertNotIn("zh_end", obj)


if __name__ == "__main__":
    unittest.main()
