"""Offline mutation suite. Acceptance additionally builds and launches the release app."""
import argparse
from pathlib import Path

import milestone_gate as gate
import stage_demo
import task_gate

URL = "https://ci.fixture.test/reports/"
SHA = "c"*40


def reject(code, function, *args):
    try:
        function(*args)
    except ValueError as error:
        if str(error).startswith(code+":"):
            return
        raise
    raise AssertionError("accepted invalid "+code)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    docs = gate.documents()
    plans = gate.schedule(docs)
    records = gate.registry()
    gate.ownership(docs, records)
    for wrong in ("| REQ-PLAN-001 | duplicate | MUST |", "REQ-TEST-999", "| REQ-XYZ-101 | title | BAD |"):
        reject("PLAN-007", gate.ownership, docs | {"extra.md": wrong}, records)
    reject("PLAN-007", gate.ownership, docs | {gate.INDEX: docs[gate.INDEX].replace("25-roadmap.md", "wrong.md")}, records)
    reject("PLAN-007", gate.ownership, docs, records+[records[0]])
    print("PASS PLAN-007")
    for n, case in enumerate(gate.CASES):
        bad = docs[gate.ROAD].replace(f"| M{n} | {case} |", "| missing |")
        reject("PLAN-002", gate.schedule, docs | {gate.ROAD: bad})
    print("PASS PLAN-002")
    bad = docs[gate.ROAD].replace("| M7 | добавить", "| M5 | добавить")
    reject("PLAN-004", gate.schedule, docs | {gate.ROAD: bad})
    print("PASS PLAN-004")
    card = dict(data_loss=False, risk_review=URL+"risk", delivery="complete")
    task_gate.decision(card, {}, {}, compare=False)
    open_loss = {1: dict(state="open", labels=[dict(name="data-loss")])}
    reject("ENG-192", task_gate.decision, card, open_loss, {})
    reject("ENG-192", task_gate.decision, card | dict(data_loss=True), {}, {})
    print("PASS PLAN-005")
    retro = {k: dict(trigger=row[1], fired=False, evidence=URL+k, action="Keep regression checks")
             for k, row in plans.items()}
    release = dict(profile="release", commit=SHA, binary="a"*64, video="b"*64, receipt=URL+"release")
    stage = dict(retro=retro, owners=dict.fromkeys(plans, "@tester"), manual_pass=True,
                 observed="Listing restored after navigation", smoke=URL+"smoke", release=release)
    for i, case in enumerate(gate.CASES):
        card = dict(current=i, commit=SHA, stage=stage | dict(case=case))
        gate.stage_review(card, plans, task_gate.proof, False)
        gate.stage_review(card, plans, task_gate.proof, True)

    def invalid(code, changes, closing=True):
        reject(code, gate.stage_review, card | dict(stage=card["stage"] | changes), plans, task_gate.proof, closing)

    invalid("PLAN-001", dict(manual_pass=False))
    invalid("PLAN-001", dict(case="NAV"))
    invalid("PLAN-001", dict(smoke=""))
    print("PASS PLAN-001")
    invalid("RISK-001", dict(owners={}), False)
    for k, (_, _, _, fallback) in plans.items():
        bad = docs[gate.RISK].replace("| "+fallback+" |", "|  |")
        reject("RISK-001", gate.schedule, docs | {gate.RISK: bad})
        invalid("RISK-002", dict(retro={key: row for key, row in retro.items() if key != k}))
    print("PASS RISK-001")
    invalid("RISK-002", dict(retro=retro | {"R-P01": retro["R-P01"] | dict(trigger="old")}))
    print("PASS RISK-002")
    decisions = gate.critical_decisions(docs)
    decision, = [line for line in docs[gate.RISK].splitlines()
                 if line.startswith("| 2026-12-28 | R-P01 |")]
    for invalid_decision in ("", decision + "\n" + decision,
                             decision.replace("Принят заказчиком", "Ожидает ответа"),
                             decision.replace("2026-12-28", "2026-02-31"),
                             decision.replace(decisions["R-P01"][2], "TODO")):
        reject("RISK-004", gate.critical_decisions,
               docs | {gate.RISK: docs[gate.RISK].replace(decision, invalid_decision)})
    escalated = docs[gate.RISK].replace("| 2 | 3 | 6 |", "| 3 | 3 | 9 |", 1)
    reject("RISK-004", gate.critical_decisions, docs | {gate.RISK: escalated})
    for stale in (
        docs[gate.RISK] + "\n## Решения по рискам с экспозицией 9\n",
        docs[gate.RISK].replace("| R-P01 | При глубокой кастомизации", "| R-P01 | Другой риск"),
    ):
        reject("RISK-004", gate.critical_decisions, docs | {gate.RISK: stale})
    print("PASS RISK-004 decisions", *sorted(decisions))
    changed = docs | {"new.md": "decision"}
    reject("RISK-003", gate.review_changes, docs, changed)
    change = "| new.md | R-T01 | Keep current model based on throughput |"
    changed[gate.RISK] += change
    edits = gate.review_changes(docs, changed)
    print("PASS RISK-003")
    report = "".join("## "+title+"\nModel throughput for new.md measured in the lab.\n"
                     for title in ("Вопрос", "Метод", "Результат", "Решение"))
    gate.spike(report, edits)
    reject("RISK-005", gate.spike, report, set())
    reject("RISK-005", gate.spike, report.replace("Решение", "Ответ"), edits)
    reject("RISK-005", gate.spike, report+"word "*451, edits)
    print("PASS RISK-005")
    for bad in (dict(profile="debug"), dict(commit="f"*40), dict(video=""), dict(binary=release["video"])):
        invalid("TEST-164", dict(release=release | bad))
    msg = dict(reason="compiler-artifact", target=dict(kind=["bin"], name="hics-fm-app"),
               executable="target/release/hics-fm-app", profile=dict(test=False, debug_assertions=False, opt_level="3"))
    stage_demo.artifact([msg])
    reject("TEST-164", stage_demo.artifact, [msg | dict(executable="target/debug/hics-fm-app")])
    reject("TEST-164", stage_demo.artifact, [msg | dict(profile=msg["profile"] | dict(debug_assertions=True))])
    print("PASS TEST-164")
    if args.output:
        stage_demo.capture(args.output.resolve())
        print("PASS release scenarios")


if __name__ == "__main__":
    main()
