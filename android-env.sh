#!/usr/bin/env bash
# Source this file from the project root before using dx or Android tools.
# Also sourced by .github/workflows/ci.yml so pinned versions, toolchain env
# vars, and setup helpers live in one place for local dev and CI.

# Pinned Android toolchain versions ("poor man's lock file").
# The rustls-platform-verifier AAR version is NOT pinned here — it is read
# directly from Cargo.lock by configure_rustls_gradle.
export ANDROID_PLATFORM="android-35"
export ANDROID_BUILD_TOOLS="35.0.0"
export ANDROID_NDK_VERSION="25.2.9519653"
export ANDROID_CMAKE_VERSION="3.22.1"
export ANDROID_API_LEVEL="21"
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

configure_rustls_gradle() {
    local verifier_version
    verifier_version="$(python3 - "$_cooklang_repo_root/Cargo.lock" <<'PY'
import sys, tomllib
lock = tomllib.load(open(sys.argv[1], "rb"))
versions = [p["version"] for p in lock["package"] if p["name"] == "rustls-platform-verifier-android"]
if len(versions) != 1:
    sys.exit(f"expected exactly 1 rustls-platform-verifier-android entry in Cargo.lock, found {versions}")
print(versions[0])
PY
)"
    mkdir -p "$HOME/.gradle/init.d"
    cat > "$HOME/.gradle/init.d/cooklang-rustls-verifier.gradle" <<EOF
allprojects {
    repositories {
        maven { url 'https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/' }
    }
}
gradle.projectsEvaluated {
    def app = rootProject.subprojects.find { it.name == 'app' }
    if (app != null) {
        app.dependencies.add('implementation', 'org.rustls:rustls-platform-verifier:${verifier_version}')
    }
}
EOF
}

# Local GitHub OAuth App Client ID (one line; never commit the file).
_cooklang_env_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
_cooklang_client_id_file="$_cooklang_env_dir/.github-oauth-client-id"
if [[ -z "${GITHUB_OAUTH_CLIENT_ID:-}" && -f "$_cooklang_client_id_file" ]]; then
  IFS= read -r GITHUB_OAUTH_CLIENT_ID < "$_cooklang_client_id_file" || true
  export GITHUB_OAUTH_CLIENT_ID
fi
unset _cooklang_env_dir _cooklang_client_id_file
