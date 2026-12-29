"""Strict REQ-VFS-094 runner. Durations in ns, allocations in bytes, calls per minute."""
import argparse
import json
from vfs_budget_contract import ROOT, SPEC, parse
import math
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile

MS = 1_000_000
MIB = 1024**2
BUDGET = {
    "ext4-10000": 60*MS, "ext4-100000": 450*MS, "xfs-100000": 400*MS,
    "tmpfs-10000": 25*MS, "ring": 350*MS, "fallback": 700*MS,
    "stat": 4000, "first": 25*MS, "memory": 12*MIB, "cache": 64*MIB,
    "watch": 2*60, "read": 20000, "mount": 5*MS,
}


def passed(value, budget):
    return (type(value) in (int, float) and math.isfinite(value)
            and value > 0 and value * 100 <= budget * 115)


def report(samples, errors):
    return dict(errors=errors, tolerance_percent=15, results={
        key: dict(budget=limit, sample=samples.get(key),
                  verdict="missing" if key not in samples else
                  "pass" if passed(samples[key], limit) else "fail")
        for key, limit in BUDGET.items()
    })


def verify(samples):
    if samples.keys() != BUDGET.keys():
        raise ValueError(f"unexpected or missing budgets: {samples.keys() ^ BUDGET.keys()}")
    failed = []
    for key, budget in BUDGET.items():
        value = samples[key]
        if not passed(value, budget):
            failed.append(key)
    if failed:
        raise ValueError(f"invalid or above 115%: {failed}")


def revision():
    """Describe the checkout, not the provenance of the separately built binary."""
    def git(*args):
        return sp.check_output(["git", "--no-optional-locks", *args], cwd=ROOT,
                               timeout=15, text=True, stderr=sp.PIPE).strip()

    try:
        return dict(sha=git("rev-parse", "HEAD"), dirty=bool(git("status", "--porcelain")))
    except (OSError, sp.SubprocessError, UnicodeError):
        # Keep diagnostic measurements usable outside a checkout.
        return None


def verify_candidate(data, sha):
    """Check a decoded VFS report against the independently selected candidate."""
    if (not isinstance(sha, str) or not re.fullmatch("[0-9a-f]{40}", sha)
            or not isinstance(data, dict) or data.get("errors") != []):
        raise ValueError("invalid candidate SHA or VFS collection errors")
    profile = data.get("profile")
    if (not isinstance(profile, dict) or profile.get("sha") != sha
            or profile.get("dirty") is not False):
        raise ValueError("unverified VFS checkout")
    rows = data.get("results")
    if (not isinstance(rows, dict) or rows.keys() != BUDGET.keys()
            or not all(isinstance(row, dict) for row in rows.values())):
        raise ValueError("incomplete VFS results")
    samples = {key: row.get("sample") for key, row in rows.items()}
    verify(samples)
    if (samples["first"] > samples["ext4-100000"]
            or any(type(v) is not int for k, v in samples.items() if k not in ("stat", "read"))):
        raise ValueError("invalid batch order or fractional VFS counter")
    if data != dict(report(samples, []), profile=profile):
        raise ValueError("inconsistent VFS budget, verdict or tolerance")


def filesystem(path):
    if not path.is_absolute() or not path.is_dir():
        raise ValueError("absolute existing directory required")
    fs = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", path],
                         timeout=5, text=True).strip()
    if not fs:
        raise ValueError("unknown filesystem")
    return fs


def disk(path, expected=None):
    fs = filesystem(path)
    if fs in ("tmpfs", "ramfs") or (expected and fs != expected):
        raise ValueError(f"expected {expected or 'disk'}, got {fs}")


def trace_calls(lines):
    markers = [i for i, line in enumerate(lines) if 'write(1, "WATCH_' in line]
    if (len(markers) != 2 or "WATCH_BEGIN" not in lines[markers[0]]
            or "WATCH_END" not in lines[markers[1]]):
        raise ValueError("missing watch interval")
    # Count syscall entries across all threads. A resumed line is not a second call.
    total = 0
    for line in lines[markers[0]+1:markers[1]]:
        if re.match(r"^\d+\s+\w+\(", line):
            total += 1
        elif not re.match(r"^\d+\s+(<\.\.\. |--- |\+\+\+ )", line):
            raise ValueError("unrecognized strace record")
    return total


def run(binary, mode, root, *args):
    env = {k: v for k, v in os.environ.items() if not k.startswith("HICS_FM_")}
    prefix = []
    if mode == "fallback":
        env["HICS_FM_DISABLE_IO_URING"] = "1"
    if mode in ("memory", "cache"):
        env.update(HICS_FM_MEMSTATS="1", LD_PRELOAD="libjemalloc.so.2")
    if mode == "mount":
        prefix = ["unshare", "--user", "--map-root-user", "--mount", "--propagation", "private"]
    if mode == "watch":
        prefix = ["strace", "--kill-on-exit", "-f", "-C", "-o", root/"trace"]
    out = sp.check_output([*prefix, binary, mode, root, *args], env=env, text=True, timeout=150)
    if mode == "watch":
        if out.splitlines() != ["WATCH_BEGIN", "WATCH_END"]:
            raise ValueError("incomplete watch")
        return trace_calls((root/"trace").read_text().splitlines())
    if mode == "micro":
        return {key: json.loads((root/key/"new/estimates.json").read_text())["median"]["point_estimate"]
                for key in ("stat", "read")}
    name, *values = out.split()
    if name != mode or len(values) != (2 if mode == "list" else 1):
        raise ValueError("invalid workload output")
    if mode == "list":
        first, total = map(int, values)
        if not 0 < first <= total:
            raise ValueError("invalid batch times")
        return first, total
    return int(values[0])


def populate(folder, start, end):
    for i in range(start, end):
        (folder/str(i)).touch(exist_ok=False)


def collect():
    scratch = Path(os.environ["TMPDIR"])
    binary = Path(os.environ["CARGO_TARGET_DIR"])/"release/examples/vfs_budget"
    disk(scratch)
    disk(binary.parent)
    samples = {}
    errors = []

    def measure(mode, root, *args, key=None):
        try:
            result = run(binary, mode, root, *args)
            if mode == "list":
                first, total = result
                samples[key] = total
                if key == "ext4-100000":
                    samples["first"] = first
            elif mode == "micro":
                samples.update(result)
            else:
                samples[mode] = result
            print(key or mode, result, flush=True)
        except (OSError, sp.SubprocessError, ValueError, KeyError) as error:
            errors.append(f"{key or mode}: {error}")

    for fs in ("ext4", "xfs", "tmpfs"):
        try:
            parent = Path(os.environ["VFS_"+fs.upper()])
            if fs == "tmpfs":
                # External read-only benchmark corpus. Never create or remove tmpfs fixtures.
                if filesystem(parent) != fs:
                    raise ValueError("external tmpfs corpus required")
                measure("list", parent, "10000", key="tmpfs-10000")
                continue
            disk(parent, fs)
            with tempfile.TemporaryDirectory(dir=parent) as tmp:
                folder = Path(tmp)
                if fs == "ext4":
                    populate(folder, 0, 10000)
                    measure("list", folder, "10000", key="ext4-10000")
                populate(folder, 10000 if fs == "ext4" else 0, 100000)
                measure("list", folder, "100000", key=f"{fs}-100000")
                if fs == "ext4":
                    for mode in ("memory", "ring", "fallback"):
                        measure(mode, folder)
        except (OSError, ValueError, KeyError, sp.SubprocessError) as error:
            errors.append(f"{fs}: {error}")
    for mode in ("cache", "micro", "watch", "mount"):
        with tempfile.TemporaryDirectory(dir=scratch) as tmp:
            root = Path(tmp)
            measure(mode, root, *([root] if mode == "micro" else []))
    return samples, errors


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    parser.add_argument("--verify-candidate", metavar="SHA",
                        help="read an existing --report and verify all budgets for this checkout SHA")
    args = parser.parse_args()
    if parse(SPEC.read_text()) != BUDGET:
        raise ValueError("§13.1 budget drift")
    if args.verify_candidate is not None:
        from major_gate import load_report
        if not args.report:
            parser.error("--verify-candidate requires --report")
        verify_candidate(load_report(args.report), args.verify_candidate)
        print("Verified 13 VFS budgets for checkout", args.verify_candidate)
        return
    before = revision() if args.report else None
    samples, errors = collect()
    if args.report:
        data = report(samples, errors)
        data["profile"] = before if before == revision() else None
        with args.report.open("x") as out:
            json.dump(data, out, indent=2, allow_nan=False)
    if errors:
        raise SystemExit("\n".join(errors))
    verify(samples)


if __name__ == "__main__":
    main()
