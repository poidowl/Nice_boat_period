"""中国語の字を鳴らしたフレーズ以降を残して1文字ずつ出す字幕（render_sub_pgm.py --hold）のテスト。

    python3 -m unittest test_zh_sub_hold     # 外部への通信なし。Pillow と CJK フォントが無い環境では飛ばす
"""
from __future__ import annotations

import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib
from unittest import mock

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


def tiny_png(path, w=R.CARD_W, h=R.CARD_H, shade=0):
    """標準ライブラリだけで書く単色の PNG（JXA が書く PNG の代わり）。"""
    raw = b"".join(b"\x00" + bytes([shade, shade, shade]) * w for _ in range(h))

    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


HARNESS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "test_jxa_hold_harness.js")
LONG = "角行って顶上の動きする駒やんか、ほんまに分からんわ、もうええわ"


def run_jxa_under_node(speaker, state, text, counts):
    td = tempfile.mkdtemp(prefix="jxa_hold_")
    script = os.path.join(td, "hold.js")
    with open(script, "w", encoding="utf-8") as f:
        f.write(R.JXA_HOLD)
    out = subprocess.check_output(["node", HARNESS, script, speaker, state, R.mark_zh(text), "/out", ",".join(map(str, counts))])
    shutil.rmtree(td, ignore_errors=True)
    return json.loads(out)


@unittest.skipUnless(shutil.which("node"), "node が無い")
class JxaHoldScriptTest(unittest.TestCase):
    """Mac の AppKit を偽物に差し替えて JXA を node で走らせる。実機（M1）では未確認。"""

    def test_script_has_valid_javascript_syntax(self):
        td = tempfile.mkdtemp(prefix="jxa_syntax_")
        self.addCleanup(lambda: shutil.rmtree(td, ignore_errors=True))
        path = os.path.join(td, "hold.js")
        with open(path, "w", encoding="utf-8") as f:
            f.write(R.JXA_HOLD)
        subprocess.run(["node", "--check", path], check=True)

    def test_one_png_per_step_named_in_order(self):
        ev = run_jxa_under_node("ぬくみ", "LIVE", LONG, [4, 5, 10, 31])
        self.assertEqual([e["file"] for e in ev], [f"/out/{i:04d}.png" for i in range(4)])
        self.assertTrue(all(e["size"] == [R.CARD_W, R.CARD_H] for e in ev))

    def test_every_card_has_the_usual_header_and_only_grows(self):
        ev = run_jxa_under_node("ロボアンカ", "LIVE", LONG, [4, 5, 6, 12, 31])
        for e in ev:
            head = e["draws"][0]
            self.assertEqual((head["text"], head["y"], head["size"]), ("ロボアンカ  [LIVE]", 108, 22))
        body = [[d for d in e["draws"][1:]] for e in ev]
        self.assertTrue(all(len(a) < len(b) for a, b in zip(body, body[1:])))

    def test_characters_never_move_between_cards(self):
        ev = run_jxa_under_node("ぬくみ", "LIVE", LONG, [4, 5, 6, 12, 20, 31])
        pos = {}
        for e in ev:
            seen = {}
            for d in e["draws"][1:]:
                seen.setdefault((d["text"], round(d["x"], 3), round(d["y"], 3)), 0)
            for k in seen:
                pos.setdefault(k, 0)
            # 前のカードで描いた字は、同じ場所にそのまま描かれる
            for k in pos:
                if pos[k]:
                    self.assertIn(k, seen)
            for k in seen:
                pos[k] = 1

    def test_chinese_character_is_gold_edged_red_and_only_after_it_is_shown(self):
        ev = run_jxa_under_node("ぬくみ", "LIVE", LONG, [4, 5])
        reds = lambda e: [d for d in e["draws"] if d["text"] == "顶"]
        self.assertEqual(reds(ev[0]), [])
        draws = reds(ev[1])
        self.assertEqual(len(draws), 9)  # 金を8方向 + 赤
        self.assertEqual(draws[-1]["color"], {"r": 1.0, "g": 0.19, "b": 0.19})
        self.assertTrue(all(d["color"] == {"r": 1.0, "g": 0.8, "b": 0.25} for d in draws[:8]))

    def test_rows_fit_the_card_and_short_text_is_one_big_centred_row(self):
        for n in (1, 7, 14, 30, 45, 60):
            text = ("这个ええやろ、" * 10)[:n]
            ev = run_jxa_under_node("ぬくみ", "LIVE", text, [n])
            for d in ev[0]["draws"][1:]:
                self.assertGreaterEqual(d["y"], 0, n)  # 下の端からはみ出さない
                self.assertLessEqual(d["y"] + d["size"], R.CARD_H - R.HOLD_Y + 2 * R.ZH_STROKE + 1, n)
        short = run_jxa_under_node("ぬくみ", "LIVE", "这个ええ", [4])[0]["draws"][1:]
        gold = {"r": 1.0, "g": 0.8, "b": 0.25}
        self.assertEqual({d["y"] for d in short if d["color"] != gold}, {R.CARD_H - R.HOLD_Y - 1.2 * short[0]["size"] - 0.0})
        xs = [d["x"] for d in short]
        self.assertAlmostEqual(min(xs) + (max(xs) + short[-1]["size"] - min(xs)) / 2, R.CARD_W / 2, delta=24)

    def test_counts_are_clamped(self):
        ev = run_jxa_under_node("ぬくみ", "LIVE", "这个ええ", [0, 99])
        self.assertEqual(len(ev[0]["draws"]), 1)       # 0字: 話者の行だけ
        self.assertGreater(len(ev[1]["draws"]), 4)


class JxaHoldPythonSideTest(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.mkdtemp(prefix="jxa_py_")
        self.addCleanup(lambda: shutil.rmtree(self.td, ignore_errors=True))

    def test_osascript_command_carries_marked_text_and_counts(self):
        cmd = R.hold_jxa_command("/o", "ぬくみ", "LIVE", "角行って顶上", [4, 5, 6])
        self.assertEqual(cmd[:4], ["osascript", "-l", "JavaScript", "-e"])
        self.assertIs(cmd[4], R.JXA_HOLD)
        self.assertEqual(cmd[5:], ["ぬくみ", "LIVE", "角行って" + R.ZH_MARK_ON + "顶" + R.ZH_MARK_OFF + "上", "/o", "4,5,6"])

    def test_ffmpeg_converts_every_card_in_one_call(self):
        cmd = R.hold_ppm_command("/o")
        self.assertEqual(cmd[0], "ffmpeg")
        self.assertIn("/o/%04d.png", cmd)
        self.assertEqual(cmd[-1], "/o/%04d.ppm")

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg が無い")
    def test_two_launches_for_any_number_of_cards_and_files_are_named_in_order(self):
        counts = list(range(1, 31))
        calls = []

        def fake_run(cmd, check=True):
            calls.append(cmd[0])
            if cmd[0] == "osascript":  # JXA が書く PNG の代わり
                for i in range(len(counts)):
                    tiny_png(os.path.join(self.td, f"{i:04d}.png"), shade=i * 8)
                return None
            return subprocess.run(cmd, check=check)

        with mock.patch.object(R, "ON_MAC", True):
            self.assertTrue(R.render_hold_jxa(self.td, "ぬくみ", "LIVE", "这" * 40, counts, run=fake_run))
        self.assertEqual(calls, ["osascript", "ffmpeg"])
        for i in range(len(counts)):
            with open(os.path.join(self.td, f"{i:04d}.ppm"), "rb") as f:
                head = f.read(15)
            self.assertTrue(head.startswith(f"P6\n{R.CARD_W} {R.CARD_H}\n255\n".encode()), (i, head))
            self.assertFalse(os.path.exists(os.path.join(self.td, f"{i:04d}.png")))
        self.assertFalse(os.path.exists(os.path.join(self.td, f"{len(counts):04d}.ppm")))

    def test_failures_return_false_so_the_usual_phrases_stay(self):
        def osascript_fails(cmd, check=True):
            raise subprocess.CalledProcessError(1, cmd)

        def missing(cmd, check=True):
            raise FileNotFoundError(cmd[0])

        def writes_nothing(cmd, check=True):
            return None  # osascript も ffmpeg も「成功」だが、カードが出来ていない

        with mock.patch.object(R, "ON_MAC", True):
            for run in (osascript_fails, missing, writes_nothing):
                self.assertFalse(R.render_hold_jxa(self.td, "ぬくみ", "LIVE", "这个", [1, 2], run=run), run.__name__)

    def test_not_on_a_mac_it_never_launches_anything(self):
        def boom(cmd, check=True):
            raise AssertionError("launched " + cmd[0])

        with mock.patch.object(R, "ON_MAC", False):
            self.assertFalse(R.render_hold_jxa(self.td, "ぬくみ", "LIVE", "这个", [1], run=boom))

    @unittest.skipUnless(HAVE_FONT, "Pillow と CJK フォントが要る")
    def test_mac_falls_back_to_pillow_only_when_jxa_fails(self):
        with mock.patch.object(R, "ON_MAC", True), mock.patch.object(R, "render_hold_jxa", return_value=False) as jxa, \
                mock.patch.object(R, "render_hold_pillow", return_value=True) as pil:
            self.assertTrue(R.render_hold(self.td, "ぬくみ", "LIVE", "这个", [1]))
            jxa.assert_called_once()
            pil.assert_called_once()
        with mock.patch.object(R, "ON_MAC", True), mock.patch.object(R, "render_hold_jxa", return_value=True), \
                mock.patch.object(R, "render_hold_pillow") as pil:
            self.assertTrue(R.render_hold(self.td, "ぬくみ", "LIVE", "这个", [1]))
            pil.assert_not_called()  # JXA で描けたら Pillow は探さない
        with mock.patch.object(R, "ON_MAC", False), mock.patch.object(R, "render_hold_jxa") as jxa:
            self.assertTrue(R.render_hold(self.td, "ぬくみ", "LIVE", "这个", [1]))
            jxa.assert_not_called()


class CardOrderTest(unittest.TestCase):
    def render_card_with(self, on_mac, jxa_result):
        out = os.path.join(tempfile.mkdtemp(prefix="order_"), "c.ppm")
        self.addCleanup(lambda: shutil.rmtree(os.path.dirname(out), ignore_errors=True))
        with mock.patch.object(R, "ON_MAC", on_mac), \
                mock.patch.object(R, "render_with_macos_jxa", side_effect=jxa_result if isinstance(jxa_result, Exception) else None, return_value=jxa_result if not isinstance(jxa_result, Exception) else None) as jxa, \
                mock.patch.object(R, "render_with_pillow", return_value=True) as pil:
            R.render_card("ぬくみ", "あ", "LIVE", out)
        return jxa, pil, out

    def test_on_a_mac_pillow_is_never_looked_for_while_jxa_works(self):
        jxa, pil, _ = self.render_card_with(True, True)
        jxa.assert_called_once()
        pil.assert_not_called()

    def test_on_a_mac_pillow_is_only_tried_after_jxa_fails(self):
        for failure in (False, subprocess.CalledProcessError(1, "osascript"), FileNotFoundError("osascript")):
            jxa, pil, _ = self.render_card_with(True, failure)
            jxa.assert_called_once()
            pil.assert_called_once()

    def test_off_a_mac_pillow_goes_first_and_jxa_is_not_called(self):
        jxa, pil, _ = self.render_card_with(False, True)
        pil.assert_called_once()
        jxa.assert_not_called()

    def test_blank_card_when_nothing_can_draw(self):
        out = os.path.join(tempfile.mkdtemp(prefix="order_"), "c.ppm")
        self.addCleanup(lambda: shutil.rmtree(os.path.dirname(out), ignore_errors=True))
        with mock.patch.object(R, "ON_MAC", True), mock.patch.object(R, "render_with_macos_jxa", return_value=False), \
                mock.patch.object(R, "render_with_pillow", return_value=False):
            R.render_card("ぬくみ", "あ", "LIVE", out)
        self.assertEqual(os.path.getsize(out), len(f"P6\n{R.CARD_W} {R.CARD_H}\n255\n") + R.CARD_W * R.CARD_H * 3)


if __name__ == "__main__":
    unittest.main()
