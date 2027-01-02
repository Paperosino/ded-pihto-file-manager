"""Read bounded pages from an actual gvfsd-localtest on a private session bus."""

from fixture_checks import fixture_check
import json
import os
import select
import subprocess
import sys
import time
from pathlib import Path


def run(*args):
    result = subprocess.check_output([sys.argv[1], "gvfs", *args], timeout=12)
    return [json.loads(row) for row in result.splitlines()]


def recovery():
    # Only stop our own direct child on the isolated bus.
    with subprocess.Popen(["/usr/lib/gvfsd", "--no-fuse"]) as daemon:
        try:
            subprocess.run(
                ["gdbus", "wait", "--session", "--timeout", "4", "org.gtk.vfs.Daemon"],
                check=True,
            )
            with subprocess.Popen(
                [sys.argv[1], "gvfs", "monitor"], stdout=subprocess.PIPE, bufsize=0
            ) as monitor:

                def receive():
                    if not select.select([monitor.stdout], [], [], 8)[0]:
                        raise RuntimeError("no registry event")
                    return json.loads(monitor.stdout.readline())

                try:
                    fixture_check(receive()["event"], '==', "snapshot")
                    start = time.monotonic()
                    daemon.kill()
                    daemon.wait(timeout=3)
                    fixture_check(receive()["event"], '==', "BackendUnavailable")
                    event = receive()
                    elapsed = time.monotonic() - start
                    assert event["event"] == "snapshot" and 1 <= elapsed < 7, (
                        event,
                        elapsed,
                    )
                    subprocess.run(
                        ["gio", "mount", "localtest:///"], timeout=5, check=True
                    )
                    fixture_check(receive()["mounts"])
                    print(
                        f"PASS tracker loss, recovery in {elapsed:.3f}s, subsequent mount"
                    )
                finally:
                    monitor.terminate()
        finally:
            if daemon.poll() is None:
                daemon.terminate()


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
    recovery()
    mounts = [m for m in run("mounts") if m["type"] == "localtest"]
    fixture_check(len(mounts), "==", 1)
    key = mounts[0]["id"]
    source = directory / "0"
    target = directory / "forbidden"
    before = source.stat()
    for operation in ("rename", "copy", "replace"):
        refused = subprocess.run(
            [sys.argv[1], "gvfs", operation, key, source, target],
            capture_output=True, timeout=12, check=False,
        )
        fixture_check(refused.returncode > 0 and not refused.stdout)
        fixture_check(b"expected gvfs mounts, monitor, list or stat" in refused.stderr)
        fixture_check(os.path.samestat(before, source.stat()))
        fixture_check(source.read_bytes(), "==", b"payload")
        fixture_check(target.name not in os.listdir(directory))
    print("PASS rejected rename, copy and replace without mutation")
    for full in [False, True]:
        pages = run("list", key, directory, *(["--full"] if full else []))
        fixture_check(all(1 <= len(p["entries"]) <= 200 for p in pages))
        rows = [e for p in pages for e in p["entries"]]
        by_name = {bytes(e["name_bytes"]): e for e in rows}
        fixture_check(len(rows) == len(by_name) == 452)
        fixture_check(by_name[raw]["name"], 'is', None)
        fixture_check(by_name[b"0"]["size"], '==', 7)
        fixture_check(by_name[b"0"]["mode"] is not None, '==', full)
        fixture_check(by_name[b"0"]["modified"], 'is not', None)
        fixture_check(by_name[b"link"]["kind"], '==', "Symlink")
        fixture_check({e["volume"] for e in rows}, '==', {1})
        print(
            f"PASS full={full} rows={len(rows)} largest={max(len(p['entries']) for p in pages)}"
        )
    (item,) = run("stat", key, directory / "0")
    fixture_check(item["size"] == 7 and item["kind"] == "File" and item["volume"] == 1)
    print("PASS explicit QueryInfo")


if __name__ == "__main__":
    main()
