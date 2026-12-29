"""Keyboard archive edits, read-only navigation and separate CLI checks. Only the parent owns the reference data and old fd."""
import argparse
import ctypes
import io
import tarfile
import os
from pathlib import Path
import stat
import struct
import subprocess
import tempfile
from zipfile import BadZipFile, ZipFile, ZIP_DEFLATED
from zlib import crc32

NEW = bytes(range(256)) * 257 + b"\x00new"
OLD = b"previous\xff"
KEEP = b"unrelated\x00entry"
NAME = "change.bin"
ZIP = "bundle.zip"
# Linux inotify.h. Observe the directory from outside the application sandbox.
MOVED_FROM, MOVED_TO, CREATE, DELETE = 64, 128, 256, 512
OVERFLOW, IGNORED = 16384, 32768


def require(ok, message):
    if not ok:
        raise ValueError(message)


def watch(directory):
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.inotify_init1(os.O_CLOEXEC | os.O_NONBLOCK)
    if fd < 0:
        raise OSError(ctypes.get_errno(), "inotify_init1")
    if libc.inotify_add_watch(fd, os.fsencode(directory), MOVED_FROM | MOVED_TO | CREATE | DELETE) < 0:
        os.close(fd)
        raise OSError(ctypes.get_errno(), "inotify_add_watch")
    return fd


def events(fd, name):
    moves = []
    while True:
        try:
            data = os.read(fd, 65536)
        except BlockingIOError:
            return moves
        offset = 0
        while offset < len(data):
            _, mask, _, size = struct.unpack_from("=iIII", data, offset)
            offset += 16
            require(not mask & (OVERFLOW | IGNORED), "lost directory evidence")
            if data[offset:offset+size].rstrip(b"\0") == name.encode():
                moves.append(mask)
            offset += size


def write(path, members):
    if path.suffix == ".tar":
        with tarfile.open(path, "x:", format=tarfile.USTAR_FORMAT) as archive:
            for name, data in members.items():
                entry = tarfile.TarInfo(name)
                entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data))
        return
    with ZipFile(path, "x", ZIP_DEFLATED) as archive:
        for name, data in members.items():
            archive.writestr(name, data)


def verify(path, original, before, moves):
    require(original.read() == before, "old descriptor contents changed")
    current = path.lstat()
    require(stat.S_ISREG(current.st_mode), "non-regular ZIP")
    require(not os.path.samestat(current, os.fstat(original.fileno())), "original ZIP inode retained")
    # edit.rs publishes the prepared sibling with one rename over the old ZIP.
    require(moves == [MOVED_TO],
            f"missing rename or delete/create gap: {moves}")
    expected = {"keep.dat": KEEP, NAME: NEW}
    if path.suffix == ".tar":
        with tarfile.open(path, "r:") as archive:
            require(sorted(archive.getnames()) == sorted(expected), "wrong TAR member set")
            for entry in archive:
                data = expected[entry.name]
                require(entry.isfile() and entry.size == len(data), "wrong TAR entry type or size")
                require(archive.extractfile(entry).read() == data, "wrong TAR bytes")
        return
    with ZipFile(path) as archive:
        require(sorted(archive.namelist()) == sorted(expected), "missing, extra or duplicate ZIP member")
        for info in archive.infolist():
            data = expected[info.filename]
            require(info.file_size == len(data) and info.CRC == crc32(data), "wrong ZIP size or CRC")
            require(archive.read(info) == data, "wrong ZIP member bytes")


def run(base, mode, action, *, read_only=False):
    home, target = base / "home", base / "target"
    for name in ("home", "target", "run", "cache", "config", "data", "state", "storage", "tmp"):
        (base / name).mkdir()
    for name in ("storage", "tmp"):
        (base / name).chmod(0o1777)
    (home / NAME).write_bytes(NEW)
    if mode not in ("add", "replace"):
        target = home
    path = target / ("bundle.tar" if mode == "tar" else ZIP)
    members = {"keep.dat": KEEP}
    if mode in ("replace", "duplicate"):
        members[NAME] = OLD
    write(path, members)
    before = path.read_bytes()
    with path.open("rb") as original:
        fd = watch(target)
        try:
            passed = action(path, members)
            moves = events(fd, path.name)
        finally:
            os.close(fd)
        require(set(target.iterdir()) | set(home.iterdir()) == {path, home / NAME},
                "unexpected sibling in destination")
        require((home / NAME).read_bytes() == NEW,
                "copy source changed")
        require(stat.S_ISREG(path.lstat().st_mode), "non-regular output path")
        if read_only:
            require(not moves and os.path.samestat(path.stat(), os.fstat(original.fileno()))
                    and original.read() == before, "unexpected archive mutation")
        else:
            verify(path, original, before, moves)
        require(passed, "route failed regardless of disk state")


def exercise(base, mode, binary, probe):
    subprocess.run(["python3", "-B", "scripts/view_profile.py", base / "config"], check=True)
    if probe:
        command = ["QT_QPA_PLATFORM=offscreen", "QT_QUICK_BACKEND=software",
                   "LD_PRELOAD=/probe.so", "/app"]
        bindings = ["--ro-bind", probe, "/probe.so"]
    else:
        member = [NAME] if mode == "replace" else []
        command = ["/app", "archive", mode, "/work/target/" + ZIP, *member, "/work/home/" + NAME]
        bindings = []
    log = base.parent / (mode + ".log")
    with log.open("xb") as output:
        status = subprocess.run([
            "timeout", "-k", "5", "75", "bwrap", "--die-with-parent", "--unshare-all",
            "--new-session", "--cap-drop", "ALL", "--ro-bind", "/usr", "/usr",
            "--ro-bind-try", "/var/cache/fontconfig", "/var/cache/fontconfig",
            "--symlink", "usr/lib", "/lib", "--ro-bind-try", "/lib64", "/lib64",
            "--ro-bind", "/etc", "/etc", "--proc", "/proc", "--dev", "/dev",
            "--ro-bind", binary, "/app", *bindings, "--bind", base, "/work",
            "--bind", base / "storage", "/var/tmp", "--bind", base / "tmp", "/tmp",
            "--chdir", "/work/home", "/usr/bin/env", "-i", "HOME=/work/home", "CASE=" + mode,
            "XDG_STATE_HOME=/work/state", "XDG_CACHE_HOME=/work/cache", "XDG_CONFIG_HOME=/work/config",
            "XDG_DATA_HOME=/work/data", "XDG_RUNTIME_DIR=/work/run", "TMPDIR=/work/run",
            "PATH=/usr/bin", "LANG=en_US.UTF-8", *command,
        ], stdout=output, stderr=subprocess.STDOUT)
    if not probe:
        return status.returncode == 0
    text = log.read_text(errors="replace")
    return (status.returncode == 0 and text.splitlines().count(f"PASS archive route {mode}") == 1
            and "hics-fm-qml:" not in text and "Ambiguous shortcut" not in text)


def self_test():
    for mode in ("add", "replace"):
        for case in ("protected", "mutated", "no_keyboard"):
            def ordinary(path, members):
                if case == "mutated":
                    path.write_bytes(b"modified")
                return case != "no_keyboard"

            with tempfile.TemporaryDirectory() as work:
                try:
                    run(Path(work), mode, ordinary, read_only=True)
                except ValueError:
                    if case == "protected":
                        raise
                else:
                    require(case == "protected", f"accepted {mode} {case}")
        for case in ("good", "unchanged", "inplace", "gap", "backup", "bad_crc", "lost_neighbor", "failed_edit"):
            def action(path, members):
                if case == "unchanged":
                    return True
                temp = path.with_suffix(".tmp")
                write(temp, {NAME: NEW} if case == "lost_neighbor" else members | {NAME: NEW})
                if case == "bad_crc":
                    data = bytearray(temp.read_bytes())
                    data[data.rindex(b"PK\x01\x02") + 16] ^= 1
                    temp.write_bytes(data)
                if case == "inplace":
                    path.write_bytes(temp.read_bytes())
                    temp.unlink()
                else:
                    if case == "gap":
                        path.unlink()
                    if case == "backup":
                        path.rename(path.with_suffix(".bak"))
                    temp.replace(path)
                    if case == "backup":
                        path.with_suffix(".bak").unlink()
                return case != "failed_edit"

            with tempfile.TemporaryDirectory() as work:
                try:
                    run(Path(work), mode, action)
                except ValueError:
                    if case == "good":
                        raise
                else:
                    require(case == "good", f"accepted {mode} {case}")
    for mode in ("zip", "tar", "duplicate", "cancel"):
        protected = mode in ("duplicate", "cancel")

        def publish(path, members):
            if not protected:
                temp = path.with_name("temp" + path.suffix)
                write(temp, members | {NAME: NEW})
                temp.replace(path)
            return True

        with tempfile.TemporaryDirectory() as work:
            run(Path(work), mode, publish, read_only=protected)
    print("PASS 26 synthetic archive oracle cases")


if __name__ == "__main__":
    os.umask(0o077)
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--self-test", action="store_true")
    cli.add_argument("--cli", action="store_true", help="explicit CLI edits only, no GUI credit")
    cli.add_argument("binary", type=Path, nargs="?")
    cli.add_argument("output", type=Path, nargs="?")
    args = cli.parse_args()
    if args.self_test:
        self_test()
        raise SystemExit(0)
    if not args.binary or not args.output:
        cli.error("provide APP (or CLI for --cli) and a new output directory")
    root = args.output.resolve()
    root.mkdir()
    require(subprocess.check_output(["findmnt", "-no", "FSTYPE", "-T", root]).strip()
            in (b"btrfs", b"ext4"), "expected disk-backed Btrfs or ext4")
    binary = args.binary.resolve(strict=True)
    modes = ("add", "replace") if args.cli else ("add", "replace", "zip", "tar", "cancel", "duplicate")
    probe = None
    if not args.cli:
        probe = root / "probe.so"
        flags = subprocess.check_output(["pkg-config", "--cflags", "--libs", "Qt6Quick", "Qt6Test"],
                                        text=True).split()
        subprocess.run(["g++", "-std=c++20", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared",
                        Path(__file__).with_suffix(".cpp"), "-o", probe, *flags], check=True,
                       env=dict(os.environ, TMPDIR=str(root)))
    failed = False
    for mode in modes:
        guard = not args.cli and mode in ("add", "replace")
        label = "CLI edit" if args.cli else "keyboard read-only guard" if guard else "keyboard addition"
        base = root / mode
        base.mkdir()
        try:
            run(base, mode, lambda *_: exercise(base, mode, binary, probe), read_only=guard or mode in ("cancel", "duplicate"))
        except (ValueError, OSError, BadZipFile, tarfile.TarError) as exc:
            print(f"FAIL {label} {mode}: {exc}, see {root / (mode + '.log')}")
            failed = True
        else:
            print(f"PASS {label} {mode} and independent disk evidence")
    raise SystemExit(int(failed))
