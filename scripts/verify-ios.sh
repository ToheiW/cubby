#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi
if [[ "${DEVELOPER_DIR:-}" == /Applications/Xcode* && "${SDKROOT:-}" == /Library/Developer/CommandLineTools* ]]; then
  unset SDKROOT
fi

for _bin_dir in /usr/local/homebrew/bin /opt/homebrew/bin; do
  if [[ -d "$_bin_dir" && ":$PATH:" != *":$_bin_dir:"* ]]; then
    export PATH="$_bin_dir:$PATH"
  fi
done

FILTER=""
RUN_TESTS=true
RUN_LINT=true
RUN_IOS_SIM=false
REBUILD_XCF=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --filter)
      FILTER="${2:?missing value for --filter}"
      shift 2
      ;;
    --ios-sim)
      RUN_IOS_SIM=true
      shift
      ;;
    --lint-only)
      RUN_TESTS=false
      shift
      ;;
    --no-lint)
      RUN_LINT=false
      shift
      ;;
    --rebuild-xcframework)
      REBUILD_XCF=true
      shift
      ;;
    --all)
      RUN_LINT=true
      RUN_TESTS=true
      RUN_IOS_SIM=true
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/verify-ios.sh [options]

Sandbox-safe iOS verification wrapper. Sets DEVELOPER_DIR and /tmp Clang/SwiftPM
caches automatically, ensures CubbyCore.xcframework exists (reusing the main
worktree's framework when crates/cubby-ffi is unchanged), runs mechanical Swift
standards checks, and executes Swift Testing suites against real CubbyCore.

Options:
  --filter <pattern>     Pass --filter <pattern> to swift test
  --ios-sim              Also compile packages for arm64-apple-ios-simulator and
                         typecheck CubbyAppMain.swift + CubbyAppSmokeUITests.swift
  --all                  Run lint, swift test, and --ios-sim checks
  --lint-only            Run only mechanical Swift standards checks
  --no-lint              Skip mechanical Swift standards checks
  --rebuild-xcframework  Force rebuilding CubbyCore.xcframework --offline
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
SWIFTPM_COMMON_ARGS=(
  --disable-sandbox
  --cache-path "$CACHE_ROOT/pkg-cache"
  --config-path "$CACHE_ROOT/pkg-config"
  --security-path "$CACHE_ROOT/pkg-security"
)

XCF_PATH="$REPO_ROOT/ios/Frameworks/CubbyCore.xcframework"
FFI_SWIFT="$REPO_ROOT/ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI/CubbyCoreFFI.swift"

ensure_xcframework() {
  if [[ "$REBUILD_XCF" == true ]]; then
    echo "==> Rebuilding CubbyCore.xcframework (--offline)..."
    "$REPO_ROOT/scripts/build-cubby-xcframework.sh" --offline
    return
  fi

  if [[ -d "$XCF_PATH" && -f "$FFI_SWIFT" ]]; then
    return
  fi

  # In a git worktree, reuse the main worktree's XCFramework if crates/cubby-ffi has no diff.
  local common_git_dir main_root
  common_git_dir="$(git rev-parse --git-common-dir 2>/dev/null || true)"
  if [[ -n "$common_git_dir" ]]; then
    main_root="$(cd "$common_git_dir/.." && pwd)"
    if [[ "$main_root" != "$REPO_ROOT" \
      && -d "$main_root/ios/Frameworks/CubbyCore.xcframework" \
      && -f "$main_root/ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI/CubbyCoreFFI.swift" ]]; then
      if diff -rq "$main_root/crates/cubby-ffi" "$REPO_ROOT/crates/cubby-ffi" >/dev/null 2>&1 \
        && diff -rq "$main_root/crates/cubby-core" "$REPO_ROOT/crates/cubby-core" >/dev/null 2>&1; then
        echo "==> Linking CubbyCore.xcframework and UniFFI bindings from main worktree..."
        mkdir -p "$(dirname "$XCF_PATH")" "$(dirname "$FFI_SWIFT")"
        ln -sfn "$main_root/ios/Frameworks/CubbyCore.xcframework" "$XCF_PATH"
        cp "$main_root/ios/Packages/CubbyCoreFFI/Sources/CubbyCoreFFI/CubbyCoreFFI.swift" "$FFI_SWIFT"
        return
      fi
    fi
  fi

  echo "==> CubbyCore.xcframework missing; building via scripts/build-cubby-xcframework.sh --offline..."
  "$REPO_ROOT/scripts/build-cubby-xcframework.sh" --offline
}

run_lint() {
  echo "==> Running mechanical Swift standards checks..."
  local failed=0

  if rg -n 'ObservableObject|@Published' ios/Sources ios/Apps; then
    echo "ERROR: Use @Observable instead of ObservableObject/@Published in ios/Sources or ios/Apps." >&2
    failed=1
  fi

  if rg -n '@unchecked\s+Sendable' ios/Sources ios/Apps; then
    echo "ERROR: Avoid ad-hoc @unchecked Sendable in ios/Sources or ios/Apps." >&2
    failed=1
  fi

  if rg -n '\bprint\(' ios/Sources ios/Apps; then
    echo "ERROR: Use os.Logger with privacy annotations instead of print() in ios/Sources or ios/Apps." >&2
    failed=1
  fi

  if rg -n 'import\s+(CubbyCoreFFI|CubbyCoreFFIInternal|CubbyClient|CubbySync|CubbyGemini|CubbyAppCore|CubbyFaceCoreML|CoreML|Security)\b' \
    ios/Sources/CubbyShareExtensionCore ios/Sources/CubbyShareStaging ios/Apps/CubbyShareExtension; then
    echo "ERROR: CubbyShareExtension/CubbyShareStaging must stay pure Swift with zero CubbyCore, CoreML, or Security linkage." >&2
    failed=1
  fi

  if rg -n '\bData\(\s*contentsOf:' ios/Sources/CubbyShareExtensionCore ios/Apps/CubbyShareExtension; then
    echo "ERROR: Avoid Data(contentsOf:) in CubbyShareExtension (120 MB memory cap)." >&2
    failed=1
  fi

  if rg -n '\bimport\s+XCTest\b|\bXCTestCase\b' ios/Tests; then
    echo "ERROR: Use Swift Testing (@Test/#expect) in ios/Tests/; reserve XCTest for UI tests." >&2
    failed=1
  fi

  if rg -n 'NSAllowsArbitraryLoads' ios -g '*.plist'; then
    echo "ERROR: NSAllowsArbitraryLoads is forbidden in iOS plists." >&2
    failed=1
  fi

  if rg -n '\bkSecAttrAccessGroup\b' ios/Sources | rg -v ':[0-9]+:[[:space:]]*//'; then
    echo "ERROR: Omit kSecAttrAccessGroup in ios/Sources so Keychain secrets stay unshared with CubbyShareExtension." >&2
    failed=1
  fi

  if rg -n '\b(is|as\?|as!)\s+(URLSessionGeminiTransport|WebKitA4PdfRenderer|SecurityKeychainStore|RustDirectPrinterTransport|AVAudioPlaybackAdapter|NWPeerDiscoveryAdapter)\b' \
    ios/Sources ios/Apps; then
    echo "ERROR: Never downcast a port protocol to a concrete production adapter in ios/Sources or ios/Apps; extend the port seam instead." >&2
    failed=1
  fi

  if rg -n 'SWIFT_VERSION\s*=\s*[^;]+;' ios/Cubby.xcodeproj/project.pbxproj | rg -v 'SWIFT_VERSION\s*=\s*6\.0;'; then
    echo "ERROR: All targets in ios/Cubby.xcodeproj/project.pbxproj must stay on SWIFT_VERSION = 6.0." >&2
    failed=1
  fi

  if rg -n 'SWIFT_DEFAULT_ACTOR_ISOLATION\s*=\s*[^;]+;' ios/Cubby.xcodeproj/project.pbxproj | rg -v 'SWIFT_DEFAULT_ACTOR_ISOLATION\s*=\s*MainActor;'; then
    echo "ERROR: All targets in ios/Cubby.xcodeproj/project.pbxproj must stay on SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor." >&2
    failed=1
  fi

  if rg -n 'SWIFT_APPROACHABLE_CONCURRENCY\s*=\s*[^;]+;' ios/Cubby.xcodeproj/project.pbxproj | rg -v 'SWIFT_APPROACHABLE_CONCURRENCY\s*=\s*YES;'; then
    echo "ERROR: All targets in ios/Cubby.xcodeproj/project.pbxproj must stay on SWIFT_APPROACHABLE_CONCURRENCY = YES." >&2
    failed=1
  fi

  if [[ -f "$REPO_ROOT/ios/.swiftlint.yml" ]]; then
    if command -v swiftlint >/dev/null 2>&1; then
      if ! (cd "$REPO_ROOT/ios" && swiftlint lint --config "$REPO_ROOT/ios/.swiftlint.yml" --strict --quiet --no-cache); then
        echo "ERROR: SwiftLint failed (config: ios/.swiftlint.yml)." >&2
        failed=1
      fi
    else
      echo "    (swiftlint not found on PATH; skipping SwiftLint)"
    fi
  fi

  if [[ "$failed" -ne 0 ]]; then
    exit 1
  fi
  echo "    (mechanical checks passed)"
}

run_swift_tests() {
  echo "==> Running swift test --package-path ios${FILTER:+ --filter $FILTER}..."
  local args=(test --package-path ios "${SWIFTPM_COMMON_ARGS[@]}" --scratch-path "$CACHE_ROOT/build-host")
  if [[ -n "$FILTER" ]]; then
    args+=(--filter "$FILTER")
  fi
  swift "${args[@]}"
}

run_ios_sim_check() {
  echo "==> Building iOS Simulator targets & typechecking app/UI-test entrypoints..."
  local sdk_path
  sdk_path="$(xcrun --sdk iphonesimulator --show-sdk-path)"
  local sim_scratch="$CACHE_ROOT/build-ios-sim"
  local target_triple="arm64-apple-ios17.0-simulator"

  swift build \
    --package-path ios \
    "${SWIFTPM_COMMON_ARGS[@]}" \
    --scratch-path "$sim_scratch" \
    --triple "$target_triple" \
    --sdk "$sdk_path" \
    -Xcc "-isysroot" -Xcc "$sdk_path" \
    -Xswiftc "-sdk" -Xswiftc "$sdk_path" \
    -Xswiftc "-target" -Xswiftc "$target_triple"

  local mod_dir="$sim_scratch/$target_triple/debug/Modules"
  if [[ ! -d "$mod_dir" ]]; then
    mod_dir="$(find "$sim_scratch" -name "CubbyAppCore.swiftmodule" -maxdepth 5 -exec dirname {} \; | head -n 1)"
  fi
  local bin_dir
  bin_dir="$(dirname "$mod_dir")"
  local platform_frameworks="$DEVELOPER_DIR/Platforms/iPhoneSimulator.platform/Developer/Library/Frameworks"
  local platform_lib="$DEVELOPER_DIR/Platforms/iPhoneSimulator.platform/Developer/usr/lib"

  swiftc -typecheck \
    -parse-as-library \
    -swift-version 6 \
    -default-isolation MainActor \
    -enable-upcoming-feature NonisolatedNonsendingByDefault \
    -enable-upcoming-feature InferIsolatedConformances \
    -sdk "$sdk_path" \
    -target "$target_triple" \
    -I "$mod_dir" -I "$bin_dir" \
    -I "$XCF_PATH/ios-arm64-simulator/Headers" \
    -F "$platform_frameworks" \
    ios/Apps/CubbyApp/CubbyAppMain.swift

  swiftc -typecheck \
    -parse-as-library \
    -swift-version 6 \
    -default-isolation MainActor \
    -enable-upcoming-feature NonisolatedNonsendingByDefault \
    -enable-upcoming-feature InferIsolatedConformances \
    -sdk "$sdk_path" \
    -target "$target_triple" \
    -I "$platform_lib" \
    -F "$platform_frameworks" \
    ios/Apps/CubbyAppUITests/CubbyAppSmokeUITests.swift

  echo "    (iOS Simulator SDK build & Swift 6 entrypoint typecheck passed)"
}

if [[ "$RUN_LINT" == true ]]; then
  run_lint
fi

if [[ "$RUN_TESTS" == true || "$RUN_IOS_SIM" == true ]]; then
  ensure_xcframework
fi

if [[ "$RUN_TESTS" == true ]]; then
  run_swift_tests
fi

if [[ "$RUN_IOS_SIM" == true ]]; then
  run_ios_sim_check
fi
