"""Independent checks for the real Wayland fixture, never used to generate observations."""
import re
from urllib.parse import unquote


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def inputs(events):
    # The virtual seat acknowledges every command, including both edges.
    pressed = []
    tokens = []
    for event in events:
        require(type(event) is str and re.fullmatch(r"(?:key|button|move|wheel) [0-9]+ [0-9]+", event),
                "invalid seat command")
        op, first, last = event.split()
        if op in ("key", "button"):
            token = ("b" if op == "button" else "") + first
            require(last in ("0", "1"), "invalid input edge")
            if last == "1":
                require(token not in pressed, "duplicate press")
                if token not in {"29", "42", "56"}:
                    tokens.append("+".join(pressed + [token]))
                pressed.append(token)
            else:
                require(pressed and pressed.pop() == token, "unbalanced release")
        elif op == "wheel":
            require(int(last) > 0, "wrong direction")
            tokens.append("wheel")
        elif "b272" in pressed and tokens[-1] != "drag":
            tokens.append("drag")
    require(not pressed, "unreleased input")
    return " ".join(tokens)


# The traces between consecutive checkpoints include setup and focus recovery.
# Match whole gestures only, requiring the actual modifier state of each click.
GESTURES = {
    "K-01": "", "K-02": "108 108 108 108 108 28", "K-03": "56+103",
    "K-04": "29+38 28", "K-05": "60 28", "K-06": "29+30 111 1 111 15 28", "K-07": "29+44",
    "K-08": "42+108 42+108 42+108 29+46 29+38 28 29+47",
    "K-09": "29+33 1", "K-10": "29+15 29+15 29+17", "K-11": "67 15 1",
    "K-12": "57 1", "K-13": "29+42+25 28", "K-14": "29+35 29+38 28 29+38 28 29+42+35",
    "K-15": "106 102 105", "M-01": "b272 b272", "M-02": "b272 29+b272",
    "M-03": "b272 42+b272", "M-04": "b272 b272", "M-05": "b272 drag",
    "M-06": "b272 drag", "M-07": "b273 b272 1", "M-08": "b273 b272 1", "M-09": "65 66",
    "M-10": "wheel", "M-11": "b272", "M-12": "b272", "M-13": "b272 b272",
    "M-14": "b272 b272", "M-15": "b272 drag",
}


def text(value):
    return value.strip("\u2068\u2069")


def validate(case, events, observed):
    s = inputs(events)
    expected = GESTURES[case]
    require((" " + expected + " ") in (" " + s + " "), f"wrong gesture: {s}")
    if case == "K-06":
        # Setup can precede Ctrl+A. Confirmation must be the final input.
        require((" " + s).endswith(" " + expected), "input after trash confirmation")
    if case == "K-01":
        require(not events, "startup must precede input")
    if case.startswith("K-"):
        require("b" not in s and "wheel" not in s, "pointer input in keyboard case")
    o = observed
    if case in ("K-11", "K-12", "M-07", "M-08"):
        require(o.get("returned") is True, "Escape did not restore list focus")
    if case == "K-01":
        require(o["role"] == "table" and "home" in o["name"] and o["focused"] is True, "startup")
    elif case == "K-11":
        require(o == {"destination": "Recent", "returned": True}, "sidebar focus")
    elif case == "K-12":
        require(s == expected, "expected only Space and Escape")
        require(o.get("listing") in ("Quick view: folder", "Quick view: \u2068folder\u2069")
                and text(o["folder"]) == "folder" and text(o["label"]) == "inside.txt"
                and o.get("contents") == ["inside.txt"],
                "folder preview needs its contents, not a generic label")
    elif case.startswith("K-"):
        from .keys import validate as validate_keys
        validate_keys(case, o)
    elif case == "M-01":
        require("folder" in o["name"] and text(o["child"]) == "inside.txt", "folder not opened")
    elif case in ("M-02", "M-03"):
        require(o["selected"] == ([1, 3] if case == "M-02" else [2, 3, 4, 5]), "wrong selection")
    elif case == "M-04":
        require([[text(name), title] for name, title in o["orders"]] ==
                [["file119.txt", "Sort: name, descending"], ["file000.txt", "Sort: name, ascending"]],
                "sort did not reverse")
    elif case == "M-05":
        seen = o["announcements"]
        require(o["restored"] is True and isinstance(seen, list)
                and seen.index("Paste: 0 of 1") < seen.index("Moved: 1 · Skipped: 0 · Errors: 0 · Warnings: 0 · Pending: 0")
                < seen.index("Changes undone."), "incomplete move/undo")
    elif case == "M-06":
        require(re.fullmatch(r"wl_data_device[#@]\d+", o["device"]) and o["drop"] is True
                and o["received"] == "AT-SPI file", "missing Wayland drop")
    elif case == "M-07":
        require(unquote(o["location"]).endswith("/home/folder/inside.txt") and o["closed"] is True,
                "properties")
    elif case == "M-08":
        require(o["closed"] is True and o["original"] is True, "rename cancellation")
    elif case == "M-09":
        require(o["count"] == 121 and 0 < o["before"] < o["after"]
                and 0 < o["name_before"] < o["name_after"], "resize")
    elif case == "M-10":
        require(o["rows"] == 10000 and o["bands"] > 0 and text(o["last"]) == "09999.png"
                and o["rendered"] is True, "thumbnail viewport")
    elif case == "M-11":
        require("home" in o["name"] and o["rows"] == 121, "parent directory")
    elif case == "M-12":
        require(o["count"] == 3 and o["active"] == 2, "new tab")
    elif case == "M-13":
        require(o["after"] == 128 and o["before"] != o["after"], "size autofit")
    elif case == "M-14":
        require(o["selections"] == [[0, 2], [0]] and o["counter"] == "Selected: 1 of 121", "checkbox")
    elif case == "M-15":
        require(o["available"] > 0 and abs(o["width"] - .6 * o["available"]) <= 2
                and o["persisted"] == 60, "panel width")
    else:
        raise ValueError(case)
