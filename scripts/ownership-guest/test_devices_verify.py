"""Synthetic parser controls only. This never runs the guest."""
import unittest

from devices_verify import verify_devices

LOG = """Booting guest
UDISKS_SYSTEM=0
DISK 252:16
CLIENT deny Denied
ABSENT deny
CLIENT allow file:///run/media/caller/HICS_TEST
42 18 252:16 / /run/media/caller/HICS_TEST ro,nosuid,nodev - ext4 /dev/vdb ro
CLIENT unmount ok
ABSENT unmount
CLIENT revoke Denied
ABSENT revoke
POLKIT deny org.freedesktop.udisks2.filesystem-mount /dev/vdb caller
POLKIT allow org.freedesktop.udisks2.filesystem-mount /dev/vdb caller
POLKIT revoke org.freedesktop.udisks2.filesystem-mount /dev/vdb caller
OWNERSHIP_DEVICES_PASS
"""


class DeviceEvidence(unittest.TestCase):
    def test_complete(self):
        verify_devices(LOG)
        verify_devices(LOG.replace("filesystem-mount", "filesystem-mount-other-seat"))

    def test_invalid(self):
        for old, new in (("DISK 252:16", "DISK 8:0"), ("ro,", "rw,"),
                         ("ext4 /dev/vdb", "ext4 /dev/vda"), ("caller", "root"),
                         ("vdb caller", "vdb recipient"), ("deny Denied", "deny Device"),
                         ("POLKIT allow", "POLKIT deny"), ("ABSENT revoke", ""),
                         ("filesystem-mount", "filesystem-mount-other-seat"),
                         ("OWNERSHIP_DEVICES_PASS", ""), ("ABSENT deny", "ABSENT deny\nABSENT deny")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                verify_devices(LOG.replace(old, new, 1))


if __name__ == "__main__":
    unittest.main()
