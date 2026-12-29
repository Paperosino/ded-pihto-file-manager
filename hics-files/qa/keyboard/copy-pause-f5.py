"""Reconcile two observed pauses, final UI counters, report rows and directory contents."""
import json
import re
import stat
import sys
from pathlib import Path

from fixture_checks import expect_equal, fixture_check

SOURCE = "file:///work/home/a/"
TARGET = "file:///work/home/b/"


def payloads(count):
    return {f"payload-{i:04}.bin": i.to_bytes(2, "big") * 2048 for i in range(count)}


def prepare(root, count):
    for name, data in payloads(count).items():
        (root / "home/a" / name).write_bytes(data)
    (root / "home/b/sentinel").write_bytes(b"untouched")


def contents(directory):
    result = {}
    for path in directory.iterdir():
        fixture_check(stat.S_ISREG(path.lstat().st_mode), invariant="regular entries only")
        result[path.name] = path.read_bytes()
    return result


def verify(root, count):
    lines = [line for line in (root / "window.log").read_text().splitlines() if line.startswith("F5 ")]
    expect_equal(len(lines), 3, case="two pauses and a terminal snapshot")
    observations = []
    for number, line in enumerate(lines[:2], 1):
        match = re.fullmatch(rf"F5 pause={number} processed=(\d+) published=(\d+) quiet_ms=(\d+)", line)
        fixture_check(match is not None, invariant="ordered pause markers")
        processed, published, quiet = map(int, match.groups())
        fixture_check(count * number // 4 <= processed < count and 0 < published < count and quiet >= 500,
                      invariant="nonempty partial transfer held for at least 500 ms")
        observations.append((processed, published))
    fixture_check(all(b > a for a, b in zip(*observations)), invariant="resume advanced model and disk")
    match = re.fullmatch(r"F5 cancelled copied=(\d+) processed=(\d+) unprocessed=(\d+)", lines[2])
    fixture_check(match is not None, invariant="terminal counters")
    copied, processed, remaining = map(int, match.groups())
    expect_equal(copied, observations[1][1], case="no further publication after paused cancellation")
    fixture_check(copied <= processed <= copied + 1 and processed + remaining == count and remaining > 0,
                  invariant="at most one interrupted entry")
    saved = json.loads((root / "state/hics-fm/reports/last-copy-report.json").read_bytes())
    expect_equal((saved["format"], saved["version"], saved["resultsComplete"]),
                 ("hics-copy-report", 1, True), case="complete diagnostics")
    for key, value in dict(phase=4, total=count, copied=copied, processed=processed,
                           failed=0, unprocessed=remaining).items():
        expect_equal(saved["summary"][key], value, case=f"saved counter {key}")
    expected = payloads(count)
    sources = {SOURCE + name for name in expected}
    expect_equal(sorted(saved["requestedSources"]), sorted(sources), case="exact source request")
    expect_equal(contents(root / "home/a"), expected, case="all original bytes")
    destination = {"sentinel": b"untouched"}
    seen = set()
    for row in saved["results"]:
        uri = row["uri"]
        fixture_check(uri in sources and uri not in seen, invariant="unique requested row")
        seen.add(uri)
        if row["status"] == "cancelled":
            continue
        fixture_check(row["status"] in ("ok", "warning"), invariant="completed row")
        name = uri.removeprefix(SOURCE)
        expect_equal(row["targetUri"], TARGET + name, case="published URI")
        destination[name] = expected[name]
    expect_equal(len(seen), processed, case="one row per processed entry")
    expect_equal(len(destination) - 1, copied, case="published count")
    expect_equal(contents(root / "home/b"), destination, case="exact partial result without temporary files")
    for name in destination.keys() - {"sentinel"}:
        fixture_check(not (root / "home/b" / name).samefile(root / "home/a" / name),
                      invariant="copy is not a hard link")
    print(*lines, sep="\n")


if __name__ == "__main__":
    command, folder, size = sys.argv[1:]
    {"prepare": prepare, "verify": verify}[command](Path(folder), int(size))
