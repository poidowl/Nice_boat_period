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


class Packet(unittest.TestCase):
    def setUp(self):
        self.proof = fixture()
        self.proof["marks"] = [[1, 3, 4], [4, 5, 7], [7, 9, 11]]
        self.packet = bytearray(struct.pack("<4sII", b"KKR1", 3, 12))
        self.packet.extend(struct.pack("<6I", 0, 6, 1, 2, 3, 4))
        self.packet.extend(struct.pack("<6I", 6, 9, 4, 4, 5, 7))
        self.packet.extend(struct.pack("<6I", 9, 12, 7, 7, 9, 11))
        self.packet.extend(g.decode(self.proof["pcm_f32"]))

    def test_valid_holds(self):
        g.verify("きょーー", self.proof)
        g.verify_packet("きょーー", self.proof, self.packet)

    def test_cli_cannot_change_a_mark_or_one_sample(self):
        for offset in [0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 44, 48, 56, 80, 84, -1]:
            with self.subTest(offset=offset):
                changed = self.packet.copy()
                changed[offset] ^= 1
                with self.assertRaises(ValueError):
                    g.verify_packet("きょーー", self.proof, changed)
        for packet in (b"", self.packet[:-1], self.packet + b"\0"):
            with self.assertRaises(ValueError):
                g.verify_packet("きょーー", self.proof, packet)

    def test_same_bad_pause_in_both_outputs_rejected(self):
        self.proof["marks"][2] = [8, 9, 11]
        struct.pack_into("<II", self.packet, 68, 8, 8)
        g.verify("きょーー", self.proof)
        with self.assertRaises(ValueError):
            g.verify_packet("きょーー", self.proof, self.packet)
