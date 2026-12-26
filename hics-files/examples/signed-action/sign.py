"""Sign one reviewed plugin.toml and plugin.so pair with an existing Ed25519 PEM key."""
from pathlib import Path
import subprocess
import sys
import tempfile


def sign(key, folder):
    header = (folder / "plugin.toml").read_bytes()
    body = (folder / "plugin.so").read_bytes()
    with tempfile.NamedTemporaryFile(dir=folder) as message:
        message.write(b"HICS-FM-ACTIONS-v1\0" + len(header).to_bytes(8, "little") + header + body)
        message.flush()
        signature = subprocess.check_output(
            ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", message.name],
            timeout=30)
    with (folder / "plugin.sig").open("xb") as target:
        target.write(signature)


if __name__ == "__main__":
    sign(Path(sys.argv[1]), Path(sys.argv[2]))
