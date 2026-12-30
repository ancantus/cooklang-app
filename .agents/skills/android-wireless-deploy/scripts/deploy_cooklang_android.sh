#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'USAGE'
Usage: deploy_cooklang_android.sh [--launch]

Build and install the Cooklang arm64 debug APK on one connected wireless ADB
device. Set ADB_SERIAL when more than one wireless device is connected.
USAGE
}

launch_after_install=false
while (($#)); do
    case "$1" in
        --launch)
            launch_after_install=true
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'Unknown argument: %s\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done

project_root=$(pwd)
if [[ ! -f "$project_root/android-env.sh" || ! -f "$project_root/dioxus.toml" || ! -f "$project_root/Cargo.toml" ]]; then
    echo 'Run this script from the Cooklang Android project root.' >&2
    exit 2
fi

source "$project_root/android-env.sh"

if ! command -v adb >/dev/null 2>&1; then
    echo 'adb is unavailable after sourcing android-env.sh.' >&2
    exit 1
fi

if [[ ${ANDROID_API_LEVEL:-} != 24 ]]; then
    printf 'ANDROID_API_LEVEL must be 24 to match this app minSdk. Current value: %s\n' "${ANDROID_API_LEVEL:-unset}" >&2
    exit 1
fi

package_id=$(sed -nE 's/^[[:space:]]*identifier[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$project_root/dioxus.toml" | head -n 1)
if [[ -z "$package_id" ]]; then
    echo 'Could not read the application ID from dioxus.toml.' >&2
    exit 1
fi

serial=${ADB_SERIAL:-}
if [[ -z "$serial" ]]; then
    mapfile -t wireless_devices < <(
        adb devices | awk 'NR > 1 && $2 == "device" && ($1 ~ /:/ || $1 ~ /\._adb-tls-connect\._tcp$/) { print $1 }'
    )
    if ((${#wireless_devices[@]} == 0)); then
        echo 'No connected wireless ADB device. Pair and connect the phone, then rerun this script.' >&2
        exit 1
    fi
    if ((${#wireless_devices[@]} > 1)); then
        printf 'More than one wireless device is connected. Set ADB_SERIAL to the intended device:\n' >&2
        printf '  %s\n' "${wireless_devices[@]}" >&2
        exit 1
    fi
    serial=${wireless_devices[0]}
fi

case "$serial" in
    *:*|*._adb-tls-connect._tcp) ;;
    *)
        printf 'Refusing non-wireless ADB serial: %s\n' "$serial" >&2
        exit 1
        ;;
esac

if [[ $(adb -s "$serial" get-state 2>/dev/null || true) != device ]]; then
    printf 'Wireless ADB device is not ready: %s\n' "$serial" >&2
    exit 1
fi

apk="$project_root/target/dx/cooklang-client-android/debug/android/app/app/build/outputs/apk/debug/app-debug.apk"
dx bundle --android --target aarch64-linux-android --package-types apk

if [[ ! -f "$apk" ]]; then
    printf 'Build completed without the expected APK: %s\n' "$apk" >&2
    exit 1
fi

aapt="$ANDROID_HOME/build-tools/$ANDROID_BUILD_TOOLS/aapt"
if [[ ! -x "$aapt" ]]; then
    printf 'Android build-tools aapt is missing: %s\n' "$aapt" >&2
    exit 1
fi

apk_package=$(
    "$aapt" dump badging "$apk" |
        sed -nE "s/^package: name='([^']+)'.*/\1/p" |
        head -n 1
)
if [[ "$apk_package" != "$package_id" ]]; then
    printf 'APK application ID mismatch. Expected %s, found %s.\n' "$package_id" "${apk_package:-unknown}" >&2
    exit 1
fi

if ! unzip -Z1 "$apk" | grep -Fx 'lib/arm64-v8a/libmain.so' >/dev/null; then
    echo 'APK does not contain the arm64 native library.' >&2
    exit 1
fi

adb -s "$serial" install -r "$apk"

installed_path=$(adb -s "$serial" shell pm path "$package_id")
if [[ -z "$installed_path" ]]; then
    printf 'ADB install returned, but %s is not installed on %s.\n' "$package_id" "$serial" >&2
    exit 1
fi

package_details=$(adb -s "$serial" shell dumpsys package "$package_id")
version=$(printf '%s\n' "$package_details" | sed -nE 's/.*versionName=([^[:space:]]+).*/\1/p' | head -n 1)
version_code=$(printf '%s\n' "$package_details" | sed -nE 's/.*versionCode=([^[:space:]]+).*/\1/p' | head -n 1)
printf 'Installed %s version %s (code %s) on %s.\n' "$package_id" "${version:-unknown}" "${version_code:-unknown}" "$serial"
printf '%s\n' "$installed_path"

if [[ "$launch_after_install" == true ]]; then
    adb -s "$serial" shell monkey -p "$package_id" 1
fi
