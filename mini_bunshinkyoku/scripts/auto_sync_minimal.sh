#!/usr/bin/env bash
# Continuous two-way sync for `minimal` (`mini_bunshinkyoku`) on M1 Mac:
# - Every commit merged into `origin/minimal` (Rust code, newly added modules, new shelf skits,
#   `voices.json*`, `topics.txt`, `scripts/*`) automatically reaches the live broadcast.
# - Data/script-only updates (`voices.json*`, `topics.txt`, `work/shelf/*.txt`, `render_sub_pgm.py`)
#   reflect on air with 0-second zero-blip hot-loading.
# - Rust `src/` / `Cargo.toml` updates run the Neon route contract before building
#   and swapping. The existing broadcast binary stays if the contract or build fails.
#   The broader `cargo test --release` still runs after swap as diagnostic logging.
# - Always compares against `.deployed_sha` and syncs files by content (`cmp -s`).

set -euo pipefail

write_sync_status() {
  local status_file="$1"
  local state="$2"
  local head_sha="${3:-}"
  local deployed_sha="${4:-}"
  local detail="${5:-}"
  local dir tmp
  dir="$(dirname "$status_file")"
  mkdir -p "$dir" 2>/dev/null || return 0
  tmp="${status_file}.tmp.$$"
  python3 - "$tmp" "$state" "$head_sha" "$deployed_sha" "$detail" <<'PY' 2>/dev/null || { rm -f "$tmp"; return 0; }
import json, sys, time
out, state, head_sha, deployed_sha, detail = sys.argv[1:6]
obj = {
    "state": state,
    "ts": int(time.time()),
    "iso": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
    "head_sha": head_sha,
    "deployed_sha": deployed_sha,
    "detail": detail,
}
with open(out, "w", encoding="utf-8") as f:
    json.dump(obj, f, ensure_ascii=False)
    f.write("\n")
PY
  mv -f "$tmp" "$status_file" 2>/dev/null || rm -f "$tmp"
  local tmp_mirror="${NICE_BOAT_TMP_SYNC_STATUS:-/tmp/nice_boat_sync_status.json}"
  if [ -f "$status_file" ]; then
    cp -f "$status_file" "${tmp_mirror}.tmp.$$" 2>/dev/null && chmod 0644 "${tmp_mirror}.tmp.$$" 2>/dev/null && mv -f "${tmp_mirror}.tmp.$$" "$tmp_mirror" 2>/dev/null || rm -f "${tmp_mirror}.tmp.$$" 2>/dev/null || true
  fi
}

# Regenerate docs/spec_changes.md from git log; commit+push it only when it changed and only that file.
# Doc-only commits are skipped by the generator, so this never loops. Off: <live>/spec_changes_doc.off
spec_changes_doc_tick() {
  local repo_dir="$1" live_work_dir="$2" branch="$3" doc="mini_bunshinkyoku/docs/spec_changes.md"
  [ -f "$live_work_dir/spec_changes_doc.off" ] && return 0
  [ -f "$repo_dir/mini_bunshinkyoku/scripts/spec_changes_doc.py" ] || return 0
  python3 "$repo_dir/mini_bunshinkyoku/scripts/spec_changes_doc.py" --repo "$repo_dir" --work "$live_work_dir" >/dev/null 2>&1 || return 0
  [ "$(git -C "$repo_dir" rev-parse --abbrev-ref HEAD 2>/dev/null)" = "$branch" ] || return 0
  if [ -n "$(git -C "$repo_dir" status --porcelain -- "$doc" 2>/dev/null)" ]; then
    if git -C "$repo_dir" add -- "$doc" && git -C "$repo_dir" commit -q --only -m "docs: regenerate spec_changes.md from git log (auto)" -- "$doc"; then
      git -C "$repo_dir" push -q origin "HEAD:$branch" 2>/dev/null && echo "[auto_sync] spec_changes.md regenerated and pushed" || echo "[auto_sync] spec_changes.md committed locally; push deferred"
    fi
  fi
  return 0
}

# Mode selection belongs to the existing sync process, never to a viewer or a coder.
requested_playout() {
  local requested="${MINI_PLAYOUT:-}" live_root="$1"
  if [ -z "$requested" ]; then
    requested=blood
    if [ -f "$live_root/myna.rust" ]; then requested=rust; fi
  fi
  case "$requested" in
    rust|blood) printf '%s\n' "$requested" ;;
    *) echo "[auto_sync] MINI_PLAYOUT must be rust or blood" >&2; return 1 ;;
  esac
}

playout_source_changed() {
  local mode="$1"
  local pattern="^mini_bunshinkyoku/(Cargo\.toml|build\.rs|src/|assets/)"
  if [ "$mode" = blood ]; then
    pattern="${pattern}|^mini_bunshinkyoku/myna/(src/|link/|package\.blood|build\.sh)"
  fi
  grep -E "$pattern" >/dev/null
}

# launchd reaps the job group on exit. nohup alone cannot protect the
# candidate verification. Wait only for this child after station delivery.
finish_genesis() {
  [ -n "$1" ] || return 0
  wait "$1" || echo "[auto_sync] Genesis sync failed; see engines/status.json" >&2
}

main() {
  local repo_dir="${MINI_REPO_DIR:-$HOME/Nice_boat_period_minimal}"
  local branch="${MINI_BRANCH:-minimal}"
  local live_work_dir="${MINI_LIVE_WORK_DIR:-$HOME/nukumi_mac_sozai/mini_live_work}"
  local lock_dir="/tmp/nice_boat_minimal_sync.lock"
  local status_file="$live_work_dir/auto_sync_status.json"

  export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

  if ! mkdir "$lock_dir" 2>/dev/null; then
    local holder_pid holder_ts now_ts age_s
    holder_pid="$(cat "$lock_dir/pid" 2>/dev/null || true)"
    holder_ts="$(cat "$lock_dir/ts" 2>/dev/null || true)"
    now_ts="$(date +%s)"
    age_s="unknown"
    if [ -n "$holder_ts" ] && [ "$holder_ts" -gt 0 ] 2>/dev/null; then
      age_s="$((now_ts - holder_ts))"
    fi
    if [ -n "$holder_pid" ] && ! kill -0 "$holder_pid" 2>/dev/null; then
      echo "[auto_sync] recovered stale lock from dead pid=$holder_pid (age=${age_s}s)" >&2
      rm -rf "$lock_dir" 2>/dev/null || true
      mkdir "$lock_dir" 2>/dev/null || exit 0
    elif [ -n "$(find "$lock_dir" -maxdepth 0 -mmin +15 2>/dev/null)" ]; then
      echo "[auto_sync] force-recovered lock older than 15m (pid=${holder_pid:-unknown}, age=${age_s}s)" >&2
      rm -rf "$lock_dir" 2>/dev/null || true
      mkdir "$lock_dir" 2>/dev/null || exit 0
    else
      local msg="locked by pid=${holder_pid:-unknown} age=${age_s}s"
      echo "[auto_sync] SKIPPED: $msg" >&2
      write_sync_status "$status_file" "locked" "" "" "$msg"
      exit 0
    fi
  fi
  printf "%s\n" "$$" > "$lock_dir/pid" 2>/dev/null || true
  date +%s > "$lock_dir/ts" 2>/dev/null || true
  trap 'rm -rf "'"$lock_dir"'" 2>/dev/null || true' EXIT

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
        write_sync_status "$status_file" "error" "$local_sha" "" "rebase conflict against $remote_sha"
        exit 1
      fi
      secret_check_clean "origin/$branch..HEAD"
      git push origin "$branch"
    fi
  fi

  local genesis_pid=""
  # Independent of the broadcast binary's SHA, including up-to-date ticks.
  # A changed synchronizer must pass isolated tests before it can promote code
  # from Genesis. The existing broadcast and immutable release stay available.
  if [ -f "$HOME/.local/share/nukumi-genesis/current/credit.txt" ]; then
    local genesis_gate_sha genesis_gate_stamp
    genesis_gate_sha="$(git hash-object mini_bunshinkyoku/scripts/sync_genesis.py)-$(git hash-object mini_bunshinkyoku/scripts/test_sync_genesis.py)-$(git hash-object mini_bunshinkyoku/scripts/band.cjs)-$(git hash-object mini_bunshinkyoku/scripts/voice_lab.py)-$(git hash-object mini_bunshinkyoku/scripts/test_voice_lab.py)-$(git hash-object mini_bunshinkyoku/scripts/genesis_clock_gate.py)-$(git hash-object mini_bunshinkyoku/scripts/test_genesis_clock_gate.py)"
    genesis_gate_stamp="$live_work_dir/.genesis_sync_verified"
    if [ "$(cat "$genesis_gate_stamp" 2>/dev/null || true)" != "$genesis_gate_sha" ]; then
      if (cd mini_bunshinkyoku/scripts && python3 -B -m unittest test_sync_genesis test_voice_lab test_genesis_clock_gate); then
        printf '%s\n' "$genesis_gate_sha" > "$genesis_gate_stamp.tmp.$$"
        mv -f "$genesis_gate_stamp.tmp.$$" "$genesis_gate_stamp"
      else
        echo "[auto_sync] Genesis synchronizer gate failed; previous renderer retained" >&2
        write_sync_status "$status_file" "error" "$remote_sha" "" "Genesis sync gate failed"
        exit 1
      fi
    fi
    nohup python3 -B "$repo_dir/mini_bunshinkyoku/scripts/sync_genesis.py" </dev/null >/dev/null 2>&1 &
    genesis_pid=$!
    nohup nice -n 10 python3 -B "$repo_dir/mini_bunshinkyoku/scripts/voice_lab.py" </dev/null >/dev/null 2>&1 &
    if [ -f "$HOME/.local/share/nukumi-genesis/engines/lab/plan.json" ]; then
      nohup nice -n 15 python3 -B "$repo_dir/mini_bunshinkyoku/scripts/voice_lab.py" --institute </dev/null >/dev/null 2>&1 &
    fi
  fi

  local head_sha deployed_file deployed_sha bin_path
  # The station runs Blood by default. A failed build must not silently
  # install a Rust-only station or mark the requested mode as deployed.
  local playout installed_playout mode_file
  local stage=target/staged-deploy blood_flag=--rust
  playout="$(requested_playout "$live_work_dir")" || return 1
  if [ "$playout" = blood ]; then stage=target/staged-blood; blood_flag=--blood; fi
  head_sha="$(git rev-parse HEAD)"
  bin_path="$repo_dir/mini_bunshinkyoku/target/release/mini_bunshinkyoku"
  deployed_file="$repo_dir/mini_bunshinkyoku/target/release/.deployed_sha"
  deployed_sha="$(cat "$deployed_file" 2>/dev/null || true)"

  mode_file="$(dirname "$bin_path")/.deployed_playout"
  installed_playout="$(cat "$mode_file" 2>/dev/null || echo rust)"
  if [ "$playout" = "$installed_playout" ] && [ "$deployed_sha" = "$head_sha" ] && [ -x "$bin_path" ]; then
    sync_live_assets "$repo_dir" "$live_work_dir"
    run_deryou_tick "$repo_dir" "$live_work_dir"
    spec_changes_doc_tick "$repo_dir" "$live_work_dir" "$branch"
    python3 "$repo_dir/mini_bunshinkyoku/scripts/publish_live_gist.py" --work "$live_work_dir" --repo "$repo_dir" >/dev/null 2>&1 || true
    write_sync_status "$status_file" "ok" "$head_sha" "$deployed_sha" "up-to-date"
    finish_genesis "$genesis_pid"
    exit 0
  fi

  verify_scripts "$repo_dir"
  sync_live_assets "$repo_dir" "$live_work_dir"

  local need_bin_reload=0
  local need_bridge_reload=0
  local need_manzai_reload=0
  if [ "$installed_playout" != "$playout" ] || [ -z "$deployed_sha" ] || [ ! -x "$bin_path" ] || ! git cat-file -e "${deployed_sha}^{commit}" 2>/dev/null; then
    need_bin_reload=1
  else
    local changed
    changed="$(git diff --name-only "$deployed_sha" "$head_sha" || true)"
    if printf "%s\n" "$changed" | playout_source_changed "$playout"; then
      need_bin_reload=1
    fi
    if printf "%s\n" "$changed" | grep -q "^mini_bunshinkyoku/scripts/yt_now_bridge\.py$"; then
      need_bridge_reload=1
    fi
    if printf "%s\n" "$changed" | grep -qE "^mini_bunshinkyoku/scripts/(manzai_.*|coop_.*|mc_brain|quark_chronicle|simmer_governor)\.py$"; then
      need_manzai_reload=1
    fi
    # 2026-12-17: manzai_loop が import している Python（measured_slots.py など）が変わっても再起動する。
    # 対象は manzai_loop.py から辿れるローカル import の閉包（AST）。名前の手書き一覧は使わない。
    # 止めるには <work>/auto_sync_import_reload.off を置く。
    if [ "$need_manzai_reload" = "0" ] && [ ! -e "$live_work_dir/auto_sync_import_reload.off" ]; then
      local imported
      imported="$(python3 - "$repo_dir/mini_bunshinkyoku/scripts" <<'PYIMP' 2>/dev/null || true
import ast, sys
from pathlib import Path
root = Path(sys.argv[1])
seen, stack = set(), ["manzai_loop"]
while stack:
    m = stack.pop()
    if m in seen:
        continue
    f = root / (m + ".py")
    if not f.exists():
        continue
    seen.add(m)
    try:
        tree = ast.parse(f.read_text(encoding="utf-8"))
    except (SyntaxError, OSError):
        continue
    for n in ast.walk(tree):
        if isinstance(n, ast.Import):
            for a in n.names:
                stack.append(a.name.split(".")[0])
        elif isinstance(n, ast.ImportFrom) and n.module and n.level == 0:
            stack.append(n.module.split(".")[0])
            for a in n.names:
                stack.append(a.name)
for m in sorted(seen):
    print("mini_bunshinkyoku/scripts/%s.py" % m)
PYIMP
)"
      if [ -n "$imported" ] && printf "%s\n" "$changed" | grep -qxF -f <(printf "%s\n" "$imported"); then
        need_manzai_reload=1
        echo "[auto_sync] changed file is imported by manzai_loop; reloading manzai_loop"
      fi
    fi
  fi

  if [ "$need_bridge_reload" = "1" ]; then
    pkill -TERM -f "scripts/yt_now_bridge.py" 2>/dev/null || true
    echo "[auto_sync] signaled yt_now_bridge.py for reload"
  fi

  if [ "$need_manzai_reload" = "1" ]; then
    reload_manzai_loop "$repo_dir" "$live_work_dir"
  fi

  local build_ok=1
  local used_remote_build=0
  if [ "$need_bin_reload" = "1" ]; then
    if build_release_on_remote "$branch" "$head_sha" "$bin_path" "$playout"; then
      used_remote_build=1
      reload_running_mini "$bin_path"
      release_lost_manzai_lines "$live_work_dir"
      echo "[auto_sync] remote-built on ${MINI_REMOTE_BUILDER:-m6-builder} and hot-reloaded binary ($head_sha)"
    elif (
      cd "$repo_dir/mini_bunshinkyoku"
      cargo test --quiet --lib 'summit::neon::' -- --test-threads=1 &&
      python3 scripts/build_stamp_contract.py build "$head_sha" --target-dir "$stage" $blood_flag &&
      python3 scripts/build_stamp_contract.py install "$head_sha" "$stage/release" target/release $blood_flag
    ); then
      rm -f "$repo_dir/mini_bunshinkyoku/Cargo.lock"
      reload_running_mini "$bin_path"
      release_lost_manzai_lines "$live_work_dir"
      echo "[auto_sync] built locally and hot-reloaded binary ($head_sha)"
    else
      rm -f "$repo_dir/mini_bunshinkyoku/Cargo.lock"
      build_ok=0
      echo "[auto_sync] build or Neon contract failed at $head_sha: running binary stays on ${deployed_sha:-none}" >&2
    fi
  else
    echo "[auto_sync] synced data/scripts live with zero stream restart ($head_sha)"
  fi

  if [ "$build_ok" = "1" ]; then
    mkdir -p "$(dirname "$deployed_file")"
    if [ "$installed_playout" != "$playout" ] || [ "$playout" = blood ]; then
      printf "%s\n" "$playout" > "$mode_file.tmp.$$"
      mv -f "$mode_file.tmp.$$" "$mode_file"
    fi
    printf "%s\n" "$head_sha" > "$deployed_file"
    write_sync_status "$status_file" "ok" "$head_sha" "$head_sha" "deployed"
  else
    write_sync_status "$status_file" "error" "$head_sha" "$deployed_sha" "build or Neon contract failed at $head_sha"
  fi
  run_deryou_tick "$repo_dir" "$live_work_dir"
  spec_changes_doc_tick "$repo_dir" "$live_work_dir" "$branch"
  python3 "$repo_dir/mini_bunshinkyoku/scripts/publish_live_gist.py" --work "$live_work_dir" --repo "$repo_dir" >/dev/null 2>&1 || true

  finish_genesis "$genesis_pid"
  # Release the sync lock right after the live swap so post-swap cargo tests
  # never block the next auto-sync cycle (which used to stall up to 15 min).
  rm -rf "$lock_dir" 2>/dev/null || true

  # Tests are logged after the swap in the background so a slow or failing run
  # cannot block the next sync cycle.
  if [ "$used_remote_build" = "1" ]; then
    (log_remote_cargo_tests || log_cargo_tests "$repo_dir" || echo "[auto_sync] *** TESTS FAILED: could not run the test logger ***" >&2) &
  else
    (log_cargo_tests "$repo_dir" || echo "[auto_sync] *** TESTS FAILED: could not run the test logger ***" >&2) &
  fi

  if [ "$build_ok" != "1" ]; then
    exit 1
  fi
}

# After a binary swap the old process takes the manzai lines it already pulled from
# manzai_spool/ with it. manzai_loop.py keeps waiting for their acks (its 60 s
# --air-timeout) and writes nothing new, which was most of the ~36 s dead air after
# every Rust deploy. Right after the old process is gone, ack those lost seqs as
# "dropped" (reason "restart_lost") so the next line is ready before the new one starts.
# A seq counts as lost when manzai_loop wrote it in the last 120 s, its spool file is
# gone and it has no aired/dropped/skipped ack. Never fails the sync.
release_lost_manzai_lines() {
  local live_work_dir="$1"
  python3 - "$live_work_dir" <<'PY' || true
import json, os, sys, time

work = sys.argv[1]
ack_path = os.path.join(work, "manzai_ack.jsonl")
log_path = os.path.join(work, "manzai_loop.log.jsonl")
spool = os.path.join(work, "manzai_spool")
now_ms = int(time.time() * 1000)
max_age_ms = 120_000


def tail_lines(path, nbytes=262144):
    try:
        with open(path, "rb") as f:
            f.seek(0, 2)
            size = f.tell()
            f.seek(max(0, size - nbytes))
            data = f.read()
    except OSError:
        return []
    return data.decode("utf-8", "replace").splitlines()


written = set()
for ln in tail_lines(log_path):
    try:
        e = json.loads(ln)
    except ValueError:
        continue
    seq, ts = e.get("seq"), e.get("ts_ms")
    if e.get("ev") in ("line", "mc", "house_band") and isinstance(seq, int) and seq > 0 \
            and isinstance(ts, (int, float)) and now_ms - ts <= max_age_ms:
        written.add(seq)

terminal, queued = set(), set()
for ln in tail_lines(ack_path):
    try:
        a = json.loads(ln)
        seq = int(a.get("seq") or 0)
    except (ValueError, TypeError):
        continue
    st = a.get("status")
    if st in ("aired", "dropped", "skipped"):
        terminal.add(seq)
    elif st == "queued" and now_ms - int(a.get("ts_ms") or 0) <= max_age_ms:
        queued.add(seq)

in_spool = set()
try:
    for name in os.listdir(spool):
        if name.endswith(".json"):
            try:
                in_spool.add(int(name[:-5]))
            except ValueError:
                pass
except OSError:
    pass

lost = sorted((written | queued) - terminal - in_spool - {0})
if lost:
    with open(ack_path, "a", encoding="utf-8") as f:
        for seq in lost:
            f.write(json.dumps({"seq": seq, "status": "dropped", "reason": "restart_lost",
                                "ts_ms": now_ms, "aired_ts_ms": 0, "dur_ms": 0},
                               separators=(",", ":")) + "\n")
print("[auto_sync] released %d manzai line(s) the old binary took with it (restart_lost): %s"
      % (len(lost), ",".join(str(s) for s in lost)))
PY
}


# Safely reloads running manzai_loop.py when manzai_*.py or coop_*.py changed,
# without touching mini_bunshinkyoku or live streams.
# Only signals manzai_loop.py if it is supervised by kantoku_mini.py (avoiding
# launchd StartInterval killing freshly-spawned background children on exit).
reload_manzai_loop() {
  local repo_dir="$1"
  local crate_dir="$repo_dir/mini_bunshinkyoku"
  local mpid kpid ppid
  mpid="$(pgrep -f "scripts/manzai_loop.py" | head -n 1 || true)"
  kpid="$(pgrep -f "kantoku_mini.py" | head -n 1 || true)"
  if [ -z "$mpid" ]; then
    return 0
  fi
  if ! (
    cd "$crate_dir/scripts"
    python3 -m py_compile manzai_*.py coop_*.py mc_brain.py quark_chronicle.py simmer_governor.py
  ); then
    echo "[auto_sync] manzai/coop syntax check failed; keeping running manzai_loop.py" >&2
    return 0
  fi
  ppid="$(ps -o ppid= -p "$mpid" 2>/dev/null | tr -d ' ' || true)"
  if [ -n "$kpid" ] && [ "$ppid" = "$kpid" ]; then
    kill -TERM "$mpid" 2>/dev/null || true
    echo "[auto_sync] signaled supervised manzai_loop.py ($mpid) for reload"
  else
    echo "[auto_sync] manzai_loop.py ($mpid) is not supervised by kantoku_mini.py; skipping auto-kill to avoid launchd reap"
  fi
}

# Builds the release binary on a faster Apple Silicon Mac over SSH (default: m6-builder)
# and copies the resulting binary back atomically so the broadcast Mac stays CPU-free.
# Returns non-zero on any failure so the caller cleanly falls back to local cargo build.
build_release_on_remote() {
  local branch="$1"
  local head_sha="$2"
  local bin_path="$3"
  local remote="${MINI_REMOTE_BUILDER:-m6-builder}"
  local remote_repo="${MINI_REMOTE_REPO:-~/Nice_boat_period_minimal}"
  local dep_target="${MINI_MACOSX_DEPLOYMENT_TARGET:-15.0}"

  if [ -z "$remote" ] || [ "$remote" = "off" ] || [ "$remote" = "none" ]; then
    return 1
  fi
  if ! command -v ssh >/dev/null 2>&1 || ! command -v scp >/dev/null 2>&1; then
    return 1
  fi

  local extra_build=--rust binary_dir=target/release sidecar_dir=target/release blood_flag=--rust
  if [ "${4:-rust}" = blood ]; then
    extra_build="--blood --target-dir target/staged-blood"
    binary_dir=target/staged-blood/myna
    sidecar_dir=target/staged-blood/release
    blood_flag=--blood
  fi
  local tmp_bin="${bin_path}.new"
  mkdir -p "$(dirname "$bin_path")"
  rm -f "$tmp_bin"

  if ! ssh -o BatchMode=yes -o ConnectTimeout=5 "$remote" \
    "set -euo pipefail; export PATH=\"\$HOME/.cargo/bin:\$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin\"; export MACOSX_DEPLOYMENT_TARGET='$dep_target'; cd $remote_repo; git fetch --quiet origin '+refs/heads/$branch:refs/remotes/origin/$branch'; git checkout --quiet --detach '$head_sha'; cd mini_bunshinkyoku; cargo test --quiet --lib 'summit::neon::' -- --test-threads=1; python3 scripts/build_stamp_contract.py build '$head_sha' $extra_build; rm -f Cargo.lock"; then
    echo "[auto_sync] remote build on $remote failed; falling back to local build" >&2
    return 1
  fi

  if ! scp -q -o BatchMode=yes -o ConnectTimeout=5 \
    "$remote:$remote_repo/mini_bunshinkyoku/$binary_dir/mini_bunshinkyoku" "$tmp_bin"; then
    rm -f "$tmp_bin"
    echo "[auto_sync] scp from $remote failed; falling back to local build" >&2
    return 1
  fi
  chmod +x "$tmp_bin"

  if ! "$tmp_bin" --help >/dev/null 2>&1; then
    rm -f "$tmp_bin"
    echo "[auto_sync] remote binary failed --help sanity check on this Mac; falling back to local build" >&2
    return 1
  fi

  if ! python3 "$(dirname "$bin_path")/../../scripts/build_stamp_contract.py" check "$head_sha" "$tmp_bin" $blood_flag; then
    rm -f "$tmp_bin"
    echo "[auto_sync] remote build stamp mismatch; refusing candidate" >&2
    return 1
  fi
  mv -f "$tmp_bin" "$bin_path"

  local sidecar tmp_sc
  for sidecar in yosouya_kouzu mimi_kansa; do
    tmp_sc="$(dirname "$bin_path")/${sidecar}.new"
    if scp -q -o BatchMode=yes -o ConnectTimeout=5 \
      "$remote:$remote_repo/mini_bunshinkyoku/$sidecar_dir/$sidecar" "$tmp_sc" 2>/dev/null; then
      chmod +x "$tmp_sc"
      mv -f "$tmp_sc" "$(dirname "$bin_path")/$sidecar"
    else
      rm -f "$tmp_sc"
    fi
  done
  return 0
}

# Runs `cargo test --release` on the remote builder so post-swap test logging also keeps M1 CPU free.
log_remote_cargo_tests() {
  local remote="${MINI_REMOTE_BUILDER:-m6-builder}"
  local remote_repo="${MINI_REMOTE_REPO:-~/Nice_boat_period_minimal}"
  local dep_target="${MINI_MACOSX_DEPLOYMENT_TARGET:-15.0}"
  local limit="${MINI_CARGO_TEST_TIMEOUT_SECS:-600}"
  case "$limit" in
    ''|*[!0-9]*) limit=600 ;;
  esac
  if [ -z "$remote" ] || [ "$remote" = "off" ] || [ "$remote" = "none" ]; then
    return 1
  fi
  local log
  log="$(mktemp "${TMPDIR:-/tmp}/auto_sync_remote_test.XXXXXX")" || return 1
  local rc=0
  if ssh -o BatchMode=yes -o ConnectTimeout=5 "$remote" \
    "set -euo pipefail; export PATH=\"\$HOME/.cargo/bin:\$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin\"; export MACOSX_DEPLOYMENT_TARGET='$dep_target'; cd $remote_repo/mini_bunshinkyoku; cargo test --release --quiet; rm -f Cargo.lock" >"$log" 2>&1; then
    rc=0
  else
    rc=$?
  fi
  report_cargo_test_log "$log" "$rc" "0" "$limit" || true
  rm -f "$log"
  return 0
}

# Runs `cargo test` and prints a single result line. The raw log is deleted and
# never echoed, so a test that prints a key cannot land in the sync log.
# A non-zero test result does not change the binary that was just swapped in.
log_cargo_tests() {
  local repo_dir="$1"
  local limit="${MINI_CARGO_TEST_TIMEOUT_SECS:-600}"
  case "$limit" in
    ''|*[!0-9]*) limit=600 ;;
  esac
  local log status_file
  log="$(mktemp "${TMPDIR:-/tmp}/auto_sync_cargo_test.XXXXXX")" || {
    echo "[auto_sync] *** TESTS FAILED: could not run the test logger ***" >&2
    return 0
  }
  status_file="${log}.status"
  python3 - "$repo_dir" "$limit" "$log" "$status_file" <<'PY'
import os, signal, subprocess, sys

repo_dir, limit, log_path, status_path = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
crate = os.path.join(repo_dir, "mini_bunshinkyoku")
cmd = ["cargo", "test", "--release", "--quiet"]
timed_out = False
rc = 1
try:
    with open(log_path, "w", encoding="utf-8", errors="replace") as log:
        proc = subprocess.Popen(
            cmd,
            cwd=crate,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )
    try:
        rc = proc.wait(timeout=limit)
    except subprocess.TimeoutExpired:
        timed_out = True
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except OSError:
            pass
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            proc.wait()
        rc = 124
except Exception:
    rc = 1
    timed_out = False
try:
    with open(status_path, "w", encoding="utf-8") as fh:
        fh.write("%s %s\n" % (rc, 1 if timed_out else 0))
except OSError:
    pass
sys.exit(0)
PY
  local rc=1
  local timed_out=0
  if [ -f "$status_file" ]; then
    read -r rc timed_out < "$status_file" || true
  fi
  report_cargo_test_log "$log" "${rc:-1}" "${timed_out:-0}" "$limit" || true
  rm -f "$log" "$status_file" "$repo_dir/mini_bunshinkyoku/Cargo.lock"
  return 0
}

report_cargo_test_log() {
  python3 - "$1" "$2" "$3" "$4" <<'PY'
import re, sys

log_path, rc_text, timed_text, limit_text = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
try:
    rc = int(rc_text)
except ValueError:
    rc = 1
timed_out = timed_text.strip() == "1"
try:
    limit = int(limit_text)
except ValueError:
    limit = 0
try:
    with open(log_path, "r", encoding="utf-8", errors="replace") as fh:
        text = fh.read()
except OSError:
    text = ""
text = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", text)
names = re.findall(r"(?m)^test\s+(.+?)\s+\.\.\.\s+FAILED\s*$", text)
if not names:
    block = re.search(r"(?ms)^failures:\n(.*?)(?:\n\n|\ntest result:)", text)
    if block:
        names = [ln.strip() for ln in block.group(1).splitlines() if ln.strip()]
seen = []
for name in names:
    if name not in seen:
        seen.append(name)
if rc == 0 and not timed_out:
    print("[auto_sync] cargo test passed")
    sys.exit(0)
bits = []
if seen:
    bits.append(", ".join(seen))
if timed_out:
    bits.append("timed out after %ss" % limit)
if not bits:
    if "could not compile" in text:
        bits.append("compile failed before any test ran")
    else:
        bits.append("no test name in output")
print("[auto_sync] *** TESTS FAILED: %s ***" % "; ".join(bits), file=sys.stderr)
sys.exit(0)
PY
}

self_test_cargo_report() {
  local dir fake repo out
  dir="$(mktemp -d "${TMPDIR:-/tmp}/auto_sync_self.XXXXXX")" || return 1
  fake="$dir/bin"
  repo="$dir/repo"
  out="$dir/out"
  mkdir -p "$fake" "$repo/mini_bunshinkyoku"
  (
    unset MINI_PLAYOUT
    test "$(requested_playout "$repo")" = blood
    test "$(MINI_PLAYOUT=rust requested_playout "$repo")" = rust
    touch "$repo/myna.rust"
    test "$(requested_playout "$repo")" = rust
    test "$(MINI_PLAYOUT=blood requested_playout "$repo")" = blood
    if MINI_PLAYOUT=nope requested_playout "$repo" 2>/dev/null; then exit 1; fi
    printf "%s\n" mini_bunshinkyoku/myna/src/learn.blood | playout_source_changed blood
    printf "%s\n" mini_bunshinkyoku/src/air.rs | playout_source_changed rust
    if printf "%s\n" mini_bunshinkyoku/myna/link/broadcast.blood.in | playout_source_changed rust; then exit 1; fi
    if printf "%s\n" mini_bunshinkyoku/myna/README.md | playout_source_changed blood; then exit 1; fi
  )
  cat > "$fake/cargo" <<'EOF'
#!/bin/sh
mode="${FAKE_CARGO_MODE:-fail}"
if [ "$mode" = "pass" ]; then
  echo "test stage::tests::alpha ... ok"
  echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s"
  exit 0
fi
if [ "$mode" = "hang" ]; then
  echo "test stage::tests::slow_one ... FAILED"
  sleep 30
  exit 1
fi
if [ "$mode" = "compile" ]; then
  echo "error: could not compile \`demo_program\` (lib test) due to 1 previous error"
  exit 101
fi
echo "test stage::tests::camera_zooms_in_and_out_on_the_same_viewfinder_as_the_pan ... FAILED"
echo "test stage::tests::beta ... FAILED"
echo "note stream-key-placeholder must not be printed"
exit 101
EOF
  chmod +x "$fake/cargo"
  PATH="$fake:$PATH" FAKE_CARGO_MODE=fail log_cargo_tests "$repo" >"$out" 2>&1 || true
  if [ "$(wc -l < "$out" | tr -d ' ')" != "1" ]; then
    echo "[auto_sync] self-test: failure report was not one line" >&2
    rm -rf "$dir"
    return 1
  fi
  if ! grep -q 'TESTS FAILED' "$out"; then
    echo "[auto_sync] self-test: missing prominent failure line" >&2
    rm -rf "$dir"
    return 1
  fi
  if ! grep -q 'camera_zooms_in_and_out_on_the_same_viewfinder_as_the_pan' "$out"; then
    echo "[auto_sync] self-test: missing zoom test name" >&2
    rm -rf "$dir"
    return 1
  fi
  if ! grep -q 'stage::tests::beta' "$out"; then
    echo "[auto_sync] self-test: missing second test name" >&2
    rm -rf "$dir"
    return 1
  fi
  if grep -q 'stream-key-placeholder' "$out"; then
    echo "[auto_sync] self-test: raw test log was printed" >&2
    rm -rf "$dir"
    return 1
  fi
  PATH="$fake:$PATH" FAKE_CARGO_MODE=pass log_cargo_tests "$repo" >"$out" 2>&1 || true
  if ! grep -q 'cargo test passed' "$out" || grep -q 'TESTS FAILED' "$out"; then
    echo "[auto_sync] self-test: pass was not logged cleanly" >&2
    rm -rf "$dir"
    return 1
  fi
  PATH="$fake:$PATH" FAKE_CARGO_MODE=compile log_cargo_tests "$repo" >"$out" 2>&1 || true
  if ! grep -q 'compile failed before any test ran' "$out"; then
    echo "[auto_sync] self-test: compile failure was not named" >&2
    rm -rf "$dir"
    return 1
  fi
  if grep -q 'demo_program' "$out"; then
    echo "[auto_sync] self-test: compile log was printed" >&2
    rm -rf "$dir"
    return 1
  fi
  PATH="$fake:$PATH" FAKE_CARGO_MODE=hang MINI_CARGO_TEST_TIMEOUT_SECS=2 log_cargo_tests "$repo" >"$out" 2>&1 || true
  if [ "$(wc -l < "$out" | tr -d ' ')" != "1" ]; then
    echo "[auto_sync] self-test: timeout report was not one line" >&2
    rm -rf "$dir"
    return 1
  fi
  if ! grep -q 'slow_one' "$out" || ! grep -q 'timed out after 2s' "$out"; then
    echo "[auto_sync] self-test: timeout line incomplete" >&2
    rm -rf "$dir"
    return 1
  fi
  rm -rf "$dir"
  echo "[auto_sync] self-test passed"
}

verify_scripts() {
  local repo_dir="$1"
  (
    cd "$repo_dir/mini_bunshinkyoku"
    python3 -B -m unittest discover -s scripts -p test_build_stamp_contract.py >/dev/null || return 1
    python3 -B -m unittest discover -s scripts -p test_unicode_contract.py >/dev/null || return 1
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
  [ -f "$live_work_dir/air_log.jsonl" ] || return 0
  [ ! -f "$live_work_dir/DERYOU_OFF" ] || return 0
  # デ量はチャランポラン経由の長い独演だけ。批評（deryou_kritik.py）は積まない。
  # 台本は配信プロセスの --shelf-dir へ置く。work/shelf には置かない。
  local scripts="$repo_dir/mini_bunshinkyoku/scripts"
  local shelf=""
  shelf="$(python3 -c '
import os, sys
sys.path.insert(0, sys.argv[1])
from deryou_interview import resolve_live_shelf
print(resolve_live_shelf(sys.argv[2], os.environ.get("MINI_SHELF_DIR", "")))
' "$scripts" "$live_work_dir" || true)"
  if [ -z "$shelf" ]; then
    shelf="$live_work_dir/shelf"
  fi
  python3 "$scripts/deryou_interview.py" --work "$live_work_dir" --shelf-dir "$shelf" || true
  # 番組タブへはインタビューが「済」で書く。ここは本数を見るだけで、ごーは積まない。
  python3 "$scripts/deryou_bangumi.py" || true
}

sync_live_assets() {
  local repo_dir="$1"
  local live_work_dir="$2"
  [ -d "$live_work_dir" ] || return 0

  # 1. Sync voices.json (prefer repo work/voices.json ONLY if committed in git, else voices.json.example;
  #    also migrate untracked repo work/voices.json if it still holds the legacy v0.1.3 kawaii template)
  local repo_voices="$repo_dir/mini_bunshinkyoku/work/voices.json"
  local ex_voices="$repo_dir/mini_bunshinkyoku/work/voices.json.example"
  local src_voices="$ex_voices"
  if git -C "$repo_dir" ls-files --error-unmatch mini_bunshinkyoku/work/voices.json >/dev/null 2>&1 && [ -f "$repo_voices" ]; then
    src_voices="$repo_voices"
  elif [ -f "$repo_voices" ] && [ -f "$ex_voices" ] && grep -q '"rdBase"[[:space:]]*:[[:space:]]*1\.40' "$repo_voices" && grep -q '"aspMid"[[:space:]]*:[[:space:]]*0\.178' "$repo_voices"; then
    cp -f "$ex_voices" "$repo_voices.tmp"
    mv -f "$repo_voices.tmp" "$repo_voices"
    echo "[auto_sync] migrated untracked $repo_voices from legacy kawaii template to clear"
  fi
  if [ -f "$src_voices" ] && ! cmp -s "$src_voices" "$live_work_dir/voices.json" 2>/dev/null; then
    cp -f "$src_voices" "$live_work_dir/voices.json.tmp"
    mv -f "$live_work_dir/voices.json.tmp" "$live_work_dir/voices.json"
    echo "[auto_sync] updated $live_work_dir/voices.json"
  fi

  # The public TTS commentary is independent of the runtime MC diffs.
  # Publish only curated lines and a Git short id, never raw logs or subjects.
  local notes="$repo_dir/mini_bunshinkyoku/work/tts_live.jsonl"
  local feed="$live_work_dir/tts_live.jsonl"
  if [ -f "$notes" ] && [ "$notes" != "$feed" ] && ! cmp -s "$notes" "$feed" 2>/dev/null; then
    (cp -f "$notes" "$feed.tmp" && mv -f "$feed.tmp" "$feed") || echo "[auto_sync] TTS notes unavailable" >&2
  fi
  local tts_rev
  tts_rev="$(git -C "$repo_dir" log -1 --format=%h -- mini_bunshinkyoku/src/kuda/ 2>/dev/null || true)"
  if [[ "$tts_rev" =~ ^[0-9a-f]{7,12}$ ]] && [ "$tts_rev" != "$(cat "$live_work_dir/tts_rev" 2>/dev/null || true)" ]; then
    (printf '%s\n' "$tts_rev" > "$live_work_dir/tts_rev.tmp" && mv -f "$live_work_dir/tts_rev.tmp" "$live_work_dir/tts_rev") || echo "[auto_sync] TTS revision unavailable" >&2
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
import os, shutil, signal, subprocess, sys, time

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

def _alive(p: int) -> bool:
    try:
        os.kill(p, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True

tracked = set()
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

    # Snapshot children (including ffmpeg) BEFORE signaling parent so reparenting cannot hide survivors
    children = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True)
    for cline in children.stdout.splitlines():
        cs = cline.strip()
        if cs.isdigit():
            cpid = int(cs)
            tracked.add(cpid)
            try:
                os.kill(cpid, signal.SIGTERM)
            except Exception:
                pass
    tracked.add(pid)
    try:
        os.kill(pid, signal.SIGTERM)
    except Exception:
        pass

if tracked:
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        survivors = [p for p in tracked if _alive(p)]
        if not survivors:
            break
        time.sleep(0.2)
    for p in [p for p in tracked if _alive(p)]:
        try:
            os.kill(p, signal.SIGKILL)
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

if [ "${1:-}" = "--self-test" ]; then
  self_test_cargo_report
  exit $?
fi

main "$@"
