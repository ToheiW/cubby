#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/install-macos.sh is only supported on macOS." >&2
  exit 1
fi

usage() {
  cat <<'EOF'
Usage: scripts/install-macos.sh [OPTIONS]

Builds and installs Cubby.app, lesson-vault-mcp, and Cubby Print.app on macOS,
and creates CLI symlinks in ~/.local/bin.

Options:
  --cubby-only      Build and install only Cubby.app + lesson-vault-mcp
  --print-app-only  Build and install only Cubby Print.app + ~/.local/bin/cubby-print
  --mcp-only        Rebuild and update only lesson-vault-mcp inside an existing Cubby.app
  --no-launch       Do not launch any installed app after installation
  -h, --help        Show this help message
EOF
}

MODE=""
LAUNCH_AFTER_INSTALL=1

set_mode() {
  local next_mode="$1"
  if [[ -n "$MODE" && "$MODE" != "$next_mode" ]]; then
    echo "error: cannot combine --${MODE} with --${next_mode}." >&2
    usage >&2
    exit 1
  fi
  MODE="$next_mode"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --cubby-only)
      set_mode "cubby-only"
      shift
      ;;
    --print-app-only)
      set_mode "print-app-only"
      shift
      ;;
    --mcp-only)
      set_mode "mcp-only"
      shift
      ;;
    --no-launch)
      LAUNCH_AFTER_INSTALL=0
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

INSTALL_CUBBY=1
INSTALL_MCP=1
INSTALL_PRINT_APP=1

case "$MODE" in
  cubby-only)
    INSTALL_PRINT_APP=0
    ;;
  print-app-only)
    INSTALL_CUBBY=0
    INSTALL_MCP=0
    ;;
  mcp-only)
    INSTALL_CUBBY=0
    INSTALL_PRINT_APP=0
    ;;
esac

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_NAME="Cubby"
CUBBY_BIN_NAME="lesson-vault"
PRINT_APP_NAME="Cubby Print"
PRINT_BUNDLE_ID="com.lessonvault.print"
PRINT_BIN_NAME="cubby-print-app"
PRINT_CLI_NAME="cubby-print"
MCP_BIN_NAME="lesson-vault-mcp"

DEST="/Applications/${APP_NAME}.app"
DEST_MACOS_DIR="${DEST}/Contents/MacOS"
MCP_DEST="${DEST_MACOS_DIR}/${MCP_BIN_NAME}"
PRINT_DEST="/Applications/${PRINT_APP_NAME}.app"
PRINT_DEST_BIN="${PRINT_DEST}/Contents/MacOS/${PRINT_BIN_NAME}"
PRINT_ICON_SRC="${REPO_ROOT}/src-tauri/icons/icon.icns"

LOCAL_BIN_DIR="${HOME}/.local/bin"
LOCAL_MCP_LINK="${LOCAL_BIN_DIR}/${MCP_BIN_NAME}"
LOCAL_PRINT_LINK="${LOCAL_BIN_DIR}/${PRINT_CLI_NAME}"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

if [[ "$MODE" == "mcp-only" && ! -d "$DEST_MACOS_DIR" ]]; then
  echo "error: ${DEST} is not installed (missing ${DEST_MACOS_DIR}). Run scripts/install-macos.sh (or --cubby-only) first." >&2
  exit 1
fi

METADATA_OUTPUT="$(
  cd "$REPO_ROOT" &&
    cargo metadata --manifest-path "$REPO_ROOT/Cargo.toml" --no-deps --format-version 1 |
    node -e '
      const fs = require("fs");
      const meta = JSON.parse(fs.readFileSync(0, "utf8"));
      const pkg = meta.packages.find((p) => p.name === "cubby-print-app");
      console.log(meta.target_directory);
      console.log(pkg ? pkg.version : "0.1.0");
    '
)"
TARGET_DIR="$(printf '%s\n' "$METADATA_OUTPUT" | sed -n '1p')"
PRINT_APP_VERSION="$(printf '%s\n' "$METADATA_OUTPUT" | sed -n '2p')"

BUNDLE_SRC="${TARGET_DIR}/release/bundle/macos/${APP_NAME}.app"
MCP_SRC="${TARGET_DIR}/release/${MCP_BIN_NAME}"
PRINT_BIN_SRC="${TARGET_DIR}/release/${PRINT_BIN_NAME}"

STAGING_DIR=""
cleanup() {
  if [[ -n "$STAGING_DIR" && -d "$STAGING_DIR" ]]; then
    rm -rf "$STAGING_DIR"
  fi
}
trap cleanup EXIT

run_install_cmd() {
  local target_path="$1"
  shift
  if [[ -w "/Applications" ]] && [[ ! -e "$target_path" || -w "$target_path" ]]; then
    "$@"
  else
    sudo "$@"
  fi
}

quit_app() {
  local app_name="$1"
  shift
  local proc_names=("$@")
  local is_running=0
  for proc_name in "${proc_names[@]}"; do
    if pgrep -x "$proc_name" >/dev/null 2>&1; then
      is_running=1
      break
    fi
  done

  if [[ "$is_running" -eq 1 ]]; then
    echo "==> Quitting running ${app_name}..."
    osascript -e "tell application \"${app_name}\" to quit" >/dev/null 2>&1 || true
    for _ in 1 2 3 4 5 6; do
      local still_running=0
      for proc_name in "${proc_names[@]}"; do
        if pgrep -x "$proc_name" >/dev/null 2>&1; then
          still_running=1
          break
        fi
      done
      [[ "$still_running" -eq 0 ]] && break
      sleep 0.5
    done
    for proc_name in "${proc_names[@]}"; do
      if pgrep -x "$proc_name" >/dev/null 2>&1; then
        pkill -x "$proc_name" || true
        sleep 0.5
      fi
    done
  fi
}

sign_and_register_app() {
  local app_name="$1"
  local bundle_path="$2"
  shift 2
  local extra_bins=("$@")

  echo "==> Ad-hoc signing ${app_name}.app and refreshing LaunchServices..."
  run_install_cmd "$bundle_path" xattr -cr "$bundle_path" 2>/dev/null || true
  for bin_path in "${extra_bins[@]}"; do
    run_install_cmd "$bin_path" codesign --force --sign - "$bin_path"
  done
  run_install_cmd "$bundle_path" codesign --force --deep --sign - "$bundle_path"
  if [[ -x "$LSREGISTER" ]]; then
    "$LSREGISTER" -f "$bundle_path" >/dev/null 2>&1 || true
  fi
}

cd "$REPO_ROOT"

if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  echo "==> Building ${APP_NAME}.app (release bundle, skipping DMG)..."
  npx tauri build --bundles app --ignore-version-mismatches

  if [[ ! -d "$BUNDLE_SRC" ]]; then
    echo "error: expected app bundle not found at $BUNDLE_SRC" >&2
    exit 1
  fi
fi

if [[ "$INSTALL_MCP" -eq 1 ]]; then
  echo "==> Building ${MCP_BIN_NAME} (release binary)..."
  cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release -p lesson-vault --bin "$MCP_BIN_NAME"

  if [[ ! -x "$MCP_SRC" ]]; then
    echo "error: expected MCP binary not found at $MCP_SRC" >&2
    exit 1
  fi
fi

if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  echo "==> Building ${PRINT_APP_NAME} (${PRINT_BIN_NAME} release binary)..."
  cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release -p cubby-print-app --bin "$PRINT_BIN_NAME"

  if [[ ! -x "$PRINT_BIN_SRC" ]]; then
    echo "error: expected print app binary not found at $PRINT_BIN_SRC" >&2
    exit 1
  fi

  STAGING_DIR="$(mktemp -d)"
  PRINT_STAGE_APP="${STAGING_DIR}/${PRINT_APP_NAME}.app"
  mkdir -p "${PRINT_STAGE_APP}/Contents/MacOS" "${PRINT_STAGE_APP}/Contents/Resources"
  install -m 755 "$PRINT_BIN_SRC" "${PRINT_STAGE_APP}/Contents/MacOS/${PRINT_BIN_NAME}"

  if [[ -f "$PRINT_ICON_SRC" ]]; then
    cp "$PRINT_ICON_SRC" "${PRINT_STAGE_APP}/Contents/Resources/icon.icns"
  fi

  cat > "${PRINT_STAGE_APP}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>${PRINT_APP_NAME}</string>
	<key>CFBundleExecutable</key>
	<string>${PRINT_BIN_NAME}</string>
	<key>CFBundleIconFile</key>
	<string>icon</string>
	<key>CFBundleIdentifier</key>
	<string>${PRINT_BUNDLE_ID}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>${PRINT_APP_NAME}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>${PRINT_APP_VERSION}</string>
	<key>CFBundleVersion</key>
	<string>${PRINT_APP_VERSION}</string>
	<key>LSMinimumSystemVersion</key>
	<string>11.0</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>CFBundleDocumentTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeName</key>
			<string>Printable Document</string>
			<key>CFBundleTypeRole</key>
			<string>Viewer</string>
			<key>LSHandlerRank</key>
			<string>Alternate</string>
			<key>LSItemContentTypes</key>
			<array>
				<string>com.adobe.pdf</string>
				<string>public.image</string>
				<string>org.openxmlformats.wordprocessingml.document</string>
				<string>com.microsoft.word.doc</string>
				<string>org.openxmlformats.presentationml.presentation</string>
				<string>com.microsoft.powerpoint.ppt</string>
				<string>org.openxmlformats.spreadsheetml.sheet</string>
				<string>com.microsoft.excel.xls</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
EOF
fi

if [[ "$INSTALL_CUBBY" -eq 1 || "$INSTALL_MCP" -eq 1 ]]; then
  quit_app "$APP_NAME" "$CUBBY_BIN_NAME" "$APP_NAME"
fi

if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  echo "==> Installing ${APP_NAME}.app to ${DEST}..."
  run_install_cmd "$DEST" rm -rf "$DEST"
  run_install_cmd "$DEST" ditto "$BUNDLE_SRC" "$DEST"
fi

if [[ "$INSTALL_MCP" -eq 1 ]]; then
  echo "==> Installing ${MCP_BIN_NAME} to ${MCP_DEST}..."
  run_install_cmd "$DEST_MACOS_DIR" install -m 755 "$MCP_SRC" "$MCP_DEST"
  sign_and_register_app "$APP_NAME" "$DEST" "$MCP_DEST"
fi

if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  quit_app "$PRINT_APP_NAME" "$PRINT_BIN_NAME"
  echo "==> Installing ${PRINT_APP_NAME}.app to ${PRINT_DEST}..."
  run_install_cmd "$PRINT_DEST" rm -rf "$PRINT_DEST"
  run_install_cmd "$PRINT_DEST" ditto "$PRINT_STAGE_APP" "$PRINT_DEST"
  sign_and_register_app "$PRINT_APP_NAME" "$PRINT_DEST"
fi

echo "==> Updating CLI symlinks in ${LOCAL_BIN_DIR}..."
mkdir -p "$LOCAL_BIN_DIR"
if [[ "$INSTALL_MCP" -eq 1 ]]; then
  ln -sfn "$MCP_DEST" "$LOCAL_MCP_LINK"
fi
if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  ln -sfn "$PRINT_DEST_BIN" "$LOCAL_PRINT_LINK"
fi

if [[ "$LAUNCH_AFTER_INSTALL" -eq 1 ]]; then
  if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
    echo "==> Launching ${APP_NAME}..."
    open "$DEST"
  elif [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
    echo "==> Launching ${PRINT_APP_NAME}..."
    open "$PRINT_DEST"
  fi
fi

echo ""
echo "Done!"
if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  echo "  Cubby app:      ${DEST}"
fi
if [[ "$INSTALL_MCP" -eq 1 ]]; then
  echo "  MCP binary:     ${MCP_DEST}"
  echo "  MCP symlink:    ${LOCAL_MCP_LINK}"
fi
if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  echo "  Print app:      ${PRINT_DEST}"
  echo "  Print symlink:  ${LOCAL_PRINT_LINK}"
fi
if [[ ":${PATH}:" != *":${LOCAL_BIN_DIR}:"* ]]; then
  echo "Note: add \"${LOCAL_BIN_DIR}\" to your PATH to invoke CLI symlinks directly."
fi
if [[ "$INSTALL_MCP" -eq 1 ]]; then
  echo "Tip: run \"${MCP_DEST}\" --print-config to print MCP client configuration JSON."
fi
