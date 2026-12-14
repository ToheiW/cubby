#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/build-face-worker.sh is only supported on macOS." >&2
  exit 1
fi

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

CONFIGURATION="release"
SCRATCH_PATH=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --debug)
      CONFIGURATION="debug"
      shift
      ;;
    --release)
      CONFIGURATION="release"
      shift
      ;;
    --scratch-path)
      SCRATCH_PATH="${2:?missing value for --scratch-path}"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/build-face-worker.sh [--debug | --release] [--scratch-path <dir>]

Builds the macOS cubby-face-worker Swift executable sharing CubbyFaceCoreML
and prints the resulting executable path on the final line of stdout.
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

CACHE_ROOT="/tmp/cubby-ios-cache"
mkdir -p "$CACHE_ROOT/clang" "$CACHE_ROOT/swift" "$CACHE_ROOT/swiftpm" "$CACHE_ROOT/pkg-cache" "$CACHE_ROOT/pkg-config" "$CACHE_ROOT/pkg-security"
export TMPDIR="/tmp"
export CLANG_MODULE_CACHE_PATH="${CLANG_MODULE_CACHE_PATH:-$CACHE_ROOT/clang}"
export SWIFT_MODULECACHE_PATH="${SWIFT_MODULECACHE_PATH:-$CACHE_ROOT/swift}"
export SWIFTPM_MODULECACHE_OVERRIDE="${SWIFTPM_MODULECACHE_OVERRIDE:-$CACHE_ROOT/swiftpm}"

BUILD_SCRATCH="${SCRATCH_PATH:-$REPO_ROOT/ios/.build}"

swift build \
  --package-path "$REPO_ROOT/ios" \
  --disable-sandbox \
  --cache-path "$CACHE_ROOT/pkg-cache" \
  --config-path "$CACHE_ROOT/pkg-config" \
  --security-path "$CACHE_ROOT/pkg-security" \
  --scratch-path "$BUILD_SCRATCH" \
  -c "$CONFIGURATION" \
  --product cubby-face-worker >&2

BIN_DIR="$(swift build \
  --package-path "$REPO_ROOT/ios" \
  --disable-sandbox \
  --cache-path "$CACHE_ROOT/pkg-cache" \
  --config-path "$CACHE_ROOT/pkg-config" \
  --security-path "$CACHE_ROOT/pkg-security" \
  --scratch-path "$BUILD_SCRATCH" \
  -c "$CONFIGURATION" \
  --product cubby-face-worker \
  --show-bin-path)"

BIN_PATH="${BIN_DIR}/cubby-face-worker"
if [[ ! -x "$BIN_PATH" ]]; then
  echo "error: expected cubby-face-worker binary not found at ${BIN_PATH}" >&2
  exit 1
fi

printf '%s\n' "$BIN_PATH"
