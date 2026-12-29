"""REQ-SEC-061. Check the private fixture's oracle without connecting to any bus."""
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import dbus
from dbus.lowlevel import MethodCallMessage
from fixture_checks import fixture_check
from storage_fixture import Authority, FS, Manager, ROOT, Volume, check_mount_request


def request(destination="org.freedesktop.UDisks2", path=ROOT + "/block_devices/test",
            interface=FS, method="Mount", interactive=True, no_reply=False):
    message = MethodCallMessage(destination, path, interface, method)
    message.set_allow_interactive_authorization(interactive)
    message.set_no_reply(no_reply)
    message.set_sender(":1.23")
    return message


class PendingCheck:
    """Marshal the exact request, leaving delivery under the test's control."""
    def call_async(self, service, path, interface, method, signature, args, reply, fail, timeout):
        fixture_check((service, path, interface, method, signature), "==", (
            "org.freedesktop.PolicyKit1", "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority", "CheckAuthorization", "(sa{sv})sa{ss}us"))
        fixture_check(0 < timeout <= 3)
        message = MethodCallMessage(service, path, interface, method)
        message.append(*args, signature=signature)
        self.args = message.get_args_list()
        self.reply = reply
        self.fail = fail


def exercise(path):
    (path / "test.txt").write_bytes(b"fixture")
    volume = Volume(path)
    manager = Manager()
    manager.volume = volume
    authority = Authority(":1.9", volume)
    pending = PendingCheck()
    replies, failures = [], []

    def start():
        volume.Mount({}, replies.append, failures.append, message=request(), connection=pending)
        volume.check_unmounted()

    def decide():
        result = authority.CheckAuthorization(*pending.args, sender=":1.9")
        wire = dbus.lowlevel.SignalMessage("/test", "org.example.Test", "Result")
        wire.append(result, signature="(bba{ss})")
        pending.reply(*wire.get_args_list())

    def points(name):
        return manager.GetManagedObjects()[ROOT + "/block_devices/" + name][FS]["MountPoints"]

    start()
    pending.fail(dbus.DBusException("timeout", name="org.freedesktop.DBus.Error.Timeout"))
    fixture_check(failures.pop().get_dbus_name(), "==", "org.freedesktop.DBus.Error.Timeout")
    fixture_check(not replies and not volume.calls and not authority.decisions)
    volume.check_unmounted()
    start()
    for sender, index, value in [
        (":1.8", 1, "org.freedesktop.udisks2.filesystem-mount"),
        (":1.9", 0, ("system-bus-name", {"name": ":1.99"})),
        (":1.9", 1, "org.hics.files.chown"),
        (":1.9", 2, {"device": "/dev/other"}),
        (":1.9", 3, 0),
    ]:
        args = pending.args.copy()
        args[index] = value
        try:
            authority.CheckAuthorization(*args, sender=sender)
        except AssertionError:
            continue
        raise AssertionError("unexpected policy decision")
    fixture_check(authority.decisions, "==", [])
    policy_requests = volume.requests.copy()

    def denied(error):
        fixture_check(failures.pop().get_dbus_name(), "==", error)
        fixture_check(not failures and not replies and not points("test") and not points("system"))
        fixture_check(volume.pending is None and volume.requests == policy_requests)
        fixture_check(authority.decisions, "==", [(":1.23", False)])
        volume.check_unmounted()

    decide()
    denied("org.freedesktop.UDisks2.Error.NotAuthorized")
    start()
    denied("org.freedesktop.DBus.Error.AccessDenied")
    start()
    decide()
    fixture_check(authority.decisions, "==", [(":1.23", False), (":1.23", True)])
    fixture_check(volume.calls, "==", ["denied", "bus-denied", "mount"])
    fixture_check(replies, "==", [str(path)])
    fixture_check(not failures and not points("system"))
    fixture_check(points("test"), "==", [os.fsencode(path) + b"\0"])
    volume.mounted = False
    start()
    (path / "test.txt").write_bytes(b"changed")
    pending.reply((True, False, {}))
    fixture_check(isinstance(failures.pop(), AssertionError))
    fixture_check(not points("test") and len(replies) == 1)


def main():
    check_mount_request(request())
    for change in (
        dict(destination="org.example.Other"),
        dict(path=ROOT + "/block_devices/system"),
        dict(interface="org.example.Other"),
        dict(method="Unmount"),
        dict(interactive=False),
        dict(no_reply=True),
    ):
        try:
            check_mount_request(request(**change))
        except AssertionError:
            continue
        raise AssertionError(f"mount oracle accepted {change}")
    with TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        exercise(Path(tmp))
    print("PASS Mount and CheckAuthorization, transport failure, NotAuthorized, AccessDenied, retry, no bus")


if __name__ == "__main__":
    main()
