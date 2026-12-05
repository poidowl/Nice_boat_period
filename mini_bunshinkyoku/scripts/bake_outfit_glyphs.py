#!/usr/bin/env python3
"""Bake glyphs for Rust ぬくみ outfit-name labels into assets/rust_nukumi/outfit_glyphs.hex.

Std-only Rust has no font, so the names are drawn from anti-aliased 8-bit coverage cells,
the same scheme as scripts/bake_clock_glyphs.py. Layout of the decoded bytes (hex text):
  N bytes    advance width in px of each glyph, in GLYPHS order
  N x (CELL*CELL)  CELL x CELL coverage cells (row-major), baseline on row BASELINE
The glyph string is written next to the hex as outfit_glyphs.chars (same order).
Font: Noto Sans CJK JP Bold (SIL OFL) for Japanese; same family for Latin at a smaller size.

Also bakes the pointing-down finger (👇) as a 28x28 RGBA sprite from Noto Color Emoji,
scaled from the font's colour strike (Pillow cannot use an arbitrary pixel size on that font).
"""
import os
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
LOOKS = os.path.join(HERE, '..', 'assets', 'rust_nukumi', 'looks.txt')
CELL = 24
BASELINE = 20
FONT = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"
EMOJI_FONT = "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"
FINGER_SIZE = 28

# Drawn as prefixes, plus the left-panel drawer→subject labels
# (Macの自画像, Macが描いたPC, が描く, free subjects, 注文絵).
EXTRA = (
    "衣装："  # fullwidth colon
    "Outfit: "  # ASCII space and colon
    "が描いた描く視聴者のリクエスト"
    "自画像"
    "アヒルおもちゃマグカップネコ顔おにぎり雪だるまロケット小さな家ひまわりたこ焼き"
    "ロボット犬信号機いちごショートケーキペンギンこたつお弁当"
    "&,.!?'"  # drawer English "PC, drawn by Mac" and idle header
    # 確率占いの機械 (text-show punchlines, result box, and common kana)
    "書いた確率占いの機械吉凶判定運気補正過去寝不足直感灰色現実信度自己過信緩衝計算運命挿入特製昨夜後色"
    "しそば不凶出判去定寝己度感日昨械灰率直確自補製足運過いがくしそたなのカキグシッバラワー正気直"
    "、「」。：¥→"
    "─│┌┐└┘"
    "[]{}<>/=+*$%#@_;`"
    "\\"
    "0123456789"
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
    "^|~"
    "\""
    "ぁあぃいぅうぇえぉおかがきぎくぐけげこごさざしじすずせぜそぞただちぢっつづてでとど"
    "なにぬねのはばぱひびぴふぶぷへべぺほぼぽまみむめもゃやゅゆょよらりるれろゎわゐゑをんっ"
    "ァアィイゥウェエォオカガキギクグケゲコゴサザシジスズセゼソゾタダチヂッツヅテデトド"
    "ナニヌネノハバパヒビピフブプヘベペホボポマミムメモャヤュユョヨラリルレロヮワヰヱヲンヴー"
    # コメントルーレット: 注文絵、よく来そうな視聴者の注文の漢字
    "注文絵猫犬鳥魚花山川海空星月雨雪火水木森車船電天寿司麺飯肉卵茶酒本人子女男王冠帽笑顔手足目口耳鼻心宇宙猿馬牛虎竜象鹿熊兎蛇桜雲虹橋城家塔"
)


def parse_looks():
    rows = []
    for line in pathlib.Path(LOOKS).read_text().splitlines():
        line = line.strip()
        if not line or line.startswith('#'):
            continue
        parts = line.split('\t')
        if len(parts) < 2:
            continue
        key, name = parts[0], parts[1]
        en = parts[2] if len(parts) > 2 else ""
        rows.append((key, name, en))
    return rows


def glyphs_from_looks():
    rows = parse_looks()
    blob = EXTRA + ''.join(n + e for _, n, e in rows)
    chars = sorted(set(blob))
    return ''.join(chars)


def bake_finger(out_path):
    """Render 👇 at the font's colour-strike size (109) and scale to FINGER_SIZE."""
    font = ImageFont.truetype(EMOJI_FONT, 109)
    im = Image.new("RGBA", (200, 200), (0, 0, 0, 0))
    ImageDraw.Draw(im).text((20, 20), "👇", font=font, embedded_color=True)
    box = im.getbbox()
    if not box:
        raise SystemExit("Noto Color Emoji did not draw 👇")
    im = im.crop(box)
    s = max(im.size) + 8
    sq = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    sq.paste(im, ((s - im.size[0]) // 2, (s - im.size[1]) // 2), im)
    small = sq.resize((FINGER_SIZE, FINGER_SIZE), Image.Resampling.LANCZOS)
    raw = small.tobytes()
    pathlib.Path(out_path).write_bytes(raw)
    hex_path = str(pathlib.Path(out_path).with_suffix('.hex'))
    pathlib.Path(hex_path).write_text(raw.hex() + '\n')
    print(out_path, 'rgba', FINGER_SIZE, FINGER_SIZE, 'bytes', len(raw))
    print(hex_path, 'hex', len(raw))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    path = args[0] if args else FONT
    glyphs = glyphs_from_looks()
    font_cjk = ImageFont.truetype(path, 20, index=0)  # index 0 = JP
    font_latin = ImageFont.truetype(path, 14, index=0)
    advances = bytearray()
    cells = bytearray()
    for ch in glyphs:
        font = font_latin if ord(ch) < 128 else font_cjk
        adv = min(CELL, max(1, int(round(font.getlength(ch))) + 1))
        advances.append(adv)
        img = Image.new("L", (CELL, CELL), 0)
        ImageDraw.Draw(img).text((0, BASELINE), ch, font=font, fill=255, anchor="ls")
        raw = img.tobytes()
        # Thin box-drawing strokes can bake below the "blank glyph" test (alpha > 128).
        peak = max(raw) if raw else 0
        if peak and peak <= 128 and not ch.isspace():
            raw = bytes(min(255, a * 200 // peak) for a in raw)
        cells += raw
    assets = os.path.join(HERE, '..', 'assets', 'rust_nukumi')
    out = os.path.join(assets, 'outfit_glyphs.hex')
    with open(out, 'w') as f:
        f.write((bytes(advances) + bytes(cells)).hex() + '\n')
    chars_path = os.path.join(assets, 'outfit_glyphs.chars')
    pathlib.Path(chars_path).write_text(glyphs + '\n', encoding='utf-8')
    print(out, 'glyphs', len(glyphs), 'bytes', len(advances) + len(cells))
    print('GLYPHS=' + glyphs)
    if '--no-finger' not in sys.argv:  # the finger asset is unchanged by a glyph-only rebake
        bake_finger(os.path.join(assets, 'point_down.rgba'))


if __name__ == '__main__':
    main()
