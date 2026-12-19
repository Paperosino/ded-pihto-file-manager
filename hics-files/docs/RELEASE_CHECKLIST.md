# Release checklist

## Deprecation gate (REQ-API-126)

Before tagging a release, confirm for every removed user-visible feature, CLI
option, QML property, D-Bus method or public API item:

1. The item was marked deprecated and emitted a visible warning in at least two
   previous releases.
2. Each of those releases recorded the deprecation in `CHANGELOG.md`, including
   the replacement and migration note.
3. The removal is recorded in `CHANGELOG.md` under the removing release, with
   the migration path.
4. Breaking changes have a migration guide (REQ-API-062).

A feature with no prior release is not subject to the two-release period, but
its removal is still recorded in `CHANGELOG.md`.
