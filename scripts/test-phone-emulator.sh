#!/usr/bin/env bash
# Disposable CI emulator only. Never change credentials on a real phone.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" == 1 ]]
pkg=com.kashumirkaiser.tauris.mobile.debug
export TAURIS_EMULATOR_DIR
TAURIS_EMULATOR_DIR=$(mktemp -d)
# Give the launcher, system UI and credential service time to finish booting.
adb shell wm size 720x1280
adb shell wm density 320
adb shell svc power stayon true
adb shell settings put system screen_off_timeout 1800000
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
adb shell svc wifi enable
sleep 24
adb shell locksettings set-pin 2468 >/dev/null
adb install android/app/build/outputs/apk/debug/app-debug.apk
adb install android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --features phone \
  --test phone_emulator -- --ignored --nocapture &
server=$!
trap 'touch "$TAURIS_EMULATOR_DIR/done"' EXIT
for i in {1..90}; do
  [[ -f $TAURIS_EMULATOR_DIR/pair.json ]] && break
  kill -0 "$server"
  sleep 1
done
# Pass the short-lived test invitation through app-private storage, never in logs.
adb shell -T run-as "$pkg" tee test-pair.json < "$TAURIS_EMULATOR_DIR/pair.json" >/dev/null
adb shell am instrument -w -e fixture true "$pkg.test/androidx.test.runner.AndroidJUnitRunner" | tee "$TAURIS_EMULATOR_DIR/output"
touch "$TAURIS_EMULATOR_DIR/done"
adb logcat -d -s TaurisTest:I AndroidRuntime:E chromium:E BiometricPrompt:D BiometricService:D keystore2:W | tail -90
wait "$server"
# An upgrade must install over the same package and key.
adb install -r android/app/build/outputs/apk/debug/app-debug.apk

# Also launch the minified release with a disposable emulator signature.
# The real signing key never leaves the private build machine.
tools="$ANDROID_HOME/build-tools/36.0.0"
release=com.kashumirkaiser.tauris.mobile
keytool -genkeypair -alias smoke -keystore "$TAURIS_EMULATOR_DIR/test.p12" -storetype PKCS12 \
  -storepass android -dname "CN=Disposable emulator only" -keyalg RSA -validity 1
"$tools/apksigner" sign --ks "$TAURIS_EMULATOR_DIR/test.p12" --ks-pass pass:android \
  --out "$TAURIS_EMULATOR_DIR/smoke.apk" android/app/build/outputs/apk/release/app-release-unsigned.apk
adb install "$TAURIS_EMULATOR_DIR/smoke.apk"
adb shell am start -W -n "$release/.MainActivity"
sleep 3
adb shell pidof "$release"
adb install -r "$TAURIS_EMULATOR_DIR/smoke.apk"
grep -qE 'OK \(3 tests\)' "$TAURIS_EMULATOR_DIR/output"
