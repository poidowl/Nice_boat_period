"""T-45 レイアウト: Rust が頼っているスイッチと寸法の約束。外部への通信なし。

    python3 -m unittest test_layout_contract
"""
from __future__ import annotations

import os
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent / "src"
MAIN = SRC / "main.rs"


class LayoutContract(unittest.TestCase):
    def test_off_switch_is_wired_like_the_others(self):
        main = MAIN.read_text(encoding="utf-8")
        self.assertIn('mc_popup.off', main)
        layout = (SRC / "layout.rs").read_text(encoding="utf-8")
        self.assertIn("MC_POPUP", layout)
        self.assertIn("STAY_MS: u32 = 1_000", layout)
        self.assertIn("RISE_MS: u32 = 360", layout)
        self.assertIn("FALL_MS: u32 = 360", layout)
        self.assertIn("HOLD_MS: u32 = 300", layout)
        self.assertIn("CAPTION_ABOVE", layout)

    def test_caption_offset_matches_today(self):
        outfit = (SRC / "nukumi_outfit.rs").read_text(encoding="utf-8")
        rust = (SRC / "rust_nukumi.rs").read_text(encoding="utf-8")
        self.assertIn("pub const LABEL_Y: i32 = 72", outfit)
        self.assertIn("pub const BOX_Y: i32 = 150", rust)
        self.assertEqual(150 - 72, 78)

    def test_subtitles_stay_where_they_are(self):
        stage = (SRC / "stage.rs").read_text(encoding="utf-8")
        self.assertIn("pub const EN_FLASH_Y: i32 = 56", stage)
        self.assertIn("fill_rect(buf, card_x, 526, card_w, 152", stage)
        self.assertIn("pub const CB_LINEUP_Y: i32 = 478", stage)


if __name__ == "__main__":
    unittest.main()
