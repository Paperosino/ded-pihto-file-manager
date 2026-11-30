# Private PRIMARY component gate

This is component transport acceptance, not application GUI acceptance. The same
`scripts/native-filename-clipboard-smoke.py` supports Weston (default; existing
`--module` and `--weston-prefix`) and `--backend labwc`. Default `--mode all`
requires both Clipboard and PRIMARY; `--mode clipboard` remains separately scoped.

## Build provenance (operator only)

Use labwc upstream tag 0.20.3, annotated tag object
`4a776b4514cf0e8d44b2ffbf4980d0c2a2e37d42`, peeled source commit
`e0a3970b0c70e321814e8004ff7c6dbc7aeaf884` from
https://github.com/labwc/labwc. Verify source provenance before building.
Use the verified official-distribution wlroots 0.20.2 package, extracted privately;
never install it or change host shared libraries. Resolve actual ELF dependencies
from the private binary and library files rather than installing a desktop stack.

Run with `TMPDIR=/var/tmp/dpfm/tmp`, source/build/prefix all on disk:

```sh
PKG_CONFIG_PATH="$private_root/usr/lib/pkgconfig" \
  meson setup "$build" "$source" --prefix="$prefix" \
    -Dxwayland=disabled -Dman-pages=disabled -Dlabnag=disabled \
    -Dsystemd-session=disabled -Dtest=disabled \
    -Dsvg=disabled -Dicon=disabled -Dnls=disabled
meson compile -C "$build"
```

This is a build plan, not evidence of a successful build. No installation is
required: pass the build's `labwc` executable directly. `-Dxwayland=disabled`
is mandatory: the normal package creates X11 sockets even with lazy Xwayland.
`WLR_XWAYLAND=/bin/false` does not prevent those socket creations.

Record an operator-produced manifest (replace binary hash with measured value):

```json
{
  "schema": 1,
  "source": {
    "url": "https://github.com/labwc/labwc",
    "version": "0.20.3",
    "commit": "e0a3970b0c70e321814e8004ff7c6dbc7aeaf884"
  },
  "features": {"xwayland": false},
  "mesonOptions": {"xwayland": "disabled"},
  "binarySha256": "MEASURE_ACTUAL_BINARY_SHA256"
}
```

Preserve actual Meson introspection/configuration and source/package verification
alongside the manifest. The driver checks this manifest and binary hash before
launch, then requires `labwc --version` to report `-xwayland`. This version branch
exits in argument parsing before session/compositor initialization. The manifest
is operator provenance, not an independent cryptographic attestation of build flags.

## Run contract

Add these arguments to the existing driver invocation:

```sh
--backend labwc --labwc "$build/labwc" --labwc-manifest "$manifest" \
--labwc-library-path "$private_root/usr/lib" --virtual-pointer "$pointer" \
--virtual-keyboard "$keyboard"
```

Build the pointer using the adjacent `virtual-pointer/README.md`. The driver keeps
one pointer connection alive throughout the matrix. Build the persistent keyboard
using `virtual-keyboard/README.md`; `--virtual-keyboard` is required for labwc.
The driver starts both devices and waits for their `ready` roundtrip before
launching either Qt peer, then retains both connections through all cases.
The keyboard keymap uses only verified disk-backed TMPDIR, never memfd.
A headless pointer alone does not provide a seat keyboard capability. Both endpoints are shown
fullscreen, paint sequence must advance after show acknowledgment, then Qt's own
Wayland display roundtrip is acknowledged. Geometry must be 1280x720. Pointer
motion/click at (20,640) focuses blank space outside the probe's 100px-high text
input, preserving prepared selection. After the click, both endpoints report the current
`QWindow::isActive()` in the sync response: an already active Qt window need
not emit another `activeChanged(true)`. A false state still requires a native
activation event and a true synchronized state before admission. The prepared
range and active admission assertions remain mandatory. Native `wl_keyboard.enter` is required in
both protocol traces; stock peer must report `hicsClipboardExtension=false` and
probe must report native v2. Each mode checks exact UTF-8 normalization, the 255
byte basename bound with preserved `.txt`, and exact Undo.

Environment is constructed without inheriting host compositor/display/activation
variables. Headless/pixman are explicit; configuration and empty environment,
autostart, shutdown, xinitrc live under the private output. Activation updates are
disabled. D-Bus addresses explicitly point to absent private sockets; there is no
`dbus-run-session`. No physical input backend/DRM session is selected. Processes
are owned process groups, stopped in reverse order; evidence includes protocol
logs, hashes, commands, endpoint events and case results.

A source plan, valid manifest or syntax check is not runtime PASS. Only a fresh
operator execution under the native lease can provide that evidence.
