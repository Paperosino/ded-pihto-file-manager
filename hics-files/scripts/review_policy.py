"""Offline checks for a HICS Files pull request. Read Git objects, never run submitted commands."""
import datetime as dt
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

from perf_gate import exceptions

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "hics-files/"
SPEC = PREFIX + "docs/spec/"
TYPES = "feat|fix|perf|docs|refactor|test|build|ci|chore"
SCOPES = {"qml", "ci", "spec"} | {
    p.name.removeprefix("hics-fm-") for p in (ROOT / PREFIX / "crates").glob("hics-fm-*")
}
SECTIONS = ("Что", "Зачем", "Как проверено", "Влияние на бюджеты", "Риск и откат", "Спецификация")


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT).decode("utf-8", "surrogateescape")


def require(ok, code, message):
    if not ok:
        raise ValueError(f"{code}: {message}")


def commit(message):
    title, _, rest = message.partition("\n")
    m = re.fullmatch(rf"({TYPES})(?:\(([a-z0-9-]+)\))?(!?): (\S.{{0,71}})", title)
    require(m and (m[2] in SCOPES or (not m[2] and m[1] in {"ci", "build"})),
            "ENG-121", "use type(scope): summary, max 72 characters in summary")
    breaking = re.search(r"^BREAKING CHANGE: \S", rest, re.M)
    require(bool(m[3]) == bool(breaking), "ENG-124", "pair ! with BREAKING CHANGE: description")
    return m[1]


def sections(body):
    clean = re.sub(r"<!--.*?-->", "", body.replace("\r", ""), flags=re.S)
    parts = re.split(r"^## +(.+?) *$", clean, flags=re.M)
    parsed = dict(zip(parts[1::2], parts[2::2]))
    for key in SECTIONS:
        require(parts[1::2].count(key) == 1 and parsed[key].strip(), "ENG-127", key)
    return parsed


def check_branch(branch):
    release = re.fullmatch(r"release/\d+\.\d+", branch)
    require(release or re.fullmatch(rf"({TYPES})/[a-z0-9]+(?:-[a-z0-9]+)*", branch),
            "ENG-119", "invalid task branch")
    return bool(release)


def review(branch, messages, paths, lines, body, first_day, today):
    if not check_branch(branch):
        days = (today - first_day).days
        require(0 <= days <= 7 and sum((first_day + dt.timedelta(days=i)).weekday() < 5
                                        for i in range(days)) <= 3,
                "ENG-118", "split a task older than three working days")
    kinds = {commit(m) for m in messages}
    require(lines <= 400, "ENG-126", f"{lines} changed lines, split this PR")
    body = body.replace("[X]", "[x]")
    text = sections(body)
    impact = text["Влияние на бюджеты"]
    spec = text["Спецификация"]
    change = bool(kinds & {"feat", "fix"}) or any(
        f"[x] {label}" in body for label in ("Изменение поведения", "Изменение формата, числа или API")
    )
    require(not (change and "refactor" in kinds), "ENG-129", "separate refactoring")
    updated = {p[len(SPEC):] for p in paths if p.startswith(SPEC) and p.endswith(".md")}
    require(not change or any(p in spec for p in updated), "ENG-137", "name the changed spec file")
    product = any(p.startswith(tuple(PREFIX + d for d in ("crates/", "native/", "qml/")))
                  and not p.endswith("Cargo.toml") for p in paths)
    deps = any(Path(p).name in {"Cargo.lock", "Cargo.toml"} for p in paths)
    require(not (deps and (change or product)), "ENG-150", "isolate dependency changes")
    require(not (product and any(Path(p).name == ".gitlab-ci.yml" for p in paths)),
            "TEST-135", "separate GitLab CI review")
    images = {p for p in paths if p.lower().endswith((".png", ".webp", ".jpg"))
              and re.search(r"/(golden|baselines?|screenshots?|snapshots?|references?)/", p)}
    require(not images or images == paths, "TEST-084", "separate screenshot baselines")
    budget = ("19-performance.md" in updated or PREFIX+"perf-allowlist.toml" in paths
              or "[x] Изменение бюджета" in body)
    require(not (budget and (change or product)), "ENG-190", "isolate performance budgets")
    if "perf" in kinds or "[x] Горячий путь" in body:
        for metric in ("median", "p95"):
            require(re.search(rf"(?im)^{metric}: *\d+(?:\.\d+)? *-> *\d+(?:\.\d+)? +\S", impact),
                    "ENG-133", f"missing {metric}: before -> after units")
        require(re.search(r"(?m)^runner: +\S", impact), "ENG-133", "identify reference hardware")
    if budget or "perf" in kinds:
        for stage in ("before", "after"):
            require(re.search(rf"(?m)^flame-{stage}: +https://\S+", impact),
                    "ENG-134", "attach both profiles")
    if "perf" in kinds:
        require(re.search(r"(?m)^(test|bench): +\S", text["Как проверено"]),
                "ENG-135", "identify regression test or benchmark")
    if "[x] Отзыв релиза" in body:
        require({PREFIX+"CHANGELOG.md", PREFIX+"data/org.hics.Files.metainfo.xml"} <= paths,
                "ENG-188", "update changelog and metainfo")


def diff_stats(data):
    files, lines = set(), 0
    for row in data.rstrip("\0").split("\0"):
        if not row:
            continue
        plus, minus, path = row.split("\t", 2)
        files.add(path)
        if not (path.endswith((".ts", "/Cargo.lock")) or "/generated/" in path or plus == "-"):
            lines += int(plus) + int(minus)
    return files, lines


def requirement_changes(before, after, registry, registry_changed, document=None):
    def declarations(text):
        return set(re.findall(r"(?m)^\|\s*(REQ-[A-Z0-9]+-\d{3})\s*\|", text))
    removed = declarations(before) - declarations(after)
    for key in removed:
        require(re.search(rf"~~{key}~~[^\n]*(?:§|REQ-|\]\()", after),
                "ENG-139", f"retain {key} with replacement reference")
    for key in declarations(after) - declarations(before):
        _, area, number = key.split("-")
        rows = [r for r in registry.splitlines() if r.startswith(f"| `{area}` |")]
        owners = []
        for row in rows:
            for lo, hi in re.findall(r"`(\d{3})`(?:–`(\d{3})`)?", row):
                if lo <= number <= (hi or lo):
                    owners.append(row)
        require(registry_changed and len(owners) == 1 and (not document or f"({document})" in owners[0]), "ENG-138", f"register {key} exactly once")


def changed_specs(start, head, paths):
    registry_path = SPEC + "ID-REGISTRY.md"
    registry = git("show", head+":"+registry_path)
    for path in paths:
        if not re.fullmatch(SPEC + r"\d\d-[\w-]+\.md", path):
            continue
        def content(revision):
            if git("ls-tree", revision, "--", path):
                return git("show", revision+":"+path)
            return ""
        requirement_changes(content(start), content(head), registry, registry_path in paths, Path(path).name)


def quarantine(files, records, today):
    require(set(files) == set(records), "TEST-142", "every quarantined test needs a record")
    for path, row in records.items():
        owner = row.get("owner")
        require(isinstance(owner, str) and owner.strip() and row.get("ticket"),
                "TEST-142", f"missing owner or ticket for {path}")
        created, expires = row.get("created"), row.get("expires")
        priority = row.get("priority")
        require(priority in ("P0", "P1", "P2", "P3") and type(created) is dt.date
                and type(expires) is dt.date and created <= today <= expires
                and (expires - created).days <= (3 if priority == "P0" else 14),
                "TEST-142", f"missing or expired quarantine deadline for {path}")


def deadlines(head, today):
    exceptions(tomllib.loads(git("show", head+":"+PREFIX+"perf-allowlist.toml")), today)
    root = PREFIX+"tests/quarantine/"
    files = set(git("ls-tree", "-r", "--name-only", "-z", head, "--", root).split("\0")) - {""}
    manifest = root+"owners.toml"
    records = tomllib.loads(git("show", head+":"+manifest)) if manifest in files else {}
    quarantine({p[len(root):] for p in files - {manifest}}, records, today)


def check(pr):
    base, head = pr["base"]["sha"], pr["head"]["sha"]
    if not all(re.fullmatch("[a-f0-9]{40}", sha) for sha in (base, head)):
        raise ValueError("invalid Git object name")
    start = git("merge-base", base, head).strip()
    paths, lines = diff_stats(git("diff", "--no-renames", "--numstat", "-z", start, head))
    commits = git("rev-list", "--reverse", f"{start}..{head}").splitlines()
    require(commits, "ENG-121", "empty range")
    today = dt.datetime.now(dt.timezone.utc).date()
    first = min(dt.datetime.fromtimestamp(int(git("show", "-s", "--format=%ct", c)), dt.timezone.utc)
                for c in commits)
    review(pr["head"]["ref"], [git("show", "-s", "--format=%B", c) for c in commits],
           paths, lines, pr["body"] or "", first.date(), today)
    from quality_health import require_wait_review
    require_wait_review(git("diff","--no-ext-diff","--no-textconv","-U0",start,head,"--",
                            "hics-files/qa","hics-files/scripts","hics-files/crates/*/tests",
                            "hics-files/crates/hics-fm-qt/cpp"),pr["body"] or "")
    changed_specs(start, head, paths)
    deadlines(head, today)
    print(f"PASS {len(commits)} commits, {len(paths)} files, {lines} review lines")


if __name__ == "__main__":
    if sys.argv[1:] == ["--deadlines"]:
        deadlines("HEAD", dt.datetime.now(dt.timezone.utc).date())
    elif len(sys.argv) == 2:
        name = git("branch", "--show-current").strip()
        if name and name != "main":
            check_branch(name)
        try:
            commit(Path(sys.argv[1]).read_text())
        except ValueError as exc:
            sys.exit(f"{exc}. Example: feat(qml): update pane selection")
    else:
        check(json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())["pull_request"])
