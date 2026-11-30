#!/usr/bin/env bash
set -euo pipefail

# Mac quickstart & 3-point live smoke test for Nice_boat_period
# Usage:
#   ./scripts/mac_quickstart.sh
# Optional env overrides:
#   LLM_URL=http://192.168.50.185:8090/v1/chat/completions
#   VOICEVOX_URL=http://127.0.0.1:50021
#   OBS_HOST=127.0.0.1 OBS_PORT=4455 OBS_PASSWORD=""
#   OVERLAY_PORT=8765

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

LLM_URL="${LLM_URL:-http://192.168.50.185:8090/v1/chat/completions}"
VOICEVOX_URL="${VOICEVOX_URL:-http://127.0.0.1:50021}"
OBS_HOST="${OBS_HOST:-127.0.0.1}"
OBS_PORT="${OBS_PORT:-4455}"
OBS_PASSWORD="${OBS_PASSWORD:-}"
OVERLAY_PORT="${OVERLAY_PORT:-18765}"
SUB_JSON="${SUB_JSON:-/tmp/nice_boat_sub.json}"

echo "== 1/3 Build release binary =="
cargo build --release
BIN="$ROOT_DIR/target/release/nice_boat_period"

OBS_ARGS=(--obs-host "$OBS_HOST" --obs-port "$OBS_PORT")
if [ -n "$OBS_PASSWORD" ]; then
  OBS_ARGS+=(--obs-password "$OBS_PASSWORD")
fi

echo "== 2/3 Doctor 3-point check (LLM / VOICEVOX / OBS v5) =="
"$BIN" --doctor \
  --llm-url "$LLM_URL" \
  --voicevox-url "$VOICEVOX_URL" \
  "${OBS_ARGS[@]}"

echo "== 3/3 Single-cycle live smoke (--air --once) =="
echo "OBS Browser Source URL: http://127.0.0.1:${OVERLAY_PORT}/"
"$BIN" --air --once \
  --llm-url "$LLM_URL" \
  --voicevox-url "$VOICEVOX_URL" \
  "${OBS_ARGS[@]}" \
  --overlay-port "$OVERLAY_PORT" \
  --subtitle-json "$SUB_JSON"
