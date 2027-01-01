#!/usr/bin/env bash
# Starts an emulator of an Android TV, installs the app and drives it with the
# keys of a remote control. For CI: needs KVM and the Android SDK.
# Usage: test-app-tv.sh <app.apk> <punch> <punch-server> <folder for screenshots>
set -euo pipefail
apk=$(realpath "$1") punch=$(realpath "$2") server=$(realpath "$3") shots=$4
sdk=$ANDROID_HOME
tools=$sdk/cmdline-tools/latest/bin
image='system-images;android-36;android-tv;x86_64'

yes | "$tools/sdkmanager" --licenses > /dev/null || true
# The image is large, and downloads break off now and then.
for try in 1 2 3; do
    "$tools/sdkmanager" emulator platform-tools "$image" > /dev/null && break
    [ "$try" != 3 ]
done
export PATH=$sdk/platform-tools:$PATH
export ANDROID_AVD_HOME=${RUNNER_TEMP:-/tmp}/avd
mkdir -p "$ANDROID_AVD_HOME" "$shots"
echo no | "$tools/avdmanager" create avd --force --name tv --package "$image" --device tv_1080p
"$sdk/emulator/emulator" -avd tv -no-window -no-audio -no-boot-anim -no-snapshot \
    -gpu swiftshader_indirect -memory 2048 > emulator-tv.txt 2>&1 &
emulator=$!
PUNCH_PORT=18470 "$server" &
signalling=$!
# The next test starts both again, and the image needs a lot of room.
end() {
    adb logcat -d > "$shots/logcat-tv.txt" || true
    adb emu kill || true
    wait "$emulator" || true
    kill "$signalling" || true
    "$tools/avdmanager" delete avd --name tv || true
    "$tools/sdkmanager" --uninstall "$image" > /dev/null || true
}
trap end EXIT
if ! timeout 300 adb wait-for-device shell \
    'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done'; then
    tail -50 emulator-tv.txt
    exit 1
fi
adb install -g "$apk"
adb logcat -G 16M
cd "$(dirname "$0")/../../apps/punch-app"
node test/drive.ts --adb --television --punch "$punch" --server ws://127.0.0.1:18470 --shots "$shots" || {
    adb logcat -d | grep -E "RustStdoutStderr|Tauri/|AndroidRuntime|DEBUG  |chromium" | cut -c1-400 | tail -150
    exit 1
}
