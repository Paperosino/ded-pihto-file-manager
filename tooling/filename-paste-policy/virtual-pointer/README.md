# Persistent private virtual pointer fixture

Copied unchanged from horse-in-coat-shell `tests/fixtures/virtual-pointer.c` and
`wlr-virtual-pointer-unstable-v1.xml`; C source follows the source repository GPLv3
license (COPYING). The protocol XML preserves its own copyright/license notice.

Build only inside a disk-backed fixture directory, with TMPDIR=/var/tmp/dpfm/tmp:

```sh
wayland-scanner client-header wlr-virtual-pointer-unstable-v1.xml virtual-pointer.h
wayland-scanner private-code wlr-virtual-pointer-unstable-v1.xml virtual-pointer-protocol.c
cc virtual-pointer.c virtual-pointer-protocol.c -o virtual-pointer $(pkg-config --cflags --libs wayland-client)
```

Keep its stdin open for the entire test; `ready`, then `move X Y` and
`button 272 1` / `button 272 0`, each acknowledged by `ok` after a Wayland
roundtrip. Coordinates default to 1280x720. This is test input only.
