"""One real GTK caller per process, each with a separate bus connection."""
import os
import sys
from pathlib import Path
import gi

gi.require_version("Gtk", "4.0")
gi.require_version("GdkWayland", "4.0")
from gi.repository import Gtk, Gdk, GdkWayland, Gio, GLib

root = Path(os.environ["PROVIDER_OUT"])
name = sys.argv[1]
GLib.set_prgname("org.example.Picker" + name)
GLib.set_application_name("Picker " + name)
Gtk.init()
window = Gtk.Window(title=name)
window.set_default_size(420, 300)
display = Gdk.Display.get_default()
monitors = display.get_monitors()
if monitors.get_n_items() != 2:
    raise RuntimeError("two outputs required")
target = sorted([monitors.get_item(i) for i in range(2)],
                key=lambda m: m.get_geometry().x)[int(sys.argv[2])]
window.fullscreen_on_monitor(target)
window.present()
loop = GLib.MainLoop()
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
handles = []
requests = {}


def exported(surface, handle, *unused):
    handles.append(handle)


def response(conn, sender, path, interface, signal, data):
    status, values = data.unpack()
    tag = requests.pop(path)
    (root / (tag + ".result")).write_text(str((status, values.get("uris", []))))


bus.signal_subscribe("org.freedesktop.portal.Desktop", "org.freedesktop.portal.Request",
                     "Response", None, None, Gio.DBusSignalFlags.NONE, response)
surface = window.get_surface()
if not GdkWayland.WaylandToplevel.export_handle(surface, exported):
    raise RuntimeError("export failed")


def tick():
    if not handles:
        return True
    if window.is_active() and window.get_visible():
        monitor = display.get_monitor_at_surface(surface)
        if monitor == target:
            (root / (name + ".focus")).touch()
    command = root / (name + ".command")
    if not command.exists():
        return True
    tag = command.read_text()
    command.unlink()
    if tag == "exit":
        loop.quit()
        return False
    if tag == "close":
        window.destroy()
        return True
    options = {"directory": GLib.Variant("b", True), "handle_token": GLib.Variant("s", tag)}
    if tag in ("First", "Second"):
        options["current_folder"] = GLib.Variant("ay", os.fsencode(root / "home" / tag) + b"\0")
    reply = bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
                          "org.freedesktop.portal.FileChooser", "OpenFile",
                          GLib.Variant("(ssa{sv})", ("wayland:" + handles[0], tag, options)),
                          GLib.VariantType.new("(o)"), Gio.DBusCallFlags.NONE, 3000)
    requests[reply.unpack()[0]] = tag
    (root / (tag + ".sent")).write_text(reply.unpack()[0])
    return True


(root / (name + ".output")).write_text(target.get_connector())
GLib.timeout_add(60, tick)
loop.run()
