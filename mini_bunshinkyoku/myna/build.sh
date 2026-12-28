#!/usr/bin/env bash
# Build one Blood executable in a new, separate location. Never modify the live binary.
set -euo pipefail
cd "$(dirname "$0")/.."
base=$PWD
# Launch agents may not inherit an interactive PATH. The build Mac can
# be newer than the playout Mac, so avoid instructions specific to its CPU.
if ! command -v blood >/dev/null && [[ -x "${HOME:-}/.blood/bin/blood" ]]; then
  export PATH="$HOME/.blood/bin:$PATH"
fi
export BLOOD_CPU=generic
command -v clang >/dev/null || { echo "Missing build tool: clang" >&2; exit 1; }
target=${1:-}
set --
sub=
if [[ -n "$target" ]]; then
  case "$target" in
    aarch64-apple-darwin|x86_64-unknown-linux-gnu) ;;
    *) echo 'Unsupported cross target' >&2; exit 2 ;;
  esac
  set -- --target "$target"
  sub=$target/
fi
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$base/target"}
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR=$(cd "$CARGO_TARGET_DIR" && pwd)
dest="$CARGO_TARGET_DIR/myna/${sub%/}"
mkdir -p "$dest"
stage=$(mktemp -d "$CARGO_TARGET_DIR/myna/link.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
# Use the tools already installed when possible. On managed Apple Silicon
# builders, keep the pinned compiler local to this single staged build.
case "$(blood --version 2>/dev/null || true)" in
  "blood 0.0.23 "*) ;;
  *)
    if [[ "$(uname -s)-$(uname -m)" != Darwin-arm64 ]]; then
      echo "Blood 0.0.23 required" >&2
      exit 1
    fi
    (
      cd "$stage"
      curl --proto '=https' --proto-redir '=https' --connect-timeout 10 --max-time 150 \
        -fsSL -o compiler.tgz https://github.com/anomalyco/blood/releases/download/v0.0.23/blood-0.0.23-macos-arm64.tar.gz
      echo "f211878a859e2c230a952092a10b07979783afc18d68ab321f4ea927c3e34355  compiler.tgz" | shasum -a 256 -c -
      mkdir compiler
      tar -xzf compiler.tgz -C compiler
      ./compiler/blood --version | grep -F 'blood 0.0.23 '
    )
    export PATH="$stage/compiler:$PATH"
    ;;
esac
(cd myna && blood check)
cargo build --release --example myna_studio "$@"
mkdir "$stage/src" "$stage/host"
cp "$base"/myna/src/*.blood "$stage/src"
cp "$base/myna/link/package.blood.in" "$stage/package.blood"
cp "$base/myna/link/broadcast.blood.in" "$stage/src/broadcast.blood"
cp "$CARGO_TARGET_DIR/${sub}release/examples/libmyna_studio.a" "$stage/host/"
(
  cd "$stage"
  blood build --release "$@" -o "$stage/mini_bunshinkyoku"
  if [[ -z "$target" ]]; then
    ./mini_bunshinkyoku --probe | grep -Fx 'MYNA/1 1280x720@30 rgb24 s16le/24000/1'
    if git -C "$base" rev-parse --verify HEAD >/dev/null 2>&1; then
      python3 -B "$base/scripts/build_stamp_contract.py" check "$(git -C "$base" rev-parse HEAD)" "$stage/mini_bunshinkyoku" --blood
    else
      ./mini_bunshinkyoku --build-stamp
    fi
  fi
)
mv "$stage/mini_bunshinkyoku" "$dest/mini_bunshinkyoku"
printf 'Built %s\n' "$dest/mini_bunshinkyoku"
