"""Verify one real long-copy cancellation after the GUI process exits."""
import re
import stat


def verify(home, count, log):
    def require(ok, detail):
        if not ok:
            raise ValueError(f"long copy cancellation: {detail}")

    require("hics-fm-qml:" not in log and "Ambiguous shortcut" not in log, "QML diagnostics")
    lines = log.splitlines()
    require(not any(line.startswith("FAIL") for line in lines), "failure in app log")
    cursor = -1

    def event(prefix, pattern):
        nonlocal cursor
        matches = [(i, s) for i, s in enumerate(lines) if s.startswith(prefix)]
        require(len(matches) == 1, (prefix, matches))
        index, line = matches[0]
        match = re.fullmatch(pattern, line)
        require(index > cursor and match, f"invalid or out of order: {line}")
        cursor = index
        return tuple(map(int, match.groups()))

    ready, frame = event("UX003 ", r"UX003 copy button ready_ns=([0-9]+) frame_ns=([0-9]+)")
    require(0 < ready <= frame <= 200_000_000, (ready, frame))
    paused, total = event("PASS: long copy paused", r"PASS: long copy paused at (\d+)/(\d+)")
    event("PASS: reopened background", r"PASS: reopened background copy")
    hold, = event("PASS: long copy resumed", r"PASS: long copy resumed after (\d+) ms pause")
    clicked, = event("PASS copyCancel pressed", r"PASS copyCancel pressed after resume processed=(\d+)")
    copied, = event("PASS copyCancel terminal", r"PASS copyCancel terminal retry copied=(\d+)")
    final = event("PASS: long copy pause/cancel",
                  r"PASS: long copy pause/cancel: paused at (\d+)/(\d+), held 2000 ms, "
                  r"resumed, cancelled at (\d+)/(\d+); phase 4 partial report")
    processed = final[2]
    require(total == count + 3 and hold >= 2000 and final == (paused, total, processed, total)
            and total // 2 <= paused < clicked <= processed < total, (paused, hold, clicked, final))

    target = home / "folder"
    require(stat.S_ISDIR(target.lstat().st_mode), "replaced destination")
    names = {path.name for path in target.iterdir()}
    require(len(names) == copied <= processed, (len(names), copied, processed))
    expected = {"file2.txt": b"second file", "file10.txt": b"#!/bin/sh\n"}
    payloads = {f"payload-{i:04}.bin": i for i in range(count)}
    require(0 < len(names & payloads.keys()) < count, "not a partial payload")
    require(names <= expected.keys() | payloads.keys(), "unexpected target or staging entry")
    for name in expected.keys() | payloads.keys():
        original = home / name
        data = expected[name] if name in expected else payloads[name].to_bytes(2, "big") * 8192
        require(stat.S_ISREG(original.lstat().st_mode) and original.read_bytes() == data, original)
        if name in names:
            dest = target / name
            require(stat.S_ISREG(dest.lstat().st_mode) and not dest.samefile(original)
                    and dest.read_bytes() == data, dest)
    return (f"UX003 copy button ready_ns={ready} frame_ns={frame}",
            f"PASS copyCancel button phase=4 sources={count + 2} copied={copied} verified bytes and cleanup")
