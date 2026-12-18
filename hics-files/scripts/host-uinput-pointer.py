#!/usr/bin/env python3
"""Minimal single-use Wayland pointer injector for host-Wayland interoperability tests."""
import fcntl, os, struct, sys, time

UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_RELBIT = 0x40045564, 0x40045565, 0x40045566
UI_DEV_CREATE, UI_DEV_DESTROY = 0x5501, 0x5502
EV_SYN, EV_KEY, EV_REL = 0, 1, 2
SYN_REPORT, BTN_LEFT, REL_X, REL_Y = 0, 0x110, 0, 1


class Pointer:
    def __init__(self):
        self.fd = os.open('/dev/uinput', os.O_WRONLY | os.O_NONBLOCK)
        for code in (EV_KEY, EV_REL):
            fcntl.ioctl(self.fd, UI_SET_EVBIT, code)
        for code in (BTN_LEFT,):
            fcntl.ioctl(self.fd, UI_SET_KEYBIT, code)
        for code in (REL_X, REL_Y):
            fcntl.ioctl(self.fd, UI_SET_RELBIT, code)
        setup = struct.pack('<80sHHHHI' + 'i' * 256,
                            b'hics-host-test-pointer', 0, 0, 0, 0, 0, *([0] * 256))
        os.write(self.fd, setup)
        fcntl.ioctl(self.fd, UI_DEV_CREATE)
        time.sleep(0.5)

    def event(self, etype, code, value):
        os.write(self.fd, struct.pack('llHHi', 0, 0, etype, code, value))

    def sync(self):
        self.event(EV_SYN, SYN_REPORT, 0)

    def move(self, dx, dy):
        while dx or dy:
            x = max(-20, min(20, dx))
            y = max(-20, min(20, dy))
            if x:
                self.event(EV_REL, REL_X, x)
            if y:
                self.event(EV_REL, REL_Y, y)
            self.sync()
            dx -= x
            dy -= y
            time.sleep(0.002)

    def button(self, down):
        self.event(EV_KEY, BTN_LEFT, 1 if down else 0)
        self.sync()

    def close(self):
        try:
            fcntl.ioctl(self.fd, UI_DEV_DESTROY)
        finally:
            os.close(self.fd)


def cursor():
    import subprocess
    out = subprocess.check_output(['hyprctl', 'cursorpos'], text=True)
    return tuple(int(float(v)) for v in out.replace(',', ' ').split()[:2])


if __name__ == '__main__':
    p = Pointer()
    try:
        start = cursor()
        p.move(int(sys.argv[1]), int(sys.argv[2]))
        time.sleep(0.2)
        print(start, cursor())
    finally:
        p.close()
