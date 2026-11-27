//! Normalized metadata shared by local and future remote backends.
use crate::{EntryKind, LocalIdentity};

/// Unix timestamp, preserving subsecond precision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Timestamp {
    /// Seconds since the Unix epoch; negative values are valid.
    pub sec: i64,
    /// Nanoseconds within the second.
    pub nsec: u32,
}

/// Whether metadata describes the directory entry or its symbolic-link target.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Follow {
    /// Describe the link itself; safe default for directory listings.
    #[default]
    NoFollow,
    /// Resolve the final symbolic link and describe its target.
    Follow,
}

/// Revalidation policy for metadata queries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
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
    /// Returned permission/type bits; mask identifies which portions are valid.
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
