"""Use an independent repository and real commits without any network publication."""
import contextlib
import datetime as dt
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

import integration_policy as policy
import review_policy

NOW = dt.datetime.fromisoformat("2026-12-21T11:00:00+00:00")
URL = "https://ci.fixture.test/reports/"
FILE = "hics-files/crates/hics-fm-core/tests/contract.py"
MANIFEST = "hics-files/Cargo.toml"


def reject(code, fn, *args):
    try:
        fn(*args)
    except ValueError as exc:
        if code in str(exc):
            return
        raise
    raise AssertionError("incorrectly accepted "+code)


def review(pr, name, number=1, state="APPROVED"):
    digest = hashlib.sha256(pr["body"].encode()).hexdigest()
    return dict(user=dict(login=name,type="User"), id=number, state=state,
                commit_id=pr["head"]["sha"], author_association="MEMBER",
                submitted_at=NOW.isoformat(), body="HICS-Review: "+digest)


def checks(pr):
    alice,bob = review(pr,"alice"),review(pr,"bob",2)
    def run(items, core=False, unsafe=False, events=()):
        policy.approvals(pr,items,events,{"bob"},core,unsafe,NOW)
    run([alice])
    run([alice,bob],True,True)
    reject("ENG-130",run,[alice,alice],True)
    reject("ENG-130",run,[alice,review(pr,"charlie")],False,True)
    print("PASS ENG-130")
    for reviews in ([],[review(pr,"AUTHOR")],[alice | dict(commit_id="a"*40)],
                    [alice | dict(body="unsigned")],[alice,review(pr,"alice",3,"DISMISSED")],
                    [alice,review(pr,"bob",3,"CHANGES_REQUESTED")]):
        reject("ENG-131",run,reviews)
    print("PASS ENG-131")
    invite = dict(event="review_requested",requested_reviewer=dict(login="carol"),
                  created_at="2026-12-18T10:00:00+00:00")
    if policy.due(dt.datetime.fromisoformat(invite["created_at"])) != NOW-dt.timedelta(hours=1):
        raise AssertionError("Friday deadline")
    with contextlib.redirect_stdout(io.StringIO()) as log:
        reject("ENG-132",run,[alice],False,False,[invite])
        remove = invite | dict(event="review_request_removed")
        reject("ENG-132",run,[alice],False,False,[invite,remove])
        run([alice],False,False,[invite,remove,invite | dict(requested_reviewer=dict(login="alice"))])
    if "review response" not in log.getvalue():
        raise AssertionError("missing response metric")
    print("PASS ENG-132")


def deps():
    row = dict(purpose="Decode the archive format", maintenance="Maintainer releases monthly",
               alternative="Local implementation requires a complete codec", local_solution=False,
               unsafe_review="Audited module boundary", size_bytes=1048576, unsafe_before=0,
               unsafe_after=1, reverse_deps=10000, major=0, license="MIT", geiger=URL+"geiger",
               build_delta_pct=5, last_commit="2025-12-21", msrv="1.99", duplicates=False,
               deny=URL+"deny", bloat=URL+"bloat", build=URL+"build", source=URL+"source")
    policy.dependency(row,NOW.date())
    policy.dependency(row | {"msrv": "1.99.0"}, NOW.date())
    for bad in (dict(size_bytes=1048577),dict(build_delta_pct=5.1),dict(last_commit="2025-12-20"),
                dict(reverse_deps=9999),dict(msrv="1.99.1"),dict(duplicates=True),dict(local_solution=True)):
        reject("ENG-142",policy.dependency,row | bad,NOW.date())
    print("PASS ENG-142")
    for field in ("purpose","maintenance","unsafe_review","license","size_bytes","geiger","unsafe_after"):
        reject("SEC-124",policy.dependency,{k:v for k,v in row.items() if k != field},NOW.date())
    print("PASS SEC-124")


def history(root):
    def git(*args):
        return policy.git(*args).strip()

    def commit(title):
        git("add","--all")
        git("commit","-qm",title)
        return git("rev-parse","HEAD")

    git("init","-q","-b","main")
    git("config","user.name","Fixture")
    git("config","user.email","fixture@invalid.test")
    git("config","commit.gpgsign","false")
    git("config","core.hooksPath",str(root/"no-hooks"))
    test = root/FILE
    test.parent.mkdir(parents=True)
    (root/MANIFEST).write_text("[workspace.dependencies]\n")
    src = test.with_name("counter.py")
    src.write_text("count = 0\n")
    base = commit("test(ci): create fixture")
    git("tag","freeze/1.0")
    test.write_text("from counter import count\nassert count == 1, 'count_matches'\n")
    red = subprocess.run([sys.executable,"-B",test],capture_output=True)
    if red.returncode != 1 or b"AssertionError: count_matches" not in red.stderr:
        raise AssertionError("red proof")
    src.write_text("count = 1\n")
    subprocess.run([sys.executable,"-B",test],check=True)
    head = commit("fix(core): return correct count")
    reasons = {FILE:"Assert the correct count",str(src.relative_to(root)):"Return the correct count"}
    policy.inspect_commit(head,reasons)
    reject("ENG-125",policy.inspect_commit,head,{FILE:"Only describes the test"})
    src.write_text("count  =  1\n")
    whitespace = commit("fix(core): preserve count")
    reject("ENG-125",policy.inspect_commit,whitespace,{str(src.relative_to(root)):"Formatting only"})
    print("PASS ENG-125")
    test.write_text("# process\n")
    process = commit("fix(core): fixing bug")
    reject("ENG-123",policy.inspect_commit,process,{FILE:"Changes the test name"})
    print("PASS ENG-123")
    card = dict(base=base, head=head, before="assertion-failed", after="passed", red=URL+"red",
                green=URL+"green", file=FILE, test="count_matches")
    body = "\n".join(["\x60\x60\x60hics-task",f'commit="{head}"',f'[scope_by_commit."{head}"]',
                      *(f'"{k}"="{v}"' for k,v in reasons.items()),"[regression]",
                      *(f'{k}="{v}"' for k,v in card.items()),"\x60\x60\x60"])
    pr = dict(base=dict(ref="main",sha=base),head=dict(sha=head),user=dict(login="author"),body=body)
    checks(pr)
    policy.candidate(pr,[review(pr,"alice"),review(pr,"bob",2)],[],set(),NOW)
    # Exercise paginated reviews, PR head fetch and the live revision check.
    git("remote","add","origin",str(root))
    git("update-ref","refs/pull/42/head",head)
    event = root/"event.json"
    pr.update(number=42,state="open")
    event.write_text(json.dumps(dict(pull_request=pr)))
    command = subprocess.check_output

    def pages(argv,**kwargs):
        if argv[0] != "gh":
            return command(argv,**kwargs)
        if argv[2:4] != ["--paginate","--slurp"]:
            raise AssertionError("pagination lost")
        if "reviews?" in argv[-1]:
            return json.dumps([[review(pr,"alice")],[review(pr,"bob",2)]])
        if "events?" in argv[-1]:
            return "[[]]"
        return json.dumps([pr])

    with contextlib.chdir(root), patch.dict(os.environ,GITHUB_EVENT_PATH=str(event),GITHUB_REPOSITORY="fixture/files"), \
            patch.object(subprocess,"check_output",pages):
        policy.main()
        event.write_text(json.dumps(dict(pull_request=pr | dict(head=dict(sha=base)))))
        reject("ENG-120",policy.main)
    event.unlink()
    for bad in (dict(base=head),dict(before="compile-error"),dict(test="ghost"),dict(red=card["green"])):
        reject("ENG-128",policy.red_green,dict(regression=card|bad),base,head,{FILE})
    print("PASS ENG-128")
    git("switch","-qc","release/1.0",base)
    git("cherry-pick","-x",head)
    policy.provenance(root,"1.0","HEAD","main")
    (root/MANIFEST).write_text('[workspace.dependencies]\ncodec = { package="zlib",version="1" }\n')
    orphan = commit("fix(core): introduce unmerged change")
    reject("missing main provenance",policy.provenance,root,"1.0",orphan,"main")
    print("PASS ENG-187")
    if policy.dependencies(orphan)-policy.dependencies(base) != {MANIFEST+":dependencies:zlib"}:
        raise AssertionError("renamed dependency")
    reject("ENG-120",policy.linear,head,orphan)
    git("merge","-s","ours","--no-ff","-m","merge","main")
    reject("ENG-120",policy.linear,head,git("rev-parse","HEAD"))
    print("PASS ENG-120")


if __name__ == "__main__":
    deps()
    with tempfile.TemporaryDirectory() as tmp, patch.object(review_policy,"ROOT",Path(tmp)):
        history(Path(tmp))
