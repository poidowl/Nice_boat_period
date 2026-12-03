#!/usr/bin/env python3
"""Bake glyphs for Rust ぬくみ outfit-name labels into assets/rust_nukumi/outfit_glyphs.hex.

Std-only Rust has no font, so the names are drawn from anti-aliased 8-bit coverage cells,
the same scheme as scripts/bake_clock_glyphs.py. Layout of the decoded bytes (hex text):
  1 byte     glyph count N
  N bytes    UTF-8 is NOT stored here; the Rust side has the same GLYPHS string
  N bytes    advance width in px of each glyph, in GLYPHS order
  N x (CELL*CELL)  CELL x CELL coverage cells (row-major), baseline on row BASELINE
Font: Noto Sans CJK JP Bold (SIL OFL).
"""
import os
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
LOOKS = os.path.join(HERE, '..', 'assets', 'rust_nukumi', 'looks.txt')
CELL = 16
BASELINE = 13
FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"


def glyphs_from_looks():
    names = []
    for line in pathlib.Path(LOOKS).read_text().splitlines():
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        key, name = line.split('\t', 1)
        names.append(name)
    chars = sorted(set(''.join(names)))
    return ''.join(chars)


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else FONT
    glyphs = glyphs_from_looks()
    font = ImageFont.truetype(path, CELL, index=0)  # index 0 = JP
    advances = bytearray()
    cells = bytearray()
    for ch in glyphs:
        adv = min(CELL, int(round(font.getlength(ch))) + 1)
        advances.append(adv)
        img = Image.new("L", (CELL, CELL), 0)
        ImageDraw.Draw(img).text((0, BASELINE), ch, font=font, fill=255, anchor="ls")
        cells += img.tobytes()
    # Same layout as clock glyphs: N advances, then N cells. The glyph string lives in Rust/looks.txt.
    out = os.path.join(HERE, '..', 'assets', 'rust_nukumi', 'outfit_glyphs.hex')
    with open(out, 'w') as f:
        f.write((bytes(advances) + bytes(cells)).hex() + '\n')
    print(out, 'glyphs', len(glyphs), 'bytes', len(advances) + len(cells))
    print('GLYPHS=' + glyphs)


if __name__ == '__main__':
    main()
