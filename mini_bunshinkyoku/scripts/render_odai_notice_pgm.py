#!/usr/bin/env python3
"""Render the one-line 「お題」 guide to a binary P6 PPM on stdout.

    python3 scripts/render_odai_notice_pgm.py "コメントで『お題：〇〇』と書くと、次の回はそのお題で即興漫才" > /tmp/n.ppm

argv[1] is the text (the Rust side owns it: `NOTICE_TEXT` in src/odai_notice.rs).
The picture is exactly as wide as the text needs (type starts at MAX_PT and shrinks until the line fits in
MAX_W), H px tall, black background: the stage draws the dark pill itself and treats the picture's brightness
as alpha. On a Mac it is drawn with AppKit via osascript (the Hiragino cascade, same as render_cb_pgm.py);
elsewhere (offline previews, CI) Pillow with Noto CJK is used when it is installed. Exit status 1 and no
output when neither is available: the stage then simply shows no guide.
"""
from __future__ import annotations

import os
import shutil
import subprocess
import sys

H = 32            # picture height; keep in step with NOTICE_H in src/odai_notice.rs
MAX_W = 820       # widest picture; keep in step with NOTICE_MAX_W in src/odai_notice.rs
PAD = 12          # left/right padding inside the pill
MAX_PT = 26
MIN_PT = 18
TEXT_RGB = (253, 224, 71)  # amber; brightness is the alpha, so it must be bright

FONT_CANDIDATES = [
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
]


def font_path() -> str | None:
    return next((p for p in FONT_CANDIDATES if os.path.exists(p)), None)


def render_pil(text: str) -> bytes | None:
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return None
    path = font_path()
    if path is None:
        return None
    probe = ImageDraw.Draw(Image.new("RGB", (1, 1)))
    font = None
    for size in range(MAX_PT, MIN_PT - 1, -1):
        font = ImageFont.truetype(path, size)
        if probe.textlength(text, font=font) + 2 * PAD <= MAX_W:
            break
    assert font is not None
    w = min(MAX_W, int(probe.textlength(text, font=font)) + 2 * PAD)
    img = Image.new("RGB", (w, H), (0, 0, 0))
    d = ImageDraw.Draw(img)
    d.text((w / 2, H / 2), text, font=font, fill=TEXT_RGB, anchor="mm")
    return f"P6\n{img.width} {img.height}\n255\n".encode() + img.tobytes()


JXA = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const text = ObjC.unwrap(args.objectAtIndex(5));
const out = ObjC.unwrap(args.objectAtIndex(6));
const H = %(H)d, MAX_W = %(MAX_W)d, PAD = %(PAD)d, MAX_PT = %(MAX_PT)d, MIN_PT = %(MIN_PT)d;
function sizeOf(s, font) {
  return $.NSString.stringWithString(s).sizeWithAttributes($({'NSFont': font}));
}
let size = MAX_PT, font = $.NSFont.boldSystemFontOfSize(size);
for (; size >= MIN_PT; size -= 1) {
  font = $.NSFont.boldSystemFontOfSize(size);
  if (sizeOf(text, font).width + 2 * PAD <= MAX_W) break;
}
const sz = sizeOf(text, font);
const W = Math.min(MAX_W, Math.ceil(sz.width) + 2 * PAD);
const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
  null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSColor.blackColor.setFill;
$.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
const col = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(%(R).4f, %(G).4f, %(B).4f, 1);
$.NSString.stringWithString(text).drawAtPointWithAttributes(
  $.NSMakePoint(Math.floor((W - sz.width) / 2), Math.floor((H - sz.height) / 2)),
  $({'NSFont': font, 'NSColor': col})
);
$.NSGraphicsContext.restoreGraphicsState;
const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
png.writeToFileAtomically(out, true);
"""


def render_appkit(text: str) -> bytes:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from render_cb_pgm import png_rgb  # the same dependency-free PNG decoder

    jxa = JXA
    for key, val in (("H", H), ("MAX_W", MAX_W), ("PAD", PAD), ("MAX_PT", MAX_PT), ("MIN_PT", MIN_PT)):
        jxa = jxa.replace(f"%({key})d", str(val))
    for key, val in zip("RGB", TEXT_RGB):
        jxa = jxa.replace(f"%({key}).4f", f"{val / 255:.4f}")
    png_path = "/tmp/odai_notice.png"
    subprocess.run(["osascript", "-l", "JavaScript", "-e", jxa, text, png_path], check=True, capture_output=True)
    w, h, rgb = png_rgb(open(png_path, "rb").read())
    return f"P6\n{w} {h}\n255\n".encode() + rgb


def render(text: str) -> bytes | None:
    if shutil.which("osascript") is None:
        return render_pil(text)
    return render_appkit(text)


def main() -> None:
    if len(sys.argv) < 2 or not sys.argv[1].strip():
        raise SystemExit("usage: render_odai_notice_pgm.py TEXT")
    out = render(sys.argv[1].strip())
    if out is None:
        raise SystemExit(1)
    sys.stdout.buffer.write(out)


if __name__ == "__main__":
    main()
