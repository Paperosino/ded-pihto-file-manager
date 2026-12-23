"""Start the real application on an isolated Sway seat without Hyprland IPC."""
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time

binary, output = map(Path, sys.argv[1:])
output.mkdir()
with tempfile.TemporaryDirectory(dir='/var/tmp/dpfm/tmp') as scratch:
    root = Path(scratch)
    home = root/'home'
    (home/'folder').mkdir(parents=True)
    (home/'file2.txt').write_text('second file')
    (home/'file10.txt').write_text('#!/bin/sh\n')
    config = root/'sway.conf'
    config.write_text('xwayland disable\noutput * mode 1280x800\ndefault_border none\n')
    env = dict(PATH=os.environ['PATH'], HOME=str(home), TMPDIR=scratch,
               XDG_CURRENT_DESKTOP='sway', XDG_SESSION_TYPE='wayland', XDG_RUNTIME_DIR=scratch,
               LANG='C.UTF-8', XDG_CONFIG_HOME=str(root/'config'), XDG_CACHE_HOME=str(root/'cache'),
               XDG_DATA_HOME=str(root/'data'), XDG_STATE_HOME=str(root/'state'),
               DBUS_SESSION_BUS_ADDRESS='unix:path='+scratch+'/missing')
    with (output/'server.log').open('w') as log:
        proc = sp.Popen(['sway','-c',str(config)], stderr=log, stdout=log,
                        env=dict(env,WLR_BACKENDS='headless',WLR_RENDERER='pixman',
                                 WLR_LIBINPUT_NO_DEVICES='1'))
        try:
            end = time.monotonic()+12
            while not (sockets := [p for p in root.glob('wayland-*') if p.is_socket()]):
                if time.monotonic() > end or proc.poll() is not None:
                    raise RuntimeError('private Sway failed to start')
                time.sleep(.025)
            [socket] = sockets
            frame = output/'views.png'
            result = sp.run([binary,'--smoke-test'], timeout=35, stderr=sp.PIPE,
                            env=dict(env,WAYLAND_DISPLAY=socket.name,QT_QPA_PLATFORM='wayland',
                                     QT_QUICK_BACKEND='software',HICS_FM_EXPECTED_ROWS='3',
                                     HICS_FM_SMOKE_VIEWS='1',HICS_FM_SMOKE_OUTPUT=str(frame)))
            (output/'app.log').write_bytes(result.stderr)
            if result.returncode or b'hics-fm-qml:' in result.stderr or not frame.read_bytes().startswith(b'\x89PNG\r\n\x1a\n'):
                raise RuntimeError('Sway application view probe failed')
            print('PASS native Sway views without Hyprland IPC')
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except sp.TimeoutExpired:
                proc.kill()
                proc.wait()
