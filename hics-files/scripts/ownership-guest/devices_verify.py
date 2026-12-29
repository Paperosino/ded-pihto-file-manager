"""Require a single ordered chain from guest client, kernel and policy."""
import re
import sys
from pathlib import Path


def verify_devices(log):
    path = "/run/media/caller/HICS_TEST"
    action = "org.freedesktop.udisks2.filesystem-mount"
    records = [line for line in log.splitlines() if line.startswith((
        "UDISKS_SYSTEM=", "DISK ", "CLIENT ", "ABSENT ", "POLKIT ",
        "DEVICE_ERROR", "OWNERSHIP_DEVICES_")) or " - ext4 /dev/vdb " in line]
    if len(records) != 14:
        raise ValueError(f"missing or extra device evidence {records!r}")
    disk = re.fullmatch(r"DISK ([0-9]+:[0-9]+)", records[1])
    if not disk or not re.fullmatch(
            rf"[0-9]+ [0-9]+ {disk[1]} / {path} ro,\S+ .*?- ext4 /dev/vdb \S+", records[5]):
        raise ValueError(f"unexpected guest mount {records[1:6]!r}")
    for suffix in ("", "-other-seat"):
        expected = ["UDISKS_SYSTEM=0", records[1], "CLIENT deny Denied", "ABSENT deny",
                    f"CLIENT allow file://{path}", records[5], "CLIENT unmount ok",
                    "ABSENT unmount", "CLIENT revoke Denied", "ABSENT revoke"]
        expected.extend(f"POLKIT {phase} {action}{suffix} /dev/vdb caller"
                        for phase in ("deny", "allow", "revoke"))
        expected.append("OWNERSHIP_DEVICES_PASS")
        if records == expected:
            return
    raise ValueError(f"unexpected guest policy or client sequence {records!r}")


if __name__ == "__main__":
    verify_devices(Path(sys.argv[1]).read_text())
