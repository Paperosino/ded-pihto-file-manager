"""Measure first and last delivery, enforcing only applicable §13.1 limits."""
import os
from pathlib import Path
import subprocess as sp
import tempfile


def verify(text, filesystem):
    limits = {("ext4", 10000): 60, ("ext4", 100000): 450, ("xfs", 100000): 400}
    values = {}
    for line in text.splitlines():
        marker, size, mode, first, total = line.split()
        key = int(size), mode
        if marker != "LIST" or key in values or not 0 < int(first) <= int(total):
            raise ValueError(f"invalid sample {line}")
        values[key] = int(first), int(total)
    if set(values) != {(n, m) for n in (10000, 100000) for m in ("lazy", "eager")}:
        raise ValueError("incomplete or unexpected listing measurement")
    for n in (10000, 100000):
        first, total = values[n, "lazy"]
        if n == 100000 and first * 100 > 25_000_000 * 115:
            raise ValueError("first batch exceeds 25 ms + 15%")
        limit = limits.get((filesystem, n))
        if limit and total * 100 > limit * 1_000_000 * 115:
            raise ValueError(f"{filesystem} {n} exceeds {limit} ms + 15%")
        if total >= values[n, "eager"][1]:
            raise ValueError(f"lazy metadata did not improve median at {n}")


def check_boundaries():
    # 115% is inclusive. These synthetic values never enter the performance report.
    for fs, small, large in (("ext4", 69_000_000, 517_500_000), ("xfs", 69_000_000, 460_000_000)):
        def sample(a=small, b=large, start=28_750_000):
            return (f"LIST 10000 lazy 1 {a}\nLIST 10000 eager 1 80000000\n"
                    f"LIST 100000 lazy {start} {b}\nLIST 100000 eager 1 600000000")
        verify(sample(), fs)
        bad = [sample(b=large+1), sample(start=28_750_001), sample(a=80_000_000),
               sample().split("\n", 1)[1], sample()+"\nLIST 10000 eager 1 80000000"]
        if fs == "ext4":
            bad.append(sample(a=small+1))
        for case in bad:
            try:
                verify(case, fs)
            except ValueError:
                continue
            raise RuntimeError(f"VFS budget accepted invalid {fs} sample")


def main():
    check_boundaries()
    directory = Path(tempfile.gettempdir()).resolve()
    filesystem = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", directory], text=True).strip()
    if not filesystem or filesystem in {"tmpfs", "ramfs"}:
        raise SystemExit("use a disk-backed temporary directory")
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    sp.run(["cargo", "build", "--release", "--offline", "--locked", "-p",
            "hics-fm-backend-local", "--example", "listing_budget", "--target-dir", target],
           timeout=600, check=True)
    data = sp.check_output([target / "release/examples/listing_budget"], text=True, timeout=180,
                           env=dict(os.environ, TMPDIR=str(directory)))
    print("filesystem", filesystem)
    print(data, end="")
    verify(data, filesystem)
    print("PASS paired VFS listing and cancellation")


if __name__ == "__main__":
    main()
