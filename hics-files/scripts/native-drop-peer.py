"""Private Weston peer. Record the MIME payload without dereferencing any received path."""
import os
from pathlib import Path
import sys
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk

root = Path(sys.argv[1]).resolve(strict=True)
if not str(root).startswith('/var/tmp/dpfm/') or os.environ.get('WAYLAND_DISPLAY') != 'private-native-background':
    raise SystemExit('private fixture required')


def receive(widget, context, x, y, selection, info, timestamp):
    raw = selection.get_data() or b''
    (root/'received.tmp').write_bytes(raw)
    (root/'received.tmp').rename(root/'received')
    Gtk.drag_finish(context, bool(raw), False, timestamp)
    GLib.idle_add(Gtk.main_quit)


receiver = Gtk.Window()
receiver.drag_dest_set(Gtk.DestDefaults.ALL, [Gtk.TargetEntry.new('text/uri-list', 0, 0)], Gdk.DragAction.COPY)
receiver.drag_dest_set_track_motion(True)
receiver.connect('drag-motion', lambda *_: (root/'entered').touch())
receiver.connect('drag-data-received', receive)
receiver.fullscreen()
receiver.show_all()
GLib.timeout_add_seconds(10, Gtk.main_quit)
GLib.idle_add(lambda: (root/'mapped').touch())
Gtk.main()
sys.exit(int(not (root/'received').exists()))
