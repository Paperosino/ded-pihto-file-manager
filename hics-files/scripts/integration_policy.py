"""Read-only checks on a candidate Git range and its independent reviews."""
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

from review_policy import PREFIX, git, require
from task_gate import block, filled, proof
from release_policy import provenance

LICENSES = {"MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-3-Clause",
            "ISC", "MPL-2.0", "Zlib", "Unicode-3.0", "CC0-1.0"}
VERBS = set("""accept add adjust align allow apply audit avoid bind block build cache cancel capture
check choose clamp clean clear close collect compare configure confirm connect constrain convert copy
count create decode define delete detect disable display document drop emit enable enforce ensure
exclude expose extend extract fail filter finish fix format generate guard handle hide honor implement
include inspect install integrate isolate keep limit link load lock make map mark measure merge migrate
move open parse pass pin plan preserve prevent process protect publish read record reduce refresh reject
release remove rename render replace report require reset resolve restore retain return reuse review run
save seal select separate set show skip split store support sync test track translate update use validate
verify warn write""".split())


def linear(base, head):
    require(re.fullmatch("[0-9a-f]{40}", base) and re.fullmatch("[0-9a-f]{40}", head)
            and head != base and git("merge-base", base, head).strip() == base
            and not git("rev-list", "--merges", base+".."+head),
            "ENG-120", "rebase onto current main, fast-forward only")
    return git("rev-list", "--reverse", base+".."+head).splitlines()


def paths(old, new):
    return set(git("diff", "--no-renames", "--name-only", "-z", old, new).split("\0"))-{""}


def inspect_commit(sha, reason):
    subject = git("show", "-s", "--format=%s", sha).strip().partition(": ")[2]
    verb, _, result = subject.partition(" ")
    require(verb in VERBS and filled(result) and result.lower() not in {"stuff","bug","changes","work"},
            "ENG-123", "use an imperative and state the outcome at "+sha)
    files = paths(sha+"^", sha)
    require(files and set(reason) == files and all(filled(v) and len(v.strip()) >= 12 for v in reason.values()),
            "ENG-125", "explain each changed path at "+sha)
    semantic = set(git("diff", "--no-renames", "--ignore-all-space", "--numstat", "-z",
                       sha+"^", sha).split("\0"))-{""}
    require({s.split("\t", 2)[2] for s in semantic} == files, "ENG-125", "unrelated whitespace-only file")


def dependencies(ref):
    folder = PREFIX+"crates/"
    manifests = git("ls-tree", "-r", "--name-only", ref, "--", folder).splitlines()
    result = set()
    for path in [PREFIX+"Cargo.toml"]+[p for p in manifests if re.fullmatch(folder+"[^/]+/Cargo.toml", p)]:
        data = tomllib.loads(git("show", ref+":"+path))
        for table in [data, data.get("workspace", {}), *data.get("target", {}).values()]:
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                for alias, spec in table.get(kind, {}).items():
                    name = spec.get("package", alias) if isinstance(spec, dict) else alias
                    if isinstance(spec, dict) and spec.get("workspace"):
                        resolved = workspace[alias]
                        name = resolved.get("package", alias) if isinstance(resolved, dict) else alias
                    result.add(path+":"+kind+":"+name)
        if path == PREFIX+"Cargo.toml":
            workspace = data["workspace"].get("dependencies", {})
    return result


def dependency(row, today):
    for field in ("purpose", "maintenance", "alternative", "unsafe_review"):
        require(filled(row.get(field)) and len(row[field].strip()) >= 15, "SEC-124", field)
    for field in ("size_bytes", "unsafe_before", "unsafe_after", "reverse_deps", "major"):
        require(type(row.get(field)) is int and row[field] >= 0, "SEC-124", field)
    require(row.get("license") in LICENSES and proof(row.get("geiger")), "SEC-124", "license/unsafe")
    require(row["major"] >= 1 or row["reverse_deps"] >= 10000, "ENG-142", "maturity")
    require(row["size_bytes"] <= 1048576 or filled(row.get("size_reason")), "ENG-142", "size")
    require(type(row.get("build_delta_pct")) in (float, int) and -100 <= row["build_delta_pct"] <= 5,
            "ENG-142", "clean build time")
    last = dt.date.fromisoformat(row["last_commit"])
    cutoff = today.replace(year=today.year-1, day=28 if (today.month,today.day)==(2,29) else today.day)
    require(cutoff <= last <= today or proof(row.get("handover")), "ENG-142", "maintenance")
    require(tuple(map(int, row["msrv"].split("."))) <= (1,99,0)
            and re.fullmatch(r"1\.\d+(?:\.\d+)?", row["msrv"])
            and row.get("duplicates") is False and row.get("local_solution") is False
            and all(proof(row.get(field)) for field in ("deny","bloat","build","source")),
            "ENG-142", "MSRV, alternatives, measurements or transitive duplication")


def red_green(card, base, head, files):
    row = card.get("regression", {})
    path = row.get("file", "")
    require(path in files and row.get("base") == base and row.get("head") == head,
            "ENG-128", "changed test and revisions")
    content = git("show", head+":"+path)
    added = [line[1:] for line in git("diff", "--no-ext-diff", "--no-textconv", "-U0",
                                     base, head, "--", path).splitlines()
             if line.startswith("+") and not line.startswith("+++")]
    test_file = re.search(r"(^|[/_.-])(tests?|qa|spec|smoke)([/_.-]|$)", path)
    inline = path.endswith(".rs") and ("#[test]" in content or "#[tokio::test" in content)
    require((test_file or inline) and filled(row.get("test")) and len(row["test"]) >= 4
            and any(row["test"] in line for line in added)
            and row.get("before") == "assertion-failed" and row.get("after") == "passed"
            and proof(row.get("red")) and proof(row.get("green")) and row["red"] != row["green"],
            "ENG-128", "same regression must fail on base and pass on head")


def due(start):
    day = start + dt.timedelta(days=1)
    while day.weekday() >= 5:
        day += dt.timedelta(days=1)
    return day


def approvals(pr, reviews, events, reviewers, core, unsafe, now):
    author = pr["user"]["login"].lower()
    head = pr["head"]["sha"]
    signed = "HICS-Review: "+hashlib.sha256(pr["body"].replace("\r","").encode()).hexdigest()
    accepted, veto, responses = set(), set(), []
    requested = {}
    for item in sorted(reviews, key=lambda x:x["id"]):
        who = item["user"]["login"].lower()
        if who == author or item["user"]["type"] != "User" or item["author_association"] not in {
                "OWNER", "MEMBER", "COLLABORATOR"}:
            continue
        if item.get("submitted_at"):
            responses.append((who, dt.datetime.fromisoformat(item["submitted_at"])))
        state = item["state"]
        if state in ("APPROVED","CHANGES_REQUESTED","DISMISSED"):
            accepted.discard(who)
            veto.discard(who)
            if state == "CHANGES_REQUESTED":
                veto.add(who)
            if (state == "APPROVED" and item["commit_id"] == head
                    and signed in (item["body"] or "").splitlines()):
                accepted.add(who)
    events = sorted(events, key=lambda e: e["created_at"])
    for event in events:
        who = (event.get("requested_reviewer") or {}).get("login","").lower()
        at = dt.datetime.fromisoformat(event["created_at"])
        if who and event["event"] == "review_requested":
            requested[who] = at
        if event["event"] == "review_request_removed" and who in requested:
            replacements = [e for e in events if e["event"] == "review_requested"
                            and (e.get("requested_reviewer") or {}).get("login","").lower() not in ("",who,author)
                            and requested[who] <= dt.datetime.fromisoformat(e["created_at"])]
            if replacements and at >= requested[who]:
                if at > due(requested[who]):
                    print("::warning::ENG-132 late reassignment")
                del requested[who]
    for who, start in requested.items():
        first = min((t for name,t in responses if who == name and t >= start), default=None)
        print("review response", who, (first or now)-start)
        if (first or now) > due(start):
            print("::warning::ENG-132 overdue review by "+who)
            require(first is not None, "ENG-132", "request a replacement reviewer")
    require(accepted and not veto, "ENG-131", "need another human's approval, no unresolved veto")
    require(len(accepted) >= (2 if core or unsafe else 1) and (not unsafe or accepted & reviewers),
            "ENG-130", "missing independent or unsafe review")


def candidate(pr, reviews, events, reviewers, now):
    base, head = pr["base"]["sha"], pr["head"]["sha"]
    commits = linear(base, head)
    target = pr["base"]["ref"]
    if target != "main":
        require(re.fullmatch(r"release/\d+\.\d+", target), "ENG-120", "invalid base branch")
        provenance(Path(__file__).resolve().parents[2], target.split("/")[1], head, "refs/remotes/origin/main")
    card = block(pr["body"])
    require(card.get("commit") == head, "ENG-125", "outdated review card")
    scope = card.get("scope_by_commit", {})
    require(set(scope) == set(commits), "ENG-125", "list exact commits")
    additions = set()
    core = unsafe = behavior = False
    for sha in commits:
        inspect_commit(sha, scope[sha])
        files = paths(sha+"^", sha)
        if any(Path(f).name == "Cargo.toml" for f in files):
            additions.update(dependencies(sha)-dependencies(sha+"^"))
        core |= any(f.startswith(PREFIX+"crates/") and not f.startswith(PREFIX+"crates/hics-fm-qt/")
                    or f.startswith(PREFIX+"native/") for f in files)
        patch = git("diff", "--no-ext-diff", "--no-textconv", "-U0", sha+"^", sha, "--", "*.rs")
        unsafe |= any(re.match(r"^[+-].*\bunsafe\b", line) for line in patch.splitlines())
        behavior |= git("show","-s","--format=%s",sha).startswith(("feat(", "fix("))
        behavior |= any(f.startswith((PREFIX+"crates/", PREFIX+"native/", PREFIX+"qml/"))
                        and f.endswith((".rs",".cpp",".inc",".qml",".h",".hpp",".c"))
                        and "/tests/" not in f for f in files)
    deps = card.get("dependency_review", {})
    require(set(deps) == additions, "ENG-142", "expected "+str(sorted(additions)))
    for row in deps.values():
        dependency(row,now.date())
    if behavior or re.search(r"\[[xX]\] Изменение (поведения|формата)", pr["body"]):
        red_green(card, base, head, paths(base, head))
    approvals(pr, reviews, events, reviewers, core, unsafe, now)


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    pr = event["pull_request"]
    number = int(pr["number"])
    repo = os.environ["GITHUB_REPOSITORY"]

    def fetch(path):
        return json.loads(subprocess.check_output(["gh","api","--paginate","--slurp",f"repos/{repo}/{path}"]))

    def pages(path):
        return [v for page in fetch(path+"?per_page=100") for v in page]

    current = fetch(f"pulls/{number}")[0]
    require(current["state"] == "open" and current["head"]["sha"] == pr["head"]["sha"] and current["base"]["sha"] == pr["base"]["sha"],
            "ENG-120", "stale PR revision")
    subprocess.run(["git","fetch","--no-tags","origin",f"refs/pull/{number}/head"],check=True)
    require(git("rev-parse","FETCH_HEAD").strip() == current["head"]["sha"],"ENG-120","candidate moved")
    candidate(current,pages(f"pulls/{number}/reviews"),pages(f"issues/{number}/events"),
              set(os.getenv("HICS_UNSAFE_REVIEWERS","").lower().split()), dt.datetime.now(dt.timezone.utc))
    print("PASS independent integration review")


if __name__ == "__main__":
    main()
