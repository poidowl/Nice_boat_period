#!/usr/bin/env python3
"""Render the compact C.B. roster bar to a binary P6 PPM on stdout.

stdin: one credit per line, tab-separated: name, model, 1 if that row is speaking, and an optional
4th column (ignored on the bar; the machine spec lives in the spool, and the full model already
sits on the Mac/PC subtitle). Output is a 406x48 horizontal bar (three columns): name + on/off
mark on the first line, a short caption (quant like Q4_K_XL, or 台本) on the second.
Background is black so the stage can treat darkness as transparent.
On a Mac the picture is drawn with AppKit via osascript; elsewhere (offline previews, CI) Pillow
with Noto CJK is used when it is installed.
"""
from __future__ import annotations

import subprocess
import sys
import zlib
import re

BAR_W = 406
BAR_H = 48
_QUANT_RE = re.compile(r"(?:UD-)?((?:IQ|Q)[1-8](?:_[A-Z0-9]+)+)", re.I)


def bar_caption(model: str, detail: str = "") -> str:
    """Short second-line label: quant if present, otherwise 台本, otherwise a short model."""
    for raw in (model or "", detail or ""):
        s = " ".join(raw.split())
        if "デ量" in s or any(ord(c) == 0x5173 for c in s):
            return ""
        if "台本" in s:
            return "台本"
        m = _QUANT_RE.search(s)
        if m:
            return m.group(1).upper()
    s = " ".join((model or "").split())
    return s[:16] if s else ""


def _font_path() -> str | None:
    import os
    for p in (
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc",
        "/System/Library/Fonts/Hiragino Sans W6.ttc",
        "/System/Library/Fonts/Hiragino Sans GB W6.ttc",
        "/Library/Fonts/Arial Unicode.ttf",
    ):
        if os.path.exists(p):
            return p
    return None


def render_pil_bar(rows: list[tuple[str, str, bool, str]]) -> bytes | None:
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return None
    path = _font_path()
    if path is None:
        return None
    img = Image.new("RGB", (BAR_W, BAR_H), (0, 0, 0))
    d = ImageDraw.Draw(img)
    name_font = ImageFont.truetype(path, 15)
    cap_font = ImageFont.truetype(path, 11)
    n = max(1, len(rows))
    col_w = BAR_W / n
    # White glyphs only; Rust tints each column and draws the on/off mark in the left 18px inset.
    white = (255, 255, 255)
    inset = 18
    for i, (name, model, _on, detail) in enumerate(rows):
        cap = bar_caption(model, detail)
        x0 = i * col_w + inset
        room = col_w - inset
        hw = d.textlength(name, font=name_font)
        hx = round(x0 + (room - hw) / 2)
        d.text((hx, 4), name, font=name_font, fill=white)
        if cap:
            cw = d.textlength(cap, font=cap_font)
            cx = round(x0 + (room - cw) / 2)
            d.text((cx, 26), cap, font=cap_font, fill=white)
    return f"P6\n{BAR_W} {BAR_H}\n255\n".encode() + img.tobytes()



W = 416
H = 216
ROW_H_2 = 72  # header + model
ROW_H_3 = 100  # header + model + detail line
# Manzai lineup (any row has a detail line): type as large as fits in MANZAI_MAX_H, wrapping the
# model and detail at spaces when a line is too wide. P found the fixed 22pt layout too small.
MANZAI_MAX_H = 548
MANZAI_MAX_PT = 48
MANZAI_MIN_PT = 22
MANZAI_GAP = 8  # unused floor; the gap between entries is one blank line (P asked)


def gap_h(size: int) -> int:
    return line_h(size)


def line_h(size: int) -> int:
    return (size * 5 + 3) // 4  # 1.25 em


def wrap(text: str, width_of, room: float) -> list[str] | None:
    """Greedy wrap at spaces. None if a single word is wider than room."""
    if not text:
        return []
    lines, cur = [], ""
    for word in text.split(" "):
        cand = word if not cur else cur + " " + word
        if width_of(cand) <= room:
            cur = cand
            continue
        if not cur or width_of(word) > room:
            return None
        lines.append(cur)
        cur = word
    if cur:
        lines.append(cur)
    if len(lines) == 2:
        # Balance a two-line wrap ("RAM 32GB +" / "GeForce 4060", not a lone "4060").
        words = text.split(" ")
        best = min(
            (max(width_of(" ".join(words[:k])), width_of(" ".join(words[k:]))), k)
            for k in range(1, len(words))
        )
        lines = [" ".join(words[: best[1]]), " ".join(words[best[1] :])]
    return lines


def manzai_layout(rows, width_of, header_w):
    """Pick the largest size where every row fits. Returns (size, [lines per row]) or None.
    width_of(text, size) and header_w(name, size) measure in pixels."""
    for size in range(MANZAI_MAX_PT, MANZAI_MIN_PT - 1, -1):
        room = W - 16
        if any(header_w(r[0], size) > room for r in rows):
            continue
        out = []
        for r in rows:
            m = wrap(r[1], lambda t: width_of(t, size), room)
            d = wrap(r[3], lambda t: width_of(t, size), room)
            if m is None or d is None:
                break
            out.append(m + d)
        else:
            n = len(rows) + sum(len(x) for x in out)
            total = n * line_h(size) + gap_h(size) * (len(rows) - 1)
            if total <= MANZAI_MAX_H:
                return size, out
    return None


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
    if any(r[3] for r in rows):
        return render_pil_manzai(rows, path, Image, ImageDraw, ImageFont)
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


def render_pil_manzai(rows, path, Image, ImageDraw, ImageFont) -> bytes:
    fonts = {}

    def font(size):
        if size not in fonts:
            fonts[size] = ImageFont.truetype(path, size)
        return fonts[size]

    probe = ImageDraw.Draw(Image.new("RGB", (1, 1)))
    wl = lambda t, size: probe.textlength(t, font=font(size))
    hw = lambda name, size: max(wl(r[0], size) for r in rows) + 8 + wl("C.B.", size) + 6 + wl("\u25cf", size)
    lay = manzai_layout(rows, wl, hw)
    if lay is None:
        size = MANZAI_MIN_PT
        lines = [[r[1]] + ([r[3]] if r[3] else []) for r in rows]
    else:
        size, lines = lay
    f = font(size)
    lh = line_h(size)
    total = sum((1 + len(x)) * lh for x in lines) + gap_h(size) * (len(rows) - 1)
    img = Image.new("RGB", (W, total), (0, 0, 0))
    d = ImageDraw.Draw(img)
    name_w = max(wl(r[0], size) for r in rows)
    cb_w = wl("C.B.", size)
    top = 0
    for (name, _model, on, _detail), body in zip(rows, lines):
        col = (237, 242, 247) if on else (148, 163, 184)
        d.text((8 + name_w - wl(name, size), top), name, font=f, fill=col)
        d.text((8 + name_w + 8, top), "C.B.", font=f, fill=col)
        d.text((8 + name_w + 8 + cb_w + 6, top), "\u25cf", font=f, fill=col)
        for k, text in enumerate(body):
            d.text((8, top + (k + 1) * lh), text, font=f, fill=col)
        top += (1 + len(body)) * lh + gap_h(size)
    return f"P6\n{img.width} {img.height}\n255\n".encode() + img.tobytes()


def render(rows: list[tuple[str, str, bool, str]]) -> bytes:
    import shutil

    # Pillow first: typography is cached in Rust and must not take ~1s of osascript
    # on a cache miss. AppKit is only the fallback when no CJK font is available.
    out = render_pil_bar(rows)
    if out is not None:
        return out
    if shutil.which("osascript") is None:
        raise RuntimeError("no C.B. renderer (need Pillow+CJK font or osascript)")
    payload = "\n".join(f"{name}\t{model}\t{1 if on else 0}\t{detail}" for name, model, on, detail in rows)
    jxa = r"""
ObjC.import('Foundation');
ObjC.import('AppKit');
const args = $.NSProcessInfo.processInfo.arguments;
const spec = ObjC.unwrap(args.objectAtIndex(5));
const outPath = ObjC.unwrap(args.objectAtIndex(6));
const W = 406, H = 48;
const rows = spec.split('\n').filter(function(s){ return s.length; }).map(function(line){
  const p = line.split('\t');
  return {name: p[0]||'', model: p[1]||'', on: p[2]==='1', detail: p[3]||''};
});
function caption(model, detail) {
  function one(s) {
    if (!s) return '';
    if (s.indexOf('\u30c7\u91cf') >= 0) return '';
    if (s.indexOf('\u53f0\u672c') >= 0) return '\u53f0\u672c';
    const m = s.match(/(?:UD-)?((?:IQ|Q)[1-8](?:_[A-Z0-9]+)+)/i);
    if (m) return m[1].toUpperCase();
    return '';
  }
  return one(model) || one(detail) || (model || '').slice(0, 16);
}
function widthOf(t, f) {
  const a = $.NSAttributedString.alloc.initWithStringAttributes(t, {NSFont: f});
  return a.size.width;
}
const font = $.NSFont.boldSystemFontOfSize(15);
const small = $.NSFont.systemFontOfSize(11);
const img = $.NSImage.alloc.initWithSize({width: W, height: H});
img.lockFocus;
$.NSColor.blackColor.set;
$.NSBezierPath.fillRect({x:0, y:0, width:W, height:H});
const n = Math.max(1, rows.length);
const colW = W / n;
rows.forEach(function(r, i) {
  const col = $.NSColor.colorWithRedGreenBlueAlpha(1, 1, 1, 1);
  const cap = caption(r.model, r.detail);
  const inset = 18;
  const x0 = i * colW + inset;
  const room = colW - inset;
  const hx = Math.round(x0 + (room - widthOf(r.name, font)) / 2);
  const attrs = {NSFont: font, NSForegroundColor: col};
  $.NSAttributedString.alloc.initWithStringAttributes(r.name, attrs).drawAtPoint({x: hx, y: 22});
  if (cap) {
    const cattrs = {NSFont: small, NSForegroundColor: col};
    const cx = Math.round(x0 + (room - widthOf(cap, small)) / 2);
    $.NSAttributedString.alloc.initWithStringAttributes(cap, cattrs).drawAtPoint({x: cx, y: 6});
  }
});

img.unlockFocus;
const tiff = img.TIFFRepresentation;
const rep = $.NSBitmapImageRep.imageRepWithData(tiff);
const png = rep.representationUsingTypeProperties($.NSPNGFileType, null);
png.writeToFileAtomically(outPath, true);
"""
    png_path = "/tmp/cb_credit.png"
    try:
        subprocess.run(
            ["osascript", "-l", "JavaScript", "-e", jxa, payload, png_path],
            check=True,
            capture_output=True,
        )
        w, h, rgb = png_rgb(open(png_path, "rb").read())
        return f"P6\n{w} {h}\n255\n".encode() + rgb
    except Exception:
        out = render_pil_bar(rows)
        if out is not None:
            return out
        raise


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
