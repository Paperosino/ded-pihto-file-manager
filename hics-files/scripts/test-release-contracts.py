"""Release contract checks with deliberate negative controls."""
import contextlib
import io
import json
import subprocess as sp
from pathlib import Path
from release_contracts import (GOLD, MATRIX, REVIEW, chapter, check, compare, git,
                               platforms, require, review, validate_feature)


def rejects(function, *args):
    with contextlib.redirect_stdout(io.StringIO()):
        try:
            function(*args)
        except ValueError:
            return
    raise AssertionError(f"false success: {function.__name__}")


decision = json.loads(Path(REVIEW).read_text())
spec = str(chapter("29"))
paths = [spec, REVIEW, "docs/qa/defects/contract-floor.md"]
decision["scope"] = [spec]
review(paths, decision)
rejects(review, paths[:-1], decision)
rejects(review, paths, dict(decision, precedence="engineering"))
print("PASS ENG-001")
for key in decision["protected"]:
    rejects(review, paths, dict(decision, protected={**decision["protected"], key:"relax"}))
print("PASS ENG-002")
vision, qa = (chapter(n).read_text() for n in ("00","22"))
matrix = json.loads(MATRIX.read_text())
for old, new in (("Qt 6.9","Qt 6.10"), ("Linux 6.18","Linux 6.20")):
    require(platforms(vision.replace(old,new),qa) != matrix, "stale matrix accepted")
require(platforms(vision,qa) == matrix, "obsolete platform")
print("PASS TEST-125")
require(git("ls-files","--error-unmatch",str(GOLD)).strip()==str(GOLD), "untracked golden")
workflow = Path("../.github/workflows/files-contracts.yml").read_text()
predicate = workflow.split('--arg author "$AUTHOR" \'' , 1)[1].split("'",1)[0]
approval = dict(id=1, commit_id="new", user=dict(login="reviewer"),
                author_association="MEMBER", state="APPROVED")
for rows, expected in (([approval],0),([],1),([dict(approval,commit_id="old")],1),
                       ([dict(approval,user=dict(login="author"))],1),
                       ([dict(approval,author_association="NONE")],1),
                       ([approval,dict(approval,id=2,state="DISMISSED")],1)):
    result = sp.run(["jq","-e","--arg","head","new","--arg","author","author",predicate],
                    text=True,input=json.dumps([rows]),capture_output=True)
    require(result.returncode == expected, "review decision mismatch: "+result.stderr)
print("PASS TEST-023")
stable = GOLD.read_text()
rejects(compare,stable,stable+"pub fn hics_fm_api::leak()\n","addition")
rejects(compare,stable,"","deletion")
rejects(validate_feature,stable,stable+"pub mod hics_fm_api::unstable\npub fn hics_fm_api::leak()\n")
check()
print("PASS ENG-055")
print("PASS ENG-158")
print("PASS PLAN-006")
