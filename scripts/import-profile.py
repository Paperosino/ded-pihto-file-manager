"""One-time, opt-in import from a stopped, trusted local installation."""
import argparse
import os
from pathlib import Path
import shutil
import stat

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--apply", action="store_true", help="copy into new directories")
apply = parser.parse_args().apply
os.umask(0o077)
jobs = {}
for key, default in [("CONFIG", ".config"), ("DATA", ".local/share"), ("STATE", ".local/state")]:
    base = Path(os.getenv(f"XDG_{key}_HOME") or Path.home() / default)
    if not base.is_absolute():
        raise SystemExit("Require absolute XDG directories")
    for old, new in [("hics-fm", "dpfm"), ("hics-files", "dpfm-storage")]:
        src, dst = base / old, base / new
        if not os.path.lexists(src):
            continue
        if os.path.lexists(dst) or src.is_symlink() or not src.is_dir():
            raise SystemExit(f"Cannot import {src} into {dst}. Check existing directories.")
        files = []
        def check(folder):
            for path in folder.iterdir():
                mode = path.lstat().st_mode
                if stat.S_ISDIR(mode):
                    files.append((path, True))
                    check(path)
                elif stat.S_ISREG(mode):
                    files.append((path, False))
                else:
                    raise SystemExit(f"Unexpected link or special file in {src}")
        check(src)
        jobs[src] = dst, files
for src, (dst, files) in jobs.items():
    print(src, "->", dst, len(files))
    if not apply:
        continue
    dst.mkdir(mode=0o700)
    for path, directory in files:
        target = dst / path.relative_to(src)
        if directory:
            target.mkdir(mode=0o700)
        else:
            with path.open("rb") as reader, target.open("xb") as writer:
                if path == src / "config.toml":
                    writer.write(reader.read().replace(b'"org.hics.files.', b'"org.dpfm.DPFM.'))
                else:
                    shutil.copyfileobj(reader, writer)
