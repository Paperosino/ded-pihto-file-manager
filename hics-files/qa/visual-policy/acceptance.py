#!/usr/bin/env python3
"""Independent acceptance for REQ-TEST-132 (cold vs warm visual policy).

REQ-TEST-132: a cache (here: visual history) MUST NOT affect correctness; a run
with a cold cache MUST produce the same result.  This script builds disposable
checkouts with real PNG frames and calls the real
``scripts/visual/policy.py::decide`` in review mode twice for the same frames:
once cold (``previous=None``) and once warm (``previous="commit"``).  It then
compares the complete decision -- status, review, reference, changes, blockers,
review targets and the bound fingerprint -- and also exercises a signed
baseline (matching, caller-supplied history difference that must be ignored,
changed frame and a documented review) so the cache-independence claim is not
limited to the unsigned path.  History differences MUST NOT become ``changes``
or prune review targets: unsigned review inspects every captured frame, while
a signed review targets only actual mismatches.  A changed frame MUST still
change the bound fingerprint in unsigned review and MUST be blocked and
reported as a diff against a signed baseline.

Everything is written below a temporary directory on disk (resolved from
TMPDIR, default /var/tmp); the repository, product, scripts and registry are
never modified or read for status.  Missing runtime prerequisites (PIL, numpy,
ssh-keygen) are reported as FAIL, not silently skipped.

Usage:  python3 -B qa/visual-policy/acceptance.py [--root DIR] [--skip-self-test]
Exit:   0 every check passed, 1 at least one FAIL/GAP, 2 bad arguments.
"""
from __future__ import annotations

import argparse
import contextlib
import importlib
import io
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

# Importing scripts/visual/policy.py must not leave __pycache__ in the checkout.
sys.dont_write_bytecode = True

IDS = ("REQ-TEST-132",)
SUITE = "product-ru"
FRAMES = (
    ("ACL/one.png", (0, 0, 0)),
    ("Search/two.png", (40, 80, 120)),
)
CHANGED_FRAME = "ACL/one.png"
CHANGED_COLOUR = (255, 255, 255)


class Report:
    def __init__(self) -> None:
        self.lines: list[tuple[str, str, str, str]] = []
        self.failures = 0
        self.passes = 0

    def pass_(self, rid: str, name: str, detail: str) -> None:
        self.passes += 1
        self.lines.append(("PASS", rid, name, detail))

    def fail(self, rid: str, name: str, detail: str) -> None:
        self.failures += 1
        self.lines.append(("FAIL", rid, name, detail))

    def check(self, rid: str, name: str, ok: bool, pass_detail: str,
              fail_detail: str) -> bool:
        if ok:
            self.pass_(rid, name, pass_detail)
        else:
            self.fail(rid, name, fail_detail)
        return ok

    def emit(self) -> int:
        for status, rid, name, detail in self.lines:
            print(f"{status} {rid} {name}: {detail}", flush=True)
        print(
            f"SUMMARY visual-policy: {self.passes} PASS, {self.failures} FAIL/GAP; "
            f"{len(IDS)} ids covered",
            flush=True,
        )
        return 1 if self.failures else 0


def require(problems: list[str], condition: bool, message: str) -> bool:
    """Record a failed invariant and keep evaluating so the report is complete."""
    if not condition:
        problems.append(message)
    return condition


def is_sha256(value: object) -> bool:
    return (isinstance(value, str) and len(value) == 64
            and all(ch in "0123456789abcdef" for ch in value))


def diff_keys(left: dict, right: dict) -> list[str]:
    keys = sorted(set(left) | set(right))
    return [key for key in keys if left.get(key) != right.get(key)]


def paint(folder: Path, relative: str, colour) -> Path:
    """Write a real, decodable RGB PNG frame under the disposable fixture."""
    from PIL import Image
    path = folder / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.new("RGB", (64, 64), colour).save(path)
    return path


def observe(policy, root: Path, candidate: Path, out: Path, *, previous,
            differences=()):
    """Run policy.decide once and capture every decision field plus its files."""
    out.mkdir(parents=True, exist_ok=False)
    with contextlib.redirect_stdout(io.StringIO()):
        report = policy.decide(
            SUITE, candidate, out, selected="review",
            differences=tuple(differences), previous=previous, root=root,
        )
    request_path = out / "review-request.json"
    request_exists = request_path.is_file()
    request = (json.loads(request_path.read_text(encoding="utf-8"))
               if request_exists else None)
    persisted = json.loads((out / "policy.json").read_text(encoding="utf-8"))
    problems: list[str] = []
    if persisted != report:
        problems.append("policy.json does not equal the dict returned by decide")
    snapshot = {
        "status": report.get("status"),
        "review": report.get("review"),
        "reference": report.get("reference"),
        "changes": list(report.get("changes", [])),
        "blockers": list(report.get("blockers", [])),
        "targets": None if request is None else request.get("targets"),
        "fingerprint": None if request is None else request.get("fingerprint"),
    }
    return snapshot, request, request_exists, problems


def check_unsigned(policy, report: Report, base: Path) -> None:
    """Unsigned review targets/fingerprint must not depend on previous history."""
    os.environ.pop("HICS_VISUAL_SIGNERS", None)
    with tempfile.TemporaryDirectory(dir=str(base),
                                     prefix="qa-visual-policy-unsigned-") as tmp:
        root = Path(tmp)
        candidate = root / "candidate"
        for name, colour in FRAMES:
            paint(candidate, name, colour)
        targets = sorted(name for name, _colour in FRAMES)

        # 1. No caller-supplied differences: every captured frame is inspected.
        cold = observe(policy, root, candidate, root / "out-plain-cold", previous=None)
        warm = observe(policy, root, candidate, root / "out-plain-warm", previous="commit")
        problems: list[str] = []
        for label, outcome in (("cold", cold), ("warm", warm)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, exists,
                    f"{label}: review-request.json missing for unsigned review")
            require(problems, snap["status"] == "FAIL",
                    f"{label}: unsigned review status={snap['status']!r}, expected FAIL while review is required")
            require(problems, snap["review"] == "required",
                    f"{label}: unsigned review review={snap['review']!r}, expected required")
            require(problems, snap["reference"] == "UNREVIEWED",
                    f"{label}: unsigned review reference={snap['reference']!r}, expected UNREVIEWED")
            require(problems, snap["changes"] == [],
                    f"{label}: unsigned review changes={snap['changes']!r}, expected [] without a signed baseline")
            require(problems, snap["targets"] == targets,
                    f"{label}: unsigned review targets={snap['targets']!r}, expected all frames {targets!r}")
            require(problems, is_sha256(snap["fingerprint"]),
                    f"{label}: fingerprint is not a sha256 hex digest")
        if cold[0] != warm[0]:
            problems.append("cold/warm snapshots differ in "
                            + ",".join(diff_keys(cold[0], warm[0])))
        if cold[1] != warm[1]:
            problems.append("cold/warm review-request.json bodies differ")
        original_fingerprint = cold[0]["fingerprint"]
        report.check(
            "REQ-TEST-132", "unsigned-review-cold-warm", not problems,
            f"real PNG frames {targets!r} in a disposable root: decide(..., selected='review') "
            f"with previous=None (cold) and previous='commit' (warm) both returned status=FAIL, "
            f"review=required, reference=UNREVIEWED, changes=[], identical targets=all frames and an "
            f"identical sha256 fingerprint; review-request.json bodies are equal across cold/warm",
            "; ".join(problems),
        )

        # 2. Caller-supplied history differences must not become changes, shrink
        #    unsigned targets, or alter the decision.
        cold_diff = observe(policy, root, candidate, root / "out-diff-cold",
                            previous=None, differences=(CHANGED_FRAME,))
        warm_diff = observe(policy, root, candidate, root / "out-diff-warm",
                            previous="commit", differences=(CHANGED_FRAME,))
        problems = []
        for label, outcome in (("cold", cold_diff), ("warm", warm_diff)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, exists,
                    f"{label}: review-request.json missing for unsigned review with differences")
            require(problems, snap["status"] == "FAIL",
                    f"{label}: unsigned differences status={snap['status']!r}, expected FAIL")
            require(problems, snap["review"] == "required",
                    f"{label}: unsigned differences review={snap['review']!r}, expected required")
            require(problems, snap["changes"] == [],
                    f"{label}: unsigned differences changes={snap['changes']!r}, expected [] because history is ignored")
            require(problems, snap["targets"] == targets,
                    f"{label}: unsigned differences targets={snap['targets']!r}, expected all frames {targets!r}")
            require(problems, is_sha256(snap["fingerprint"]),
                    f"{label}: unsigned differences fingerprint is not a sha256 hex digest")
        if cold_diff[0] != warm_diff[0]:
            problems.append("cold/warm snapshots differ in "
                            + ",".join(diff_keys(cold_diff[0], warm_diff[0])))
        if cold_diff[1] != warm_diff[1]:
            problems.append("cold/warm review-request.json bodies differ")
        report.check(
            "REQ-TEST-132", "unsigned-review-history-ignored-cold-warm", not problems,
            f"same unsigned fixture with differences=[{CHANGED_FRAME!r}]: cold and warm both ignore "
            f"history (changes=[]), keep targets=all frames (history differences do not prune the "
            f"inspection set), and return status=FAIL with equal fingerprints",
            "; ".join(problems),
        )

        # 3. Changed pixels must still change the fingerprint and require review.
        paint(candidate, CHANGED_FRAME, CHANGED_COLOUR)
        cold_change = observe(policy, root, candidate, root / "out-changed-cold",
                              previous=None)
        warm_change = observe(policy, root, candidate, root / "out-changed-warm",
                              previous="commit")
        problems = []
        for label, outcome in (("cold", cold_change), ("warm", warm_change)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, exists,
                    f"{label}: review-request.json missing after changing {CHANGED_FRAME}")
            require(problems, snap["status"] == "FAIL",
                    f"{label}: changed unsigned frame status={snap['status']!r}, expected FAIL")
            require(problems, snap["review"] == "required",
                    f"{label}: changed unsigned frame review={snap['review']!r}, expected required")
            require(problems, snap["targets"] == targets,
                    f"{label}: changed unsigned frame targets={snap['targets']!r}, expected all frames {targets!r}")
            require(problems, is_sha256(snap["fingerprint"]),
                    f"{label}: changed unsigned frame fingerprint is not a sha256 hex digest")
            require(problems, snap["fingerprint"] != original_fingerprint,
                    f"{label}: changed pixels did not change the review fingerprint")
        if cold_change[0] != warm_change[0]:
            problems.append("cold/warm snapshots differ in "
                            + ",".join(diff_keys(cold_change[0], warm_change[0])))
        if cold_change[1] != warm_change[1]:
            problems.append("cold/warm review-request.json bodies differ")
        report.check(
            "REQ-TEST-132", "unsigned-changed-frame-cold-warm", not problems,
            f"repainting {CHANGED_FRAME} black->white in the unsigned fixture: cold and warm both "
            f"stay status=FAIL/review=required with targets=all frames, and the bound fingerprint "
            f"changes relative to the original frames",
            "; ".join(problems),
        )


def sign_library(root: Path, candidate: Path, library: Path) -> str:
    """Create a signed library matching the candidate; return HICS_VISUAL_SIGNERS."""
    from catalog import manifest
    for name, colour in FRAMES:
        paint(candidate, name, colour)
        paint(library, name, colour)
    manifest_path = library / "manifest.json"
    manifest_path.write_bytes(manifest(library))
    key = root / "qa-visual-policy-ed25519"
    keygen = subprocess.run(
        ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(key)],
        text=True, capture_output=True,
    )
    if keygen.returncode != 0:
        raise RuntimeError("ssh-keygen key generation failed: "
                           + (keygen.stderr or "").strip())
    sign = subprocess.run(
        ["ssh-keygen", "-Y", "sign", "-n", "hics-visual-v1", "-f", str(key),
         str(manifest_path)],
        text=True, capture_output=True,
    )
    if sign.returncode != 0:
        raise RuntimeError("ssh-keygen signing failed: " + (sign.stderr or "").strip())
    public = key.with_suffix(".pub").read_text(encoding="utf-8").strip()
    return "visual-reviewer " + public


def check_signed(policy, report: Report, base: Path) -> None:
    """Signed-baseline decisions must also be independent of previous history."""
    with tempfile.TemporaryDirectory(dir=str(base),
                                     prefix="qa-visual-policy-signed-") as tmp:
        root = Path(tmp)
        candidate = root / "candidate"
        library = root / "visual-baselines" / SUITE
        os.environ["HICS_VISUAL_SIGNERS"] = sign_library(root, candidate, library)
        targets = sorted(name for name, _colour in FRAMES)

        # 1. Matching signed baseline: no review, no targets, no fingerprint.
        clean_cold = observe(policy, root, candidate, root / "out-clean-cold",
                             previous=None)
        clean_warm = observe(policy, root, candidate, root / "out-clean-warm",
                             previous="commit")
        problems: list[str] = []
        for label, outcome in (("cold", clean_cold), ("warm", clean_warm)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, not exists,
                    f"{label}: review-request.json unexpectedly written for a matching signed baseline")
            require(problems, snap["status"] == "PASS",
                    f"{label}: matching signed baseline status={snap['status']!r}, expected PASS")
            require(problems, snap["reference"] == "MATCH",
                    f"{label}: matching signed baseline reference={snap['reference']!r}, expected MATCH")
            require(problems, snap["review"] == "not-required",
                    f"{label}: matching signed baseline review={snap['review']!r}, expected not-required")
            require(problems, snap["changes"] == [],
                    f"{label}: matching signed baseline changes={snap['changes']!r}, expected []")
            require(problems, snap["targets"] is None and snap["fingerprint"] is None,
                    f"{label}: uncompared signed baseline must not bind a review request")
        if clean_cold[0] != clean_warm[0]:
            problems.append("cold/warm clean signed snapshots differ in "
                            + ",".join(diff_keys(clean_cold[0], clean_warm[0])))
        for label, out_name in (("cold", "out-clean-cold"), ("warm", "out-clean-warm")):
            report_path = root / out_name / "against-approved" / "report.json"
            if not report_path.is_file():
                problems.append(f"{label}: against-approved/report.json missing for signed baseline")
            else:
                compared = json.loads(report_path.read_text(encoding="utf-8"))
                if sorted(compared) != targets:
                    problems.append(f"{label}: signed comparison covered {sorted(compared)!r}, expected {targets!r}")
                bad = sorted(key for key, value in compared.items() if value.get("error"))
                if bad:
                    problems.append(f"{label}: matching frames reported comparison errors for {bad!r}")
        report.check(
            "REQ-TEST-132", "signed-baseline-cold-warm", not problems,
            f"disposable signed baseline (ephemeral ed25519 key, manifest signed for "
            f"hics-visual-v1) matching the two real PNG candidate frames: cold and warm both "
            f"returned status=PASS, reference=MATCH, review=not-required, changes=[], no "
            f"review-request.json and no comparison errors",
            "; ".join(problems),
        )

        # 2. Signed baseline with a caller-supplied history difference: history
        #    must not become changes or review targets; the matching signed
        #    verdict must equal the clean signed verdict.
        cold_hist = observe(policy, root, candidate, root / "out-history-cold",
                            previous=None, differences=(CHANGED_FRAME,))
        warm_hist = observe(policy, root, candidate, root / "out-history-warm",
                            previous="commit", differences=(CHANGED_FRAME,))
        problems = []
        for label, outcome, clean in (
            ("cold", cold_hist, clean_cold),
            ("warm", warm_hist, clean_warm),
        ):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, not exists,
                    f"{label}: review-request.json unexpectedly written for matching signed baseline with ignored history")
            require(problems, snap["status"] == "PASS",
                    f"{label}: signed history status={snap['status']!r}, expected PASS for identical pixels")
            require(problems, snap["review"] == "not-required",
                    f"{label}: signed history review={snap['review']!r}, expected not-required")
            require(problems, snap["reference"] == "MATCH",
                    f"{label}: signed history reference={snap['reference']!r}, expected MATCH for identical pixels")
            require(problems, snap["changes"] == [],
                    f"{label}: signed history changes={snap['changes']!r}, expected [] because history is ignored")
            require(problems, snap["targets"] is None and snap["fingerprint"] is None,
                    f"{label}: signed history must not bind a review target/fingerprint "
                    f"(targets={snap['targets']!r}, fingerprint={snap['fingerprint']!r})")
            if outcome[0] != clean[0]:
                problems.append(f"{label}: signed history snapshot differs from clean signed snapshot in "
                                + ",".join(diff_keys(clean[0], outcome[0])))
        if cold_hist[0] != warm_hist[0]:
            problems.append("cold/warm signed history snapshots differ in "
                            + ",".join(diff_keys(cold_hist[0], warm_hist[0])))
        if cold_hist[1] != warm_hist[1]:
            problems.append("cold/warm signed history review-request.json bodies differ")
        report.check(
            "REQ-TEST-132", "signed-history-ignored-cold-warm", not problems,
            f"signed baseline plus differences=[{CHANGED_FRAME!r}]: cold and warm both ignore history "
            f"(changes=[], targets=None, fingerprint=None), return status=PASS/reference=MATCH/"
            f"review=not-required with no review request, and equal the clean signed snapshots",
            "; ".join(problems),
        )

        # 3. A genuinely changed frame must still diff and block.
        paint(candidate, CHANGED_FRAME, CHANGED_COLOUR)
        changed_cold = observe(policy, root, candidate, root / "out-changed-cold",
                               previous=None)
        changed_warm = observe(policy, root, candidate, root / "out-changed-warm",
                               previous="commit")
        problems = []
        for label, outcome in (("cold", changed_cold), ("warm", changed_warm)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, exists,
                    f"{label}: review-request.json missing for a changed signed frame")
            require(problems, snap["status"] == "FAIL",
                    f"{label}: changed signed frame status={snap['status']!r}, expected FAIL")
            require(problems, snap["reference"] == "DIFF",
                    f"{label}: changed signed frame reference={snap['reference']!r}, expected DIFF")
            require(problems, snap["review"] == "required",
                    f"{label}: changed signed frame review={snap['review']!r}, expected required")
            require(problems, snap["changes"] == [CHANGED_FRAME],
                    f"{label}: changed signed frame changes={snap['changes']!r}, expected [{CHANGED_FRAME!r}]")
            require(problems, snap["targets"] == [CHANGED_FRAME],
                    f"{label}: changed signed frame targets={snap['targets']!r}, expected [{CHANGED_FRAME!r}]")
            require(problems, is_sha256(snap["fingerprint"]),
                    f"{label}: changed signed frame fingerprint is not a sha256 hex digest")
        if changed_cold[0] != changed_warm[0]:
            problems.append("cold/warm changed signed snapshots differ in "
                            + ",".join(diff_keys(changed_cold[0], changed_warm[0])))
        if changed_cold[1] != changed_warm[1]:
            problems.append("cold/warm changed signed review-request.json bodies differ")
        clean_snap = clean_cold[0]
        changed_snap = changed_cold[0]
        for key in ("status", "reference", "changes", "targets", "fingerprint"):
            require(problems, changed_snap[key] != clean_snap[key],
                    f"changed frame did not differ from the clean signed verdict in {key}: "
                    f"both {changed_snap[key]!r}")
        changed_report = root / "out-changed-cold" / "against-approved" / "report.json"
        if not changed_report.is_file():
            problems.append("against-approved/report.json missing after the changed frame")
        else:
            compared = json.loads(changed_report.read_text(encoding="utf-8"))
            if not compared.get(CHANGED_FRAME, {}).get("error"):
                problems.append(f"against-approved report has no mismatch error for {CHANGED_FRAME}")
        report.check(
            "REQ-TEST-132", "signed-changed-frame-cold-warm", not problems,
            f"repainting {CHANGED_FRAME} against the signed baseline: cold and warm both returned "
            f"status=FAIL, reference=DIFF, changes=targets=[{CHANGED_FRAME!r}] and an equal "
            f"fingerprint; the verdict differs from the clean PASS/MATCH case and the comparison "
            f"report records a mismatch error",
            "; ".join(problems),
        )

        # 4. A documented accept record stays cache-independent.
        request = changed_cold[1]
        record = root / "docs" / "implementation" / "visual-reviews" / f"{SUITE}.json"
        record.parent.mkdir(parents=True, exist_ok=True)
        note = dict(request or {})
        note.update(
            decision="accept",
            reason="Cold and warm visual policy must keep one review binding",
            inspection="Inspected the temporary changed frame against its signed baseline",
            evidence="qa/visual-policy/acceptance.py disposable review record",
        )
        record.write_text(json.dumps(note, indent=2), encoding="utf-8")
        doc_cold = observe(policy, root, candidate, root / "out-documented-cold",
                           previous=None)
        doc_warm = observe(policy, root, candidate, root / "out-documented-warm",
                           previous="commit")
        problems = []
        for label, outcome in (("cold", doc_cold), ("warm", doc_warm)):
            snap, _request, exists, extra = outcome
            problems.extend(extra)
            require(problems, not exists,
                    f"{label}: documented review unexpectedly wrote review-request.json")
            require(problems, snap["status"] == "PASS",
                    f"{label}: documented signed review status={snap['status']!r}, expected PASS")
            require(problems, snap["review"] == "documented",
                    f"{label}: documented signed review review={snap['review']!r}, expected documented")
            require(problems, snap["reference"] == "DIFF",
                    f"{label}: documented signed review reference={snap['reference']!r}, expected DIFF")
            require(problems, snap["changes"] == [CHANGED_FRAME],
                    f"{label}: documented signed review changes={snap['changes']!r}, expected [{CHANGED_FRAME!r}]")
        if doc_cold[0] != doc_warm[0]:
            problems.append("cold/warm documented snapshots differ in "
                            + ",".join(diff_keys(doc_cold[0], doc_warm[0])))
        require(problems, note.get("fingerprint") == changed_snap["fingerprint"],
                "documented record fingerprint does not match the changed-frame fingerprint")
        require(problems, note.get("targets") == [CHANGED_FRAME],
                "documented record targets do not match the changed frame")
        report.check(
            "REQ-TEST-132", "signed-documented-review-cold-warm", not problems,
            f"after writing an accept record bound to the changed-frame fingerprint and targets: "
            f"cold and warm both returned status=PASS, review=documented, reference=DIFF and "
            f"changes=[{CHANGED_FRAME!r}] without writing a new review request",
            "; ".join(problems),
        )


def self_tests(report: Report) -> None:
    base = {
        "status": "FAIL", "review": "required", "reference": "UNREVIEWED",
        "changes": ["ACL/one.png"], "blockers": ["needs review"],
        "targets": ["ACL/one.png"], "fingerprint": "0" * 64,
    }
    variants = [
        dict(base, status="PASS"),
        dict(base, review="documented"),
        dict(base, reference="DIFF"),
        dict(base, changes=[]),
        dict(base, blockers=[]),
        dict(base, targets=[]),
        dict(base, fingerprint="1" * 64),
    ]
    detected = all(bool(diff_keys(base, variant)) for variant in variants)
    identical = not diff_keys(base, dict(base))
    report.check(
        "SELF-TEST", "verdict-snapshot-comparator",
        detected and identical,
        "verdict comparator reports no difference for equal snapshots and detects a difference in each of status/review/reference/changes/blockers/targets/fingerprint",
        f"detected={[diff_keys(base, variant) for variant in variants]} identical={identical}",
    )


def run(root: Path, report: Report, run_self_test: bool) -> None:
    visual = root / "scripts" / "visual"
    sys.path.insert(0, str(visual))
    policy = importlib.import_module("policy")
    policy_path = Path(policy.__file__).resolve()
    if policy_path != (visual / "policy.py").resolve():
        raise RuntimeError(f"imported policy module from {policy_path}, expected {visual / 'policy.py'}")

    base = Path(os.environ.get("TMPDIR") or "/var/tmp").resolve()
    if not base.is_dir():
        base = Path("/var/tmp")
    base.mkdir(parents=True, exist_ok=True)

    saved_env: dict[str, str] = {}
    for key in list(os.environ):
        if key.startswith("HICS_VISUAL_") or key in ("GITHUB_STEP_SUMMARY", "TMPDIR"):
            saved_env[key] = os.environ.pop(key)
    # Policy's signed verification uses tempfile.TemporaryDirectory(); keep it on
    # disk and away from /tmp.  GITHUB_STEP_SUMMARY is also suppressed so a QA
    # run does not append to the CI step summary.
    os.environ["TMPDIR"] = str(base)
    try:
        for name, function in (
            ("unsigned-review", check_unsigned),
            ("signed-baseline", check_signed),
        ):
            try:
                function(policy, report, base)
            except Exception as exc:  # report the concrete gap, keep emitting
                detail = str(exc).replace("\r", " ").replace("\n", " ")
                report.fail("REQ-TEST-132", name, f"{type(exc).__name__}: {detail[:500]}")
        if run_self_test:
            self_tests(report)
    finally:
        for key in [key for key in os.environ
                    if key.startswith("HICS_VISUAL_") or key == "TMPDIR"]:
            os.environ.pop(key, None)
        os.environ.update(saved_env)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path,
                        default=Path(__file__).resolve().parents[2])
    parser.add_argument("--skip-self-test", action="store_true")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if not (root / "scripts" / "visual" / "policy.py").is_file():
        print(f"qa/visual-policy/acceptance.py: {root} is not a hics-files checkout",
              file=sys.stderr)
        return 2
    report = Report()
    try:
        run(root, report, not args.skip_self_test)
    except Exception as exc:
        detail = str(exc).replace("\r", " ").replace("\n", " ")
        report.fail("REQ-TEST-132", "acceptance-run",
                    f"{type(exc).__name__}: {detail[:500]}")
    return report.emit()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
