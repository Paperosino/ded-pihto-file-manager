# ADR-002: SI is the default for size units; IEC is opt-in

* Status: accepted, with a recorded conflict in the specification
* Date: 2026-11-28
* Requirements: `REQ-META-003`, `REQ-I18N-012`

## The conflict

Two sections of the specification ask for different defaults and each gives a reason:

* `08-metadata.md` §13.1 makes **IEC** the default (1 КиБ = 1024 Б), arguing that the file
  managers we will be compared with (Dolphin, Nautilus) show IEC, that `st_blocks * 512`
  reads naturally in 1024s, and that a user expecting SI sees a visible 2.4 % (KiB) to
  10 % (GiB) discrepancy.
* `21-accessibility-i18n.md` makes **SI** the default (1 kB = 1000 B), arguing that drive
  and partition capacities are labelled in SI by `udisks2`, that most GNOME environments
  show SI, and that a user compares a file's size with that of a flash drive.
  `REQ-I18N-012` states this as a MUST.

Both arguments are sound; they answer different questions ("what do other file managers
do?" versus "what is the number next to it labelled as?").

## Decision

Follow `REQ-I18N-012`: **SI by default**, IEC available through the existing switch
(`HICS_FM_SIZE_UNITS=iec` today, `i18n.size_units` once configuration is read).

Reasons for preferring §21 here:

1. `REQ-I18N-012` is a MUST with an explicit default written into the requirement itself;
   §13.1 states the decision in prose and its own table calls the setting `view.size_units`
   rather than declaring an implementation default.
2. The implemented formatter is `QLocale::formattedDataSize`, which `REQ-I18N-012`
   requires by name. Its output is already localised: the decimal separator, digit shapes
   and the unit words come from the locale. A hand-rolled IEC formatter would have to
   reimplement all of that, which is how a locale bug gets introduced.
3. The cross-section argument that decides it: a user comparing a file with a flash drive
   is comparing two numbers that must agree, and the drive says SI.

## Consequences

* The size shown next to a file differs from Dolphin's by up to 10 % at GiB scale. This is
  expected and visible, not a bug; IEC is one setting away.
* Exact bytes are always available — the properties dialog shows them and the size column
  carries them in its tooltip — so no user is left guessing which number is "real". Both
  specification sections agree on this point.
* `crates/hics-fm-core/src/size_format.rs` implements the §13.1 rules with the specification's
  own examples as tests, and is the formatter to use wherever §13.1's exact presentation is
  required (the folder-size indicator, for instance). It is not wired as the default.

## Revisit if

The project takes §08 §13.1 as authoritative over §21, or the configuration layer lands and
lets a user pick per their environment.
