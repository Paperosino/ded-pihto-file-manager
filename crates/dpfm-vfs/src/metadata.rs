//! Normalized metadata shared by local and future remote backends.

use crate::{EntryKind, LocalIdentity};
use std::sync::Arc;

/// One decoded POSIX ACL entry, backend-neutral.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AclEntry {
    /// `ACL_USER_OBJ` (0x01), `ACL_USER` (0x02), `ACL_GROUP_OBJ` (0x04), `ACL_GROUP`
    /// (0x08), `ACL_MASK` (0x10), `ACL_OTHER` (0x20).
    pub tag: u16,
    /// The uid or gid a named entry refers to; absent for the three base entries, the mask
    /// and `other`.
    pub id: Option<u32>,
    /// The `rwx` permissions as a three-bit value, before the mask is applied.
    pub permissions: u16,
}

/// Which POSIX ACL an edit addresses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum AclKind {
    /// The access ACL (`system.posix_acl_access`).
    Access,
    /// The default ACL of a directory (`system.posix_acl_default`).
    Default,
}

/// The result of asking a backend whether an object carries an extended ACL (REQ-META-118).
///
/// The entries are kept so the properties panel can show what the `+` stands for, and so a
/// row and the dialog opened from it cannot disagree about whether there is an ACL.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AclSnapshot {
    /// Whether the ACL grants anything the mode bits do not; this is what `+` reports.
    pub extended: bool,
    /// The owner-class permissions the ACL carries, if it has base entries.
    pub owner: Option<u16>,
    /// The group-class permissions, already intersected with the mask by the caller.
    pub group: Option<u16>,
    /// The permissions granted to everyone else.
    pub other: Option<u16>,
    /// Every entry in the order the ACL stores it.
    pub entries: Arc<[AclEntry]>,
}

/// What a backend did to an object's permission bits (REQ-META-005/048).
///
/// The dialog shows `applied`, not what the person clicked: the kernel may drop a special
/// bit (set-gid on a file whose group the caller is not in, set-uid dropped by policy), and
/// a UI that reports the request instead of the result would claim a bit that is not there.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PermissionChange {
    /// The complete `0o7777` mode the caller asked for.
    pub requested: u32,
    /// The `0o7777` mode read back from the same descriptor after the change.
    pub applied: u32,
    /// Whether a requested special bit is absent from `applied`.
    pub special_bits_cleared: bool,
}

/// Unix timestamp, preserving subsecond precision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Timestamp {
    /// Seconds since the Unix epoch; negative values are valid.
    pub sec: i64,
    /// Nanoseconds within the second.
    pub nsec: u32,
}

/// Whether metadata describes the directory entry or its symbolic-link target.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Follow {
    /// Describe the link itself; safe default for directory listings.
    #[default]
    NoFollow,
    /// Resolve the final symbolic link and describe its target.
    Follow,
}

/// Revalidation policy for metadata queries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum StatSync {
    /// Prefer available kernel metadata without forcing a remote server round trip.
    #[default]
    Cached,
    /// Explicit refresh; ask the filesystem to synchronize attributes.
    Refresh,
}

/// Backend-neutral statx projection. Missing fields are never replaced with invented zeroes.
/// A returned snapshot is not an open handle and does not authorize subsequent mutation.
#[derive(Clone, Debug)]
pub struct StatxLike {
    /// Raw returned statx field-validity mask (local backend).
    pub mask: u32,
    /// File type, Unknown if not returned.
    pub kind: EntryKind,
    /// Permission bits when returned. Type bits may also be present according to the mask.
    pub mode: Option<u32>,
    /// Number of hard links.
    pub nlink: Option<u32>,
    /// Owning user ID.
    pub uid: Option<u32>,
    /// Owning group ID.
    pub gid: Option<u32>,
    /// Inode number.
    pub ino: Option<u64>,
    /// Logical size in bytes.
    pub size: Option<u64>,
    /// Allocated storage in 512-byte units, independent of filesystem block size.
    pub blocks: Option<u64>,
    /// Preferred I/O block size reported by the local filesystem.
    pub blksize: u32,
    /// Last access timestamp.
    pub atime: Option<Timestamp>,
    /// Last content modification timestamp.
    pub mtime: Option<Timestamp>,
    /// Last inode status change timestamp.
    pub ctime: Option<Timestamp>,
    /// Birth timestamp, often unavailable.
    pub btime: Option<Timestamp>,
    /// Filesystem device (major, minor).
    pub dev: (u32, u32),
    /// Referenced device (major, minor), meaningful for device nodes.
    pub rdev: (u32, u32),
    /// Session mount identity, potentially reusable after unmount.
    pub mnt_id: Option<u64>,
    /// Attribute bits; interpret only bits present in attributes_mask.
    pub attributes: u64,
    /// Which attribute bits are supported.
    pub attributes_mask: u64,
    /// Observed local object identity, when available.
    pub local_identity: Option<LocalIdentity>,
}

impl AclSnapshot {
    /// An ACL whose base entries repeat `mode` and grant nothing else.
    ///
    /// A filesystem that reports "there is an ACL" but always stores the mode projection
    /// (some foreign filesystems synthesize one) is described accurately by this value
    /// rather than by an invented set of named entries.
    #[must_use]
    pub fn mirrors_mode(mode: u32) -> Self {
        let triple = |shift: u32| u16::try_from((mode >> shift) & 0o7).unwrap_or_default();
        Self {
            extended: false,
            owner: Some(triple(6)),
            group: Some(triple(3)),
            other: Some(triple(0)),
            entries: Arc::from([]),
        }
    }

    /// The tags of every entry, for the "is this extended" rule.
    #[must_use]
    pub fn tags(&self) -> Vec<u16> {
        self.entries.iter().map(|entry| entry.tag).collect()
    }
}
