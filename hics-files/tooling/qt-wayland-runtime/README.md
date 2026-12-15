# Private Qt Wayland clipboard extension v2

The builder selects the pinned QtBase revision for the installed Qt version.

| Host Qt | QtBase release commit |
|---|---|
| 6.12.0 | `025bdad181de241e81bf853c8a2d7bf3d19261a9` |
| 6.12.1 | `5af1a37e31a869cd6eb8a73d82e2c71a450e6634` |

Both releases use the same v2 patch. Use a fresh work directory after a Qt
update or when migrating an older build without a qtbase.commit marker.
The validator rejects mismatched host and runtime patch versions.
It does not change the application's general Qt 6.9 minimum into a claim that
unpatched Qt 6.9 provides asynchronous foreign clipboard receive.

Build without installing or replacing a system file. The builder validates the
existing parent filesystem before creating work/cache/temp data; `/tmp`, tmpfs
and ramfs are refused. Its subprocesses inherit a verified disk TMPDIR:

```sh
TMPDIR=/var/tmp/dpfm/tmp python3 tooling/qt-wayland-runtime/build.py --work /var/tmp/dpfm/hics-qt-wayland-v2-$(pkg-config --modversion Qt6Gui) --jobs 2
```

Requires exact-version installed Qt Core/Gui private development packages,
Qt BuildInternals/WaylandScannerTools/OpenGL development packages, CMake,
Ninja, a C++ compiler and Wayland/EGL development files. An optional
`--source-archive /path/to/qtbase.tar.gz` reuses the pinned checksum-verified
archive. The work directory must be private. Existing build/cache is retained.
Staging writes same-directory temporary files, flushes/fsyncs them and atomically
replaces each library/plugin pathname; it never truncates an existing mapped ELF.
The manifest is atomically published last. An interrupted pair update is refused
by validation for new launches while existing open descriptors/mappings keep their
old inodes. Library aliases are checked and left in place. This is file-level
publication; immutable runtime generations for concurrent deployment belong to
future production packaging.

The standalone CMake project imports the installed **Core, CorePrivate, Gui,
GuiPrivate, OpenGL and OpenGLPrivate** targets and their feature configuration.
Only upstream WaylandClient and its small platform plugin target are built.
Core/Gui are never rebuilt. `libQt6WaylandClient` is staged in `WORK/runtime/lib`
and its matching `libqwayland.so` in `WORK/runtime/plugins/platforms`. Both come
from the same source/configuration/build. The QPA plugin's `main.cpp` performs
`new QWaylandIntegration`; matching the plugin avoids assuming its private
allocation layout merely from a version number. The build also compares the
host/built WaylandClient public/private feature define sets; both are empty for
the matching Qt installation. Conditional layout features in
`qwaylandintegration_p.h` come from the imported host Gui configuration.
There is no `cmake --install`, preload/interposition, system plugin replacement,
ABI field-offset access, exported selection pointer, or second `wl_data_device`.
The manifest records source, patch, library, QPA plugin and host Core/Gui hashes. This private
library must be rebuilt and revalidated when the host Qt version or build changes.

Launch the development application with the checked private runtime:

```sh
python3 -B tooling/qt-wayland-runtime/run.py \
  --runtime /var/tmp/dpfm/hics-qt-wayland-v2-$(pkg-config --modversion Qt6Gui)/runtime \
  --binary ./target/debug/hics-fm-app
```

`run.py` validates the API, exact Qt version, runtime library, matching QPA
plugin and current host Core/Gui hashes before `execve`; Python does not remain resident. The runtime
prefix, library/plugin directories, manifest and binaries must be owned by this user and not writable
by another user or group. Library aliases must stay inside the private `lib/`, which may contain only
the verified Wayland library and its two aliases, preventing unvalidated host-Qt
shadows.
Manifest host paths cannot select arbitrary files: they must equal the current
installed Qt package paths, inside their Qt prefixes, before their hashes are
read. Old manifests without exact host paths are refused and require rebuilding.
Only the launched process gets `LD_LIBRARY_PATH` containing the private library
and the validated host Qt library directories; inherited loader search paths are
replaced. `QT_QPA_PLATFORM_PLUGIN_PATH` selects the verified private QPA plugin.
The parent environment and desktop session are unchanged. The prefix and plugin
directory graph is strict: no other platform plugins or libraries are accepted.

The importable `runtime_validation.validate_runtime(prefix)` returns
`ValidatedRuntime` with `libdir`, `manifest`, `library_path` and
`qpa_platform_plugin_path`, or raises
`RuntimeValidationError`. The native smoke harness uses this same validator; its
independent peer keeps stock Qt by restoring the original loader path and
removing the private QPA plugin path; removing only `LD_LIBRARY_PATH` is insufficient. Production packaging remains separate work. Preserve the upstream Qt licenses/source and patch when shipping
this LGPL dependency; the downloaded source remains in the work directory.

Run the GUI-free checks with:

```sh
python3 -B tooling/qt-wayland-runtime/test_runtime_validation.py
```

The private synthetic fixtures check a valid launch, child-only environment,
changed runtime/plugin/host bytes, extra libraries/plugins, malicious host paths,
external library symlinks,
unsafe permissions, missing paths/API, refusal before exec, and atomic staging
with old open FD/mmap preservation and cleanup on failure. They do not
replace the native clipboard gates.

## ABI contract

```cpp
using ReceiveV1 = bool (*)(const QMimeData *expected, const char *mime, int fd);
auto receive = reinterpret_cast<ReceiveV1>(QGuiApplication::platformFunction(
    "hics_wayland_clipboard_receive_v1"));
```

The function is called only on the GUI thread with a live exact metadata
`QMimeData` from `QClipboard::mimeData()`. The pipe's read end is already being
drained by the application worker. `fd` is **borrowed**: caller closes it after
return on both success and refusal. `true` means the receive request was queued,
not that bytes arrived or a transfer succeeded. The caller flushes the display
without waiting; Qt keeps dispatching its normal event queue.

Inside Qt, the helper follows the same current-seat/data-control/core-device
precedence as `QWaylandClipboard::mimeData()`, refuses a locally owned selection,
checks exact current MIME identity and MIME presence, and calls the existing
`QWaylandAbstractDataOffer::startReceiving()`. It never reads foreign bytes or
runs a nested event loop. No offer or seat pointer survives the function call.
Data-control is used only if Qt already selected that device; the extension
creates no protocol object. Ordinary Qt clipboard and DnD remain on Qt's devices.

The application retains `QPointer<const QMimeData>` across reentrant worker-start
notifications and verifies it again before receive and at terminal delivery.
Clipboard/focus changes cancel the request. Bytes are parsed in the bounded
worker (four streams, 4 MiB total, one five-second request deadline). Own eager
publications continue to use immutable snapshots. A stock runtime without the
function reports an explicit unsupported error for a foreign read, instead of
creating a competing device, blocking the UI, or claiming an empty success.

Build success alone is not interoperability acceptance. Required native gates:
stock-runtime own snapshot, stock-runtime explicit foreign unsupported, patched
runtime foreign raw URI/cut via an independent actual Wayland peer, a second
foreign selection in the same app after actual own Copy and owner loss, clipboard
replacement/peer exit cancellation, and ordinary native Qt text paste. External
file-manager interoperability and pinned HICS/Hyprland remain separate gates.

Primary sources:
[Qt native interface](https://github.com/qt/qtbase/blob/025bdad181de241e81bf853c8a2d7bf3d19261a9/src/plugins/platforms/wayland/qwaylandnativeinterface.cpp),
[Qt clipboard selection precedence](https://github.com/qt/qtbase/blob/025bdad181de241e81bf853c8a2d7bf3d19261a9/src/plugins/platforms/wayland/qwaylandclipboard.cpp),
[Qt data offer](https://github.com/qt/qtbase/blob/025bdad181de241e81bf853c8a2d7bf3d19261a9/src/plugins/platforms/wayland/qwaylanddataoffer.cpp),
[Qt QPA plugin allocation](https://github.com/qt/qtbase/blob/025bdad181de241e81bf853c8a2d7bf3d19261a9/src/plugins/platforms/wayland/main.cpp),
[Qt module build graph](https://github.com/qt/qtbase/blob/025bdad181de241e81bf853c8a2d7bf3d19261a9/src/plugins/platforms/wayland/CMakeLists.txt).

## Clipboard and PRIMARY v2

The current manifest requires `hics_wayland_clipboard_receive_v2`. Its C ABI is
`bool(const QMimeData *expected, const char *mime, int fd, int mode)`; mode is
`QClipboard::Clipboard` or `QClipboard::Selection`. All other values fail. The
v1 symbol remains a wrapper fixed to Clipboard, preserving existing file-paste
callers. The old v1 patch is retained as historical source; build.py applies v2.

Selection follows pinned QWaylandClipboard's exact priority: data-control primary
source/offer, then the Qt-owned primary-selection device when compiled in.
Clipboard keeps data-control then core-data-device priority. Own unknown sources
are refused, while the application's immutable trusted text publication is read
without invoking its provider. Expected MIME identity is checked against both the
chosen offer and Qt's current mode before queuing receive. No second device,
round-trip dispatch or payload retrieval is introduced in the GUI thread.

Use a fresh verified disk work directory for v2; a v1 build/cache is retained and
its changed patch marker intentionally refuses in-place repatching. Root owns
compilation and isolated-compositor Clipboard/PRIMARY validation; these changes
alone do not prove PRIMARY delivery or update any requirement status.
