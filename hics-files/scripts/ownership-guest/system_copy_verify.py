"""Cross-check ordinary CLI exit codes against guest output and the stopped ext4 image."""
import json
from pathlib import Path
import sys

from verify import require


def verify_copy(log, reports, payload):
    lines = log.splitlines()
    require(lines.count("Detected virtualization kvm.") == 1, "guest identity")
    stages = ("denied", "allowed", "revoked")
    markers = [line for line in lines if line.startswith(("SYSTEM_COPY ", "OWNERSHIP_SYSTEM_COPY"))]
    require(markers == ["SYSTEM_COPY denied exit=3", "SYSTEM_COPY allowed exit=0",
                        "SYSTEM_COPY revoked exit=3", "OWNERSHIP_SYSTEM_COPY_PASS"], f"guest order: {markers!r}")
    require(payload == b"copy-fixture\n", "wrong persisted bytes")
    for phase in stages:
        success = phase == "allowed"
        events = reports[phase]
        require([row["event"] for row in events] ==
                ["progress", "committed" if success else "refused", "result"], phase)
        progress, operation, result = events
        require(progress["source"] == operation["source"] ==
                "file:///var/tmp/ownership-fixture/source", "source")
        require(progress["total"] == progress["index"] == operation["index"] == 1, "item")
        if success:
            require(operation["target"] == "file:///etc/hics-copy-test/new"
                    and operation["bytes"] == len(payload) and operation["op"], "publication")
        else:
            require(operation["code"] == "vfs.permission_denied", "wrong refusal")
        require(result == {"event": "result", "status": 0 if success else 3, "dry_run": False,
                           "successful": int(success), "incomplete": int(not success)}, "summary")


if __name__ == "__main__":
    path = Path(sys.argv[2])
    records = {phase: [json.loads(row) for row in (path / f"{phase}.jsonl").read_text().splitlines()]
               for phase in ("denied", "allowed", "revoked")}
    verify_copy(Path(sys.argv[1]).read_text(errors="replace"), records,
                (path / "payload").read_bytes())
    print("PASS KVM CLI /etc copy, DAC denial, supplementary group, revocation and disk bytes")
