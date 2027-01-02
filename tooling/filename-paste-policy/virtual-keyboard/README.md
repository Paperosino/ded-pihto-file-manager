# Persistent private virtual keyboard fixture

Adapted from horse-in-coat-shell `tests/fixtures/virtual-keyboard-stream.c`;
`virtual-keyboard.xml` is copied unchanged from the same source repository.
Both follow its GPLv3 license, preserved in COPYING. This is test input only,
using the public virtual-keyboard Wayland protocol, never a product service.

Build only under the operator's native QA lease, on disk, with
`TMPDIR=/var/tmp/dpfm/tmp` (run these commands inside this directory or copy the
sources to an owned disk-backed build directory):

```sh
wayland-scanner client-header virtual-keyboard.xml virtual-keyboard.h
wayland-scanner private-code virtual-keyboard.xml virtual-keyboard-protocol.c
cc virtual-keyboard-stream.c virtual-keyboard-protocol.c -o virtual-keyboard-stream $(pkg-config --cflags --libs wayland-client xkbcommon)
```

The keymap uses `mkostemp` in exactly that TMPDIR, checks directory and file
filesystems against tmpfs/ramfs, unlinks only its own generated name, writes the
complete keymap with EINTR handling and closes the descriptor after the protocol
roundtrip. No memfd, default `/tmp`, sleeps or one-shot keyboard are used.

Keep stdin open throughout the matrix. `ready` acknowledges a submitted keymap
and successful Wayland roundtrip; optional `key EVDEV_CODE 0|1` commands receive
`ok` after another roundtrip. EOF exits and destroys the device. The driver needs
no synthetic key presses: the persistent device provides the seat keyboard
capability before Qt peers bind it, permitting real `wl_keyboard.enter` focus.
Missing globals, invalid commands and protocol failures exit unsuccessfully.

This source change has not been compiled or run by its author. The operator must
build it and execute the complete Clipboard plus PRIMARY matrix; source presence
or the helper's `ready` alone is not a transport PASS.
