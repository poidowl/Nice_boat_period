#!/usr/bin/env python3
"""Bake ASCII (U+0020..U+007E) at the CJK visual height for character captions.

The base outfit font (`bake_outfit_glyphs.py`) draws Latin at 14px and Japanese at 20px
in the same 24px cell, so digits and letters sit much shorter than kana. This table is
Noto Sans CJK JP Bold at 24px, baseline 20, so cap-height / digit ink matches katakana
(~18px). Used only for the character spec / tok-s lines and for headings that mix digits
into Japanese; the centre-card English body keeps the original 14px Latin so it still fits.
"""
import os
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"
CELL = 24
BASELINE = 20
SIZE = 24  # cap-height matches kana baked at 20px
FIRST, LAST = 0x20, 0x7E
OUT = os.path.join(HERE, "..", "assets", "rust_nukumi", "outfit_latin_lg.bin")


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else FONT
    font = ImageFont.truetype(path, SIZE, index=0)
    advances = bytearray()
    cells = bytearray()
    for cp in range(FIRST, LAST + 1):
        ch = chr(cp)
        adv = min(CELL, max(1, int(round(font.getlength(ch))) + 1))
        advances.append(adv)
        img = Image.new("L", (CELL, CELL), 0)
        ImageDraw.Draw(img).text((0, BASELINE), ch, font=font, fill=255, anchor="ls")
        raw = img.tobytes()
        peak = max(raw) if raw else 0
        if peak and peak <= 128 and not ch.isspace():
            raw = bytes(min(255, a * 200 // peak) for a in raw)
        cells += raw
    pathlib.Path(OUT).write_bytes(bytes(advances) + bytes(cells))
    n = LAST - FIRST + 1
    print(OUT, "glyphs", n, "bytes", n + n * CELL * CELL, "size", SIZE)


if __name__ == "__main__":
    main()
