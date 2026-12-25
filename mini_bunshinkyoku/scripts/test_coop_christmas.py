"""coop_christmas.py のユニットテスト（テーマ分類・frame.bin キャプチャ・被り時の mini 降格）。"""
from __future__ import annotations

import os
import struct
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import coop_christmas as cx  # noqa: E402


def _write_fake_frame_bin(work: Path, color: tuple[int, int, int], version: int = 2, gen: int = 3) -> None:
    bdir = work / "browser_src"
    bdir.mkdir(parents=True, exist_ok=True)
    plane = bytes(color) * (cx.CARD_W * cx.CARD_H)
    hdr = struct.pack("<4sIQIIQ", cx.FRAME_MAGIC, version, gen, cx.CARD_W, cx.CARD_H, 1798160000000)
    if version == 2:
        other = bytes((10, 10, 10)) * (cx.CARD_W * cx.CARD_H)
        payload = (other + plane) if (gen & 1) == 1 else (plane + other)
    else:
        payload = plane
    (bdir / "frame.bin").write_bytes(hdr + payload)


class CoopChristmasTest(unittest.TestCase):
    def test_theme_classification_matches_ja_and_en(self):
        self.assertEqual(cx.classify_ornament_theme(title_ja="サンタ大暴れ"), "santa")
        self.assertEqual(cx.classify_ornament_theme(theme="Glowing Christmas Tree"), "tree")
        self.assertEqual(cx.classify_ornament_theme(goal="cute snowman with scarf"), "snowman")
        self.assertEqual(cx.classify_ornament_theme(title_ja="黄金のジングルベル"), "bell")
        self.assertEqual(cx.classify_ornament_theme(theme="Holly Wreath"), "wreath")

    def test_words_and_main_subject(self):
        self.assertNotEqual(cx.classify_ornament_theme(goal="Create whatever"), "hat")
        self.assertEqual(cx.classify_ornament_theme(theme="Santa Sleigh Stardust"), "sleigh")
        self.assertEqual(cx.classify_ornament_theme(theme="Santa Hat"), "hat")
        self.assertEqual(cx.classify_ornament_theme(theme="Hats"), "hat")
        self.assertEqual(cx.classify_ornament_theme(theme="Golden bells", goal="on a tree"), "bell")

    def test_duo_ornaments_yield_back_to_fixed_theme(self):
        import manzai_coop as cp
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            (work / "coop_special.json").write_text('{"theme":"free","goal":"create","duo_ornaments":true}')
            self.assertIsNone(cp.load_special(work))
            (work / "christmas_decor.off").touch()
            self.assertEqual(cp.load_special(work)["theme"], "free")

    def test_duplicate_theme_promotes_new_and_demotes_old_to_mini(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            # 1st piece: Santa (red)
            _write_fake_frame_bin(work, (220, 40, 50), version=2, gen=1)
            r1 = cx.record_completed_ornament(work, {"theme": "Jolly Santa", "title_ja": "サンタ1号"}, 1)
            self.assertIsNotNone(r1)
            self.assertEqual(r1["demoted"], 0)
            self.assertEqual(r1["featured_count"], 1)
            self.assertEqual(r1["mini_count"], 0)

            # 2nd piece: Christmas Tree (green)
            _write_fake_frame_bin(work, (40, 180, 70), version=2, gen=2)
            r2 = cx.record_completed_ornament(work, {"theme": "Christmas Tree", "title_ja": "ツリー1号"}, 2)
            self.assertEqual(r2["demoted"], 0)
            self.assertEqual(r2["featured_count"], 2)
            self.assertEqual(r2["mini_count"], 0)

            # 3rd piece: Santa AGAIN (bright gold-red) -> old Santa must move to mini!
            _write_fake_frame_bin(work, (250, 190, 60), version=1, gen=3)
            r3 = cx.record_completed_ornament(work, {"theme": "Turbo Santa Claus", "title_ja": "サンタ2号"}, 3)
            self.assertEqual(r3["demoted"], 1)
            self.assertEqual(r3["featured_count"], 2)
            self.assertEqual(r3["mini_count"], 1)

            man = cx.load_manifest(work)
            items = man["items"]
            self.assertEqual(len(items), 3)
            self.assertEqual(items[0]["tier"], "mini")
            self.assertEqual(items[0]["label"], "サンタ1号")
            self.assertEqual(items[1]["tier"], "featured")
            self.assertEqual(items[1]["label"], "ツリー1号")
            self.assertEqual(items[2]["tier"], "featured")
            self.assertEqual(items[2]["label"], "サンタ2号")

            # Verify RGB thumbnail file size matches THUMB_W * THUMB_H * 3
            thumb_bytes = (cx.ornaments_dir(work) / items[2]["file"]).read_bytes()
            self.assertEqual(len(thumb_bytes), cx.THUMB_W * cx.THUMB_H * 3)
            self.assertEqual(tuple(thumb_bytes[:3]), (250, 190, 60))

    def test_off_file_disables_christmas_mode(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            self.assertTrue(cx.christmas_ornament_mode(work))
            (work / "christmas_decor.off").write_text("", encoding="utf-8")
            self.assertFalse(cx.christmas_ornament_mode(work))


if __name__ == "__main__":
    unittest.main()
