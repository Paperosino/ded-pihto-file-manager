#!/usr/bin/env python3
"""REQ-SEARCH-045/047. Exercise a warm index and the unindexed CLI independently."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

cli = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as work:
    home = Path(work)
    env = dict(os.environ, HOME=work, XDG_CACHE_HOME=str(home / "cache"),
               XDG_CONFIG_HOME=str(home / "config"), XDG_DATA_HOME=str(home / "data"),
               XDG_RUNTIME_DIR=str(home / "runtime"), XDG_STATE_HOME=str(home / "state"))
    cfg = home / "config/hics-fm/config.toml"
    cfg.parent.mkdir(parents=True)
    root = home / "documents"
    child = root / "nested"
    child.mkdir(parents=True)
    keep, hide = "public-needle.txt", "secret-needle.txt"
    (root / keep).write_text("public")
    (child / hide).write_text("private")

    def check(stage, names, *, warm=False):
        for walk in (False, True):
            argv = [cli, "--search", "needle", "--path", root, "--json"]
            if walk:
                argv.append("--walk")
            output = subprocess.run(argv, env=env, capture_output=True, timeout=30)
            # CLI reports a walk as partial even when all readable entries were visited.
            if output.returncode != int(walk):
                raise AssertionError(f"{stage} walk={walk} unexpected status {output.returncode}: {output.stderr!r} {output.stdout!r}")
            report = json.loads(output.stdout)
            actual = sorted(row["name"] for row in report["rows"])
            if (actual != sorted(names) or report["indexed"] != (not walk)
                    or report["errors"] or (warm and not walk and not report["reused"])):
                raise AssertionError(f"{stage} walk={walk} expected {names}, warm={warm}, got {report}")
        print("PASS", stage, "index + walk")

    check("baseline", [keep, hide])
    check("unchanged", [keep, hide], warm=True)
    patterns = root / ".ignore"
    patterns.write_text("**/secret-*.txt\n")
    check("add wildcard", [keep])
    patterns.write_text("public-*.txt\n")
    check("change wildcard", [hide])
    cfg.write_text("version=1\n[search]\nrespect_gitignore=false\n")
    check("disable optional patterns", [keep, hide])
    marker = child / ".hics-noindex"
    marker.symlink_to("missing")
    check("mandatory marker with optional patterns disabled", [keep])
    marker.unlink()
    cfg.write_text("version=1\n[search]\nrespect_gitignore=true\n")
    check("restore patterns", [hide])
    patterns.unlink()
    check("remove patterns", [keep, hide])
