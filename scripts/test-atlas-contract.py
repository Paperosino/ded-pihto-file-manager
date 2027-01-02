"""Independent transcripts for the thumbnail layer and full-window probes."""
from pathlib import Path
import re
import subprocess
import unittest

from acceptance import audit_script


class AtlasContract(unittest.TestCase):
    def test_grid_requires_consistent_frames(self):
        check = Path(__file__).resolve().parents[1] / "qa/atlas/grid.awk"

        def passes(lines, limit=4):
            return subprocess.run(["awk", "-v", f"limit={limit}", "-f", str(check)],
                                  input="\n".join(lines) + "\n", text=True).returncode == 0

        lines = [f"ATLAS frame={i} draw=1 indexed=3 total=4" for i in range(1, 11)]
        lines.append("ATLAS_GRID delegates=2 captions=2 peak=4")
        self.assertTrue(passes(lines))
        for invalid in [lines[:-2] + lines[-1:], lines + lines[-1:], lines[1:],
                        lines[:-1] + ["ATLAS_WINDOW peak=4"],
                        [lines[0].replace("draw=1", "draw=2")] + lines[1:]]:
            self.assertFalse(passes(invalid))
        lines[0] = "ATLAS frame=1 draw=2 indexed=3 total=5"
        self.assertFalse(passes(lines, 0))
        lines[-1] = "ATLAS_GRID delegates=2 captions=2 peak=5"
        self.assertTrue(passes(lines, 0))
        self.assertFalse(passes(lines))

    def test_real_grid_requires_complete_samples_and_individual_budget(self):
        frames = [f"ATLAS frame={i} draw=1 indexed=3 total=4" for i in range(1, 11)]
        scroll = [f"SCROLL step={i} edge={255*(i%2):03}.png verified=8 reused={i}" for i in range(5)]
        lines = [*scroll, "FULL verified=128 fallback=128", "GRID verified=128 fallback=128",
                 *frames, "GRID verified=128 fallback=128", "GRID peak=4"]
        text = "\n".join(lines)
        audit_script("script:atlas-grid", text)
        for bad in [*["\n".join(lines[:i] + lines[i+1:]) for i in range(len(lines))],
                    text.replace("edge=255.png", "edge=000.png", 1),
                    text.replace("verified=8", "verified=0", 1),
                    text.replace("reused=0", "reused=1", 1),
                    text.replace("reused=4", "reused=45"),
                    re.sub("reused=[0-9]+", "reused=0", text),
                    text.replace("verified=128 fallback=128", "verified=127", 1),
                    text.replace("GRID verified=128 fallback=128", "GRID verified=127", 1),
                    text.replace("GRID verified=128 fallback=128", "GRID verified=129"),
                    text.replace("indexed=3 total=4", "indexed=4 total=5", 1).replace("peak=4", "peak=5"),
                    text.replace("draw=1", "draw=2", 1), text + "\nFULL verified=120",
                    text + "=5", text.replace(" fallback=128", "", 1),
                    text.replace("GRID verified=128 fallback=128", "GRID verified=128 fallback=127"),
                    text + "\nGRID peak=4", text.replace("GRID peak", "ATLAS_WINDOW peak")]:
            with self.assertRaises(ValueError):
                audit_script("script:atlas-grid", bad)

    def test_scales_and_budget(self):
        lines = ["PASS atlas draw meter controls (1, 4, 5, software refused, null refused)"]
        for scale in ("1", "1.5", "2"):
            lines += ["100 thumbnail nodes: two pixel checks, peak 2",
                      "64 cells released and rebound while second page stayed intact",
                      "PASS atlas slots and pixels scale=" + scale]
        text = "\n".join(lines)
        audit_script("script:atlas-scene", text)
        for invalid in [text.replace("64 cells", "63 cells", 1), text.replace("peak 2", "peak 5", 1), text.replace("peak 2", "peak 0", 1),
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
