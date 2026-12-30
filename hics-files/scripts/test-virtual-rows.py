"""Read the actual AT-SPI2 tree over a private bus and Wayland socket."""
from contextlib import ExitStack, contextmanager
import json
from pathlib import Path
import os
import re
import select
import subprocess
import sys
import tempfile
import time
from urllib.parse import unquote

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi
from atspi_coverage import coverage
from virtual_keys import exact_selection, match_rows

deps = Path('/var/tmp/dpfm/primary-compositor-deps')


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def until(fn):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        result = fn()
        if result:
            return result
        time.sleep(.05)
    raise RuntimeError(f"timeout waiting for {fn}")


def find(node, depth=0, count=121, role=Atspi.Role.TABLE):
    if not node or depth > 16:
        return None
    if node.get_role() in (Atspi.Role.TABLE, Atspi.Role.LIST):
        if node.get_role() == role and node.get_child_count() == count:
            return node
        if node.get_child_count() > 200:
            return None
    for i in range(node.get_child_count()):
        result = find(node.get_child_at_index(i), depth+1, count, role)
        if result:
            return result


def visible_menu(node, depth=0):
    if not node or depth > 16:
        return False
    if node.get_role() == Atspi.Role.MENU_ITEM and node.get_state_set().contains(Atspi.StateType.SHOWING):
        return True
    return any(visible_menu(node.get_child_at_index(i),depth+1) for i in range(node.get_child_count()))


def visible_named(node, role, name, depth=0):
    if not node or depth > 16:
        return None
    if (node.get_role() == role and node.get_name() == name
            and node.get_state_set().contains(Atspi.StateType.SHOWING)):
        return node
    for i in range(node.get_child_count()):
        found = visible_named(node.get_child_at_index(i), role, name, depth+1)
        if found:
            return found


def activate_named(desktop, role, name):
    node = until(lambda: visible_named(desktop, role, name))
    actions = [node.get_action_name(i).casefold() for i in range(node.get_n_actions())]
    for action in ('click', 'press'):
        if action in actions and node.do_action(actions.index(action)):
            return
    raise RuntimeError((name, actions))


def activation(env, home, trace, desktop, keyboard, pid):
    def resume(index, step=1):
        def selected(i):
            rows = find(desktop)
            return (rows and rows.get_application().get_process_id() == pid and
                    rows.get_child_at_index(i).get_state_set().contains(Atspi.StateType.FOCUSED) and
                    rows.get_child_at_index(i).get_name().strip("\u2068\u2069") == f"file{i-1:03}.txt" and
                    exact_selection(rows, {i}, require_focus=True))
        until(lambda: selected(index))
        code = 108 if step == 1 else 103
        keyboard(f"key {code} 1")
        keyboard(f"key {code} 0")
        until(lambda: selected(index+step))
        print("PASS activation keyboard", index, step, flush=True)

    def packets():
        return re.findall(r'xdg_activation_v1[#@]\d+\.activate\("([^"]*)"', trace.read_text(errors='replace'))

    def call(method, token, own=False):
        name = "org.hics.Files" if own else "org.freedesktop.FileManager1"
        path = "/org/hics/Files" if own else "/org/freedesktop/FileManager1"
        interface = name + ".Manager1" if own else name
        target = home if method == 'ShowFolders' else home/'file001.txt'
        subprocess.run(["gdbus","call","--session","--dest",name,"--object-path",path,
                        "--method",interface+"."+method,repr([target.as_uri()]),token],
                       env=env,check=True,timeout=5)

    # Qt may already have activated the initial window. Compare only requests
    # after the 121-row table is reachable. Never include the trace in CI logs.
    expected = packets()
    for method,token,own in [('ShowFolders','fixture-folders',False),('ShowItems','fixture-items',True)]:
        call(method,token,own)
        expected.append(token)
        until(lambda: packets()==expected)
    resume(2)
    call('ShowItems','')
    resume(2, -1)
    subprocess.run([sys.argv[1],'--select',str(home/'file002.txt')],
                   env=dict(env,XDG_ACTIVATION_TOKEN='fixture-cli',QT_QPA_PLATFORM='wayland',
                            WAYLAND_DISPLAY='wayland-0'),check=True,timeout=8)
    expected.append('fixture-cli')
    until(lambda: packets()==expected)
    resume(3)
    call('ShowItemProperties','fixture-properties')
    expected.append('fixture-properties')
    until(lambda: packets()==expected)
    print("PASS Wayland activation methods, forwarded CLI and tokenless request",flush=True)


@contextmanager
def on_failure(env, rtl, activation_case, trace):
    try:
        yield
    except Exception as failure:
        # Capture before ExitStack stops the isolated client and compositor.
        path = Path(os.environ["HICS_AT_FAILURES"]) / ("activation" if activation_case else f"rows-{rtl}")
        path.mkdir(mode=0o700)
        if trace.exists() and not activation_case:
            with trace.open("rb") as stream:
                stream.seek(max(0, trace.stat().st_size-65536))
                diagnostics = stream.read(65536)
            header = f"AT-SPI rows rtl={rtl} {type(failure).__name__} stderr bytes={len(diagnostics)}\n"
            (path/"app.log").write_bytes(header.encode()+diagnostics)
        # Never publish WAYLAND_DEBUG packets or activation tokens.
        if activation_case:
            (path/"app.log").write_text("Protocol trace withheld. Activation check failed.\n")
        nodes = []
        def walk(node, depth):
            if node is None or depth > 20 or len(nodes) >= 1024:
                return
            nodes.append(dict(depth=depth, role=node.get_role_name(),
                              named=bool(node.get_name()), children=node.get_child_count()))
            for i in range(min(256, node.get_child_count())):
                walk(node.get_child_at_index(i), depth+1)
        try:
            walk(Atspi.get_desktop(0), 0)
        except Exception as error:
            nodes.append(dict(error=type(error).__name__))
        (path/"atspi.json").write_text(json.dumps(nodes,indent=2))
        try:
            subprocess.run(["grim",str(path/"window.png")],timeout=5,check=True,
                           env=dict(env,WAYLAND_DISPLAY=str(Path(env["XDG_RUNTIME_DIR"])/"wayland-0")))
        except (OSError,subprocess.SubprocessError) as error:
            print("capture unavailable",type(error).__name__,file=sys.stderr)
        raise


def device(stack, env, name):
    """Persistent seat devices connect exclusively to this private headless labwc."""
    executable = Path("/var/tmp/dpfm/native-v2-tools") / name / name
    if name == "virtual-keyboard":
        # Build the modifier-aware helper privately. A cached binary can
        # acknowledge Ctrl key events without ever sending wl_keyboard.modifiers.
        build = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        src = Path("tooling/filename-paste-policy/virtual-keyboard").resolve()
        executable = build / name
        for mode, target in (("client-header", "virtual-keyboard.h"),
                             ("private-code", "virtual-keyboard-protocol.c")):
            subprocess.run(["wayland-scanner", mode, src/"virtual-keyboard.xml", build/target],
                           check=True, timeout=10)
        subprocess.run(["cc", "-I", build, src/"virtual-keyboard-stream.c",
                        build/"virtual-keyboard-protocol.c", "-o", executable,
                        "-lwayland-client", "-lxkbcommon"], check=True, timeout=30)
    process = stack.enter_context(subprocess.Popen(
        [executable], env=dict(env, WAYLAND_DISPLAY="wayland-0", TMPDIR="/var/tmp/dpfm/tmp"),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0))
    stack.callback(stop, process)

    def send(command=None):
        if command is not None:
            process.stdin.write((command+"\n").encode())
        expected = b"ready\n" if command is None else b"ok\n"
        if not select.select([process.stdout], [], [], 4)[0] or process.stdout.readline() != expected:
            raise RuntimeError((name, command, "private seat did not acknowledge"))
    send()
    return send


def drop_receiver():
    """A separate GTK client only learns the source from the Wayland offer."""
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, Gio, Gtk
    window = Gtk.Window(title="HICS transfer peer")
    window.set_decorated(False)
    label = Gtk.Label(label="Receive file")
    window.add(label)
    label.drag_dest_set(Gtk.DestDefaults.ALL, [Gtk.TargetEntry.new("text/uri-list", 0, 0)],
                        Gdk.DragAction.COPY)

    def receive(widget, context, x, y, selection, info, timestamp):
        uri, = selection.get_uris()
        source = Gio.File.new_for_uri(uri)
        path = source.get_path()
        if not path or Path(path).resolve().parent != Path.home() / "folder":
            raise RuntimeError("drop outside fixture folder")
        source.copy(Gio.File.new_for_path(sys.argv[2]), Gio.FileCopyFlags.NONE, None, None)
        print(uri, flush=True)

    label.connect("drag-data-received", receive)
    window.show_all()
    Gtk.main()


def transfer_window(env, frame, table, rect, key, drag, home, rtl, pointer, report):
    # Both clients are undecorated and tiled at known edges of the private
    # output. Resolve both controls through AT-SPI, never screen coordinates.
    full = rect(frame).width
    key(87)
    original_width = until(lambda: rect(frame).width if rect(frame).width < full else None)
    key(64)  # labwc F6, snap to left
    until(lambda: rect(frame).width * 2 == full)
    source = home / "folder" / "inside.txt"
    original = source.stat().st_ino
    copy = home.parent / "received"
    protocol = home.parent / "peer.log"
    with ExitStack() as stack:
        output = stack.enter_context(protocol.open("wb"))
        client = stack.enter_context(subprocess.Popen(
            [sys.executable, "-B", __file__, "--receive", str(copy)], stdout=subprocess.PIPE,
            stderr=output, env=dict(env, GDK_BACKEND="wayland", WAYLAND_DISPLAY="wayland-0",
                                    GIO_USE_VFS="local", WAYLAND_DEBUG="client", GTK_A11Y="1")))
        stack.callback(stop, client)

        def destination():
            node = visible_named(Atspi.get_desktop(0), Atspi.Role.LABEL, "Receive file")
            if node and rect(node).width * 2 == full:
                return rect(node)

        target = until(destination)
        target.x += rect(frame).width
        # Mapping the receiver transferred keyboard focus to GTK. Select the
        # actual item before dragging: the Qt source requires an active window.
        start = rect(table.get_child_at_index(0))
        pointer(f"move {start.x+start.width//2} {start.y+start.height//2}")
        pointer("button 272 1")
        pointer("button 272 0")
        until(lambda: table.get_child_at_index(0).get_state_set().contains(Atspi.StateType.SELECTED))
        drag(start, target, protocol)
        if not select.select([client.stdout], [], [], 5)[0] or client.stdout.readline().strip() != source.as_uri().encode():
            raise RuntimeError("GTK did not receive the exact URI")
        if (copy.read_bytes() != b"AT-SPI file" or copy.samefile(source)
                or source.stat().st_ino != original or source.read_bytes() != copy.read_bytes()):
            raise RuntimeError("Wayland drop failed disk check")
        packets = protocol.read_text(errors="replace")
        entered = re.search(r"(wl_data_device[#@]\d+)\.enter\(", packets)
        if (not entered or entered[1] + ".drop(" not in packets[entered.end():]
                or not re.search(r'wl_data_offer[#@]\d+\.receive\("text/uri-list"', packets)):
            raise RuntimeError("missing Wayland DnD events")
    report("M-06", dict(device=entered[1], drop=entered[1]+".drop(" in packets, received=copy.read_text()))
    coverage.mark(rtl, 'M-06')
    print("PASS AT-SPI external Wayland drop", rtl, flush=True)
    key(64)
    until(lambda: rect(frame).width == original_width)
    key(87)
    until(lambda: rect(frame).width == full)


def native_controls(table, rtl, keyboard, pointer, home, env, report):
    # Outside the tiled two-window probe, fullscreen makes AT-SPI
    # window-relative extents match the single private Wayland output.
    frame = table
    while frame.get_role() != Atspi.Role.FRAME:
        frame = frame.get_parent()

    def rect(node):
        return node.get_extents(Atspi.CoordType.WINDOW)

    def key(code):
        keyboard(f"key {code} 1")
        keyboard(f"key {code} 0")

    def focused():
        return table.get_child_at_index(0).get_state_set().contains(Atspi.StateType.FOCUSED)

    def geometry(width):
        viewport = rect(table)
        row = rect(table.get_child_at_index(0))
        return (rect(frame).width == width and viewport.width == row.width > 0
                and row.x == viewport.x and 0 <= row.x <= width-row.width
                and viewport.y == row.y and 0 < row.height <= viewport.height
                and focused() and viewport.width)

    until(focused)
    if "home" not in table.get_name():
        raise RuntimeError("initial table lacks directory label")
    report("K-01", dict(role=table.get_role_name(), name=table.get_name(), focused=focused()))
    coverage.mark(rtl, 'K-01')
    print("PASS AT-SPI startup folder focus", rtl, flush=True)
    application = frame.get_parent()
    from virtual_keys import folder_preview, preview_list
    key(57)  # Space on a folder opens Quick View without navigating.

    def preview_content():
        if not visible_named(frame, Atspi.Role.PUSH_BUTTON, "Close"):
            return None
        scoped = folder_preview(frame, visible_named)
        if scoped:
            return scoped
        # Older binaries only show a hint. Preserve the negative observation
        # so the remaining controls can still be exercised.
        hint = visible_named(frame, Atspi.Role.LABEL, "A folder. Open it to see what is inside.")
        return (None, hint) if hint else None

    listing, preview = until(preview_content)
    preview_label = preview.get_name()
    children = [preview_label.strip("\u2068\u2069")] if listing else []
    list_name = listing.get_name() if listing else ""
    folder_name = table.get_child_at_index(0).get_name()
    key(1)  # Escape
    until(lambda: focused() and not visible_named(frame, Atspi.Role.PUSH_BUTTON, "Close")
          and not preview_list(frame, visible_named))
    if table.get_child_count() != 121:
        raise RuntimeError("folder preview navigated instead of returning focus")
    report("K-12", dict(label=preview_label, folder=folder_name, contents=children,
                        listing=list_name, returned=focused()))
    coverage.mark(rtl, 'K-12')
    print("PASS AT-SPI folder preview and escape" if listing else "FAIL K-12 missing contents", rtl, flush=True)

    def places():
        return visible_named(frame, Atspi.Role.LIST, "Places")

    until(places)
    key(67)  # F9 starts with Places visible in the fresh profile.
    until(lambda: not places() and focused())
    key(67)
    until(lambda: places() and places().get_state_set().contains(Atspi.StateType.FOCUSED))
    key(15)  # Tab into the first actual destination button
    recent = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, "Recent"))
    until(lambda: recent.get_state_set().contains(Atspi.StateType.FOCUSED))
    destination = recent.get_name()
    key(1)
    until(lambda: focused() and places()
          and not recent.get_state_set().contains(Atspi.StateType.FOCUSED))
    report("K-11", dict(destination=destination, returned=focused()))
    coverage.mark(rtl, 'K-11')
    print("PASS AT-SPI places tab and escape", rtl, flush=True)
    def columns():
        # Read actual headings, including the non-sortable Type label. The narrow
        # Size control is a drag handle and must not be mistaken for the heading.
        parent = table.get_parent()
        viewport = rect(table)
        required = ("Name", "Size", "Modified", "Type")
        boxes = {}
        for i in range(parent.get_child_count()):
            node = parent.get_child_at_index(i)
            if not node or node.get_role() not in (Atspi.Role.PUSH_BUTTON, Atspi.Role.LABEL):
                continue
            name = node.get_name()
            if name in required and node.get_state_set().contains(Atspi.StateType.SHOWING):
                box = rect(node)
                if name not in boxes or boxes[name].width < box.width:
                    boxes[name] = box
        if len(boxes) != len(required):
            return None
        row = [boxes[name] for name in (reversed(required) if rtl else required)]
        if (any(not (viewport.x <= b.x < b.x+b.width <= viewport.x+viewport.width
                     and b.height > 0 and b.y+b.height == viewport.y) for b in row)
                or any(a.x+a.width > b.x for a,b in zip(row, row[1:]))):
            return None
        return boxes

    def outer_padding(headers):
        # Even a few pixels of horizontal overflow clip the row focus ring.
        # Compare real insets rather than fixing the style's padding here.
        box = headers["Type"]
        view = rect(table)
        return box.x-view.x if rtl else view.x+view.width-box.x-box.width

    key(65)  # F7/F8 issue labwc ResizeTo, application sees real configure events.
    narrow = until(lambda: geometry(820))
    narrow_columns = until(columns)
    narrow_padding = outer_padding(narrow_columns)
    key(66)
    wide = until(lambda: geometry(1160))
    if wide <= narrow or table.get_child_count() != 121:
        raise RuntimeError(("resize lost listing", narrow, wide))
    wide_columns = until(columns)
    if narrow_padding < outer_padding(wide_columns)-1:
        raise RuntimeError(("narrow row exceeds its viewport", narrow_padding, outer_padding(wide_columns)))
    if narrow_columns["Name"].width >= wide_columns["Name"].width:
        raise RuntimeError("default Name column did not adapt to the window")
    report("M-09", dict(before=narrow, after=wide, count=table.get_child_count(), name_before=narrow_columns["Name"].width, name_after=wide_columns["Name"].width))
    coverage.mark(rtl, 'M-09')
    print("PASS AT-SPI resize file viewport", rtl, flush=True)
    key(87)  # F11
    until(lambda: rect(frame).height == 720 and geometry(1280))

    def divider():
        parent = table.get_parent()
        buttons = [parent.get_child_at_index(i) for i in range(parent.get_child_count())]
        controls = [rect(b) for b in buttons if b and b.get_role() == Atspi.Role.PUSH_BUTTON
                    and b.get_name() == "Size" and b.get_state_set().contains(Atspi.StateType.SHOWING)]
        if len(controls) != 2:
            return None
        cell, handle = sorted(controls, key=lambda x: -x.width)
        if not (cell.width > handle.width > 0 and handle.height > 0):
            return None
        return cell, handle

    cell, handle = until(divider)
    def move(control):
        pointer(f"move {control.x+control.width//2} {control.y+control.height//2}")

    def double_click():
        # Keep distinct event timestamps within the double-click interval.
        # This is gesture cadence, not a wait for rendering or state changes.
        pointer("button 272 1")
        pointer("button 272 0")
        time.sleep(.07)
        pointer("button 272 1")
        pointer("button 272 0")

    # M-04. With fullscreen coordinates the right-aligned glyph can be
    # measured directly in the AT-SPI header, without a golden screenshot.
    # Up and down have opposite ink centroids relative to the shaft midpoint.
    def arrow(down):
        name = columns()["Name"]
        band = capture(env).crop((name.x+name.width-name.height//2, name.y,
                                  name.x+name.width, name.y+name.height))
        background = band.getpixel((0,0))
        weights = [sum(max(abs(a-b) for a,b in zip(background,band.getpixel((x,y)))) > 56
                       for x in range(band.width)) for y in range(band.height)]
        ink = [i for i,n in enumerate(weights) if n]
        if len(ink) < 6 or max(weights) < 4:
            return False
        midpoint = (ink[0]+ink[-1])/2
        moment = sum((i-midpoint)*n for i,n in enumerate(weights))
        return (moment if down else -moment) > 0.2 * sum(weights)

    until(lambda: arrow(False))
    orders = []
    for down in (True, False):
        move(columns()["Name"])
        pointer("button 272 1")
        pointer("button 272 0")
        direction = "descending" if down else "ascending"
        expected = "file119.txt" if down else "file000.txt"
        until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, "Sort: name, " + direction)
              and table.get_child_at_index(1).get_name().strip("\u2068\u2069") == expected
              and arrow(down))
        orders.append([table.get_child_at_index(1).get_name(), visible_named(frame, Atspi.Role.PUSH_BUTTON, "Sort: name, " + direction).get_name()])
    report("M-04", dict(orders=orders))
    coverage.mark(rtl, 'M-04')
    print("PASS AT-SPI sort arrow direction", rtl, flush=True)

    move(handle)
    double_click()
    # The size hint reserves twelve glyphs of eight pixels and 32 px for chrome.
    until(lambda: divider() and divider()[0].width == 12 * 8 + 32)
    report("M-13", dict(before=cell.width, after=divider()[0].width))
    coverage.mark(rtl, 'M-13')
    print("PASS AT-SPI double click auto fit", rtl, flush=True)
    cell, handle = divider()
    move(handle)
    pointer("button 272 1")
    delta = -handle.width if rtl else handle.width
    pointer(f"move {handle.x+handle.width//2+delta} {handle.y+handle.height//2}")
    pointer("button 272 0")
    until(lambda: divider() and divider()[0].width == cell.width + abs(delta))
    print("PASS AT-SPI drag size divider", rtl, flush=True)
    # Heading focus and row focus are independent. Verify the fifth cursor
    # position after real key presses, then return to the folder before opening.
    for step in (1, -1):
        for index in (range(1, 6) if step == 1 else range(4, -1, -1)):
            key(108 if step == 1 else 103)
            item = table.get_child_at_index(index)
            until(lambda: item.get_state_set().contains(Atspi.StateType.FOCUSED))
    print("PASS AT-SPI keyboard row traversal", rtl, flush=True)
    # M-02 / M-03. Make the anchor explicit, then check every visible
    # fixture row in the range and the nearest unselected neighbours.
    def click_row(index, modifier=None):
        row = table.get_child_at_index(index)
        move(rect(row))
        if modifier is not None:
            keyboard(f"key {modifier} 1")
        try:
            pointer("button 272 1")
            pointer("button 272 0")
        finally:
            if modifier is not None:
                keyboard(f"key {modifier} 0")

    def selection(*indices):
        observed = []

        def matches():
            observed.clear()
            return exact_selection(table, indices, observed=observed)

        until(matches)
        return observed

    if hasattr(report, "begin"):
        report.begin()
    click_row(1)
    selection(1)
    click_row(3, 29)  # Ctrl
    report("M-02", dict(selected=selection(1, 3)))
    click_row(1, 29)
    selection(3)
    coverage.mark(rtl, 'M-02')
    print("PASS AT-SPI Ctrl click rows", rtl, flush=True)
    click_row(2)
    selection(2)
    click_row(5, 42)  # Shift
    report("M-03", dict(selected=selection(2, 3, 4, 5)))
    click_row(1, 42)
    selection(1, 2)
    coverage.mark(rtl, 'M-03')
    print("PASS AT-SPI Shift click range", rtl, flush=True)
    click_row(0)
    selection(0)
    # M-14. The details checkbox occupies the icon slot preceding Name.
    # Derive its centre from the real row and heading in either direction.
    heading = rect(until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, "Name")))
    row = rect(table.get_child_at_index(2))
    x = (row.x + heading.x + (row.width + heading.width if rtl else 0)) // 2
    pointer(f"move {x} {row.y+row.height//2}")
    toggles = []
    for expected in ((0, 2), (0,)):
        pointer("button 272 1")
        pointer("button 272 0")
        toggles.append(selection(*expected))
        until(lambda: visible_named(frame, Atspi.Role.LABEL, f"Selected: {len(expected)} of 121"))
    report("M-14", dict(selections=toggles, counter=visible_named(frame, Atspi.Role.LABEL, "Selected: 1 of 121").get_name()))
    coverage.mark(rtl, 'M-14')
    print("PASS AT-SPI details checkbox and count", rtl, flush=True)
    folder = table.get_child_at_index(0)
    move(rect(folder))
    double_click()

    def opened_folder():
        return (table.get_child_count() == 1
                and "inside.txt" in table.get_child_at_index(0).get_name()
                and "folder" in table.get_name())

    until(opened_folder)
    report("M-01", dict(name=table.get_name(), child=table.get_child_at_index(0).get_name()))
    coverage.mark(rtl, 'M-01')
    source = home / "folder" / "inside.txt"
    target = home / source.name
    original = source.stat().st_ino
    home_button = until(lambda: visible_named(places(), Atspi.Role.LIST_ITEM, "Home"))
    start = rect(table.get_child_at_index(0))
    end = rect(home_button)
    def drag(start, end, peer=None):
        move(start)
        pointer("button 272 1")
        try:
            dx = end.x + end.width//2 - (start.x + start.width//2)
            dy = end.y + end.height//2 - (start.y + start.height//2)
            # Generate actual motion across the drag threshold and destination.
            for step in range(1, 21):
                pointer(f"move {start.x+start.width//2+dx*step//20} {start.y+start.height//2+dy*step//20}")
                time.sleep(.015)
            if peer:
                # GTK can offer portal negotiation before requesting the URI
                # list on drop. Wait for a positive offer, verify receive later.
                until(lambda: re.search(r'wl_data_offer[#@]\d+\.accept\(\d+, "[^"]+"',
                                        peer.read_text(errors="replace")))
            else:
                until(lambda: visible_named(frame, Atspi.Role.LABEL, "Move here"))
        finally:
            pointer("button 272 0")

    # The single-file move can finish between two AT-SPI polls. Subscribe
    # before the drop and require progress followed by the exact final totals.
    from gi.repository import GLib
    events = {"object:property-change:accessible-name": [], "object:announcement": []}
    progress = "Paste: 0 of 1"
    result = "Moved: 1 · Skipped: 0 · Errors: 0 · Warnings: 0 · Pending: 0"

    def record(event, *_):
        if event.type in events and isinstance(event.any_data, str):
            events[event.type].append(event.any_data)

    def dispatched(undo=False):
        context = GLib.MainContext.default()
        while context.pending():
            context.iteration(False)
        for text in events["object:announcement"]:
            if text.startswith(("Copying ", "Moved: 0")):
                raise RuntimeError(("spurious move announcement", text))
            if re.search(r"[-−]\d+%", text):
                raise RuntimeError(("negative undo progress", text))
        if undo:
            return "Changes undone." in events["object:announcement"]
        return (all(progress in seen and result in seen[seen.index(progress)+1:]
                    for seen in events.values())
                and visible_named(frame, Atspi.Role.LABEL, result))

    listener = Atspi.EventListener.new(record)
    with ExitStack() as subscriptions:
        for signal in events:
            if not listener.register(signal):
                raise RuntimeError(("AT-SPI progress listener registration failed", signal))
            subscriptions.callback(listener.deregister, signal)
        drag(start, end)
        until(lambda: target.exists() and not source.exists() and table.get_child_count() == 0)
        until(dispatched)
        print("PASS AT-SPI sidebar move progress", rtl, flush=True)
        if target.stat().st_ino != original or target.read_bytes() != b"AT-SPI file":
            raise RuntimeError("drop did not move the original")
        print("PASS AT-SPI drop file on Home", rtl, flush=True)
        activate_named(frame, Atspi.Role.PUSH_BUTTON, "Undo move")
        until(lambda: source.exists() and not target.exists() and opened_folder())
        until(lambda: dispatched(undo=True))
        if source.stat().st_ino != original or source.read_bytes() != b"AT-SPI file":
            raise RuntimeError("drop undo did not restore the original")
        report("M-05", dict(announcements=events["object:announcement"], restored=source.stat().st_ino == original))
        coverage.mark(rtl, 'M-05')
        print("PASS AT-SPI undo sidebar drop", rtl, flush=True)
    transfer_window(env, frame, table, rect, key, drag, home, rtl, pointer, report)
    # M-07/08. Use the actual secondary button and Escape, independently
    # of the semantic showMenu/Close/Discard actions exercised later.
    def context(name):
        move(rect(table.get_child_at_index(0)))
        pointer("button 273 1")
        pointer("button 273 0")
        until(lambda: visible_menu(application))
        if hasattr(report, "trace"):
            target = until(lambda: visible_named(application, Atspi.Role.MENU_ITEM, name))
            move(rect(target))
            pointer("button 272 1")
            pointer("button 272 0")
        else:
            activate_named(application, Atspi.Role.MENU_ITEM, name)

    def field(name):
        return (visible_named(application, Atspi.Role.TEXT, name)
                or visible_named(application, Atspi.Role.ENTRY, name))

    context("Properties")
    location = until(lambda: field("Location"))
    until(lambda: unquote(Atspi.Text.get_text(location, 0, -1)) == unquote(source.as_uri()))
    observed_location = Atspi.Text.get_text(location, 0, -1)
    key(1)
    until(lambda: not field("Location") and opened_folder())
    report("M-07", dict(location=observed_location, closed=not field("Location"), returned=focused()))
    coverage.mark(rtl, 'M-07')
    print("PASS AT-SPI properties via right click and escape", rtl, flush=True)
    context("Rename")
    editor = until(lambda: field("Object name"))
    until(lambda: Atspi.Text.get_text(editor, 0, -1) == source.name)
    if not editor.set_text_contents("cancelled.txt"):
        raise RuntimeError("inline rename rejected text")
    until(lambda: Atspi.Text.get_text(editor, 0, -1) == "cancelled.txt")
    key(1)
    until(lambda: not field("Object name") and opened_folder())
    if source.stat().st_ino != original or source.with_name("cancelled.txt").exists():
        raise RuntimeError("Escape committed the rename")
    report("M-08", dict(original=source.stat().st_ino == original, closed=not field("Object name"), returned=focused()))
    coverage.mark(rtl, 'M-08')
    print("PASS AT-SPI rename via right click and escape", rtl, flush=True)
    # M-11. Click the breadcrumb itself, not the toolbar Up or Home button.
    crumb = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, "home"))
    move(rect(crumb))
    pointer("button 272 1")
    pointer("button 272 0")
    until(lambda: table.get_child_count() == 121
          and table.get_child_at_index(0).get_name().strip("\u2068\u2069") == "folder")
    # Up can retain toolbar focus. Restore the list via its semantic action.
    row = table.get_child_at_index(0)
    actions = [row.get_action_name(i) for i in range(row.get_n_actions())]
    if not row.do_action(actions.index("setFocus")):
        raise RuntimeError("failed to restore table focus")
    until(focused)
    report("M-11", dict(name=table.get_name(), rows=table.get_child_count()))
    coverage.mark(rtl, 'M-11')
    print("PASS AT-SPI double click folder and up", rtl, flush=True)
    # M-15. The compositor only provides window-relative geometry. Stay
    # fullscreen and resolve the handle by its accessible role and name.
    split_button = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, "Split view"))

    def split():
        # The same control changes its label to the active location on opening.
        activate_named(frame, Atspi.Role.PUSH_BUTTON, split_button.get_name())

    def balance():
        return visible_named(frame, Atspi.Role.PUSH_BUTTON, "Balance panels")

    def persisted():
        data = json.loads((home.parent / "config/hics-fm/views.json").read_text())
        return data.get("paneSession", {}).get("primary_percent", 50)

    full = rect(table).width
    split()
    grip = rect(until(balance))
    available = full - grip.width
    until(lambda: abs(rect(table).width * 2 - available) <= 2)
    if grip.width <= 0 or grip.height <= 0:
        raise RuntimeError("empty split handle")
    move(grip)
    pointer("button 272 1")
    try:
        dx = round(available / 10) * (-1 if rtl else 1)
        pointer(f"move {grip.x+grip.width//2+dx} {grip.y+grip.height//2}")
        until(lambda: abs(rect(table).width - available * .60) <= 2)
    finally:
        pointer("button 272 0")
    until(lambda: persisted() == 60)
    print("PASS AT-SPI resize and persist panels", rtl, flush=True)
    split()
    until(lambda: not balance())
    split()
    until(lambda: balance() and abs(rect(table).width - available * .60) <= 2)
    report("M-15", dict(available=available, width=rect(table).width, persisted=persisted()))
    coverage.mark(rtl, 'M-15')
    activate_named(frame, Atspi.Role.PUSH_BUTTON, "Balance panels")
    until(lambda: abs(rect(table).width * 2 - available) <= 2 and persisted() == 50)
    print("PASS AT-SPI retain and balance panels", rtl, flush=True)
    if not table.get_child_at_index(0).do_action(actions.index("setFocus")):
        raise RuntimeError("failed to restore primary pane focus")
    until(focused)
    split()
    until(lambda: not balance() and rect(table).width == full and focused())
    # M-12. The tab strip appears from two tabs on. Click its real + and
    # require the new tab to become active at the original location.
    def tab_count(count):
        data = json.loads((home.parent / "config/hics-fm/views.json").read_text())
        tabs = data.get("paneSession", {}).get("tabs")
        if count == 1:
            return not tabs
        return (tabs and tabs[0] == count-1 and len(tabs[1]) == count
                and all(unquote(path).rstrip("/").endswith(str(home)) for path in tabs[1]))

    def ctrl(code):
        keyboard("key 29 1")
        try:
            key(code)
        finally:
            keyboard("key 29 0")

    def new_here():
        return visible_named(frame, Atspi.Role.PUSH_BUTTON, "New tab here")

    header_y = rect(until(new_here)).y
    ctrl(20)
    until(lambda: tab_count(2))
    plus = until(lambda: (button := new_here()) and rect(button).y > header_y and button)
    if hasattr(report, "begin"):
        report.begin()
    move(rect(plus))
    pointer("button 272 1")
    pointer("button 272 0")
    until(lambda: tab_count(3))
    tabs = json.loads((home.parent / "config/hics-fm/views.json").read_text())["paneSession"]["tabs"]
    report("M-12", dict(count=len(tabs[1]), active=tabs[0]))
    coverage.mark(rtl, 'M-12')
    for count in (2, 1):
        ctrl(17)
        until(lambda: tab_count(count))
    until(lambda: (button := new_here()) and rect(button).y == header_y)
    print("PASS AT-SPI add location tab", rtl, flush=True)
    key(87)
    until(lambda: geometry(1160))


def make_grid(root):
    import hashlib
    import io
    from PIL import Image
    from PIL.PngImagePlugin import PngInfo

    cache = root / "cache/thumbnails/large"
    cache.mkdir(parents=True)
    source = io.BytesIO()
    Image.new("RGB", (192, 192), "red").save(source, "PNG")
    for i in range(10000):
        path = root / "home" / f"{i:05}.png"
        path.write_bytes(source.getvalue())
        if 48 <= i < 9952 and not 4600 <= i < 5400:
            continue
        uri = path.as_uri()
        info = PngInfo()
        info.add_text("Thumb::URI", uri)
        info.add_text("Thumb::MTime", str(int(path.stat().st_mtime)))
        info.add_text("Thumb::Size", str(path.stat().st_size))
        info.add_text("Software", "External test producer")
        cached = cache / (hashlib.md5(uri.encode()).hexdigest() + ".png")
        color = "lime" if i < 48 else "cyan" if i >= 9952 else "yellow"
        Image.new("RGB", (128, 128), color).save(cached, pnginfo=info)
        cached.chmod(0o600)


def capture(env):
    import io
    from PIL import Image
    image = subprocess.check_output(["grim", "-"], timeout=5,
                                    env=dict(env, WAYLAND_DISPLAY="wayland-0"))
    return Image.open(io.BytesIO(image)).convert("RGB")


def scroll_grid(desktop, env, keyboard, pointer, rtl, report):

    def hit(code):
        keyboard(f"key {code} 1")
        keyboard(f"key {code} 0")

    hit(87)
    keyboard("key 29 1")
    hit(2)
    keyboard("key 29 0")
    grid = until(lambda: find(desktop, count=10000, role=Atspi.Role.LIST))
    if hasattr(report, "begin"):
        report.begin()
    viewport = grid.get_extents(Atspi.CoordType.WINDOW)
    x = viewport.x + viewport.width // 2
    y = viewport.y + viewport.height // 2

    def center_rank():
        item = grid.get_accessible_at_point(x, y, Atspi.CoordType.WINDOW)
        return item.get_index_in_parent() if item else -1

    def wheel(delta):
        # Wait for the client to observe movement before leaving the surface.
        # A roundtrip on the virtual input connection only acknowledges labwc.
        before = center_rank()
        pointer(f"move {x} {y}")
        pointer(f"wheel 0 {delta}")
        try:
            until(lambda: center_rank() > before)
        finally:
            pointer(f"move {x} {viewport.y//2}")

    from grid_pixels import thumbnail_ink

    def rendered(page):
        if page == "middle":
            rank = center_rank()
            if not 4624 <= rank < 5376:
                return False
            indices = range(rank-16, rank+17)
            color = (255, 255, 0)
        elif page == "last":
            indices = range(9999, 9951, -1)
            color = (0, 255, 255)
        else:
            indices = range(48)
            color = (0, 255, 0)
        cells = []
        for i in indices:
            item = grid.get_child_at_index(i)
            box = item.get_extents(Atspi.CoordType.WINDOW)
            if not box.height:
                break
            if item.get_name().strip("\u2068\u2069") != f"{i:05}.png":
                raise RuntimeError(("incorrect cell", i, item.get_name()))
            cells.append(box)
        if len(cells) < 4:
            return False
        frame = capture(env)
        height = max(c.height for c in cells)
        for c in cells:
            if c.height < height:
                continue
            crop = frame.crop((c.x, c.y, c.x+c.width, c.y+c.height))
            pixels = thumbnail_ink(crop, color)
            if pixels < 256:
                sample = (page, c.x, c.y, c.width, c.height, pixels)
                if getattr(rendered, "last", None) != sample:
                    print("insufficient thumbnail pixels", sample, flush=True)
                    rendered.last = sample
                return False
        return True

    until(lambda: rendered("first"))
    # Require ink in every full row-height band sampled during the scroll.
    # The scrollbar lives at the edges, so sample only the central half.
    step = grid.get_child_at_index(0).get_extents(Atspi.CoordType.WINDOW).height
    if not 0 < step < viewport.height:
        raise RuntimeError("no complete row before scrolling")
    bands = 0
    # Bounded physical increments. Do not rely on one large axis event
    # mapping to a particular row count across Qt and compositor versions.
    middle = False
    for _ in range(60):
        rank = center_rank()
        if not middle and rank >= 4624:
            until(lambda: rendered("middle"))
            middle = True
        if middle and rank >= 9952:
            break
        wheel(80 if middle or rank < 4000 else 24)
        frame = capture(env)
        for y in range(viewport.y, viewport.y+viewport.height-step+1, step):
            band = frame.crop((viewport.x+viewport.width//4, y,
                               viewport.x+3*viewport.width//4, y+step))
            bands += 1
            if max(hi-lo for lo,hi in band.getextrema()) < 24:
                raise RuntimeError(("blank row band", y))
    if not middle:
        raise RuntimeError("grid did not render the cached middle page")
    until(lambda: rendered("last"))
    report("M-10", dict(rows=grid.get_child_count(), bands=bands, last=grid.get_child_at_index(9999).get_name(), rendered=rendered("last")))
    coverage.mark(rtl, 'M-10')
    print("PASS AT-SPI wheel 10000 thumbnails", rtl, flush=True)


def run(root, rtl, check_activation=False, scroll=False, keys_only=False, recorder=None):
    report = recorder if recorder else lambda *args: None
    home = root/'home'
    for name in ('home', 'run', 'config', 'data', 'cache', 'state'):
        (root/name).mkdir(mode=0o700)
    (root/'config/rc.xml').write_text("""<labwc_config>
        <windowRules>
            <windowRule identifier="*" serverDecoration="no"/>
            <windowRule title="HICS transfer peer"><action name="SnapToEdge" direction="right"/></windowRule>
        </windowRules>
        <keyboard>
            <keybind key="F6"><action name="ToggleSnapToEdge" direction="left"/></keybind>
            <keybind key="F7"><action name="ResizeTo" width="820" height="620"/></keybind>
            <keybind key="F8"><action name="ResizeTo" width="1160" height="660"/></keybind>
        </keyboard>
    </labwc_config>""")
    from view_profile import prepare_config
    prepare_config(root/'config')
    (root/'config/hics-fm/views.json').write_text('{"version":1,"global":{"sortField":0},"views":{}}\n')
    if scroll:
        make_grid(root)
    else:
        (home/'folder').mkdir()
        (home/'folder/inside.txt').write_bytes(b'AT-SPI file')
        if keys_only:
            for i in range(6):
                (home / 'folder' / f'dir{i}').mkdir()
            (home / 'folder/dir4/proof.txt').write_bytes(b'proof')
        names = ['folder'] + [f'file{i:03}.txt' for i in range(120)]
        for name in names[1:]:
            (home/name).touch()
    env = dict(HOME=str(home), PATH=os.environ['PATH'], LANG='C.UTF-8',
               DBUS_SESSION_BUS_ADDRESS=os.environ['DBUS_SESSION_BUS_ADDRESS'],
               XDG_RUNTIME_DIR=str(root/'run'), XDG_CONFIG_HOME=str(root/'config'),
               XDG_DATA_HOME=str(root/'data'), XDG_STATE_HOME=str(root/'state'),
               XDG_CACHE_HOME=str(root/'cache'), TMPDIR=str(root))
    with ExitStack() as stack:
        lab = subprocess.Popen([deps/'labwc-build/labwc', '-C', root/'config', '-c', root/'config/rc.xml'],
            env=dict(env, WLR_BACKENDS='headless', WLR_HEADLESS_OUTPUTS='1', WLR_RENDERER='gles2',
                     LIBGL_ALWAYS_SOFTWARE='1', LD_LIBRARY_PATH=str(deps/'root/usr/lib')))
        stack.callback(stop,lab)
        until(lambda: (root/'run/wayland-0').is_socket())
        keyboard = device(stack, env, "virtual-keyboard")
        if not check_activation:
            pointer = device(stack, env, "virtual-pointer")
        if recorder:
            keyboard = recorder.trace(keyboard)
            pointer = recorder.trace(pointer)
        trace = root/'protocol'
        output = stack.enter_context(trace.open('wb'))
        if check_activation:
            env["WAYLAND_DEBUG"] = "client"
        app_env = env.copy()
        if (recorder or keys_only) and "HICS_AT_QT_RUNTIME" in os.environ:
            sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tooling/qt-wayland-runtime"))
            from runtime_validation import validate_runtime
            runtime = validate_runtime(Path(os.environ["HICS_AT_QT_RUNTIME"]))
            app_env["LD_LIBRARY_PATH"] = runtime.library_path
            app_env["QT_QPA_PLATFORM_PLUGIN_PATH"] = str(runtime.qpa_platform_plugin_path)
        app = subprocess.Popen([sys.argv[1]], stderr=output, env=dict(app_env, QT_ACCESSIBILITY='1', QT_LINUX_ACCESSIBILITY_ALWAYS_ON='1',
            WAYLAND_DISPLAY='wayland-0', QT_QPA_PLATFORM='wayland', QT_QUICK_BACKEND='software',
            HICS_FM_FORCE_RTL=str(rtl), HICS_FM_UI_LANGUAGE='en'))
        stack.callback(stop,app)
        stack.enter_context(on_failure(env, rtl, check_activation, trace))
        desktop = Atspi.get_desktop(0)
        if recorder:
            def target():
                for index in range(desktop.get_child_count()):
                    candidate = desktop.get_child_at_index(index)
                    if candidate and candidate.get_process_id() == app.pid:
                        return candidate

            application = until(target)
            first_table = until(lambda: find(application, count=10000 if scroll else 121))
            frame = first_table
            while frame and frame.get_role() != Atspi.Role.FRAME:
                frame = frame.get_parent()
            if not frame:
                raise RuntimeError("table outside the launched application frame")
            recorder.bind(app, frame, "grid" if scroll else "keys" if keys_only else "controls")
            # Scope further lookups to this frame, including after view replacement.
            desktop = frame
        if scroll:
            until(lambda: find(desktop, count=10000))
            scroll_grid(desktop, env, keyboard, pointer, rtl, report)
            return
        table = until(lambda: find(desktop))
        if os.environ.get("HICS_AT_INJECT") == "after-table":
            raise RuntimeError("injected after-table failure")
        if check_activation:
            del env["WAYLAND_DEBUG"]
            activation(env, home, trace, desktop, keyboard, app.pid)
            return
        if keys_only:
            from virtual_keys import exercise
            exercise(table, home, rtl, keyboard, until, visible_named, find, recorder)
            return
        native_controls(table, rtl, keyboard, pointer, home, env, report)
        if recorder:
            return
        for i,name in enumerate(names):
            row = table.get_child_at_index(i)
            actual = row.get_name().strip('\u2068\u2069')
            if actual != name or row.get_role()!=Atspi.Role.LIST_ITEM:
                raise RuntimeError((i,name,actual,row.get_role_name()))
        print('PASS AT-SPI order',rtl,flush=True)
        interactive_roles = {
            'push button', 'toggle button', 'check box', 'radio button', 'menu item',
            'check menu item', 'radio menu item', 'list item', 'table cell',
            'tree item', 'tab', 'combo box', 'text', 'entry', 'link', 'slider',
            'spin button',
        }
        unnamed = []
        seen = [0]
        def walk(node, depth=0):
            if node is None or depth > 20 or seen[0] >= 4096:
                return
            seen[0] += 1
            try:
                showing = node.get_state_set().contains(Atspi.StateType.SHOWING)
                role = node.get_role_name()
                name = node.get_name().strip()
            except Exception:
                return
            if showing and role in interactive_roles and not name:
                unnamed.append((role, depth))
            for i in range(min(512, node.get_child_count())):
                walk(node.get_child_at_index(i), depth + 1)
        walk(desktop)
        if unnamed:
            raise RuntimeError(("unnamed interactive AT-SPI elements", unnamed[:8]))
        print('PASS AT-SPI names', rtl, flush=True)
        for i in (0,120):
            row = table.get_child_at_index(i)
            actions = [row.get_action_name(j) for j in range(row.get_n_actions())]

            if not {'click','showMenu','setFocus'}.issubset(actions) or ('expand' in actions)!=(i==0):
                raise RuntimeError(actions)
        if not row.do_action(actions.index('setFocus')):
            raise RuntimeError('focus failed')
        until(lambda: row.get_state_set().contains(Atspi.StateType.FOCUSED))
        print('PASS offscreen focus',rtl,flush=True)
        folder = table.get_child_at_index(0)
        command = 'click' if rtl else 'expand'
        commands = [folder.get_action_name(j) for j in range(folder.get_n_actions())]
        if not folder.do_action(commands.index(command)):
            raise RuntimeError(command)
        until(lambda: table.get_child_count()==1 and 'inside.txt' in table.get_child_at_index(0).get_name())
        print('PASS open',command,flush=True)
        inside = table.get_child_at_index(0)
        actions = [inside.get_action_name(j) for j in range(inside.get_n_actions())]
        if not inside.do_action(actions.index('showMenu')):
            raise RuntimeError('menu dispatch')
        until(lambda: inside.get_state_set().contains(Atspi.StateType.SELECTED))
        until(lambda: visible_menu(desktop))
        print('PASS menu selection',rtl,flush=True)
        activate_named(desktop, Atspi.Role.MENU_ITEM, 'Properties')
        until(lambda: visible_named(desktop, Atspi.Role.PUSH_BUTTON, 'Extensions'))
        activate_named(desktop, Atspi.Role.PUSH_BUTTON, 'Close')
        until(lambda: not visible_named(desktop, Atspi.Role.PUSH_BUTTON, 'Extensions'))
        print('PASS AT-SPI properties',rtl,flush=True)
        source = home/'folder/inside.txt'
        renamed = source.with_name('renamed.txt')

        def named_row(path):
            for index in range(table.get_child_count()):
                item = table.get_child_at_index(index)
                if (item and item.get_role() == Atspi.Role.LIST_ITEM
                        and item.get_name().strip('\u2068\u2069') == path.name):
                    return item

        def single_row(path):
            if table.get_child_count() == 1:
                return named_row(path)

        def menu_action(path, name):
            item = until(lambda: named_row(path))
            commands = [item.get_action_name(j) for j in range(item.get_n_actions())]
            if not item.do_action(commands.index('showMenu')):
                raise RuntimeError(('menu dispatch', name))
            until(lambda: item.get_state_set().contains(Atspi.StateType.SELECTED))
            activate_named(desktop, Atspi.Role.MENU_ITEM, name)

        button = Atspi.Role.PUSH_BUTTON
        def enter_text(label, initial, target):
            field = until(lambda: visible_named(desktop, Atspi.Role.TEXT, label)
                          or visible_named(desktop, Atspi.Role.ENTRY, label))
            until(lambda: Atspi.Text.get_text(field, 0, -1) == initial)
            if not field.set_text_contents(target):
                raise RuntimeError(('AT-SPI EditableText rejected input', label))
            until(lambda: Atspi.Text.get_text(field, 0, -1) == target)

        def edit_name(label, initial, target, confirm, cancel_name, discard):
            enter_text(label, initial, target)
            # The main toolbar duplicates the inline confirmation label.
            cancel = until(lambda: visible_named(desktop, button, cancel_name))
            if discard:
                activate_named(cancel, button, cancel_name)
            else:
                parent = cancel.get_parent()
                for index in reversed(range(cancel.get_index_in_parent())):
                    sibling = parent.get_child_at_index(index)
                    if visible_named(sibling, button, confirm):
                        activate_named(sibling, button, confirm)
                        break
                else:
                    raise RuntimeError(('missing inline confirmation', confirm))
            until(lambda: not visible_named(desktop, button, cancel_name))

        for discard in (True, False):
            menu_action(source, 'Rename')
            edit_name('Object name', source.name, 'discarded.txt' if discard else renamed.name,
                      'Rename', 'Discard rename', discard)
            expected = source if discard else renamed
            until(lambda: expected.is_file() and single_row(expected))
            if set(source.parent.iterdir()) != {expected} or expected.read_bytes() != b'AT-SPI file':
                raise RuntimeError(('unexpected directory after rename', discard))
            print('PASS AT-SPI', 'discard rename' if discard else 'rename', rtl, flush=True)

        menu_action(renamed, 'Move to trash')
        trashed = root/'data/Trash/files'/renamed.name
        receipt = root/'data/Trash/info'/(renamed.name+'.trashinfo')
        until(lambda: not renamed.exists() and trashed.is_file() and receipt.is_file()
              and table.get_child_count() == 0)
        paths = [unquote(line[5:]) for line in receipt.read_text().splitlines() if line.startswith('Path=')]
        if paths != [str(renamed)]:
            raise RuntimeError('unexpected source in trash receipt')
        if trashed.read_bytes() != b'AT-SPI file':
            raise RuntimeError('unexpected trash contents')
        activate_named(desktop, Atspi.Role.PUSH_BUTTON, 'Restore from Trash')
        until(lambda: renamed.is_file() and not trashed.exists() and not receipt.exists()
              and single_row(renamed))
        if set(renamed.parent.iterdir()) != {renamed} or renamed.read_bytes() != b'AT-SPI file':
            raise RuntimeError('unexpected restored contents')
        print('PASS AT-SPI trash restore',rtl,flush=True)

        def undo_create(path, original, kind):
            before = original.stat()
            activate_named(desktop, button, "Undo create")
            until(lambda: not path.exists() and single_row(original)
                  and not visible_named(desktop, button, "Undo create"))
            after = original.stat()
            if (set(path.parent.iterdir()) != {original}
                    or (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino)
                    or original.read_bytes() != b"AT-SPI file"):
                raise RuntimeError(("unexpected directory after undo create", kind))
            if visible_named(desktop, button, "Redo all renames"):
                raise RuntimeError(("create undo exposed a batch rename replay", kind))
            print("PASS AT-SPI undo create", kind, rtl, flush=True)

        destination = renamed.parent/'Copied files'
        for discard in (True, False):
            activate_named(desktop, button, 'Create folder')
            edit_name('New folder name', 'New folder', 'Discarded' if discard else destination.name,
                      'Create folder', 'Discard folder creation', discard)
            if discard:
                until(lambda: single_row(renamed))
                if set(renamed.parent.iterdir()) != {renamed}:
                    raise RuntimeError('discarded folder was created')
                print('PASS AT-SPI discard folder', rtl, flush=True)
            else:
                until(lambda: destination.is_dir() and table.get_child_count() == 2
                      and named_row(destination) and named_row(renamed))
                if any(destination.iterdir()) or set(renamed.parent.iterdir()) != {renamed, destination}:
                    raise RuntimeError('unexpected contents after folder creation')
                print('PASS AT-SPI create folder', rtl, flush=True)

        undo_create(destination, renamed, "folder")
        activate_named(desktop, button, "Create folder")
        edit_name("New folder name", "New folder", destination.name,
                  "Create folder", "Discard folder creation", False)
        until(lambda: destination.is_dir() and table.get_child_count() == 2
              and named_row(destination) and named_row(renamed))
        if any(destination.iterdir()):
            raise RuntimeError("re-created folder was not empty")

        menu_action(renamed, 'Copy')
        until(lambda: not visible_menu(desktop))
        menu_action(destination, 'Paste into folder')
        copied = destination/renamed.name
        until(lambda: copied.is_file() and copied.read_bytes() == b'AT-SPI file')
        if (copied.is_symlink() or renamed.samefile(copied) or renamed.read_bytes() != b'AT-SPI file'
                or set(destination.iterdir()) != {copied}
                or set(renamed.parent.iterdir()) != {renamed, destination}):
            raise RuntimeError('paste did not create an independent copy')
        activate_named(desktop, button, "Close")
        until(lambda: not visible_named(desktop, button, "Close"))
        folder = until(lambda: named_row(destination))
        actions = [folder.get_action_name(i) for i in range(folder.get_n_actions())]
        if not folder.do_action(actions.index('expand')):
            raise RuntimeError('opening paste destination failed')
        until(lambda: single_row(copied))
        print('PASS AT-SPI copy into folder', rtl, flush=True)

        def press(name):
            activate_named(desktop, button, name)

        def rows(*paths):
            return match_rows(table, paths)

        def parent_rows():
            return rows(destination, renamed)

        press("Back")
        until(parent_rows)
        press("Forward")
        until(lambda: single_row(copied))
        print("PASS AT-SPI back forward", rtl, flush=True)

        draft = destination/"Draft 42.txt"
        for discard in (True, False):
            press("Create file")
            edit_name("New file name", "New file.txt", draft.name,
                      "Create file", "Discard file creation", discard)
            if discard:
                until(lambda: single_row(copied))
                if set(destination.iterdir()) != {copied}:
                    raise RuntimeError("discarded file was created")
                print("PASS AT-SPI discard file", rtl, flush=True)
            else:
                until(lambda: draft.is_file() and rows(draft, copied))
                if draft.is_symlink() or draft.stat().st_size or set(destination.iterdir()) != {draft, copied}:
                    raise RuntimeError("unexpected new file")
                print("PASS AT-SPI create file", rtl, flush=True)

        undo_create(draft, copied, "file")
        press("Create file")
        edit_name("New file name", "New file.txt", draft.name,
                  "Create file", "Discard file creation", False)
        until(lambda: draft.is_file() and rows(draft, copied))
        if draft.is_symlink() or draft.stat().st_size:
            raise RuntimeError("re-created file was not empty")

        def selection_action(name):
            press("Selection")
            activate_named(desktop, Atspi.Role.MENU_ITEM, name)
            until(lambda: not visible_menu(desktop))

        def expect_selection(action, *selected):
            until(lambda: match_rows(table, (draft, copied), selected))
            print("PASS AT-SPI selection", action, rtl, flush=True)

        selection_action("Select all")
        expect_selection("all", draft, copied)
        for option, pattern, expected in (
                ("Replace selection", "Draft ??.txt", (draft,)),
                ("Add", "ren*.txt", (draft, copied)),
                ("Subtract", "Draft*.txt", (copied,))):
            selection_action("Select by pattern…")
            enter_text("File name pattern", "*", pattern)
            press(option)
            press("Select")
            until(lambda: not visible_named(desktop, button, "Replace selection"))
            expect_selection(option, *expected)
        selection_action("Invert selection")
        expect_selection("invert", draft)
        selection_action("Deselect")
        expect_selection("clear")

        menu_action(draft, "Move to trash")
        until(lambda: not draft.exists() and (trashed.parent/draft.name).is_file() and single_row(copied))
        if set(destination.iterdir()) != {copied} or copied.read_bytes() != b"AT-SPI file":
            raise RuntimeError("trashing draft affected another file")
        print("PASS AT-SPI trash draft", rtl, flush=True)

        # Distinguish the copy from its namesake in the parent directory.
        cut = destination/"Relocated.txt"
        moved = destination.parent/cut.name
        menu_action(copied, "Rename")
        edit_name("Object name", copied.name, cut.name, "Rename", "Discard rename", False)
        until(lambda: cut.is_file() and single_row(cut))
        identity = cut.stat().st_ino
        menu_action(cut, "Cut")
        until(lambda: not visible_menu(desktop))
        press("Up")
        until(parent_rows)
        if set(destination.iterdir()) != {cut} or moved.exists():
            raise RuntimeError("cut moved the file before paste")
        print("PASS AT-SPI cut and up", rtl, flush=True)

        def verify_transfer(current, in_parent):
            expected = {destination, renamed}
            if in_parent:
                expected.add(current)
            if (set(destination.parent.iterdir()) != expected
                    or set(destination.iterdir()) != (set() if in_parent else {current})
                    or current.is_symlink() or current.stat().st_ino != identity
                    or current.read_bytes() != b"AT-SPI file"
                    or renamed.samefile(current) or renamed.read_bytes() != b"AT-SPI file"):
                raise RuntimeError(("unexpected move result", current.name, in_parent))

        press("Paste")
        until(lambda: moved.is_file() and not cut.exists() and rows(renamed, destination, moved))
        verify_transfer(moved, True)
        print("PASS AT-SPI paste move", rtl, flush=True)
        press("Undo move")
        until(lambda: cut.is_file() and not moved.exists() and parent_rows())
        verify_transfer(cut, False)
        print("PASS AT-SPI undo move", rtl, flush=True)

        press("Find in subfolders")
        press("Without index")
        missing = "Absent-42.txt"
        enter_text("Search by name", "", missing)
        until(lambda: visible_named(desktop, button, "Try again"))
        print("PASS AT-SPI empty search", rtl, flush=True)
        enter_text("Search by name", missing, cut.name)
        hit = f"{cut.name} — {destination}"
        until(lambda: visible_named(desktop, Atspi.Role.LIST_ITEM, hit))
        until(lambda: not visible_named(desktop, button, "Try again"))
        print("PASS AT-SPI recursive name search", rtl, flush=True)
        activate_named(desktop, Atspi.Role.LIST_ITEM, hit)
        until(lambda: not visible_named(desktop, Atspi.Role.LIST_ITEM, hit))
        result = until(lambda: single_row(cut))
        until(lambda: result.get_state_set().contains(Atspi.StateType.SELECTED))
        print("PASS AT-SPI reveal search result", rtl, flush=True)
        press("Back")
        until(parent_rows)
        verify_transfer(cut, False)
        print("PASS AT-SPI return after search", rtl, flush=True)

        # Repeat the paste with a pre-existing, unrelated file in the target.
        original = renamed.stat()
        menu_action(renamed, "Copy")
        until(lambda: not visible_menu(desktop))
        menu_action(destination, "Paste into folder")
        until(lambda: copied.is_file() and copied.read_bytes() == b"AT-SPI file")
        press("Report")
        press("Undo copy")
        until(lambda: visible_named(desktop, button, "Confirm undo copy"))
        if (set(destination.iterdir()) != {cut, copied} or copied.is_symlink()
                or copied.samefile(renamed) or copied.samefile(cut)
                or copied.read_bytes() != b"AT-SPI file"):
            raise RuntimeError("copy missing or changed before undo confirmation")
        print("PASS AT-SPI copy undo awaits confirmation", rtl, flush=True)
        press("Confirm undo copy")
        until(lambda: not copied.exists() and not visible_named(desktop, button, "Undoing…"))
        press("Close")
        until(lambda: not visible_named(desktop, button, "Close") and parent_rows())
        verify_transfer(cut, False)
        if renamed.stat().st_ino != original.st_ino or renamed.is_symlink():
            raise RuntimeError("undo copy replaced the source")
        print("PASS AT-SPI undo copy preserves source and sibling", rtl, flush=True)

        # Limit irreversible confirmation to this application's dialog.
        application = table.get_application()
        if not application or application.get_process_id() != app.pid:
            raise RuntimeError("unexpected application for permanent deletion")

        def trash_entries():
            return set(trashed.parent.iterdir()) | set(receipt.parent.iterdir())

        previous_trash = trash_entries()
        for choice in ("Cancel", "Delete forever"):
            menu_action(renamed, "Delete permanently…")
            confirm = until(lambda: visible_named(application, button, "Delete forever"))
            footer = confirm.get_parent()
            cancel = until(lambda: visible_named(footer, button, "Cancel"))
            until(lambda: cancel.get_state_set().contains(Atspi.StateType.FOCUSED))
            verify_transfer(cut, False)
            if renamed.stat().st_ino != original.st_ino or trash_entries() != previous_trash:
                raise RuntimeError("file changed before permanent deletion was confirmed")
            activate_named(footer, button, choice)
            until(lambda: not visible_named(application, button, "Delete forever"))
            if choice == "Cancel":
                until(parent_rows)
                verify_transfer(cut, False)
                if renamed.stat().st_ino != original.st_ino or trash_entries() != previous_trash:
                    raise RuntimeError("cancelling permanent deletion changed the source or trash")
                print("PASS AT-SPI cancel permanent deletion", rtl, flush=True)

        until(lambda: not renamed.exists() and single_row(destination))
        if (set(destination.parent.iterdir()) != {destination}
                or set(destination.iterdir()) != {cut} or cut.is_symlink()
                or cut.stat().st_ino != identity or cut.read_bytes() != b"AT-SPI file"
                or trash_entries() != previous_trash):
            raise RuntimeError("permanent deletion affected a sibling or used the trash")
        print("PASS AT-SPI permanent deletion bypasses trash", rtl, flush=True)

        # Use the home breadcrumb (not the toolbar's Home action), then inspect
        # virtual rows at both ends of a listing larger than the viewport.
        hidden = home / ".secret.txt"
        hidden.write_bytes(b"hidden fixture")
        press("home")

        def ordered(expected):
            if table.get_child_count() != len(expected):
                return False
            for index, name in enumerate(expected):
                item = table.get_child_at_index(index)
                if not item or item.get_name().strip("\u2068\u2069") != name:
                    return False
            return True

        until(lambda: ordered(names))
        print("PASS AT-SPI home breadcrumb", rtl, flush=True)
        for direction, order in (("descending", [names[0], *names[:0:-1]]), ("ascending", names)):
            press("Name")
            until(lambda: visible_named(desktop, button, "Sort: name, " + direction)
                  and ordered(order))
            print("PASS AT-SPI name sort", direction, rtl, flush=True)

        for show in (True, False):
            press("View: List")
            activate_named(desktop, Atspi.Role.MENU_ITEM, "View options")
            activate_named(desktop, Atspi.Role.MENU_ITEM, "Show hidden files")
            until(lambda: not visible_menu(desktop))
            if show:
                until(lambda: table.get_child_count() > len(names) and named_row(hidden))
            else:
                until(lambda: ordered(names))
            if hidden.read_bytes() != b"hidden fixture":
                raise RuntimeError("visibility command changed hidden file")
            print("PASS AT-SPI", "show hidden" if show else "hide hidden", rtl, flush=True)

        press("Filter this folder")
        enter_text("Filter by name…", "", "FILE11")
        until(lambda: ordered(names[-10:]) and visible_named(desktop, Atspi.Role.LABEL, "10 of 121"))
        print("PASS AT-SPI filter by name", rtl, flush=True)
        activate_named(desktop, Atspi.Role.CHECK_BOX, "Aa")
        until(lambda: table.get_child_count() == 0 and visible_named(desktop, button, "Clear filter"))
        print("PASS AT-SPI filter case sensitivity", rtl, flush=True)
        press("Clear filter")
        until(lambda: ordered(names) and not visible_named(desktop, button, "Clear filter"))
        until(lambda: named_row(home / "folder").get_state_set().contains(Atspi.StateType.SELECTED))
        print("PASS AT-SPI clear filter preserves selection", rtl, flush=True)


if len(sys.argv) == 5 and sys.argv[2] == "--km":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests/ui"))
    from hicsatspi.live import Recorder
    suite = sys.argv[3]
    if suite not in ("controls", "keys", "grid"):
        raise ValueError(suite)
    recorder = Recorder(Path(sys.argv[4]), Path(sys.argv[1]))
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp), 0, scroll=suite == "grid", keys_only=suite == "keys", recorder=recorder)
    sys.exit(0)

if sys.argv[1] == "--receive":
    drop_receiver()
    sys.exit(0)

if sys.argv[2:] == ["--activation"]:
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp), 0, check_activation=True)
    sys.exit(0)

if sys.argv[2:] == ["--keys"]:
    # Isolate AT-SPI subscriptions and proxy caches between compositor lifetimes.
    # A prior paste registers event listeners even after the first window closes.
    for direction in ("0", "1"):
        subprocess.run([sys.executable, "-B", __file__, sys.argv[1], "--keys-direction", direction],
                       check=True)
    sys.exit(0)

if len(sys.argv) == 4 and sys.argv[2] == "--keys-direction" and sys.argv[3] in ("0", "1"):
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp), int(sys.argv[3]), keys_only=True)
    coverage.verify(keys_only=True, directions=(int(sys.argv[3]),))
    sys.exit(0)

for direction in (0,1):
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp),direction)
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp), direction, scroll=True)


with tempfile.TemporaryDirectory() as tmp:
    run(Path(tmp),0,check_activation=True)

coverage.verify(keys_only=False)
