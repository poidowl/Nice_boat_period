"""T-43 アバター変身: Rust 側（selfportrait.rs / avatar.rs）が頼っている events の約束を固定する。外部への通信なし。

Rust は「相方の絵」を start の subject（"portrait of Mac" / "portrait of PC"）と vb（その体の寸法）で見分け、
end の ok が true のときだけ、その体を絵に変える。ここが変わると変身が黙って効かなくなる。

    python3 -m unittest test_avatar_contract
"""
from __future__ import annotations

import os
import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_selfportrait as sp  # noqa: E402

SRC = Path(__file__).resolve().parent.parent / "src"


class AvatarContract(unittest.TestCase):
    def test_partner_portrait_header_and_canvas_match_what_rust_reads(self):
        for drawer, partner, subject, vb in (("maru3", "robo", "portrait of PC", (200, 330)),
                                             ("robo", "maru3", "portrait of Mac", (240, 210))):
            s = sp.Subject.partner_portrait(drawer)
            self.assertEqual(s.kind, "partner")
            self.assertEqual(s.header_en, subject)
            self.assertEqual(s.viewbox, vb)
            self.assertEqual(sp.WHO[s.spec_key], subject.split()[-1])
            self.assertEqual(sp.WHO[partner], subject.split()[-1])

    def test_self_portrait_header_is_the_revert_marker(self):
        for key in ("maru3", "robo"):
            self.assertEqual(sp.Subject.self_portrait(key).header_en, "self-portrait")

    def test_rust_recognises_exactly_these_strings_and_canvases(self):
        rs = (SRC / "selfportrait.rs").read_text(encoding="utf-8")
        self.assertIn('"portrait of Mac" => Who::Mac', rs)
        self.assertIn('"portrait of PC" => Who::Pc', rs)
        self.assertIn('Some("self-portrait")', rs)
        self.assertIn("Who::Mac => (240, 210)", rs)
        self.assertIn("Who::Pc => (200, 330)", rs)

    def test_end_event_carries_ok_and_is_the_only_trigger(self):
        src = Path(sp.__file__).read_text(encoding="utf-8")
        self.assertRegex(src, r'ev\.put\(t="end", who=WHO\[key\], seg=seg, ok=bool\(stats\.get\("ok"\)\)')

    def test_mouth_canvas_boxes_the_overlay_uses_are_the_specs(self):
        """avatar.rs 開口オーバーレイの口の位置と唇の色は MOUTH_BOX と同じ（Mac 110,98,32,6 / PC 80,120,40,3）。
        PC の箱は SPEC の上唇（#67E8F9 の rect）そのもの、Mac の箱はニヤリ口（#EAF6FF の ellipse）の上に乗る。"""
        self.assertEqual(sp.MOUTH_BOX["maru3"], (110, 102, 32, 6, "#EAF6FF"))
        self.assertEqual(sp.MOUTH_BOX["robo"], (80, 120, 40, 3, "#67E8F9"))
        lip = [a for t, a in sp.REF["robo"] if t == "rect" and a["fill"] == "#67E8F9"]
        self.assertEqual([(a["x"], a["y"], a["width"], a["height"]) for a in lip], [(80, 120, 40, 3)])
        smirk = [a for t, a in sp.REF["maru3"] if t == "ellipse" and a["fill"] == "#EAF6FF" and a.get("transform")]
        self.assertEqual(len(smirk), 1)
        x, y, w, _, _ = sp.MOUTH_BOX["maru3"]
        self.assertTrue(smirk[0]["cx"] - smirk[0]["rx"] <= x and x + w <= smirk[0]["cx"] + smirk[0]["rx"])
        self.assertTrue(abs(y - smirk[0]["cy"]) <= smirk[0]["ry"])
        av = (SRC / "avatar.rs").read_text(encoding="utf-8")
        for key in ("maru3", "robo"):
            x, y, w, h, fill = sp.MOUTH_BOX[key]
            self.assertIn(f"mouth: ({x:.1f}, {y:.1f}, {w:.1f}, {h:.1f})", av)
            r, g, b = fill[1:3], fill[3:5], fill[5:7]
            self.assertIn(f"lip: [0x{r}, 0x{g}, 0x{b}]", av)
        self.assertTrue(re.search(r"AVATAR_TRANSFORM", av) and "avatar.off" in (SRC / "main.rs").read_text(encoding="utf-8"))

if __name__ == "__main__":
    unittest.main()
