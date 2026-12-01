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

    spk_font = ImageFont.truetype(font_path, 22)
    badge_font = ImageFont.truetype(font_path, 15)
    sub_font = ImageFont.truetype(font_path, 34)

    img = Image.new("RGB", (CARD_W, CARD_H), (0, 0, 0))
    draw = ImageDraw.Draw(img)

    is_beep = state == "BEEP"
    spk_col = (255, 196, 61) if is_beep else (
        (255, 158, 150) if "ぬくみ" in speaker else (155, 231, 255)
    )
    draw.text((28, 14), speaker, font=spk_font, fill=spk_col)
    spk_w = int(draw.textlength(speaker, font=spk_font))

    badge_txt = "BEEP" if is_beep else "LIVE"
    badge_fg = (252, 211, 77) if is_beep else (125, 211, 252)
    badge_border = (245, 158, 11) if is_beep else (56, 189, 248)
    bx = 28 + spk_w + 14
    draw.rounded_rectangle([bx, 15, bx + 66, 40], radius=12, fill=(18, 26, 40), outline=badge_border, width=2)
    draw.text((bx + 13, 18), badge_txt, font=badge_font, fill=badge_fg)

    for row_idx, line in enumerate(wrap_jp(subtitle, 27)):
        y = 52 + row_idx * 44
        x = 28
        parts = line.split("■■■")
        for idx, part in enumerate(parts):
            if part:
                draw.text((x, y), part, font=sub_font, fill=(248, 250, 252))
                x += int(draw.textlength(part, font=sub_font))
            if idx + 1 < len(parts):
                mask_tok = "■■■"
                mw = int(draw.textlength(mask_tok, font=sub_font))
                draw.rounded_rectangle([x + 2, y + 3, x + mw + 14, y + 41], radius=6, fill=(28, 24, 16), outline=(251, 191, 36), width=2)
                draw.text((x + 8, y), mask_tok, font=sub_font, fill=(251, 191, 36))
                x += mw + 16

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
const isBeep = (st === 'BEEP');
const spkFont = $.NSFont.boldSystemFontOfSize(22);
const subFont = $.NSFont.boldSystemFontOfSize(33);
const spkCol = isBeep
  ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.77, 0.24, 1.0)
  : (spk.indexOf('ぬくみ') >= 0
      ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(1.0, 0.62, 0.59, 1.0)
      : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.61, 0.91, 1.0, 1.0));
const subCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.97, 0.98, 0.99, 1.0);
const maskCol = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.98, 0.75, 0.14, 1.0);
const badgeLabel = isBeep ? '  [BEEP]' : '  [LIVE]';
const d1 = $.NSDictionary.dictionaryWithObjectsForKeys([spkFont, spkCol], [$.NSFontAttributeName, $.NSForegroundColorAttributeName]);
$.NSString.stringWithString(spk + badgeLabel).drawAtPointWithAttributes($.NSMakePoint(28, 106), d1);

const attrSub = $.NSMutableAttributedString.alloc.initWithStringAttributes(
  sub,
  $.NSDictionary.dictionaryWithObjectsForKeys([subFont, subCol], [$.NSFontAttributeName, $.NSForegroundColorAttributeName])
);
let searchIdx = 0;
while (true) {
  const pos = sub.indexOf('■■■', searchIdx);
  if (pos < 0) break;
  attrSub.addAttributeValueRange($.NSForegroundColorAttributeName, maskCol, $.NSMakeRange(pos, 3));
  searchIdx = pos + 3;
}
attrSub.drawInRect($.NSMakeRect(28, 10, W - 56, 88));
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
