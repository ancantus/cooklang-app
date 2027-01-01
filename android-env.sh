#!/usr/bin/env bash
# Source this file from the project root before using dx or Android tools.
# Also sourced by .github/workflows/ci.yml so pinned versions, toolchain env
# vars, and setup helpers live in one place for local dev and CI.

# Pinned Android toolchain versions ("poor man's lock file").
export ANDROID_PLATFORM="android-35"
export ANDROID_BUILD_TOOLS="35.0.0"
export ANDROID_NDK_VERSION="25.2.9519653"
export ANDROID_CMAKE_VERSION="3.22.1"
# Keep native compilation and linking at the app's minSdk. Bionic exposes
# stdin and stderr as libc symbols starting at API 23.
export ANDROID_API_LEVEL="24"
export DIOXUS_CLI_VERSION="0.7.10"

# Respect pre-set paths (e.g. from GitHub Actions setup steps).
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-temurin-jdk}"
export ANDROID_HOME="${ANDROID_HOME:-/home/restep/Android/sdk}"
export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-$ANDROID_HOME}"
export NDK_HOME="${NDK_HOME:-$ANDROID_HOME/ndk/$ANDROID_NDK_VERSION}"
export PATH="$JAVA_HOME/bin:$HOME/.cargo/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

# NDK clang/linker env vars for plain `cargo clippy` / `cargo doc` targeting
# aarch64-linux-android (cc-rs does not auto-discover the NDK like dx does).
_cooklang_ndk_bin="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$_cooklang_ndk_bin/aarch64-linux-android${ANDROID_API_LEVEL}-clang"
export CXX_aarch64_linux_android="$_cooklang_ndk_bin/aarch64-linux-android${ANDROID_API_LEVEL}-clang++"
export AR_aarch64_linux_android="$_cooklang_ndk_bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$_cooklang_ndk_bin/aarch64-linux-android${ANDROID_API_LEVEL}-clang"
unset _cooklang_ndk_bin

_cooklang_repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

install_android_sdk() {
    sdkmanager \
        'platform-tools' \
        "platforms;$ANDROID_PLATFORM" \
        "build-tools;$ANDROID_BUILD_TOOLS" \
        "ndk;$ANDROID_NDK_VERSION" \
        "cmake;$ANDROID_CMAKE_VERSION" \
        "$@"
}

install_dioxus_cli() {
    cargo install dioxus-cli --version "$DIOXUS_CLI_VERSION" --locked
}
# Local GitHub OAuth App Client ID (one line; never commit the file).
_cooklang_env_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
_cooklang_client_id_file="$_cooklang_env_dir/.github-oauth-client-id"
if [[ -z "${GITHUB_OAUTH_CLIENT_ID:-}" && -f "$_cooklang_client_id_file" ]]; then
  IFS= read -r GITHUB_OAUTH_CLIENT_ID < "$_cooklang_client_id_file" || true
  export GITHUB_OAUTH_CLIENT_ID
fi
unset _cooklang_env_dir _cooklang_client_id_file
