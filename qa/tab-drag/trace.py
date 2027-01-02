"""Verify one source-side WAYLAND_DEBUG=client tab drag, without printing its URI or token."""

from pathlib import Path
import re
import sys


def verify(lines, native):
    source = drag = mime = None
    attached = started = finished = destroyed = False
    acknowledged = source_destroyed = False
    for line in lines:
        # libwayland has used both @ and # as the object separator.
        line = line.replace("@", "#")
        # libwayland logs queued callbacks discarded after proxy destruction.
        # They were never delivered and cannot prove a successful drop either.
        if re.search(r"\bdiscarded\s+wl_data_source#\d+\.", line):
            if source and source + ".cancelled(" in line and not source_destroyed:
                raise ValueError("drag cancelled")
            continue
        if '.offer("application/x-qt-mainwindowdrag-' in line:
            raise ValueError("private window metadata exposed")
        offer = re.search(r'wl_data_source#(\d+)\.offer\("application/x-hics-tab-v1-', line)
        if offer:
            if source:
                raise ValueError("record exactly one tab drag")
            source = "wl_data_source#" + offer[1]
            mime = line.split('.offer("', 1)[1].split('"', 1)[0]
        if not source:
            continue
        factory = re.search(
            rf"\.get_xdg_toplevel_drag\(new id (xdg_toplevel_drag_v1#\d+), {source}\)", line
        )
        if factory:
            if started or drag:
                raise ValueError("invalid manager request order")
            drag = factory[1]
        if drag and drag + ".attach(xdg_toplevel#" in line:
            attached = True
        if ".start_drag(" + source + "," in line:
            started = True
        if source + ".cancelled(" in line:
            raise ValueError("drag cancelled")
        if started and source + ".dnd_drop_performed(" in line:
            finished = True
        if finished and source + ".dnd_finished(" in line:
            acknowledged = True
        if acknowledged and source + ".destroy(" in line:
            source_destroyed = True
        if drag and drag + ".destroy(" in line:
            if not finished:
                raise ValueError("premature drag destruction")
            destroyed = True
    if not finished or (native and not (attached and destroyed)) or (not native and drag):
        raise ValueError("incomplete or unexpected tab drag transport")

    if not acknowledged:
        raise ValueError("unacknowledged tab drop")
    return mime


def verify_target(lines, mime):
    """Match a successful target offer to the unique source token, without logging it."""
    offer = device = None
    accepted = dropped = False
    for raw in lines:
        line = raw.replace("@", "#")
        if "discarded " in line:
            continue
        match = re.search(r'(wl_data_offer#\d+)\.offer\("' + re.escape(mime) + r'"\)', line)
        if match:
            offer = match[1]
            device = None
            accepted = dropped = False
        if not offer:
            continue
        enter = re.search(r"(wl_data_device#\d+)\.enter\(\d+, .*?, " + offer + r"\)", line)
        if enter:
            device = enter[1]
        if not device:
            continue
        if device + ".leave()" in line and not dropped:
            device = None
            accepted = False
        elif offer + ".accept(" in line:
            accepted = '"' + mime + '"' in line
        elif accepted and device + ".drop()" in line:
            dropped = True
        elif dropped and offer + ".finish()" in line:
            return
    raise ValueError("missing target acceptance, drop or finish for the source offer")


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or sys.argv[1] not in ("native", "fallback"):
        sys.exit("usage: trace.py native|fallback [target.trace] < source.trace")
    try:
        token = verify(sys.stdin, sys.argv[1] == "native")
        if len(sys.argv) == 3:
            with Path(sys.argv[2]).open(errors="replace") as target:
                verify_target(target, token)
    except ValueError as error:
        sys.exit(str(error))
    print("PASS tab drag transport", sys.argv[1])
