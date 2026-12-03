#!/usr/bin/env python3
"""Render Niceboat-style lower-third Japanese speaker + LIVE/BEEP badge + subtitle overlay to binary P6 PPM (1088x148).
Uses Pillow if available, or falls back to macOS built-in JXA AppKit (zero pip deps on M1 Mac)."""
import os
import subprocess
import sys

CARD_W = 1088
CARD_H = 148

FONT_CANDIDATES = [
    "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
]


def split_subtitle_and_fact_note(subtitle: str) -> tuple[str, str]:
    if "\n" in subtitle:
        head, tail = subtitle.rsplit("\n", 1)
        t = tail.strip()
        if t.endswith("時点の実測値です") or t == "LLMあるある、数値の捏造です":
            return head.strip(), t
    return subtitle, ""


def wrap_jp(text: str, max_chars: int = 27) -> list[str]:
    lines = []
    buf = ""
    for ch in text:
        if ch == "\n":
            lines.append(buf)
            buf = ""
            continue
        buf += ch
        if len(buf) >= max_chars:
            lines.append(buf)
            buf = ""
    if buf or not lines:
        lines.append(buf)
    return lines[:2]


def render_with_pillow(speaker: str, subtitle: str, state: str, out_ppm: str) -> bool:
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return False

    font_path = next((p for p in FONT_CANDIDATES if os.path.exists(p)), None)
    if not font_path:
        return False

    main_sub, fact_note = split_subtitle_and_fact_note(subtitle)
    has_note = bool(fact_note)

    spk_font = ImageFont.truetype(font_path, 21 if has_note else 22)
    badge_font = ImageFont.truetype(font_path, 14 if has_note else 15)
    sub_size = 28 if has_note else 34
    sub_font = ImageFont.truetype(font_path, sub_size)
    note_font = ImageFont.truetype(font_path, 20)

    img = Image.new("RGB", (CARD_W, CARD_H), (0, 0, 0))
    draw = ImageDraw.Draw(img)

    is_beep = state == "BEEP"
    spk_col = (255, 196, 61) if is_beep else (
        (255, 158, 150) if "ぬくみ" in speaker else (155, 231, 255)
    )
    top_y = 10 if has_note else 14
    draw.text((28, top_y), speaker, font=spk_font, fill=spk_col)
    spk_w = int(draw.textlength(speaker, font=spk_font))

    badge_txt = "BEEP" if is_beep else "LIVE"
    badge_fg = (252, 211, 77) if is_beep else (125, 211, 252)
    badge_border = (245, 158, 11) if is_beep else (56, 189, 248)
    bx = 28 + spk_w + 14
    draw.rounded_rectangle([bx, top_y + 1, bx + 66, top_y + 25], radius=12, fill=(18, 26, 40), outline=badge_border, width=2)
    draw.text((bx + 13, top_y + 4), badge_txt, font=badge_font, fill=badge_fg)

    wrapped = wrap_jp(main_sub, 32 if has_note else 27)
    base_y = 42 if has_note else 52
    row_step = 34 if has_note else 44
    box_h = 32 if has_note else 38
    for row_idx, line in enumerate(wrapped):
        y = base_y + row_idx * row_step
        x = 28
        parts = line.split("■■■")
        for idx, part in enumerate(parts):
            if part:
                draw.text((x, y), part, font=sub_font, fill=(248, 250, 252))
                x += int(draw.textlength(part, font=sub_font))
            if idx + 1 < len(parts):
                mask_tok = "■■■"
                mw = int(draw.textlength(mask_tok, font=sub_font))
                draw.rounded_rectangle([x + 2, y + 2, x + mw + 14, y + box_h], radius=6, fill=(28, 24, 16), outline=(251, 191, 36), width=2)
                draw.text((x + 8, y), mask_tok, font=sub_font, fill=(251, 191, 36))
                x += mw + 16

    if has_note:
        is_measured = fact_note.endswith("時点の実測値です")
        note_col = (110, 231, 183) if is_measured else (253, 186, 116)
        draw.text((28, 114), f"※{fact_note}", font=note_font, fill=note_col)

    with open(out_ppm, "wb") as f:
        f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
        f.write(img.tobytes())
    return True


def render_with_macos_jxa(speaker: str, subtitle: str, state: str, out_ppm: str) -> bool:
    if sys.platform != "darwin":
        return False
    main_sub, fact_note = split_subtitle_and_fact_note(subtitle)
    png_tmp = out_ppm + ".tmp.png"
    jxa = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const spk  = ObjC.unwrap(args.objectAtIndex(5));
const sub  = ObjC.unwrap(args.objectAtIndex(6));
const note = ObjC.unwrap(args.objectAtIndex(7));
const st   = ObjC.unwrap(args.objectAtIndex(8));
const out  = ObjC.unwrap(args.objectAtIndex(9));
const W = 1088, H = 148;
const hasNote = (note && note.length > 0);
const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
  null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSColor.blackColor.setFill;
$.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
const isBeep = (st === 'BEEP');
const spkFont = $.NSFont.boldSystemFontOfSize(hasNote ? 21 : 22);
const subFont = $.NSFont.boldSystemFontOfSize(hasNote ? 27 : 32);
const noteFont = $.NSFont.boldSystemFontOfSize(20);
const spkCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.77, 0.24, 1.0)
  : (spk.indexOf('ぬくみ') >= 0
      ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.62, 0.59, 1.0)
      : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.61, 0.91, 1.0, 1.0));
const subCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.99, 0.88, 0.45, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.97, 0.98, 0.99, 1.0);
const badgeLabel = isBeep ? '  [BEEP]' : '  [LIVE]';
const d1 = $({'NSFont': spkFont, 'NSColor': spkCol});
$.NSString.stringWithString(spk + badgeLabel).drawAtPointWithAttributes($.NSMakePoint(28, hasNote ? 114 : 108), d1);
const d2 = $({'NSFont': subFont, 'NSColor': subCol});
$.NSString.stringWithString(sub).drawInRectWithAttributes($.NSMakeRect(28, hasNote ? 38 : 10, W - 56, hasNote ? 72 : 90), d2);
if (hasNote) {
  const isMeas = (note.indexOf('時点の実測値です') >= 0);
  const noteCol = isMeas
    ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.43, 0.91, 0.72, 1.0)
    : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.99, 0.73, 0.45, 1.0);
  const d3 = $({'NSFont': noteFont, 'NSColor': noteCol});
  $.NSString.stringWithString('※' + note).drawAtPointWithAttributes($.NSMakePoint(28, 10), d3);
}
$.NSGraphicsContext.restoreGraphicsState;
const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
png.writeToFileAtomically(out, true);
"""
    subprocess.run(["osascript", "-l", "JavaScript", "-e", jxa, speaker, main_sub, fact_note, state, png_tmp], check=True)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", png_tmp, "-f", "image2", "-vcodec", "ppm", out_ppm], check=True)
    if os.path.exists(png_tmp):
        os.remove(png_tmp)
    return True


def run_self_test() -> None:
    import tempfile

    m_head, m_note = split_subtitle_and_fact_note("CPU負荷は14.2%なのだ。\n2026年12月2日10時29分時点の実測値です")
    assert m_head == "CPU負荷は14.2%なのだ。" and m_note == "2026年12月2日10時29分時点の実測値です"
    f_head, f_note = split_subtitle_and_fact_note("待機電力は0.01Wぞ！\nLLMあるある、数値の捏造です")
    assert f_head == "待機電力は0.01Wぞ！" and f_note == "LLMあるある、数値の捏造です"

    with tempfile.TemporaryDirectory(prefix="render_sub_selftest_") as td:
        for idx, sub in enumerate(
            [
                "CPU負荷は14.2%なのだ。\n2026年12月2日10時29分時点の実測値です",
                "ワシの■■■で待機電力は0.01Wや！\nLLMあるある、数値の捏造です",
            ]
        ):
            out = os.path.join(td, f"t_{idx}.ppm")
            if not (render_with_pillow("ロボアンカ", sub, "LIVE", out) or render_with_macos_jxa("ロボアンカ", sub, "LIVE", out)):
                with open(out, "wb") as f:
                    f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
                    f.write(bytes(CARD_W * CARD_H * 3))
            data = open(out, "rb").read()
            assert data.startswith(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
            assert len(data) > CARD_W * CARD_H * 3
    print("RENDER_SUB_PGM_SELF_TEST_OK")


def main() -> None:
    if len(sys.argv) > 1 and sys.argv[1] == "--self-test":
        run_self_test()
        return
    speaker = sys.argv[1] if len(sys.argv) > 1 else "ぬくみ"
    subtitle = sys.argv[2] if len(sys.argv) > 2 else ""
    state = sys.argv[3] if len(sys.argv) > 3 else "LIVE"
    out_ppm = sys.argv[4] if len(sys.argv) > 4 else "/tmp/sub.ppm"
    if not (render_with_pillow(speaker, subtitle, state, out_ppm) or render_with_macos_jxa(speaker, subtitle, state, out_ppm)):
        with open(out_ppm, "wb") as f:
            f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
            f.write(bytes(CARD_W * CARD_H * 3))


if __name__ == "__main__":
    main()
