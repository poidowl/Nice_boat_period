"""Independent station clock checks for a candidate's actual speech probe.

The probe calls the same release entry point as the station, not a separately
generated mock. Inputs below are authored locally; no published recording or
broadcast utterance is used. The candidate returns its original score/PCM and
the output of its station-clock projection for byte comparison.
"""
import base64
import json
import math
import struct

CASES = {
    "きょー": ["きょ", "ー"],
    "きょーー": ["きょ", "ー", "ー"],
    "きょーーー": ["きょ", "ー", "ー", "ー"],
    "あーー、きょーー": ["あ", "ー", "ー", "きょ", "ー", "ー"],
    "みゅーー": ["みゅ", "ー", "ー"],
    "あっっけ": ["あ", "っ", "っ", "け"],
    "あっ": ["あ", "っ"],
    "あっ、け": ["あ", "っ", "け"],
}
DM02_CASES = {**CASES, "えっ…っ": ["え", "っ", "っ"]}
MAX_FRAMES = 3000
KOKORO_ENTRY = "concepts/genesis/kokoro/runtime.mjs"


def decode(raw):
    if not isinstance(raw, str) or len(raw) > MAX_FRAMES * 480 * 4 * 2:
        raise ValueError("oversized or missing speech proof bytes")
    return base64.b64decode(raw, validate=True)


def verify(reading, result, *, dm02=False):
    # Exact ordered spelling, not merely the same count.
    wanted = DM02_CASES[reading]
    if result.get("moras") != wanted:
        raise ValueError("Genesis mora identity/order mismatch: " + reading)
    kind = "dm02" if dm02 else "fs01"
    score = decode(result.get(kind))
    base_score = decode(result.get("before_" + kind))
    pcm = decode(result.get("pcm_f32"))
    base_pcm = decode(result.get("before_pcm_f32"))
    if score != base_score or pcm != base_pcm:
        raise ValueError("clock projection must not modify score or PCM: " + reading)
    if len(score) < 16:
        raise ValueError("truncated score")
    if dm02:
        magic, version, rate, hop, frames = struct.unpack_from("<4sHIHI", score)
        if (magic != b"DM02" or version != 1 or rate != 48000 or hop != 480 or not 1 <= frames <= MAX_FRAMES
                or len(score) != 16 + 8 * frames or len(pcm) != 1920 * frames):
            raise ValueError("invalid DM02/PCM clock")
    else:
        magic, rate, samples, frames = struct.unpack_from("<4sIII", score)
        if (magic != b"FS01" or rate != 48000 or not 1 <= frames <= MAX_FRAMES
                or samples != 480 * frames or len(score) != 16 + 132 * frames
                or len(pcm) != 4 * samples):
            raise ValueError("invalid FS01/PCM clock")
    lo, hi = math.inf, -math.inf
    for (value,) in struct.iter_unpack("<f", pcm):
        if not math.isfinite(value) or not -100 < value < 100:
            raise ValueError("invalid PCM samples")
        lo, hi = min(lo, value), max(hi, value)
    if hi-lo <= 1e-6:
        raise ValueError("silent or constant PCM")
    marks = result.get("marks")
    if not isinstance(marks, list) or len(marks) != len(wanted):
        raise ValueError("missing mora timestamps")
    previous_end = 0
    for note in marks:
        if (not isinstance(note, list) or len(note) != 3 or
                any(type(v) is not int for v in note)):
            raise ValueError("invalid mora timestamp tuple")
        left, centre, end = note
        if not 0 <= previous_end <= left < centre < end <= frames:
            raise ValueError("mora clock violates ordered interior-centre contract")
        previous_end = end
    return True


def verify_packet(reading, proof, packet):
    """Check actual CLI output against the station's text and the verified probe."""
    wanted = DM02_CASES[reading]
    pcm = decode(proof["pcm_f32"])
    size = 12 + 24 * len(wanted)
    header = struct.pack("<4sII", b"KKR1", len(wanted), len(pcm) // (4 * 480))
    if len(packet) != size + len(pcm) or packet[:12] != header or packet[size:] != pcm:
        raise ValueError("KKR1 header, size or PCM mismatch")
    cursor, previous = 0, 0
    frames = len(pcm) // (4 * 480)
    for i, name in enumerate(wanted):
        pause = reading[cursor:cursor+1] in {"、", "…"}
        cursor += int(pause)
        start = len(reading[:cursor].encode())
        cursor += len(name)
        stop = len(reading[:cursor].encode())
        a, b, left, onset_end, centre, end = struct.unpack_from("<6I", packet, 12 + 24*i)
        # In these eight readings only these moras have a separate onset.
        onset = name in {"きょ", "みゅ", "け"}
        if ((a, b) != (start, stop) or [left, centre, end] != proof["marks"][i]
                or not 0 < left <= onset_end < centre < end < frames
                or centre != (onset_end + end) // 2 or (onset_end > left) != onset
                or (i and (previous < left) != pause)):
            raise ValueError("KKR1 source or clock mismatch")
        previous = end


def verify_probe(run, folder, path, *, kokoro=False, dm02=False):
    kana = str.maketrans({i: i + 96 for i in range(ord("ぁ"), ord("ゖ") + 1)})
    for reading, wanted in (DM02_CASES if dm02 else CASES).items():
        # Only the reading goes to the probe. The CLI gets the actual station input.
        request = json.dumps({"reading": reading}, ensure_ascii=False).encode()
        args = ["--dm02"] if dm02 else []
        raw = run("node", "source/" + path, *args, cwd=folder, data=request, timeout=8)
        if len(raw) > 4 * MAX_FRAMES * 480 * 4:
            raise ValueError("oversized clock probe output")
        proof = json.loads(raw)
        verify(reading, proof, dm02=dm02)
        if kokoro:
            moras = [m.translate(kana) for m in wanted]
            data = json.dumps({"text": reading, "moras": moras}, ensure_ascii=False).encode()
            args = ["--dm02"] if dm02 else ["--sieve", "model.json"] if (folder/"model.json").is_file() else []
            packet = run("node", "source/" + KOKORO_ENTRY, *args, cwd=folder, data=data, timeout=8)
            verify_packet(reading, proof, packet)
