"""Usage: python3 scripts/neon_s5_probe.py path/to/trusted/S4.cjs
24 kHz signal checks only. Not Core H1Lock, MIMI, ASR or a listening score.
"""
from pathlib import Path
import sys

import numpy as np
from scipy import signal

from neon_s3_probe import DECODER, TEXTS, db, isolation, render


def band(y, bounds):
    sos = signal.butter(4, bounds, fs=24000, btype="bandpass", output="sos")
    return signal.sosfilt(sos, y)


def periodicity(y):
    # Find a sample one low-band cycle earlier by iterating around 282 Hz.
    # Reject weak or ambiguous phase matches before correlating high bands.
    low = signal.hilbert(band(y, [200, 410]))
    phase, amp = np.unwrap(np.angle(low)), abs(low)
    i = np.flatnonzero((amp > .06) & (np.arange(len(y)) > 150))
    j = i - 85
    for _ in range(3):
        j += np.rint((phase[i] - 2*np.pi - phase[j]) * 13).astype(int).clip(-20, 20)
    valid = (amp[j] > .06) & (abs(phase[i] - phase[j] - 2*np.pi) < .09)
    i, j = i[valid], j[valid]
    if len(i) < 240:
        raise ValueError("Insufficient voiced samples")
    cloud = band(y, [5260, 6300])
    return np.corrcoef(cloud[i], cloud[j])[0, 1], db(band(y, [8950, 10850])[i])


def compare(old):
    # Times are for these fragments alone. Do not reuse full-sentence timestamps.
    probes = {"ここにいて。": 710, "すきなところへ。": 1000, "ほんをよむ。": 410}
    scores = []
    for text in TEXTS + list(probes):
        a, x = render(old, text, pcm=True)
        b, y = render(DECODER, text, pcm=True)
        assert a == b and len(x) == len(y), text
        scores.append([periodicity(x), periodicity(y)])
        if text in probes:
            k = probes[text] // 5
            hp = signal.butter(4, 3000, fs=24000, btype="highpass", output="sos")
            peaks = [max(isolation(signal.sosfilt(hp, v))[0][k-2:k+4]) for v in (x, y)]
            print(f"{text} 30 ms local peak {peaks[0]:.2f} -> {peaks[1]:.2f} dBFS")
    before, after = np.median(scores, axis=0)
    print(f"{len(scores)} lines, median one-cycle correlation {before[0]:.3f} -> {after[0]:.3f}")
    print(f"Median upper air {before[1]:.2f} -> {after[1]:.2f} dBFS")


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
