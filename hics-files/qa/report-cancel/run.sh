#!/usr/bin/env bash
# Private fixture. The app must cancel an in-flight read and accept only the retry.
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
app=$(realpath -e "$1")
out=$(realpath -m "$2")
case "$(findmnt -no FSTYPE -T "$(dirname "$out")")" in tmpfs|ramfs|"") exit 1 ;; esac
mkdir "$out"
export TMPDIR="$out"
g++ -std=c++20 -shared -fPIC -Wall -Wextra -Werror -o "$out/probe.so" \
    qa/report-cancel/probe.cpp $(pkg-config --cflags --libs Qt6Quick Qt6Test) -ldl
actions=(button escape)
if [[ ${3:-} == review ]]; then actions=(review); fi
if [[ ${3:-} == operations ]]; then actions=(search page export); fi
if [[ ${3:-} == metadata ]]; then actions=(metadata); fi
for action in "${actions[@]}"; do
    work="$out/$action"
    mkdir -p "$work"/{home,run,config,data,cache,state/hics-fm/reports}
    python3 -B scripts/view_profile.py "$work/config"
    report="$work/state/hics-fm/reports/last-copy-report.json"
    if [[ $action == review ]]; then
        report="$work/state/hics-fm/undo.jsonl"
    fi
    python3 -B - "$report" "$action" <<'PY'
import json
from pathlib import Path
import sys
report = dict(format="hics-copy-report", version=1, resultsComplete=True,
              requestedSources=["file:///first", "file:///second", "file:///pending"],
              results=[dict(uri="file:///" + name, name=name, status="error", detail="private")
                       for name in ("first", "second")], padding="x" * 150000,
              summary=dict(phase=4, total=3, processed=2, copied=0, failed=2,
                           warnings=0, unprocessed=1, error="cancelled"))
path = Path(sys.argv[1])
if sys.argv[2] == "metadata":
    report.update(requestedSources=["file:///first"],
                  results=[dict(uri="file:///first", name="first", status="warning",
                                detail="diagnostic-17", operationId="operation-17",
                                metadataWarnings=dict(ownerDenied=True, xattrsUnsupported=True,
                                                      selinuxDenied=False, capabilitiesDenied=False))],
                  summary=dict(phase=3, total=1, processed=1, copied=1, failed=0,
                               warnings=1, unprocessed=0, error=""))
if sys.argv[2] == "escape":
    report["results"][1]["uncertain"] = True
if sys.argv[2] in ("search", "page", "export"):
    names = [f"row-{i:02}.txt" for i in range(25)] + ["zulu.txt"]
    report.update(requestedSources=["file:///" + name for name in names],
                  results=[dict(uri="file:///" + name, name=name, status="ok", detail="")
                           for name in names],
                  summary=dict(phase=3, total=26, processed=26, copied=26, failed=0,
                               warnings=0, unprocessed=0, error=""))
if sys.argv[2] == "review":
    # As in gui-smoke.py --journal-fixture pending, only in a new disposable profile.
    report = dict(v=1, op="01D39ZY06FGSCTVN4T2V9PKHFZ", ts="2026-11-27T00:00:00.000Z",
                  k="op.begin", kind="mkdir", source=None,
                  target=(path.parents[2] / "home/must-not-exist").as_uri())
with path.open("x") as stream:
    stream.write(json.dumps(report) + "\n")
PY
    cp "$report" "$work/before"
    (
        cd "$work/home"
        timeout -k 3 35 env -i HOME="$PWD" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" \
            XDG_DATA_HOME="$work/data" XDG_STATE_HOME="$work/state" XDG_RUNTIME_DIR="$work/run" TMPDIR="$work/run" \
            PATH=/usr/bin LANG=en_US.UTF-8 QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software \
            dbus-run-session -- env LD_PRELOAD="$out/probe.so" REPORT_ACTION="$action" REPORT_FIXTURE="$report" "$app"
    ) >"$work/probe.log" 2>&1 || { tail -40 "$work/probe.log" >&2; exit 1; }
    if [[ $action == metadata ]]; then
        grep -Fx 'PASS saved metadata summary and details' "$work/probe.log"
        test -s "$work/details.png"
        cmp "$report" "$work/before"
        continue
    fi
    if [[ $action == review || ${3:-} == operations ]]; then
        if grep -E 'hics-fm-qml:|QQmlApplicationEngine failed|ReferenceError:|TypeError:|Binding loop' "$work/probe.log" >&2; then exit 1; fi
        python3 -B qa/report-cancel/check.py "$action" "$work/probe.log"
    else
        grep -F "PASS report cancellation $action " "$work/probe.log"
    fi
    if [[ $action == export ]]; then
        PYTHONPATH=scripts python3 -B - "$report" "$work/before" <<'PY'
import json
from pathlib import Path
import sys
from fixture_checks import expect_equal
saved, original = map(Path, sys.argv[1:])
expect_equal(json.loads(saved.read_bytes()), json.loads(original.read_bytes()), case="full export")
expect_equal(list(saved.parent.iterdir()), [saved], case="no unpublished temporary")
PY
    else
        cmp "$report" "$work/before"
    fi
    if [[ ${3:-} == operations ]]; then
        test -s "$work/retry.png"
    fi
    test -s "$work/pending.png"
done
