#!/usr/bin/env python3
"""Render lower-third Japanese speaker + subtitle overlay to binary P6 PPM (1088x148).
Uses Pillow if available, or falls back to macOS built-in JXA AppKit (zero pip deps on Mac)."""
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


def wrap_jp(text: str, max_chars: int = 28) -> list[str]:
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

    spk_font = ImageFont.truetype(font_path, 25)
    sub_font = ImageFont.truetype(font_path, 34)

    img = Image.new("RGB", (CARD_W, CARD_H), (0, 0, 0))
    draw = ImageDraw.Draw(img)

    badge_col = (255, 196, 61) if state == "BEEP" else (
        (255, 146, 138) if "ぬくみ" in speaker else (103, 232, 249)
    )
    draw.text((28, 14), f"◆ {speaker}", font=spk_font, fill=badge_col)

    for row_idx, line in enumerate(wrap_jp(subtitle, 27)):
        y = 54 + row_idx * 44
        x = 30
        parts = line.split("■■■")
        for idx, part in enumerate(parts):
            if part:
                draw.text((x, y), part, font=sub_font, fill=(244, 247, 252))
                x += int(draw.textlength(part, font=sub_font))
            if idx + 1 < len(parts):
                mask_tok = "■■■"
                draw.text((x, y), mask_tok, font=sub_font, fill=(255, 191, 36))
                x += int(draw.textlength(mask_tok, font=sub_font))

    with open(out_ppm, "wb") as f:
        f.write(f"P6\n{CARD_W} {CARD_H}\n255\n".encode("ascii"))
        f.write(img.tobytes())
    return True


def render_with_macos_jxa(speaker: str, subtitle: str, state: str, out_ppm: str) -> bool:
    if sys.platform != "darwin":
        return False
    png_tmp = out_ppm + ".tmp.png"
    jxa = r"""
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const spk = ObjC.unwrap(args.objectAtIndex(4));
const sub = ObjC.unwrap(args.objectAtIndex(5));
const st  = ObjC.unwrap(args.objectAtIndex(6));
const out = ObjC.unwrap(args.objectAtIndex(7));
const W = 1088, H = 148;
const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
  null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSColor.blackColor.setFill;
$.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
const spkFont = $.NSFont.boldSystemFontOfSize(25);
const subFont = $.NSFont.boldSystemFontOfSize(33);
const spkCol = (st === 'BEEP')
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.77, 0.24, 1.0)
  : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.42, 0.90, 0.98, 1.0);
const subCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.96, 0.97, 0.99, 1.0);
const d1 = $.NSDictionary.dictionaryWithObjectsForKeys([spkFont, spkCol], [$.NSFontAttributeName, $.NSForegroundColorAttributeName]);
const d2 = $.NSDictionary.dictionaryWithObjectsForKeys([subFont, subCol], [$.NSFontAttributeName, $.NSForegroundColorAttributeName]);
$.NSString.stringWithString('◆ ' + spk).drawAtPointWithAttributes($.NSMakePoint(28, 102), d1);
$.NSString.stringWithString(sub).drawInRectWithAttributes($.NSMakeRect(30, 12, W - 60, 84), d2);
$.NSGraphicsContext.restoreGraphicsState;
const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
png.writeToFileAtomically(out, true);
"""
    subprocess.run(["osascript", "-l", "JavaScript", "-e", jxa, speaker, subtitle, state, png_tmp], check=True)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", png_tmp, "-f", "image2", "-vcodec", "ppm", out_ppm], check=True)
    if os.path.exists(png_tmp):
        os.remove(png_tmp)
    return True


def main() -> None:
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
