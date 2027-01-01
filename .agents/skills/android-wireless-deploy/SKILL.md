---
name: android-wireless-deploy
description: Deploy Android debug builds to a physical device over ADB Wi-Fi. Use when asked to build, install, update, or verify an Android app on a phone.
---

# Android wireless deploy

Deploy a debug build to a physical Android device over wireless ADB. Do not use USB unless the user asks. Follow the project's documented build workflow and do not change build configuration just to make deployment easier.

## Discover the app

- Find the project root and read its `AGENTS.md`, README, and setup notes that cover Android builds.
- Identify the Android application ID, intended debug variant, build command, and artifact path before building.
- Check for multiple modules or applications. Ask only when the intended app or variant cannot be determined from project files and the user's request.
- Prefer the project's documented workflow. For Gradle projects, inspect settings and module build files, then use the Gradle wrapper. For Dioxus projects, follow their Android target and environment instructions. Do not run host `cargo build` or `cargo check` for Android-only projects.
- For this Cooklang Dioxus project, use `scripts/deploy_cooklang_android.sh` from the project root. It sources `android-env.sh`, builds the documented arm64 debug APK, checks package ID and ABI, installs with `adb install -r`, and verifies the installed package. Set `ADB_SERIAL` when more than one wireless device is connected. Pass `--launch` only when the user asked to launch the app.

## Connect wirelessly

- Check `adb devices -l` first and reuse an existing wireless connection.
- If platform tools are missing from `PATH`, check the project's environment setup and SDK location before asking the user to install anything.
- **Assume wireless pairing is already set up**. Only guide pairing if:
  - A wired ADB connection is enabled (check `adb devices`), or
  - The user explicitly reports pairing has expired.
- Wireless pairing can expire automatically. If wired ADB works but wireless doesn't pair, ask the user to re-enable Wireless debugging and provide the new pairing address, port, and code.
- Use `adb pair HOST:PAIRING_PORT CODE`, then `adb connect HOST:DEBUG_PORT`. Do not treat a Tailscale port or the pairing port as the debugging port.
- Do not try USB as a fallback. If wireless pairing or connection fails, report the exact failure and give the minimum steps to reconnect.
- Select the intended device explicitly when multiple devices are listed. Do not install to an emulator when the request is for a physical phone.

## Build, install, and verify

- Build the identified debug variant without cleaning first. Capture build failures and stop; do not attempt unrelated fixes.
- Check the APK application ID and device-compatible ABI before installing.
- Install or update with `adb -s SERIAL install -r APK`. Never uninstall the app or clear its data as a fallback.
- If signing incompatibility blocks the update, explain the failure and ask before any destructive action.
- Verify success with `adb shell pm path APPLICATION_ID` and `adb shell dumpsys package APPLICATION_ID`. Report the installed version only after these commands confirm it.
- Launch only when requested. Force-stop, capture logcat, take screenshots, or inspect crash details only when requested.

## Cooklang build detail

`android-env.sh` sets `ANDROID_API_LEVEL=24`, which matches the generated Android app's `minSdk`. Keep the API used by the Rust linker and native C compiler aligned. API 21 caused AWS-LC to reference `stdin` and `stderr` symbols that its API 21 link did not provide. The deployment script sources this file before invoking Dioxus.

## Multi-ABI Android builds

Use the `--target` flag (not `--client-target`) to specify the native Rustc target triple for Android:

```bash
source ./android-env.sh
dx bundle --android --package-types apk --target aarch64-linux-android
```

The `--target aarch64-linux-android` flag produces arm64-v8a native libraries. Without it, the Android bundler defaults to x86_64, which is incompatible with most physical devices. For a multi-ABI APK containing both arm64-v8a and x86_64, run the build twice (once for each target) and combine the `lib/` folders, or configure ABI filters in the generated `build.gradle.kts` if supported by your DX version.

Do not confuse `--target` (Rustc platform triple for native libraries) with `--client-target` (which does not affect Android bundler targets).
