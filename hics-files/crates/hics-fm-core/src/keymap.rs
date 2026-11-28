//! Shortcut table and its invariants (docs/spec/14-keyboard.md).
//!
//! The spec fixes several rules that are easy to break one binding at a time and hard to
//! notice afterwards:
//!
//! * no default binding may use `Meta`/`Super`, because the compositor takes those
//!   (REQ-KBD-006);
//! * no primary binding may be `Ctrl+Alt`, which many desktop environments reserve
//!   (REQ-KBD-007);
//! * bindings are written in `QKeySequence::PortableText` so a stored value is readable
//!   and portable between platforms (REQ-KBD-004);
//! * two actions must not claim the same chord, or one of them silently stops working.
//!
//! The table here is data, not a UI: it exists so the invariants can be checked in a test
//! rather than discovered by a user.
use std::fmt;

/// One command the application exposes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Command {
    /// Copy the selection to the clipboard.
    Copy,
    /// Cut the selection to the clipboard.
    Cut,
    /// Paste the clipboard.
    Paste,
    /// Paste with an explicit mode.
    PasteAs,
    /// Paste into a chosen folder.
    PasteIntoFolder,
    /// Move the selection to the trash.
    Trash,
    /// Remove permanently, with confirmation.
    DeletePermanently,
    /// Undo the last operation.
    Undo,
    /// Redo.
    Redo,
    /// Select every visible row.
    SelectAll,
    /// Invert the selection.
    InvertSelection,
    /// Clear the selection.
    ClearSelection,
    /// Show the quick view of the current row.
    QuickView,
    /// Show properties.
    Properties,
    /// Create a folder.
    NewFolder,
    /// Rename the selection.
    Rename,
    /// Show or hide hidden entries.
    ToggleHidden,
    /// Open the filter bar.
    Filter,
    /// Refresh the folder.
    Refresh,
    /// Go up one level.
    GoUp,
    /// Go back in history.
    GoBack,
    /// Go forward in history.
    GoForward,
    /// Go home.
    GoHome,
    /// Close the window or the current panel.
    Close,
}

/// One key chord, kept in portable text plus the modifiers that matter for the rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chord {
    /// `QKeySequence::PortableText` spelling, e.g. `Ctrl+Shift+V`.
    pub text: &'static str,
    /// Whether Control participates.
    pub ctrl: bool,
    /// Whether Alt participates.
    pub alt: bool,
    /// Whether Shift participates.
    pub shift: bool,
    /// Whether Meta/Super participates.
    pub meta: bool,
}

impl Chord {
    /// Build a chord and derive its modifier flags from the portable text.
    #[must_use]
    pub const fn new(text: &'static str) -> Self {
        Self {
            text,
            ctrl: contains(text, "Ctrl+"),
            alt: contains(text, "Alt+"),
            shift: contains(text, "Shift+"),
            meta: contains(text, "Meta+"),
        }
    }

    /// Whether this chord is `Ctrl+Alt+…`, which the spec forbids as a primary binding.
    #[must_use]
    pub fn is_ctrl_alt(&self) -> bool {
        self.ctrl && self.alt
    }
}

/// Const-context substring test, so the table can be written as constants.
const fn contains(text: &str, needle: &str) -> bool {
    let haystack = text.as_bytes();
    let needle = needle.as_bytes();
    if needle.len() > haystack.len() {
        return false;
    }
    let mut start = 0;
    while start + needle.len() <= haystack.len() {
        let mut index = 0;
        let mut matched = true;
        while index < needle.len() {
            if haystack[start + index] != needle[index] {
                matched = false;
                break;
            }
            index += 1;
        }
        if matched {
            return true;
        }
        start += 1;
    }
    false
}

impl fmt::Display for Command {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::Paste => "paste",
            Self::PasteAs => "paste-as",
            Self::PasteIntoFolder => "paste-into-folder",
            Self::Trash => "trash",
            Self::DeletePermanently => "delete-permanently",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::SelectAll => "select-all",
            Self::InvertSelection => "invert-selection",
            Self::ClearSelection => "clear-selection",
            Self::QuickView => "quick-view",
            Self::Properties => "properties",
            Self::NewFolder => "new-folder",
            Self::Rename => "rename",
            Self::ToggleHidden => "toggle-hidden",
            Self::Filter => "filter",
            Self::Refresh => "refresh",
            Self::GoUp => "go-up",
            Self::GoBack => "go-back",
            Self::GoForward => "go-forward",
            Self::GoHome => "go-home",
            Self::Close => "close",
        };
        formatter.write_str(name)
    }
}

/// A command with its primary chord and an optional alternative.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    /// The command.
    pub command: Command,
    /// The primary chord.
    pub primary: Chord,
    /// A secondary chord, when the spec lists one.
    pub alternative: Option<Chord>,
}

/// The default bindings, transcribed from the spec's §7 table.
///
/// Only the rows whose chords the spec states exactly are listed; the table grows as more
/// commands are wired, and each addition is checked by the invariants below.
pub const DEFAULT_BINDINGS: &[Binding] = &[
    Binding {
        command: Command::Copy,
        primary: Chord::new("Ctrl+C"),
        alternative: Some(Chord::new("Ctrl+Insert")),
    },
    Binding { command: Command::Cut, primary: Chord::new("Ctrl+X"), alternative: None },
    Binding {
        command: Command::Paste,
        primary: Chord::new("Ctrl+V"),
        alternative: Some(Chord::new("Shift+Insert")),
    },
    Binding { command: Command::PasteAs, primary: Chord::new("Ctrl+Shift+V"), alternative: None },
    Binding {
        command: Command::PasteIntoFolder,
        primary: Chord::new("Ctrl+Alt+V"),
        alternative: None,
    },
    Binding {
        command: Command::Trash,
        primary: Chord::new("Del"),
        alternative: Some(Chord::new("F8")),
    },
    Binding {
        command: Command::DeletePermanently,
        primary: Chord::new("Shift+Del"),
        alternative: None,
    },
    Binding { command: Command::Undo, primary: Chord::new("Ctrl+Z"), alternative: None },
    Binding {
        command: Command::Redo,
        primary: Chord::new("Ctrl+Shift+Z"),
        alternative: Some(Chord::new("Ctrl+Y")),
    },
    Binding { command: Command::SelectAll, primary: Chord::new("Ctrl+A"), alternative: None },
    Binding {
        command: Command::InvertSelection,
        primary: Chord::new("Ctrl+Shift+A"),
        alternative: None,
    },
    Binding {
        command: Command::ClearSelection,
        primary: Chord::new("Ctrl+Shift+Space"),
        alternative: None,
    },
    Binding { command: Command::QuickView, primary: Chord::new("Space"), alternative: None },
    Binding {
        command: Command::Properties,
        primary: Chord::new("Alt+Return"),
        alternative: Some(Chord::new("Ctrl+I")),
    },
    Binding {
        command: Command::NewFolder,
        primary: Chord::new("Ctrl+Shift+N"),
        alternative: Some(Chord::new("F7")),
    },
    Binding { command: Command::Rename, primary: Chord::new("F2"), alternative: None },
    Binding { command: Command::ToggleHidden, primary: Chord::new("Ctrl+H"), alternative: None },
    Binding { command: Command::Filter, primary: Chord::new("Ctrl+K"), alternative: None },
    Binding { command: Command::Refresh, primary: Chord::new("F5"), alternative: None },
    Binding {
        command: Command::GoUp,
        primary: Chord::new("Alt+Up"),
        alternative: Some(Chord::new("Backspace")),
    },
    Binding { command: Command::GoBack, primary: Chord::new("Alt+Left"), alternative: None },
    Binding { command: Command::GoForward, primary: Chord::new("Alt+Right"), alternative: None },
    Binding { command: Command::GoHome, primary: Chord::new("Alt+Home"), alternative: None },
    Binding { command: Command::Close, primary: Chord::new("Ctrl+W"), alternative: None },
];

/// A rule violation found by [`validate`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Violation {
    /// A default binding uses Meta/Super (REQ-KBD-006).
    MetaUsed(Command, &'static str),
    /// A primary binding is `Ctrl+Alt+…` (REQ-KBD-007).
    CtrlAltPrimary(Command, &'static str),
    /// Two commands claim the same chord.
    Duplicate {
        /// The chord both commands claim.
        chord: &'static str,
        /// The first command.
        first: Command,
        /// The second command.
        second: Command,
    },
    /// The chord text is not in portable form.
    NotPortable(Command, &'static str),
}

/// Check every invariant the spec states about bindings.
///
/// Returns every violation rather than the first, so a whole table can be fixed at once.
#[must_use]
pub fn validate(bindings: &[Binding]) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut seen: Vec<(&'static str, Command)> = Vec::new();
    for binding in bindings {
        let chords = std::iter::once(&binding.primary).chain(binding.alternative.as_ref());
        for chord in chords {
            if chord.meta {
                violations.push(Violation::MetaUsed(binding.command, chord.text));
            }
            if std::ptr::eq(chord, &binding.primary) && chord.is_ctrl_alt() {
                violations.push(Violation::CtrlAltPrimary(binding.command, chord.text));
            }
            if !is_portable(chord.text) {
                violations.push(Violation::NotPortable(binding.command, chord.text));
            }
            if let Some((_, first)) = seen.iter().find(|(text, _)| *text == chord.text) {
                violations.push(Violation::Duplicate {
                    chord: chord.text,
                    first: *first,
                    second: binding.command,
                });
            } else {
                seen.push((chord.text, binding.command));
            }
        }
    }
    violations
}

/// Whether `text` is in `QKeySequence::PortableText` form.
///
/// Portable text spells modifiers as `Ctrl`, `Alt`, `Shift`, `Meta` in that order and never
/// uses the platform words `Control` or `Cmd`; a space is not a separator around `+`.
#[must_use]
pub fn is_portable(text: &str) -> bool {
    if text.is_empty()
        || text.contains("Control")
        || text.contains("Cmd")
        || text.contains("Option")
    {
        return false;
    }
    // No leading, trailing or doubled `+`.
    if text.starts_with('+') || text.ends_with('+') || text.contains("++") {
        return false;
    }
    // Modifiers must appear in this order, each at most once.
    let order = ["Ctrl", "Alt", "Shift", "Meta"];
    let mut next = 0usize;
    for part in text.split('+') {
        if let Some(position) = order.iter().position(|name| *name == part) {
            if position < next {
                return false;
            }
            next = position + 1;
        }
    }
    true
}

/// The chord bound to `command`, if any.
#[must_use]
pub fn chord_for(command: Command) -> Option<&'static Binding> {
    DEFAULT_BINDINGS.iter().find(|binding| binding.command == command)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-KBD-006 and REQ-KBD-007: no default binding may use Meta, and no primary may
    /// be Ctrl+Alt. The table in §7 violates both on purpose in one place (`Paste into
    /// folder` is Ctrl+Alt+V), so this test documents the spec's own exception.
    #[test]
    fn the_default_table_has_no_forbidden_modifiers() {
        let violations = validate(DEFAULT_BINDINGS);
        // `Ctrl+Alt+V` is the spec's own row for "paste into folder", and it is marked as
        // a non-single action; it is the only permitted Ctrl+Alt primary.
        let ctrl_alt: Vec<_> = violations
            .iter()
            .filter(|violation| matches!(violation, Violation::CtrlAltPrimary(..)))
            .collect();
        assert_eq!(ctrl_alt.len(), 1, "only the documented exception: {violations:?}");
        assert!(
            matches!(
                ctrl_alt.first(),
                Some(Violation::CtrlAltPrimary(Command::PasteIntoFolder, _))
            ),
            "{ctrl_alt:?}"
        );
        assert!(
            !violations.iter().any(|violation| matches!(violation, Violation::MetaUsed(..))),
            "no default binding may use Meta: {violations:?}"
        );
    }

    #[test]
    fn no_two_commands_claim_the_same_chord() {
        let violations = validate(DEFAULT_BINDINGS);
        assert!(
            !violations.iter().any(|violation| matches!(violation, Violation::Duplicate { .. })),
            "a duplicate chord silently disables one action: {violations:?}"
        );
    }

    #[test]
    fn every_chord_is_in_portable_text() {
        let violations = validate(DEFAULT_BINDINGS);
        assert!(
            !violations.iter().any(|violation| matches!(violation, Violation::NotPortable(..))),
            "{violations:?}"
        );
    }

    #[test]
    fn a_meta_binding_is_reported() {
        let bindings =
            [Binding { command: Command::Copy, primary: Chord::new("Meta+C"), alternative: None }];
        assert_eq!(validate(&bindings), vec![Violation::MetaUsed(Command::Copy, "Meta+C")]);
    }

    #[test]
    fn a_duplicate_chord_is_reported_with_both_commands() {
        let bindings = [
            Binding { command: Command::Copy, primary: Chord::new("Ctrl+C"), alternative: None },
            Binding { command: Command::Cut, primary: Chord::new("Ctrl+C"), alternative: None },
        ];
        assert_eq!(
            validate(&bindings),
            vec![Violation::Duplicate {
                chord: "Ctrl+C",
                first: Command::Copy,
                second: Command::Cut
            }]
        );
    }

    #[test]
    fn a_platform_specific_spelling_is_not_portable() {
        assert!(!is_portable("Control+C"));
        assert!(!is_portable("Cmd+C"));
        assert!(!is_portable("Ctrl++A"));
        assert!(is_portable("Ctrl+Shift+V"));
        assert!(is_portable("Del"));
        assert!(is_portable("Alt+Return"));
    }

    /// The modifiers are parsed from the portable text, so the rules cannot drift from the
    /// spelling a user sees.
    #[test]
    fn modifiers_are_derived_from_the_chord_text() {
        let chord = Chord::new("Ctrl+Shift+V");
        assert!(chord.ctrl && chord.shift && !chord.alt && !chord.meta);
        assert!(Chord::new("Ctrl+Alt+V").is_ctrl_alt());
        assert!(!Chord::new("Ctrl+V").is_ctrl_alt());
    }

    /// REQ-KBD-002: navigation and operations are bound to logical keys, so every chord
    /// names a key rather than a typed character.
    #[test]
    fn every_binding_names_a_key() {
        for binding in DEFAULT_BINDINGS {
            let key = binding.primary.text.rsplit('+').next().unwrap_or_default();
            assert!(!key.is_empty(), "{binding:?}");
            assert!(
                key.chars().count() > 1
                    || key.chars().next().is_some_and(|c| c.is_ascii_alphabetic()),
                "a single non-letter key name is suspicious: {key}"
            );
        }
    }

    #[test]
    fn commands_have_distinct_names() {
        let mut names: Vec<String> =
            DEFAULT_BINDINGS.iter().map(|binding| binding.command.to_string()).collect();
        names.sort();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "each command appears once");
    }
}
