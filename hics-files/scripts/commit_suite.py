"""Replay trusted commits on the dedicated Linux runner, without changing its checkout."""
from pathlib import Path
import os
import subprocess
import sys
import tarfile
import tempfile

from review_policy import ROOT, git, require


def revisions(base, head):
    base, head = (git("rev-parse","--verify",ref+"^{commit}").strip() for ref in (base,head))
    first = git("merge-base", base, head).strip()
    require(first == base, "ENG-122", "need ancestor as base")
    return git("rev-list", "--reverse", "--topo-order", base+".."+head).splitlines()


def run(revs, execute=subprocess.run):
    require(revs, "ENG-122", "empty commit range")
    for sha in revs:
        with tempfile.TemporaryDirectory(prefix="commit-") as tmp:
            print("Checking", sha, flush=True)
            with tempfile.TemporaryFile() as archive:
                subprocess.run(["git","archive",sha,"hics-files"],cwd=ROOT,stdout=archive,check=True)
                archive.seek(0)
                with tarfile.open(fileobj=archive) as source:
                    source.extractall(tmp,filter="data")
            for command in ("check","test"):
                args = ["cargo",command,"--locked","--offline","--workspace"]
                if command == "check":
                    args.append("--all-targets")
                execute(args,cwd=Path(tmp)/"hics-files",check=True,timeout=1800)
            print("PASS commit",sha,flush=True)


if __name__ == "__main__":
    require(os.environ.get("TMPDIR") and Path(os.environ["TMPDIR"]).is_dir(),
            "ENG-122","provide a disk-backed temporary directory")
    run(revisions(*sys.argv[1:]))
