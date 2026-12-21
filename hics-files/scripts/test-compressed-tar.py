"""Probe the shipped CLI with independent gzip and Zstandard fixtures."""
import gzip
import bz2
import lzma
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from urllib.parse import quote

cli = Path(sys.argv[1]).resolve(strict=True)
payload = bytes(range(256)) * 1024


def container(name, data):
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w") as tar:
        row = tarfile.TarInfo(name)
        row.size = len(data)
        tar.addfile(row, io.BytesIO(data))
    return stream.getvalue()


def invoke(*args, reject=False):
    result = subprocess.run([cli, *args], env=env, capture_output=True, timeout=15)
    if reject:
        if result.returncode <= 0 or result.stdout or b"panicked" in result.stderr:
            raise AssertionError((args, result.returncode, result.stderr[:300]))
    else:
        result.check_returncode()
    return result.stdout


def zstd(data):
    return subprocess.check_output(["zstd", "--check", "-q", "-c"], input=data)


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    env = dict(os.environ, HOME=work, XDG_STATE_HOME=str(root / "state"),
               XDG_DATA_HOME=str(root / "data"), PATH="")
    for suffix, compress in (("gz", gzip.compress), ("zst", zstd), ("bz2", bz2.compress), ("xz", lzma.compress)):
        source = root / ("example.tar." + suffix)
        base = "archive://" + quote(str(source)) + "!/"
        valid = compress(container("item", payload))
        source.write_bytes(valid)
        rows = json.loads(invoke("list", base, "--json"))
        if len(rows) != 1 or invoke("read", rows[0]["uri"]) != payload:
            raise AssertionError("member mismatch")
        dest = root / suffix
        invoke("--op", "extract", source, dest, "--json")
        if (dest / "item").read_bytes() != payload:
            raise AssertionError("extraction used compressed offsets")
        for bad in (valid[:-1], valid + b"x", valid[:-2] + bytes([valid[-2] ^ 1]) + valid[-1:],
                    compress(container("../escape", b"x")), compress(b"not a TAR")):
            source.write_bytes(bad)
            invoke("list", base, "--json", reject=True)
        print("PASS list read extract and invalid TAR." + suffix)

    source = root / "solid.7z"
    (root / "item").write_bytes(payload)
    (root / "second").write_bytes(b"second")
    subprocess.run(["7z", "a", "-ms=on", source, "item", "second"],
                   cwd=root, check=True, stdout=subprocess.DEVNULL)
    base = "archive://" + quote(str(source)) + "!/"
    members = json.loads(invoke("list", base, "--json"))
    if {r["name"]: invoke("read", r["uri"]) for r in members} != {
            "item": payload, "second": b"second"}:
        raise AssertionError("solid member mismatch")
    invoke("--op", "extract", source, root / "result", "--json")
    if (root / "result/item").read_bytes() != payload:
        raise AssertionError("solid extraction mismatch")
    source.write_bytes(source.read_bytes()[:32])
    invoke("list", base, "--json", reject=True)
    print("PASS solid 7z extraction and truncated input")

    sys.path.insert(0, str(Path(__file__).resolve().parents[1] /
                           "crates/hics-fm-testkit/fixtures/archive"))
    from rar import rar4, rar5
    for codec in (rar4, rar5):
        source = root / (codec.__name__ + ".rar")
        base = "archive://" + quote(str(source)) + "!/"
        original = codec(b"file", b"tested")
        source.write_bytes(original)
        if invoke("read", base + "file") != b"tested":
            raise AssertionError("incorrect RAR bytes")
        for action, target in (("create", root / "new.RAR"), ("add", source)):
            failed = subprocess.run([cli, "archive", action, target, root / "item"],
                                    capture_output=True, timeout=15, env=env)
            if failed.returncode <= 0 or b"vfs.unsupported scheme=archive op=write_rar" not in failed.stderr:
                raise AssertionError(failed.stderr)
        if (root / "new.RAR").exists() or source.read_bytes() != original:
            raise AssertionError("unexpected mutation")
        source.write_bytes(codec(b"../escape", b"data"))
        invoke("list", base, "--json", reject=True)
        print("PASS read-only " + codec.__name__)
