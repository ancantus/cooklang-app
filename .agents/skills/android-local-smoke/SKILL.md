---
name: android-local-smoke
description: Run local emulator smoke tests for the Cooklang Android app and record results against the smoke checklist. Use after finishing a user-visible feature, when asked to verify, QA, or test the app locally, or when adding a smoke step for a new feature.
---

# Android local smoke test

This skill is the local test loop for agents. It runs the app on the
headless emulator, connects it to the test repository
`ancantus/cooklang-recipes`, and produces screenshots that the agent
reads and judges against the checklist below. The point is to catch
broken features and major regressions before the user does manual QA.

## Rules

- Run this after every user-visible feature change and report pass or
  fail per checklist ID, with the screenshots as evidence. If a run
  cannot finish, say which step failed. Never report a pass without
  looking at the screenshots.
- Every new feature adds or updates a row in the checklist in the same
  change. No row, not done.
- Emulator only. Never run this against a physical phone. Clearing app
  data is allowed on the emulator copy only.
- The test repository is read-only for this purpose. Connect and
  refresh are fine. Never push to it.
- Keep screenshots and logs under `smoke-results/<timestamp>/` in the
  worktree. That folder is gitignored. Name files by stage, for
  example `02-recipe-list.png`.

## How to run in T3 Code

Use the T3 device tools when they are available. They boot the
emulator into the user's Device panel and give exact taps and text
entry through accessibility references.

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

3. Call `device_list`. If it fails with device access turned off, the
   user must enable **Device hub** and **Agent device access** in
   Settings > Integrations > Devices, then start a new session. If it
   works, call `device_open` for the `Cooklang_API_35` device on the
   local host. `device_open` returns the bound `agent-device` command
   for this session. Use that exact path for every launch, tap, text
   entry, back action, and CLI screenshot.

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
   Screenshot the recipe list. Then set
   `debug.cooklang.smoke_open` to `recipes/Guacamole.cook`, relaunch
   with `open ... --relaunch`, and screenshot the detail screen. Send
   system back with the bound command and screenshot the list again.
   For search, clear `smoke_open`, set `debug.cooklang.smoke_search`,
   relaunch, and screenshot.

6. Read every screenshot. Judge each checklist ID below. Clear the
   smoke properties when done:

   ```sh
   adb -s <serial> shell setprop debug.cooklang.smoke_repo ""
   adb -s <serial> shell setprop debug.cooklang.smoke_open ""
   adb -s <serial> shell setprop debug.cooklang.smoke_search ""
   ```

Prefer snapshot references over coordinates:
`<agent-device> snapshot -i` lists tappable elements. Use coordinates
only when a snapshot has no usable reference.

## Fallback: standalone script

When device tools are unavailable in a session, use
`scripts/smoke_test.sh` from the project root. It reuses or boots the
headless emulator, builds, installs, clears emulator app data, sets
the smoke properties, launches each stage, and saves screenshots to
`smoke-results/<timestamp>/`. It also clears the properties on exit.

```sh
scripts/smoke_test.sh                  # connect, list, open Guacamole, back
scripts/smoke_test.sh --search guacamole
scripts/smoke_test.sh --skip-build     # reuse the last APK
scripts/smoke_test.sh --shutdown       # stop the emulator at the end
```

The script fails on its own steps (boot, build, install, clone not
landing in app data). The pass or fail verdict on the UI is still
yours, from the screenshots.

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

The test repository is
`https://github.com/ancantus/cooklang-recipes`. It is public and holds
20 `.cook` files under `recipes/`, including `Guacamole.cook` and
`Slow Cooker Chili.cook`.

| ID | Feature | Steps | Expected on screenshot | Status |
| --- | --- | --- | --- | --- |
| S1 | Connect and clone | Fresh install, `smoke_repo` set to the test repository, launch, wait for clone | Recipe list from `ancantus/cooklang-recipes` with 20 recipes, including Guacamole and Slow Cooker Chili. No error banner. | Script stage 1, device stage 1 |
| S2 | Recipe detail | Set `smoke_open` to `recipes/Guacamole.cook`, relaunch | Guacamole detail: title, tags including mexican, servings metadata, ingredient list, method steps. No parse error notice. | Script stage 2, device stage 2 |
| S3 | Search | Set `smoke_search` to `guacamole`, relaunch. Then set it to `mexican`, relaunch | Title search leaves only the matching recipe. Tag search includes Guacamole. List stays usable. | Script stage 3 for title, device step for tag |
| S4 | Back navigation | On the S2 detail screen, send system BACK. Screenshot. Relaunch and send BACK on the list | BACK on detail returns to the list. BACK on the list backgrounds the app. Relaunch restores the list. | Script stage 2b covers detail, device step covers list |
| S5 | Timers (unit conversion by button press) | Open `recipes/Slow Cooker Chili.cook` via `smoke_open` (quoted setprop handles the spaces). Snapshot, press the `⏱ beef · 8:00` pill. Wait, snapshot and screenshot. Press pause, wait 4 seconds, snapshot and screenshot. Press +1′, snapshot. Press restart, snapshot and screenshot. Press dismiss, snapshot and screenshot | Started: chip in the timer bar counts down from 8:00 and the pill shows the live remaining time. Paused: value frozen across snapshots, button flips to ▶. +1′ while paused adds exactly 60 seconds (7:14 to 8:14 in the verification run). Restart counts down again from the full total including the added minute (9:00). Dismiss removes the chip and the pill returns to idle `8:00`. The detail header also shows the converted metadata total, `Total 480 min` for `time: 8 hours` | Device step, verified by a full device run |
| S6 | Refresh | On the list, tap Refresh. Screenshot during and after | List reloads with the same recipes. No error banner. | Device step |
| S7 | Disconnect | On the list, tap Disconnect. Screenshot. Relaunch | Connect screen with the repository field. Relaunch stays on the connect screen. | Device step |
| S8 | Restore saved collection | After S1, relaunch with no smoke properties | Recipe list appears from the saved checkout right away, marked stale until the update check runs. | Implicit in stage 2 launches, screenshot `03-recipe-detail` proves it |
| S9 | Error state | Connect `ancantus/does-not-exist-smoke-test` from the connect screen | Error notice with a readable message. App stays on the connect screen and stays responsive. | Device step |
| S10 | Quantity display modes (Auto, Volume, Weight) | Open `recipes/Pumpkin Bread.cook` via `smoke_open`. Screenshot Auto. Snapshot, press **Weight**, screenshot. Fresh snapshot, press **Volume**, screenshot. Fresh snapshot, press **Auto**, screenshot | Auto (default) shows authored amounts. Weight converts volume-authored rows to grams: granulated sugar 260 g, butter 75 g, all-purpose flour 200 g, water 80 g, with converted styling. Unknown-density rows carry the ≈ marker in Weight (ground cinnamon, ground cloves, canned pumpkin). Volume restores the authored cup and spoon amounts for this recipe. Counts without units (eggs) never change. The mode segment highlight follows the last press. | Device step, verified by a full device run. Plural units (`cups`, `lbs`) must convert too; that was a defect the first run caught |

## Adding a smoke test for a new feature

1. Add a row to the checklist above in the same change as the feature.
   Give it the next S number. Write steps a fresh agent can follow and
   the exact visible result that counts as pass.
2. Add automation where it fits: a script stage in
   `scripts/smoke_test.sh`, a new smoke property, or a device step
   using snapshot references. Note the mechanism in the Status column.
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
- In the fallback script, typing goes through adb and gets mangled.
  The smoke properties exist so the script never types the URL.
- Never send system BACK while the keyboard is up in the fallback
  flow. The script only sends BACK on the detail screen, where no
  keyboard is open.
