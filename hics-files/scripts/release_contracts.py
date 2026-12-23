"""API freeze, stricter-spec review and support matrix. Run from hics-files."""
import hashlib
import difflib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys

GOLD = Path("tests/golden/hics-fm-api.txt")
MATRIX = Path("docs/qa/required-platforms.json")
SPEC = Path("docs/spec")
CHAPTERS = ("04", "05", "19", "20")
REVIEW = "docs/qa/contract-review.json"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def chapter(number):
    [path] = SPEC.glob(number + "-*.md")
    return path


def platforms(vision, qa):
    qt, kernel = re.findall(r"^\| REQ-UX-024 .*?Qt (\d+\.\d+).*?Linux (\d+\.\d+)", vision, re.M)[0]
    rows = {}
    for line in qa.split("## 13.", 1)[1].split("\n## ", 1)[0].splitlines():
        if re.match(r"^\| \d+ \|", line):
            number, distro, release, session, scale, locale, purpose = map(str.strip, line.strip("|").split("|"))
            require(number not in rows, "duplicate platform")
            rows[number] = [distro, release, session, scale, locale, purpose]
    require(set(rows) == set(map(str, range(1, 25))), "missing platform")
    # Keep every scenario. Lift obsolete kernels to the current support floor.
    for row in rows.values():
        if tuple(map(int, row[1].split("."))) < tuple(map(int, kernel.split("."))):
            row[1] = kernel
    return dict(minimum_qt=qt, minimum_linux=kernel, required=rows)


def review(changed, decision):
    if not any(path.startswith("docs/spec/") for path in changed):
        return
    require(REVIEW in changed, "spec change without same-PR review")
    require(decision.get("precedence") == "strictest", "weaker override")
    require(set(decision["protected"]) == set(CHAPTERS), "missing protected chapter")
    require(all(v == "no-relaxation" for v in decision["protected"].values()), "relaxation")
    require(sorted(decision["scope"]) == sorted(p for p in changed if p.startswith("docs/spec/")),
            "review does not cover this change")
    for item in decision["conflicts"]:
        require(item["defect"] in changed and item["defect"].startswith("docs/qa/defects/")
                and ".." not in Path(item["defect"]).parts, "missing same-PR defect")
        require(item["resolution"] == "strictest" and len(item["ids"]) >= 2, "invalid resolution")
        defect = Path(item["defect"]).read_text()
        require(all(key in defect for key in item["ids"]), "unlinked conflict")


def compare(expected, actual, label):
    diff = list(difflib.unified_diff(expected.splitlines(), actual.splitlines(),
                                    "main/" + label, "candidate/" + label, lineterm=""))
    for line in diff:
        print(line)
    require(not diff, "frozen public API changed")


def api(unstable=False):
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    env = dict(os.environ, CARGO_TARGET_DIR=str(target.parent / (target.name + "-public-api")),
               CARGO_NET_OFFLINE="true")
    args = ["cargo", "+nightly-2026-12-23" if os.environ.get("GITHUB_ACTIONS") else "+nightly", "public-api", "-p", "hics-fm-api"]
    if unstable:
        args += ["--features", "unstable"]
    return sp.check_output(args, text=True, env=env)


def validate_feature(stable, experimental):
    extra = set(experimental.splitlines()) - set(stable.splitlines())
    require("pub mod hics_fm_api::unstable" in extra, "missing unstable module")
    require(set(stable.splitlines()) <= set(experimental.splitlines()), "stable items removed")
    for line in extra:
        owner = re.search(r"\bhics_fm_api::(\w+)", line)
        if owner:
            require(owner[1] == "unstable", "experiment outside unstable: " + line)


def git(*args):
    return sp.check_output(["git", *args], text=True)


def check(base=None):
    expected = GOLD.read_text()
    if base:
        require(re.fullmatch("[0-9a-f]{40}", base), "invalid base")
        paths = git("diff", "--relative", "--name-only", base, "--", ".").splitlines()
        review(paths, json.loads(Path(REVIEW).read_text()))
        path = "hics-files/" + str(GOLD)
        if git("ls-tree", "--full-tree", base, "--", path):
            compare(git("show", base + ":" + path), expected, "golden")
        else:
            # First PR introducing the freeze. Never trust a newly supplied baseline alone.
            require(hashlib.sha256(GOLD.read_bytes()).hexdigest() ==
                    "842f7de47b7c8b6dc8c1f3b5ef72a954df4bed0560bca1c19e2ebfc265db42d3", "unknown bootstrap API")
    require(json.loads(MATRIX.read_text()) == platforms(chapter("00").read_text(), chapter("22").read_text()),
            "support matrix needs review")
    require("7e1da703d" in sp.check_output(["rustc", "+nightly-2026-12-23" if os.environ.get("GITHUB_ACTIONS") else "+nightly", "-V"], text=True), "wrong nightly")
    require("0.53.0" in sp.check_output(["cargo", "public-api", "-V"], text=True), "wrong public-api")
    stable = api()
    compare(expected, stable, "hics-fm-api")
    validate_feature(stable, api(True))


if __name__ == "__main__":
    check(*sys.argv[1:])
