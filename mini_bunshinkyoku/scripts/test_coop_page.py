#!/usr/bin/env python3
"""co-op module の実ブラウザ試験（Chrome が無い所では skip）。モデルの返事は使わない（決まったコードだけ）。

本物の browser_src_helper.py と assets/browser_src/index.html を、一時の work で動かす:
1. 良いモジュール → 絵が出る（status ok、good に昇格）
2. update が例外 → ページが落として最後に動いた版へ（status dropped / update_error）
3. update が重い（8ms 超が 30 フレーム続く）→ dropped / update_slow。good は前のまま
4. update が無限ループ → 絵が止まる → ヘルパーが終了 → （Rust の代わりに）ヘルパーを再起動 → 最後に動いた版、悪い版は二度と入れない
5. build が無限ループ → CDP が時間切れ → ヘルパー終了 → 再起動で同じく回復
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import coop_code as C  # noqa: E402

CHROME = os.environ.get("MINI_CHROME") or shutil.which("google-chrome") or shutil.which("chromium") or (
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    if Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome").exists() else None)
FFMPEG = shutil.which("ffmpeg")
LIVE = os.environ.get("COOP_PAGE_TEST", "1") != "0"

GOOD = """const white = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.6 });
const parts = [];
for (let i = 0; i < 3; i++) {
  const ball = new THREE.Mesh(new THREE.SphereGeometry(0.75 - i * 0.2, 32, 20), white);
  ball.position.set(0, -0.4 + i * 0.95 - i * i * 0.08, 0);
  scene.add(ball);
  parts.push(ball);
}
const hat = new THREE.Mesh(new THREE.CylinderGeometry(0.28, 0.28, 0.4, 24), new THREE.MeshStandardMaterial({ color: 0x222222 }));
hat.position.set(0, 1.85, 0);
scene.add(hat);
return function update(t, dt) { hat.rotation.y = t; };
"""
BOX = "const b = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial({ color: 0x%s }));\nscene.add(b);\n"
THROWS = BOX % "ff0000" + "return function update(t, dt) { b.rotation.y = t; if (t > 0.5) { b.children[3].position.x = 1; } };\n"
SLOW = BOX % "00ff00" + ("return function update(t, dt) { let s = 0; for (let i = 0; i < 400000; i++) { s = s + Math.sin(i); }"
                         " b.rotation.y = s; };\n")
HANG_UPDATE = BOX % "0000ff" + "return function update(t, dt) { if (t > 0.5) { for (;;) { b.rotation.y = 1; } } };\n"
HANG_BUILD = BOX % "ff00ff" + "for (;;) { b.rotation.y = 1; }\n"


def frame_rgb(work: Path) -> bytes:
    return (work / "browser_src" / "frame.bin").read_bytes()[32:]


@unittest.skipUnless(LIVE and CHROME and FFMPEG, "needs Chrome + ffmpeg")
class PageRuntime(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory(prefix="coop_page_")
        self.work = Path(self.td.name)
        (self.work / "browser_src").mkdir()
        self.proc = None

    def tearDown(self):
        self.stop()
        if os.environ.get("COOP_PAGE_DEBUG"):
            print((self.work / "helper.log").read_text(errors="replace"))
            print({p.name: p.stat().st_size for p in (self.work / "browser_src").iterdir()})
        self.td.cleanup()

    def start(self):
        with open(self.work / "helper.log", "a") as log:
            self.proc = subprocess.Popen([sys.executable, str(HERE / "browser_src_helper.py"), "--work", str(self.work),
                                          "--repo", str(HERE.parent), "--chrome", CHROME], stdout=log,
                                         stderr=subprocess.STDOUT, start_new_session=True)

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        self.proc = None

    def put(self, src: str) -> str:
        body = C.check(src).body
        C.write_module(self.work, body)
        return C.sig_of(body.rstrip("\n") + "\n")

    def status(self) -> dict:
        return C.read_status(self.work)

    def wait(self, pred, secs: float) -> bool:
        end = time.monotonic() + secs
        while time.monotonic() < end:
            if pred():
                return True
            time.sleep(0.2)
        return False

    def good(self) -> str:
        try:
            return (self.work / "browser_src" / "coop_module.good.js").read_text()
        except OSError:
            return ""

    def test_runtime_guards_and_recovery(self):
        good_sig = self.put(GOOD)
        self.start()
        self.assertTrue(self.wait(lambda: self.status().get("state") == "ok" and self.good(), 20), self.status())
        self.assertEqual(self.status()["sig"], good_sig)
        self.assertIn("hat", self.good())

        sig = self.put(THROWS)
        self.assertTrue(self.wait(lambda: self.status() == {"sig": sig, "state": "dropped", "reason": "update_error"}, 10),
                        self.status())
        sig = self.put(SLOW)
        self.assertTrue(self.wait(lambda: self.status().get("sig") == sig and self.status().get("state") in
                                  ("dropped", "hang"), 15), self.status())
        self.assertIn("hat", self.good(), "a dropped module must never become the last good one")

        for bad in (HANG_UPDATE, HANG_BUILD):
            if self.proc is None or self.proc.poll() is not None:
                self.start()
                self.assertTrue(self.wait(lambda: self.status().get("state") == "ok", 20), self.status())
            sig = self.put(bad)
            self.assertTrue(self.wait(lambda: self.proc.poll() is not None, 20), "helper must give up on a frozen page")
            self.assertNotEqual(self.proc.returncode, 0)
            self.start()                                  # what the Rust supervisor does
            bad_file = self.work / "browser_src" / "coop_module.bad"
            self.assertTrue(self.wait(lambda: bad_file.is_file() and sig in bad_file.read_text()
                                      and self.status() == {"sig": good_sig, "state": "ok", "reason": ""}, 20),
                            self.status())
            self.assertEqual(self.status()["sig"], good_sig, "recovered with the last good module")
            self.assertIn(sig, (self.work / "browser_src" / "coop_module.bad").read_text())
            time.sleep(2.0)
            self.assertIsNone(self.proc.poll(), "the bad module must not be loaded again")
        rgb = frame_rgb(self.work)
        self.assertTrue(any(rgb[i] > 200 for i in range(0, len(rgb), 3)), "the snowman (white) is on the frame")

    def test_deny_list_page_copy_runs_things_the_old_allow_list_lacked(self):
        # P 12/5 19:13: NG リスト方式。許可リストに無かった three.js（ArrowHelper / GridHelper / Raycaster / Math.cbrt）が
        # 実ページで動く。NG の名前（Sprite など）はページの写しに入らないので、チェッカーをすり抜けても未定義で落ちる
        src = ("const g = new THREE.GridHelper(6, 6);\nscene.add(g);\n"
               "scene.add(new THREE.ArrowHelper(new THREE.Vector3(0, 1, 0), new THREE.Vector3(0, 0, 0), 1.5, 0xff8800));\n"
               "const r = new THREE.Raycaster();\nr.set(new THREE.Vector3(0, 5, 0), new THREE.Vector3(0, -1, 0));\n"
               "const k = Math.cbrt(27);\nconst b = new THREE.Mesh(new THREE.BoxGeometry(k, k, k), "
               "new THREE.MeshStandardMaterial({ color: 0xffffff }));\nscene.add(b);\n"
               "return function update(t, dt) { b.rotation.y = t; };\n")
        sig = self.put(src)
        self.start()
        self.assertTrue(self.wait(lambda: self.status() == {"sig": sig, "state": "ok", "reason": ""}, 20), self.status())


if __name__ == "__main__":
    unittest.main(verbosity=2)
