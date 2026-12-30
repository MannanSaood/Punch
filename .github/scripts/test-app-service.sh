#!/usr/bin/env bash
# "Send with Punch" on macOS: the system knows it, and gives the app a file. It
# answers with success only if the app took one. Only for CI.
#
#   test-app-service.sh <Punch.app>
set -euo pipefail
[ "${CI:-}" = true ] || { echo "this installs an app; only for CI" >&2; exit 1; }

app=$HOME/Applications/Punch.app
mkdir -p "$HOME/Applications"
cp -R "$1" "$app"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
/System/Library/CoreServices/pbs -flush
/System/Library/CoreServices/pbs -update || true
echo hello >"$RUNNER_TEMP/hello 1.txt"
"$app/Contents/MacOS/punch-app" &
running=$!
trap 'kill $running 2>/dev/null || true; rm -rf "$app"' EXIT
sleep 10

perform() {
  osascript -l JavaScript - "$@" <<'END'
ObjC.import('AppKit')
function run(files) {
  const board = $.NSPasteboard.pasteboardWithUniqueName
  board.clearContents
  if (files.length) board.writeObjects($(files.map((it) => $.NSURL.fileURLWithPath(it))))
  else board.setStringForType('no file', $.NSPasteboardTypeString)
  return $.NSPerformService('Send with Punch', board) ? 'sent' : 'refused'
}
END
}

for _ in $(seq 6); do
  answer=$(perform "$RUNNER_TEMP/hello 1.txt")
  [ "$answer" = sent ] && break
  sleep 5
done
[ "$answer" = sent ] || {
  /System/Library/CoreServices/pbs -dump | grep -i -B5 -A20 punch >&2 || echo "the system does not know it" >&2
  exit 1
}
[ "$(perform)" = refused ] || { echo "it took something that is no file" >&2; exit 1; }
kill -0 "$running" || { echo "the app ended" >&2; exit 1; }
echo "Send with Punch works"
