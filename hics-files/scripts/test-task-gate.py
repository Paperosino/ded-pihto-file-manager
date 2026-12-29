"""Mutation tests for the ten board and milestone requirements."""
import copy
import datetime as dt
import json
import os
from pathlib import Path
import tempfile
from unittest.mock import patch

import task_gate as gate

TODAY = dt.date(2026, 12, 23)
STAMP = "2026-12-22T00:00:00Z"
URL = "https://ci.fixture.test/reports/"
REQ = "REQ-META-102"


def body(text):
    return "\x60\x60\x60hics-task\n"+text+"\n\x60\x60\x60"


def issue(tags, text):
    return dict(state="open", labels=[dict(name=t) for t in tags], assignees=[dict(login="qa")],
                milestone=dict(title="M5"), body=body(text), created_at=STAMP)


plan = '''[ready]
requirement="REQ-META-102"
scenario="Пользователь проверяет тип файла"
acceptance="Верное распознавание 15 сигнатур"
scope="crates/hics-fm-backend-local/src/mime.rs"
budgets="10000 имён менее чем за 20 мс"
days=2'''
debt = '''[debt]
budget=true
due=2026-12-30'''
issues = {1: issue([], plan), 2: issue(["debt", "perf-debt", "P1"], debt),
          3: issue(["debt", "waiver", "P2"], debt.replace("true", "false")+'\nitem="demo"')}
data = dict(task=1, current=5, delivery="complete", data_loss=False, risk_review=URL+"risk",
            new_coverage=75, semantics_preserved=True,
            semantics={key: URL+key for key in ["holes","xattr","acl","order"]},
            done={key: URL+key for key in gate.DONE})
records = gate.debts(issues, TODAY)
stage = dict(demo=URL+"demo", clean_machine=True, minutes=5, tests=URL+"tests",
             previous_pass=True, coverage=70, debt=[2,3], table=URL+"bench",
             benchmarks=[dict(metric="frame time", limit=100, actual=115)])
paths = {"hics-files/docs/spec/08-metadata.md"}


def reject(code, fn, *args):
    try:
        fn(*args)
    except ValueError as exc:
        if not str(exc).startswith(code+":"):
            raise
        return
    raise AssertionError(f"{code}: invalid candidate accepted")


def check():
    gate.markers(["// TODO(#1)", "# FIXME(#2)"], issues, records, 5)
    for bad in ["// TODO unresolved", "// FIXME(#7)"]:
        reject("ENG-140", gate.markers, [bad], issues, records, 5)
    reject("ENG-140", gate.markers, ["// TODO(#1)"], issues, records, 3)
    print("PASS ENG-140")
    if "|#2|P1|2026-12-30|perf-debt|" not in gate.report(records):
        raise AssertionError("budget issue missing from report")
    reject("ENG-141", gate.debts, {2:issue(["debt","P1"], debt)}, TODAY)
    print("PASS ENG-141")
    gate.ready(issues[1], {REQ})
    gate.ready(issue(["P0"], ""), {})
    for key in ("requirement","scenario","acceptance","scope","budgets","days"):
        missing = "\n".join(s for s in plan.splitlines() if not s.startswith(key+"="))
        reject("ENG-183", gate.ready, issue([], missing), {REQ})
    reject("ENG-183", gate.ready, issue([], plan.replace("days=2", "days=4")), {REQ})
    print("PASS ENG-183")
    gate.done(data, issues, records, TODAY)
    for key in data["done"]:
        bad=copy.deepcopy(data)
        del bad["done"][key]
        reject("ENG-184", gate.done, bad, issues, records, TODAY)
    reject("ENG-184", gate.done, data | dict(new_coverage=69), issues, records, TODAY)
    print("PASS ENG-184")
    waived=copy.deepcopy(data)
    del waived["done"]["demo"]
    waived["waivers"]={"demo":3}
    gate.done(waived, issues, records, TODAY)
    for key in (1,2,99):
        reject("ENG-185",gate.done,waived|dict(waivers={"demo":key}),issues,records,TODAY)
    reject("ENG-185",gate.done,waived,issues,records,dt.date(2027,1,1))
    print("PASS ENG-185")
    gate.decision(data, issues, records)
    for flag in (True,None,"false"):
        reject("ENG-192",gate.decision,data|dict(data_loss=flag),issues,records)
    reject("ENG-192",gate.decision,data,issues|{4:issue(["data-loss"],"")},records)
    print("PASS ENG-192")
    for key in data["semantics"]:
        bad=copy.deepcopy(data)
        del bad["semantics"][key]
        reject("ENG-193",gate.decision,bad,issues,records)
    reject("ENG-193",gate.decision,data|dict(semantics_preserved=False),issues,records)
    print("PASS ENG-193")
    for choice in ("reduce","defer","flag"):
        gate.decision(data|dict(delivery=choice,compromise=2,reason="Explicit scope cut",
                                 disabled_by_default="new-mode"),issues,records)
    reject("ENG-194",gate.decision,data|dict(delivery="ship-broken"),issues,records)
    reject("ENG-194",gate.decision,data|dict(delivery="flag",compromise=2,reason="No time left"),issues,records)
    print("PASS ENG-194")
    reject("ENG-195",gate.decision,data|dict(delivery="reduce"),issues,records)
    for bad in (dict(assignees=[]),dict(body=body(debt.replace("2026-12-30","2026-12-01"))),
                dict(labels=[dict(name="perf-debt")])):
        reject("ENG-195",gate.debts,{2:issues[2]|bad},TODAY)
    print("PASS ENG-195")
    gate.milestone(stage,paths,records)
    for bad in (dict(clean_machine=False),dict(benchmarks=[]),dict(coverage=69),
                dict(debt=[2]),dict(previous_pass=False)):
        reject("TEST-160",gate.milestone,stage|bad,paths,records)
    reject("TEST-160",gate.milestone,stage,set(),records)
    row=stage["benchmarks"][0]|dict(actual=116)
    reject("TEST-160",gate.milestone,stage|dict(benchmarks=[row]),paths,records)
    gate.milestone(stage|dict(benchmarks=[row|dict(reason="Hardware change")]),paths,records)
    print("PASS TEST-160")


def integration():
    pr = {"body":body("""task=1
commit="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
current=5
delivery="complete"
new_coverage=75
data_loss=false
risk_review="https://ci.fixture.test/review"
semantics_preserved=true
[semantics]
"""+"".join(f'{k}="{v}"\n' for k,v in data["semantics"].items())+
        "[done]\n"+"".join(f'{k}="{v}"\n' for k,v in data["done"].items())),
        "labels": [], "base":{"sha":"a"*40}, "head":{"sha":"b"*40}}
    gate.validate(pr,{REQ},issues,paths,[],TODAY,STAMP)
    reject("ENG-184",gate.validate,pr|{"head":{"sha":"c"*40}},{REQ},issues,paths,[],TODAY,STAMP)
    reject("TEST-160",gate.validate,pr|{"labels":[{"name":"stage-close"}]},
           {REQ},issues,paths,[],TODAY,STAMP)
    docs = gate.delivery.documents()
    risk = gate.delivery.RISK
    stale = docs | {risk: docs[risk] + "\n## Решения по рискам с экспозицией 9\n"}
    for tag in ("stage-start", "stage-close"):
        # Isolate stage review from the independent benchmark proof gate.
        with patch.object(gate, "milestone"), patch.object(gate.delivery, "spec_at", return_value=stale) as fetch:
            reject("RISK-004", gate.validate, pr | {"labels": [{"name": tag}]},
                   {REQ}, issues, paths, [], TODAY, STAMP)
            fetch.assert_called_once_with(pr["head"]["sha"])
    reject("ENG-183",gate.validate,pr,{REQ},issues,paths,[],TODAY,"2026-01-01T00:00:00Z")
    with tempfile.TemporaryDirectory() as td:
        root=Path(td)
        event=root/"event"
        summary=root/"summary"
        event.write_text(json.dumps({"pull_request":pr}))
        pages=json.dumps([[issue|dict(number=n)] for n,issue in issues.items()])
        # Freeze the clock for the dated waiver and exercise the real CLI entry.
        class Clock(dt.datetime):
            @classmethod
            def now(cls, tz=None):
                return cls(2026,12,23,tzinfo=tz)
        with patch.dict(os.environ, GITHUB_EVENT_PATH=str(event),GITHUB_STEP_SUMMARY=str(summary)), \
             patch.object(gate.dt, "datetime", Clock), \
             patch.object(gate.subprocess,"check_output",return_value=pages), \
             patch.object(gate,"git",side_effect=["a"*40,"1797984000","hics-files/scripts/x.py",
                         json.dumps({"requirements":[{"id":REQ}]})]), \
             patch.object(gate,"source_markers",return_value=[]):
            gate.main()
        if "#2|P1|" not in summary.read_text():
            raise AssertionError("missing paginated debt")
    with patch.object(gate.subprocess, "run") as grep, patch.object(gate, "git",
            side_effect=['x = "TODO"  # FIXME(#1)', 'int i; // TODO(#2)']):
        grep.return_value.returncode = 0
        grep.return_value.stdout = b"HEAD:hics-files/example.py\0HEAD:hics-files/example.cpp\0"
        comments = list(gate.source_markers("HEAD"))
        if comments != ["# FIXME(#1)", "int i; // TODO(#2)"]:
            raise AssertionError("marker extraction lost a source comment")
        gate.markers(comments,issues,records,5)
    print("PASS board integration")

if __name__=="__main__":
    check()
    integration()
