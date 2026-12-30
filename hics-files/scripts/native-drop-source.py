"""Private Weston peer acting as a real external drag source for REQ-OPS-147."""
import os
from pathlib import Path
import sys
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk

root = Path(sys.argv[1]).resolve(strict=True)
if not str(root).startswith('/var/tmp/dpfm/') or (os.environ.get('WAYLAND_DISPLAY') != 'private-native-background' and os.environ.get('HICS_NATIVE_HOST') != '1'):
    raise SystemExit('private fixture required')
source = Path(os.environ['HICS_NATIVE_SOURCE']).resolve(strict=True)
uri = source.as_uri() + "\r\n"

window = Gtk.Window()
window.set_title("hics native drop source")
window.set_default_size(320, 160)
area = Gtk.DrawingArea()
area.set_size_request(320, 160)
window.add(area)


def data_get(widget, context, selection, info, timestamp):
    (root / 'data-get').touch()
    (root / 'data-get-uri').write_text(source.as_uri())
    try:
        selection.set_uris([source.as_uri()])
    except Exception:
        selection.set_text(uri, -1)


def drag_begin(widget, context):
    (root / 'drag-begin').touch()


def drag_end(widget, context):
    (root / 'drag-end').touch()
    try:
        (root / 'drag-end-action').write_text(f'{int(context.get_selected_action())} {int(context.get_actions())}\n')
    except Exception as error:
        (root / 'drag-end-action').write_text(f'error {error}\n')
    GLib.idle_add(Gtk.main_quit)


window.drag_source_set(Gdk.ModifierType.BUTTON1_MASK,
                       [Gtk.TargetEntry.new('text/uri-list', 0, 0)], Gdk.DragAction.COPY)
window.connect('drag-data-get', data_get)
window.connect('drag-begin', drag_begin)
window.connect('drag-end', drag_end)
window.connect('destroy', lambda *_: Gtk.main_quit())
window.connect('button-press-event', lambda *_: (root / 'pressed').touch())
window.show_all()
GLib.idle_add(lambda: (root / 'mapped').touch())
GLib.timeout_add_seconds(20, Gtk.main_quit)
Gtk.main()
sys.exit(0 if (root / 'drag-end').exists() else 1)
