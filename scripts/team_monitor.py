"""Observability for local waves. Never edit a discovered worktree or its index."""
import collections
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import time


def git(repo, *args):
    return subprocess.check_output(["git","--no-optional-locks","-c","core.fsmonitor=false",
                                    "-C",str(repo),*args],stderr=subprocess.PIPE,timeout=30)


def events(state):
    path=Path(state["dir"])/"dispatch.jsonl"
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line]


def record(state,kind,role="lead",**data):
    row=dict(kind=kind,role=role,time=time.time(),**data)
    with (Path(state["dir"])/"dispatch.jsonl").open("a") as out:
        print(json.dumps(row),file=out)


def receipt(state,role):
    """The final child action must have run on this branch and these exact bytes."""
    lane="candidate" if role=="audit" else role
    cwd=Path(state["dir"])/lane/"repo/hics-files"
    tip=state["tip"] if role=="audit" else state["submitted"].get(role,state["base"])
    activity=[r for r in events(state) if r["role"]==role and r["kind"] in
              ("dispatch","started","ended","submitted","denied")]
    if not activity or activity[-1]["kind"]!="ended":
        raise ValueError(f"{role}: no completed guarded DSH run; check stats and dispatch")
    last=activity[-1]
    if last["cwd"]!=str(cwd) or last["tip"]!=tip or last["reason"]!="completed":
        raise ValueError(f"{role}: wrong cwd, SHA or stop reason")
    task=next(t for t in state["plan"]["tasks"] if t["role"]==role)
    hashes={}
    for name in task["files"]:
        path=cwd/name
        if path.resolve()!=path:
            raise ValueError("unexpected symlink")
        if path.exists():
            with path.open("rb") as file:
                hashes[name]=hashlib.file_digest(file,"sha256").hexdigest()
        else:
            hashes[name]=None
    if last["hashes"]!=hashes:
        raise ValueError(f"{role}: bytes changed after child exit")
    return last


def compare(repo,tree,paths):
    """Byte and mode equivalence to HEAD is not proof of safe deletion."""
    matches=[]
    for rel in paths:
        if ".." in Path(rel).parts or Path(rel).is_absolute():
            raise ValueError("unexpected git status path")
        file=tree/rel
        entry=git(repo,"--literal-pathspecs","ls-tree","-z","HEAD","--",rel).split(b"\t")[0]
        if file.is_symlink() or file.resolve()!=file:
            continue
        if not file.exists():
            if not entry:
                matches.append(rel)
            continue
        if not file.is_file() or file.stat().st_size>64*1024**2:
            continue
        mode=b"100755" if file.stat().st_mode & 0o100 else b"100644"
        if entry.startswith(mode+b" blob ") and entry.split()[2]==git(tree,"hash-object","--no-filters","--",rel).strip():
            matches.append(rel)
    return matches


def inventory(repo,states):
    known={}
    for s in states:
        for lane in s["lanes"]:
            known[str(Path(s["dir"])/lane/"repo")]=(s,lane)
    found=[]
    listing=git(repo,"worktree","list","--porcelain","-z").decode(errors="surrogateescape")
    visited=set()
    for block in listing.strip("\0").split("\0\0"):
        data=dict(item.partition(" ")[::2] for item in block.split("\0"))
        path=data.get("worktree")
        if not path or path==str(repo):
            continue
        visited.add(path)
        tree=Path(path)
        branch=data.get("branch","").removeprefix("refs/heads/")
        managed=known.get(path)
        tagged=branch.startswith(("team-","feat/hics-")) or tree.name.startswith("team-") or tree.parent.name.startswith("hics-team-")
        kind="unregistered-team" if tagged else "other-worktree"
        if managed:
            s,lane=managed
            kind="parked" if s.get("parked") else "integrated" if s.get("integrated") else "active"
            if branch!="feat/hics-"+s["plan"]["wave"]+"-"+lane:
                kind="branch-mismatch"
        item=dict(path=path,branch=branch,head=data.get("HEAD"),kind=kind,registered=bool(managed))
        found.append(item)
        if not tagged and not managed:
            continue
        try:
            if tree.resolve()!=tree or not (tree/".git").is_file():
                raise ValueError("missing or redirected checkout")
            if git(tree,"rev-parse","--path-format=absolute","--git-common-dir")!=git(repo,"rev-parse","--path-format=absolute","--git-common-dir"):
                raise ValueError("different git repository")
            raw=git(tree,"status","--porcelain=v1","-z","--no-renames","--untracked-files=all")
            paths=[os.fsdecode(r[3:]) for r in raw.split(b"\0") if r]
            identical=compare(repo,tree,paths)
            fingerprint=hashlib.sha256(raw)
            for name in paths:
                file=tree/name
                if file.resolve()==file and file.is_file() and file.stat().st_size<=64*1024**2:
                    with file.open("rb") as stream:
                        fingerprint.update(hashlib.file_digest(stream,"sha256").digest())
            item.update(changes=len(paths),snapshot=fingerprint.hexdigest(),same_as_head=identical,different=sorted(set(paths)-set(identical)),
                        ahead=int(git(tree,"rev-list","--count",f"{git(repo,'rev-parse','HEAD').decode().strip()}..HEAD")),
                        ignored=bool(git(tree,"ls-files","--others","--ignored","--exclude-standard","--directory")))
        except (OSError,ValueError,subprocess.SubprocessError) as error:
            item["error"]=str(error)
    for missing in known.keys()-visited:
        found.append(dict(kind="missing",path=missing))
    return found


def alerts(rows):
    return [r for r in rows if r["kind"] in ("missing","branch-mismatch","unregistered-team")
            or "error" in r or (r["kind"]=="integrated" and
                               (r.get("changes") or r.get("ahead") or r.get("ignored")))]


def deliveries(repo, states):
    """Reconstruct receipts without reading working copies or changing Git."""
    rows, seen, gaps = [], {}, []
    for state in states:
        wave = state["plan"]["wave"]
        tasks = {item["role"]: item["ids"] for item in state["plan"]["tasks"]}
        history = events(state)
        submitted = {(e["role"], e["sha"]) for e in history if e["kind"] == "submitted"}
        for role, sha in state["submitted"].items():
            if (role, sha) not in submitted:
                gaps.append([wave, role, "missing submission receipt", sha])
                history.append(dict(kind="submitted", role=role, sha=sha))
        finished = {e.get("evidence") for e in history if e["kind"] == "verify"}
        for e in history:
            if e["kind"] == "verify-start" and e["evidence"] not in finished:
                gaps.append([wave, "interrupted verification", e["evidence"]])
            if e["kind"] != "submitted":
                continue
            role, sha = e["role"], e["sha"]
            key = f"{wave}/{role}/{sha}"
            tip = state.get("integrated")
            digest = e.get("patch")
            try:
                if not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}", sha):
                    raise ValueError("invalid revision")
                actual = patch_digest(repo, sha)
            except (ValueError, subprocess.CalledProcessError):
                gaps.append([key, "unavailable submission"])
                rows.append(dict(id=key, base=state["base"], source=sha, ids=tasks.get(role, []),
                                 patch=None, duplicate_of=None, target=tip,
                                 decision=state.get("review"), status="unresolved"))
                continue
            if digest and digest != actual:
                gaps.append([key, "changed submission digest"])
            digest = actual
            duplicate = seen.setdefault(digest, key)
            if (role, sha) not in state["submitted"].items():
                latest = state["submitted"].get(role)
                if not latest or not ancestor(repo, sha, latest):
                    gaps.append([key, "orphan submission"])
            linked = False
            if tip:
                if not ancestor(repo, sha, tip) or not ancestor(repo, tip, "HEAD"):
                    gaps.append([key, "missing from integrated history"])
                else:
                    linked = True
                if not state.get("review"):
                    gaps.append([key, "missing integration decision"])
            rows.append(dict(id=key, base=state["base"], source=sha, ids=tasks[role],
                             patch=digest, duplicate_of=None if duplicate == key else duplicate,
                             target=tip, decision=state.get("review") or state.get("parked"),
                             status="integrated" if linked else "unresolved" if tip else "parked" if state.get("parked") else "pending"))
        if state.get("verified"):
            evidence = state.get("evidence")
            if not evidence or not Path(evidence).is_dir():
                gaps.append([wave, "missing verification directory"])
            if state.get("verified") != state["tip"]:
                gaps.append([wave, "stale verification"])
        last_pass = next((e for e in reversed(history)
                          if e["kind"] == "verify" and e["passed"]), None)
        for event in history:
            if event["kind"] == "verify" and event["passed"]:
                sha = event.get("sha")
                if not sha or not event.get("evidence"):
                    gaps.append([wave, "legacy verification without binding"])
                elif event is last_pass and sha == state["tip"] and (state.get("verified") != sha or
                                             state.get("evidence") != event["evidence"]):
                    gaps.append([wave, "unregistered verification", event["evidence"]])
    return dict(deliveries=rows, gaps=gaps)


def patch_digest(repo, sha):
    # Stable across commits with different metadata. Never auto-merge a match.
    delta = git(repo, "diff", "--no-ext-diff", "--no-textconv", "--no-renames",
                "--binary", "--full-index", sha + "^", sha)
    return hashlib.sha256(delta).hexdigest()


def ancestor(repo, earlier, later):
    try:
        git(repo, "merge-base", "--is-ancestor", earlier, later)
    except subprocess.CalledProcessError as error:
        if error.returncode in (1, 128):
            return False
        raise
    return True


def stats(repo,state):
    rows=events(state)
    roles={}
    for task in state["plan"]["tasks"]:
        role=task["role"]
        items=[r for r in rows if r["role"]==role]
        roles[role]=dict(events=dict(collections.Counter(r["kind"] for r in items)),
                         calls=dict(collections.Counter(r["tool"] for r in items if r["kind"]=="allowed")),
                         observed_seconds=round(sum(r.get("seconds",0) for r in items if r["kind"]=="ended"),2),
                         last_event=max((r["time"] for r in items),default=None))
    since=state.get("started")
    end=state.get("finished",time.time())
    report=dict(wave=state["plan"]["wave"],base=state["base"],candidate=state["tip"],
                started=since,elapsed_seconds=round(end-since,2) if since else None,
                integrated=state.get("integrated"),parked=bool(state.get("parked")),roles=roles,
                counts=dict(collections.Counter(r["kind"] for r in rows)),
                verification_seconds=round(sum(r.get("seconds",0) for r in rows if r["kind"]=="verify"),2),
                planned_ids=sorted({key for t in state["plan"]["tasks"] for key in t["ids"]}))
    report["failed_verifications"]=sum(r["kind"]=="verify" and not r["passed"] for r in rows)
    report["verified"]=state.get("verified")
    report["audit_verdict"]=state.get("audit",{}).get("verdict")
    report["closed"]=bool(state.get("closed"))
    if state.get("integrated"):
        base,tip=state["base"],state["integrated"]
        changes=git(repo,"diff","--numstat",base,tip).splitlines()
        nums=[line.split(b"\t") for line in changes if not line.startswith(b"-")]
        report.update(files=len(changes),insertions=sum(int(n[0]) for n in nums),deletions=sum(int(n[1]) for n in nums))
    return report


def commit_check(repo):
    """Used by the local pre-commit hook in the checkout that owns its index."""
    common=Path(git(repo,"rev-parse","--path-format=absolute","--git-common-dir").decode().strip())
    active=common/"hics-team/active.json"
    state=json.loads(active.read_text()) if active.is_file() else {}
    branch=git(repo,"branch","--show-current").decode().strip()
    if state and not state.get("closed") and not state.get("integrated"):
        if repo==common.parent:
            raise ValueError("open team wave: collect/verify/integrate or park before committing on lead")
        for lane in state["lanes"]:
            if Path(state["dir"])/lane/"repo"!=repo:
                continue
            if branch!="feat/hics-"+state["plan"]["wave"]+"-"+lane:
                raise ValueError("wrong team branch")
            if lane=="candidate":
                return
            proof=receipt(state,lane)
            allowed={"hics-files/"+name for name in proof["hashes"]}
            staged=git(repo,"diff","--cached","--name-only","--no-renames","-z")
            for raw in staged.split(b"\0"):
                if not raw:
                    continue
                path=os.fsdecode(raw)
                if path not in allowed:
                    raise ValueError("unauthorized index path")
                expected=proof["hashes"][path.removeprefix("hics-files/")]
                blob=git(repo,"--literal-pathspecs","ls-files","-s","-z","--",path)
                if not blob or hashlib.sha256(git(repo,"show",":"+path)).hexdigest()!=expected:
                    raise ValueError("staged bytes differ from dispatcher evidence")
            return
    if repo!=common.parent and (branch.startswith(("feat/hics-","team-")) or repo.name.startswith("team-") or repo.parent.name.startswith("hics-team-")):
        raise ValueError("unregistered team worktree: stop and inspect agent_team.py inventory")


if __name__=="__main__":
    try:
        commit_check(Path(git(Path.cwd(),"rev-parse","--show-toplevel").decode().strip()))
    except (ValueError,OSError,KeyError,subprocess.SubprocessError) as error:
        raise SystemExit(f"team guard: {error}")
