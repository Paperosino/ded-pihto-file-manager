"""E05. Use the Git executable only to create isolated fixtures."""
import json
import os
from pathlib import Path
import subprocess
import sys

plugin = Path(sys.argv[1]).resolve()
outer = Path(sys.argv[2]).resolve()
inner = outer / "nested"


def git(root, *args):
    subprocess.run(["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.org",
                    "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgSign=false", *args],
                   cwd=root, check=True, env={"PATH": "/usr/bin", "HOME": str(outer.parent),
                                            "GIT_CONFIG_NOSYSTEM": "1"})


def inspect(root, key=""):
    return json.loads(subprocess.check_output([plugin, root, key], env={"PATH": "/nonexistent"}, timeout=10))


for root, branch in ((outer, "outside"), (inner, "inside")):
    root.mkdir(exist_ok=True)
    git(root, "init", "-q", "-b", branch)
    assert inspect(root)["branch"] == branch
    (root / "tracked").write_text("original\n")
    (root / ".gitignore").write_text("build.log\n")
    git(root, "add", ".")
    git(root, "commit", "-qm", "base")

(inner / "tracked").write_text("indexed\n")
git(inner, "add", "tracked")
(inner / "tracked").write_text("working\n")
(inner / "new*.txt").write_text("new data\n")
(inner / "new2.txt").write_text("other data\n")
(inner / "build.log").write_text("ignored data")
sub = inner / "src"
sub.mkdir()
before = (inner / ".git/index").read_bytes()
assert inspect(outer)["branch"] == "outside"
status = inspect(sub)
assert status["branch"] == "inside" and Path(status["root"]) == inner
rows = {r["name"]: r for r in status["rows"]}
assert rows["tracked"]["kind"] == "modified" and rows["new*.txt"]["kind"] == "new"
assert rows["build.log"]["kind"] == "ignored" and not rows["build.log"]["preview"]
assert inspect(inner, rows["build.log"]["key"])["error"] == "stale"
diff = inspect(sub, rows["tracked"]["key"])
assert "+indexed" in diff["staged"] and "+working" in diff["working"]
added = inspect(inner, rows["new*.txt"]["key"])["working"]
assert "+new data" in added and "other data" not in added
assert before == (inner / ".git/index").read_bytes()
assert inspect(outer.parent)["error"] == "missing"
print("PASS E05 nested, unborn, no Git CLI, status, ignored, literal path, staged and unstaged, index unchanged")
