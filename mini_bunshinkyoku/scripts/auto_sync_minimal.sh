#!/usr/bin/env bash
# Continuous two-way test-gated sync for `minimal` (`mini_bunshinkyoku`) on M1 Mac:
# - Fetches `+refs/heads/minimal:refs/remotes/origin/minimal` explicitly (works even in worktrees
#   or single-branch clones created from `main`), runs `cargo test --release` + `cargo build --release`,
#   and hot-reloads `mini_bunshinkyoku` (and its child `ffmpeg`/`openssl`, never its parent supervisor).
# - Pushes any local commits on `minimal` back to `origin/minimal` (after a secret safety check).

set -euo pipefail

main() {
  local repo_dir="${MINI_REPO_DIR:-$HOME/Nice_boat_period_minimal}"
  local branch="${MINI_BRANCH:-minimal}"
  local lock_dir="/tmp/nice_boat_minimal_sync.lock"

  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

  if ! mkdir "$lock_dir" 2>/dev/null; then
    if [ -n "$(find "$lock_dir" -maxdepth 0 -mmin +15 2>/dev/null)" ]; then
      rmdir "$lock_dir" 2>/dev/null || true
      mkdir "$lock_dir" 2>/dev/null || exit 0
    else
      exit 0
    fi
  fi
  trap 'rmdir "'"$lock_dir"'" 2>/dev/null || true' EXIT

  cd "$repo_dir"
  # Explicit refspec ensures `refs/remotes/origin/$branch` always updates even when
  # `remote.origin.fetch` only maps `main` (e.g. worktree or single-branch clone).
  git fetch --quiet origin "+refs/heads/$branch:refs/remotes/origin/$branch"

  local local_sha remote_sha
  local_sha="$(git rev-parse HEAD)"
  remote_sha="$(git rev-parse "origin/$branch")"

  if [ "$local_sha" = "$remote_sha" ]; then
    exit 0
  fi

  # Case 1: Remote is strictly ahead -> fast-forward, test, build, hot-reload
  if git merge-base --is-ancestor "$local_sha" "$remote_sha"; then
    echo "[auto_sync] pulling $local_sha -> $remote_sha"
    git merge --ff-only "origin/$branch"
    (
      cd "$repo_dir/mini_bunshinkyoku"
      cargo test --release --quiet
      cargo build --release --quiet
      rm -f Cargo.lock
    )
    reload_running_mini "$repo_dir" "$local_sha" "$remote_sha"
    echo "[auto_sync] hot-reloaded $remote_sha"
    exit 0
  fi

  # Case 2: Local is strictly ahead -> push local commits to origin/minimal
  if git merge-base --is-ancestor "$remote_sha" "$local_sha"; then
    secret_check_clean "origin/$branch..HEAD"
    echo "[auto_sync] pushing $remote_sha -> $local_sha"
    git push origin "$branch"
    exit 0
  fi

  # Case 3: Diverged -> rebase local commits onto origin/minimal, test, build, push, hot-reload
  echo "[auto_sync] rebasing local $local_sha onto $remote_sha"
  if ! git rebase "origin/$branch"; then
    git rebase --abort || true
    echo "[auto_sync] rebase conflict; aborted cleanly without touching live broadcast" >&2
    exit 1
  fi
  (
    cd "$repo_dir/mini_bunshinkyoku"
    cargo test --release --quiet
    cargo build --release --quiet
    rm -f Cargo.lock
  )
  secret_check_clean "origin/$branch..HEAD"
  git push origin "$branch"
  reload_running_mini "$repo_dir" "$local_sha" "$(git rev-parse HEAD)"
  echo "[auto_sync] rebased, pushed, and hot-reloaded $(git rev-parse --short HEAD)"
}

reload_running_mini() {
  local repo_dir="$1"
  local old_sha="${2:-}"
  local new_sha="${3:-}"
  if [ -n "$old_sha" ] && [ -n "$new_sha" ]; then
    if git diff --name-only "$old_sha" "$new_sha" | grep -q "mini_bunshinkyoku/work/voices.json.example"; then
      if [ -d "$HOME/nukumi_mac_sozai/mini_live_work" ]; then
        cp -f "$repo_dir/mini_bunshinkyoku/work/voices.json.example" "$HOME/nukumi_mac_sozai/mini_live_work/voices.json"
        echo "[auto_sync] synced updated voices.json.example -> mini_live_work/voices.json"
      fi
    fi
    if git diff --name-only "$old_sha" "$new_sha" | grep -q "mini_bunshinkyoku/scripts/yt_now_bridge.py"; then
      pkill -TERM -f "scripts/yt_now_bridge.py" 2>/dev/null || true
      echo "[auto_sync] signaled yt_now_bridge.py for reload"
    fi
  fi
  python3 -c '
import os, signal, subprocess

pids = set()
for cmd in (["pgrep", "-x", "mini_bunshinkyoku"], ["pgrep", "-f", "/mini_bunshinkyoku([[:space:]]|$)"]):
    out = subprocess.run(cmd, capture_output=True, text=True)
    for line in out.stdout.splitlines():
        s = line.strip()
        if s.isdigit():
            pids.add(int(s))

pids.discard(os.getpid())
for pid in sorted(pids):
    # Signal direct children (ffmpeg / openssl) and mini_bunshinkyoku itself,
    # WITHOUT signaling the parent supervisor process group!
    children = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True)
    for cline in children.stdout.splitlines():
        cs = cline.strip()
        if cs.isdigit():
            try: os.kill(int(cs), signal.SIGTERM)
            except Exception: pass
    try:
        os.kill(pid, signal.SIGTERM)
    except Exception:
        pass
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

main "$@"
