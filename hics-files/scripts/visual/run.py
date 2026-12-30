"""Instrument existing isolated product probes without touching the application build."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
CASES = {s: [s] for s in """VIEWS TREE COLUMNS GALLERY VIEW_MENU SPLIT HEADER FILTER
SELECTION_CONTEXT QUICKVIEW PROPERTIES PERMISSIONS MKDIR RENAME MOVE PICKER TRASH MIME
PATTERN PALETTE KEYS FOCUS MODALFOCUS ACTIVATE RESTORE""".split()}
CASES.update(QUICKVIEW_OVERSIZED=["QUICKVIEW","OVERSIZED"], QUICKVIEW_RESTRICTED=["QUICKVIEW","RESTRICTED","NARROW"])
CASES.update(CRASH_REPORTS=[])
CASES.update(THEME_FOCUS=["ROW_FOCUS", "THEME_FOCUS"], NAV=["NAV"], INPUT=["INPUT"])
CASES.update(ARCHIVE_FOLDER=["ARCHIVE_FOLDER"], TYPEAHEAD=["TYPEAHEAD"])
DROP_CASES = {f"DROP_{name}": str(i) for i, name in enumerate(
    ("COPY", "MOVE", "LINK", "CUT", "PATH", "PLACE", "FALLBACK", "READONLY", "BUSY", "GNOME"), 1)}
CASES.update({name: [] for name in DROP_CASES})
NAV_CASES = {key: str(i) for i, key in enumerate(
    ("SPRING_DROP", "SPRING_ESCAPE", "TAB_COMMANDS", "TAB_DRAG", "TAB_JUMPS", "SPRING_DEFAULT"), 1)}
CASES.update({name: ["NAVIGATION"] for name in NAV_CASES})
CASES.update(CONFLICT_DECISIONS=["COPY_JOB","COPY_RENAME"])
CASES.update(HARDLINK=["HARDLINK"], LINK_DIRECTORY=["HARDLINK","LINK_DIRECTORY"], LINK_VOLUME=["HARDLINK","LINK_VOLUME"])
CASES.update(RECENT=[], PARTIAL_USAGE=["PROPERTIES","PARTIAL_USAGE"],QUICKVIEW_NARROW=["QUICKVIEW","NARROW"], KEYBOARD=["KEYBOARD"], KEYBOARD_NARROW=["KEYBOARD","NARROW"], DISPLAY_LIGHT=["SORT"], DISPLAY_DARK=["SORT"], PASTE_CONFLICT=[], MENU_CONTEXT=[], HOVER_ACTIONS=[], HOVER_PREVIEW=[], FILE_MANAGER=[], FILE_MANAGER_NARROW=["NARROW"], NO_BUS=["VIEWS"], HANDLER_FALLBACK=["ACTIVATE","NARROW"], HANDLER_ACTION=["ACTIVATE"], HANDLER_NATIVE=["ACTIVATE"], HANDLER_PREVIEW=["ACTIVATE"], HANDLERS=["ACTIVATE"], EXTENSIONS=["PROPERTIES"], OWNER=["COPY_JOB","COPY_REPORT","COPY_OWNER"], NARROW=["NAV", "NARROW"], COPY=["COPY_JOB"], REPORT=["COPY_JOB", "COPY_RENAME",
             "COPY_REPORT", "REPORT_PAGES"], RECOVERY=["RECOVERY_NAV"], ACL=["PROPERTIES", "ACL", "ACL_EDIT"],
             DEFAULT=["PROPERTIES", "ACL", "ACL_DEFAULT"], BATCH=[], BRANCH=[], SEARCH=[], LIMIT=[], DENIED=[], STORAGE=[], PREFERENCES=[], PLACES=[], CREATE=[], TREE_DIALOGS=[], FOLDERS=[], EMPTY=[])


def check_context_structure():
    """Check all declared commands, including branches absent from a single frame."""
    import re
    src = (SCRIPTS.parent / "qml/Hics/Files/FileView.qml").read_text()
    groups = []
    for menu in ("contextMenu", "treeContext", "backgroundContext", "hoverActions"):
        part = src.split("id: " + menu + "\n", 1)[1].split("\n    }", 1)[0]
        rows = []
        for block in re.finditer(r'^        HicsMenu(?:Item)? \{(.*?)^        \}', part, re.M | re.S):
            keys = re.findall(r'^            actionId: "([^"]+)"', block[1], re.M)
            if len(keys) != 1:
                raise ValueError(f"{menu}: expected one top-level command per row")
            rows.append(keys[0])
        if len(rows) != len(re.findall(r'^        HicsMenu(?:Item)? \{', part, re.M)):
            raise ValueError(f"{menu}: unparsed context row")
        ids = re.findall(r'actionId: "([^"]+)"', part)
        if not 0 < len(rows) <= 14 or len(set(ids)) != len(ids) or len(ids) != part.count("HicsMenuItem {") + part.count("HicsMenu {"):
            raise ValueError(f"{menu}: invalid context command identities or size: {ids}")
        if menu in ("contextMenu", "treeContext"):
            groups.append([key for key in rows if key not in ("quickView", "pasteInto")])
    if groups[0] != groups[1]:
        raise ValueError(f"Different shared context command order: {groups}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--weston-prefix", type=Path)
    parser.add_argument("--locale", choices=["ru", "en"], default="ru")
    parser.add_argument("--private-fixtures", action="store_true")
    parser.add_argument("--cases", nargs="+", choices=list(CASES), default=[k for k in CASES if k not in ("EMPTY","OWNER")])
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    fs = subprocess.check_output(["findmnt", "-n", "-T", out, "-o", "FSTYPE"], text=True).strip()
    if fs in ("tmpfs", "ramfs"):
        parser.error("disk-backed output required")
    source = args.binary.resolve(strict=True)
    if shutil.disk_usage(out).free < source.stat().st_size + 2 * 1024**3:
        raise SystemExit("insufficient free disk space")
    app = out / "hics-fm-app"
    subprocess.run(["cp", "--reflink=auto", "--", source, app], check=True)
    with app.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    plugins = out / "plugin"
    plugins.mkdir()
    subprocess.run(["bash", HERE / "build.sh", plugins], check=True)
    cli = app.with_name("hics-fm-cli")
    if source.with_name(cli.name).exists():
        subprocess.run(["cp", "--reflink=auto", "--", source.with_name(cli.name), cli], check=True)
        (plugins / cli.name).symlink_to(cli)
    # The release app resolves its preview workers next to current_exe.
    workers = []
    if any("QUICKVIEW" in CASES[name] for name in args.cases):
        for name in ("hics-fm-preview", "hics-fm-media"):
            worker = source.with_name(name)
            if worker.is_file():
                workers.append(Path(shutil.copy2(worker, out)))
    from direction import sources
    status = {}
    manifest = dict(binary=digest, locale=args.locale, cases=status, qml=sources())
    for name in args.cases:
        if shutil.disk_usage(out).free < 2 * 1024**3:
            raise SystemExit("insufficient free disk space")
        case = out / name
        frames = case / "frames"
        frames.mkdir(parents=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith("HICS_FM_")}
        env.update(TMPDIR=str(out), HICS_VISUAL_DIR=str(frames), HICS_VISUAL_APP=str(app),
                   HICS_FM_UI_LANGUAGE=args.locale)
        env.update({"HICS_FM_SMOKE_"+flag: "1" for flag in CASES[name]})
        if name in ("HARDLINK","LINK_DIRECTORY","LINK_VOLUME"):
            env["HICS_FM_REDUCED_MOTION"] = "1"
        if name == "CONFLICT_DECISIONS":
            env.update(HICS_FM_TEST_CONFLICTS="1", HICS_FM_CONFLICT_IMAGES="1", HICS_FM_REDUCED_MOTION="1")
        if name == "LINK_VOLUME":
            env["HICS_FM_TEST_SECOND_FS"] = os.environ["HICS_FM_TEST_SECOND_FS"]
        if name == "ARCHIVE_FOLDER":
            env["HICS_FM_TEST_ARCHIVE_FOLDER"] = "1"
        if name.startswith("DISPLAY_"):
            env["HICS_FM_TEST_DISPLAY"] = name.split("_")[1].lower()
        if name == "HANDLER_FALLBACK":
            env["HICS_FM_TEST_FALLBACK"]="1"
        if name in NAV_CASES:
            env["HICS_FM_TEST_NAVIGATION"] = NAV_CASES[name]
        if name in DROP_CASES:
            env.update(HICS_FM_TEST_DROP=DROP_CASES[name], HICS_FM_REDUCED_MOTION="1")
        if name == "MENU_CONTEXT":
            check_context_structure()
        if name in ("MENU_CONTEXT", "PASTE_CONFLICT"):
            env.update(HICS_FM_TEST_MENU="2" if name == "PASTE_CONFLICT" else "1", HICS_FM_REDUCED_MOTION="1")
        if name in ("HOVER_ACTIONS", "HOVER_PREVIEW"):
            env.update(HICS_FM_TEST_HOVER="2" if name == "HOVER_PREVIEW" else "1", HICS_FM_REDUCED_MOTION="1")
        if name in ("FILE_MANAGER", "FILE_MANAGER_NARROW", "NO_BUS"):
            env.update(HICS_FM_TEST_MANAGER="1" if name.startswith("FILE_MANAGER") else "0", HICS_FM_REDUCED_MOTION="1")
        if name in ("HANDLER_ACTION","HANDLER_NATIVE","HANDLER_PREVIEW"):
            env["HICS_FM_TEST_ROUTE"]=name.split("_")[1]
        if name == "HANDLERS" or name.startswith("HANDLER_"):
            env.update(HICS_FM_TEST_HANDLERS="1", HICS_FM_REDUCED_MOTION="1")
        if name == "EXTENSIONS":
            env.update(HICS_FM_TEST_ACTIONS="1", HICS_FM_REDUCED_MOTION="1")
        probe = "gui-smoke.py"
        extra = ["--output", case / "final.png", "--cli-binary", cli]
        if name in ("COPY", "REPORT", "CONFLICT_DECISIONS"):
            extra.extend(["--copy-reflink", "false"])
        if name == "RECOVERY":
            extra.extend(["--journal-fixture", "pending"])
        if name == "TREE_DIALOGS":
            probe = "tree-destructive-smoke.py"
            extra = ["--output", case / "tree", "--language", args.locale, "--reduced"]
        elif name == "PLACES":
            probe = "places-bookmarks-smoke.py"
            extra = ["--output", case / "places", "--language", args.locale, "--reduced"]
        elif name == "CREATE":
            probe = "create-file-smoke.py"
            extra = ["--output", case / "create", "--locale", args.locale, "--case", "keyboard"]
        elif name == "CRASH_REPORTS":
            probe = "../qa/privacy/viewer.py"
            extra = ["--output",case / "reports","--locale",args.locale]
        elif name == "PREFERENCES":
            probe = "preferences-smoke.py"
            extra = ["--output", case / "prefs", "--language", args.locale]
        elif not CASES[name] and name not in DROP_CASES and name not in ("PASTE_CONFLICT", "MENU_CONTEXT", "FILE_MANAGER", "HOVER_ACTIONS", "HOVER_PREVIEW"):
            probe = "batch-rename-smoke.py"
            extra = ["--output", case / "batch", "--locale", args.locale]
            if name != "BATCH":
                extra.extend(["--flow", name.lower()])
        if name == "EMPTY" and args.weston_prefix:
            extra.extend(["--weston-prefix", args.weston_prefix])
        with (case / "probe.log").open("w") as log:
            try:
                # Geometry capture serialises the entire visual tree and PNGs on
                # the GUI thread. Enforce the deadline on the identical binary
                # without instrumentation, then collect the independent frames.
                if name in ("MENU_CONTEXT", "PASTE_CONFLICT"):
                    timed = {k:v for k,v in env.items() if not k.startswith("HICS_VISUAL_")}
                    timed["HICS_FM_SMOKE_VERBOSE"] = "1"
                    timing = subprocess.run([sys.executable, "-B", SCRIPTS / probe, "--binary",
                                             app, "--output", case / "timed.png"], stdout=log,
                                            stderr=subprocess.STDOUT, env=timed, timeout=110).returncode
                else:
                    timing = 0
                command = [sys.executable, "-B", SCRIPTS / probe, "--binary", plugins / "app", *extra]
                if args.private_fixtures:
                    alias = Path("/var/tmp/dpfm/tmp")
                    if not alias.is_dir() or alias.resolve() != alias:
                        parser.error("invalid private fixture mount point")
                    if name == "ACL":
                        # A single-uid namespace cannot set an ACL for nobody.
                        # Only the ephemeral home uses the native fixture path.
                        env["TMPDIR"] = str(alias)
                    else:
                        def mapped(arg):
                            path = Path(arg)
                            return alias / path.relative_to(out) if path.is_relative_to(out) else arg
                        command = ["bwrap", "--die-with-parent", "--bind", "/", "/", "--dev-bind",
                                   "/dev", "/dev", "--proc", "/proc", "--bind", out, alias,
                                   "--setenv", "TMPDIR", alias, "--", *map(mapped, command)]
                code = timing or subprocess.run(command, stdout=log,
                                      stderr=subprocess.STDOUT, env=env, timeout=300 if name=="PREFERENCES" else 110).returncode
            except subprocess.TimeoutExpired:
                code = 124
        status[name] = code or (0 if any(frames.glob("*.json")) else 125)
        print(name, status[name], flush=True)
        (out / "run.json").write_text(json.dumps(manifest, indent=2))
    with app.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != digest:
            raise SystemExit("binary changed during capture")
    if manifest["qml"] != sources():
        raise SystemExit("QML changed during capture")
    app.unlink()
    cli.unlink(missing_ok=True)
    for worker in workers:
        worker.unlink()
    return int(any(status.values()))


if __name__ == "__main__":
    sys.exit(main())
