#!/usr/bin/env python3
"""Bake the high-speed Rust ぬくみ assets from Canvasぬくみ (one outfit).

Runs on a dev box, never on the live machine. Needs Playwright + Google Chrome and the
Canvasぬくみ sources (nukumi_opus.html, nukumi_core.js, nukumi_init.js) in --canvas-dir.

Writes into --out (default ../assets/rust_nukumi):
  <look>.rnk        static layers as RLE + base64 RGBA (text-safe):
                    "under" = everything behind the eyes/brows/mouth (face without them),
                    "over"  = what Canvasぬくみ draws after the mouth (front hair, headset).
  <look>_parts.txt  eyes/brows and mouth key shapes as flattened polygons with fill colours,
                    gradients and clips, in the same pixel space as the layers.
With --ref DIR it also saves full Canvasぬくみ frames per key shape (for side-by-side checks).
"""
import argparse
import base64
import functools
import http.server
import json
import os
import shutil
import socketserver
import sys
import tempfile
import threading

HERE = os.path.dirname(os.path.abspath(__file__))

# Output size and the window of Canvasぬくみ's 600x1200 drawing it shows (a chest-up bust).
W, H = 420, 570
K = 0.8           # output px per Canvasぬくみ unit
X0 = 300 - (W / 2) / K   # centre her (HX = 300)
Y0 = 185.0        # top of the window in Canvasぬくみ units (hair top sits just inside)

MOUTH_KEYS = ['-', 'n', 'a', 'i', 'u', 'e', 'o', 'f', 'w', 's', 'sh', 't', 'r']
EYE_KEYS = [('open', 0.0, 0.0), ('half', 0.5, 0.0), ('closed', 1.0, 0.0),
            ('open_up', 0.0, 1.0), ('half_up', 0.5, 1.0), ('closed_up', 1.0, 1.0)]


def rle_encode(rgba: bytes) -> bytes:
    out = bytearray()

    def varint(n):
        while True:
            b = n & 0x7F
            n >>= 7
            if n:
                out.append(b | 0x80)
            else:
                out.append(b)
                return

    px = [rgba[i:i + 4] for i in range(0, len(rgba), 4)]
    px = [b'\0\0\0\0' if p[3] == 0 else p for p in px]
    i, n = 0, len(px)
    lit = []

    def flush():
        if lit:
            out.append(2)
            varint(len(lit))
            for p in lit:
                out.extend(p)
            lit.clear()

    while i < n:
        j = i
        while j < n and px[j] == px[i]:
            j += 1
        run = j - i
        if px[i][3] == 0:
            flush()
            out.append(0)
            varint(run)
        elif run >= 3:
            flush()
            out.append(1)
            varint(run)
            out.extend(px[i])
        else:
            lit.extend(px[i:j])
        i = j
    flush()
    return bytes(out)


def serve(dirpath):
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

    handler = functools.partial(Quiet, directory=dirpath)
    httpd = socketserver.TCPServer(('127.0.0.1', 0), handler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    return httpd


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--canvas-dir', default=os.environ.get('CANVAS_NUKUMI_DIR', '/workspace/shorts/nukumi/render'))
    ap.add_argument('--look', default='gingham',
                    help='Canvas look key, or "all" to bake every look in assets/rust_nukumi/looks.txt')
    ap.add_argument('--out', default=os.path.join(HERE, '..', 'assets', 'rust_nukumi'))
    ap.add_argument('--ref', default='')
    ap.add_argument('--chrome', default='/usr/bin/google-chrome')
    ap.add_argument('--skip-existing', action='store_true')
    a = ap.parse_args()
    from playwright.sync_api import sync_playwright

    tmp = tempfile.mkdtemp(prefix='bake_rn_')
    for f in ('nukumi_opus.html', 'nukumi_core.js', 'nukumi_init.js'):
        shutil.copy(os.path.join(a.canvas_dir, f), tmp)
    httpd = serve(tmp)
    port = httpd.server_address[1]
    init = open(os.path.join(tmp, 'nukumi_init.js')).read()
    hook = open(os.path.join(HERE, 'bake_rust_nukumi.js')).read()
    os.makedirs(a.out, exist_ok=True)
    if a.ref:
        os.makedirs(a.ref, exist_ok=True)
    errors = []
    with sync_playwright() as p:
        b = p.chromium.launch(executable_path=a.chrome, headless=True, args=['--no-sandbox', '--font-render-hinting=none'])
        pg = b.new_page(viewport={'width': W, 'height': H}, device_scale_factor=1)
        pg.on('pageerror', lambda e: errors.append(str(e)[:200]))
        pg.add_init_script(init)
        pg.add_init_script(hook)

        looks_path = os.path.join(HERE, '..', 'assets', 'rust_nukumi', 'looks.txt')
        all_looks = []
        with open(looks_path) as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith('#'):
                    continue
                all_looks.append(line.split('\t', 1)[0])
        if a.look == 'all':
            looks = all_looks
        else:
            looks = [a.look]

        def frame(mode, shape='-', blink=0.0, brow=0.0, rec_phase=0):
            js = '''([mode, shape, blink, brow, ph, W, H]) => {
              const R = __RN; R.mode = mode; R.shape = (shape in SH) ? SH[shape] : consShape(shape, SH['a']);
              R.blink = blink; R.brow = brow; R.recPhase = ph; R.rec = null;
              __adv(1000 / 30); __adv(1000 / 30);
              R.rec = ph ? [] : null; __adv(1000 / 30);
              const anchor = [R.K * (HX - R.X0), R.K * (HY + 96 + jawPx() * .45 - R.Y0)];
              const d = NK.ctx.getImageData(0, 0, W, H).data; let s = '';
              for (let i = 0; i < d.length; i += 0x8000) s += String.fromCharCode.apply(null, d.subarray(i, i + 0x8000));
              const out = { img: btoa(s), rec: R.rec, anchor, unsupported: R.unsupported || 0 }; R.rec = null; return out; }'''
            r = pg.evaluate(js, [mode, shape, blink, brow, rec_phase, W, H])
            r['img'] = base64.b64decode(r['img'])
            return r

        unsupported_total = 0
        baked = []
        for look in looks:
            rnk_path = os.path.join(a.out, f'{look}.rnk')
            parts_path = os.path.join(a.out, f'{look}_parts.txt')
            if a.skip_existing and os.path.isfile(rnk_path) and os.path.isfile(parts_path):
                print(f'skip {look}', flush=True)
                baked.append(look)
                continue
            print(f'bake {look}', flush=True)
            pg.goto(f'http://127.0.0.1:{port}/nukumi_opus.html?clean&demo&an=0&lkwait=0&hour=12&month=6&shape=-&look={look}')
            pg.wait_for_timeout(500)
            pg.evaluate('([k,x,y])=>{__RN.install(); __RN.K=k; __RN.X0=x; __RN.Y0=y;}', [K, X0, Y0])
            under = frame('under')['img']
            over = frame('over')['img']
            parts = [f'RNKPARTS1 {W} {H}', f'# baked from Canvasぬくみ look={look} scale={K} window_x0={X0:.2f} window_y0={Y0:.2f}']
            unsupported = 0
            for name, bl, br in EYE_KEYS:
                r = frame('full', '-', bl, br, 1)
                unsupported += r['unsupported']
                parts.append(f'S eyes {name} 0 0')
                parts.extend(r['rec'])
                parts.append('end')
                if a.ref:
                    save_png(os.path.join(a.ref, look, f'eyes_{name}.png'), r['img'])
            for key in MOUTH_KEYS:
                r = frame('full', key, 0.0, 0.0, 3)
                unsupported += r['unsupported']
                ax, ay = r['anchor']
                parts.append(f'S mouth {key} {ax:.2f} {ay:.2f}')
                parts.extend(r['rec'])
                parts.append('end')
                if a.ref:
                    save_png(os.path.join(a.ref, look, f'mouth_{key}.png'), r['img'])
            if unsupported:
                print(f'unsupported {look}: {unsupported}', file=sys.stderr)
            unsupported_total += unsupported
            with open(rnk_path, 'w') as f:
                f.write('RNK1\n')
                for name, img in (('under', under), ('over', over)):
                    enc = base64.b64encode(rle_encode(img)).decode('ascii')
                    f.write(f'layer {name} {W} {H}\n')
                    for i in range(0, len(enc), 100):
                        f.write(enc[i:i + 100] + '\n')
                    f.write('end\n')
            with open(parts_path, 'w') as f:
                f.write('\n'.join(parts) + '\n')
            if a.ref:
                os.makedirs(os.path.join(a.ref, look), exist_ok=True)
                save_png(os.path.join(a.ref, look, 'under.png'), under)
                save_png(os.path.join(a.ref, look, 'over.png'), over)
            baked.append(look)
        b.close()
    httpd.shutdown()
    shutil.rmtree(tmp, ignore_errors=True)
    if errors:
        print('pageerror:', errors, file=sys.stderr)
        return 1
    print(json.dumps({'out': os.path.abspath(a.out), 'baked': baked, 'unsupported_calls': unsupported_total}))
    return 0



def save_png(path, rgba):
    """Tiny std-only PNG writer (RGBA8) so the reference frames need no extra package."""
    import struct
    import zlib
    raw = b''.join(b'\0' + rgba[y * W * 4:(y + 1) * W * 4] for y in range(H))

    def chunk(t, d):
        c = struct.pack('>I', len(d)) + t + d
        return c + struct.pack('>I', zlib.crc32(t + d) & 0xFFFFFFFF)
    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', W, H, 8, 6, 0, 0, 0)) \
        + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
    with open(path, 'wb') as f:
        f.write(png)


if __name__ == '__main__':
    sys.exit(main())
