//! File manager domain types and bounded filesystem helpers for MIME and thumbnail caches.
//! REQ-API-013 exception: public async functions and methods return one-shot
//! `Send`-not-`Sync` futures. Each future is awaited once by its single owner;
//! the exception covers the returned future type and any named request alias.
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
mod mime;
mod mime_icon;
mod query;
mod size_format;
pub mod test_support;
mod thumbnail_io;
mod thumbnails;
mod tree;
pub use bidi::{
    contains_bidi_controls, forbidden_bidi_characters, isolate_name, isolate_path, strip_isolates,
};
pub use clipboard::{
    ClipboardEffect, EncodedFileClipboard, FILE_CLIPBOARD_BYTES, FILE_CLIPBOARD_ITEMS,
    FileClipboard, FileClipboardError, FileClipboardOffer, parse_copy_drop, parse_file_clipboard,
};
pub use copy_space::{
    BatchSpace, CopyMode, ModeDecision, ModeReason, batch_space, choose_mode, direct_mode_allows,
    headroom, needed_bytes,
};
pub use entry_meta::{EAGER, EntryMeta, MetaHave, Timestamp as MetaTimestamp};
pub use filter::{DirFilter, EntryClass, FilterEntry, FilterError, MatchMode, NameGlob};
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
pub use mime::{
    MimeCache, ObjectKind, SNIFF_LIMIT, matches_glob as matches_mime_glob, mime_by_name,
    resolve as resolve_mime, resolve_path as mime_for_path, search_paths as mime_search_paths,
    text_or_binary,
};
pub use mime_icon::{symbol_for, symbol_for_mime, symbol_for_mime_with_parents};
pub use query::{
    DEFAULT_LIMIT, Field, ParseError, ParseErrorCode, Query, Span, TextTerm, parse as parse_query,
};
pub use size_format::{DiskUsage, SizeFormat, SizeUnit};
pub use thumbnails::{
    CacheError, FailPolicy, IncidentLog, PrivateThumbnailSession, SizeClass, Skip, ThumbnailCache,
    ThumbnailMeta, WriteOutcome, annotate_thumbnail, is_stale, parse_metadata, runtime_metadata,
    should_write,
};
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

pub use history::NavigationHistory;
pub use name::{EntryName, NameError};
pub use name_text::{NameTextError, needs_text_escaping};
pub use selection::Selection;
pub use sort::{EntrySort, NameSort, SortEntry, SortField, natural_compare};
pub use type_ahead::{
    MatchKind, MatchRank, MatchText, type_ahead_find, type_ahead_rank, type_ahead_rows,
};
pub use uri::{Uri, UriError, UriScheme};

/// Stable identity within one directory generation; not an inode or row number.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(pub u64);

/// Epoch of a directory request. Late responses from old epochs must be discarded.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct DirGeneration(pub u64);

/// Stable identity of an operation, independent of the initiating view.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct JobId(pub u64);

/// Session identity of a mounted volume.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct VolumeId(pub u32);

/// Position in a projected view, deliberately distinct from [`EntryId`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntryIndex(pub u32);

mod selection_context;
pub use selection_context::{SelectionContext, SelectionObservation, SelectionRename};

mod batch_rename;
pub use batch_rename::*;
