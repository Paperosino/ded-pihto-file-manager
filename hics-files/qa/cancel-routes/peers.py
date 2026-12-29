"""Build the integration client's storage example before exercising both private peers."""
from pathlib import Path
import subprocess
import sys


def main(debug, out):
    subprocess.run(["cargo", "build", "--locked", "--offline", "-p", "hics-fm-storage",
                    "--example", "cancel_routes", "--target-dir", debug.parent], check=True)
    client = debug / "examples/cancel_routes"
    for mode in ("udisks", "multipart"):
        subprocess.run([sys.executable, "-B", Path(__file__).with_name("run.py"),
                        mode, client, out / mode], check=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
