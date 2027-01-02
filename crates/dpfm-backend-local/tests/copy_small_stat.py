"""Profile unique source observations on the 5000-file direct VFS workload."""
from collections import Counter
import json
from pathlib import Path
import runpy
import sys

HERE = Path(__file__).parent
window = runpy.run_path(str(HERE / "copy_window_trace.py"))
reopen = runpy.run_path(str(HERE / "copy_reopen_trace.py"))
require = reopen["require"]


def profile(lines):
    stats = Counter()
    pin = reader = table = None
    invalid = checked = retried = False
    for line in lines:
        stat = reopen["STAT"].search(line)
        if stat:
            fd, mask = stat.groups()
            if pin and fd in (pin, reader) and set(mask.split("|")) == reopen["IDENTITY"]:
                raise ValueError("duplicate legacy mount observation")
            if "STATX_MNT_ID_UNIQUE" not in mask:
                continue
            if "AT_STATX_DONT_SYNC" in line and "stx_mode=S_IFREG" in line:
                require(pin is None, "unfinished source observation")
                require("STATX_MNT_ID_UNIQUE" in line.split("{stx_mask=")[-1].split(",")[0],
                        "kernel omitted unique mount ID on pin")
                pin = fd
                invalid = checked = retried = False
            elif reader and fd == reader:
                require("AT_STATX_FORCE_SYNC" in line and "stx_mode=S_IFREG" in line,
                        "missing fresh regular-file baseline")
                require("STATX_MNT_ID_UNIQUE" in line.split("{stx_mask=")[-1].split(",")[0],
                        "kernel omitted unique mount ID on reader")
                stats["legacy" if invalid else "direct"] += 1
                pin = reader = None
            continue
        opened = reopen["OPEN"].search(line)
        if not opened:
            continue
        base, name, flags, resolve, result, error = opened.groups()
        if error == "EAGAIN":
            if pin and not name:
                retried = True
            continue
        if name == "thread-self/fd":
            require(result != "-1", "failed table open")
            stats["tables"] += 1
            table = result
        if not pin:
            continue
        if not name:
            require(not invalid and base == pin and reader is None and reopen["STRICT"] <= set(resolve.split("|")),
                    "unexpected direct pin or resolution")
            if error == "EINVAL":
                require(not retried, "fallback after an earlier resolution error")
                stats["unsupported"] += 1
                invalid = True
                continue
        elif name == pin and base == table and invalid:
            if "O_PATH" in flags:
                require("O_NOFOLLOW" in flags and result != "-1", "unchecked proc link")
                checked = True
                continue
            require(checked, "missing proc link probe")
        else:
            continue
        require(result != "-1" and reopen["ACCESS"] <= set(flags.split("|"))
                and not {"O_PATH", "O_RDWR", "O_WRONLY", "O_TRUNC"} & set(flags.split("|")),
                "failed or unsafe reopen")
        reader = result
    require(pin is None, "missing source reopen or forced statx")
    return stats


def controls():
    start = ('statx(4, "", AT_EMPTY_PATH|AT_STATX_DONT_SYNC, STATX_ALL|STATX_MNT_ID_UNIQUE, '
             '{stx_mask=STATX_ALL|STATX_MNT_ID_UNIQUE, stx_mode=S_IFREG|0600}) = 0')
    end = start.replace("statx(4", "statx(6").replace("DONT", "FORCE")
    access = "O_RDONLY|O_NONBLOCK|O_NOCTTY|O_CLOEXEC"
    strict = "|".join(sorted(reopen["STRICT"]))
    direct = f'openat2(4, "", {{flags={access}|O_EMPTYPATH, resolve={strict}}}, 24) = 6'
    old = 'statx(4, "", AT_EMPTY_PATH, STATX_TYPE|STATX_INO|STATX_MNT_ID, {}) = 0'
    table = 'openat2(7, "thread-self/fd", {flags=O_PATH|O_CLOEXEC, resolve=0}, 24) = 8'
    link = 'openat2(8, "4", {flags=O_PATH|O_NOFOLLOW, resolve=0}, 24) = 9'
    legacy = f'openat2(8, "4", {{flags={access}, resolve=0}}, 24) = 6'
    fallback = direct[:-1] + "-1 EINVAL"
    require(profile([start, direct, end]) == Counter(direct=1), "direct control")
    require(profile([start, fallback, table, link, legacy, end,
                     start, fallback, link, legacy, end]) == Counter(legacy=2, tables=1, unsupported=2),
            "legacy reuse control")
    for bad in ([start, fallback, table, fallback, link, legacy, end],
                [start, direct, old.replace("(4", "(6"), end],
                [start, direct, end.replace("stx_mask=STATX_ALL|STATX_MNT_ID_UNIQUE", "stx_mask=STATX_ALL")],
                [start, fallback.replace("EINVAL", "EAGAIN"), fallback, table, link, legacy, end],
                [start, old, direct, end], [start, direct, old, end], [start, direct],
                [start, direct, end.replace("FORCE", "DONT")],
                [start, fallback, table, legacy, end], [start, direct, end.replace("(6", "(5")]):
        try:
            profile(bad)
        except ValueError:
            continue
        raise AssertionError("accepted duplicate or incomplete statx sequence")


if __name__ == "__main__":
    controls()
    if sys.argv[1:] == ["--self-test"]:
        print("PASS synthetic small-window stat controls")
    else:
        directory, = map(Path, sys.argv[1:])
        report = json.loads((directory / "verify.json").read_text())
        window["batch_result"](report)
        traces = {int(p.suffix[1:]): p.read_text(errors="replace").splitlines()
                  for p in directory.glob("calls.[0-9]*")}
        transfers = window["counts"](traces, report["files"])
        total = Counter()
        for lines in window["workers"](traces):
            stats = profile(lines)
            require(stats["direct"] + stats["legacy"] == window["transfers"](lines).total(),
                    "worker publication and baseline counts differ")
            total.update(stats)
        require(total["tables"] <= 79, "more than one table per window on average")
        require(total["unsupported"] == total["legacy"],
                "expected one initial EINVAL per numeric reopen")
        print("PASS VFS 5000", dict(total), dict(transfers))
