# ADR-001: `ListView` with owner-drawn columns for the details view

* Status: accepted
* Date: 2026-11-28
* Requirement: `REQ-VIEW-030` — "Details MUST use `TableView` (Qt 6.5+) or `ListView` with
  columns; the choice is recorded in an ADR."

## Context

The details view shows a name, a size, a modification date and a type per row. The spec
allows either `TableView` or a `ListView` whose delegates draw their own columns. The two
options differ in what the framework does for us and in what we have to get right by hand.

The surrounding code decides most of the question:

* The same `FileView` component switches between an icon grid (`GridView`) and a details
  list (`ListView`) through one `Loader`, so both modes share selection, keyboard handling,
  type-ahead, drag-and-drop and the quick view. Sibling `QAbstractItemModel` roles feed
  both.
* `REQ-SEL-023` requires ranges to be computed over the *display* order, and the model
  already maintains that projection itself.
* `REQ-VIEW-031` requires per-folder column widths, which we compute and persist ourselves.
* `REQ-VIEW-021` requires captions to be elided at grapheme-cluster boundaries with the
  extension preserved — logic that lives in the delegate, not in a view.

## Decision

Use `ListView` with delegates that draw their own columns, and a separate `ListHeader`
component that mirrors the delegate's column widths.

## Consequences

**What we gain.**

* One view family for both modes: selection, keyboard navigation, type-ahead, hover,
  context menu, drag-and-drop and the quick view are written once and behave identically in
  the grid and the list. With `TableView` the list would need its own copies of all of it,
  and the two would drift apart — the kind of drift that shows up as "the arrow keys work in
  the grid but not in the list".
* `REQ-SEL-023` is satisfied by construction: the delegate's row index *is* the display
  order, because the model hands out rows in projected order.
* Custom elision (`REQ-VIEW-021`) and per-column alignment (`REQ-VIEW-035`) are already
  delegate concerns; the ADR does not force a second implementation.

**What we pay.**

* Column widths are ours to keep in sync between header and delegate. Both read the same
  `columnWidthsJson` from the model, and a mismatch is visible immediately, but nothing in
  the framework prevents it.
* There is no built-in horizontal scrolling across columns, no column reordering and no
  header-driven resize. Each would have to be written. Only resize and auto-fit exist today.
* Accessibility exposes one row with a joined label rather than per-column cells, so a
  screen reader cannot navigate columns individually. `TableView` would give that for free.
* Lazy "expensive" columns (`REQ-VIEW-034`) must be fetched by the model and delivered as
  roles; `TableView` has no advantage here either, since the data still comes from us.

**When this decision should be revisited.** If per-column accessibility or column
reordering becomes required, the cost of `ListView` grows sharply while `TableView` stays
flat. That is the point to re-open this ADR — not before, because the two-view drift is the
larger risk today.

## Notes

The header and the delegate both encode the column widths (`90 / 140 / 60` defaults for
size, date and type, and a flexible name column). This duplication is the concrete cost of
the decision and the reason the widths are stored in one place in the model rather than in
either QML file.