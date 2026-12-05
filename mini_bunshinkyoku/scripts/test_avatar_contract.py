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
        """avatar.rs 開口オーバーレイの口の位置は SPEC の口と同じ（Mac 96,94,48,5 / PC 74,148,56,6）。"""
        def mouth(key, fill):
            for tag, a in sp.REF[key]:
                if tag == "rect" and a.get("fill", "").upper() == fill:
                    return int(a["x"]), int(a["y"]), int(a["width"]), int(a["height"])
            self.fail(f"no {fill} rect in {key}")
        self.assertEqual(mouth("maru3", "#C8CED6"), (96, 94, 48, 5))
        self.assertEqual(mouth("robo", "#FACC15"), (74, 148, 56, 6))
        av = (SRC / "avatar.rs").read_text(encoding="utf-8")
        self.assertIn("mouth: (96.0, 94.0, 48.0, 5.0)", av)
        self.assertIn("mouth: (74.0, 148.0, 56.0, 6.0)", av)
        self.assertTrue(re.search(r"AVATAR_TRANSFORM", av) and "avatar.off" in (SRC / "main.rs").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
