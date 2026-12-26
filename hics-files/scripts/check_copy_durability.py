"""Cross-check F5 content, delivery and actual fsync calls on a private disk profile."""
import argparse
from pathlib import Path
import subprocess
import tempfile

from copy_perf import delivery_gap
from copy_profile import profile, markdown
from view_budgets import COPY, F5, SPEC, inventory


def verify(log, expected_strict):
    row = profile(log)
    delivery_gap(row)
    groups = row["fsync"]
    # 79 windows and one multipart Undo. The mixed fixture alternates
    # suffixes so every window includes at least one strict copy.
    expected = 2*79 + 1 if expected_strict == 0 else 5000 + 79 + 1
    if groups["journal"]["calls"] != expected:
        raise ValueError("unexpected journal sync count")
    for group in ("directory", "other"):
        # Allow setup, history rotation, preferences and shutdown flushes.
        if not expected_strict <= groups[group]["calls"] <= expected_strict + 200:
            raise ValueError(f"{group} fsync count does not match durability policy")
    return row


def summary(rows):
    inventory(SPEC.read_text())
    if set(rows) != {"profile-normal", "profile-mixed", "profile"}:
        raise ValueError("all three durability profiles required")
    limit, unit = COPY[F5]
    lines = [f"### {F5}", "", markdown(rows), "",
             f"| Profile | Journal fsync | ≤ {limit} {unit} (debug diagnostic) |",
             "|---|---:|---|"]
    for mode, row in rows.items():
        verdict = "exceeded" if row["wall_ms"] > limit else "within budget"
        lines.append(f"| {mode} | {row['fsync']['journal']['calls']} | {verdict} |")
    return "\n".join(lines)


RECOVERY = {
    "barriers-normal": (
        "PASS barrier 1 published=0 pending=64",
        "PASS barrier 2 published=64 pending=0",
        "PASS 9 grouped intent and publication prefixes",
        "PASS 9 replay boundaries including torn Step and Commit",
        "PASS barrier 3 published=64 pending=64",
        "PASS barrier 14 published=401 pending=0",
        "INJECT journal sync 2 EIO",
        "PASS sync failure stopped after 0 confirmed copies",
        "PASS barrier eio published=64 pending=0",
    ),
    "grouped-normal": (
        "PASS automatic 401 files in 7 windows",
        "PASS notification action undo",
        "PASS confirmed Undo removed 401 targets and preserved all originals",
    ),
}


def verify_recovery(mode, log):
    events = tuple(line for line in log.splitlines() if line.startswith(("PASS ", "INJECT ")))
    if events != RECOVERY[mode]:
        raise ValueError(f"{mode}: incomplete or unexpected recovery sequence {events!r}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    rows = {}
    with tempfile.TemporaryDirectory(prefix="f5-policy-") as tmp:
        profiles = {"profile-normal": 0, "profile-mixed": 2500, "profile": 5000}
        for mode in (*RECOVERY, *profiles):
            result = subprocess.run(["bash", "qa/folder-state/layout.sh", args.binary.resolve(),
                                     Path(tmp)/mode, mode], stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT, text=True, timeout=360)
            if result.returncode:
                raise RuntimeError(f"{mode} exited {result.returncode}: {result.stdout[-600:]}")
            if mode in RECOVERY:
                verify_recovery(mode, result.stdout)
            else:
                rows[mode] = verify(result.stdout, profiles[mode])
    print(summary(rows))


if __name__ == "__main__":
    main()
