"""Offline end-to-end station lab tests, including the actual Node bridge."""
import json
from pathlib import Path
import shutil
import struct
import tempfile
import unittest
from unittest.mock import patch

import voice_lab as lab
import sync_genesis as sync


class LabTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.lab = self.root/"lab"
        self.release = "a"*64
        folder = self.root/"Genesis"/self.release
        folder.mkdir(parents=True)
        scripts = Path(__file__).resolve().parent
        shutil.copyfile(scripts/"band.cjs", folder/"band.cjs")
        # The mock renderer maps a single partial to a non-flat test tone.
        (folder/"render.cjs").write_text("""
const code=require('fs').readFileSync(0)
const x=new Float32Array(code.readUInt32LE(8))
for(let i=0;i<x.length;i++) x[i]=Math.sin(.15*i)*code[18]/1000
process.stdout.write(Buffer.from(x.buffer))
""")
        sync.publish(self.root/"Genesis.json",dict(active=dict(id=self.release,model=False)))
        src = (scripts.parent/"src/kuda/genesis.cjs").read_text()
        self.js = src[src.index("function stationVoice("):]+"""
const pcm=stationVoice(require("fs").readFileSync(0),()=>[0,0],process.cwd())
console.log(pcm[1])
"""
        self.score = (struct.pack("<4sIII", b"FS01", 48000, 24000, 50)+
                      (struct.pack("<HBB",16000,178,31)+bytes(128))*50)

    def speak(self):
        return float(sync.run("node","-e",self.js,cwd=self.root,data=self.score))

    def test_capture_and_selection(self):
        self.assertEqual(lab.tick(self.root),"waiting-score")
        base = self.speak()
        self.assertEqual(self.score,(self.lab/"sample.koe").read_bytes())
        self.assertEqual(lab.tick(self.root),"ready")
        self.assertEqual(self.speak(),base)
        latest = sync.read(self.lab/"latest.json")
        self.assertEqual(latest["outcomes"]["bright"]["changed_bytes"],50)
        self.assertFalse((self.lab/"sample.koe").exists())
        lab.tick(self.root,"bright")
        self.assertGreater(self.speak(),base)
        self.assertEqual(sync.read(self.root/"last-render.json")["trial"],"bright")
        lab.tick(self.root,"soft")
        self.assertLess(self.speak(),base)
        air = sync.read(self.lab/"air.json")
        sync.publish(self.lab/"air.json",dict(air,release="b"*64))
        self.assertEqual(self.speak(),base)
        sync.publish(self.lab/"air.json",dict(air,until=1))
        self.assertEqual(self.speak(),base)
        sync.publish(self.lab/"air.json",air)
        (self.lab/"off").touch()
        self.assertEqual(self.speak(),base)
        self.assertEqual(lab.tick(self.root),"paused")
        self.assertFalse((self.lab/"air.json").exists())

    def test_rotation_excludes_failures_and_does_not_advance_per_utterance(self):
        self.lab.mkdir()
        recipes = dict(base=None, **lab.DEFAULT)
        item = dict(run="a",release=self.release,time=100,
                    outcomes=dict(base={},bright=dict(error="failed"),
                                  soft=dict(recipe=recipes["soft"],audible_change_possible=True,rms_delta_db=.2)))
        def choose():
            return lab.choose(self.lab,item,recipes,"rotate",60,100)["name"]
        self.assertEqual(choose(),"base")
        item["run"]="b"
        self.assertEqual(choose(),"soft")
        self.assertEqual(choose(),"soft")
        item["outcomes"]["soft"]["rms_delta_db"]=2
        self.assertEqual(choose(),"base")

    def test_institute_cooldown(self):
        self.lab.mkdir()
        script=self.root/"concepts/genesis/institute.py"
        script.parent.mkdir(parents=True)
        script.write_text("print('ok')")
        (self.root/"corpus.json").write_text("[]")
        spec=dict(institute=dict(checkout=str(self.root),corpus=str(self.root)))
        with patch("voice_lab.subprocess.run",return_value=lab.subprocess.CompletedProcess([],0,"ok")) as call:
            lab.institute(self.lab,spec,2)
            lab.institute(self.lab,spec,2)
            self.assertEqual(call.call_count,1)
        self.assertEqual(sync.read(self.lab/"institute.json")["state"],"complete")


if __name__=="__main__":
    unittest.main()
