#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/install-ios.sh is only supported on macOS." >&2
  exit 1
fi

usage() {
  cat <<'EOF'
Usage: scripts/install-ios.sh [OPTIONS]

Builds and installs CubbyApp onto a USB-connected iPhone.
By default, uses a temporary project copy without CubbyShareExtension or App Groups
so it works with a free Personal Apple ID without modifying ios/Cubby.xcodeproj.

Options:
  --team <TEAM_ID>          Apple Development Team ID (default: auto-detected from Keychain/profiles or CUBBY_IOS_TEAM_ID)
  --bundle-id <ID>          Bundle identifier for CubbyApp (default: com.cubby.lessonvault)
  --device <NAME_OR_ID>     Target specific iPhone by name, UDID, or CoreDevice ID
  --wifi                    Allow installing over Wi-Fi if no USB-connected iPhone is found
  --with-share-extension    Include CubbyShareExtension & App Groups (requires a paid Apple Developer account)
  --no-share-extension      Build CubbyApp without Share Extension / App Groups (default, for free Apple IDs)
  --refresh-profile         Clear cached provisioning profile for this app before building to mint a fresh 7-day profile (default in free Personal Team mode)
  --no-refresh-profile      Reuse the cached provisioning profile (useful when offline)
  --debug                   Build Debug configuration (default)
  --release                 Build Release configuration
  --rebuild-rust            Force rebuilding ios/Frameworks/CubbyCore.xcframework before Xcode build
  --skip-rust               Never rebuild ios/Frameworks/CubbyCore.xcframework (fail only if missing)
  --no-launch               Install onto the iPhone without launching the app
  --build-only              Build and sign for iPhone without installing (useful to verify build)
  --verbose                 Stream full xcodebuild output instead of compact summaries
  -h, --help                Show this help message
EOF
}

TEAM_ID="${CUBBY_IOS_TEAM_ID:-}"
BUNDLE_ID="com.cubby.lessonvault"
BUNDLE_ID_EXPLICIT=0
DEVICE_FILTER=""
ALLOW_WIFI=0
WITH_SHARE_EXTENSION=0
REFRESH_PROFILE="auto"
CONFIGURATION="Debug"
RUST_MODE="auto"
LAUNCH_AFTER_INSTALL=1
BUILD_ONLY=0
VERBOSE=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --team)
      TEAM_ID="${2:?error: --team requires a Team ID}"
      shift 2
      ;;
    --team=*)
      TEAM_ID="${1#*=}"
      shift
      ;;
    --bundle-id)
      BUNDLE_ID="${2:?error: --bundle-id requires a bundle identifier}"
      BUNDLE_ID_EXPLICIT=1
      shift 2
      ;;
    --bundle-id=*)
      BUNDLE_ID="${1#*=}"
      BUNDLE_ID_EXPLICIT=1
      shift
      ;;
    --device)
      DEVICE_FILTER="${2:?error: --device requires a name, UDID, or CoreDevice identifier}"
      shift 2
      ;;
    --device=*)
      DEVICE_FILTER="${1#*=}"
      shift
      ;;
    --wifi)
      ALLOW_WIFI=1
      shift
      ;;
    --with-share-extension)
      WITH_SHARE_EXTENSION=1
      shift
      ;;
    --no-share-extension)
      WITH_SHARE_EXTENSION=0
      shift
      ;;
    --refresh-profile)
      REFRESH_PROFILE=1
      shift
      ;;
    --no-refresh-profile)
      REFRESH_PROFILE=0
      shift
      ;;
    --debug)
      CONFIGURATION="Debug"
      shift
      ;;
    --release)
      CONFIGURATION="Release"
      shift
      ;;
    --rebuild-rust)
      RUST_MODE="force"
      shift
      ;;
    --skip-rust)
      RUST_MODE="skip"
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

if [[ "$REFRESH_PROFILE" == "auto" ]]; then
  if [[ "$WITH_SHARE_EXTENSION" -eq 0 ]]; then
    REFRESH_PROFILE=1
  else
    REFRESH_PROFILE=0
  fi
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
IOS_DIR="${REPO_ROOT}/ios"
SOURCE_PROJECT="${IOS_DIR}/Cubby.xcodeproj"
TEMP_PROJECT="${IOS_DIR}/.CubbyInstall.xcodeproj"
XCFRAMEWORK_IOS_LIB="${IOS_DIR}/Frameworks/CubbyCore.xcframework/ios-arm64/libcubby_ffi.a"
DERIVED_DATA_DIR="${CUBBY_IOS_DERIVED_DATA_DIR:-/tmp/cubby-ios-derived-data}"

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

XCODEBUILD="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}/usr/bin/xcodebuild"
DEVICECTL="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}/usr/bin/devicectl"

if [[ ! -x "$XCODEBUILD" || ! -x "$DEVICECTL" ]]; then
  echo "error: Xcode developer tools not found at ${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}." >&2
  echo "Install Xcode from the App Store and ensure /Applications/Xcode.app exists." >&2
  exit 1
fi

if ! command -v python3 >/dev/null 2>&1; then
  echo "error: python3 is required by scripts/install-ios.sh." >&2
  exit 1
fi

if [[ ! -d "$SOURCE_PROJECT" ]]; then
  echo "error: Xcode project not found at ${SOURCE_PROJECT}." >&2
  exit 1
fi

TMP_DIR="$(mktemp -d "/tmp/cubby-ios-install.XXXXXX")"
STASH_MANIFEST="${TMP_DIR}/stashed-profiles/manifest.json"
STASH_RESTORE_NEEDED=0

restore_stashed_profiles() {
  if [[ ! -f "$STASH_MANIFEST" ]]; then
    return 0
  fi
  python3 - "$STASH_MANIFEST" <<'PY' || true
import json
import os
import shutil
import sys

manifest_path = sys.argv[1]
with open(manifest_path, "r", encoding="utf-8") as f:
    entries = json.load(f)

restored = 0
for entry in entries:
    orig = entry.get("orig", "")
    stash = entry.get("stash", "")
    if orig and stash and os.path.exists(stash) and not os.path.exists(orig):
        os.makedirs(os.path.dirname(orig), exist_ok=True)
        shutil.move(stash, orig)
        restored += 1

if restored:
    sys.stderr.write(f"==> Restored {restored} stashed provisioning profile(s) after build failure.\n")
PY
}

cleanup() {
  if [[ "${STASH_RESTORE_NEEDED:-0}" -eq 1 ]]; then
    restore_stashed_profiles
  fi
  rm -rf "$TMP_DIR"
  if [[ -d "$TEMP_PROJECT" ]]; then
    rm -rf "$TEMP_PROJECT"
  fi
}
trap cleanup EXIT

detect_team_id() {
  python3 - "$BUNDLE_ID" <<'PY'
import glob
import os
import plistlib
import re
import subprocess
import sys

bundle_id = sys.argv[1]

# 1. Prefer an existing Xcode provisioning profile matching our bundle ID.
profile_dirs = [
    os.path.expanduser("~/Library/Developer/Xcode/UserData/Provisioning Profiles"),
    os.path.expanduser("~/Library/MobileDevice/Provisioning Profiles"),
]
matching_teams = []
any_teams = []
for pdir in profile_dirs:
    for path in sorted(glob.glob(os.path.join(pdir, "*.mobileprovision")), key=os.path.getmtime, reverse=True):
        try:
            xml_bytes = subprocess.check_output(
                ["security", "cms", "-D", "-i", path],
                stderr=subprocess.DEVNULL,
            )
            plist = plistlib.loads(xml_bytes)
            teams = plist.get("TeamIdentifier") or []
            if not teams:
                continue
            team = str(teams[0]).strip()
            app_id = str((plist.get("Entitlements") or {}).get("application-identifier", ""))
            if app_id.endswith("." + bundle_id):
                matching_teams.append(team)
            else:
                any_teams.append(team)
        except Exception:
            continue

if matching_teams:
    print(matching_teams[0])
    sys.exit(0)

# 2. Fall back to the OU field on any valid "Apple Development" certificate in Keychain.
try:
    pem = subprocess.check_output(
        ["security", "find-certificate", "-a", "-c", "Apple Development", "-p"],
        stderr=subprocess.DEVNULL,
    ).decode("utf-8", errors="ignore")
    blocks = re.findall(r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----", pem, re.S)
    cert_teams = []
    for block in blocks:
        subj = subprocess.check_output(
            ["openssl", "x509", "-noout", "-subject"],
            input=block.encode("utf-8"),
            stderr=subprocess.DEVNULL,
        ).decode("utf-8", errors="ignore")
        m = re.search(r"\bOU\s*=\s*([A-Z0-9]{10})\b", subj)
        if m and m.group(1) not in cert_teams:
            cert_teams.append(m.group(1))
    if len(cert_teams) == 1:
        print(cert_teams[0])
        sys.exit(0)
    if len(cert_teams) > 1:
        sys.stderr.write(
            "Multiple Apple Development teams found in Keychain ("
            + ", ".join(cert_teams)
            + "). Re-run with --team <TEAM_ID>.\n"
        )
        sys.exit(2)
except Exception:
    pass

if any_teams:
    print(any_teams[0])
    sys.exit(0)

sys.exit(1)
PY
}

if [[ -z "$TEAM_ID" ]]; then
  set +e
  TEAM_ID="$(detect_team_id)"
  DETECT_STATUS=$?
  set -e
  if [[ "$DETECT_STATUS" -eq 2 ]]; then
    exit 1
  elif [[ -z "$TEAM_ID" ]]; then
    echo "error: could not auto-detect an Apple Development Team ID." >&2
    echo "Sign in to Xcode > Settings > Accounts, select your team once in ios/Cubby.xcodeproj, or pass --team <TEAM_ID>." >&2
    exit 1
  fi
fi

echo "==> Using Apple Development Team: ${TEAM_ID}"

DEVICE_COREDEVICE_ID=""
DEVICE_UDID=""
DEVICE_NAME=""
DEVICE_MODEL=""
DEVICE_OS=""
DEVICE_TRANSPORT=""

if [[ "$BUILD_ONLY" -eq 0 ]]; then
  echo "==> Looking for connected iPhone..."
  DEVICES_JSON="${TMP_DIR}/devices.json"
  "$DEVICECTL" list devices --json-output "$DEVICES_JSON" >/dev/null

  DEVICE_INFO="$(
    python3 - "$DEVICES_JSON" "$DEVICE_FILTER" "$ALLOW_WIFI" <<'PY'
import json
import sys

json_path, filt, allow_wifi_str = sys.argv[1], sys.argv[2].strip(), sys.argv[3]
allow_wifi = allow_wifi_str == "1"

with open(json_path, "r", encoding="utf-8") as f:
    data = json.load(f)

devices = (data.get("result") or {}).get("devices") or []
iphones = []
for d in devices:
    hw = d.get("hardwareProperties") or {}
    if hw.get("platform") != "iOS" or hw.get("reality") != "physical":
        continue
    conn = d.get("connectionProperties") or {}
    dev = d.get("deviceProperties") or {}
    iphones.append({
        "id": d.get("identifier", ""),
        "udid": hw.get("udid", ""),
        "name": dev.get("name", "iPhone"),
        "model": hw.get("marketingName") or hw.get("productType") or "iPhone",
        "os": dev.get("osVersionNumber", ""),
        "pairing": conn.get("pairingState", ""),
        "transport": conn.get("transportType", ""),
        "tunnel": conn.get("tunnelState", ""),
        "dev_mode": dev.get("developerModeStatus", ""),
    })

if not iphones:
    sys.stderr.write("error: no physical iOS device found. Plug your iPhone in over USB and unlock it.\n")
    sys.exit(1)

if filt:
    fl = filt.lower()
    matches = [
        d for d in iphones
        if fl in d["name"].lower() or fl == d["udid"].lower() or fl == d["id"].lower()
    ]
    if not matches:
        names = ", ".join(f"{d['name']} ({d['udid']})" for d in iphones)
        sys.stderr.write(f"error: no iOS device matched '{filt}'. Seen: {names}\n")
        sys.exit(1)
    candidates = matches
else:
    wired = [d for d in iphones if d["transport"] == "wired" and d["pairing"] == "paired"]
    if wired:
        candidates = wired
    elif allow_wifi:
        wifi = [d for d in iphones if d["pairing"] == "paired"]
        if not wifi:
            sys.stderr.write("error: found iOS device(s), but none are paired with this Mac.\n")
            sys.exit(1)
        candidates = wifi
    else:
        unpaired_wired = [d for d in iphones if d["transport"] == "wired"]
        if unpaired_wired:
            d = unpaired_wired[0]
            sys.stderr.write(
                f"error: {d['name']} is plugged in over USB but not paired (pairingState={d['pairing']}). "
                "Unlock your iPhone and tap 'Trust This Computer'.\n"
            )
            sys.exit(1)
        names = ", ".join(f"{d['name']} ({d['transport'] or 'disconnected'})" for d in iphones)
        sys.stderr.write(
            f"error: no USB-connected iPhone found (seen: {names}).\n"
            "Plug your iPhone into your Mac via USB, or re-run with --wifi to install over Wi-Fi.\n"
        )
        sys.exit(1)

if len(candidates) > 1:
    listing = "\n".join(f"  - {d['name']} (UDID: {d['udid']}, transport: {d['transport']})" for d in candidates)
    sys.stderr.write(f"error: multiple iPhones connected; specify one with --device:\n{listing}\n")
    sys.exit(1)

d = candidates[0]
if d["pairing"] != "paired":
    sys.stderr.write(f"error: {d['name']} is not paired with this Mac. Unlock it and tap 'Trust This Computer'.\n")
    sys.exit(1)

if d["dev_mode"] == "disabled":
    sys.stderr.write(
        f"error: Developer Mode is disabled on {d['name']}.\n"
        "Enable it on your iPhone in Settings > Privacy & Security > Developer Mode, then retry.\n"
    )
    sys.exit(1)

for key in ("id", "udid", "name", "model", "os", "transport"):
    print(d[key])
PY
  )"

  DEVICE_COREDEVICE_ID="$(printf '%s\n' "$DEVICE_INFO" | sed -n '1p')"
  DEVICE_UDID="$(printf '%s\n' "$DEVICE_INFO" | sed -n '2p')"
  DEVICE_NAME="$(printf '%s\n' "$DEVICE_INFO" | sed -n '3p')"
  DEVICE_MODEL="$(printf '%s\n' "$DEVICE_INFO" | sed -n '4p')"
  DEVICE_OS="$(printf '%s\n' "$DEVICE_INFO" | sed -n '5p')"
  DEVICE_TRANSPORT="$(printf '%s\n' "$DEVICE_INFO" | sed -n '6p')"

  echo "    Target: ${DEVICE_NAME} (${DEVICE_MODEL}, iOS ${DEVICE_OS}, ${DEVICE_TRANSPORT})"
fi

needs_rust_rebuild() {
  if [[ "$RUST_MODE" == "force" ]]; then
    return 0
  fi
  if [[ ! -f "$XCFRAMEWORK_IOS_LIB" ]]; then
    if [[ "$RUST_MODE" == "skip" ]]; then
      echo "error: ${XCFRAMEWORK_IOS_LIB} is missing and --skip-rust was specified." >&2
      exit 1
    fi
    return 0
  fi
  if [[ "$RUST_MODE" == "skip" ]]; then
    return 1
  fi
  if find \
    "${REPO_ROOT}/crates/cubby-core/src" \
    "${REPO_ROOT}/crates/cubby-ffi/src" \
    "${REPO_ROOT}/crates/cubby-core/Cargo.toml" \
    "${REPO_ROOT}/crates/cubby-ffi/Cargo.toml" \
    "${REPO_ROOT}/Cargo.lock" \
    -type f -newer "$XCFRAMEWORK_IOS_LIB" -print -quit 2>/dev/null | grep -q .; then
    return 0
  fi
  return 1
}

if needs_rust_rebuild; then
  echo "==> Rebuilding CubbyCore.xcframework (Rust core changed or missing)..."
  bash "${REPO_ROOT}/scripts/build-cubby-xcframework.sh" --release
else
  echo "==> CubbyCore.xcframework is up to date (pass --rebuild-rust to force rebuild)."
fi

BUILD_PROJECT="$SOURCE_PROJECT"
if [[ "$WITH_SHARE_EXTENSION" -eq 0 ]]; then
  echo "==> Preparing temporary Xcode project without Share Extension (free Personal Team mode)..."
  rm -rf "$TEMP_PROJECT"
  cp -R "$SOURCE_PROJECT" "$TEMP_PROJECT"

  python3 - "$TEMP_PROJECT/project.pbxproj" "$TEMP_PROJECT/xcshareddata/xcschemes/CubbyApp.xcscheme" <<'PY'
import re
import sys

pbx_path, scheme_path = sys.argv[1], sys.argv[2]

with open(pbx_path, "r", encoding="utf-8") as f:
    pbx = f.read()

# Remove Embed Foundation Extensions build phase and ShareExtension dependency from CubbyApp target.
pbx_new, n1 = re.subn(
    r"\t+CF0000010000000000000001 /\* Embed Foundation Extensions \*/,\n",
    "",
    pbx,
)
pbx_new, n2 = re.subn(
    r"\t+TD0000010000000000000001 /\* PBXTargetDependency \*/,\n",
    "",
    pbx_new,
)
pbx_new, n3 = re.subn(
    r"\t+CODE_SIGN_ENTITLEMENTS = Apps/CubbyApp/CubbyApp\.entitlements;\n",
    "",
    pbx_new,
)
if n1 == 0 or n2 == 0 or n3 == 0:
    sys.stderr.write(
        f"error: unexpected project.pbxproj layout while stripping Share Extension (n1={n1}, n2={n2}, n3={n3}).\n"
    )
    sys.exit(1)

with open(pbx_path, "w", encoding="utf-8") as f:
    f.write(pbx_new)

with open(scheme_path, "r", encoding="utf-8") as f:
    scheme = f.read()

scheme_new, ns = re.subn(
    r"\s*<BuildActionEntry[^>]*>.*?FF0000020000000000000001.*?</BuildActionEntry>",
    "",
    scheme,
    flags=re.S,
)
if ns == 0:
    sys.stderr.write("error: unexpected CubbyApp.xcscheme layout while stripping Share Extension.\n")
    sys.exit(1)

scheme_new = scheme_new.replace(
    'ReferencedContainer = "container:Cubby.xcodeproj"',
    'ReferencedContainer = "container:.CubbyInstall.xcodeproj"',
)

with open(scheme_path, "w", encoding="utf-8") as f:
    f.write(scheme_new)
PY

  BUILD_PROJECT="$TEMP_PROJECT"
else
  echo "==> Building with CubbyShareExtension & App Groups enabled..."
fi

DESTINATION="generic/platform=iOS"
if [[ -n "$DEVICE_UDID" ]]; then
  DESTINATION="id=${DEVICE_UDID}"
fi

XCODEBUILD_ARGS=(
  -project "$BUILD_PROJECT"
  -scheme CubbyApp
  -destination "$DESTINATION"
  -configuration "$CONFIGURATION"
  -derivedDataPath "$DERIVED_DATA_DIR"
  -allowProvisioningUpdates
  "DEVELOPMENT_TEAM=${TEAM_ID}"
)

if [[ "$WITH_SHARE_EXTENSION" -eq 0 ]]; then
  XCODEBUILD_ARGS+=("PRODUCT_BUNDLE_IDENTIFIER=${BUNDLE_ID}")
elif [[ "$BUNDLE_ID_EXPLICIT" -eq 1 ]]; then
  echo "error: --bundle-id cannot be combined with --with-share-extension without updating the Share Extension bundle ID." >&2
  exit 1
fi

if [[ "$REFRESH_PROFILE" -eq 1 ]]; then
  echo "==> Clearing cached provisioning profile(s) for ${TEAM_ID}.${BUNDLE_ID} so Xcode fetches a fresh profile..."
  mkdir -p "${TMP_DIR}/stashed-profiles"
  python3 - "$TEAM_ID" "$BUNDLE_ID" "${TMP_DIR}/stashed-profiles" "$STASH_MANIFEST" <<'PY'
import glob
import json
import os
import plistlib
import shutil
import subprocess
import sys

team_id, bundle_id, stash_dir, manifest_path = sys.argv[1:5]
target_app_id = f"{team_id}.{bundle_id}"
profile_dirs = [
    os.path.expanduser("~/Library/Developer/Xcode/UserData/Provisioning Profiles"),
    os.path.expanduser("~/Library/MobileDevice/Provisioning Profiles"),
]

stashed = []
seen = set()
idx = 0
for pdir in profile_dirs:
    for path in sorted(glob.glob(os.path.join(pdir, "*.mobileprovision"))):
        real_path = os.path.realpath(path)
        if real_path in seen:
            continue
        try:
            xml_bytes = subprocess.check_output(
                ["security", "cms", "-D", "-i", path],
                stderr=subprocess.DEVNULL,
            )
            plist = plistlib.loads(xml_bytes)
            teams = [str(t).strip() for t in (plist.get("TeamIdentifier") or [])]
            app_id = str((plist.get("Entitlements") or {}).get("application-identifier", ""))
            if team_id in teams and app_id == target_app_id:
                idx += 1
                stash_path = os.path.join(stash_dir, f"{idx}.mobileprovision")
                shutil.move(path, stash_path)
                stashed.append({"orig": path, "stash": stash_path})
                seen.add(real_path)
        except Exception:
            continue

if stashed:
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(stashed, f)
    print(f"    Cleared {len(stashed)} cached profile(s) (will auto-restore if build fails).")
else:
    print("    No cached profile found; Xcode will generate a fresh one.")
PY
  STASH_RESTORE_NEEDED=1
fi

echo "==> Building CubbyApp (${CONFIGURATION}) for ${DESTINATION}..."
if [[ "$VERBOSE" -eq 1 ]]; then
  "$XCODEBUILD" "${XCODEBUILD_ARGS[@]}" build
else
  XCODEBUILD_LOG="$(mktemp "${TMPDIR:-/tmp}/cubby-ios-xcodebuild.XXXXXX")"
  if "$XCODEBUILD" "${XCODEBUILD_ARGS[@]}" build >"$XCODEBUILD_LOG" 2>&1; then
    rm -f "$XCODEBUILD_LOG"
    echo "    Build succeeded."
  else
    status=$?
    echo "error: xcodebuild failed (last 60 lines; full log at ${XCODEBUILD_LOG}):" >&2
    tail -n 60 "$XCODEBUILD_LOG" >&2
    exit "$status"
  fi
fi
STASH_RESTORE_NEEDED=0

APP_BUNDLE_PATH="${DERIVED_DATA_DIR}/Build/Products/${CONFIGURATION}-iphoneos/CubbyApp.app"
if [[ ! -d "$APP_BUNDLE_PATH" ]]; then
  echo "error: expected built app not found at ${APP_BUNDLE_PATH}" >&2
  exit 1
fi

PROFILE_EXPIRY=""
EMBEDDED_PROFILE="${APP_BUNDLE_PATH}/embedded.mobileprovision"
if [[ -f "$EMBEDDED_PROFILE" ]]; then
  PROFILE_EXPIRY="$(
    python3 - "$EMBEDDED_PROFILE" <<'PY' || true
import datetime
import plistlib
import subprocess
import sys

path = sys.argv[1]
xml_bytes = subprocess.check_output(
    ["security", "cms", "-D", "-i", path],
    stderr=subprocess.DEVNULL,
)
plist = plistlib.loads(xml_bytes)
exp = plist.get("ExpirationDate")
if isinstance(exp, datetime.datetime):
    if exp.tzinfo is None:
        exp = exp.replace(tzinfo=datetime.timezone.utc)
    local_exp = exp.astimezone()
    now = datetime.datetime.now(datetime.timezone.utc)
    total_seconds = (exp - now).total_seconds()
    if total_seconds < 0:
        rel = "EXPIRED"
    else:
        total_hours = int(total_seconds // 3600)
        if total_hours >= 24:
            days, rem_hours = divmod(total_hours, 24)
            rel = f"{days}d {rem_hours}h remaining"
        else:
            rem_mins = int((total_seconds % 3600) // 60)
            rel = f"{total_hours}h {rem_mins}m remaining"
    print(f"{local_exp.strftime('%Y-%m-%d %H:%M %Z')} ({rel})")
PY
  )"
fi

if [[ "$BUILD_ONLY" -eq 1 ]]; then
  echo ""
  echo "Build succeeded (--build-only): ${APP_BUNDLE_PATH}"
  exit 0
fi

echo "==> Installing CubbyApp onto ${DEVICE_NAME}..."
"$DEVICECTL" device install app --device "$DEVICE_COREDEVICE_ID" "$APP_BUNDLE_PATH"

if [[ "$LAUNCH_AFTER_INSTALL" -eq 1 ]]; then
  echo "==> Launching ${BUNDLE_ID} on ${DEVICE_NAME}..."
  LAUNCH_LOG="${TMP_DIR}/launch.log"
  if "$DEVICECTL" device process launch --device "$DEVICE_COREDEVICE_ID" "$BUNDLE_ID" >"$LAUNCH_LOG" 2>&1; then
    echo "    Launched Cubby on ${DEVICE_NAME}."
  else
    if grep -qiE "not been explicitly trusted|RequestDenied|FBSOpenApplicationErrorDomain error 3" "$LAUNCH_LOG"; then
      echo "    Installed! Trust your Apple ID profile on your iPhone first:"
      echo "      Settings > General > VPN & Device Management > Developer App > Trust"
      echo "    Then open Cubby from your Home Screen."
    else
      echo "    Warning: app installed, but automatic launch failed:" >&2
      cat "$LAUNCH_LOG" >&2
    fi
  fi
fi

echo ""
echo "Done!"
echo "  Device:     ${DEVICE_NAME} (${DEVICE_MODEL}, iOS ${DEVICE_OS})"
echo "  Bundle ID:  ${BUNDLE_ID}"
echo "  Team ID:    ${TEAM_ID}"
if [[ -n "$PROFILE_EXPIRY" ]]; then
  echo "  Expires:    ${PROFILE_EXPIRY}"
fi
if [[ "$WITH_SHARE_EXTENSION" -eq 0 ]]; then
  echo "  Mode:       Personal Apple ID (without Share Extension; refresh every 7 days)"
else
  echo "  Mode:       Full (with Share Extension & App Groups)"
fi
