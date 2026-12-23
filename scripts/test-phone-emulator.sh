#!/usr/bin/env bash
# Disposable CI emulator only. Never change credentials on a real phone.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" == 1 ]]
pkg=com.kashumirkaiser.tauris.mobile.debug
export TAURIS_EMULATOR_DIR
TAURIS_EMULATOR_DIR=$(mktemp -d)
adb shell svc wifi enable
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
adb logcat -d -s TaurisTest:I AndroidRuntime:E chromium:E | tail -60
wait "$server"
grep -qE 'OK \(3 tests\)' "$TAURIS_EMULATOR_DIR/output"
# An upgrade must install over the same package and key.
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
