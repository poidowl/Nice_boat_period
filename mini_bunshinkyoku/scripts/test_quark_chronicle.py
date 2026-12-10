"""Quark-150M 256K 追記専用クロニクルの単体テスト（外部通信なし・ローカル偽サーバーのみ）。"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_loop as L  # noqa: E402
import quark_chronicle as qc  # noqa: E402


class FakeQuarkServer:
    def __init__(self):
        self.requests: list[dict] = []
        outer = self

        class H(BaseHTTPRequestHandler):
            def do_POST(self):
                n = int(self.headers.get("Content-Length") or 0)
                body = json.loads(self.rfile.read(n).decode("utf-8"))
                outer.requests.append(body)
                if body.get("stream"):
                    self.send_response(200)
                    self.send_header("Content-Type", "text/event-stream")
                    self.end_headers()
                    chunk1 = {
                        "choices": [{"delta": {"content": "Remember Holographic Mesh Bumpers when you fumbled twice, Mac!"}}],
                    }
                    chunk2 = {
                        "choices": [{"delta": {}}],
                        "timings": {"predicted_n": 11, "predicted_per_second": 98.5},
                    }
                    self.wfile.write(f"data: {json.dumps(chunk1)}\n\ndata: {json.dumps(chunk2)}\n\ndata: [DONE]\n\n".encode())
                else:
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.end_headers()
                    resp = {
                        "choices": [{"message": {"content": "Add glowing wireframe bumper rings that flash on collision."}}],
                        "usage": {"completion_tokens": 10},
                    }
                    self.wfile.write(json.dumps(resp).encode())

            def log_message(self, *args):
                return

        self.httpd = HTTPServer(("127.0.0.1", 0), H)
        self.url = f"http://127.0.0.1:{self.httpd.server_port}/v1"
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        self.httpd.shutdown()
        self.httpd.server_close()


class QuarkChronicleTests(unittest.TestCase):
    def test_append_only_prefix_is_preserved_across_syncs_and_reloads(self):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            cdir = work / "coop_build"
            cdir.mkdir(parents=True)
            rows = [
                {"theme": "Neon Serpent", "code_lines": 180, "fumble_count": 0, "fumble_reasons": [], "ideas": ["Add trail glow"]},
                {"theme": "Holographic Bumpers", "code_lines": 62, "fumble_count": 2, "fumble_reasons": ["overlap"], "ideas": ["Wireframe flash"]},
            ]
            (cdir / "retrospectives.jsonl").write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")

            c1 = qc.QuarkChronicle(work)
            snap1 = c1.snapshot_text()
            self.assertIn("[Ep#1] 'Neon Serpent'", snap1)
            self.assertIn("[Ep#2] 'Holographic Bumpers'", snap1)

            c1.append_viewer("Make it spin faster!")
            c1.append_dialogue("Mac", "My 35B brain is flawless!")
            snap2 = c1.snapshot_text()
            self.assertTrue(snap2.startswith(snap1), "Chronicle must grow strictly append-only")

            # Reloading from disk must not duplicate already-synced retrospectives
            c2 = qc.QuarkChronicle(work)
            self.assertEqual(c2.snapshot_text(), snap2)

    def test_slot1_warmup_and_recall_stay_isolated_from_slot0_banter(self):
        srv = FakeQuarkServer()
        try:
            with tempfile.TemporaryDirectory() as td:
                work = Path(td)
                cdir = work / "coop_build"
                cdir.mkdir(parents=True)
                for i in range(6):
                    row = {
                        "theme": f"Episode Theme {i+1}",
                        "code_lines": 70 if i == 1 else 190,
                        "fumble_count": 2 if i == 1 else 0,
                        "fumble_reasons": ["overlap"] if i == 1 else [],
                        "ideas": [f"Idea effect number {i+1}"],
                    }
                    with (cdir / "retrospectives.jsonl").open("a", encoding="utf-8") as f:
                        f.write(json.dumps(row) + "\n")

                chron = qc.QuarkChronicle(work)
                chron._warmup_worker(srv.url, "quark-150m-1m-rl", lambda: False)
                self.assertTrue(chron.stats()["ready"])
                self.assertEqual(srv.requests[-1]["id_slot"], qc.CHRONICLE_SLOT)
                self.assertTrue(srv.requests[-1]["cache_prompt"])

                # Manzai recall uses id_slot=1 + cache_prompt=True
                r = chron.recall_manzai_line(srv.url, "quark-150m-1m-rl", "Plasma Fountain", "My code is flawless!")
                self.assertIsNotNone(r)
                self.assertIn("Holographic Mesh Bumpers", r["text"])
                self.assertEqual(srv.requests[-1]["id_slot"], qc.CHRONICLE_SLOT)

                # Coop idea recall also uses id_slot=1 + cache_prompt=True
                idea = chron.recall_coop_idea(srv.url, "quark-150m-1m-rl", "Plasma Fountain")
                self.assertIn("Recalled from Ep#", idea)
                self.assertEqual(srv.requests[-1]["id_slot"], qc.CHRONICLE_SLOT)

                # Normal Quark Brain.chat pins id_slot=0 so it never evicts slot 1
                b = L.Brain("robo", srv.url, "quark-150m-1m-rl", "PC", cb_model="Quark-150M-1M-RL")
                b.chat("sys", "hi")
                self.assertEqual(srv.requests[-1]["id_slot"], qc.FAST_SLOT)
        finally:
            srv.close()

    def test_code_radar_slot2_and_live_studio_sync_mesh(self):
        import manzai_coop as cp

        srv = FakeQuarkServer()
        try:
            with tempfile.TemporaryDirectory() as td:
                work = Path(td)
                cdir = work / "coop_build"
                cdir.mkdir(parents=True)
                bdir = work / "browser_src"
                bdir.mkdir(parents=True)

                sample_code = "\n".join([
                    "const st = STAGE.canvas2d();",
                    "function stepLogic(dt) { st.lunge += dt * 4.0; }",
                    "function renderVisual(ctx) {",
                    "  ctx.fillStyle = '#ff6600';",
                    "  ctx.fillRect(10, 20, 120, 80);",
                    "  spawnKneeSparks(ctx, 64, 64);",
                    "}",
                    "return (t, dt) => { stepLogic(dt); renderVisual(st.ctx); };",
                ])
                state = {
                    "v": 3,
                    "phase": "build",
                    "n": 3,
                    "next_actor": "robo",
                    "piece": {
                        "first": "maru3",
                        "step": 2,
                        "turn": 4,
                        "theme": "Muay Thai Arena",
                        "title_ja": "ムエタイ闘技場",
                        "goal": "Two fighters trading flying knee strikes with sweat sparks",
                        "done_when": "Counter-hit flash and ropes bounce",
                        "lines": 180,
                        "code": sample_code,
                        "history": [],
                    },
                }
                (cdir / "state.json").write_text(json.dumps(state), encoding="utf-8")
                (work / "mc_changelog.jsonl").write_text(
                    json.dumps({"ts": "12:00", "layer": "VISUAL", "lines": 8, "text": "added flying knee arc and sweat sparks"}) + "\n",
                    encoding="utf-8",
                )
                (bdir / "metrics.jsonl").write_text(json.dumps({"frame_avg_ms": 2.6}) + "\n", encoding="utf-8")

                chron = qc.QuarkChronicle(work)
                snap_before = chron.snapshot_text()
                chron.append_code_diff("Muay Thai Arena", "visual", "added flying knee arc", lines=8)
                chron.append_fumble("Muay Thai Arena", "shader_compile", "missing uTex")
                snap_after = chron.snapshot_text()
                self.assertTrue(snap_after.startswith(snap_before))
                self.assertIn("[Diff] 'Muay Thai Arena' (VISUAL, 8L): added flying knee arc", snap_after)
                self.assertIn("[Fumble] 'Muay Thai Arena': shader_compile (missing uTex)", snap_after)

                # Slot 2 full-code radar sends full JS code on CODE_RADAR_SLOT=2 with cache_prompt=True
                r_code = chron.inspect_live_code_line(
                    srv.url, "quark-150m-1m-rl",
                    "Muay Thai Arena", state["piece"]["goal"], sample_code,
                    "Watch my flying knee physics!",
                    live_diff="[VISUAL] added flying knee arc",
                    browser_health="SMOOTH (2.6ms/8ms frame budget)",
                )
                self.assertIsNotNone(r_code)
                self.assertEqual(srv.requests[-1]["id_slot"], qc.CODE_RADAR_SLOT)
                self.assertTrue(srv.requests[-1]["cache_prompt"])
                self.assertIn("spawnKneeSparks", srv.requests[-1]["messages"][1]["content"])
                self.assertIn("code_radar", chron.latest_insight())

                # Duo chatter bridges both comedians' banter to coop coder
                cp.write_duo_chatter(work, "PC", "Your knee sparks need blue lightning!")
                cp.write_duo_chatter(work, "Mac", "Fine, next cycle I will crank up the lightning glow!")
                duo = cp.read_duo_chatter(work)
                self.assertEqual(len(duo), 2)
                self.assertIn("blue lightning", duo[0])

                # M6 prompt_for receives LIVE STUDIO SYNC + Chrome frame budget + Quark's radar insight
                sync_txt = cp.live_studio_sync_en(work, quark_insight=chron.latest_insight())
                self.assertIn("Muay Thai Arena", sync_txt)
                self.assertIn("added flying knee arc and sweat sparks", sync_txt)
                self.assertIn("SMOOTH (2.6ms/8ms frame budget)", sync_txt)
                self.assertIn("PC's 256K/Code Radar Note:", sync_txt)
        finally:
            srv.close()


if __name__ == "__main__":
    unittest.main()
