#!/usr/bin/env python3
"""Configure a fresh CMake tree and install only the Licenses component."""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
BUILD = OUT / "build"
BUILD.mkdir()
subprocess.run(["cmake", "-S", str(ROOT), "-B", str(BUILD), "-G", "Ninja"],
               check=True, timeout=300)
subprocess.run([sys.executable, "-B", str(ROOT / "scripts/collect-notices.py"),
                "--root", str(ROOT), "--output", str(BUILD / "THIRD_PARTY_NOTICES.md")],
               check=True, timeout=300)
subprocess.run([sys.executable, "-B", str(ROOT / "scripts/test-license-install.py"),
                "cmake", str(BUILD), str(ROOT), "share"], check=True, timeout=300)
