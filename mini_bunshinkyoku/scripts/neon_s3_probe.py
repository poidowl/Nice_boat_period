"""Compare a trusted earlier decoder path (argument) with the live decoder.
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


TEXTS = EXAMPLES + ["あしたのあさは、あたたかいおちゃをいれようね。",
                        "きょうもいちにち、おつかれさま。",
                        "とおくのそらにきっと、そっとあがった。"] + LINES


def render(path, text, *, pcm=False):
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
    if pcm:
        return r.stdout[:head], y
    high = signal.sosfilt(signal.butter(4, 3000, fs=24000, btype="highpass", output="sos"), y)
    mid = signal.sosfilt(signal.butter(4, [1500, 3200], fs=24000, btype="bandpass", output="sos"), y)
    return r.stdout[:head], ticks, high, mid


def db(x):
    return 10 * np.log10(np.mean(x*x) + 1e-18)


def isolation(high):
    """5 ms >3 kHz level minus median of up to four neighbours per side.
    Diagnostic proxy only. No Core thresholds or pass/fail claims.
    """
    frames = high.reshape(-1, 120)
    levels = 10 * np.log10(np.mean(frames ** 2, axis=1) + 1e-18)
    padded = np.pad(levels, 4, constant_values=np.nan)
    neighbours = np.lib.stride_tricks.sliding_window_view(padded, 9)
    floor = np.nanmedian(np.delete(neighbours, 4, axis=1), axis=1)
    return levels, levels - floor


def compare(old):
    mids, tails, releases, gaps, worst, all_peaks = [], [], [], [], [], []
    for n, text in enumerate(TEXTS):
        a, before, h0, m0 = render(old, text)
        b, after, h1, m1 = render(DECODER, text)
        assert a == b and len(h0) == len(h1) and before.keys() == after.keys(), text
        mids.append(db(m1) - db(m0))
        levels0, iso0 = isolation(h0)
        levels1, iso1 = isolation(h1)
        all_peaks.append((max(iso0), max(iso1)))
        for i in after:
            if i - 1 not in after:
                assert after[i], (text, i)
            if before[i] or after[i]:
                # The 12 ms burst straddles the hop boundary. Include both sides.
                s = slice(max(0, 2*i - 2), 2*i + 2)
                releases.append(max(levels1[s]) - max(levels0[s]))
                gaps.append(max(iso1[s]) - max(iso0[s]))
                # Also check the entire stop so a shifted peak cannot disappear.
                j = i + 1
                while j in after and not after[j]:
                    j += 1
                span = slice(s.start, j * 2)
                worst.append((max(iso0[span]), max(iso1[span])))
            else:
                s = slice(i * 240, (i + 1) * 240)
                tails.append(db(h1[s]) - db(h0[s]))
        if n == 0:
            for t in (805, 2875):
                s = slice(t * 24, (t + 5) * 24)
                print(f"{t} ms high band {db(h0[s]):.2f} -> {db(h1[s]):.2f} dBFS")
    for label, data in [("mid band", mids), ("VOT high", tails),
                        ("release high", releases), ("release isolation", gaps)]:
        print(f"{len(data)} {label}: median {np.median(data):+.2f}, max delta {max(data):+.2f} dB")
    for label, pairs in [("whole /t/", worst), ("whole line", all_peaks)]:
        x, y = np.array(pairs).T
        print(f"{label} isolation: median {np.median(x):.2f} -> {np.median(y):.2f}, "
              f"worst {max(x):.2f} -> {max(y):.2f} dB, increases >1 dB: {sum(y-x > 1)}")


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
