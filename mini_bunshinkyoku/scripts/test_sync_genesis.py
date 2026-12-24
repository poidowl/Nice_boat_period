"""Offline station integration test. Run with python3 scripts/test_sync_genesis.py."""
import hashlib
import json
import os
import subprocess
from unittest.mock import patch
import tempfile
import unittest
from pathlib import Path

import sync_genesis as s


class IndependentStation(unittest.TestCase):
    def test_pin_requires_verified_tree_and_pair(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            key = s.release_id({"entry":b"selected"})
            active = dict(id=key, kokoro="pair", kokoro_format="dm02")
            args = root, active, "remote", "other", "pair", "dm02"
            self.assertIsNone(s.audition_status(*args))
            (root/"dm02-audition.id").write_text(key)
            folder = root/"Genesis"/key
            folder.mkdir(parents=True)
            (folder/"entry").write_bytes(b"selected")
            status = s.audition_status(*args)
            self.assertEqual((status["version"],status["candidate"],status["changed"]), (key,"other",False))
            for pair, mode in [("wrong","dm02"),("pair","fs01")]:
                with self.assertRaises(ValueError):
                    s.audition_status(*args[:4],pair,mode)
            (folder/"entry").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                s.audition_status(*args)

    def test_explicit_fs01_after_dm02(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, KOKORO_FORMAT="fs01"):
            root = Path(tmp)
            pointer = root/"Genesis.json"
            current = dict(id="selected", kokoro="pair", kokoro_format="dm02")
            s.publish(pointer, dict(active=current))
            with patch.object(s, "run", return_value=b"revision"), patch.object(
                s, "release_dependencies", return_value={"source/"+s.KOKORO_ENTRY: b"entry"}
            ), patch.object(s, "kokoro_pair", return_value="pair"), patch.object(s, "verify_genesis", return_value=True) as check:
                del os.environ["KOKORO_FORMAT"]
                with self.assertRaises(ValueError):
                    s.stage(root, root, "Genesis", "Genesis", {})
                self.assertEqual(s.read(pointer)["active"], current)
                os.environ["KOKORO_FORMAT"] = "fs01"
                self.assertTrue(s.stage(root, root, "Genesis", "Genesis", {})["changed"])
                check.assert_called_once()
                state = s.read(pointer)
                self.assertEqual(state["active"].get("kokoro_format", "fs01"), "fs01")
                self.assertEqual(state["active"]["rules"], "ON")
                self.assertEqual(state["previous"], current)

    def test_gate_rejects_symbolic_fallback(self):
        from types import SimpleNamespace
        with tempfile.TemporaryDirectory() as tmp, patch.object(s,"run"), patch.object(s.subprocess,"run") as cli:
            cli.side_effect = [SimpleNamespace(returncode=0,stdout=b"KKR1"+v*1920) for v in [b"a",b"b"]]
            with self.assertRaisesRegex(ValueError,"must require the fitted voice"):
                s.verify_independent_dm02(Path(tmp))

    def test_untrusted_release_cannot_skip_station_gate(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ,KOKORO_FORMAT="dm02"):
            folder = Path(tmp)
            test = "test/candidate.mjs"
            probe = "concepts/genesis/kokoro/station-probe.mjs"
            (folder/"release.json").write_text(json.dumps(dict(abi=1,clock_probe=probe,
                files=[test,probe,s.KOKORO_ENTRY], tests=[test])))
            with patch.object(s,"run"), patch.object(s,"verify_independent_dm02",side_effect=ValueError("blocked")), patch.object(s,"verify_probe") as clock:
                with self.assertRaisesRegex(ValueError,"blocked"):
                    s.verify_genesis(folder)
                clock.assert_not_called()


class Releases(unittest.TestCase):
    def test_switch_failure_and_hold(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root/"lab"
            repo.mkdir()

            def git(*args):
                s.run("git", "-c", "user.name=Test", "-c", "user.email=station@example.org",
                      *args, cwd=repo)

            git("init", "-b", "Genesis")
            for path in list(s.GENESIS.values()) + list(s.NEON):
                file = repo/path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("// fixture\n")
            renderer = repo/s.GENESIS["render.cjs"]

            def deploy(js):
                renderer.write_text(js)
                git("add", ".")
                git("commit", "-m", "next")
                git("branch", "-f", "Neon")
                return s.sync(root, repo.as_uri())

            good = """const n=require('fs').readFileSync(0).readUInt32LE(8)
const out=new Float32Array(n)
out[0]=0.25
process.stdout.write(Buffer.from(out.buffer))
"""
            self.assertTrue(deploy(good))
            pointer = root/"Genesis.json"
            initial = s.read(pointer)["active"]
            self.assertTrue(s.sync(root, repo.as_uri()))
            self.assertFalse(s.read(root/"status.json")["branches"]["Genesis"]["changed"])
            self.assertFalse(deploy("process.exit(1)"))
            self.assertEqual(initial, s.read(pointer)["active"])
            self.assertTrue(deploy(good.replace("0.25", "0.5")))
            current = s.read(pointer)["active"]
            self.assertNotEqual(current, initial)
            bridge = (Path(__file__).resolve().parents[1]/"src/kuda/genesis.cjs").read_text()
            js = bridge[bridge.index("function stationVoice("):] + """
const assert=require('node:assert/strict')
const data=Buffer.alloc(16)
data.writeUInt32LE(5,8)
const read=()=>stationVoice(data,()=>[42],process.cwd())[0]
assert.equal(read(),0.5)
const fs=require('node:fs')
fs.writeFileSync('off','')
assert.equal(read(),42)
fs.unlinkSync('off')
const id=require('./Genesis.json').active.id
fs.writeFileSync('Genesis/'+id+'/render.cjs','process.stdout.write(Buffer.alloc(20))')
assert.equal(read(),42)
assert.equal(require('./last-render.json').renderer,'embedded')
"""
            s.run("node", "-e", js, cwd=root)
            self.assertTrue(s.sync(root, repo.as_uri(), rollback=True))
            self.assertTrue((root/"hold").exists())
            self.assertTrue(s.sync(root, repo.as_uri()))
            self.assertEqual(initial, s.read(pointer)["active"])

    def test_manifest_updates_dependencies_and_retains_last_good(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = root/"lab"
            repo.mkdir()
            def git(*args):
                s.run("git", "-c", "user.name=Test", "-c", "user.email=station@example.org",
                      *args, cwd=repo)
            def put(path, value):
                f = repo/path
                f.parent.mkdir(parents=True, exist_ok=True)
                f.write_text(value)
            def stage():
                git("add", ".")
                git("commit", "-m", "release")
                git("branch", "-f", "Neon")
                return s.sync(root, repo.as_uri())
            git("init", "-b", "Genesis")
            for path in list(s.GENESIS.values()) + list(s.NEON):
                put(path, "// fixture")
            dep = "concepts/genesis/on_air/runtime.cjs"
            test = "concepts/genesis/on_air/runtime.test.cjs"
            put(dep, "module.exports=0.25")
            put(test, "const {test}=require('node:test');test('positive',()=>require('node:assert/strict').ok(require('./runtime.cjs')>0))")
            spec = {"abi": 1, "files": [dep, test], "tests": [test]}
            put(s.RELEASE_PATH, json.dumps(spec))
            put(s.GENESIS["render.cjs"], """
const n=require('fs').readFileSync(0).readUInt32LE(8)
const out=new Float32Array(n)
out[0]=require('./source/concepts/genesis/on_air/runtime.cjs')
process.stdout.write(Buffer.from(out.buffer))
""")
            self.assertTrue(stage())
            pointer = root/"Genesis.json"
            old = s.read(pointer)["active"]
            self.assertTrue(old["manifest"])
            put(dep, "module.exports=0.5")
            self.assertTrue(stage())  # dependency-only change must activate
            active = s.read(pointer)["active"]
            self.assertNotEqual(old["id"], active["id"])
            self.assertNotEqual(old["commit"], active["commit"])
            dest = root/"Genesis"/active["id"]
            self.assertEqual("module.exports=0.5", (dest/("source/"+dep)).read_text())
            put(dep, "module.exports=-1")
            self.assertFalse(stage())  # manifest-declared test rejects
            self.assertEqual(active, s.read(pointer)["active"])
            put(dep, "module.exports=0.5")
            put(test, "require('node:fs').writeFileSync(__dirname+'/runtime.cjs', 'module.exports=0.75')")
            self.assertFalse(stage())  # tests cannot mutate a content-addressed release
            self.assertEqual(active, s.read(pointer)["active"])
            put(s.RELEASE_PATH, json.dumps({**spec, "files": [dep, test, "concepts/genesis/../secret.js"]}))
            self.assertFalse(stage())
            self.assertEqual(active, s.read(pointer)["active"])
            (repo/s.RELEASE_PATH).unlink()
            self.assertFalse(stage())  # no silent downgrade
            self.assertEqual(active, s.read(pointer)["active"])

    def test_clock_probe_is_run_before_activation(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            source = folder/"source/concepts/genesis/kokoro"
            source.mkdir(parents=True)
            probe = "concepts/genesis/kokoro/probe.mjs"
            test = "concepts/genesis/kokoro/gate.test.mjs"
            (source/"gate.test.mjs").write_text("import test from 'node:test'; test('author tests pass',()=>{});")
            (source/"probe.mjs").write_text("console.log(JSON.stringify({moras:['きょーー']}))")
            (folder/"release.json").write_text(json.dumps({"abi": 1, "files": [probe, test], "tests": [test], "clock_probe": probe}))
            # Even a successful author test suite cannot let a bad projection through.
            with self.assertRaisesRegex(ValueError, "mora identity/order mismatch"):
                s.verify_genesis(folder)

    def test_private_pair_uses_exact_bytes_and_requires_coherent_units(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            folder = Path(tmp)
            laws = folder/"voice.laws.json"
            units = folder/"units.json"
            laws.write_bytes(b"{}")
            units.write_bytes(b"{}")
            with self.assertRaises(ValueError):
                s.kokoro_pair()
            def pin(path):
                return hashlib.sha256(path.read_bytes()).hexdigest()
            os.environ.update(KOKORO_DIR=tmp, KOKORO_LAWS_SHA256=pin(laws),
                              KOKORO_UNITS_SHA256=pin(units))
            # Both hashes match but the two files have no link.
            with self.assertRaises(ValueError):
                s.kokoro_pair()
            units.write_text(json.dumps(dict(model=pin(laws))))
            os.environ["KOKORO_UNITS_SHA256"] = pin(units)
            key = s.kokoro_pair()
            self.assertEqual(len(key), 64)
            profiles = folder/"kokoro-pairs"
            profiles.mkdir()
            profile = profiles/(key + ".json")
            profile.write_text(json.dumps(dict(KOKORO_DIR=tmp, KOKORO_LAWS_SHA256=pin(laws),
                KOKORO_UNITS_SHA256=pin(units), credit="VOICEVOX:満別花丸")))
            profile.chmod(0o600)
            (profiles/"selected").write_text(key)
            os.environ["KOKORO_FORMAT"] = "fs01"
            os.environ["KOKORO_UNITS_SHA256"] = "0"*64
            s.selected_pair(folder/"engines")
            self.assertEqual(s.kokoro_pair(), key)
            profile.chmod(0o644)
            with self.assertRaises(ValueError):
                s.selected_pair(folder/"engines")
            laws.write_bytes(b"{}\n")
            with self.assertRaisesRegex(ValueError, "^Kokoro private pair unavailable or mismatched$"):
                s.kokoro_pair()

    def test_fs01_credit_follows_active_pair(self):
        from render_sub_pgm import subtitle_model_credit
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, HOME=tmp):
            folder = Path(tmp)/".local/share/nukumi-genesis"
            root = folder/"engines"
            profiles = folder/"kokoro-pairs"
            profiles.mkdir(parents=True)
            files = {"source/" + s.KOKORO_ENTRY: b"process.stdout.write('ok')",
                     "release.json": json.dumps(dict(abi=1, clock_probe=s.KOKORO_ENTRY,
                                                      files=[s.KOKORO_ENTRY])).encode()}
            version = s.release_id(files)
            for name, body in files.items():
                dest = root/"Genesis"/version/name
                dest.parent.mkdir(parents=True, exist_ok=True)
                dest.write_bytes(body)
            active = dict(manifest=True, commit="0"*40, model=False, id=version)
            launch = (Path(__file__).resolve().parents[1]/"src/kuda/kokoro_start.cjs").read_text()
            def run():
                return subprocess.run(["node", "-e", launch], capture_output=True, timeout=5,
                                      env=dict(PATH=os.environ["PATH"], HOME=tmp))
            os.environ["KOKORO_FORMAT"] = "fs01"
            for i, (credit, tag, model) in enumerate([
                ("VOICEVOX:あいえるたん", b"FS01-AIERU", None),
                ("VOICEVOX:満別花丸", b"FS01-HANAMARU", "KOKORO_FS01_CREDIT"),
                ("VOICEVOX:春日部つむぎ", b"FS01-TSUMUGI", "KOKORO_FS01_TSUMUGI"),
            ]):
                pair = folder/str(i)
                pair.mkdir()
                laws = str(i).encode()
                pin = hashlib.sha256(laws).hexdigest()
                units = json.dumps(dict(model=pin)).encode()
                (pair/"voice.laws.json").write_bytes(laws)
                (pair/"units.json").write_bytes(units)
                unit_pin = hashlib.sha256(units).hexdigest()
                key = hashlib.sha256((pin + ":" + unit_pin).encode()).hexdigest()
                profile = profiles/(key + ".json")
                data = dict(KOKORO_DIR=str(pair), KOKORO_LAWS_SHA256=pin,
                            KOKORO_UNITS_SHA256=unit_pin, credit=credit)
                profile.write_text(json.dumps(data))
                profile.chmod(0o600)
                (profiles/"selected").write_text(key)
                s.selected_pair(root)
                if i:
                    self.assertEqual(run().stderr, previous_tag)
                s.publish(root/"Genesis.json", dict(active=dict(active, kokoro=key)))
                result = run()
                self.assertEqual((result.returncode, result.stdout, result.stderr), (0, b"ok", tag))
                previous_tag = tag
                if model is None:  # persistent HUD credit
                    continue
                self.assertEqual(subtitle_model_credit("司会", model), credit)
                self.assertEqual(subtitle_model_credit("別人", model), "")
            profile.write_text(json.dumps(dict(data, credit="VOICEVOX:unknown")))
            with self.assertRaises(ValueError):
                s.selected_pair(root)
            self.assertEqual(run().returncode, 40)

    def test_pair_only_reuses_previous_release_without_fetch_or_hold(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(s, "kokoro_pair", return_value="b"), \
                patch.object(s, "verify_previous") as verify, patch.object(s, "run", side_effect=AssertionError):
            root = Path(tmp)/"engines"
            root.mkdir()
            path = root/"Genesis.json"
            a = dict(id="same", kokoro="a")
            b = dict(a, kokoro="b")
            s.publish(path, dict(active=a, previous=dict(b, id="different")))
            with self.assertRaises(ValueError):
                s.sync(root, "", pair_only=True)
            s.publish(path, dict(active=a, previous=b))
            self.assertTrue(s.sync(root, "", pair_only=True))
            verify.assert_called_once_with(root, b)
            self.assertEqual(s.read(path)["active"], b)
            self.assertFalse((root/"hold").exists())

    def test_rollback_rejects_an_unexpected_file_before_running_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            key = s.release_id({"render.cjs": b"// fixture"})
            old = root/"Genesis"/key
            old.mkdir(parents=True)
            (old/"render.cjs").write_text("// fixture")
            pointer = root/"Genesis.json"
            s.publish(pointer, {"active": {"id": "active"}, "previous": {"id": key}})
            before = pointer.read_bytes()
            (old/"extra.js").write_text("// unexpected")
            with self.assertRaisesRegex(ValueError, "previous release changed"):
                s.sync(root, "", rollback=True)
            self.assertEqual(pointer.read_bytes(), before)
            self.assertFalse((root/"hold").exists())

    def test_kokoro_needs_independent_clock_probe(self):
        dep = "concepts/genesis/kokoro/voice.mjs"
        test = "concepts/genesis/kokoro/test.mjs"
        probe = "concepts/genesis/kokoro/station-probe.mjs"
        spec = {"abi": 1, "files": [dep, test, probe], "tests": [test]}
        with self.assertRaises(ValueError):
            s.manifest(json.dumps(spec).encode())
        s.manifest(json.dumps({**spec, "clock_probe": probe}).encode())

    def test_manifest_rejects_invalid_paths_and_types(self):
        for item in ["../bad.mjs", "/tmp/evil.cjs", "data/voice.mjs",
                     "concepts/genesis/voice.json", "concepts/genesis/x/../bad.mjs",
                     "concepts/genesis//bad.mjs", "concepts/genesis/bad\\name.mjs",
                     ["concepts/genesis/a.mjs"]]:
            with self.subTest(item=item):
                with self.assertRaises(ValueError):
                    s.manifest(json.dumps({"abi": 1, "files": [item], "tests": [item]}).encode())



if __name__ == "__main__":
    unittest.main()
