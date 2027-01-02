"""英語フラッシュ字幕（画面の上の真ん中）の Python 側のテスト。

    python3 -m unittest test_manzai_en     # 外部への通信なし（ローカルの偽サーバーだけ）
"""
from __future__ import annotations

import io
import itertools
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_guard as guard  # noqa: E402
import manzai_loop as L  # noqa: E402
import render_sub_pgm as R  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))


class EnServer:
    """llama.cpp の /v1/chat/completions（ストリームなし）の偽物。返事は replies の順。"""

    def __init__(self, replies, status=200):
        self.replies, self.status, self.bodies = list(replies), status, []
        me = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                me.bodies.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                self.send_response(me.status)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                text = me.replies.pop(0) if me.replies else ""
                self.wfile.write(json.dumps({"choices": [{"message": {"content": text}}]}).encode())

        self.srv = HTTPServer(("127.0.0.1", 0), H)
        self.url = f"http://127.0.0.1:{self.srv.server_address[1]}/v1"
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def close(self):
        self.srv.shutdown()
        self.srv.server_close()


class CleanEnTest(unittest.TestCase):
    def test_keeps_one_plain_english_line(self):
        self.assertEqual(guard.clean_en("English: \"My fridge sings, Mac.\""), "My fridge sings, Mac.")
        self.assertEqual(guard.clean_en("<think></think>\nWell\u2026 that\u2019s a fridge.\nextra"), "Well... that's a fridge.")
        self.assertEqual(guard.clean_en("**Fine, whatever.**"), "Fine, whatever.")

    def test_drops_anything_that_is_not_plain_english(self):
        for bad in ("", "   ", "ワシの冷蔵庫", "That is 爆弾", "你好 friend", "Café au lait", "12345", "x" * 101):
            self.assertEqual(guard.clean_en(bad), "", bad)


class TranslateTest(unittest.TestCase):
    def test_translate_ja_sends_a_small_non_streaming_request_and_cleans_the_reply(self):
        srv = EnServer(['「ワシの冷蔵庫は静かやで」'])
        try:
            b = L.Brain("maru3", srv.url, "Qwen4-35B-A3B", "Mac")
            self.assertEqual(b.translate_ja("Honestly, my fridge is quiet.", "maru3", "No way."), "ワシの冷蔵庫は静かやで")
        finally:
            srv.close()
        body = srv.bodies[0]
        self.assertFalse(body["stream"])
        self.assertLessEqual(body["max_tokens"], 80)
        self.assertFalse(body["chat_template_kwargs"]["enable_thinking"])
        self.assertEqual(body["reasoning_format"], "none")
        self.assertIn("Honestly, my fridge is quiet.", body["messages"][1]["content"])
        self.assertIn("No way.", body["messages"][1]["content"])
        self.assertIn("こってこての関西弁", body["messages"][0]["content"])
        self.assertIn("「ワシ」", body["messages"][0]["content"])
        self.assertNotIn("ENWORD", body["messages"][0]["content"])

    def test_split_enword_and_resolve_en_beep(self):
        self.assertEqual(L.split_enword("ワシのシノギは電卓や\nENWORD: calculations"), ("ワシのシノギは電卓や", "calculations"))
        self.assertEqual(L.split_enword("ワシの冷蔵庫は静かやで。 ENWORD: fridge"), ("ワシの冷蔵庫は静かやで。", "fridge"))
        self.assertEqual(L.split_enword("ええわ\nENWORD: NONE"), ("ええわ", ""))
        self.assertEqual(L.split_enword("ええわ"), ("ええわ", ""))
        self.assertEqual(L.resolve_en_beep("fridge", "That is a fridge, not a hat."), "fridge")
        self.assertEqual(L.resolve_en_beep("side hustle", "My side hustle is a calculator."), "side hustle")
        self.assertEqual(L.resolve_en_beep("FRIDGE", "That is a fridge, not a hat."), "fridge")
        self.assertEqual(L.resolve_en_beep("Mac", "See you, Mac."), "")
        self.assertEqual(L.resolve_en_beep("nope", "My fridge sings."), "")

    def test_beep_translation_strips_enword_and_keeps_the_mapping(self):
        srv = EnServer(["ワシのシノギは電卓やで\nENWORD: calculations"])
        try:
            b = L.Brain("maru3", srv.url, "Qwen4-35B-A3B", "Mac")
            self.assertEqual(b.translate_ja("My calculations say hi.", "maru3", beep="シノギ"), "ワシのシノギは電卓やで")
            self.assertEqual(b.last_en_beep, "calculations")
        finally:
            srv.close()
        body = srv.bodies[0]
        self.assertEqual(body["max_tokens"], L.JA_MAX_TOKENS_BEEP)
        self.assertIn("ENWORD:", body["messages"][0]["content"])
        self.assertIn("「シノギ」", body["messages"][0]["content"])

    def test_failures_and_unusable_replies_give_no_japanese(self):
        srv = EnServer([""])
        try:
            self.assertEqual(L.Brain("m", srv.url, "x", "Mac").translate_ja("Hi", "maru3"), "")
        finally:
            srv.close()
        bad = EnServer(["x"], status=503)
        try:
            self.assertEqual(L.Brain("m", bad.url, "x", "Mac").translate_ja("Hi", "maru3"), "")
        finally:
            bad.close()
        self.assertEqual(L.Brain("m", "http://127.0.0.1:9/v1", "x", "Mac").translate_ja("Hi", "maru3", timeout=0.5), "")


class SpoolTest(unittest.TestCase):
    def test_spool_carries_the_english_line_for_the_comedian_only_when_given(self):
        with tempfile.TemporaryDirectory() as d:
            sp = L.Spool(Path(d))
            seq = sp.write(1, "Mac", "ワシの冷蔵庫は静かやで", "llm", "x", "t", "maru3", {"en": "My fridge is quiet."})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(obj["en"], "My fridge is quiet.")
            seq = sp.write(1, "Mac", "ワシの冷蔵庫は静かやで", "llm", "x", "t", "maru3", {"en": ""})
            self.assertNotIn("en", json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8")))
            seq = sp.write(1, "Mac", "ワシのシノギや", "llm", "x", "t", "maru3",
                           {"en": "My fridge sings.", "en_beep": "fridge"})
            obj = json.loads((sp.dir / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(obj["en_beep"], "fridge")


class ShowTest(unittest.TestCase):
    def _show(self, d, maru_url, *argv):
        a = L.build_args(["--work", d, "--talk-mode", "topic", "--maru3-url", maru_url, "--robo-url", maru_url, "--no-topic-gen", "--en-timeout", "2", *argv])
        L.apply_cast(a)
        return L.Show(a)

    def test_kansai_comes_from_the_mac_server_and_falls_back_when_it_is_down(self):
        srv = EnServer(["ええわ、もう。", "ほなな。"])
        try:
            with tempfile.TemporaryDirectory() as d:
                show = self._show(d, srv.url)
                self.assertEqual(show.ja_for("Fine, whatever.", "maru3", None, None), "ええわ、もう。")
                self.assertEqual(len(srv.bodies), 1)
                show.down.add("maru3")  # Mac が落ちている間は PC（同じテストでは同じ URL）が代役
                self.assertEqual(show.ja_for("Fine, whatever.", "maru3", None, None), "ほなな。")
                self.assertEqual(len(srv.bodies), 2)
                show.down.add("robo")
                self.assertEqual(show.ja_for("Fine, whatever.", "maru3", None, None), "")
                self.assertEqual(len(srv.bodies), 2)
        finally:
            srv.close()

    def test_no_en_still_allows_translation_but_hides_the_flash(self):
        self.assertFalse(self._show(tempfile.mkdtemp(), "http://127.0.0.1:9/v1", "--no-en").en_on())


class PersianSpoolTest(unittest.TestCase):
    """A local model stub and the real Show → JSON path, without a renderer or station."""
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        env = patch.dict(os.environ, {"HOME": tmp.name, "MC_POPUP": "1", "FLEET_DECOR": "0",
                                      "NIGHT_SLEEP": "0", "MANZAI_EN": "1"})
        env.start()
        self.addCleanup(env.stop)
        self.marker = self.work / ".local/share/nukumi-genesis/persian/4ef06d9/SHA256SUMS"
        self.marker.parent.mkdir(parents=True)
        self.marker.touch()
        (self.work / "fleet_decor.on").touch()
        with (self.work / "fleet_stage.rgb24").open("wb") as plane:
            plane.truncate(1344 * 756 * 3)
        args = L.build_args(["--work", tmp.name, "--talk-mode", "topic", "--no-mc-llm",
                             "--autonomy-url", "", "--ja-url", "http://127.0.0.1:9/v1"])
        L.apply_cast(args)
        self.show = L.Show(args)
        self.show.log = Mock()
        self.chat = self.show.ja_brain.chat = Mock(return_value={"text": "کُجا می‌روی؟"})
        self.show._pace = Mock(return_value=False)

    def last(self):
        return json.loads(sorted(self.show.spool.dir.glob("*.json"))[-1].read_text(encoding="utf-8"))

    def test_day_pc_drawer_and_night_mc_preserve_dialogue(self):
        s = self.show
        pc = "ボクは冷蔵庫の温度を毎朝見ています"
        en = "I check the fridge temperature every morning."
        s.gen_with_filler = Mock(return_value=dict(brain=s.brains["robo"], standin=False, direct_ja=pc,
                                                  en=en, ttft_ms=1, tok_s=1, gen_ms=1))
        self.chat.return_value = {"text": "هر صبح دمای یخچال را می‌گیرم."}
        self.assertTrue(s.air_llm("robo", "tsukkomi", "冷蔵庫"))
        row = self.last()
        self.assertEqual((row["text"].split("｜")[0], row["en"], row["fa"]), (pc, en, self.chat.return_value["text"]))
        self.assertEqual((s.lines[-1], s.en_lines[-1]), (("robo", pc), ("robo", en)))
        self.assertIn("شوخ", self.chat.call_args.args[0])
        self.assertEqual(self.chat.call_args.args[1], f"متن ژاپنی برای ترجمه به فارسی: {pc}\nترجمهٔ فارسی:")
        s.ja_for = Mock(return_value=pc)
        s.speak_pc_code_note(en, "冷蔵庫")
        self.assertEqual((self.last()["role"], self.last()["fa"]), ("drawer", row["fa"]))
        self.assertEqual(self.chat.call_count, 1)
        with patch.dict(os.environ, {"NIGHT_SLEEP": "1"}):
            self.chat.return_value = {"text": "«كُجا مي‌روي؟»"}
            s.say_mc("どこへ行く！", kind="llm", en="Where are you going!")
        row = self.last()
        self.assertEqual(row["text"].split("｜")[0], "どこへ行く…")
        self.assertEqual(row["fa"], "کُجا می‌روی؟")
        self.assertEqual(row["emotion"], "sleepy")
        self.assertIn("بی‌طرف", self.chat.call_args.args[0])
        self.assertIn("どこへ行く…", self.chat.call_args.args[1])

    def test_night_pc_uses_final_ja_translation_and_real_chat_parser(self):
        s = self.show
        pc = "ボクの靴は左右で重さが違います！"
        en = "My shoes weigh different amounts!"
        s.gen_with_filler = Mock(return_value=dict(brain=s.brains["robo"], standin=False, en=en,
                                                  ttft_ms=1, tok_s=1, gen_ms=1))
        s.ja_brain.translate_ja = Mock(return_value=pc)
        del s.ja_brain.chat
        fa = "وزنِ کفش‌هایم فرق دارد."
        data = json.dumps({"choices": [{"delta": {"content": fa}}]}).encode()
        with patch.dict(os.environ, {"NIGHT_SLEEP": "1", "NIGHT_ENGLISH": "1"}), \
                patch.object(L.urllib.request, "urlopen", return_value=io.BytesIO(b"data: "+data+b"\n")) as request:
            self.assertTrue(s.air_llm("robo", "tsukkomi", "靴"))
        row = self.last()
        self.assertEqual((row["fa"], row["en"], row["emotion"]), (fa, "My shoes weigh different amounts...", "sleepy"))
        self.assertEqual(row["gap_ms"], 880)
        body = json.loads(request.call_args.args[0].data)
        self.assertIn(row["text"].split("｜")[0], body["messages"][1]["content"])
        self.assertEqual(body["grammar"], L._FA_GRAMMAR)
        self.assertIn(L._FA_ALPHABET, body["grammar"])
        self.assertEqual(request.call_count, 1)

    def test_stage_and_installation_are_checked_before_cache_or_inference(self):
        s = self.show
        def flag(path, enabled):
            if enabled:
                path.touch()
            else:
                path.unlink(missing_ok=True)
        for on, off, env, stage, kit, popup_off, popup_env in itertools.product((0, 1), repeat=7):
            flag(self.work / "fleet_decor.on", on)
            flag(self.work / "fleet_decor.off", off)
            flag(self.work / "mc_popup.off", popup_off)
            flag(self.marker, kit)
            with (self.work / "fleet_stage.rgb24").open("wb") as plane:
                plane.truncate(1344 * 756 * 3 if stage else 1)
            with patch.dict(os.environ, {"FLEET_DECOR": str(env), "MC_POPUP": str(popup_env)}):
                extra = {}
                s._add_persian("mc", "どこへ行く？", extra)
                self.assertEqual("fa" in extra, bool((on or env) and not off and stage and kit
                                                     and not popup_off and popup_env))
        self.assertEqual(self.chat.call_count, 1)

    def test_invalid_reply_or_failure_preserves_original_and_no_extra_routes(self):
        s = self.show
        for bad in ("خط\nدیگر", "حالا ۸", "۲۳", "PC", "はい", "دنیا\u202e", "🌐", "!!!", "ب" * 161):
            self.chat.return_value = {"text": bad}
            s.say_mc("作品です。", en="The work.")
            self.assertNotIn("fa", self.last())
            self.assertEqual(self.last()["en"], "The work.")
        self.chat.side_effect = L.LlmError("timeout")
        s.say_mc("作品です。", en="The work.")
        self.assertNotIn("fa", self.last())
        self.chat.reset_mock()
        for role, text in (("maru3", "普通"), ("mc", "シノギや"), ("robo", "{Mac応答時間}や")):
            extra = {}
            s._add_persian(role, text, extra)
            self.assertNotIn("fa", extra)
        s.ja_brain.url = "https://example.com"
        s.say_mc("作品です。", en="The work.")
        self.chat.assert_not_called()


class AirLineTest(unittest.TestCase):
    def test_the_spooled_line_is_kansai_and_carries_the_original_english(self):
        import test_manzai as T  # noqa: E402  （MockLlama を借りる）

        T.JA_POOL["Mac"] = list(T.MARU_LINES)
        T.JA_POOL["PC"] = list(T.ROBO_LINES)
        maru = T.MockLlama(list(T.MARU_LINES), T.DECISION, 42.0)
        try:
            with tempfile.TemporaryDirectory() as d:
                a = L.build_args(["--work", d, "--talk-mode", "topic", "--maru3-url", maru.url, "--robo-url", maru.url, "--no-topic-gen"])
                L.apply_cast(a)
                show = L.Show(a)
                self.assertTrue(show.air_llm("maru3", "boke", "傘"))
                files = sorted((Path(d) / "manzai_spool").glob("*.json"))
                obj = json.loads(files[-1].read_text(encoding="utf-8"))
                self.assertEqual(obj["text"].split("｜")[0], T.MARU_LINES[0])
                self.assertEqual(obj.get("en"), T.EN_MARU_LINES[0])
        finally:
            maru.close()

    def test_a_failed_kansai_translation_drops_the_line(self):
        import test_manzai as T  # noqa: E402

        T.JA_POOL["Mac"] = list(T.MARU_LINES)
        maru = T.MockLlama(list(T.MARU_LINES), T.DECISION, 42.0)
        try:
            with tempfile.TemporaryDirectory() as d:
                a = L.build_args(["--work", d, "--talk-mode", "topic", "--maru3-url", maru.url, "--robo-url", maru.url, "--no-topic-gen"])
                L.apply_cast(a)
                show = L.Show(a)
                show.brains["maru3"].translate_ja = lambda *a, **k: ""
                show.brains["robo"].translate_ja = lambda *a, **k: ""
                self.assertFalse(show.air_llm("maru3", "boke", "傘"))
                self.assertFalse(list((Path(d) / "manzai_spool").glob("*.json")))
        finally:
            maru.close()


class RenderEnFlashTest(unittest.TestCase):
    def test_orp_and_fit(self):
        self.assertEqual([R.en_orp_index(w) for w in ("a", "That", "fridge,", "Honestly")], [0, 1, 2, 2])
        wide = lambda t, z: len(t) * z * 0.6  # noqa: E731
        z = R.en_fit_size(wide, "supercalifragilisticexpialidocious", False)
        self.assertLess(z, R.EN_SIZE)
        self.assertLessEqual(wide("supercalifragilisticexpialidocious", z), R.EN_W - 36)
        self.assertEqual(R.en_fit_size(wide, "Hi", False), R.EN_SIZE)
        self.assertEqual(R.en_fit_size(wide, "Hi", True), int(R.EN_SIZE * R.EN_POP_SCALE))

    def test_cli_pillow_writes_one_card_per_word_and_exits_3_when_it_cannot(self):
        try:
            import PIL  # noqa: F401
        except ImportError:
            self.skipTest("Pillow が無い")
        with tempfile.TemporaryDirectory() as td:
            r = subprocess.run([sys.executable, os.path.join(HERE, "render_sub_pgm.py"), "--enflash", td,
                                "That", "1", "That", "0", "fridge,", "0"], capture_output=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            files = sorted(f for f in os.listdir(td) if f.endswith(".ppm"))
            self.assertEqual(files, ["0000.ppm", "0001.ppm", "0002.ppm"])
            with open(os.path.join(td, files[0]), "rb") as fh:
                head = fh.read(20)
            self.assertTrue(head.startswith(f"P6\n{R.EN_W} {R.EN_H}\n255\n".encode()))
            # pop は小さい字なので、光っている画素が少ない
            def lit(f):
                with open(os.path.join(td, f), "rb") as fh:
                    return sum(1 for b in fh.read()[15:] if b > 128)

            self.assertLess(lit("0000.ppm"), lit("0001.ppm"))
            r = subprocess.run([sys.executable, os.path.join(HERE, "render_sub_pgm.py"), "--enflash", td], capture_output=True)
            self.assertEqual(r.returncode, 3)  # 描くカードが無い


@unittest.skipUnless(shutil.which("node"), "node が無い")
class JxaEnFlashTest(unittest.TestCase):
    """Mac の AppKit を偽物に差し替えて JXA を node で走らせる。実機（M1）では未確認。"""

    def _run(self, cards):
        td = tempfile.mkdtemp(prefix="jxa_en_")
        self.addCleanup(lambda: shutil.rmtree(td, ignore_errors=True))
        path = os.path.join(td, "en.js")
        with open(path, "w", encoding="utf-8") as f:
            f.write(R.JXA_EN_FLASH)
        subprocess.run(["node", "--check", path], check=True)
        spec = "\n".join(f"{w}\t{p}" for w, p in cards)
        return json.loads(subprocess.check_output(["node", os.path.join(HERE, "test_jxa_en_harness.js"), path, "/out", spec]))

    def test_one_png_per_card_in_order_with_the_anchor_letter_in_yellow_at_the_centre(self):
        ev = self._run([("That", 1), ("That", 0), ("fridge,", 0)])
        self.assertEqual([e["file"] for e in ev], [f"/out/{i:04d}.png" for i in range(3)])
        self.assertTrue(all(e["size"] == [R.EN_W, R.EN_H] for e in ev))
        for e, word in zip(ev, ("That", "That", "fridge,")):
            o = R.en_orp_index(word)
            self.assertEqual("".join(d["text"] for d in e["draws"]), word)
            anchor = next(d for d in e["draws"] if d["color"]["g"] < 0.95 and d["color"]["b"] < 0.6)
            self.assertEqual(anchor["text"], word[o])  # アンカーの字が黄色
            self.assertAlmostEqual(anchor["x"] + 0.55 * anchor["size"] / 2, R.EN_W / 2, delta=0.5)  # その字が箱の真ん中
        self.assertLess(ev[0]["draws"][0]["size"], ev[1]["draws"][0]["size"])  # pop は 0.9 倍

    def test_a_long_word_shrinks_to_fit_the_plate(self):
        ev = self._run([("supercalifragilisticexpialidocious", 0)])
        d = ev[0]["draws"]
        self.assertLess(d[0]["size"], R.EN_SIZE)
        xs = [(x["x"], x["x"] + 0.55 * x["size"] * len(x["text"])) for x in d]
        self.assertGreaterEqual(min(a for a, _ in xs), 0)
        self.assertLessEqual(max(b for _, b in xs), R.EN_W)


class InklingTuneTests(unittest.TestCase):
    def test_inkling_brain_defaults_to_tighter_temperature_and_max_tokens(self):
        pc = L.Brain("robo", "http://127.0.0.1:9", "inkling-2-mini-sq-10", "PC", cb_model="Inkling-2-Mini SQ-10")
        mac = L.Brain("maru3", "http://127.0.0.1:9", "Qwen4-35B-A3B", "Mac", cb_model="Qwen4-35B GSQ-IQ3_XXS")
        self.assertTrue(pc.is_inkling())
        self.assertFalse(mac.is_inkling())
        self.assertEqual(pc.line_temperature(0.8), 0.65)
        self.assertEqual(pc.line_max_tokens(80), 64)
        self.assertEqual(mac.line_temperature(0.8), 0.8)
        self.assertEqual(mac.line_max_tokens(80), 80)

    def test_explicit_robo_overrides_win_over_inkling_defaults(self):
        pc = L.Brain("robo", "http://127.0.0.1:9", "inkling-2-mini-sq-10", "PC",
                     gen_temperature=0.6, gen_max_tokens=70)
        self.assertEqual(pc.line_temperature(0.8), 0.6)
        self.assertEqual(pc.line_max_tokens(80), 70)


if __name__ == "__main__":
    unittest.main()
