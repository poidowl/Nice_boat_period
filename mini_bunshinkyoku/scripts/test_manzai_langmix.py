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
import render_sub_pgm as R  # noqa: E402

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

    def test_zh_flags_marks_every_chinese_char_and_matches_the_span(self):
        line = "ワシ这个ええ顶上やで"
        flags = guard.zh_flags(line)
        self.assertEqual([c for c, f in zip(line, flags) if f], ["这", "个", "顶"])  # 離れた2か所も全部
        self.assertEqual(guard.zh_span(line), (2, 7))  # 銅鑼は最初の字から
        self.assertEqual(guard.zh_flags("ワシの冷蔵庫は歌いだすんや"), [False] * 13)
        self.assertEqual(sum(guard.zh_flags("ほな我们いこか")), 2)
        self.assertEqual(sum(guard.zh_flags("それ可以やろ")), 2)  # 言い回しは2字とも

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

    def test_everyday_japanese_kanji_are_not_detected_as_chinese(self):
        # 会・写・没 は日本語と同じ文字コード。簡体字の表に入れると誤検出する。
        for s in (
            "博覧会かどっちやねん",
            "博覧会開く気やろが",
            "会社",
            "写真",
            "会う",
            "没頭",
            "没収",
            "写す",
        ):
            self.assertIsNone(guard.zh_span(s), s)
            self.assertFalse(guard.has_zh(s), s)
            self.assertFalse(guard.has_leak(s), s)
        # かなのある本番行は再生成にもかからない（漢字だけの短い語は no_kana で別判定）
        for s in ("博覧会かどっちやねん", "博覧会開く気やろが"):
            self.assertIsNone(guard.reject_reason(s, [], None), s)

        # 真の簡体字は今までどおり中国語（铜鑼・赤字・has_zh）。
        # 镜・头・线 は JIS 外。们 は簡体字の表。has_leak は表の字だけ（allow_mix=False の再生成）。
        for s in ("镜", "头", "线", "们"):
            self.assertTrue(guard.has_zh(s), s)
            self.assertIsNotNone(guard.zh_span(s), s)
        self.assertTrue(guard.has_leak("们"))
        for s in ("镜", "头", "线"):
            self.assertTrue(guard.has_non_jis_kanji(s), s)
            self.assertFalse(guard.has_leak(s), s)


class SubtitleRedGoldTest(unittest.TestCase):
    def _render(self, text, big=True):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            out = os.path.join(d, "s.ppm")
            if not R.render_with_pillow("丸三つ", text, "LIVE", out, big=big):
                self.skipTest("Pillow / CJK font not available")
            from PIL import Image
            return Image.open(out).convert("RGB")

    @staticmethod
    def _count(im, rows=(30, 112)):
        px = im.load()
        red = gold = white = 0
        for y in range(*rows):
            for x in range(im.width):
                r, g, b = px[x, y]
                if r > 220 and g < 90 and b < 90:
                    red += 1
                elif r > 220 and 170 < g < 230 and b < 110:
                    gold += 1
                elif min(r, g, b) > 235:
                    white += 1
        return red, gold, white

    def test_chinese_chars_are_red_with_gold_edge_and_japanese_stays_white(self):
        red, gold, white = self._count(self._render("ワシ这个ええやろ"))
        self.assertGreater(red, 150)
        self.assertGreater(gold, 100)
        self.assertGreater(white, 150)
        red, gold, white = self._count(self._render("ワシの冷蔵庫は歌いだすんや"))
        self.assertEqual((red, gold), (0, 0))
        self.assertGreater(white, 150)

    def test_chinese_next_to_a_beep_mask_and_in_wrapped_rows_is_still_marked(self):
        im = self._render("ワシ■■■つけたら顶上や", big=False)
        red, gold, _ = self._count(im, (40, 80))
        self.assertGreater(red, 20)
        self.assertGreater(gold, 20)
        im = self._render("ワシの冷蔵庫はなんでも歌いだすんやで我们も见とる", big=False)
        red, _, _ = self._count(im, (40, 110))
        self.assertGreater(red, 20)

    def test_jxa_markers_wrap_only_the_chinese_runs(self):
        self.assertEqual(R.mark_zh("ワシ这个ええ顶上"),
                         f"ワシ{R.ZH_MARK_ON}这个{R.ZH_MARK_OFF}ええ{R.ZH_MARK_ON}顶{R.ZH_MARK_OFF}上")
        self.assertEqual(R.mark_zh("ワシ사랑やで"),
                         f"ワシ{R.KO_MARK_ON}사랑{R.KO_MARK_OFF}やで")
        self.assertEqual(R.mark_zh("ワシのstewが冷めるで"),
                         f"ワシの{R.EN_MARK_ON}stew{R.EN_MARK_OFF}が冷めるで")
        self.assertEqual(R.mark_zh("ワシприветやで"),
                         f"ワシ{R.RU_MARK_ON}привет{R.RU_MARK_OFF}やで")
        self.assertEqual(R.mark_zh("マジか(ﾟДﾟ)やばい"), "マジか(ﾟДﾟ)やばい")  # 顔文字の単独 Д は無印
        self.assertEqual(R.mark_zh("factcheck.rsのvalidate_manzai_reading()直した"),
                         "factcheck.rsのvalidate_manzai_reading()直した")  # 関数名・ファイル名は無印
        self.assertEqual(R.mark_zh("ふつうの日本語"), "ふつうの日本語")  # 印なし → 今までと同じ描き方
        self.assertEqual(guard.leak_lang("ワシ사랑やで"), "ko")
        self.assertEqual(guard.leak_lang("ワシㅋㅋやで"), "ko")
        self.assertEqual(guard.leak_lang("ワシ这个ええやろ"), "zh")
        self.assertEqual(guard.leak_lang("ワシのstewが冷めるで"), "en")
        self.assertEqual(guard.leak_lang("ワシの冷蔵庫はприветやで"), "ru")
        self.assertEqual(guard.leak_lang("マジか(ﾟДﾟ)やばい"), "")
        self.assertEqual(guard.leak_lang("ふつうの日本語"), "")
        self.assertIn("ぷりびえと", guard.tts_reading("ワシはприветやで", {}))
        self.assertIn("はらしょー", guard.tts_reading("ボクはхорошоだよ", {}))


class ShowLangMixTest(unittest.TestCase):
    def _run(self, mac_lines, *extra, env=None, off_file=False):
        robo = T.MockLlama([], T.DECISION, 28.0)
        maru = T.MockLlama([], T.DECISION, 42.0)
        maru.by_char["Mac"] = list(mac_lines)
        T.JA_POOL["Mac"] = list(mac_lines)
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
            a = L.build_args(["--work", str(work), "--talk-mode", "topic", "--robo-url", robo.url, "--maru3-url", maru.url,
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
        self.assertEqual(zh["leak_lang"], "zh")
        lat = next(o for o in llm if o["text"].startswith(LATIN_LINE))
        self.assertAlmostEqual(lat["zh_start"], 7 / len(LATIN_LINE), places=3)
        self.assertAlmostEqual(lat["zh_end"], 14 / len(LATIN_LINE), places=3)
        self.assertEqual(lat["leak_lang"], "en")  # 一般英単語漏れ（already / stew 等）は自由の女神
        pure_ja = next(o for o in llm if o["text"].startswith("ワシの冷蔵庫は歌いだすんや"))
        self.assertNotIn("zh_start", pure_ja)
        stats = json.loads((work / L.LANG_STATS_NAME).read_text(encoding="utf-8"))
        self.assertEqual(stats["machines"]["Mac"], {"lines": 3, "latin": 1, "zh": 1})
        self.assertNotIn("PC", stats["machines"])
        mix = [e for e in log if e["ev"] == "lang_mix"]
        self.assertEqual(len(mix), 2)
        self.assertTrue(all(e["machine"] == "Mac" for e in mix))
        self.assertFalse([e for e in log if e["ev"] == "reject"])
        self.assertFalse(list(work.glob("*.tmp")))

    def test_hangul_line_emits_ko_leak_lang_for_korean_motif(self):
        ko_line = "ワシの冷蔵庫は사랑やで"
        show, work, air, log = self._run([ko_line])
        llm = [o for o in air.seen if o["kind"] == "llm"]
        ko = next(o for o in llm if o["text"].startswith(ko_line))
        self.assertAlmostEqual(ko["zh_start"], 7 / len(ko_line), places=3)
        self.assertEqual(ko["leak_lang"], "ko")
        stats = json.loads((work / L.LANG_STATS_NAME).read_text(encoding="utf-8"))
        self.assertEqual(stats["machines"]["Mac"]["ko"], 1)
        self.assertEqual(stats["machines"]["Mac"]["zh"], 0)

    def test_cyrillic_line_emits_ru_leak_lang_for_russian_motif_and_transliterates_reading(self):
        ru_line = "ワシの冷蔵庫はприветやで"
        kaomoji_line = "ワシの冷蔵庫(ﾟДﾟ)歌いだすんや"
        show, work, air, log = self._run([ru_line, kaomoji_line])
        llm = [o for o in air.seen if o["kind"] == "llm"]
        ru = next(o for o in llm if o["text"].startswith(ru_line))
        self.assertAlmostEqual(ru["zh_start"], 7 / len(ru_line), places=3)
        self.assertAlmostEqual(ru["zh_end"], 13 / len(ru_line), places=3)
        self.assertEqual(ru["leak_lang"], "ru")
        self.assertIn("ぷりびえと", ru["text"].split("｜")[1])
        kao = next(o for o in llm if o["text"].startswith(kaomoji_line))
        self.assertNotIn("zh_start", kao)
        self.assertNotIn("leak_lang", kao)
        stats = json.loads((work / L.LANG_STATS_NAME).read_text(encoding="utf-8"))
        self.assertEqual(stats["machines"]["Mac"]["ru"], 1)
        self.assertEqual(stats["machines"]["Mac"]["zh"], 0)

    def test_english_prose_leak_stew_emits_en_liberty_while_function_names_do_not(self):
        stew_line = "ワシのシチューや思うたらstew出てきたがな"
        code_line = "ワシがfactcheck.rsのdraw_motifとdrawMotif(buf)直したwww"
        tech_line = "PythonとWebGL2で60fps・0.01W、Genesis Neon 8519dac S8や"
        for clean in (code_line, tech_line, "3ヶ月のWi-FiはXで同時配信", "visualとlogicの2〜12層や"):
            self.assertIsNone(guard.en_span(clean), clean)
            self.assertEqual(guard.leak_lang(clean), "", clean)
        self.assertEqual(guard.en_leak_words(stew_line), ["stew"])
        self.assertEqual(guard.leak_lang(stew_line), "en")

        show, work, air, log = self._run([stew_line, code_line])
        llm = [o for o in air.seen if o["kind"] == "llm"]
        stew_obj = next(o for o in llm if o["text"].startswith(stew_line))
        self.assertAlmostEqual(stew_obj["zh_start"], 12 / len(stew_line), places=3)
        self.assertAlmostEqual(stew_obj["zh_end"], 16 / len(stew_line), places=3)
        self.assertEqual(stew_obj["leak_lang"], "en")
        code_obj = next(o for o in llm if o["text"].startswith(code_line))
        self.assertNotIn("zh_start", code_obj)
        self.assertNotIn("leak_lang", code_obj)

    def test_standin_lines_count_for_the_machine_that_wrote_them(self):
        robo = T.MockLlama([], T.DECISION, 28.0)
        robo.by_char["PC"] = [ZH_LINE.replace("ワシ", "ボク")]
        T.JA_POOL["PC"] = list(robo.by_char["PC"])
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        work = Path(d.name)
        air = T.FakeAir(work)
        air.start()
        try:
            a = L.build_args(["--work", str(work), "--talk-mode", "topic", "--robo-url", robo.url, "--maru3-url", "http://127.0.0.1:9/v1",
                              "--no-mc", "--no-detect-model", "--ahead", "1", "--air-timeout", "5"])
            L.apply_cast(a)
            show = L.Show(a)
            show.down.add("maru3")  # Mac が落ちて、関西弁への訳しも PC が代役
            self.assertTrue(show.air_llm("robo", "boke", "冷蔵庫"))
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
                           {"zh_start": 0.4, "zh_end": 1.7, "zh_text": "这个", "leak_lang": "ko", "voice_rate": 1.0})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(obj["zh_start"], 0.4)
            self.assertEqual(obj["zh_end"], 1.0)
            self.assertEqual(obj["leak_lang"], "ko")
            seq_en = sp.write(1, "Mac", "ワシのstewや", "llm", "x", "t", "maru3",
                              {"zh_start": 0.375, "zh_end": 0.875, "leak_lang": "en"})
            obj_en = json.loads((sp.dir / f"{seq_en:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(obj_en["leak_lang"], "en")
            self.assertNotIn("zh_text", obj)
            seq = sp.write(1, "Mac", ZH_LINE, "llm", "x", "t", "maru3", {"zh_start": "0.4", "zh_end": True, "leak_lang": "fr"})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertNotIn("zh_start", obj)
            self.assertNotIn("zh_end", obj)
            self.assertNotIn("leak_lang", obj)


if __name__ == "__main__":
    unittest.main()
