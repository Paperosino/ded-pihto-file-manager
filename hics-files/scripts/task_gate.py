"""Read-only board, PR and milestone checks. Never execute submitted text."""
import datetime as dt
from decimal import Decimal
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
import tokenize
import io

import milestone_gate as delivery
from release_ticket import evidence
from review_policy import git, PREFIX, require

READY = ("scenario", "acceptance", "scope", "budgets")
DONE = ("build", "tests", "coverage", "performance", "errors",
        "cancellation", "translations", "documentation", "review", "demo")
PRIORITIES = {"P0", "P1", "P2", "P3"}
CODE = (".rs", ".qml", ".cpp", ".inc", ".h", ".hpp", ".py", ".sh", ".js", ".c")


def block(body):
    tables = re.findall(r"(?ms)^\x60{3}hics-task[ \t]*\n(.*?)^\x60{3}[ \t]*$", (body or "").replace("\r", ""))
    require(len(tables) == 1, "ENG-183", "expected exactly one hics-task TOML block")
    return tomllib.loads(tables[0])


def filled(value):
    return isinstance(value, str) and bool(value.strip()) and value.strip().lower() not in {
        "-", "?", "todo", "none", "n/a", "tbd", "...", "not applicable", "placeholder", "not tested", "не проверено", "не применимо"}


def proof(value):
    return isinstance(value, str) and evidence(value) and "..." not in value and "ci.example.org" not in value.lower()


def number(value):
    return type(value) in (float, int) and math.isfinite(value)


def labels(issue):
    return {entry["name"] for entry in issue["labels"]}


def opened(issues, key, code):
    issue = issues.get(key) if type(key) is int else None
    require(issue and issue["state"] == "open" and "pull_request" not in issue,
            code, f"need an open issue #{key}")
    return issue


def ready(issue, registry):
    if "P0" in labels(issue):
        return
    plan = block(issue.get("body")).get("ready", {})
    require(plan.get("requirement") in registry or filled(plan.get("new_requirement")),
            "ENG-183", "unknown requirement or missing decision")
    for field in READY:
        require(filled(plan.get(field)), "ENG-183", f"missing {field}")
    days = plan.get("days")
    require(number(days) and 0 < days <= 3, "ENG-183", "estimate must be in (0, 3]")


def debts(issues, today):
    result = {}
    for key, issue in issues.items():
        tags = labels(issue)
        if not tags & {"debt", "perf-debt", "waiver"} or issue["state"] != "open":
            continue
        require("debt" in tags and issue["assignees"] and len(tags & PRIORITIES) == 1,
                "ENG-195", f"#{key} needs debt, one priority and an assignee")
        record = block(issue.get("body")).get("debt", {})
        due = record.get("due")
        require(type(due) is dt.date and due >= today, "ENG-195", f"#{key} missing or expired due date")
        require(type(record.get("budget")) is bool and record["budget"] == ("perf-debt" in tags),
                "ENG-141", f"#{key} budget flag and perf-debt label disagree")
        result[key] = (next(iter(tags & PRIORITIES)), due, record["budget"])
    return result


def report(records):
    rows = ["## HICS Files — ревизия долга", "|Issue|Приоритет|Срок|Метка|", "|---|---|---|---|"]
    for key, (priority, due, budget) in sorted(records.items()):
        rows.append(f"|#{key}|{priority}|{due}|{'perf-debt' if budget else 'debt'}|")
    return "\n".join(rows)


def markers(lines, issues, records, current):
    for line in lines:
        for match in re.finditer(r"\b(?:TODO|FIXME)\b", line):
            ref = re.match(r"\(#([1-9][0-9]*)\)", line[match.end():])
            require(ref, "ENG-140", "expected TODO(#123) or FIXME(#123)")
            key = int(ref[1])
            milestone = opened(issues, key, "ENG-140").get("milestone") or {}
            require(key in records or milestone.get("title") in {f"M{current}", f"M{current+1}"},
                    "ENG-140", f"#{key} needs a current/next milestone or registered debt")


def decision(card, issues, records, *, compare=True):
    require(card.get("data_loss") is False and proof(card.get("risk_review"))
            and not any("data-loss" in labels(i) and i["state"] == "open" for i in issues.values()),
            "ENG-192", "unresolved data loss risk or missing review")
    if compare:
        for field in ("holes", "xattr", "acl", "order"):
            require(proof(card.get("semantics", {}).get(field)), "ENG-193", f"missing comparison for {field}")
        require(card.get("semantics_preserved") is True, "ENG-193", "unresolved semantics change")
    choice = card.get("delivery")
    require(choice in {"complete", "reduce", "defer", "flag"}, "ENG-194", "invalid delivery decision")
    if choice != "complete":
        debt = card.get("compromise")
        require(type(debt) is int and debt in records and filled(card.get("reason")),
                "ENG-195", "compromise needs a reason and tracked debt")
        if choice == "flag":
            require(filled(card.get("disabled_by_default")), "ENG-194", "identify disabled feature flag")
    else:
        require("compromise" not in card, "ENG-194", "contradictory delivery decision")


def done(card, issues, records, today):
    checks = card.get("done", {})
    exceptions = card.get("waivers", {})
    require(set(checks).isdisjoint(exceptions) and set(checks) | set(exceptions) == set(DONE),
            "ENG-184", "need exactly ten decisions")
    for name, value in checks.items():
        require(proof(value), "ENG-184", f"missing evidence for {name}")
    for name, key in exceptions.items():
        issue = opened(issues, key, "ENG-185")
        require(key in records and "waiver" in labels(issue) and records[key][1] >= today
                and block(issue["body"])["debt"].get("item") == name,
                "ENG-185", f"invalid waiver for {name}")
    if "coverage" in checks:
        pct = card.get("new_coverage")
        require(number(pct) and 70 <= pct <= 100, "ENG-184", "new coverage below 70%")


def milestone(stage, paths, records):
    code = "TEST-160"
    require(proof(stage.get("demo")) and stage.get("clean_machine") is True
            and stage.get("minutes") == 5, code, "missing clean-machine demo")
    rows = stage.get("benchmarks")
    require(proof(stage.get("table")) and isinstance(rows, list) and rows, code, "missing budget table")
    for row in rows:
        limit, actual = row.get("limit"), row.get("actual")
        require(filled(row.get("metric")) and number(limit) and limit > 0 and number(actual)
                and actual >= 0 and (Decimal(str(actual)) <= Decimal(str(limit)) * Decimal("1.15") or filled(row.get("reason"))),
                code, "unjustified budget overrun")
    pct = stage.get("coverage")
    require(proof(stage.get("tests")) and stage.get("previous_pass") is True
            and number(pct) and 70 <= pct <= 100, code, "tests or coverage")
    require(stage.get("debt") == sorted(records), code, "incomplete debt inventory")
    require(any(p.startswith(PREFIX+"docs/spec/") and p.endswith(".md") for p in paths),
            code, "missing specification diff")


def validate(pr, registry, issues, paths, lines, today, first):
    records = debts(issues, today)
    card = block(pr["body"])
    require(card.get("commit") == pr["head"]["sha"], "ENG-184", "stale or absent acceptance revision")
    task = opened(issues, card.get("task"), "ENG-183")
    ready(task, registry)
    require("P0" in labels(task) or task["created_at"] <= first, "ENG-183", "task postdates implementation")
    stage = card.get("current")
    require(type(stage) is int and stage >= 0 and (task.get("milestone") or {}).get("title") == f"M{stage}",
            "ENG-140", "task milestone must match current stage")
    markers(lines, issues, records, stage)
    done(card, issues, records, today)
    product = any(name.startswith(tuple(PREFIX+d for d in ("crates/", "native/", "qml/")))
                  for name in paths)
    decision(card, issues, records, compare=product or "perf" in labels(pr))
    tags = labels(pr) | labels(task)
    starting = "stage-start" in tags
    closing = "stage-close" in tags or ("stage" in card and not starting)
    if closing:
        milestone(card.get("stage", {}), paths, records)
    if closing or starting:
        docs = delivery.spec_at(pr["head"]["sha"])
        delivery.critical_decisions(docs)
        delivery.stage_review(card, delivery.schedule(docs), proof, closing)
    if "spike" in tags:
        delivery.check_spike(git("merge-base", pr["base"]["sha"], pr["head"]["sha"]).strip(),
                             pr["head"]["sha"], paths)
    return report(records)


def source_markers(head):
    # Inspect the candidate tree, not paths from the working directory. Exclude
    # fixture strings used by the release form itself.
    command = ["git", "grep", "-I", "-l", "-z", "-E", "(TODO|FIXME)", head, "--",
               *(PREFIX+"*"+suffix for suffix in CODE), ":(exclude)"+PREFIX+"vendor/**"]
    result = subprocess.run(command, cwd=Path(__file__).resolve().parents[2],
                            stdout=subprocess.PIPE, check=False)
    require(result.returncode in (0, 1), "ENG-140", "cannot inspect candidate tree")
    for path in result.stdout.decode("utf-8", "surrogateescape").split("\0"):
        if not path:
            continue
        text = git("show", path)
        if path.endswith(".py"):
            for token in tokenize.generate_tokens(io.StringIO(text).readline):
                if token.type == tokenize.COMMENT:
                    yield token.string
        else:
            for line in text.splitlines():
                if re.search(r"(?://|/\*|^\s*\*|#).*?\b(?:TODO|FIXME)\b", line):
                    yield line


def registry_at(ref):
    data = json.loads(git("show", ref+":"+PREFIX+"docs/implementation/requirements.json"))
    return {entry["id"] for entry in data["requirements"]}


def pull_request(pr, issues, today):
    base, head = pr["base"]["sha"], pr["head"]["sha"]
    require(all(re.fullmatch("[0-9a-f]{40}", ref) for ref in (base, head)), "ENG-183", "bad revision")
    start = git("merge-base", base, head).strip()
    first = min(int(s) for s in git("log", "--format=%ct", start+".."+head).splitlines())
    stamp = dt.datetime.fromtimestamp(first, dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    paths = set(git("diff", "--name-only", "--no-renames", "-z", start, head).split("\0"))
    if any(p.startswith(PREFIX+"docs/spec/") for p in paths):
        # A deleted chapter alone cannot serve as the review of the specification.
        live = set(git("ls-tree", "-r", "--name-only", "-z", head, "--", PREFIX+"docs/spec/").split("\0"))
        paths = {p for p in paths if not p.startswith(PREFIX+"docs/spec/") or p in live}
    return validate(pr, registry_at(start), issues, paths, source_markers(head), today, stamp)


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "--ready":
        ready({"body": Path(sys.argv[2]).read_text(), "labels": []}, registry_at("HEAD"))
        print("PASS ready")
        return
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    pages = json.loads(subprocess.check_output(["gh", "api", "--paginate", "--slurp",
        "repos/{owner}/{repo}/issues?state=open&per_page=100"]))
    issues = {i["number"]: i for page in pages for i in page if "pull_request" not in i}
    today = dt.datetime.now(dt.timezone.utc).date()
    if "pull_request" in event:
        summary = pull_request(event["pull_request"], issues, today)
    else:
        registry = registry_at("HEAD")
        for issue in issues.values():
            if labels(issue) & {"in-progress", "ready"}:
                ready(issue, registry)
        summary = report(debts(issues, today))
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as out:
        print(summary, file=out)
    print("PASS board checks")


if __name__ == "__main__":
    main()
