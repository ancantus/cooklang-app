# Agent notes

This is an **Android-only** Dioxus app (`org.cooklang.client`). There is no supported host/desktop Linux build.

- Do **not** run plain `cargo build`, `cargo check`, `cargo test`, or `cargo clippy` on the host (default features). That compiles the Dioxus desktop/WebKitGTK dependency tree and fails with pkg-config errors (`gobject-2.0`, `gtk+-3.0`, `webkit2gtk-4.1`, … not found). This failure is **expected, not a bug**: don't install `dnf` header packages to chase it, and don't report it as a build failure in summaries.
- Host-side verification: `cargo test --no-default-features` (exercises `src/lib.rs` logic only).
- Full app builds go through Dioxus for Android: `source ./android-env.sh && dx bundle --android --package-types apk`. `src/ui.rs` is compiled into the Android binary by that build, not by a host `cargo` invocation.
- For physical phone deployment over wireless ADB, follow `.agents/skills/android-wireless-deploy/SKILL.md`.
- Before handing back user-visible feature work, run the emulator smoke tests in `.agents/skills/android-local-smoke/SKILL.md` and report results per checklist ID with screenshots. Every new feature adds a row to `.agents/skills/android-local-smoke/checklist.md` in the same change. The T3 device tools are required for smoke runs; if they are unavailable, stop and tell the user.

See the "Android-only" note at the top of `README.md` and the emulator workflow notes in `SETUP.md`.
