# qt-build-utils 0.7.3: narrow local patch

Source: crates.io package `qt-build-utils` version `0.7.3`, from KDAB CXX-Qt.
Upstream repository: https://github.com/KDAB/cxx-qt
Published package VCS commit: `72c2c93026501436d9a2e17a64a9a1dce31abd0e`;
upstream subdirectory: `crates/qt-build-utils`.

The normalized package Cargo.toml and both source files are copied from the
published package. SPDX copyright/contributor headers are retained verbatim.
License: MIT OR Apache-2.0. The two license texts are copied from that exact
upstream commit's `LICENSES/MIT.txt` and `LICENSES/Apache-2.0.txt`.
No upstream workspace, unrelated packages, Cargo.lock or registry metadata is copied.

Only source change: `QtBuild::qrc_list` ignores empty `rcc --list` lines before
converting them to paths. The output ends with a newline; upstream 0.7.3's split
creates an empty path. CXX-Qt then emits an empty `rerun-if-changed` input, making
the whole crate directory a recursive Cargo build-script dependency. An unrelated
Rust source edit consequently regenerates and recompiles all native/QML resources.
The filter removes this unintended dependency without changing valid resource paths,
including paths containing spaces. Do not patch the user's Cargo registry cache.

Verified on 2026-11-28 with two sequential, frozen-source invocations of:

```sh
CARGO_LOG=cargo::core::compiler::fingerprint=info cargo test --workspace --locked --offline --no-run -vv
```

Both completed successfully. The first took 2m 00s while rebuilding the changed
dependency graph; the identical second took 0.13s and reported `hics-fm-qt` as
`Fresh`. The active `hics-fm-qt-741c866933d73fb1` run-build fingerprint contains
91 `RerunIfChanged` paths and no empty path. Older inactive fingerprints still
contain the historical empty input; those build artifacts were not removed.

A further invocation after creating an unrelated temporary file inside the Qt
crate also kept `hics-fm-qt` fresh without compilation. The temporary file was
removed afterward. Logs: `/tmp/hics-build-repeat-1.log`,
`/tmp/hics-build-repeat-2.log`, `/tmp/hics-build-repeat-unrelated.log`.
These checks establish the removed recursive dependency and no-op behavior for
this build configuration; they do not measure the product's runtime performance.
