#!/usr/bin/env bash
# Ephemeral GitHub Actions runner. Never point this test at a user's device.
set -euo pipefail
cd "$(dirname "$0")/.."
test "${GITHUB_ACTIONS:-}" = true
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/build-tools/35.0.0:$PATH"
export ANDROID_JAR="$ANDROID_HOME/platforms/android-35/android.jar"
image="system-images;android-35;google_apis;x86_64"
sdkmanager --install "platforms;android-35" "build-tools;35.0.0" "emulator" "$image" >/dev/null
echo no | avdmanager create avd --name qnaCheck -k "$image" --force
if [[ -e /dev/kvm && ! -w /dev/kvm ]]; then
    sudo chgrp "$(id -gn)" /dev/kvm
    sudo chmod g+rw /dev/kvm
fi
export ANDROID_SERIAL=emulator-5554
emulator -avd qnaCheck -port 5554 -no-window -no-snapshot -no-audio -no-boot-anim -gpu swiftshader_indirect -memory 2048 -cores 2 > "$RUNNER_TEMP/emulator.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
export STORE="$RUNNER_TEMP/test.p12" STORE_PASS="$(openssl rand -hex 24)"
keytool -genkeypair -keystore "$STORE" -storepass:env STORE_PASS -alias disposable -keyalg RSA -keysize 2048 -validity 1 -dname "CN=Ephemeral emulator"
SMOKE=1 ABI=x86_64 bash build.sh
for i in {1..120}; do
    kill -0 "$pid" 2>/dev/null || { tail -50 "$RUNNER_TEMP/emulator.log"; exit 1; }
    [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
    sleep 2
done
adb shell input keyevent 82
adb install out/QoinMe.apk
timeout 200 adb shell am instrument -w dev.finux.qoin.genesis/dev.finux.qoin.Smoke | tee "$RUNNER_TEMP/smoke.log"
grep -q FROST_QNA_PASS "$RUNNER_TEMP/smoke.log"
