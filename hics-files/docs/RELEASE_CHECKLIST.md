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
Released: 2026-12-21
### Deprecated
- `api::open` — use api::read instead [#42](https://example.org/hics/files/issues/42)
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

## Release candidate and compatibility evidence

Use the repository hooks from the repository root with
`git config --local core.hooksPath hics-files/.githooks`. Keep release tags and
`freeze/*` immutable on the server as well. A client hook cannot control other
clients, administrative actions or tags deleted before checkout.

1. Prepare the version, English notes, reviewed contract and deprecation
   inventory on main. Keep the existing numeric headings. Start the newest
   section with the date, then use Added, Changed, Deprecated, Removed, Fixed
   or Security. End each bullet with an issue link as in the example above.
   Describe the user impact in your own words.
2. Commit `docs/release-contract.json` in the candidate. The following
   illustrative values must be replaced with real reviewed evidence.

~~~json
{
  "version": "1.2.3",
  "public_api_diff": "https://qa.example.org/runs/312/public-api",
  "change_review": "https://qa.example.org/runs/312/scope",
  "english_review": "https://qa.example.org/runs/312/notes",
  "contracts": {
    "api": "1",
    "config": "1",
    "plugins": "1",
    "api::open": "v1"
  }
}
~~~

3. Compare the public API of each shipped crate against the previous tag
   using `cargo public-api diff` and review config and plugin compatibility.
   Include every public contract in the inventory. Change its revision when
   incompatible, add keys for additions, preserve unchanged entries. Check the
   actual evidence links, English prose and code scope before approving.
   The gate checks link syntax and freshness, contract revisions, Git changes
   and note structure. It cannot infer full semantic compatibility from source
   or verify the contents of remote reports. A changed or removed contract
   requires the next MAJOR and `docs/migrations/M.m.p.md` containing Before,
   After and Migration as level-two sections. New functionality requires the
   next MINOR. PATCH permits corrections with unchanged API, manifests and
   dependency graph. Roll back through a corrective version, preserving tags.
4. Freeze main at a reviewed commit. Create the immutable `freeze/M.m` tag
   and `release/M.m` branch at that same commit. Subsequent commits must be
   unchanged `git cherry-pick -x` transfers of fix, perf or docs from main.
   Fetch origin/main and all tags before pushing. Resolve conflicting changes
   on main first. A changed patch or merge is rejected. For the local check
   use a full checkout and run from hics-files, substituting the actual series.

~~~sh
python3 -B qa/release/acceptance.py
python3 -B scripts/release_policy.py release/1.2 \
  "$(git rev-parse origin/release/1.2)" "$(git rev-parse origin/main)"
~~~

5. Dispatch the release-ticket workflow on trusted main with that release
   branch and its issue number. The gate pins the remote branch tip once,
   passes this SHA to component checks, product release build and visual
   checks, then checks the ticket for that exact SHA. A successful workflow
   does not publish a tag. Do not tag an unreviewed revision after a branch
   update. The first release requires its own inventory and reviewed notes.
