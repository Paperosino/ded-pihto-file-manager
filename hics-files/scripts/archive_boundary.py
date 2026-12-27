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
    check(len(workers) == 2 and sum('"tar-index"' in w for w in workers) == 1,
          "expected snapshot and isolated TAR index")
    for worker in workers:
        check_limits(worker, root)


def check_limits(worker, root):
    check(str(root) not in worker and "connect(" not in worker and
          not any(flag in worker for flag in ("O_WRONLY", "O_RDWR", "O_CREAT")), "worker access")
    for key, limit in dict(AS="524288*1024", FSIZE="65536*1024", CPU=10,
                           CORE=0, NOFILE=64, NPROC=1).items():
        check(f"prlimit64(0, RLIMIT_{key}, {{rlim_cur={limit}, rlim_max={limit}}}, NULL) = 0"
              in worker, key)


def zip_workers():
    import random
    payload = random.Random(87).randbytes(2510000)

    def bundle(name, data):
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as writer:
            writer.writestr(name, data)
        return out.getvalue()

    def traced(label, args, expected):
        path = root / (label + ".trace")
        result = subprocess.run(["/usr/bin/strace", "-ff", "-s512", "-o", path,
                                 "-e", "execve", cli, *args], env=env,
                                capture_output=True, timeout=30)
        launches = [line for p in root.glob(path.name + ".*")
                    for line in p.read_text().splitlines()
                    if 'execve("/decoder"' in line and line.endswith("= 0")]
        check(len(launches) == len(expected), (label, launches))
        for mode in set(expected):
            check(sum(f'"--internal-hics-archive-snapshot", "{mode}"' in line
                      for line in launches) == expected.count(mode), (label, mode))
        return result

    tar = root / "plain.tar"
    with tarfile.open(tar, "w", format=tarfile.USTAR_FORMAT) as writer:
        info = tarfile.TarInfo("x")
        info.size = len(payload)
        writer.addfile(info, io.BytesIO(payload))
        link = tarfile.TarInfo("alias")
        link.type = tarfile.LNKTYPE
        link.linkname = "x"
        writer.addfile(link)
    member = "archive://" + quote(str(tar)) + "!/alias"
    read = traced("tar-link", ["read", member], ["tar-index"])
    check(read.returncode == 0 and read.stdout == payload, "TAR hard link")
    with tar.open("r+b") as output:
        output.write(b"!")
    read = traced("tar-damaged", ["read", member], ["tar-index"])
    check(read.returncode != 0 and not read.stdout, "bad TAR header")
    print("PASS isolated TAR index, hard link and checksum refusal")

    src = root / "plain.zip"
    url = "archive://" + quote(str(src)) + "!/x"
    original = bundle("x", payload)
    src.write_bytes(original)
    read = traced("single", ["read", url], ["zip-index", "deflate"])
    check(read.returncode == 0 and read.stdout == payload, "single member bytes")
    target = root / "copied"
    copy = traced("copy", ["--op", "copy", url, target, "--json"], ["zip-index", "deflate"])
    check(copy.returncode == 0 and target.read_bytes() == payload and
          b'"event":"committed"' in copy.stdout, "stream copy not committed")
    src.write_bytes(bundle("x", b""))
    empty = root / "empty"
    copy = traced("empty", ["--op", "copy", url, empty, "--json"], ["zip-index", "deflate"])
    check(copy.returncode == 0 and empty.read_bytes() == b"", "empty stream finish")
    src.write_bytes(original)
    dest = root / "published"
    unpack = traced("publish", ["--op", "extract", src, dest, "--json"], ["zip-index", "deflate"])
    check(unpack.returncode == 0 and (dest / "x").read_bytes() == payload, "extracted bytes")
    src.write_bytes(bundle("inner.zip", original))
    nested = "archive://archive%3A%2F%2F" + quote(str(src), safe="") + "!/inner.zip!/x"
    read = traced("nested", ["read", nested], ["zip-index", "deflate", "zip-index", "deflate"])
    check(read.returncode == 0 and read.stdout == payload, "nested bytes")
    central = original.index(b"PK\x01\x02")
    src.write_bytes(original[:central])
    read = traced("salvage", ["read", url], ["zip-index", "recover", "deflate"])
    check(read.returncode == 0 and read.stdout == payload, "recovered bytes")
    # Invalid first Deflate block forces a worker error, independently of CRC.
    malformed = bytearray(original)
    malformed[31] |= 0x06  # local header + one byte filename, reserved BTYPE
    src.write_bytes(malformed)
    broken = root / "broken"
    result = traced("broken", ["--op", "copy", url, broken, "--json"], ["zip-index", "deflate"])
    check(result.returncode != 0 and not broken.exists() and
          b'"event":"committed"' not in result.stdout, "worker failure published")
    damaged = bytearray(original)
    damaged[central + 16] ^= 1
    src.write_bytes(damaged)
    read = traced("crc", ["read", url], ["zip-index", "deflate"])
    check(read.returncode != 0 and not read.stdout, "unverified output escaped")
    bad_copy = root / "bad-copy"
    copy = traced("copy-crc", ["--op", "copy", url, bad_copy, "--json"], ["zip-index", "deflate"])
    check(copy.returncode != 0 and not bad_copy.exists() and
          b'"event":"committed"' not in copy.stdout, "invalid stream committed")
    bad = root / "bad-output"
    unpack = traced("discard", ["--op", "extract", src, bad, "--json"], ["zip-index", "deflate"])
    check(unpack.returncode != 0 and not bad.exists(), "corrupted output published")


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
    zip_workers()
    print("PASS isolated ZIP, nested read, recovery and CRC refusal")
    modes()
    print("PASS unprivileged TAR modes and bytes")
    rejected()
    print("PASS ten unsafe ZIP refusals and intact sentinel")
