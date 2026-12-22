#!/usr/bin/env bash
# Mandatory pre-push ship gate for `minimal` (`mini_bunshinkyoku`).
# Blocks any push if:
# 1. Any test mutates process-wide environment variables (`env::set_var` / `env::remove_var`),
#    which races under parallel `cargo test`.
# 2. `cargo test --release` fails (both parallel and `--test-threads=1`).
# 3. `cargo build --release` or sidecar `--self-test` binaries (`mimi_kansa`, `yosouya_kouzu`) fail,
#    even under hostile `MIMI_ASR_CMD` environment variables.
# 4. Python bridge/critic `--self-test` or shell syntax checks fail.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CRATE_DIR="$ROOT_DIR/mini_bunshinkyoku"

if grep -rnE "env::(set_var|remove_var)" "$CRATE_DIR/src/" >/dev/null 2>&1; then
  echo "[verify_before_push] ABORT: process-wide env::set_var/remove_var is forbidden in src/ (causes parallel test races)" >&2
  grep -rnE "env::(set_var|remove_var)" "$CRATE_DIR/src/" >&2
  exit 1
fi

cd "$CRATE_DIR"
RUSTFLAGS="-D warnings" cargo test --release
RUSTFLAGS="-D warnings" cargo test --release -- --test-threads=1
RUSTFLAGS="-D warnings" cargo build --release
rm -f Cargo.lock

./target/release/mimi_kansa --self-test
MIMI_ASR_CMD="printf 'ぜろいちわっとやで'" ./target/release/mimi_kansa --self-test
./target/release/yosouya_kouzu --self-test

python3 -B -m unittest discover -s scripts -p test_genesis_clock_gate.py
python3 -B -m unittest discover -s scripts -p test_sync_genesis.py
python3 -B -m unittest discover -s scripts -p test_voice_lab.py
python3 scripts/render_sub_pgm.py --self-test
python3 scripts/render_thinking_pgm.py --self-test
python3 scripts/yt_now_bridge.py --self-test
python3 scripts/deryou_kritik.py --self-test
python3 scripts/deryou_interview.py --self-test
python3 scripts/deryou_bangumi.py --self-test
python3 scripts/browser_src_helper.py --self-test
python3 scripts/manzai_mastery.py --self-test
bash -n scripts/auto_sync_minimal.sh
bash -n scripts/verify_before_push.sh

echo "[verify_before_push] ALL CHECKS PASSED"
