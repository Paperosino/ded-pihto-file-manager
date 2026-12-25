# Five production parser fuzz targets (F-01/F-07/F-09/F-10/F-12)

These nine targets plus the three archive targets in `fuzz/archive` cover all twelve §11.1 targets. `desktop` and `exec` exercise GLib KeyFile and shell_parse_argv; `views` and `session` exercise the production view_store decoder and session validator. Hourly nightly campaigns and REQ-TEST-101 are still not proven.

Each target calls the real parser/matcher, not a reconstruction; no target creates a file, interprets a path as a real input, launches an executable or touches user state. `corpus/` contains only newly authored minimal fixtures generated from public wire formats and ordinary strings; no third-party seed files. This is a minimal starter corpus, not the complete 20–50 files per target gate. Use the specified nightly/coverage/ASAN run and real CI before claiming full fuzzing acceptance. Fixed seed smoke on stable is only a build/execution diagnostic.

Run from this directory, with disk-backed TMPDIR and CARGO_TARGET_DIR (not `/tmp`):

```
cargo +nightly fuzz run mime_magic -- -max_total_time=60 -rss_limit_mb=2048 -timeout=25
```

The other target names are `uri`, `thumbnail_png`, `trashinfo`, and `search_query`. The input for `mime_magic` is two big-endian u16 lengths (cache and name) followed by cache image, name and sample bytes. The other targets accept their natural bytes/text. Crash inputs require a persisted, minimized regression and ordinary test.

## Isolated compile/seed check

`cargo +nightly build --locked --offline --manifest-path fuzz/parsers/Cargo.toml --bins` succeeded on the official `rustc 1.103.0-nightly (9431e4e32 2026-12-23)` with the project dependency versions preserved. The only new locked dependency is `libfuzzer-sys 0.4.10`; the other package versions are identical to the app lockfile. Existing project `fetch_update` uses trigger two nightly deprecation warnings. A direct, unsanitized executable replay with `-runs=0 -seed=31415 -rss_limit_mb=2048 -timeout=25` finished all five targets: 4/9/4/6/8 executions (including each empty initial input) over 3/8/3/5/7 authored files. This is not a coverage-guided ASAN run; no PR CI, one-hour nightly run, 20–50 seeds per target, or remaining four parser targets have been accepted.
