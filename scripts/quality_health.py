"""One authoritative attempt, separate three-sample diagnostic and rolling report."""
from collections import Counter
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

from review_policy import quarantine, require

ROOT = Path(__file__).resolve().parents[1]
FOLDER = ROOT/"tests/quarantine"


def roster(folder=FOLDER):
    files = {f.relative_to(folder).as_posix() for f in folder.rglob("*") if f.is_file()}
    owners = folder/"owners.toml"
    rows = tomllib.loads(owners.read_text()) if owners.exists() else {}
    quarantine(files-{"owners.toml"},rows,dt.date.today())
    result = {}
    for path, row in rows.items():
        name = row["test"]
        marker = f'@flaky({row["ticket"]})'
        require(path.endswith(".py") and marker in (folder/path).read_text() and name not in result, "TEST-140", path)
        result[name] = marker
    return result


def parse(text):
    results = {}
    for name, result in re.findall(r"^test (.+?) \.\.\. (ok|FAILED|ignored)\b",text,re.M):
        if result == "ignored":
            continue
        # A libtest process can run the same case in a sandboxed child with
        # inherited stdout. Count the parent once, never hide either failure.
        results[name] = results.get(name,True) and result == "ok"
    require(results, "TEST-143", "no test results")
    return results


def gate(text, quarantine_map):
    active = set(re.findall(r"^test (.+?) \.\.\. (?:ok|FAILED)\b",text,re.M))
    require(not any(k==name or k.endswith("::"+name) for k in quarantine_map for name in active),"TEST-140","move quarantined case out of blocking suite")
    require("@flaky(" not in "\n".join(active), "TEST-140","flaky case in blocking suite")


def first_attempt(env):
    require(env.get("GITHUB_RUN_ATTEMPT","1") == "1", "TEST-141",
            "replayed workflow cannot replace a failed gate")


def sample(root):
    # JSON artifacts identify each libtest binary even if several share a test name.
    command = ["cargo","test","--workspace","--locked","--offline","--lib","--tests",
               "--no-run","--message-format=json"]
    data = subprocess.check_output(command,cwd=root,text=True)
    suites = {}
    for row in map(json.loads,data.splitlines()):
        if not (row.get("executable") and row["profile"]["test"]):
            continue
        source = Path(row["target"]["src_path"]).relative_to(root)
        suites[source.as_posix()] = row["executable"]
    results = {}
    for suite, binary in sorted(suites.items()):
        process = subprocess.run([binary,"--format=pretty"],cwd=root/Path(suite).parts[0]/Path(suite).parts[1],
                                 capture_output=True,text=True,errors="replace",timeout=600)
        output = process.stdout
        require(process.returncode in (0,101) and re.search(r"^test result: (ok|FAILED)\.", output,re.M),
                "TEST-143","incomplete execution "+suite)
        totals = re.findall(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed;", output, re.M)
        require(totals, "TEST-143", "missing parent result "+suite)
        passed, failed = map(int, totals[-1])
        if passed + failed == 0 and process.returncode == 0:
            continue
        batch = parse(output)
        require(len(batch)==passed+failed and sum(batch.values())==passed,
                "TEST-143", "inconsistent parent totals "+suite)
        require((process.returncode == 0) == all(batch.values()), "TEST-143", "unattributed failure")
        results.update({suite+"::"+k:v for k,v in batch.items()})
    return results


def classify(samples):
    require(len(samples) == 3 and samples[0] and all(s.keys()==samples[0].keys() for s in samples),
            "TEST-143","three complete comparable samples required")
    counts = Counter(k for s in samples for k,v in s.items() if not v)
    return dict(total=len(samples[0]), flaky=sorted(k for k,n in counts.items() if n in (1,2)),
                failed=sorted(k for k,n in counts.items() if n == 3))


def weekly(rows):
    recent = rows[-20:]
    require(recent and all(0 <= len(r["flaky"]) <= r["total"] and r["total"] > 0 for r in recent),
            "TEST-143","invalid weekly history")
    total = sum(r["total"] for r in recent)
    count = sum(len(r["flaky"]) for r in recent)
    pct = 100*count/total
    return f"Flaky {count}/{total} ({pct:.2f}%), {len(recent)}/20 nightly runs. Target ≤1.5%. " + (
        "OVER BUDGET" if pct > 1.5 else "OK")


def run(folder, export=None):
    folder.mkdir(exist_ok=True,parents=True)
    log = folder/"history.json"
    old = json.loads(log.read_text()) if log.exists() else []
    rev = subprocess.check_output(["git","rev-parse","HEAD"],cwd=ROOT,text=True).strip()
    run_id = os.getenv("GITHUB_RUN_ID",dt.datetime.now(dt.timezone.utc).isoformat())
    require(not any(r["run"]==run_id for r in old), "TEST-141", "duplicate diagnostic")
    rows = [sample(ROOT) for _ in range(3)]
    result = classify(rows)
    require(subprocess.check_output(["git","rev-parse","HEAD"],cwd=ROOT,text=True).strip()==rev,
            "TEST-143","changed candidate")
    result.update(run=run_id,commit=rev)
    history = (old+[result])[-20:]
    temp = log.with_suffix(".new")
    temp.write_text(json.dumps(history,indent=2)+"\n")
    temp.replace(log)
    lines = ["## Rust test stability",weekly(history)]
    for name in result["flaky"]:
        key = hashlib.sha256((rev+name).encode()).hexdigest()[:12]
        lines.append(f"- @flaky({key}) {name}")
    lines.extend("- persistent failure "+name for name in result["failed"])
    cases = roster()
    for path in sorted(FOLDER.rglob("*.py")):
        result_code = subprocess.run([sys.executable,"-B",path],cwd=ROOT,timeout=600).returncode
        lines.append(f"- quarantine {path.name} exit {result_code}")
    lines.extend(f"- {marker} quarantine {name}" for name,marker in cases.items())
    report = "\n".join(lines)+"\n"
    if export is not None:
        (export/"weekly.md").write_text(report)
        (export/"history.json").write_text(log.read_text())
    print(report)
    (folder/"weekly.md").write_text(report)
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"],"a") as out:
            out.write(report)
    require(not result["failed"] and not result["flaky"], "TEST-140","triage or quarantine before promotion")


if __name__ == "__main__":
    first_attempt(os.environ)
    run(Path(sys.argv[1]),Path(sys.argv[2]) if len(sys.argv)>2 else None)


def timeout_changes(diff):
    """Report one-line wait extensions, including changes inside a larger PR."""
    wait = re.compile(r"(?:\btimeout\s*=|\b(?:qWait|waitFor\w*|sleep|from_millis|from_secs|setTimeout)\(\s*)\s*(\d+(?:\.\d+)?)\b")
    previous = None
    for line in diff.splitlines():
        if line.startswith("+") and previous:
            before, after = wait.search(previous), wait.search(line[1:])
            if (before and after and wait.sub("@",previous)==wait.sub("@",line[1:])
                    and float(after[1])>float(before[1])):
                yield before[1], after[1]
        previous = line[1:] if line.startswith("-") and not line.startswith("---") else None


def require_wait_review(diff, body):
    if any(timeout_changes(diff)):
        for field in ("Wait cause","Synchronization","Regression probe"):
            require(re.search(r"^"+field+r":[ \t]*\S[^\n]{7,}$",body,re.M),
                    "TEST-144",f"document {field} when increasing a test wait")
