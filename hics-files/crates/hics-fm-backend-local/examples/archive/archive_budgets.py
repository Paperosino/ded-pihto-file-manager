"""Chapter 16 §12.1. Embedded by hics-fm-bench. All time values are integer ns."""
import json
import os
from pathlib import Path
import random
import re
import select
import shutil
import subprocess
import sys
import tempfile
import time
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZIP64_LIMIT, ZipFile

MIB = 1 << 20
MS = 1_000_000
READ_SIZE = 100 * MIB
LIMITS_MS = {
    "open_10k_cold": 120, "open_10k_warm": 40, "open_100k_cold": 900,
    "list_root": 16, "list_subdir": 4,
    "store": 25, "deflate": 60, "lzma": 180, "extract_small": 1200,
    "delete": 3000,
}


def evaluate(samples, *, incomplete=False):
    limits = {name: ms * MS for name, ms in LIMITS_MS.items()}
    if any(type(n) is not int or n <= 0 for n in samples.values()):
        raise ValueError("invalid archive samples")
    limits["fuse"] = READ_SIZE * 10**9 // 200_000_000
    if "cp" in samples:
        limits.update(extract_large=3 * samples["cp"], create=4 * samples["cp"])
    if not incomplete and samples.keys() != limits.keys() | {"cp"}:
        raise ValueError("incomplete archive samples")
    return {k: {"ns": samples[k], "limit_ns": v, "pass": samples[k] <= v}
            for k, v in limits.items() if k in samples}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def command(*args, **kwargs):
    return subprocess.check_output(args, timeout=600, **kwargs)


def timed(*args):
    start = time.monotonic_ns()
    command(*args)
    return time.monotonic_ns() - start


def exact_zip(path, count, size):
    """Fixed 9-byte names, stored entries. Include ZIP64 CD offsets and end records."""
    block = bytes(size // count - 128)
    with ZipFile(path, "x") as z:
        for i in range(count - 1):
            z.writestr(f"f{i:08}", block)
        offset = z.start_dir
        extra = 12 * (sum(info.header_offset > ZIP64_LIMIT for info in z.infolist())
                      + (offset > ZIP64_LIMIT))
        footer = 22 + (76 if count > 65535 or offset > ZIP64_LIMIT else 0)
        final = size - offset - 39 - (46 + 9) * count - extra - footer
        z.writestr(f"f{count - 1:08}", bytes(final))
    require(path.stat().st_size == size, "wrong fixture size")


def probe(bench, path, mode="list", inner=""):
    uri = "archive://" + path.as_uri().removeprefix("file://") + "!/" + inner
    return list(map(int, command(bench, "--archive-probe", uri, mode).split()))


def index_cases(bench, root, samples):
    for count, size in ((10000, 500 * MIB), (100000, 5120 * MIB)):
        path = root / f"{count}.zip"
        exact_zip(path, count, size)
        with path.open("rb") as file:
            os.fsync(file.fileno())
            os.posix_fadvise(file.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
        require(int(command("fincore", "-n", "-o", "PAGES", path)) == 0, "not cold")
        opened, _, entries = probe(bench, path)
        require(entries == count, "short cold listing")
        samples[f"open_{count // 1000}k_cold"] = opened
        if count == 10000:
            require(int(command("fincore", "-n", "-o", "PAGES", path)) > 0, "not warm")
            opened, listed, entries = probe(bench, path)
            require(entries == count, "short warm listing")
            samples.update(open_10k_warm=opened, list_root=listed)
        path.unlink()
    path = root / "sub.zip"
    with ZipFile(path, "x") as z:
        for i in range(500):
            z.writestr(f"sub/f{i}", b"x")
    _, listed, entries = probe(bench, path, inner="sub/")
    require(entries == 500, "short subdirectory listing")
    samples["list_subdir"] = listed


def verify(tree, count, data):
    require(len(list(tree.iterdir())) == count, "wrong file count")
    for i in range(count):
        require((tree / f"f{i}").read_bytes() == data, "wrong file contents")


def extract(bench, path, count, data):
    with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
        elapsed, = probe(bench, path, tmp)
        verify(Path(tmp), count, data)
        return elapsed


def payload(size):
    # Repeated binary blocks, compressible without approaching ratio limits.
    block = random.Random(3841).randbytes(16384)
    return block * (size // len(block)) + block[:size % len(block)]


def extraction_cases(bench, root, samples):
    data = payload(4 * MIB)
    for name, method in (("store", ZIP_STORED), ("deflate", ZIP_DEFLATED)):
        path = root / (name + ".zip")
        with ZipFile(path, "x", method) as z:
            z.writestr("f0", data)
        samples[name] = extract(bench, path, 1, data)
    (root / "f0").write_bytes(data)
    command("7z", "a", "-t7z", "-m0=LZMA", "lzma.7z", "f0", cwd=root)
    methods = command("7z", "l", "-slt", "lzma.7z", cwd=root, env=dict(os.environ, LC_ALL="C"))
    require(any(line.startswith(b"Method = LZMA:") for line in methods.splitlines()),
            "expected LZMA, not LZMA2")
    samples["lzma"] = extract(bench, root / "lzma.7z", 1, data)
    path = root / "small.zip"
    data = payload(4096)
    with ZipFile(path, "x") as z:
        for i in range(10000):
            z.writestr(f"f{i}", data)
    samples["extract_small"] = extract(bench, path, 10000, data)


def large_cases(bench, cli, root, samples):
    data = payload(5 * MIB)
    source = root / "source"
    source.mkdir()
    files = [source / f"f{i}" for i in range(1000)]
    for file in files:
        file.write_bytes(data)
    copy = root / "copy"
    samples["cp"] = timed("cp", "-R", "--reflink=never", "--sparse=never", source, copy)
    verify(copy, 1000, data)
    shutil.rmtree(copy)
    path = root / "large.zip"
    samples["create"] = timed(cli, "archive", "create", path, *files)
    with ZipFile(path) as z:
        require(len(z.infolist()) == 1000 and all(
            item.compress_type == ZIP_DEFLATED and item.file_size == len(data)
            for item in z.infolist()), "wrong ZIP creation mode")
    samples["extract_large"] = extract(bench, path, 1000, data)


def deletion(cli, root, samples):
    path = root / "delete.zip"
    exact_zip(path, 32, 1024 * MIB)
    with ZipFile(path) as z:
        expected = [(i.filename, i.file_size, i.CRC) for i in z.infolist()][1:]
    samples["delete"] = timed(cli, "archive", "delete", path, "f00000000")
    with ZipFile(path) as z:
        require(expected == [(i.filename, i.file_size, i.CRC) for i in z.infolist()]
                and z.testzip() is None, "incorrect rewrite")


def mount_reply(stream, timeout=30, limit=32768):
    """Bound the entire JSON line, including gaps between fragments."""
    deadline = time.monotonic() + timeout
    raw = bytearray()
    while len(raw) < limit:
        remaining = deadline - time.monotonic()
        require(remaining > 0 and select.select([stream], [], [], remaining)[0],
                "FUSE startup timeout")
        chunk = os.read(stream.fileno(), min(4096, limit - len(raw)))
        if not chunk:
            require(not raw, "truncated FUSE reply")
            return b""
        raw.extend(chunk)
        if b"\n" in chunk:
            require(raw.index(10) == len(raw) - 1, "unexpected FUSE output")
            return bytes(raw)
    raise ValueError("oversized FUSE reply")


def mount_target(root, raw):
    # The CLI reserves XDG_RUNTIME_DIR/hics-fm/<ULID>. Do not follow a
    # replacement symlink or pass a foreign mount to fusermount3.
    runtime = root / "hics-fm"
    mount = Path(json.loads(raw))
    require(mount.parent == runtime and re.fullmatch(r"[0-7][0-9A-HJKMNP-TV-Z]{25}", mount.name)
            and not runtime.is_symlink() and not mount.is_symlink(), "invalid FUSE lease")
    return mount


def fuse(cli, root, samples):
    path = root / "mount.zip"
    data = payload(READ_SIZE)
    with ZipFile(path, "x") as z:
        z.writestr("file", data)
    with subprocess.Popen([cli, "archive", "mount", path], stdout=subprocess.PIPE) as proc:
        try:
            raw = mount_reply(proc.stdout)
            if not raw:
                raise OSError(f"FUSE mount failed (exit {proc.wait(timeout=5)})")
            mount = mount_target(root, raw)
            require(os.path.ismount(mount), "no FUSE mount")
            try:
                with (mount / "file").open("rb", buffering=0) as file:
                    start = time.monotonic_ns()
                    actual = file.read()
                    elapsed = time.monotonic_ns() - start
                require(actual == data, "wrong sequential read")
            finally:
                command("fusermount3", "-u", mount)
            require(proc.wait(timeout=15) == 0 and not os.path.ismount(mount), "FUSE teardown")
            samples["fuse"] = elapsed
        finally:
            if proc.poll() is None:
                proc.kill()


def report(fs, device, samples, errors):
    reference = fs == "ext4" and bool(re.fullmatch(r"/dev/nvme[0-9]+n[0-9]+(?:p[0-9]+)?", device))
    results = evaluate(samples, incomplete=bool(errors))
    passed = reference and not errors and all(row["pass"] for row in results.values())
    return dict(filesystem=fs, nvme_node=Path(device).name if reference else None,
                reference=reference, samples_ns=samples,
                results=results, errors=errors, passed=passed,
                fuse_bytes_per_second=READ_SIZE * 10**9 // samples["fuse"]
                if samples.get("fuse") else None)


def main(bench, cli):
    fs = device = ""
    try:
        tmp = Path(os.environ["TMPDIR"]).resolve(strict=True)
        fs, device = command("findmnt", "-n", "-o", "FSTYPE,SOURCE", "-T", tmp).decode().split()
        require(fs not in {"tmpfs", "ramfs"}, "disk required")
        require(shutil.disk_usage(tmp).free >= 16 * 1024 * MIB, "16 GiB free required")
    except (KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        print("preflight", error, file=sys.stderr)
        print(json.dumps(report(fs, device, {}, {"preflight": type(error).__name__}), indent=2))
        return 1
    samples, errors = {}, {}
    for case, args in ((index_cases, [bench]), (extraction_cases, [bench]),
                       (deletion, [cli]), (fuse, [cli]), (large_cases, [bench, cli])):
        try:
            with tempfile.TemporaryDirectory(dir=tmp) as directory:
                os.environ.update(XDG_RUNTIME_DIR=directory, XDG_STATE_HOME=directory,
                                  XDG_CACHE_HOME=directory, XDG_CONFIG_HOME=directory)
                case(*args, Path(directory), samples)
        except Exception as error:
            detail = (f"command exited {error.returncode}"
                      if isinstance(error, subprocess.CalledProcessError) else str(error))
            print(case.__name__, detail, file=sys.stderr)
            errors[case.__name__] = type(error).__name__
    outcome = report(fs, device, samples, errors)
    print(json.dumps(outcome, indent=2))
    return 0 if outcome["passed"] else 1


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
