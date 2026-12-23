"""Validate a frozen HICS release against Git history and the reviewed API inventory."""
import argparse
import datetime
import json
from pathlib import Path
import re
import subprocess
import tomllib
import sys

from check_deprecation import parse, number, unique

ROOT = Path(__file__).resolve().parents[1]
NUM = r"(?:0|[1-9][0-9]*)"
VERSION = rf"{NUM}\.{NUM}\.{NUM}"
TAG = re.compile(rf"(?:hics-files-)?v?({VERSION})")
PUBLIC = {"core", "vfs", "ops", "meta", "index", "config", "trash", "api", "search", "storage"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def protect(ref, old, new):
    # Also protect freeze markers and the legacy two-component version tags.
    if re.fullmatch(rf"refs/tags/(?:freeze/|(?:hics-files-)?v?){NUM}\.{NUM}(?:\.{NUM})?", ref):
        require(not old.strip("0") or old == new, "published tag is immutable")


def notes(text, version, subjects):
    problems = []
    sections = parse(text, problems)
    require(not problems and list(sections)[-1:] == [version], "release heading/order")
    section = text.split("## " + version + "\n")[-1].split("\n## ")[0]
    lines = section.strip().splitlines()
    require(lines and re.fullmatch(r"Released: \d{4}-\d{2}-\d{2}", lines[0]), "release date")
    datetime.date.fromisoformat(lines[0][10:])
    kind = None
    entries = set()
    for line in lines[1:]:
        if not line.strip():
            continue
        if line.startswith("### "):
            kind = line[4:]
            require(kind in {"Added","Changed","Deprecated","Removed","Fixed","Security"}, "section")
            continue
        match = re.fullmatch(r"- (.+?) \[#([1-9][0-9]*)\]\(https://[^\s()]+/issues/\2\)", line)
        require(kind and match, "issue link")
        body = match[1]
        require(re.search(r"[A-Za-z]{3,}",body) and not re.search("[А-Яа-яЁё]",body), "English notes")
        require(body.casefold().rstrip(".") not in subjects, "copied subject")
        entries.add(kind)
    require(entries, "empty notes")
    return entries


def workspace(root):
    data = json.loads(subprocess.check_output(
        ["cargo","metadata","--no-deps","--offline","--locked","--format-version","1"], cwd=root))
    version = tomllib.loads((root/"Cargo.toml").read_text())["workspace"]["package"]["version"]
    require(re.fullmatch(VERSION, version), "stable workspace version")
    found = set()
    for pkg in data["packages"]:
        name = pkg["name"].removeprefix("hics-fm-")
        if name in PUBLIC:
            require(pkg["version"] == version, "version drift: " + name)
            found.add(name)
    require({"core","vfs","ops","meta","api","search","storage"} <= found, "incomplete workspace")
    return version


def provenance(root,series,candidate,main):
    def git(*args):
        return subprocess.check_output(["git","-C",root,*args],text=True).rstrip("\n")

    freeze = git("rev-parse","refs/tags/freeze/"+series+"^{commit}")
    require(git("merge-base",main,freeze)==freeze and git("merge-base",candidate,freeze)==freeze,
            "freeze must belong to main and release")
    def patch(rev):
        require(len(git("rev-list","--parents","-1",rev).split())==2,"merge or root commit")
        return subprocess.check_output(["git","-C",root,"diff","--binary","--no-ext-diff",
            "--no-textconv",rev+"^",rev])

    for commit in git("rev-list",freeze+".."+candidate).splitlines():
        subject = git("show","-s","--format=%s",commit)
        require(re.match(r"^(fix|perf|docs)(\([^)]+\))?: ",subject),"forbidden release commit")
        picks = re.findall(r"^\(cherry picked from commit ([a-f0-9]{40})\)$",
                           git("show","-s","--format=%B",commit),re.M)
        require(len(picks)==1 and git("merge-base",main,picks[0])==picks[0],"missing main provenance")
        require(subject==git("show","-s","--format=%s",picks[0]) and patch(commit)==patch(picks[0]),
                "changed cherry-pick")


def gate(root, branch, candidate, main):
    def git(*args):
        return subprocess.check_output(["git","-C",root,*args],text=True).rstrip("\n")

    prefix = git("rev-parse","--show-prefix")
    def read(rev,path):
        return git("show",f"{rev}:{prefix}{path}")

    def version(rev):
        value = tomllib.loads(read(rev,"Cargo.toml"))["workspace"]["package"]["version"]
        require(re.fullmatch(VERSION,value), "invalid SemVer")
        return value

    def inventory(rev):
        report = json.loads(read(rev,"docs/release-contract.json"),object_pairs_hook=unique)
        require(report["version"] == version(rev), "wrong report version")
        for key in ("public_api_diff","english_review","change_review"):
            require(re.fullmatch(r"https://[^/\s]+/\S+",report[key]), key)
        surface = report["contracts"]
        require(isinstance(surface,dict) and {"config","plugins","api"} <= surface.keys()
                and all(isinstance(v,str) and v.strip() for v in surface.values()),"missing contracts")
        return report

    require(git("rev-parse","--is-shallow-repository")=="false","full history required")
    require(re.fullmatch(r"[a-f0-9]{40}",candidate) and re.fullmatch(r"[a-f0-9]{40}",main),"exact SHA")
    v = version(candidate)
    series = v.rsplit(".",1)[0]
    require(branch == "release/"+series,"wrong release branch")
    require(git("rev-parse","refs/remotes/origin/"+branch)==candidate,"branch moved")
    provenance(root,series,candidate,main)
    tags = {}
    for tag in git("tag","--list").splitlines():
        match = TAG.fullmatch(tag)
        if re.fullmatch(rf"(?:hics-files-)?v?{NUM}\.{NUM}",tag):
            raise ValueError("legacy tag requires explicit migration")
        if match:
            n = number(match[1])
            require(n not in tags and n < number(v),"duplicate or non-increasing version")
            tags[n] = "refs/tags/"+tag
    previous = tags[max(tags)] if tags else None
    span = previous+".."+candidate if previous else candidate
    subjects = git("log","--format=%s",span).splitlines()
    plain = {re.sub(r"^[a-z]+(?:\([^)]+\))?!?: ","",s).casefold().rstrip(".") for s in subjects}
    entries = notes(read(candidate,"CHANGELOG.md")+"\n",v,plain|{s.casefold() for s in subjects})
    report = inventory(candidate)
    if not previous:
        require(number(v) in ((0,1,0),(1,0,0)), "invalid first release")
    if previous:
        if number(v)[:2]==max(tags)[:2]:
            require(git("merge-base",previous,candidate)==git("rev-parse",previous+"^{commit}"),
                    "hotfix lost previous release")
        old = inventory(previous)
        require(number(old["version"])==max(tags),"tag version mismatch")
        for review in ("public_api_diff","english_review","change_review"):
            require(report[review]!=old[review], "stale review")
        before, after = old["contracts"], report["contracts"]
        breaking = (any(after.get(k)!=value for k,value in before.items()) or "Removed" in entries
                    or any(re.match(r"^[a-z]+(?:\([^)]+\))?!:",s) for s in subjects)
                    or "BREAKING CHANGE:" in git("log","--format=%B",span))
        feature = (bool(entries & {"Added","Deprecated","Changed"}) or before.keys()!=after.keys()
                   or any(re.match(r"^feat(?:\([^)]+\))?:",s) for s in subjects))
        a,b,c = max(tags)
        expected = (a+1,0,0) if breaking else (a,b+1,0) if feature else (a,b,c+1)
        require(number(v)==expected,"wrong version increment")
        if breaking:
            require(git("ls-tree",candidate,"--","docs/migrations/"+v+".md"),"missing migration guide")
            guide = read(candidate,"docs/migrations/"+v+".md")
            require(all(x in guide for x in ("## Before\n","## After\n","## Migration\n"))
                    and len(guide.strip())>=120,"missing migration instructions")
        elif not feature:
            require(entries <= {"Fixed","Security"} and all(
                re.match(r"^(fix|perf|docs)(\([^)]+\))?: ",s) for s in subjects),"hotfix scope")
            require(read(previous,"Cargo.lock")==read(candidate,"Cargo.lock") or
                    lock_graph(read(previous,"Cargo.lock"))==lock_graph(read(candidate,"Cargo.lock")),
                    "hotfix dependencies")
            for rev in (candidate,previous):
                manifests = git("ls-tree","-r","--name-only",rev,"--","crates").splitlines()
                dependencies = {}
                for path in ["Cargo.toml"]+[f for f in manifests if f.endswith("/Cargo.toml")]:
                    doc = tomllib.loads(read(rev,path))
                    doc.get("workspace",{}).get("package",{}).pop("version",None)
                    dependencies[path]=doc
                if rev==candidate:
                    proposed = dependencies
                else:
                    require(proposed==dependencies,"hotfix manifest change")
    return v


def lock_graph(text):
    return [(p["name"],p.get("source"),p.get("dependencies",[]),
             p["version"] if "source" in p else None) for p in tomllib.loads(text)["package"]]


if __name__=="__main__":
    if sys.argv[1:] == ["--pre-push"]:
        for line in sys.stdin:
            _,new,ref,old = line.split()
            try:
                protect(ref,old,new)
                if ref == "refs/heads/main" and old.strip("0") and old != new:
                    from integration_policy import linear
                    linear(old,new)
                if ref.startswith("refs/heads/release/") and new.strip("0"):
                    series = ref.removeprefix("refs/heads/release/")
                    require(re.fullmatch(rf"{NUM}\.{NUM}", series), "invalid release series")
                    main = subprocess.check_output(
                        ["git","rev-parse","--verify","refs/remotes/origin/main"],text=True).strip()
                    provenance(Path.cwd(),series,new,main)
            except ValueError as exc:
                sys.exit(f"{ref}: {exc}. Publish a corrective version instead.")
        sys.exit(0)
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("branch")
    parser.add_argument("candidate")
    parser.add_argument("main")
    args=parser.parse_args()
    print("Validated release",gate(ROOT,args.branch,args.candidate,args.main))
