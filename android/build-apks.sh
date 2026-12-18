#!/usr/bin/env bash
# Build Qoin.me and QoinWeaver APKs (arm64-v8a) into android/dist/.
#
# Needs: Rust with the aarch64-linux-android target, CMake, JDK 17+,
# and an Android SDK with an NDK (ANDROID_HOME; ANDROID_NDK_HOME or the newest ndk/*).
# Release signing: android/keystore.properties (see app build.gradle.kts), else debug key.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
: "${ANDROID_HOME:?set ANDROID_HOME to your Android SDK}"
ndk=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
tc="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
[[ -x $tc/aarch64-linux-android26-clang ]] || { echo "No NDK clang under $tc"; exit 1; }

export ANDROID_NDK_HOME=$ndk
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$tc/aarch64-linux-android26-clang
export CC_aarch64_linux_android=$tc/aarch64-linux-android26-clang
export AR_aarch64_linux_android=$tc/llvm-ar
# 16 KB pages: required on newer Pixels running Android 15+ in 16 KB mode.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

(cd "$root" && cargo build --locked --release --target aarch64-linux-android -p qoin-android)
mkdir -p "$here/core/src/main/jniLibs/arm64-v8a"
cp "$root/target/aarch64-linux-android/release/libqoin_android.so" "$here/core/src/main/jniLibs/arm64-v8a/"

echo "sdk.dir=$ANDROID_HOME" > "$here/local.properties"
(cd "$here" && ./gradlew --no-daemon -q :qoinme:assembleRelease :qoinweaver:assembleRelease)

mkdir -p "$here/dist"
v=$(grep -m1 versionName "$here/qoinme/build.gradle.kts" | cut -d'"' -f2)
cp "$here/qoinme/build/outputs/apk/release/qoinme-release.apk" "$here/dist/Qoin.me-$v-arm64.apk"
cp "$here/qoinweaver/build/outputs/apk/release/qoinweaver-release.apk" "$here/dist/QoinWeaver-$v-arm64.apk"
(cd "$here/dist" && sha256sum ./*.apk | tee SHA256SUMS)
