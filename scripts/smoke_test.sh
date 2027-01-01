#!/usr/bin/env bash
# Local emulator smoke test for agents. See
# .agents/skills/android-local-smoke/SKILL.md for the checklist this
# script serves and for how to add a step for a new feature.
#
# In T3 Code sessions with device tools available, prefer the device
# flow in that skill. This script is the standalone fallback for plain
# terminals, where it drives the emulator with adb.
#
# What it does, in order:
#   1. Reuses a running emulator, or boots Cooklang_API_35 headless.
#   2. Builds the x86_64 debug APK (the emulator target) and installs it.
#   3. Clears app data on the emulator copy only. It refuses to run
#      against a physical device serial.
#   4. Launches the app in stages, setting debug smoke properties with
#      setprop between stages:
#        stage 1: smoke_repo set, app clones the repository, list shown
#        stage 2: smoke_open set, app restores the saved collection and
#                 opens the recipe (unless --no-open)
#        stage 3: smoke_search set, app restores and filters the list
#                 (only with --search)
#      After stage 2 it sends the system BACK key and screenshots the
#      return to the list.
#   5. Saves a screenshot at each stage under smoke-results/<time>/.
#      The agent reads those screenshots and judges pass or fail
#      against the skill checklist. This script only fails on its own
#      steps: boot, build, install, and the clone not landing on disk
#      within the wait window.
#
# Property values must not contain spaces or single quotes. Match smoke_open by path or
# title only when the path has no spaces, as with
# recipes/Guacamole.cook.

set -euo pipefail

cd "$(dirname "$0")/.."
# shellcheck source=../android-env.sh
source ./android-env.sh

AVD="${COOKLANG_AVD:-Cooklang_API_35}"
REPO_URL="https://github.com/ancantus/cooklang-recipes"
OPEN_RECIPE="recipes/Guacamole.cook"
SEARCH_TEXT=""
SKIP_BUILD=0
SHUTDOWN_AFTER=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --repo) REPO_URL="$2"; shift 2 ;;
        --open) OPEN_RECIPE="$2"; shift 2 ;;
        --no-open) OPEN_RECIPE=""; shift ;;
        --search) SEARCH_TEXT="$2"; shift 2 ;;
        --skip-build) SKIP_BUILD=1; shift ;;
        --shutdown) SHUTDOWN_AFTER=1; shift ;;
        -h | --help)
            echo "Usage: scripts/smoke_test.sh [--repo URL] [--open PATH] [--no-open] [--search TEXT] [--skip-build] [--shutdown]"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

APK="target/dx/cooklang-client-android/debug/android/app/app/build/outputs/apk/debug/app-debug.apk"
PKG="org.cooklang.client"
RESULTS="smoke-results/$(date +%Y%m%d-%H%M%S)"
mkdir -p "$RESULTS"
SERIAL=""

log() { printf '\n==> %s\n' "$*"; }

clear_smoke_props() {
    [[ -n "$SERIAL" ]] || return 0
    # One quoted string per call: passing an empty argument through adb
    # shell would drop it, and setprop rejects a missing value.
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_repo ''" >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_open ''" >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_search ''" >/dev/null 2>&1 || true
}
trap clear_smoke_props EXIT

emulator_serial() {
    adb devices 2>/dev/null | awk '$2 == "device" && $1 ~ /^emulator-/ { print $1; exit }'
}

wait_for_boot() {
    local tries=90
    while ((tries-- > 0)); do
        [[ "$(adb -s "$SERIAL" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == "1" ]] && return 0
        sleep 2
    done
    return 1
}

ensure_emulator() {
    SERIAL="$(emulator_serial)"
    if [[ -z "$SERIAL" ]]; then
        log "Booting emulator $AVD headless (log: $RESULTS/emulator.log)"
        setsid nohup emulator -avd "$AVD" -no-snapshot -no-audio -no-window \
            -gpu swiftshader_indirect >"$RESULTS/emulator.log" 2>&1 </dev/null &
        local tries=60
        while ((tries-- > 0)); do
            SERIAL="$(emulator_serial)"
            [[ -n "$SERIAL" ]] && break
            sleep 2
        done
    fi
    [[ -n "$SERIAL" ]] || { echo "No emulator device appeared. See $RESULTS/emulator.log" >&2; exit 1; }
    if ! wait_for_boot; then
        echo "Emulator $SERIAL did not finish booting. See $RESULTS/emulator.log" >&2
        exit 1
    fi
    log "Emulator ready: $SERIAL"
    # Match SETUP.md: animations off keeps taps and screenshots stable.
    adb -s "$SERIAL" shell settings put global window_animation_scale 0 >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell settings put global transition_animation_scale 0 >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell settings put global animator_duration_scale 0 >/dev/null 2>&1 || true
}

build_and_install() {
    if [[ "$SKIP_BUILD" -eq 0 ]]; then
        log "Building x86_64 debug APK (log: $RESULTS/build.log)"
        dx bundle --android --features smoke --package-types apk 2>&1 | tee "$RESULTS/build.log"
    fi
    [[ -f "$APK" ]] || { echo "APK not found at $APK" >&2; exit 1; }
    log "Installing APK on $SERIAL"
    adb -s "$SERIAL" install -r "$APK" >/dev/null
    # Emulator only. ensure_emulator only ever picks an emulator- serial,
    # so this clear can never hit a physical phone.
    adb -s "$SERIAL" shell pm clear "$PKG" >/dev/null
}

set_smoke_props() {
    # Values must not contain single quotes. One quoted string per call
    # keeps empty values intact (see clear_smoke_props).
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_repo '$1'" >/dev/null
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_open '$2'" >/dev/null
    adb -s "$SERIAL" shell "setprop debug.cooklang.smoke_search '$3'" >/dev/null
}

launch() {
    adb -s "$SERIAL" shell am force-stop "$PKG" >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell monkey -p "$PKG" 1 >/dev/null 2>&1 || true
    # SETUP.md: wait about 12 s after launch before interacting, and a
    # System UI ANR dialog may cover the first screenshot. Wait it out.
    sleep 12
}

shot() {
    adb -s "$SERIAL" shell screencap -p "/sdcard/smoke-$1.png" >/dev/null 2>&1 || true
    adb -s "$SERIAL" pull "/sdcard/smoke-$1.png" "$RESULTS/$1.png" >/dev/null 2>&1 || true
    adb -s "$SERIAL" shell rm -f "/sdcard/smoke-$1.png" >/dev/null 2>&1 || true
    echo "screenshot: $RESULTS/$1.png"
}

wait_for_clone() {
    # Polling only times the screenshots. The agent judges them.
    local tries=24
    while ((tries-- > 0)); do
        if adb -s "$SERIAL" shell run-as "$PKG" find . -name '*.cook' 2>/dev/null | grep -q '\.cook'; then
            return 0
        fi
        sleep 5
    done
    return 1
}

save_logcat() {
    adb -s "$SERIAL" logcat -d -t 500 >"$RESULTS/logcat.txt" 2>/dev/null || true
}

ensure_emulator
build_and_install

log "Stage 1: connect $REPO_URL"
set_smoke_props "$REPO_URL" "" ""
launch
shot 01-after-launch
if wait_for_clone; then
    shot 02-recipe-list
else
    shot 02-recipe-list-clone-timeout
    save_logcat
    echo "FAIL: no .cook files landed in app data within 120 s. Screenshots and logcat are in $RESULTS" >&2
    exit 1
fi

if [[ -n "$OPEN_RECIPE" ]]; then
    log "Stage 2: open $OPEN_RECIPE from the saved collection"
    set_smoke_props "$REPO_URL" "$OPEN_RECIPE" ""
    launch
    shot 03-recipe-detail
    log "Stage 2b: system BACK returns to the list"
    adb -s "$SERIAL" shell input keyevent 4 >/dev/null 2>&1 || true
    sleep 3
    shot 04-back-to-list
fi

if [[ -n "$SEARCH_TEXT" ]]; then
    log "Stage 3: search for $SEARCH_TEXT"
    set_smoke_props "$REPO_URL" "" "$SEARCH_TEXT"
    launch
    shot 05-search-results
fi

clear_smoke_props
trap - EXIT
save_logcat

log "Done. Screenshots are in $RESULTS"
ls -1 "$RESULTS"/*.png 2>/dev/null || true
echo "Read every screenshot in $RESULTS and judge it against .agents/skills/android-local-smoke/SKILL.md before reporting."

if [[ "$SHUTDOWN_AFTER" -eq 1 ]]; then
    log "Shutting the emulator down"
    adb -s "$SERIAL" emu kill >/dev/null 2>&1 || true
fi
