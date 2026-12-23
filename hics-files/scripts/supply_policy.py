"""Offline dependency and branch invariants. Lock replay runs only in an isolated CI checkout."""
import datetime as dt
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

from review_policy import ROOT, check_branch, git, require

FILES = ROOT/"hics-files"


def branches(refs, today):
    require("main" in refs, "ENG-117","main missing")
    for branch, start in refs.items():
        if branch == "main" or re.fullmatch(r"release/(0|[1-9]\d*)\.(0|[1-9]\d*)",branch):
            continue
        require(not branch.startswith("release/"),"ENG-117","invalid release branch")
        check_branch(branch)
        age = (today-start).days
        require(0 <= age <= 7 and sum((start+dt.timedelta(days=i)).weekday()<5
                                     for i in range(age)) <= 3,"ENG-117","stale branch "+branch)


def inventory():
    refs = {}
    for branch in git("for-each-ref","--format=%(refname:strip=3)","refs/remotes/origin/").splitlines():
        if branch == "HEAD":
            continue
        ref = "refs/remotes/origin/"+branch
        stamps = git("log","--format=%ct","refs/remotes/origin/main.."+ref).splitlines()
        stamp = min(map(int,stamps)) if stamps else int(git("log","-1","--format=%ct",ref))
        refs[branch] = dt.datetime.fromtimestamp(stamp,dt.timezone.utc).date()
    branches(refs,dt.datetime.now(dt.timezone.utc).date())


def ranges(table):
    for group in ("dependencies","dev-dependencies","build-dependencies"):
        for name,value in table.get(group,{}).items():
            if isinstance(value,dict):
                if value.get("workspace") is True:
                    continue
                value = value.get("version","")
            require(re.fullmatch(r"[~^]?\d+\.\d+(?:\.\d+)?",value),
                    "ENG-144","expected compatible range for "+name)
    for target in table.get("target",{}).values():
        ranges(target)


def duplicates(lock, bans):
    versions = {}
    for p in lock["package"]:
        versions.setdefault(p["name"],set()).add(p["version"])
    require(bans["multiple-versions"]=="deny" and bans["wildcards"]=="deny"
            and not bans.get("skip-tree"),"ENG-143","open-ended duplicate policy")
    for row in bans["skip"]:
        name,version = row["crate"].split("@")
        require(version in versions.get(name,()) and len(versions[name])>1
                and len(row["reason"].strip())>=30,"ENG-143","stale or unexplained exception "+name)
        versions[name].remove(version)
    for name,left in versions.items():
        require(len(left)==1,"ENG-143","unreviewed duplicate "+name)


def contracts():
    root = tomllib.loads((FILES/"Cargo.toml").read_text())["workspace"]
    ranges(root)
    require(root["lints"]["rust"]["async_fn_in_trait"]=="deny","ENG-063","trait lint missing")
    for member in root["members"]:
        manifest = tomllib.loads((FILES/member/"Cargo.toml").read_text())
        ranges(manifest)
        require(manifest["lints"]["workspace"] is True,"ENG-063",member)
    policy = tomllib.loads((FILES/"deny.toml").read_text())
    duplicates(tomllib.loads((FILES/"Cargo.lock").read_text()),policy["bans"])
    require(policy["advisories"]["ignore"]==[],"ENG-149","no unreviewed exclusions")
    require(policy["licenses"]["allow"] and policy["sources"]["unknown-git"]=="deny"
            and policy["sources"]["unknown-registry"]=="deny","SEC-120","incomplete deny policy")


def replay(folder, original, proposed, body, execute=subprocess.run):
    if original==proposed:
        return
    commands = re.findall(r"^cargo update(?: -p ([\w-]+(?:@[\w.+-]+)?)(?: --precise ([\w.+-]+))?)?$",
                          body.replace("\r",""),re.M)
    require(1 <= len(commands) <= 32,"ENG-151","list exact cargo update commands in PR")
    lock = folder/"Cargo.lock"
    require(lock.is_file() and not lock.is_symlink() and lock.read_bytes()==proposed,
            "ENG-151","candidate checkout mismatch")
    lock.write_bytes(original)
    try:
        for name,version in commands:
            args = ["cargo","update"]
            if name:
                args.extend(["-p",name])
            if version:
                args.extend(["--precise",version])
            execute(args,cwd=folder,check=True,timeout=240)
        require(lock.read_bytes()==proposed,"ENG-151","cargo update does not reproduce proposed lock")
    finally:
        lock.write_bytes(proposed)


if __name__=="__main__":
    contracts()
    if sys.argv[1:]==["--branches"]:
        inventory()
    elif sys.argv[1:]==["--replay"]:
        pr = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["pull_request"]
        require(os.environ.get("GITHUB_ACTIONS")=="true" and git("rev-parse","HEAD").strip()==pr["head"]["sha"],
                "ENG-151","only replay on isolated PR checkout")
        def read(side):
            return subprocess.check_output(["git","show",pr[side]["sha"]+":hics-files/Cargo.lock"],cwd=ROOT)
        replay(FILES,read("base"),read("head"),pr["body"] or "")
