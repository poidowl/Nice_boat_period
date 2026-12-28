#!/usr/bin/env python3
"""Optional local-only source for rehearsals. Render just the station's built-in robot sample.

On workstations without a native helper browser, use a cached tape in an
isolated rehearsal. No running station is contacted. No LLM code is accepted.
"""
from pathlib import Path
import argparse
import base64
import io
import os
import sys
import threading
import time

CRATE = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(CRATE / 'scripts'))
from browser_src_helper import checked_module, DoubleBufferedFrameWriter, CARD_H, CARD_W


def record(dest, chrome, seconds):
    from playwright.sync_api import sync_playwright
    from PIL import Image
    root = CRATE / 'assets/browser_src'
    body, sig = checked_module((CRATE / 'scripts/robot_parade_sample.js').read_bytes())
    src = (root / 'index.html').read_text(encoding='utf8')
    src = src.replace('<script src="./three.min.js"></script>',
                      '<script>' + (root / 'three.min.js').read_text(encoding='utf8') + '</script>')
    with sync_playwright() as pw, dest.open('xb') as out:
        browser = pw.chromium.launch(executable_path=chrome, headless=True,
                                     args=['--disable-background-networking', '--disable-dev-shm-usage',
                                           '--use-gl=angle', '--use-angle=swiftshader',
                                           '--enable-unsafe-swiftshader', '--host-resolver-rules=MAP * ~NOTFOUND'])
        page = browser.new_page(viewport={'width':CARD_W, 'height':CARD_H}, offline=True)
        page.route('**/*', lambda route: route.abort())
        page.set_content(src)
        page.evaluate('() => { window.__bunshinFrame = jpeg => { window.lastJpeg = jpeg }; window.__setCaptureConfig(12, 0.93) }')
        result = page.evaluate('a=>window.applyModule(a[0],a[1])', [body, sig])
        if not result.get('ok'):
            raise RuntimeError(f"sample refused by the stage: {result.get('reason')}")
        count = 0
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            jpeg = page.evaluate('() => { const s = window.lastJpeg; window.lastJpeg = null; return window.__coopActive() ? s : null }')
            if jpeg:
                with Image.open(io.BytesIO(base64.b64decode(jpeg))) as im:
                    if im.size != (CARD_W, CARD_H):
                        raise RuntimeError('unexpected dimensions')
                    out.write(im.convert('RGB').tobytes())
                    count += 1
            page.wait_for_timeout(25)
        browser.close()
        if count < 12:
            raise RuntimeError('no sustained sample frames from the station renderer')
        print(f'{count} frames captured, {CARD_W} x {CARD_H}', flush=True)


def play(tape, work):
    finished = threading.Event()

    def stop_at_eof():
        while os.read(0, 1):
            pass
        finished.set()

    threading.Thread(target=stop_at_eof, daemon=True).start()
    writer = DoubleBufferedFrameWriter(work / 'browser_src')
    try:
        size = CARD_W * CARD_H * 3
        with tape.open('rb') as f:
            if not tape.stat().st_size or tape.stat().st_size % size:
                raise ValueError('missing or partial frame')
            while not finished.is_set():
                rgb = f.read(size)
                if not rgb:
                    f.seek(0)
                    rgb = f.read(size)
                writer.write_rgb(rgb)
                finished.wait(1 / 12)
    finally:
        writer.close()


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('output', type=Path)
    p.add_argument('--chrome')
    p.add_argument('--seconds', type=int, default=12, choices=range(2, 61), metavar='2..60')
    opts = p.parse_args()
    record(opts.output, opts.chrome, opts.seconds)
