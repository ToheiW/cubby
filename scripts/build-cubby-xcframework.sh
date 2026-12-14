#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

PROFILE="release"
OFFLINE_FLAG=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --debug)
      PROFILE="debug"
      shift
      ;;
    --release)
      PROFILE="release"
      shift
      ;;
    --profile)
      PROFILE="${2:?missing value for --profile}"
      shift 2
      ;;
    --offline)
      OFFLINE_FLAG="--offline"
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/build-cubby-xcframework.sh [--release|--debug|--profile <debug|release>] [--offline]

Builds libcubby_ffi.a for three separate Apple slices:
  - aarch64-apple-darwin  (macOS Apple Silicon — host swift test)
  - aarch64-apple-ios-sim (iOS Simulator arm64)
  - aarch64-apple-ios     (iOS Device arm64)

Generates Swift 6 UniFFI bindings into:
  ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI/CubbyCoreFFI.swift

Packages the three-slice XCFramework (never lipo-merging device and simulator arm64) into:
  ios/Frameworks/CubbyCore.xcframework
EOF
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if [[ "$PROFILE" != "debug" && "$PROFILE" != "release" ]]; then
  echo "Unsupported profile '$PROFILE' (expected 'debug' or 'release')" >&2
  exit 2
fi

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

# Prefer rustup's `stable` toolchain over Homebrew rustc (single-target) or legacy nightly defaults
# so all three Apple targets (`aarch64-apple-darwin`, `aarch64-apple-ios-sim`, `aarch64-apple-ios`) resolve.
if [[ -d "$HOME/.cargo/bin" ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if command -v rustup >/dev/null 2>&1; then
  SELECTED_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
  RUSTUP_RUSTC="$(rustup which --toolchain "$SELECTED_TOOLCHAIN" rustc 2>/dev/null || true)"
  if [[ -n "$RUSTUP_RUSTC" && -x "$RUSTUP_RUSTC" ]]; then
    export RUSTUP_TOOLCHAIN="$SELECTED_TOOLCHAIN"
    export RUSTC="$RUSTUP_RUSTC"
    export PATH="$(dirname "$RUSTUP_RUSTC"):$PATH"
  fi
fi

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"

CARGO_PROFILE_ARGS=()
if [[ "$PROFILE" == "release" ]]; then
  CARGO_PROFILE_ARGS=(--release)
fi

CARGO_EXTRA_ARGS=()
if [[ -n "$OFFLINE_FLAG" ]]; then
  CARGO_EXTRA_ARGS+=("$OFFLINE_FLAG")
  export CARGO_NET_OFFLINE=true
fi

# Discover Cargo target directory (honoring CARGO_TARGET_DIR when set).
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
  TARGET_DIR="$CARGO_TARGET_DIR"
else
  TARGET_DIR="$(cargo metadata ${OFFLINE_FLAG:+$OFFLINE_FLAG} --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
fi

TARGETS=(
  "aarch64-apple-darwin"
  "aarch64-apple-ios-sim"
  "aarch64-apple-ios"
)

echo "==> Building cubby-ffi ($PROFILE) for ${#TARGETS[@]} Apple slices..."
for target in "${TARGETS[@]}"; do
  echo "    -> cargo build -p cubby-ffi --lib --target $target (${PROFILE})"
  cargo build ${CARGO_EXTRA_ARGS[@]+"${CARGO_EXTRA_ARGS[@]}"} -p cubby-ffi --lib --target "$target" ${CARGO_PROFILE_ARGS[@]+"${CARGO_PROFILE_ARGS[@]}"}
done

DARWIN_LIB="$TARGET_DIR/aarch64-apple-darwin/$PROFILE/libcubby_ffi.a"
IOS_SIM_LIB="$TARGET_DIR/aarch64-apple-ios-sim/$PROFILE/libcubby_ffi.a"
IOS_DEV_LIB="$TARGET_DIR/aarch64-apple-ios/$PROFILE/libcubby_ffi.a"

for lib in "$DARWIN_LIB" "$IOS_SIM_LIB" "$IOS_DEV_LIB"; do
  if [[ ! -f "$lib" ]]; then
    echo "Expected static library not found: $lib" >&2
    exit 1
  fi
done

STAGING_DIR="$(mktemp -d "/tmp/cubby-xcframework.XXXXXX")"
trap 'rm -rf "$STAGING_DIR"' EXIT

BINDINGS_DIR="$STAGING_DIR/bindings"
HEADERS_DIR="$STAGING_DIR/headers"
mkdir -p "$BINDINGS_DIR" "$HEADERS_DIR"

echo "==> Building uniffi-bindgen host CLI..."
cargo build ${CARGO_EXTRA_ARGS[@]+"${CARGO_EXTRA_ARGS[@]}"} \
  --package cubby-ffi \
  --features bindgen-cli \
  --bin uniffi-bindgen

UNIFFI_BINDGEN="$TARGET_DIR/debug/uniffi-bindgen"

echo "==> Generating UniFFI Swift bindings via uniffi-bindgen..."
"$UNIFFI_BINDGEN" \
  generate \
  --language swift \
  --no-format \
  --metadata-no-deps \
  --out-dir "$BINDINGS_DIR" \
  "$DARWIN_LIB"

SWIFT_OUT_DIR="$REPO_ROOT/ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI"
mkdir -p "$SWIFT_OUT_DIR"
cp "$BINDINGS_DIR/CubbyCoreFFI.swift" "$SWIFT_OUT_DIR/CubbyCoreFFI.swift"

cp "$BINDINGS_DIR/CubbyCoreFFIInternal.h" "$HEADERS_DIR/CubbyCoreFFIInternal.h"
cp "$BINDINGS_DIR/CubbyCoreFFIInternal.modulemap" "$HEADERS_DIR/module.modulemap"

XCFRAMEWORK_OUT="$REPO_ROOT/ios/Frameworks/CubbyCore.xcframework"
mkdir -p "$(dirname "$XCFRAMEWORK_OUT")"
rm -rf "$XCFRAMEWORK_OUT"

echo "==> Packaging three-slice CubbyCore.xcframework..."
if xcodebuild -create-xcframework \
  -library "$DARWIN_LIB" -headers "$HEADERS_DIR" \
  -library "$IOS_SIM_LIB" -headers "$HEADERS_DIR" \
  -library "$IOS_DEV_LIB" -headers "$HEADERS_DIR" \
  -output "$XCFRAMEWORK_OUT" 2>"$STAGING_DIR/xcodebuild.err"; then
  echo "    (packaged via xcodebuild -create-xcframework)"
else
  echo "    (xcodebuild unavailable on this host; assembling canonical XCFramework 1.0 bundle)"
  rm -rf "$XCFRAMEWORK_OUT"
  mkdir -p \
    "$XCFRAMEWORK_OUT/macos-arm64/Headers" \
    "$XCFRAMEWORK_OUT/ios-arm64-simulator/Headers" \
    "$XCFRAMEWORK_OUT/ios-arm64/Headers"

  cp "$DARWIN_LIB" "$XCFRAMEWORK_OUT/macos-arm64/libcubby_ffi.a"
  cp "$IOS_SIM_LIB" "$XCFRAMEWORK_OUT/ios-arm64-simulator/libcubby_ffi.a"
  cp "$IOS_DEV_LIB" "$XCFRAMEWORK_OUT/ios-arm64/libcubby_ffi.a"

  for slice in macos-arm64 ios-arm64-simulator ios-arm64; do
    cp "$HEADERS_DIR/CubbyCoreFFIInternal.h" "$XCFRAMEWORK_OUT/$slice/Headers/"
    cp "$HEADERS_DIR/module.modulemap" "$XCFRAMEWORK_OUT/$slice/Headers/"
  done

  cat > "$XCFRAMEWORK_OUT/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AvailableLibraries</key>
	<array>
		<dict>
			<key>BinaryPath</key>
			<string>libcubby_ffi.a</string>
			<key>HeadersPath</key>
			<string>Headers</string>
			<key>LibraryIdentifier</key>
			<string>macos-arm64</string>
			<key>LibraryPath</key>
			<string>libcubby_ffi.a</string>
			<key>SupportedArchitectures</key>
			<array>
				<string>arm64</string>
			</array>
			<key>SupportedPlatform</key>
			<string>macos</string>
		</dict>
		<dict>
			<key>BinaryPath</key>
			<string>libcubby_ffi.a</string>
			<key>HeadersPath</key>
			<string>Headers</string>
			<key>LibraryIdentifier</key>
			<string>ios-arm64-simulator</string>
			<key>LibraryPath</key>
			<string>libcubby_ffi.a</string>
			<key>SupportedArchitectures</key>
			<array>
				<string>arm64</string>
			</array>
			<key>SupportedPlatform</key>
			<string>ios</string>
			<key>SupportedPlatformVariant</key>
			<string>simulator</string>
		</dict>
		<dict>
			<key>BinaryPath</key>
			<string>libcubby_ffi.a</string>
			<key>HeadersPath</key>
			<string>Headers</string>
			<key>LibraryIdentifier</key>
			<string>ios-arm64</string>
			<key>LibraryPath</key>
			<string>libcubby_ffi.a</string>
			<key>SupportedArchitectures</key>
			<array>
				<string>arm64</string>
			</array>
			<key>SupportedPlatform</key>
			<string>ios</string>
		</dict>
	</array>
	<key>CFBundlePackageType</key>
	<string>XFWK</string>
	<key>XCFrameworkFormatVersion</key>
	<string>1.0</string>
</dict>
</plist>
PLIST
  plutil -lint "$XCFRAMEWORK_OUT/Info.plist"
fi

echo "==> Verifying XCFramework slices..."
for slice_lib in "$XCFRAMEWORK_OUT"/*/libcubby_ffi.a; do
  echo "    slice: ${slice_lib#"$REPO_ROOT/"}"
  lipo -info "$slice_lib"
done

echo "==> Done:"
echo "    Swift bindings: ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI/CubbyCoreFFI.swift"
echo "    XCFramework:    ios/Frameworks/CubbyCore.xcframework"
