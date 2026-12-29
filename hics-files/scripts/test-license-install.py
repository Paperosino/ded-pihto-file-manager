"""Install the Licenses component into a fresh root and verify its contents."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

EXPECTED = (
    "LICENSE",
    "fonts/GoogleSansFlex-LICENSE",
    "fonts/MaterialSymbols-LICENSE",
    "vendor/lopdf/LICENSE",
    "vendor/qt-build-utils/LICENSE-Apache-2.0",
    "vendor/qt-build-utils/LICENSE-MIT",
    "vendor/suppaftp/LICENSE-APACHE",
    "vendor/suppaftp/LICENSE-MIT",
    "vendor/webpki-root-certs/LICENSE",
    "vendor/xxhash-rust/LICENSE",
    "THIRD_PARTY_NOTICES.md",
)


def main(cmake, build, source, datadir):
    build, source = Path(build), Path(source)
    if ".." in Path(datadir).parts:
        raise ValueError("unsafe staging data directory")
    notices = build / "THIRD_PARTY_NOTICES.md"
    if not notices.is_file():
        subprocess.run([sys.executable, "-B", str(source / "scripts/collect-notices.py"),
                        "--root", str(source), "--output", str(notices)], check=True)
    with tempfile.TemporaryDirectory(dir=build) as root:
        subprocess.run([cmake, "--install", str(build), "--component", "Licenses",
                        "--prefix", "/usr"], env={**os.environ, "DESTDIR": root}, check=True)
        base = Path(root) / (Path("/usr") / datadir).relative_to("/") / "licenses/hics-files"
        missing = [name for name in EXPECTED if not (base / name).is_file()]
        if missing:
            raise SystemExit(f"missing installed license files: {missing}")
        if (base / "LICENSE").read_bytes() != (source / "LICENSE").read_bytes():
            raise SystemExit("installed LICENSE differs from the source text")
        for relative, original in (
            ("fonts/GoogleSansFlex-LICENSE", "data/fonts/GoogleSansFlex-LICENSE"),
            ("vendor/suppaftp/LICENSE-APACHE", "vendor/suppaftp/LICENSE-APACHE"),
            ("vendor/xxhash-rust/LICENSE", "vendor/xxhash-rust/LICENSE"),
        ):
            if (base / relative).read_bytes() != (source / original).read_bytes():
                raise SystemExit(f"installed {relative} differs from {original}")
        text = (base / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
        fresh = Path(root) / "expected-notices.md"
        subprocess.run([sys.executable, "-B", str(source / "scripts/collect-notices.py"),
                        "--root", str(source), "--output", str(fresh)], check=True)
        if fresh.read_bytes() != (base / notices.name).read_bytes():
            raise SystemExit("installed notices differ from the current dependency graph")
        for marker in ("xxhash-rust", "BSL-1.0", "GPL-3.0-or-later", "GoogleSansFlex-LICENSE",
                       "hics-fm-app", "Rust packages"):
            if marker not in text:
                raise SystemExit(f"third-party notices do not mention {marker}")
    print("PASS license component installation")


if __name__ == "__main__":
    main(*sys.argv[1:])
