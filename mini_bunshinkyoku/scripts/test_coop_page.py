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

    def test_stage_clear_under_camera_motion(self):
        self.put("""
const ctx = STAGE.canvas2d().ctx;
return function update(t, dt) {
  ctx.save();
  ctx.fillStyle = STAGE.hex(0xff4433);
  ctx.fillRect(8, 80, 40, 40);
  ctx.translate(64, 32); ctx.scale(0.5, 0.5);
  STAGE.clear(0x10131a);
  ctx.fillStyle = STAGE.hex(0xff4433);
  ctx.fillRect(8, 80, 40, 40);
  ctx.restore();
};
""")
        self.start()

        def red(x, y):
            try:
                data = frame_rgb(self.work)
            except FileNotFoundError:
                return False
            i = (390 * y + x) * 3
            return len(data) >= 2 * 390 * 338 * 3 and all(
                data[offset + i] > 180 for offset in (0, 390 * 338 * 3))

        self.assertTrue(self.wait(lambda: red(78, 82), 15), self.status())
        self.assertFalse(red(24, 100), "previous position must be clear")
        self.assertFalse(red(100, 100), "keep the artwork scaled down")

    def test_runtime_guards_and_recovery(self):
        good_sig = self.put(GOOD)
        self.start()
        self.assertTrue(self.wait(lambda: self.status().get("state") == "ok" and self.good(), 20), self.status())
        self.assertEqual(self.status()["sig"], good_sig)
        self.assertIn("hat", self.good())

        sig = self.put(THROWS)
        self.assertTrue(self.wait(lambda: self.status().get("sig") == sig
                                  and self.status().get("state") == "dropped"
                                  and self.status().get("reason") == "update_error", 10),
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

    def test_stage_canvas2d_shader_hybrid_compile_rollback_and_disposal(self):
        import coop_visual as cv  # noqa: E402

        c2d_src = (
            "const st = STAGE.canvas2d();\n"
            "const ctx = st.ctx;\n"
            "return function update(t, dt) {\n"
            "  STAGE.clear(0x10131a);\n"
            "  STAGE.glow(true);\n"
            "  ctx.fillStyle = STAGE.hex(0xffaa33);\n"
            "  ctx.fillRect(60, 60, 270, 218);\n"
            "};\n"
        )
        hybrid_src = (
            "const st = STAGE.canvas2d();\n"
            "const ctx = st.ctx;\n"
            "STAGE.shader(\n"
            "  'precision mediump float;',\n"
            "  'varying vec2 vUv;',\n"
            "  'uniform float uTime;',\n"
            "  'uniform vec2 uRes;',\n"
            "  'uniform sampler2D uTex;',\n"
            "  'uniform vec4 uPulse;',\n"
            "  'uniform vec4 uData;',\n"
            "  'void main() {',\n"
            "  '  vec2 d = gl_FragCoord.xy - uPulse.xy;',\n"
            "  '  float dist = length(d);',\n"
            "  '  float ring = exp(-abs(dist - uPulse.z * 120.0) * 0.08) * exp(-uPulse.z * 1.2) * uPulse.w;',\n"
            "  '  vec2 warp = vUv + (d / (dist + 8.0)) * ring * 0.02;',\n"
            "  '  vec3 bg = vec3(0.10, 0.25, 0.55) + vec3(0.9, 0.4, 0.7) * ring;',\n"
            "  '  vec3 fg = texture2D(uTex, warp).rgb;',\n"
            "  '  gl_FragColor = vec4(bg + fg, 1.0);',\n"
            "  '}'\n"
            ");\n"
            "STAGE.pulse(195, 169, 1.5);\n"
            "STAGE.uniforms(1.0, 0.5, 0.25, 0.0);\n"
            "return function update(t, dt) {\n"
            "  STAGE.fade(0.2);\n"
            "  STAGE.glow(true);\n"
            "  ctx.fillStyle = STAGE.rgba(0x40f5b8, 0.9);\n"
            "  ctx.fillRect(140, 120, 110, 98);\n"
            "};\n"
        )
        bad_shader_src = (
            "STAGE.shader('void main() { syntax_err }');\n"
            "return function update(t, dt) {};\n"
        )

        # 1. Canvas 2D-only mode renders bright pixels without being wiped by empty 3D scene
        sig_c2d = self.put(c2d_src)
        self.start()
        self.assertTrue(self.wait(lambda: self.status().get("sig") == sig_c2d and self.status().get("state") == "ok", 25), self.status())
        time.sleep(0.4)
        rgb_c2d = frame_rgb(self.work)
        self.assertTrue(any(rgb_c2d[i] > 200 for i in range(0, len(rgb_c2d), 3)), "2D canvas bright rect must appear on frame")

        # 2. 3-layer hybrid (canvas2d + GLSL shader + pulse + uniforms) renders ok
        sig_hyb = self.put(hybrid_src)
        self.assertTrue(self.wait(lambda: self.status().get("sig") == sig_hyb and self.status().get("state") == "ok", 15), self.status())
        time.sleep(0.4)
        rgb_hyb = frame_rgb(self.work)
        self.assertTrue(any(rgb_hyb[i + 1] > 180 for i in range(0, len(rgb_hyb), 3)), "hybrid green+shader output must appear on frame")

        # 3. Broken GLSL is immediately rejected with reason=shader_compile + non-empty error & browser_note
        sig_bad = self.put(bad_shader_src)
        self.assertTrue(
            self.wait(lambda: self.status().get("sig") == sig_bad and self.status().get("state") == "rejected", 15),
            self.status(),
        )
        stt = self.status()
        self.assertEqual(stt.get("reason"), "shader_compile", stt)
        self.assertTrue(bool((stt.get("error") or "").strip()), stt)
        note = cv.browser_note(self.work, bad_shader_src)
        self.assertIn("GLSL fragment shader failed to compile", note)

        # 4. 20 module swaps with unique shaders + 2D canvases succeed cleanly without hanging/leaking
        for k in range(20):
            r_col = f"{0.15 + (k % 5) * 0.15:.2f}"
            swap_src = (
                "const st = STAGE.canvas2d();\n"
                "STAGE.shader(\n"
                "  'varying vec2 vUv;',\n"
                "  'uniform sampler2D uTex;',\n"
                f"  'void main() {{ gl_FragColor = vec4({r_col}, 0.3, 0.6, 1.0) + texture2D(uTex, vUv) * 0.2; }}'\n"
                ");\n"
                f"return function update(t, dt) {{ STAGE.clear(0x10131a); const _k = {k}; }};\n"
            )
            sig_k = self.put(swap_src)
            self.assertTrue(
                self.wait(lambda s=sig_k: self.status().get("sig") == s and self.status().get("state") == "ok", 10),
                f"swap {k} failed: {self.status()}",
            )


if __name__ == "__main__":
    unittest.main(verbosity=2)
