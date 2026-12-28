#!/usr/bin/env python3
"""Validate a complete AT-SPI2 run for REQ-TEST-082, §9.2. See km.md."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import sys


# Ordered input trace and observations for the deterministic fixture in km.md.
# Fields describe external state, not the reporter's verdict on each assertion.
ITEMS = ["a.txt", "b.txt", "c.txt"]
CASES = {
    "K-01": ("launch", dict(role="table", focused=True, accessible_name="home")),
    "K-02": ("Down Down Down Down Down Return", dict(directory="/home/fifth", breadcrumb="fifth")),
    "K-03": ("Alt+Up", dict(directory="/home", current="fifth")),
    "K-04": ("Ctrl+L type:/target Return", dict(directory="/target")),
    "K-05": ("F2 type:new.txt Return", dict(files=["new.txt"], focused="new.txt")),
    "K-06": ("Ctrl+A Delete Return", dict(initial=ITEMS, trash=ITEMS, files=[])),
    "K-07": ("Ctrl+A Delete Return Ctrl+Z", dict(deleted=ITEMS, trash=[], files=ITEMS)),
    "K-08": ("Shift+Down Shift+Down Shift+Down Ctrl+C Ctrl+L type:/target Return Ctrl+V",
             dict(selected=ITEMS, source=ITEMS, target=ITEMS, progress=[True, False])),
    "K-09": ("Ctrl+F type:b Esc", dict(rows=[ITEMS, ["b.txt"], ITEMS], selection=[["b.txt"], ["b.txt"]])),
    "K-10": ("Ctrl+T Ctrl+Tab Ctrl+W", dict(tab_counts=[1, 2, 2, 1], active=["A", "B", "A", "B"])),
    "K-11": ("F9 Tab Esc", dict(focus=["table", "sidebar", "table"])),
    "K-12": ("Space", dict(mode="preview", directory="fifth", selected_contents=ITEMS)),
    "K-13": ("Ctrl+Shift+P type:copy Return", dict(command="copy", clipboard=["a.txt"])),
    "K-14": ("Ctrl+H Ctrl+Shift+H", dict(hidden_visible=[True, False, True], after_restart=True)),
    "K-15": ("Right Left", dict(columns=[1, 2, 1], focused_column=[0, 1, 0])),
    "M-01": ("double-click:fifth", dict(directory="/home/fifth")),
    "M-02": ("click:a.txt Ctrl+click:c.txt", dict(selected=["a.txt", "c.txt"])),
    "M-03": ("click:a.txt Shift+click:c.txt", dict(selected=ITEMS)),
    "M-04": ("click:name-header", dict(rows=[ITEMS, ITEMS[::-1]], arrow="descending")),
    "M-05": ("drag:a.txt:sidebar-target", dict(source=[], target=["a.txt"], progress=[True, False],
                                              undo="move:a.txt:/target")),
    "M-06": ("drag:a.txt:other-window", dict(protocol="wl_data_device", received=["a.txt"])),
    "M-07": ("right-click:a.txt click:properties Esc", dict(name="a.txt", size_bytes=3, dialog=[True, False])),
    "M-08": ("right-click:a.txt click:rename Esc", dict(inline_editor=[True, False], files=["a.txt"])),
    "M-09": ("resize:wider", dict(clipped_cells=0)),
    "M-10": ("wheel:bottom", dict(row_count=10000, last_visible=10000, blank_rows=0,
                                 last_thumbnail_loaded=True)),
    "M-11": ("click:parent-crumb", dict(directory="/home")),
    "M-12": ("click:new-tab", dict(tab_counts=[1, 2])),
    "M-13": ("double-click:name-divider", dict(clipped_cells=0)),
    "M-14": ("click:details-checkbox:a.txt", dict(selected=["a.txt"], count=1)),
    "M-15": ("drag:panel-divider", {}),
}
WIDTHS = {
    "M-09": {"width_before", "width_after"},
    "M-13": {"width_before", "width_after", "content_width"},
    "M-15": {"width_before", "width_after", "width_reopened"},
}
IDS = {f"{suite}-{n:02}" for suite in "KM" for n in range(1, 16)}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def compare(actual, expected):
    # JSON equality with strict types (Python considers 1 == True).
    if type(actual) is not dict or actual.keys() != expected.keys():
        raise ValueError(f"expected exactly {sorted(expected)}")
    for field, value in expected.items():
        if json.dumps(actual[field]) != json.dumps(value):
            raise ValueError(f"unexpected {field}")


def check(path, case, run_id, digest):
    if path.is_symlink() or not path.is_file() or path.stat().st_nlink != 1:
        raise ValueError("expected an independent regular file")
    data = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if type(data) is not dict or type(data.get("observed")) is not dict:
        raise ValueError("missing observations")
    observed = data.pop("observed")
    inputs, expected = CASES[case]
    compare(data, dict(case=case, run_id=run_id, app_sha256=digest, backend="AT-SPI2",
                       status="PASS", events=inputs.split()))
    widths = {}
    for key in WIDTHS.get(case, ()):
        value = observed.pop(key, None)
        if type(value) is not int or value <= 0:
            raise ValueError(f"invalid {key}")
        widths[key] = value
    compare(observed, expected)
    if widths:
        before, after = widths["width_before"], widths["width_after"]
        if before == after or (case == "M-09" and after < before):
            raise ValueError("column or panel did not resize as expected")
        if case == "M-13" and after != widths["content_width"]:
            raise ValueError("column does not fit content")
        if case == "M-15" and after != widths["width_reopened"]:
            raise ValueError("panel width was not restored")


def validate(directory, run_id, app):
    if CASES.keys() != IDS:
        raise ValueError("incomplete §9.2 contract")
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}", run_id):
        raise ValueError("invalid run ID")
    if app.name != "hics-fm-app" or not app.is_file() or not os.access(app, os.X_OK) or not app.stat().st_size:
        raise ValueError("expected executable hics-fm-app")
    if directory.is_symlink():
        raise ValueError("results directory must not be a symlink")
    actual = {p.name for p in directory.iterdir()}
    expected = {f"{case}.json" for case in IDS}
    if actual != expected:
        raise ValueError(f"missing={sorted(expected - actual)} unexpected={sorted(actual - expected)}")
    with app.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    for case in sorted(IDS):
        try:
            check(directory / f"{case}.json", case, run_id, digest)
        except (ValueError, OSError, RecursionError) as error:
            raise ValueError(f"{case}: {error}") from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--app", type=Path, required=True)
    args = parser.parse_args()
    try:
        validate(args.directory, args.run_id, args.app)
    except (ValueError, OSError) as error:
        print(f"FAIL REQ-TEST-082 {error}", file=sys.stderr)
        return 1
    print("PASS REQ-TEST-082 K=15/15 M=15/15 result validation")
    return 0


if __name__ == "__main__":
    sys.exit(main())
