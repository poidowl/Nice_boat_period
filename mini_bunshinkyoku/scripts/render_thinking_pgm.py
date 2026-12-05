#!/usr/bin/env python3
"""Render the local LLM's raw thinking into the wide left/right stage columns.

Output is a full-frame 1280x720 P6 PPM on black. Brightness doubles as alpha
when the stage composites it, so text is drawn in light colours and everything
else stays black. Only the two side columns are used; the centre 405px band
(the vertical crop) is left empty.
"""
import os
import sys

try:
    from PIL import Image, ImageDraw, ImageFont
except ImportError:
    Image = None

FRAME_W = 1280
FRAME_H = 720
FONT_SIZE = 19
LINE_H = 26
# Left: below the C.B. lineup, the LLM panel and the interview badge (y 0..370).
# Right: the gap between the JST clock (y 2..34) and the outfit-name caption
# (just above Rust ぬくみ, starts y 72), so the text never crosses her face or the caption.
# Keep in step with THINK_COLS in stage.rs.
# No THINK label: the left slot is the LLM panel, the right slot is only a few lines.
COLUMNS = [(866, 36, 1256, 70)]  # right strip only; left of the crop stays empty
LABEL_XY = None
TEXT_COL = (203, 213, 225)
LABEL_COL = (56, 189, 248)

FONT_CANDIDATES = [
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
]


def load_font():
    for path in FONT_CANDIDATES:
        if os.path.exists(path):
            return ImageFont.truetype(path, FONT_SIZE)
    return None


def wrap_pixels(draw, text, font, max_w):
    lines = []
    for raw_line in text.splitlines() or [""]:
        buf = ""
        for ch in raw_line:
            trial = buf + ch
            if buf and draw.textlength(trial, font=font) > max_w:
                lines.append(buf)
                buf = ch
            else:
                buf = trial
        lines.append(buf)
    return lines


def render(text, out_path):
    if Image is None:
        font = None
        img = None
    else:
        img = Image.new("RGB", (FRAME_W, FRAME_H), (0, 0, 0))
        draw = ImageDraw.Draw(img)
        font = load_font()
    if font is not None:
        if LABEL_XY is not None:
            draw.text(LABEL_XY, "THINK", font=font, fill=LABEL_COL)
        slots = []
        for x0, y0, x1, y1 in COLUMNS:
            rows = (y1 - y0) // LINE_H
            slots.append((x0, y0, x1 - x0, rows))
        capacity = sum(rows for _, _, _, rows in slots)
        lines = wrap_pixels(draw, text, font, slots[0][2])
        lines = lines[-capacity:] if len(lines) > capacity else lines
        idx = 0
        for x0, y0, width, rows in slots:
            for r in range(rows):
                if idx >= len(lines):
                    break
                draw.text((x0, y0 + r * LINE_H), lines[idx], font=font, fill=TEXT_COL)
                idx += 1
    with open(out_path, "wb") as f:
        f.write(f"P6\n{FRAME_W} {FRAME_H}\n255\n".encode("ascii"))
        f.write(img.tobytes() if img is not None else bytes(FRAME_W * FRAME_H * 3))
    return font is not None


def run_self_test():
    import tempfile

    sample = "まず、LLMの使い道を考える。\n業務の要約、下書き、翻訳。" * 30
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "think.ppm")
        ok = render(sample, out)
        data = open(out, "rb").read()
        header = f"P6\n{FRAME_W} {FRAME_H}\n255\n".encode("ascii")
        assert data.startswith(header), "bad PPM header"
        assert len(data) == len(header) + FRAME_W * FRAME_H * 3, "bad PPM size"
        center = data[len(header):]
        band_start = (640 - 203) * 3
        band_end = (640 + 203) * 3
        for y in range(FRAME_H):
            row = center[y * FRAME_W * 3:(y + 1) * FRAME_W * 3]
            assert row[band_start:band_end] == bytes(band_end - band_start), "centre band must stay empty"
        if ok:
            has_right_ink = any(
                any(center[(y * FRAME_W + 866) * 3:(y * FRAME_W + 1256) * 3])
                for y in range(36, 70)
            )
            assert has_right_ink, "right strip above ぬくみ should contain text"
            # Left of the crop must stay empty (live-coding panel).
            for y in range(FRAME_H):
                row = center[y * FRAME_W * 3:(y + 1) * FRAME_W * 3]
                assert row[:437 * 3] == bytes(437 * 3), f"ink in the left column at y={y}"
            # Rust ぬくみ's box is x 851..1271, y 150..720 — must stay empty.
            for y in range(150, FRAME_H):
                row = center[y * FRAME_W * 3:(y + 1) * FRAME_W * 3]
                assert row[851 * 3:] == bytes((FRAME_W - 851) * 3), f"ink over ぬくみ at y={y}"
    print("RENDER_THINKING_PGM_SELF_TEST_OK")


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--self-test":
        run_self_test()
        return
    text_file = sys.argv[1]
    out_ppm = sys.argv[2]
    with open(text_file, encoding="utf-8") as f:
        text = f.read()
    render(text, out_ppm)


if __name__ == "__main__":
    main()
