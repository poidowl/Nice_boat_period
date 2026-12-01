#!/usr/bin/env bash
# Safe zero-downtime auto-updater for Nice_boat_period on M1 Mac.
# Fetches origin/main; if new commits exist, runs `cargo test && cargo build --release`,
# and ONLY if both succeed, sends SIGTERM to the running `nice_boat_period` binary so
# the supervisor (kantoku_nice_boat.py) hot-reloads the new release binary in ~1 second.
# If fetch/test/build fails, the running broadcast process is never touched.

set -euo pipefail

REPO_DIR="${NICE_BOAT_REPO:-$HOME/Nice_boat_period}"
BRANCH="${NICE_BOAT_BRANCH:-main}"
DRY_RUN="${DRY_RUN:-0}"

export PATH="$HOME/.cargo/bin:$PATH"

cd "$REPO_DIR"
git fetch --quiet origin "$BRANCH"

LOCAL_SHA="$(git rev-parse HEAD)"
REMOTE_SHA="$(git rev-parse "origin/$BRANCH")"

if [ "$LOCAL_SHA" = "$REMOTE_SHA" ]; then
  exit 0
fi

echo "[auto_update] updating $LOCAL_SHA -> $REMOTE_SHA"
if [ "$DRY_RUN" = "1" ]; then
  echo "[auto_update] DRY_RUN=1: skipping pull/build/reload"
  exit 0
fi

git pull --ff-only origin "$BRANCH"
cargo test --quiet
cargo build --release --quiet

# Signal only the nice_boat_period binary; kantoku_nice_boat.py restarts it immediately.
if pgrep -x nice_boat_period >/dev/null 2>&1; then
  pkill -TERM -x nice_boat_period || true
  echo "[auto_update] signaled nice_boat_period for hot-reload ($REMOTE_SHA)"
else
  echo "[auto_update] built $REMOTE_SHA (no running nice_boat_period process found)"
fi
