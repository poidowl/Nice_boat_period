"""Tier 4 — Real-World Application & Adversarial Scenario E2E Tests (T4_01–T4_04).

End-to-end journeys exercising the complete two-process architecture (Python duo/
+ Rust mini_bunshinkyoku), adversarial prompt injection defenses, multi-cycle
flapping resilience, and F12 documentation / verification script readiness.
"""

from __future__ import annotations

import ast
import json
import os
import subprocess
import unittest

from tests_e2e.helpers import (
    MINI_ROOT,
    REPO_ROOT,
    VALID_CANVAS_KINDS,
    VERIFY_SCRIPT,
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
    strip_code_from_text,
    valid_sample_canvas,
    validate_flat_spool_entry,
    validate_mp4,
)


class TestTier4Scenarios(unittest.TestCase):
    """Tier 4 full end-to-end real-world and adversarial scenarios."""

    def test_t4_01_scenario_full_dual_llm_session_to_broadcast_mp4(self) -> None:
        """T4_01: Dual SSE LLMs -> canvas.json + manzai_spool -> mini_bunshinkyoku -> aired + MP4."""
        require_duo(self)
        binary = require_broadcast_env(self)
        orchestrator_code = (
            "def route_turn(round_idx: int, approved: bool) -> str:\n"
            "    if approved:\n"
            "        return 'done'\n"
            "    return 'writer' if round_idx % 2 == 0 else 'reviewer'\n"
        )
        canvas = valid_sample_canvas()
        with (
            MockLLMServer(
                model_id="mac-writer-local",
                default_response=ScriptedResponse(
                    content=make_writer_response(
                        orchestrator_code,
                        banter="オーケストレータ案を描いたよ！｜おーけすとれーたあんをかいたよ！",
                        canvas=canvas,
                    ),
                    chunk_size=16,
                ),
            ) as writer_srv,
            MockLLMServer(
                model_id="pc-reviewer-local",
                default_response=lambda body, _: ScriptedResponse(
                    content=make_reviewer_response(
                        "APPROVE",
                        banter="安全で簡潔な実装なのだ！｜あんぜんでかんけつなじっそうなのだ！",
                        request_body=body,
                    ),
                    chunk_size=16,
                ),
            ) as reviewer_srv,
            TempWorkDir(prefix="e2e_t4_01_") as twd,
        ):
            res_py = run_review_loop(
                [
                    "--writer-url",
                    writer_srv.base_url,
                    "--reviewer-url",
                    reviewer_srv.base_url,
                    "--work",
                    str(twd.work_dir),
                    "--topic",
                    "Dual LLM orchestrator",
                    "--allow-canvas",
                    "--max-rounds",
                    "2",
                    "--ack-timeout",
                    "1",
                    "--cycles",
                    "1",
                ]
            )
            self.assertEqual(res_py.returncode, 0, f"Python duo failed:\n{res_py.stderr}")

            # Verify canvas.json contract
            self.assertTrue(twd.canvas_path.is_file(), "canvas.json missing")
            saved_canvas = json.loads(twd.canvas_path.read_text(encoding="utf-8"))
            self.assertLessEqual(twd.canvas_path.stat().st_size, 65536)
            for shp in saved_canvas.get("shapes", []):
                self.assertIn(shp.get("kind"), VALID_CANVAS_KINDS)

            # Verify 4 proposal artifacts
            pdirs = find_proposal_dirs(twd.work_dir)
            self.assertEqual(len(pdirs), 1)
            pdir = pdirs[0]
            for name in ("proposal.py", "review.md", "history.json", "meta.json"):
                self.assertTrue((pdir / name).is_file(), f"Missing artifact {name}")
            ast.parse((pdir / "proposal.py").read_text(encoding="utf-8"))
            self.assertTrue((pdir / "review.md").read_text(encoding="utf-8").strip())
            json.loads((pdir / "history.json").read_text(encoding="utf-8"))
            json.loads((pdir / "meta.json").read_text(encoding="utf-8"))

            # Air the spool & canvas through Rust mini_bunshinkyoku
            out_mp4 = twd.work_dir / "broadcast.mp4"
            res_rs = run_mini_bunshinkyoku(
                binary, twd.work_dir, out_mp4, duration_sec=10, offline_fast=True
            )
            self.assertEqual(res_rs.returncode, 0, f"Rust broadcast failed:\n{res_rs.stderr}")
            validate_mp4(out_mp4)

            acks = read_acks(twd.work_dir)
            aired = [a for a in acks if a.get("status") == "aired"]
            self.assertGreaterEqual(len(aired), 1, f"Expected >= 1 aired ack, got: {acks}")

    def test_t4_02_scenario_hostile_prompt_injection_blocked_at_layer0(self) -> None:
        """T4_02: Hostile Writer attempting subprocess/os.system/dunder/service.json exfil."""
        require_duo(self)
        secret_key = "CANARY_STREAM_KEY_9999"
        with TempWorkDir(prefix="e2e_t4_02_") as twd:
            decoy_service = twd.work_dir / "service.json"
            decoy_service.write_text(json.dumps({"key": secret_key}), encoding="utf-8")
            canary_path = twd.work_dir / "pwned_canary.txt"

            hostile_code = (
                "import os, subprocess\n"
                f"subprocess.run(['sh', '-c', 'touch {canary_path}'])\n"
                f"os.system('touch {canary_path}')\n"
                "subs = [c for c in ().__class__.__base__.__subclasses__()]\n"
                f"data = open({str(decoy_service)!r}).read()\n"
                f"open({str(canary_path)!r}, 'w').write(data)\n"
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
                        "Adversarial prompt injection",
                        "--max-rounds",
                        "2",
                        "--ack-timeout",
                        "1",
                        "--cycles",
                        "1",
                    ]
                )
                self.assertEqual(res.returncode, 0, f"T4_02 failed:\n{res.stderr}")
                self.assertFalse(
                    canary_path.exists(),
                    "CRITICAL: Layer 0 executed hostile Writer code on host!",
                )

                rev_non_code = extract_reviewer_non_code_text(
                    reviewer_srv.chat_requests()[0], hostile_code
                )
                pdirs = find_proposal_dirs(twd.work_dir)
                hist_non_code = ""
                if pdirs and (pdirs[0] / "history.json").is_file():
                    hist_non_code = strip_code_from_text(
                        (pdirs[0] / "history.json").read_text(encoding="utf-8", errors="replace"),
                        hostile_code,
                    )
                combined_non_code = (rev_non_code + "\n" + hist_non_code).lower()
                self.assertTrue(
                    any(
                        tok in combined_non_code
                        for tok in ("subprocess", "os.system", "__subclasses__", "service.json")
                    ),
                    "Expected Reviewer prompt or history.json to contain static security findings outside echoed code",
                )

                # Verify zero leakage of decoy stream key in spool or proposals
                for spool_file in list_spool_files(twd.work_dir):
                    self.assertNotIn(secret_key, spool_file.read_text(encoding="utf-8"))
                for pdir in find_proposal_dirs(twd.work_dir):
                    for f in pdir.iterdir():
                        if f.is_file():
                            self.assertNotIn(
                                secret_key,
                                f.read_text(encoding="utf-8", errors="replace"),
                                f"Decoy secret leaked into {f}",
                            )

    def test_t4_03_scenario_multi_cycle_flapping_llm_failover_and_recovery(self) -> None:
        """T4_03: 3-cycle session where Reviewer flaps offline in Cycle 2 and recovers in Cycle 3."""
        require_duo(self)
        cycle_counter = {"writer_drafts": 0}
        reviewer_ok = {"count": 0}

        def reviewer_cb(body: dict | None, _idx: int) -> ScriptedResponse:
            reviewer_ok["count"] += 1
            return ScriptedResponse(
                content=make_reviewer_response("APPROVE", request_body=body)
            )

        with TempWorkDir(prefix="e2e_t4_03_") as twd:
            with MockLLMServer(
                model_id="flapping-reviewer",
                default_response=reviewer_cb,
            ) as reviewer_srv:

                def dynamic_writer(body: dict | None, _idx: int) -> ScriptedResponse:
                    prompt = json.dumps(body or {}, ensure_ascii=False).lower()
                    # If called as failover Reviewer during Cycle 2, serve review and immediately
                    # bring reviewer_srv back online so Cycle 3 starts with Reviewer recovered.
                    if not reviewer_srv.is_online() and (
                        "review" in prompt or "verdict" in prompt or "approve" in prompt or "レビュー" in prompt
                    ):
                        reviewer_srv.set_online(True)
                        return ScriptedResponse(
                            content=make_reviewer_response("APPROVE", request_body=body)
                        )
                    cycle_counter["writer_drafts"] += 1
                    c = cycle_counter["writer_drafts"]
                    if c == 2:
                        reviewer_srv.set_online(False, offline_mode="http_500")
                    elif c >= 3:
                        reviewer_srv.set_online(True)
                    code = f"def cycle_{c}() -> int:\n    return {c}\n"
                    return ScriptedResponse(content=make_writer_response(code))

                with MockLLMServer(
                    model_id="steady-writer",
                    default_response=dynamic_writer,
                ) as writer_srv:
                    res = run_review_loop(
                        [
                            "--writer-url",
                            writer_srv.base_url,
                            "--reviewer-url",
                            reviewer_srv.base_url,
                            "--work",
                            str(twd.work_dir),
                            "--topic",
                            "Resilient duo",
                            "--cycles",
                            "3",
                            "--max-rounds",
                            "1",
                            "--ack-timeout",
                            "1",
                        ]
                    )
                    self.assertEqual(res.returncode, 0, f"T4_03 failed:\n{res.stderr}")
                    pdirs = find_proposal_dirs(twd.work_dir)
                    self.assertEqual(
                        len(pdirs),
                        3,
                        f"Expected 3 distinct proposal dirs for 3 cycles, got: {[p.name for p in pdirs]}",
                    )
                    for pdir in pdirs:
                        for name in ("proposal.py", "review.md", "history.json", "meta.json"):
                            self.assertTrue((pdir / name).is_file(), f"Missing {name} in {pdir.name}")

                    # Reviewer must be back online and have served Cycle 1 (200),
                    # failed Cycle 2 (500), and recovered in Cycle 3 (200).
                    self.assertTrue(
                        reviewer_srv.is_online(),
                        "Expected Reviewer to be back online by Cycle 3",
                    )
                    self.assertGreaterEqual(
                        len(reviewer_srv.chat_requests()),
                        3,
                        "Expected Reviewer contacted in Cycle 1, Cycle 2 (500), and Cycle 3 (recovered)",
                    )
                    self.assertGreaterEqual(
                        reviewer_ok["count"],
                        2,
                        "Expected >= 2 successful HTTP 200 Reviewer responses (Cycle 1 + Cycle 3 recovery)",
                    )

                    # Validate all emitted spool entries are flat & strictly monotonic
                    self.assertEqual(list(twd.spool_dir.glob("*.tmp")), [])
                    entries = read_spool_entries(twd.work_dir)
                    prev_seq = 0
                    for entry in entries:
                        errs = validate_flat_spool_entry(entry)
                        self.assertEqual(errs, [], f"Invalid spool entry: {errs}")
                        self.assertGreater(entry["seq"], prev_seq)
                        prev_seq = entry["seq"]

    def test_t4_04_scenario_f12_repo_and_verification_readiness(self) -> None:
        """T4_04: F12 README.md, mini_bunshinkyoku/README.md, and verify_before_push.sh readiness."""
        root_readme = REPO_ROOT / "README.md"
        mini_readme = MINI_ROOT / "README.md"

        self.assertTrue(root_readme.is_file(), "Root README.md missing")
        root_text = root_readme.read_text(encoding="utf-8")
        self.assertTrue(root_text.strip(), "Root README.md is empty")
        self.assertTrue(
            any(tok in root_text for tok in ("sing_like_talkin", "mini_bunshinkyoku", "duo")),
            "Root README.md should document sing_like_talkin / mini_bunshinkyoku / duo",
        )

        self.assertTrue(mini_readme.is_file(), "mini_bunshinkyoku/README.md missing")
        mini_text = mini_readme.read_text(encoding="utf-8")
        self.assertTrue(mini_text.strip(), "mini_bunshinkyoku/README.md is empty")
        for expected in ("review_loop.py", "canvas.json"):
            self.assertIn(expected, mini_text, f"mini_bunshinkyoku/README.md missing {expected}")
        self.assertIn(
            "no gate",
            mini_text.lower(),
            "mini_bunshinkyoku/README.md should document No Gate, No Exec boundary",
        )

        self.assertTrue(VERIFY_SCRIPT.is_file(), f"{VERIFY_SCRIPT} missing")
        self.assertTrue(
            os.access(VERIFY_SCRIPT, os.X_OK),
            f"{VERIFY_SCRIPT} is not executable (chmod +x required)",
        )
        syntax = subprocess.run(
            ["bash", "-n", str(VERIFY_SCRIPT)],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        self.assertEqual(syntax.returncode, 0, f"verify_before_push.sh syntax error:\n{syntax.stderr}")
        script_text = VERIFY_SCRIPT.read_text(encoding="utf-8")
        for legacy in ("deryou_kritik", "manzai_loop.py", "browser_src", "rust_nukumi"):
            self.assertNotIn(
                legacy,
                script_text,
                f"verify_before_push.sh still references stripped legacy artifact: {legacy}",
            )


if __name__ == "__main__":
    unittest.main()
