"""Keyboard-only Wayland journeys against an independently launched application."""
import json
from gi.repository import Atspi


def exercise(table, home, rtl, keyboard, until, visible_named, find):
    frame = table
    while frame.get_role() != Atspi.Role.FRAME:
        frame = frame.get_parent()
    app = frame.get_parent()
    views = home.parent / 'config/hics-fm/views.json'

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

    def row(index):
        return table.get_child_at_index(index)

    def folder():
        return table.get_child_count() == 7 and 'inside.txt' in row(6).get_name()

    def tab(index):
        session = json.loads(views.read_text()).get('paneSession', {}).get('tabs')
        return session and session[0] == index and len(session[1]) == 2

    ctrl, shift, alt = 29, 42, 56
    until(lambda: focused(row(0)))
    key(20, ctrl)
    until(lambda: tab(1))
    key(38, ctrl)
    type_text(str(home / 'folder'))
    key(28)
    until(folder)
    print("PASS AT-SPI keyboard address", rtl, flush=True)
    key(15, ctrl)
    until(lambda: tab(0) and table.get_child_count() == 121)
    key(15, ctrl)
    until(lambda: tab(1) and folder())
    key(17, ctrl)
    until(lambda: table.get_child_count() == 121 and not visible_named(frame, Atspi.Role.PUSH_BUTTON, 'Open in new tab'))
    print("PASS AT-SPI keyboard tab cycle", rtl, flush=True)
    key(102)
    until(lambda: focused(row(0)))
    key(30, ctrl)
    until(lambda: row(0).get_state_set().contains(Atspi.StateType.SELECTED))
    key(33, ctrl)
    type_text("file117")
    until(lambda: table.get_child_count() == 1 and 'file117.txt' in row(0).get_name())
    key(1)
    until(lambda: table.get_child_count() == 121 and row(0).get_state_set().contains(Atspi.StateType.SELECTED))
    # First Escape clears the text. The second closes the empty bar.
    key(1)
    until(lambda: not visible_named(frame, Atspi.Role.TEXT, "Filter by name…")
          and any(focused(row(i)) for i in range(table.get_child_count())))
    key(57, ctrl, shift)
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
    for i in range(1, 6):
        key(108)
        until(lambda: focused(row(i)))
    for _ in range(3):
        key(28)
        until(lambda: table.get_child_count() == 1 and 'proof.txt' in row(0).get_name())
        until(lambda: visible_named(frame, Atspi.Role.PUSH_BUTTON, 'dir5'))
        key(103, alt)
        until(lambda: table.get_child_count() == 7 and focused(row(5)))
    print("PASS AT-SPI keyboard enter and return", rtl, flush=True)
    key(60)
    type_text("renamed")
    key(28)
    until(lambda: (parent / 'renamed/proof.txt').read_bytes() == b'proof'
          if (parent / 'renamed/proof.txt').exists() else False)
    until(lambda: focused(row(5)) and 'renamed' in row(5).get_name())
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
    key(25, ctrl, shift)
    type_text('copy')
    until(lambda: visible_named(app, Atspi.Role.PUSH_BUTTON, 'Copy'))
    key(28)
    until(lambda: not visible_named(app, Atspi.Role.TEXT, "Search commands"))
    visit(parent / 'dir1')
    until(lambda: table.get_child_count() == 0)
    until(lambda: visible_named(frame, Atspi.Role.LABEL, "Empty folder"))
    key(47, ctrl)
    until(lambda: table.get_child_count() == 1 and (parent / 'dir1/part0').read_bytes() == files['part0'])
    until(lambda: visible_named(app, Atspi.Role.LABEL, "Copy finished"))
    until(lambda: visible_named(app, Atspi.Role.PUSH_BUTTON, "Close"))
    key(1)
    until(lambda: not visible_named(app, Atspi.Role.PUSH_BUTTON, "Close"))
    print("PASS AT-SPI keyboard palette copy", rtl, flush=True)

    visit(source)
    until(lambda: table.get_child_count() == 3 and 'part0' in row(0).get_name())
    for _ in range(3):
        key(108, shift)
    until(lambda: [i for i in range(3) if row(i).get_state_set().contains(Atspi.StateType.SELECTED)] == [0, 1, 2])
    key(46, ctrl)
    target = parent / 'dir2'
    visit(target)
    until(lambda: table.get_child_count() == 0)
    until(lambda: visible_named(frame, Atspi.Role.LABEL, "Empty folder"))
    key(47, ctrl)
    until(lambda: table.get_child_count() == 3 and
          {p.name: p.read_bytes() for p in target.iterdir()} == files)
    until(lambda: visible_named(app, Atspi.Role.LABEL, "Copy finished"))
    until(lambda: visible_named(app, Atspi.Role.PUSH_BUTTON, "Close"))
    key(1)
    until(lambda: not visible_named(app, Atspi.Role.PUSH_BUTTON, "Close"))
    print("PASS AT-SPI keyboard range paste", rtl, flush=True)
    (target / '.hidden').write_bytes(b'hidden')
    key(35, ctrl)
    until(lambda: table.get_child_count() == 4 and any('.hidden' in row(i).get_name() for i in range(4)))
    visit(parent)
    until(lambda: table.get_child_count() == 7)
    visit(target)
    until(lambda: table.get_child_count() == 4 and any('.hidden' in row(i).get_name() for i in range(4)))
    key(35, ctrl, shift)
    until(lambda: table.get_child_count() == 3)
    print("PASS AT-SPI keyboard hidden chords", rtl, flush=True)
    visit(parent)
    until(lambda: table.get_child_count() == 7)
    key(4, ctrl)

    def column(name):
        return visible_named(frame, Atspi.Role.LIST_ITEM, "\u2068" + name + "\u2069")

    until(lambda: column('dir0'))
    key(102)
    until(lambda: focused(column('dir0')))
    key(106)
    until(lambda: column('part0'))
    key(102)
    until(lambda: focused(column('part0')))
    key(105)
    until(lambda: focused(column('dir0')))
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
    key(111)
    trash = home.parent / 'data/Trash'
    until(lambda: table.get_child_count() == 0 and not list(source.iterdir())
          and all((trash / 'files' / name).is_file()
                  and (trash / 'files' / name).read_bytes() == payload
                  and (trash / 'info' / (name + '.trashinfo')).is_file()
                  for name, payload in files.items()))
    until(lambda: visible_named(app, Atspi.Role.PUSH_BUTTON, 'Restore from Trash'))
    print("PASS AT-SPI keyboard trash all", rtl, flush=True)
    key(44, ctrl)
    until(lambda: table.get_child_count() == 4 and all(
        (source / name).is_file() and (source / name).read_bytes() == payload
        and (source / name).stat().st_ino == identities[name]
        and not (trash / 'info' / (name + '.trashinfo')).exists()
        for name, payload in files.items()))
    print("PASS AT-SPI keyboard trash undo", rtl, flush=True)
