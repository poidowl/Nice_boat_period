#!/usr/bin/env bash
# One-time macOS installer: runs auto_sync_minimal.sh every 3 minutes via launchd,
# so commits merged into origin/minimal reach the running broadcast without touching the Mac.
#
# Usage:
#   ./install_auto_sync_mac.sh            install (or reinstall) and start
#   ./install_auto_sync_mac.sh --print    print the generated plist, change nothing
#   ./install_auto_sync_mac.sh --uninstall

set -euo pipefail

LABEL="com.nice-boat.minimal-sync"
INTERVAL_SEC="${MINI_SYNC_INTERVAL_SEC:-180}"
REPO_DIR="${MINI_REPO_DIR:-$HOME/Nice_boat_period_minimal}"
BRANCH="${MINI_BRANCH:-minimal}"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
LOG="/tmp/nice_boat_minimal_sync.log"
SCRIPT="$REPO_DIR/mini_bunshinkyoku/scripts/auto_sync_minimal.sh"

render_plist() {
  cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>$LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>$SCRIPT</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>MINI_REPO_DIR</key>
    <string>$REPO_DIR</string>
    <key>MINI_BRANCH</key>
    <string>$BRANCH</string>
  </dict>
  <key>StartInterval</key>
  <integer>$INTERVAL_SEC</integer>
  <key>RunAtLoad</key>
  <true/>
  <key>StandardOutPath</key>
  <string>$LOG</string>
  <key>StandardErrorPath</key>
  <string>$LOG</string>
</dict>
</plist>
EOF
}

case "${1:-}" in
  --print)
    render_plist
    exit 0
    ;;
  --uninstall)
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    rm -f "$PLIST"
    echo "[install] removed $LABEL"
    exit 0
    ;;
  "")
    ;;
  *)
    echo "unknown option: $1" >&2
    exit 2
    ;;
esac

if [ ! -f "$SCRIPT" ]; then
  echo "[install] $SCRIPT not found. Set MINI_REPO_DIR to your minimal checkout." >&2
  exit 1
fi

mkdir -p "$(dirname "$PLIST")"
render_plist > "$PLIST"

launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$PLIST"
echo "[install] $LABEL loaded: every ${INTERVAL_SEC}s, repo=$REPO_DIR branch=$BRANCH log=$LOG"
