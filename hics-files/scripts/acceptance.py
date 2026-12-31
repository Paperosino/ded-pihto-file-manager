#!/usr/bin/env python3
"""One acceptance entry point. Plans are data. Only reviewed commands run."""
import argparse
import acceptance_cache as cachelib
import diagnostic_rust
import grid_draw_oracle
import cancel_admission
import json
import view_perf_oracle
import os
from pathlib import Path
import re
import shutil
from contextlib import contextmanager
import signal
import subprocess
import sys
import tempfile

import agent_work as work
import work_guard as guard
import acceptance_contract as contract
sys.path.insert(0,str(work.ROOT/"scripts/visual"))


ROOT = work.ROOT
PY = [sys.executable, "-B"]
SEC084_CHECKS = frozenset((
    "app-and-cli-diagnose-real-fields",
    "qt-version-from-qmake-build-query",
    "cli-backends-follow-gvfs-feature",
    "sysfs-drm-device-allowlist",
    "diagnose-source-has-no-secret-path-content-inputs",
    "app-diagnose-runtime-sentinels-and-host-fields",
    "cli-diagnose-runtime-sentinels-and-host-fields",
    "diagnose-extra-argument-rejected-without-echo",
    "negative-control-rss-field",
    "negative-control-mount-count",
    "negative-control-excluded-secrets",
    "negative-control-home-redaction",
    "negative-control-kernel-path",
    "negative-control-sysfs-attribute",
    "negative-control-qmake-status",
    "negative-control-app-qt-mismatch",
    "negative-control-app-backends-mismatch",
    "negative-control-app-gvfs",
    "negative-control-cli-qt-mismatch",
    "negative-control-cli-backends-mismatch",
    "negative-control-cli-gvfs",
    "negative-control-diagnose-reads-runtime-env",
    "negative-control-diagnose-reads-outside-path",
    "negative-control-diagnose-embeds-file-content",
    "negative-control-diagnose-hardcodes-kernel",
    "negative-control-diagnose-hardcodes-version",
    "negative-control-diagnose-reads-qt-from-runtime-env",
    "negative-control-build-hardcodes-qt",
    "negative-control-cli-backends-hardcoded",
    "negative-control-cli-gvfs-feature-bypassed",
    "negative-control-cli-claims-qt",
    "negative-control-drm-allows-connector-nodes",
    "negative-control-report-exposure-oracle",
))
OWNER_LINES = ("PASS: second application process loads saved report via journal button and renders full results without journal/file mutation",
               "PASS: actual saved complete report accessible after copy dialog close/reset, private mode and schema",
               "PASS: root-owned SUID copy owner warning visible in expanded report detail",
               "PASS: root-owned SUID copy report warning and target state")
WARNINGS = ["ownerDenied","specialBitsCleared"]


def require(value, message):
    if not value:
        raise ValueError(message)


sha=cachelib.sha


def read(path):
    return json.loads(path.read_text(),object_pairs_hook=work.unique)


def save(path, data):
    path.write_text(json.dumps(data,ensure_ascii=False,indent=2)+"\n")


def exact_lines(log, markers):
    lines=set(log.splitlines())
    missing=set(markers)-lines
    require(not missing, f"missing exact marker(s): {sorted(missing)}")


def audit_background_delivery(plans, text):
    if "REQ-OPS-133" not in plans:
        return
    signals=re.findall(r"^MEASURE copy signals: updates=(\d+) max_gap=(\d+) ms$", text, re.M)
    require(len(signals)==2 and all(int(n)>=3 and 0<int(gap)<=117 for n,gap in signals),
            "REQ-OPS-133: missing background signals or delivery exceeded 117 ms")


def audit_keymap(stage, text):
    expected = {
        "script:keyboard-routes": ["PASS §13 application routes 105 106"],
        "script:keyboard-extended": [
            "PASS §13 application routes 4 14 15 28 29 39 60 67 70 86 87 103 104 112 97 107 113 114 116 117 122 76 96 98 99 102 45 118",
            "PASS §13 isolated Qt rows=95, keys=103, separate application rows=30, dedicated=71, exceptions=0"],
    }
    if stage in expected:
        actual = [line for line in text.splitlines() if line.startswith("PASS §13")]
        require(actual == expected[stage], f"{stage}: incomplete or duplicated §13 coverage")


EXTENDED_KEYBOARD_MARKERS = (
    "PASS keyboard 45 hard reload empty single and batch separation",
    "PASS refresh visible thumbnails with Ctrl+Alt+R",
    "PASS keyboard Ctrl+Alt+L four literal link targets",
    "PASS keyboard copyTo hard link and inode",
    "PASS vim-keys rectangle shrink mark local return",
    "PASS vim-dot copy rename trash autorepeat undo",
    "PASS side-preview 1100x760 Ctrl+Alt+O Home Down Home focus pixels Vim zi",
    "PASS side-preview 640x480 Ctrl+Alt+O Home Down Home focus pixels Vim zi",
    "PASS side-preview 1100x760 Ctrl+4 region Escape tree address rename",
    "PASS side-preview 640x480 Ctrl+4 region Escape tree address rename",
    "PASS keyboard danger-confirm cancel swap return enter",
    "PASS vim-ex fields ime reject mkdir cd touch rename trash undo",
    "PASS keyboard ops errors and disk evidence",
    "PASS tree-walk Escape subtree all hidden collapse cursor",
    "PASS tree Ctrl+Alt+Space a/b expanded collapsed focus a",
    "PASS 117 Ctrl+Alt+S allocated bytes visible Escape focus",
)

def audit_extended_controls(text):
    lines = text.splitlines()
    for marker in EXTENDED_KEYBOARD_MARKERS:
        require(lines.count(marker) == 1, f"expected one {marker}")


GOVERNANCE_CHECKS = {
    "script:governance": (
        "REQ-ENG-012 packaging-no-outside-destdir-writes",
        "REQ-ENG-012 packaging-destdir-required",
        "SELF-TEST packaging-destdir-oracle",
    ),
    "script:governance-034": (
        "REQ-ENG-034 clippy-current-dir-disallowed",
        "REQ-ENG-034 no-cwd-relative-paths-in-core",
        "REQ-ENG-034 cache-dir-rejects-relative-base",
        "REQ-ENG-034 mime-search-paths-absolute",
        "REQ-ENG-034 trash-data-home-absolute",
        "REQ-ENG-034 search-env-roots-absolute",
        "REQ-ENG-034 storage-env-and-ssh-paths-absolute",
        "REQ-ENG-034 glib-user-dirs-absolute",
        "REQ-ENG-034 path-environment-roots-absolute",
        "REQ-ENG-034 qt-app-env-roots-absolute",
        "REQ-ENG-034 palette-state-path-absolute",
        "REQ-ENG-034 remember-key-absolute-guard",
        "SELF-TEST cwd-relative-path-oracle",
        "SELF-TEST absolute-guard-oracle",
    ),
    "script:governance-038": (
        "REQ-ENG-038 rust-production-error-messages-english",
        "REQ-ENG-038 move-entry-error-templates-english",
        "REQ-ENG-038 qt-qml-no-raw-russian-errors",
        "REQ-ENG-038 error-codes-routed-through-message-catalog",
        "SELF-TEST rust-error-english-oracle",
        "SELF-TEST qml-raw-russian-oracle",
        "SELF-TEST qt-translation-oracle",
    ),
}


def audit_script(stage,text):
    audit_keymap(stage, text)
    if stage.startswith("script:ownership-kvm-"):
        from ownership_acceptance import MODES, artifacts
        mode=stage.removeprefix("script:ownership-kvm-")
        require(mode in MODES, "unknown ownership guest mode")
        stem="guest"+MODES[mode][1:]
        for ext in artifacts(mode):
            require(len(re.findall(r"(?m)^[0-9a-f]{64} "+re.escape(stem+"."+ext)+r"$",text))==1,
                    "missing or duplicate ownership guest output")
        if mode == "system-copy":
            exact_lines(text, ["PASS admin publish scoped polkit and durable bytes",
                               "PASS KVM CLI /etc copy, DAC denial, supplementary group, revocation and disk bytes",
                               "PASS live ownership KVM system-copy"])
        elif mode == "cancel":
            stamps = re.findall(r"(?m)^UX003 owner stop ready_ns=([0-9]+) frame_ns=([0-9]+)$", text)
            hold = re.findall(r"(?m)^OWNER prompt_held_ms=([0-9]+)$", text)
            require(len(stamps) == 1 and 0 < int(stamps[0][0]) <= int(stamps[0][1]) <= 200_000_000,
                    "missing or late authorization frame")
            require(len(hold) == 1 and 500 <= int(hold[0]) < 40_000, "authorization was not held")
            for marker in ("PASS UX003 owner authorization stopped, file unchanged on disk",
                           "PASS live ownership KVM cancel"):
                require(text.splitlines().count(marker) == 1, "missing or duplicate " + marker)
        else:
            exact_lines(text,["PASS live ownership KVM "+mode])
    elif stage=="script:dependency-graph":
        exact_lines(text,["PASS REQ-ARC-001 workspace and nine forbidden dependency mutations"])
    elif stage=="script:minimal-build":
        exact_lines(text,["PASS REQ-ENG-146 minimal workspace, preview only, no heavy ELF dependencies"])
    elif stage=="script:ux009-network":
        from network_oracle import CASES
        exact_lines(text,["PASS network controls: TCP, UDP4/6 sendto+sendmsg, UNIX",
                          *("PASS network session: "+case for case in CASES)])
    elif stage=="script:vfs-example":
        exact_lines(text,["test user_preference_overrides_backend_priority ... ok",
                          "test invalid_and_unregistered_schemes_are_rejected ... ok"])
    elif stage=="script:icon-layer":
        exact_lines(text,["PASS accelerated icon invalidation","PASS display 1.0"])
    elif stage=="script:display-contracts":
        exact_lines(text,["PASS HICS style bindings and token defaults",
                          "PASS display 1.0","PASS display 1.5","PASS display 2.0"])
    elif stage=="script:must-use":
        counts = [re.findall(rf"^PASS ENG-{rule} production targets=([1-9][0-9]*) all features$", text, re.M)
                  for rule in ("032", "046")]
        require(len(counts[0]) == 1 and counts[0] == counts[1], "incomplete production lint evidence")
    elif stage=="script:clone-cost":
        for name in ("uri/clone_1m","batch/pattern","batch/regex","batch/uppercase","batch/transliteration"):
            prefix = '{"bench":"' + name + '","ns":'
            require(len(re.findall("^"+re.escape(prefix)+r"[1-9][0-9]*}$",text,re.M))==1,
                    f"missing or duplicate clone measurement {name}")
        for sample in ("selection/range_100k", "row/ownership_100k shared=true", "row/ownership_100k shared=false"):
            require(len(re.findall("^"+re.escape(sample)+r" ns=[1-9][0-9]*$",text,re.M))==1,
                    f"missing or duplicate clone measurement {sample}")
    elif stage=="script:rust-contracts":
        exact_lines(text,["PASS Rust interface contracts","PASS structured startup error",
                          "INFO ENG-100 nonstandard test declarations 0"])
        require(re.search(r"^PASS ENG-100 integration targets [1-9][0-9]*$",text,re.M),
                "missing integration target inventory")
    elif stage=="script:uri-replay":
        require(re.search(r"^PASS F-07 [1-9][0-9]* names$",text,re.M),"missing URI replay")
        exact_lines(text,["PASS tab profile compatibility"])
    elif stage=="script:isolated-contracts":
        exact_lines(text,["PASS watch interleavings","PASS archive memory effects",
                          "PASS archive fuzz targets use FakeVfs"])
    elif stage=="script:artifact-privacy":
        exact_lines(text,["PASS private artifact encodings and boundaries"])
    elif stage=="script:core-isolation":
        exact_lines(text,["PASS core source isolation","PASS core syscall isolation"])
    elif stage=="script:runtime-contracts":
        exact_lines(text,["PASS runtime contracts"])
    elif stage=="script:directory-bench":
        exact_lines(text,["PASS seven Criterion distributions"])
    elif stage=="script:projection":
        exact_lines(text,["PASS independent projection, link updates and selected identity after sort"])
    elif stage=="script:metadata-window":
        matches=re.findall(r"^PASS metadata window rows=(\d+) batches=(\d+) lazy=([01]) frame_ns=([1-9]\d*) rss_delta_kib=(-?\d+)$",text,re.M)
        require([(int(n),int(b),int(lazy)) for n,b,lazy,_,_ in matches]==
                [(5001,5,1),(5000,5,0),(5001,5,0),(10000,10,1),(10000,10,0)],"missing metadata window cases")
        peaks = re.findall(r"^MEASURE memory rows=(\d+) baseline_kib=(\d+) delivery_hwm_kib=(\d+) final_hwm_kib=(\d+)$",text,re.M)
        require([n for n,*_ in peaks]==[n for n,*_ in matches] and
                all(0<int(base)<=int(delivery)<=int(final) for _,base,delivery,final in peaks),
                "missing or inconsistent memory samples")
        exact_lines(text,["PASS viewport metadata before full refresh","PASS selected rename and same-path replacement"])
    elif stage=="script:listing-delivery":
        require(text.splitlines().count("PASS synchronous navigation resets, spaced batches and cancelled listing")==2
                and text.splitlines().count("PASS intact before first swap")==1
                and text.splitlines().count("PASS stale removed and locked preserved")==1
                and re.search(r"^MEASURE listing statx gui=0 workers=[1-9]\d*$",text,re.M),
                "missing navigation timing or fallback trace")
    elif stage=="script:model-contracts":
        exact_lines(text,["PASS model syscall guard with injected read","PASS model data 100 reads without I/O","PASS no dataChanged after cancellation",
                          "PASS pattern progress button", "PASS pattern progress escape",
                          "PASS fatal Qt model tester"])
    elif stage=="script:quality-routes":
        exact_lines(text,["PASS "+key for key in ("ENG-094","ENG-095","ENG-101","ENG-182",
                                                   "TEST-123","TEST-181","TEST-182")])
    elif stage=="script:sway-views":
        exact_lines(text,["PASS native Sway views without Hyprland IPC"])
    elif stage=="script:delegate-reuse":
        exact_lines(text,["PASS independent persistent inline rename namespace/inode/bytes/journal: "+mode
                          for mode in ("details","tree")])
    elif stage=="script:presentation":
        exact_lines(text, ["PASS "+key for key in ("ENG-045","ENG-096","ENG-076","ENG-080","ENG-082",
                          "UX-021","KBD-071","I18N-009","TEST-075","ENG-074","QtTest ru Fusion","QtTest en Material")])
        require("Traceback" not in text and "FAILED" not in text,"Qt contract failure")
    elif stage=="script:nightly-receipts":
        require(re.search(r"^Ran [1-9][0-9]+ tests in ",text,re.M) and text.rstrip().endswith("\nOK"),
                "nightly receipt suite missing, skipped or failed")
    elif stage=="script:archive-budgets":
        exact_lines(text, ["PASS ARCV-076 13 spec budgets, CLI overruns and CI verdict"])
    elif stage=="script:vfs-budgets":
        exact_lines(text, ["PASS VFS 13 spec budgets and 26 CLI rejection cases"])
    elif stage=="script:vfs-listing":
        exact_lines(text,["PASS paired VFS listing and cancellation"])
        for n in (10000,100000):
            for mode in ("lazy","eager"):
                require(re.search(rf"^LIST {n} {mode} [1-9][0-9]* [1-9][0-9]*$",text,re.M),"missing listing sample")
    elif stage=="script:listing-nightly":
        exact_lines(text,["PASS VFS-095","test streaming_dirents_retain_only_bounded_batches ... ok"])
        rss = re.search(r"synthetic 5000000 dirents: peak RSS growth (\d+) KiB",text)
        require(rss and int(rss[1])<=8192, "listing exceeded RSS limit or measurement missing")
    elif stage=="script:operation-inventory":
        spec=(ROOT/"docs/spec/07-file-operations.md").read_text().split("### 7.2.",1)[1].split("### 7.3.",1)[0]
        names=re.findall(r"^\| `(\w+)` \|",spec,re.M)
        require(len(set(names))==16 and re.findall(r"^EXECUTED (\w+)$",text,re.M)==names,
                "incomplete §7.2 operation inventory")
        exact_lines(text,["COVERAGE §7.2 16"])
        timing=re.findall(r"^MEASURE seed=87 vfs_ns (\d+) cp_ns (\d+)$",text,re.M)
        require(len(timing)==1 and not re.search(r"^FAIL ",text,re.M),"missing measurement or failed operation")
        vfs,cp=map(int,timing[0])
        require(min(vfs,cp)>0 and (vfs>120_000_000 or 2*vfs>3*cp)==("BUDGET MISS copy_5k_small " in text),
                "incorrect copy budget classification")
    elif stage=="script:host-docs":
        exact_lines(text,["PASS SDK type examples 5 9","PASS SDK visibility and documentation lints",
                          "PASS search warning fields"])
    elif stage=="script:release-contracts":
        exact_lines(text, ["PASS "+key for key in
                          ("ENG-001","ENG-002","TEST-125","TEST-023","ENG-055","ENG-158","PLAN-006")])
        require("Traceback" not in text and "FAILED" not in text,"contract checks failed")
    elif stage=="script:supply":
        exact_lines(text, ["PASS "+key for key in
                          ("ENG-063","ENG-117","ENG-122","ENG-143","ENG-144","ENG-148",
                           "ENG-151","SEC-120","SEC-121","SEC-125")])
        require("Traceback" not in text and "FAILED" not in text,"supply chain policy exception")
    elif stage=="script:ci-reports":
        exact_lines(text, ["PASS TEST-131","PASS TEST-133","PASS PR controls"])
    elif stage=="script:quality":
        exact_lines(text, ["PASS TEST-"+num for num in
                          ("029", "140", "141", "143", "150", "151", "152", "153", "154", "155")])
        require("Traceback" not in text, "quality policy exception")
    elif stage=="script:integration-policy":
        exact_lines(text, ["PASS "+key for key in
                          ("ENG-120", "ENG-123", "ENG-125", "ENG-128", "ENG-130",
                           "ENG-131", "ENG-132", "ENG-142", "ENG-187", "SEC-124")])
        require("Traceback" not in text, "integration policy exception")
    elif stage=="script:risk-decisions":
        decisions = [row for row in text.splitlines() if row.startswith("PASS RISK-004")]
        require(decisions == ["PASS RISK-004 decisions R-P01"], "missing or unexpected risk decision")
    elif stage=="script:milestone-gate":
        exact_lines(text, ["PASS "+key for key in
                          ("PLAN-001", "PLAN-002", "PLAN-004", "PLAN-005", "PLAN-007",
                           "RISK-001", "RISK-002", "RISK-003", "RISK-005", "TEST-164", "release scenarios")])
        require("Traceback" not in text, "milestone exception")
    elif stage=="script:task-gate":
        exact_lines(text, ["PASS "+key for key in ("ENG-140", "ENG-141", "ENG-183", "ENG-184",
                     "ENG-185", "ENG-192", "ENG-193", "ENG-194", "ENG-195", "TEST-160",
                     "board checks", "board integration")])
        require("Traceback" not in text, "task policy exception")
    elif stage=="script:release-policy":
        exact_lines(text, [
            "PASS release freeze and provenance",
            "PASS release version and migration",
            "PASS release hotfix scope",
            "PASS release dated English notes and issues",
            "PASS release immutable tags and corrective tag",
            "PASS release versioned workspace and unstable opt-in",
            "PASS release workflow candidate binding",
        ])
    elif stage=="script:nfs-squash":
        exact_lines(text, [
            "PASS: NFS ACL server refusal and unchanged mode",
            "PASS: NFS unprivileged copy owner denial",
            "PASS: NFS interrupted worker stage removed without publication",
            "PASS: NFS frozen cleanup, concurrent local listing and bounded reap",
            "PASS: NFSv4 interrupted close, local listing and reap after resume",
            "PASS: NFS metadata CLI and Qt refused, original values preserved",
            "PASS: NFS stat saturation, independent local metadata, cancellation and reap",
            "PASS: NFS empty file identity, exclusive create and symlink preserved",
            "PASS: NFS mkdir checked parent, durable identity, collision and plain create",
            "PASS: NFS listing 130 sizes, 132 identities and both symlink states",
            "PASS: NFS pinned tree size, hidden file, hardlink and external symlink",
            "PASS: NFS listing open, local directory, cancellation, deadline and reap",
            *[f"PASS: NFS Qt {op} denied, server values preserved"
              for op in ("tag-add", "field-update", "rating", "comment")],
        ])
        require(len(re.findall(r"(?m)^PASS: NFS root_squash owner_denied nfs_server_denied "
                               r"uid/gid=65534 xattr=Err\(Os \{ code: (?:1|13),", text)) == 1,
                "missing or ambiguous NFS root_squash errno")
        for key in ("user.hics-test", "user.xdg.tags", "user.hics.comment"):
            prefix = (f"PASS: strict NFS directory copy {key} vfs.published "
                      "uri=file:///mnt/protected-directory source=vfs.nfs_metadata_denied "
                      "uri=file:///mnt/protected-directory ")
            require(sum(line.startswith(prefix) and line.endswith(("(os error 1)", "(os error 13)"))
                        for line in text.splitlines()) == 1, f"invalid strict NFS receipt for {key}")
    elif stage=="script:root-policy":
        exact_lines(text,["PASS descriptor root policy"])
    elif stage=="script:vfs-guidance":
        exact_lines(text,[f"PASS {lang} 19 VFS codes and 20 errno messages" for lang in ("ru","en")])
    elif stage=="script:property-columns":
        exact_lines(text,["PASS list property "+key for key in ("custom","restart","xdg-rating","rating","resolution","tags","color","comment","xdg-comment","opened","uid","gid","mode","links","inode","user.project","absent","JPEG","BMP","WEBP","PSD","QOI","DDS","ICO","PCX","PPM","TIFF","broken","hide","hidden-restart")])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"property column diagnostic")
    elif stage=="script:annotation-editor":
        exact_lines(text,["PASS annotation editor "+action for action in (
            "tag-add","tag-remove","tag-move","field-create","field-update","field-rename","field-remove",
            "rating","xdg-rating","comment","comment-append","xdg-comment","xdg-comment-append",
            "narrow","pseudo","conflict","swap","duplicate","cancel")])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"annotation editor diagnostic")
    elif stage=="script:metadata-patches":
        exact_lines(text,["PASS metadata "+action for action in (
            "tags-set","tags-add","tag-move","tags-remove","field-create","field-update","fields-merge",
            "field-rename","field-remove","rating-adjust","xdg-rating-adjust","comment-append",
            "xdg-comment-append","rejected edits preserve file, xattrs, cache and journal")])
    elif stage=="script:own-metadata":
        exact_lines(text,[
            "PASS journal admission, raw identity, no value leakage and no mutation under contention",
            "PASS Unicode tags, KDE raw backslashes, bounded enumeration, unrelated raw xattr",
            "PASS SQLite rebuild, two ratings, clamping, schema, external replacement and detached state",
            "PASS EACCES and ENOTSUP fallback, per-field portability and external xattr precedence",
            "PASS six pre-publication errors retain their category and operation ID",
            "PASS failed SQLite commit after xattr publication: restart, admission block, review without replay",
            "PASS symlink, FIFO and substituted DB refused without touching target",
            "PASS injected statx EACCES retained all 100 names and 99 exact sizes"])
    elif stage=="script:tag-rename":
        exact_lines(text,["PASS read-only plan, input validation, aliases and exclusions",
                          "PASS recursive rename, normalized merge, progress, journal and SQLite",
                          "PASS no-op replay, byte paths, case-only and malformed input",
                          "PASS SIGINT and concurrent edit preserve committed prefix and retry"])
    elif stage=="script:cli-history":
        exact_lines(text,["PASS journal export matches independent disk records",
                          "PASS dry-run, all four exit codes, partial batch, symlink, raw bytes and shared journal"])
    elif stage=="script:action-permissions":
        exact_lines(text,["PASS signed cdylib pair, pinned key, invalid ELF and permission boundaries",
                          "PASS action grants and exact exec sequence",
                          "PASS denied actions preserve selection and private diagnostics"])
    elif stage=="script:actions":
        exact_lines(text,["PASS actions system and XDG resolution",
                          "PASS actions production deadline"])
    elif stage=="script:progress":
        peaks=re.findall(r"^MEASURE rolling second: peak=(\d+)$",text,re.M)
        require(len(peaks)==1 and 0<int(peaks[0])<=10,"missing or excessive rolling copy rate")
        signals=re.findall(r"^MEASURE copy signals: updates=(\d+) max_gap=(\d+) ms$",text,re.M)
        require(len(signals)==1 and int(signals[0][0])>=3 and
                0<int(signals[0][1])<=117,"missing or invalid copy signal measurement")
        measurements=re.findall(r"^MEASURE progress cadence: updates=(\d+) max_gap=(\d+) ms$",text,re.M)
        require(len(measurements)==1 and int(measurements[0][0])>=3 and
                0<int(measurements[0][1]),"missing or invalid progress measurement")
    elif stage=="script:interprogram":
        require(re.search(r"^PASS: external DnD both directions and independent clipboard peer .+$",text,re.M),
                "missing interprogram result")
    elif stage=="script:suspend":
        exact_lines(text,["PASS login1 paused transfer, journal checkpoint, resumed and respected manual pause",
                          "PASS login1 delay descriptor released after drain and rearmed twice",
                          "PASS login1 stale acknowledgement, duplicate events and bounded release",
                          "PASS idle index process drained and resumed twice"])
    elif stage in ("script:places-xdg","script:places-pointer","script:places-narrow"):
        report=json.loads(text)
        expected={"script:places-xdg":["xdg"],"script:places-pointer":["pointer-write","pointer-read"],
                  "script:places-narrow":["write","read","sections-write","sections-read","sections-tags","sections-tag-read","sections-invalid"]}
        require(report.get("status")=="pass" and report.get("phases")==expected[stage],"incomplete places flow")
        if stage=="script:places-xdg":
            require(report.get("headless")=="matched","missing live model and CLI comparison")
        else:
            require(report.get("narrow") is True,"missing narrow drawer")
    elif stage=="script:layout":
        exact_lines(text,["PASS Orthodox F5 copied to opposite pane","PASS spatial three sibling windows and unchanged parent"])
    elif stage=="script:file-inspection":
        exact_lines(text,["PASS file properties shared=1 input=mouse crc=f41583e3",
                          "PASS file properties shared=1 input=keyboard crc=f41583e3",
                          "PASS file properties shared=0 input=mouse crc=f41583e3"])
    elif stage in ("script:barriers-normal", "script:grouped-normal"):
        from check_copy_durability import verify_recovery
        verify_recovery(stage.split(":")[1], text)
    elif stage=="script:copy-barriers":
        exact_lines(text,["PASS 9 replay boundaries including torn Step and Commit", "PASS barrier 1 published=0 pending=1", "PASS barrier 2 published=1 pending=1",
                          "PASS barrier 65 published=64 pending=0", "PASS barrier 408 published=401 pending=0",
                          "INJECT journal sync 65 EIO", "PASS sync failure stopped after 63 confirmed copies",
                          "PASS barrier eio published=64 pending=0"])
    elif stage=="script:preview-textures":
        lines = text.splitlines()
        require(len(lines)==4 and lines[:2]==["PASS delegate image routes",
                "PASS bounded lifetime, stale release and retained pixels"]
                and lines[-1]=="PASS parallel texture budget", "incomplete provider checks")
        sample = re.fullmatch(r"requestTexture calls=8192 max_ns=(\d+)",lines[2])
        require(sample and 0 < int(sample[1]) <= 1000000, "texture callback exceeded 1 ms")
    elif stage=="script:view-memory":
        require(re.search(r"^Ran 3 tests in [0-9.]+s$",text,re.M) and text.rstrip().endswith("OK"),
                "missing paired memory tests")
    elif stage in ("script:thumbnail-grid","script:thumbnail-dense"):
        rows = text.splitlines()
        require(len(rows) == 2 and rows[-1] == "PASS grid 5000 cached images after warmup",
                "missing live grid traversal")
        sample = json.loads(rows[0])
        if stage=="script:thumbnail-dense":
            times=sample.get("move100_ms", [])
            require(100 <= len(times) <= sample["framesWith100Ready"] <= sample["loadedPages"]
                    and sample.get("visibleTiles",0) >= 100
                    and sample["maxReadyVisible"] >= 100 and all(map(view_perf_oracle.positive,times))
                    and sorted(times)[(len(times)*99-1)//100] == sample.get("move100_p99_ms"),
                    "missing or inconsistent dense grid timings")
        require(sample["rows"] == 5000 and sample["recycled"] and sample["low"] == 0
                and sample["high"] == 4999 and sample["loadedPages"] >= 100
                and sample["scroll_ms"] >= 60000 and sample["warm_kib"] > 0
                and 0 < sample["peak_sample_kib"] <= sample["warm_kib"] + 20480
                and 0 < sample["final_kib"] <= sample["warm_kib"] + 20480,
                "grid warm RSS or cache coverage")
    elif stage=="script:thumbnail-media":
        rows=text.splitlines()
        require(any(line.startswith("PASS REQ-THM-073 mediaplayer-route-video:") for line in rows)
                and any(line.startswith("PASS REQ-THM-073 mediaplayer-route-audio:") for line in rows)
                and any(line.startswith("PASS REQ-THM-073 sparse-4gib-no-full-load:") for line in rows)
                and any(line.startswith("PASS REQ-THM-073 no-source-helper-sparse:") for line in rows)
                and any(line.startswith("PASS REQ-THM-073 invalid-media-error-action:") for line in rows)
                and any(line.startswith("PASS REQ-THM-073 open-external-action:") for line in rows),
                "incomplete media preview route or bounded-load evidence")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"media preview reported failure")
        require(re.search(r"^SUMMARY thumbnail-media: \d+ PASS, 0 FAIL/GAP; 1 id covered \(THM-073\)$",text,re.M),
                "media preview summary incomplete")
    elif stage=="script:thumbnail-notifications":
        rows=text.splitlines()
        require(any(line.startswith("PASS REQ-THM-029 thumbnail-model-notification-batches:") for line in rows),
                "missing batched model notification evidence")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"notification probe reported failure")
        require(rows[-1]=="SUMMARY thumbnail-render: 1 PASS, 0 FAIL/GAP; 1 ids covered",
                "notification probe summary incomplete")
    elif stage=="script:thumbnail-render-space":
        rows=[line for line in text.splitlines() if not line.startswith("EVIDENCE ")]
        require(len(rows)==4 and rows[0].startswith("PASS REQ-THM-071 space-measurement-complete:")
                and rows[1].startswith("PASS REQ-THM-071 space-to-first-image-frame-60ms:")
                and rows[2].startswith("PASS REQ-THM-071 cached-color-reaches-settled-frame:")
                and rows[-1]=="SUMMARY thumbnail-render: 3 PASS, 0 FAIL/GAP; 1 ids covered",
                "incomplete cached preview measurement")
        sample=re.search(r"max=([0-9.]+) ms <= 60\.000 ms",rows[1])
        require(sample and float(sample.group(1))<=60.0,"cached preview exceeded 60 ms")
    elif stage=="script:view-budgets":
        exact_lines(text,["PASS 11 release CPU and thumbnail JSON series"])
    elif stage=="script:view-recycling":
        r=json.loads(text)
        require(r["rows"]==100000 and r["recycled"] is True and r["low"]==0 and r["high"]==99999
                and r["scroll_ms"]>=600000 and r["frames"]>=30 and len(r["minute_rss_kib"])==10
                and min(r["minute_rss_kib"])>0 and 0<r["final_kib"]<=r["warm_kib"],
                "incomplete recycling or increased RSS after ten minutes")
    elif stage=="script:chapter-profiles":
        require(len(re.findall(r"^PASS 59 chapter profiles [0-9a-f]{64}$",text,re.M))==1,
                "missing verified chapter profiles")
    elif stage=="script:chapter-ci":
        exact_lines(text,["PASS 59 measured chapter budgets"])
        require(re.search(r"^Measured [0-9a-f]{40} exceeded ([0-9]|[1-5][0-9])$",text,re.M),"missing measured digest")
    elif stage=="script:chapter-routes":
        import chapter_routes
        chapter_routes.audit(text)
        exact_lines(text,["PASS 59 named routes, 23 new diagnostics"])
    elif stage=="script:view-actions":
        view_perf_oracle.validate_actions(json.loads(text), quick=True)
    elif stage=="script:live-window":
        import math
        exact_lines(text, ["PASS two ShellBridge launches use distinct profiles"])
        data=json.loads(text.strip().splitlines()[-1])
        row, = data["samples"]
        if (set(row)!={"first_ms","ready_ms"}
                or not all(type(v) in (float,int) and math.isfinite(v) for v in row.values())
                or not 0 < row["first_ms"] <= row["ready_ms"]
                or data["medians"] != row or data["reference"] is not False
                or data["exceeded"] is not (row["ready_ms"] > 120)):
            raise ValueError("invalid live window observation")
    elif stage=="script:tab-reuse":
        exact_lines(text, ["PASS same-folder tab kept 32 rows, received one insertion and isolated selection"])
    elif stage=="script:view-perf":
        view_perf_oracle.validate(json.loads(text), quick=True)
    elif stage=="script:copy-perf":
        exact_lines(text,["PASS F01 median threshold and verified profiles"])
    elif stage=="script:grouped-copy":
        exact_lines(text,["PASS automatic 401 files in 7 windows","PASS confirmed Undo removed 401 targets and preserved all originals"])
    elif stage=="script:copy-mounts":
        lines=text.splitlines()
        for marker in ("verified OPS mixed sources vfat ntfs3", "verified vfat with two individual copies",
                       "verified ntfs3 with two individual copies",
                       "test native_sources_decline_before_local_prefix_and_resume_per_file ... ok",
                       "test mixed_mounts_fall_back_to_individual_source_observations ... ok",
                       "PASS copy_mounts_native ext4 vfat ntfs3"):
            require(lines.count(marker)==1, f"missing or duplicate guest result: {marker}")
        summaries=[line for line in lines if line.startswith("test result:")]
        require(len(summaries)==2 and all(line.startswith("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")
                                           for line in summaries), "missing native or engine result")
        require(not any(line.startswith(("SKIPPED ", "FAIL ", "FAIL:")) for line in lines),
                "failed or skipped native mount probe")
    elif stage=="script:slow-copy":
        exact_lines(text,["INJECT destination fstatfs 12ms","PASS monotonic progress on slow destination",
                          "PASS confirmed Undo removed 401 targets and preserved all originals"])
    elif stage=="script:desktop-progress":
        peaks=re.findall(r"^MEASURE rolling second: peak=(\d+)$",text,re.M)
        require(len(peaks)==2 and all(0<int(n)<=10 for n in peaks),"missing rolling copy measurements")
        exact_lines(text,["PASS desktop progress stable","PASS desktop progress handoff"])
        exact_lines(text,["PASS late progress reply id=731","PASS late progress reply id=734"])
        require("Traceback" not in text, "D-Bus probe failure")
    elif stage=="script:restore-notice":
        exact_lines(text,["PASS notification action restore-"+case for case in (
            "open","away","alternate","numbered","escaped","directory","blocked","expired","cancel","failed")])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"restore notification diagnostic")
    elif stage=="script:completion":
        exact_lines(text,["PASS notification action open","PASS notification action undo","PASS confirmed Undo removed 1024 targets and preserved all originals",
                          "PASS refused Undo after destination replacement"])
        for route, cases in {
            "rename": ("open", "undo", "away-open", "away-undo", "blocked-open", "blocked-undo",
                       "expired", "closed", "retired-open", "retired-undo", "replay-open", "replay-undo"),
            "move": ("open", "undo", "multi", "multi-undo", "multi-redo"),
            "cut": ("open", "undo", "multi", "multi-undo", "multi-redo"),
        }.items():
            exact_lines(text, [f"PASS notification action {route}-{case}" for case in cases])
    elif stage=="script:termination":
        require("PASS: persisted split, URI expansion, default mode and override, then closed split" in text,
                "missing restored session after SIGTERM")
        for prefix in ("SIGTERM shutdown seconds ", "PASS SIGTERM paused=True seconds=", "PASS SIGTERM paused=False seconds="):
            elapsed=re.findall("^"+re.escape(prefix)+r"([0-9.]+)",text,re.M)
            require(len(elapsed)==1 and 0 <= float(elapsed[0]) <= 2, "missing or slow "+prefix)
    elif stage=="script:long-pause":
        require(all(re.search("^PASS: long copy "+phase+" .+$",text,re.M) for phase in ("paused at","resumed after","finished")), "missing pause or resume proof")
    elif stage=="script:long-cancel":
        summary = "PASS: long real copy paused at half, held 2000 ms, resumed, cancelled twice; partial target"
        exact_lines(text, [summary])
        cancel_admission.copy_progress(text, summary)
    elif stage=="script:wayland":
        exact_lines(text,["PASS wayland x11-refused",
                          "PASS wayland no-session-refused",
                          "PASS wayland labwc policy clipboard+primary",
                          "PASS wayland weston app foreign paste keyboard copy",
                          "PASS wayland weston app foreign paste context cut",
                          "PASS wayland app filename paste route",
                          "PASS wayland hyprland policy clipboard+primary",
                          "PASS wayland acceptance complete"])
    elif stage=="script:archive-mount":
        exact_lines(text,["PASS private read-only mount and EROFS",
                          "PASS 1 GiB verified, LRU retained hot member and bounded backing",
                          "PASS automatic unmount after SIGKILL",
                          "PASS stale lease removed and live session preserved"])
    elif stage=="script:archive-formats":
        exact_lines(text,["PASS graphical archive "+mode for mode in
                          ("zip","tar.gz","tar.zst","tar.bz2","tar.xz","7z","rar4","rar5","solid")])
    elif stage=="script:archive-feature":
        exact_lines(text,["PASS graphical archive disabled","PASS archive feature graph and restored application"])
    elif stage=="script:cab":
        exact_lines(text,["PASS graphical archive cab","PASS isolated CAB list read extract",
                          "PASS native priority and truncated CAB"])
    elif stage=="script:index-frames":
        values=re.findall(r"^frames=(\d+) visited=(\d+) p99_ns=(\d+) max_ns=(\d+)$",text,re.M)
        require(len(values)==1,"missing index frame sample")
        frames,visited,p99,maximum=map(int,values[0])
        require(frames>=100 and visited>=10000 and 0<p99<=16700000 and p99<=maximum,
                "indexing frame budget exceeded")
    elif stage=="script:index-scope":
        require("PASS incremental checkpoint intervals" in text and
                "PASS: UPower pause, explicit selection, disable, purge, resume and shutdown" in text,
                "missing isolated power and index scope evidence")
    elif stage=="script:archive-large":
        exact_lines(text,["PASS large snapshot "+suffix for suffix in
                          ("gz","zst","xz","bz2","7z","rar4","rar5")])
    elif stage=="script:archive-decode":
        exact_lines(text,["PASS list read extract and invalid TAR."+suffix for suffix in
                          ("gz","zst","bz2","xz")]+["PASS solid 7z extraction and truncated input",
                          "PASS read-only rar4","PASS read-only rar5"])
    elif stage=="script:archive-fixtures":
        exact_lines(text,["PASS ZIP structure encodings and limits",
                          "PASS encrypted ZIP solid 7z RAR and TAR",
                          "PASS ISO SquashFS AppImage and deb"])
    elif stage=="script:archive-boundary":
        exact_lines(text,["PASS optional RAR4/5 sandbox and limits",
                          "PASS isolated TAR index, hard link and checksum refusal",
                          "PASS isolated ZIP, nested read, recovery and CRC refusal",
                          "PASS unprivileged TAR modes and bytes",
                          "PASS ten unsafe ZIP refusals and intact sentinel"])
    elif stage=="script:startup-orphans":
        exact_lines(text,["PASS GUI startup moved only expired journal-owned stage to trash"])
    elif stage=="script:keyboard-jpeg":
        lines = text.splitlines()
        require(len(lines) == 3 and lines[2] == "PASS extended jpeg" and all(
            re.fullmatch(f"JPEG 4000x3000 {surface} frame_ms=[0-9]+", line)
            for surface, line in zip(("panel", "modal"), lines[:2], strict=True)
        ), "missing JPEG panel or overlay timing")
    elif stage=="script:keyboard-dav":
        require(text.splitlines() == ["PASS keyboard DAV interrupted download waiting and manual retry"],
                "missing DAV interrupted download and manual retry")
    elif stage=="script:keyboard-archive-write":
        require(text.splitlines() == [
            f"PASS keyboard {action} and independent disk evidence" for action in (
                "read-only guard add", "read-only guard replace", "addition zip",
                "addition tar", "addition cancel", "addition duplicate")
        ], "incomplete keyboard archive edit and refusal evidence")
    elif stage=="script:keyboard-controls":
        require(text.splitlines() == ["PASS keyboard controls 14 suites"],
                "incomplete or duplicated keyboard control summary")
    elif stage=="script:keyboard-terminal":
        require(text.splitlines() == ["PASS terminal panel visible-output cwd same-shell focus"],
                "missing or duplicated terminal panel evidence")
    elif stage=="script:keyboard-workflows":
        require(text.splitlines() == ["PASS keyboard workflows 4 suites"],
                "incomplete or duplicated keyboard workflow summary")
    elif stage=="script:keyboard-functional":
        require(text.splitlines() == ["PASS keyboard functional 9 suites"],
                "incomplete or duplicated keyboard functional summary")
    elif stage=="script:keyboard-extended":
        audit_extended_controls(text)
        exact_lines(text,["PASS grouping ten criteria and independent size order",
                          "PASS keyboard 21", "PASS keyboard 22",
                          "PASS keyboard 23", "PASS keyboard 24",
                          "PASS saved search Ctrl+S, Places and real target URI",
                          "PASS portable query Enter target URI and Alt+Left focus F2 Delete",
                          "PASS regex alp -> alp[ retained alpha,alpine -> alph matched alpha -> Escape restored all rows and focus",
                          "PASS keyboard SelectFolder archive and nested directory",
                          "PASS split Ctrl+Alt+E, Shift+F6/F6, independent back and forward, retained active pane after reopening",
                          "PASS operation center isolated tickets conflict failure retry and pause",
                          "PASS dialog motion menus properties ACL batch nested Escape focus",
                          "PASS tabs motion open cancel drag reorder close restore",
                          "PASS search motion filters results clear queued close reopen",
                          "PASS views motion five projections sorting zoom focus",
                          "PASS menu motion pointer key list grid multi disabled rename",
                          "PASS folder motion A/B delayed back twice cursor scroll selection focus",
                          "PASS preview motion Space x3 Right pending Left Escape focus",
                          "PASS preview Space shows sample.txt content, second Space restores folder focus",
                          "PASS keyboard template suggestion, bytes and separate inode",
                          "PASS 3 columns keyboard traversal and return",
                          "PASS 4 tree keyboard traversal and return",
                          "PASS 5 gallery keyboard traversal and return",
                          "PASS tabs Ctrl+Enter, duplicate, move left twice, close left of third of five, close right"])
        for mode in ("indexed","fallback"):
            require(re.search(rf"^PASS {mode} search opened /work/home/child/needle after [1-9][0-9]* Tabs$", text, re.M),
                    f"missing {mode} search keyboard navigation")
    elif stage=="script:keyboard-routes":
        publications = [line for line in text.splitlines()
                        if line.startswith(("PASS batch publication", "PASS byte publication"))]
        require(publications == ["PASS batch publication copy", "PASS batch publication move",
                                 "PASS byte publication copy"], "missing or duplicated keyboard publication")
        tabs = [line for line in text.splitlines() if line.startswith("PASS properties Tab ")]
        require(tabs == [f"PASS properties Tab {n} moved inside dialog" for n in range(1, 4)],
                "missing or duplicated properties Tab transitions")
        # Numbers belong to individual drivers. In surfaces, disk evidence
        # and a successful UI transition deliberately share a case number.
        expected = [
            "PASS 1 Ctrl+L path Enter opens g at row 0",
            "PASS 2 Alt+Up x3 and Backspace x2 match every breadcrumb",
            "PASS 3 back twice and forward returns to c via d",
            "PASS 4 Shift+Down x5 selects files 1–6 in status and model",
            "PASS 5 Ctrl+Space Down Ctrl+Space selects files 1 and 2",
            "PASS 6 Ctrl+A selects all eight, Ctrl+Shift+A leaves none",
            "PASS 7 Ctrl+End and Ctrl+Home move without selecting rows",
            "PASS 8 PageDown and PageUp follow the viewport step and clamp at bounds",
            "PASS 9 Delete moved a.txt to Trash, Ctrl+Z restored original bytes",
            "PASS 10 F2 z Enter renamed a.txt to z.txt and kept focus on z.txt",
            "PASS 11 Ctrl+A Ctrl+Shift+R doc## Enter previewed and renamed both files, one Ctrl+Z exhausted undo",
            *tabs,
            "PASS 12 properties closed after three Tabs, view focused",
            "PASS 13 Details 125% then 100%",
            "PASS 14 split command displayed both panes",
            "PASS 15 Places opened Home from child",
            "PASS 16 context menu opened application chooser for nested.txt",
            "PASS 17 tag xattr contains keyboard-tag",
            "PASS 17 tag added with keyboard and properties closed",
            "PASS 18 custom field xattr contains custom=5",
            "PASS 18 custom field added with keyboard and properties closed",
            "PASS 19 invalid tag left tags unchanged",
            "PASS 19 invalid tag rejected with keyboard and focus restored",
            "PASS 20 per-folder property column kept across folders",
            "PASS 21 unavailable bookmark kept in bookmarks.toml",
            "PASS 21 unavailable bookmark kept with explicit error",
            "PASS 22 archive bookmark stored by keyboard",
            "PASS 22 archive pinned with keyboard",
            *(f"PASS keyboard {n}" for n in (7, 20, 17, 18, 19, 8)),
            *publications,
            "PASS §13 application routes 105 106",
        ]
        require(text.splitlines() == expected, "keyboard routes: missing, reordered or unexpected evidence")
    elif stage=="script:shortcut-remap":
        exact_lines(text,["PASS GUI shortcut conflict and live hidden remap",
                          "PASS GUI persisted hidden remap and retired default"])
    elif stage=="script:shortcut-matrix":
        exact_lines(text,["PASS editable registry, profiles, conflicts and local selection"])
    elif stage=="script:table-view":
        exact_lines(text,["PASS GUI external table columns and keyboard selection",
                          "PASS GUI incompatible table hidden and built-in list available"])
    elif stage=="script:archive-aes":
        exact_lines(text,["PASS GUI ZIP AES256 AE2 headers and 7z interoperability",
                          "PASS GUI ZIP AES retry and extraction AE-1",
                          "PASS GUI ZIP AES retry and extraction AE-2"])
    elif stage=="script:archive-legacy":
        exact_lines(text,["PASS weak ZIP warning, unpublished retry, verified payload"])
    elif stage=="script:archive-temporary":
        exact_lines(text,["PASS no FUSE temporary extraction and navigation"])
    elif stage=="script:extraction-notice":
        exact_lines(text,["PASS extraction notice "+case for case in (
            "open","escaped","temporary","expired","blocked","damaged","discard","manual","stop","invalid")])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"extraction notification diagnostic")
    elif stage=="script:archive-extract":
        exact_lines(text,["PASS graphical extraction "+mode for mode in ("damaged","cancel","navigation")])
    elif stage=="script:review-notice":
        exact_lines(text,["PASS review notice "+kind+" "+action
                          for kind in ("file","empty","directory") for action in ("open","restore","purge")]
                    +["PASS review notice file "+mode for mode in ("dismiss","expired","blocked")]
                    +["PASS review notice directory denied","PASS review notice file history"])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"review notice diagnostic")
    elif stage=="script:tar-notice":
        exact_lines(text,["PASS TAR notification "+case for case in (
            "open","escaped","multiple","directory","expired","blocked","dismiss","conflict","part","replace","cancel","nonempty")])
        require("Traceback" not in text and "hics-fm-qml:" not in text,"TAR notice diagnostic")
    elif stage=="script:archive-create":
        exact_lines(text,["PASS graphical TAR "+mode for mode in ("normal","conflict","replace")])
    elif stage=="script:archive-interrupt":
        exact_lines(text,["PASS cancelled extraction restored namespace, rejected substitution and repeat"])
    elif stage=="script:archive-full":
        exact_lines(text,["PASS ENOSPC ext4 prefix and journal rollback after freeing reserve"])
    elif stage=="script:archive-recovery":
        exact_lines(text,["PASS archive recovered warning and healthy reset"])
    elif stage=="script:fixed-paste":
        exact_lines(text,["PASS fixed paste "+case for case in
                          ("file","directory","keyboard","copy","link","move","cut")])
    elif stage=="script:gvfs-deadline":
        exact_lines(text,["PASS GVfs cancelled, shared deadline and successful reopen","PASS GVfs released both cancelled and timed-out Enumerate senders"])
    elif stage=="script:atlas-scene":
        exact_lines(text, ["PASS atlas draw meter controls (1, 4, 5, software refused, null refused)",
                           *[f"PASS atlas slots and pixels scale={scale}" for scale in ("1","1.5","2")]])
        peaks=re.findall(r"^100 thumbnail nodes: two pixel checks, peak (\d+)$",text,re.M)
        require(len(peaks)==3 and all(0<int(p)<=4 for p in peaks),"invalid thumbnail layer draw count")
        require(text.splitlines().count("64 cells released and rebound while second page stayed intact")==3,
                "missing page release or surviving texture checks")
    elif stage=="script:atlas-grid":
        grid_draw_oracle.validate(text)
    elif stage=="script:atlas-window":
        exact_lines(text,[f"ATLAS_APP stage={i} images=2 samples=18" for i in range(3)])
        peaks=re.findall(r"^ATLAS_WINDOW peak=(\d+)$",text,re.M)
        require(len(peaks)==1 and int(peaks[0])>0,"missing window measurement")
    elif stage=="script:mounted-cancel":
        exact_lines(text,[f"PASS mounted readdir cancel before release and retry mode {mode}" for mode in (1,2)])
        exact_lines(text,["PASS mounted readdir automatic timeout before release and retry"])
    elif stage=="script:listing-cancel":
        modes = (1, 2, 3, 4, 11, 12, 13, 14, 21, 22, 23, 24, 6, 7, 8, 9)
        exact_lines(text, [f"PASS listing cancellation mode {mode}" for mode in modes])
        markers = [line for line in text.splitlines() if line.startswith("PASS listing cancellation mode ")]
        require(markers == [f"PASS listing cancellation mode {mode}" for mode in modes],
                "listing cancellation modes missing, duplicated or out of order")
    elif stage=="script:trash-cancel":
        exact_lines(text,[f"PASS purge cancellation mode {mode}" for mode in (1,2)])
    elif stage=="script:address-reject":
        exact_lines(text,["PASS rejected address credentials","PASS rejected address multiple"])
    elif stage=="script:address-web":
        exact_lines(text,["PASS address web escape","PASS address web space"])
    elif stage=="script:mounted-mkdir":
        exact_lines(text, ["PASS mounted archive list stat read stream and stale finish",
                           *[f"PASS application annotation xattr {case}" for case in ("success","deny","stale","swap")],
                           *[f"PASS supervised annotation {case}" for case in (
                               "success", "denied", "before-cancel", "before-timeout", "after-cancel", "after-timeout")],
                           *[f"PASS supervised GIO {case}" for case in ("local","answer","cancel","stall")]])
        for cancel in ("true", "false"):
            require(re.search(rf"^PASS mounted archive blocked stat pid=[1-9]\d* cancel={cancel} peer closed$", text, re.M),
                    f"missing mounted archive cancel={cancel} termination")
        require(re.search(r"^PASS: two tabs, one GOA recheck after \d+\.\d+s for 61s validity$", text, re.M),
                "missing private GOA bus recheck")
        exact_lines(text, ["PASS local inspect ACL trash 100 and panel without worker exec",
                           "PASS supervised portable query cancel",
                           "PASS supervised portable query timeout",
                           "PASS local query after mounted query cancellation and timeout",
                           "PASS portable query exact limit overflow and final link",
                           "PASS search rejected direct and aliased mounted scope before lookup"])
        exact_lines(text, ["PASS mkdir cancelled after parent check before authorisation",
                           *[f"PASS mkdir {case} backing directory and reopened journal"
                             for case in ("success", "sync-error", "cancel", "timeout")]])
        exact_lines(text, ["PASS create-file cancelled after parent check before authorisation",
                           *[f"PASS create-file {case} backing file and reopened journal"
                             for case in ("success", "sync-error", "cancel", "timeout", "parent-sync")]])
        exact_lines(text, ["PASS rename before no publication", "PASS rename swap no publication",
                           "PASS rename occupied preserved both files",
                           *[f"PASS rename {case} backing bytes and reopened journal"
                             for case in ("success", "cancel", "timeout")]])
        for op in ("unlink", "rmdir"):
            exact_lines(text, [*[f"PASS {op} {case} protected"
                                 for case in ("before", "swap", "late")],
                               *[f"PASS {op} {case} absent and reopened journal"
                                 for case in ("success", "cancel", "timeout")]])
        exact_lines(text, ["PASS tree million last forbidden ancestor",
                           *[f"PASS directory {op} {case} worker and result"
                             for op in ("tree", "sync") for case in ("ok", "swap", "cancel", "timeout")]])
        for op in ("hard", "soft"):
            exact_lines(text, [*[f"PASS link {op} {case} protected"
                                 for case in ("before", "swap", "occupied")],
                               *[f"PASS link {op} {case} inode and reopened journal"
                                 for case in ("success", "sync-error", "cancel", "timeout")]])
        exact_lines(text, [f"PASS mounted {op} edits with approval, swap, stale and late cancellation"
                           for op in ("mode", "acls", "meta")])
        exact_lines(text, [f"PASS activation {case} isolated and local folder ready"
                           for case in ("open-cancel", "choose-timeout", "pin-cancel",
                                        "source-timeout", "parent-cancel", "grant-cancel")])
        exact_lines(text, ["PASS mounted receipt-cancel while local folder ready",
                           "PASS mounted receipt-timeout while local folder ready",
                           "PASS mounted receipt exact bytes, stale identity and wrong original",
                           "PASS mounted restore cancellation, no-clobber and completion",
                           "PASS mounted purge stale rejection, lost reply and completion",
                           "PASS mounted panel list cancellation, size timeout, local navigation and retry",
                           "PASS mounted deposit before verified",
                           "PASS mounted deposit success verified",
                           "PASS mounted deposit cancel verified",
                           "PASS mounted deposit timeout verified",
                           "PASS mounted direct deny verified",
                           "PASS mounted direct occupied verified",
                           "PASS mounted direct ok verified",
                           "PASS mounted direct full verified",
                           "PASS mounted tree size root cancelled and child timed out during local navigation",
                           "PASS mounted properties, access ACL and fields cancelled and timed out, retry identity preserved",
                           "PASS mounted direct late verified"])
        exact_lines(text, [f"PASS mounted transfer {case} worker, progress and publication"
                           for case in ("ok", "grant", "pause", "cancel", "timeout", "conflict", "batch", "swap")])
    elif stage=="script:mounted-read":
        exact_lines(text, [
            "PASS mounted entries: pinned raw names, missing row, dangling link, malformed batches",
            "PASS mounted reclaim: original only, label, swapped payload, incomplete record",
            "PASS mounted cache recovery: linked, published, replacement, extra link, invalid label",
            "PASS directorysizes: interrupted rename, actual worker lease reclaimed",
            "PASS mounted create-file: raw name, pinned parent and invalid authorisation",
            "PASS mounted directory checks: raw path, ancestry, budgets and packet sizes",
            "PASS mounted links: raw bytes, timestamps, receipts, token and parent replacement",
            "PASS directory metadata: token, stale source, swap, default ACL, xattr, mode and times",
            "PASS mounted copy: publication gate, collision, sparse progress, mode, xattr and bytes",
            "PASS mounted activation: chooser, symlink, executable, directory, pinned grant and size",
            "PASS mounted access: chmod, access and default ACL, removal, stale mode, swap and token",
            "PASS mounted removal: raw symlink, parent guard, mandatory identity, wrong tokens",
            "PASS mounted rename: raw link, pinned parents, both guards, wrong token, target race",
            "PASS mounted mkdir: raw name, pinned parent and invalid authorisation",
            "PASS mounted listing open: raw name, pinned cursor, symlink policy and packet refusal",
            "PASS mounted tree: pinned ancestor, raw name, missing descriptor, link and traversal",
            "PASS mounted open: pinned raw name, descriptor, packet limits, errno, invalid requests",
            "PASS mounted stat: raw names, symlink modes, metadata mask, errno, invalid requests",
            "PASS mounted space path: raw names, fstatvfs, final symlink, errno, invalid requests",
            "PASS mounted directory: shared cursor, exact raw names, multiple buffers, EOF",
            "PASS mounted capacity: pinned O_PATH, allocation unit, blocks, flags, name limit",
            "PASS mounted pread: pinned bytes, shared offset, EOF, limit, overflow, parent, extra fd"])
    elif stage=="script:mount-probe-app":
        exact_lines(text,[f"PASS mounted app probe {case} exit={code}" for case,code in
                          (("opened",40),("unknown-id",41),("malformed-id",46),
                           ("wrong-parent",46),("inherited-fd",46),("opened-after-refusals",40))])
    elif stage=="script:paste-focus":
        exact_lines(text,["PASS paste focus copy","PASS paste focus move","PASS portable query drag to local folder",
                          "PASS drag search-shift","PASS drag search-trash","PASS drag local-shift","PASS drag local-trash"])
    elif stage=="script:drop-routing":
        exact_lines(text,["PASS drop "+case for case in ("http","https","mixed","credentials","stale","trash","ctrl","shift","link","same","cross")])
    elif stage=="script:archive-drag":
        exact_lines(text,["PASS archive external chooser","PASS archive drag cancel","PASS archive drag copy"])
    elif stage=="script:drag-views":
        exact_lines(text,["PASS Miller band","PASS search file URI"])
    elif stage=="script:portal-paste":
        exact_lines(text,["PASS native portal paste "+case for case in (
            "keyboard","button","copy","folder","move","link","legacy","stock","empty","oversize","nul","space")])
        require("hics-fm-qml:" not in text and "Traceback" not in text,"portal paste diagnostics")
    elif stage=="script:file-transfer":
        exact_lines(text,["PASS FileTransfer copy","PASS FileTransfer replay",
                          "PASS FileTransfer collision","PASS FileTransfer undo",
                          "PASS FileTransfer directory","PASS FileTransfer limit"])
    elif stage=="script:portal-trash":
        exact_lines(text,["PASS portal TrashFile "+case for case in (
            "real","local","deny","unknown","malformed","lost","unchanged","replacement",
            "symlink","directory","readonly","absent","cancel","cancel-moved","cancel-batch","timeout")])
        require("Traceback" not in text,"portal trash failure")
    elif stage=="script:flatpak":
        exact_lines(text,["PASS Flatpak installed exact binary",
                          "PASS Flatpak TrashFile empty","PASS Flatpak TrashFile hidden",
                          "PASS chooser empty menu cancel remote multiple nul",
                          "PASS chooser document descriptor and folder navigation",
                          "PASS Documents real file directory read grant and revoke",
                          "PASS Documents sandbox denied reopen after revoke",
                          "PASS Documents visible file properties",
                          "PASS Flatpak clipboard path refused with copy guidance",
                          "PASS Flatpak app identity and hidden original",
                          "PASS Flatpak file and directory write denied",
                          "PASS Flatpak private copy survives revocation"])
        require("hics-fm-qml:" not in text and "Traceback" not in text,"Flatpak diagnostics")
    elif stage=="script:smart-folder":
        exact_lines(text,["PASS smart folder sidebar scope sort and copy"])
    elif stage=="script:provider-contract":
        exact_lines(text,["PASS provider contract Close reuse owner change unsupported options"])
    elif stage in ("script:portal-provider","script:portal-keyboard"):
        exact_lines(text,["PASS provider rejects direct sender","PASS independent client file",
                          "PASS independent client multiple","PASS independent client directory","PASS independent client cancel",
                          "PASS independent client save","PASS HICS provider external Flatpak open directory cancel"])
        if stage=="script:portal-keyboard":
            marker="PASS external Flatpak keyboard file directory cancel save multiple"
            require(text.splitlines().count(marker)==1,"missing or duplicate Flatpak keyboard evidence")
    elif stage=="script:portal-install":
        exact_lines(text,["PASS optional FileChooser service installation","PASS cold activation and bus shutdown"])
    elif stage=="script:portal-frontend":
        exact_lines(text,["PASS Flatpak desktop FileChooser file and directory"])
    elif stage=="script:chooser":
        exact_lines(text,["PASS chooser profile native","PASS chooser profile isolated",
                          "PASS chooser profile documents","PASS Documents real file directory read grant and revoke",
                          "PASS Documents visible file properties","PASS Documents sandbox denied reopen after revoke"])
        for marker in ("PASS chooser empty menu cancel remote multiple nul", "PASS chooser document descriptor and folder navigation"):
            require(text.splitlines().count(marker)==3,"missing chooser exercise")
    elif stage=="script:open-portal":
        require("PASS: FD transfer, early response, cancellation, late response" in text,"missing portal responses")
    elif stage=="script:native-install":
        exact_lines(text,["PASS staged native application desktop and seven executables"])
    elif stage=="script:crash-viewer":
        exact_lines(text,["PASS private report menu, keyboard and rejected content"])
    elif stage=="script:privacy":
        exact_lines(text,["PASS blocked synthetic credentials without echo",
                          "PASS local report exact schema and rejection",
                          "PASS private Qt abort report with telemetry disabled",
                          "PASS artifact ancestor, special file and traversal guards",
                          "PASS read-only missing and invalid report commands",
                          "PASS private report ancestors, permissions, hard link, version and FIFO",
                          "PASS exact native preview and rejected forged fields",
                          "PASS no IP destinations default","PASS no IP destinations disabled",
                          "PASS no IP destinations untrusted-config"])
    elif stage=="script:arrow-repeat":
        exact_lines(text,["PASS repeat cadence acceleration reversal modifiers idle",
                          "PASS repeat list 100 rows Home End bounds burst fresh reverse"])
    elif stage=="script:interaction-lifecycle":
        cases=re.findall(r"^PASS lifecycle (mouse|keyboard) rtl=([01]) properties rename trash undo$",text,re.M)
        require(cases==[(channel,rtl) for rtl in ("0","1") for channel in ("keyboard","mouse")],
                "missing or repeated interaction lifecycle")
        restores=re.findall(r"^PASS restored trash offer (mouse|keyboard) rtl=([01]) ru$",text,re.M)
        require(restores==[("keyboard","0"),("mouse","1")] and
                text.splitlines().count("PASS trash offer before restart")==2,
                "missing or repeated post-restart trash offer")
    elif stage=="script:reproducible":
        require(re.search(r"^PASS reproducible core rlib=[0-9a-f]{64}$", text, re.M), "reproducible build audit incomplete")
    elif stage=="script:developer-paths":
        require(re.search(r"^PASS developer paths and secret patterns absent files=[0-9]+$", text, re.M), "developer path/secret audit incomplete")
    elif stage=="script:fuzz-pr":
        require("PASS fuzz PR targets=12 limit=60s" in text, "PR fuzz workflow audit incomplete")
    elif stage=="script:doc-errors":
        require(re.search(r"^PASS doc errors public_result_functions=[0-9]+$", text, re.M), "public Result documentation audit incomplete")
    elif stage=="script:unsafe-rationale":
        # Independently enumerate the current source tree. Removing a syscall
        # wrapper changes the expected count even when the audit is complete.
        paths = subprocess.check_output(
            ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard",
             "--", "crates/*.rs"], cwd=ROOT,
        ).split(b"\0")
        sites = re.compile(r"\bunsafe\s*(?:\{|fn\b|trait\b|impl\b)")
        total = sum(len(sites.findall(path.read_text())) for raw in paths if raw
                    if (path := ROOT / os.fsdecode(raw)).is_file())
        expected = f"PASS unsafe rationale sites={total} allowed_boundaries=2"
        require(total > 0 and text.splitlines() == [expected],
                f"unsafe rationale audit incomplete, expected {expected}")
    elif stage=="script:naming-tables":
        require("PASS naming tables rust modules/types/functions/constants/tests and QML types/signals" in text,
                "naming convention audit incomplete")
    elif stage=="script:tools":
        marker = "PASS tools pinned rust=1.99.0 nightly=2026-12-23 public-api=0.53.0"
        require(text in (marker, marker + "\n"), "toolchain pinning audit incomplete")
    elif stage=="script:window-session":
        require(re.search(r"^PASS window session extra window restored$", text, re.M),
                "multi-window session restore report incomplete")
    elif stage=="script:touch-targets":
        require(re.search(r"^PASS touch targets static=5 scaled_geometry=1$", text, re.M),
                "touch target audit incomplete")
    elif stage=="script:ui-geometry":
        require(re.search(r"^PASS UI test geometry independent files=[0-9]+$", text, re.M),
                "UI geometry audit incomplete")
    elif stage=="script:mime-corpus":
        require(re.search(r"^PASS MIME corpus total=823 passed=823 errors=0$", text, re.M),
                "MIME golden corpus report incomplete")
    elif stage=="script:scale-200":
        require("PASS scale 200 screens=empty-state,palette,typeahead,batch-rename" in text,
                "200% screen regression report incomplete")
    elif stage=="script:vfs-tracing":
        require(re.search(r"^PASS VFS request tracing operations=[0-9]+ opaque_labels=1$", text, re.M),
                "VFS tracing audit incomplete")
    elif stage=="script:typed-properties":
        require(re.search(r"^PASS typed properties var=[0-9]+ known_literals=0 dynamic_boundaries=[0-9]+$", text, re.M),
                "typed property audit incomplete")
    elif stage=="script:ux004":
        require(re.search(r"^PASS REQ-UX-004 actions=104 interaction_rows=43 mouse_and_keyboard_single_dispatch$", text, re.M),
                "UX-004 paired action audit incomplete")
    elif stage=="script:capture-policy":
        matches = re.findall(r"^REQ-INT-125: ([1-9]\d*) files checked, no unreviewed capture markers$", text, re.M)
        require(len(matches) == 1 and int(matches[0]) >= 785, "capture inventory missing or reduced")
    elif stage=="script:core-examples":
        require(re.search(r"^PASS core doctests executed=[1-9]\d+$", text, re.M),
                "core doctest inventory missing")
    elif stage=="script:qml-exports":
        exact_lines(text,["10 negative checks passed", "3 negative classinfo checks passed",
                          "Verified named CXX-Qt elements: 14", "Verified tooling exports: 25",
                          "PASS QML install rejects missing native typeinfo"])
        require(re.search(r"^\d+: Verified installed exports: 25$", text, re.M),
                "installed QML export report missing")
    elif stage=="script:qml-order":
        count = len(json.loads((ROOT / "tooling/qml-members-v1.json").read_text())["types"])
        reports = [line for line in text.splitlines() if line.startswith("PASS qml order ")]
        require(count >= 67 and reports == [f"PASS qml order files={count} categories=1..9"],
                "QML order report incomplete")
    elif stage=="script:fuzz-targets":
        require(re.search(r"^PASS fuzz targets 12 build nightly: .+$", text, re.M),
                "fuzz target report incomplete")
    elif stage=="script:error-context":
        require("PASS REQ-ENG-039 no anyhow in runtime crates; typed context and source fields present" in text,
                "error context audit incomplete")
    elif stage=="script:shell-adapter":
        exact_lines(text,["PASS core shell marker check",
                          "PASS known shell contract markers confined to adapter",
                          "PASS shell palette and absent-shell fallback"])
        require("PASS: initial palette, atomic replacement, 74 roles," in text,
                "palette watcher probe incomplete")
    elif stage=="script:palette-coverage":
        require(re.search(r"^PASS REQ-KBD-093 palette covers [0-9]+ registry actions and 43 interaction rows$", text, re.M),
                "palette coverage report incomplete")
    elif stage=="script:interaction-map":
        exact_lines(text,["PASS interaction map rows=43 commands=53","PASS touch selection button and file row",
                          *[f"PASS {channel} selection 1 5 3 7 0 31 0" for channel in ("mouse","keyboard","registry")]])
        require(text.splitlines().count("PASS live registry 43 rows")==3,"missing live interaction registry")
        exact_lines(text,["PASS mouse executable chooser before launch","PASS keyboard executable chooser before launch",
                          "PASS exec launch setting runs file","PASS exec open setting opens document",
                          "PASS foreign executable requires confirmation",
                          *[f"PASS {channel} five exact copied URIs" for channel in ("mouse","keyboard","registry")]])
    elif stage=="script:ordinary-install":
        exact_lines(text,["PASS five unprivileged install modes, isolated UID 0 refusal and ordinary native launch"])
    elif stage=="script:dump-policy":
        exact_lines(text,["PASS ordinary process disabled core dumps"])
    elif stage=="script:extract-policy":
        exact_lines(text,["PASS beside suffix, empty directories, umasks, no-clobber and durable journal",
                          "PASS links, special entries, depth, component length and size limits",
                          "PASS duplicate paths, transcoding collisions, CP866 and byte-exact extraction",
                          "PASS CRC refusal preserves verified prefix only in reported private staging",
                          "PASS explicit ratio confirmation and hard refusal",
                          "PASS interrupt after first verified file, explicit partial status, no published target"])
    elif stage=="script:security-tests":
        inventory=contract.security_inventory()
        counts=" ".join(f"{kind}={sum(p.startswith(kind+':') for p in inventory)}"
                        for kind in ("script","rust","gui"))
        prefix=f"PASS security tests unprivileged probes={len(inventory)} {counts} privileged=0 euid="
        lines=[line for line in text.splitlines() if line.startswith("PASS security tests")]
        require(len(lines)==1 and re.fullmatch(re.escape(prefix)+r"[1-9][0-9]*",lines[0]),
                "security privilege inventory incomplete")
    elif stage=="script:preview-clipboard":
        exact_lines(text,["PASS deferred PNG over 1 MiB exact bytes and pixels after release"])
        sizes=re.findall(r"^PASS deferred preview after close (\d+)$",text,re.M)
        require(len(sizes)==1 and int(sizes[0])>1024*1024,"missing delayed GUI payload")
    elif stage=="script:case-rename":
        exact_lines(text,["PASS case-only rename via F2","PASS exact new spelling and original contents"])
        stages=re.findall(r"^stage (\S+) => (\S+)$",text,re.M)
        require(len(stages)==2 and stages[0][0]=="/Sample" and stages[1][1]=="/sample"
                and stages[0][1].startswith("/.hics-rn-") and stages[0][1]==stages[1][0],"wrong two-phase spelling change")
    elif stage=="script:sort-locales":
        exact_lines(text,["PASS byte and locale collation","PASS shift secondary sort"])
    elif stage=="script:group-views":
        exact_lines(text,["PASS group header top and bottom","PASS tree band","PASS group tag and MIME","PASS restored MIME group","PASS collapse hides selected group","PASS restored folds filter empty undo and expand all","PASS folded refresh and criterion reset"])
    elif stage in ("script:template-swap","script:template-conflict"):
        exact_lines(text,["PASS file action "+stage.split(":")[1]])
    elif stage=="script:group-selection":
        exact_lines(text,["PASS file action group"])
    elif stage=="script:pin-favorite":
        exact_lines(text,["PASS Favorites: local archive SFTP restart and unavailable endpoint"])
    elif stage=="script:tab-transfer":
        exact_lines(text,["PASS tab drag: two instances, URI transfer, origin retained, no file mutation"])
    elif stage=="script:template-create":
        exact_lines(text,["PASS file action template"])
    elif stage=="script:automount-bus":
        exact_lines(text,["PASS private UDisks: two new filesystems only; no prompts, duplicates or stale targets"])
    elif stage=="script:automount-option":
        exact_lines(text,["PASS file action "+mode for mode in ("enable","disable","verify")])
    elif stage=="script:places-source":
        exact_lines(text,["PASS Places local and bookmarked source, encoded URI, copy-only and cancellation"])
    elif stage=="script:resume":
        exact_lines(text,["PASS resume refreshed both directories and mounted devices"])
    elif stage=="script:tab-state":
        exact_lines(text,["PASS independent tab selection navigation duplicate and layout"])
    elif stage=="script:folder-state":
        exact_lines(text,[f"PASS folder-state {fixture} {phase}" for fixture in ("columns","tabs","filters")
                          for phase in ("initial","restored")]+["PASS folder-state checkpoint restored"])
    elif stage=="script:descriptor-trace":
        actual=[line for line in text.splitlines() if line.startswith("PASS descriptor ")]
        require(sorted(actual)==sorted(contract.DESCRIPTOR_MARKERS),"missing or duplicate descriptor trace")
    elif stage=="script:batch-trace":
        exact_lines(text, ["PASS recovered 337 files in 6 windows after strict prefix",
                           "PASS confirmed Undo removed 401 targets and preserved all originals"])
        rows = re.findall(r"^PASS F5 (?:btrfs|ext4) windows=79 files=5000 FICLONE=(\d+) copy_file_range=(\d+)$",text,re.M)
        require(len(rows)==1 and sum(map(int,rows[0]))==5000, "missing or incomplete F5 trace")
    elif stage=="script:direction":
        for loc in ("ru","en","ar"):
            require(len(re.findall(rf"^PASS RTL comparison policy {loc} (?:UNREVIEWED|MATCH|DIFF)$",text,re.M))==1,
                    f"missing or duplicate RTL comparison for {loc}")
        exact_lines(text,["PASS mirrored headers, cells, controls and both progress tracks "+loc
                          for loc in ("ru","en","ar")]+["PASS fresh VIEWS COPY", "PASS Arabic Qt locale rtl native", "PASS Arabic Qt locale ltr control"])
    elif stage=="script:virtual-rows":
        exact_lines(text,["PASS Wayland activation methods, forwarded CLI and tokenless request",
                          "PASS activation keyboard 2 1","PASS activation keyboard 2 -1","PASS activation keyboard 3 1",
                          "PASS first swap before XDG watches","PASS first swap before entry statx","PASS virtual insertion ranges",
                          "PASS attached Fatal model tester",
                          "PASS open expand","PASS open click",
                          *(f"PASS {check} {rtl}" for rtl in (0,1)
                            for check in ("AT-SPI keyboard address", "AT-SPI keyboard tab cycle",
                                          "AT-SPI keyboard filter escape", "AT-SPI keyboard enter and return",
                                          "AT-SPI keyboard rename", "AT-SPI keyboard palette copy",
                                          "AT-SPI keyboard range paste", "AT-SPI keyboard hidden chords",
                                          "AT-SPI keyboard Miller columns", "AT-SPI keyboard trash all",
                                          "AT-SPI keyboard trash undo",
                                          "AT-SPI startup folder focus", "AT-SPI folder preview and escape",
                                          "AT-SPI sidebar move progress", "AT-SPI drop file on Home", "AT-SPI undo sidebar drop",
                                          "AT-SPI Ctrl click rows", "AT-SPI Shift click range",
                                          "AT-SPI details checkbox and count", "AT-SPI add location tab",
                                          "AT-SPI properties via right click and escape",
                                          "AT-SPI rename via right click and escape",
                                          "AT-SPI external Wayland drop", "AT-SPI wheel 10000 thumbnails",
                                          "AT-SPI places tab and escape", "AT-SPI resize file viewport",
                                          "AT-SPI sort arrow direction",
                                          "AT-SPI resize and persist panels", "AT-SPI retain and balance panels",
                                          "AT-SPI double click auto fit", "AT-SPI drag size divider",
                                          "AT-SPI keyboard row traversal", "AT-SPI double click folder and up",
                                          "AT-SPI order","AT-SPI names","offscreen focus","menu selection","AT-SPI properties","AT-SPI discard rename","AT-SPI rename","AT-SPI trash restore",
                                          "AT-SPI discard folder","AT-SPI create folder","AT-SPI copy into folder",
                                          "AT-SPI back forward","AT-SPI discard file","AT-SPI create file",
                                          "AT-SPI undo create folder","AT-SPI undo create file",
                                          "AT-SPI trash draft","AT-SPI cut and up","AT-SPI paste move",
                                          "AT-SPI undo move","AT-SPI empty search","AT-SPI recursive name search",
                                          "AT-SPI reveal search result","AT-SPI return after search",
                                          "AT-SPI selection all","AT-SPI selection Replace selection",
                                          "AT-SPI selection Add","AT-SPI selection Subtract",
                                          "AT-SPI selection invert","AT-SPI selection clear",
                                          "AT-SPI copy undo awaits confirmation",
                                          "AT-SPI undo copy preserves source and sibling",
                                          "AT-SPI cancel permanent deletion","AT-SPI permanent deletion bypasses trash",
                                          "AT-SPI home breadcrumb","AT-SPI name sort descending","AT-SPI name sort ascending",
                                          "AT-SPI show hidden","AT-SPI hide hidden","AT-SPI filter by name",
                                          "AT-SPI filter case sensitivity","AT-SPI clear filter preserves selection"))])
    elif stage=="script:keyboard-speech":
        markers = [line for line in text.splitlines()
                   if line.startswith(("PASS motion trash", "PASS keyboard speech"))]
        require(markers == ["PASS motion trash direct", "PASS motion trash conflict retry",
                            "PASS keyboard speech"], "expected both trash routes once in order")
    elif stage=="script:keyboard-live":
        exact_lines(text,["PASS REQ-TEST-082 K=15/15 M=15/15 result validation"])
        require(not re.search(r"^(?:FAIL|Traceback)\b",text,re.M),
                "keyboard K/M live suite reported failures")
    elif stage=="script:license-install":
        exact_lines(text,["PASS license component installation"])
        require("Traceback" not in text and "FAILED" not in text,"license installation failed")
    elif stage=="script:a11y-orca":
        exact_lines(text,["PASS §5.3 Orca scenario"])
        steps=re.findall(r"^PASS step (\d+) \[",text,re.M)
        require(steps==[str(number) for number in range(1,13)],
                "Orca scenario must report all 12 passing steps once in order")
        require(not re.search(r"^(?:FAIL|Traceback)\b",text,re.M),
                "Orca accessibility scenario reported failures")
    elif stage=="script:accessible-rows":
        exact_lines(text,["PASS en accessible rows, toolbar roles, focus, filter, rounded metadata and paste announcements",
                          "PASS ru accessible rows, toolbar roles, focus, filter, rounded metadata and paste announcements",
                          "PASS en coalesced cursor and folder speech",
                          "PASS ru coalesced cursor and folder speech"])
    elif stage=="script:command-palette":
        require(len(re.findall(r"^PASS command palette$",text,re.M))>=3,"command palette missing base passes")
        require(len(re.findall(r"^PASS command palette zoom via keyboard and reset via pointer$",text,re.M))>=2,
                "command palette zoom route missing")
        require(len(re.findall(r"^PASS command palette routes$",text,re.M))>=2,"command palette routes missing")
        require(len(re.findall(r"^PASS F11 and command palette fullscreen$",text,re.M))>=2,
                "command palette fullscreen route missing")
    elif stage=="script:sec-023":
        match=re.search(r"^SUMMARY sec-023: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-023 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-023 reported failure")
        require(re.search(r"^PASS REQ-SEC-023\b",text,re.M),"sec-023 missing REQ-SEC-023 PASS")
    elif stage=="script:api-014":
        match=re.search(r"^SUMMARY api-014: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-014 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-014 reported failure")
        require(re.search(r"^PASS REQ-API-014\b",text,re.M),"api-014 missing REQ-API-014 PASS")
    elif stage=="script:eng-016":
        match=re.search(r"^SUMMARY eng-016: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"eng-016 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"eng-016 reported failure")
        require(re.search(r"^PASS REQ-ENG-016\b",text,re.M),"eng-016 missing REQ-ENG-016 PASS")
    elif stage=="script:eng-043":
        match=re.search(r"^SUMMARY eng-043: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"eng-043 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"eng-043 reported failure")
        require(re.search(r"^PASS REQ-ENG-043\b",text,re.M),"eng-043 missing REQ-ENG-043 PASS")
    elif stage=="script:test-083":
        match=re.search(r"^SUMMARY test-083: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"test-083 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"test-083 reported failure")
        require(re.search(r"^PASS REQ-TEST-083\b",text,re.M),"test-083 missing REQ-TEST-083 PASS")
    elif stage=="script:vfs-004":
        match=re.search(r"^SUMMARY vfs-004: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"vfs-004 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"vfs-004 reported failure")
        require(re.search(r"^PASS REQ-VFS-004\b",text,re.M),"vfs-004 missing REQ-VFS-004 PASS")
    elif stage=="script:sec-084":
        lines=text.splitlines()
        checks=re.findall(r"^PASS REQ-SEC-084 ([a-z0-9-]+): [^\n]+$",text,re.M)
        summary=f"SUMMARY sec-084: {len(SEC084_CHECKS)} PASS, 0 FAIL/GAP; 1 ids covered"
        require(len(lines)==len(checks)+1 and lines[-1]==summary and
                len(checks)==len(SEC084_CHECKS) and set(checks)==SEC084_CHECKS,
                "sec-084 requires the complete unique diagnostic checks and summary")
    elif stage=="script:sec-082":
        match=re.search(r"^SUMMARY sec-082: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-082 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-082 reported failure")
        require(re.search(r"^PASS REQ-SEC-082\b",text,re.M),"sec-082 missing REQ-SEC-082 PASS")
    elif stage=="script:deprecation":
        match=re.search(r"^SUMMARY deprecation: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"deprecation summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"deprecation reported failure")
        require(re.search(r"^PASS REQ-API-126\b",text,re.M),"deprecation missing REQ-API-126 PASS")
    elif stage=="script:test-names":
        match=re.search(r"^SUMMARY test-names: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"test-names summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"test-names reported failure")
        require(re.search(r"^PASS REQ-ENG-045\b",text,re.M),"test-names missing REQ-ENG-045 PASS")
    elif stage=="script:api-032":
        match=re.search(r"^SUMMARY api-032: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-032 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-032 reported failure")
        require(re.search(r"^PASS REQ-UI-032\b",text,re.M),"api-032 missing REQ-UI-032 PASS")
    elif stage=="script:api-013":
        match=re.search(r"^SUMMARY api-013: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-013 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-013 reported failure")
        require(re.search(r"^PASS REQ-API-013\b",text,re.M),"api-013 missing REQ-API-013 PASS")
    elif stage=="script:api-015":
        match=re.search(r"^SUMMARY api-015: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-015 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-015 reported failure")
        require(re.search(r"^PASS REQ-API-015\b",text,re.M),"api-015 missing REQ-API-015 PASS")
    elif stage=="script:arc-001":
        match=re.search(r"^SUMMARY arc-001: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"arc-001 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"arc-001 reported failure")
        require(re.search(r"^PASS REQ-ARC-001\b",text,re.M),"arc-001 missing REQ-ARC-001 PASS")
    elif stage=="script:api-060":
        match=re.search(r"^SUMMARY api-060: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-060 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-060 reported failure")
        require(re.search(r"^PASS REQ-API-060\b",text,re.M),"api-060 missing REQ-API-060 PASS")
    elif stage=="script:api-010":
        match=re.search(r"^SUMMARY api-010: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"api-010 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"api-010 reported failure")
        require(re.search(r"^PASS REQ-API-010\b",text,re.M),"api-010 missing REQ-API-010 PASS")
    elif stage=="script:sec-140":
        exact_lines(text,["PASS REQ-SEC-140 explicit DAV transfer with journal",
                          "PASS REQ-SEC-140 IP socket count matches fixture",
                          "SUMMARY sec-140: 2 PASS, 0 FAIL/GAP; 1 ids covered"])
        rows=re.findall(r"^MEASURE DAV sockets=(\d+) accepted=(\d+) receipts=(\d+)$",text,re.M)
        require(len(rows)==1 and int(rows[0][0])>0 and rows[0][0]==rows[0][1]
                and int(rows[0][2])>=6,"inconsistent explicit network measurement")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-140 reported failure")
    elif stage=="script:undo-confirm":
        match=re.search(r"^SUMMARY undo-confirm: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"undo-confirm summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"undo-confirm reported failure")
        require(re.search(r"^PASS REQ-OPS-082\b",text,re.M),"undo-confirm missing REQ-OPS-082 PASS")
    elif stage=="script:sec-142":
        match=re.search(r"^SUMMARY sec-142: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-142 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-142 reported failure")
        require(re.search(r"^PASS REQ-SEC-142\b",text,re.M),"sec-142 missing REQ-SEC-142 PASS")
    elif stage=="script:sec-144":
        match=re.search(r"^SUMMARY sec-144: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-144 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-144 reported failure")
        require(re.search(r"^PASS REQ-SEC-144\b",text,re.M),"sec-144 missing REQ-SEC-144 PASS")
    elif stage=="script:sec-143":
        match=re.search(r"^SUMMARY sec-143: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-143 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-143 reported failure")
        require(re.search(r"^PASS REQ-SEC-143\b",text,re.M),"sec-143 missing REQ-SEC-143 PASS")
    elif stage=="script:sec-081":
        match=re.search(r"^SUMMARY sec-081: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-081 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-081 reported failure")
        require(re.search(r"^PASS REQ-SEC-081\b",text,re.M),"sec-081 missing REQ-SEC-081 PASS")
    elif stage=="script:sec-080":
        match=re.search(r"^SUMMARY sec-080: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-080 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-080 reported failure")
        require(re.search(r"^PASS REQ-SEC-080\b",text,re.M),"sec-080 missing REQ-SEC-080 PASS")
    elif stage=="script:sec-141":
        match=re.search(r"^SUMMARY sec-141: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-141 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-141 reported failure")
        require(re.search(r"^PASS REQ-SEC-141\b",text,re.M),"sec-141 missing REQ-SEC-141 PASS")
    elif stage=="script:sec-100":
        match=re.search(r"^SUMMARY sec-100: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-100 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-100 reported failure")
        require(re.search(r"^PASS REQ-SEC-100\b",text,re.M),"sec-100 missing REQ-SEC-100 PASS")
    elif stage=="script:sec-026":
        match=re.search(r"^SUMMARY sec-026: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-026 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-026 reported failure")
        require(re.search(r"^PASS REQ-SEC-026\b",text,re.M),"sec-026 missing REQ-SEC-026 PASS")
    elif stage=="script:sec-007":
        match=re.search(r"^SUMMARY sec-007: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-007 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-007 reported failure")
        require(re.search(r"^PASS REQ-SEC-007\b",text,re.M),"sec-007 missing REQ-SEC-007 PASS")
    elif stage=="script:sec-002":
        match=re.search(r"^SUMMARY sec-002: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-002 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-002 reported failure")
        require(re.search(r"^PASS REQ-SEC-002\b",text,re.M),"sec-002 missing REQ-SEC-002 PASS")
    elif stage=="script:sec-006":
        match=re.search(r"^SUMMARY sec-006: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-006 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-006 reported failure")
        require(re.search(r"^PASS REQ-SEC-006\b",text,re.M),"sec-006 missing REQ-SEC-006 PASS")
    elif stage=="script:sec-004":
        match=re.search(r"^SUMMARY sec-004: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-004 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-004 reported failure")
        require(re.search(r"^PASS REQ-SEC-004\b",text,re.M),"sec-004 missing REQ-SEC-004 PASS")
    elif stage=="script:sec-003":
        match=re.search(r"^SUMMARY sec-003: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-003 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-003 reported failure")
        require(re.search(r"^PASS REQ-SEC-003\b",text,re.M),"sec-003 missing REQ-SEC-003 PASS")
    elif stage=="script:sec-005":
        match=re.search(r"^SUMMARY sec-005: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-005 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-005 reported failure")
        require(re.search(r"^PASS REQ-SEC-005\b",text,re.M),"sec-005 missing REQ-SEC-005 PASS")
    elif stage=="script:sec-008":
        match=re.search(r"^SUMMARY sec-008: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-008 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-008 reported failure")
        require(re.search(r"^PASS REQ-SEC-008\b",text,re.M),"sec-008 missing REQ-SEC-008 PASS")
    elif stage=="script:sec-009":
        match=re.search(r"^SUMMARY sec-009: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"sec-009 summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"sec-009 reported failure")
        require(re.search(r"^PASS REQ-SEC-009\b",text,re.M),"sec-009 missing REQ-SEC-009 PASS")
    elif stage=="script:comment-code":
        match=re.search(r"^SUMMARY comment-code: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"comment-code summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"comment-code reported failure")
        require(re.search(r"^PASS REQ-ENG-095\b",text,re.M),"comment-code missing REQ-ENG-095 PASS")
    elif stage=="script:plural-other":
        match=re.search(r"^SUMMARY plural-other: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"plural-other summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"plural-other reported failure")
        require(re.search(r"^PASS REQ-I18N-009\b",text,re.M),"plural-other missing REQ-I18N-009 PASS")
    elif stage=="script:test-sleep":
        match=re.search(r"^SUMMARY test-sleep: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"test-sleep summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"test-sleep reported failure")
        require(re.search(r"^PASS REQ-ENG-104\b",text,re.M),"test-sleep missing REQ-ENG-104 PASS")
    elif stage=="script:contrast":
        match=re.search(r"^SUMMARY contrast: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"contrast summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"contrast reported failure")
        require(re.search(r"^PASS REQ-A11Y-029\b",text,re.M),"contrast missing REQ-A11Y-029 PASS")
    elif stage=="script:config-preserve":
        match=re.search(r"^SUMMARY config-preserve: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"config-preserve summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"config-preserve reported failure")
        require(re.search(r"^PASS REQ-ENG-163\b",text,re.M),"config-preserve missing REQ-ENG-163 PASS")
    elif stage=="script:symlink-fail":
        match=re.search(r"^SUMMARY symlink-fail: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"symlink-fail summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"symlink-fail reported failure")
        require(re.search(r"^PASS REQ-THM-090\b",text,re.M),"symlink-fail missing REQ-THM-090 PASS")
    elif stage=="script:qml-single":
        match=re.search(r"^SUMMARY qml-single: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"qml-single summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"qml-single reported failure")
        require(re.search(r"^PASS REQ-ENG-068\b",text,re.M),"qml-single missing REQ-ENG-068 PASS")
    elif stage=="script:qml-registry":
        match=re.search(r"^SUMMARY qml-registry: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"qml-registry summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"qml-registry reported failure")
        require(re.search(r"^PASS REQ-ENG-069\b",text,re.M),"qml-registry missing REQ-ENG-069 PASS")
    elif stage=="script:block-on":
        match=re.search(r"^SUMMARY block-on: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"block-on summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"block-on reported failure")
        require(re.search(r"^PASS REQ-ENG-061\b",text,re.M),"block-on missing REQ-ENG-061 PASS")
    elif stage=="script:projection-latency":
        m=re.search(r"100k filter p95 (\d+) us, type-ahead p99 (\d+) us",text)
        peak=re.search(r"100k filter max (\d+) us",text)
        require(m and peak and int(m[1])<=int(peak[1])<=50000 and int(m[2])<=16000
                and "test result: ok. 2 passed" in text and "off_thread_projection ... ok" in text,
                "missing or slow 100k/500k measurements")
    elif stage=="script:archive-edit":
        exact_lines(text,["PASS "+item for item in ("empty directory roundtrip","tar closure",
                    "atomic ZIP and CRC","password rejection","independent hardlink",
                    "mount boundary","cancel halfway","raw copy budget","virtual trash rejected")])
    elif stage=="script:volume-access":
        exact_lines(text,["PASS mount read-only","PASS legacy mount cache invalidation and stale publication rejection","PASS detached tabs"])
    elif stage=="script:cache-walk":
        exact_lines(text,["PASS immediate preview and refresh","PASS bind boundary and removal","PASS denied subtree","PASS watch and provider","PASS bounded previews","PASS kernel overflow"])
    elif stage=="script:volume-table":
        exact_lines(text,["PASS native 10000 and atomic fallback","PASS burst 100",
                          "PASS bind remount","PASS dangling and cyclic links","PASS cached background walk"])
    elif stage=="script:thumb-cache":
        exact_lines(text,["PASS cache 10000"])
        samples = re.findall(r"^hits=10000 p99_ns=([0-9]+)$",text,re.M)
        require(len(samples)==1 and 0<int(samples[0])<=2000000,"invalid cache p99")
    elif stage=="script:font-preview":
        exact_lines(text, ["PASS variable font thumbnail and preview",
                           "PASS truncated and oversized font refusal"])
    elif stage=="script:document-child":
        exact_lines(text, ["PASS document child: DOCX, PDF font encoding, oversized DOCX and malformed PDF rejected normally"] +
                    [f"PASS document search {app} {ext}" for app in ("hics-fm-app", "hics-fm-cli")
                     for ext in ("txt", "docx", "pdf")])
    elif stage=="script:media-preview":
        require([line for line in text.splitlines() if line.startswith("PASS ")] == [
            "PASS PDF500", "PASS NEF", "PASS HEIC", "PASS locked PDF", "PASS rotation", "PASS PQ", "PASS APIC",
            "PASS viewport"], "incomplete media or viewport measurements")
    elif stage=="script:preview-raster":
        require([line for line in text.splitlines() if line.startswith("PASS ")] == [
            "PASS EXIF 1-8", "PASS JPEG 12MP", "PASS PNG 12MP",
            "PASS text 500MiB", "PASS text 4GiB", "PASS raster corpus", "PASS isolation"], "incomplete decoder measurements")
        for fmt in ("JPEG","PNG"):
            matches=re.findall(r"^"+fmt+r" ([0-9.]+) ms ([0-9.]+) KiB$",text,re.M)
            require(len(matches)==1, "missing or repeated decoder metrics")
            ms,kib=map(float,matches[0])
            require(0 < kib <= 32768 and ms>0 and (fmt!="JPEG" or ms<=80), "decoder budget")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"decoder failure")
    elif stage=="script:text-preview":
        match=re.search(r"^SUMMARY text-preview: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"text-preview summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"text-preview reported failure")
        require(re.search(r"^PASS REQ-THM-044\b",text,re.M),"text-preview missing REQ-THM-044 PASS")
    elif stage=="script:thumbnail-budget":
        match=re.search(r"^SUMMARY thumbnail-budget: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"thumbnail-budget summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"thumbnail-budget reported failure")
        require(re.search(r"^PASS REQ-THM-064\b",text,re.M),"thumbnail-budget missing REQ-THM-064 PASS")
    elif stage=="script:thumbnail-concurrency":
        match=re.search(r"^SUMMARY thumbnail-concurrency: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"thumbnail-concurrency summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"thumbnail-concurrency reported failure")
        require(re.search(r"^PASS REQ-THM-058\b",text,re.M),"thumbnail-concurrency missing REQ-THM-058 PASS")
    elif stage=="script:thumbnail-fail":
        match=re.search(r"^SUMMARY thumbnail-fail: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"thumbnail-fail summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"thumbnail-fail reported failure")
        require(re.search(r"^PASS REQ-THM-251\b",text,re.M),"thumbnail-fail missing REQ-THM-251 PASS")
    elif stage=="script:thumbnail-isolation":
        match=re.search(r"^SUMMARY thumbnail-isolation: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"thumbnail-isolation summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"thumbnail-isolation reported failure")
        require(re.search(r"^PASS REQ-THM-152\b",text,re.M),"thumbnail-isolation missing REQ-THM-152 PASS")
    elif stage=="script:space-preflight":
        match=re.search(r"^SUMMARY space-preflight: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"space-preflight summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"space-preflight reported failure")
        require(re.search(r"^PASS REQ-OPS-130\b",text,re.M),"space-preflight missing REQ-OPS-130 PASS")
    elif stage=="script:test-independence":
        match=re.search(r"^SUMMARY test-independence: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"test-independence summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"test-independence reported failure")
        require(re.search(r"^PASS REQ-TEST-083\b",text,re.M),"test-independence missing REQ-TEST-083 PASS")
    elif stage=="script:naming":
        match=re.search(r"^SUMMARY naming: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"naming summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"naming reported failure")
        require(re.search(r"^PASS REQ-ENG-044\b",text,re.M),"naming missing REQ-ENG-044 PASS")
    elif stage=="script:selection-anchor":
        match=re.search(r"^SUMMARY selection-anchor: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=2,"selection-anchor summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"selection-anchor reported failure")
        require(re.search(r"^PASS REQ-UI-032\b",text,re.M),"selection-anchor missing REQ-UI-032 PASS")
    elif stage in GOVERNANCE_CHECKS:
        expected = GOVERNANCE_CHECKS[stage]
        lines = [line for line in text.splitlines() if line.startswith(("PASS ", "FAIL ", "GAP ", "SUMMARY "))]
        summary = f"SUMMARY governance: {len(expected)} PASS, 0 FAIL/GAP; 1 ids covered"
        require(len(lines) == len(expected) + 1 and lines[-1] == summary,
                f"{stage}: incomplete or duplicate governance results")
        for marker, line in zip(expected, lines[:-1], strict=True):
            prefix = f"PASS {marker}: "
            require(line.startswith(prefix) and line[len(prefix):].strip(), f"{stage}: missing {marker}")
    elif stage=="script:cache-ui":
        match=re.search(r"^SUMMARY cache-ui: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=5,"cache-ui summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"cache-ui reported failure")
        for key in ("REQ-THM-151",):
            require(re.search(rf"^PASS {key}\b",text,re.M),f"cache-ui missing PASS for {key}")
    elif stage=="script:visual-policy":
        match=re.search(r"^SUMMARY visual-policy: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=1,"visual-policy summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"visual-policy reported failure")
        require(re.search(r"^PASS REQ-TEST-132\b",text,re.M),"visual-policy missing REQ-TEST-132 PASS")
    elif stage=="script:selection":
        match=re.search(r"^SUMMARY selection/menu: (\d+) PASS, 0 FAIL/GAP; 20 ids covered$",text,re.M)
        require(match and int(match.group(1))>=20,"selection/menu summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"selection/menu reported failure")
        for key in ("REQ-SEL-012","REQ-SEL-013","REQ-SEL-044","REQ-SEL-045","REQ-SEL-061","REQ-SEL-062",
                    "REQ-SEL-081","REQ-SEL-089","REQ-SEL-910","REQ-SEL-911","REQ-SEL-920","REQ-SEL-921",
                    "REQ-SEL-922","REQ-SEL-923","REQ-SEL-924","REQ-SEL-941","REQ-SEL-957","REQ-SEL-958",
                    "REQ-SEL-959","REQ-SEL-960"):
            require(re.search(rf"^PASS {key}\b",text,re.M),f"selection/menu missing PASS for {key}")
    elif stage=="script:security":
        match=re.search(r"^SUMMARY security/vfs: (\d+) PASS, 0 FAIL/GAP; 1 ids covered$",text,re.M)
        require(match and int(match.group(1))>=1,"security/vfs summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"security/vfs reported failure")
        for key in ("REQ-SEC-027",):
            require(re.search(rf"^PASS {key}\b",text,re.M),f"security/vfs missing PASS for {key}")
    elif stage=="script:invariants":
        match=re.search(r"^SUMMARY invariants: (\d+) PASS, 0 FAIL/GAP; 11 ids covered$",text,re.M)
        require(match and int(match.group(1))>=11,"invariants summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"invariants reported failure")
        for key in ("REQ-UI-050","REQ-VIEW-201","REQ-THM-042","REQ-THM-045","REQ-SRC-020",
                    "REQ-TEST-004","REQ-TEST-005","REQ-TEST-076","REQ-TEST-081",
                    "REQ-TEST-130","REQ-A11Y-001"):
            require(re.search(rf"^PASS {key}\b",text,re.M),f"invariants missing PASS for {key}")
    elif stage=="script:keyboard":
        match=re.search(r"^SUMMARY keyboard/a11y: (\d+) PASS, 0 FAIL/GAP; 11 keyboard, 12 accessibility, 3 localization/ux/view ids covered$",text,re.M)
        require(match and int(match.group(1))>=90,"keyboard/a11y summary incomplete")
        require(not re.search(r"^(?:FAIL|GAP)\s",text,re.M),"keyboard/a11y reported failure")
        ids=("REQ-KBD-005","REQ-KBD-009","REQ-KBD-010","REQ-KBD-017","REQ-KBD-040","REQ-KBD-046",
             "REQ-KBD-068","REQ-KBD-069","REQ-KBD-070","REQ-A11Y-015","REQ-A11Y-017","REQ-A11Y-030",
             "REQ-A11Y-032","REQ-A11Y-035","REQ-A11Y-036","REQ-A11Y-037","REQ-A11Y-038",
             "REQ-UX-008","REQ-UX-025","REQ-VIEW-114")
        for key in ids:
            require(re.search(rf"^PASS {key}\b",text,re.M),f"keyboard/a11y missing PASS for {key}")
    elif stage in cancel_admission.STAGES:
        cancel_admission.audit(stage, text)
    else:
        raise ValueError(f"no evidence contract for {stage}")


def owner_frame(folder):
    exact_lines((folder/"probe.log").read_text(errors="replace"), OWNER_LINES)
    for path in sorted((folder/"frames").glob("*.json")):
        rows=read(path)
        for index,item in enumerate(rows):
            if (item.get("visibleWarnings")!=WARNINGS or item.get("opacity",0)<.99
                    or min(item["visible"][2:])<=0):
                continue
            x,y,w,h=item["visible"]
            covered=False
            for other in rows[index+1:]:
                if not other.get("popup") or other.get("opacity",0)<=.01:
                    continue
                a,b,c,d=other["visible"]
                if x < a+c and a < x+w and y < b+d and b < y+h:
                    covered=True
                    break
            if not covered:
                return path.with_suffix(".png")
    raise ValueError("OWNER: no captured expanded /usr/bin/passwd row showing both warnings; fullText alone is insufficient")


PARTS={"CRASH_REPORTS":"CrashReportsDialog.qml", "HOVER_ACTIONS":"MetadataTip.qml", "HOVER_PREVIEW":"FileDelegate.qml", "FILE_MANAGER_NARROW":"StorageDialog.qml", "FILE_MANAGER":"StorageDialog.qml", "NO_BUS":"FileView.qml", "HANDLER_FALLBACK":"ApplicationChooser.qml", "HANDLERS":"ApplicationChooser.qml", "EXTENSIONS":"PropertiesDialog.qml", "PROPERTIES":"PropertiesDialog.qml", "ACL":"AclEditorDialog.qml",
       "DEFAULT":"AclEditorDialog.qml","GALLERY":"GalleryView.qml","REPORT":"CopyReportDialog.qml",
       "BRANCH":"SearchDialog.qml","SEARCH":"SearchDialog.qml","PLACES":"BookmarkEditor.qml","PICKER":"FilePicker.qml","TREE_DIALOGS":"FilePicker.qml"}


def reviewed_frames(folder,cases):
    frames={}
    for case in cases:
        scene=folder/case
        files=list((scene/"frames").glob("*.json"))
        require(files, f"{case}: no scene data")
        for path in files:
            require(path.with_suffix(".png").is_file(),f"missing pair: {path}")
        if case in PARTS:
            files=[p for p in files if any(r["part"]==PARTS[case] and r["opacity"]>=.98
                   and min(r["visible"][2:])>0 for r in read(p))]
            require(files, f"{case}: no visible {PARTS[case]} in sampled frames")
        if case == "HOVER_PREVIEW":
            # Ordinary rows also originate in FileDelegate. Require a rendered
            # fallback on the actual 320px preview surface of this cold fixture.
            files=[p for p in files if any(r["part"]=="FileDelegate.qml" and r["label"]
                and r["opacity"]>=.98 and min(r["visible"][2:])>0
                and r.get("surface") and r["surface"][2:]==[320,320] for r in read(p))]
            require(files, "HOVER_PREVIEW: no visible cache-miss card")
        if case == "BRANCH":
            require("PASS: branch listing, depth and reveal" in (scene/"probe.log").read_text(),
                    "branch reveal not verified")
            files=[p for p in files if sum(bool(r.get("branchPath")) and r["opacity"]>=.98
                   and min(r["visible"][2:])>0 for r in read(p))>=4]
            require(files, "branch view needs all four paths in one frame")
        if case == "CONFLICT_DECISIONS":
            require("PASS individual conflict pointer decision and keyboard reset" in (scene/"probe.log").read_text(),
                    "missing individual decision and reset")
            files = [p for p in files if any(r.get("pairDecision") and r["enabled"]
                     and r["opacity"] >= .98 and min(r["visible"][2:]) > 0 for r in read(p))]
            require(files, "conflict decision unavailable in rendered comparison")
        if case in ("HARDLINK", "LINK_DIRECTORY", "LINK_VOLUME"):
            expected = case == "HARDLINK"
            files = [p for p in files if any(r.get("hardlinkAction") and r["enabled"] == expected
                     and r["opacity"] >= .98 and min(r["visible"][2:]) > 0 for r in read(p))]
            require(files, f"{case}: no visible hard link action with expected availability")
        if case == "HOVER_ACTIONS":
            files=[min(files,key=lambda p:p.stat().st_mtime_ns)]
        png=owner_frame(scene) if case=="OWNER" else max(files,key=lambda p:p.stat().st_mtime_ns).with_suffix(".png")
        if case in ("FILE_MANAGER", "FILE_MANAGER_NARROW"):
            require("PASS ShowItems FTP parent, escaped names, grouped selection and queued directory"
                    in (scene/"probe.log").read_text(), "missing remote ShowItems assertions")
            png = scene/"final.png.remote.png"
            require(png.is_file(), "missing remote selection frame")
            expected = sha(png)
            paired = [p.with_suffix(".png") for p in files if sha(p.with_suffix(".png")) == expected]
            require(paired, f"{case}: remote selection has no matching scene data")
            png = max(paired, key=lambda p: p.stat().st_mtime_ns)
        if case=="PARTIAL_USAGE":
            captured=scene/"final.png.usage.png"
            require(captured.is_file(), "missing partial usage capture")
            expected=sha(captured)
            paired=[p for p in files if sha(p.with_suffix(".png"))==expected and any(
                r["part"]=="PropertiesDialog.qml" and r["label"] and r["opacity"]>=.98
                and r["visible"][3]>=40 and not r["truncated"] for r in read(p))]
            require(paired, "no complete scene matching partial usage capture")
            png=max(paired,key=lambda p:p.stat().st_mtime_ns).with_suffix(".png")
        frames[case]={"path":str(png.relative_to(folder)),"png":sha(png),"observation":""}
        if case=="OWNER":
            frames[case]["visible"]=WARNINGS
    return frames


def commands(out,binary,cases,selected,base):
    from ownership_acceptance import MODES as ownership_modes
    cargo=["--workspace","--locked","--offline"]
    visual=out/"visual"
    return {
        **cancel_admission.commands(out, binary, cases, selected),
        "requirements":PY+["scripts/check-requirements.py"],
        "format":["cargo","fmt","--all","--","--check"],
        "clippy":["cargo","clippy",*cargo,"--all-targets","--","-D","warnings"],
        "build":["cargo","build","--locked","--offline","-p","hics-fm-app","-p","hics-fm-cli"],
        "workspace":PY+["scripts/check-test-suite.py","--ci"],
        "copy-order":PY+["scripts/test-copy-metadata-order.py",binary.with_name("hics-fm-cli")],
        "mime-lazy":PY+["scripts/test-mime-lazy.py","--binary",binary],
        "script:vfs-example":["cargo","test","--locked","--offline","-p","hics-fm-vfs","--example","registry"],
        "script:icon-layer":PY+["scripts/display_contracts.py","--layer"],
        "script:display-contracts":PY+["scripts/display_contracts.py"],
        "script:must-use":PY+["scripts/check-must-use.py"],
        "script:clone-cost":["bash","scripts/check-clone-cost.sh"],
        "script:rust-contracts":PY+["scripts/rust_contracts.py",binary],
        "script:uri-replay":PY+["scripts/check-uri-properties.py"],
        "script:isolated-contracts":PY+["scripts/isolated_contracts.py"],
        "script:artifact-privacy":PY+["scripts/artifact_privacy.py"],
        "script:core-isolation":PY+["scripts/core_isolation.py"],
        "script:runtime-contracts":PY+["scripts/runtime_contracts.py"],
        "script:directory-bench":PY+["scripts/directory_bench.py"],
        "script:projection":["bash","qa/listing/projection.sh",binary,out/"projection"],
        "script:metadata-window":["bash","qa/listing/window.sh",binary,out/"metadata-window"],
        "script:listing-delivery":["bash","qa/listing/run.sh",binary,out/"listing-delivery"],
        "script:model-contracts":PY+["scripts/model_contracts.py",binary,out/"model-contracts"],
        **{"script:ownership-kvm-"+mode:PY+["scripts/ownership_acceptance.py",mode,binary,
                                          out/("ownership-"+mode)] for mode in ownership_modes},
        "script:dependency-graph":PY+["scripts/test_dependency_graph.py"],
        "script:minimal-build":PY+["scripts/test-minimal-build.py"],
        "script:quality-routes":PY+["scripts/quality_routes.py"],
        "script:sway-views":PY+["scripts/sway-views.py",binary,out/"sway-views"],
        "script:delegate-reuse":PY+["scripts/inline-rename-smoke.py","--binary",binary,"--output",out/"delegate-reuse"],
        "script:presentation":PY+["scripts/presentation_contracts.py"],
        "script:nightly-receipts":PY+["scripts/test_nightly.py"],
        "script:archive-budgets":PY+["scripts/test-archive-budgets.py"],
        "script:vfs-budgets":PY+["scripts/test-vfs-budgets.py"],
        "script:vfs-listing":PY+["scripts/check-vfs-listing.py"],
        "script:listing-nightly":PY+["scripts/check-listing-nightly.py"],
        "script:operation-inventory":PY+["qa/operation-contract/run.py","--inventory"],
        "script:host-docs":PY+["scripts/test-host-docs.py"],
        "script:release-contracts":PY+["scripts/test-release-contracts.py"],
        "script:supply":PY+["scripts/test-supply.py"],
        "script:ci-reports":PY+["scripts/test-ci-reports.py"],
        "script:quality":PY+["scripts/test-quality.py"],
        "script:integration-policy":PY+["scripts/test-integration-policy.py"],
        "script:risk-decisions":PY+["scripts/test-milestone-gate.py"],
        "script:milestone-gate":PY+["scripts/test-milestone-gate.py","--output",out/"milestones"],
        "script:task-gate":PY+["scripts/test-task-gate.py"],
        "script:release-policy":PY+["qa/release/acceptance.py"],
        "script:nfs-squash":["env","HICS_NFS_SQUASH=1","bash","scripts/test-mounted-network.sh"],
        "script:root-policy":PY+["scripts/check-root-policy.py"],
        "script:vfs-guidance":PY+["scripts/test-vfs-guidance.py"],
        "script:property-columns":PY+["scripts/test-property-columns.py",binary,out/"property-columns"],
        "script:annotation-editor":PY+["scripts/test-annotation-editor.py",binary,out/"annotation-editor"],
        "script:metadata-patches":PY+["scripts/test-metadata-patches.py",binary.with_name("hics-fm-cli")],
        "script:own-metadata":PY+["scripts/test-own-metadata.py",binary.with_name("hics-fm-cli")],
        "script:tag-rename":PY+["scripts/test-tag-rename.py",binary.with_name("hics-fm-cli")],
        "script:cli-history":PY+["scripts/test-headless-cli.py",binary.with_name("hics-fm-cli")],
        "script:action-permissions":PY+["qa/actions/permissions.py",binary.with_name("hics-fm-cli")],
        "script:actions":PY+["qa/actions/acceptance.py",binary.with_name("hics-fm-cli")],
        "script:ux009-network":PY+["scripts/test-ux009-network.py","--binary",binary],
        "script:interprogram":PY+["scripts/test-interprogram.py","--binary",binary,"--output",out/"interprogram"],
        "script:suspend":["bash","qa/folder-state/layout.sh",binary,out/"suspend","sleep"],
        "script:places-xdg":PY+["scripts/places-bookmarks-smoke.py","--binary",binary,"--output",out/"places-xdg","--xdg"],
        "script:places-pointer":PY+["scripts/places-bookmarks-smoke.py","--binary",binary,"--output",out/"places-pointer","--narrow","--pointer","--language","ru"],
        "script:places-narrow":PY+["scripts/places-bookmarks-smoke.py","--binary",binary,"--output",out/"places-narrow","--narrow","--alternate-keys","--reduced"],
        "script:layout":["bash","qa/folder-state/layout.sh",binary,out/"layout"],
        "script:file-inspection":["bash","qa/file-inspection/run.sh",binary,out/"file-inspection"],
        "script:barriers-normal":["bash","qa/folder-state/layout.sh",binary,out/"barriers-normal","barriers-normal"],
        "script:grouped-normal":["bash","qa/folder-state/layout.sh",binary,out/"grouped-normal","grouped-normal"],
        "script:copy-barriers":["bash","qa/folder-state/layout.sh",binary,out/"copy-barriers","barriers"],
        "script:preview-textures":PY+["qa/preview-textures/acceptance.py"],
        "script:view-memory":PY+["scripts/test-view-memory.py"],
        "script:thumbnail-dense":PY+["scripts/test-thumbnail-grid.py",binary,"--dense"],
        "script:thumbnail-grid":PY+["scripts/test-thumbnail-grid.py",binary],
        "script:thumbnail-notifications":PY+["qa/thumbnail-render/acceptance.py","--binary",binary,
            "--work",str(out/"thumbnail-notifications/work"),
            "--artifacts",str(out/"thumbnail-notifications/evidence"),
            "--mode","notifications","--grid-timeout-ms","12000"],
        "script:thumbnail-media":PY+["qa/thumbnail-media/acceptance.py","--binary",binary,
            "--work-dir",str(out/"thumbnail-media")],
        "script:thumbnail-render-space":PY+["qa/thumbnail-render/acceptance.py","--binary",binary,
            "--work",str(out/"thumbnail-render-space/work"),
            "--artifacts",str(out/"thumbnail-render-space/evidence"),"--mode","space"],
        "script:view-budgets":PY+["scripts/test-view-budgets.py"],
        "script:view-recycling":PY+["scripts/view-perf.py",binary,"--recycling"],
        "script:chapter-profiles":PY+["scripts/chapter_profiles.py","--check",
            os.environ.get("HICS_CHAPTER_REPORT","missing-chapter-report"),
            os.environ.get("HICS_CHAPTER_GRAPHS","missing-chapter-graphs")],
        "script:chapter-ci":PY+["scripts/chapter_ci.py","--verify"],
        "script:chapter-routes":PY+["scripts/check-chapter-routes.py"],
        "script:view-actions":PY+["scripts/view_actions.py",binary,"--quick"],
        "script:live-window":PY+["scripts/test-live-window.py",binary],
        "script:tab-reuse":PY+["scripts/test-tab-reuse.py",binary],
        "script:view-perf":PY+["scripts/view-perf.py",binary,"--quick"],
        "script:copy-perf":PY+["scripts/test-copy-perf.py"],
        "script:grouped-copy":["bash","qa/folder-state/layout.sh",binary,out/"grouped-copy","grouped"],
        "script:copy-mounts":PY+["scripts/copy_mounts_accept.py"],
        "script:slow-copy":["bash","qa/folder-state/layout.sh",binary,out/"slow-copy","slow"],
        "script:desktop-progress":PY+["scripts/test-desktop-progress.py",binary],
        "script:restore-notice":["bash","qa/folder-state/layout.sh",binary,out/"restore-notice","restore"],
        "script:completion":["bash","qa/folder-state/layout.sh",binary,out/"completion","notifications"],
        "script:termination":["bash","scripts/check-session-termination.sh",binary,out/"termination"],
        "script:long-pause":PY+["scripts/test-long-copy.py","--binary",binary,"--output",out/"long-pause.png","--mode","pause"],
        "script:long-cancel":PY+["scripts/test-long-copy.py","--binary",binary,"--output",out/"long-cancel.png","--mode","cancel"],
        "script:progress":PY+["scripts/test-long-copy.py","--binary",binary,"--output",out/"progress.png","--mode","progress"],
        "script:wayland":PY+["scripts/test-wayland.py","--binary",binary,"--output",out/"wayland"],
        "script:archive-mount":PY+["qa/archive-mount/run.py",binary.with_name("hics-fm-cli")],
        "script:archive-formats":["bash","qa/archive-formats/run.sh",binary,out/"archive-formats"],
        "script:archive-feature":["bash","qa/archive-formats/feature.sh",binary,out/"archive-feature"],
        "script:cab":PY+["qa/archive-formats/cab.py",binary,out/"cab"],
        "script:index-frames":["bash","qa/index-frames/run.sh",binary,out/"index-frames"],
        "script:index-scope":["bash","scripts/check-index-scope.sh"],
        "script:archive-large":PY+["qa/archive-formats/large.py",binary.with_name("hics-fm-cli")],
        "script:archive-decode":PY+["scripts/test-compressed-tar.py",binary.with_name("hics-fm-cli")],
        "script:archive-fixtures":[sys.executable,"-B","crates/hics-fm-testkit/fixtures/archive/corpus.py"],
        "script:archive-boundary":PY+["scripts/archive_boundary.py",binary.with_name("hics-fm-cli")],
        "script:startup-orphans":["bash","qa/archive-undo/startup.sh",binary,binary.with_name("hics-fm-cli"),out/"startup-orphans"],
        "script:keyboard-workflows":["bash","qa/keyboard/functional.sh",binary,out/"keyboard-workflows","workflows"],
        "script:keyboard-functional":["bash","qa/keyboard/functional.sh",binary,out/"keyboard-functional"],
        "script:keyboard-jpeg":["bash","qa/keyboard/search-extended.sh",binary,out/"keyboard-jpeg","jpeg"],
        "script:keyboard-dav":["bash","qa/keyboard/retry-network.sh",binary,out/"keyboard-dav"],
        "script:keyboard-archive-write":PY+["qa/keyboard/archive-write.py",binary,out/"keyboard-archive-write"],
        "script:keyboard-controls":["bash","qa/keyboard/functional.sh",binary,out/"keyboard-controls","controls"],
        "script:keyboard-terminal":["bash","qa/keyboard/terminal-panel.sh",binary,out/"keyboard-terminal","panel"],
        "script:keyboard-extended":["bash","qa/keyboard/extended.sh",binary,out/"keyboard-extended"],
        "script:keyboard-routes":["bash","qa/keyboard/all.sh",binary,out/"keyboard-routes"],
        "script:keyboard-live":["bash","qa/keyboard/live-gate.sh",binary,out/"keyboard-live"],
        "script:a11y-orca":PY+["qa/a11y/orca-live.py",binary,out/"a11y-orca"],
        "script:license-install":PY+["scripts/test-license-install-cmake.py",out/"license-install"],
        "script:shortcut-remap":["bash","qa/shortcut-remap/run.sh",binary,out/"shortcut-remap"],
        "script:shortcut-matrix":["bash","qa/shortcut-remap/matrix.sh",binary,out/"shortcut-matrix"],
        "script:table-view":["bash","qa/table-view/run.sh",binary,out/"table-view"],
        "script:archive-aes":["bash","qa/archive-aes/run.sh",binary,out/"archive-aes"],
        "script:archive-legacy":["bash","qa/archive-extract/legacy.sh",binary,out/"legacy"],
        "script:archive-temporary":["bash","qa/archive-extract/temporary.sh",binary,out/"temporary"],
        "script:extraction-notice":["bash","qa/archive-extract/notice.sh",binary,out/"extraction-notice"],
        "script:archive-extract":["bash","qa/archive-extract/run.sh",str(binary),str(out/"archive-extract")],
        "script:review-notice":["bash","qa/review-notice/run.sh",binary,out/"review-notice"],
        "script:tar-notice":["bash","qa/archive-create/notice.sh",binary,out/"tar-notice"],
        "script:archive-create":["bash","qa/archive-create/run.sh",str(binary),str(out/"archive-create")],
        "script:archive-interrupt":PY+["qa/archive-undo/interrupt.py",binary.with_name("hics-fm-cli")],
        "script:archive-full":["bash","qa/archive-undo/full.sh",binary.with_name("hics-fm-cli"),out/"archive-full"],
        "script:archive-recovery":["bash","qa/archive-recovery/run.sh",str(binary),str(out/"archive-recovery")],
        "script:fixed-paste":["bash","qa/fixed-paste/run.sh",str(binary),str(out/"fixed-paste")],
        "script:gvfs-deadline":["bash","scripts/test-gvfs-deadline.sh",str(binary),str(out/"gvfs-deadline")],
        "script:mounted-mkdir":["bash","qa/mounted-mkdir/run.sh",str(out/"mounted-mkdir"),binary],
        "script:mounted-read":PY+["scripts/test-mounted-pread.py",binary],
        "script:mount-probe-app":["bash","scripts/test-mount-probe-app.sh",str(binary)],
        "script:atlas-scene":["bash","qa/atlas/scene.sh",str(out/"atlas-scene")],
        "script:atlas-grid":PY+["scripts/test-grid-draws.py",str(binary),str(out/"atlas-grid")],
        "script:atlas-window":["bash","qa/atlas/application.sh",str(binary),str(out/"atlas-window")],
        "script:mounted-cancel":["bash","qa/listing-cancel/run.sh",str(binary),str(out/"mounted-cancel"),"fuse"],
        "script:listing-cancel":["bash","qa/listing-cancel/run.sh",str(binary),str(out/"listing-cancel")],
        "script:trash-cancel":["bash","qa/trash-cancel/run.sh",str(binary),str(out/"trash-cancel")],
        "script:address-reject":["bash","qa/address-web/reject.sh",str(binary),str(out/"address-reject")],
        "script:address-web":["bash","qa/address-web/run.sh",str(binary),str(out/"address-web")],
        "script:paste-focus":["bash","qa/paste-focus/run.sh",str(binary),str(out/"paste-focus")],
        "script:drop-routing":["bash","qa/drop-routing/run.sh",str(binary),str(out/"drop-routing")],
        "script:archive-drag":["bash","qa/archive-drag/run.sh",str(binary),str(out/"archive-drag")],
        "script:drag-views":["bash","qa/drag-views/run.sh",str(binary),str(out/"drag-views")],
        "script:portal-paste":["bash","qa/file-transfer/paste.sh",str(binary),str(out/"portal-paste")],
        "script:file-transfer":["bash","qa/file-transfer/run.sh",str(binary),str(out/"file-transfer")],
        "script:portal-trash":["bash","qa/portal/trash.sh",str(binary),str(out/"portal-trash")],
        "script:flatpak":PY+["qa/portal/flatpak.py",str(binary),str(out/"flatpak")],
        "script:smart-folder":["bash","qa/smart-folder/run.sh",binary,out/"smart-folder"],
        "script:provider-contract":PY+["qa/portal/provider-contract.py",binary,out/"provider-contract"],
        "script:portal-keyboard":["bash","qa/portal/provider.sh",binary,out/"portal-keyboard","--keyboard"],
        "script:portal-provider":["bash","qa/portal/provider.sh",binary,out/"portal-provider"],
        "script:portal-install":["bash","qa/portal/provider-install.sh",binary,out/"portal-install"],
        "script:portal-frontend":["bash","qa/portal/frontend.sh",binary,out/"portal-frontend"],
        "script:chooser":["bash","qa/portal/run.sh",str(binary),str(out/"chooser")],
        "script:open-portal":["bash","scripts/test-portal.sh"],
        "script:native-install":["bash","qa/portal/install.sh",str(binary),str(out/"native-install")],
        "script:crash-viewer":PY+["qa/privacy/viewer.py","--binary",binary,"--output",out/"reports"],
        "script:privacy":[sys.executable,"-B","qa/privacy/run.py",str(binary),str(out/"privacy")],
        "script:ordinary-install":["bash","scripts/test-standalone.sh",os.environ.get("WESTON_PREFIX","/var/tmp/dpfm/native-clipboard-v2-deps/weston/usr")],
        "script:dump-policy":["bash","qa/security/dump-policy.sh",binary],
        "script:extract-policy":PY+["scripts/test-archive-extract.py",binary.with_name("hics-fm-cli")],
        "script:security-tests":PY+["scripts/check-security-tests.py"],
        "script:arrow-repeat":["bash","qa/interaction/repeat.sh",str(binary),str(out/"arrow-repeat")],
        "script:interaction-lifecycle":["bash","qa/interaction/lifecycle.sh",str(binary),str(out/"interaction-lifecycle")],
        "script:error-context":PY+["scripts/check-error-context.py"],
        "script:fuzz-targets":PY+["scripts/check-fuzz-targets.py"],
        "script:capture-policy":PY+["scripts/check-capture-policy.py"],
        "script:core-examples":PY+["scripts/check-core-examples.py"],
        "script:qml-exports":["bash","scripts/test-qml-exports.sh"],
        "script:qml-order":["bash","scripts/check-qml-order.sh"],
        "script:vfs-tracing":PY+["scripts/check-vfs-tracing.py"],
        "script:scale-200":PY+["scripts/check-scale-200.py"],
        "script:mime-corpus":PY+["scripts/check-mime-corpus.py"],
        "script:ui-geometry":PY+["scripts/check-ui-test-geometry.py"],
        "script:touch-targets":PY+["scripts/check-touch-targets.py"],
        "script:window-session":PY+["scripts/test-window-session.py",binary],
        "script:tools":["bash","scripts/check-tools.sh"],
        "script:naming-tables":PY+["scripts/check-naming.py"],
        "script:unsafe-rationale":PY+["scripts/check-unsafe-rationale.py"],
        "script:doc-errors":PY+["scripts/check-doc-errors.py"],
        "script:fuzz-pr":PY+["scripts/check-fuzz-pr.py"],
        "script:developer-paths":PY+["scripts/check-developer-paths.py"],
        "script:reproducible":["bash","scripts/check-reproducible.sh"],
        "script:typed-properties":PY+["scripts/check-typed-properties.py"],
        "script:ux004":PY+["scripts/check-ux004-paired-actions.py"],
        "script:shell-adapter":["bash","scripts/test-shell-adapter.sh"],
        "script:palette-coverage":PY+["scripts/check-palette-coverage.py"],
        "script:interaction-map":["bash","qa/interaction/run.sh",str(binary),str(out/"interaction")],
        "script:preview-clipboard":["bash","qa/interaction/preview.sh",str(binary),str(out/"preview-clipboard")],
        "script:case-rename":["bash","qa/interaction/case.sh",str(binary),str(out/"case-rename")],
        "script:sort-locales":["bash","qa/group-views/sorting.sh",str(binary),str(out/"sorting")],
        "script:group-views":["bash","qa/group-views/run.sh",str(binary),str(out/"group-views")],
        "script:template-conflict":["bash","qa/file-actions/run.sh",binary,out/"template-conflict","template-conflict"],
        "script:template-swap":["bash","qa/file-actions/run.sh",binary,out/"template-swap","template-swap"],
        "script:group-selection":["bash","qa/file-actions/run.sh",binary,out/"group-selection","group"],
        "script:pin-favorite":["bash","qa/favorites/run.sh",binary,out/"pin-favorite"],
        "script:tab-transfer":["bash","qa/tab-transfer/run.sh",binary,out/"tab-transfer"],
        "script:template-create":["bash","qa/file-actions/run.sh",binary,out/"template-create","template"],
        "script:automount-bus":PY+["qa/automount/probe.py",binary,out/"automount-bus"],
        "script:automount-option":["bash","qa/file-actions/run.sh",binary,out/"automount-option","enable","disable","verify"],
        "script:places-source":["bash","qa/places/drag.sh",binary,out/"places-source"],
        "script:resume":["bash","qa/folder-state/resume.sh",binary,out/"resume"],
        "script:tab-state":["bash","qa/folder-state/independent.sh",binary,out/"independent-tabs"],
        "script:folder-state":["bash","qa/folder-state/run.sh",str(binary),str(out/"folder-state")],
        "script:virtual-rows":["bash","scripts/test-virtual-rows.sh",str(binary),str(out/"atspi-failures")],
        "script:descriptor-trace":PY+["scripts/test-descriptor-trace.py"],
        "script:batch-trace":PY+["qa/folder-state/batch-trace.py",binary,"--parent",out],
        "script:direction":PY+["scripts/visual/verify_direction.py",binary,out/"direction"],
        "script:keyboard-speech":["bash","qa/keyboard/speech.sh",binary,out/"keyboard-speech"],
        "script:accessible-rows":["bash","scripts/test-accessible-rows.sh",str(binary),str(out/"accessible-rows")],
        "script:command-palette":["bash","scripts/test-command-palette.sh",str(binary),str(out/"command-palette"),"functional"],
        "script:keyboard":PY+["qa/keyboard/acceptance.py"],
        "script:invariants":PY+["qa/invariants/acceptance.py"],
        "script:security":PY+["qa/security/acceptance.py"],
        "script:selection":PY+["qa/selection/acceptance.py"],
        "script:visual-policy":PY+["qa/visual-policy/acceptance.py"],
        "script:cache-ui":PY+["qa/cache-ui/acceptance.py"],
        "script:governance":PY+["qa/governance/acceptance.py"],
        "script:governance-034":PY+["qa/governance/eng_034.py"],
        "script:governance-038":PY+["qa/governance/eng_038.py"],
        "script:selection-anchor":PY+["qa/selection-anchor/acceptance.py"],
        "script:naming":PY+["qa/naming/acceptance.py"],
        "script:test-independence":PY+["qa/test-independence/acceptance.py"],
        "script:space-preflight":PY+["qa/space-preflight/acceptance.py"],
        "script:thumbnail-isolation":PY+["qa/thumbnail-isolation/acceptance.py"],
        "script:thumbnail-fail":PY+["qa/thumbnail-fail/acceptance.py"],
        "script:thumbnail-concurrency":PY+["qa/thumbnail-concurrency/acceptance.py"],
        "script:thumbnail-budget":PY+["qa/thumbnail-budget/acceptance.py"],
        "script:projection-latency":["cargo","test","--release","--lib","-p","hics-fm-qt",
                                     "--locked","--offline","projection_tests::","--","--nocapture","--test-threads=1"],
        "script:archive-edit":PY+["scripts/test-archive-edit.py",binary.with_name("hics-fm-cli")],
        "script:volume-access":["bash","scripts/test-volume-access.sh"],
        "script:cache-walk":["bash","scripts/test-cache-walk.sh"],
        "script:volume-table":["bash","scripts/test-volume-table.sh"],
        "script:thumb-cache":["cargo","run","--locked","--offline","-p","hics-fm-backend-local","--example","hics-fm-bench","--","thumbs","--from-cache"],
        "script:font-preview":PY+["scripts/test-font-preview.py",binary],
        "script:document-child":PY+["scripts/test-document-child.py",binary,binary.with_name("hics-fm-cli")],
        "script:media-preview":PY+["scripts/test-media-preview.py",binary],
        "script:preview-raster":PY+["scripts/test-preview-raster.py",binary],
        "script:text-preview":PY+["qa/text-preview/acceptance.py"],
        "script:block-on":PY+["qa/block-on/acceptance.py"],
        "script:qml-registry":PY+["qa/qml-registry/acceptance.py"],
        "script:qml-single":PY+["qa/qml-single/acceptance.py"],
        "script:symlink-fail":PY+["qa/symlink-fail/acceptance.py"],
        "script:config-preserve":PY+["qa/config-preserve/acceptance.py"],
        "script:contrast":PY+["qa/contrast/acceptance.py"],
        "script:test-sleep":PY+["qa/test-sleep/acceptance.py"],
        "script:plural-other":PY+["qa/plural-other/acceptance.py"],
        "script:comment-code":PY+["qa/comment-code/acceptance.py"],
        "script:sec-009":PY+["qa/sec-009/acceptance.py"],
        "script:sec-008":PY+["qa/sec-008/acceptance.py"],
        "script:sec-005":PY+["qa/sec-005/acceptance.py"],
        "script:sec-003":PY+["qa/sec-003/acceptance.py"],
        "script:sec-004":PY+["qa/sec-004/acceptance.py"],
        "script:sec-006":PY+["qa/sec-006/acceptance.py"],
        "script:sec-002":PY+["qa/sec-002/acceptance.py"],
        "script:sec-007":PY+["qa/sec-007/acceptance.py"],
        "script:sec-026":PY+["qa/sec-026/acceptance.py"],
        "script:sec-100":PY+["qa/sec-100/acceptance.py"],
        "script:sec-141":PY+["qa/sec-141/acceptance.py"],
        "script:sec-080":PY+["qa/sec-080/acceptance.py"],
        "script:sec-081":PY+["qa/sec-081/acceptance.py"],
        "script:sec-143":PY+["qa/sec-143/acceptance.py"],
        "script:sec-144":PY+["qa/sec-144/acceptance.py"],
        "script:sec-142":PY+["qa/sec-142/acceptance.py"],
        "script:undo-confirm":PY+["qa/undo-confirm/acceptance.py"],
        "script:sec-140":PY+["qa/sec-140/acceptance.py",binary],
        "script:api-010":PY+["qa/api-010/acceptance.py"],
        "script:api-060":PY+["qa/api-060/acceptance.py"],
        "script:arc-001":PY+["qa/arc-001/acceptance.py"],
        "script:api-015":PY+["qa/api-015/acceptance.py"],
        "script:api-013":PY+["qa/api-013/acceptance.py"],
        "script:api-032":PY+["qa/api-032/acceptance.py"],
        "script:test-names":PY+["qa/test-names/acceptance.py"],
        "script:deprecation":PY+["qa/deprecation/acceptance.py"],
        "script:sec-082":PY+["qa/sec-082/acceptance.py"],
        "script:sec-084":PY+["qa/sec-084/acceptance.py", "--app-binary", binary,
                             "--cli-binary", binary.with_name("hics-fm-cli"),
                             "--app-gvfs", "on", "--cli-gvfs", "off"],
        "script:vfs-004":PY+["qa/vfs-004/acceptance.py"],
        "script:test-083":PY+["qa/test-083/acceptance.py"],
        "script:eng-043":PY+["qa/eng-043/acceptance.py"],
        "script:eng-016":PY+["qa/eng-016/acceptance.py"],
        "script:api-014":PY+["qa/api-014/acceptance.py"],
        "script:sec-023":PY+["qa/sec-023/acceptance.py"],
        "fields":PY+["scripts/visual/fields.py"],
        "hierarchy":PY+["scripts/visual/hierarchy.py"],
        "motion":PY+["scripts/check-motion.py"],
        "contrast":PY+["scripts/check-contrast.py"],
        "translations":PY+["scripts/check-translations.py"],
        "capture":PY+["scripts/visual/run.py","--binary",binary,"--output",visual,
                      "--locale","en" if "OWNER" in cases else "ru","--cases",*cases],
        "audit":PY+["scripts/visual/audit.py",visual],
        "product":PY+["scripts/visual/product.py",visual,"--mode",selected],
        "pointer":PY+["scripts/test-dialog-visual.py",out/"pointer","--explore"],
        "revisions":PY+["scripts/visual/revisions.py","--output",out/"revisions","--base",base,"--mode",selected],
        "normal":PY+["scripts/visual/motion.py",out/"normal"],
        "reduced":PY+["scripts/visual/motion.py",out/"reduced","--reduced"],
    }


@contextmanager
def stage_stderr(argv, log, stream):
    # Rust dependencies can write diagnostics without a final newline while
    # libtest is halfway through a result. Only stdout can prove a test ran.
    if argv[:2] != ["cargo", "test"] or "--exact" not in argv:
        yield subprocess.STDOUT
        return
    with tempfile.TemporaryFile(dir=log.parent) as errors:
        try:
            yield errors
        finally:
            errors.seek(0)
            for fragment in iter(lambda: errors.readline(65536), b""):
                stream.write(b"\n[stderr] " + repr(fragment).encode("ascii"))


GUEST_DRIVERS = ("scripts/test-mounted-network.sh", "scripts/copy_mounts_accept.py")


def guest_fds(argv, lock=Path("/var/tmp/dpfm/qa.lock")):
    if not any(driver in argv for driver in GUEST_DRIVERS):
        return ()
    try:
        if Path("/proc/self/fd/9").samefile(lock):
            return (9,)
    except FileNotFoundError:
        pass
    # An outer shell can retain the lease but close fd 9 on the Python
    # invocation. Waiting in the guest would then block on our own parent.
    pid = os.getppid()
    while pid > 1:
        parent = Path("/proc") / str(pid)
        try:
            status = (parent / "status").read_text(errors="replace")
        except OSError:
            break
        pid = int(next(row.split()[1] for row in status.splitlines() if row.startswith("PPid:")))
        try:
            if not (parent / "fd/9").samefile(lock):
                continue
            info = (parent / "fdinfo/9").read_text()
        except OSError:
            continue
        require(not re.search(r"^lock:.*FLOCK\s+ADVISORY\s+WRITE ", info, re.M),
                "parent holds qa.lock but fd 9 was closed: remove 9>&- from the acceptance invocation")
    return ()


def run_stage(argv,log,env):
    # Stage leaders run in a separate session so a timeout can stop the
    # whole tree. Forward termination even when only the runner is signalled.
    proc = None
    pending = None

    def terminate(signum, _frame):
        nonlocal pending
        pending = signum
        # During Popen defer delivery until we have the process group ID.
        if proc is not None:
            raise SystemExit(128 + signum)

    with log.open("wb") as stream, stage_stderr(argv, log, stream) as errors:
        previous = {sig: signal.signal(sig, terminate)
                    for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT)}
        try:
            # A guest nested under the batch lock must inherit its open file
            # description. Never pass an unrelated descriptor to a stage.
            inherit = guest_fds(argv)
            proc = subprocess.Popen(argv, cwd=ROOT, env=env, stdout=stream, pass_fds=inherit,
                                    stderr=errors, start_new_session=True)
            if pending is not None:
                raise SystemExit(128 + pending)
            return proc.wait(timeout=2400)
        except BaseException:
            for sig in previous:
                signal.signal(sig, signal.SIG_IGN)
            if proc is not None and proc.returncode is None:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                proc.wait()
            raise
        finally:
            for sig, handler in previous.items():
                signal.signal(sig, handler)


def stages_for(plans):
    stages=set(s for p in plans.values() for s in p["stages"])
    # Cargo integration tests for binary crates can relink target/debug/<bin>
    # with test features. Finish those before sealing the production hashes.
    binary_tests=sorted(s for s in stages if s.startswith(("rust:hics-fm-cli:", "rust:hics-fm-app:")))
    if "script:minimal-build" in stages:
        binary_tests.append("script:minimal-build")
    sequence=list(contract.COMMON)
    at=sequence.index("build")
    sequence[at:at]=binary_tests
    return sequence+sorted(stages-set(sequence)-set(contract.SCENES))+[
        s for s in contract.SCENES if s in stages]


def run_environment(out,selected):
    env=dict(os.environ,TMPDIR=str(out),HICS_VISUAL_MODE=selected)
    env.setdefault("CARGO_BUILD_JOBS","4")
    env.setdefault("HICS_FM_TEST_SECOND_FS",work.git("rev-parse","--show-toplevel").strip())
    return env


def binaries(binary):
    cli=binary.with_name("hics-fm-cli")
    return [sha(p) if p.is_file() else None for p in (binary,cli)]


def private_fixture_paths(table, binary, out):
    # The GUI insists on /var/tmp/dpfm even for a private second QA disk.
    # Preserve that guard. Only map the isolated smoke drivers, not
    # Cargo, guest processes or their shared lock.
    root = os.environ.get("HICS_QA_TARGET_ROOT")
    if not root or binary.is_relative_to("/var/tmp/dpfm"):
        return
    from qt_build_plan import validate_target
    validate_target(str(binary.parent.parent))
    root = Path(root)
    require(out.is_relative_to(root) and out != root, "UX fixtures outside private QA root")
    alias = Path("/var/tmp/dpfm/tmp")
    require(alias.resolve(strict=True) == alias and alias.is_dir(), "invalid QA mount point")
    if "capture" in table:
        # Keep the case list last for incremental capture. The driver needs
        # the host uid map when constructing the named ACL fixture.
        capture = table["capture"]
        capture.insert(capture.index("--cases"), "--private-fixtures")
    for stage in ("script:cancel-pressure", "script:cancel-recent", "script:cancel-s3",
                  "script:ux-cancel-frames"):
        if stage not in table:
            continue
        def mapped(arg):
            path = Path(arg)
            return alias / path.relative_to(root) if path.is_relative_to(root) else arg
        table[stage] = ["bwrap", "--die-with-parent", "--bind", "/", "/", "--dev-bind", "/dev", "/dev",
                        "--proc", "/proc", "--bind", root, alias, "--setenv", "TMPDIR", mapped(out),
                        "--", *map(mapped, table[stage])]


def execute(out,plans,selected,base,cache=None,*,batch_rust=False):
    require(not (batch_rust and cache), "diagnostic batches cannot use the receipt cache")
    if "REQ-TEST-114" in plans:
        require(os.geteuid()!=0,"security acceptance requires an ordinary user")
    cases=sorted(set(c for p in plans.values() for c in p["cases"]))
    env=run_environment(out,selected)
    binary=Path(env.get("CARGO_TARGET_DIR","target")).resolve()/"debug/hics-fm-app"
    table=commands(out,binary,cases,selected,base)
    if plans.keys() & {"REQ-UX-003", "REQ-KBD-001", "REQ-KBD-131"}:
        private_fixture_paths(table, binary, out)
    sequence=stages_for(plans)
    for stage in sequence:
        guest_fds(table.get(stage, ()))
    results,frames={},{}
    build=pair=None
    context=cachelib.environment(env,out)
    if cache:
        cache.context=context
    groups=diagnostic_rust.groups(sequence) if batch_rust else {}
    for stage in sequence:
        log=out/(stage.replace(":","_")+".log")
        hit=key=None
        try:
            if stage=="frames":
                print("RUN",stage,flush=True)
                frames=reviewed_frames(out/"visual",cases)
                save(log,frames)
                code=0
            else:
                cmd=table.get(stage)
                if stage.startswith("rust:"):
                    package,unstable,test=diagnostic_rust.target(stage)
                    cmd=["cargo","test","--locked","--offline","-p",package,test,"--","--exact"]
                    if unstable:
                        cmd[2:2]=["--features","unstable"]
                require(cmd, f"unknown stage: {stage}")
                # Cheap live registry check, policy, comparisons and physical pointer
                # probes are deliberately never inferred from cached logs.
                if cache and (stage in ("format","clippy","build","workspace","copy-order",
                                        "mime-lazy",*contract.STATIC) or stage.startswith("rust:")):
                    dependency=None
                    if stage in ("build","workspace"):
                        dependency=binaries(binary)
                    elif stage=="copy-order":
                        dependency=pair[1]
                    elif stage not in ("format","clippy",*contract.STATIC):
                        dependency=pair
                    key=cache.key(stage,dependency)
                    hit=cache.fetch(key)
                print("CHECK CACHE" if cache and stage=="capture" else ("REUSE" if hit else "RUN"),stage,flush=True)
                if hit:
                    shutil.copyfile(hit/"log",log)
                    code=0
                elif stage in groups:
                    group=groups[stage]
                    if stage==group[0]:
                        print("DIAGNOSTIC",len(group),"exact tests",flush=True)
                        code=run_stage(diagnostic_rust.command(group),log,env)
                        require(code==0,f"batch exit {code}, see {log}")
                        diagnostic_rust.validate(group,log.read_text(errors="replace"))
                    else:
                        source=out/(group[0].replace(":","_")+".log")
                        require(results[group[0]]["log"]==sha(source),"changed diagnostic log")
                        shutil.copyfile(source,log)
                        code=0
                elif cache and stage=="capture":
                    code=cache.capture(out,cases,pair,"en" if "OWNER" in cases else "ru",
                                       cmd,log,env,run_stage)
                else:
                    if stage == "clippy" and any("workspace" in p["stages"] for p in plans.values()):
                        # Fail before rebuilding Qt. The workspace gate still runs all checks.
                        early = out / "early-source.log"
                        if run_stage(PY + ["scripts/check-test-suite.py", "--early"], early, env):
                            raise ValueError(f"source checks failed before clippy, see {early}")
                    code=run_stage(cmd,log,env)
                require(code==0,f"{stage}: exit {code}, see {log}")
                if stage=="build":
                    pair=binaries(binary)
                    build=pair[0]
                    require(all(pair),"missing application or CLI")
                    if cache:
                        key=cache.key(stage,pair)
                if stage.startswith("script:"):
                    output=log.read_text(errors="replace")
                    audit_script(stage,output)
                    if stage=="script:desktop-progress":
                        audit_background_delivery(plans,output)
                if stage=="workspace":
                    text=log.read_text(errors="replace")
                    exact_lines(text,["PASS test suite audit"])
                    require(re.search(r"^INFO workspace passed=[1-9]\d* skipped=\d+ failed=0$",text,re.M),
                            "workspace: missing nonempty test count")
                if stage.startswith("rust:"):
                    exact_lines(log.read_text(errors="replace"),["test "+test+" ... ok"])
                if stage=="capture":
                    run=read(out/"visual/run.json")
                    require(run["binary"]==build and run["cases"]==dict.fromkeys(cases,0),"wrong build or scenario coverage")
                if stage=="audit":
                    audit=read(out/"visual/audit.json")
                    require(audit["frames"] and not audit["failures"],"incomplete visual audit")
                if stage=="product":
                    policy=read(out/"visual/policy.json")
                    require(policy["status"]=="PASS" and policy["mode"]==selected,"visual policy mismatch")
            results[stage]=dict(exit=0,status="PASS",log=sha(log))
            if key:
                results[stage].update(cacheKey=key,reused=bool(hit))
                if not hit:
                    cache.pending.append((key,log))
        except (ValueError,OSError,subprocess.TimeoutExpired,KeyError) as error:
            print("FAIL",error,file=sys.stderr)
            results[stage]=dict(status="FAIL",error=str(error))
            save(out/"steps.json",results)
            if stage not in contract.SCENES:
                break
        save(out/"steps.json",results)
    require(all(v["status"]=="PASS" for v in results.values()),f"acceptance failed: {out}")
    require(build and binaries(binary)==pair,"binary changed during acceptance")
    return dict(binary=build,cli=pair[1],steps=results,frames=frames,
                environment=context)


def describe(ids,base,strict):
    current=work.Snapshot()
    paths=contract.changes(current,base,ROOT)
    plans={}
    identities={}
    for key in ids:
        require(work.ID.fullmatch(key) and key in current.rows,f"unknown requirement {key}")
        row=current.rows[key]
        path=f"{work.MATRIX}/{key}.json"
        data=current.load(path) if (ROOT/path).exists() else {"criteria":[]}
        if strict:
            require(row["status"]=="met",f"{key}: prepare a proposed met in the working tree or use --plan")
            work.validate(key,row,data,current.anchor(key))
        plans[key]=contract.plan(key,data,paths,strict)
        if strict:
            identities[key]=contract.identity(current,key,ROOT)
    return dict(plans=plans,identities=identities,base=base.ref)


def publish(out,record):
    before=describe(record["plans"],work.Snapshot(record["base"]),True)
    require(all(before[k]==record[k] for k in before),"source, plan or registry changed during acceptance")
    require(set(record["steps"])==set(stages_for(before["plans"])),"incorrect run stage set")
    for stage,step in record["steps"].items():
        require(sha(out/(stage.replace(":","_")+".log"))==step["log"],f"changed log: {stage}")
    if record["frames"]:
        require(record["frames"]==read(out/"frames.log"),"frame selection changed after capture")
        notes=read(out/"review.json")
        observations=set()
        for case,f in record["frames"].items():
            note=notes[case]
            path=Path(note["path"])
            require(not path.is_absolute() and ".." not in path.parts and path.parts[:2]==(case,"frames")
                    and path.suffix==".png","review only PNGs from this scenario")
            if case in ("OWNER","PARTIAL_USAGE","FILE_MANAGER","FILE_MANAGER_NARROW"):
                require(note["path"]==f["path"],"must review the required scenario frame")
            png=out/"visual"/path
            require(png.resolve()==png.absolute() and png.with_suffix(".json").is_file()
                    and sha(png)==note["png"],f"missing or changed frame {case}")
            require(work.filled(note["observation"]) and len(note["observation"].strip())>=20,
                    f"inspect {case} and document what was visible")
            if case in PARTS:
                require(any(r["part"]==PARTS[case] and r["opacity"]>=.98
                            and min(r["visible"][2:])>0 for r in read(png.with_suffix(".json"))),
                        f"wrong visible component for {case}")
            label=" ".join(note["observation"].casefold().split())
            require(label not in observations,f"duplicated observation for {case}")
            observations.add(label)
            f.update(path=str(path),png=note["png"],observation=note["observation"])
    payloads={}
    for key,plan in record["plans"].items():
        receipt=dict(record["identities"][key],status="PASS",mode=record["mode"],base=record["base"],
                     binary=record["binary"],cli=record["cli"],environment=record["environment"],
                     steps={s:record["steps"][s] for s in plan["stages"]},
                     frames={c:record["frames"][c] for c in plan["cases"]})
        contract.validate(receipt,record["identities"][key],plan)
        payloads[key]=receipt
    folder=ROOT/contract.RECEIPTS
    folder.mkdir(parents=True,exist_ok=True)
    require(folder.resolve()==folder,"symlinked receipt directory")
    for key,value in payloads.items():
        dest=folder/(key+".json")
        with tempfile.NamedTemporaryFile(dir=folder,delete=False) as tmp:
            tmp.write((json.dumps(value,ensure_ascii=False,indent=2)+"\n").encode())
        Path(tmp.name).replace(dest)
        print("PASS",dest.relative_to(ROOT))


def save_cache(cache):
    try:
        cache.commit()
    except (OSError,ValueError) as error:
        print("Cache not saved:",error,file=sys.stderr)


def partition(current,base,ids,selected,allow_history=False):
    pending=[]
    paths=contract.changes(current,base,ROOT)
    binary=Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve()/"debug/hics-fm-app"
    actual=binaries(binary)
    tmp=Path(os.getenv("TMPDIR","/var/tmp")).resolve()
    context=cachelib.environment(run_environment(tmp,selected),tmp)
    for key in ids:
        require(work.ID.fullmatch(key) and key in current.rows,f"unknown requirement {key}")
        try:
            matrix=current.load(f"{work.MATRIX}/{key}.json")
            work.validate(key,current.rows[key],matrix,current.anchor(key))
            plan=contract.plan(key,matrix,paths)
            if allow_history and contract.archived(current,key,ROOT):
                continue
            proof=contract.check_receipt(current,key,ROOT,plan)
            require(proof["mode"]==selected and [proof["binary"],proof.get("cli")]==actual,"mode or binary changed")
            require(proof.get("environment")==context,"execution environment changed")
            if "revisions" in plan["stages"]:
                require(proof["base"]==base.ref,"revision comparison changed")
            print("REUSE receipt",key, " ".join(plan["stages"]))
        except (ValueError,TypeError,KeyError,OSError,AttributeError) as error:
            print("PENDING",key,error)
            pending.append(key)
    return pending


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--batch-rust",action="store_true",help="group exact Rust tests in diagnostics only")
    parser.add_argument("--fresh",action="store_true",help="bypass receipts and stage cache")
    parser.add_argument("--cache-dir",type=Path,help="private disk cache outside sources")
    parser.add_argument("--base",default="HEAD")
    parser.add_argument("--requirements",nargs="+")
    parser.add_argument("--plan",action="store_true")
    parser.add_argument("--ci",action="store_true")
    parser.add_argument("--finish",type=Path)
    parser.add_argument("--output",type=Path)
    parser.add_argument("--verify",action="store_true",help="verify registered claims, do not build")
    parser.add_argument("--staged",action="store_true",help="with --verify, use only the index")
    parser.add_argument("--mode",choices=("development","review","release"),type=str.lower)
    args=parser.parse_args()
    if args.verify:
        require(not (args.finish or args.ci or args.plan or args.requirements or args.output),
                "--verify accepts only --base and --staged")
        work.check(work.Snapshot("" if args.staged else None),work.Snapshot(work.revision(args.base)))
        return
    require(not args.staged,"use --verify --staged")
    from policy import mode
    selected=mode(args.mode)
    if args.finish:
        require(not (args.ci or args.plan or args.requirements),"--finish takes only a run directory")
        record=read(args.finish/"result.json")
        require(record["mode"]==selected,"finish with the original mode")
        publish(args.finish,record)
        history=guard.History(work.git("rev-parse","--absolute-git-dir").strip())
        previous=next((r for r in reversed(history.events()) if r.get("kind")=="review"
                       and r.get("out")==str(args.finish.resolve())),None)
        if previous:
            history.events(dict(kind="finished",key=previous["key"],out=previous["out"]))
            guard.automatic(history,previous["key"],"finished",record["plans"],record["steps"],args.finish)
        return
    base=work.Snapshot(work.revision(args.base))
    current=work.Snapshot()
    ids=args.requirements or contract.required_ids(current,base)
    if args.ci:
        require(not args.requirements and not args.plan,"CI requires all claims")
        work.check(current,base)
    if not ids:
        print("No new or revised met claims")
        return
    requested=sorted(set(ids))
    ids=requested
    diagnostic=any(current.rows.get(k,{}).get("status")!="met" for k in ids)
    require(not args.batch_rust or (diagnostic and not args.ci),
            "--batch-rust is for diagnostics only")
    incremental=not diagnostic and not args.fresh and selected=="development"
    track=selected=="development" and not args.ci and not args.fresh
    if track:
        candidates=[k for k in ids if current.rows.get(k,{}).get("status")=="met"]
        if candidates:
            ids=sorted((set(ids)-set(candidates)) | set(partition(current,base,candidates,selected,allow_history=not args.requirements)))
        if not ids:
            print("All requested receipts verified",len(requested),"(ARCHIVED is history only)")
            if not args.plan:
                guard.History(work.git("rev-parse","--absolute-git-dir").strip()).events(
                    dict(kind="reuse",requested=requested,pending=[]))
            return
    strict=not args.plan and not diagnostic
    info=describe(ids,base,strict)
    if diagnostic:
        print("DIAGNOSTIC only: partial/unassessed in group; no receipts or registry edits")
    print(json.dumps(info["plans"],indent=2),flush=True)
    if args.plan:
        return
    history=guard.History(work.git("rev-parse","--absolute-git-dir").strip())
    def attempt_key():
        binary=Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve()/"debug/hics-fm-app"
        rows=[current.rows[k] for k in ids]
        matrices=[current.load(f"{work.MATRIX}/{k}.json") if (ROOT/work.MATRIX/(k+".json")).is_file() else None for k in ids]
        return guard.digest([info,rows,matrices,selected,binaries(binary),contract.inputs(current,ROOT),
                            cachelib.environment(run_environment(tmp,selected),tmp)])
    tmp=Path(os.getenv("TMPDIR","/var/tmp")).resolve()
    if track and not args.plan:
        history.before(attempt_key())
    if args.requirements and not args.ci:
        others=set(contract.required_ids(current,base))-set(requested)
        if others:
            print("TARGETED only; include remaining claims in final batch:",*sorted(others))
    out=args.output.resolve() if args.output else Path(tempfile.mkdtemp(dir=tmp,prefix="acceptance-"))
    if args.output:
        require(not out.is_relative_to(ROOT),"keep artifacts outside the source tree")
        out.mkdir(parents=True,exist_ok=False)
    require(not out.is_relative_to(ROOT),"keep artifacts outside the source tree")
    fs=subprocess.check_output(["findmnt","-no","FSTYPE","-T",out],text=True).strip()
    require(fs not in ("tmpfs","ramfs") and shutil.disk_usage(out).free>=4*1024**3,"disk-backed storage and 4 GiB headroom required")
    print("Artifacts:",out,flush=True)
    save(out/"plan.json",info)
    contract.inputs(current,ROOT)
    cache=None
    if incremental and (not args.ci or args.cache_dir):
        default=Path(work.git("rev-parse","--absolute-git-dir").strip())/"acceptance-cache"
        folder=(args.cache_dir or default).resolve()
        require(not folder.is_relative_to(ROOT),"cache must be outside source tree")
        folder.mkdir(parents=True,exist_ok=True,mode=0o700)
        require(subprocess.check_output(["findmnt","-no","FSTYPE","-T",folder],text=True).strip()
                not in ("tmpfs","ramfs"),"cache requires disk storage")
        cache=cachelib.Cache(folder,contract.inputs(current,ROOT),None,"ci" if args.ci else "local")
    try:
        result=execute(out,info["plans"],selected,base.ref,cache,batch_rust=args.batch_rust)
    except (ValueError,OSError,subprocess.SubprocessError):
        # Keep independent successes on a later failure. Never cache a failed
        # visual batch: a new capture must be possible on the next attempt.
        if cache and contract.inputs(current,ROOT)==contract.inputs(work.Snapshot(),ROOT):
            cache.pending=[(k,p) for k,p in cache.pending if p.is_file()]
            save_cache(cache)
        if track and (out/"steps.json").exists():
            history.report(attempt_key(),out,"fail",requested,ids)
        raise
    require(describe(ids,base,strict)==info and contract.inputs(current,ROOT)==contract.inputs(work.Snapshot(),ROOT),"input changed during acceptance")
    if cache:
        save_cache(cache)
    record=dict(info,**result,mode=selected)
    if diagnostic:
        history.report(attempt_key() if track else None,out,"diagnostic",requested,ids)
        save(out/"diagnostic.json",record)
        print("DIAGNOSTIC complete; no receipt issued")
        return
    save(out/"result.json",record)
    if args.ci:
        history.report(None,out,"ci",requested,ids)
        print("PASS independent CI replay")
    elif result["frames"]:
        save(out/"review.json",result["frames"])
        history.report(attempt_key(),out,"review",requested,ids)
        print(f"REVIEW REQUIRED: inspect {out}/visual/index.html and fill review.json; then --finish {out}")
        return 2
    else:
        publish(out,record)
        history.report(attempt_key(),out,"pass",requested,ids)


if __name__=="__main__":
    try:
        sys.exit(main())
    except (ValueError,TypeError,OSError,KeyError,subprocess.SubprocessError) as exc:
        sys.exit(f"acceptance: {exc}")
