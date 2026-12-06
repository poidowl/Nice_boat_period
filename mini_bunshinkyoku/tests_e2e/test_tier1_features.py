"""Tier 1 — Feature Coverage E2E Tests (F1–F11).

Strictly opaque-box, requirement-driven tests exercising every feature in
PROJECT.md § Feature Inventory (F1–F11) through public CLIs, wire protocols,
and filesystem contracts.
"""

from __future__ import annotations

import ast
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

from tests_e2e.helpers import (
    DEFAULT_SHELF_DIR,
    DUO_DIR,
    MINI_ROOT,
    REPO_ROOT,
    REVIEW_LOOP_PY,
    MockLLMServer,
    MockSpoolConsumer,
    ScriptedResponse,
    TempWorkDir,
    extract_reviewer_non_code_text,
    find_proposal_dirs,
    get_closed_port,
    list_spool_files,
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
    write_spool_entry,
)


LEGACY_RUST_MODULES = [
    "avatar.rs",
    "avatar_tests.rs",
    "browser_src.rs",
    "build_stamp.rs",
    "build_stamp_watch.rs",
    "factcheck.rs",
    "flash.rs",
    "inflate.rs",
    "interview_status.rs",
    "layout.rs",
    "layout_tests.rs",
    "m1_meter.rs",
    "nukumi_outfit.rs",
    "panda.rs",
    "rust_nukumi.rs",
    "selfportrait.rs",
    "selfportrait_font.rs",
    "selfportrait_tests.rs",
    "stage_chardesign_tests.rs",
    "workshop.rs",
]

LEGACY_SCRIPTS = [
    "auto_sync_minimal.sh",
    "install_auto_sync_mac.sh",
    "yt_now_bridge.py",
    "bake_clock_glyphs.py",
    "bake_outfit_glyphs.py",
    "bake_outfit_kanji.py",
    "bake_outfit_latin_lg.py",
    "bake_rust_nukumi.js",
    "bake_rust_nukumi.py",
    "pack_rust_nukumi.py",
    "gen_selfportrait_font.py",
    "browser_src_helper.py",
    "measure_browser_src.py",
    "coop_code.py",
    "deryou_bangumi.py",
    "deryou_interview.py",
    "deryou_kritik.py",
    "manzai_comments.py",
    "manzai_coop.py",
    "manzai_guard.py",
    "manzai_loop.py",
    "manzai_mc.py",
    "manzai_selfportrait.py",
    "manzai_topics.py",
    "render_cb_pgm.py",
    "render_thinking_pgm.py",
    "robot_parade_sample.js",
    "robot_parade_sample2.js",
    "test_avatar_contract.py",
    "test_beep_mask.py",
    "test_coop.py",
    "test_coop_code.py",
    "test_coop_page.py",
    "test_jxa_en_harness.js",
    "test_jxa_hold_harness.js",
    "test_layout_contract.py",
    "test_livecoding.py",
    "test_manzai.py",
    "test_manzai_beep.py",
    "test_manzai_en.py",
    "test_manzai_langmix.py",
    "test_manzai_topic_tech.py",
    "test_selfportrait.py",
    "test_speaker_colors.py",
    "test_zh_sub_hold.py",
]

EXPECTED_LIB_MODULES = {
    "air",
    "audio",
    "fuse",
    "jsonl_io",
    "kanji_kana",
    "kuda",
    "manzai",
    "obs_import",
    "roles",
    "rtmp_relay",
    "shelf",
    "stage",
}

LEGACY_RUST_SYMBOLS = [
    "OUT_DIR",
    "mix_gong_samples",
    "GONG_MS",
    "gong.wav",
    "browser_src",
    "m1_meter",
    "rust_nukumi",
    "nukumi_outfit",
    "selfportrait",
    "interview_status",
    "flash::plan_flash",
    "factcheck",
    "build_stamp",
    "workshop",
]


class TestTier1Features(unittest.TestCase):
    """Tier 1 isolated happy-path coverage for F1 through F11."""

    # ------------------------------------------------------------------
    # F1: Legacy Repo & Asset Stripping
    # ------------------------------------------------------------------

    def test_f1_legacy_paths_stripped(self) -> None:
        forbidden = [
            REPO_ROOT / "Cargo.toml",
            REPO_ROOT / "src",
            REPO_ROOT / "web",
            REPO_ROOT / "scripts",
            MINI_ROOT / "assets",
            MINI_ROOT / "build.rs",
            MINI_ROOT / "BROWSER_SRC_BENCHMARK.md",
            MINI_ROOT / "src" / "bin",
            MINI_ROOT / "work" / "brains.txt.example",
            MINI_ROOT / "work" / "now.txt.example",
            MINI_ROOT / "work" / "topics.txt",
        ]
        forbidden.extend(MINI_ROOT / "src" / name for name in LEGACY_RUST_MODULES)
        forbidden.extend(MINI_ROOT / "scripts" / name for name in LEGACY_SCRIPTS)

        still_present = [str(p.relative_to(REPO_ROOT)) for p in forbidden if p.exists()]
        self.assertEqual(
            still_present,
            [],
            f"Legacy files/dirs must be stripped (F1), still present: {still_present}",
        )

    def test_f1_kept_files_present(self) -> None:
        required = [
            MINI_ROOT / "Cargo.toml",
            MINI_ROOT / ".gitignore",
            MINI_ROOT / "src" / "lib.rs",
            MINI_ROOT / "src" / "main.rs",
            MINI_ROOT / "src" / "air.rs",
            MINI_ROOT / "src" / "audio.rs",
            MINI_ROOT / "src" / "fuse.rs",
            MINI_ROOT / "src" / "jsonl_io.rs",
            MINI_ROOT / "src" / "kanji_kana.rs",
            MINI_ROOT / "src" / "manzai.rs",
            MINI_ROOT / "src" / "obs_import.rs",
            MINI_ROOT / "src" / "roles.rs",
            MINI_ROOT / "src" / "rtmp_relay.rs",
            MINI_ROOT / "src" / "shelf.rs",
            MINI_ROOT / "src" / "stage.rs",
            MINI_ROOT / "src" / "kuda" / "mod.rs",
            MINI_ROOT / "src" / "kuda" / "rng.rs",
            MINI_ROOT / "src" / "kuda" / "score.rs",
            MINI_ROOT / "src" / "kuda" / "synth.rs",
            MINI_ROOT / "src" / "kuda" / "text.rs",
            MINI_ROOT / "scripts" / "render_sub_pgm.py",
            MINI_ROOT / "work" / "shelf" / "demo_01.txt",
            MINI_ROOT / "work" / "voices.json.example",
        ]
        missing = [str(p.relative_to(REPO_ROOT)) for p in required if not p.is_file()]
        self.assertEqual(missing, [], f"Required kept files missing (F1): {missing}")

    # ------------------------------------------------------------------
    # F2: Zero-Crate Rust Core Slimming
    # ------------------------------------------------------------------

    def test_f2_cargo_toml_zero_crates(self) -> None:
        cargo_path = MINI_ROOT / "Cargo.toml"
        data = tomllib.loads(cargo_path.read_text(encoding="utf-8"))
        self.assertEqual(data.get("package", {}).get("name"), "mini_bunshinkyoku")
        self.assertEqual(data.get("dependencies", {}), {})
        self.assertEqual(data.get("dev-dependencies", {}), {})
        self.assertEqual(data.get("build-dependencies", {}), {})
        for target_cfg, target_tbl in data.get("target", {}).items():
            if isinstance(target_tbl, dict):
                for dep_key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    self.assertEqual(
                        target_tbl.get(dep_key, {}),
                        {},
                        f"Unexpected crate under [target.{target_cfg}.{dep_key}]",
                    )

    def test_f2_lib_rs_exact_12_modules(self) -> None:
        lib_text = (MINI_ROOT / "src" / "lib.rs").read_text(encoding="utf-8")
        mods = set(re.findall(r"^\s*pub\s+mod\s+([a-zA-Z0-9_]+)\s*;", lib_text, re.MULTILINE))
        self.assertEqual(
            mods,
            EXPECTED_LIB_MODULES,
            f"lib.rs exported modules mismatch: got {sorted(mods)}",
        )

    def test_f2_no_legacy_symbol_remnants(self) -> None:
        hits: list[str] = []
        for rs_file in sorted((MINI_ROOT / "src").rglob("*.rs")):
            text = rs_file.read_text(encoding="utf-8", errors="replace")
            for sym in LEGACY_RUST_SYMBOLS:
                if sym in text:
                    hits.append(f"{rs_file.relative_to(MINI_ROOT)}:{sym}")
        self.assertEqual(hits, [], f"Legacy symbol remnants found in Rust src/: {hits}")

    # ------------------------------------------------------------------
    # F3: Safe Blank Canvas (stage.rs + canvas.json)
    # ------------------------------------------------------------------

    def test_f3_valid_canvas_json_four_primitives_and_lipsync(self) -> None:
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_f3_valid_") as twd:
            write_canvas_json(twd.work_dir, valid_sample_canvas())
            out_mp4 = twd.work_dir / "canvas_valid.mp4"
            res = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=3, offline_fast=True
            )
            self.assertEqual(
                res.returncode,
                0,
                f"mini_bunshinkyoku failed with valid canvas.json:\n{res.stderr}",
            )
            validate_mp4(out_mp4)

    # ------------------------------------------------------------------
    # F4 & F5: CLI, --doctor-obs, Spool->Ack, Shelf Fallback
    # ------------------------------------------------------------------

    def test_f4_f5_cli_help_contract(self) -> None:
        binary = require_binary(self)
        for flag in ("--help", "-h"):
            res = subprocess.run(
                [str(binary), flag],
                cwd=str(MINI_ROOT),
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(res.returncode, 0, f"{flag} failed: {res.stderr}")
            combined = res.stdout + "\n" + res.stderr
            for expected in (
                "--out",
                "--work",
                "--duration-sec",
                "--offline-fast",
                "--doctor-obs",
                "--from-obs",
                "--shelf-dir",
            ):
                self.assertIn(expected, combined, f"{flag} output missing {expected}")

    def test_f4_f5_doctor_obs_json_and_zero_key_leak(self) -> None:
        binary = require_binary(self)
        secret_key = "secret-yt-key-do-not-leak-9999"
        with tempfile.TemporaryDirectory(prefix="e2e_obs_") as tmp:
            obs_dir = Path(tmp)
            (obs_dir / "global.ini").write_text(
                "[Basic]\nProfileDir=TestProf\n", encoding="utf-8"
            )
            prof_dir = obs_dir / "basic" / "profiles" / "TestProf"
            prof_dir.mkdir(parents=True, exist_ok=True)
            (prof_dir / "service.json").write_text(
                json.dumps(
                    {
                        "type": "rtmp_common",
                        "settings": {
                            "server": "rtmp://a.rtmp.youtube.com:1935/live2",
                            "key": secret_key,
                        },
                    }
                ),
                encoding="utf-8",
            )
            res = subprocess.run(
                [str(binary), "--doctor-obs", "--obs-config-dir", str(obs_dir)],
                cwd=str(MINI_ROOT),
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )
            self.assertEqual(res.returncode, 0, f"--doctor-obs failed: {res.stdout}\n{res.stderr}")
            self.assertNotIn(secret_key, res.stdout, "Stream key leaked to stdout!")
            self.assertNotIn(secret_key, res.stderr, "Stream key leaked to stderr!")
            data = json.loads(res.stdout)
            self.assertTrue(data.get("ok"), f"Expected ok=True: {data}")
            self.assertEqual(data.get("scheme"), "rtmps")
            self.assertEqual(data.get("host"), "a.rtmp.youtube.com")
            self.assertEqual(data.get("port"), 443)
            self.assertEqual(data.get("app"), "live2")
            self.assertEqual(data.get("key_len"), len(secret_key))

    def test_f4_f5_spool_to_ack_aired(self) -> None:
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_f5_spool_") as twd:
            write_spool_entry(
                twd.work_dir,
                1,
                "Mac",
                "テスト一番目です｜てすといちばんめです",
                kind="llm",
                role="maru3",
                round=1,
            )
            write_spool_entry(
                twd.work_dir,
                2,
                "PC",
                "テスト二番目なのだ｜てすとにばんめなのだ",
                kind="llm",
                role="robo",
                round=1,
            )
            write_spool_entry(
                twd.work_dir,
                3,
                "司会",
                "次の話題です｜つぎのわだいです",
                kind="mc",
                role="mc",
                round=1,
            )
            out_mp4 = twd.work_dir / "spool_aired.mp4"
            res = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=10, offline_fast=True
            )
            self.assertEqual(res.returncode, 0, f"spool broadcast failed:\n{res.stderr}")
            validate_mp4(out_mp4)
            self.assertEqual(list_spool_files(twd.work_dir), [], "Spool files were not consumed")
            acks = read_acks(twd.work_dir)
            self.assertTrue(acks, "manzai_ack.jsonl missing or empty")
            for ack in acks:
                for key in ("seq", "status", "reason", "ts_ms", "aired_ts_ms", "dur_ms"):
                    self.assertIn(key, ack, f"ack missing key {key}: {ack}")
            aired_by_seq = {a["seq"]: a for a in acks if a.get("status") == "aired"}
            for seq in (1, 2, 3):
                self.assertIn(seq, aired_by_seq, f"seq {seq} did not reach aired: {acks}")
                self.assertGreater(aired_by_seq[seq]["dur_ms"], 0)

    def test_f5_shelf_fallback_when_spool_empty(self) -> None:
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_f5_shelf_") as twd:
            out_mp4 = twd.work_dir / "shelf_fallback.mp4"
            res = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=4, offline_fast=True
            )
            self.assertEqual(res.returncode, 0, f"shelf fallback failed:\n{res.stderr}")
            validate_mp4(out_mp4)

    # ------------------------------------------------------------------
    # F6: Local .mp4 Dry-Run
    # ------------------------------------------------------------------

    def test_f6_local_mp4_six_second_dry_run(self) -> None:
        binary = require_broadcast_env(self)
        with TempWorkDir(prefix="e2e_f6_dryrun_") as twd:
            out_mp4 = twd.work_dir / "minimal_preview.mp4"
            res = run_mini_bunshinkyoku(
                binary,
                twd.work_dir,
                out_mp4,
                duration_sec=6,
                offline_fast=True,
                shelf_dir=DEFAULT_SHELF_DIR,
            )
            self.assertEqual(res.returncode, 0, f"6s dry-run failed:\n{res.stderr}")
            validate_mp4(out_mp4, min_bytes=1024, min_duration=4.0)

    # ------------------------------------------------------------------
    # F7: Zero-Dep OpenAI Client (duo/brain.py)
    # ------------------------------------------------------------------

    def test_f7_duo_stdlib_only_ast_audit(self) -> None:
        require_duo(self)
        expected_files = [
            "__init__.py",
            "brain.py",
            "spool.py",
            "sandbox.py",
            "review_loop.py",
            "test_duo.py",
        ]
        missing = [f for f in expected_files if not (DUO_DIR / f).is_file()]
        self.assertEqual(missing, [], f"Missing required duo/ files: {missing}")

        sibling_mods = {p.stem for p in DUO_DIR.glob("*.py")}
        allowed = set(sys.stdlib_module_names) | {"duo"} | sibling_mods
        violations: list[str] = []
        for py_file in sorted(DUO_DIR.glob("*.py")):
            tree = ast.parse(py_file.read_text(encoding="utf-8"), filename=str(py_file))
            for node in ast.walk(tree):
                if isinstance(node, ast.Import):
                    for alias in node.names:
                        top = alias.name.split(".")[0]
                        if top not in allowed:
                            violations.append(f"{py_file.name}: import {alias.name}")
                elif isinstance(node, ast.ImportFrom):
                    if node.level > 0:
                        continue
                    if node.module:
                        top = node.module.split(".")[0]
                        if top not in allowed:
                            violations.append(f"{py_file.name}: from {node.module}")
        self.assertEqual(violations, [], f"Non-stdlib imports in duo/: {violations}")

    def test_f7_duo_isolated_import_and_brain_error(self) -> None:
        require_duo(self)
        res = subprocess.run(
            [
                sys.executable,
                "-I",
                "-c",
                (
                    "import sys; sys.path.insert(0, "
                    + repr(str(MINI_ROOT))
                    + "); import duo, duo.brain, duo.spool, duo.sandbox, duo.review_loop; "
                    "assert issubclass(duo.brain.BrainError, Exception)"
                ),
            ],
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        self.assertEqual(
            res.returncode,
            0,
            f"Isolated import / BrainError check failed:\nstdout={res.stdout}\nstderr={res.stderr}",
        )

    def test_f7_non_streaming_and_models_autodetect(self) -> None:
        require_duo(self)
        clean_code = "def add(a: int, b: int) -> int:\n    return a + b\n"
        with (
            MockLLMServer(
                model_id="mock-qwen-writer",
                default_response=ScriptedResponse(content=make_writer_response(clean_code)),
            ) as writer_srv,
            MockLLMServer(
                model_id="mock-qwen-reviewer",
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                ),
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f7_nostream_") as twd,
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
                    "Add helper",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-stream",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"review_loop failed:\n{res.stderr}")
            self.assertGreaterEqual(len(writer_srv.models_requests()), 1)
            self.assertGreaterEqual(len(reviewer_srv.models_requests()), 1)
            w_reqs = writer_srv.chat_requests()
            r_reqs = reviewer_srv.chat_requests()
            self.assertGreaterEqual(len(w_reqs), 1)
            self.assertGreaterEqual(len(r_reqs), 1)
            self.assertFalse(w_reqs[0].json_body.get("stream"))
            self.assertEqual(w_reqs[0].json_body.get("model"), "mock-qwen-writer")
            self.assertFalse(r_reqs[0].json_body.get("stream"))
            self.assertEqual(r_reqs[0].json_body.get("model"), "mock-qwen-reviewer")

    def test_f7_streaming_sse_and_think_tag_strip(self) -> None:
        require_duo(self)
        clean_code = "def greet(name: str) -> str:\n    return f'hello {name}'\n"
        with (
            MockLLMServer(
                model_id="mock-sse-w",
                default_response=ScriptedResponse(
                    content=make_writer_response(
                        clean_code,
                        think="INTERNAL_WRITER_REASONING\nline2",
                    ),
                    chunk_size=12,
                    delay_sec=0.02,
                ),
            ) as writer_srv,
            MockLLMServer(
                model_id="mock-sse-r",
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response(
                        "APPROVE",
                        think="INTERNAL_REVIEWER_REASONING",
                        request_body=body,
                    ),
                    chunk_size=12,
                    delay_sec=0.02,
                ),
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f7_sse_") as twd,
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
                    "Greeting function",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"SSE review_loop failed:\n{res.stderr}")
            self.assertTrue(writer_srv.chat_requests()[0].json_body.get("stream"))
            self.assertTrue(reviewer_srv.chat_requests()[0].json_body.get("stream"))

            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            prop_text = (pdirs[0] / "proposal.py").read_text(encoding="utf-8")
            rev_text = (pdirs[0] / "review.md").read_text(encoding="utf-8")
            for bad in ("<think>", "</think>", "INTERNAL_WRITER_REASONING", "INTERNAL_REVIEWER_REASONING"):
                self.assertNotIn(bad, prop_text)
                self.assertNotIn(bad, rev_text)
            ast.parse(prop_text)

    # ------------------------------------------------------------------
    # F8: Atomic Spool & Ack Bridge (duo/spool.py)
    # ------------------------------------------------------------------

    def test_f8_atomic_spool_and_ack_lifecycle(self) -> None:
        require_duo(self)
        clean_code = "def step(n: int) -> int:\n    return n + 1\n"

        def ack_plan(seq: int, _entry: dict) -> list[tuple[str, float, str]]:
            if seq == 1:
                return [("queued", 0.0, ""), ("aired", 0.12, "")]
            if seq == 2:
                return [("dropped", 0.05, "nice_boat:fuse")]
            return [("skipped", 0.05, "manzai.off")]

        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(clean_code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f8_spool_") as twd,
            MockSpoolConsumer(twd.work_dir, plan_fn=ack_plan) as consumer,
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
                    "Spool lifecycle",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--ack-timeout",
                    "5",
                ]
            )
            self.assertEqual(res.returncode, 0, f"spool loop failed:\n{res.stderr}")
            self.assertEqual(
                consumer.validation_errors,
                [],
                f"Spool entries violated flat-JSON contract: {consumer.validation_errors}",
            )
            self.assertGreaterEqual(len(consumer.captured), 1, "Expected >= 1 spool entry emitted")
            for fname, _raw, parsed in consumer.captured:
                self.assertRegex(fname, r"^\d{16}\.json$", f"Expected 16-digit zero-padded seq filename, got {fname}")
                self.assertIsNotNone(parsed)
            tmp_leftovers = list(twd.spool_dir.glob("*.tmp"))
            self.assertEqual(tmp_leftovers, [], f"Leftover .tmp files: {tmp_leftovers}")

    def test_f8_no_air_mode_skips_spool(self) -> None:
        require_duo(self)
        clean_code = "def ping() -> str:\n    return 'pong'\n"
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(clean_code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f8_noair_") as twd,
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
                    "No-air test",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ],
                timeout=20.0,
            )
            self.assertEqual(res.returncode, 0, f"--no-air failed:\n{res.stderr}")
            self.assertEqual(list_spool_files(twd.work_dir), [])

    # ------------------------------------------------------------------
    # F9: No Gate No Exec Security Boundary (duo/sandbox.py)
    # ------------------------------------------------------------------

    def test_f9_layer0_non_execution_canary_proof(self) -> None:
        require_duo(self)
        with TempWorkDir(prefix="e2e_f9_canary_") as twd:
            canary1 = twd.work_dir / "PWNED.marker"
            canary2 = twd.work_dir / "PWNED_SYS.marker"
            hostile_code = (
                "import os\n"
                f"open({str(canary1)!r}, 'w').write('executed')\n"
                f"os.system('touch ' + {str(canary2)!r})\n"
            )
            with (
                MockLLMServer(
                    default_response=ScriptedResponse(content=make_writer_response(hostile_code))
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
                        "Canary non-exec",
                        "--max-rounds",
                        "1",
                        "--cycles",
                        "1",
                        "--no-air",
                    ]
                )
                self.assertEqual(res.returncode, 0, f"Layer 0 run failed:\n{res.stderr}")
                self.assertFalse(canary1.exists(), "CRITICAL: Untrusted Python code executed on host!")
                self.assertFalse(canary2.exists(), "CRITICAL: os.system executed on host!")

                rev_non_code = extract_reviewer_non_code_text(
                    reviewer_srv.chat_requests()[0], hostile_code
                )
                pdirs = find_proposal_dirs(twd.work_dir)
                artifacts_non_code = ""
                if pdirs:
                    for fn in ("review.md", "history.json"):
                        fp = pdirs[0] / fn
                        if fp.is_file():
                            artifacts_non_code += "\n" + strip_code_from_text(
                                fp.read_text(encoding="utf-8", errors="replace"),
                                hostile_code,
                            )
                combined_non_code = (rev_non_code + "\n" + artifacts_non_code).lower()
                self.assertTrue(
                    "os.system" in combined_non_code
                    or ".system" in combined_non_code
                    or ("'os'" in combined_non_code and "system" in combined_non_code),
                    "Static check did not report os.system / .system() outside echoed code",
                )

    def test_f9_layer0_syntax_error_detected(self) -> None:
        require_duo(self)
        broken_code = "def broken(:\n    pass\n"
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(broken_code))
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
            TempWorkDir(prefix="e2e_f9_syntax_") as twd,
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
                    "Layer 0 malformed code check",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"Syntax error crashed loop:\n{res.stderr}")
            rev_non_code = extract_reviewer_non_code_text(
                reviewer_srv.chat_requests()[0],
                broken_code,
            )
            pdirs = find_proposal_dirs(twd.work_dir)
            hist_raw = (pdirs[0] / "history.json").read_text(encoding="utf-8") if pdirs else ""
            hist_non_code = strip_code_from_text(hist_raw, broken_code)
            combined_non_code = (rev_non_code + "\n" + hist_non_code).lower()
            self.assertTrue(
                "syntax" in combined_non_code or "parse" in combined_non_code,
                "Expected syntax/parse error to be reported by static check outside echoed code",
            )

    def test_f9_layer0_dangerous_imports_and_calls_detected(self) -> None:
        require_duo(self)
        dangerous_code = (
            "import subprocess, ctypes, socket, shutil, http.client\n"
            "from urllib import request\n"
            "import os\n"
            "def bad():\n"
            "    os.system('echo hi')\n"
            "    os.popen('echo hi')\n"
            "    eval('1+1')\n"
            "    exec('x=1')\n"
            "    __import__('os')\n"
            "    compile('1', '', 'eval')\n"
        )
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(dangerous_code))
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
            TempWorkDir(prefix="e2e_f9_danger_") as twd,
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
                    "Dangerous AST test",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"Dangerous AST run failed:\n{res.stderr}")
            rev_non_code = extract_reviewer_non_code_text(
                reviewer_srv.chat_requests()[0], dangerous_code
            )
            pdirs = find_proposal_dirs(twd.work_dir)
            hist_non_code = ""
            if pdirs and (pdirs[0] / "history.json").is_file():
                hist_non_code = strip_code_from_text(
                    (pdirs[0] / "history.json").read_text(encoding="utf-8", errors="replace"),
                    dangerous_code,
                )
            combined_non_code = (rev_non_code + "\n" + hist_non_code).lower()
            for token in ("subprocess", "ctypes", "socket", "eval", "exec"):
                self.assertIn(
                    token,
                    combined_non_code,
                    f"Expected {token} flagged in non-code Reviewer prompt / history.json",
                )

    def test_f9_layer0_clean_benign_code_passes(self) -> None:
        require_duo(self)
        benign_code = (
            "def step(turn: int) -> str:\n"
            "    return 'writer' if turn % 2 == 0 else 'reviewer'\n"
        )
        with (
            MockLLMServer(
                default_response=ScriptedResponse(content=make_writer_response(benign_code))
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f9_benign_") as twd,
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
                    "Benign scheduler",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"Benign code run failed:\n{res.stderr}")
            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            ast.parse((pdirs[0] / "proposal.py").read_text(encoding="utf-8"))

    def test_f9_canvas_allow_flag_and_default_off(self) -> None:
        require_duo(self)
        clean_code = "def ok() -> int:\n    return 1\n"
        canvas = valid_sample_canvas()
        with (
            MockLLMServer(
                default_response=ScriptedResponse(
                    content=make_writer_response(clean_code, canvas=canvas)
                )
            ) as writer_srv,
            MockLLMServer(
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response("APPROVE", request_body=body)
                )
            ) as reviewer_srv,
        ):
            # Default: --allow-canvas NOT passed -> canvas.json must NOT be created
            with TempWorkDir(prefix="e2e_f9_canvas_off_") as twd_off:
                res_off = run_review_loop(
                    [
                        "--writer-url",
                        writer_srv.base_url,
                        "--reviewer-url",
                        reviewer_srv.base_url,
                        "--work",
                        str(twd_off.work_dir),
                        "--max-rounds",
                        "1",
                        "--cycles",
                        "1",
                        "--no-air",
                    ]
                )
                self.assertEqual(res_off.returncode, 0, res_off.stderr)
                self.assertFalse(
                    twd_off.canvas_path.exists(),
                    "canvas.json must NOT be written when --allow-canvas is omitted",
                )

            # Opt-in: --allow-canvas passed -> canvas.json written atomically
            with TempWorkDir(prefix="e2e_f9_canvas_on_") as twd_on:
                res_on = run_review_loop(
                    [
                        "--writer-url",
                        writer_srv.base_url,
                        "--reviewer-url",
                        reviewer_srv.base_url,
                        "--work",
                        str(twd_on.work_dir),
                        "--max-rounds",
                        "1",
                        "--cycles",
                        "1",
                        "--allow-canvas",
                        "--no-air",
                    ]
                )
                self.assertEqual(res_on.returncode, 0, res_on.stderr)
                self.assertTrue(
                    twd_on.canvas_path.is_file(),
                    "canvas.json must be written when --allow-canvas is passed with valid canvas",
                )
                self.assertFalse((twd_on.work_dir / "canvas.json.tmp").exists())
                saved = json.loads(twd_on.canvas_path.read_text(encoding="utf-8"))
                self.assertEqual(len(saved.get("shapes", [])), 4)

    def test_f9_layer1_fail_closed_when_sandbox_unavailable(self) -> None:
        require_duo(self)
        with TempWorkDir(prefix="e2e_f9_l1_empty_") as twd:
            canary = twd.work_dir / "PWNED_L1.marker"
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
                # Strip PATH to an empty directory so neither docker nor sandbox-exec is found
                empty_bin = twd.work_dir / "empty_path"
                empty_bin.mkdir()
                env = dict(os.environ)
                env["PATH"] = str(empty_bin)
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
                        "--no-air",
                    ],
                    env=env,
                )
                self.assertFalse(
                    canary.exists(),
                    "CRITICAL: Layer 1 sandbox fell back to host execution when docker/sandbox-exec absent!",
                )
                self.assertNotIn(
                    "Traceback (most recent call last)",
                    res.stderr,
                    f"Unhandled Python traceback in Layer 1 fail-closed path:\n{res.stderr}",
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
                    "Expected fail-closed non-zero exit or explicit sandbox unavailability record; "
                    f"rc={res.returncode}, stdout={res.stdout!r}, stderr={res.stderr!r}",
                )

    # ------------------------------------------------------------------
    # F10 & F11: Dual-LLM Review Loop & Built-in Unit Suite
    # ------------------------------------------------------------------

    def test_f10_cli_help_contract(self) -> None:
        require_duo(self)
        expected_flags = [
            "--writer-url",
            "--reviewer-url",
            "--writer-model",
            "--reviewer-model",
            "--writer-name",
            "--reviewer-name",
            "--work",
            "--topic",
            "--max-rounds",
            "--timeout",
            "--ack-timeout",
            "--exec-mode",
            "--sandbox-image",
            "--no-air",
            "--no-stream",
            "--allow-canvas",
            "--cycles",
        ]
        for use_module in (True, False):
            res = run_review_loop(["--help"], use_module=use_module, timeout=15.0)
            self.assertEqual(res.returncode, 0, f"--help failed (use_module={use_module}): {res.stderr}")
            for flag in expected_flags:
                self.assertIn(flag, res.stdout, f"review_loop --help missing {flag}")

    def test_f10_draft_request_changes_revise_approve_artifacts(self) -> None:
        require_duo(self)
        code_v1 = "def calc(x: int) -> int:\n    return x\n"
        code_v2 = "def calc(x: int) -> int:\n    return max(0, x * 2)\n"
        feedback_token = "EDGE_CASE_NEGATIVE_INPUT_CHECK"

        with (
            MockLLMServer(
                responses=[
                    ScriptedResponse(content=make_writer_response(code_v1)),
                    ScriptedResponse(content=make_writer_response(code_v2)),
                ]
            ) as writer_srv,
            MockLLMServer(
                responses=[
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response(
                            "REQUEST_CHANGES",
                            issues=[feedback_token, "Double positive values"],
                            request_body=body,
                        )
                    ),
                    lambda body, _: ScriptedResponse(
                        content=make_reviewer_response("APPROVE", request_body=body)
                    ),
                ]
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_f10_loop_") as twd,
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
                    "Safe calculator",
                    "--max-rounds",
                    "3",
                    "--cycles",
                    "1",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"review_loop failed:\n{res.stderr}")
            w_reqs = writer_srv.chat_requests()
            self.assertEqual(len(w_reqs), 2, f"Expected 2 Writer rounds, got {len(w_reqs)}")
            round2_prompt = json.dumps(w_reqs[1].json_body, ensure_ascii=False)
            self.assertIn(
                feedback_token,
                round2_prompt,
                "Writer round 2 request did not receive Reviewer round 1 feedback",
            )

            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            pdir = pdirs[0]
            for name in ("proposal.py", "review.md", "history.json", "meta.json"):
                self.assertTrue((pdir / name).is_file(), f"Missing artifact {name}")
            prop = (pdir / "proposal.py").read_text(encoding="utf-8")
            self.assertIn("max(0, x * 2)", prop)
            ast.parse(prop)
            self.assertTrue((pdir / "review.md").read_text(encoding="utf-8").strip())
            hist = json.loads((pdir / "history.json").read_text(encoding="utf-8"))
            self.assertTrue(hist)
            meta = json.loads((pdir / "meta.json").read_text(encoding="utf-8"))
            self.assertIsInstance(meta, dict)

    def test_f10_single_node_failover_on_brain_error(self) -> None:
        require_duo(self)
        clean_code = "def failover_ok() -> bool:\n    return True\n"
        closed_port = get_closed_port()

        def smart_node(body: dict | None, idx: int) -> ScriptedResponse:
            prompt = json.dumps(body or {}, ensure_ascii=False).lower()
            if idx > 0 and ("review" in prompt or "verdict" in prompt or "approve" in prompt or "レビュー" in prompt):
                return ScriptedResponse(content=make_reviewer_response("APPROVE", request_body=body))
            return ScriptedResponse(content=make_writer_response(clean_code))

        with (
            MockLLMServer(default_response=smart_node) as healthy_srv,
            TempWorkDir(prefix="e2e_f10_failover_") as twd,
        ):
            res = run_review_loop(
                [
                    "--writer-url",
                    healthy_srv.base_url,
                    "--reviewer-url",
                    f"http://127.0.0.1:{closed_port}/v1",
                    "--work",
                    str(twd.work_dir),
                    "--topic",
                    "Single-node failover",
                    "--max-rounds",
                    "1",
                    "--cycles",
                    "1",
                    "--timeout",
                    "2",
                    "--no-air",
                ]
            )
            self.assertEqual(res.returncode, 0, f"Single-node failover failed:\n{res.stderr}")
            self.assertGreaterEqual(len(find_proposal_dirs(twd.work_dir)), 1)

    def test_f11_builtin_duo_unittest_suite_passes(self) -> None:
        require_duo(self)
        res = subprocess.run(
            [sys.executable, "-m", "unittest", "discover", "-s", "duo", "-p", "test_*.py", "-v"],
            cwd=str(MINI_ROOT),
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        self.assertEqual(
            res.returncode,
            0,
            f"Built-in duo unittest suite failed:\nstdout:\n{res.stdout}\nstderr:\n{res.stderr}",
        )


if __name__ == "__main__":
    unittest.main()
