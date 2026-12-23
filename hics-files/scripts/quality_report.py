"""Generate nightly evidence and compare two revision-bound coverage reports."""
import argparse
import datetime as dt
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

from quality_coverage import CORE, ROOT, complete, compare, exclusions, measure, mutants, summary
from quality_health import first_attempt
from review_policy import git, require


def read_block(text):
    blocks = re.findall(r"(?ms)^\x60{3}hics-coverage[ \t]*\n(.*?)^\x60{3}[ \t]*$", text.replace("\r",""))
    require(len(blocks)==1, "TEST-154","provide one hics-coverage JSON block")
    return json.loads(blocks[0])


def verify_pair(body, base, head, release=False, version=(0,1,0)):
    block = read_block(body)
    current, previous = block["current"], block["previous"]
    require(current["commit"]==head and previous["commit"]==base, "TEST-154","coverage revision mismatch")
    if not base:
        require(release and not previous["metrics"],"TEST-150","unexpected initial release")
        previous = current
    complete(current["metrics"])
    compare(current["metrics"],previous["metrics"],release,block.get("reason",""),version)
    mutation = current["mutation"]
    require(all(type(mutation[k]) is int and mutation[k]>=0 for k in ("caught","missed","timeout","unviable"))
            and mutation["caught"]+mutation["missed"]>0, "TEST-155","missing mutation counts")
    publish(summary(current["metrics"],mutation))
    require(mutation["timeout"]==0,"TEST-155","unresolved timeouts")


def publish(text):
    print(text)
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"],"a") as out:
            out.write(text)


def run(out):
    first_attempt(os.environ)
    exclusions((ROOT/"docs/qa/coverage-exclusions.md").read_text())
    sha = git("rev-parse","HEAD").strip()
    require(not git("status","--porcelain","--","hics-files/crates","hics-files/Cargo.lock","hics-files/Cargo.toml"),
            "TEST-151","commit the candidate first")
    metrics = measure(out)
    # A full pass over 28 daily partitions. Always execute the unmodified baseline.
    index = dt.date.today().toordinal()%28
    args = ["cargo","mutants","-p",CORE,"--shard",f"{index}/28","--no-shuffle",
            "-C=--locked","-C=--offline","-j1","-o",str(out)]
    job = subprocess.run(args,cwd=ROOT,env=dict(os.environ,CARGO_TARGET_DIR=os.environ["QUALITY_TARGET"]+"-mutants"))
    result = mutants(out/"mutants.out/outcomes.json")
    require(git("rev-parse","HEAD").strip()==sha,"TEST-151","candidate changed")
    report = dict(commit=sha, metrics=metrics, mutation=result, shard=f"{index}/28")
    (out/"quality.json").write_text(json.dumps(report,indent=2)+"\n")
    text = f"Source {sha}, mutation shard {index}/28\n"+summary(metrics,result)
    (out/"quality.md").write_text(text)
    publish(text)
    require(job.returncode in (0,2) and not result["timeout"],"TEST-029","incomplete execution")


def previous_release(version):
    tags = {}
    for tag in git("tag","--list").splitlines():
        match = re.fullmatch(r"(?:hics-files-)?v?(\d+)\.(\d+)\.(\d+)",tag)
        if match:
            number = tuple(map(int,match.groups()))
            if number < version:
                sha = git("rev-parse",tag+"^{commit}").strip()
                require(tags.setdefault(number,sha)==sha,"TEST-150","conflicting release tags")
    return tags[max(tags)] if tags else ""


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--release")
    parser.add_argument("--output",type=Path)
    args=parser.parse_args()
    if args.release:
        require(re.fullmatch("[0-9a-f]{40}",args.release),"TEST-150","invalid candidate")
        manifest = tomllib.loads(git("show",args.release+":hics-files/Cargo.toml"))
        version = tuple(map(int,manifest["workspace"]["package"]["version"].split(".")))
        verify_pair(sys.stdin.read(),previous_release(version),args.release,True,version)
    elif args.output:
        run(args.output.resolve())
    else:
        pr = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["pull_request"]
        verify_pair(pr["body"],pr["base"]["sha"],pr["head"]["sha"])
