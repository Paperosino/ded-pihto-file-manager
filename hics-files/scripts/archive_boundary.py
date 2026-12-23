"""Check actual snapshot processes and extraction side effects on a private disk tree."""
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from urllib.parse import quote
import zipfile

cli = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(Path(__file__).resolve().parents[1] /
                       "crates/hics-fm-testkit/fixtures/archive"))
from rar import rar4, rar5


def check(ok, message):
    if not ok:
        raise AssertionError(message)


def dependencies():
    for package in ("hics-fm-app", "hics-fm-cli"):
        for default in (False, True):
            args = ["cargo", "tree", "--locked", "--offline", "-p", package, "-e", "normal"]
            if not default:
                args.append("--no-default-features")
            tree = subprocess.check_output(args, timeout=60)
            check((b"rar-reader " in tree) == default and b"unrar" not in tree, package)


def decoder(codec):
    src = root / (codec.__name__ + ".rar")
    src.write_bytes(codec(b"entry", b"sample"))
    prefix = root / (codec.__name__ + "-trace")
    data = subprocess.check_output(
        ["/usr/bin/strace", "-ff", "-s512", "-o", prefix, "-e", "execve,prlimit64,connect,openat",
         cli, "read", "archive://" + quote(str(src)) + "!/entry"], env=env, timeout=30)
    check(data == b"sample", "RAR bytes")
    traces = [p.read_text() for p in root.glob(prefix.name + ".*")]
    check(all("unrar" not in log for log in traces), "unexpected unrar")
    check(any(all(token in line for token in ('execve("/usr/bin/bwrap"', '--unshare-all',
                                              '--new-session', '--die-with-parent', '--cap-drop',
                                              '--remount-ro')) and line.endswith("= 0")
              for log in traces for line in log.splitlines()), "missing sandbox")
    workers = [log.split('execve("/decoder"', 1)[1] for log in traces if 'execve("/decoder"' in log]
    check(len(workers) == 1, "expected one decoder")
    worker = workers[0]
    check(str(root) not in worker and "connect(" not in worker and
          not any(flag in worker for flag in ("O_WRONLY", "O_RDWR", "O_CREAT")), "worker access")
    for key, limit in dict(AS="524288*1024", FSIZE="65536*1024", CPU=10,
                           CORE=0, NOFILE=64, NPROC=1).items():
        check(f"prlimit64(0, RLIMIT_{key}, {{rlim_cur={limit}, rlim_max={limit}}}, NULL) = 0"
              in worker, key)


def extract(src, dest):
    return subprocess.run([cli, "--op", "extract", src, dest, "--json"],
                          env=env, capture_output=True, timeout=20)


def modes():
    src = root / "modes.tar"
    dest = root / "unpacked"
    with tarfile.open(src, "w") as archive:
        for name in ("folder", "folder/member"):
            item = tarfile.TarInfo(name)
            item.mode = 0o6755
            if name == "folder":
                item.type = tarfile.DIRTYPE
            else:
                item.size = 4
            archive.addfile(item, io.BytesIO(b"safe"))
    check(extract(src, dest).returncode == 0, "valid TAR")
    check((dest / "folder/member").read_bytes() == b"safe", "TAR bytes")
    for path in (dest / "folder", dest / "folder/member"):
        check(not path.stat().st_mode & 0o6000, "unsafe metadata")


def rejected():
    sentinel = root / "protected"
    sentinel.write_bytes(b"untouched")
    before = sentinel.stat()
    dest = root / "destination"
    cases = ["../protected", str(sentinel), "a/../../protected", "./../protected",
             r"..\..\protected", "a" * 4096, ".", "C:/protected", "//server/share", "x//file"]
    for i, name in enumerate(cases):
        src = root / f"case{i}.zip"
        with zipfile.ZipFile(src, "w") as archive:
            archive.writestr("first", b"ordinary")
            archive.writestr(name, b"unexpected")
        result = extract(src, dest)
        check(result.returncode > 0 and not os.path.lexists(dest), f"publication {i}")
        after = sentinel.stat()
        check((before.st_ino, before.st_ctime_ns) == (after.st_ino, after.st_ctime_ns)
              and sentinel.read_bytes() == b"untouched", f"outside write {i}")


check(os.geteuid() != 0, "requires ordinary user")
dependencies()
with tempfile.TemporaryDirectory(prefix="archive-check-") as directory:
    root = Path(directory)
    env = dict(HOME=directory, XDG_STATE_HOME=directory, XDG_CONFIG_HOME=directory,
               XDG_CACHE_HOME=directory, PATH="", TMPDIR=directory)
    for variant in (rar4, rar5):
        decoder(variant)
    print("PASS optional RAR4/5 sandbox and limits")
    modes()
    print("PASS unprivileged TAR modes and bytes")
    rejected()
    print("PASS ten unsafe ZIP refusals and intact sentinel")
