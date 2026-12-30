#!/usr/bin/env python3
"""REQ-TEST-114: security tests run unprivileged; privileged ones need a separate job."""
import hashlib
import json
import os
import re
import sys
from pathlib import Path

from acceptance_contract import security_inventory

ROOT = Path(__file__).resolve().parents[1]


# ebff428c moved these two tests. Only the original SEC-022 matrix
# references their former names. Never rewrite a new or edited matrix.
SEC_022_SHA256 = "3ae5c0ceeb44f25ce50d3f46eb950c226734b9223488612ed92c5019bae02c5b"
SEC_022_MOVES = {
    "rust:hics-fm-vfs:mounts::volume::device_alias_uses_path_handle":
        "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle",
    "rust:hics-fm-backend-local:trash::info_bounds_tests::recorded_parent_follows_descriptor_not_old_name":
        "rust:hics-fm-backend-local:trash::tests::info_bounds::recorded_parent_follows_descriptor_not_old_name",
}


def security_probes(root=ROOT):
    # Historical met rows predate the criteria files. Retire each mapping
    # when its matrix lands, never silently skip a newly accepted SEC row.
    legacy = {
        "REQ-SEC-024": "rust:hics-fm-core:raw_children_are_not_paths_or_escaped_input",
        "REQ-SEC-025": "rust:hics-fm-backend-local:rejects_reserved_leaf_modes_and_cancelled_requests_without_mutation",
        "REQ-SEC-040": "script:extract-policy",
        "REQ-SEC-041": "script:extract-policy",
        "REQ-SEC-042": "script:extract-policy",
        "REQ-SEC-043": "script:extract-policy",
        "REQ-SEC-044": "script:extract-policy",
        "REQ-SEC-045": "script:extract-policy",
        "REQ-SEC-060": "script:ordinary-install",
        "REQ-SEC-064": "script:ordinary-install",
        "REQ-SEC-083": "script:dump-policy",
        "REQ-SEC-085": "rust:hics-fm-storage:native::auth::tests::ssh_changed_key_cannot_be_approved_over_existing_trust",
        "REQ-SEC-122": "script:supply",
        "REQ-SEC-123": "script:supply"
    }
    rows = json.loads((root / "docs/implementation/requirements.json").read_text())["requirements"]
    missing = {row["id"] for row in rows if row["id"].startswith("REQ-SEC-") and row["status"] == "met"}
    found = set(legacy.values())
    for path in sorted((root / "docs/implementation/audits/criteria").glob("REQ-SEC-*.json")):
        raw = path.read_bytes()
        matrix = json.loads(raw.decode("utf-8"))
        moved = path.stem == "REQ-SEC-022" and hashlib.sha256(raw).hexdigest() == SEC_022_SHA256
        if matrix["id"] != path.stem:
            raise ValueError(f"{path.name}: mismatched security matrix")
        if any(c.get("verdict") == "PASS" and c.get("probes") for c in matrix["criteria"]):
            missing.discard(path.stem)
        for item in matrix.get("criteria", []):
            if item.get("verdict") != "PASS":
                continue
            for probe in item.get("probes", []):
                if not isinstance(probe, str) or not probe:
                    raise ValueError(f"{path.name}: invalid probe {probe!r}")
                found.add(SEC_022_MOVES.get(probe, probe) if moved else probe)
    if missing != set(legacy):
        raise ValueError(f"review historical SEC mappings: {sorted(missing ^ set(legacy))}")
    if not found:
        raise ValueError("no security probes found in REQ-SEC matrices")
    return found


def command_files(root, argv):
    files = []
    for index, raw in enumerate(argv):
        if index == 0:
            continue
        candidate = str(raw)
        if candidate.startswith(str(root) + os.sep):
            candidate = candidate[len(str(root)) + 1 :]
        if candidate.endswith((".py", ".sh")) and (root / candidate).is_file():
            path = root / candidate
            if path not in files:
                files.append(path)
    return files


def check_no_privileged_commands(root, files):
    pattern = re.compile(r"(?m)^\s*(sudo|doas|pkexec)\b|\b(sudo|doas|pkexec)\s+-")
    for path in files:
        match = pattern.search(path.read_text(encoding="utf-8", errors="replace"))
        if match:
            raise ValueError(
                f"{path.relative_to(root)} invokes privileged command {match.group(0)}"
            )


def root_marker(text):
    return "#[ignore = \"requires root\"]" in text or "requires root" in text


def isolated_inventory(root=ROOT):
    data = json.loads((root / "qa/security/privilege-map.json").read_text())
    routes = data["isolated_kvm"]
    expected = {
        "REQ-SEC-061": ["script:ownership-kvm-devices", "script:ownership-kvm-file", "script:ownership-kvm-policy", "script:ownership-kvm-system-copy"],
        "REQ-SEC-062": ["script:ownership-kvm-file", "script:ownership-kvm-policy"],
        "REQ-SEC-063": ["script:ownership-kvm-policy", "script:ownership-kvm-revoke"],
    }
    if routes != expected:
        raise ValueError("unexpected isolated guest routes")
    for key, names in routes.items():
        path = root / "docs/implementation/audits/criteria" / (key + ".json")
        matrix = json.loads(path.read_text())
        passed = {probe for item in matrix["criteria"] if item.get("verdict") == "PASS"
                  for probe in item.get("probes", [])}
        if passed != set(names):
            raise ValueError(f"{key}: incomplete guest coverage")
    return {name for names in routes.values() for name in names}


def main():
    if os.geteuid() == 0:
        raise SystemExit("REQ-TEST-114: security tests must run unprivileged")
    probes = security_probes()
    inventory = security_inventory()
    guest = isolated_inventory()
    if inventory & guest:
        raise ValueError("guest-only checks registered as host tests")
    # Validate routing, never credit archived guest evidence as a host run.
    print(f"SEPARATE KVM probes={len(guest)} via ci/check-ownership.py --live")
    probes -= guest
    if inventory != probes:
        raise ValueError(f"privilege map mismatch: missing={sorted(probes-inventory)} stale={sorted(inventory-probes)}")

    import acceptance  # noqa: E402

    commands = acceptance.commands(
        ROOT / "target" / "unused", ROOT / "target/debug/hics-fm-app", [], "development", "HEAD"
    )
    counts = {"script": 0, "rust": 0, "gui": 0}
    for probe in sorted(probes):
        kind = probe.split(":", 1)[0]
        if kind not in counts:
            raise ValueError(f"unexpected security probe kind: {probe}")
        counts[kind] += 1
        if kind != "script":
            continue
        command = commands.get(probe)
        if not command:
            raise ValueError(f"{probe}: missing acceptance command")
        files = command_files(ROOT, [str(part) for part in command])
        if not files:
            raise ValueError(f"{probe}: no project script file in command")
        check_no_privileged_commands(ROOT, files)

    sources = sorted((ROOT / "crates").rglob("*.rs"))
    for path in sources:
        if root_marker(path.read_text(encoding="utf-8", errors="replace")):
            raise ValueError(f"{path.relative_to(ROOT)}: root-requiring test needs separate review")

    print(
        f"PASS security tests unprivileged probes={len(probes)} script={counts['script']} "
        f"rust={counts['rust']} gui={counts['gui']} privileged=0 "
        f"euid={os.geteuid()}"
    )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError) as error:
        sys.exit(f"REQ-TEST-114: {error}")
