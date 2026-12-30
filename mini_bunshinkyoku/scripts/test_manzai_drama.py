import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock

from manzai_drama import Lab, observe
from manzai_loop import Show


class Drama(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.lab = Lab(self.root)
        self.lab.queue(1, "robo", "赤い丸")
        self.lab.queue(2, "maru3", "青や")
        self.lab.poll({1: {"status":"aired"}, 2: {"status":"aired"}})

    def test_counterfactual(self):
        pair = self.lab.pair
        self.assertEqual(observe(pair, ["ctx.fillStyle = red"])["move"], "ECHO")
        self.assertEqual(observe(pair, ["ctx.arc("])["move"], "PICK UP")
        self.assertEqual(observe(pair, ["ctx.rotate("])["move"], "TURN")
        self.assertIsNone(observe(pair, []))
        self.assertIsNone(observe(list(pair)[1:], ["ctx.arc("]))

    def test_chime_and_ahead(self):
        show = Mock()
        show.work = self.root
        show.night_sleep_on.return_value = False
        show._mac_spoke_count = 0
        show.lines = []
        show._pending_mc_code = {"edit_added":["ctx.rotate(angle)"]}
        show.drama = self.lab
        show.mc_brain.last_meta = {}
        show.mc_brain.narrate_code_change_bilingual.return_value = "回転や", "It's spinning"
        show.say_mc.return_value = 3
        Show._maybe_mc_chime(show, "topic")
        self.assertIn("motion", show.mc_brain.narrate_code_change_bilingual.call_args.kwargs["stage_note"][0])
        self.assertEqual(self.lab.cue()["move"], "TURN")
        self.lab.queue(4, "robo", "飛ぶで")
        self.assertIsNone(self.lab.cue())
        self.lab.poll({3:{"status":"queued"},4:{"status":"aired"}})
        self.assertEqual(self.lab.counts, [0]*4)
        self.lab.poll({3:{"status":"aired"},4:{"status":"aired"}})
        self.assertEqual(self.lab.counts, [1,1,0,0])
        self.assertEqual(self.lab.plan(["ctx.arc("])["arm"], "CONTROL")
        self.assertEqual(Lab(self.root).counts, [1,1,0,0])
        data = (self.root/"genesis_drama.jsonl").read_text()
        self.assertEqual(json.loads(data)["mc"], ["MOTION"])
        self.assertNotIn("angle", data)
        self.assertEqual(len((self.root/"genesis_drama.panel").read_text().splitlines()), 9)

    def test_skipped_and_switch(self):
        self.lab.queue(3,"mc","丸", self.lab.plan(["ctx.arc("]))
        self.lab.queue(4,"robo","丸")
        self.lab.poll({3:{"status":"skipped"},4:{"status":"aired"}})
        self.assertEqual(self.lab.counts,[0]*4)
        (self.root/"genesis_drama.off").touch()
        self.assertIsNone(self.lab.plan(["ctx.arc("]))

    def test_without_mc_endpoint(self):
        from types import SimpleNamespace
        show = Show.__new__(Show)
        show.work = self.root
        show.a = SimpleNamespace(no_mc=False, mc_every=1)
        show._mac_spoke_count = 0
        show.drama = self.lab
        show.mc_brain = Mock()
        show.mc_brain.enabled.return_value = False
        show.night_sleep_on = lambda: False
        show._pending_mc_code = {"edit_added":["ctx.arc(1,2,3)"]}
        show.say_mc = Mock(return_value=3)
        show._maybe_mc_chime("topic")
        self.assertIn("形", show.say_mc.call_args.args[0])
        self.assertEqual(self.lab.cue()["target"], "SHAPE")
        show.a.no_mc = True
        self.assertFalse(show._drama_local())
