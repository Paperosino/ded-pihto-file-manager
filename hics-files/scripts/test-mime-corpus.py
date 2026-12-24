"""Offline shared-mime-info 2.5.1 golden test. Never unpack or execute upstream files."""
import argparse
import hashlib
import json
import os
import posixpath
from pathlib import Path
import subprocess
import tarfile

parser = argparse.ArgumentParser()
parser.add_argument("archive", type=Path)
args = parser.parse_args()
prefix = "shared-mime-info-2.5.1/tests/mime-detection/"
expected = {}
stream = bytearray()
with args.archive.open("rb") as f:
    if hashlib.file_digest(f, "sha256").hexdigest() != "ea248ea157b7fa0165f4fe282c84919fa84c3f175553642f229c8f1ab7539128":
        raise SystemExit("unexpected shared-mime-info fixture digest")
    f.seek(0)
    with tarfile.open(fileobj=f, mode="r:gz") as src:
        for line in src.extractfile(prefix+"list").read().decode().splitlines():
            fields = line.partition("#")[0].split()
            if not fields:
                continue
            name, mime, *flags = fields
            if flags and flags[0][2:] == "x":
                continue  # upstream explicitly marks combined detection as expected failure
            entry = src.getmember(posixpath.normpath(prefix+name))
            if not entry.isfile():
                continue
            if name in expected:
                if expected[name].lower() != mime.lower():
                    raise ValueError(f"conflicting duplicate {name}")
                continue
            data = src.extractfile(entry).read(8192)
            stream.extend(f"{len(data)}\t{name}\n".encode()+data)
            expected[name] = mime
if len(expected) < 500:
    raise SystemExit("insufficient test data")
subprocess.run(["cargo","build","--offline","--locked","-p","hics-fm-backend-local","--example","mime_corpus"],check=True)
exe = Path(os.environ.get("CARGO_TARGET_DIR","target"))/"debug/examples/mime_corpus"
actual = subprocess.check_output([exe], input=stream).decode().splitlines()
errors = {name:[mime, found] for (name,mime),found in zip(expected.items(),actual,strict=True) if found.lower() != mime.lower()}
print(json.dumps(dict(total=len(expected), passed=len(expected)-len(errors), errors=errors),indent=2))
raise SystemExit(bool(errors))
