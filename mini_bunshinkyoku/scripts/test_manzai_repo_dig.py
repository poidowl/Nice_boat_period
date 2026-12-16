#!/usr/bin/env python3
"""リポジトリ自己発掘漫才エンジン (manzai_repo_dig.py) ＆ 休眠器官結線の単体・統合テスト。"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import manzai_comments as cm  # noqa: E402
import manzai_loop as L  # noqa: E402
import manzai_repo_dig as rd  # noqa: E402
import manzai_topics as tp  # noqa: E402


class FakeBrain:
    def __init__(self, key: str, label: str, model: str = "Qwen4-35B-A3B",
                 en_reply: str = "Mac is guzzling 24.5 watts while PC burns 178.2 watts!",
                 ja_reply: str = "ワシは24.5ワットでPCは178.2ワットやがな！"):
        self.key = key
        self.label = label
        self.model = model
        self.cb_model = model
        self.cb_spec = "M6 Mac mini 32GB" if key == "maru3" else "32GB RAM Gefo4060"
        self.url = "http://127.0.0.1:9"
        self.timeout = 5.0
        self.en_reply = en_reply
        self.ja_reply = ja_reply
        self.last_en_beep = ""
        self.seen_chat: list[tuple[str, object]] = []
        self.seen_beat_hints: list[str] = []

    def is_quark(self) -> bool:
        return "quark" in self.model.lower()

    def is_vision_gemma(self) -> bool:
        return "gemma4-e4b" in self.model.lower()

    def is_inkling(self) -> bool:
        return self.is_quark()

    def probe(self) -> dict:
        return {"ok": True, "ttft_ms": 220, "gen_ms": 480, "tok_s": 40.0, "tokens": 14, "at_ms": 1, "machine": self.label}

    def chat(self, system: str, user, **kw) -> dict:
        self.seen_chat.append((system, user))
        return {
            "text": self.en_reply,
            "thought": "",
            "ttft_ms": 200,
            "gen_ms": 450,
            "tokens": 14,
            "tok_s": 40.0,
            "tok_s_src": "fake",
            "surprise": 1.1,
        }

    def translate_ja(self, text: str, k: str, prev=None, beep=None, timeout=6.0, *, beat_hint: str = "") -> str:
        self.seen_beat_hints.append(beat_hint)
        return self.ja_reply


def _seed_backstage_strata(w: Path) -> None:
    (w / "power_watts.json").write_text(
        json.dumps({"mac_w": 24.5, "pc_w": 178.2, "m1_w": 14.0, "total_w": 216.7}),
        encoding="utf-8",
    )
    (w / "token_totals.json").write_text(
        json.dumps({"mac": 51200, "pc": 20400}),
        encoding="utf-8",
    )
    (w / "manzai_lang_stats.json").write_text(
        json.dumps({
            "machines": {
                "Mac": {"lines": 120, "latin": 3, "zh": 7},
                "PC": {"lines": 110, "latin": 1, "zh": 2},
            }
        }),
        encoding="utf-8",
    )
    (w / "mimi_kansa.jsonl").write_text(
        json.dumps({
            "scene_seq": 44,
            "state": "LIVE",
            "speaker": "PC",
            "subtitle": "一生懸命コード書いてんねん",
            "heard_text": "一生けん玉買ってんねん",
            "cer_pct": 33,
        }, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    (w / "manzai_loop.log.jsonl").write_text(
        "\n".join([
            json.dumps({"ev": "standin_slow", "who": "robo", "fallback": "maru3", "wait_ms": 6180}),
            json.dumps({"ev": "standin_slow", "who": "robo", "fallback": "maru3", "wait_ms": 6420}),
            json.dumps({"ev": "reject", "who": "maru3", "why": "generic_tsukkomi"}),
        ]) + "\n",
        encoding="utf-8",
    )
    (w / "yosou_kouzu.jsonl").write_text(
        "\n".join(
            json.dumps({
                "kind": "grade",
                "verdict": "scored",
                "majority_hit": True,
                "pattern_hit": (i % 5 != 0),
                "pattern_desc": "3拍周期(std→std→close)",
            }, ensure_ascii=False)
            for i in range(10)
        ) + "\n",
        encoding="utf-8",
    )


class RepoDigTests(unittest.TestCase):
    def test_repo_native_topics_satisfy_strict_topic_parser_and_hygiene(self):
        raw = "\n".join(rd.REPO_NATIVE_TOPICS)
        parsed, rejected = tp.parse_topics(raw, set())
        self.assertEqual(tuple(parsed), rd.REPO_NATIVE_TOPICS, f"rejected={rejected}")
        for t in rd.REPO_NATIVE_TOPICS:
            self.assertIn(t, L.TOPICS)
            self.assertEqual(rd.sanitize_fossil_text(t), t)

    def test_excavates_all_five_strata_and_blocks_dangerous_log_fossils(self):
        with tempfile.TemporaryDirectory() as d:
            w = Path(d)
            _seed_backstage_strata(w)
            # 危険語を含む空耳行が紛れ込んでもフェイルクローズで弾くこと
            with (w / "mimi_kansa.jsonl").open("a", encoding="utf-8") as fh:
                fh.write(json.dumps({
                    "scene_seq": 45,
                    "state": "LIVE",
                    "speaker": "Mac",
                    "subtitle": "https://example.com 192.168.50.185",
                    "heard_text": "殺すぞカチコミや",
                    "cer_pct": 40,
                }, ensure_ascii=False) + "\n")

            ex = rd.RepoExcavator(w)
            hooks, facts = ex.refresh(round_no=0, force=True)
            by_kind = {h.kind: h for h in hooks}
            self.assertTrue({"soramimi", "metabolism", "rap_sheet", "yosouya_bookie", "vocal_surgery"} <= set(by_kind))
            self.assertIn("一生けん玉買ってんねん", by_kind["soramimi"].en_hook)
            self.assertNotIn("example.com", by_kind["soramimi"].en_hook)
            self.assertNotIn("192.168", by_kind["soramimi"].en_hook)

            # 発掘数値が facts に揃っていること
            for expected in (24.5, 178.2, 216.7, 51200.0, 20400.0, 33.0, 7.0, 2.0, 80.0, 244.0, 162.0, 52.0, 6.0):
                self.assertIn(expected, facts)

            # 全フックが HARD_BAN 語幹・BEEP語・実在漫才師名を一切含まないこと
            for rno in range(3):
                anat_hk, _ = rd._excavate_repo_anatomy(ex.repo_dir, rno)
                for h in [*hooks, anat_hk]:
                    blob = f"{h.en_hook} {h.ja_tag} {h.quark_hook}"
                    sh = cm.shadow(blob)
                    for ban in cm._ALL_BAN:
                        if ban:
                            self.assertNotIn(ban, sh, f"ban={ban} in {h.kind}")
                    for bad_name in rd._FORBIDDEN_PROPER_NAMES:
                        self.assertNotIn(bad_name, blob)

    def test_spool_writes_dormant_rust_organs_facts_emotion_and_sfx(self):
        with tempfile.TemporaryDirectory() as d:
            w = Path(d)
            sp = L.Spool(w)
            seq = sp.write(
                3, "Mac", "ワシは24.5ワットやがな！", "llm", "Qwen Mac", "待機電力計", "maru3",
                extra={
                    "facts": [24.5, 178.2, True, float("nan")],
                    "facts_ts": 1765890000,
                    "emotion": "tsukkomi",
                    "sfx_cue": "slap",
                    "gap_ms": -145,
                },
            )
            written = json.loads((w / "manzai_spool" / f"{seq:016d}.json").read_text(encoding="utf-8"))
            self.assertEqual(written["facts"], [24.5, 178.2])
            self.assertEqual(written["facts_ts"], 1765890000)
            self.assertEqual(written["emotion"], "tsukkomi")
            self.assertEqual(written["sfx_cue"], "slap")
            self.assertEqual(written["gap_ms"], -145)

            # "none" や未知の SFX は書かれないこと
            seq2 = sp.write(
                3, "PC", "ほんまですやん", "llm", "Qwen PC", "待機電力計", "robo",
                extra={"sfx_cue": "none", "emotion": "bad;drop"},
            )
            written2 = json.loads((w / "manzai_spool" / f"{seq2:016d}.json").read_text(encoding="utf-8"))
            self.assertNotIn("sfx_cue", written2)
            self.assertNotIn("emotion", written2)

    def test_show_end_to_end_wires_qwen_vision_quark_spool_and_killswitch(self):
        with tempfile.TemporaryDirectory() as d:
            w = Path(d)
            _seed_backstage_strata(w)
            a = L.build_args(["--work", d, "--no-mc", "--no-detect-model", "--beep-rate", "0", "--ahead", "20"])
            L.apply_cast(a)
            b_robo = FakeBrain("robo", "PC")
            b_maru = FakeBrain("maru3", "Mac")
            show = L.Show(a, brains={"robo": b_robo, "maru3": b_maru})
            show.round = 1
            show._begin_round_beats(10)

            # 1) 直接 prompt_for を呼んだ単体契約（_activate_turn_beat 未呼出）では system も user も一切変わらない
            sys_plain, _ = show.prompt_for("maru3", "boke", "回転寿司", "")
            self.assertTrue(sys_plain.endswith(L.RULES_EN))

            # 2) クライマックス山場ツッコミ（turn 7/10）を有効化して air_llm まで通す
            show._activate_turn_beat(7, "maru3", "watcher", "待機電力計")
            self.assertIsNotNone(show._active_dig)
            self.assertEqual(show._active_dig.sfx_cue, "slap")
            self.assertEqual(show._active_dig.emotion, "tsukkomi")

            ok = show.air_llm("maru3", "watcher", "待機電力計")
            self.assertTrue(ok)
            sys_called, usr_called = b_maru.seen_chat[-1]
            self.assertTrue(sys_called.endswith(L.RULES_EN))
            self.assertIn("[REPO EXCAVATION — LIVE WATTS & TOKEN BILL]", str(usr_called))

            spool_files = sorted((w / "manzai_spool").glob("*.json"))
            self.assertEqual(len(spool_files), 1)
            spooled = json.loads(spool_files[0].read_text(encoding="utf-8"))
            self.assertEqual(spooled.get("sfx_cue"), "slap")
            self.assertEqual(spooled.get("emotion"), "tsukkomi")
            self.assertIn(24.5, spooled.get("facts") or [])
            self.assertIn(178.2, spooled.get("facts") or [])
            self.assertGreater(int(spooled.get("facts_ts") or 0), 0)

            # 3) Vision Gemma4 E4B 経路と Quark 150M 経路にも裏発掘メモが届くこと
            b_vis = FakeBrain("robo", "PC", model="gemma4-e4b-it")
            show_vis = L.Show(a, brains={"robo": b_vis, "maru3": b_maru})
            show_vis.round = 1
            show_vis._begin_round_beats(10)
            show_vis._activate_turn_beat(2, "robo", "drawer", "空耳の証拠")
            r_vis = show_vis.gen_line("robo", "drawer", "空耳の証拠")
            self.assertIsNotNone(r_vis)
            self.assertIn("Backstage scoop", str(b_vis.seen_chat[-1][1]))

            b_qk = FakeBrain("robo", "PC", model="quark-150m")
            show_qk = L.Show(a, brains={"robo": b_qk, "maru3": b_maru})
            show_qk.round = 1
            show_qk._begin_round_beats(10)
            show_qk._activate_turn_beat(2, "robo", "drawer", "銅鑼とパンダ")
            q_sys, _ = show_qk.prompt_for_quark("robo", "銅鑼とパンダ")
            self.assertIn("Backstage scoop:", q_sys)

            # 4) 0秒ホットオフ (<work>/manzai_repo_dig.off) で即座に完全バイパスされること
            (w / "manzai_repo_dig.off").write_text("", encoding="utf-8")
            show._activate_turn_beat(7, "maru3", "watcher", "待機電力計")
            self.assertIsNone(show._active_dig)


if __name__ == "__main__":
    unittest.main()
