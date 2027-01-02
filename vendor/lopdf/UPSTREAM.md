# lopdf 0.42.0 (MIT)

Source: crates.io release archive, SHA-256
`25aab26d99567469098e64a02f42679f8965c6401263eefa31d8f2dcc37a221c`.

Use the published library, LICENSE, README (trailing whitespace trimmed)
and normalized manifest without example targets. The sole source change in
src/object.rs chains two fallible reads via Result::and_then. The original
let chain fails on Rust 1.85 despite the declared MSRV. Keep the trailing
spaces in reader.rs PDF fixtures. The package is a dependency, not a
workspace test target. Do not edit the parser here.

Remove both crates.io patches and the workspace exclusion once upstream
builds on the project toolchain. Check both lockfiles, RustSec, document
child rejection and positive PDF extraction before removing the copy.
Cargo.lock has no registry checksum for a path patch. Recheck upstream
advisories explicitly on updates.
