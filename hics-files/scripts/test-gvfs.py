"""Read bounded pages from an actual gvfsd-localtest on a private session bus."""

import json
import os
import subprocess
import sys
from pathlib import Path


def run(*args):
    result = subprocess.check_output([sys.argv[1], "gvfs", *args], timeout=12)
    return [json.loads(row) for row in result.splitlines()]


def main():
    home = Path.home()
    if home.parent != Path("/var/tmp/dpfm") or not home.name.startswith("gvfs."):
        raise RuntimeError("use test-gvfs.sh with an isolated bus")
    directory = home / "listing"
    directory.mkdir()
    for i in range(450):
        (directory / str(i)).write_bytes(b"payload")
    raw = b"raw-\xff"
    with open(os.fsencode(directory) + b"/" + raw, "xb") as stream:
        stream.write(b"raw")
    (directory / "link").symlink_to("0")
    subprocess.run(["gio", "mount", "localtest:///"], check=True, timeout=5)
    mounts = [m for m in run("mounts") if m["type"] == "localtest"]
    assert len(mounts) == 1, mounts
    key = mounts[0]["id"]
    for full in [False, True]:
        pages = run("list", key, directory, *(["--full"] if full else []))
        assert all(1 <= len(p["entries"]) <= 200 for p in pages)
        rows = [e for p in pages for e in p["entries"]]
        by_name = {bytes(e["name_bytes"]): e for e in rows}
        assert len(rows) == len(by_name) == 452
        assert by_name[raw]["name"] is None
        assert by_name[b"0"]["size"] == 7
        assert (by_name[b"0"]["mode"] is not None) == full
        assert by_name[b"0"]["modified"] is not None
        assert by_name[b"link"]["kind"] == "Symlink"
        assert {e["volume"] for e in rows} == {1}
        print(
            f"PASS full={full} rows={len(rows)} largest={max(len(p['entries']) for p in pages)}"
        )
    (item,) = run("stat", key, directory / "0")
    assert item["size"] == 7 and item["kind"] == "File" and item["volume"] == 1
    print("PASS explicit QueryInfo")


if __name__ == "__main__":
    main()
