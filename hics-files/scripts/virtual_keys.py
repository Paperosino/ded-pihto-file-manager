"""Keyboard-only Wayland journeys against an independently launched application."""
from contextlib import ExitStack
import json
from urllib.parse import unquote
from gi.repository import Atspi, GLib
from atspi_coverage import coverage


def match_rows(table, paths, selected=None):
    """Match one exact listing in a single poll, regardless of sort order."""
    remaining = {path.name: path for path in paths}
    if len(remaining) != len(paths) or table.get_child_count() != len(paths):
        return False
    for i in range(len(paths)):
        item = table.get_child_at_index(i)
        if not item or item.get_role() != Atspi.Role.LIST_ITEM:
            return False
        path = remaining.pop((item.get_name() or "").strip("\u2068\u2069"), None)
        if path is None:
            return False
        if selected is not None:
            state = item.get_state_set()
            if not state or state.contains(Atspi.StateType.SELECTED) != (path in selected):
                return False
    return True


def trash_transition(source, trash, files, identities, *, restored):
    """K-06/K-07. The private fixture moves local files on one filesystem."""
    try:
        if {p.name for p in source.iterdir()} != (set(files) if restored else set()):
            return False
        for name, payload in files.items():
            original = source / name
            stored = trash / 'files' / name
            receipt = trash / 'info' / (name + '.trashinfo')
            current = original if restored else stored
            if (current.is_symlink() or not current.is_file()
                    or current.stat().st_ino != identities[name] or current.read_bytes() != payload):
                return False
            if stored.is_symlink() or receipt.is_symlink():
                return False
            if restored:
                if stored.exists() or receipt.exists():
                    return False
            elif not receipt.is_file() or [
                unquote(line[5:]) for line in receipt.read_text().splitlines() if line.startswith("Path=")
            ] != [str(original)]:
                return False
        return True
    except FileNotFoundError:
        # The worker may still be publishing or removing a receipt.
        return False


def exact_selection(table, expected, *, count=121, require_focus=False, observed=None):
    """K-09. Read selection and focus from the same state set per row."""
    if table.get_child_count() != count or any(i < 0 or i >= count for i in expected):
        return False
    focus_ok = not require_focus
    for i in range(count):
        item = table.get_child_at_index(i)
        if not item:
            return False
        state = item.get_state_set()
        if not state:
            return False
        selected = state.contains(Atspi.StateType.SELECTED)
        if selected and observed is not None:
            observed.append(i)
        if selected != (i in expected):
            return False
        focus_ok = focus_ok or state.contains(Atspi.StateType.FOCUSED)
    return focus_ok


def all_selected(table, *, require_focus=False):
    return exact_selection(table, range(121), require_focus=require_focus)


def intact_before_trash(source, trash, files, identities):
    """Check all four files at every boundary before confirmation."""
    if {p.name for p in source.iterdir()} != set(files):
        return False
    for name, payload in files.items():
        path = source / name
        if (path.is_symlink() or not path.is_file() or path.stat().st_ino != identities[name]
                or path.read_bytes() != payload):
            return False
    return all(not folder.exists() or not any(folder.iterdir())
               for folder in (trash / "files", trash / "info"))


def preview_list(frame, visible_named):
    """QuickView.qml exposes its own named list, distinct from the main table."""
    return (visible_named(frame, Atspi.Role.LIST, "Quick view: \u2068folder\u2069")
            or visible_named(frame, Atspi.Role.LIST, "Quick view: folder"))


def folder_preview(frame, visible_named):
    listing = preview_list(frame, visible_named)
    if not listing:
        return None
    child = (visible_named(listing, Atspi.Role.LIST_ITEM, "inside.txt")
             or visible_named(listing, Atspi.Role.LIST_ITEM, "\u2068inside.txt\u2069"))
    if child and child.get_state_set().contains(Atspi.StateType.SELECTED):
        return listing, child
    return None


def exercise(table, home, rtl, keyboard, until, visible_named, find, record=None):
    frame = table
    while frame.get_role() != Atspi.Role.FRAME:
        frame = frame.get_parent()
    app = frame.get_parent()
    views = home.parent / 'config/hics-fm/views.json'

    def report(case, **observed):
        if record is not None:
            record(case, observed)

    def label(node):
        return node.get_name().replace('\u2068', '').replace('\u2069', '')

    def key(code, *modifiers):
        for mod in modifiers:
            keyboard(f"key {mod} 1")
        try:
            keyboard(f"key {code} 1")
            keyboard(f"key {code} 0")
        finally:
            for mod in reversed(modifiers):
                keyboard(f"key {mod} 0")

    def focused(node):
        return node and node.get_state_set().contains(Atspi.StateType.FOCUSED)

    def field(node):
        if node.get_role() in (Atspi.Role.ENTRY, Atspi.Role.TEXT) and focused(node) and node.get_state_set().contains(Atspi.StateType.SHOWING):
            return node
        if node.get_role() != Atspi.Role.TABLE:
            for i in range(node.get_child_count()):
                found = field(node.get_child_at_index(i))
                if found:
                    return found

    def type_text(value):
        entry = until(lambda: field(app))
        if not entry.set_text_contents(value):
            raise RuntimeError(("cannot enter", entry.get_name()))
        until(lambda: Atspi.Text.get_text(entry, 0, -1) == value)
        return Atspi.Text.get_text(entry, 0, -1)

    def row(index):
        return table.get_child_at_index(index)

    def focus_after():
        # A modal can vanish before the deferred focus transfer reaches AT-SPI.
        # Record the observed row, including a failure, before the next gesture.
        import time
        end = time.monotonic() + 2
        while True:
            names = [label(row(i)) for i in range(table.get_child_count()) if focused(row(i))]
            if names or time.monotonic() >= end:
                return names
            time.sleep(.04)

    def selected():
        return [label(row(i)) for i in range(table.get_child_count())
                if row(i).get_state_set().contains(Atspi.StateType.SELECTED)]

    def contents(path):
        return {p.name: p.read_bytes().hex() for p in path.iterdir()}

    def folder():
        return table.get_child_count() == 7 and 'inside.txt' in row(6).get_name()

    def tabs():
        return json.loads(views.read_text()).get('paneSession', {}).get('tabs')

    def tab(index):
        session = tabs()
        return session and session[0] == index and len(session[1]) == 2

    ctrl, shift, alt = 29, 42, 56
    until(lambda: focused(row(0)))
    cycle = [tabs()]
    focus_cycle = []
    key(20, ctrl)
    until(lambda: tab(1))
    plus = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, 'New tab here'))
    strip_y = plus.get_extents(Atspi.CoordType.WINDOW).y
    cycle.append(tabs())
    key(38, ctrl)
    address = type_text(str(home / 'folder'))
    key(28)
    until(folder)
    report("K-04", entered=address == str(home / 'folder'), destination=label(table),
           rows=[label(row(i)) for i in range(table.get_child_count())])
    coverage.mark(rtl, 'K-04')
    print("PASS AT-SPI keyboard address", rtl, flush=True)
    key(15, ctrl)
    until(lambda: tab(0) and table.get_child_count() == 121)
    focus_cycle.append(focus_after())
    cycle.append(tabs())
    key(15, ctrl)
    until(lambda: tab(1) and folder())
    focus_cycle.append(focus_after())
    cycle.append(tabs())
    key(17, ctrl)
    until(lambda: table.get_child_count() == 121
          and (button := visible_named(frame, Atspi.Role.PUSH_BUTTON, 'New tab here'))
          and button.get_extents(Atspi.CoordType.WINDOW).y < strip_y)
    until(lambda: tabs() is None)
    focus_cycle.append(focus_after())
    cycle.append(tabs())
    # A single tab is omitted by remember_tabs. Never include private paths.
    report("K-10", sessions=[None if session is None else [session[0], len(session[1])]
                             for session in cycle], final_rows=table.get_child_count(), focused=focus_cycle)
    coverage.mark(rtl, 'K-10')
    print("PASS AT-SPI keyboard tab cycle", rtl, flush=True)
    key(102)
    until(lambda: focused(row(0)))
    key(30, ctrl)
    until(lambda: all_selected(table))
    before = selected()
    key(33, ctrl)
    type_text("file117")
    until(lambda: table.get_child_count() == 1 and 'file117.txt' in row(0).get_name())
    filtered = [label(row(i)) for i in range(table.get_child_count())]
    key(1)
    until(lambda: all_selected(table))
    restored = selected()
    # REQ-KBD, scenario 17: one Escape closes FilterBar and restores view focus.
    # A second Escape belongs to the view and would clear the selection.
    until(lambda: not visible_named(frame, Atspi.Role.TEXT, "Filter by name…")
          and all_selected(table, require_focus=True))
    report("K-09", before=before, filtered=filtered, restored=restored, focused=focus_after(),
           rows=table.get_child_count(), filter_open=bool(visible_named(frame, Atspi.Role.TEXT, "Filter by name…")))
    key(57, ctrl, shift)
    until(lambda: exact_selection(table, ()))
    coverage.mark(rtl, 'K-09')
    print("PASS AT-SPI keyboard filter escape", rtl, flush=True)

    def visit(path):
        key(38, ctrl)
        type_text(str(path))
        key(28)

    parent = home / 'folder'
    visit(parent)
    until(lambda: table.get_child_count() == 7 and focused(row(0)))
    key(102)
    until(lambda: row(0).get_state_set().contains(Atspi.StateType.SELECTED))
    # §13. Cross the anchor in both directions, then restore K-02's start.
    for code, modifier, cursor, selection in (
            (108, (), 1, (1,)), (108, (), 2, (2,)),
            (107, (shift,), 6, range(2, 7)), (102, (shift,), 0, range(3)),
            (108, (shift,), 1, (1, 2)), (103, (shift,), 0, range(3)),
            (102, (), 0, (0,))):
        key(code, *modifier)
        until(lambda: exact_selection(table, selection, count=7) and focused(row(cursor)))
    print("PASS AT-SPI keyboard anchored range reversal", rtl, flush=True)
    for i in range(1, 5):
        key(108)
        until(lambda: focused(row(i)))
    current = next(i for i in range(table.get_child_count()) if focused(row(i)))
    chosen = label(row(current))
    def returned_to_chosen():
        if table.get_child_count() != 7:
            return False
        item = row(current)
        if not item:
            return False
        # A rebuilt virtual row can reuse an AT-SPI path. Query the provider
        # for both the current label and focus instead of trusting cached state.
        item.clear_cache()
        return label(item) == chosen and focused(item)

    for attempt in range(3):
        key(28)
        until(lambda: table.get_child_count() == 1 and 'proof.txt' in row(0).get_name())
        crumb = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, chosen))
        if not attempt:
            report("K-02", ordinal=current + 1, chosen=chosen, breadcrumb=label(crumb),
                   opened=label(table), children=[label(row(i)) for i in range(table.get_child_count())])
            coverage.mark(rtl, 'K-02')
        key(103, alt)
        until(returned_to_chosen)
        if not attempt:
            report("K-03", parent=label(table), current=label(row(current)), focused=focused(row(current)))
            coverage.mark(rtl, 'K-03')
    print("PASS AT-SPI keyboard enter and return", rtl, flush=True)
    key(60)
    type_text("renamed")
    key(28)
    until(lambda: (parent / 'renamed/proof.txt').read_bytes() == b'proof'
          if (parent / 'renamed/proof.txt').exists() else False)
    until(lambda: focused(row(5)) and 'renamed' in row(5).get_name())
    report("K-05", old_exists=(parent / chosen).exists(), current=label(row(5)),
           focused=focused(row(5)), contents=contents(parent / 'renamed'))
    coverage.mark(rtl, 'K-05')
    print("PASS AT-SPI keyboard rename", rtl, flush=True)

    # Keep destructive operations in a private directory with known identities.
    source = parent / 'dir0'
    files = {f'part{i}': f'payload {i}'.encode() for i in range(3)}
    for name, payload in files.items():
        (source / name).write_bytes(payload)
    visit(source)
    until(lambda: table.get_child_count() == 3 and 'part0' in row(0).get_name())
    key(102)
    until(lambda: focused(row(0)) and row(0).get_state_set().contains(Atspi.StateType.SELECTED))

    def paste(destination, count):
        # The successful dialog can disappear between two AT-SPI polls.
        # Subscribe before Ctrl+V and retain only copy-specific phase labels.
        phases = []

        def changed(event, *_):
            text = event.any_data
            if (isinstance(text, str) and event.source.get_application() == app
                    and (text in ("Checking sources and destination…", "Copying…", "Copy finished")
                         or text.startswith("Processed ") and " · Copied " in text)):
                phases.append(text)

        def closed():
            context = GLib.MainContext.default()
            while context.pending():
                context.iteration(False)
            return not any(visible_named(app, Atspi.Role.LABEL, name) for name in
                           ("Checking sources and destination…", "Copying…", "Copy finished"))

        listener = Atspi.EventListener.new(changed)
        with ExitStack() as subscriptions:
            for signal in ("object:property-change:accessible-name", "object:announcement"):
                if not listener.register(signal):
                    raise RuntimeError(("cannot observe copy progress", signal))
                subscriptions.callback(listener.deregister, signal)
            key(47, ctrl)
            until(lambda: table.get_child_count() == count and len(list(destination.iterdir())) == count)
            until(closed)
            return dict(phases=phases, closed=closed(), target=contents(destination))

    key(25, ctrl, shift)
    type_text('copy')
    command = until(lambda: visible_named(app, Atspi.Role.PUSH_BUTTON, 'Copy')).get_name()
    key(28)
    until(lambda: not visible_named(app, Atspi.Role.TEXT, "Search commands"))
    visit(parent / 'dir1')
    until(lambda: table.get_child_count() == 0)
    until(lambda: visible_named(frame, Atspi.Role.LABEL, "Empty folder"))
    copied = paste(parent / 'dir1', 1)
    if copied['target'] != {'part0': files['part0'].hex()}:
        raise RuntimeError("palette copy changed the payload")
    report("K-13", command=command, target=copied['target'])
    coverage.mark(rtl, 'K-13')
    print("PASS AT-SPI keyboard palette copy", rtl, flush=True)

    visit(source)
    until(lambda: table.get_child_count() == 3 and 'part0' in row(0).get_name())
    for _ in range(3):
        key(108, shift)
    until(lambda: [i for i in range(3) if row(i).get_state_set().contains(Atspi.StateType.SELECTED)] == [0, 1, 2])
    selection = selected()
    if record is None:
        # Keep Ctrl+C → Ctrl+L free of observer setup and teardown round trips.
        key(46, ctrl)
    else:
        # Observe publication in the source view before changing the address.
        # An acknowledged key event alone does not establish clipboard ownership.
        published = []
        def on_copy(event, *_):
            if event.any_data == "Copied 3 items to the clipboard" and event.source.get_application() == app:
                published.append(event.any_data)

        def publication_seen():
            context = GLib.MainContext.default()
            while context.pending():
                context.iteration(False)
            return bool(published)

        listener = Atspi.EventListener.new(on_copy)
        with ExitStack() as subscriptions:
            for signal in ("object:property-change:accessible-name", "object:announcement"):
                if not listener.register(signal):
                    raise RuntimeError(("cannot observe clipboard publication", signal))
                subscriptions.callback(listener.deregister, signal)
            key(46, ctrl)
            until(publication_seen)
            print("PASS AT-SPI range clipboard publication", rtl, flush=True)
    target = parent / 'dir2'
    visit(target)
    until(lambda: table.get_child_count() == 0)
    until(lambda: visible_named(frame, Atspi.Role.LABEL, "Empty folder"))
    copied = paste(target, 3)
    if copied['target'] != {name: data.hex() for name, data in files.items()}:
        raise RuntimeError("range copy changed the payload")
    if record is not None:
        report("K-08", publication=published[0], selected=selection, source=contents(source), **copied)
    coverage.mark(rtl, 'K-08')
    print("PASS AT-SPI keyboard range paste", rtl, flush=True)
    (target / '.hidden').write_bytes(b'hidden')

    def hidden():
        return any(label(row(i)) == '.hidden' for i in range(table.get_child_count()))

    def stored():
        records = json.loads(views.read_text()).get('views', {})
        return records.get(target.as_uri(), records.get(str(target), {})).get('showHidden')

    visible = tuple(target / name for name in files)
    with_hidden = (*visible, target / '.hidden')
    until(lambda: match_rows(table, visible))
    visibility = [hidden()]
    key(35, ctrl)
    until(lambda: match_rows(table, with_hidden))
    visibility.append(hidden())
    visit(parent)
    until(lambda: table.get_child_count() == 7)
    visit(target)
    until(lambda: match_rows(table, with_hidden))
    visibility.append(hidden())
    until(lambda: stored() is True)
    persisted = [stored()]
    key(35, ctrl, shift)
    until(lambda: match_rows(table, visible))
    visibility.append(hidden())
    visit(parent)
    until(lambda: table.get_child_count() == 7)
    visit(target)
    until(lambda: match_rows(table, visible))
    visibility.append(hidden())
    until(lambda: stored() is False)
    persisted.append(stored())
    if (target / '.hidden').read_bytes() != b'hidden':
        raise RuntimeError("visibility shortcut changed the hidden file")
    report("K-14", visibility=visibility, persisted=persisted)
    coverage.mark(rtl, 'K-14')
    print("PASS AT-SPI keyboard hidden chords", rtl, flush=True)
    visit(parent)
    until(lambda: table.get_child_count() == 7)
    key(4, ctrl)

    def column(name):
        return visible_named(frame, Atspi.Role.LIST_ITEM, "\u2068" + name + "\u2069")

    until(lambda: column('dir0'))
    key(102)
    until(lambda: focused(column('dir0')))
    focus = [label(column("dir0"))]
    key(106)
    until(lambda: column('part0'))
    key(102)
    until(lambda: focused(column('part0')))
    focus.append(label(column("part0")))
    key(105)
    until(lambda: focused(column('dir0')))
    focus.append(label(column("dir0")))
    # Left only moves focus. Selecting a file closes the child column.
    key(107)
    until(lambda: focused(column('inside.txt')) and not column('part0'))
    focus.append(label(column("inside.txt")))
    report("K-15", focus=focus, previous_child_visible=bool(column('part0')))
    coverage.mark(rtl, 'K-15')
    key(3, ctrl)
    table = until(lambda: find(frame, count=7))
    print("PASS AT-SPI keyboard Miller columns", rtl, flush=True)
    visit(source)
    until(lambda: table.get_child_count() == 3 and 'part0' in row(0).get_name())
    files["part3"] = b"payload 3"
    (source / "part3").write_bytes(files["part3"])
    until(lambda: table.get_child_count() == 4)
    identities = {p.name: p.stat().st_ino for p in source.iterdir()}
    key(30, ctrl)
    until(lambda: all(row(i).get_state_set().contains(Atspi.StateType.SELECTED) for i in range(4)))
    trash_selection = selected()
    trash = home.parent / 'data/Trash'
    intact = []

    def checkpoint(stage):
        if not intact_before_trash(source, trash, files, identities):
            raise RuntimeError(f"source or trash changed {stage}")
        intact.append(stage)

    key(111)
    # Prior builds moved the whole selection without asking. Keep collecting
    # Undo observations in that case, but the K-06 input oracle rejects it.
    def confirmation():
        return visible_named(frame, Atspi.Role.PUSH_BUTTON, "Move to trash")

    def cancel_focused():
        confirm = confirmation()
        return confirm and focused(visible_named(confirm.get_parent(), Atspi.Role.PUSH_BUTTON, "Cancel"))

    until(lambda: not list(source.iterdir()) or confirmation())
    confirmed = False
    if confirmation():
        until(cancel_focused)
        checkpoint("before Escape")
        key(1)
        until(lambda: not confirmation() and any(focused(row(i)) for i in range(4)))
        checkpoint("after Escape")
        key(111)
        until(cancel_focused)
        key(15)
        until(lambda: focused(confirmation()))
        checkpoint("before Enter")
        key(28)
        confirmed = True
    until(lambda: table.get_child_count() == 0
          and trash_transition(source, trash, files, identities, restored=False))
    until(lambda: visible_named(frame, Atspi.Role.LABEL, "Empty folder"))
    restore = until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, 'Restore from Trash'))
    report("K-06", intact=intact, confirmed=confirmed, restore=label(restore), selected=trash_selection, source=contents(source), rows=table.get_child_count(),
           trashed=contents(trash / 'files'), metadata=sorted(p.name for p in (trash / 'info').iterdir()))
    if not confirmed:
        raise RuntimeError("K-06 missing confirmation")
    coverage.mark(rtl, 'K-06')
    print("PASS AT-SPI keyboard trash all", rtl, flush=True)
    key(44, ctrl)
    paths = tuple(source / name for name in files)
    until(lambda: match_rows(table, paths)
          and trash_transition(source, trash, files, identities, restored=True))
    report("K-07", restored=contents(source), rows=table.get_child_count(),
           same_identity={p.name: p.stat().st_ino for p in source.iterdir()} == identities,
           trash=contents(trash / 'files'), metadata=sorted(p.name for p in (trash / 'info').iterdir()))
    coverage.mark(rtl, 'K-07')
    print("PASS AT-SPI keyboard trash undo", rtl, flush=True)
