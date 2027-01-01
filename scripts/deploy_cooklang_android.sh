#!/usr/bin/env bash
# Build the arm64 debug APK with the git SHA baked into versionName and
# install it on the connected wireless device. See
# .agents/skills/android-wireless-deploy/SKILL.md for the full contract.
#
# Usage: scripts/deploy_cooklang_android.sh [--launch]
#   ADB_SERIAL=<serial>  target a specific device (required with >1 device)
#   --launch             start the app after install (only when asked)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
source ./android-env.sh

PKG="org.cooklang.client"
LAUNCH=0
for arg in "$@"; do
    case "$arg" in
        --launch) LAUNCH=1 ;;
        *) echo "unknown argument: $arg" >&2; exit 2 ;;
    esac
done

# --- 1. Compute build info (short SHA + dirty suffix) -----------------------
sha="$(git rev-parse --short=7 HEAD)"
dirty=""
[ -n "$(git status --porcelain)" ] && dirty="-dirty"
info="0.1.0+${sha}${dirty}"
mkdir -p target
printf '%s' "$info" > target/cooklang-build-info

# --- 2. Fold the build info into Cargo.toml versionName ---------------------
cp Cargo.toml Cargo.toml.bak
restore() { mv Cargo.toml.bak Cargo.toml; }
trap restore EXIT
sed -i "0,/^version = \"[^\"]*\"/s//version = \"${info}\"/" Cargo.toml
grep -m1 '^version = ' Cargo.toml

# --- 3. Build arm64-v8a debug APK -------------------------------------------
dx bundle --android --package-types apk --target aarch64-linux-android
restore
trap - EXIT

apk="target/dx/cooklang-client-android/debug/android/app/app/build/outputs/apk/debug/app-debug.apk"
[ -f "$apk" ] || { echo "APK not found at $apk" >&2; exit 1; }

# --- 4. Verify package ID and ABI before installing -------------------------
# Capture badging once: `grep -q` in a pipeline exits early, which SIGPIPEs
# aapt, and `set -o pipefail` would then report the pipeline as failed.
aapt="$(ls "$ANDROID_HOME"/build-tools/*/aapt 2>/dev/null | sort -V | tail -1)"
if [ -n "$aapt" ]; then
    badging="$("$aapt" dump badging "$apk")"
    printf '%s\n' "$badging" | grep -E "^package:|native-code:"
    grep -q "package: name='$PKG'" <<<"$badging" \
        || { echo "APK package ID is not $PKG" >&2; exit 1; }
    grep -q "native-code:.*'arm64-v8a'" <<<"$badging" \
        || { echo "APK lacks arm64-v8a native libs" >&2; exit 1; }
fi

# --- 5. Install on the wireless device ---------------------------------------
devices="$(adb devices | awk 'NR>1 && $2=="device" {print $1}')"
[ -n "$devices" ] || { echo "no adb devices; connect wirelessly first" >&2; exit 1; }
serial="${ADB_SERIAL:-}"
if [ -z "$serial" ]; then
    count="$(echo "$devices" | wc -l)"
    if [ "$count" -gt 1 ]; then
        echo "multiple devices attached ($devices); set ADB_SERIAL" >&2
        exit 1
    fi
    serial="$devices"
fi
echo "installing to $serial"
adb -s "$serial" install -r "$apk"

# --- 6. Verify ----------------------------------------------------------------
adb -s "$serial" shell pm path "$PKG"
adb -s "$serial" shell dumpsys package "$PKG" | grep -m1 versionName

if [ "$LAUNCH" -eq 1 ]; then
    adb -s "$serial" shell monkey -p "$PKG" -c android.intent.category.LAUNCHER 1 >/dev/null
fi

echo "deployed $info to $serial"