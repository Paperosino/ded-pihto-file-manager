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
    # Compile a real provider and sign it with an ephemeral, independent OpenSSL key.
    sample = Path(__file__).resolve().parents[2] / "examples/signed-action"
    library = folder / "plugin.so"
    signature = folder / "plugin.sig"
    key = root / "signing.pem"
    public = root / ".config/hics-fm/plugin.ed25519"
    public.parent.mkdir(parents=True, mode=0o700)

    def call(*args):
        return subprocess.check_output(args, timeout=60, cwd=root)

    def sign():
        signature.unlink(missing_ok=True)
        call(sys.executable, "-B", sample / "sign.py", key, folder)

    call("rustc", "--edition=2024", "--crate-type=cdylib", sample / "provider.rs", "-o", library)
    call("openssl", "genpkey", "-algorithm", "Ed25519", "-out", key)
    trusted = call("openssl", "pkey", "-in", key, "-pubout", "-outform", "DER")[-32:]
    header = (sample / "plugin.toml").read_bytes()
    file.write_bytes(header)
    original = library.read_bytes()
    grants = ["spawn:basename", "read:path"]
    sign()
    invoke(None, grants)
    public.write_bytes(trusted)
    invoke("basename", grants)
    invoke(None, ["read:path"])
    public.chmod(0o666)
    invoke(None, grants)
    public.chmod(0o600)
    public.write_bytes(bytes(32))
    invoke(None, grants)
    public.write_bytes(trusted)
    file.write_text(manifest("basename", grants))
    invoke(None, grants)
    file.write_bytes(header + b"\n")
    invoke(None, grants)
    file.write_bytes(header)
    library.write_bytes(original + b"X")
    invoke(None, grants)
    library.write_bytes(original)
    library.rename(root / "real.so")
    library.symlink_to(root / "real.so")
    invoke(None, grants)
    library.unlink()
    library.write_bytes(original)
    signature.unlink()
    invoke(None, grants)
    for data in (original[:63], original.replace(b".hics.actions", b".hics.missing"),
                 original.replace(b'program = "basename"', b'program = "/bin/env"')):
        require(data != original, "mutation did not apply")
        library.write_bytes(data)
        sign()
        invoke(None, grants)
    library.write_bytes(original)
    sign()
    invoke("basename", grants)
    print("PASS signed cdylib pair, pinned key, invalid ELF and permission boundaries")
    print("PASS action grants and exact exec sequence")
    print("PASS denied actions preserve selection and private diagnostics")


if __name__ == "__main__":
    require(os.geteuid() != 0, "unprivileged runner required")
    with tempfile.TemporaryDirectory() as work:
        verify(Path(sys.argv[1]).resolve(strict=True), Path(work).resolve())
