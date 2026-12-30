#!/usr/bin/env bash
# Installs what `tauri build` made, sees that the app starts and keeps running,
# and removes it again. Copies the installers and their checksums to
# `installers`. Changes the computer, so only for CI.
#
#   test-app-installer.sh <the folder "bundle">
set -euo pipefail
[ "${CI:-}" = true ] || { echo "this installs programs; only for CI" >&2; exit 1; }

bundle=$1
export PUNCH_HOME=$RUNNER_TEMP/punch-home PUNCH_KEY_STORE=file
mkdir -p installers "$PUNCH_HOME"

# The app must still run after a while, and must have made its folder.
keeps_running() {
  "$@" &
  local app=$!
  sleep 15
  # A second one hands over its files and ends. Not on macOS, where the system
  # sees to it that there is only one.
  if [ "$RUNNER_OS" = Windows ]; then
    echo hello >"$RUNNER_TEMP/hello.txt"
    timeout 15 "$@" --send "$(cygpath -w "$RUNNER_TEMP/hello.txt")" || { echo "a second one keeps running" >&2; exit 1; }
  fi
  sleep 5
  kill -0 "$app" || { echo "it ended by itself: $*" >&2; exit 1; }
  [ -n "$(ls -A "$PUNCH_HOME")" ] || { echo "it did not get far: $*" >&2; exit 1; }
  kill "$app"
  wait "$app" 2>/dev/null || true
  rm -rf "$PUNCH_HOME"
  mkdir -p "$PUNCH_HOME"
}

case $RUNNER_OS in
  Windows)
    cp "$bundle"/nsis/*.exe installers/
    run='HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
    send='HKCU\Software\Classes\*\shell\Punch'
    export MSYS2_ARG_CONV_EXCL='*'
    setup=$(cygpath -w "$(ls "$PWD"/installers/*.exe)")
    powershell -NoProfile -Command "exit (Start-Process '$setup' -ArgumentList '/S' -Wait -PassThru).ExitCode"
    folder=$LOCALAPPDATA/Punch
    send_folder='HKCU\Software\Classes\Directory\shell\Punch'
    reg query "$send\\command" /ve | grep -F -- '--send "%1"'
    reg query "$send_folder\\command" /ve | grep -F -- '--send "%1"'
    keeps_running "$folder/punch-app.exe"
    # Whoever turned it on must not keep an entry for a program that is gone.
    reg add "$run" /v Punch /d x /f
    powershell -NoProfile -Command "Start-Process '$(cygpath -w "$folder/uninstall.exe")' -ArgumentList '/S' -Wait"
    for _ in $(seq 30); do [ -e "$folder/punch-app.exe" ] && sleep 1; done
    [ ! -e "$folder/punch-app.exe" ] || { echo "the app is still there" >&2; exit 1; }
    ! reg query "$send" 2>/dev/null
    ! reg query "$send_folder" 2>/dev/null
    ! reg query "$run" /v Punch 2>/dev/null
    ;;
  macOS)
    cp "$bundle"/dmg/*.dmg installers/
    disk=$RUNNER_TEMP/disk
    hdiutil attach -nobrowse -mountpoint "$disk" installers/*.dmg
    cp -R "$disk/Punch.app" "$RUNNER_TEMP/"
    hdiutil detach "$disk"
    codesign --verify --deep --strict "$RUNNER_TEMP/Punch.app"
    keeps_running "$RUNNER_TEMP/Punch.app/Contents/MacOS/punch-app"
    .github/scripts/test-app-service.sh "$RUNNER_TEMP/Punch.app"
    ;;
  Linux)
    cp "$bundle"/deb/*.deb "$bundle"/appimage/*.AppImage installers/
    sudo apt-get install -y ./installers/*.deb
    keeps_running xvfb-run -a dbus-run-session punch-app
    .github/scripts/test-app-menus.sh
    sudo apt-get remove -y "$(dpkg-deb -f installers/*.deb Package)"
    ! command -v punch-app
    [ ! -e /usr/share/nautilus-python/extensions/punch.py ] || { echo "the menu is still there" >&2; exit 1; }
    APPIMAGE_EXTRACT_AND_RUN=1 keeps_running xvfb-run -a dbus-run-session ./installers/*.AppImage
    ;;
esac

cd installers
if command -v sha256sum >/dev/null; then sha256sum -- *; else shasum -a 256 -- *; fi >"$RUNNER_TEMP/SHA256SUMS"
mv "$RUNNER_TEMP/SHA256SUMS" .
cat SHA256SUMS
