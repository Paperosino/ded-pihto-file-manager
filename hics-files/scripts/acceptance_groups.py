"""Opt-in Cargo groups for one barrier-free sequence of uncached Rust stages.

No default approvals. A trusted coordinator reviews isolation on the exact
revision, confirms unique ownership across package targets, and supplies only
names safe to share a serial harness (including hooks, fixtures and children).
Use review() with independent Cargo --list and --list --ignored captures.
Use plan() on the original ordered phase. A str means keep the old single stage.
run_group() calls the normal run_stage once. Never retry a failed group.
Keep the returned steps and recheck with verify() at publish. No cache hits,
cache writes, inferred doctest coverage, or direct execution of artifacts.
The timeout of run_stage applies to the whole group. Cargo output is trusted
only under the ordinary reviewed-source policy, not against forged test output.
"""
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re

_NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)*")
_CARGO = ("cargo", "test", "--locked", "--offline", "-p")
_SINGLE = {"hics-fm-app", "hics-fm-cli", "hics-fm-qt", "hics-fm-hics"}


def _require(ok, message):
    if not ok:
        raise ValueError(message)


def _sha(data):
    return hashlib.sha256(data).hexdigest()


def _json(obj):
    return (json.dumps(obj, sort_keys=True, separators=(",", ":")) + "\n").encode()


def _body(raw, header):
    """Recognize exactly one Cargo harness. Preserve offsets in original bytes."""
    lines = raw.splitlines(keepends=True)
    pos = 0
    while pos < len(lines) and re.fullmatch(rb" +Compiling [^\r\n]+\n", lines[pos]):
        pos += 1
    _require(len(lines) >= pos + 3 and re.fullmatch(
        rb" +Finished `test` profile \[unoptimized[^]]*\] target\(s\) in [^\r\n]+\n",
        lines[pos]), "missing clean debug Cargo boundary")
    _require(lines[pos + 1].lstrip(b" ") == header,
             "wrong or additional Cargo harness")
    start = pos + 2 + (lines[pos + 2] == b"\n")
    return sum(map(len, lines[:start])), lines[start:]


def _listing(raw, header):
    _, lines = _body(raw, header)
    lines = [line for line in lines if line != b"\n"]
    _require(lines, "no list summary")
    names = set()
    for line in lines[:-1]:
        _require(line.endswith(b": test\n"), "unknown list entry")
        name = line[:-7].decode()
        _require(name and name not in names, "repeated list entry")
        names.add(name)
    _require(re.fullmatch(rb"%d tests?, 0 benchmarks?\n" % len(names), lines[-1]),
             "inconsistent list count")
    return names


@dataclass(frozen=True)
class Review:
    package: str
    target: str
    features: tuple
    revision: str
    inputs: str
    phase: str
    environment: str
    header: bytes
    lists: tuple
    approved: frozenset
    roster: frozenset

    def prefix(self):
        features = ("--features", ",".join(self.features)) if self.features else ()
        return _CARGO[:2] + features + _CARGO[2:] + (self.package,)

    def selector(self):
        return ("--lib",) if self.target == "lib" else ("--test", self.target[5:])


def review(*, package, target, features, revision, inputs, phase, env, executable,
           listing, ignored, isolated, listing_code, ignored_code):
    """Return None on uncertain discovery. inputs is a trusted SHA256 of inputs
    including configuration, target, toolchain and the sealed binary pair.
    isolated is an explicit per-revision allowlist, never derived from test output.
    executable identifies the independently observed Cargo target, not a command.
    """
    if (type(listing_code) is not int or listing_code != 0
            or type(ignored_code) is not int or ignored_code != 0
            or package in _SINGLE or not re.fullmatch(r"hics-fm-[a-z0-9-]+", package)
            or not re.fullmatch(r"[a-f0-9]{40}", revision)
            or not re.fullmatch(r"[a-f0-9]{64}", inputs) or not phase
            or not re.fullmatch(r"lib|test:[a-zA-Z0-9_-]+", target)
            or not all(re.fullmatch(r"[a-zA-Z0-9_-]+", f) for f in features)
            or any(k.startswith("CARGO_PROFILE_") for k in env)
            or "CARGO_BUILD_TARGET" in env):
        return None
    path = Path(executable)
    stem = package.replace("-", "_") if target == "lib" else target[5:]
    if (not path.is_absolute() or ".." in path.parts or path.parts[-3:-1] != ("debug", "deps")
            or not re.fullmatch(re.escape(stem) + "-[0-9a-f]{16}", path.name)):
        return None
    label = "unittests src/lib.rs" if target == "lib" else f"tests/{stem}.rs"
    header = f"Running {label} ({path})\n".encode()
    try:
        roster = _listing(listing, header)
        skip = _listing(ignored, header)
    except ValueError:
        return None
    if not skip <= roster:
        return None
    names = frozenset(n for n in isolated if n in roster and n not in skip
                      and not n.startswith("ancestry::")
                      and not n.endswith("fallback_real_second_volume_retains_original"))
    return Review(package, target, tuple(features), revision, inputs, phase, _sha(_json(env)),
                  header, (_sha(listing), _sha(ignored)), names, frozenset(roster))


@dataclass(frozen=True)
class Group:
    review: Review
    stages: tuple

    @property
    def names(self):
        return tuple(stage.split(":", 2)[2] for stage in self.stages)

    @property
    def argv(self):
        return list(self.review.prefix() + self.review.selector() + ("--", "--exact")
                    + self.names + ("--test-threads=1",))

    def identity(self):
        r = self.review
        return dict(revision=r.revision, inputs=r.inputs, phase=r.phase, environment=r.environment,
                    argv=self.argv, harness=r.header.decode().strip(), lists=r.lists,
                    stages=self.stages, profile="test", package=r.package, target=r.target)


def plan(stages, commands, reviews):
    """Preserve ordering, barriers, and original IDs. Unknown or overlapping
    approvals, remapped names, flags and singleton runs stay on Cargo unchanged.
    """
    reviews = [r for r in reviews if r is not None]
    _require(len(stages) == len(set(stages)), "duplicate stage in plan")
    result = []
    for stage in stages:
        parts = stage.split(":", 2)
        candidates = []
        name = ""
        if len(parts) == 3 and parts[0] == "rust" and _NAME.fullmatch(parts[2]):
            _, package, name = parts
            candidates = [r for r in reviews if package == r.package and name in r.roster
                          and tuple(commands.get(stage, ())) == r.prefix() + (name, "--", "--exact")]
        if len(candidates) != 1 or name not in candidates[0].approved:
            result.append(stage)
            continue
        r = candidates[0]
        if (result and isinstance(result[-1], Group) and result[-1].review == r
                and len(result[-1].stages) < 32):
            result[-1] = Group(r, result[-1].stages + (stage,))
        else:
            result.append(Group(r, (stage,)))
    return [g.stages[0] if isinstance(g, Group) and len(g.stages) == 1 else g for g in result]


def _validate(group):
    names = set(group.names)
    n = len(group.stages)
    r = group.review
    _require(n <= len(r.roster) and 2 <= n <= 32 and len(names) == n and names <= r.approved
             and all(_NAME.fullmatch(name) and f"rust:{r.package}:{name}" in group.stages
                     for name in names), "group outside approved set")
    _require(len({s.replace(":", "_") for s in group.stages}) == n, "stage log collision")


def audit(raw, group, code):
    """Return exact name -> (byte offset, original line), only on total success."""
    _validate(group)
    return parse_harness(raw, code, group.review.header, group.names, len(group.review.roster))


def parse_harness(raw, code, header, expected, total):
    """Audit the original byte stream against a separately supplied expectation."""
    _require(type(code) is int and code == 0, "Cargo failed")
    names = set(expected)
    n = len(expected)
    _require(2 <= n <= total and n == len(names), "invalid expected set")
    _require(not re.search(rb"\b(?:SKIPPED|FAILED)\b", raw), "skip or failure")
    offset, lines = _body(raw, header)
    _require(lines and lines[0] == f"running {n} tests\n".encode(), "running count mismatch")
    offset += len(lines[0])
    rows = {}
    for line in lines[1:n + 1]:
        match = re.fullmatch(rb"test (\S+) \.\.\. ok\n", line)
        _require(match, "non-success or extraneous harness output")
        name = match[1].decode()
        _require(name in names and name not in rows, "unexpected or repeated test")
        rows[name] = offset, line
        offset += len(line)
    _require(rows.keys() == names, "missing test")
    _require(re.fullmatch(
        rb"\ntest result: ok\. %d passed; 0 failed; 0 ignored; 0 measured; %d filtered out; "
        rb"finished in [0-9]+\.[0-9]+s\n\n?" % (n, total - n), b"".join(lines[n + 1:])),
        "inconsistent, interrupted or extra harness summary")
    return rows


def _evidence(group, raw, code):
    rows = audit(raw, group, code)
    digest = _sha(raw)
    receipt = _sha(_json(dict(**group.identity(), exit=code, sha256=digest)))
    steps = {}
    for stage, name in zip(group.stages, group.names, strict=True):
        offset, line = rows[name]
        steps[stage] = dict(status="PASS", exit=code, log=_sha(line), group=digest, receipt=receipt,
                            offset=offset, length=len(line))
    return steps, rows


def _paths(out, group):
    stem = "group-" + _sha(_json(group.identity()))
    return out / (stem + ".log"), out / (stem + ".json")


def _stage_path(out, stage):
    return out / (stage.replace(":", "_") + ".log")


def _check_inputs(group, env, current):
    review = group.review
    _require(current() == (review.revision, review.inputs)
             and _sha(_json(env)) == review.environment, "group inputs changed")


def run_group(group, out, env, run_stage, current):
    """Use a fresh private output directory under qa.lock. current() must
    independently re-read (Git revision, input digest). Never rerun on errors.
    """
    _validate(group)
    _check_inputs(group, env, current)
    log, manifest = _paths(out, group)
    _require(not log.exists() and not manifest.exists()
             and not any(_stage_path(out, s).exists() for s in group.stages),
             "existing or partially cached group")
    code = run_stage(group.argv, log, env)
    raw = log.read_bytes()
    receipt = dict(**group.identity(), exit=code, sha256=_sha(raw))
    manifest.write_bytes(_json(receipt))
    _check_inputs(group, env, current)
    steps, rows = _evidence(group, raw, code)
    for stage, name in zip(group.stages, group.names, strict=True):
        with _stage_path(out, stage).open("xb") as stream:
            stream.write(rows[name][1])
    return steps


def verify(group, out, env, current, steps):
    """Rebuild from the trusted plan and raw log before publishing steps."""
    _validate(group)
    _check_inputs(group, env, current)
    log, manifest = _paths(out, group)
    raw = log.read_bytes()
    expected = dict(**group.identity(), exit=0, sha256=_sha(raw))
    _require(manifest.read_bytes() == _json(expected), "group receipt mismatch")
    rebuilt, rows = _evidence(group, raw, 0)
    for stage, name in zip(group.stages, group.names, strict=True):
        _require(steps.get(stage) == rebuilt[stage]
                 and _stage_path(out, stage).read_bytes() == rows[name][1],
                 f"stage evidence mismatch: {stage}")
