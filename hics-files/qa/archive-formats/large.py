"""Disk snapshots above 64 MiB in both directions, including failed writes."""
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] /
                       "crates/hics-fm-testkit/fixtures/archive"))
from rar import rar4, rar5

cli = Path(sys.argv[1]).resolve(strict=True)
mib = 1 << 20


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    env = dict(os.environ, HOME=work, XDG_STATE_HOME=str(root / "state"),
               XDG_DATA_HOME=str(root / "data"), PATH="")
    item = root / "payload"
    rng = random.Random(31)
    for suffix in ("gz", "zst", "xz", "bz2", "7z", "rar4", "rar5"):
        large_input = suffix in ("gz", "7z", "rar4", "rar5")
        with item.open("wb") as stream:
            for i in range(72):
                stream.write(rng.randbytes(mib) if large_input else rng.randbytes(4096) * 256)
        archive = root / ("data." + suffix)
        if suffix.startswith("rar"):
            codec = rar4 if suffix == "rar4" else rar5
            archive.write_bytes(codec(b"payload", item.read_bytes()))
        elif suffix == "7z":
            subprocess.run(["7z", "a", "-mx=0", archive, item.name], cwd=root,
                           check=True, stdout=subprocess.DEVNULL)
        else:
            subprocess.run(["tar", "-cf", "data.tar", item.name], cwd=root, check=True)
            codec = {"gz": "gzip", "zst": "zstd", "bz2": "bzip2", "xz": "xz"}[suffix]
            with archive.open("wb") as output:
                subprocess.run([codec, "-1", "-c", "data.tar"], cwd=root,
                               check=True, stdout=output)
        if (archive.stat().st_size > 64 * mib) != large_input:
            raise AssertionError("fixture does not cross the intended boundary")
        query = [cli, "list", "archive://" + str(archive) + "!/", "--json"]
        if suffix == "gz":
            failed = subprocess.run(["/usr/bin/prlimit", "--fsize=1048576", "--", *query],
                                    env=env, capture_output=True, timeout=90)
            if failed.returncode <= 0 or failed.stdout:
                raise AssertionError("incomplete snapshot exposed")
        rows = json.loads(subprocess.check_output(query, env=env, timeout=120))
        if [row["name"] for row in rows] != [item.name]:
            raise AssertionError(rows)
        with (root / "stream").open("wb") as stream:
            subprocess.run([cli, "read", rows[0]["uri"]], env=env, stdout=stream, check=True, timeout=120)
        if digest(root / "stream") != digest(item):
            raise AssertionError("incorrect read " + suffix)
        dest = root / suffix
        subprocess.run([cli, "--op", "extract", archive, dest, "--json"], env=env,
                       check=True, stdout=subprocess.DEVNULL, timeout=120)
        if digest(dest / item.name) != digest(item):
            raise AssertionError(suffix)
        print("PASS large snapshot", suffix, flush=True)
        archive.unlink()
        (dest / item.name).unlink()
