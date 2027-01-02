"""Isolated offscreen Properties probe. Retain frames for human inspection.

Usage: python3 -B scripts/test-ownership-gui.py /path/to/hics-fm-app /var/tmp/.../new-output
Set TMPDIR to a disk-backed private directory in /var/tmp.
"""
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from fixture_checks import expect_equal, fixture_check


def disk_dir(directory):
    path = directory.resolve(strict=True)
    if not path.is_dir() or not path.is_relative_to("/var/tmp"):
        raise ValueError("use a disk-backed directory under /var/tmp")
    fs = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", path], text=True).strip()
    if not fs or fs in {"tmpfs", "ramfs"}:
        raise ValueError("temporary storage must be on disk")
    return path


def snapshot(path):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), "rb") as stream:
        node = os.fstat(stream.fileno())
        return (node.st_dev, node.st_ino, node.st_uid, node.st_gid, node.st_mode,
                node.st_nlink, node.st_mtime_ns, node.st_ctime_ns, stream.read())


def run(binary, temp, output, lang, scenario, narrow):
    case = f"{lang}-{scenario}-{'small' if narrow else 'regular'}"
    folder = output / case
    folder.mkdir(mode=0o700)
    frame = folder / "edit.png"
    log = folder / "smoke.log"
    with tempfile.TemporaryDirectory(prefix="hics-fm-smoke-", dir=temp) as work:
        base = Path(work)
        home = base / "home"
        home.mkdir(mode=0o700)
        (home / "folder").mkdir()
        (base / "runtime").mkdir(mode=0o700)
        # A regular file in the middle of the socket path guarantees ENOTDIR.
        (base / "blocked").touch(mode=0o600)
        bus = "unix:path=" + str(base / "blocked/bus")
        paths = (home / "file2.txt", home / "file10.txt")
        paths[0].write_bytes(b"second file")
        paths[1].write_bytes(b"first file")
        before = [snapshot(path) for path in paths]
        russian = lang == "ru"
        env = dict(PATH="/usr/bin:/bin", HOME=str(home), TMPDIR=str(base),
                   LANG="ru_RU.UTF-8" if russian else "en_US.UTF-8",
                   XDG_RUNTIME_DIR=str(base / "runtime"), XDG_CACHE_HOME=str(base / "cache"),
                   XDG_CONFIG_HOME=str(base / "config"), XDG_DATA_HOME=str(base / "data"),
                   XDG_STATE_HOME=str(base / "state"), DBUS_SESSION_BUS_ADDRESS=bus,
                   DBUS_SYSTEM_BUS_ADDRESS=bus, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                   QT_FORCE_STDERR_LOGGING="1", HICS_FM_SMOKE_PROPERTIES="1",
                   HICS_FM_EXPECTED_ROWS="3", HICS_FM_SMOKE_OUTPUT=str(frame),
                   HICS_FM_TEST_OWNERSHIP=scenario,
                   HICS_FM_TEST_OWNER_TITLE="Сменить владельца и группу" if russian else "Change owner and group",
                   HICS_FM_TEST_OWNER_RESULT=("Служба смены владельца недоступна." if russian
                                              else "The ownership service is unavailable."))
        if not narrow and scenario == "cancel":
            for key, path in (("UID", "/etc/passwd"), ("GID", "/etc/group")):
                with open(path, encoding="utf-8") as accounts:
                    for line in accounts:
                        fields = line.split(":")
                        if len(fields) >= 4 and fields[2].isdigit() and 0 < int(fields[2]) < 4294967295:
                            env["HICS_TEST_" + key + "_NAME"] = fields[0]
                            env["HICS_TEST_" + key + "_ID"] = fields[2]
                            break
                    else:
                        raise ValueError(f"No non-root {key} fixture")
        if narrow:
            env["HICS_FM_SMOKE_NARROW"] = "1"
        with log.open("xb") as stream:
            status = subprocess.run([binary, "--smoke-test"], cwd=base, env=env, timeout=30,
                                    stdout=stream, stderr=subprocess.STDOUT, check=False)
        text = log.read_text(errors="replace")
        expect_equal([snapshot(path) for path in paths], before, case=case + " unchanged files and owners")
        journal = base / "state/hics-fm/undo.jsonl"
        expect_equal(journal.read_bytes() if journal.exists() else b"", b"", case=case + " no undo")
        if status.returncode or "hics-fm-qml:" in text or "OwnershipDialog.qml:" in text:
            raise RuntimeError(f"{case} rc={status.returncode} {log}\n{text[-1600:]}")
        expect_equal(text.splitlines().count(f"PASS ownership UI {scenario}"), 1, case=case + " exact marker")
        frames = {}
        for suffix in [".trigger.png", ".uid.png", "", ".result.png"] + ([".accounts.png"] if "HICS_TEST_UID_NAME" in env else []):
            image = Path(str(frame) + suffix)
            data = image.read_bytes()
            expect_equal(data[:8], b"\x89PNG\r\n\x1a\n", case=case + " PNG " + suffix)
            expect_equal(data[12:16], b"IHDR", case=case + " header")
            width, height = struct.unpack(">II", data[16:24])
            if narrow:
                expect_equal((width, height), (640, 480), case=case + " small viewport")
            else:
                fixture_check(width > 640 and height > 480, invariant=case + " normal viewport")
            frames[image.name] = hashlib.sha256(data).hexdigest()
        fixture_check(len(set(frames.values())) >= 3, invariant="missing distinct editor states")
        print("PASS ownership fixture", case, flush=True)
        return {"case": case, "frames_sha256": frames, "visual_review": "required"}


def main():
    if len(sys.argv) != 3 or os.geteuid() == 0:
        raise SystemExit("run unprivileged with hics-fm-app and a new output directory")
    binary = Path(sys.argv[1]).resolve(strict=True)
    temp = disk_dir(Path(os.environ["TMPDIR"]))
    output = Path(sys.argv[2]).absolute()
    disk_dir(output.parent)
    output.mkdir(mode=0o700)
    with binary.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    cases = [run(binary, temp, output, lang, scenario, narrow)
             for lang in ("ru", "en") for scenario in ("cancel", "unavailable") for narrow in (False, True)]
    with binary.open("rb") as stream:
        expect_equal(hashlib.file_digest(stream, "sha256").hexdigest(), digest, case="stable application build")
    (output / "ownership.json").write_text(json.dumps({"binary_sha256": digest, "cases": cases}, indent=2) + "\n")


if __name__ == "__main__":
    main()
