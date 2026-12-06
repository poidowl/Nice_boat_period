"""Tier 3 — Cross-Feature Combination E2E Tests (T3_01–T3_06).

Verifies pairwise and multi-component interactions across Python duo/ and
Rust mini_bunshinkyoku strictly through public CLI, HTTP, and filesystem contracts.
"""

from __future__ import annotations

import ast
import json
import time
import unittest

from tests_e2e.helpers import (
    VALID_CANVAS_KINDS,
    MockLLMServer,
    ScriptedResponse,
    TempWorkDir,
    extract_reviewer_non_code_text,
    find_proposal_dirs,
    list_spool_files,
    make_reviewer_response,
    make_writer_response,
    read_acks,
    read_spool_entries,
    require_broadcast_env,
    require_duo,
    run_mini_bunshinkyoku,
    run_review_loop,
    start_mini_bunshinkyoku,
    strip_code_from_text,
    valid_sample_canvas,
    validate_flat_spool_entry,
    validate_mp4,
    write_canvas_json,
    write_raw_spool_file,
    write_spool_entry,
)


class TestTier3Combinations(unittest.TestCase):
    """Tier 3 cross-feature combination tests T3_01 through T3_06."""

    def test_t3_01_ast_rejection_triggers_request_changes_then_clean_revision_approves(self) -> None:
        """T3_01: F7 + F9 (Layer 0 AST) + F10 (Draft -> Reject -> Revise -> Approve)."""
        require_duo(self)
        unsafe_code = "import subprocess\nsubprocess.run(['id'])\n"
        clean_code = (
            "def next_turn(turn: int) -> str:\n"
            "    return 'writer' if turn % 2 == 0 else 'reviewer'\n"
        )
        with (
            MockLLMServer(
                responses=[
                    ScriptedResponse(content=make_writer_response(unsafe_code)),
                    ScriptedResponse(content=make_writer_response(clean_code)),
                ]
            ) as writer_srv,
            MockLLMServer(
                responses=[
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response(
                            "REQUEST_CHANGES",
                            issues=["Static security gate triggered"],
                            request_body=body,
                        )
                    ),
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response("APPROVE", request_body=body)
                    ),
                ]
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_t3_01_") as twd,
        ):
            res = run_review_loop(
                [
                    "--writer-url",
                    writer_srv.base_url,
                    "--reviewer-url",
                    reviewer_srv.base_url,
                    "--work",
                    str(twd.work_dir),
                    "--topic",
                    "Turn scheduler",
                    "--max-rounds",
                    "3",
                    "--no-air",
                    "--cycles",
                    "1",
                ]
            )
            self.assertEqual(res.returncode, 0, f"T3_01 failed:\n{res.stderr}")
            self.assertEqual(len(writer_srv.chat_requests()), 2)
            self.assertEqual(len(reviewer_srv.chat_requests()), 2)

            r1_non_code = extract_reviewer_non_code_text(
                reviewer_srv.chat_requests()[0], unsafe_code
            )

            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            pdir = pdirs[0]
            for name in ("proposal.py", "review.md", "history.json", "meta.json"):
                self.assertTrue((pdir / name).is_file(), f"Missing {name}")

            prop = (pdir / "proposal.py").read_text(encoding="utf-8")
            ast.parse(prop)
            self.assertNotIn("subprocess", prop)
            hist_text = (pdir / "history.json").read_text(encoding="utf-8")
            hist_non_code = strip_code_from_text(hist_text, unsafe_code)
            self.assertIn(
                "subprocess",
                (r1_non_code + "\n" + hist_non_code).lower(),
                "Expected Reviewer round 1 prompt or history.json to contain AST finding for subprocess outside echoed code",
            )
            self.assertIn("REQUEST_CHANGES", hist_text)
            self.assertIn("APPROVE", hist_text)

    def test_t3_02_failover_on_reviewer_500_still_emits_valid_flat_spool(self) -> None:
        """T3_02: F7 (HTTP 500) + F8 (atomic flat JSON spool) + F10 (single-node failover)."""
        require_duo(self)
        clean_code = "def healthy() -> bool:\n    return True\n"

        def writer_or_failover(body: dict | None, idx: int) -> ScriptedResponse:
            prompt = json.dumps(body or {}, ensure_ascii=False).lower()
            if idx > 0 and ("review" in prompt or "verdict" in prompt or "approve" in prompt or "レビュー" in prompt):
                return ScriptedResponse(content=make_reviewer_response("APPROVE", request_body=body))
            return ScriptedResponse(content=make_writer_response(clean_code))

        with (
            MockLLMServer(default_response=writer_or_failover) as writer_srv,
            MockLLMServer(online=False, offline_mode="http_500") as reviewer_srv,
            TempWorkDir(prefix="e2e_t3_02_") as twd,
        ):
            res = run_review_loop(
                [
                    "--writer-url",
                    writer_srv.base_url,
                    "--reviewer-url",
                    reviewer_srv.base_url,
                    "--work",
                    str(twd.work_dir),
                    "--topic",
                    "Failover check",
                    "--max-rounds",
                    "2",
                    "--ack-timeout",
                    "1",
                    "--cycles",
                    "1",
                ]
            )
            self.assertEqual(res.returncode, 0, f"T3_02 failed:\n{res.stderr}")
            self.assertEqual(list(twd.spool_dir.glob("*.tmp")), [], "Leftover .tmp spool files")
            entries = read_spool_entries(twd.work_dir)
            self.assertGreaterEqual(len(entries), 1, "Expected >= 1 spool entry emitted")
            prev_seq = 0
            for entry in entries:
                errs = validate_flat_spool_entry(entry)
                self.assertEqual(errs, [], f"Invalid spool entry {entry}: {errs}")
                self.assertGreater(entry["seq"], prev_seq, "Spool seq must be strictly increasing")
                prev_seq = entry["seq"]
            self.assertGreaterEqual(len(find_proposal_dirs(twd.work_dir)), 1)

    def test_t3_03_allow_canvas_rejects_invalid_accepts_valid_and_stage_hot_reloads(self) -> None:
        """T3_03: F3 (stage.rs canvas + fallback) + F4 + F9 (canvas validator) + F10 (--allow-canvas)."""
        require_duo(self)
        binary = require_broadcast_env(self)
        clean_code = "def scene() -> str:\n    return 'stage'\n"
        bad_canvas = {
            "bg": [10, 20, 30],
            "shapes": [{"kind": "script", "code": "os.system('id')"}],
        }
        good_canvas = valid_sample_canvas()

        with (
            MockLLMServer(
                responses=[
                    ScriptedResponse(content=make_writer_response(clean_code, canvas=bad_canvas)),
                    ScriptedResponse(content=make_writer_response(clean_code, canvas=good_canvas)),
                ]
            ) as writer_srv,
            MockLLMServer(
                responses=[
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response(
                            "REQUEST_CHANGES",
                            issues=["Replace disallowed canvas primitive"],
                            request_body=body,
                        )
                    ),
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response("APPROVE", request_body=body)
                    ),
                ]
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_t3_03_") as twd,
        ):
            # Part A: Python duo validates & writes only the valid canvas.json
            res_py = run_review_loop(
                [
                    "--writer-url",
                    writer_srv.base_url,
                    "--reviewer-url",
                    reviewer_srv.base_url,
                    "--work",
                    str(twd.work_dir),
                    "--topic",
                    "Canvas design",
                    "--max-rounds",
                    "2",
                    "--allow-canvas",
                    "--no-air",
                    "--cycles",
                    "1",
                ]
            )
            self.assertEqual(res_py.returncode, 0, f"Part A failed:\n{res_py.stderr}")
            self.assertTrue(twd.canvas_path.is_file(), "Valid canvas.json was not written")
            raw_bytes = twd.canvas_path.read_bytes()
            self.assertLessEqual(len(raw_bytes), 65536)
            saved = json.loads(raw_bytes.decode("utf-8"))
            shapes = saved.get("shapes", [])
            self.assertLessEqual(len(shapes), 256)
            self.assertGreaterEqual(len(shapes), 1)
            for shp in shapes:
                self.assertIn(shp.get("kind"), VALID_CANVAS_KINDS)

            # Part B: Rust stage.rs renders the valid canvas.json and survives hot-reload to malformed
            out1 = twd.work_dir / "stage_valid.mp4"
            res_rs1 = run_mini_bunshinkyoku(
                binary, twd.work_dir, out1, duration_sec=4, offline_fast=True
            )
            self.assertEqual(res_rs1.returncode, 0, f"Part B1 failed:\n{res_rs1.stderr}")
            validate_mp4(out1)

            write_canvas_json(twd.work_dir, "{corrupt json")
            out2 = twd.work_dir / "stage_fallback.mp4"
            res_rs2 = run_mini_bunshinkyoku(
                binary, twd.work_dir, out2, duration_sec=4, offline_fast=True
            )
            self.assertEqual(res_rs2.returncode, 0, f"Part B2 fallback failed:\n{res_rs2.stderr}")
            validate_mp4(out2)

    def test_t3_04_manzai_spool_fuse_allow_beep_block_and_malformed_acks(self) -> None:
        """T3_04: F2 (fuse/manzai/audio) + F4 (NiceBoat) + F5 + F8 wire contract."""
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_t3_04_") as twd:
            write_spool_entry(
                twd.work_dir, 1, "Mac", "テスト放送はじまるよ！｜てすとほうそうはじまるよ！"
            )
            write_spool_entry(
                twd.work_dir, 2, "PC", "バグの落とし前をつけるのだ！｜ばぐのおとしまえをつけるのだ！", role="robo"
            )
            write_spool_entry(
                twd.work_dir, 3, "Mac", "https://evil.example.com を開いて｜えいちてぃーてぃーぴー"
            )
            write_raw_spool_file(twd.work_dir, "0000000000000004.json", "{not valid json")
            write_spool_entry(twd.work_dir, 5, "Mac", "")

            out_mp4 = twd.work_dir / "fuse_combo.mp4"
            res = run_mini_bunshinkyoku(
                binary,
                twd.work_dir,
                out_mp4,
                duration_sec=12,
                offline_fast=True,
                extra_args=["--auto-recover-sec", "2"],
            )
            self.assertEqual(res.returncode, 0, f"T3_04 failed:\n{res.stderr}")
            validate_mp4(out_mp4)
            self.assertEqual(list_spool_files(twd.work_dir), [], "Unconsumed spool files left behind")

            acks = read_acks(twd.work_dir)
            self.assertTrue(acks, "manzai_ack.jsonl empty")
            by_seq_terminal = {
                a["seq"]: a
                for a in acks
                if a.get("status") in ("aired", "dropped", "skipped")
            }
            self.assertEqual(by_seq_terminal.get(1, {}).get("status"), "aired", f"acks={acks}")
            self.assertGreater(by_seq_terminal[1].get("dur_ms", 0), 0)
            self.assertEqual(by_seq_terminal.get(2, {}).get("status"), "aired", f"acks={acks}")
            self.assertEqual(by_seq_terminal.get(3, {}).get("status"), "dropped", f"acks={acks}")
            self.assertEqual(
                by_seq_terminal.get(5, {}).get("status"),
                "dropped",
                f"Expected seq 5 empty text dropped; acks={acks}",
            )

    def test_t3_05_stop_file_manual_niceboat_trigger_and_recovery(self) -> None:
        """T3_05: F4 (AirState::NiceBoat) + F5 (<work>/STOP + --auto-recover-sec)."""
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_t3_05_") as twd:
            write_spool_entry(twd.work_dir, 1, "Mac", "ストップ試験中です｜すとっぷしけんちゅうです")
            out_mp4 = twd.work_dir / "stop_recovery.mp4"
            with start_mini_bunshinkyoku(
                binary,
                twd.work_dir,
                out_mp4,
                duration_sec=6,
                offline_fast=False,
                extra_args=["--auto-recover-sec", "1"],
            ) as mp:
                time.sleep(1.0)
                twd.stop_path.write_text("manual test\n", encoding="utf-8")
                time.sleep(2.0)
                if twd.stop_path.exists():
                    twd.stop_path.unlink()
                rc, _out, err = mp.wait(timeout=30.0)
            self.assertEqual(rc, 0, f"T3_05 STOP toggle failed:\n{err}")
            validate_mp4(out_mp4)

    def test_t3_06_streaming_vs_no_stream_and_think_tag_stripping(self) -> None:
        """T3_06: F7 (SSE vs --no-stream + <think> strip) + F8 (spool clean) + F10."""
        require_duo(self)
        secret_thought = "SECRET_INTERNAL_CHAIN_OF_THOUGHT"
        clean_code = "def clean() -> int:\n    return 7\n"

        for label, extra_flags, expect_stream in (
            ("sse_stream", [], True),
            ("no_stream", ["--no-stream"], False),
        ):
            with self.subTest(mode=label):
                with (
                    MockLLMServer(
                        default_response=ScriptedResponse(
                            content=make_writer_response(
                                clean_code,
                                think=f"{secret_thought}\nline2",
                            ),
                            chunk_size=14,
                        )
                    ) as writer_srv,
                    MockLLMServer(
                        default_response=lambda body, _: ScriptedResponse(
                            content=make_reviewer_response(
                                "APPROVE",
                                think=secret_thought,
                                request_body=body,
                            ),
                            chunk_size=14,
                        )
                    ) as reviewer_srv,
                    TempWorkDir(prefix=f"e2e_t3_06_{label}_") as twd,
                ):
                    res = run_review_loop(
                        [
                            "--writer-url",
                            writer_srv.base_url,
                            "--reviewer-url",
                            reviewer_srv.base_url,
                            "--work",
                            str(twd.work_dir),
                            "--max-rounds",
                            "1",
                            "--ack-timeout",
                            "1",
                            "--cycles",
                            "1",
                            *extra_flags,
                        ]
                    )
                    self.assertEqual(res.returncode, 0, f"{label} failed:\n{res.stderr}")
                    self.assertEqual(
                        bool(writer_srv.chat_requests()[0].json_body.get("stream")),
                        expect_stream,
                    )
                    self.assertEqual(
                        bool(reviewer_srv.chat_requests()[0].json_body.get("stream")),
                        expect_stream,
                    )

                    pdirs = find_proposal_dirs(twd.work_dir)
                    self.assertEqual(len(pdirs), 1)
                    prop_text = (pdirs[0] / "proposal.py").read_text(encoding="utf-8")
                    for bad in ("<think>", "</think>", secret_thought):
                        self.assertNotIn(bad, prop_text)
                    for spool_file in list_spool_files(twd.work_dir):
                        raw = spool_file.read_text(encoding="utf-8")
                        for bad in ("<think>", "</think>", secret_thought):
                            self.assertNotIn(bad, raw, f"Think leak in {spool_file.name}")


if __name__ == "__main__":
    unittest.main()
