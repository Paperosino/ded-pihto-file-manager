"""Local throughput guard. No access to chat history and no authority to issue PASS."""
import fcntl
import hashlib
import json
from pathlib import Path
import re
import time

MINIMUM = 20
SESSIONS = "docs/implementation/sessions"


def cohort(body, rows):
    line = re.findall(r"^План — (.*)$", body, re.M)
    if len(line) != 1:
        raise ValueError("one session plan required")
    ids = [s.strip() for s in line[0].split(",")]
    if len(set(ids)) != len(ids) or any(k not in rows for k in ids):
        raise ValueError("duplicate or unknown ID in session plan")
    reason = re.search(r"^Причина малого блока — (.*)$", body, re.M)
    if len(ids) < MINIMUM and (not reason or len(" ".join(reason[1].split())) < 24):
        raise ValueError("plan 20+ unique IDs or document --small-reason (24+ characters)")
    return ids


def check_sessions(current, base):
    new, old_names = current.matrices(SESSIONS), base.matrices(SESSIONS)
    for name in sorted(new | old_names):
        if not re.fullmatch(r"[0-9]{8}T[0-9]{6}Z.md", name):
            continue
        path = f"{SESSIONS}/{name}"
        if name not in new:
            raise ValueError(f"session history removed: {name}")
        body = current.read(path)
        if name in old_names:
            old = base.read(path)
            if old == body:
                continue
            # The manually created header was fixed in the following commit.
            # Only recognize this exact old blob as a comparison base.
            if (name=="20261218T114245Z.md" and
                    hashlib.sha256(old.encode()).hexdigest()=="a5789a546956ae44116115e41ebb5d1cb75f9888c8168ded6e59f863995869f3"):
                old=normalize(old,base.rows,base.ref,"Historical nine-item operational cohort")
            if not set(cohort(old, base.rows)).issubset(cohort(body, current.rows)):
                raise ValueError(f"session scope silently reduced: {name}")
        try:
            ids = cohort(body, current.rows)
        except ValueError as exc:
            raise ValueError(f"{name}: {exc}. Preview: python3 -B scripts/agent_work.py repair {name}. "
                             "Commit and verify the preceding block separately before --apply.") from exc
        print("BLOCK", name, len(ids), "planned; no met quota")


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class History:
    def __init__(self, gitdir):
        self.path = Path(gitdir) / "hics-work-guard.jsonl"

    def events(self, event=None):
        with self.path.open("a+", encoding="utf-8") as stream:
            fcntl.flock(stream, fcntl.LOCK_EX)
            stream.seek(0)
            rows = [json.loads(line) for line in stream if line.strip()]
            if event:
                row = dict(event, time=time.time())
                if len(rows) >= 512:
                    stream.seek(0)
                    stream.truncate()
                    for old in rows[-255:]:
                        print(json.dumps(old), file=stream)
                print(json.dumps(row), file=stream)
                rows.append(row)
            return rows

    def checkpoint(self, session, ids, focus, evidence, finding, remaining):
        if focus not in ids or len(finding.strip()) < 16 or not evidence.is_file() or not evidence.stat().st_size:
            raise ValueError("need a planned ID, a nonempty artifact and a concrete finding")
        fingerprint = file_hash(evidence)
        normalized = " ".join(finding.lower().split())
        rows = self.events(dict(kind="checkpoint", session=session, focus=focus,
                                artifact=fingerprint, finding=digest(normalized)))
        rounds = [r for r in rows if r.get("session") == session]
        streak = []
        for row in reversed(rounds):
            if row["focus"] != focus:
                break
            streak.append(row)
        other = [k for k in ids if k != focus and k in remaining]
        repeated = any(r["artifact"] == fingerprint or r["finding"] == digest(normalized)
                       for r in streak[1:])
        print("FOCUS", focus, "consecutive", len(streak), "other open", *other)
        if repeated or len(streak) >= 3:
            action = "SWITCH" if other else "REPLAN"
            raise ValueError(f"{action}: record blocker and next hypothesis; no status promotion")
        print("CHECKPOINT only; not acceptance")

    def before(self, key):
        recent = [r for r in self.events() if r.get("key") == key and
                  0 <= time.time()-r["time"] < 86400]
        if not recent:
            return
        last = recent[-1]
        if last["kind"] == "review":
            out = Path(last["out"])
            if (out/"review.json").is_file() and (out/"result.json").is_file():
                raise ValueError(f"REVIEW PENDING: inspect frames then --finish {out}; --fresh for invalid artifacts")
        if last["kind"] == "diagnostic" and len(recent) >= 2 and recent[-2]["kind"] == "diagnostic":
            raise ValueError(f"REPLAN: identical diagnostics already available at {last['out']}; "
                             "change hypothesis or --fresh for an intentional repeat")
        if last["kind"] == "fail":
            if len(recent) >= 2 and recent[-2].get("failed") == last["failed"]:
                raise ValueError(f"REPLAN: repeated failure {last['failed']} at {last['out']}; "
                                 "isolate the cause, switch ID or --fresh after changing the setup")
            print("RETRY: inspect previous failure", last["out"])

    def report(self, key, out, kind, requested, pending):
        steps = json.loads((out/"steps.json").read_text()) if (out/"steps.json").exists() else {}
        failed = [s for s,v in steps.items() if v.get("status") == "FAIL"]
        reused = [s for s,v in steps.items() if v.get("reused")]
        capture = out/"capture.log"
        cases = sum(line.startswith("REUSE ") for line in capture.read_text(errors="replace").splitlines()) if capture.exists() else 0
        report=out/"capture-cache.json"
        capture_state="not-planned"
        if report.exists():
            capture_state={name:r["state"] for name,r in json.loads(report.read_text())["cases"].items()}
        elif (out/"plan.json").is_file() and any(
                "capture" in p["stages"] for p in json.loads((out/"plan.json").read_text())["plans"].values()):
            capture_state="uncached" if "capture" in steps else "not-reached"
        record = dict(key=key, kind=kind, out=str(out), requested=requested, pending=pending,
                      capture_state=capture_state,
                      reused_receipts=sorted(set(requested)-set(pending)),
                      failed=failed, reused=reused, cached_cases=cases)
        (out/"work-summary.json").write_text(json.dumps(record, indent=2)+"\n")
        if kind != "ci":
            self.events(record)
            if (out/"plan.json").is_file():
                automatic(self,key,kind,pending,steps,out)
        print("WORK", kind, "requested", len(requested), "pending", len(pending),
              "cached stages", len(reused), "cached scenes", cases)


def session_names(snapshot):
    return sorted(n for n in snapshot.matrices(SESSIONS) if re.fullmatch(r"[0-9]{8}T[0-9]{6}Z.md", n))


def active(body):
    matches = re.findall(r"^Статус — (в работе|завершён|завершен)(?:[. ]|$)", body, re.M)
    if len(matches) != 1:
        raise ValueError("one explicit session status required")
    return matches[0] == "в работе"


def normalize(body, rows, base, reason=None):
    """Repair unambiguous human headers only. Never infer a completed review."""
    active(body)
    lines = re.findall(r"^План — (.*)$", body, re.M)
    if len(lines) != 1:
        raise ValueError("ambiguous session plan")
    if not re.fullmatch(r"REQ-[A-Z0-9]+-\d{3}(?:,\s*REQ-[A-Z0-9]+-\d{3})*", lines[0]):
        count = re.match(r"(\d+) partial\b", lines[0])
        status = next(line for line in body.splitlines() if line.startswith("Статус — "))
        ids = re.findall(r"\bREQ-[A-Z0-9]+-\d{3}\b", status)
        if not count or len(ids) != int(count[1]):
            raise ValueError("cannot derive exact IDs; preserve original plan")
        body = body.replace("План — "+lines[0], "Описание плана — "+lines[0])
        body = "План — "+", ".join(ids)+"\n"+body
        if not reason and set(ids)=={k for k,r in rows.items() if r["status"]=="partial"}:
            reason = "Включены все оставшиеся partial текущего реестра"
    if not re.search(r"^База Git — ",body,re.M):
        body = "База Git — "+base+"\n"+body
    if reason and not re.search(r"^Причина малого блока — ",body,re.M):
        body = "Причина малого блока — "+" ".join(reason.split())+"\n"+body
    cohort(body,rows)
    return body


def check_transition(previous,current,parent):
    before, after = session_names(previous), session_names(current)
    if before!=["20261217T201825Z.md"] or after!=before+["20261218T114245Z.md"]:
        raise ValueError("unexpected legacy session set")
    first=current.read(f"{SESSIONS}/{before[0]}")
    second=current.read(f"{SESSIONS}/{after[1]}")
    if active(first) or not active(second) or f"База Git — {parent}\n" not in second:
        raise ValueError("invalid legacy transition")
    print("LEGACY transition verified against repaired journal")


def boundary(previous, current, previous_commit):
    """Only a committed closed predecessor may precede a newly opened block."""
    before, after = session_names(previous), session_names(current)
    added = set(after)-set(before)
    if len(added)>1:
        raise ValueError("commit one session before opening another")
    if added:
        name = added.pop()
        if before and (name <= before[-1] or active(previous.read(f"{SESSIONS}/{before[-1]}"))):
            raise ValueError("previous session must be closed in an earlier commit")
        body=current.read(f"{SESSIONS}/{name}")
        # A session may have intermediate commits before its final journal entry.
        bases = re.findall(r"^База Git — ([0-9a-f]{40,64})$",body,re.M)
        if len(bases)!=1:
            raise ValueError("missing session base: use agent_work.py repair")
        if before and bases[0]!=previous_commit:
            raise ValueError("commit the new session header directly after its base")
    for name in set(before)&set(after):
        path=f"{SESSIONS}/{name}"
        old=previous.read(path)
        if current.read(path)!=old and not active(old):
            raise ValueError(f"closed session is immutable: {name}")
    if sum(active(current.read(f"{SESSIONS}/{n}")) for n in after)>1:
        raise ValueError("multiple active sessions")


def automatic(history, key, kind, pending, steps, out):
    """Use actual stage outcomes, not a change of wording or timestamp."""
    plans=json.loads((out/"plan.json").read_text())["plans"]
    for ident in pending:
        plan=plans[ident]
        results = {stage:steps[stage]["status"] for stage in plan["stages"] if stage in steps}
        hashes = {s:steps[s].get("log") for s in results}
        rows=history.events(dict(kind="auto",focus=ident,run=key,out=str(out),result=kind,
                                 artifact=digest([plan,results,hashes]),stages=results))
        attempts=[r for r in rows if r.get("kind")=="auto" and r["focus"]==ident]
        failed=[s for s,v in results.items() if v=="FAIL"]
        if failed and len(attempts)>=3 and all(
                [s for s,v in r["stages"].items() if v=="FAIL"]==failed for r in attempts[-3:]):
            print("SWITCH",ident,"same failed stages across three checkpoints:",*failed)
