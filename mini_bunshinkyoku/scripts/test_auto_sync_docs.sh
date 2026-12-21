#!/usr/bin/env bash
set -eu
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
d="$(mktemp -d)"
trap 'rm -rf "$d"' EXIT
git init -q --bare "$d/remote"
git init -q -b minimal "$d/repo"
cd "$d/repo"
git config user.name test
git config user.email test@example.com
mkdir -p mini_bunshinkyoku/{scripts,docs} "$d/work"
cp "$script_dir/spec_changes_doc.py" mini_bunshinkyoku/scripts/
echo old >mini_bunshinkyoku/docs/spec_changes.md
echo source >a.txt
git add . && git commit -qm base
git remote add origin "$d/remote"
git push -q -u origin minimal
source <(sed '$d' "$script_dir/auto_sync_minimal.sh")
local_sha="$(git rev-parse HEAD)"
echo dirty >>a.txt
if tracked_tree_clean; then exit 31; fi
git add a.txt
if tracked_tree_clean; then exit 32; fi
git restore --staged --worktree a.txt
tracked_tree_clean

printf '#!/bin/sh\nexit 1\n' >"$d/remote/hooks/pre-receive"
chmod +x "$d/remote/hooks/pre-receive"
spec_changes_doc_tick "$PWD" "$d/work" minimal
test "$(git rev-parse HEAD)" = "$local_sha"
test "$(git --git-dir="$d/remote" rev-parse refs/heads/minimal)" = "$local_sha"
test -z "$(git status --porcelain)"

rm "$d/remote/hooks/pre-receive"
spec_changes_doc_tick "$PWD" "$d/work" minimal
test "$(git rev-parse HEAD)" = "$local_sha"
test -z "$(git status --porcelain)"
test "$(git --git-dir="$d/remote" diff --name-only "$local_sha" refs/heads/minimal)" = mini_bunshinkyoku/docs/spec_changes.md
git fetch -q origin
git merge -q --ff-only origin/minimal
test -z "$(git status --porcelain)"
echo "auto_sync docs isolation: PASS"
