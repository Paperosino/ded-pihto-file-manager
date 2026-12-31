"""Replay trusted workspace history or submitted revisions on isolated hosted PR runners."""
from pathlib import Path
import os
import subprocess
import sys
import tarfile
import tempfile
import time

from review_policy import ROOT, git, require


def revisions(base, head, *, pr=False):
    base, head = (git("rev-parse","--verify",ref+"^{commit}").strip() for ref in (base,head))
    common = git("merge-base", base, head).strip()
    require(pr or common == base, "ENG-122", "need ancestor as base")
    return git("rev-list", "--reverse", "--topo-order", base+".."+head).splitlines()


def fresh_member(member, destination):
    # Archive timestamps reflect commit time, possibly older than cached Cargo outputs.
    return tarfile.data_filter(member, destination).replace(mtime=None)


def run(revs, execute=subprocess.run, *, core=False, hosted=False):
    require(revs, "ENG-122", "empty commit range")
    started = time.monotonic()
    for sha in revs:
        before = time.monotonic()
        with tempfile.TemporaryDirectory(prefix="commit-") as tmp:
            print("Checking", sha, flush=True)
            with tempfile.TemporaryFile() as archive:
                roots = ["hics-files"]
                if git("ls-tree", "--name-only", sha, "--", "motion").strip() == "motion":
                    roots.append("motion")
                subprocess.run(["git","archive",sha,*roots],cwd=ROOT,stdout=archive,check=True)
                archive.seek(0)
                with tarfile.open(fileobj=archive) as source:
                    source.extractall(tmp,filter=fresh_member)
            for command in ("check","test"):
                args = (["cargo","+1.99.0",command,"--locked","-p","hics-fm-core"] if core else
                        ["cargo",command,"--locked","--workspace"])
                if not core and not hosted:
                    args.append("--offline")
                if command == "check":
                    args.append("--all-targets")
                execute(args,cwd=Path(tmp)/"hics-files",check=True,timeout=1800)
            print("PASS commit", sha, f"{time.monotonic()-before:.3f}s", flush=True)
    print(f"PASS replay {len(revs)} commits in {time.monotonic()-started:.3f}s", flush=True)


if __name__ == "__main__":
    require(os.environ.get("TMPDIR") and Path(os.environ["TMPDIR"]).is_dir(),
            "ENG-122","provide a disk-backed temporary directory")
    scratch = Path(os.environ["TMPDIR"]).resolve()
    kind = subprocess.check_output(["findmnt","-n","-o","FSTYPE","-T",scratch],text=True).strip()
    require(kind and kind not in {"tmpfs","ramfs"} and os.access(scratch,os.W_OK | os.X_OK),
            "ENG-122","need writable disk storage")
    tempfile.tempdir = str(scratch)  # Do not silently fall back to another filesystem.
    if sys.argv[1:2] in (["--pr-core"], ["--pr-workspace"]):
        require(os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted" and
                os.environ.get("GITHUB_EVENT_NAME")=="pull_request",
                "ENG-122","PR replay requires an isolated hosted runner")
        base, head = sys.argv[2:]
        # base..head excludes commits already on the target, including merged side branches.
        run(revisions(base, head, pr=True),
            core=sys.argv[1]=="--pr-core", hosted=True)
    else:
        run(revisions(*sys.argv[1:]))
