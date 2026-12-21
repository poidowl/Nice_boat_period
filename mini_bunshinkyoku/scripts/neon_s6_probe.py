"""Compare a trusted S5 decoder with S6. Local diagnostics, not Core or ASR."""
import subprocess
import sys
from pathlib import Path

import numpy as np
from scipy import signal

from neon_s3_probe import DECODER, TEXTS, isolation
from neon_s5_probe import periodicity

LINES = TEXTS + ["ここにいて。", "すきなところへ。", "ほんをよむ。",
                 "さんぽ、さんぽ、すこしずつ。", "まなみ、なにぬねの、らりるれろ、がぎぐげご。"]


def render(path, text):
    src = path.read_text(encoding="utf-8")
    stop = "const useBurstWin = isPloBurst;"
    air = "airDb[i] = Math.min(target(false), linked ? airDb[i - 1] + 4 : Infinity);"
    if src.count(stop) != 1 or src.count(air) != 1:
        raise ValueError("Decoder markers changed")
    src = src.replace(stop, stop + """
      if (isPlo) console.error("stop", i, Number(isPloBurst), rawPlc[i]);""")
    src = src.replace(air, air + """
    if (i > 0 && fVoiced[i-1] && conArr[i] < .15 && nasArr[i] < .15 &&
        (conArr[i-1] >= .15 || nasArr[i-1] >= .15))
      console.error("open", i, target(true) - cloudDb[i], target(false) - airDb[i]);""")
    r = subprocess.run(["node", "-e", src, "--", text, "A"],
                       capture_output=True, check=True)
    events = {"stop": {}, "open": {}}
    for line in r.stderr.decode().splitlines():
        kind, tick, a, b = line.split()
        events[kind][int(tick)] = (float(a), float(b))
    head = 8 + 4 * int.from_bytes(r.stdout[:4], "little")
    x = np.frombuffer(r.stdout[head:], "<f4").astype(float)
    y = signal.fftconvolve(x, signal.firwin(81, .46, window="blackman"), "same")[::2]
    y *= min(.15 / np.sqrt(np.mean(y*y)), .86 / np.max(abs(y)))
    hp = signal.butter(4, 3000, fs=24000, btype="highpass", output="sos")
    levels, gaps = isolation(signal.sosfilt(hp, y))
    peaks = {}
    for t, (start, place) in events["stop"].items():
        if not start:
            continue
        end = t + 1
        while end in events["stop"] and not events["stop"][end][0]:
            end += 1
        span = slice(max(0, 2*t - 2), 2*end)
        key = "p" if place < .25 else "k" if place < .58 else "t"
        peaks[key, t] = np.array([max(levels[span]), max(gaps[span])])
    return (r.stdout[:head], len(y)), events["open"], peaks, periodicity(y)[0], max(gaps)


def compare(old):
    deltas = {k: [] for k in "pkt"}
    openings, sync, worst = [], [], []
    for text in LINES:
        a, o0, p0, c0, w0 = render(old, text)
        b, o1, p1, c1, w1 = render(DECODER, text)
        assert a == b and p0.keys() == p1.keys() and o0.keys() == o1.keys(), text
        for key in p0:
            deltas[key[0]].append(p1[key] - p0[key])
        openings.extend((max(o0[i]), max(o1[i])) for i in o0)
        sync.append((c0, c1))
        worst.append(w1 - w0)
    print("Openings", len(openings), "targets short by >1 dB", (np.array(openings) > 1).sum(axis=0))
    print("Median one-cycle correlation", np.median(sync, axis=0))
    for k, values in deltas.items():
        print(k, len(values), "median and max delta (peak, isolation) dB",
              np.median(values, axis=0), np.max(values, axis=0))
    print("Largest increase in whole-line isolation (dB)", max(worst))


if __name__ == "__main__":
    compare(Path(sys.argv[1]))
