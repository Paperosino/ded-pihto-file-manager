"""Independent transcripts for the thumbnail layer and full-window probes."""
import unittest

from acceptance import audit_script


class AtlasContract(unittest.TestCase):
    def test_scales_and_budget(self):
        lines = ["PASS atlas draw meter controls (1, 4, 5, software refused, null refused)"]
        for scale in ("1", "1.5", "2"):
            lines += ["100 thumbnail nodes: two pixel checks, peak 2",
                      "PASS atlas slots and pixels scale=" + scale]
        text = "\n".join(lines)
        audit_script("script:atlas-scene", text)
        for invalid in [text.replace("peak 2", "peak 5", 1), text.replace("peak 2", "peak 0", 1),
                        text.replace("scale=1.5", "scale=1"), "\n".join(lines[1:])]:
            with self.assertRaises(ValueError):
                audit_script("script:atlas-scene", invalid)

    def test_window_does_not_certify_the_grid(self):
        lines = [f"ATLAS_APP stage={i} images=2 samples=18" for i in range(3)]
        lines.append("ATLAS_WINDOW peak=67")
        audit_script("script:atlas-window", "\n".join(lines))
        for i in range(len(lines)):
            with self.assertRaises(ValueError):
                audit_script("script:atlas-window", "\n".join(lines[:i] + lines[i+1:]))


if __name__ == "__main__":
    unittest.main()
