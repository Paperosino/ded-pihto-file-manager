#!/usr/bin/env python3
"""Exercise seed retention in a disposable repository with a nested project."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def exercise(root):
    project = root / "hics-files"
    source = project / "qa/domain/src/properties.rs"
    corpus = project / "qa/domain/proptest-regressions/properties.txt"
    script = project / "scripts/check-domain.py"
    for path in (source, corpus, script):
        path.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(Path(__file__).with_name(script.name), script)
    source.write_text("// fixture\n")

    def git(*args):
        subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                        "-c", "commit.gpgsign=false", *args], cwd=root, check=True)

    def verify(expected=""):
        result = subprocess.run([sys.executable, "-B", script, "--staged"], cwd=project,
                                capture_output=True, text=True, check=False)
        if bool(result.returncode) != bool(expected) or expected not in result.stderr:
            raise RuntimeError(f"expected {expected!r}, got {result.returncode} {result.stderr}")

    git("init", "-q")
    git("add", ".")
    git("commit", "-qm", "base")
    verify()
    corpus.write_text("cc " + "a"*64 + " # synthetic fixture\n")
    verify("Uncommitted regression")
    git("add", ".")
    verify("Add an ordinary regression_")
    source.write_text("#[test]\nfn regression_aaaaaaaaaaaa() {}\n")
    verify("Add an ordinary regression_")
    git("add", ".")
    verify()
    git("commit", "-qm", "add regression")
    corpus.unlink()
    git("add", ".")
    verify("Removing or rewriting")
    print("PASS seed retention, untracked data, staged regression pairing, deletion")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory))
