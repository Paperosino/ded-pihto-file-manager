"""Cross-check delivery obligations against source documents, never the PR summary alone."""
from collections import defaultdict
from pathlib import Path
import json
import re
import sys

from review_policy import PREFIX, git, require

ROOT = Path(__file__).resolve().parents[1]
SPEC = ROOT / "docs/spec"
RISK = "26-risks.md"
ROAD = "25-roadmap.md"
INDEX = "ID-REGISTRY.md"
CASES = "NAV COPY PROPERTIES VIEWS BATCH SEARCH STORAGE PREFERENCES QUICKVIEW".split()
ID = r"REQ-[A-Z0-9]+-\d{3}"
TAG = chr(96)


def rows(text):
    for line in text.splitlines():
        if line.startswith("|") and line.endswith("|"):
            yield [v.strip() for v in line[1:-1].split("|")]


def inventory(docs, registry):
    known = {}
    groups = defaultdict(list)
    refs = set()
    for name, text in docs.items():
        ignored = {INDEX: {"REQ-X-123", "REQ-OPS-012", "REQ-SRC-100", "REQ-VIEW-100"},
                   "CONVENTIONS.md": {"REQ-OPS-012"}}
        refs.update(set(re.findall(r"\b"+ID+r"\b", text)) - ignored.get(name, set()))
        for cells in rows(text):
            key = cells[0].strip(TAG)
            if not re.fullmatch(ID, key):
                if len(cells) < 3 or not re.fullmatch(r"REQ-META-\d{3}", cells[-2]):
                    continue
                key = cells[-2]
            require(key not in known, "PLAN-007", "duplicate "+key)
            levels = {"MUST", "MUST NOT", "SHOULD", "MAY"} & set(cells)
            require(bool(levels), "PLAN-007", "level "+key)
            known[key] = "docs/spec/"+name
            _, area, num = key.split("-")
            groups[area, name].append(int(num))
    require(not refs-known.keys(), "PLAN-007", str(refs-known.keys()))
    active = {r["id"]: r["source"] for r in registry if not (
        r["id"] == "REQ-OPS-130" and r["status"] == "excluded" and r.get("related") == "REQ-OPS-944"
        and r["id"] not in known)}
    require(len(registry) == len({r["id"] for r in registry}) and known == active,
            "PLAN-007", str(set(active.items()) ^ set(known.items()))[:300])
    lines = []
    for (area, name), numbers in sorted(groups.items()):
        spans = []
        for n in sorted(numbers):
            if spans and n == spans[-1][-1]+1:
                spans[-1][-1] = n
            else:
                spans.append([n, n])
        parts = ["–".join(f"{TAG}{i:03}{TAG}" for i in dict.fromkeys(span)) for span in spans]
        lines.append(f"| {TAG}{area}{TAG} | [{name[:2]}]({name}) | {', '.join(parts)} | {len(numbers)} |")
    return "\n".join(lines)+f"\n\n**Действующих определений — {len(known)}.**"


def documents():
    return {f.name: f.read_text() for f in SPEC.glob("*.md")}


def registry():
    return json.loads((ROOT/"docs/implementation/requirements.json").read_text())["requirements"]


def ownership(docs, records):
    section = docs[INDEX].split("## 2. ")[1].split("## 3. ")[0]
    require(section[section.index("| "+TAG):].strip() == inventory(docs, records),
            "PLAN-007", "regenerate ownership table with --table")


def unique(table, key, value, code):
    require(key not in table, code, "duplicate "+key)
    table[key] = value


def schedule(docs):
    demos, risks, plans = {}, {}, {}
    for c in rows(docs[ROAD]):
        if re.fullmatch("M[0-8]", c[0]) and len(c) == 4 and c[1] in CASES:
            require(min(map(len, c[2:])) >= 16, "PLAN-002", c[0])
            unique(demos, c[0], c[1], "PLAN-002")
    require(demos == {f"M{i}": name for i, name in enumerate(CASES)}, "PLAN-002", "demo routes")
    section = docs[ROAD].split("## 8. ")[1].split("## 9. ")[0]
    assigned = [c for c in rows(section) if c[0] != "Риск" and not c[0].startswith("-")]
    require([c[1] for c in assigned] == [f"M{i}" for i in range(8)]
            and all(len(c) == 3 and min(len(c[0]), len(c[2])) >= 10 for c in assigned),
            "PLAN-004", "missing roadmap assignment")
    for c in rows(docs[RISK]):
        if not re.fullmatch("R-[A-Z][0-9]{2}", c[0]):
            continue
        if c[1] in demos:
            require(len(c) == 5 and min(map(len, c[2:])) >= 8, "RISK-001", c[0])
            unique(plans, c[0], c[1:], "RISK-001")
        else:
            require(len(c) == 5 and all(v in ("1", "2", "3") for v in c[2:4])
                    and int(c[2])*int(c[3]) == int(c[4]), "RISK-001", c[0])
            unique(risks, c[0], c[4], "RISK-001")
    require(len(risks) >= 42 and plans.keys() == risks.keys(), "RISK-001", "risk coverage")
    return plans


def critical_decisions(docs):
    """Match each maximum exposure to an explicit disposition in chapter 26."""
    from datetime import date

    plans = schedule(docs)
    risks = docs[RISK]
    high = {r[0] for r in rows(risks)
            if r[0] in plans and r[1] != plans[r[0]][0] and r[-1] == "9"}
    decisions = {}
    heading = "## Решения по рискам с экспозицией 9"
    require(risks.splitlines().count(heading) == 1, "RISK-004", "missing or duplicate section")
    section = risks.partition(heading+"\n")[2].split("\n## ", 1)[0]
    for row in rows(section):
        if row[0] == "Дата" or row[0].startswith("---"):
            continue
        require(len(row) == 4, "RISK-004", "malformed decision")
        day, risk, status, reason = row
        try:
            date.fromisoformat(day)
        except ValueError as error:
            raise ValueError("RISK-004: invalid date") from error
        require(status in ("Принят заказчиком", "Снят") and len(reason) >= 30,
                "RISK-004", risk)
        unique(decisions, risk, (day, status, reason), "RISK-004")
    # The customer's decision covers this exposure, not a recycled identifier.
    require(any(row[:2] == ["R-P01", "При глубокой кастомизации основные действия могут стать труднее найти"]
                for row in rows(risks)), "RISK-004", "R-P01 description changed")
    require(decisions.get("R-P01") == (
        "2026-12-28", "Принят заказчиком",
        "Разрешена глубокая кастомизация уровня Dolphin без количественного лимита и заморозки новых настроек."),
        "RISK-004", "R-P01 requires an explicit customer decision")
    require(high == decisions.keys(), "RISK-004", f"unmatched risks: {high ^ decisions.keys()}")
    return decisions


def review_changes(before, after):
    changes = {name for name in before.keys() | after.keys() if name != RISK
               and before.get(name, "").split() != after.get(name, "").split()}
    section = "## Пересмотр решений"
    old = {tuple(c) for c in rows(before.get(RISK, "").partition(section)[2])}
    plans = schedule(after)
    reviewed = {c[0] for c in rows(after[RISK].partition(section)[2])
                if len(c) == 3 and c[1] in plans and len(c[2].strip()) >= 20 and tuple(c) not in old}
    require(changes <= reviewed, "RISK-003", f"missing decision review {changes-reviewed}")
    return changes


def spike(report, changes):
    require(1 <= len(report.split()) <= 450 and len(report) <= 3600 and changes - {INDEX},
            "RISK-005", "need a one-page conclusion and a specification decision")
    for title in ("Вопрос", "Метод", "Результат", "Решение"):
        body = report.partition("## "+title+"\n")[2].split("\n#")[0].strip()
        require(len(body) >= 20, "RISK-005", title)
    require(any(name in body for name in changes-{INDEX}), "RISK-005", "name the changed chapter")


def stage_review(card, plans, proof, closing):
    number = card["current"]
    stage = card.get("stage", {})
    require(0 <= number < len(CASES), "PLAN-001", "invalid stage")
    for key, (when, trigger, *_) in plans.items():
        if when == f"M{number}":
            owner = stage.get("owners", {}).get(key, "")
            require(re.fullmatch(r"@[a-zA-Z0-9][a-zA-Z0-9-]{0,38}", owner), "RISK-001", key)
        if closing:
            row = stage.get("retro", {}).get(key, {})
            require(row.get("trigger") == trigger and type(row.get("fired")) is bool
                    and proof(row.get("evidence")) and len(row.get("action", "").strip()) >= 12,
                    "RISK-002", key)
    if closing:
        require(stage.get("case") == CASES[number] and stage.get("manual_pass") is True
                and proof(stage.get("smoke")) and len(stage.get("observed", "").strip()) >= 20,
                "PLAN-001", "desktop demo incomplete")
        release = stage.get("release", {})
        require(release.get("profile") == "release" and release.get("commit") == card["commit"]
                and proof(release.get("receipt")) and release.get("binary") != release.get("video")
                and all(re.fullmatch("[a-f0-9]{64}", release.get(k, "")) for k in ("binary", "video")),
                "TEST-164", "missing release proof")


def spec_at(ref):
    folder = PREFIX+"docs/spec/"
    files = git("ls-tree", "--name-only", ref, "--", folder).splitlines()
    return {f[len(folder):]: git("show", ref+":"+f) for f in files if f.endswith(".md")}


def check_spike(start, head, paths):
    reports = [p for p in paths if re.fullmatch(PREFIX+r"docs/qa/spikes/[\w-]+\.md", p)]
    require(len(reports) == 1, "RISK-005", "one changed report per spike")
    spike(git("show", head+":"+reports[0]), review_changes(spec_at(start), spec_at(head)))


if __name__ == "__main__":
    docs = documents()
    if sys.argv[1:] == ["--table"]:
        print(inventory(docs, registry()))
    else:
        ownership(docs, registry())
        critical_decisions(docs)
        if len(sys.argv) > 1:
            base = git("merge-base", sys.argv[1], "HEAD").strip()
            review_changes(spec_at(base), docs)
        print("PASS ownership, risk register and roadmap")
