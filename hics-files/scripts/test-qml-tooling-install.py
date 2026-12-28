"""Install only the tooling component to a fresh root and inspect the shipped files."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def main(cmake, build, datadir):
    if ".." in Path(datadir).parts:
        raise ValueError("unsafe staging data directory")
    with tempfile.TemporaryDirectory(dir=build) as root:
        subprocess.run([cmake, "--install", build, "--component", "QmlTooling",
                        "--prefix", "/usr"], env={**os.environ, "DESTDIR": root}, check=True)
        data = Path(root) / (Path("/usr") / datadir).relative_to("/")
        checker = Path(__file__).with_name("check-qml-type-inventory.py")
        subprocess.run([sys.executable, "-B", checker, "--strict", "--installed",
                        data / "hics-files/qml"], check=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
