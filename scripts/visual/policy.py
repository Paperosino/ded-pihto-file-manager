"""One decision point for visual differences. Functional errors always take precedence."""
import hashlib
import json
import os
from pathlib import Path
import re

from catalog import evaluate, manifest, verify

ROOT = Path(__file__).resolve().parents[2]
MODES = ("development", "review", "release")
SUITES = ("components", "product-ru", "product-en", "rtl-ru", "rtl-en", "rtl-ar")


def configure(parser):
    parser.add_argument("--mode", type=str.lower, choices=MODES,
                        help="Default: HICS_VISUAL_MODE or development")


def mode(value=None):
    raw = value if value is not None else os.getenv("HICS_VISUAL_MODE", "development")
    selected = raw.strip().lower()
    if selected not in MODES:
        raise ValueError(f"Unknown visual mode {raw!r}, expected {MODES}")
    locked = os.getenv("HICS_VISUAL_LOCK", "").strip().lower()
    if locked and locked != selected:
        raise ValueError(f"CI requires visual mode {locked}")
    return selected


def stable():
    """A scope is a whole suite or an explicit scene/profile directory."""
    entries = os.getenv("HICS_VISUAL_STABLE", "").split(",")
    result = {key: set() for key in SUITES}
    for entry in entries:
        suite, sep, prefix = entry.strip().partition("/")
        if suite not in SUITES or (sep and not re.fullmatch(r"[a-zA-Z0-9_-]+", prefix)):
            raise ValueError("Release requires HICS_VISUAL_STABLE: components,product-ru,product-en,rtl-ru,rtl-en,rtl-ar or suite/scene")
        result[suite].add(prefix)
    return result


def trusted(folder):
    """Unprovisioned is distinct from an invalid signature."""
    if not folder.exists():
        return False
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError(f"Invalid visual library {folder}")
    if not (folder/"manifest.json.sig").exists() or not os.getenv("HICS_VISUAL_SIGNERS", "").strip():
        return False
    verify(folder)
    return True


def documented(path, fingerprint, targets):
    if not path.is_file() or path.is_symlink():
        return False
    data = json.loads(path.read_text())
    return (isinstance(data, dict) and data.get("fingerprint") == fingerprint
            and data.get("decision") == "accept" and data.get("targets") == targets
            and all(isinstance(data.get(k), str) and len(data[k].strip()) >= 12
                    and not data[k].strip().lower().startswith(("todo", "tbd", "заполнить"))
                    for k in ("reason", "inspection", "evidence")))


def decide(suite, candidate, out, *, selected=None, errors=(), differences=(),
           previous=None, root=ROOT):
    selected = mode(selected)
    if suite not in SUITES:
        raise ValueError(suite)
    scopes = stable()[suite] if selected == "release" else set()
    library = root/"visual-baselines"/suite
    files = json.loads(manifest(candidate))["frames"]
    signed = trusted(library)
    mismatches = []
    blockers = list(errors)
    if signed:
        mismatches = evaluate(library, candidate, out/"against-approved")
    # REQ-TEST-132: cached build history is informational only and must not
    # change the correctness verdict or review targets between cold/warm runs.
    changes = sorted(set(mismatches))
    if selected == "release" and scopes:
        if not signed:
            blockers.append(f"{suite}: signed references and external reviewer trust required")
        else:
            for scope in sorted(scopes):
                def included(name):
                    return not scope or name.startswith(scope+"/")
                if not any(map(included, files)):
                    blockers.append(f"stable scene not captured: {suite}/{scope}")
                blockers.extend("stable frame differs: "+k for k in mismatches if included(k))
    review = "not-required"
    if selected == "review" and not blockers:
        # Without a comparison source inspect the first capture as a whole.
        # REQ-TEST-132: a cold-cache run (no previous history) and a warm run
        # must reach the same review decision.  Without a signed reference every
        # captured frame is inspected; history only accelerates nothing here.
        targets = changes if signed else sorted(files)
        if targets:
            payload = dict(suite=suite, frames=files, targets=targets,
                           reference=hashlib.sha256(manifest(library)).hexdigest() if signed else None)
            fingerprint = hashlib.sha256(json.dumps(payload, sort_keys=True).encode()).hexdigest()
            path = root/"docs/implementation/visual-reviews"/(suite+".json")
            if documented(path, fingerprint, targets):
                review = "documented"
            else:
                review = "required"
                template = dict(fingerprint=fingerprint, decision="", reason="", inspection="",
                                evidence="", targets=targets)
                (out/"review-request.json").write_text(json.dumps(template,indent=2))
                blockers.append(f"document visual inspection in {path}, see review-request.json")
    status = "FAIL" if blockers else "PASS"
    baseline = "UNREVIEWED" if not signed else ("DIFF" if mismatches else "MATCH")
    report = dict(suite=suite, mode=selected, status=status, reference=baseline,
                  stable=sorted(scopes), changes=changes, review=review, blockers=blockers)
    (out/"policy.json").write_text(json.dumps(report,indent=2,ensure_ascii=False))
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
            summary.write(f"### {suite} · {selected} · {status}\n"
                          f"Эталон `{baseline}` · различий {len(changes)} · разбор `{review}`\n")
            if selected == "development" and not signed:
                summary.write("Эталона нет. Подпись и повторный прогон не требуются.\n")
    print(f"VISUAL {selected} {suite}: {status}; reference={baseline}; "
          f"changes={len(changes)}; review={review}")
    if selected == "development" and not signed:
        print("INFO: no trusted baseline. Continue development; no signature or retry needed.")
    for reason in blockers:
        print("BLOCK:", reason)
    return report
