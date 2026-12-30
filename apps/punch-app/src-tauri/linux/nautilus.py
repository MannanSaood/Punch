# "Send with Punch" in the menu of Files (Nautilus). Needs python3-nautilus.
from gi.repository import Gio, GObject, Nautilus


class Punch(GObject.GObject, Nautilus.MenuProvider):
    # Older versions pass the window first.
    def get_file_items(self, *args):
        paths = [file.get_location().get_path() for file in args[-1]]
        # A file on a server may have no path.
        if not paths or None in paths:
            return []
        item = Nautilus.MenuItem(name="Punch::send", label="Send with Punch")
        item.connect("activate", self.send, paths)
        return [item]

    def send(self, _item, paths):
        Gio.Subprocess.new(["punch-app", "--send", *paths], Gio.SubprocessFlags.NONE)
