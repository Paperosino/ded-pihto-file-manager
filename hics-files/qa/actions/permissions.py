"""Non-root permission matrix. Observe actual exec calls independently of CLI errors."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def require(ok, message):
    if not ok:
        raise ValueError(message)


def manifest(program, grants):
    return f'''[plugin]
name="Permission checks"
id="action.scope"
api_version="1.0"
abi=1
permissions={json.dumps(grants)}
[[action]]
id="show"
title="Show"
mime=["text/plain"]
schemes=["file"]
program="{program}"
argv=[{{selection="path"}}]
'''


def verify(cli, root):
    folder = root / "data/hics-fm/plugins/sample"
    folder.mkdir(parents=True)
    file = folder / "plugin.toml"
    rejected = folder.parent / "fixture-secret-check"
    rejected.mkdir()
    (rejected / "plugin.toml").write_text("bad manifest")
    item = root / "selected item"
    item.write_bytes(b"untouched")
    before = item.stat()
    log = root / "calls"
    env = {"HOME": str(root), "XDG_DATA_HOME": str(root / "data"), "PATH": "/usr/bin"}

    def invoke(allowed, grants):
        log.unlink(missing_ok=True)
        result = subprocess.run(
            ["strace", "-qq", "-f", "-s", "1024", "-e", "trace=execve,execveat",
             "-o", log, cli, "actions", "run", item.as_uri(), "text/plain",
             "--enable-once", "action.scope", "show", *grants],
            env=env, cwd=root, timeout=10, capture_output=True)
        require(b"fixture-secret-check" not in result.stdout + result.stderr, "leaked directory")
        trace = log.read_text()
        calls = re.findall(r'execve\("([^"]+)"', trace)
        expected = [str(cli)] + (["/usr/bin/" + allowed] if allowed else [])
        require("execveat(" not in trace and calls == expected, "wrong executable sequence")
        require((result.returncode == 0) == bool(allowed), "wrong dispatch result")
        if allowed:
            require(len(result.stdout.splitlines()) == 1, "expected one JSON record")
            answer = {"basename": item.name, "dirname": str(root), "printf": str(item)}
            require(json.loads(result.stdout)["text"] == answer[allowed] + "\n", "wrong output")
        else:
            require(not result.stdout, "output on denied action")
        after = item.stat()
        require(os.path.samestat(before, after) and before.st_ctime_ns == after.st_ctime_ns
                and item.read_bytes() == b"untouched", "selected file changed")

    for program in ("basename", "dirname", "printf"):
        spawn = "spawn:" + program
        pair = [spawn, "read:path"]
        file.write_text(manifest(program, pair))
        invoke(program, pair)
        for grants in ([spawn], ["read:path"], pair + ["write:path"], pair + [spawn]):
            invoke(None, grants)
        for declaration in ([spawn], ["read:path"], pair + ["write:path"]):
            file.write_text(manifest(program, declaration))
            invoke(None, pair)
    for program in ("other", "/usr/bin/dirname"):
        file.write_text(manifest(program, ["spawn:dirname", "read:path"]))
        invoke(None, ["spawn:dirname", "read:path"])
    print("PASS action grants and exact exec sequence")
    print("PASS denied actions preserve selection and private diagnostics")


if __name__ == "__main__":
    require(os.geteuid() != 0, "unprivileged runner required")
    with tempfile.TemporaryDirectory() as work:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(work).resolve())
