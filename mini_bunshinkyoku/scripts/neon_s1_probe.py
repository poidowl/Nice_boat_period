"""Offline 24 kHz station approximation. Requires Node, NumPy, SciPy.
Run on the current decoder or pass the path of a trusted #171 decoder.
These are signal measurements, not MIMI, ASR or listening scores.
"""
from pathlib import Path
import json
import subprocess
import sys

import numpy as np
from scipy import signal

DECODER = Path(__file__).resolve().parents[1] / "src/kuda/genesis_8519dac.cjs"
LINES = [
    "さしすせそ、すずしいかぜがふいてきた", "すしすし、ささやくしずかなひ",
    "しろいしゃつをせんたくした", "ふしぎなそら、そよかぜ",
    "かきくけこ、たちつてと、ぱぴぷぺぽ", "あかいくつをはいていた",
    "ちょっとまってくださいきってからいきます", "ぱたぱた、かたかた、とことこ",
    "つづいてはつぎのおだいです", "めがくりくりのこ",
    "はいどうもしかいのぬくみです", "きょうもとってもすてきなおたよりをありがとうございます",
    "あいうえお",
]


def measure(path):
    code = path.read_text(encoding="utf-8")
    marker = "const useBurstWin = isPloBurst;"
    if code.count(marker) != 1:
        raise ValueError("Decoder frame marker changed")
    code = code.replace(marker, marker + " console.error(i,isPloBurst?1:0);")
    fir = signal.firwin(81, .46, window="blackman")
    high = signal.butter(4, 4000, fs=24000, btype="highpass", output="sos")
    power, bursts, clocks = [], [], []
    for text in LINES:
        run = subprocess.run(["node", "-e", code, "--", text, "A"],
                             capture_output=True, check=True)
        frames = dict(tuple(map(int, line.split())) for line in run.stderr.splitlines())
        offset = 8 + 4 * int.from_bytes(run.stdout[:4], "little")
        clocks.append(run.stdout[:offset].hex())
        x = np.frombuffer(run.stdout[offset:], "<f4")
        y = signal.fftconvolve(x.astype(float), fir, "same")[::2]
        y *= min(.15 / np.mean(y*y)**.5, .86 / max(abs(y)))
        y = signal.sosfilt(high, y)
        for i, burst in frames.items():
            t = i * 240
            if burst:
                # Maximum 2 ms moving power in the 12 ms release.
                z = y[t-144:t+144]**2
                bursts.append(10*np.log10(max(np.convolve(z, np.ones(48)/48, "valid"))))
            elif frames.get(i+1) == 0:
                power.append(y[t:t+240]**2)
    # Fold by the 10 ms hop. Bin one measures coherent 100 Hz power modulation.
    p = np.mean(power, axis=0)
    return dict(hops=len(power), modulation=2*abs(np.fft.rfft(p)[1])/sum(p),
                band_db=10*np.log10(p.mean()), burst_db=bursts, clocks=clocks)


if __name__ == "__main__":
    print(json.dumps(measure(Path(sys.argv[1]) if len(sys.argv) > 1 else DECODER)))
