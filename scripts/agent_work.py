#!/usr/bin/env python3
"""Read-only acceptance gate and explicit, non-overwriting DPFM work templates."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import work_guard as guard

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


def historical_ref(ref, tip="HEAD"):
    """Resolve a pre-publication SHA only when the publication map preserves its tree."""
    try:
        git("merge-base", "--is-ancestor", ref, tip)
        return ref
    except subprocess.CalledProcessError:
        pass
    mapping = Path(git("rev-parse", "--absolute-git-dir").strip()) / "publication/main-map.tsv"
    if not mapping.is_file():
        raise ValueError(f"historical base {ref} is not an ancestor and no publication map exists")
    for line in mapping.read_text(encoding="utf-8").splitlines():
        old, _, new = line.partition("\t")
        if old != ref or not new:
            continue
        new = revision(new.split()[0])
        if git("rev-parse", old + "^{tree}").strip() != git("rev-parse", new + "^{tree}").strip():
            raise ValueError(f"historical base {ref} maps to {new} with a different tree")
        git("merge-base", "--is-ancestor", new, tip)
        return new
    raise ValueError(f"historical base {ref} is not an ancestor and is absent from the publication map")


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
        self.historical_root = ""
        # Before the root move, the application lived below hics-files/.
        # Never fall back for the index, working copy or an individual missing file.
        if ref and not self.prefix and not git("ls-tree", "--name-only", ref, "--", REG):
            if git("ls-tree", "--name-only", ref, "--", "hics-files/" + REG):
                self.historical_root = self.prefix = "hics-files/"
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

    def matrices(self, folder=MATRIX):
        if self.ref is None:
            return {p.name for p in (ROOT / folder).glob("*.md" if folder == SESSIONS else "*.json")}
        if self.ref == "":
            paths = git("ls-files", "-z", "--", folder)
        else:
            paths = git("ls-tree", "-r", "-z", "--name-only", self.ref, "--", self.historical_root + folder)
        return {Path(p).name for p in paths.split("\0") if p.endswith(".md" if folder == SESSIONS else ".json")}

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
        if verdict == "N/A":
            basis = item.get("basis")
            if not filled(basis) or not ID.search(basis):
                raise ValueError(f"criterion {number}: cite the excluding REQ-ID in N/A basis")
            context = " ".join(str(item.get(k, "")) for k in
                               ("reason", "basis", "observed", "check")).casefold()
            if re.search(r"стенд|не удалось|не проверен|нет доступа|не доставля|"
                         r"harness|cannot inject|not tested|not run|unavailable|blocked", context):
                raise ValueError(f"criterion {number}: test limitation requires BLOCKED or NOT RUN")
            route = f"{label} {item.get('route', '')}".casefold()
            if re.search(r"мыш(ь|ью|и|к)|указател|pointer|mouse|клавиатур|keyboard|"
                         r"геометри|обрезк|переполнени[ея] текст|clipping|text overflow", route):
                raise ValueError(f"criterion {number}: input and visual checks cannot be waived")
    if accepted and not passed:
        raise ValueError("N/A alone cannot establish met")
    if row["status"] == "partial" and not filled(row.get("remaining")):
        raise ValueError("partial requires remaining")


def claim(row):
    # Moving an unchanged spec row is not a new acceptance decision.
    return {k: v for k, v in (row or {}).items() if k != "line"}


def check(current, base, reviewed=()):
    guard.check_sessions(current, base)
    if current.ref in ("",None):
        head=revision("HEAD")
        prior=Snapshot(head)
        guard.boundary(prior,current,head)
        for name in guard.session_names(current):
            path=f"{SESSIONS}/{name}"
            body=current.read(path)
            if guard.active(body) or (name in guard.session_names(prior) and prior.read(path)==body):
                continue
            start=re.search(r"^База Git — ([0-9a-f]{40,64})$",body,re.M)
            if not start:
                raise ValueError("missing session base")
            git("merge-base","--is-ancestor",start[1],head)
            if base.ref!=start[1]:
                check(current,Snapshot(start[1]))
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
    from acceptance_contract import gate
    gate(current,base,ROOT)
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


def verify_closed(name, tip):
    path=f"{SESSIONS}/{name}"
    commit=git("log","-1","--format=%H",tip,"--",path).strip()
    if not commit:
        raise ValueError(f"{name}: commit the session first")
    from acceptance_contract import TRANSITION, REFRESH
    if commit==TRANSITION and name=="20261217T201825Z.md":
        # The mixed commit contained stale proofs. Its successor actually
        # reviewed the changed claims on the same product tree.
        git("merge-base","--is-ancestor",REFRESH,tip)
        repaired=Snapshot(REFRESH)
        original=Snapshot(commit)
        if repaired.read(path)!=original.read(path):
            raise ValueError("unexpected legacy journal change")
        check(repaired,Snapshot(revision(commit+"^")))
        print("LEGACY",name,"refreshed claims at",REFRESH,"not a new full certification")
        return
    snapshot=Snapshot(commit)
    body=snapshot.read(path)
    if guard.active(body):
        raise ValueError("unfinished session in Git")
    start=re.search(r"^База Git — ([0-9a-f]{40,64})$",body,re.M)
    if not start or start[1]==commit:
        raise ValueError("missing or circular session base")
    historical = historical_ref(start[1], commit)
    check(snapshot,Snapshot(historical))
    print("SEALED",name,commit)


def audit_history(base):
    base = historical_ref(base, "HEAD")
    from acceptance_contract import TRANSITION, REFRESH
    for sha in git("rev-list","--reverse","--first-parent",f"{base}..HEAD","--",SESSIONS).splitlines():
        parent=revision(sha+"^")
        old,now=Snapshot(parent),Snapshot(sha)
        if sha==TRANSITION:
            git("merge-base","--is-ancestor",REFRESH,"HEAD")
            now=Snapshot(REFRESH)
            guard.check_sessions(now,old)
            guard.check_transition(old,now,parent)
            verify_closed("20261217T201825Z.md","HEAD")
            continue
        if sha==REFRESH:
            # Also validate when the comparison starts at the mixed commit.
            parent=revision(TRANSITION+"^")
            old=Snapshot(parent)
            guard.check_sessions(now,old)
            guard.check_transition(old,now,parent)
            continue
        guard.check_sessions(now,old)
        guard.boundary(old,now,parent)
        for name in guard.session_names(now):
            path=f"{SESSIONS}/{name}"
            if name in guard.session_names(old) and now.read(path)==old.read(path):
                continue
            if not guard.active(now.read(path)):
                verify_closed(name,sha)
    print("PASS session history")


def repair_session(current,args):
    import os
    import tempfile
    if args.session not in guard.session_names(current):
        raise ValueError("unknown session")
    name=args.session
    path=ROOT/SESSIONS/name
    old=current.read(f"{SESSIONS}/{name}")
    head=revision("HEAD")
    new=guard.normalize(old,current.rows,head,args.small_reason)
    if old==new:
        print("Already normalized",name)
        return
    if not args.apply:
        print(new)
        return
    prior=Snapshot(head)
    if name in guard.session_names(prior) or not guard.active(old):
        raise ValueError("repair only an active uncommitted journal")
    others=[n for n in guard.session_names(current) if n!=name]
    if others!=guard.session_names(prior):
        raise ValueError("commit the previous closed journal first")
    if others:
        verify_closed(others[-1],head)
    if not guard.active(new) or f"База Git — {head}\n" not in new:
        raise ValueError("review session base before repair")
    backup=Path(git("rev-parse","--absolute-git-dir").strip())/("before-repair-"+name)
    with backup.open("x",encoding="utf-8") as file:
        file.write(old)
    with tempfile.NamedTemporaryFile(dir=path.parent,delete=False,mode="w",encoding="utf-8") as temp:
        temp.write(new)
    try:
        if path.is_symlink() or path.read_text()!=old or revision("HEAD")!=head:
            raise ValueError("concurrent edit during repair")
        os.chmod(temp.name,path.stat().st_mode)
        os.replace(temp.name,path)
    finally:
        Path(temp.name).unlink(missing_ok=True)
    print("Repaired",path,"backup",backup)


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
    start = sub.add_parser("start")
    start.add_argument("ids", nargs="+")
    start.add_argument("--small-reason")
    pulse = sub.add_parser("checkpoint")
    pulse.add_argument("session")
    pulse.add_argument("focus")
    pulse.add_argument("artifact", type=Path)
    pulse.add_argument("finding")
    repair = sub.add_parser("repair")
    repair.add_argument("session")
    repair.add_argument("--small-reason")
    repair.add_argument("--apply",action="store_true")
    sub.add_parser("next")
    audit = sub.add_parser("audit-history")
    audit.add_argument("--base",required=True)
    args = parser.parse_args()
    current = Snapshot("" if getattr(args, "staged", False) else None)
    if args.action == "audit-history":
        audit_history(revision(args.base))
        return
    if args.action == "repair":
        repair_session(current,args)
        return
    if args.action == "next":
        if git("status","--porcelain","--","."):
            raise ValueError("commit previous work first; do not create a manual session")
        args.ids = [k for k,r in current.rows.items() if r["status"]=="partial"][:25]
        if not args.ids:
            args.ids = [k for k,r in current.rows.items() if r["status"]=="unassessed"][:25]
            if not args.ids:
                raise ValueError("no pending partial or unassessed claims")
        args.small_reason = "Включён весь остаток очереди выбранного статуса" if len(args.ids)<20 else None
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
                try:
                    ids = guard.cohort(path.read_text(encoding="utf-8"), current.rows)
                except ValueError:
                    print("Preview automatic repair: python3 -B scripts/agent_work.py repair",path.name)
                    continue
                print("BLOCK", len(ids), "planned; open:", *[k for k in ids if current.rows[k]["status"] != "met"])
                print("Checkpoint after each round: agent_work.py checkpoint", path.name, "ID ARTIFACT FINDING")
        history = guard.History(git("rev-parse","--absolute-git-dir").strip())
        if history.path.exists():
            for event in history.events()[-3:]:
                print("Recent work:", event["kind"], event.get("focus", ""), event.get("out", ""),
                      "pending", len(event.get("pending", [])))
        for file in ("CURRENT_STATE", "NEXT_WORK", "KNOWN_ISSUES", "ENGINEERING_LESSONS"):
            if (ROOT / DOC / f"{file}.md").is_file():
                print(f"{DOC}/{file}.md")
        print(git("status", "--short"), end="")
        return
    if args.action in ("summary", "checkpoint"):
        if not re.fullmatch(r"[0-9]{8}T[0-9]{6}Z.md", args.session):
            raise ValueError("use the generated session filename without directory")
        body = current.read(f"{SESSIONS}/{args.session}")
        if args.action == "checkpoint":
            ids = guard.cohort(body, current.rows)
            remaining = {k for k in ids if current.rows[k]["status"] != "met"}
            history = guard.History(git("rev-parse","--absolute-git-dir").strip())
            history.checkpoint(args.session, ids, args.focus, args.artifact, args.finding, remaining)
            return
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
                      criteria=[dict.fromkeys(FIELDS, "") | {"verdict": "NOT RUN", "basis": "", "probes": []}])
        create(f"{MATRIX}/{key}.json", json.dumps(matrix, indent=2, ensure_ascii=False) + "\n")
        return
    for key in args.ids:
        if key not in current.rows:
            raise ValueError(f"unknown ID {key}")
    for path in (ROOT / SESSIONS).glob("[0-9]*.md"):
        if "Статус — в работе" in path.read_text(encoding="utf-8"):
            raise ValueError(f"unfinished session {path.name}: resume it before starting another")
    if git("status","--porcelain","--","."):
        raise ValueError("commit previous work first; do not create a manual session")
    names=guard.session_names(current)
    if names:
        verify_closed(names[-1],revision("HEAD"))
    now = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    if (ROOT / SESSIONS / (now+".md")).exists():
        raise ValueError("timestamp already used; retry next second")
    heading = [f"# Проход {now}", "", f"База Git — {revision('HEAD')}",
               f"Реестр на старте — {dict(Counter(r['status'] for r in current.rows.values()))}",
               "План — " + ", ".join(dict.fromkeys(args.ids))]
    if args.small_reason:
        heading.append("Причина малого блока — " + " ".join(args.small_reason.split()))
    guard.cohort("\n".join(heading), current.rows)
    template = (ROOT / SESSIONS / "TEMPLATE.md").read_text(encoding="utf-8")
    create(f"{SESSIONS}/{now}.md", "\n".join(heading) + "\n\n" + template)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"agent-work: {error}")
