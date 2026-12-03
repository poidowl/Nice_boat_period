#!/usr/bin/env python3
"""Pack baked <look>.rnk / <look>_parts.txt into wardrobe_N.rnp shards.

The Rust side reads these packs at runtime so the repo does not need 64 loose
text assets. Re-run after scripts/bake_rust_nukumi.py --look all.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ASSETS = os.path.join(HERE, '..', 'assets', 'rust_nukumi')
SHARDS = 4


def looks():
    out = []
    with open(os.path.join(ASSETS, 'looks.txt')) as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith('#'):
                continue
            out.append(line.split('\t', 1)[0])
    return out


def write_pack(path, keys):
    entries, blobs = [], []
    for k in keys:
        for suffix in ('.rnk', '_parts.txt'):
            name = f'{k}{suffix}'
            data = open(os.path.join(ASSETS, name), 'rb').read()
            entries.append((name, len(data)))
            blobs.append(data)
    header = ['RNKPACK1'] + [f'{n} {sz}' for n, sz in entries] + ['END']
    raw = ('\n'.join(header) + '\n').encode('ascii') + b''.join(blobs)
    with open(path, 'wb') as f:
        f.write(raw)
    return len(raw)


def main():
    keys = looks()
    for i in range(SHARDS):
        shard_keys = keys[i::SHARDS]
        path = os.path.join(ASSETS, f'wardrobe_{i}.rnp')
        n = write_pack(path, shard_keys)
        print(f'{os.path.basename(path)} looks={len(shard_keys)} bytes={n}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
