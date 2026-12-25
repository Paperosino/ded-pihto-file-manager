"""Signal the real application during a private 512-file transfer."""
import json
import os
import selectors
import subprocess
import time
from fixture_checks import fixture_check


def run(command, environment, private, home, count, paused):
    target = home / "folder"
    with subprocess.Popen(command, env=environment, stdout=subprocess.DEVNULL,
                          stderr=subprocess.PIPE) as proc:
        try:
            log = bytearray()
            with selectors.DefaultSelector() as selector:
                selector.register(proc.stderr, selectors.EVENT_READ)
                deadline = time.monotonic() + 55
                while True:
                    if paused and b'PASS: long copy paused at' in log:
                        break
                    if not paused and len(list(target.glob("payload-*.bin"))) >= 8:
                        break
                    if time.monotonic() > deadline:
                        raise RuntimeError(f"no active transfer: {log[-500:]!r}")
                    if selector.select(0.01):
                        part = os.read(proc.stderr.fileno(), 8192)
                        if not part:
                            raise RuntimeError(f"early exit: {log[-500:]!r}")
                        log.extend(part)
            before = len(list(target.glob("payload-*.bin")))
            fixture_check(0 < before < count, invariant="signal during partial publication")
            start = time.monotonic()
            proc.terminate()
            _, tail = proc.communicate(timeout=2)
            elapsed = time.monotonic() - start
            fixture_check(proc.returncode == 0 and elapsed <= 2,
                          invariant=f"termination rc={proc.returncode} seconds={elapsed} {tail[-500:]!r}")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    published = list(target.glob("payload-*.bin"))
    fixture_check(before <= len(published) <= count, invariant="published files preserved")
    fixture_check(not list(target.glob(".hics-copy-*")), invariant="no leftover staging")
    for index in range(count):
        name = f"payload-{index:04}.bin"
        expected = index.to_bytes(2, "big") * 8192
        fixture_check((home / name).read_bytes() == expected, invariant=f"source {name}")
        if (target / name).exists():
            fixture_check((target / name).read_bytes() == expected, invariant=f"target {name}")
    records = [json.loads(line) for line in (private / "state/hics-fm/undo.jsonl").read_text().splitlines()]
    pending = set()

    for event in records:
        if event["k"] == "op.begin":
            pending.add(event["op"])
        elif event["k"] in ("op.commit", "op.abort", "op.reviewed"):
            pending.remove(event["op"])
    fixture_check(not pending, invariant="unsettled transfer after SIGTERM")
    verify_undo(records, target)
    print(f"PASS SIGTERM paused={paused} seconds={elapsed:.6f} before={before} after={len(published)}")


def verify_undo(records, target):
    """The last journal group must authorize exactly the files still on disk."""
    groups = [event for event in records if event["k"] in ("copy.batch", "copy.part")]
    fixture_check(bool(groups) and records[-len(groups):] == groups,
                  invariant="missing or interrupted final Undo group")
    actual = {entry.as_uri(): entry.lstat() for entry in target.iterdir() if entry.is_file()}
    seen = set()
    for index, event in enumerate(groups):
        if len(groups) == 1:
            fixture_check(event["k"] == "copy.batch", invariant="incomplete multipart Undo")
        else:
            fixture_check(event["k"] == "copy.part" and event["op"] == groups[0]["op"]
                          and event["index"] == index and event["count"] == len(groups),
                          invariant="invalid multipart Undo sequence")
        fixture_check(bool(event["entries"]), invariant="empty Undo group")
        for entry in event["entries"]:
            uri = entry["target"]
            fixture_check(uri in actual and uri not in seen, invariant="unexpected Undo target")
            seen.add(uri)
            obj = entry["identity"]["object"]
            st = actual[uri]
            fixture_check((obj["device_major"], obj["device_minor"], obj["inode"]) ==
                          (os.major(st.st_dev), os.minor(st.st_dev), st.st_ino),
                          invariant="Undo target identity changed")
    fixture_check(seen == set(actual), invariant=f"undo targets={len(seen)} files={len(actual)}")
