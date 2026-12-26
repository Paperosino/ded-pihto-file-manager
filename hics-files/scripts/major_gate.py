"""Refuse promotion of a dependency candidate on any chapter four violation."""
import json
from pathlib import Path
import re
import subprocess
import sys

import chapter_ci


def verify(report, sha):
    profile = report["profile"]
    if (not re.fullmatch("[0-9a-f]{40}", sha) or profile["sha"] != sha
            or report["failures"] != [] or profile["dirty"] is not False
            or profile["fs"] != "btrfs" or report["listing_fs"] != "ext4"):
        raise ValueError("incomplete or incompatible candidate report")
    rows = report["samples"]
    chapter_ci.check(rows)
    failed = [row["name"] for row in rows if row["exceeded"] is not False]
    if failed:
        raise ValueError(f"{len(failed)} budget violations: " + ", ".join(failed))


def run(output, sha):
    if output.exists() or output.is_symlink() or chapter_ci.git("rev-parse", "HEAD") != sha:
        raise ValueError("expected fresh output and checked-out candidate SHA")
    for command in (
        ["bash", "scripts/workspace-acceptance.sh"],
        ["flock", "-w", "900", "/var/tmp/dpfm/qa.lock", "cargo", "test",
         "--workspace", "--all-features", "--locked", "--offline"],
        ["flock", "-w", "900", "/var/tmp/dpfm/qa.lock", "bash",
         "scripts/run-chapter-ci.sh", str(output)],
    ):
        subprocess.run(command, cwd=chapter_ci.ROOT, check=True)
    verify(json.loads(output.read_text()), sha)
    print("PASS candidate", sha, "59 budgets within limits")


if __name__ == "__main__":
    run(Path(sys.argv[1]).absolute(), sys.argv[2])
