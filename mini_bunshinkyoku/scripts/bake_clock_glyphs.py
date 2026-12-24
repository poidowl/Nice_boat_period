#!/usr/bin/env python3
"""Bake the glyphs of the on-air JST clock into assets/clock_glyphs.hex.

The Rust side has no font, so the clock (2026年12月4日（金） 03:24) is drawn from
anti-aliased 8-bit coverage cells. The same table is reused for the quiet
build stamp (`#36 · 5a9ee77`); those extra characters are appended so the
clock's glyph indices stay stable.

Layout of the decoded bytes (the file is their hex text):
  N bytes    advance width in px of each glyph, in GLYPHS order
  N x 576    24x24 coverage cells (row-major), baseline on row 20
Font: Noto Sans CJK JP Bold (SIL OFL). Usage: python3 scripts/bake_clock_glyphs.py [font.ttc]
"""
import os
import sys

from PIL import Image, ImageDraw, ImageFont

# Clock glyphs first (indices 0..20 must stay put). Stamp chars follow.
GLYPHS = "0123456789:年月日火水木金土（）#·abcdef 機械学習素材提供　VOICEXあいえるたん"
CELL = 24
BASELINE = 20
FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else FONT
    font = ImageFont.truetype(path, CELL, index=0)  # index 0 = JP
    advances = bytearray()
    cells = bytearray()
    for ch in GLYPHS:
        if ch == "　":
            adv = CELL
        elif ch == " ":
            adv = 8
        else:
            adv = min(CELL, int(round(font.getlength(ch))) + 1)
        advances.append(adv)
        img = Image.new("L", (CELL, CELL), 0)
        if ch != " ":
            ImageDraw.Draw(img).text((0, BASELINE), ch, font=font, fill=255, anchor="ls")
        cells += img.tobytes()
    out = os.path.join(os.path.dirname(__file__), "..", "assets", "clock_glyphs.hex")
    # Hex text, so the asset survives tools that only move text files.
    with open(out, "w") as f:
        f.write((bytes(advances) + bytes(cells)).hex() + "\n")
    print(out, len(advances) + len(cells), list(zip(GLYPHS, advances)))


if __name__ == "__main__":
    main()
