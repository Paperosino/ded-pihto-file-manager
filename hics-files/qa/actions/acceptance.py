"""Private user namespace, disk-backed disposable root and actual CLI dispatch."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def install(root, binary, target):
    path = root / target.lstrip("/")
    path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(binary, path)
    path.chmod(0o755)
    deps = subprocess.check_output(["ldd", binary], text=True, timeout=10)
    for dep in re.findall(r"(/[^\s]+) ", deps):
        destination = root / dep.lstrip("/")
        destination.parent.mkdir(parents=True, exist_ok=True)
        if not destination.exists():
            shutil.copyfile(dep, destination)
            destination.chmod(0o755)


def probe(root, cli):
    (root / "dev").mkdir()
    (root / "dev/null").touch()
    install(root, cli, "cli")
    install(root, "/usr/bin/dirname", "usr/bin/dirname")
    template = """[plugin]
id="{key}"
name="{name}"
abi=1
api_version="1.0"
permissions=["spawn:dirname","read:path"]
[[action]]
id="parent"
title="Parent"
mime=["text/plain"]
schemes=["file"]
program="dirname"
argv=[{{selection="path"}}]
"""
    system = root / "usr/lib/hics-fm/plugins"
    user = root / "data/hics-fm/plugins"
    for folder, key, name in [(system, "shared", "System"), (user, "shared", "Shadow"),
                              (user, "personal", "User")]:
        directory = folder / key
        directory.mkdir(parents=True)
        (directory / "plugin.toml").write_text(template.format(key=key, name=name))

    def call(mode, *args):
        return subprocess.run(
            ["unshare", "--user", "--map-root-user", "chroot", str(root), "/cli",
             "actions", mode, "file:///parent%20folder/leaf", "text/plain", *args],
            env={"PATH": "/usr/bin", "XDG_DATA_HOME": "/data", "HOME": "/home"},
            timeout=8, capture_output=True, text=True, check=False)

    listing = call("list")
    require(listing.returncode == 0, listing.stderr)
    menu = json.loads(listing.stdout)
    require(sorted(entry["name"] for entry in menu["actions"]) == ["HICS Files", "System", "User"],
            "system priority or user discovery")
    require("duplicate ID" in listing.stderr, "missing collision report")
    for key in ["shared", "personal"]:
        result = call("run", "--enable-once", key, "parent", "read:path", "spawn:dirname")
        require(result.returncode == 0 and json.loads(result.stdout)["text"] == "/parent folder\n",
                "action dispatch from " + key + result.stderr)
    print("PASS actions system and XDG resolution")

    # Replace only the disposable helper. dirname and sleep both accept '--'.
    install(root, "/usr/bin/sleep", "usr/bin/dirname")
    path = user / "personal/plugin.toml"
    path.write_text(path.read_text().replace('selection="path"', 'literal="60"'))
    start = time.monotonic()
    hung = call("run", "--enable-once", "personal", "parent", "spawn:dirname")
    elapsed = time.monotonic() - start
    require(hung.returncode != 0 and "timed out" in hung.stderr.lower()
            and 1.8 <= elapsed < 6, f"deadline mismatch {elapsed:.3f}s {hung.stderr}")
    require(call("list").returncode == 0, "discovery after timeout")
    print("PASS actions production deadline")


if __name__ == "__main__":
    base = Path(os.environ["TMPDIR"]).resolve()
    kind = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", base], text=True).strip()
    require(kind and kind not in {"tmpfs", "ramfs"}, "disk-backed TMPDIR required")
    with tempfile.TemporaryDirectory(dir=base) as directory:
        probe(Path(directory), Path(sys.argv[1]).resolve(strict=True))
