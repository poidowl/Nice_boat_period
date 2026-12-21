import itertools
import unittest
from unittest.mock import patch
from pathlib import Path
import tempfile
import build_stamp_contract as c


class Contract(unittest.TestCase):
    def test_finite_equality_model(self):
        expected = "a"*40 + "\n#189 · aaaaaaa · 12/21 13:15 JST\n"
        stale = "b"*40 + "\n#188 · bbbbbbb · 12/21 13:14 JST\n"
        for full, label, rc in itertools.product(
                ("", expected.splitlines()[0], stale.splitlines()[0]),
                ("", expected.splitlines()[1], stale.splitlines()[1]), (0, 1)):
            actual = full + "\n" + label + "\n"
            self.assertEqual(c.accepts(rc, actual, expected),
                             rc == 0 and full == expected.splitlines()[0] and label == expected.splitlines()[1])
        self.assertFalse(c.accepts(0, "", expected))
        self.assertFalse(c.accepts(0, "", ""))

    def test_bad_candidate_preserves_previous_binary(self):
        with tempfile.TemporaryDirectory() as d:
            src, dst = Path(d)/"src", Path(d)/"dst"
            src.mkdir(); dst.mkdir()
            for n in ("mini_bunshinkyoku", "yosouya_kouzu", "mimi_kansa", "daihon_kobo"):
                (src/n).write_text("bad"); (dst/n).write_text("old")
            with patch.object(c, "check", side_effect=ValueError("bad stamp")):
                with self.assertRaises(ValueError):
                    c.install("a"*40, src, dst)
            self.assertEqual((dst/"mini_bunshinkyoku").read_text(), "old")
            self.assertEqual(sorted(x.name for x in dst.iterdir()), sorted(x.name for x in src.iterdir()))

    def test_expected_identity_from_git(self):
        rev = c.git("rev-parse", "HEAD")
        env, expected = c.metadata(rev)
        self.assertTrue(expected.startswith(rev + "\n"))
        self.assertTrue(expected.endswith(" JST\n"))
        self.assertEqual(env["BUILD_STAMP_REVISION"], rev)
        with self.assertRaises(ValueError):
            c.metadata("0"*40)


if __name__ == "__main__":
    unittest.main()
