"""Diagnose profile-normal GUI intervals without changing the F5 budget sample."""
import argparse
import json
from pathlib import Path
import re

from check_copy_durability import verify


def analyze(log):
    row = verify(log, 0)
    lines = [line for line in log.splitlines() if line.startswith("MEASURE f5_stages_ns")]
    if len(lines) != 1 or not re.fullmatch(r"MEASURE f5_stages_ns(?: [a-z]+:[0-9]+:[0-9]+)+", lines[0]):
        raise ValueError("missing or ambiguous F5 stage trace")
    milestones = {}
    scans, applies = [], []
    scan = apply = full = None
    previous = aborted = restarts = 0
    prior = None
    pending_outer = False
    for token in lines[0].split()[2:]:
        name, timestamp, count = token.split(":")
        ns, entries = int(timestamp), int(count)
        if ns < previous or "done" in milestones or entries < 1:
            raise ValueError("invalid F5 stage time or destination")
        previous = ns
        if pending_outer:
            if name != "scan" or prior != ("scan", entries):
                raise ValueError("unpaired reentrant F5 scan")
            pending_outer = False
        elif name in ("start", "idle", "poll", "done") and name not in milestones:
            milestones[name] = ns
        elif name == "scan" and scan is None:
            scan = ns
        elif name == "scan" and scan is not None and prior == ("applied", entries):
            # FileView.onRefreshingChanged flushes pending work synchronously.
            # The nested true notification reaches the probe first. The outer
            # false notification then reads true too. Split at the nested start.
            scans.append((scan, ns))
            scan = ns
            pending_outer = True
            restarts += 1
        elif name == "apply" and scan is not None and apply is None:
            apply = ns
        elif name == "applied" and apply is not None:
            applies.append((apply, ns))
            full = ns if entries == 5001 else None
            apply = None
        elif name == "settled" and scan is not None:
            scans.append((scan, ns))
            aborted += int(apply is not None)
            scan = apply = None
        else:
            raise ValueError(f"unexpected F5 stage {name}")
        prior = (name, entries)
    if (list(milestones) != ["start", "idle", "poll", "done"] or scan is not None
            or full is None or entries != 5001):
        raise ValueError("incomplete F5 job or destination refresh")
    start, idle, poll, done = milestones.values()
    times = row["snapshot_ns"]
    if not times[0] <= start <= times[-1] <= idle or poll // 1_000_000 != row["wall_ms"]:
        raise ValueError("F5 stage trace disagrees with snapshot or wall time")

    def interval_stats(spans):
        def overlap(left, right):
            return sum(max(0, min(b, right) - max(a, left)) for a, b in spans)
        return dict(count=len(spans), total_ns=overlap(0, done),
                    during_busy_ns=overlap(start, idle), after_poll_ns=overlap(poll, done))

    # Progress is sampled. Do not infer a worker phase boundary from a timer tick.
    observed = list(zip(times, row["progress"]))
    first_processed = next(t for t, (_, _, processed) in observed if processed)
    checked_all = next(t for t, (_, checked, _) in observed if checked == 5000)
    return dict(first_processed_observed_ns=first_processed, checked_all_observed_ns=checked_all,
                diagnostic=True, wall_ms=row["wall_ms"], fsync=row["fsync"],
                click_to_busy_ns=start, busy_to_terminal_ns=times[-1] - start,
                terminal_to_idle_ns=idle - times[-1], idle_to_poll_ns=poll - idle,
                poll_to_observed_ns=done - poll, last_full_applied_ns=full,
                refreshing=interval_stats(scans), applied=interval_stats(applies),
                reentrant_restarts=restarts, interrupted_applies=aborted)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("log", type=Path)
    print(json.dumps(analyze(cli.parse_args().log.read_text()), indent=2))
