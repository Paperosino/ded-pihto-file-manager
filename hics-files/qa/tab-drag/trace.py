"""Verify one source-side WAYLAND_DEBUG=client tab drag, without printing its URI or token."""

import re
import sys


def verify(lines, native):
    source = drag = None
    attached = started = finished = destroyed = False
    for line in lines:
        # libwayland has used both @ and # as the object separator.
        line = line.replace("@", "#")
        if '.offer("application/x-qt-mainwindowdrag-' in line:
            raise ValueError("private window metadata exposed")
        offer = re.search(r'wl_data_source#(\d+)\.offer\("application/x-hics-tab-v1-', line)
        if offer:
            if source:
                raise ValueError("record exactly one tab drag")
            source = "wl_data_source#" + offer[1]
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
        if drag and drag + ".destroy(" in line:
            if not finished:
                raise ValueError("premature drag destruction")
            destroyed = True
    if not finished or (native and not (attached and destroyed)) or (not native and drag):
        raise ValueError("incomplete or unexpected tab drag transport")


if __name__ == "__main__":
    if sys.argv[1:] not in (["native"], ["fallback"]):
        sys.exit("usage: trace.py native|fallback < source.trace")
    try:
        verify(sys.stdin, sys.argv[1] == "native")
    except ValueError as error:
        sys.exit(str(error))
    print("PASS tab drag transport", sys.argv[1])
