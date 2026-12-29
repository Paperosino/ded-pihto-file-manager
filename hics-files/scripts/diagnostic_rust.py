"""Optional uncached diagnostic batches. Never issue acceptance receipts."""
from collections import Counter
import re


def target(stage):
    _, package, test = stage.split(":", 2)
    if package == "hics-fm-core" and test.startswith((
        "mime::", "thumbnails::", "thumbnail_io::", "diagnostic_audit_negative_fixtures_pass"
    )):
        package = "hics-fm-backend-local"
    unstable = package == "hics-fm-api" and test.startswith("actions::")
    return package, unstable, test


def groups(sequence):
    """Only contiguous compatible stages, with bounded argv and timeout scope."""
    result = {}
    pending = []
    previous = None
    for stage in sequence:
        if not stage.startswith("rust:"):
            pending = []
            continue
        package, unstable, test = target(stage)
        if not re.fullmatch(r"[a-zA-Z0-9_:]+", test):
            pending = []
            continue
        if not pending or previous != (package, unstable) or len(pending) >= 24:
            pending = []
        previous = (package, unstable)
        if any(target(item)[2] == test for item in pending):
            raise ValueError(f"duplicate resolved diagnostic probe: {stage}")
        pending.append(stage)
        result[stage] = pending
    return {stage: items for stage, items in result.items() if len(items) > 1}


def command(stages):
    package, unstable, _ = target(stages[0])
    args = ["cargo", "test", "--locked", "--offline", "-p", package]
    if unstable:
        args += ["--features", "unstable"]
    return args + ["--", "--exact", "--test-threads=1", *(target(s)[2] for s in stages)]


def validate(stages, text):
    expected = Counter(target(stage)[2] for stage in stages)
    observed = Counter(re.findall(r"^test (\S+) \.\.\. ok$", text, re.M))
    if observed != expected or re.search(r"^test .* \.\.\. (?:ignored|FAILED)", text, re.M):
        raise ValueError(f"wrong diagnostic test set: missing={expected-observed}, extra={observed-expected}")
