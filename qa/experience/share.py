"""Private recipients. No real files or devices."""
import os
import subprocess
from pathlib import Path
import dbus
from dbus import lowlevel as ll
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
assert bus.request_name("org.freedesktop.portal.Desktop") == 1
offline = "NO_DEVICE" in os.environ
if not offline:
    assert bus.request_name("org.kde.kdeconnect") == 1
loop = GLib.MainLoop()
calls = []


def receive(conn, msg):
    if msg.get_type() != ll.MESSAGE_TYPE_METHOD_CALL:
        return
    reply = ll.MethodReturnMessage(msg)
    args = msg.get_args_list()
    if msg.get_member() == "deviceNames":
        assert args == [True, True]
        reply.append({"test_A": "Phone"}, signature="a{ss}")
    elif msg.get_member() == "Get":
        reply.append(dbus.UInt32(4, variant_level=1), signature="v")
    elif msg.get_member() in ("ComposeEmail", "OpenFile"):
        opts = args[-1]
        if msg.get_member() == "ComposeEmail":
            assert msg.get_interface() == "org.freedesktop.portal.Email"
            assert opts["address"] == "owner@example.org" and len(opts["attachment_fds"]) == 1
            fd = opts["attachment_fds"][0].take()
            key = "mail"
        else:
            assert msg.get_interface() == "org.freedesktop.portal.OpenURI"
            assert opts["ask"] and not opts["writable"]
            fd = args[1].take()
            key = "app"
        with os.fdopen(fd, "rb") as f:
            assert f.read() == b"proof"
        calls.append(key)
        path = "/org/freedesktop/portal/desktop/request/" + msg.get_sender()[1:].replace(".", "_") + "/" + opts["handle_token"]
        reply.append(dbus.ObjectPath(path), signature="o")
        conn.send_message(reply)
        signal = ll.SignalMessage(path, "org.freedesktop.portal.Request", "Response")
        signal.append(0, {}, signature="ua{sv}")
        conn.send_message(signal)
        Path(key).touch()
        return ll.HANDLER_RESULT_HANDLED
    else:
        return
    conn.send_message(reply)
    return ll.HANDLER_RESULT_HANDLED


bus.add_message_filter(receive)
proc = subprocess.Popen(["/app"], env=dict(os.environ, LD_PRELOAD="/work/probe.so"))
def exited(pid, status):
    proc.returncode = os.waitstatus_to_exitcode(status)
    loop.quit()


GLib.child_watch_add(proc.pid, exited)
loop.run()
assert proc.returncode == 0, proc.returncode
assert calls == ["app", "mail"], calls
if offline:
    assert not Path("device").exists()
else:
    assert Path("device").read_text().splitlines() == ["--device", "test_A", "--share", "file:///work/home/test.txt"]
