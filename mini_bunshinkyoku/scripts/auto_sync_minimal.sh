#!/usr/bin/env bash
# Continuous two-way test-gated sync for `minimal` (`mini_bunshinkyoku`) on M1 Mac:
# - Every commit merged into `origin/minimal` (Rust code, newly added modules, new shelf skits,
#   `voices.json*`, `topics.txt`, `scripts/*`) automatically reaches the live broadcast.
# - Data/script-only updates (`voices.json*`, `topics.txt`, `work/shelf/*.txt`, `render_sub_pgm.py`)
#   reflect on air with 0-second zero-blip hot-loading; Rust `src/` / `Cargo.toml` updates run
#   `cargo test --release` + `cargo build --release` and hot-reload in ~1 second.
# - Always compares against `.deployed_sha` and syncs files by content (`cmp -s`), so intermediate
#   test failures never cause earlier file updates to be skipped.

set -euo pipefail

main() {
  local repo_dir="${MINI_REPO_DIR:-$HOME/Nice_boat_period_minimal}"
  local branch="${MINI_BRANCH:-minimal}"
  local live_work_dir="${MINI_LIVE_WORK_DIR:-$HOME/nukumi_mac_sozai/mini_live_work}"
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
  git fetch --quiet origin "+refs/heads/$branch:refs/remotes/origin/$branch"

  local local_sha remote_sha
  local_sha="$(git rev-parse HEAD)"
  remote_sha="$(git rev-parse "origin/$branch")"

  if [ "$local_sha" != "$remote_sha" ]; then
    if git merge-base --is-ancestor "$local_sha" "$remote_sha"; then
      echo "[auto_sync] fast-forwarding $local_sha -> $remote_sha"
      git merge --ff-only "origin/$branch"
    elif git merge-base --is-ancestor "$remote_sha" "$local_sha"; then
      secret_check_clean "origin/$branch..HEAD"
      echo "[auto_sync] pushing local commits $remote_sha -> $local_sha"
      git push origin "$branch"
    else
      echo "[auto_sync] rebasing local $local_sha onto $remote_sha"
      if ! git rebase "origin/$branch"; then
        git rebase --abort || true
        echo "[auto_sync] rebase conflict; aborted cleanly without touching live broadcast" >&2
        exit 1
      fi
      secret_check_clean "origin/$branch..HEAD"
      git push origin "$branch"
    fi
  fi

  local head_sha deployed_file deployed_sha bin_path
  head_sha="$(git rev-parse HEAD)"
  bin_path="$repo_dir/mini_bunshinkyoku/target/release/mini_bunshinkyoku"
  deployed_file="$repo_dir/mini_bunshinkyoku/target/release/.deployed_sha"
  deployed_sha="$(cat "$deployed_file" 2>/dev/null || true)"

  if [ "$deployed_sha" = "$head_sha" ] && [ -x "$bin_path" ]; then
    sync_live_assets "$repo_dir" "$live_work_dir"
    run_deryou_tick "$repo_dir" "$live_work_dir"
    exit 0
  fi

  local rust_ok=1
  if ! verify_rust_tests "$repo_dir"; then
    rust_ok=0
  fi
  verify_scripts "$repo_dir"
  sync_live_assets "$repo_dir" "$live_work_dir"

  if [ "$rust_ok" = "0" ]; then
    echo "[auto_sync] cargo test failed at $head_sha: running binary stays on $deployed_sha; scripts/assets synced and Deryou tick still runs" >&2
    run_deryou_tick "$repo_dir" "$live_work_dir"
    exit 1
  fi

  local need_bin_reload=0
  local need_bridge_reload=0
  if [ -z "$deployed_sha" ] || [ ! -x "$bin_path" ] || ! git cat-file -e "${deployed_sha}^{commit}" 2>/dev/null; then
    need_bin_reload=1
  else
    local changed
    changed="$(git diff --name-only "$deployed_sha" "$head_sha" || true)"
    if printf "%s\n" "$changed" | grep -qE "^mini_bunshinkyoku/(Cargo\.toml|src/|assets/)"; then
      need_bin_reload=1
    fi
    if printf "%s\n" "$changed" | grep -q "^mini_bunshinkyoku/scripts/yt_now_bridge\.py$"; then
      need_bridge_reload=1
    fi
  fi

  if [ "$need_bridge_reload" = "1" ]; then
    pkill -TERM -f "scripts/yt_now_bridge.py" 2>/dev/null || true
    echo "[auto_sync] signaled yt_now_bridge.py for reload"
  fi

  if [ "$need_bin_reload" = "1" ]; then
    (
      cd "$repo_dir/mini_bunshinkyoku"
      cargo build --release --quiet
      rm -f Cargo.lock
    )
    reload_running_mini "$bin_path"
    echo "[auto_sync] built and hot-reloaded binary ($head_sha)"
  else
    echo "[auto_sync] synced data/scripts live with zero stream restart ($head_sha)"
  fi

  mkdir -p "$(dirname "$deployed_file")"
  printf "%s\n" "$head_sha" > "$deployed_file"
  run_deryou_tick "$repo_dir" "$live_work_dir"
}

verify_rust_tests() {
  local repo_dir="$1"
  local rc=0
  (cd "$repo_dir/mini_bunshinkyoku" && cargo test --release --quiet) || rc=$?
  rm -f "$repo_dir/mini_bunshinkyoku/Cargo.lock"
  return "$rc"
}

verify_scripts() {
  local repo_dir="$1"
  (
    cd "$repo_dir/mini_bunshinkyoku"
    if [ -f "scripts/yt_now_bridge.py" ]; then
      python3 scripts/yt_now_bridge.py --self-test >/dev/null
    fi
    if [ -f "scripts/deryou_kritik.py" ]; then
      python3 scripts/deryou_kritik.py --self-test >/dev/null
    fi
  )
}

run_deryou_tick() {
  local repo_dir="$1"
  local live_work_dir="$2"
  local script="$repo_dir/mini_bunshinkyoku/scripts/deryou_kritik.py"
  [ -f "$script" ] || return 0
  [ -f "$live_work_dir/air_log.jsonl" ] || return 0
  [ ! -f "$live_work_dir/DERYOU_OFF" ] || return 0
  python3 "$script" --work "$live_work_dir" --tick || true
  python3 "$repo_dir/mini_bunshinkyoku/scripts/deryou_interview.py" --work "$live_work_dir" || true
}

sync_live_assets() {
  local repo_dir="$1"
  local live_work_dir="$2"
  [ -d "$live_work_dir" ] || return 0

  # 1. Sync voices.json (prefer repo work/voices.json if committed, else voices.json.example)
  local src_voices="$repo_dir/mini_bunshinkyoku/work/voices.json"
  if [ ! -f "$src_voices" ]; then
    src_voices="$repo_dir/mini_bunshinkyoku/work/voices.json.example"
  fi
  if [ -f "$src_voices" ] && ! cmp -s "$src_voices" "$live_work_dir/voices.json" 2>/dev/null; then
    cp -f "$src_voices" "$live_work_dir/voices.json.tmp"
    mv -f "$live_work_dir/voices.json.tmp" "$live_work_dir/voices.json"
    echo "[auto_sync] updated $live_work_dir/voices.json"
  fi

  # 2. Sync topics.txt so repo topic additions apply live without restart
  local src_topics="$repo_dir/mini_bunshinkyoku/work/topics.txt"
  if [ -f "$src_topics" ] && ! cmp -s "$src_topics" "$live_work_dir/topics.txt" 2>/dev/null; then
    cp -f "$src_topics" "$live_work_dir/topics.txt.tmp"
    mv -f "$live_work_dir/topics.txt.tmp" "$live_work_dir/topics.txt"
    echo "[auto_sync] updated $live_work_dir/topics.txt"
  fi

  # 3. If live_work_dir has its own mirrored scripts/ folder, sync all new & updated scripts
  if [ -d "$live_work_dir/scripts" ] && command -v rsync >/dev/null 2>&1; then
    rsync -a --delete "$repo_dir/mini_bunshinkyoku/scripts/" "$live_work_dir/scripts/"
  fi
}

reload_running_mini() {
  local built_bin="$1"
  python3 - "$built_bin" <<'PY'
import os, shutil, signal, subprocess, sys

built_bin = os.path.realpath(sys.argv[1])
pids = []
out = subprocess.run(["ps", "-ax", "-o", "pid=,comm="], capture_output=True, text=True)
for line in out.stdout.splitlines():
    parts = line.strip().split(None, 1)
    if len(parts) == 2 and parts[0].isdigit():
        cmd_path = parts[1].strip()
        base = os.path.basename(cmd_path)
        if base.startswith("mini_bunshinkyok"):
            pids.append((int(parts[0]), cmd_path))

for pid, cmd_path in pids:
    if pid == os.getpid():
        continue
    # If supervisor launched mini_bunshinkyoku from a separate copied binary path, update that copy (and sibling sidecars) atomically too
    if os.path.isabs(cmd_path) and os.path.exists(cmd_path):
        real_running = os.path.realpath(cmd_path)
        if real_running != built_bin and os.path.exists(built_bin):
            tmp_dst = cmd_path + ".new"
            shutil.copy2(built_bin, tmp_dst)
            os.replace(tmp_dst, cmd_path)
            for sidecar in ("yosouya_kouzu", "mimi_kansa"):
                built_sc = os.path.join(os.path.dirname(built_bin), sidecar)
                if os.path.exists(built_sc):
                    dst_sc = os.path.join(os.path.dirname(cmd_path), sidecar)
                    tmp_sc = dst_sc + ".new"
                    shutil.copy2(built_sc, tmp_sc)
                    os.replace(tmp_sc, dst_sc)

    children = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True)
    for cline in children.stdout.splitlines():
        cs = cline.strip()
        if cs.isdigit():
            try:
                os.kill(int(cs), signal.SIGTERM)
            except Exception:
                pass
    try:
        os.kill(pid, signal.SIGTERM)
    except Exception:
        pass
PY
}

secret_check_clean() {
  local range="$1"
  if git diff "$range" | grep -iqE "(gh[opusr]_[0-9A-Za-z]{20,}|github_pat_[0-9A-Za-z_]{20,}|AIza[0-9A-Za-z_-]{20,}|\"server_password\"[[:space:]]*:[[:space:]]*\"[^\"]{4,}\"|\"private_key\"[[:space:]]*:)"; then
    echo "[auto_sync] ABORT: potential secret detected in $range" >&2
    return 1
  fi
  return 0
}

main "$@"
