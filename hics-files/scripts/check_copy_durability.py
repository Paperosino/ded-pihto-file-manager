"""Cross-check F5 content, delivery and actual fsync calls on a private disk profile."""
import argparse
import json
import re
from pathlib import Path
import subprocess
import tempfile

from copy_perf import delivery_gap
from copy_profile import profile, markdown
from view_budgets import COPY, F5, SPEC, inventory


def progress_samples(log, times):
    """Distinguish delivered timer reports from the two immediate job states."""
    lines = [line for line in log.splitlines() if line.startswith("MEASURE progress")]
    if len(lines) != 1 or not re.fullmatch(r"MEASURE progress(?: [0-9]+:[0-9]+:[0-9]+)+", lines[0]):
        raise ValueError("missing or ambiguous F5 progress trace")
    samples = [tuple(map(int, item.split(":"))) for item in lines[0].split()[2:]]
    if (len(samples) != len(times) or len(samples) < 2 or samples[0] != (0, 0, 0)
            or samples[-1] != (0, 5000, 5000)):
        raise ValueError("incomplete F5 job states")
    for index, (tick, checked, processed) in enumerate(samples[1:-1], 1):
        _, old_checked, old_processed = samples[index-1]
        if (tick != index or not old_checked <= checked <= 5000
                or not old_processed <= processed <= checked):
            raise ValueError("missing or regressing F5 progress")
    # A short job can finish before the first presentation deadline.
    if len(samples) == 2 and times[-1] - times[0] > 117_000_000:
        raise ValueError("long F5 job only emitted initial and terminal states")
    return samples


def verify(log, expected_strict):
    row = profile(log)
    delivery_gap(row)
    row["progress"] = progress_samples(log, row["snapshot_ns"])
    groups = row["fsync"]
    # Normal: seven in-place Begins, eight initial fences, then 18
    # rotation fences and one Undo. Replacement files count as "other".
    # Mixed has a strict item in every 64-file probe.
    expected = 7 + 8 + 18 + 1 if expected_strict == 0 else 5000 + 79 + 1
    if groups["journal"]["calls"] != expected:
        raise ValueError("unexpected journal sync count")
    # Each rotation syncs a replacement and the containing directory.
    rotations = 19 if expected_strict == 0 else 72
    for group in ("directory", "other"):
        # Allow setup, history rotation, preferences and shutdown flushes.
        if not expected_strict + rotations <= groups[group]["calls"] <= expected_strict + 200:
            raise ValueError(f"{group} fsync count does not match durability policy")
    return row


def verify_normal_history(records):
    """Check the actual retained groups independently of the UI probe count."""
    # The final 500 operations retain the end of one rotated group,
    # one whole 256-file group and the 136 remaining transfers.
    cursor = 0
    seen = set()
    retained = []
    for size in (108, 256, 136):
        intents = records[cursor:cursor + size]
        cursor += size
        if len(intents) != size:
            raise ValueError("short rotated intent group")
        for intent in intents:
            pair = records[cursor:cursor + 2]
            cursor += 2
            if (intent["k"] != "op.begin" or intent["kind"] != "copy"
                    or intent["copy"]["strict_durability"] is not False
                    or intent["op"] in seen or len(pair) != 2):
                raise ValueError("invalid rotated copy intent")
            seen.add(intent["op"])
            step, commit = pair
            if (step["k"] != "step.done" or commit["k"] != "op.commit"
                    or not intent["op"] == step["op"] == commit["op"]
                    or step["created"] != intent["target"] or step.get("unsafe_direct")
                    or commit["items"] != 1 or commit["bytes"] != 4096):
                raise ValueError("invalid rotated copy receipt")
            retained.append((step["created"], step["observed"]))
    parts = records[cursor:]
    if (len(parts) < 2 or any(part["k"] != "copy.part" or part["op"] != parts[0]["op"]
                              or part["count"] != len(parts) or part["index"] != i
                              for i, part in enumerate(parts))
            or sum(len(part["entries"]) for part in parts) != 5000):
        raise ValueError("incomplete multipart Undo after rotation")
    entries = [(entry["target"], entry["identity"]["object"])
               for part in parts for entry in part["entries"]]
    if len({target for target, _ in entries}) != 5000 or entries[-500:] != retained:
        raise ValueError("rotated journal and Undo identities disagree")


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
                if mode == "profile-normal":
                    path = Path(tmp) / mode / "bench/state/hics-fm/undo.jsonl"
                    with path.open("rb") as journal:
                        verify_normal_history([json.loads(line) for line in journal])
    print(summary(rows))


if __name__ == "__main__":
    main()
