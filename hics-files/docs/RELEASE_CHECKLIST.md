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

### Evidence for the release ticket

Run from a full checkout with all release tags, before tagging. For each
published stable version use exactly one tag (`v1.2.3`, `1.2.3` or
`hics-files-v1.2.3`). Keep numeric CHANGELOG sections oldest first, ending
with the workspace version being released. Example for a warning release:

~~~markdown
## 1.2.3
### Deprecated
- `api::open` — use api::read instead
~~~

Commit the complete reviewed public inventory as `docs/release-surface.json`
in that same revision, including unchanged entries. Example only:

~~~json
{"version":"1.2.3","features":{
  "api::read":null,
  "api::open":{"warning":"open is deprecated; use read","report":"https://qa.example.org/runs/312"}
}}
~~~

Use stable, distinct keys for UI actions, options, QML, D-Bus and API items.
Compare the inventory against the actual exported surface and exercise the
warning in the release build. Include the observed warning and its report
in every applicable snapshot. Check the report for the exact build, route
and message before signing item 31. The script checks structure and tagged
history, not report contents or completeness of the inventory. It does not
fetch reports. Keep reports free of private data.

A disappearance requires a matching `### Removed` bullet with migration
instructions. An item never shipped belongs in the Unreleased notes only.
Do not backfill old tags or edit published records. The first release needs
its own version section and inventory even though there are no older tags.
Development runs `python3 -B scripts/check_deprecation.py` for syntax and
history. Release acceptance additionally pipes the completed issue to
`python3 -B scripts/release_ticket.py --commit "$(git rev-parse HEAD)"`.
