"""Cross-check F5 content, delivery and actual fsync calls on a private disk profile."""
import argparse
from pathlib import Path
import subprocess
import tempfile

from copy_perf import delivery_gap
from copy_profile import profile, markdown


def verify(log, expected_strict):
    row = profile(log)
    delivery_gap(row)
    groups = row["fsync"]
    # One initial Begin per item, a trailing fence per window, plus rotation.
    # Do not let a faster result hide missing journal barriers.
    if not 5079 <= groups["journal"]["calls"] <= 5100:
        raise ValueError("unexpected journal sync count")
    for group in ("directory", "other"):
        # Allow setup, history rotation, preferences and shutdown flushes.
        if not expected_strict <= groups[group]["calls"] <= expected_strict + 200:
            raise ValueError(f"{group} fsync count does not match durability policy")
    return row


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    rows = {}
    with tempfile.TemporaryDirectory(prefix="f5-policy-") as tmp:
        for mode, count in (("profile-normal", 0), ("profile-mixed", 2500), ("profile", 5000)):
            result = subprocess.run(["bash", "qa/folder-state/layout.sh", args.binary.resolve(),
                                     Path(tmp)/mode, mode], stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT, text=True, timeout=360)
            if result.returncode:
                raise RuntimeError(f"{mode} exited {result.returncode}: {result.stdout[-600:]}")
            rows[mode] = verify(result.stdout, count)
    print(markdown(rows))


if __name__ == "__main__":
    main()
