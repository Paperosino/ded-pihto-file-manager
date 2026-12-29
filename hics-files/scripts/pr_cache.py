"""Check cached archives shared by all three PR core jobs before they run Cargo."""
import hashlib
from pathlib import Path
import sys
import tomllib


def check(lock, cache):
    packages = tomllib.loads(lock.read_text())["package"]
    core, = (p for p in packages if p["name"] == "hics-fm-core")
    checked = []
    for dependency in core["dependencies"]:
        name, *version = dependency.split()
        package, = (p for p in packages if p["name"] == name and (not version or p["version"] == version[0]))
        if "source" not in package:
            continue  # Local workspace dependency.
        archive = f"{name}-{package['version']}.crate"
        matches = list(cache.glob(f"index.crates.io-*/{archive}"))
        if len(matches) != 1:
            raise ValueError(f"missing or ambiguous locked download: {archive}")
        path = matches[0]
        if path.parent.is_symlink() or path.is_symlink() or not path.is_file():
            raise ValueError(f"expected regular cached archive: {archive}")
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != package["checksum"]:
                raise ValueError(f"cached archive differs from Cargo.lock: {archive}")
        checked.append(archive)
    if not checked:
        raise ValueError("no locked core downloads to check")
    return checked


if __name__ == "__main__":
    print("Verified cached core downloads:", *check(Path(__file__).resolve().parents[1] / "Cargo.lock",
                                                  Path(sys.argv[1])))
