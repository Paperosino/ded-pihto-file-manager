"""Unit tests for the evidence reader only. No guest or filesystem operations."""
import unittest

from system_copy_verify import verify_copy


class CopyEvidence(unittest.TestCase):
    def setUp(self):
        self.log = ("Detected virtualization kvm.\nSYSTEM_COPY denied exit=3\n"
                    "SYSTEM_COPY allowed exit=0\nSYSTEM_COPY revoked exit=3\n"
                    "OWNERSHIP_SYSTEM_COPY_PASS\n")
        self.payload = b"copy-fixture\n"
        source = "file:///var/tmp/ownership-fixture/source"
        self.reports = {}
        for phase in ("denied", "allowed", "revoked"):
            ok = phase == "allowed"
            item = (dict(event="committed", target="file:///etc/hics-copy-test/new",
                         bytes=13, op="example") if ok else
                    dict(event="refused", code="vfs.permission_denied"))
            self.reports[phase] = [
                dict(event="progress", index=1, total=1, source=source),
                dict(item, index=1, source=source),
                dict(event="result", status=0 if ok else 3, successful=int(ok),
                     incomplete=int(not ok), dry_run=False),
            ]

    def test_contract(self):
        verify_copy(self.log, self.reports, self.payload)

    def test_wrong_outcome(self):
        for phase, index, field, value in (
            ("denied", 1, "code", "operation.journal"),
            ("denied", 2, "dry_run", True),
            ("allowed", 1, "target", "file:///elsewhere"),
            ("allowed", 1, "bytes", 12),
            ("revoked", 1, "event", "committed"),
            ("revoked", 2, "successful", 1),
        ):
            with self.subTest(phase=phase, field=field):
                row = self.reports[phase][index]
                old = row[field]
                row[field] = value
                with self.assertRaises(ValueError):
                    verify_copy(self.log, self.reports, self.payload)
                row[field] = old

    def test_missing_or_changed_disk_evidence(self):
        for log, payload in ((self.log, b"copy-fixture!"),
                             (self.log.replace("OWNERSHIP_SYSTEM_COPY_PASS", ""), self.payload),
                             (self.log + "SYSTEM_COPY allowed exit=0\n", self.payload)):
            with self.assertRaises(ValueError):
                verify_copy(log, self.reports, payload)


if __name__ == "__main__":
    unittest.main()
