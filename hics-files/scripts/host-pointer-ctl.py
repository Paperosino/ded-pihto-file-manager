#!/usr/bin/env python3
"""Absolute host wayland pointer control for interoperability fixtures."""
import importlib.util, json, subprocess, sys, time
from pathlib import Path
spec = importlib.util.spec_from_file_location('p', Path(__file__).with_name('host-uinput-pointer.py'))
mod = importlib.util.module_from_spec(spec); spec.loader.exec_module(mod)

def clients():
    return {c['pid']: c for c in json.loads(subprocess.check_output(['hyprctl','clients','-j'], text=True))}

def move_abs(p, x, y, step=10):
    for _ in range(800):
        cx, cy = mod.cursor()
        dx, dy = x-cx, y-cy
        if abs(dx) <= 1 and abs(dy) <= 1:
            return cx, cy
        # A 1 px libevdev event is near 1 px on this host; large relative events
        # are accelerated, so use coarse travel then fine correction.
        # Relative pointer acceleration makes 10 px chunks overshoot near a window
        # edge; use single-pixel correction inside the near field.
        sx = max(-step, min(step, dx)) if abs(dx) > 20 else max(-1, min(1, dx))
        sy = max(-step, min(step, dy)) if abs(dy) > 20 else max(-1, min(1, dy))
        p.move(sx, sy)
    raise SystemExit(f'pointer did not reach target {x},{y} at {mod.cursor()}')

def main():
    op = sys.argv[1]
    p = mod.Pointer()
    try:
        if op == 'move':
            move_abs(p, int(sys.argv[2]), int(sys.argv[3]))
            print('pos', mod.cursor())
        elif op == 'click':
            move_abs(p, int(sys.argv[2]), int(sys.argv[3]))
            p.button(True); time.sleep(0.05); p.button(False)
            print('clicked', mod.cursor())
        elif op == 'drag':
            x1,y1,x2,y2 = map(int, sys.argv[2:6])
            move_abs(p, x1, y1)
            p.button(True); time.sleep(0.1)
            # threshold and motion, then a slower traversal
            move_abs(p, x1+30, y1, step=6)
            for i in range(1, 11):
                move_abs(p, x1 + (x2-x1)*i//10, y1 + (y2-y1)*i//10, step=20)
                time.sleep(0.03)
            time.sleep(0.3)
            p.button(False)
            print('dragged', mod.cursor())
        else:
            raise SystemExit('unknown op')
    finally:
        p.close()

if __name__ == '__main__':
    main()
