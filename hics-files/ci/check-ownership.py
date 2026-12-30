#!/usr/bin/env python3
"""Dedicated offline KVM job. Never emits a project acceptance receipt."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import agent_work as work
from acceptance_contract import probes

BASE = Path(os.environ.get("HICS_OWNERSHIP_BUILD", ""))
PREFIX = "script:ownership-kvm-"
# Fixed execution floor. Matrix strings are data, never shell commands.
ROUTES = {
    "REQ-META-049": {"file"},
    "REQ-META-050": {"policy", "accounts"},
    "REQ-META-051": {"partial"},
    "REQ-META-052": {"policy", "partial"},
    "REQ-SEC-061": {"policy", "file", "devices", "system-copy"},
    "REQ-SEC-062": {"policy", "file"},
    "REQ-SEC-063": {"policy", "revoke"},
}
# mode, evidence suffix, validators
TESTS = {
    "system-copy": ("--system-copy", "SYSTEM-COPY-", ("system_copy_verify", "test_system_copy_verify")),
    "devices": ("--devices", "DEVICES-", ("devices_verify", "test_devices_verify")),
    "policy": (None, "", ("verify", "test_verify")),
    "accounts": ("--accounts", "ACCOUNTS-", ("accounts_verify",)),
    "revoke": ("--revoke", "REVOKE-", ("revoke_verify",)),
    "file": ("--gui", "FINAL-", ("gui_verify", "test_gui_verify")),
    "partial": ("--gui-partial", "PARTIAL-", ("gui_verify", "test_gui_verify")),
}


def plan(ids):
    snapshot = work.Snapshot()
    selected = set()
    for key in ids:
        matrix = snapshot.load(f"{work.MATRIX}/{key}.json")
        work.validate(key, snapshot.rows[key], matrix, snapshot.anchor(key))
        expected = {PREFIX + name for name in ROUTES[key]}
        if probes(key, matrix) != expected:
            raise ValueError(f"{key}: changed KVM coverage")
        selected.update(ROUTES[key])
        gaps = [item["condition"] for item in matrix["criteria"] if item["verdict"] != "PASS"]
        print(key, *sorted(expected), "open:", gaps, flush=True)
    return [name for name in TESTS if name in selected]


def replay(selected):
    for name in selected:
        _, suffix, checks = TESTS[name]
        revision = "681daa58" if name in ("devices", "system-copy") else "10a85cf2"
        evidence = ROOT / f"docs/implementation/audits/OWNERSHIP-{suffix}KVM-{revision}.txt"
        for check in checks:
            command = [sys.executable, "-B", f"scripts/ownership-guest/{check}.py", evidence]
            if check == "system_copy_verify":
                folder = evidence.with_suffix("")
                command[-1:] = [folder / "console.txt", folder]
            if check in ("test_devices_verify", "test_system_copy_verify"):
                command.pop()  # unittest owns argv, the corresponding verifier ran first.
            if name == "partial":
                command.append("--partial")
            subprocess.run(command, cwd=ROOT, check=True)
    print("ARCHIVED transcript checks only", *selected)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def live(selected):
    if BASE.parent != Path("/var/tmp/dpfm") or not BASE.name.startswith("ownership-"):
        raise SystemExit("Require a private ownership build under /var/tmp/dpfm")
    tmp = BASE / "tmp"
    if (os.geteuid() == 0 or tmp.resolve() != tmp or tmp.stat().st_uid != os.getuid()
            or tmp.stat().st_mode & 0o022 or BASE.stat().st_uid != os.getuid()
            or BASE.stat().st_mode & 0o022):
        raise SystemExit("Require an unprivileged runner with a private disk target")
    if subprocess.check_output(["findmnt", "-T", tmp, "-no", "FSTYPE"]).strip() != b"btrfs":
        raise SystemExit("Require disk-backed btrfs")
    # One lock for the entire sequence. Use a clean environment inside the scope.
    options = [TESTS[name][0] or "" for name in selected]
    command = ["systemd-run", "--user", "--scope", "-p", "MemorySwapMax=0",
               "-p", "MemoryMax=3G", "-p", "CPUQuota=125%",
               "flock", "-w", "900", "/var/tmp/dpfm/qa.lock",
               "env", "-i", "PATH=/usr/bin:/bin", "LANG=C.UTF-8",
               f"TMPDIR={tmp}", f"HICS_OWNERSHIP_BUILD={BASE}", "CARGO_INCREMENTAL=0", "CARGO_BUILD_JOBS=1",
               "HICS_FM_TEST_GUEST_RELEASE=" + os.environ.get("HICS_FM_TEST_GUEST_RELEASE", "")]
    with tempfile.TemporaryDirectory(prefix="ci-", dir=tmp) as folder:
        command += [f"HOME={folder}", f"OWNERSHIP_OUTPUT={folder}", "bash", "-ec", """
            umask 077
            base="$HICS_OWNERSHIP_BUILD"
            sha256sum "$base/native/native/ownership/"{hics-fm-helper,ownership-guest-client}
            python3 -B scripts/test-owner-boundary.py
            python3 -B scripts/test-copy-owner-fd.py "$base/native/native/ownership/hics-fm-helper"
            for mode do
                echo "KVM ${mode:-policy}"
                if [[ $mode == --system-copy ]]; then
                    sha256sum "$base/debug/hics-fm-cli"
                    python3 -B scripts/ownership-guest/test_system_copy_verify.py
                fi
                if [[ $mode == --devices ]]; then
                    sha256sum "$base/debug/examples/ownership_device"
                    python3 -B scripts/ownership-guest/test_devices_verify.py
                fi
                if [[ -n $mode ]]; then
                    bash scripts/test-ownership-guest.sh "$mode"
                else
                    sha256sum "$base/native/hics-copy-owner"
                    bash native/ownership/private-bus.sh "$base/native/native/ownership/ownership-wire-test"
                    bash scripts/test-ownership-guest.sh
                fi
                if compgen -G "$OWNERSHIP_OUTPUT/kvm-*" >/dev/null; then
                    echo "Guest workspace left after verification" >&2
                    exit 1
                fi
            done
        """, "ownership-kvm", *options]
        subprocess.run(command, cwd=ROOT, check=True)
        for name in selected:
            flag = TESTS[name][0]
            stem = "guest" + (flag[1:] if flag else "")
            for ext in (["log", "png"] if name in ("file", "partial") else ["log"]):
                path = Path(folder) / f"{stem}.{ext}"
                if not path.is_file() or path.is_symlink() or not path.stat().st_size:
                    raise ValueError(f"missing fresh {path.name}")
                print(digest(path), path.name)
    print("PASS live KVM probes only", *selected)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--live", action="store_true")
    mode.add_argument("--replay", action="store_true")
    parser.add_argument("--requirements", nargs="+", choices=sorted(ROUTES))
    args = parser.parse_args()
    cases = plan(args.requirements or ROUTES)
    (live if args.live else replay)(cases)
