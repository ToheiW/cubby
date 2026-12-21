#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/install-macos.sh is only supported on macOS." >&2
  exit 1
fi

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi
if [[ "${DEVELOPER_DIR:-}" == /Applications/Xcode* && "${SDKROOT:-}" == /Library/Developer/CommandLineTools* ]]; then
  unset SDKROOT
fi

usage() {
  cat <<'EOF'
Usage: scripts/install-macos.sh [OPTIONS]

Builds, verifies, and installs Cubby.app (including local iPhone Sync),
lesson-vault-mcp, and Cubby Print.app on macOS, and creates CLI symlinks.

Options:
  --cubby-only                Build and install only Cubby.app + lesson-vault-mcp
  --print-app-only            Build and install only Cubby Print.app + cubby-print symlink
  --mcp-only                  Rebuild and update only lesson-vault-mcp inside an existing Cubby.app
  --build-only                Build and verify release bundles/binaries without installing
  --install-only              Install previously built release bundles/binaries without rebuilding
  --applications-dir <dir>    Install .app bundles into <dir> (default: /Applications)
  --bin-dir <dir>             Create CLI symlinks in <dir> (default: ~/.local/bin)
  --offline                   Pass --offline to Cargo/Tauri builds (use cached crates only)
  --skip-sign                 Skip ad-hoc codesign and signature verification
  --no-launch                 Do not launch any installed app after installation
  --verbose                   Stream full vite/tauri/cargo build output instead of compact summaries
  -h, --help                  Show this help message
EOF
}

INITIAL_PWD="$PWD"
MODE=""
LAUNCH_AFTER_INSTALL=1
RAW_APPLICATIONS_DIR="/Applications"
RAW_BIN_DIR="${HOME}/.local/bin"
OFFLINE=0
SKIP_SIGN=0
BUILD_ONLY=0
INSTALL_ONLY=0
VERBOSE=0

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
    --applications-dir)
      if [[ $# -lt 2 || -z "$2" || "$2" == -* ]]; then
        echo "error: --applications-dir requires a directory path." >&2
        usage >&2
        exit 1
      fi
      RAW_APPLICATIONS_DIR="$2"
      shift 2
      ;;
    --applications-dir=*)
      val="${1#*=}"
      if [[ -z "$val" || "$val" == -* ]]; then
        echo "error: --applications-dir requires a directory path." >&2
        usage >&2
        exit 1
      fi
      RAW_APPLICATIONS_DIR="$val"
      shift
      ;;
    --bin-dir)
      if [[ $# -lt 2 || -z "$2" || "$2" == -* ]]; then
        echo "error: --bin-dir requires a directory path." >&2
        usage >&2
        exit 1
      fi
      RAW_BIN_DIR="$2"
      shift 2
      ;;
    --bin-dir=*)
      val="${1#*=}"
      if [[ -z "$val" || "$val" == -* ]]; then
        echo "error: --bin-dir requires a directory path." >&2
        usage >&2
        exit 1
      fi
      RAW_BIN_DIR="$val"
      shift
      ;;
    --offline)
      OFFLINE=1
      shift
      ;;
    --skip-sign)
      SKIP_SIGN=1
      shift
      ;;
    --no-launch)
      LAUNCH_AFTER_INSTALL=0
      shift
      ;;
    --build-only)
      BUILD_ONLY=1
      shift
      ;;
    --install-only)
      INSTALL_ONLY=1
      shift
      ;;
    --verbose)
      VERBOSE=1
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

if [[ "$BUILD_ONLY" -eq 1 && "$INSTALL_ONLY" -eq 1 ]]; then
  echo "error: cannot combine --build-only with --install-only." >&2
  usage >&2
  exit 1
fi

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
FACE_WORKER_BIN_NAME="cubby-face-worker"

# Check prerequisites upfront with actionable error messages.
if ! command -v cargo >/dev/null 2>&1 && [[ -x "${HOME}/.cargo/bin/cargo" ]]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

if ! command -v node >/dev/null 2>&1; then
  echo "error: node is required to build Cubby. Install Node.js (v20+) from https://nodejs.org/ or via Homebrew." >&2
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "error: npm is required to build Cubby. Install Node.js (v20+) from https://nodejs.org/ or via Homebrew." >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo (Rust toolchain) is required to build Cubby. Install Rust via https://rustup.rs/." >&2
  exit 1
fi

if [[ "$INSTALL_CUBBY" -eq 1 && ! -d "${REPO_ROOT}/node_modules" ]]; then
  echo "error: ${REPO_ROOT}/node_modules is missing. Run 'npm install' in ${REPO_ROOT} first." >&2
  exit 1
fi

if [[ "$INSTALL_CUBBY" -eq 1 && ! -x "${REPO_ROOT}/node_modules/.bin/tauri" ]]; then
  echo "error: Tauri CLI not found in ${REPO_ROOT}/node_modules/.bin/tauri. Run 'npm install' in ${REPO_ROOT} first." >&2
  exit 1
fi

resolve_dir() {
  local raw="$1"
  if [[ "$raw" == "~" ]]; then
    raw="$HOME"
  elif [[ "$raw" == "~/"* ]]; then
    raw="${HOME}/${raw#~/}"
  fi
  node -e '
    const path = require("path");
    console.log(path.resolve(process.argv[1], process.argv[2]));
  ' "$INITIAL_PWD" "$raw"
}

APPLICATIONS_DIR="$(resolve_dir "$RAW_APPLICATIONS_DIR")"
LOCAL_BIN_DIR="$(resolve_dir "$RAW_BIN_DIR")"

IS_DEFAULT_APPLICATIONS_DIR=0
if [[ "$APPLICATIONS_DIR" == "/Applications" ]]; then
  IS_DEFAULT_APPLICATIONS_DIR=1
fi

DEST="${APPLICATIONS_DIR}/${APP_NAME}.app"
DEST_MACOS_DIR="${DEST}/Contents/MacOS"
MCP_DEST="${DEST_MACOS_DIR}/${MCP_BIN_NAME}"
FACE_WORKER_DEST="${DEST_MACOS_DIR}/${FACE_WORKER_BIN_NAME}"
FACE_WORKER_SRC=""
PRINT_DEST="${APPLICATIONS_DIR}/${PRINT_APP_NAME}.app"
PRINT_DEST_BIN="${PRINT_DEST}/Contents/MacOS/${PRINT_BIN_NAME}"
PRINT_ICON_SRC="${REPO_ROOT}/src-tauri/icons/icon.icns"

LOCAL_MCP_LINK="${LOCAL_BIN_DIR}/${MCP_BIN_NAME}"
LOCAL_PRINT_LINK="${LOCAL_BIN_DIR}/${PRINT_CLI_NAME}"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"

if [[ "$MODE" == "mcp-only" && "$BUILD_ONLY" -eq 0 && ! -d "$DEST_MACOS_DIR" ]]; then
  echo "error: ${DEST} is not installed (missing ${DEST_MACOS_DIR}). Run scripts/install-macos.sh (or --cubby-only) first." >&2
  exit 1
fi

run_cargo_metadata() {
  if [[ "$OFFLINE" -eq 1 ]]; then
    cargo metadata --manifest-path "$REPO_ROOT/Cargo.toml" --no-deps --format-version 1 --offline
  else
    cargo metadata --manifest-path "$REPO_ROOT/Cargo.toml" --no-deps --format-version 1
  fi
}

# Handle rustup default-toolchain mismatches (e.g., older default toolchain unable to parse Cargo.lock v4)
# by probing Cargo.lock compatibility (`cargo pkgid --offline`) alongside `cargo metadata`, and falling
# back to rustup's installed stable toolchain (prepending its bin dir to PATH so cargo metadata,
# npx tauri build, and cargo build all use the exact same toolchain).
METADATA_JSON=""
if ! (cd "$REPO_ROOT" && cargo pkgid --manifest-path "$REPO_ROOT/Cargo.toml" -p cubby-print-app --offline >/dev/null 2>&1) || \
   ! METADATA_JSON="$(cd "$REPO_ROOT" && run_cargo_metadata 2>/dev/null)"; then
  RUSTUP_BIN=""
  if command -v rustup >/dev/null 2>&1; then
    RUSTUP_BIN="$(command -v rustup)"
  elif [[ -x "${HOME}/.cargo/bin/rustup" ]]; then
    RUSTUP_BIN="${HOME}/.cargo/bin/rustup"
  fi

  STABLE_CARGO=""
  if [[ -n "$RUSTUP_BIN" ]]; then
    STABLE_CARGO="$("$RUSTUP_BIN" which --toolchain stable cargo 2>/dev/null || true)"
  fi

  if [[ -n "$STABLE_CARGO" && -x "$STABLE_CARGO" ]]; then
    STABLE_BIN_DIR="$(dirname "$STABLE_CARGO")"
    export PATH="${STABLE_BIN_DIR}:${PATH}"
    echo "==> Active cargo could not read Cargo.lock/workspace metadata; switching to rustup stable (${STABLE_CARGO})."
  fi

  if ! (cd "$REPO_ROOT" && cargo pkgid --manifest-path "$REPO_ROOT/Cargo.toml" -p cubby-print-app --offline >/dev/null) || \
     ! METADATA_JSON="$(cd "$REPO_ROOT" && run_cargo_metadata)"; then
    echo "error: cargo failed to read Cargo.lock or workspace metadata. Ensure a current stable Rust toolchain is installed (e.g. 'rustup update stable')." >&2
    exit 1
  fi
fi

METADATA_OUTPUT="$(
  printf '%s' "$METADATA_JSON" |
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

ensure_dir() {
  local dir_path="$1"
  if [[ -d "$dir_path" ]]; then
    return 0
  fi
  local ancestor="$dir_path"
  while [[ ! -e "$ancestor" && "$ancestor" != "/" ]]; do
    ancestor="$(dirname "$ancestor")"
  done
  if [[ -w "$ancestor" ]]; then
    mkdir -p "$dir_path"
  else
    sudo mkdir -p "$dir_path"
  fi
}

run_install_cmd() {
  local target_path="$1"
  shift
  local parent_dir
  parent_dir="$(dirname "$target_path")"
  if [[ -w "$parent_dir" ]] && [[ ! -e "$target_path" || -w "$target_path" ]]; then
    "$@"
  else
    sudo "$@"
  fi
}

run_in_dir_cmd() {
  local dir_path="$1"
  shift
  if [[ -w "$dir_path" ]]; then
    "$@"
  else
    sudo "$@"
  fi
}

validate_cubby_plist() {
  local plist_path="$1"
  if [[ ! -f "$plist_path" ]]; then
    echo "error: expected Info.plist not found at ${plist_path}" >&2
    exit 1
  fi

  plutil -lint "$plist_path" >/dev/null

  plutil -convert json -o - "$plist_path" |
    node -e '
      const fs = require("fs");
      const plist = JSON.parse(fs.readFileSync(0, "utf8"));
      if (typeof plist.NSLocalNetworkUsageDescription !== "string" || plist.NSLocalNetworkUsageDescription.trim().length === 0) {
        console.error("error: Cubby.app Info.plist is missing a non-empty NSLocalNetworkUsageDescription.");
        process.exit(1);
      }
      if (!Array.isArray(plist.NSBonjourServices) || !plist.NSBonjourServices.includes("_cubby-sync._tcp")) {
        console.error("error: Cubby.app Info.plist NSBonjourServices must include _cubby-sync._tcp.");
        process.exit(1);
      }
    '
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

  if [[ "$SKIP_SIGN" -eq 1 ]]; then
    echo "==> Skipping ad-hoc signing for ${app_name}.app (--skip-sign)."
  else
    echo "==> Ad-hoc signing and verifying ${app_name}.app..."
    run_install_cmd "$bundle_path" xattr -cr "$bundle_path" 2>/dev/null || true
    if [[ $# -gt 0 ]]; then
      for bin_path in "$@"; do
        run_install_cmd "$bin_path" codesign --force --sign - "$bin_path"
      done
    fi
    run_install_cmd "$bundle_path" codesign --force --deep --sign - "$bundle_path"
    codesign --verify --deep --strict "$bundle_path"
  fi

  if [[ "$IS_DEFAULT_APPLICATIONS_DIR" -eq 1 && -x "$LSREGISTER" ]]; then
    "$LSREGISTER" -f "$bundle_path" >/dev/null 2>&1 || true
  fi
}

cd "$REPO_ROOT"

# Match Tauri's default macOS deployment target so `tauri build` and
# `cargo build -p lesson-vault --bin lesson-vault-mcp` share one Cargo fingerprint.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-10.13}"

run_build_cmd() {
  local label="$1"
  shift
  if [[ "$VERBOSE" -eq 1 ]]; then
    "$@"
    return $?
  fi
  local log_file
  log_file="$(mktemp "${TMPDIR:-/tmp}/cubby-macos-build.XXXXXX")"
  if "$@" >"$log_file" 2>&1; then
    rm -f "$log_file"
    return 0
  else
    local status=$?
    echo "error: ${label} failed (last 60 lines; full log at ${log_file}):" >&2
    tail -n 60 "$log_file" >&2
    return "$status"
  fi
}

if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  if [[ "$INSTALL_ONLY" -eq 0 ]]; then
    echo "==> Building ${APP_NAME}.app (release bundle, skipping DMG)..."
    if [[ "$OFFLINE" -eq 1 ]]; then
      run_build_cmd "Cubby.app release build" npx tauri build --bundles app --ignore-version-mismatches --skip-stapling -- --offline
    else
      run_build_cmd "Cubby.app release build" npx tauri build --bundles app --ignore-version-mismatches
    fi
  fi

  if [[ ! -d "$BUNDLE_SRC" ]]; then
    echo "error: expected app bundle not found at $BUNDLE_SRC (run with --build-only or without --install-only first)" >&2
    exit 1
  fi

  echo "==> Verifying ${APP_NAME}.app Info.plist (local network & Bonjour metadata)..."
  validate_cubby_plist "${BUNDLE_SRC}/Contents/Info.plist"

  if [[ "$INSTALL_ONLY" -eq 0 ]]; then
    echo "==> Building ${FACE_WORKER_BIN_NAME} (release Swift CoreML worker)..."
    FACE_WORKER_SRC="$("${REPO_ROOT}/scripts/build-face-worker.sh" --release)"
  else
    FACE_WORKER_SRC="${REPO_ROOT}/ios/.build/release/${FACE_WORKER_BIN_NAME}"
  fi
  if [[ ! -x "$FACE_WORKER_SRC" ]]; then
    echo "error: expected face worker binary not found at ${FACE_WORKER_SRC} (run with --build-only or without --install-only first)" >&2
    exit 1
  fi
fi

if [[ "$INSTALL_MCP" -eq 1 ]]; then
  if [[ "$INSTALL_ONLY" -eq 0 ]]; then
    echo "==> Building ${MCP_BIN_NAME} (release binary)..."
    if [[ "$OFFLINE" -eq 1 ]]; then
      run_build_cmd "${MCP_BIN_NAME} release build" cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release --offline -p lesson-vault --bin "$MCP_BIN_NAME"
    else
      run_build_cmd "${MCP_BIN_NAME} release build" cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release -p lesson-vault --bin "$MCP_BIN_NAME"
    fi
  fi

  if [[ ! -x "$MCP_SRC" ]]; then
    echo "error: expected MCP binary not found at $MCP_SRC (run with --build-only or without --install-only first)" >&2
    exit 1
  fi
fi

if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  if [[ "$INSTALL_ONLY" -eq 0 ]]; then
    echo "==> Building ${PRINT_APP_NAME} (${PRINT_BIN_NAME} release binary)..."
    if [[ "$OFFLINE" -eq 1 ]]; then
      run_build_cmd "${PRINT_BIN_NAME} release build" cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release --offline -p cubby-print-app --bin "$PRINT_BIN_NAME"
    else
      run_build_cmd "${PRINT_BIN_NAME} release build" cargo build --manifest-path "$REPO_ROOT/Cargo.toml" --release -p cubby-print-app --bin "$PRINT_BIN_NAME"
    fi
  fi

  if [[ ! -x "$PRINT_BIN_SRC" ]]; then
    echo "error: expected print app binary not found at $PRINT_BIN_SRC (run with --build-only or without --install-only first)" >&2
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

  echo "==> Verifying ${PRINT_APP_NAME}.app Info.plist..."
  plutil -lint "${PRINT_STAGE_APP}/Contents/Info.plist" >/dev/null
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo ""
  echo "Build complete (--build-only; skipped installation)."
  if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
    echo "  Cubby bundle:   ${BUNDLE_SRC}"
    echo "  Face worker:    ${FACE_WORKER_SRC}"
  fi
  if [[ "$INSTALL_MCP" -eq 1 ]]; then
    echo "  MCP binary:     ${MCP_SRC}"
  fi
  if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
    echo "  Print binary:   ${PRINT_BIN_SRC}"
  fi
  exit 0
fi

ensure_dir "$APPLICATIONS_DIR"

if [[ "$IS_DEFAULT_APPLICATIONS_DIR" -eq 1 && ( "$INSTALL_CUBBY" -eq 1 || "$INSTALL_MCP" -eq 1 ) ]]; then
  quit_app "$APP_NAME" "$CUBBY_BIN_NAME" "$APP_NAME"
fi

if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  echo "==> Installing ${APP_NAME}.app to ${DEST}..."
  run_install_cmd "$DEST" rm -rf "$DEST"
  run_install_cmd "$DEST" ditto "$BUNDLE_SRC" "$DEST"
  echo "==> Installing ${FACE_WORKER_BIN_NAME} to ${FACE_WORKER_DEST}..."
  run_install_cmd "$FACE_WORKER_DEST" install -m 755 "$FACE_WORKER_SRC" "$FACE_WORKER_DEST"
fi

if [[ "$INSTALL_MCP" -eq 1 ]]; then
  echo "==> Installing ${MCP_BIN_NAME} to ${MCP_DEST}..."
  run_install_cmd "$MCP_DEST" install -m 755 "$MCP_SRC" "$MCP_DEST"
fi

if [[ "$INSTALL_CUBBY" -eq 1 || "$INSTALL_MCP" -eq 1 ]]; then
  SIGN_EXTRA_BINS=()
  if [[ -x "$MCP_DEST" ]]; then
    SIGN_EXTRA_BINS+=("$MCP_DEST")
  fi
  if [[ -x "$FACE_WORKER_DEST" ]]; then
    SIGN_EXTRA_BINS+=("$FACE_WORKER_DEST")
  fi
  if [[ "${#SIGN_EXTRA_BINS[@]}" -gt 0 ]]; then
    sign_and_register_app "$APP_NAME" "$DEST" "${SIGN_EXTRA_BINS[@]}"
  else
    sign_and_register_app "$APP_NAME" "$DEST"
  fi
fi

if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  if [[ "$IS_DEFAULT_APPLICATIONS_DIR" -eq 1 ]]; then
    quit_app "$PRINT_APP_NAME" "$PRINT_BIN_NAME"
  fi
  echo "==> Installing ${PRINT_APP_NAME}.app to ${PRINT_DEST}..."
  run_install_cmd "$PRINT_DEST" rm -rf "$PRINT_DEST"
  run_install_cmd "$PRINT_DEST" ditto "$PRINT_STAGE_APP" "$PRINT_DEST"
  sign_and_register_app "$PRINT_APP_NAME" "$PRINT_DEST"
fi

echo "==> Updating CLI symlinks in ${LOCAL_BIN_DIR}..."
ensure_dir "$LOCAL_BIN_DIR"
if [[ "$INSTALL_MCP" -eq 1 ]]; then
  run_in_dir_cmd "$LOCAL_BIN_DIR" ln -sfn "$MCP_DEST" "$LOCAL_MCP_LINK"
fi
if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  run_in_dir_cmd "$LOCAL_BIN_DIR" ln -sfn "$PRINT_DEST_BIN" "$LOCAL_PRINT_LINK"
fi

echo "==> Verifying installed binaries and CLI symlinks..."
if [[ "$INSTALL_CUBBY" -eq 1 ]]; then
  validate_cubby_plist "${DEST}/Contents/Info.plist"
  if [[ ! -x "$FACE_WORKER_DEST" ]]; then
    echo "error: face worker verification failed at ${FACE_WORKER_DEST}" >&2
    exit 1
  fi
  if [[ ! -d "${DEST}/Contents/Resources/Models/YuNet.mlpackage" || ! -d "${DEST}/Contents/Resources/Models/SFace.mlpackage" ]]; then
    echo "error: CoreML model packages missing under ${DEST}/Contents/Resources/Models/" >&2
    exit 1
  fi
fi
if [[ "$INSTALL_MCP" -eq 1 ]]; then
  if [[ ! -L "$LOCAL_MCP_LINK" || ! -x "$LOCAL_MCP_LINK" ]]; then
    echo "error: MCP symlink verification failed at ${LOCAL_MCP_LINK}" >&2
    exit 1
  fi
  "$LOCAL_MCP_LINK" --help >/dev/null
  "$LOCAL_MCP_LINK" --print-config >/dev/null
fi
if [[ "$INSTALL_PRINT_APP" -eq 1 ]]; then
  if [[ ! -L "$LOCAL_PRINT_LINK" || ! -x "$LOCAL_PRINT_LINK" || ! -x "$PRINT_DEST_BIN" ]]; then
    echo "error: Print CLI symlink verification failed at ${LOCAL_PRINT_LINK}" >&2
    exit 1
  fi
  plutil -lint "${PRINT_DEST}/Contents/Info.plist" >/dev/null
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
  echo "  Cubby app:      ${DEST} (includes local iPhone Sync server)"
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
