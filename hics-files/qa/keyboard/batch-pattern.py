"""Verify keyboard rename checkpoints from outside the application process."""
import json
import os
from pathlib import Path
import stat
import subprocess
import sys

INPUT = ("12-alpha.txt", "34-bravo.bin")
OUTPUT = {
    "range": ("alp-001.txt", "bra-002.bin"),
    "regex": ("alpha-12.txt", "bravo-34.bin"),
    "scope": ("12-alpha.new", "34-bravo.new"),
    "case": ("12-ALPHA.txt", "34-BRAVO.bin"),
    "translit": ("12-ezh.txt", "34-shchuka.bin"),
    "conflicts": ("joined", "joined (2)"),
}
DATA = (b"alpha\x00\xff\n", b"bravo\n\x00")


def inputs(case):
    return ("12-еж.txt", "34-щука.bin") if case == "translit" else INPUT


def stages(case):
    if case == "conflicts":
        return ("blocked", "excluded", "preview", "applied", "restored")
    first = "invalid" if case in ("range", "regex") else "baseline"
    return (first, "preview", "applied", "restored")


def inventory(home, names):
    if not stat.S_ISDIR(home.lstat().st_mode) or set(home.iterdir()) != {home / n for n in names}:
        raise ValueError(f"unexpected directory contents, expected {names}")
    identities = []
    for name, payload in zip(names, DATA, strict=True):
        file = home / name
        info = file.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise ValueError(f"unexpected file type or link count for {name}")
        if info.st_size != len(payload) or file.read_bytes() != payload:
            raise ValueError(f"file bytes changed for {name}")
        identities.append((info.st_dev, info.st_ino))
    return identities


def batch(records, pairs, undo_of):
    kinds = ["batch.begin", "batch.plan", "batch.plan", "batch.ready",
             "step.done", "step.done", "step.done", "step.done", "op.commit"]
    if [row["k"] for row in records] != kinds:
        raise ValueError("expected exactly one two-file batch")
    head = records[0]
    op = head["op"]
    if not op or op == undo_of or head["undo_of"] != undo_of or head["count"] != 2:
        raise ValueError("invalid batch or inverse identity")
    if any(row["op"] != op for row in records) or records[-1]["items"] != 2:
        raise ValueError("incomplete or interleaved commit")
    plans = records[1:3]
    if [row["index"] for row in plans] != [0, 1]:
        raise ValueError("wrong plan order")
    if {(row["entry"]["source"], row["entry"]["target"]) for row in plans} != pairs:
        raise ValueError("journal targets differ from the expected preview")
    return op


def verify(home, journal, case, before, stage, forward):
    names = OUTPUT[case] if stage == "applied" else inputs(case)
    if inventory(home, names) != before:
        raise ValueError(f"{stage} replaced an original inode")
    try:
        raw = journal.read_bytes()
    except FileNotFoundError:
        raw = b""
    if stage in stages(case)[:-2]:
        if raw:
            raise ValueError(f"{stage} wrote a journal before confirmation")
        return b""
    if not raw.endswith(b"\n"):
        raise ValueError("missing or torn journal")
    pairs = {((home / a).as_uri(), (home / b).as_uri())
             for a, b in zip(inputs(case), OUTPUT[case], strict=True)}
    records = [json.loads(line) for line in raw.splitlines()]
    if stage == "applied":
        batch(records, pairs, None)
        return raw
    if stage != "restored" or not forward or not raw.startswith(forward):
        raise ValueError("missing or replaced forward receipt")
    op = batch(records[:9], pairs, None)
    batch(records[9:], {(b, a) for a, b in pairs}, op)
    return raw


def exercise(case):
    home = Path("/work/home")
    journal = Path("/work/state/hics-fm/undo.jsonl")
    sequence = stages(case)
    for name, payload in zip(inputs(case), DATA, strict=True):
        with (home / name).open("xb") as stream:
            stream.write(payload)
    before = inventory(home, inputs(case))
    forward = restored = b""
    index = 0
    with subprocess.Popen(["/app"], env={**os.environ, "LD_PRELOAD": "/probe.so"},
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
        try:
            for line in app.stdout:
                sys.stderr.buffer.write(line)
                if not line.startswith(b"CHECK "):
                    continue
                if index >= len(sequence) or line != f"CHECK {sequence[index]}\n".encode():
                    raise ValueError(f"unexpected checkpoint {line!r}")
                stage = sequence[index]
                receipt = verify(home, journal, case, before, stage, forward)
                # Retain the checked mapping even after Undo restores the directory.
                names = OUTPUT[case] if stage == "applied" else inputs(case)
                print("DISK", stage, json.dumps(dict(zip(names, before, strict=True)),
                                                 ensure_ascii=False), file=sys.stderr)
                if stage == "applied":
                    forward = receipt
                elif stage == "restored":
                    restored = receipt
                index += 1
                app.stdin.write(b"+")
                app.stdin.flush()
            if app.wait() or index != len(sequence):
                raise RuntimeError(f"incomplete {case} run at {index}, exit={app.returncode}")
        finally:
            if app.poll() is None:
                app.kill()
                app.wait()
    if verify(home, journal, case, before, "restored", forward) != restored:
        raise ValueError("journal changed after Undo")
    print(f"PASS keyboard batch-pattern {case} preview apply undo")


if __name__ == "__main__":
    exercise(os.environ["CASE"])
