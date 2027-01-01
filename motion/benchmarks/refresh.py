"""HM-PRF-007. Never certify a 60 Hz reference run from this profile."""
import argparse
import json
from pathlib import Path

import cpu
import pacing


def report(root):
    frames = pacing.report(root, False, high_refresh=True)
    gui = cpu.report(root / "pairs", False, high_refresh=True)
    return dict(profile=frames["profile"], period_ns=1e9 / float(frames["profile"][2]),
                response=frames["response"], intervals=frames["intervals"], gui=gui,
                reference_pass=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    print(json.dumps(report(parser.parse_args().directory), indent=2))
