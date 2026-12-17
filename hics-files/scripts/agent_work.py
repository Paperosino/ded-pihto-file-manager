#!/usr/bin/env python3
"""Read-only acceptance gate and explicit, non-overwriting HICS Files work templates."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
DOC = "docs/implementation"
REG = f"{DOC}/requirements.json"
MATRIX = f"{DOC}/audits/criteria"
SESSIONS = f"{DOC}/sessions"
ID = re.compile(r"REQ-[A-Z0-9]+-[0-9]{3}")
VERDICTS = {"PASS", "FAIL", "BLOCKED", "NOT RUN", "N/A"}
FIELDS = ("condition", "expected", "route", "check", "observed", "reason")
EMPTY = {"", "-", "—", "...", "…", "todo", "tbd", "pass", "n/a", "ok", "pending"}


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def revision(ref):
    return git("rev-parse", "--verify", "--end-of-options", ref + "^{commit}").strip()


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key}")
        result[key] = value
    return result


class Snapshot:
    """Never use unstaged evidence for an index decision."""
    def __init__(self, ref=None):
        self.ref = ref
        self.prefix = git("rev-parse", "--show-prefix").strip()
        self.cache = {}
        self.rows = {}
        for row in self.load(REG)["requirements"]:
            key = row["id"]
            if not ID.fullmatch(key) or key in self.rows:
                raise ValueError(f"invalid or duplicate ID {key}")
            self.rows[key] = row

    def read(self, path):
        if path not in self.cache:
            if self.ref is None:
                file = ROOT / path
                if not file.resolve().is_relative_to(ROOT) or file.is_symlink():
                    raise ValueError(f"unsafe evidence path {path}")
                self.cache[path] = file.read_text(encoding="utf-8")
            else:
                self.cache[path] = git("show", f"{self.ref}:{self.prefix}{path}")
        return self.cache[path]

    def load(self, path):
        return json.loads(self.read(path), object_pairs_hook=unique)

    def matrices(self):
        if self.ref is None:
            return {p.name for p in (ROOT / MATRIX).glob("*.json")}
        if self.ref == "":
            paths = git("ls-files", "-z", "--", MATRIX)
        else:
            paths = git("ls-tree", "-r", "-z", "--name-only", self.ref, "--", MATRIX)
        return {Path(p).name for p in paths.split("\0") if p.endswith(".json")}

    def anchor(self, key):
        row = self.rows[key]
        source, number = row["source"], row["line"]
        if not re.fullmatch(r"docs/spec/[^/]+\.md", source) or type(number) is not int or number < 1:
            raise ValueError(f"{key}: invalid source")
        lines = self.read(source).splitlines()
        if number > len(lines) or key not in lines[number - 1]:
            raise ValueError(f"{key}: stale anchor")
        return lines[number - 1].strip()


def filled(value):
    return isinstance(value, str) and value.strip().casefold() not in EMPTY


def validate(key, row, matrix, anchor):
    if (not isinstance(matrix, dict) or matrix.get("id") != key
            or type(matrix.get("version")) is not int or matrix["version"] != 1):
        raise ValueError("matrix identity or version")
    if matrix.get("spec") != anchor:
        raise ValueError("specification changed, review all criteria")
    items = matrix.get("criteria")
    if not isinstance(items, list) or not items:
        raise ValueError("empty criteria")
    accepted = row["status"] == "met"
    if accepted:
        for field in ("implementation_evidence", "verification_evidence"):
            value = row.get(field)
            if not isinstance(value, list) or not value or not all(map(filled, value)):
                raise ValueError(f"missing {field}")
        if not any(f"{MATRIX}/{key}.json" in line for line in row["verification_evidence"]):
            raise ValueError("link the matrix in verification_evidence")
        if not filled(matrix.get("review")) or not filled(matrix.get("build")):
            raise ValueError("missing independent review or tested version")
        if row.get("remaining"):
            raise ValueError("met with remaining work")
    seen = set()
    passed = 0
    for number, item in enumerate(items, 1):
        if not isinstance(item, dict) or not filled(item.get("condition")):
            raise ValueError(f"criterion {number}: missing condition")
        label = " ".join(item["condition"].casefold().split())
        if label in seen:
            raise ValueError(f"criterion {number}: duplicate condition")
        seen.add(label)
        verdict = item.get("verdict")
        if verdict not in VERDICTS:
            raise ValueError(f"criterion {number}: unknown verdict")
        if accepted and verdict not in {"PASS", "N/A"}:
            raise ValueError(f"criterion {number}: {verdict} prevents met")
        if verdict == "PASS":
            passed += 1
            for field in ("route", "check", "expected", "observed"):
                if not filled(item.get(field)):
                    raise ValueError(f"criterion {number}: missing {field}")
        elif verdict != "NOT RUN" and not filled(item.get("reason")):
            raise ValueError(f"criterion {number}: missing reason")
        if verdict == "N/A" and not filled(item.get("basis")):
            raise ValueError(f"criterion {number}: missing N/A basis")
    if accepted and not passed:
        raise ValueError("N/A alone cannot establish met")
    if row["status"] == "partial" and not filled(row.get("remaining")):
        raise ValueError("partial requires remaining")


def claim(row):
    # Moving an unchanged spec row is not a new acceptance decision.
    return {k: v for k, v in (row or {}).items() if k != "line"}


def check(current, base, reviewed=()):
    errors = []
    files = current.matrices()
    old_files = base.matrices()
    for key in reviewed:
        if key not in current.rows or f"{key}.json" not in files:
            errors.append(f"{key}: explicit review needs a matrix")
            continue
        if current.rows[key]["status"] == "unassessed":
            errors.append(f"{key}: explicit review still unassessed")
    for name in sorted(old_files - files):
        errors.append(f"removed matrix {name}")
    for key in sorted(base.rows.keys() - current.rows.keys()):
        errors.append(f"missing historical requirement {key}")
    for key, row in current.rows.items():
        previous = base.rows.get(key)
        name = f"{key}.json"
        if row["status"] == "met" and name not in files:
            if claim(previous) != claim(row):
                errors.append(f"{key}: new or revised met needs {MATRIX}/{name}")
            elif current.anchor(key) != base.anchor(key):
                errors.append(f"{key}: changed specification needs review")
    for name in sorted(files):
        key = name[:-5]
        try:
            if key not in current.rows:
                raise ValueError("unknown requirement")
            path = f"{MATRIX}/{name}"
            row = current.rows[key]
            matrix = current.load(path)
            validate(key, row, matrix, current.anchor(key))
            if name in old_files:
                prior = {c["condition"] for c in base.load(path)["criteria"]}
                removed = prior - {c["condition"] for c in matrix["criteria"]}
                if removed and not filled(matrix.get("criteria_change")):
                    raise ValueError("removed or renamed criteria require criteria_change")
            if row["status"] == "met" and claim(base.rows.get(key)) != claim(row) and name in old_files:
                if current.read(path) == base.read(path):
                    raise ValueError("revised met reuses unchanged evidence")
        except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
            errors.append(f"{name}: {error}")
    if errors:
        raise ValueError("\n".join(errors))
    print(f"PASS acceptance structure: {len(files)} matrices; historical entries without matrices are not certified")


def create(path, content):
    path = ROOT / path
    if not path.resolve().is_relative_to(ROOT):
        raise ValueError("path outside project")
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8") as file:
        file.write(content)
    print(path.relative_to(ROOT))


def delta(start, end):
    return [f"{key} {start.rows.get(key, {}).get('status', 'new')} -> {row['status']}"
            for key, row in end.rows.items() if start.rows.get(key, {}).get("status") != row["status"]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    for action in ("status", "check"):
        cmd = sub.add_parser(action)
        cmd.add_argument("--base", default="HEAD")
        cmd.add_argument("--staged", action="store_true")
    sub.choices["check"].add_argument(
        "--reviewed", nargs="+", default=[], metavar="REQ-ID",
        help="also require matrices for this fixed cohort, even for historical met",
    )
    summary = sub.add_parser("summary")
    summary.add_argument("session")
    sub.add_parser("matrix").add_argument("id")
    sub.add_parser("start").add_argument("ids", nargs="+")
    args = parser.parse_args()
    current = Snapshot("" if getattr(args, "staged", False) else None)
    if args.action in {"status", "check"}:
        base = Snapshot(revision(args.base))
        if args.action == "check":
            check(current, base, args.reviewed)
            return
        files = current.matrices()
        print("HEAD", revision("HEAD"), "base", base.ref)
        print("Registry:", dict(Counter(r["status"] for r in current.rows.values())))
        backlog = [k for k, r in current.rows.items() if r["status"] == "met" and f"{k}.json" not in files]
        print("met without matrix:", len(backlog))
        head = revision("HEAD")
        sample = sorted(backlog, key=lambda k: hashlib.sha256((head + k).encode()).digest())
        print("Legacy audit sample (after active priorities):", *sample[:5])
        print("Status changes:", *delta(base, current), sep="\n")
        for key, row in current.rows.items():
            if row["status"] in {"partial", "blocked"}:
                print(key, row["status"], row.get("remaining", "check source"))
        sessions = sorted((ROOT / SESSIONS).glob("[0-9]*.md"))
        if sessions:
            print("Latest session:", sessions[-1].relative_to(ROOT))
        for path in sessions:
            if "Статус — в работе" in path.read_text(encoding="utf-8"):
                print("Resume or coordinate:", path.relative_to(ROOT))
        for file in ("CURRENT_STATE", "NEXT_WORK", "KNOWN_ISSUES", "ENGINEERING_LESSONS"):
            if (ROOT / DOC / f"{file}.md").is_file():
                print(f"{DOC}/{file}.md")
        print(git("status", "--short"), end="")
        return
    if args.action == "summary":
        if not re.fullmatch(r"[0-9]{8}T[0-9]{6}Z.md", args.session):
            raise ValueError("use the generated session filename without directory")
        body = current.read(f"{SESSIONS}/{args.session}")
        match = re.search(r"^База Git — ([0-9a-f]{40,64})$", body, re.M)
        if not match:
            raise ValueError("session base missing")
        base = Snapshot(revision(match[1]))
        end = Snapshot(revision("HEAD"))
        print("Committed range:", base.ref, end.ref)
        print(git("log", "--oneline", f"{base.ref}..{end.ref}", "--", "."), end="")
        print("Status changes:", *delta(base, end), sep="\n")
        def count(snap):
            return sum(row["status"] == "met" for row in snap.rows.values())
        print("Net met:", count(end) - count(base))
        print("Uncommitted status changes:", *delta(end, current), sep="\n")
        print("Check authorship before reporting. Worktree:")
        print(git("status", "--short"), end="")
        return
    if args.action == "matrix":
        key = args.id
        matrix = dict(version=1, id=key, spec=current.anchor(key), build="", review="",
                      criteria=[dict.fromkeys(FIELDS, "") | {"verdict": "NOT RUN", "basis": ""}])
        create(f"{MATRIX}/{key}.json", json.dumps(matrix, indent=2, ensure_ascii=False) + "\n")
        return
    for key in args.ids:
        if key not in current.rows:
            raise ValueError(f"unknown ID {key}")
    for path in (ROOT / SESSIONS).glob("[0-9]*.md"):
        if "Статус — в работе" in path.read_text(encoding="utf-8"):
            raise ValueError(f"unfinished session {path.name}: resume it before starting another")
    if git("status", "--porcelain", "--", REG):
        raise ValueError("registry is being edited; resume the active session or use a manual checkpoint")
    now = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    heading = [f"# Проход {now}", "", f"База Git — {revision('HEAD')}",
               f"Реестр на старте — {dict(Counter(r['status'] for r in current.rows.values()))}",
               "План — " + ", ".join(dict.fromkeys(args.ids))]
    template = (ROOT / SESSIONS / "TEMPLATE.md").read_text(encoding="utf-8")
    create(f"{SESSIONS}/{now}.md", "\n".join(heading) + "\n\n" + template)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"agent-work: {error}")
