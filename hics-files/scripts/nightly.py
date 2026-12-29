"""Run one quarter of §13 on dedicated, SSH-accessible Wayland guests."""

import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ET

import nightly_rtl
from supply_scan import unique


# Table order is the stable guest ID. Profiles describe the axis under test.
SPEC_ROWS = """
hics 6.6 2.0 ru
hics 6.6 1.0 en
hics 6.18 1.5 ru
hyprland 6.18 1.0 en
hics 6.6 1.0 ar
hics 6.6 1.0 ja
hics 6.6 1.0 tr
fedora 6.12 2.0 en
fedora 6.18 1.0 ru
ubuntu-lts 6.8 1.5 en
ubuntu-new 6.18 1.25 ru
sway 6.18 1.0 ar
debian 6.1 2.0 ja
trixie 6.18 1.0 tr
arch 6.12 2.0 en
opensuse-tumbleweed 6.12 1.5 ru
gnome 6.6 2.0 en
gnome 6.18 1.0 ru
kde 6.6 2.0 en
kde 6.18 1.5 ja
btrfs 6.6 2.0 en
xfs 6.6 1.0 ru
arm 6.6 2.0 en
flatpak 6.6 1.0 en
""".strip().splitlines()


# §13 keeps historical values. contract-floor.md supersedes the older kernels.
ROWS = [f"{profile} 6.18 {scale} {language}"
        for profile, _, scale, language in (row.split() for row in SPEC_ROWS)]


LOCALES = dict(ru="ru_RU", en="en_US", ja="ja_JP", ar="ar_SA", tr="tr_TR")


def require(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def check_profile(profile, kernel, release, machine, distro, desktop, root_fs):
    version = re.match(r"^(\d+)\.(\d+)(?:[.-]|$)", release)
    require(version and tuple(map(int, version.groups())) >= tuple(map(int, kernel.split("."))),
            f"kernel {release}, expected >= {kernel}")
    expected = "aarch64" if profile == "arm" else "x86_64"
    require(machine == expected, f"CPU {machine}, expected {expected}")
    desktop = desktop.lower().split(":")
    if profile in ("gnome", "kde", "sway"):
        require(profile in desktop, f"desktop {desktop}, expected {profile}")
        return
    if profile in ("btrfs", "xfs"):
        require(root_fs == profile, f"root {root_fs}, expected {profile}")
    if profile.startswith("ubuntu-"):
        expected = "ubuntu"
        if profile == "ubuntu-lts":
            require("LTS" in distro["VERSION"], "Ubuntu LTS required")
        else:
            require(tuple(map(int, distro["VERSION_ID"].split("."))) >= (25, 10), "Ubuntu >=25.10 required")
    elif profile == "trixie":
        expected = "debian"
        require(int(distro["VERSION_ID"].split(".")[0]) >= 13, "Debian >=13 required")
    elif profile in ("fedora", "debian", "arch", "opensuse-tumbleweed"):
        expected = profile
    else:
        expected = "hics"
    require(distro["ID"] == expected, f"distro {distro['ID']}, expected {expected}")


def shard(agent):
    if type(agent) is not int or agent not in range(1, 5) or len(ROWS) != 24:
        raise ValueError("expected four agents and 24 systems")
    return range(agent, 25, 4)


def request_id(number, context, runner=None):
    # Use a fixed-width, shell-safe identifier even for a local dry run.
    if runner is None:
        runner = os.getenv("RUNNER_NAME", "")
    binding = json.dumps([number, *context, runner], separators=(",", ":"))
    return hashlib.sha256(binding.encode()).hexdigest()


def current_context():
    return tuple(os.getenv(key, "") for key in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_SHA"))


def source_archive(revision):
    # A tree-ish like SHA:hics-files loses the commit header and, from this
    # subdirectory, can emit a successful but empty tar. Keep the commit.
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("invalid GitHub revision")
    return subprocess.Popen(["git", "archive", "--format=tar", revision, "--", "."],
                            cwd=Path(__file__).resolve().parents[1], stdout=subprocess.PIPE)


def run_guest(number):
    if type(number) is not int or not 1 <= number <= len(ROWS):
        raise ValueError("invalid guest number")
    context = current_context()
    revision = context[2]
    # The guest receives only committed sources, without checkout credentials.
    command = f"""
set -eu
unset PYTHONOPTIMIZE
umask 077
export TMPDIR=/var/tmp/dpfm/tmp
case $(findmnt -n -T "$TMPDIR" -o FSTYPE || echo unknown) in
  tmpfs|ramfs|unknown|'') exit 2 ;;
esac
work=$(mktemp -d "$TMPDIR/nightly.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
cd "$work"
export TMPDIR="$work" CARGO_TARGET_DIR="$work/target"
cat > source.tar
NIGHTLY_REVISION=$(git get-tar-commit-id < source.tar)
test "$NIGHTLY_REVISION" = "{revision}"
export NIGHTLY_REVISION
tar -xf source.tar
rm source.tar
export NIGHTLY_REQUEST={request_id(number, context)}
timeout -k 30 1500 python3 -B scripts/nightly_guest.py {number} >&2
cat receipt.json
"""
    with source_archive(revision) as archive:
        try:
            result = subprocess.run(
                ["ssh", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes",
                 "-oConnectTimeout=20", "-oForwardAgent=no", f"files-{number:02}", command],
                stdin=archive.stdout, stdout=subprocess.PIPE, timeout=1650,
            )
        finally:
            archive.stdout.close()
        if archive.wait() != 0:
            raise RuntimeError("git archive failed")
        if result.returncode:
            return result.returncode
        return json.loads(result.stdout, object_pairs_hook=unique)


def expected_checks(number, language):
    checks = ["TEST_NAVIGATION", "SMOKE_COPY_JOB", "SMOKE_TRASH", "search", "SMOKE_ROW_FOCUS"]
    if language in ("ru", "en"):
        checks.append("SMOKE_LANGUAGE")
    if number in (1, 2, 3, 8, 10, 11, 12, 13, 14, 15, 16, 23):
        checks.append("SMOKE_HEADER_GEOMETRY")
    if number in (5, 12):
        checks.append("direction")
    if number in (6, 7, 13, 14):
        checks.append("names")
    checks.extend({4: ["stat-batch", "volume-table", "media-preview"], 9: ["stat-batch"],
                   17: ["gsettings", "SMOKE_VIEWS"], 18: ["gdbus"], 19: ["kioclient6"],
                   20: ["names", "TEST_DROP"], 21: ["SMOKE_MOVE"], 22: ["SMOKE_MOVE"]}.get(number, []))
    return checks


def validate_receipt(number, receipt, context=None, runner=None):
    if type(number) is not int or not 1 <= number <= len(ROWS):
        raise ValueError("invalid receipt number")
    if context is None:
        context = current_context()
    # Recheck the guest observations against the runner's copy of the matrix.
    profile, kernel, scale, language = ROWS[number - 1].split()
    if (not isinstance(receipt, dict)
            or type(receipt.get("number")) is not int or receipt["number"] != number
            or receipt.get("revision") != context[2]
            or receipt.get("request") != request_id(number, context, runner)
            or receipt.get("platform") != "wayland"
            or (profile == "hyprland" and receipt.get("hyprland") != "0.56.2")
            or (profile in ("btrfs", "xfs") and receipt.get("fixture_fs") != profile)
            or type(receipt.get("dpr")) not in (int, float)
            or receipt.get("completed") != expected_checks(number, language)
            or receipt.get("locale") != LOCALES[language] + ".UTF-8"
            or receipt.get("dpr") != float(scale)
            or receipt.get("launch") != ("flatpak" if profile == "flatpak" else "native")):
        raise ValueError(f"missing or mismatched guest receipt for {number}")
    try:
        if language == "ar":
            nightly_rtl.unpack(receipt.get("rtl"))
        check_profile(profile, kernel, **receipt["system"])
        if (not re.fullmatch(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?", receipt["qt"])
                or tuple(map(int, receipt["qt"].split(".")[:2])) < (6, 9)):
            raise ValueError("unsupported Qt")
    except (RuntimeError, KeyError, TypeError, AttributeError) as error:
        raise ValueError(f"invalid system receipt for {number}: {error}") from error


def execute(agent, report, launch=run_guest):
    suite = ET.Element("testsuite", name=f"compatibility-{agent}",
                       hostname=os.getenv("RUNNER_NAME", ""),
                       run=os.getenv("GITHUB_RUN_ID", ""), attempt=os.getenv("GITHUB_RUN_ATTEMPT", ""),
                       revision=os.getenv("GITHUB_SHA", ""))
    failures = skipped = 0
    for number in shard(agent):
        name = f"{number:02} {ROWS[number - 1]}"
        print(name, flush=True)
        case = ET.SubElement(suite, "testcase", name=name)
        try:
            status = launch(number)
            if status == 77:
                ET.SubElement(case, "skipped", message="locale unavailable")
                skipped += 1
            elif isinstance(status, int) and status:
                raise RuntimeError(f"guest exit {status}")
            else:
                validate_receipt(number, status)
                case.set("receipt", json.dumps(status, sort_keys=True))
        except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
            print(error, file=sys.stderr)
            ET.SubElement(case, "failure", message=str(error))
            failures += 1
        suite.attrib.update(tests=str(len(suite)), failures=str(failures), skipped=str(skipped))
        report.write_bytes(ET.tostring(suite, encoding="utf-8"))
    return int(bool(failures or skipped))


def verify(reports, *, github_context=False, revision=None, scheduled=None):
    arabic = {}
    runners, revisions, agents = set(), set(), set()
    for path in reports:
        suite = ET.parse(path).getroot()
        agent = int(suite.get("name", "").removeprefix("compatibility-"))
        if github_context:
            run, attempt, _ = current_context()
            artifact = Path(path if isinstance(path, (str, Path)) else path.name)
            if (artifact.parent.name != f"compatibility-{attempt}-{agent}"
                    or artifact.name != f"nightly-{run}-{attempt}-{agent}.xml"):
                raise ValueError(f"unexpected nightly artifact: {artifact}")
        expected = [f"{n:02} {ROWS[n - 1]}" for n in shard(agent)]
        if (suite.tag != "testsuite" or suite.get("name") != f"compatibility-{agent}"
                or suite.get("errors", "0") != "0"
                or agent in agents or [case.get("name") for case in suite] != expected
                or any(case.tag != "testcase" or len(case) for case in suite)
                or [suite.get(k) for k in ("tests", "failures", "skipped")] != ["6", "0", "0"]):
            raise ValueError(f"incomplete or failed suite: {path}")
        context = tuple(suite.get(key) for key in ("run", "attempt", "revision"))
        if (not all(re.fullmatch("[1-9][0-9]*", key or "") for key in context[:2])
                or not re.fullmatch("[0-9a-f]{40}", context[2] or "")
                or (revision is not None and context[2] != revision)):
            raise ValueError("invalid run, attempt or unexpected commit")
        if scheduled is not None and scheduled.get(agent) != (*context, suite.get("hostname")):
            raise ValueError("suite does not match scheduled job")
        for number, case in zip(shard(agent), suite, strict=True):
            receipt = json.loads(case.get("receipt", "null"), object_pairs_hook=unique)
            validate_receipt(number, receipt, context, suite.get("hostname", ""))
            if ROWS[number - 1].split()[-1] == "ar":
                arabic[number] = receipt["rtl"]
        agents.add(agent)
        runners.add((suite.get("hostname") or "").strip().casefold())
        revisions.add(context)
    if len(runners) != 4 or not all(runners) or len(revisions) != 1:
        raise ValueError("four different runners from one workflow attempt and commit required")
    if github_context:
        context = current_context()
        if revisions != {context}:
            raise ValueError("reports do not match current GitHub run, attempt and revision")
    return arabic


if __name__ == "__main__":
    if sys.argv[1] == "--verify":
        github_context = sys.argv[2:3] == ["--github-context"]
        verify(sys.argv[3:] if github_context else sys.argv[2:], github_context=github_context)
        print("PASS 24 systems, four runners, same run, attempt and revision")
    else:
        head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
        if os.environ.setdefault("GITHUB_SHA", head) != head:
            raise ValueError("checkout does not match requested revision")
        sys.exit(execute(int(sys.argv[1]), Path(sys.argv[2])))
