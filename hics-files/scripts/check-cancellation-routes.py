"""Check the cancellation inventory without executing probes or changing acceptance."""
import argparse
from functools import cache
import json
from pathlib import Path
import re
import runpy
import sys

import acceptance
from acceptance_contract import PROBE, plan
from agent_work import validate

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "docs/implementation"
AUDIT = DOCS / "audits/fast29-cancel.md"
FIELDS = re.compile(r"\bqproperty\(bool,\s*(\w+)")
COMMANDS = re.compile(r"#\[qinvokable\]\s*(?:#\[.*?\]\s*)*fn ((?:cancel|stop_)\w*)\(")
TEST = re.compile(r"#\[(?:tokio::)?test(?:\([^]]*\))?\]\s*(?:#\[[^]]+\]\s*)*(?:async\s+)?fn (\w+)\(")


def bridge(text):
    """Include new busy states even on controllers without an explicit cancel command."""
    fields = {name for name in FIELDS.findall(text)
              if (name.endswith(("busy", "_active", "ing")) and name != "sort_descending")
              or name.startswith(("creating_", "saving_", "restoring_"))}
    return fields | set(COMMANDS.findall(text))


def routes(text):
    table = text.split("| Маршрут | Первичные ID | Мост Qt | Вызов QML | Проба |\n", 1)[1]
    result = {}
    for line in table.splitlines()[1:]:
        if not line.startswith("|"):
            break
        name, ids, symbols, calls, probes = (cell.strip() for cell in line.strip("|").split("|"))
        if not name or name in result or not ids or not all((symbols, calls, probes)):
            raise ValueError(f"invalid or repeated route: {line}")
        result[name] = (ids.split(), *(column.split() if column != "-" else []
                                        for column in (symbols, calls, probes)))
    return result


@cache
def rust_tests(package):
    base = ROOT / "crates" / ("hics-fm-" + package)
    names = set()
    for subdir in ("src", "tests"):
        for path in (base / subdir).rglob("*.rs"):
            source = path.read_text()
            names.update(TEST.findall(source))
            # Some modules are compiled into the crate from the shared test tree.
            for relative in re.findall(r'#\[path\s*=\s*"([^"]+)"\]\s*mod\s+\w+;', source):
                external = (path.parent / relative).resolve()
                if external.is_relative_to(ROOT / "tests") and external.is_file():
                    names.update(TEST.findall(external.read_text()))
    return names


def probe_key(probe):
    if ":" in probe:
        package, name = probe.split(":")
        return f"rust:hics-fm-{package}:{name}"
    return {
        "qa/archive-mount/run.py": "script:archive-mount",
        "scripts/model_contracts.py": "script:model-contracts",
        "scripts/test-long-copy.py": "script:long-cancel",
        "qa/portal/trash.sh": "script:portal-trash",
        "qa/archive-undo/interrupt.py": "script:archive-interrupt",
        "qa/listing-cancel/run.sh": "script:listing-cancel",
        "qa/trash-cancel/run.sh": "script:trash-cancel",
        "scripts/test-gvfs-deadline.sh": "script:gvfs-deadline",
        "scripts/test-mount-probe-app.sh": "script:mount-probe-app",
    }.get(probe)


def command_routes(out, app, key):
    """Independent expectations. Each driver may require several distinct invocations."""
    routes = {}
    py = [sys.executable, "-B"]
    cli = app.with_name("hics-fm-cli")
    report = "qa/report-cancel/run.sh"
    listing = "qa/listing-cancel/run.sh"
    smoke = "scripts/batch-rename-smoke.py"
    guest = "scripts/test-mounted-network.sh"
    mount = "crates/hics-fm-storage/examples/mount_acceptance.rs"

    def bind(stage, argv, *probes):
        for probe in probes:
            routes.setdefault(probe, {})["script:" + stage] = list(map(str, argv))

    for stage, driver in (("listing-cancel", listing), ("trash-cancel", "qa/trash-cancel/run.sh"),
                          ("restore-progress", "qa/restore-progress/run.sh"),
                          ("permissions-progress", "qa/permissions-progress/run.sh"),
                          ("gvfs-deadline", "scripts/test-gvfs-deadline.sh"),
                          ("portal-trash", "qa/portal/trash.sh")):
        bind(stage, ["bash", driver, app, out/stage], driver)
    bind("mounted-cancel", ["bash", listing, app, out/"mounted-cancel", "fuse"], listing)
    if key == "REQ-UX-003":
        bind("ux-cancel-frames", [*py, "qa/cancel-routes/ux.py", app, out, "--alternate", "en",
                                  "--mode", "development"], listing, "qa/trash-cancel/run.sh")
    for stage, args in (("report-cancel", []), ("review-cancel", ["review"])):
        bind(stage, ["bash", report, app, out/stage, *args], report, "qa/report-cancel/probe.cpp")
    for stage, driver in (("archive-mount", "qa/archive-mount/run.py"),
                          ("archive-interrupt", "qa/archive-undo/interrupt.py")):
        bind(stage, [*py, driver, cli], driver)
    bind("model-contracts", [*py, "scripts/model_contracts.py", app, out/"model-contracts"],
         "scripts/model_contracts.py")
    bind("long-cancel", [*py, "scripts/test-long-copy.py", "--binary", app, "--output",
                         out/"long-cancel.png", "--mode", "cancel"], "scripts/test-long-copy.py")
    bind("mount-probe-app", ["bash", "scripts/test-mount-probe-app.sh", app], "scripts/test-mount-probe-app.sh")
    bind("ownership-kvm-policy", [*py, "scripts/ownership_acceptance.py", "policy", app, out/"ownership-policy"],
         "scripts/test-ownership-guest.sh")
    bind("cancel-peers", [*py, "qa/cancel-routes/peers.py", app.parent, out],
         "qa/cancel-routes/run.py", "crates/hics-fm-storage/examples/cancel_routes.rs", "scripts/storage_fixture.py")
    for stage, flow, locale, extra in (("cancel-pressure", "storage", "en", ["scripts/storage_fixture.py"]),
                                       ("cancel-recent", "recent", "ru", []),
                                       ("cancel-s3", "s3", "en", ["scripts/s3_fixture.py"])):
        env = ["env", "HICS_FM_TEST_NETWORK_PRESSURE=1"] if flow == "storage" else []
        bind(stage, [*env, *py, smoke, "--binary", app, "--flow", flow, "--locale", locale,
                     "--output", out/stage], smoke, *extra)
    flags = ["HICS_NFS_BENCH=0", "HICS_NFS_SQUASH=0"]
    bind("cancel-nfs", ["env", "-u", "HICS_GVFS_MTP_PACKAGE", *flags, "HICS_NATIVE_ONLY=0", "bash", guest],
         guest, mount, "crates/hics-fm-backend-local/examples/nfs_copy.rs")
    bind("cancel-mtp", ["env", *flags, "HICS_NATIVE_ONLY=1", "bash", guest], guest, mount)
    bind("cancel-sftp", ["env", "-u", "HICS_SFTP_GUI_CASE", "-u", "HICS_SFTP_FREEZE", "-u",
                         "HICS_ISOLATED_SFTP", "-u", "HICS_GVFS_GUI_CASE", "-u", "HICS_BRIDGE_CASE",
                         "cargo", "run", "--offline", "--locked", "-p", "hics-fm-storage",
                         "--example", "sftp_acceptance"], "crates/hics-fm-storage/examples/sftp_acceptance.rs")
    bind("cancel-search", [*py, "scripts/test-search-cancel.py"],
         "scripts/test-search-cancel.py", "search:cancel_disk_walk")

    def cargo(stage, package, target, *tests):
        bind(stage, ["cargo", "test", "--offline", "--locked", "-p", "hics-fm-" + package,
                     *target, "--", "--exact", "--show-output", *tests],
             *(package + ":" + test.split("::")[-1] for test in tests))

    cargo("cancel-connect", "storage", ["--features", "network-acceptance", "--lib"],
          "metrics::leave::leave_stalled_connections", "native::ftp::cancel::leave_ftp_while_waiting_for_greeting",
          "native::ftp::cancel::leave_ftp_during_list_closes_both_channels")
    cargo("cancel-copy-window", "backend-local", ["--test", "copy_window"],
          "declined_window_preserves_per_file_progress_and_cancellation")
    cargo("cancel-io", "backend-local", ["--lib"],
          "sys::stat_batch::tests::cancel_after_submission_drains_original_and_cancel_completions")
    for stage, target in (("cancel-create-file", "create_file"), ("cancel-mkdir", "mkdir_checked")):
        cargo(stage, "ops", ["--test", target],
              "postpublication_replacement_and_failure_need_recovery_cancellation_still_commits")
    return routes


# Check the second hop too. The wrapper's own path is not evidence that it
# still selects both modes, compiles the right helper or forwards its inputs.
DRIVER_STEPS = {
    "qa/cancel-routes/ux.py": ('("listing-cancel", (1, 2, 3, 4))', '("trash-cancel", (1, 2))',
        '("mounted-cancel", (1, 2, 5))', 'timing(log, listing=name != "trash-cancel")', 'extended_frames(root / "listing-cancel").items()', 'UX003 listing-cancel/{scenario}'),
    "scripts/test-ownership-guest.sh": ('python3 -B scripts/ownership-guest/verify.py "$result"',),
    "scripts/storage_fixture.py": ('pressure = os.environ.get("HICS_FM_TEST_NETWORK_PRESSURE") == "1"',),
    "crates/hics-fm-storage/examples/cancel_routes.rs": ('Some("udisks") => udisks()',
        'Some("multipart") => tokio::time::timeout('),
    "scripts/ownership_acceptance.py": ('"policy": ""', "flag = MODES[mode]",
        'subprocess.run(["bash", "scripts/test-ownership-guest.sh", *([flag] if flag else [])]'),
    "qa/cancel-routes/peers.py": ('"-p", "hics-fm-storage", "--example", "cancel_routes"',
        'client = debug / "examples/cancel_routes"', 'for mode in ("udisks", "multipart"):',
        'Path(__file__).with_name("run.py"), mode, client, out / mode'),
    "qa/cancel-routes/run.py": ('from storage_fixture import', 'probe = udisks if args.mode == "udisks" else multipart',
        'probe(args.binary.resolve(strict=True), root, env)'),
    "scripts/test-search-cancel.py": ('"-p", "hics-fm-search", "--lib", "execution::tests::cancel_disk_walk", "--", "--exact", "--nocapture"',
        "HICS_SEARCH_CANCEL_ROOT=str(root)"),
    "scripts/batch-rename-smoke.py": ("if a.flow == 's3': from s3_fixture import exercise exercise(env, binary, case)",
        "elif a.flow == 'recent':", "elif a.flow == 'storage':", "from storage_fixture import run_storage",
        "run_storage(env, binary, case)"),
    "scripts/test-mounted-network.sh": ("-p hics-fm-storage --example mount_acceptance",
        "-p hics-fm-backend-local --example nfs_copy", 'examples/mount_acceptance" root/usr/bin/check',
        'examples/nfs_copy" root/usr/bin/nfs-copy', 'nfs-copy &', 'check cancel check timeout',
        'HICS_NATIVE_ONLY:-0} == 1 ]]; then touch root/native-only', 'check mtp-native'),
    "qa/report-cancel/run.sh": ("qa/report-cancel/probe.cpp", "actions=(button escape)",
        'if [[ ${3:-} == review ]]; then actions=(review); fi', 'for action in "${actions[@]}"',
        'LD_PRELOAD="$out/probe.so" REPORT_ACTION="$action"'),
    "qa/listing-cancel/run.sh": ("modes=(1 2 5)", "modes=(1 2 3 4)", 'for mode in "${modes[@]}"',
        'HICS_FM_SMOKE_LISTING_CANCEL="$mode"'),
    "qa/trash-cancel/run.sh": ("for mode in 1 2;", 'HICS_FM_SMOKE_PURGE_CANCEL="$mode"'),
    "qa/restore-progress/run.sh": ("for mode in button escape;", 'MODE="$mode"',
        'grep "^UX003 restore $mode " "$d/probe.log"'),
    "qa/permissions-progress/run.sh": ("for kind in mode acl acl-escape;", "ACL_PROBE=1", "ESCAPE_PROBE=1",
        'grep "^UX003 permissions $kind " "$work/probe.log"'),
}


def command_gaps(probes, planned, table, routes, read):
    """Require every edge. A bare Rust leaf cannot replace an explicit fixture."""
    def check_driver(driver):
        source = read(driver)
        if not source:
            return f"missing {driver}"
        code = " ".join(line.strip() for line in source.splitlines() if not line.lstrip().startswith("#"))
        code = " ".join(code.split())
        for step in DRIVER_STEPS.get(driver, ()):
            if step not in code:
                return f"{driver} lacks {step}"
        return ""

    drivers = {}
    failures = {}
    for probe in sorted(probes):
        if probe not in routes:
            if ":" not in probe or probe_key(probe) not in planned:
                failures[probe] = ["no mandatory stage"]
            continue
        issues = []
        for stage, expected in routes[probe].items():
            if stage not in planned:
                issues.append(f"{stage} absent from plan")
            elif list(map(str, table.get(stage) or ())) != expected:
                issues.append(f"{stage} missing or wrong argv")
            else:
                for driver in [a for a in expected if a.endswith((".py", ".sh"))]:
                    if driver not in drivers:
                        drivers[driver] = check_driver(driver)
                    if drivers[driver]:
                        issues.append(f"{stage}: {drivers[driver]}")
        if "/" in probe and probe not in drivers:
            drivers[probe] = check_driver(probe)
        if drivers.get(probe) and not issues:
            issues.append(drivers[probe])
        if issues:
            failures[probe] = issues
    return failures


def qml_source(component):
    text = (ROOT / f"qml/Hics/Files/{component}.qml").read_text()
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", text, flags=re.S)


def delayed_progress(qml, trigger, interval=200):
    # Restrict the interval to the Timer that actually sets the progress flag.
    timers = re.findall(r"\bTimer\s*\{((?:[^{}]|\{[^{}]*\})*)\}", qml)
    return any(trigger in block and re.search(rf"(?m)^\s*interval:\s*{interval}\s*;?\s*$", block)
               for block in timers)


def listing_deadline(read):
    # The 175 ms reveal reserves 25 ms for Qt to submit the frame. Only the
    # logged frame, not this structural check, proves the 200 ms upper bound.
    qt = "crates/hics-fm-qt/"
    native = read(qt + "cpp/folder_model_shim.cpp")
    window = " ".join(read("qml/Hics/Files/HicsFileManager.qml").split())
    return all(token in native for token in (
        "constexpr int revealMs = 175;", "m_listingDelay.setSingleShot(true);",
        "m_listingDelay.setTimerType(Qt::PreciseTimer);",
        "m_listingDelay.start(revealMs - std::clamp<int>(elapsedMs, 0, revealMs));",
        "m_listingDelay.stop();", "emit listingFeedbackDueChanged();",
    )) and all(token in window for token in (
        "activationStartedMs = Format.dragClockMs();", "openResolvedDirectory(uri, Math.floor(",
        "Format.dragClockMs() - window.activationStartedMs",
    )) and all(token in read(path) for token, path in (
        ("arm_listing_feedback(elapsed_ms)", qt + "src/model/navigation.rs"),
        ("arm_listing_feedback(0)", qt + "src/model/listing.rs"),
        ("arm_listing_feedback(elapsed_ms)", qt + "src/refresh.rs"),
        ("let pending = self.rust().refresh_pending;", qt + "src/refresh.rs"),
        ("let start = pending.manual_start(self.rust().watch_gate.needs_read());", qt + "src/refresh.rs"),
        ("visible: loading && owner?.listingFeedbackDue === true", "qml/Hics/Files/FileView.qml"),
        ("--listing-log", "qa/listing-cancel/run.sh"),
    ))


def stages(key, floor=None):
    if floor is None:
        floor = plan(key, {"criteria": []}, [])
    scheduled = set(acceptance.stages_for({key: floor}))
    for stage in floor["stages"]:
        if stage not in scheduled:
            continue
        # Report leaf-name matches only. Cargo test discovery remains authoritative.
        if stage.startswith("rust:"):
            _, package, test = stage.split(":", 2)
            yield f"rust:{package}:{test.split('::')[-1]}"
        else:
            yield stage


def matrix_errors(key, matrix, requirement, scenarios, scripts):
    """Check proposed probes too. The acceptance planner only schedules PASS entries."""
    anchor = (ROOT / requirement["source"]).read_text().splitlines()[requirement["line"] - 1]
    try:
        validate(key, requirement, matrix, anchor)
    except ValueError as error:
        return [f"{key}: {error}"]
    errors = []
    for item in matrix["criteria"]:
        for probe in item.get("probes", []):
            valid = bool(PROBE.fullmatch(probe))
            if valid and probe.startswith("rust:"):
                _, package, path = probe.split(":", 2)
                valid = path.split("::")[-1] in rust_tests(package.removeprefix("hics-fm-"))
            elif probe.startswith("gui:"):
                valid = probe[4:] in scenarios
            elif probe.startswith("script:"):
                valid = valid and probe in scripts
            if not valid:
                errors.append(f"{key}: unresolved criterion probe {probe}")
    return errors


def missing_search_calls(source):
    # A worker test passing cannot establish that the product forwards cancellation.
    code = re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)
    return [name for name in ("update_until", "clear_index_until", "recent_target_until")
            if not re.search(rf"\b{name}\s*\(", code)]


# Several fixtures serve unrelated modes. Check the specific stop and its observable
# consequence, not only the presence of the shared driver.
ROUTE_STEPS = {
    "Разбор последствий сбоя": {
        "qa/report-cancel/run.sh": ("actions=(review)", "cmp "),
        "qa/report-cancel/probe.cpp": ('action == "review"', "closed review published late journal rows",
                                       "fresh review did not show pending fixture"),
    },
    "Том и авторизация udisks2": {
        "qa/cancel-routes/run.py": ("class PendingVolume", "mount-pending", 'volume.calls == ["pending"]'),
        "crates/hics-fm-storage/examples/cancel_routes.rs": ('execute("mount"', "StorageError::Cancelled", "volume()? != before"),
    },
    "Подключение и повтор": {
        "scripts/storage_fixture.py": ("PASS cancelled queued server connection",),
        "scripts/test-gvfs-deadline.sh": ("gvfs_deadline.py",),
    },
    "Сетевые чтение и запись": {
        "crates/hics-fm-storage/examples/sftp_acceptance.rs": ("cancelled.download_reporting(",
            'uploader.create("upload",-1,&source,"cancel.bin"', "cleanup after refusal and cancellation"),
    },
    "Зависший hard mount": {
        "scripts/test-mounted-network.sh": ("vers=4.2,hard", "rpc.nfsd 0", "check cancel", "check timeout", "check live"),
        "crates/hics-fm-storage/examples/mount_acceptance.rs": ("cancel(&token)", "(30..33).contains", "returned slots and reaped child"),
    },
    "MTP": {
        "scripts/test-mounted-network.sh": ("check mtp-native",),
        "crates/hics-fm-storage/examples/mount_acceptance.rs": ("device.download_observing(",
            'assert_absent!(std::path::Path::new("/export/large.bin"))', "MTP cancel with unpublished stage and reopen"),
    },
    "Многокомпонентная загрузка": {
        "qa/cancel-routes/run.py": ("def do_DELETE(", "wrong upload aborted", "premature or duplicate abort"),
        "crates/hics-fm-storage/examples/cancel_routes.rs": ('browser.create("upload"', "missing abort acknowledgement"),
    },
    "FUSE": {
        "qa/archive-mount/run.py": ("fusermount3", "normal unmount", "other mount lost"),
        "qa/listing-cancel/run.sh": ("private-fuse", "fusermount3"),
    },
}


def scenario_errors(rows, read):
    errors = []
    for label, files in ROUTE_STEPS.items():
        for path, steps in files.items():
            if label not in rows or path not in rows[label][3]:
                errors.append(f"{label}: missing scenario {path}")
                continue
            source = read(path)
            for step in steps:
                if step not in source:
                    errors.append(f"{label}: missing checkpoint {step} in {path}")
    return errors


def registered_scripts():
    # The dispatcher imports several independent command tables. Require an
    # actual executable stage, not a string in a comment or a matching prefix.
    table = acceptance.commands(Path("out"), Path("debug/hics-fm-app"), [], "development", "base")
    return {key for key, argv in table.items() if key.startswith("script:") and argv}


def audit(rows):
    registry = json.loads((DOCS / "requirements.json").read_text())["requirements"]
    sources = {item["id"]: ROOT / item["source"] for item in registry}
    found = {f"{p.stem}.{name}" for p in (ROOT / "crates/hics-fm-qt/src").rglob("*.rs")
             for name in bridge(p.read_text())}
    listed = {symbol for _, symbols, _, _ in rows.values() for symbol in symbols}
    errors = [f"unmapped: {s}" for s in sorted(found - listed)]
    errors.extend(f"obsolete: {s}" for s in sorted(listed - found))
    scenarios = runpy.run_path(str(ROOT / "scripts/visual/run.py"))["CASES"]
    scripts = registered_scripts()
    for key in ("REQ-ENG-065", "REQ-UX-003"):
        requirement = next(item for item in registry if item["id"] == key)
        matrix = json.loads((DOCS / f"audits/criteria/{key}.json").read_text())
        errors.extend(matrix_errors(key, matrix, requirement, scenarios, scripts))
    for label, (ids, _, calls, probes) in rows.items():
        for key in ids:
            if key not in sources or not re.search(rf"\|\s*{re.escape(key)}\s*\|", sources[key].read_text()):
                errors.append(f"{label}: unknown requirement {key}")
        for call in calls:
            component, receiver = call.split(":")
            qml = qml_source(component)
            if not re.search(rf"\b{re.escape(receiver)}\s*\(", qml):
                errors.append(f"{label}: missing {call}")
        for probe in probes:
            if ":" in probe:
                package, name = probe.split(":")
                exists = name in rust_tests(package)
            else:
                exists = (ROOT / probe).is_file()
            if not exists:
                errors.append(f"{label}: missing probe {probe}")
    errors.extend(scenario_errors(rows, lambda path: (ROOT / path).read_text()
                                  if (ROOT / path).is_file() else ""))
    if not listing_deadline(lambda path: (ROOT / path).read_text()):
        errors.append("FileView: missing request-relative 175..200 ms frame deadline")
    for component, trigger, delay in (
        ("TrashPanel", "panel.showRestoreProgress", 120),
        ("PropertiesDialog", "dialog.showSaveProgress", 120),
        ("SearchDialog", "progress.visible", 200),
    ):
        if not delayed_progress(qml_source(component), trigger, delay):
            errors.append(f"{component}: check {delay} ms timer for {trigger}")
    mapped = {probe for _, _, _, probes in rows.values() for probe in probes}
    for crate in sorted((ROOT / "crates").glob("hics-fm-*")):
        package = crate.name.removeprefix("hics-fm-")
        for name in sorted(rust_tests(package)):
            probe = f"{package}:{name}"
            if "cancel" in name and probe not in mapped:
                errors.append(f"unclassified test: {probe}")
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gaps", action="store_true", help="fail on missing probes or plan links")
    parser.add_argument("--details", action="store_true", help="list probes outside each mandatory set")
    args = parser.parse_args()
    rows = routes(AUDIT.read_text())
    errors = audit(rows)
    if errors:
        print(*errors, sep="\n", file=sys.stderr)
        return 1
    print(f"{len(rows)} routes. Static links only, no runtime evidence.")
    missing = [name for name, (_, _, _, probes) in rows.items() if not probes]
    print(f"No dedicated probe mapped ({len(missing)}):", ", ".join(missing))
    missing_calls = missing_search_calls((ROOT / "crates/hics-fm-qt/src/index_search.rs").read_text())
    if missing_calls:
        print("No direct Qt search call:", ", ".join(missing_calls))
    gaps = bool(missing or missing_calls)
    for key in ("REQ-ENG-065", "REQ-UX-003"):
        matrix = json.loads((DOCS / f"audits/criteria/{key}.json").read_text())
        try:
            plan(key, matrix, [])
        except ValueError as error:
            print(f"Strict matrix blocked: {error}")
            gaps = True
        # Rust tests cannot on their own establish visibility or clickability.
        candidates = {probe for _, _, _, probes in rows.values() for probe in probes
                      if key == "REQ-ENG-065" or probe.startswith(("qa/", "scripts/"))}
        out, app = Path("out"), Path("debug/hics-fm-app")
        floor = plan(key, {"criteria": []}, [])
        cases = floor["cases"]
        planned = set(stages(key, floor))
        table = acceptance.commands(out, app, cases, "development", "base")
        bindings = command_routes(out, app, key)
        outside = command_gaps(candidates, planned, table, bindings, lambda path:
                               (ROOT / path).read_text() if (ROOT / path).is_file() else "")
        print(f"{key}: incomplete mandatory routes ({len(outside)}/{len(candidates)})")
        if args.details:
            for probe in sorted(candidates):
                if probe in outside:
                    print("  ", probe, ":", "; ".join(outside[probe]))
                elif probe in bindings:
                    print("  ", probe, "<-", ", ".join(bindings[probe]))
        gaps |= bool(outside)
    return 2 if args.gaps and gaps else 0


if __name__ == "__main__":
    sys.exit(main())
