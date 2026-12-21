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
    batch = []
    for event in records:
        if event["k"] == "op.begin":
            pending.add(event["op"])
        elif event["k"] in ("op.commit", "op.abort", "op.reviewed"):
            pending.remove(event["op"])
        elif event["k"] == "copy.batch":
            batch.extend(entry["target"] for entry in event["entries"])
    fixture_check(not pending, invariant="unsettled transfer after SIGTERM")
    actual = {entry.as_uri() for entry in target.iterdir() if entry.is_file()}
    fixture_check(len(batch) == len(set(batch)) and set(batch) == actual,
                  invariant=f"undo targets={len(batch)} files={len(actual)}")
    print(f"PASS SIGTERM paused={paused} seconds={elapsed:.6f} before={before} after={len(published)}")
