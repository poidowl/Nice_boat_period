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
MAX_FRAMES = 3000


def decode(raw):
    if not isinstance(raw, str) or len(raw) > MAX_FRAMES * 480 * 4 * 2:
        raise ValueError("oversized or missing speech proof bytes")
    return base64.b64decode(raw, validate=True)


def verify(reading, result):
    # Exact ordered spelling, not merely the same count.
    wanted = CASES[reading]
    if result.get("moras") != wanted:
        raise ValueError("Genesis mora identity/order mismatch: " + reading)
    score = decode(result.get("fs01"))
    base_score = decode(result.get("before_fs01"))
    pcm = decode(result.get("pcm_f32"))
    base_pcm = decode(result.get("before_pcm_f32"))
    if score != base_score or pcm != base_pcm:
        raise ValueError("clock projection must not modify score or PCM: " + reading)
    if len(score) < 16:
        raise ValueError("truncated FS01")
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


def verify_probe(run, folder, path):
    for reading in CASES:
        # Never give the expected output to the candidate.
        request = json.dumps({"reading": reading}, ensure_ascii=False).encode()
        raw = run("node", "source/" + path, cwd=folder, data=request, timeout=8)
        if len(raw) > 4 * MAX_FRAMES * 480 * 4:
            raise ValueError("oversized clock probe output")
        verify(reading, json.loads(raw))
