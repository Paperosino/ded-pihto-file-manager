#!/usr/bin/env python3
"""Exercise the acceptance parser with independently specified worker transcripts."""
import unittest

from acceptance import audit_script


TRANSCRIPTS = {
    "script:listing-cancel": (
        "PASS listing cancellation mode 1",
        "PASS listing cancellation mode 2",
        "PASS listing cancellation mode 3",
        "PASS listing cancellation mode 4",
    ),
    "script:trash-cancel": (
        "PASS purge cancellation mode 1",
        "PASS purge cancellation mode 2",
    ),
    "script:address-reject": ("PASS rejected address credentials", "PASS rejected address multiple"),
    "script:address-web": (
        "PASS address web escape",
        "PASS address web space",
    ),
    "script:mount-probe-app": (
        "PASS mounted app probe opened exit=40",
        "PASS mounted app probe unknown-id exit=41",
        "PASS mounted app probe malformed-id exit=46",
        "PASS mounted app probe wrong-parent exit=46",
        "PASS mounted app probe inherited-fd exit=46",
        "PASS mounted app probe opened-after-refusals exit=40",
    ),
}


class CancellationContract(unittest.TestCase):
    def test_complete_transcripts(self):
        for stage, markers in TRANSCRIPTS.items():
            with self.subTest(stage=stage):
                audit_script(stage, "\n".join(markers) + "\n")

    def test_every_marker_required_verbatim(self):
        for stage, markers in TRANSCRIPTS.items():
            for i, marker in enumerate(markers):
                others = markers[:i] + markers[i + 1:]
                for replacement in ("", "noise", "FAIL " + marker, marker + "0", others[0]):
                    with self.subTest(stage=stage, missing=marker, replacement=replacement):
                        with self.assertRaisesRegex(ValueError, "missing exact marker") as error:
                            audit_script(stage, "\n".join((*others, replacement)))
                        self.assertIn(marker, str(error.exception))

    def test_garbage_and_unrelated_evidence(self):
        for stage in TRANSCRIPTS:
            unrelated = [line for key, lines in TRANSCRIPTS.items() if key != stage for line in lines]
            for text in ("", "garbage\nPASS\n", "\n".join(unrelated)):
                with self.subTest(stage=stage, text=text):
                    with self.assertRaisesRegex(ValueError, "missing exact marker"):
                        audit_script(stage, text)


if __name__ == "__main__":
    unittest.main()
