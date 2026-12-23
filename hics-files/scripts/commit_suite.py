"""Replay trusted workspace history or portable core revisions on isolated hosted PR runners."""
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


def run(revs, execute=subprocess.run, *, core=False):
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
                args = (["cargo","+1.85.0",command,"--locked","-p","hics-fm-core"] if core else
                        ["cargo",command,"--locked","--offline","--workspace"])
                if command == "check":
                    args.append("--all-targets")
                execute(args,cwd=Path(tmp)/"hics-files",check=True,timeout=1800)
            print("PASS commit",sha,flush=True)


if __name__ == "__main__":
    require(os.environ.get("TMPDIR") and Path(os.environ["TMPDIR"]).is_dir(),
            "ENG-122","provide a disk-backed temporary directory")
    if sys.argv[1:2] == ["--pr-core"]:
        require(os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted" and
                os.environ.get("GITHUB_EVENT_NAME")=="pull_request",
                "ENG-122","PR replay requires an isolated hosted runner")
        base, head = sys.argv[2:]
        run(revisions(git("merge-base",base,head).strip(),head),core=True)
    else:
        run(revisions(*sys.argv[1:]))
