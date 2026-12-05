#!/usr/bin/env python3
"""Bake the extended Japanese glyph set (JIS X 0208 level 1 + 2 kanji and its symbols, kana, full-width forms)
into assets/rust_nukumi/outfit_kanji.bin (+ outfit_kanji.chars), for headings whose text is not known in advance
(the current piece's お題 in ライブコンビ漫才コーディング).

Same font, cell size, baseline and advance rule as scripts/bake_outfit_glyphs.py, so the new glyphs sit next to the
old ones. The base set (outfit_glyphs.hex / .chars) is left alone and wins for any character it already has.
Layout of outfit_kanji.bin (raw bytes, not hex):
  N bytes    advance width in px of each glyph, in outfit_kanji.chars order
  N x (CELL*CELL)  CELL x CELL coverage cells (row-major), baseline on row BASELINE
outfit_kanji.chars is sorted by code point (the Rust side binary-searches it).

Run: python3 scripts/bake_outfit_kanji.py [font.ttc]   (Pillow + Noto Sans CJK Bold; same as bake_outfit_glyphs.py)
"""
import os
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, '..', 'assets', 'rust_nukumi')
CELL = 24
BASELINE = 20
FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"


def jis0208_chars():
    out = []
    for hi in range(0xA1, 0xFF):
        for lo in range(0xA1, 0xFF):
            try:
                ch = bytes([hi, lo]).decode('euc_jp')
            except UnicodeDecodeError:
                continue
            if len(ch) == 1 and not ch.isspace():
                out.append(ch)
    return out


def main():
    path = sys.argv[1] if len(sys.argv) > 1 else FONT
    base = pathlib.Path(ASSETS, 'outfit_glyphs.chars').read_text(encoding='utf-8').rstrip('\n')
    have = set(base)
    font = ImageFont.truetype(path, 20, index=0)  # index 0 = JP
    advances = bytearray()
    cells = bytearray()
    kept = []
    for ch in sorted(set(jis0208_chars()) - have):
        img = Image.new("L", (CELL, CELL), 0)
        ImageDraw.Draw(img).text((0, BASELINE), ch, font=font, fill=255, anchor="ls")
        raw = img.tobytes()
        if not any(a > 128 for a in raw):
            continue  # the font has no usable glyph for it: leave it out rather than draw a blank
        advances.append(min(CELL, max(1, int(round(font.getlength(ch))) + 1)))
        cells += raw
        kept.append(ch)
    pathlib.Path(ASSETS, 'outfit_kanji.bin').write_bytes(bytes(advances) + bytes(cells))
    pathlib.Path(ASSETS, 'outfit_kanji.chars').write_text(''.join(kept) + '\n', encoding='utf-8')
    print('outfit_kanji glyphs', len(kept), 'bytes', len(advances) + len(cells))


if __name__ == '__main__':
    main()
