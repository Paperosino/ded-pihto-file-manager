"""Read the actual AT-SPI2 tree over a private bus and Wayland socket."""
from contextlib import ExitStack
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import time

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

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


def find(node, depth=0):
    if not node or depth > 16:
        return None
    if node.get_role() == Atspi.Role.TABLE and node.get_child_count() == 121:
        return node
    for i in range(node.get_child_count()):
        result = find(node.get_child_at_index(i), depth+1)
        if result:
            return result


def visible_menu(node, depth=0):
    if not node or depth > 16:
        return False
    if node.get_role() == Atspi.Role.MENU_ITEM and node.get_state_set().contains(Atspi.StateType.SHOWING):
        return True
    return any(visible_menu(node.get_child_at_index(i),depth+1) for i in range(node.get_child_count()))


def run(root, rtl):
    home = root/'home'
    for name in ('home', 'run', 'config', 'data', 'cache', 'state'):
        (root/name).mkdir(mode=0o700)
    (root/'config/rc.xml').write_text('<labwc_config/>')
    (home/'folder').mkdir()
    (home/'folder/inside.txt').touch()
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
        app = subprocess.Popen([sys.argv[1]], env=dict(env, QT_ACCESSIBILITY='1', QT_LINUX_ACCESSIBILITY_ALWAYS_ON='1',
            WAYLAND_DISPLAY='wayland-0', QT_QPA_PLATFORM='wayland', QT_QUICK_BACKEND='software',
            HICS_FM_FORCE_RTL=str(rtl), HICS_FM_UI_LANGUAGE='en'))
        stack.callback(stop,app)
        desktop = Atspi.get_desktop(0)
        table = until(lambda: find(desktop))
        for i,name in enumerate(names):
            row = table.get_child_at_index(i)
            actual = row.get_name().strip('\u2068\u2069')
            if actual != name or row.get_role()!=Atspi.Role.LIST_ITEM:
                raise RuntimeError((i,name,actual,row.get_role_name()))
        print('PASS AT-SPI order',rtl,flush=True)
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


for direction in (0,1):
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp),direction)
