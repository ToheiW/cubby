#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/refresh-ios-key.sh is only supported on macOS." >&2
  exit 1
fi

usage() {
  cat <<'EOF'
Usage: scripts/refresh-ios-key.sh [OPTIONS]

Refreshes the 7-day free Personal Apple ID signing profile for CubbyApp and
reinstalls it onto your iPhone without rebuilding Rust when CubbyCore.xcframework
already exists.

Options:
  --status              Check the expiration date of the cached provisioning profile without installing
  --wifi                Allow installing over Wi-Fi if no USB-connected iPhone is found
  --rebuild-rust        Force rebuilding CubbyCore.xcframework before reinstalling
  --team <TEAM_ID>      Apple Development Team ID (default: auto-detected)
  --bundle-id <ID>      Bundle identifier for CubbyApp (default: com.cubby.lessonvault)
  --device <NAME_OR_ID> Target specific iPhone by name, UDID, or CoreDevice ID
  --no-launch           Install onto the iPhone without launching the app
  -h, --help            Show this help message

Any additional flags are forwarded to scripts/install-ios.sh.
EOF
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
XCFRAMEWORK_IOS_LIB="${REPO_ROOT}/ios/Frameworks/CubbyCore.xcframework/ios-arm64/libcubby_ffi.a"

STATUS_ONLY=0
RUST_EXPLICIT=0
TEAM_ID="${CUBBY_IOS_TEAM_ID:-}"
BUNDLE_ID="com.cubby.lessonvault"
FORWARD_ARGS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --status)
      STATUS_ONLY=1
      shift
      ;;
    --rebuild-rust|--skip-rust)
      RUST_EXPLICIT=1
      FORWARD_ARGS+=("$1")
      shift
      ;;
    --team)
      TEAM_ID="${2:?error: --team requires a Team ID}"
      FORWARD_ARGS+=("$1" "$2")
      shift 2
      ;;
    --team=*)
      TEAM_ID="${1#*=}"
      FORWARD_ARGS+=("$1")
      shift
      ;;
    --bundle-id)
      BUNDLE_ID="${2:?error: --bundle-id requires a bundle identifier}"
      FORWARD_ARGS+=("$1" "$2")
      shift 2
      ;;
    --bundle-id=*)
      BUNDLE_ID="${1#*=}"
      FORWARD_ARGS+=("$1")
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      FORWARD_ARGS+=("$1")
      shift
      ;;
  esac
done

if [[ "$STATUS_ONLY" -eq 1 ]]; then
  python3 - "$BUNDLE_ID" "$TEAM_ID" <<'PY'
import datetime
import glob
import os
import plistlib
import subprocess
import sys

bundle_id, team_filter = sys.argv[1], sys.argv[2].strip()
profile_dirs = [
    os.path.expanduser("~/Library/Developer/Xcode/UserData/Provisioning Profiles"),
    os.path.expanduser("~/Library/MobileDevice/Provisioning Profiles"),
]

matches = []
seen = set()
for pdir in profile_dirs:
    for path in glob.glob(os.path.join(pdir, "*.mobileprovision")):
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
            if not app_id.endswith("." + bundle_id):
                continue
            if team_filter and team_filter not in teams:
                continue
            created = plist.get("CreationDate")
            expires = plist.get("ExpirationDate")
            if isinstance(created, datetime.datetime) and created.tzinfo is None:
                created = created.replace(tzinfo=datetime.timezone.utc)
            if isinstance(expires, datetime.datetime) and expires.tzinfo is None:
                expires = expires.replace(tzinfo=datetime.timezone.utc)
            matches.append({
                "path": path,
                "team": teams[0] if teams else "",
                "app_id": app_id,
                "created": created,
                "expires": expires,
            })
            seen.add(real_path)
        except Exception:
            continue

if not matches:
    print(f"No cached provisioning profile found for {bundle_id}.")
    sys.exit(0)

matches.sort(
    key=lambda m: m["expires"] or datetime.datetime.min.replace(tzinfo=datetime.timezone.utc),
    reverse=True,
)
now = datetime.datetime.now(datetime.timezone.utc)

for i, m in enumerate(matches):
    exp = m["expires"]
    created = m["created"]
    if exp:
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
        exp_str = f"{exp.astimezone().strftime('%Y-%m-%d %H:%M %Z')} ({rel})"
    else:
        exp_str = "unknown"
    created_str = created.astimezone().strftime("%Y-%m-%d %H:%M %Z") if created else "unknown"
    if i > 0:
        print("")
    print(f"App ID:   {m['app_id']}")
    print(f"Team ID:  {m['team']}")
    print(f"Created:  {created_str}")
    print(f"Expires:  {exp_str}")
    print(f"File:     {m['path']}")
PY
  exit 0
fi

INSTALL_ARGS=(--refresh-profile)
if [[ "$RUST_EXPLICIT" -eq 0 && -f "$XCFRAMEWORK_IOS_LIB" ]]; then
  INSTALL_ARGS+=(--skip-rust)
fi

if [[ "${#FORWARD_ARGS[@]}" -gt 0 ]]; then
  exec bash "${SCRIPT_DIR}/install-ios.sh" "${INSTALL_ARGS[@]}" "${FORWARD_ARGS[@]}"
else
  exec bash "${SCRIPT_DIR}/install-ios.sh" "${INSTALL_ARGS[@]}"
fi
