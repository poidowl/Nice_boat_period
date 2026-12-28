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

    def test_legacy_sync_cannot_inadvertently_stage_or_swap_rust(self):
        for args in [["build"], ["check", "bin"], ["install", "src", "dest"]]:
            for flags in [[], ["--rust", "--blood"]]:
                argv = ["stamp", args[0], "c"*40, *args[1:], *flags]
                with patch("sys.argv", argv), patch("sys.stderr"), self.assertRaises(SystemExit) as fail:
                    c.main()
                self.assertEqual(fail.exception.code, 2)

    def test_blood_requires_both_a_real_probe_and_a_replay(self):
        revision = "b"*40
        output = revision + "\nHUD\n"
        def proc(data):
            return c.subprocess.CompletedProcess([], 0, stdout=data)

        with patch.object(c, "metadata", return_value=({}, output)):
            for probe, audit in [(b"", b"{}"), (c.MYNA_ABI, b"{}"),
                                 (c.MYNA_ABI, b'{"frame":1,"actor":2,"op":1,"observed":1,"ja_flash":0}'),
                                 (c.MYNA_ABI, b'{"frame":1,"actor":1,"op":1,"observed":1}')]:
                with patch.object(c.subprocess, "run", side_effect=[proc(output), proc(probe), proc(audit)]):
                    with self.assertRaises(ValueError):
                        c.check(revision, "studio", blood=True)
            good = b'{"frame":1,"actor":1,"op":1,"observed":1,"ja_flash":0}'
            with patch.object(c.subprocess, "run", side_effect=[proc(output), proc(c.MYNA_ABI), proc(good)]) as run:
                c.check(revision, "studio", blood=True)
                packet = run.call_args.kwargs["input"]
                self.assertEqual(len(packet), 48)
                self.assertEqual(packet[8:10], bytes([18, 1]))

    def test_separate_blood_stage_and_return_to_cargo(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            sources, output = base/"release", base/"live"
            sources.mkdir()
            (base/"myna").mkdir()
            for name in ("mini_bunshinkyoku", *c.SIDECARS):
                (sources/name).write_text("rust")
            (base/"myna/mini_bunshinkyoku").write_text("blood")
            with patch.object(c, "check") as verify:
                c.install("a"*40, sources, output, blood=True)
                self.assertTrue(verify.call_args.kwargs["blood"])
                self.assertEqual((output/"mini_bunshinkyoku").read_text(), "blood")
                self.assertTrue(all((output/name).read_text()=="rust" for name in c.SIDECARS))
                with patch.object(c, "check", side_effect=ValueError("bad candidate")):
                    with self.assertRaises(ValueError):
                        c.install("a"*40, sources, output)
                self.assertEqual((output/"mini_bunshinkyoku").read_text(), "blood")
                c.install("a"*40, sources, output)
                self.assertEqual((output/"mini_bunshinkyoku").read_text(), "rust")
            with self.assertRaises(ValueError):
                c.stage_blood(None, {})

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
