#!/usr/bin/env bash
# "Send with Punch" in the file managers of Linux, after the package was
# installed. There is no desktop here, so this checks the files, and starts the
# entry for Nautilus with its real library. Only for CI.
set -euo pipefail
[ "${CI:-}" = true ] || { echo "this installs programs; only for CI" >&2; exit 1; }

sudo apt-get install -y --no-install-recommends desktop-file-utils python3-nautilus
desktop-file-validate /usr/share/Thunar/sendto/punch.desktop
for file in /usr/share/kio/servicemenus/punch-send.desktop /usr/share/nemo/actions/punch-send.nemo_action; do
  grep -qx 'Exec=punch-app --send %F' "$file"
done
for file in /usr/share/{kio/servicemenus,Thunar/sendto,nemo/actions,nautilus-python/extensions}/punch*; do
  [ "$(stat -c '%U %a' "$file")" = 'root 644' ] || { ls -l "$file" >&2; exit 1; }
done
ls /usr/share/icons/hicolor/*/apps/punch-app.png

# Instead of Punch, something that writes down what it was given.
stub=$RUNNER_TEMP/stub
mkdir -p "$stub"
printf '#!/bin/sh\nprintf "%%s\\n" "$@" >"%s/given"\n' "$stub" >"$stub/punch-app"
chmod +x "$stub/punch-app"
PATH=$stub:$PATH xvfb-run -a python3 - <<'END'
import importlib.util
import time
from gi.repository import Gio

path = "/usr/share/nautilus-python/extensions/punch.py"
spec = importlib.util.spec_from_file_location("punch", path)
punch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(punch)


class File:
    def __init__(self, address):
        self.location = Gio.File.new_for_commandline_arg(address)

    def get_location(self):
        return self.location


menu = punch.Punch()
assert menu.get_file_items([]) == []
assert menu.get_file_items([File("sftp://server/a")]) == []
chosen = [File("/tmp/a b.txt"), File("/tmp/folder")]
for args in [(chosen,), (None, chosen)]:
    (item,) = menu.get_file_items(*args)
    assert item.get_property("label") == "Send with Punch"
item.emit("activate")
time.sleep(2)
END
[ "$(cat "$stub/given")" = $'--send\n/tmp/a b.txt\n/tmp/folder' ] || { cat "$stub/given" >&2; exit 1; }
echo "the menus are there"
