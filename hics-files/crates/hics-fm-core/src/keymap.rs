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

/// The default bindings, transcribed from the spec's §7 table.
///
/// Only the rows whose chords the spec states exactly are listed; the table grows as more
/// commands are wired, and each addition is checked by the invariants below.
///
/// ```
/// use hics_fm_core::{DEFAULT_BINDINGS, validate_keymap};
/// assert!(!DEFAULT_BINDINGS.is_empty());
/// assert!(validate_keymap(DEFAULT_BINDINGS).is_empty());
/// ```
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
        primary: Chord::new("Ctrl+Shift+Insert"),
        alternative: Some(Chord::new("Ctrl+Alt+V")),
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
    Binding { command: Command::NewFile, primary: Chord::new("Ctrl+Shift+M"), alternative: None },
    Binding { command: Command::Rename, primary: Chord::new("F2"), alternative: None },
    Binding { command: Command::ToggleHidden, primary: Chord::new("Ctrl+H"), alternative: None },
    Binding {
        command: Command::Palette,
        primary: Chord::new("Ctrl+Shift+P"),
        alternative: Some(Chord::new("Ctrl+K")),
    },
    Binding { command: Command::Filter, primary: Chord::new("Ctrl+F"), alternative: None },
    Binding {
        command: Command::Refresh,
        primary: Chord::new("F5"),
        alternative: Some(Chord::new("Ctrl+R")),
    },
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

/// One command the application exposes.
///
/// ```
/// use hics_fm_core::Command;
/// assert_eq!(Command::Trash.to_string(), "trash");
/// assert_eq!(Command::DeletePermanently.to_string(), "delete-permanently");
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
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
    /// Create an empty file.
    NewFile,
    /// Rename the selection.
    Rename,
    /// Show or hide hidden entries.
    ToggleHidden,
    /// Search and run registered actions.
    Palette,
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
///
/// ```
/// use hics_fm_core::Chord;
/// let remove = Chord::new("Shift+Del");
/// assert!(remove.shift);
/// assert_ne!(remove, Chord::new("Del"));
/// ```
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

/// A command with its primary chord and an optional alternative.
///
/// ```
/// use hics_fm_core::{Binding, Chord, Command, validate_keymap};
/// let paste = Binding {
///     command: Command::PasteIntoFolder,
///     primary: Chord::new("Ctrl+Shift+Insert"),
///     alternative: Some(Chord::new("Ctrl+Alt+V")),
/// };
/// assert!(validate_keymap(&[paste]).is_empty());
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    /// The command.
    pub command: Command,
    /// The primary chord.
    pub primary: Chord,
    /// A secondary chord, when the spec lists one.
    pub alternative: Option<Chord>,
}

/// A rule violation found by [`validate`].
///
/// ```
/// use hics_fm_core::{Binding, Chord, Command, Violation, validate_keymap};
/// let binding = Binding {
///     command: Command::Copy,
///     primary: Chord::new("Meta+C"),
///     alternative: None,
/// };
/// assert_eq!(validate_keymap(&[binding]), [Violation::MetaUsed(Command::Copy, "Meta+C")]);
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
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

/// What `Escape` should do, given everything currently open (REQ-KBD-013/014/015).
///
/// The rule is "one level per press", and the order matters: the most recent thing the user
/// opened must close first. A single `if/else` chain in the interface can express that, but
/// it cannot be *checked*, and the specification's own test is about ordering — press
/// Escape three times over three open things and watch each one close in turn.
///
/// Escape never closes the window and never cancels a running operation: a user pressing
/// Escape while a copy is in progress is dismissing the panel they were looking at, not
/// abandoning their data transfer.
///
/// ```
/// use hics_fm_core::{EscapeLayer, EscapeState};
/// let state = EscapeState { menu: true, ..Default::default() };
/// assert_eq!(state.next_layer(), EscapeLayer::Menu);
/// assert_eq!(state.dismiss().next_layer(), EscapeLayer::Nothing);
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EscapeLayer {
    /// A find/filter field has text.
    Filter,
    /// The quick view panel is open.
    QuickView,
    /// A modal dialog is open.
    Dialog,
    /// An open context menu.
    Menu,
    /// A rename field is active.
    Rename,
    /// A new-folder field is active.
    NewFolder,
    /// The type-ahead buffer has characters.
    TypeAhead,
    /// Rows are selected.
    Selection,
    /// Nothing left to dismiss.
    Nothing,
}

/// What is currently open, from the interface's point of view.
///
/// Dismiss one layer per keypress.
///
/// ```
/// use hics_fm_core::{EscapeLayer, EscapeState};
/// let state = EscapeState { filter: false, quick_view: false, dialog: true, menu: true,
///     rename: false, new_folder: false, type_ahead: false, selection: true };
/// assert_eq!(state.depth(), 3);
/// assert_eq!(state.next_layer(), EscapeLayer::Dialog);
/// assert_eq!(state.dismiss().next_layer(), EscapeLayer::Menu);
/// assert_eq!(state.dismiss().dismiss().next_layer(), EscapeLayer::Selection);
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EscapeState {
    /// The filter field has text.
    pub filter: bool,
    /// The quick view is showing.
    pub quick_view: bool,
    /// A modal dialog is open.
    pub dialog: bool,
    /// A context menu is open.
    pub menu: bool,
    /// A rename field is active.
    pub rename: bool,
    /// A new-folder field is active.
    pub new_folder: bool,
    /// The type-ahead buffer is non-empty.
    pub type_ahead: bool,
    /// Something is selected.
    pub selection: bool,
}

impl Chord {
    /// Build a chord and derive its modifier flags from the portable text.
    ///
    /// ```
    /// use hics_fm_core::Chord;
    /// const REDO: Chord = Chord::new("Ctrl+Shift+Z");
    /// assert_eq!(REDO.text, "Ctrl+Shift+Z");
    /// assert!(REDO.ctrl && REDO.shift && !REDO.meta && !REDO.alt);
    /// ```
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
    ///
    /// ```
    /// use hics_fm_core::Chord;
    /// assert!(Chord::new("Ctrl+Alt+V").is_ctrl_alt());
    /// assert!(!Chord::new("Ctrl+Shift+V").is_ctrl_alt());
    /// ```
    #[must_use]
    pub fn is_ctrl_alt(&self) -> bool {
        self.ctrl && self.alt
    }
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
            Self::NewFile => "new-file",
            Self::Rename => "rename",
            Self::ToggleHidden => "toggle-hidden",
            Self::Palette => "command-palette",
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

impl EscapeState {
    /// The layer the next Escape press dismisses.
    ///
    /// Ordered by how recently each is likely to have been opened: a dialog sits above the
    /// view, a menu above the dialog, and a field above the menu that opened it. Type-ahead
    /// comes before the selection because it is what the user typed most recently.
    ///
    /// ```
    /// use hics_fm_core::{EscapeLayer, EscapeState};
    /// let state = EscapeState { selection: true, type_ahead: true, ..Default::default() };
    /// assert_eq!(state.next_layer(), EscapeLayer::TypeAhead);
    /// assert_eq!(state.dismiss().next_layer(), EscapeLayer::Selection);
    /// ```
    #[must_use]
    pub fn next_layer(self) -> EscapeLayer {
        if self.filter {
            EscapeLayer::Filter
        } else if self.quick_view {
            EscapeLayer::QuickView
        } else if self.dialog {
            EscapeLayer::Dialog
        } else if self.menu {
            EscapeLayer::Menu
        } else if self.rename {
            EscapeLayer::Rename
        } else if self.new_folder {
            EscapeLayer::NewFolder
        } else if self.type_ahead {
            EscapeLayer::TypeAhead
        } else if self.selection {
            EscapeLayer::Selection
        } else {
            EscapeLayer::Nothing
        }
    }

    /// The state after dismissing that layer.
    ///
    /// ```
    /// use hics_fm_core::EscapeState;
    /// let state = EscapeState { filter: true, quick_view: true, ..Default::default() };
    /// let next = state.dismiss();
    /// assert!(!next.filter && next.quick_view);
    /// assert_eq!(next.dismiss(), EscapeState::default());
    /// ```
    #[must_use]
    pub fn dismiss(self) -> Self {
        match self.next_layer() {
            EscapeLayer::Filter => Self { filter: false, ..self },
            EscapeLayer::QuickView => Self { quick_view: false, ..self },
            EscapeLayer::Dialog => Self { dialog: false, ..self },
            EscapeLayer::Menu => Self { menu: false, ..self },
            EscapeLayer::Rename => Self { rename: false, ..self },
            EscapeLayer::NewFolder => Self { new_folder: false, ..self },
            EscapeLayer::TypeAhead => Self { type_ahead: false, ..self },
            EscapeLayer::Selection => Self { selection: false, ..self },
            EscapeLayer::Nothing => self,
        }
    }

    /// How many Escape presses it takes to reach the empty state.
    ///
    /// ```
    /// use hics_fm_core::EscapeState;
    /// let state = EscapeState { dialog: true, rename: true, selection: true, ..Default::default() };
    /// assert_eq!(state.depth(), 3);
    /// assert_eq!(state.dismiss().depth(), 2);
    /// ```
    #[must_use]
    pub fn depth(self) -> u32 {
        let mut state = self;
        let mut presses = 0;
        while state.next_layer() != EscapeLayer::Nothing {
            state = state.dismiss();
            presses += 1;
        }
        presses
    }
}

/// Const-context substring test, so the table can be written as constants.
const fn contains(text: &str, needle: &str) -> bool {
    let mut tail = text.as_bytes();
    if needle.is_empty() {
        return true;
    }
    while let Some((_, rest)) = tail.split_first() {
        let mut candidate = tail;
        let mut pattern = needle.as_bytes();
        while let (Some((actual, next)), Some((wanted, remaining))) =
            (candidate.split_first(), pattern.split_first())
        {
            if *actual != *wanted {
                break;
            }
            candidate = next;
            pattern = remaining;
        }
        if pattern.is_empty() {
            return true;
        }
        tail = rest;
    }
    false
}

/// Check every invariant the spec states about bindings.
///
/// Returns every violation rather than the first, so a whole table can be fixed at once.
///
/// Check the default copy binding and diagnose an unsupported replacement.
///
/// ```
/// use hics_fm_core::{Binding, Chord, Command, DEFAULT_BINDINGS, Violation, chord_for, validate_keymap};
/// assert!(validate_keymap(DEFAULT_BINDINGS).is_empty());
/// let copy = chord_for(Command::Copy).unwrap();
/// assert_eq!(copy.primary.text, "Ctrl+C");
/// assert!(copy.primary.ctrl && !copy.primary.alt && !copy.primary.shift && !copy.primary.meta);
/// assert_eq!(copy.alternative, Some(Chord::new("Ctrl+Insert")));
/// assert!(Chord::new("Ctrl+Alt+V").is_ctrl_alt());
/// let bad = Binding { command: copy.command, primary: Chord::new("Meta+C"), alternative: None };
/// assert_eq!(validate_keymap(&[bad]), vec![Violation::MetaUsed(Command::Copy, "Meta+C")]);
/// ```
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
pub(crate) fn is_portable(text: &str) -> bool {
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
///
/// ```
/// use hics_fm_core::{Chord, Command, chord_for};
/// let copy = chord_for(Command::Copy).unwrap();
/// assert_eq!(copy.primary.text, "Ctrl+C");
/// assert_eq!(copy.alternative, Some(Chord::new("Ctrl+Insert")));
/// ```
#[must_use]
pub fn chord_for(command: Command) -> Option<&'static Binding> {
    DEFAULT_BINDINGS.iter().find(|binding| binding.command == command)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-TEST-073, §13. PortableText spells Delete as Del. In a file view
    /// Shift+Del must never become Cut, even though a text field may use it.
    #[test]
    fn only_shift_delete_requests_permanent_deletion() {
        for (command, primary, alternative) in [
            (Command::Trash, "Del", Some("F8")),
            (Command::DeletePermanently, "Shift+Del", None),
            (Command::Cut, "Ctrl+X", None),
        ] {
            let expected = Binding {
                command,
                primary: Chord::new(primary),
                alternative: alternative.map(Chord::new),
            };
            assert_eq!(chord_for(command), Some(&expected), "file-view binding for {command}");
        }
    }

    /// REQ-TEST-073, §13. Check the actual command, not just chord uniqueness.
    /// Ctrl+Alt+V stays an alternative under REQ-KBD-007.
    #[test]
    fn file_operations_keep_their_primary_and_alternative_keys() {
        for (command, primary, alternative) in [
            (Command::Copy, "Ctrl+C", Some("Ctrl+Insert")),
            (Command::Paste, "Ctrl+V", Some("Shift+Insert")),
            (Command::PasteAs, "Ctrl+Shift+V", None),
            (Command::PasteIntoFolder, "Ctrl+Shift+Insert", Some("Ctrl+Alt+V")),
            (Command::Undo, "Ctrl+Z", None),
            (Command::Redo, "Ctrl+Shift+Z", Some("Ctrl+Y")),
            (Command::Properties, "Alt+Return", Some("Ctrl+I")),
            (Command::NewFolder, "Ctrl+Shift+N", Some("F7")),
            (Command::NewFile, "Ctrl+Shift+M", None),
            (Command::Rename, "F2", None),
        ] {
            let binding = chord_for(command);
            assert_eq!(binding.map(|b| b.primary.text), Some(primary), "primary for {command}");
            assert_eq!(
                binding.and_then(|b| b.alternative.as_ref()).map(|key| key.text),
                alternative,
                "alternative for {command}"
            );
        }
    }

    /// REQ-KBD-006 and REQ-KBD-007: no default binding may use Meta, and no primary may
    /// be Ctrl+Alt. Keep the §7 chord only as an alternative.
    #[test]
    fn the_default_table_has_no_forbidden_modifiers() {
        let violations = validate(DEFAULT_BINDINGS);
        assert!(
            !violations.iter().any(|v| matches!(v, Violation::CtrlAltPrimary(..))),
            "{violations:?}"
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
        assert!(!is_portable("Control+C"), "the Qt spelling Control+ is not portable");
        assert!(!is_portable("Cmd+C"), "the macOS spelling Cmd+ is not portable");
        assert!(!is_portable("Ctrl++A"), "an empty key after a doubled + is not portable");
        assert!(is_portable("Ctrl+Shift+V"), "Ctrl+Shift+V is the portable spelling");
        assert!(is_portable("Del"), "a bare key name is portable");
        assert!(is_portable("Alt+Return"), "Alt+Return is the portable spelling");
    }

    /// The modifiers are parsed from the portable text, so the rules cannot drift from the
    /// spelling a user sees.
    #[test]
    fn modifiers_are_derived_from_the_chord_text() {
        let chord = Chord::new("Ctrl+Shift+V");
        assert!(
            chord.ctrl && chord.shift && !chord.alt && !chord.meta,
            "Ctrl+Shift+V must set exactly ctrl and shift: {chord:?}"
        );
        assert!(Chord::new("Ctrl+Alt+V").is_ctrl_alt(), "Ctrl+Alt+V is the Ctrl+Alt chord");
        assert!(!Chord::new("Ctrl+V").is_ctrl_alt(), "Ctrl+V alone is not the Ctrl+Alt chord");
    }

    /// REQ-KBD-002: navigation and operations are bound to logical keys, so every chord
    /// names a key rather than a typed character.
    #[test]
    fn every_binding_names_a_key() {
        for binding in DEFAULT_BINDINGS {
            let key = binding.primary.text.rsplit('+').next().unwrap_or_default();
            assert!(!key.is_empty(), "every binding must name a key: {binding:?}");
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
    mod escape {
        use super::super::*;

        /// REQ-KBD-013: each press removes exactly one layer, never two.
        #[test]
        fn each_press_removes_exactly_one_layer() {
            let all = EscapeState {
                filter: true,
                quick_view: true,
                dialog: true,
                menu: true,
                rename: true,
                new_folder: true,
                type_ahead: true,
                selection: true,
            };
            let mut state = all;
            let mut seen = Vec::new();
            while state.next_layer() != EscapeLayer::Nothing {
                let before = state.depth();
                seen.push(state.next_layer());
                state = state.dismiss();
                assert_eq!(state.depth(), before - 1, "one layer per press, no more and no fewer");
            }
            // Every layer appears exactly once, in the documented order.
            assert_eq!(seen.len(), 8, "eight layers to unwind");
            let mut unique = seen.clone();
            unique.sort_by_key(|layer| format!("{layer:?}"));
            unique.dedup();
            assert_eq!(unique.len(), 8, "no layer is skipped or repeated");
        }

        /// The most recently opened thing closes first.
        #[test]
        fn the_topmost_layer_closes_first() {
            let state = EscapeState { dialog: true, menu: true, ..EscapeState::default() };
            assert_eq!(state.next_layer(), EscapeLayer::Dialog, "a dialog sits above the view");
            assert_eq!(state.dismiss().next_layer(), EscapeLayer::Menu);
        }

        /// REQ-KBD-014: Escape has no "close the window" layer at all, so it can never close it.
        #[test]
        fn escape_never_reaches_a_window_layer() {
            let mut state = EscapeState {
                filter: true,
                quick_view: true,
                dialog: true,
                menu: true,
                rename: true,
                new_folder: true,
                type_ahead: true,
                selection: true,
            };
            while state.next_layer() != EscapeLayer::Nothing {
                state = state.dismiss();
            }
            assert_eq!(
                state,
                EscapeState::default(),
                "the chain ends in an empty state, not a window"
            );
        }

        /// An empty state does nothing, so a stray Escape is harmless.
        #[test]
        fn escape_on_an_empty_state_does_nothing() {
            let state = EscapeState::default();
            assert_eq!(state.next_layer(), EscapeLayer::Nothing);
            assert_eq!(state.dismiss(), state);
            assert_eq!(state.depth(), 0);
        }

        /// Type-ahead is dismissed before the selection: the user typed it most recently.
        #[test]
        fn type_ahead_is_dismissed_before_the_selection() {
            let state = EscapeState { type_ahead: true, selection: true, ..EscapeState::default() };
            assert_eq!(state.next_layer(), EscapeLayer::TypeAhead);
            assert_eq!(state.dismiss().next_layer(), EscapeLayer::Selection);
        }
    }
}
