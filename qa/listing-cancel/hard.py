"""Evidence for an interrupted Ctrl+Shift+R, including the second scan."""
from pathlib import Path
import runpy
import sys


ux = runpy.run_path(str(Path(__file__).resolve().parents[1] / "cancel-routes/ux.py"))
events = ux["hard_events"]


def verify(work):
    if work.name not in ("6", "7", "8", "9"):
        raise ValueError(f"not a hard refresh capture: {work}")
    return ux["extended_capture"](work)


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
