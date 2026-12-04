"""漫才オーケストレーター（manzai_loop / manzai_mc / manzai_guard）のテスト。

    python3 scripts/test_manzai.py        # 外部への通信なし（モックの llama.cpp を 127.0.0.1 に立てる）
"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import manzai_guard as guard  # noqa: E402
import manzai_loop as L  # noqa: E402
import manzai_mc as mc  # noqa: E402

L.apply_cast(L.build_args(["--work", tempfile.gettempdir()]))

# 試走（「時差ボケ団」の回）で実際に出た行
TRIAL_LATIN = [
    "うちツッコミ入れた頃には、あいつの名前が already Wikiに載っとるわ。",
    "せやな、0.14秒の差は also 音痴やろ、あいつ。",
    "0.14秒早かってもう音源 released やんか、うちはツッコミ入れとる間に chart in されとるねん。",
]
TRIAL_ZH = "せやせや、あいつの0.04秒やと「え、そんな早就い？」ってツッコミたわ。"
MEAS = {
    "robo": {"ok": True, "ttft_ms": 1270, "tok_s": 29.6, "gen_ms": 3100, "machine": "PC"},
    "maru3": {"ok": True, "ttft_ms": 290, "tok_s": 42.0, "gen_ms": 1400, "machine": "关亡婆"},
}


class GuardTest(unittest.TestCase):
    def test_trial_latin_words_are_caught_and_stripped(self):
        self.assertEqual(guard.latin_words(TRIAL_LATIN[0]), ["already"])
        self.assertEqual(guard.latin_words(TRIAL_LATIN[1]), ["also"])
        self.assertEqual(guard.latin_words(TRIAL_LATIN[2]), ["released", "chart", "in"])
        s = guard.strip_latin(TRIAL_LATIN[2])
        self.assertFalse(guard.latin_words(s))
        self.assertIn("音源", s)
        self.assertEqual(guard.strip_latin(TRIAL_LATIN[0]), "うちツッコミ入れた頃には、あいつの名前がWikiに載っとるわ。")

    def test_allowlist_keeps_names_tags_and_digits(self):
        for ok in ("くえんPCふぉーとQwenまっく4", "LLMのCMをWikiで見た", "M6とM1、0.29秒", "Macでも動く"):
            self.assertEqual(guard.latin_words(ok), [], ok)

    def test_chinese_leak_is_caught(self):
        self.assertTrue(guard.has_leak(TRIAL_ZH))
        self.assertEqual(guard.reject_reason(TRIAL_ZH.replace("うち", ""), [], None), "lang_leak")
        self.assertFalse(guard.has_leak("せやな、0.14秒の差は別次元やろ。"))

    def test_pronouns_are_kept_apart(self):
        # 試走では二人とも「うち」だった → 両方とも落とす
        self.assertTrue(guard.has_persona_pronoun_drift("robo", "うちはツッコミで確定やわ"))
        self.assertTrue(guard.has_persona_pronoun_drift("maru3", "うちが言えへん間にオチ決まってるやんか"))
        self.assertTrue(guard.has_persona_pronoun_drift("robo", "ワシが先にしゃべるで"))
        self.assertTrue(guard.has_persona_pronoun_drift("maru3", "ボクはツッコミです"))
        self.assertFalse(guard.has_persona_pronoun_drift("robo", "ボクはツッコミで確定です"))
        self.assertFalse(guard.has_persona_pronoun_drift("maru3", "ワシがボケたる"))
        self.assertEqual(guard.reject_reason(TRIAL_LATIN[0], [], None, who="maru3"), "pronoun")

    def test_reject_order_and_repeat(self):
        self.assertEqual(guard.reject_reason("ワシの名前が already 載っとるわ", [], None, who="maru3"), "latin")
        line = "ボクの計算では、きみの返事はいつも早すぎます"
        self.assertEqual(guard.reject_reason(line, [line], None, who="robo"), "repeat")
        self.assertIsNone(guard.reject_reason("ワシは冷蔵庫の中で寝とるんや", [line], line, who="maru3"))

    def test_clean_line_strips_new_and_old_name_tags(self):
        self.assertEqual(guard.clean_line("Qwenまっく4：ワシの番や"), "ワシの番や")
        self.assertEqual(guard.clean_line("【くえんPCふぉー】: ボクです"), "ボクです")
        self.assertEqual(guard.clean_line("<think>x</think>PC：ボクです\n次の行"), "ボクです")

    def test_tts_reading_spells_names_and_allowlisted_words(self):
        names = {mc.CHAR[k]: mc.KANA[k] for k in L.KEYS}
        self.assertEqual(guard.tts_reading("くえんPCふぉーとQwenまっく4", names), "くえんぴーしーふぉーとくえんまっくふぉー")
        self.assertEqual(guard.tts_reading("M6のLLMは0.3秒", names), "えむしっくすのえるえるえむは0.3秒")

    def test_rut(self):
        same = ["ワシは冷蔵庫や、冷蔵庫の中で寝とるんや"] * 10
        self.assertTrue(guard.in_rut(same))
        varied = [f"ワシは{n}の話がしたいんや" for n in "春夏秋冬朝昼晩山川海"]
        self.assertFalse(guard.in_rut(varied[:5]))


class McTest(unittest.TestCase):
    def test_measure_line_names_whose_number_and_uses_only_measured_values(self):
        s = mc.measure_line("maru3", MEAS["maru3"])
        self.assertTrue(s.startswith("Qwenまっく4、あんた（关亡婆）は"), s)
        self.assertIn("0.3秒", s)
        self.assertIn("毎秒42トークン", s)
        self.assertNotIn("1.3秒", s)  # 相方の数字は混ぜない
        self.assertIn("測れへんかった", mc.measure_line("robo", {"ok": False}))
        self.assertNotIn("秒", mc.measure_line("robo", {"ok": False}))

    def test_identity_line_has_name_tag_pronoun_and_both_numbers(self):
        s = mc.identity_line("maru3", MEAS)
        self.assertIn("あなたはQwenまっく4（略してまっく、一人称ワシ、关亡婆で動く）", s)
        self.assertIn("あなたの最初の一言までは0.3秒", s)
        self.assertIn("相方はくえんPCふぉー（略してPC、一人称ボク、PCで動く）", s)
        self.assertIn("相方の最初の一言までは1.3秒", s)
        self.assertNotIn("Qwen4", s)

    def test_context_blocks_are_attributed_to_the_mc_and_label_addressees(self):
        s = mc.mc_context(MEAS, [{"text": "PCがんばれ", "to": "robo"}, {"text": "二人ともおもろい", "to": "both"}], "maru3")
        self.assertIn("司会が", s)
        self.assertIn("あんた＝Qwenまっく4（关亡婆）", s)
        self.assertIn("相方＝くえんPCふぉー（PC）", s)
        self.assertIn("（相方宛て）PCがんばれ", s)
        self.assertIn("（二人宛て）二人ともおもろい", s)
        self.assertIn("くえんPCふぉー宛て", mc.comment_read({"text": "がんばれ", "to": "robo"}))

    def test_voice_note(self):
        vm = L.VoiceMap()
        s = mc.voice_note("robo", 29.6, vm.for_tps(29.6))
        self.assertEqual(s, "今のくえんPCふぉーは、書き出しが毎秒30トークン。せやからゆっくり低めの声です。")
        self.assertIn("早口で高め", mc.voice_note("maru3", 42.0, vm.for_tps(42.0)))


class DecisionTest(unittest.TestCase):
    def test_who_of_names_tags_and_old_names(self):
        for v, k in (("くえんPCふぉー", "robo"), ("PC", "robo"), ("ロボアンカ", "robo"),
                     ("Qwenまっく4", "maru3"), ("まっく", "maru3"), ("丸三つぬくみ", "maru3"), ("关亡婆", "maru3")):
            self.assertEqual(L.who_of(v), k, v)
        self.assertIsNone(L.who_of("だれか"))
        self.assertEqual(L.parse_to("??"), "both")

    def test_parse_decision(self):
        d = L.parse_decision('はい {"combo_name": "時差ボケ団", "boke": "Qwenまっく4", "tsukkomi": "くえんPCふぉー"}')
        self.assertEqual(d, {"combo_name": "時差ボケ団", "boke": "maru3", "tsukkomi": "robo"})
        self.assertIsNone(L.parse_decision("決められへん"))
        self.assertIsNone(L.parse_decision('{"combo_name": "x", "boke": "PC", "tsukkomi": "PC"}'))
        self.assertIsNone(L.parse_decision('{"combo_name": "Super Combo", "boke": "PC"}'))

    def test_self_decide_may_overrule_the_ttft_rule(self):
        # 試走: 速い关亡婆（まっく）がボケ、遅い PC がツッコミ ＝ 測定の決まりとは逆。それを残す。
        d = {"combo_name": "時差ボケ団", "boke": "maru3", "tsukkomi": "robo"}
        c = L.resolve_decision(d, dict(d), MEAS)
        self.assertEqual((c["boke"], c["tsukkomi"], c["decided_by"]), ("maru3", "robo", "self_decide"))
        self.assertEqual(L.fastest_ttft_tsukkomi(MEAS), ("robo", "maru3"))

    def test_disagreement_falls_back_to_fastest_ttft(self):
        a = {"combo_name": "時差ボケ団", "boke": "maru3", "tsukkomi": "robo"}
        b = {"combo_name": "早口団", "boke": "robo", "tsukkomi": "maru3"}
        c = L.resolve_decision(a, b, MEAS)
        self.assertEqual((c["boke"], c["tsukkomi"], c["decided_by"]), ("robo", "maru3", "fallback_fastest_ttft"))
        self.assertEqual(c["combo_name"], "早口団")  # ツッコミ側の案
        c = L.resolve_decision(None, None, MEAS)
        self.assertEqual(c["decided_by"], "fallback_fastest_ttft")


class VoiceMapTest(unittest.TestCase):
    def test_typical_speeds_stay_inside_the_clamp(self):
        vm = L.VoiceMap()
        m6, pc = vm.for_tps(42.0), vm.for_tps(28.0)
        for v in (m6, pc):
            self.assertTrue(0.8 < v["voice_rate"] < 1.3, v)
            self.assertTrue(0.85 < v["voice_hz_scale"] < 1.2, v)
        self.assertGreater(m6["voice_rate"], 1.0)
        self.assertGreater(m6["voice_hz_scale"], 1.0)
        self.assertLess(pc["voice_rate"], 1.0)
        self.assertLess(pc["voice_hz_scale"], 1.0)
        self.assertEqual(vm.for_tps(33.0)["voice_rate"], 1.0)

    def test_clamp_and_off(self):
        vm = L.VoiceMap()
        self.assertEqual(vm.for_tps(500)["voice_rate"], 1.3)
        self.assertEqual(vm.for_tps(500)["voice_hz_scale"], 1.2)
        self.assertEqual(vm.for_tps(1)["voice_rate"], 0.8)
        self.assertEqual(vm.for_tps(1)["voice_hz_scale"], 0.85)
        self.assertEqual(vm.for_tps(None), {})
        self.assertEqual(L.VoiceMap(on=False).for_tps(40), {})

    def test_llama_timings_preferred_over_wall_clock(self):
        self.assertEqual(L.tok_s_from({"predicted_per_second": 41.7}, 30.0), (41.7, "llama_timings"))
        self.assertEqual(L.tok_s_from({}, 30.0), (30.0, "wall_clock"))
        self.assertEqual(L.tok_s_from({"predicted_per_second": "x"}, None), (None, ""))


class InjectTest(unittest.TestCase):
    def test_off_by_default_and_addressees(self):
        self.assertFalse(L.build_args(["--work", "/tmp"]).inject)
        with tempfile.TemporaryDirectory() as d:
            q = L.InjectQueue(Path(d))
            q.put("PCがんばれ", "たろう", "PC")
            q.put("まっく早すぎ already", "", "まっく")
            q.put("ふたりとも好き", "", "both")
            (Path(d) / "manzai_inject").mkdir()
            (Path(d) / "manzai_inject" / "a.json").write_text(json.dumps({"text": "ファイルから", "to": "maru3"}))
            got = q.pop_comments()
            self.assertEqual(len(got), 2)
            self.assertEqual(got[0], {"text": "PCがんばれ", "from": "たろう", "to": "robo"})
            self.assertEqual(got[1]["to"], "maru3")
            self.assertNotIn("already", got[1]["text"])
            got = q.pop_comments()
            self.assertEqual([c["to"] for c in got], ["both", "maru3"])


# ---------------------------------------------------------------------------- end to end


class MockLlama:
    """llama.cpp の /v1/chat/completions（SSE）を真似る。返す行は台本どおり。"""

    def __init__(self, lines: list[str], decision: dict, tps: float, fail: bool = False):
        # 演じるキャラごとの台本（代役のときは相方の台本を使う）
        self.by_char = {"くえんPCふぉー": list(ROBO_LINES), "Qwenまっく4": list(MARU_LINES)}
        self.lines, self.decision, self.tps, self.fail = list(lines), decision, tps, fail
        self.prompts: list[dict] = []
        me = self

        class H(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                me.prompts.append(body)
                if me.fail:
                    self.send_response(503)
                    self.end_headers()
                    return
                sys_p, user = body["messages"][0]["content"], body["messages"][1]["content"]
                if "JSONだけ" in sys_p:
                    text = json.dumps(me.decision, ensure_ascii=False)
                elif "簡潔に答える" in sys_p:
                    text = "春。夏。秋。冬。"
                else:
                    who = next((n for n in me.by_char if sys_p.startswith(f"あなたは{n}")), None)
                    pool = me.lines if me.lines and who and me.lines[0][:2] == me.by_char[who][0][:2] else me.by_char.get(who, [])
                    text = pool.pop(0) if pool else "ほな、次いこか"
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                pieces = [text[i:i + 3] for i in range(0, len(text), 3)]
                for p in pieces:
                    self.wfile.write(b"data: " + json.dumps({"choices": [{"delta": {"content": p}}]}).encode() + b"\n\n")
                fin = {"choices": [], "usage": {"completion_tokens": len(pieces)},
                       "timings": {"predicted_per_second": me.tps, "prompt_ms": 12.0}}
                self.wfile.write(b"data: " + json.dumps(fin).encode() + b"\n\n")
                self.wfile.write(b"data: [DONE]\n\n")

        self.srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.url = f"http://127.0.0.1:{self.srv.server_address[1]}/v1"
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def close(self):
        self.srv.shutdown()
        self.srv.server_close()


class FakeAir(threading.Thread):
    """M1 の放送ループの代わり: スプールを拾って aired（または指定 seq を dropped）を返す。"""

    def __init__(self, work: Path, drop_text: str | None = None):
        super().__init__(daemon=True)
        self.work, self.drop_text, self.stop, self.seen = work, drop_text, False, []

    def run(self):
        sp = self.work / "manzai_spool"
        while not self.stop:
            for f in sorted(sp.glob("*.json")):
                obj = json.loads(f.read_text(encoding="utf-8"))
                f.unlink()
                self.seen.append(obj)
                st = "aired"
                if self.drop_text and obj["kind"] == "llm" and self.drop_text in obj["text"]:
                    st, self.drop_text = "dropped", None
                ack = {"seq": obj["seq"], "status": st, "reason": "fuse" if st == "dropped" else "",
                       "aired_ts_ms": L.now_ms(), "dur_ms": 50}
                with (self.work / "manzai_ack.jsonl").open("a", encoding="utf-8") as fh:
                    fh.write(json.dumps(ack) + "\n")
            time.sleep(0.02)


DECISION = {"combo_name": "時差ボケ団", "boke": "Qwenまっく4", "tsukkomi": "くえんPCふぉー"}
ROBO_LINES = ["ボクの計算では、話し合いが必要です", "ボクがツッコミで決まりですね",
              "ボクは冷蔵庫の温度を毎朝見ています", "ボクの冷蔵庫には、プリンが三つ入っています",
              "ボクは散歩の道順を最適化しました", "ボクの靴は左右で重さが違います"]
MARU_LINES = ["ワシがボケたるわ、まかしとき", "ワシは時差ボケ団でええと思うで",
              "ワシの冷蔵庫は開けたら歌いだすんや", "ワシなんか冷凍庫で昼寝しとったで",
              "ワシは散歩の途中で迷子の鳩を拾うたんや", "ワシのサンダルは片方だけ演歌が好きなんや"]


class EndToEndTest(unittest.TestCase):
    def _show(self, work, robo, maru, *extra):
        a = L.build_args(["--work", str(work), "--robo-url", robo.url, "--maru3-url", maru.url,
                          "--rounds", "1", "--lines-per-round", "4", "--decide-lines", "2",
                          "--ahead", "1", "--filler-after", "30", "--air-timeout", "10", "--drain",
                          "--voice-note-every", "3", *extra])
        L.apply_cast(a)
        return L.Show(a)

    def test_opening_decides_saves_measurements_and_streams_voice_overrides(self):
        robo = MockLlama(ROBO_LINES + ["ボクのwifiは already 遅い"], DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            air = FakeAir(work)
            air.start()
            try:
                self._show(work, robo, maru).run(rounds=1)
            finally:
                air.stop = True
                air.join(2)
                robo.close()
                maru.close()
            combo = json.loads((work / "manzai_combo.json").read_text(encoding="utf-8"))
            self.assertEqual((combo["combo_name"], combo["boke"], combo["tsukkomi"]), ("時差ボケ団", "maru3", "robo"))
            self.assertEqual(combo["decided_by"], "self_decide")
            self.assertEqual(combo["boke_name"], "Qwenまっく4")
            self.assertTrue(combo["measurements"]["robo"]["ok"])
            self.assertEqual(combo["measurements"]["maru3"]["tok_s"], 42.0)
            self.assertEqual(combo["robo"]["name"], "くえんPCふぉー")

            mc_lines = [o["text"] for o in air.seen if o["role"] == "mc"]
            self.assertTrue(any(t.startswith("Qwenまっく4、あんた（关亡婆）は") for t in mc_lines), mc_lines)
            self.assertTrue(any("毎秒28トークン" in t and "ゆっくり" in t for t in mc_lines)
                            or any("毎秒42トークン" in t and "早口" in t for t in mc_lines), mc_lines)
            llm = [o for o in air.seen if o["kind"] == "llm" and o["role"] in ("robo", "maru3")]
            self.assertTrue(llm)
            for o in llm:
                self.assertEqual(o["speaker"], mc.CHAR[o["role"]])
                self.assertIn("voice_rate", o)
                if o["role"] == "maru3":
                    self.assertGreater(o["voice_rate"], 1.0)
                    self.assertGreater(o["voice_hz_scale"], 1.0)
                else:
                    self.assertLess(o["voice_rate"], 1.0)
                self.assertNotIn("already", o["text"])
                self.assertNotIn("うち", o["text"])

            # 毎ターンのプロンプトに名前・略称・一人称・自分と相方の秒数、履歴はフルネームの名札
            turn = [p for p in maru.prompts if "次のセリフ" in p["messages"][1]["content"]]
            self.assertTrue(turn)
            for p in turn:
                sys_p, user = p["messages"][0]["content"], p["messages"][1]["content"]
                self.assertIn("あなたはQwenまっく4（略してまっく、一人称ワシ", sys_p)
                self.assertIn("相方はくえんPCふぉー（略してPC、一人称ボク", user)
                self.assertFalse(p["chat_template_kwargs"]["enable_thinking"])
                self.assertLessEqual(p["max_tokens"], 80)
            self.assertTrue(any("くえんPCふぉー：ボク" in p["messages"][1]["content"] for p in turn))
            first = [p for p in maru.prompts if "話し合って" in p["messages"][1]["content"]]
            self.assertTrue(first and "あんた＝Qwenまっく4（关亡婆）" in first[0]["messages"][1]["content"])

    def test_kill_switch_file_drops_voice_overrides_and_notes(self):
        robo = MockLlama(ROBO_LINES, DECISION, 28.0)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            (work / "manzai_voice_map.off").write_text("")
            air = FakeAir(work)
            air.start()
            try:
                self._show(work, robo, maru).run(rounds=1)
            finally:
                air.stop = True
                air.join(2)
                robo.close()
                maru.close()
            self.assertTrue(air.seen)
            self.assertFalse(any("voice_rate" in o for o in air.seen))
            self.assertFalse(any("トークン。せやから" in o["text"] for o in air.seen))

    def test_dropped_line_is_regenerated_and_dead_machine_gets_a_standin(self):
        robo = MockLlama(ROBO_LINES, DECISION, 28.0, fail=True)
        maru = MockLlama(MARU_LINES, DECISION, 42.0)
        with tempfile.TemporaryDirectory() as d:
            work = Path(d)
            air = FakeAir(work, drop_text="冷蔵庫")
            air.start()
            try:
                show = self._show(work, robo, maru, "--reset-combo")
                show.run(rounds=1)
            finally:
                air.stop = True
                air.join(2)
                robo.close()
                maru.close()
            self.assertIn("robo", show.down)
            log = [json.loads(x) for x in (work / "manzai_loop.log.jsonl").read_text(encoding="utf-8").splitlines()]
            self.assertTrue(any(e["ev"] == "dropped" for e in log))
            self.assertTrue(any(e["ev"] == "line" and e.get("standin") for e in log))
            combo = json.loads((work / "manzai_combo.json").read_text(encoding="utf-8"))
            self.assertFalse(combo["measurements"]["robo"]["ok"])


if __name__ == "__main__":
    unittest.main(verbosity=1)
