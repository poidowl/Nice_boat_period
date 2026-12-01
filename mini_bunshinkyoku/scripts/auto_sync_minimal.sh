#!/usr/bin/env bash
# Continuous two-way test-gated sync for `minimal` (`mini_bunshinkyoku`) on M1 Mac:
# - Pulls new commits pushed by other agents on `origin/minimal`, runs `cargo test --release` +
#   `cargo build --release`, and hot-reloads the running `mini_bunshinkyoku` process group ONLY on green.
# - Pushes any local commits on `minimal` back to `origin/minimal` (after a secret safety check).

set -euo pipefail

REPO_DIR="${MINI_REPO_DIR:-$HOME/Nice_boat_period_minimal}"
BRANCH="${MINI_BRANCH:-minimal}"
LOCK_DIR="/tmp/nice_boat_minimal_sync.lock"

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

if ! mkdir "$LOCK_DIR" 2>/dev/null; then
  if [ -n "$(find "$LOCK_DIR" -maxdepth 0 -mmin +15 2>/dev/null)" ]; then
    rmdir "$LOCK_DIR" 2>/dev/null || true
    mkdir "$LOCK_DIR" 2>/dev/null || exit 0
  else
    exit 0
  fi
fi
trap 'rmdir "$LOCK_DIR" 2>/dev/null || true' EXIT

cd "$REPO_DIR"
git fetch --quiet origin "$BRANCH"

LOCAL_SHA="$(git rev-parse HEAD)"
REMOTE_SHA="$(git rev-parse "origin/$BRANCH")"

if [ "$LOCAL_SHA" = "$REMOTE_SHA" ]; then
  exit 0
fi

reload_running_mini() {
  local old_sha="${1:-}"
  local new_sha="${2:-}"
  if [ -n "$old_sha" ] && [ -n "$new_sha" ]; then
    if git diff --name-only "$old_sha" "$new_sha" | grep -q "mini_bunshinkyoku/work/voices.json.example"; then
      cp -f "$REPO_DIR/mini_bunshinkyoku/work/voices.json.example" "$HOME/nukumi_mac_sozai/mini_live_work/voices.json"
      echo "[auto_sync] synced updated voices.json.example -> mini_live_work/voices.json"
    fi
    if git diff --name-only "$old_sha" "$new_sha" | grep -q "mini_bunshinkyoku/scripts/yt_now_bridge.py"; then
      pkill -TERM -f "scripts/yt_now_bridge.py" 2>/dev/null || true
      echo "[auto_sync] signaled yt_now_bridge.py for reload"
    fi
  fi
  python3 -c '
import os, signal, subprocess
out = subprocess.run(["pgrep", "-x", "mini_bunshinkyoku"], capture_output=True, text=True)
for line in out.stdout.splitlines():
    line = line.strip()
    if line.isdigit():
        pid = int(line)
        try:
            pgid = os.getpgid(pid)
            os.killpg(pgid, signal.SIGTERM)
        except Exception:
            try: os.kill(pid, signal.SIGTERM)
            except Exception: pass
'
}

secret_check_clean() {
  local range="$1"
  if git diff "$range" | grep -iqE "(gh[opusr]_[0-9A-Za-z]{20,}|github_pat_[0-9A-Za-z_]{20,}|AIza[0-9A-Za-z_-]{20,}|\"server_password\"[[:space:]]*:[[:space:]]*\"[^\"]{4,}\")"; then
    echo "[auto_sync] ABORT: potential secret detected in $range" >&2
    return 1
  fi
  return 0
}

# Case 1: Remote is strictly ahead -> fast-forward, test, build, hot-reload
if git merge-base --is-ancestor "$LOCAL_SHA" "$REMOTE_SHA"; then
  echo "[auto_sync] pulling $LOCAL_SHA -> $REMOTE_SHA"
  git pull --ff-only origin "$BRANCH"
  (
    cd "$REPO_DIR/mini_bunshinkyoku"
    cargo test --release --quiet
    cargo build --release --quiet
    rm -f Cargo.lock
  )
  reload_running_mini "$LOCAL_SHA" "$REMOTE_SHA"
  echo "[auto_sync] hot-reloaded $REMOTE_SHA"
  exit 0
fi

# Case 2: Local is strictly ahead -> push local commits to origin/minimal
if git merge-base --is-ancestor "$REMOTE_SHA" "$LOCAL_SHA"; then
  secret_check_clean "origin/$BRANCH..HEAD"
  echo "[auto_sync] pushing $REMOTE_SHA -> $LOCAL_SHA"
  git push origin "$BRANCH"
  exit 0
fi

# Case 3: Diverged -> rebase local commits onto origin/minimal, test, build, push, hot-reload
echo "[auto_sync] rebasing local $LOCAL_SHA onto $REMOTE_SHA"
if ! git rebase "origin/$BRANCH"; then
  git rebase --abort || true
  echo "[auto_sync] rebase conflict; aborted cleanly without touching live broadcast" >&2
  exit 1
fi
(
  cd "$REPO_DIR/mini_bunshinkyoku"
  cargo test --release --quiet
  cargo build --release --quiet
  rm -f Cargo.lock
)
secret_check_clean "origin/$BRANCH..HEAD"
git push origin "$BRANCH"
reload_running_mini "$LOCAL_SHA" "$(git rev-parse HEAD)"
echo "[auto_sync] rebased, pushed, and hot-reloaded $(git rev-parse --short HEAD)"
