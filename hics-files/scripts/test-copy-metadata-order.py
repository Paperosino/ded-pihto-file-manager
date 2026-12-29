#!/usr/bin/env python3
"""Independent syscall-order acceptance for REQ-META-057/059/075/077/079.

Runs the real CLI copy under strace on disk-backed private fixtures. It does not
inspect internal checkpoints: the order comes from kernel syscall records.
"""
from pathlib import Path
import json
import os
import shutil
import subprocess
import sys
import tempfile
from fixture_checks import expect_equal, fixture_check

cli = Path(sys.argv[1]).resolve(strict=True)
if shutil.which("strace") is None:
    raise SystemExit("strace is required for the real syscall-order oracle")
if os.geteuid() == 0:
    raise SystemExit("run as an unprivileged user; the fixture needs a refused fchown")


def trace(journal: Path, args: list[str]) -> tuple[list[str], str]:
    env = dict(os.environ)
    env.update({
        "HOME": str(journal.parent),
        "DBUS_SYSTEM_BUS_ADDRESS": "unix:path=" + str(journal.parent / "no-system-bus"),
        "DBUS_SESSION_BUS_ADDRESS": "unix:path=" + str(journal.parent / "no-session-bus"),
        "XDG_STATE_HOME": str(journal.parent / "state"),
        "XDG_CACHE_HOME": str(journal.parent / "cache"),
    })
    for sub in ("home", "state", "cache"):
        (journal.parent / sub).mkdir(parents=True, exist_ok=True)
    log = journal.parent / "copy.trace"
    result = subprocess.run(
        ["strace", "-qq", "-f", "-yy", "-s", "4096", "-e", "trace=execve,execveat,connect,fchown,fchmod,fsetxattr,utimensat", "-o", str(log), str(cli), *args],
        env=env, capture_output=True, text=True, timeout=30,
    )
    return result.stdout.splitlines(), result.stderr, log.read_text()


def events(trace_text: str, names: tuple[str, ...]) -> list[str]:
    return [line for line in trace_text.splitlines() if any(f" {name}(" in line for name in names)]


def require_copy_helper(text, calls):
    launches = events(text, ("execve", "execveat"))
    expect_equal(len(launches), 2, case="only CLI and fd helper may execute")
    attempts = events(text, ("connect",))
    fixture_check(not any("no-system-bus" in line or "no-session-bus" in line
                          or "system_bus_socket" in line for line in attempts),
                  invariant="copy must not request interactive authorization")
    child = calls[0].split()[0]
    fixture_check(all(line.split()[0] != child for line in calls[1:]), "==", True,
                  invariant="ownership and final mode must execute in separate processes")
    starts = [line for line in text.splitlines() if line.startswith(child + " ")
              and "execve(" in line and '/hics-fm-helper"' in line and '"--copy-owner"' in line]
    expect_equal(len(starts), 1, case="one fd-only helper for this ownership call")


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root / "owned"
    target = root / "owned-copy"
    source.write_bytes(b"metadata order payload")
    groups = [gid for gid in os.getgroups() if gid != os.getgid()]
    fixture_check(bool(groups), "!=", False, invariant="supplementary group available")
    os.chown(source, -1, groups[0])
    os.chmod(source, 0o7750)
    os.setxattr(source, b"user.trace", b"present")
    acl = subprocess.run(["setfacl", "-m", "u:42042:r", str(source)], capture_output=True, text=True)
    if acl.returncode != 0:
        raise SystemExit("setfacl is required for the metadata ordering fixture")
    stdout, stderr, text = trace(root / "state", ["--op", "copy", str(source), str(target), "--json"])
    result = [json.loads(line) for line in stdout if line.startswith("{")]
    final = next(line for line in result if line.get("event") == "result")
    expect_equal((final["status"], final["incomplete"]), (0, 0), case="owned copy result (stderr=%s)" % stderr)
    calls = events(text, ("fchown", "fchmod", "utimensat"))
    names = [line.split()[1].split("(")[0] for line in calls]
    expect_equal(names, ["fchown", "fchmod", "fchmod", "utimensat"], case="owned copy kernel call order; trace=%s" % calls)
    require_copy_helper(text, calls)
    fixture_check("= 0" in calls[0], "==", True, invariant="owned fchown succeeded: " + calls[0])
    fixture_check("01750" in calls[1], "==", True, invariant="ordinary mode keeps sticky: " + calls[1])
    fixture_check("07750" in calls[2], "==", True, invariant="privilege bits are the final chmod: " + calls[2])
    expect_equal(os.stat(target).st_mode & 0o7777, 0o7750, case="owned final mode")
    expect_equal(os.getxattr(target, b"user.trace"), b"present", case="owned xattr")
    fixture_check(subprocess.run(["getfacl", "-c", str(target)], capture_output=True, text=True).returncode == 0, "==", True, invariant="ACL readable on owned target")

    foreign = Path("/usr/bin/passwd")
    if not foreign.exists() or os.stat(foreign).st_uid != 0 or not (os.stat(foreign).st_mode & 0o4000):
        raise SystemExit("no root-owned SUID fixture for foreign-owner check")
    foreign_target = root / "foreign-copy"
    stdout, stderr, text = trace(root / "state", ["--op", "copy", str(foreign), str(foreign_target), "--json"])
    result = [json.loads(line) for line in stdout if line.startswith("{")]
    final = next(line for line in result if line.get("event") == "result")
    expect_equal((final["status"], final["incomplete"]), (0, 0), case="foreign copy result (stderr=%s)" % stderr)
    calls = events(text, ("fchown", "fchmod", "utimensat"))
    expect_equal([line.split()[1].split("(")[0] for line in calls], ["fchown", "fchmod", "utimensat"], case="foreign kernel call order; trace=%s" % calls)
    require_copy_helper(text, calls)
    fixture_check("= -1 EPERM" in calls[0], "==", True, invariant="foreign owner change is refused: " + calls[0])
    fixture_check("0755" in calls[1], "==", True, invariant="foreign copy strips SUID: " + calls[1])
    expect_equal(os.stat(foreign_target).st_mode & 0o7777, 0o755, case="foreign final mode")
    journal = root / "state/hics-fm/undo.jsonl"
    report = subprocess.run(
        [str(cli), "journal", str(journal), "--json"],
        env={**os.environ, "HOME": str(root / "state"), "XDG_STATE_HOME": str(root / "state"), "XDG_CACHE_HOME": str(root / "state/cache")},
        capture_output=True, text=True, timeout=20,
    )
    if report.returncode != 0:
        raise SystemExit("journal inspection failed: " + report.stderr)
    warnings = json.loads(report.stdout)["warnings"]
    fixture_check(any(row["warnings"]["owner_denied"] and row["warnings"]["special_bits_cleared"] for row in warnings), "==", True, invariant="owner and special-bit warnings are committed: " + json.dumps(warnings))
    print("PASS real syscall order: fchown -> metadata -> ordinary fchmod -> privilege fchmod -> utimensat")
    print("PASS foreign owner: EPERM -> ordinary fchmod -> utimensat; ownerDenied and specialBitsCleared committed")
