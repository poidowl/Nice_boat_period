import base64
import copy
import struct
import unittest

import genesis_clock_gate as g


def fixture():
    frames = 12
    packed = struct.pack("<4sIII", b"FS01", 48000, frames * 480, frames) + bytes(132 * frames)
    pcm = struct.pack("<f", 0.125) + bytes(4 * (frames * 480 - 1))
    enc = lambda x: base64.b64encode(x).decode()
    return {"moras": ["きょ", "ー", "ー"], "marks": [[0, 2, 4], [4, 6, 8], [8, 10, 12]],
            "fs01": enc(packed), "before_fs01": enc(packed),
            "pcm_f32": enc(pcm), "before_pcm_f32": enc(pcm)}


class Clock(unittest.TestCase):
    def test_valid_three_mora_projection(self):
        self.assertTrue(g.verify("きょーー", fixture()))

    def test_bad_identity_count_timing_or_audio_rejected(self):
        variants = {
            "moras": [["きょーー"], ["きゅ", "ー", "ー"], ["きょ", "ー"]],
            "marks": [[[0, 2, 4]], [[0, 0, 4], [4, 6, 8], [8, 10, 12]],
                      [[0, 2, 4], [3, 5, 8], [8, 10, 12]],
                      [[0, 2, 4], [4, 6, 8], [8, 10, 13]]],
            "before_fs01": [base64.b64encode(b"wrong").decode()],
            "before_pcm_f32": [base64.b64encode(b"wrong").decode()],
        }
        for field, values in variants.items():
            for value in values:
                with self.subTest(field=field, value=value):
                    result = copy.deepcopy(fixture())
                    result[field] = value
                    with self.assertRaises(ValueError):
                        g.verify("きょーー", result)
