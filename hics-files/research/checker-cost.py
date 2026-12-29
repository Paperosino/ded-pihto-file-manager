"""Offline comparison of two Python checks. Run from hics-files."""
from itertools import product
from pathlib import Path
from statistics import median
import subprocess
import sys
import timeit
import tracemalloc

sys.path.insert(0, str(Path("scripts").resolve()))


def version(path, name, revision):
    old = subprocess.check_output(["git", "show", revision + ":./" + path])
    namespace = {"__name__": "baseline", "__file__": str(Path(path).resolve())}
    exec(compile(old, path, "exec"), namespace)
    return namespace[name]


def versions(path, name):
    return version(path, name, "5a175656"), version(path, name, "c96305ad")


def compare(label, functions, repeats):
    times = [[], []]
    for i in range(7):
        for j in ((0, 1) if i % 2 == 0 else (1, 0)):
            times[j].append(timeit.timeit(functions[j], number=repeats) * 1e6 / repeats)
    print(label, "median us", *(round(median(series), 2) for series in times))


def outcome(fn, row):
    try:
        return fn(row)
    except ValueError:
        return "invalid"


before, after = versions("scripts/copy_perf.py", "delivery_gap")
cases = 0
for n in range(5):
    for stamps in product((-1, 0, False, 1, 2, 1_999_999, 2_000_000, None), repeat=n):
        row = dict(wall_ms=1, snapshot_ns=list(stamps), snapshots=n)
        assert outcome(before, row) == outcome(after, row), stamps
        cases += 1
print("equivalent traces", cases)
for n in (80, 5000):
    row = dict(wall_ms=250, snapshot_ns=list(range(0, n*1000, 1000)), snapshots=n)
    assert before(row) == after(row) == 1000
    compare(f"{n} stamps", [lambda: before(row), lambda: after(row)], 100)
    for fn in (before, after):
        tracemalloc.start()
        fn(row)
        peak = tracemalloc.get_traced_memory()[1]
        tracemalloc.stop()
        print("peak traced bytes", peak)

sources = [p.read_text() for p in sorted(Path("qml/Hics/Files").glob("*.qml"))]
old_parse, new_parse = versions("qa/keyboard/acceptance.py", "parse_shortcuts")
expected = [old_parse(text, {}) for text in sources]
assert expected == [new_parse(text, {}) for text in sources]
print("files", len(sources), "entries", sum(map(len, expected)))
compare("parse shortcuts", [lambda: [old_parse(t, {}) for t in sources],
                            lambda: [new_parse(t, {}) for t in sources]], 2)
