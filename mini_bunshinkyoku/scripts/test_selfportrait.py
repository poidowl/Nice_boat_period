"""自画像ライブコーディング（T-38）の Python 側のテスト。

    python3 -m unittest test_selfportrait     # 外部への通信なし（ローカルの偽ストリームサーバーだけ）
"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer as HTTPServer
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_loop as L  # noqa: E402
import manzai_selfportrait as sp  # noqa: E402

# 実測の出だし（Mac 8090、思考オフでも空の <think></think> が付いた）
SAMPLE = ('<think></think><svg viewBox="0 0 240 210">\n'
          '<rect x="52" y="174" width="40" height="30" rx="14" ry="14" fill="#C9CED6"/>\n'
          '<!-- my big round body -->\n'
          '<rect x="8" y="6" width="224" height="176" rx="44" ry="44" fill="#EEF0F3"/>\n'
          '</svg>')


TMPL = "<|im_start|>system\nS<|im_end|>\n<|im_start|>assistant\n<think></think>"


class LlamaServer:
    """llama.cpp サーバー（/apply-template, /completion stream, /slots）の偽物。
    /completion は prompt の TMPL より後ろ（＝それまでに書いた分）の続きから text を返す。"""

    def __init__(self, text: str, chunk: int = 4, delay: float = 0.002, slots_busy=lambda: False):
        self.posts = []
        self.slot_gets = 0
        outer = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                if self.path == "/slots":
                    outer.slot_gets += 1
                    body = json.dumps([{"id": 0, "is_processing": bool(slots_busy())},
                                       {"id": 1, "is_processing": False}]).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                else:
                    self.send_response(404)
                    self.end_headers()

            def do_POST(self):
                n = int(self.headers.get("Content-Length", "0"))
                req = json.loads(self.rfile.read(n))
                outer.posts.append((self.path, req))
                if self.path == "/apply-template":
                    body = json.dumps({"prompt": TMPL}).encode()
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                    return
                done = req["prompt"][len(TMPL):]
                rest = text[len(done):]
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                try:
                    for i in range(0, len(rest), chunk):
                        self.wfile.write(f"data: {json.dumps({'content': rest[i:i + chunk], 'stop': False})}\n\n".encode())
                        self.wfile.flush()
                        time.sleep(delay)
                    fin = {"content": "", "stop": True, "timings": {"predicted_per_second": 33.5}}
                    self.wfile.write(f"data: {json.dumps(fin)}\n\n".encode())
                except (BrokenPipeError, ConnectionResetError):
                    pass

        self.httpd = HTTPServer(("127.0.0.1", 0), H)
        self.httpd.daemon_threads = True
        self.url = f"http://127.0.0.1:{self.httpd.server_address[1]}/v1"
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def completions(self):
        return [b for p, b in self.posts if p == "/completion"]

    def close(self):
        self.httpd.shutdown()


def read_events(work: Path) -> list[dict]:
    p = work / "selfportrait" / "events.jsonl"
    return [json.loads(x) for x in p.read_text(encoding="utf-8").splitlines() if x.strip()]


class SelfPortraitTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.work = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_lines_are_streamed_verbatim_after_the_think_prefix(self):
        srv = LlamaServer(SAMPLE)
        try:
            st = sp.draw(self.work, "maru3", srv.url, "m", grace=0)
        finally:
            srv.close()
        ev = read_events(self.work)
        self.assertEqual(ev[0]["t"], "start")
        self.assertEqual(ev[0]["who"], "Mac")
        lines = [e["text"] for e in ev if e["t"] == "line"]
        self.assertEqual(lines[0], '<svg viewBox="0 0 240 210">')
        self.assertEqual(lines, SAMPLE.replace("<think></think>", "").split("\n"))
        self.assertEqual(ev[-1]["t"], "end")
        self.assertTrue(ev[-1]["ok"])
        self.assertGreater(st["tokens"], 10)
        self.assertEqual({e["seg"] for e in ev}, {st["seg"]})

    def test_request_turns_thinking_off_pins_a_slot_and_never_asks_for_the_namespace(self):
        srv = LlamaServer(SAMPLE)
        try:
            sp.draw(self.work, "robo", srv.url, "m", grace=0)
        finally:
            srv.close()
        path, tmpl = srv.posts[0]
        self.assertEqual(path, "/apply-template")
        self.assertFalse(tmpl["chat_template_kwargs"]["enable_thinking"])
        system = tmpl["messages"][0]["content"]
        self.assertIn('<svg viewBox="0 0 200 330">', system)
        self.assertNotIn("http://", system, "a URL in the prompt invites the model to type one (fuse: external_url)")
        self.assertNotIn("xmlns", system)
        comp = srv.completions()[0]
        self.assertEqual(comp["id_slot"], 3, "PC draws in its own (last) slot so the manzai slots keep their cache")
        self.assertTrue(comp["cache_prompt"] and comp["stream"])

    def test_manzai_call_preempts_the_drawing_and_it_resumes_where_it_stopped(self):
        long = SAMPLE + "\n" + "\n".join(f'<circle cx="{i}" cy="5" r="2" fill="#38BDF8"/>' for i in range(60))
        srv = LlamaServer(long, chunk=3, delay=0.003)
        gate = sp.BrainGate(grace=0.05)
        hits = []

        def manzai_burst():
            time.sleep(0.15)
            with gate.manzai():
                hits.append(time.monotonic())
                time.sleep(0.3)  # 漫才のセリフ生成中

        th = threading.Thread(target=manzai_burst)
        th.start()
        try:
            st = sp.draw(self.work, "maru3", srv.url, "m", gate=gate, grace=0.05)
        finally:
            th.join()
            srv.close()
        self.assertGreaterEqual(st["yields"], 1, st)
        comps = srv.completions()
        self.assertGreaterEqual(len(comps), 2)
        self.assertTrue(comps[1]["prompt"].startswith(TMPL) and len(comps[1]["prompt"]) > len(TMPL),
                        "the resumed request carries what was already written")
        lines = [e["text"] for e in read_events(self.work) if e["t"] == "line"]
        self.assertEqual(lines, long.replace("<think></think>", "").split("\n"), "nothing lost or doubled")

    def test_waits_while_another_slot_is_busy(self):
        busy_until = time.monotonic() + 0.6
        srv = LlamaServer(SAMPLE, slots_busy=lambda: time.monotonic() < busy_until)
        try:
            t0 = time.monotonic()
            st = sp.draw(self.work, "maru3", srv.url, "m", grace=0.1)
        finally:
            srv.close()
        self.assertTrue(st["ok"])
        self.assertGreaterEqual(st["yield_wait_s"], 0.5)
        self.assertGreater(srv.slot_gets, 1)
        self.assertGreater(time.monotonic() - t0, 0.6)

    def test_spec_matches_the_chardesign_b_bodies(self):
        mac, pc = sp.SPEC["maru3"], sp.SPEC["robo"]
        for s in ("x=8   y=6   w=224 h=176 corner=44  fill #EEF0F3", "tiger stripes", "#FFD21F", "Osaka", "smirk"):
            self.assertIn(s, mac)
        for s in ("x=22  y=8   w=156 h=312 corner=14 fill #262A33", "mid-range gaming tower", "left eye fan", "#F472B6"):
            self.assertIn(s, pc)
        self.assertEqual((len(sp.REF["maru3"]), len(sp.REF["robo"])), (37, 62), "図形の数は寸法書どおり")

    def test_server_down_still_closes_the_take(self):
        st = sp.draw(self.work, "robo", "http://127.0.0.1:9/v1", "m", timeout=2, grace=0)
        self.assertFalse(st["ok"])
        ev = read_events(self.work)
        self.assertEqual([e["t"] for e in ev], ["start", "end"])

    def test_off_switches(self):
        self.assertFalse(sp.off(self.work))
        (self.work / "selfportrait.off").write_text("")
        self.assertTrue(sp.off(self.work))

    def test_loop_starts_mac_then_pc_in_the_background_and_skips_a_down_machine(self):
        srv = LlamaServer(SAMPLE)
        try:
            a = L.build_args(["--work", str(self.work), "--talk-mode", "topic", "--selfportrait-first", "0", "--selfportrait-every", "1800",
                              "--no-detect-model"])
            show = L.Show(a, brains={
                "robo": L.Brain("robo", srv.url, "m", "PC"),
                "maru3": L.Brain("maru3", srv.url, "m", "Mac"),
            })
            for b in show.brains.values():
                b.gate.grace = 0
            t0 = time.monotonic()
            show.maybe_selfportrait()
            self.assertLess(time.monotonic() - t0, 0.5, "the manzai loop is not blocked by the drawing")
            show._sp_thread.join(10)
            whos = [e["who"] for e in read_events(self.work) if e["t"] == "start"]
            self.assertEqual(whos, ["Mac", "PC"])
            show.maybe_selfportrait()  # not due yet
            self.assertEqual(len([e for e in read_events(self.work) if e["t"] == "start"]), 2)
            show._sp_next = time.monotonic() - 1
            show.down = {"robo"}
            show.maybe_selfportrait()
            show._sp_thread.join(10)
            whos = [e["who"] for e in read_events(self.work) if e["t"] == "start"]
            self.assertEqual(whos, ["Mac", "PC", "Mac"])
        finally:
            srv.close()

    def test_manzai_calls_hold_the_gate(self):
        b = L.Brain("robo", "http://127.0.0.1:9/v1", "m", "PC", timeout=1)
        seen = []
        orig = sp.BrainGate.manzai

        def spy(self_):
            seen.append(1)
            return orig(self_)

        sp.BrainGate.manzai = spy
        try:
            try:
                b.chat("s", "u")
            except Exception:
                pass
            b.translate_ja("hello", "robo")
        finally:
            sp.BrainGate.manzai = orig
        self.assertGreaterEqual(len(seen), 2, "chat and translate both mark the brain busy")
        self.assertFalse(b.gate.busy())

    def test_every_zero_turns_it_off(self):
        a = L.build_args(["--work", str(self.work), "--talk-mode", "topic", "--selfportrait-every", "0", "--selfportrait-first", "0",
                          "--no-detect-model"])
        show = L.Show(a, brains={"robo": L.Brain("robo", "http://127.0.0.1:9/v1", "m", "PC"),
                                 "maru3": L.Brain("maru3", "http://127.0.0.1:9/v1", "m", "Mac")})
        show.maybe_selfportrait()
        self.assertFalse((self.work / "selfportrait" / "events.jsonl").exists())

    def test_stream_yielding_falls_back_to_chat_completions_when_completion_404(self):
        """Splash 等の OpenAI 互換サーバーで /completion が 404 のとき /v1/chat/completions SSE に自動フォールバックする。"""
        import http.server

        class SplashFake(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                ln = int(self.headers.get("Content-Length", "0"))
                _ = self.rfile.read(ln)
                if self.path == "/apply-template":
                    body = json.dumps({"prompt": "TMPL"}).encode()
                    self.send_response(200)
                    self.send_header("Content-Type", "application/json")
                    self.send_header("Content-Length", str(len(body)))
                    self.end_headers()
                    self.wfile.write(body)
                elif self.path == "/completion":
                    self.send_response(404)
                    self.end_headers()
                elif self.path == "/v1/chat/completions":
                    self.send_response(200)
                    self.send_header("Content-Type", "text/event-stream")
                    self.end_headers()
                    chunks = [
                        {"choices": [{"delta": {"content": "THEME: Space Ramen\nGOAL: Orbiting gyoza\n"}}]},
                        {"choices": [{"delta": {"content": "AGREE: YES\n"}}], "usage": {"generation_tokens_per_second": 52.3}},
                    ]
                    for ch in chunks:
                        self.wfile.write(("data: " + json.dumps(ch) + "\n\n").encode())
                    self.wfile.write(b"data: [DONE]\n\n")
                    self.wfile.flush()
                else:
                    self.send_response(404)
                    self.end_headers()

        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), SplashFake)
        th = threading.Thread(target=srv.serve_forever, daemon=True)
        th.start()
        try:
            url = f"http://127.0.0.1:{srv.server_port}/v1"
            stats = {}
            lines = list(sp.stream_yielding(url, "SplashModel", "sys", "usr", 64, 5.0, stats))
            self.assertEqual(lines, ["THEME: Space Ramen", "GOAL: Orbiting gyoza", "AGREE: YES"])
            self.assertAlmostEqual(stats.get("tok_s"), 52.3, places=1)
        finally:
            srv.shutdown()
            srv.server_close()


if __name__ == "__main__":
    unittest.main()
