"""D11 lab only. No application code or access to user archives."""
import random
import subprocess
import tempfile
from pathlib import Path


def run(root, *args):
    return subprocess.run(args, cwd=root, stdin=subprocess.DEVNULL,
                          capture_output=True, timeout=20, check=False)


def probe(root, kind):
    payload = random.Random(111).randbytes(205000)
    (root / "sample").write_bytes(payload)
    if kind == "spanned":
        build = run(root, "zip", "-0", "-s", "64k", "sample.zip", "sample")
        parts = ["sample.z01", "sample.z02", "sample.z03", "sample.zip"]
        entry = parts[-1]
    else:
        build = run(root, "7z", "a", "-mx=0", "-v64k", "sample." + kind, "sample")
        parts = [f"sample.{kind}.{i:03d}" for i in range(1, 5)]
        entry = parts[0]
    if build.returncode or set(p.name for p in root.iterdir()) != {"sample", *parts}:
        raise RuntimeError((kind, build.stderr, list(root.iterdir())))
    full = run(root, "7z", "x", "-so", entry)
    if full.returncode or full.stdout != payload:
        raise RuntimeError((kind, full.stderr))
    sizes = [(root / p).stat().st_size for p in parts]
    (root / parts[1]).unlink()
    broken = run(root, "7z", "x", "-so", entry)
    if not broken.returncode:
        raise RuntimeError("incomplete set accepted")
    # Known roster from the intact fixture. Never publish the diagnostic stream.
    absent = [i for i, p in enumerate(parts, 1) if not (root / p).exists()]
    if absent != [2] or (root / "sample").read_bytes() != payload:
        raise RuntimeError("wrong gap or source changed")
    print(kind, sizes, "missing", absent, parts[1], "exit", broken.returncode,
          "discarded bytes", len(broken.stdout))


for fmt in ("spanned", "zip", "7z"):
    with tempfile.TemporaryDirectory(prefix="d11-") as directory:
        probe(Path(directory), fmt)
