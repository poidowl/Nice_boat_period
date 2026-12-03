#!/usr/bin/env python3
"""Pack baked <look>.rnk / <look>_parts.txt into zlib wardrobe_N.rnpz shards.

The Rust side inflates these packs at runtime (std-only) so the repo does not
need 64 loose text assets, and so each shard stays small enough for push_files.
Re-run after scripts/bake_rust_nukumi.py --look all.

If a shard is still too large for the transport, pass --max-part BYTES to split
it into wardrobe_N.rnpz.00, .01, … (the loader concatenates them).
"""
import argparse
import os
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, '..', 'assets', 'rust_nukumi')
SHARDS = 8


def looks():
    out = []
    with open(os.path.join(ASSETS, 'looks.txt')) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith('#'):
                continue
            out.append(line.split('\t', 1)[0])
    return out


def pack_raw(keys):
    entries, blobs = [], []
    for k in keys:
        for suffix in ('.rnk', '_parts.txt'):
            name = f'{k}{suffix}'
            data = open(os.path.join(ASSETS, name), 'rb').read()
            entries.append((name, len(data)))
            blobs.append(data)
    header = ['RNKPACK1'] + [f'{n} {sz}' for n, sz in entries] + ['END']
    return ('\n'.join(header) + '\n').encode('ascii') + b''.join(blobs)


def write_zlib(path, raw, max_part):
    z = zlib.compress(raw, 9)
    # Drop leftover part files for this stem so a complete shard wins cleanly.
    stem = os.path.basename(path)
    d = os.path.dirname(path)
    for name in os.listdir(d):
        if name.startswith(stem + '.'):
            os.remove(os.path.join(d, name))
    if max_part and len(z) > max_part:
        n = 0
        for i, off in enumerate(range(0, len(z), max_part)):
            part = z[off:off + max_part]
            with open(f'{path}.{i:02d}', 'wb') as f:
                f.write(part)
            n += 1
        if os.path.exists(path):
            os.remove(path)
        return len(z), n
    with open(path, 'wb') as f:
        f.write(z)
    return len(z), 1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--max-part', type=int, default=0,
                    help='split a zlib shard into this many bytes per part (0 = no split)')
    ap.add_argument('--keep-raw', action='store_true',
                    help='also write uncompressed wardrobe_N.rnp (local only)')
    args = ap.parse_args()
    keys = looks()
    total_z = 0
    parts = 0
    for i in range(SHARDS):
        shard_keys = keys[i::SHARDS]
        raw = pack_raw(shard_keys)
        if args.keep_raw:
            raw_path = os.path.join(ASSETS, f'wardrobe_{i}.rnp')
            with open(raw_path, 'wb') as f:
                f.write(raw)
        path = os.path.join(ASSETS, f'wardrobe_{i}.rnpz')
        zlen, nparts = write_zlib(path, raw, args.max_part)
        total_z += zlen
        parts += nparts
        print(f'{os.path.basename(path)} looks={len(shard_keys)} raw={len(raw)} zlib={zlen} parts={nparts}')
    print(f'total_zlib={total_z} parts={parts}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
