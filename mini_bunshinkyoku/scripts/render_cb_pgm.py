#!/usr/bin/env python3
"""Render the C.B. credit block to a binary P6 PPM on stdout.

stdin: one credit per line, tab-separated: name, model, 1 if that row is speaking, and an optional
4th column (a second detail line, e.g. the machine spec during manzai).
Each credit is two lines, "{name} C.B. 🧠" then the model, or three with the 4th column (the model line
and then the detail line). Type starts at 32pt and will not go below 22pt.
Background is black so the stage can treat darkness as transparent.
On a Mac the picture is drawn with AppKit via osascript; elsewhere (offline previews, CI) Pillow with
Noto CJK is used when it is installed. Both use the same row layout (ROW_H_2 / ROW_H_3).
"""
import subprocess
import sys
import zlib

W = 416
H = 216
ROW_H_2 = 72  # header + model
ROW_H_3 = 100  # header + model + detail line


def _chunks(data: bytes):
    i = 0
    while i < len(data):
        ln = int.from_bytes(data[i : i + 4], "big")
        kind = data[i + 4 : i + 8]
        yield kind, data[i + 8 : i + 8 + ln]
        i += 12 + ln


def png_rgb(data: bytes) -> tuple[int, int, bytes]:
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a png")
    w = h = None
    raw = b""
    for kind, chunk in _chunks(data[8:]):
        if kind == b"IHDR":
            w = int.from_bytes(chunk[0:4], "big")
            h = int.from_bytes(chunk[4:8], "big")
            if chunk[8] != 8 or chunk[9] not in (2, 6) or chunk[10] != 0 or chunk[11] != 0 or chunk[12] != 0:
                raise ValueError("unsupported png")
            kind_px = chunk[9]
        elif kind == b"IDAT":
            raw += chunk
        elif kind == b"IEND":
            break
    inflated = zlib.decompress(raw)
    bpp = 3 if kind_px == 2 else 4
    stride = w * bpp
    out = bytearray()
    prev = bytearray(stride)
    i = 0
    for _y in range(h):
        filt = inflated[i]
        row = bytearray(inflated[i + 1 : i + 1 + stride])
        i += 1 + stride
        if filt == 1:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                row[x] = (row[x] + left) & 255
        elif filt == 2:
            for x in range(stride):
                row[x] = (row[x] + prev[x]) & 255
        elif filt == 3:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                row[x] = (row[x] + ((left + prev[x]) // 2)) & 255
        elif filt == 4:
            for x in range(stride):
                left = row[x - bpp] if x >= bpp else 0
                up = prev[x]
                ul = prev[x - bpp] if x >= bpp else 0
                p = left + up - ul
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - ul)
                pred = left if pa <= pb and pa <= pc else up if pb <= pc else ul
                row[x] = (row[x] + pred) & 255
        elif filt != 0:
            raise ValueError("bad filter")
        if bpp == 4:
            for x in range(0, stride, 4):
                out += bytes(row[x : x + 3])
        else:
            out += row
        prev = row
    return w, h, bytes(out)


def row_heights(rows) -> list[int]:
    return [ROW_H_3 if r[3] else ROW_H_2 for r in rows]


def render_pil(rows) -> bytes | None:
    """Same layout as the AppKit path, drawn with Pillow (no emoji). None if Pillow/fonts are missing."""
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return None
    path = next(
        (p for p in (
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
            "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
        ) if __import__("os").path.exists(p)),
        None,
    )
    if path is None:
        return None
    heights = row_heights(rows)
    total = sum(heights)
    img = Image.new("RGB", (W, total), (0, 0, 0))
    d = ImageDraw.Draw(img)
    for size in range(32, 21, -1):
        font = ImageFont.truetype(path, size)
        wl = lambda t: d.textlength(t, font=font)
        name_w = max(wl(r[0]) for r in rows)
        cb_w = wl("C.B.")
        mark_w = wl("\u25cf")
        if 8 + name_w + 8 + cb_w + 6 + mark_w + 8 <= W and all(8 + max(wl(r[1]), wl(r[3])) + 8 <= W for r in rows):
            break
    top = 0
    for (name, model, on, detail), h in zip(rows, heights):
        col = (237, 242, 247) if on else (148, 163, 184)
        y_head = top + (0 if detail else 4)
        y_model = top + (30 if detail else 34)
        y_detail = top + 62
        d.text((8 + name_w - wl(name), y_head), name, font=font, fill=col)
        d.text((8 + name_w + 8, y_head), "C.B.", font=font, fill=col)
        d.text((8 + name_w + 8 + cb_w + 6, y_head), "\u25cf", font=font, fill=col)  # stands in for the emoji
        d.text((8, y_model), model, font=font, fill=col)
        if detail:
            d.text((8, y_detail), detail, font=font, fill=col)
        top += h
    return f"P6\n{img.width} {img.height}\n255\n".encode() + img.tobytes()


def render(rows: list[tuple[str, str, bool, str]]) -> bytes:
    import shutil

    if shutil.which("osascript") is None:
        out = render_pil(rows)
        if out is not None:
            return out
    payload = "\n".join(f"{name}\t{model}\t{1 if on else 0}\t{detail}" for name, model, on, detail in rows)
    jxa = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const spec = ObjC.unwrap(args.objectAtIndex(5));
const out = ObjC.unwrap(args.objectAtIndex(6));
const W = 416;
const rows = spec.split('\n').filter(s => s.length > 0).map(s => {
  const p = s.split('\t');
  return { name: p[0], model: p[1], on: p[2] === '1', detail: p[3] || '' };
});
const rowHs = rows.map(r => r.detail.length > 0 ? 100 : 72);
const H = rowHs.reduce((a, b) => a + b, 0);
const rep = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(
  null, W, H, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0
);
$.NSGraphicsContext.saveGraphicsState;
$.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(rep));
$.NSColor.blackColor.setFill;
$.NSBezierPath.fillRect($.NSMakeRect(0, 0, W, H));
function widthOf(s, font) {
  return $.NSString.stringWithString(s).sizeWithAttributes($({'NSFont': font})).width;
}
let size = 32;
let textFont, emojiFont, nameW, cbW, emojiW, modelW;
for (; size >= 22; size -= 1) {
  textFont = $.NSFont.boldSystemFontOfSize(size);
  emojiFont = $.NSFont.fontWithNameSize('Apple Color Emoji', size);
  nameW = 0;
  rows.forEach(r => { nameW = Math.max(nameW, widthOf(r.name, textFont)); });
  cbW = widthOf('C.B.', textFont);
  emojiW = widthOf('\u{1F9E0}', emojiFont);
  modelW = Math.max.apply(null, rows.map(r => Math.max(widthOf(r.model, textFont), widthOf(r.detail, textFont))));
  const nameLine = 8 + nameW + 8 + cbW + 6 + emojiW + 8;
  const modelLine = 8 + modelW + 8;
  if (nameLine <= W && modelLine <= W) break;
}
rows.forEach((r, i) => {
  let rowBottom = 0;
  for (let j = i + 1; j < rows.length; j++) { rowBottom += rowHs[j]; }
  const three = r.detail.length > 0;
  const col = r.on
    ? $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.93, 0.95, 0.97, 1)
    : $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.58, 0.64, 0.72, 1);
  const d = $({'NSFont': textFont, 'NSColor': col});
  const yName = rowBottom + (three ? 64 : 34);
  const xName = 8 + nameW - widthOf(r.name, textFont);
  $.NSString.stringWithString(r.name).drawAtPointWithAttributes($.NSMakePoint(xName, yName), d);
  const xCb = 8 + nameW + 8;
  $.NSString.stringWithString('C.B.').drawAtPointWithAttributes($.NSMakePoint(xCb, yName), d);
  const xEmoji = xCb + cbW + 6;
  $.NSString.stringWithString('\u{1F9E0}').drawAtPointWithAttributes(
    $.NSMakePoint(xEmoji, yName - 2), $({'NSFont': emojiFont})
  );
  if (three) {
    $.NSString.stringWithString(r.detail).drawAtPointWithAttributes($.NSMakePoint(8, rowBottom + 4), d);
  }
  $.NSString.stringWithString(r.model).drawAtPointWithAttributes(
    $.NSMakePoint(8, rowBottom + (three ? 34 : 4)), d
  );
});
$.NSGraphicsContext.restoreGraphicsState;
const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary);
png.writeToFileAtomically(out, true);
"""
    png_path = "/tmp/cb_credit.png"
    subprocess.run(
        ["osascript", "-l", "JavaScript", "-e", jxa, payload, png_path],
        check=True,
        capture_output=True,
    )
    w, h, rgb = png_rgb(open(png_path, "rb").read())
    return f"P6\n{w} {h}\n255\n".encode() + rgb


def main() -> None:
    rows = []
    for line in sys.stdin.read().splitlines():
        if not line.strip():
            continue
        cols = line.split("\t")
        cols += [""] * (4 - len(cols))
        rows.append((cols[0], cols[1], cols[2] == "1", cols[3]))
    if not rows:
        raise SystemExit("no rows")
    sys.stdout.buffer.write(render(rows))


if __name__ == "__main__":
    main()
