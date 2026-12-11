#!/bin/sh
# Runs `cargo tauri android <args>` with the Android toolchain:
#   - Rust from rustup, which has the Android standard libraries (a distribution's own `rust`
#     package usually has none; rustup's ~/.cargo/bin goes first in PATH for this run only),
#   - the Android SDK (ANDROID_HOME, default ~/Android/Sdk) and its newest NDK (NDK_HOME).
#
# Examples:
#   scripts/android.sh init
#   scripts/android.sh dev                      # on a running emulator or a connected phone
#   scripts/android.sh build --apk --target aarch64   # signed with ~/.android/blether-release.jks
set -eu

: "${ANDROID_HOME:=$HOME/Android/Sdk}"
if [ -z "${NDK_HOME:-}" ]; then
    NDK_HOME=$(ls -d "$ANDROID_HOME"/ndk/*/ 2>/dev/null | sort -V | tail -n 1)
    NDK_HOME=${NDK_HOME%/}
fi
if [ -z "$NDK_HOME" ] || [ ! -d "$NDK_HOME" ]; then
    echo "no Android NDK in $ANDROID_HOME/ndk (install one: sdkmanager \"ndk;<version>\")" >&2
    exit 1
fi
CARGO_BIN=${CARGO_HOME:-$HOME/.cargo}/bin
if [ ! -x "$CARGO_BIN/rustup" ]; then
    echo "rustup not found in $CARGO_BIN (https://rustup.rs; then: rustup target add aarch64-linux-android x86_64-linux-android)" >&2
    exit 1
fi
export ANDROID_HOME NDK_HOME PATH="$CARGO_BIN:$PATH"

# Release signing (app/build.gradle.kts): the keystore made for Blether, if it is here and
# nothing else was given.
if [ -z "${BLETHER_KEYSTORE:-}" ] && [ -f "$HOME/.android/blether-release.jks" ] && [ -f "$HOME/.android/blether-release.pass" ]; then
    BLETHER_KEYSTORE=$HOME/.android/blether-release.jks
    BLETHER_KEYSTORE_PASSWORD=$(cat "$HOME/.android/blether-release.pass")
    export BLETHER_KEYSTORE BLETHER_KEYSTORE_PASSWORD
fi

cd "$(dirname "$0")/.."

# A build made here gets the release's versionCode (scripts/android-version-code.sh), so it
# installs over the CI build of the same version, unless a --config was given.
if [ "${1:-}" = build ] && ! printf '%s\n' "$@" | grep -q -e '^--config'; then
    version=$(jq -r .version src-tauri/tauri.conf.json)
    code=$(scripts/android-version-code.sh "$version")
    shift
    exec cargo tauri android build --config "{\"bundle\":{\"android\":{\"versionCode\":$code}}}" "$@"
fi
exec cargo tauri android "$@"
