#!/usr/bin/env python3
"""REQ-OPS-147: real Wayland clipboard and DnD interoperability in both directions."""
import argparse, subprocess, sys
from pathlib import Path
root = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--output', type=Path, required=True)
p.add_argument('--weston-prefix', type=Path, default=Path('/var/tmp/dpfm/native-input-runtime/weston/usr'))
p.add_argument('--qt-wayland-runtime', type=Path, default=Path('/var/tmp/dpfm/v61/qt/runtime'))
p.add_argument('--module', type=Path, default=Path('/var/tmp/dpfm/native-background-input/native-input.so'))
p.add_argument('--peer', type=Path)
a = p.parse_args()
out = a.output.resolve()
if not str(out).startswith('/var/tmp/dpfm/') or out.exists():
    raise SystemExit('fresh /var/tmp/dpfm output required')
# external GTK source -> product (host Hyprland)
subprocess.run([sys.executable, '-B', str(root/'scripts/host-interprogram-dnd.py'),
                '--binary', str(a.binary), '--output', str(out/'host')], check=True)
# product -> external GTK target and independent clipboard peer (private Weston)
subprocess.run([sys.executable, '-B', str(root/'scripts/native-background-input-smoke.py'),
                '--binary', str(a.binary), '--module', str(a.module),
                '--weston-prefix', str(a.weston_prefix), '--qt-wayland-runtime', str(a.qt_wayland_runtime),
                '--output', str(out/'native'), '--drop', 'external'], check=True)
if a.peer is None:
    a.peer = out/'native-clipboard-peer'
    flags = subprocess.check_output(['pkg-config','--cflags','--libs','Qt6Gui','wayland-client'], text=True)
    subprocess.run(['c++','-std=c++23','-fPIC',str(root/'scripts/native-clipboard-peer.cpp'),
                    '-o',str(a.peer),*flags.split()], check=True)
subprocess.run([sys.executable, '-B', str(root/'scripts/native-clipboard-smoke.py'), '--protocol-log',
                '--binary', str(a.binary), '--output', str(out/'clipboard'),
                '--peer-binary', str(a.peer), '--weston-prefix', str(a.weston_prefix),
                '--qt-wayland-runtime', str(a.qt_wayland_runtime)], check=True)
print('PASS: external DnD both directions and independent clipboard peer', out)
