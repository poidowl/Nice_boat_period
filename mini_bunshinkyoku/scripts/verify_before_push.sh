#!/usr/bin/env bash
# Mandatory pre-push verification gate for `sing_like_talkin` (`mini_bunshinkyoku`).
# Works regardless of caller CWD. Cleans up all temporary files and child processes on exit.
#
# Stages:
#   1. Static checks (bash -n, forbidden env::set_var/remove_var in src/, required tools)
#   2. Rust tests & release build (RUSTFLAGS="-D warnings")
#   3. Python stdlib unit & mock-LLM integration tests (`duo/test_*.py`)
#   4. Subtitle renderer self-test (`scripts/render_sub_pgm.py --self-test`)
#   5. Offline .mp4 dry-run + ffprobe verification (shelf fallback path)
#   6. End-to-end Python->Rust spool + canvas.json integration + ffprobe verification

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT_PATH="$SCRIPT_DIR/$(basename "${BASH_SOURCE[0]}")"
CRATE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

TMPDIR_WORK="$(mktemp -d)"
BG_PIDS=()

cleanup() {
  local pid
  for pid in "${BG_PIDS[@]:-}"; do
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  rm -rf "$TMPDIR_WORK"
}
trap cleanup EXIT

cd "$CRATE_DIR"

echo "=== [1/6] Static checks ==="
bash -n "$SCRIPT_PATH"

if grep -rnE "env::(set_var|remove_var)" "$CRATE_DIR/src/" >/dev/null 2>&1; then
  echo "[verify_before_push] ABORT: process-wide env::set_var/remove_var is forbidden in src/ (causes parallel test races)" >&2
  grep -rnE "env::(set_var|remove_var)" "$CRATE_DIR/src/" >&2
  exit 1
fi

for cmd in cargo python3 ffmpeg ffprobe; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "[verify_before_push] ABORT: required tool not found on PATH: $cmd" >&2
    exit 1
  fi
done
echo "[1/6] Static checks OK"

echo "=== [2/6] Rust tests & release build ==="
RUSTFLAGS="-D warnings" cargo test
RUSTFLAGS="-D warnings" cargo build --release
echo "[2/6] Rust tests & release build OK"

echo "=== [3/6] Python stdlib unit & mock-LLM integration tests ==="
python3 -m unittest discover -s duo -p "test_*.py" -v
echo "[3/6] Python unit tests OK"

echo "=== [4/6] Subtitle renderer self-test ==="
python3 scripts/render_sub_pgm.py --self-test
echo "[4/6] Subtitle renderer self-test OK"

echo "=== [5/6] Offline .mp4 dry-run (shelf fallback) ==="
OFFLINE_WORK="$TMPDIR_WORK/offline_work"
OFFLINE_MP4="$TMPDIR_WORK/preview.mp4"
mkdir -p "$OFFLINE_WORK"

./target/release/mini_bunshinkyoku \
  --offline-fast \
  --sw-encode \
  --duration-sec 6 \
  --work "$OFFLINE_WORK" \
  --out "$OFFLINE_MP4"

if [[ ! -s "$OFFLINE_MP4" ]]; then
  echo "[verify_before_push] ABORT: offline preview MP4 missing or empty: $OFFLINE_MP4" >&2
  exit 1
fi

python3 - "$OFFLINE_MP4" <<'PY'
import json
import subprocess
import sys

mp4 = sys.argv[1]
raw = subprocess.check_output(
    [
        "ffprobe",
        "-v", "error",
        "-show_entries", "format=duration",
        "-show_entries", "stream=codec_type,codec_name,width,height",
        "-of", "json",
        mp4,
    ],
    text=True,
)
info = json.loads(raw)
dur = float(info.get("format", {}).get("duration", 0.0))
streams = info.get("streams", [])
video = [s for s in streams if s.get("codec_type") == "video"]
audio = [s for s in streams if s.get("codec_type") == "audio"]
assert dur > 0.0, f"expected duration > 0, got {dur}"
assert video and video[0].get("width") == 1280 and video[0].get("height") == 720, (
    f"expected 1280x720 video stream, got {video}"
)
assert audio, f"expected audio stream, got {streams}"
print(
    f"[5/6] Offline MP4 verified: duration={dur:.2f}s, "
    f"video={video[0].get('codec_name')} {video[0].get('width')}x{video[0].get('height')}, "
    f"audio={audio[0].get('codec_name')}"
)
PY

echo "=== [6/6] End-to-end Python->Rust spool + canvas.json integration ==="
python3 - "$TMPDIR_WORK" <<'PY'
import json
import subprocess
import sys
from pathlib import Path

from duo.test_duo import MockOpenAIServer, MockReply

tmpdir = Path(sys.argv[1])
e2e_work = tmpdir / "e2e_work"
empty_shelf = tmpdir / "empty_shelf"
e2e_mp4 = tmpdir / "e2e.mp4"
e2e_work.mkdir(parents=True, exist_ok=True)
empty_shelf.mkdir(parents=True, exist_ok=True)

canvas_spec = {
    "bg": [18, 24, 38],
    "shapes": [
        {"kind": "rect", "x": 120, "y": 180, "w": 240, "h": 260, "color": [72, 130, 210]},
        {"kind": "circle", "cx": 240, "cy": 250, "r": 55, "color": [240, 220, 195]},
        {
            "kind": "ellipse",
            "cx": 240,
            "cy": 275,
            "rx": 16,
            "ry": 6,
            "color": [210, 80, 90],
            "role": "maru3",
            "mouth_scale": 1.2,
        },
        {"kind": "line", "x1": 640, "y1": 100, "x2": 640, "y2": 520, "thickness": 3, "color": [90, 110, 140]},
    ],
}

writer_content = (
    "```python\n"
    "def next_speaker(turn: int) -> str:\n"
    "    return 'Mac' if turn % 2 == 0 else 'PC'\n"
    "```\n"
    "```json\n"
    f"{json.dumps(canvas_spec, ensure_ascii=False)}\n"
    "```\n"
    "SAY: テストの初稿を書いたよ｜てすとのしょこうをかいたよ\n"
)

reviewer_content = json.dumps(
    {
        "decision": "APPROVE",
        "issues": [],
        "say": "安全で綺麗だね、承認するよ｜あんぜんできれいだね、しょうにんするよ",
    },
    ensure_ascii=False,
)

writer_srv = MockOpenAIServer(
    model_id="mock-writer-qwen",
    replies=[MockReply(content=writer_content, predicted_per_second=42.0)],
)
reviewer_srv = MockOpenAIServer(
    model_id="mock-reviewer-qwen",
    replies=[MockReply(content=reviewer_content, predicted_per_second=38.0)],
)

air_proc = None
try:
    writer_srv.start()
    reviewer_srv.start()

    air_proc = subprocess.Popen(
        [
            "./target/release/mini_bunshinkyoku",
            "--offline-fast",
            "--sw-encode",
            "--duration-sec", "14",
            "--shelf-dir", str(empty_shelf),
            "--work", str(e2e_work),
            "--out", str(e2e_mp4),
        ]
    )

    subprocess.run(
        [
            sys.executable,
            "-m", "duo.review_loop",
            "--writer-url", writer_srv.base_url,
            "--reviewer-url", reviewer_srv.base_url,
            "--work", str(e2e_work),
            "--topic", "統合検証ターン制御",
            "--max-rounds", "2",
            "--timeout", "10",
            "--ack-timeout", "16",
            "--allow-canvas",
            "--cycles", "1",
        ],
        check=True,
    )

    rc = air_proc.wait(timeout=30)
    assert rc == 0, f"mini_bunshinkyoku exited with rc={rc}"
finally:
    if air_proc is not None and air_proc.poll() is None:
        air_proc.terminate()
        try:
            air_proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            air_proc.kill()
            air_proc.wait(timeout=3)
    writer_srv.stop()
    reviewer_srv.stop()

# 1. Verify spool directory was fully consumed
spool_dir = e2e_work / "manzai_spool"
assert spool_dir.is_dir(), f"missing spool dir: {spool_dir}"
leftover = list(spool_dir.glob("*.json")) + list(spool_dir.glob("*.tmp"))
assert not leftover, f"unconsumed spool files remain: {leftover}"

# 2. Verify canvas.json was written atomically with expected schema
canvas_path = e2e_work / "canvas.json"
assert canvas_path.is_file(), f"missing canvas.json: {canvas_path}"
canvas_loaded = json.loads(canvas_path.read_text(encoding="utf-8"))
assert canvas_loaded.get("bg") == [18, 24, 38], f"unexpected canvas bg: {canvas_loaded}"
assert len(canvas_loaded.get("shapes", [])) == 4, f"unexpected canvas shapes: {canvas_loaded}"

# 3. Verify manzai_ack.jsonl emitted 'aired' for all 3 utterances (Writer + Reviewer + MC)
ack_path = e2e_work / "manzai_ack.jsonl"
assert ack_path.is_file(), f"missing manzai_ack.jsonl: {ack_path}"
ack_recs = [
    json.loads(line)
    for line in ack_path.read_text(encoding="utf-8").splitlines()
    if line.strip()
]
aired_seqs = {r["seq"] for r in ack_recs if r.get("status") == "aired"}
bad_recs = [r for r in ack_recs if r.get("status") in ("dropped", "skipped")]
assert len(aired_seqs) >= 3, f"expected >= 3 aired seqs, got {len(aired_seqs)}: {ack_recs}"
assert not bad_recs, f"unexpected dropped/skipped ack records: {bad_recs}"

# 4. Verify proposal artifacts were saved under <work>/duo/proposals/
proposals_root = e2e_work / "duo" / "proposals"
assert proposals_root.is_dir(), f"missing proposals dir: {proposals_root}"
proposal_dirs = [p for p in proposals_root.iterdir() if p.is_dir()]
assert len(proposal_dirs) == 1, f"expected 1 proposal dir, got {proposal_dirs}"
prop_dir = proposal_dirs[0]
for fname in ("proposal.py", "review.md", "history.json", "meta.json"):
    assert (prop_dir / fname).is_file(), f"missing proposal file: {prop_dir / fname}"
meta = json.loads((prop_dir / "meta.json").read_text(encoding="utf-8"))
assert meta.get("approved") is True, f"expected approved=True: {meta}"
assert meta.get("static_ok") is True, f"expected static_ok=True: {meta}"
assert meta.get("canvas_written") is True, f"expected canvas_written=True: {meta}"
assert meta.get("exec_mode") == "none", f"expected exec_mode='none': {meta}"

# 5. Verify e2e MP4 via ffprobe
assert e2e_mp4.is_file() and e2e_mp4.stat().st_size > 0, f"missing or empty e2e MP4: {e2e_mp4}"
raw = subprocess.check_output(
    [
        "ffprobe",
        "-v", "error",
        "-show_entries", "format=duration",
        "-show_entries", "stream=codec_type,codec_name,width,height",
        "-of", "json",
        str(e2e_mp4),
    ],
    text=True,
)
info = json.loads(raw)
dur = float(info.get("format", {}).get("duration", 0.0))
streams = info.get("streams", [])
video = [s for s in streams if s.get("codec_type") == "video"]
audio = [s for s in streams if s.get("codec_type") == "audio"]
assert dur > 0.0, f"expected e2e MP4 duration > 0, got {dur}"
assert video and video[0].get("width") == 1280 and video[0].get("height") == 720, (
    f"expected 1280x720 video stream, got {video}"
)
assert audio, f"expected audio stream, got {streams}"

print(
    f"[6/6] E2E Python->Rust spool + canvas.json verified: "
    f"aired_seqs={len(aired_seqs)}, canvas_shapes={len(canvas_loaded['shapes'])}, "
    f"proposals=1, mp4_duration={dur:.2f}s, "
    f"video={video[0].get('codec_name')} {video[0].get('width')}x{video[0].get('height')}, "
    f"audio={audio[0].get('codec_name')}"
)
PY

echo "[verify_before_push] ALL CHECKS PASSED"
