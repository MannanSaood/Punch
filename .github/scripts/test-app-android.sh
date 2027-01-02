#!/usr/bin/env bash
# Starts an Android emulator, installs the app and drives it, with `punch` on
# this computer as the other device. For CI: needs KVM and the Android SDK.
# Usage: test-app-android.sh <basic.apk> <full.apk> <punch> <punch-server> <folder for screenshots>
set -euo pipefail
apk=$(realpath "$1") full=$(realpath "$2") punch=$(realpath "$3") server=$(realpath "$4") shots=$5
sdk=$ANDROID_HOME
tools=$sdk/cmdline-tools/latest/bin
image='system-images;android-35;google_apis;x86_64'

yes | "$tools/sdkmanager" --licenses > /dev/null || true
# The image is large, and downloads break off now and then.
for try in 1 2 3; do
    "$tools/sdkmanager" emulator platform-tools "$image" > /dev/null && break
    [ "$try" != 3 ]
done
export PATH=$sdk/platform-tools:$PATH
# The two tools do not look in the same place by themselves.
export ANDROID_AVD_HOME=${RUNNER_TEMP:-/tmp}/avd
mkdir -p "$ANDROID_AVD_HOME"
echo no | "$tools/avdmanager" create avd --force --name punch --package "$image" --device pixel_6
app=$(realpath "$(dirname "$0")/../../apps/punch-app")
emulator=
trap 'adb emu kill || true' EXIT
# Usage: begin <text of the QR code that its camera sees>. It reads the picture
# only once.
begin() {
    node "$app/test/qr-picture.ts" "$ANDROID_AVD_HOME/camera.png" "$1"
    "$sdk/emulator/emulator" -avd punch -no-window -no-audio -no-boot-anim -no-snapshot \
        -camera-back "imagefile:$ANDROID_AVD_HOME/camera.png" -camera-front none \
        -gpu swiftshader_indirect -memory 3072 > emulator.txt 2>&1 &
    emulator=$!
    if ! timeout 300 adb wait-for-device shell \
        'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done'; then
        tail -50 emulator.txt
        df -h .
        exit 1
    fi
}
begin 'https://example.com/PUNCH:7421-K7M-Q2X'
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
adb shell settings put secure show_ime_with_hard_keyboard 1
# Otherwise it stays with mobile data if that is ready first, and then Punch asks more.
adb shell svc data disable

PUNCH_PORT=18470 "$server" &
# With every permission, so that no question of Android is in the way.
# The connection is lost now and then, also in the middle of this.
for try in 1 2 3; do
    timeout 120 adb wait-for-device || true
    timeout 180 adb install -r -g "$apk" && break
    [ "$try" != 3 ]
    sleep 5
done
adb logcat -G 16M
adb logcat -c
cd "$app"
worked=true
drive() {
    node test/drive.ts --adb --punch "$punch" --server ws://127.0.0.1:18470 --shots "$shots" "$@"
}
drive --camera --full "$full" || worked=false
{
    # From before the test restarted the phone, if it came that far.
    adb shell cat /sdcard/Download/before.txt 2> /dev/null || true
    adb logcat -d || true
} > "$shots/logcat.txt"
if ! $worked; then
    grep -E "RustStdoutStderr|Tauri/|AndroidRuntime|DEBUG  |chromium|(ActivityManager|ActivityTaskManager|ForegroundService).*mannansaood" "$shots/logcat.txt" \
        | cut -c1-400 | tail -200
    exit 1
fi

adb shell sync
adb emu kill
wait "$emulator" || true
begin 'PUNCH:7421-K7M-Q2X'
# Once, Android did not know the app any more after this start.
adb install -r -g "$apk"
drive --scan 7421-K7M-Q2X || {
    adb logcat -d > "$shots/logcat-scan.txt" || true
    exit 1
}
