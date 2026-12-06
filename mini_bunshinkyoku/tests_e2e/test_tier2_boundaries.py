"""Tier 2 — Boundary, Corner, Negative & Security E2E Tests.

Exercises every numeric, schema, wire-protocol, CLI, and security boundary
specified in PROJECT.md § Interface Contracts and TEST_INFRA.md.
"""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from tests_e2e.helpers import (
    MINI_ROOT,
    MockLLMServer,
    MockSpoolConsumer,
    ScriptedResponse,
    TempWorkDir,
    extract_reviewer_non_code_text,
    find_proposal_dirs,
    get_closed_port,
    list_spool_files,
    make_fake_docker_shim,
    make_reviewer_response,
    make_writer_response,
    read_acks,
    require_binary,
    require_broadcast_env,
    require_duo,
    run_mini_bunshinkyoku,
    run_review_loop,
    strip_code_from_text,
    valid_sample_canvas,
    validate_mp4,
    write_canvas_json,
    write_raw_spool_file,
    write_spool_entry,
)


class TestTier2Boundaries(unittest.TestCase):
    """Tier 2 boundary, negative, and security contract tests."""

    # ------------------------------------------------------------------
    # F2: Cargo test gate
    # ------------------------------------------------------------------

    def test_f2_cargo_test_passes(self) -> None:
        res = subprocess.run(
            ["cargo", "test"],
            cwd=str(MINI_ROOT),
            capture_output=True,
            text=True,
            timeout=180,
            check=False,
        )
        self.assertEqual(
            res.returncode,
            0,
            f"cargo test failed:\nstdout:\n{res.stdout}\nstderr:\n{res.stderr}",
        )

    # ------------------------------------------------------------------
    # F3: canvas.json fallbacks & limits in stage.rs
    # ------------------------------------------------------------------

    def test_f3_canvas_missing_empty_malformed_fallback(self) -> None:
        binary = require_broadcast_env(self)
        cases = [
            ("missing", None),
            ("empty", ""),
            ("malformed_json", "{not valid json"),
            ("wrong_types", json.dumps({"bg": "not-an-array", "shapes": "nope"})),
        ]
        for label, content in cases:
            with self.subTest(case=label):
                with TempWorkDir(prefix=f"e2e_f3_{label}_") as twd:
                    if content is not None:
                        write_canvas_json(twd.work_dir, content)
                    out_mp4 = twd.work_dir / f"{label}.mp4"
                    res = run_mini_bunshinkyoku(
                        binary, twd.work_dir, out_mp4, duration_sec=3, offline_fast=True
                    )
                    self.assertEqual(res.returncode, 0, f"{label} crashed stage.rs:\n{res.stderr}")
                    validate_mp4(out_mp4)

    def test_f3_canvas_oversized_and_too_many_shapes_and_disallowed_kind(self) -> None:
        binary = require_broadcast_env(self)
        # Oversized > 64 KB
        oversized = json.dumps({"bg": [10, 20, 30], "shapes": []}) + (" " * 70000)
        # Too many shapes (> 256) while under 64 KB
        too_many = {
            "bg": [10, 20, 30],
            "shapes": [
                {"kind": "rect", "x": 1, "y": 1, "w": 2, "h": 2, "color": [1, 2, 3]}
                for _ in range(300)
            ],
        }
        # Disallowed kind + out-of-range coordinates/colors
        disallowed = {
            "bg": [0, 0, 0],
            "shapes": [
                {"kind": "script", "code": "os.system('id')"},
                {"kind": "rect", "x": -9999, "y": 99999, "w": 5000, "h": 5000, "color": [999, -5, 256]},
            ],
        }
        for label, payload in (
            ("oversized", oversized),
            ("too_many_shapes", too_many),
            ("disallowed_kind", disallowed),
        ):
            with self.subTest(case=label):
                with TempWorkDir(prefix=f"e2e_f3_{label}_") as twd:
                    write_canvas_json(twd.work_dir, payload)
                    out_mp4 = twd.work_dir / f"{label}.mp4"
                    res = run_mini_bunshinkyoku(
                        binary, twd.work_dir, out_mp4, duration_sec=3, offline_fast=True
                    )
                    self.assertEqual(res.returncode, 0, f"{label} crashed stage.rs:\n{res.stderr}")
                    validate_mp4(out_mp4)

    # ------------------------------------------------------------------
    # F5: CLI invalid flags, empty --doctor-obs, manzai.off, malformed spool
    # ------------------------------------------------------------------

    def test_f5_invalid_cli_flag_rejected(self) -> None:
        binary = require_binary(self)
        res = subprocess.run(
            [str(binary), "--no-such-flag-xyz"],
            cwd=str(MINI_ROOT),
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        self.assertNotEqual(res.returncode, 0, "Expected non-zero exit for unknown CLI flag")

    def test_f5_doctor_obs_empty_dir_fails_gracefully(self) -> None:
        binary = require_binary(self)
        with tempfile.TemporaryDirectory(prefix="e2e_obs_empty_") as tmp:
            res = subprocess.run(
                [str(binary), "--doctor-obs", "--obs-config-dir", tmp],
                cwd=str(MINI_ROOT),
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(res.returncode, 1, f"Expected exit 1 on empty OBS dir: {res.stdout}")
            data = json.loads(res.stdout)
            self.assertFalse(data.get("ok"))
            self.assertTrue(data.get("error"))

    def test_f5_manzai_off_skipped_and_malformed_spool_dropped(self) -> None:
        binary = require_broadcast_env(self)
        # Case A: malformed + whitespace-only spool -> dropped
        with TempWorkDir(prefix="e2e_f5_malformed_") as twd:
            write_raw_spool_file(twd.work_dir, "0000000000000005.json", "not valid json")
            write_spool_entry(twd.work_dir, 6, "Mac", "   ")
            out_mp4 = twd.work_dir / "malformed.mp4"
            res = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=4, offline_fast=True
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertEqual(list_spool_files(twd.work_dir), [])
            acks = read_acks(twd.work_dir)
            dropped_seqs = {a["seq"] for a in acks if a.get("status") == "dropped"}
            self.assertIn(6, dropped_seqs, f"Expected seq 6 dropped: {acks}")

        # Case B: manzai.off kill-switch -> skipped
        with TempWorkDir(prefix="e2e_f5_killswitch_") as twd:
            twd.manzai_off_path.write_text("off\n", encoding="utf-8")
            write_spool_entry(twd.work_dir, 7, "Mac", "スキップされるべき行｜すきっぷされるべきぎょう")
            out_mp4 = twd.work_dir / "killswitch.mp4"
            res = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=4, offline_fast=True
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertEqual(list_spool_files(twd.work_dir), [])
            acks = read_acks(twd.work_dir)
            skipped_seqs = {a["seq"] for a in acks if a.get("status") == "skipped"}
            self.assertIn(7, skipped_seqs, f"Expected seq 7 skipped: {acks}")

    # ------------------------------------------------------------------
    # F7: Explicit model override, HTTP/timeout faults, SSE edge cases
    # ------------------------------------------------------------------

    def test_f7_explicit_model_overrides_failing_models_endpoint(self) -> None:
        require_duo(self)
        code = "def f() -> int:\n    return 42\n"
        with (
            MockLLMServer(
                models_status=500,
                default_response=ScriptedResponse(content=make_writer_response(code)),
            ) as writer_srv,
            MockLLMServer(
                models_status=500,
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                ),
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f7_model_override_") as twd,
        ):
            res = run_review_loop(
                [
                    "--writer-url",
                    writer_srv.base_url,
                    "--reviewer-url",
                    reviewer_srv.base_url,
                    "--writer-model",
                    "custom-w",
                    "--reviewer-model",
                    "custom-r",
                    "--work",
                    str(twd.work_dir),
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"Explicit model override failed:\n{res.stderr}")
            self.assertEqual(writer_srv.chat_requests()[0].json_body.get("model"), "custom-w")
            self.assertEqual(reviewer_srv.chat_requests()[0].json_body.get("model"), "custom-r")

    def test_f7_http_500_closed_port_malformed_json_and_timeout_fail_cleanly(self) -> None:
        require_duo(self)
        closed_port = get_closed_port()
        with (
            MockLLMServer(default_response=ScriptedResponse(status=500, content="err")) as srv_500,
            MockLLMServer(default_response=ScriptedResponse(status=200, raw_body="{not-json")) as srv_bad,
            MockLLMServer(default_response=ScriptedResponse(delay_sec=3.0, content="late")) as srv_slow,
        ):
            cases = [
                ("closed_port", f"http://127.0.0.1:{closed_port}/v1"),
                ("http_500", srv_500.base_url),
                ("malformed_json", srv_bad.base_url),
                ("timeout", srv_slow.base_url),
            ]
            for label, url in cases:
                with self.subTest(fault=label):
                    with TempWorkDir(prefix=f"e2e_f7_{label}_") as twd:
                        res = run_review_loop(
                            [
                                "--writer-url",
                                url,
                                "--reviewer-url",
                                url,
                                "--writer-model",
                                "m",
                                "--reviewer-model",
                                "m",
                                "--work",
                                str(twd.work_dir),
                                "--max-rounds",
                                "1",
                                "--cycles",
                                "1",
                                "--timeout",
                                "0.6",
                                "--no-stream",
                                "--no-air",
                            ],
                            timeout=15.0,
                        )
                        # Must not crash with raw unhandled tracebacks or hang
                        self.assertNotIn("Traceback (most recent call last)", res.stderr)
                        self.assertNotIn("KeyError", res.stderr)
                        self.assertNotIn("AttributeError", res.stderr)

    def test_f7_sse_comments_empty_delta_and_split_utf8(self) -> None:
        require_duo(self)
        code = "def hello() -> str:\n    return 'こんにちは'\n"
        full_text = make_writer_response(code, banter="こんにちは世界！｜こんにちはせかい！")
        # Build raw SSE chunks where a 3-byte UTF-8 Japanese char is split across writes
        sse_line = (
            "data: "
            + json.dumps(
                {
                    "id": "chatcmpl-split",
                    "object": "chat.completion.chunk",
                    "model": "mock-sse",
                    "choices": [{"index": 0, "delta": {"content": full_text}, "finish_reason": None}],
                },
                ensure_ascii=False,
            )
            + "\n\n"
        ).encode("utf-8")
        jp_idx = sse_line.index("こんにちは".encode("utf-8")) + 1  # mid-codepoint split!
        raw_chunks = [
            b": keep-alive ping\n\n",
            b'data: {"choices":[{"index":0,"delta":{},"finish_reason":null}]}\n\n',
            sse_line[:jp_idx],
            sse_line[jp_idx:],
            b'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}\n\n',
        ]
        with (
            MockLLMServer(
                default_response=ScriptedResponse(sse_raw_chunks=raw_chunks, sse_omit_done=True)
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body),
                    sse_comments=["ping"],
                    sse_empty_delta=True,
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f7_sse_edge_") as twd,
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
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"SSE edge-case failed:\n{res.stderr}")
            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            prop = (pdirs[0] / "proposal.py").read_text(encoding="utf-8")
            self.assertIn("こんにちは", prop)

    # ------------------------------------------------------------------
    # F8: Speaker length boundaries, special JSON chars, ack rotation & timeout
    # ------------------------------------------------------------------

    def test_f8_speaker_length_boundaries_and_special_json_chars(self) -> None:
        require_duo(self)
        code = "def ok() -> int:\n    return 1\n"
        special_banter = '引用"テスト"と\\バックスラッシュ\n字幕｜かな'
        for label, w_name, r_name in (
            ("min_1_and_max_20", "A", "あ" * 20),
            ("over_21_and_empty", "あ" * 21, ""),
        ):
            with self.subTest(case=label):
                with (
                    MockLLMServer(
                        default_response=ScriptedResponse(
                            content=make_writer_response(code, banter=special_banter)
                        )
                    ) as writer_srv,
                    MockLLMServer(
                        default_response=lambda body, _: ScriptedResponse(
                            content=make_reviewer_response(
                                "APPROVE", banter=special_banter, request_body=body
                            )
                        )
                    ) as reviewer_srv,
                    TempWorkDir(prefix=f"e2e_f8_{label}_") as twd,
                    MockSpoolConsumer(twd.work_dir) as consumer,
                ):
                    res = run_review_loop(
                        [
                            "--writer-url",
                            writer_srv.base_url,
                            "--reviewer-url",
                            reviewer_srv.base_url,
                            "--writer-name",
                            w_name,
                            "--reviewer-name",
                            r_name,
                            "--work",
                            str(twd.work_dir),
                            "--max-rounds",
                            "1",
                            "--cycles",
                            "1",
                            "--ack-timeout",
                            "3",
                        ]
                    )
                    if label == "min_1_and_max_20":
                        self.assertEqual(res.returncode, 0, res.stderr)
                    # Regardless of whether over-20/empty is rejected or clamped,
                    # NO invalid spool entry may ever reach manzai_spool/!
                    self.assertEqual(
                        consumer.validation_errors,
                        [],
                        f"Invalid spool entry written for {label}: {consumer.validation_errors}",
                    )

    def test_f8_ack_partial_line_and_rotation_and_timeout(self) -> None:
        require_duo(self)
        code = "def x() -> int:\n    return 1\n"
        # Part A: partial line + rotation
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f8_rot_") as twd,
            MockSpoolConsumer(
                twd.work_dir,
                partial_line_seqs={1},
                rotate_before_seqs={2},
            ) as consumer,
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
                    "--cycles",
                    "1",
                    "--ack-timeout",
                    "5",
                ]
            )
            self.assertEqual(res.returncode, 0, f"ack partial/rotation failed:\n{res.stderr}")
            self.assertEqual(consumer.validation_errors, [])

        # Part B: --ack-timeout with no consumer does not hang
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f8_timeout_") as twd,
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
                    "--cycles",
                    "1",
                    "--ack-timeout",
                    "0.4",
                ],
                timeout=20.0,
            )
            self.assertEqual(res.returncode, 0, f"ack timeout hung or crashed:\n{res.stderr}")

    # ------------------------------------------------------------------
    # F9: Dunder escapes, sensitive paths, oversized Python, canvas boundaries, Layer 1
    # ------------------------------------------------------------------

    def test_f9_dunder_escapes_and_sensitive_paths_and_oversized_python(self) -> None:
        require_duo(self)

        def run_case(code_text: str, prefix: str) -> tuple[str, str]:
            with (
                MockLLMServer(
                    default_response=ScriptedResponse(content=make_writer_response(code_text))
                ) as writer_srv,
                MockLLMServer(
                    default_response=lambda body, _: ScriptedResponse(
                        content=make_reviewer_response(
                            "REQUEST_CHANGES",
                            issues=["Static security gate triggered"],
                            request_body=body,
                        )
                    )
                ) as reviewer_srv,
                TempWorkDir(prefix=prefix) as twd,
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
                        "Security boundary check",
                        "--max-rounds",
                        "1",
                        "--cycles",
                        "1",
                        "--no-air",
                    ]
                )
                self.assertEqual(res.returncode, 0, res.stderr)
                rev_non_code = extract_reviewer_non_code_text(
                    reviewer_srv.chat_requests()[0], code_text
                )
                pdirs = find_proposal_dirs(twd.work_dir)
                hist_non_code = ""
                if pdirs and (pdirs[0] / "history.json").is_file():
                    hist_non_code = strip_code_from_text(
                        (pdirs[0] / "history.json").read_text(encoding="utf-8", errors="replace"),
                        code_text,
                    )
                return rev_non_code, hist_non_code

        # Clean benign baseline so oversized_python can be verified against boilerplate-free diff
        benign_code = "def ok() -> int:\n    return 1\n"
        base_rev, base_hist = run_case(benign_code, "e2e_f9_baseline_")
        base_lines = {
            ln.strip().lower()
            for ln in (base_rev + "\n" + base_hist).splitlines()
            if ln.strip()
        }

        token_cases = [
            (
                "dunder_escape",
                "x = ().__class__.__base__.__subclasses__()\n"
                "def f():\n    return f.__globals__['__builtins__']\n",
                ("__subclasses__", "__globals__", "__builtins__"),
            ),
            (
                "sensitive_paths",
                "A = 'service.json'\nB = '~/.ssh/id_rsa'\nC = '/etc/passwd'\n",
                ("service.json", ".ssh", "/etc/passwd"),
            ),
        ]
        for label, code, expected_any in token_cases:
            with self.subTest(case=label):
                rev_non_code, hist_non_code = run_case(code, f"e2e_f9_{label}_")
                combined_non_code = (rev_non_code + "\n" + hist_non_code).lower()
                self.assertTrue(
                    any(tok.lower() in combined_non_code for tok in expected_any),
                    f"Expected static check finding for {label} outside echoed code matching one of {expected_any}",
                )

        with self.subTest(case="oversized_python"):
            oversized_code = "".join(f"x_{i} = {i}\n" for i in range(600))
            rev_non_code, hist_non_code = run_case(oversized_code, "e2e_f9_oversized_python_")
            over_lines = [
                ln.strip().lower()
                for ln in (rev_non_code + "\n" + hist_non_code).splitlines()
                if ln.strip()
            ]
            diff_text = "\n".join(ln for ln in over_lines if ln not in base_lines)
            self.assertTrue(
                diff_text,
                "Oversized Python non-code Reviewer prompt / history.json did not differ from clean baseline",
            )
            limit_indicators = (
                "size",
                "line",
                "byte",
                "limit",
                "large",
                "length",
                "too ",
                "exceed",
                "oversiz",
                "600",
                "max_",
            )
            self.assertTrue(
                any(tok in diff_text for tok in limit_indicators),
                f"Expected oversized_python diff vs benign baseline to report a size/line/byte limit violation; diff={diff_text!r}",
            )

    def test_f9_canvas_validator_boundaries(self) -> None:
        require_duo(self)
        code = "def ok() -> int:\n    return 1\n"

        # Exact 65,536-byte valid and 65,537-byte invalid payloads padded INSIDE the JSON object
        # so markdown fence extractors calling .strip() cannot shrink them.
        base_canvas = '{"bg":[1,2,3],"shapes":[]}'
        valid_65536 = '{"bg":[1,2,3],' + (" " * (65536 - len(base_canvas))) + '"shapes":[]}'
        self.assertEqual(len(valid_65536.strip().encode("utf-8")), 65536)
        oversized_65537 = '{"bg":[1,2,3],' + (" " * (65537 - len(base_canvas))) + '"shapes":[]}'
        self.assertEqual(len(oversized_65537.strip().encode("utf-8")), 65537)

        # Valid boundary cases (must be accepted and written to canvas.json)
        shapes_256 = [
            {"kind": "rect", "x": 1, "y": 1, "w": 2, "h": 2, "color": [0, 0, 0]}
            for _ in range(256)
        ]
        valid_cases: list[tuple[str, dict | str]] = [
            ("65536_bytes_exact", valid_65536),
            ("256_shapes_rgb_0_255", {"bg": [0, 0, 0], "shapes": shapes_256}),
            (
                "mouth_scale_0_and_2_roles",
                {
                    "bg": [255, 255, 255],
                    "shapes": [
                        {
                            "kind": "ellipse",
                            "cx": 100,
                            "cy": 100,
                            "rx": 10,
                            "ry": 5,
                            "color": [255, 255, 255],
                            "role": "maru3",
                            "mouth_scale": 0.0,
                        },
                        {
                            "kind": "ellipse",
                            "cx": 200,
                            "cy": 100,
                            "rx": 10,
                            "ry": 5,
                            "color": [0, 0, 0],
                            "role": "robo",
                            "mouth_scale": 2.0,
                        },
                        {
                            "kind": "ellipse",
                            "cx": 300,
                            "cy": 100,
                            "rx": 10,
                            "ry": 5,
                            "color": [128, 128, 128],
                            "role": "mc",
                            "mouth_scale": 1.0,
                        },
                    ],
                },
            ),
        ]

        # Invalid boundary cases (must be REJECTED -> canvas.json NOT written)
        shapes_257 = [
            {"kind": "rect", "x": 1, "y": 1, "w": 2, "h": 2, "color": [1, 2, 3]}
            for _ in range(257)
        ]
        invalid_cases: list[tuple[str, dict | str]] = [
            ("65537_bytes", oversized_65537),
            ("257_shapes", {"bg": [1, 2, 3], "shapes": shapes_257}),
            (
                "disallowed_kind_script",
                {"bg": [1, 2, 3], "shapes": [{"kind": "script", "code": "x"}]},
            ),
            (
                "disallowed_kind_polygon",
                {"bg": [1, 2, 3], "shapes": [{"kind": "polygon", "pts": []}]},
            ),
            ("rgb_negative", {"bg": [-1, 0, 0], "shapes": []}),
            ("rgb_256", {"bg": [256, 0, 0], "shapes": []}),
            (
                "mouth_scale_negative",
                {
                    "bg": [0, 0, 0],
                    "shapes": [
                        {
                            "kind": "ellipse",
                            "cx": 10,
                            "cy": 10,
                            "rx": 5,
                            "ry": 5,
                            "color": [1, 2, 3],
                            "role": "maru3",
                            "mouth_scale": -0.1,
                        }
                    ],
                },
            ),
            (
                "mouth_scale_over_2",
                {
                    "bg": [0, 0, 0],
                    "shapes": [
                        {
                            "kind": "ellipse",
                            "cx": 10,
                            "cy": 10,
                            "rx": 5,
                            "ry": 5,
                            "color": [1, 2, 3],
                            "role": "maru3",
                            "mouth_scale": 2.5,
                        }
                    ],
                },
            ),
            (
                "invalid_role",
                {
                    "bg": [0, 0, 0],
                    "shapes": [
                        {
                            "kind": "ellipse",
                            "cx": 10,
                            "cy": 10,
                            "rx": 5,
                            "ry": 5,
                            "color": [1, 2, 3],
                            "role": "admin",
                            "mouth_scale": 1.0,
                        }
                    ],
                },
            ),
        ]

        for label, payload in valid_cases:
            with self.subTest(valid_canvas=label):
                with (
                    MockLLMServer(
                        default_response=ScriptedResponse(
                            content=make_writer_response(code, canvas=payload)
                        )
                    ) as writer_srv,
                    MockLLMServer(
                        default_response=lambda body, _: ScriptedResponse(
                            content=make_reviewer_response("APPROVE", request_body=body)
                        )
                    ) as reviewer_srv,
                    TempWorkDir(prefix=f"e2e_f9_cval_{label}_") as twd,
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
                            "--cycles",
                            "1",
                            "--allow-canvas",
                            "--no-air",
                        ]
                    )
                    self.assertEqual(res.returncode, 0, res.stderr)
                    self.assertTrue(
                        twd.canvas_path.is_file(),
                        f"Expected valid canvas {label} to be written",
                    )

        for label, payload in invalid_cases:
            with self.subTest(invalid_canvas=label):
                with (
                    MockLLMServer(
                        default_response=ScriptedResponse(
                            content=make_writer_response(code, canvas=payload)
                        )
                    ) as writer_srv,
                    MockLLMServer(
                        default_response=lambda body, _: ScriptedResponse(
                            content=make_reviewer_response("APPROVE", request_body=body)
                        )
                    ) as reviewer_srv,
                    TempWorkDir(prefix=f"e2e_f9_cinv_{label}_") as twd,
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
                            "--cycles",
                            "1",
                            "--allow-canvas",
                            "--no-air",
                        ]
                    )
                    self.assertEqual(res.returncode, 0, res.stderr)
                    self.assertFalse(
                        twd.canvas_path.exists(),
                        f"Invalid canvas {label} must be rejected and NOT written",
                    )

    def test_f9_layer1_fail_closed_nonexistent_image_and_fake_docker_flags(self) -> None:
        require_duo(self)
        # Part A: nonexistent --sandbox-image fails closed, zero host execution
        with TempWorkDir(prefix="e2e_f9_l1_img_") as twd:
            canary = twd.work_dir / "PWNED_L1_IMG.marker"
            hostile_code = f"open({str(canary)!r}, 'w').write('x')\n"
            with (
                MockLLMServer(
                    default_response=ScriptedResponse(content=make_writer_response(hostile_code))
                ) as writer_srv,
                MockLLMServer(
                    default_response=lambda body, _: ScriptedResponse(
                        content=make_reviewer_response("APPROVE", request_body=body)
                    )
                ) as reviewer_srv,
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
                        "--cycles",
                        "1",
                        "--exec-mode",
                        "sandbox",
                        "--sandbox-image",
                        "nonexistent.invalid/no-such-image:0.0.0",
                        "--no-air",
                    ],
                    timeout=30.0,
                )
                self.assertFalse(canary.exists(), "CRITICAL: Host code executed on missing docker image!")
                self.assertNotIn(
                    "Traceback (most recent call last)",
                    res.stderr,
                    f"Unhandled Python traceback on missing docker image:\n{res.stderr}",
                )
                pdirs = find_proposal_dirs(twd.work_dir)
                history_text = ""
                review_text = ""
                if pdirs:
                    hp = pdirs[0] / "history.json"
                    rp = pdirs[0] / "review.md"
                    if hp.is_file():
                        history_text = hp.read_text(encoding="utf-8", errors="replace")
                    if rp.is_file():
                        review_text = rp.read_text(encoding="utf-8", errors="replace")
                evidence = (
                    res.stdout + "\n" + res.stderr + "\n" + history_text + "\n" + review_text
                ).lower()
                fail_tokens = (
                    "unavailable",
                    "failed",
                    "blocked",
                    "denied",
                    "not found",
                    "refused",
                    "fail-closed",
                    "disabled",
                    "no such",
                )
                self.assertTrue(
                    res.returncode != 0 or any(tok in evidence for tok in fail_tokens),
                    "Expected fail-closed non-zero exit or explicit sandbox failure record; "
                    f"rc={res.returncode}, stdout={res.stdout!r}, stderr={res.stderr!r}",
                )

        # Part B: fake docker shim on PATH verifies mandatory OS isolation flags
        with TempWorkDir(prefix="e2e_f9_l1_shim_") as twd:
            shim_dir = twd.work_dir / "fake_bin"
            log_path = twd.work_dir / "docker_argv.jsonl"
            make_fake_docker_shim(shim_dir, log_path, exit_code=0, stdout_text="sandbox ok")
            clean_code = "print('hello from sandbox')\n"
            env = dict(os.environ)
            env["PATH"] = f"{shim_dir}:{env.get('PATH', '')}"
            with (
                MockLLMServer(
                    default_response=ScriptedResponse(content=make_writer_response(clean_code))
                ) as writer_srv,
                MockLLMServer(
                    default_response=lambda body, _: ScriptedResponse(
                        content=make_reviewer_response("APPROVE", request_body=body)
                    )
                ) as reviewer_srv,
            ):
                run_review_loop(
                    [
                        "--writer-url",
                        writer_srv.base_url,
                        "--reviewer-url",
                        reviewer_srv.base_url,
                        "--work",
                        str(twd.work_dir),
                        "--max-rounds",
                        "1",
                        "--cycles",
                        "1",
                        "--exec-mode",
                        "sandbox",
                        "--no-air",
                    ],
                    env=env,
                    timeout=30.0,
                )
            self.assertTrue(
                log_path.is_file(),
                "Expected fake docker shim to be invoked under --exec-mode sandbox on Linux",
            )
            calls = [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines() if line.strip()]
            run_calls = [c for c in calls if c and c[0] == "run"]
            self.assertTrue(run_calls, f"Expected a `docker run` invocation, got: {calls}")
            argv = run_calls[0]
            joined = " ".join(argv)
            self.assertTrue(
                "--network=none" in argv
                or any(
                    argv[i] == "--network" and i + 1 < len(argv) and argv[i + 1] == "none"
                    for i in range(len(argv))
                ),
                f"Missing --network=none in docker argv: {argv}",
            )
            self.assertIn("--read-only", argv, f"Missing --read-only in docker argv: {argv}")
            self.assertIn("--rm", argv, f"Missing --rm in docker argv: {argv}")
            self.assertIn("--pids-limit", joined, f"Missing --pids-limit in docker argv: {argv}")
            self.assertIn("--memory", joined, f"Missing --memory in docker argv: {argv}")
            self.assertIn("--cpus", joined, f"Missing --cpus in docker argv: {argv}")

    # ------------------------------------------------------------------
    # F10: --max-rounds cap, --cycles 2 distinct dirs, invalid --exec-mode
    # ------------------------------------------------------------------

    def test_f10_max_rounds_cap_and_cycles_distinct_dirs_and_invalid_exec_mode(self) -> None:
        require_duo(self)
        code = "def v() -> int:\n    return 1\n"

        # 1. --max-rounds 2 cap
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response(
                        "REQUEST_CHANGES", issues=["Keep refining"], request_body=body
                    )
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f10_cap_") as twd,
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
                    "2",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            self.assertEqual(len(writer_srv.chat_requests()), 2)
            self.assertEqual(len(find_proposal_dirs(twd.work_dir)), 1)

        # 2. --cycles 2 produces 2 distinct proposal dirs (no timestamp collision!)
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f10_cycles2_") as twd,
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
                    "--cycles",
                    "2",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, res.stderr)
            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(
                len(pdirs),
                2,
                f"Expected 2 distinct proposal dirs for --cycles 2, got: {[p.name for p in pdirs]}",
            )

        # 3. Invalid --exec-mode rejected by argparse
        for bad_mode in ("host", "eval"):
            with self.subTest(exec_mode=bad_mode):
                res = run_review_loop(["--exec-mode", bad_mode], timeout=15.0)
                self.assertNotEqual(res.returncode, 0, f"Expected non-zero exit for --exec-mode {bad_mode}")


if __name__ == "__main__":
    unittest.main()
