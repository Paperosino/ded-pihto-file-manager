# Quick preview integration

The slice owns `src/preview.rs`, `cpp/preview_decode.cpp` and `QuickView.qml`.
No Cargo dependencies are added. This is an initial text/raster viewer, not full chapter 10 acceptance.

## Register and build

* Add `mod preview;` to `src/lib.rs` and `"src/preview.rs"` to CxxQtBuilder `rust_files`.
* Existing `QuickView.qml` remains in the qrc/qmldir. It now instantiates the QML `PreviewModel`.
* Build `cpp/preview_decode.cpp` as a **standalone executable**, not part of the UI library:

  ```sh
  c++ -std=c++17 cpp/preview_decode.cpp $(pkg-config --cflags --libs Qt6Gui libseccomp) -o hics-fm-preview
  ```

  Use the configured target compiler/toolchain in actual build.rs/CMake integration.
  Debug builds may set `cargo:rustc-env=HICS_FM_PREVIEW_HELPER_DEV=<absolute output path>`.
  Install `hics-fm-preview` next to `hics-fm-app`, executable by the user. Runtime lookup
  first uses that sibling, then explicit `HICS_FM_PREVIEW_HELPER`, then the compile-time
  DEV path only when debug assertions are enabled. A missing helper is an explicit UI error.

## UI API / probes

`QuickView.showFor(name, uri, isDirectory)` remains unchanged. `PreviewModel.inspect(uri)`
clears the previous payload synchronously, starts a new generation, then publishes a reply
only if both generation and cancellation token still match. `cancel()` and destruction
cancel pending work; the process guard kills and reaps a running helper.

QObject: `previewModel`. Rendered items: `quickViewText`, `quickViewImage`, `quickViewBody`.
Properties: `busy`, `kind`, `text`, `imageSource`, `errorCode`, `truncated`, `requestedUri`.
`kind` is `text`, `image`, `unsupported` or `error` (empty while initially preparing).
`bodyText` now returns actual text when a text preview is ready, instead of the old placeholder.
GUI probes must wait for `!busy`, then assert actual `text`/Image.Ready before testing Escape.
The image fixture should be a real tiny PNG; an arbitrary extension is not detection evidence.

## Boundaries

Parent opens only a regular leaf using O_NOFOLLOW|O_NONBLOCK, keeps that file open,
passes a duplicated fd as stdin (not a pathname), and compares size/mtime/ctime/inode/device
before/after preparation. Std Command's process_group(0), no pre_exec; reading/polling/wait
runs only on a bounded blocking worker. Two helpers maximum. Deadline 2 seconds, cancellation
checked at most every 50 ms, output bounded to32 MiB. No root, network or system trash required.

Helper uses QCoreApplication, not a GUI window. RLIMIT_AS1 GiB, CPU2s, FSIZE32 MiB, CORE0;
QImageReader allocation128 MiB; PNG/JPEG/WebP/GIF/BMP raster only, first animation frame;
input≤256 MiB and128 MP, fitted output≤1600×1200, sRGB conversion, output8-bit PNG.
For REQ-SEC-007 the parent gives the decoder a duplicate memfd as stdout. After child
exit it seals against writes, growth, shrinkage and further seal changes, then checks
the entire response length before reading (32 MiB for preview, 512 KiB for thumbnails).
Image payloads must be non-interlaced RGB/RGBA PNG at 8 bits per channel. The parent
checks dimensions, chunk boundaries, CRCs, contiguous nonempty IDAT data and final
IEND without trailing bytes before handing a data URI to QML or publishing thumbnails.
Both the 256 and optional 128 pixel classes are checked. Structural validation does
not inflate IDAT or prove pixel decodability. Cached encoded images still pass
through the isolated decoder. The private WebP/AVIF encoder has its own protocol. Image output is always cleared before changing the selected name.

Text is mmap-based, bounded to the first 64 KiB or 40 lines (even when input is multi-gigabyte).
Only valid UTF-8 plain text is supported in this initial slice; binary and unsupported encodings
are explicit unsupported states. Truncation is visibly reported; HTML/SVG source can be shown
as text but is never rendered as active content. A concurrent mmap truncate may crash the helper,
which the parent reports as preparation failure without crashing the UI.

**Not yet claimed:** full native acceptance of isolation (follow-up implementation below); full-resolution/pan/zoom/animation;
PDF/audio/video/archive/font preview; arrows synchronized with main-model selection; thumbnail
fallback for128 MP rejection;8 MiB/windowed text search, encoding detection, 60ms SLA or native
hardware/color-management acceptance. The current process/rlimit isolation must not be reported
as complete REQ-THM-047..056 compliance. The UI's generated PNG still passes through QML's
raster PNG loader; a raw-image provider would be needed to remove that second decode boundary.

Root owns final translations/catalog regeneration, application registration, packaging,
end-to-end probes and requirement-status updates.


## Security follow-up (implementation, pending root's runtime verification)

`libseccomp` is an existing system dependency (`pkg-config libseccomp`2.6.0, seccomp.h).
The helper links it; it does not add a Cargo dependency. Landlock uses the installed
`linux/landlock.h` structures and `SYS_landlock_*` macros from `sys/syscall.h`, not
numeric syscall IDs. Official references: https://docs.kernel.org/userspace-api/landlock.html
and https://man7.org/linux/man-pages/man3/seccomp_rule_add.3.html .

Before reading untrusted data, the helper initializes trusted Qt raster plugins, warms
handlers for each allowed format, then installs a Landlock deny-all filesystem ruleset
(the already-open input fd remains readable) and a libseccomp default-EPERM allowlist.
Landlock rights are masked by the queried ABI; no path grants are needed for this
raster/text-only slice. Seccomp TSYNC applies to existing threads; only FD I/O, bounded
memory-management, signals, clocks, identity queries and waits are allowed. `fcntl` is
limited to F_GETFL/F_GETFD/F_SETFD. Open, socket/connect, clone/fork, exec and pathname
mutations are absent from the allowlist. Output uses the inherited stdout pipe.

Parent first runs a trusted data-free bwrap setup probe. With namespaces available,
preview runs in `--unshare-all --die-with-parent --new-session`, readonly /usr and library
paths, private /proc, /dev and /tmp, and a fixed /app/hics-fm-preview bind. No user HOME
or source path is mounted. A missing bwrap or recognized namespace/uid-map permission
failure degrades to direct helper with seccomp+Landlock+rlimits. A decoder error never
triggers a second unsandboxed decode attempt. Unexpected bwrap setup errors are errors.

Protocol now starts with `S:<actual isolation>\n`; `PreviewModel.isolation` exposes the helper's actual level for diagnostics, including degradation (`seccomp+landlock`, `seccomp`,
`landlock`, `none`). Feature detection failure does not invent an enabled mechanism.
The overall2s deadline includes slot queueing, bwrap setup probe and decoder runtime.

Helper `--self-test-isolation` performs real open(/etc/passwd), socket(AF_INET) and
fork attempts after installing its restrictions; its JSON `D` reply records denial.
Landlock's file denial is separately attempted before seccomp so seccomp cannot hide a
missing Landlock rule. The Rust test `real_helper_denies_file_network_and_process_creation`
checks actual process results without root. Root must run this and namespace inspection
before claiming the tested isolation level. The pre-warmed trusted plugin-loading phase
is before restriction, not the full spec's pre-exec launcher architecture; the generated
PNG still goes through QML Image's bounded PNG decoder, and output is a pipe rather than
memfd. Those exact protocol/architecture differences remain unclaimed.

`cancel()` now frees payload strings and resets state; QuickView handles Image.Error
with a visible failure/Retry, and waits visibly for Image.Ready rather than treating the
helper's PNG header as proof that QML rendered a valid image.


### Qt6.12 inherited-FD regression

The first integrated GUI preview failed with `read_failed`. A real helper strace showed
`statx(0, "", AT_EMPTY_PATH, ...) = EPERM`: Qt6.12 then classified stdin as sequential,
so seek/map failed. The filter now admits statx only with dirfd0 (metadata of the inherited
input); it still does not admit any open/socket/exec syscall. No broad syscall fallback.
The same trace showed Qt warmup retaining a journald descriptor, so all ambient fd≥3 are
closed after trusted warmup and before installing the restrictions; close_range comes
from SYS_close_range, with /proc/self/fd enumeration fallback. NOFILE is then64.
The warmup's one-pixel PNG fixture was regenerated with valid CRC/zlib data to avoid
logging a decoder error during trusted initialization. The rebuilt actual text/image GUI passed on 2026-11-28, including Image.Ready and focus restoration; the observed level was bwrap+seccomp+landlock. The final deny-file/network/fork self-test is recorded with the integrated verification results.

### Bounded raster thumbnails

`inspectThumbnail(uri)` reuses the same fd, cancellation, process and sandbox path.
The helper's `--thumbnail` mode produces raster-only contain output up to 256×256,
with a 512 KiB transport limit (including PNG overhead); the parent also checks IHDR
bounds before QML consumes it. Text is unsupported in thumbnail mode. No new decoder
or direct source-path QML Image loader is introduced.

The real 640×480 BMP test exposed a Qt Gui smooth-scaling thread-pool launch after
seccomp; denied clone calls left the scale waiting. The helper now sets
`QT_NO_GUI_THREADPOOL` before Qt initialization, preserving full-quality synchronous
scaling inside the worker and leaving clone/fork denied. The switch is verified in
primary Qt source for [6.9](https://github.com/qt/qtbase/blob/6.9/src/gui/kernel/qguiapplication.cpp)
and [6.12](https://github.com/qt/qtbase/blob/6.12/src/gui/kernel/qguiapplication.cpp),
`QGuiApplicationPrivate::qtGuiThreadPool()`. The helper regression test asserts actual
scaled PNG dimensions and rejects text as a thumbnail.

### Disk thumbnail runtime

`src/thumbnail_runtime.rs` now integrates the hardened core cache with
`inspectThumbnail`, using the same two bounded blocking-worker slots and overall
request deadline. Disk hits require a sandbox decode from a sealed memfd; cached
paths/bytes never go directly to QML Image. Private cache refresh, entry/byte caps,
nonblocking interprocess admission and strong-identity 60-second failure TTL are
implemented in core's narrow runtime maintenance API. See
`docs/implementation/THUMBNAIL_CACHE.md` for exact shared/private ownership and
coarse-timestamp limitations. This does not implement the chapter's SQLite index,
true access-based LRU, additional generators, network-filesystem policy or SLA.

The existing `--thumbnail` helper protocol is preserved. `--thumbnail-source`
returns `S:<isolation>\nD:<source-width>:<source-height>\nP\n<PNG>` for successful
source generation (errors retain `S:...\nE:...\n`). Dimensions are positive, bounded
by the existing pixel limit, and validated against the 256 class before storage.
Both modes output fresh normalized sRGB RGBA pixels without source text metadata.
