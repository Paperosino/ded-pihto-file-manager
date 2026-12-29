"""Replay the literal CI scripts without a checkout, network, token or test log."""
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import xml.etree.ElementTree as ET

from ci_reports import FOLDER, JOB, MARKER, performance_queue, render, workflows


def require(value, message):
    if not value:
        raise ValueError(message)


def verify_job(tmp, suite, name, job):
    _, block = job.split(MARKER)
    script = textwrap.dedent(block.split("run: |\n")[1].split("      - name: Publish job verdict")[0])
    for status in ("success","failure","cancelled","unexpected"):
        output = tmp/"output"
        output.write_text("")
        result = subprocess.run(["bash","-euo","pipefail","-c",script],cwd=tmp,
            env={"PATH":os.defpath,"VERDICT":status,"GITHUB_OUTPUT":str(output),
                 "SECRET":"sentinel-value"},capture_output=True,timeout=5)
        if status=="unexpected":
            require(result.returncode==2 and not output.read_bytes(),"unknown outcome passed")
            continue
        require(not result.returncode and not result.stdout and not result.stderr,"report failed")
        key, value = output.read_text().strip().split("=",1)
        require(key=="dir" and Path(value).name==value and value.startswith("junit-"),"unsafe path")
        xml = tmp/value/"result.xml"
        require(b"sentinel-value" not in xml.read_bytes(),"leak")
        root = ET.parse(xml).getroot()
        failed = status!="success"
        require(root.tag=="testsuite" and root.attrib==dict(name=suite,tests="1",failures=str(int(failed))),
                "wrong suite totals")
        require(len(root)==1 and root[0].tag=="testcase" and
                root[0].attrib==dict(classname=suite,name=name),"wrong job")
        require(len(root[0])==int(failed) and (not failed or
                (root[0][0].tag=="failure" and root[0][0].get("message")==status)),"wrong outcome")


def check_wall_time(workflow):
    from pr_core_time import summary
    from datetime import datetime, timedelta, timezone

    body = workflow.split("\n  elapsed:\n")[1].split(MARKER)[0]
    require("needs: [revisions, workspace, budgets]" in body and
            "actions/runs/$GITHUB_RUN_ID/attempts/$GITHUB_RUN_ATTEMPT/jobs" in body and
            "actions: read" in body and "scripts/pr_core_time.py" in body and
            "persist-credentials: false" in body, "missing attempt-specific core timing")
    origin = datetime(2026, 12, 27, 23, 55, tzinfo=timezone.utc)

    def job(name, start, end):
        return dict(name=name, run_id=42, run_attempt=1, status="completed", conclusion="success",
                    started_at=(origin + timedelta(seconds=start)).isoformat(),
                    completed_at=(origin + timedelta(seconds=end)).isoformat())

    def elapsed(*jobs):
        return summary(dict(jobs=jobs, total_count=len(jobs)), 42, 1)[1]

    a, b, perf = job("workspace", 0, 1300), job("revisions", 100, 1320), job("budgets", 190, 1500)
    require(not elapsed(a, b, perf), "parallel jobs were added instead of measuring wall time")
    require(elapsed(a, job("revisions", 100, 1321), perf), "22 minute overrun missed")
    require(elapsed(a, b, job("budgets", 190, 1501)), "25 minute overrun missed")
    for args in [(a, b), (a, a, perf), (a, b, job("budgets", 2, 1)),
                 *((a, b, perf | change) for change in ({"run_id": 41}, {"run_attempt": 2},
                                                         {"status": "in_progress"}, {"conclusion": "cancelled"}))]:
        try:
            elapsed(*args)
        except ValueError:
            continue
        raise AssertionError("invalid PR timing accepted")


def test_controls():
    import quality_health
    from perf_gate import NAMES, PROGRAMS
    from unittest.mock import patch
    from pr_budgets import summary
    import json
    from subprocess import CalledProcessError
    import commit_suite

    job=(FOLDER/"files-pr-core.yml").read_text()
    check_wall_time(job)
    require("  pull_request:\npermissions:" in job and "self-hosted" not in job and
            job.count("timeout-minutes: 22")==3 and "commit_suite.py --pr-core" in job and
            "cargo +1.85.0 build --locked --release" in job and "scripts/pr_budgets.py" in job and
            all("--example "+p in job for p in PROGRAMS),"PR checks incomplete")
    workspace = job.split("\n  workspace:\n")[1].split("\n  budgets:\n")[0]
    require(all(token in workspace for token in (
        "runs-on: ubuntu-24.04", "fetch-depth: 0", "persist-credentials: false",
        "github.event.pull_request.base.sha", "github.event.pull_request.head.sha",
        "docker run --rm", "dst=/src,readonly", "qt6-tools", "7zip", "dbus", "bubblewrap", "RUSTUP_TOOLCHAIN=1.85.0",
        'commit_suite.py --pr-workspace "$BASE" "$HEAD_SHA"')) and
        "continue-on-error" not in workspace, "missing mandatory workspace replay")
    script = textwrap.dedent(workspace.split("run: |\n")[1].split(MARKER)[0])
    inner = script.split("archlinux:base-devel bash -euc '",1)[1].rsplit("'",1)[0]
    for body in (script, inner):
        subprocess.run(["bash","-n"],input=body,text=True,check=True)
    def output(*args):
        program=Path(args[0]).name
        if program in PROGRAMS:
            return "\n".join(json.dumps(dict(bench=n,ns=123)) for n in PROGRAMS[program])
        return "fixture"
    with patch("perf_gate.output",side_effect=output):
        rows=summary(Path("."))
        require(all(f"| {n} | 20 | 123.0 | 123 |" in rows for n in NAMES),"missing samples")
    with patch("perf_gate.output",return_value=""):
        try:
            summary(Path("."))
        except ValueError:
            pass
        else:
            raise AssertionError("accepted missing benchmark")
    for wait in ("wait(timeout=1)", "QTest::qWait(1)", "sleep(1)", "Duration::from_millis(1)"):
        diff="-"+wait+"\n+"+wait.replace("1","20")
        try:
            quality_health.require_wait_review(diff,"Wait cause:\nSynchronization:\nRegression probe:")
        except ValueError as exc:
            require("TEST-144" in str(exc),"wrong refusal")
        else:
            raise AssertionError("unexplained wait increase")
        quality_health.require_wait_review(diff,"Wait cause: delayed frame\nSynchronization: frame signal\nRegression probe: fixture-only")
    calls=[]
    def execute(args,**kwargs):
        require(args[:2]==["cargo","+1.85.0"] and args[3:6]==["--locked","-p","hics-fm-core"],
                "PR replay must use locked core")
        calls.append(args[2])
        if len(calls)==2:
            raise CalledProcessError(1,args)
    try:
        commit_suite.run(["HEAD","HEAD"],execute,core=True)
    except CalledProcessError:
        require(calls==["check","test"],"replay did not stop on failure")
    else:
        raise AssertionError("accepted failed commit")
    print("PASS PR controls")


def test_performance_queue():
    for name in ("chapter-budgets", "copy-performance", "files-archive-budgets",
                 "files-vfs-budgets", "network-acceptance", "performance"):
        path = FOLDER / (name + ".yml")
        text = path.read_text()
        performance_queue(path, text)
        for replacement in ("queue: single", "cancel-in-progress: true", ""):
            try:
                performance_queue(path, text.replace("queue: max", replacement))
            except ValueError:
                continue
            raise AssertionError(f"accepted pending job replacement in {name}")


def check():
    test_performance_queue()
    test_controls()
    subprocess.run(["python3", "-B", str(Path(__file__).with_name("test-chapter-pr.py"))], check=True)
    subprocess.run(["python3", "-B", str(Path(__file__).with_name("test-major-gate.py"))], check=True)
    count = workflows()
    with tempfile.TemporaryDirectory() as raw:
        tmp=Path(raw)
        for path in sorted(FOLDER.glob("*.y*ml")):
            jobs=JOB.split(path.read_text().split("\njobs:\n")[1])
            for name,job in zip(jobs[1::2],jobs[2::2],strict=True):
                if "\n    steps:\n" in job:
                    verify_job(tmp,path.stem,name,job)
        require(len(list(tmp.glob("*/result.xml")))==count*3,"missing reports")
    path=FOLDER/"files-review.yml"
    original=path.read_text()
    for before, after in (("if-no-files-found: error","if-no-files-found: warn"),
                          ("if: always()","if: success()"),("timeout-minutes: 5","timeout-minutes: 0"),
                          ("uses: actions/upload-artifact@v4","run: true")):
        bad=original.replace(before,after)
        require(bad!=original,"stale negative fixture")
        try:
            render(path,bad)
        except ValueError:
            continue
        raise AssertionError(f"accepted broken contract {before}")
    require(render(path,original.split(MARKER)[0])[0]==original,"missing block undetected")
    print(f"Verified {count} concrete jobs and {3*count} XML results")
    print("PASS TEST-131")
    print("PASS TEST-133")


if __name__=="__main__":
    check()
