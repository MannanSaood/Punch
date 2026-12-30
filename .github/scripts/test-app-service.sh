#!/usr/bin/env bash
# "Send with Punch" on macOS: the system knows it, and gives the app a file. The
# app says when it gets something else, and the answer of the system does not say
# enough by itself. Only for CI.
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
log=$RUNNER_TEMP/service.log
"$app/Contents/MacOS/punch-app" >"$log" 2>&1 &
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
  else board.setStringForType('https://example.org/no-file', 'public.file-url')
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
refused() { grep -c 'nothing that is a file' "$log" || true; }
sleep 2
[ "$(refused)" = 0 ] || { echo "it did not understand the file" >&2; cat "$log" >&2; exit 1; }
echo "something that is no file: $(perform)"
sleep 2
[ "$(refused)" = 1 ] || { echo "the app was not asked, or took something that is no file" >&2; cat "$log" >&2; exit 1; }
kill -0 "$running" || { echo "the app ended" >&2; exit 1; }
echo "Send with Punch works"
