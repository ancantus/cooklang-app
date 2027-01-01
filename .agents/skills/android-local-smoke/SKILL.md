---
name: android-local-smoke
description: Run local emulator smoke tests for the Cooklang Android app and record results against the smoke checklist. Use after finishing a user-visible feature, when asked to verify, QA, or test the app locally, or when adding a smoke step for a new feature.
---

# Android local smoke test

This skill is the local test loop for agents. It runs the app on the
emulator through the T3 device tools, connects it to the test
repository `ancantus/cooklang-recipes`, and produces screenshots that
the agent reads and judges against the checklist in
[checklist.md](checklist.md). The point is to catch broken features
and major regressions before the user does manual QA. The T3 device
tools are required for this skill. There is no fallback route:
if the device tools are unavailable, stop and tell the user.

## Rules

- Run this after every user-visible feature change and report pass or
  fail per checklist ID, with the screenshots as evidence. If a run
  cannot finish, say which step failed. Never report a pass without
  looking at the screenshots.
- Every new feature adds or updates a row in [checklist.md](checklist.md)
  in the same change. No row, not done.
- Emulator only. Never run this against a physical phone. Clearing app
  data is allowed on the emulator copy only.
- The test repository is read-only for this purpose. Connect and
  refresh are fine. Never push to it.
- Look at the screen with `device_screenshot` at each stage. T3 Code
  returns the PNG to you directly, so judging needs no saved files.
  When you want a durable evidence file for the report, save one with
  the bound command's screenshot subcommand under
  `smoke-results/<timestamp>/` in the worktree. That folder is
  gitignored. Name files by stage, for example `02-recipe-list.png`.

## How to run

Use the T3 device tools. They boot the emulator into the user's
Device panel and give exact taps and text entry through accessibility
references. If `device_list` fails or does not list the
`Cooklang_API_35` emulator, stop at once and tell the user the device
tools are unavailable. Do not improvise another way to drive the
emulator.

1. Host logic tests first:

   ```sh
   cargo test --no-default-features
   ```

2. Build the emulator debug APK from the project root:

   ```sh
   source ./android-env.sh
   dx bundle --android --features smoke --package-types apk
   ```

   The `smoke` feature compiles in the debug property hook. Normal
   and release builds never include it. Do not use
   `cfg(debug_assertions)` for this: the Dioxus Android profile
   compiles with debug assertions off, so the hook would be missing
   from the APK entirely.

   Artifact:
   `target/dx/cooklang-client-android/debug/android/app/app/build/outputs/apk/debug/app-debug.apk`

3. Call `device_list`, then `device_open` for the `Cooklang_API_35`
   device on the local host. `device_open` returns the bound
   `agent-device` command for this session. Use that exact path for
   every launch, tap, text entry, and back action. Use
   `device_screenshot` to look at the screen, and the bound command's
   screenshot subcommand only when you want a saved evidence file.

4. Install the APK with the bound command, then set up the run state
   with adb. adb is fine for install and test setup:

   ```sh
   <agent-device> install org.cooklang.client <apk-path>
   adb -s <serial> shell pm clear org.cooklang.client
   adb -s <serial> shell setprop debug.cooklang.smoke_repo https://github.com/ancantus/cooklang-recipes
   ```

   The serial is the emulator id returned by `device_open`, for
   example `emulator-5554`.

5. Launch stage 1 and wait for the clone:

   ```sh
   <agent-device> open org.cooklang.client --relaunch
   ```

   Wait about 12 seconds after first launch. Dismiss a System UI ANR
   dialog with the bound command's alert handling if one appears.
   Look at the recipe list with `device_screenshot`. Then set
   `debug.cooklang.smoke_open` to `recipes/Guacamole.cook`, relaunch
   with `open ... --relaunch`, and look at the detail screen. Send
   system back with the bound command and look at the list again.
   For search, clear `smoke_open`, set `debug.cooklang.smoke_search`,
   relaunch, and look again. Save an evidence PNG with the bound
   command's screenshot subcommand whenever the report needs a file.

6. Judge each checklist ID from what you saw. Clear the smoke
   properties when done. Pass each setprop call as one quoted shell
   string, or an empty value is dropped and setprop rejects the call:

   ```sh
   adb -s <serial> shell "setprop debug.cooklang.smoke_repo ''"
   adb -s <serial> shell "setprop debug.cooklang.smoke_open ''"
   adb -s <serial> shell "setprop debug.cooklang.smoke_search ''"
   ```

Prefer snapshot references over coordinates:
`<agent-device> snapshot -i` lists tappable elements. Use coordinates
only when a snapshot has no usable reference.

## Debug smoke properties

The app reads these Android system properties only in builds made
with `--features smoke`. Normal and release builds never read them.
Values must not contain spaces.

| Property | Effect |
| --- | --- |
| `debug.cooklang.smoke_repo` | On a fresh launch with no saved collection, connect this repository URL. |
| `debug.cooklang.smoke_open` | After a collection loads, open the recipe with this path or exact title. |
| `debug.cooklang.smoke_search` | After a collection loads, set the search box to this text. |

Auth injection will use the same namespace. Reserve
`debug.cooklang.smoke_auth_token` for a test token once private
repository support lands. Inject it from a secret the user provides,
on the emulator only. Never commit it, print it, or log it. Clear it
when the run ends. The planned wiring point is the token parameter
that `clone_github_repository` already accepts. Until the private
repository feature exists, that property is reserved, not implemented.

## Smoke checklist

The checklist lives in [checklist.md](checklist.md). Read it before a
run, judge each ID against it, and add new rows there.

## Adding a smoke test for a new feature

1. Add a row to [checklist.md](checklist.md) in the same change as the feature.
   Give it the next S number. Write steps a fresh agent can follow and
   the exact visible result that counts as pass.
2. Add automation where it fits: a new smoke property, or a device
   step using snapshot references. Note the mechanism in the Status
   column.
3. Run the new step plus S1 to S4. Report results per ID with
   screenshot paths.

## Known quirks

- Emulator boot takes 60 to 90 seconds when cold. First launch needs
  about 12 seconds before interacting.
- This host has 7.6 GiB RAM. The `Cooklang_API_35` AVD is configured
  with `hw.ramSize=1536` and 2 cores to leave room for the build.
  Check `free -h` before running a build and the emulator at the same
  time. If available memory is under about 1 GiB, shut the emulator
  down until the build finishes.
- A System UI "isn't responding" dialog can cover the first
  screenshot. Dismiss it and retake the shot.
- Screenshot tap coordinates from `SETUP.md` are scaled. Prefer
  snapshot references. If you must tap by coordinate from a
  screenshot, multiply by 1.2.
- A settled diff replaces the snapshot ref frame. References from
  before a press go stale and the next press fails. Run a fresh
  `snapshot -i` before every press and use the refs it issues.
- The smoke properties exist so a run never types the repository URL
  into the WebView.
- Never send system BACK while the keyboard is up. Send BACK on the
  detail screen, where no keyboard is open.
