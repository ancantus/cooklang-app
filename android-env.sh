#!/usr/bin/env bash
# Source this file from the project root before using dx or Android tools.
export JAVA_HOME="/usr/lib/jvm/java-17-temurin-jdk"
export ANDROID_HOME="/home/restep/Android/sdk"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export NDK_HOME="$ANDROID_HOME/ndk/25.2.9519653"
export PATH="$JAVA_HOME/bin:$HOME/.cargo/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$PATH"

# Local GitHub OAuth App Client ID (one line; never commit the file).
_cooklang_env_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
_cooklang_client_id_file="$_cooklang_env_dir/.github-oauth-client-id"
if [[ -z "${GITHUB_OAUTH_CLIENT_ID:-}" && -f "$_cooklang_client_id_file" ]]; then
  IFS= read -r GITHUB_OAUTH_CLIENT_ID < "$_cooklang_client_id_file" || true
  export GITHUB_OAUTH_CLIENT_ID
fi
unset _cooklang_env_dir _cooklang_client_id_file
