#!/usr/bin/env bash
set -euo pipefail

# Hermetic headless X11 E2E runner for CI (Xvfb + openbox + xterm/xmessage).
DISPLAY_NUM=":99"
export DISPLAY="$DISPLAY_NUM"
unset WAYLAND_DISPLAY HYPRLAND_INSTANCE_SIGNATURE || true
export XDG_SESSION_TYPE="x11"

Xvfb "$DISPLAY_NUM" -screen 0 1280x800x24 >/tmp/aanya-xvfb.log 2>&1 &
XVFB_PID=$!
cleanup() {
  kill "$XVFB_PID" 2>/dev/null || true
}
trap cleanup EXIT

sleep 1
if command -v openbox >/dev/null 2>&1; then
  openbox >/tmp/aanya-openbox.log 2>&1 &
  OPENBOX_PID=$!
  trap 'kill "$OPENBOX_PID" "$XVFB_PID" 2>/dev/null || true' EXIT
  sleep 0.5
fi

CARGO_BUILD_JOBS=2 cargo test -p aanya-platform -p aanya-desktop -p aanya-desktop-core -p aanya-agent -p aanya-cli --no-fail-fast
