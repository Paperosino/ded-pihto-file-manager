# Changelog

## Deprecation policy (REQ-API-126)

A user-visible feature, CLI option, QML property, D-Bus method or public API
item is not removed without a deprecation period of at least **two releases**.
Each deprecated item carries a visible warning (UI notice and/or `#[deprecated]`
/ command-line warning) in those releases and is listed in this changelog under
each release in which the warning is active. Removal is listed under the
release that removes it, with the replacement and migration note.

The release checklist in `docs/RELEASE_CHECKLIST.md` verifies this policy before
every release. Features that were never released may be changed or removed
without a deprecation cycle.

## Unreleased

- Experimental extension contracts live in `hics_fm_api::unstable::actions`.
  This preview has no stable Rust API guarantee. In Properties, review each
  extension and grant its permissions for one run only.

- Local trash now requires install_data_home before first use. See [host-selected storage](docs/implementation/STORAGE_PATHS.md).
- Network hosts must install StoragePaths before running persistent operations. See [network paths](docs/implementation/STORAGE_PATHS.md).
- Qt hosts that need persistent views and operations must call with_profile with a QtProfile. See [process binding](docs/implementation/HOST_RUNTIME.md).
- Pre-release Rust migration: pass an explicit SearchPaths to persistent search, saved queries and Qt workers. See [profile isolation](docs/implementation/SEARCH_PATHS.md).
- Added the release deprecation checklist and policy documentation.
- Before the first release, library callers of search, storage and the disk
  fixture helper now receive SearchError, StorageError and FixtureError.
  See [Rust migration notes](docs/implementation/TYPED_ERRORS.md).
- VFS providers must now implement Send + Sync for stream readers, watch
  subscriptions and boxed request futures. See [migration notes](docs/implementation/THREAD_SAFETY.md).
- Qt embedders now use scoped `with_runtime(&runtime, session)` in place of
  `install_runtime(handle)`. See [host ownership](docs/implementation/HOST_RUNTIME.md).
- Added the headless hics-fm-api facade and scoped directory, watch, operation
  and name-search handles. See [ownership and cancellation](docs/implementation/HANDLE_LIFETIMES.md).
