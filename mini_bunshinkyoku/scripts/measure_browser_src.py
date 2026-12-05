#!/usr/bin/env python3
"""Offline 30s A/B/C benchmark harness for mini_bunshinkyoku browser_src (§10).

Never touches `/Users/yy/Nice_boat_period_minimal`, `--from-obs`, keys, or live `work/`.
Runs in a temporary work directory, collecting:
  - Renderer `FRAME` avg / p95 / max ms (`metrics.jsonl`, budget 33.3 ms, p95 target < 25 ms)
  - Effective capture fps (`cap_fps`, target 12 +/- 3 fps)
  - Per-process `%cpu` and RSS MiB via `ps` (renderer, helper, Chrome, decoder ffmpeg)
  - System free memory % and swap used (`memory_pressure` + `sysctl vm.swapusage` on macOS)
  - Post-exit process-group leak check (0 helper/Chrome survivors)
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import platform
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from browser_src_helper import DEFAULT_MAC_CHROME, _TEST_JPEG_BLUE_B64


def sample_ps_tree() -> list[dict[str, object]]:
    try:
        out = subprocess.check_output(
            ["ps", "-axo", "pid=,ppid=,pgid=,pcpu=,rss=,command="],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        return []
    rows: list[dict[str, object]] = []
    for line in out.splitlines():
        parts = line.strip().split(None, 5)
        if len(parts) < 6:
            continue
        try:
            rows.append(
                {
                    "pid": int(parts[0]),
                    "ppid": int(parts[1]),
                    "pgid": int(parts[2]),
                    "cpu": float(parts[3]),
                    "rss_kb": int(parts[4]),
                    "cmd": parts[5],
                }
            )
        except ValueError:
            continue
    return rows


def sample_host_mem() -> tuple[str, str]:
    if platform.system() == "Darwin":
        free_str = "n/a"
        swap_str = "n/a"
        try:
            mp = subprocess.check_output(["/usr/bin/memory_pressure", "-Q"], text=True, stderr=subprocess.DEVNULL)
            for ln in mp.splitlines():
                if "free percentage" in ln:
                    free_str = ln.split(":")[-1].strip()
        except Exception:
            pass
        try:
            sc = subprocess.check_output(["/usr/sbin/sysctl", "vm.swapusage"], text=True, stderr=subprocess.DEVNULL)
            for ln in sc.splitlines():
                if "used =" in ln:
                    swap_str = ln.split("used =")[1].split()[0].strip()
        except Exception:
            pass
        return free_str, swap_str

    mem_avail_kb = 0
    mem_total_kb = 0
    swap_total_kb = 0
    swap_free_kb = 0
    try:
        for ln in Path("/proc/meminfo").read_text(encoding="utf-8").splitlines():
            if ln.startswith("MemTotal:"):
                mem_total_kb = int(ln.split()[1])
            elif ln.startswith("MemAvailable:"):
                mem_avail_kb = int(ln.split()[1])
            elif ln.startswith("SwapTotal:"):
                swap_total_kb = int(ln.split()[1])
            elif ln.startswith("SwapFree:"):
                swap_free_kb = int(ln.split()[1])
        free_pct = f"{(100.0 * mem_avail_kb / mem_total_kb):.1f}%" if mem_total_kb else "n/a"
        swap_used_mb = f"{max(0, swap_total_kb - swap_free_kb) / 1024.0:.1f}M"
        return free_pct, swap_used_mb
    except Exception:
        return "n/a", "n/a"


def run_case(
    bin_path: Path,
    repo_dir: Path,
    label: str,
    duration_sec: int,
    switch_on: bool,
    disable_gpu: bool,
    chrome_bin: str | None,
) -> dict[str, object]:
    with tempfile.TemporaryDirectory(prefix=f"bsrc_bench_{label}_") as td:
        work = Path(td) / "work"
        work.mkdir(parents=True, exist_ok=True)
        out_mp4 = work / "preview.mp4"

        env = dict(os.environ)
        env["BROWSER_SRC_BENCH"] = "1"
        if switch_on:
            env["BROWSER_SRC"] = "1"
            if disable_gpu:
                env["BROWSER_SRC_DISABLE_GPU"] = "1"
            else:
                env.pop("BROWSER_SRC_DISABLE_GPU", None)
            if chrome_bin:
                env["BROWSER_SRC_CHROME"] = chrome_bin
        else:
            env["BROWSER_SRC"] = "0"

        synth_proc: subprocess.Popen[bytes] | None = None
        mode_note = "off"
        if switch_on:
            if chrome_bin:
                mode_note = "chrome_no_gpu" if disable_gpu else "chrome_gpu"
            else:
                # Headless Linux pre-flight without Chrome: run real helper synthetic JPEG->ffmpeg->frame.bin at 12 fps
                mode_note = "synthetic_ffmpeg_12fps"
                jpg_path = Path(td) / "cube.jpg"
                jpg_path.write_bytes(base64.b64decode(_TEST_JPEG_BLUE_B64))
                synth_proc = subprocess.Popen(
                    [
                        sys.executable,
                        str(repo_dir / "scripts" / "browser_src_helper.py"),
                        "--work", str(work),
                        "--repo", str(repo_dir),
                        "--synthetic-jpeg", str(jpg_path),
                        "--target-fps", "12",
                    ],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )

        proc = subprocess.Popen(
            [
                str(bin_path),
                "--work", str(work),
                "--scripts", str(repo_dir / "scripts"),
                "--out", str(out_mp4),
                "--duration-sec", str(duration_sec),
                "--sw-encode",
            ],
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
        )

        renderer_cpu: list[float] = []
        renderer_rss: list[float] = []
        helper_cpu: list[float] = []
        helper_rss: list[float] = []
        chrome_cpu: list[float] = []
        chrome_rss: list[float] = []
        dec_ff_cpu: list[float] = []
        dec_ff_rss: list[float] = []

        while proc.poll() is None:
            time.sleep(1.0)
            rows = sample_ps_tree()
            r_pid = proc.pid
            c_cpu_sum, c_rss_sum = 0.0, 0.0
            h_cpu_sum, h_rss_sum = 0.0, 0.0
            f_cpu_sum, f_rss_sum = 0.0, 0.0
            for r in rows:
                cmd = str(r["cmd"])
                pid = int(r["pid"])
                rss_mb = int(r["rss_kb"]) / 1024.0
                cpu_v = float(r["cpu"])
                if pid == r_pid:
                    renderer_cpu.append(cpu_v)
                    renderer_rss.append(rss_mb)
                elif "browser_src_helper.py" in cmd and str(work) in cmd:
                    h_cpu_sum += cpu_v
                    h_rss_sum += rss_mb
                elif str(work / "browser_src" / "chrome-profile") in cmd:
                    c_cpu_sum += cpu_v
                    c_rss_sum += rss_mb
                elif "ffmpeg" in cmd and "-f mpjpeg" in cmd:
                    f_cpu_sum += cpu_v
                    f_rss_sum += rss_mb
            if switch_on:
                helper_cpu.append(h_cpu_sum)
                helper_rss.append(h_rss_sum)
                chrome_cpu.append(c_cpu_sum)
                chrome_rss.append(c_rss_sum)
                dec_ff_cpu.append(f_cpu_sum)
                dec_ff_rss.append(f_rss_sum)

        _, stderr_txt = proc.communicate(timeout=10)
        if synth_proc is not None:
            synth_proc.terminate()
            try:
                synth_proc.wait(timeout=2)
            except Exception:
                synth_proc.kill()

        time.sleep(0.3)
        after_rows = sample_ps_tree()
        leaked = [
            r["pid"]
            for r in after_rows
            if ("browser_src_helper.py" in str(r["cmd"]) and str(work) in str(r["cmd"]))
            or (str(work / "browser_src" / "chrome-profile") in str(r["cmd"]))
        ]

        metrics_path = work / "browser_src" / "metrics.jsonl"
        frame_avgs: list[float] = []
        frame_p95s: list[float] = []
        frame_maxs: list[float] = []
        cap_fps_vals: list[float] = []
        if metrics_path.is_file():
            for ln in metrics_path.read_text(encoding="utf-8").splitlines():
                if not ln.strip():
                    continue
                obj = json.loads(ln)
                if obj.get("frame_avg_ms", 0) > 0:
                    frame_avgs.append(float(obj["frame_avg_ms"]))
                    frame_p95s.append(float(obj["frame_p95_ms"]))
                    frame_maxs.append(float(obj["frame_max_ms"]))
                cap_fps_vals.append(float(obj.get("cap_fps", 0.0)))

        free_mem, swap_used = sample_host_mem()

        def mean_or_zero(xs: list[float]) -> float:
            return sum(xs) / len(xs) if xs else 0.0

        def max_or_zero(xs: list[float]) -> float:
            return max(xs) if xs else 0.0

        return {
            "case": label,
            "mode": mode_note,
            "frame_avg_ms": round(mean_or_zero(frame_avgs), 2),
            "frame_p95_ms": round(max_or_zero(frame_p95s), 2),
            "frame_max_ms": round(max_or_zero(frame_maxs), 2),
            "cap_fps": round(mean_or_zero(cap_fps_vals[1:] if len(cap_fps_vals) > 1 else cap_fps_vals), 2),
            "renderer_cpu_pct": round(mean_or_zero(renderer_cpu), 1),
            "renderer_rss_mb": round(max_or_zero(renderer_rss), 1),
            "helper_cpu_pct": round(mean_or_zero(helper_cpu), 1),
            "helper_rss_mb": round(max_or_zero(helper_rss), 1),
            "chrome_cpu_pct": round(mean_or_zero(chrome_cpu), 1),
            "chrome_rss_mb": round(max_or_zero(chrome_rss), 1),
            "dec_ffmpeg_cpu_pct": round(mean_or_zero(dec_ff_cpu), 1),
            "dec_ffmpeg_rss_mb": round(max_or_zero(dec_ff_rss), 1),
            "free_mem": free_mem,
            "swap_used": swap_used,
            "leaked_pids": leaked,
            "exit_code": proc.returncode,
            "stderr_tail": "\n".join(stderr_txt.splitlines()[-6:]),
        }


def main() -> int:
    ap = argparse.ArgumentParser(description="Run offline A/B/C benchmarks for browser_src")
    ap.add_argument("--duration-sec", type=int, default=30, help="Seconds per case (default: 30)")
    ap.add_argument("--bin", default=None, help="Path to mini_bunshinkyoku release binary")
    ap.add_argument("--out-json", default=None, help="Optional JSON output path")
    args = ap.parse_args()

    repo_dir = Path(__file__).resolve().parent.parent
    bin_path = Path(args.bin) if args.bin else (repo_dir / "target" / "release" / "mini_bunshinkyoku")
    if not bin_path.is_file():
        sys.stderr.write(f"missing binary: {bin_path} (run `cargo build --release` first)\n")
        return 1

    chrome_cand = os.environ.get("BROWSER_SRC_CHROME") or DEFAULT_MAC_CHROME
    chrome_bin = chrome_cand if (Path(chrome_cand).is_file() and os.access(chrome_cand, os.X_OK)) else None

    results = [
        run_case(bin_path, repo_dir, "A_off", args.duration_sec, False, False, chrome_bin),
        run_case(bin_path, repo_dir, "B_on_gpu", args.duration_sec, True, False, chrome_bin),
    ]
    if chrome_bin:
        results.append(run_case(bin_path, repo_dir, "C_on_disable_gpu", args.duration_sec, True, True, chrome_bin))

    print(json.dumps(results, indent=2, ensure_ascii=False))
    if args.out_json:
        Path(args.out_json).write_text(json.dumps(results, indent=2, ensure_ascii=False), encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
