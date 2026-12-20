"""Compare a trusted S2 decoder path (argument) with the live decoder.
Offline 24 kHz approximation. These signal deltas do not measure ASR or preference.
"""
import subprocess
import sys
from pathlib import Path

import numpy as np
from scipy import signal

from neon_s1_probe import DECODER, LINES

EXAMPLES = [
    "ちょっときいて、あさひがしずかにうみをてらす。",
    "あした、おちて、てらして、ここにいて、ほんをよむ。",
    "きれいなにじがみえて、ちいさなつぼみがひらいた。",
]


def render(path, text):
    source = path.read_text(encoding="utf-8")
    marker = "const useBurstWin = isPloBurst;"
    if source.count(marker) != 1:
        raise ValueError("Decoder frame marker changed")
    source = source.replace(marker, marker + """
      if (isPlo && plcI >= 0.58) console.error(i, isPloBurst ? 1 : 0);""")
    r = subprocess.run(["node", "-e", source, "--", text, "A"],
                       capture_output=True, check=True)
    ticks = dict(tuple(map(int, s.split())) for s in r.stderr.splitlines())
    head = 8 + 4 * int.from_bytes(r.stdout[:4], "little")
    x = np.frombuffer(r.stdout[head:], "<f4").astype(float)
    y = signal.fftconvolve(x, signal.firwin(81, .46, window="blackman"), "same")[::2]
    assert np.isfinite(y).all() and np.max(abs(y)) > 0
    y *= min(.15 / np.sqrt(np.mean(y*y)), .86 / np.max(abs(y)))
    high = signal.sosfilt(signal.butter(4, 3000, fs=24000, btype="highpass", output="sos"), y)
    mid = signal.sosfilt(signal.butter(4, [1500, 3200], fs=24000, btype="bandpass", output="sos"), y)
    return r.stdout[:head], ticks, high, mid


def db(x):
    return 10 * np.log10(np.mean(x*x) + 1e-18)


def compare(old):
    mids, tails = [], []
    for n, text in enumerate(EXAMPLES + LINES):
        a, before, h0, m0 = render(old, text)
        b, after, h1, m1 = render(DECODER, text)
        assert a == b and len(h0) == len(h1) and before.keys() == after.keys(), text
        mids.append(db(m1) - db(m0))
        for i in after:
            if i - 1 not in after:
                assert after[i], (text, i)
            if not before[i] and not after[i]:
                s = slice(i * 240, (i + 1) * 240)
                tails.append(db(h1[s]) - db(h0[s]))
        if n == 0:
            for t in (805, 2875):
                s = slice(t * 24, (t + 5) * 24)
                print(f"{t} ms high band {db(h0[s]):.2f} -> {db(h1[s]):.2f} dBFS")
    print(f"{len(mids)} lines, median mid-band delta {np.median(mids):+.2f} dB")
    print(f"{len(tails)} VOT hops, median high-band delta {np.median(tails):+.2f} dB")


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
