#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/install-macos.sh is only supported on macOS." >&2
  exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_NAME="Cubby"
MCP_BIN_NAME="lesson-vault-mcp"
TARGET_DIR="$(
  cd "$REPO_ROOT" &&
    cargo metadata --manifest-path "$REPO_ROOT/src-tauri/Cargo.toml" --no-deps --format-version 1 |
    node -e 'const fs = require("fs"); console.log(JSON.parse(fs.readFileSync(0, "utf8")).target_directory);'
)"
BUNDLE_SRC="${TARGET_DIR}/release/bundle/macos/${APP_NAME}.app"
MCP_SRC="${TARGET_DIR}/release/${MCP_BIN_NAME}"
DEST="/Applications/${APP_NAME}.app"
MCP_DEST="${DEST}/Contents/MacOS/${MCP_BIN_NAME}"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

echo "==> Building ${APP_NAME}.app (release bundle, skipping DMG)..."
cd "$REPO_ROOT"
npx tauri build --bundles app --ignore-version-mismatches

if [[ ! -d "$BUNDLE_SRC" ]]; then
  echo "error: expected app bundle not found at $BUNDLE_SRC" >&2
  exit 1
fi

echo "==> Building ${MCP_BIN_NAME} (release binary)..."
cargo build --manifest-path "$REPO_ROOT/src-tauri/Cargo.toml" --release --bin "$MCP_BIN_NAME"

if [[ ! -x "$MCP_SRC" ]]; then
  echo "error: expected MCP binary not found at $MCP_SRC" >&2
  exit 1
fi

if pgrep -x "$APP_NAME" >/dev/null 2>&1; then
  echo "==> Quitting running ${APP_NAME}..."
  osascript -e "tell application \"${APP_NAME}\" to quit" >/dev/null 2>&1 || true
  for _ in 1 2 3 4 5 6; do
    pgrep -x "$APP_NAME" >/dev/null 2>&1 || break
    sleep 0.5
  done
  if pgrep -x "$APP_NAME" >/dev/null 2>&1; then
    pkill -x "$APP_NAME" || true
    sleep 0.5
  fi
fi

run_install_cmd() {
  if [[ -w "/Applications" ]] && [[ ! -e "$DEST" || -w "$DEST" ]]; then
    "$@"
  else
    sudo "$@"
  fi
}

echo "==> Installing to ${DEST}..."
run_install_cmd rm -rf "$DEST"
run_install_cmd ditto "$BUNDLE_SRC" "$DEST"
run_install_cmd install -m 755 "$MCP_SRC" "$MCP_DEST"

echo "==> Ad-hoc signing and refreshing LaunchServices..."
run_install_cmd xattr -cr "$DEST" 2>/dev/null || true
run_install_cmd codesign --force --sign - "$MCP_DEST"
run_install_cmd codesign --force --deep --sign - "$DEST"

if [[ -x "$LSREGISTER" ]]; then
  "$LSREGISTER" -f "$DEST" >/dev/null 2>&1 || true
fi

echo "==> Launching ${APP_NAME}..."
open "$DEST"

echo "Done! ${APP_NAME} installed at ${DEST}."
echo "MCP server binary installed at ${MCP_DEST}."
echo "Tip: run \"${MCP_DEST}\" --print-config to print MCP client configuration JSON."
