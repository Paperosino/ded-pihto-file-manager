"""Paired release measurements on one immutable directory, with balanced process order."""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import statistics
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
run = runpy.run_path(str(ROOT / "scripts/view-perf.py"))["run"]


def summarize(pairs):
    if len(pairs) < 4 or len(pairs) % 2:
        raise ValueError("need at least two balanced pairs of runs")
    deltas = []
    for index, pair in enumerate(pairs):
        expected = ["before", "after"] if index % 2 == 0 else ["after", "before"]
        if pair.get("order") != expected:
            raise ValueError("unbalanced execution order")
        values = []
        for name in ("before", "after"):
            empty, full = pair[name]
            if (any(type(row["rss_kib"]) is not int for row in (empty, full))
                    or empty["rows"] != 0 or full["rows"] != 100000 or full["recycled"] is not True
                    or not 0 < empty["rss_kib"] < full["rss_kib"]):
                raise ValueError("incomplete directory observation")
            values.append(full["rss_kib"] - empty["rss_kib"])
        deltas.append(values[0]-values[1])
    return {"saved_kib": deltas, "median_saved_kib": statistics.median(deltas)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    binaries = {name: path.resolve(strict=True) for name, path in vars(args).items()}
    digests = {}
    for name, binary in binaries.items():
        with binary.open("rb") as stream:
            digests[name] = hashlib.file_digest(stream, "sha256").hexdigest()
    if digests["before"] == digests["after"]:
        parser.error("identical binaries")
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        probe = work / "probe.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"], text=True)
        subprocess.run(["c++", "-fPIC", "-shared", "-std=c++20", "-O2",
                        ROOT / "qa/view-perf/probe.cpp", "-o", probe, *flags.split()], check=True)
        empty = work / "empty"
        full = work / "files"
        empty.mkdir()
        full.mkdir()
        for i in range(100000):
            (full / f"entry-{i:06}").touch()
        pairs = []
        for binary in binaries.values():
            run(binary, probe, empty, 0, 0)
        for i in range(4):
            order = list(binaries) if i % 2 == 0 else list(reversed(binaries))
            pair = {"order": order}
            for name in order:
                binary = binaries[name]
                pair[name] = [run(binary, probe, empty, 0, 0), run(binary, probe, full, 100000, 5)]
            pairs.append(pair)
        print(json.dumps({"sha256":digests,"pairs":pairs,**summarize(pairs)},indent=2))


if __name__ == "__main__":
    main()
