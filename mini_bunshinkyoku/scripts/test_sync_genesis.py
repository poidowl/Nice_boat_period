"""Offline station integration test. Run with python3 scripts/test_sync_genesis.py."""
import tempfile
import unittest
from pathlib import Path

import sync_genesis as s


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


if __name__ == "__main__":
    unittest.main()
