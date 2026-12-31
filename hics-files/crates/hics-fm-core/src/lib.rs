//! File manager domain types and bounded filesystem helpers for MIME and thumbnail caches.
#![doc = include_str!("variants.md")]
#![forbid(unsafe_code)]
#![deny(rustdoc::broken_intra_doc_links)]

mod bidi;
mod clipboard;
mod copy_space;
mod entry_meta;
mod filter;
mod keymap;
mod md5;
mod meta;
mod mime_icon;
pub mod portability;
mod query;
mod size_format;

/// Count only structured child reports in this example's isolated process.
///
/// ```
/// use hics_fm_core::test_support::{counts, ran, record_child_skips, report, skipped};
/// let (done, missing) = counts();
/// ran();
/// skipped("sample", "synthetic fixture");
/// record_child_skips("unrelated line\nSKIPPED sample_child: synthetic fixture\n");
/// assert_eq!(counts(), (done + 1, missing + 2));
/// report();
/// ```
pub mod test_support;
mod tree;
pub mod utc;
pub use bidi::{
    contains_bidi_controls, forbidden_bidi_characters, isolate_name, isolate_path, strip_isolates,
};
pub use clipboard::{
    ClipboardEffect, EncodedFileClipboard, FILE_CLIPBOARD_BYTES, FILE_CLIPBOARD_ITEMS,
    FileClipboard, FileClipboardError, FileClipboardOffer, is_document_portal_uri, parse_copy_drop,
    parse_file_clipboard,
};
pub use copy_space::{
    BatchSpace, CopyMode, ModeDecision, ModeReason, batch_space, choose_mode, direct_mode_allows,
    headroom, needed_bytes,
};
pub use entry_meta::{EAGER, EntryMeta, MetaHave, Timestamp as MetaTimestamp};
pub use filter::{
    DirFilter, EntryClass, FilterEntry, FilterError, MatchMode, NameGlob, NameHighlights,
};
pub use keymap::{
    Binding, Chord, Command, DEFAULT_BINDINGS, EscapeLayer, EscapeState, Violation, chord_for,
    validate as validate_keymap,
};
pub use md5::{md5, md5_hex, thumbnail_name};
pub use meta::{
    EntryCount, EntryType, MalformedName, Owner, SizeTally, acl_grants_beyond_mode, acl_marker,
    acl_masked, block_size_text, device_number, has_other_links, link_badge, malformed_name,
    octal_mode, optional_time, symbolic_mode, symbolic_mode_with_acl,
};
pub use mime_icon::{symbol_for, symbol_for_mime, symbol_for_mime_with_parents};
pub use query::{
    DEFAULT_LIMIT, Field, ParseError, ParseErrorCode, Query, Span, TextTerm, parse as parse_query,
};
pub use size_format::{DiskUsage, SizeFormat, SizeUnit};
pub use tree::{TreeRow, TreeState};
pub use truncate::{
    cluster_boundaries, elide_middle, elide_name, split_extension, truncate_to_width,
};
pub use view_state::{
    COLUMN_COUNT, DEFAULT_LIMIT as DEFAULT_VIEW_LIMIT, FolderKey, MIN_COLUMN_WIDTH,
    Overrides as ViewOverrides, ViewMode, ViewState, ViewStore, auto_fit_width,
};
mod history;
mod name;
mod name_text;
mod selection;
mod sort;
mod truncate;
mod type_ahead;
mod uri;
mod view_state;

pub use batch_rename::*;
pub use history::NavigationHistory;
pub use name::{EntryName, NameError};
pub use name_text::{NameTextError, log_name, needs_text_escaping};
pub use selection::Selection;
pub use selection_context::{SelectionContext, SelectionObservation, SelectionRename};
pub use sort::{EntrySort, NameSort, SortEntry, SortField, natural_compare};
pub use type_ahead::{
    MatchKind, MatchRank, MatchText, type_ahead_find, type_ahead_rank, type_ahead_rows,
};
pub use uri::{Uri, UriError, UriScheme, remote_navigation_address};

/// Stable identity within one directory generation; not an inode or row number.
///
/// Reject a stale row even if a new listing reuses its index.
///
/// ```
/// use hics_fm_core::{DirGeneration, EntryId, EntryIndex, JobId, VolumeId};
/// let old = (DirGeneration(1), EntryIndex(0), EntryId(7));
/// let new = (DirGeneration(2), EntryIndex(0), EntryId(9));
/// assert_eq!(old.1, new.1);
/// assert_ne!(old.0, new.0);
/// assert_ne!(old.2, new.2);
/// let jobs = [(JobId(1), VolumeId(4)), (JobId(2), VolumeId(4))];
/// assert_eq!(jobs.iter().filter(|(_, disk)| *disk == VolumeId(4)).count(), 2);
/// assert_ne!(jobs[0].0, jobs[1].0);
/// ```
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(pub u64);

/// Epoch of a directory request. Late responses from old epochs must be discarded.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DirGeneration(pub u64);

/// Stable identity of an operation, independent of the initiating view.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct JobId(pub u64);

mod selection_context;

/// Session identity of a mounted volume.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VolumeId(pub u32);

mod batch_rename;

/// Position in a projected view, deliberately distinct from [`EntryId`].
///
/// ```compile_fail,E0308
/// use hics_fm_core::{EntryIndex, Selection};
/// let mut selection = Selection::default();
/// selection.replace(EntryIndex(0));
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntryIndex(pub u32);
