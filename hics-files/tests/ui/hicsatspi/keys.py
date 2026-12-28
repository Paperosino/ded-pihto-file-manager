"""Independent state oracles for the live virtual-rows keyboard fixture (§9.2).

The caller additionally verifies the input trace, including confirmation in K-06.
A sixth-row entry in K-02 must fail even when the subsequent Alt+Up in K-03
correctly restores focus on that same row.
"""
import json
import re


HOME = ["folder"] + [f"file{i:03}.txt" for i in range(120)]
FOLDER = [f"dir{i}" for i in range(6)] + ["inside.txt"]
PARTS = {f"part{i}": f"payload {i}".encode().hex() for i in range(3)}
TRASH = {**PARTS, "part3": b"payload 3".hex()}
EXPECTED = {
    "K-02": dict(ordinal=5, chosen="dir4", breadcrumb="dir4",
                 opened="Contents of folder dir4", children=["proof.txt"]),
    "K-03": dict(parent="Contents of folder folder", current="dir4", focused=True),
    "K-04": dict(entered=True, destination="Contents of folder folder", rows=FOLDER),
    "K-05": dict(old_exists=False, current="renamed", focused=True,
                 contents={"proof.txt": b"proof".hex()}),
    "K-06": dict(intact=["before Escape", "after Escape", "before Enter"],
                 confirmed=True, restore="Restore from Trash", selected=list(TRASH), source={}, rows=0,
                 trashed=TRASH, metadata=[name + ".trashinfo" for name in TRASH]),
    "K-07": dict(restored=TRASH, rows=4, same_identity=True, trash={}, metadata=[]),
    "K-08": dict(publication="Copied 3 items to the clipboard", selected=list(PARTS), source=PARTS, target=PARTS, closed=True),
    "K-09": dict(before=HOME, filtered=["file117.txt"], restored=HOME, rows=121, filter_open=False),
    "K-10": dict(sessions=[None, [1, 2], [0, 2], [1, 2], None], final_rows=121),
    "K-13": dict(command="Copy", target={"part0": PARTS["part0"]}),
    "K-14": dict(visibility=[False, True, True, False, False], persisted=[True, False]),
    "K-15": dict(focus=["dir0", "part0", "dir0", "inside.txt"], previous_child_visible=False),
}


def validate(case, observed):
    if not isinstance(case, str) or case not in EXPECTED or type(observed) is not dict:
        raise ValueError(f"{case}: unknown scenario or invalid observations")
    actual = observed.copy()
    if case in ("K-09", "K-10"):
        focused = actual.pop("focused", None)
        groups = [focused] if case == "K-09" else focused
        expected_groups = [HOME] if case == "K-09" else [HOME, FOLDER, HOME]
        if type(groups) is not list or len(groups) != len(expected_groups):
            raise ValueError(f"{case}: missing focus transitions")
        for names, allowed in zip(groups, expected_groups):
            if type(names) is not list or len(names) != 1 or names[0] not in allowed:
                raise ValueError(f"{case}: focus outside active listing: {names!r}")
    if case == "K-08":
        phases = actual.pop("phases", None)
        if type(phases) is not list or not all(type(text) is str for text in phases):
            raise ValueError("K-08: missing AT-SPI phase trace")
        if not any(text == "Copying…" or re.fullmatch(
                r"Processed [0-2] of 3 · Copied [0-2] · Errors 0 · Warnings 0 · .+", text)
                   for text in phases):
            raise ValueError("K-08: no ongoing copy observed before automatic close")
    expected = EXPECTED[case]
    if actual.keys() != expected.keys():
        raise ValueError(f"{case}: expected fields {sorted(expected)}")
    for field, value in expected.items():
        # JSON encoding distinguishes bools from integers, including in arrays.
        if json.dumps(actual[field], sort_keys=True) != json.dumps(value, sort_keys=True):
            raise ValueError(f"{case}: unexpected {field}={actual[field]!r}")
