#!/usr/bin/env python3
"""Exercise the acceptance parser with independently specified worker transcripts."""
import unittest

from acceptance import audit_script
from acceptance_contract import CANCELLATION, plan, resolve_stages
from cancellation_contract import OPERATIONS


TRANSCRIPTS = {
    "script:long-cancel": (
        "UX003 copy button ready_ns=1 frame_ns=200000000",
        "PASS copyCancel button phase=4 sources=514 copied=3 verified bytes and cleanup",
        "PASS: long real copy paused at half, held 2000 ms, resumed, cancelled twice; partial target",
    ),
    "script:gvfs-deadline": (
        "PASS GVfs cancelled, shared deadline and successful reopen",
        "PASS GVfs released both cancelled and timed-out Enumerate senders",
    ),
    "script:listing-cancel": (
        "PASS listing cancellation mode 1",
        "PASS listing cancellation mode 2",
        "PASS listing cancellation mode 3",
        "PASS listing cancellation mode 4",
        *(f"PASS listing cancellation mode {mode}" for mode in (11,12,13,14,21,22,23,24,6,7,8,9)),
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
    def test_eng065_floor_survives_empty_criteria(self):
        planned = plan("REQ-ENG-065", {"criteria": []}, [])["stages"]
        expected = set(resolve_stages(CANCELLATION))
        for operation in ("projection", "search", "listing", "trash", "mounted volumes", "mutations"):
            probes = OPERATIONS[operation]
            self.assertTrue(any(stage.startswith("rust:") for stage in probes), operation)
            expected.update(resolve_stages(probes))
        self.assertFalse(expected.difference(planned))
        self.assertEqual({s for s in expected if s.startswith("script:")}, {
            "script:long-cancel", "script:gvfs-deadline", "script:listing-cancel",
            "script:trash-cancel", "script:mount-probe-app",
        })

    def test_complete_transcripts(self):
        for stage, markers in TRANSCRIPTS.items():
            with self.subTest(stage=stage):
                audit_script(stage, "\n".join(markers) + "\n")

    def test_every_marker_required_verbatim(self):
        for stage, markers in TRANSCRIPTS.items():
            for i, marker in enumerate(markers):
                others = markers[:i] + markers[i + 1:]
                for replacement in ("", "noise", "FAIL " + marker, marker + "0", *others[:1]):
                    if stage == "script:long-cancel" and i < 2:
                        with self.assertRaises(ValueError):
                            audit_script(stage, "\n".join((*others, replacement)))
                        continue
                    with self.subTest(stage=stage, missing=marker, replacement=replacement):
                        with self.assertRaisesRegex(ValueError, "missing exact marker") as error:
                            audit_script(stage, "\n".join((*others, replacement)))
                        self.assertIn(marker, str(error.exception))

    def test_listing_rejects_repeated_reordered_and_unknown_modes(self):
        stage = "script:listing-cancel"
        lines = TRANSCRIPTS[stage]
        for bad in ((*lines, lines[-1]), (*lines, "PASS listing cancellation mode 10"),
                    (*lines[:-2], lines[-1], lines[-2])):
            with self.assertRaisesRegex(ValueError, "duplicated or out of order"):
                audit_script(stage, "\n".join(bad))

    def test_garbage_and_unrelated_evidence(self):
        for stage in TRANSCRIPTS:
            unrelated = [line for key, lines in TRANSCRIPTS.items() if key != stage for line in lines]
            for text in ("", "garbage\nPASS\n", "\n".join(unrelated)):
                with self.subTest(stage=stage, text=text):
                    with self.assertRaisesRegex(ValueError, "missing exact marker"):
                        audit_script(stage, text)


if __name__ == "__main__":
    unittest.main()
