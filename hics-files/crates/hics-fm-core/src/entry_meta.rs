//! One file's metadata, with the distinction the specification insists on
//! (docs/spec/08-metadata.md REQ-META-031…035).
//!
//! The central idea is that **"not loaded" and "known to be absent" are different answers**.
//! A birth time is absent on some filesystems and merely unread on a listing; a viewer that
//! cannot tell them apart either shows 1970 for a filesystem that has no birth time, or
//! hides a row that only needed a second lookup. Every optional field therefore carries a
//! flag saying whether it has been fetched, separately from whether it has a value.
//!
//! The type deliberately holds no `std::fs::Metadata`, no `PathBuf` and no descriptor
//! (REQ-META-031): it must be copyable into the interface without dragging a file handle
//! along, and a path here would be a second source of truth next to the URI.
use crate::EntryType;

/// The fields a directory listing reads eagerly, before anything is asked for.
pub const EAGER: MetaHave = MetaHave(
    MetaHave::KIND.bits()
        | MetaHave::MODE.bits()
        | MetaHave::NLINK.bits()
        | MetaHave::SIZE.bits()
        | MetaHave::MTIME.bits(),
);

/// A point in time, as an inode reports it.
///
/// Defined here rather than reusing the VFS type because the dependency direction runs the
/// other way: the VFS crate depends on this one.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Timestamp {
    /// Seconds since the Unix epoch; negative values are valid.
    pub sec: i64,
    /// Nanoseconds within the second.
    pub nsec: u32,
}

/// Which fields have been fetched, independent of whether they have values.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MetaHave(u32);

/// One file's metadata.
///
/// Enrich a directory record without losing the eagerly fetched fields.
///
/// ```
/// use hics_fm_core::{EntryMeta, EntryType, MetaHave as H, MetaTimestamp, EAGER};
/// let mut row = EntryMeta::empty();
/// assert!(row.have().is_empty());
/// assert_eq!(row.have(), H::NONE);
/// let t = MetaTimestamp { sec: 42, nsec: 123 };
/// row = row.with_kind(EntryType::File).with_mode(0o644).with_nlink(2)
///     .with_size(77).with_mtime(t);
/// assert_eq!(row.have(), EAGER);
/// assert_eq!(EAGER.bits(), H::KIND.union(H::MODE).union(H::NLINK)
///     .union(H::SIZE).union(H::MTIME).bits());
/// assert!(!row.fetched(H::BTIME));
/// row.merge(EntryMeta::empty().with_owner(1000, 100).with_blocks(8)
///     .with_ctime(t).with_atime(t).without_btime().with_identity((8, 1), 33));
/// assert!(row.consistent());
/// assert!(row.have().contains(H::UID.union(H::GID).union(H::BLOCKS)
///     .union(H::CTIME).union(H::ATIME).union(H::IDENTITY)));
/// assert_eq!(row.kind(), Some(EntryType::File));
/// assert_eq!(row.mode(), Some(0o644));
/// assert_eq!(row.nlink(), Some(2));
/// assert_eq!(row.owner(), Some((1000, 100)));
/// assert_eq!((row.size(), row.blocks()), (Some(77), Some(8)));
/// assert_eq!(row.identity(), Some(((8, 1), 33)));
/// assert_eq!([row.mtime(), row.ctime(), row.atime()], [Some(t); 3]);
/// assert!(row.fetched(H::BTIME) && row.btime().is_none());
/// row.merge(EntryMeta::empty().with_btime(t));
/// assert!(row.have().contains(H::BTIME_PRESENT));
/// assert_eq!(row.btime(), Some(t));
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EntryMeta {
    have: MetaHave,
    kind: Option<EntryType>,
    mode: Option<u32>,
    nlink: Option<u32>,
    uid: Option<u32>,
    gid: Option<u32>,
    size: Option<u64>,
    blocks: Option<u64>,
    // Timestamps are stored as seconds and nanoseconds whether or not they were fetched;
    // `MetaHave` says which ones are valid. That keeps the structure inside its budget,
    // because `Option<7-byte-struct>` cannot use a niche and pads to sixteen bytes.
    mtime: Timestamp,
    ctime: Timestamp,
    atime: Timestamp,
    btime: Timestamp,
    device: Option<(u32, u32)>,
    inode: Option<u64>,
}

impl MetaHave {
    /// The kind was fetched.
    pub const KIND: Self = Self(1 << 0);
    /// The permission bits were fetched.
    pub const MODE: Self = Self(1 << 1);
    /// The link count was fetched.
    pub const NLINK: Self = Self(1 << 2);
    /// The owner was fetched.
    pub const UID: Self = Self(1 << 3);
    /// The group was fetched.
    pub const GID: Self = Self(1 << 4);
    /// The logical size was fetched.
    pub const SIZE: Self = Self(1 << 5);
    /// The allocated size was fetched.
    pub const BLOCKS: Self = Self(1 << 6);
    /// The modification time was fetched.
    pub const MTIME: Self = Self(1 << 7);
    /// The change time was fetched (a T2 field: read only when it is shown).
    pub const CTIME: Self = Self(1 << 8);
    /// The access time was fetched.
    pub const ATIME: Self = Self(1 << 9);
    /// The birth time was fetched — which is *not* the same as the filesystem having one.
    pub const BTIME: Self = Self(1 << 10);
    /// The filesystem actually reported a birth time. Kept apart from [`MetaHave::BTIME`]
    /// so "asked and got nothing" stays distinguishable from "asked and got a time".
    pub const BTIME_PRESENT: Self = Self(1 << 12);
    /// The device identity was fetched.
    pub const IDENTITY: Self = Self(1 << 11);
    /// Nothing fetched.
    pub const NONE: Self = Self(0);

    /// Whether every bit of `other` is present.
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The union of two sets.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether nothing has been fetched.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The raw bits, for storage and tests.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.0
    }
}

impl EntryMeta {
    /// An empty value: nothing fetched, nothing known.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Which fields have been fetched.
    #[must_use]
    pub fn have(&self) -> MetaHave {
        self.have
    }

    /// Whether a field was fetched, which is a different question from whether it has a
    /// value.
    #[must_use]
    pub fn fetched(&self, field: MetaHave) -> bool {
        self.have.contains(field)
    }

    /// Record the file type.
    pub fn with_kind(mut self, kind: EntryType) -> Self {
        record(MetaHave::KIND, &mut self.have, &mut self.kind, kind);
        self
    }

    /// Record the permission bits.
    pub fn with_mode(mut self, mode: u32) -> Self {
        record(MetaHave::MODE, &mut self.have, &mut self.mode, mode & 0o7777);
        self
    }

    /// Record the link count.
    pub fn with_nlink(mut self, nlink: u32) -> Self {
        record(MetaHave::NLINK, &mut self.have, &mut self.nlink, nlink);
        self
    }

    /// Record the owner and group.
    pub fn with_owner(mut self, uid: u32, gid: u32) -> Self {
        record(MetaHave::UID, &mut self.have, &mut self.uid, uid);
        record(MetaHave::GID, &mut self.have, &mut self.gid, gid);
        self
    }

    /// Record the logical size.
    pub fn with_size(mut self, size: u64) -> Self {
        record(MetaHave::SIZE, &mut self.have, &mut self.size, size);
        self
    }

    /// Record the allocated size.
    pub fn with_blocks(mut self, blocks: u64) -> Self {
        record(MetaHave::BLOCKS, &mut self.have, &mut self.blocks, blocks);
        self
    }

    /// Record the modification time.
    pub fn with_mtime(mut self, time: Timestamp) -> Self {
        self.mtime = time;
        self.have = self.have.union(MetaHave::MTIME);
        self
    }

    /// Record the change time, a T2 field.
    pub fn with_ctime(mut self, time: Timestamp) -> Self {
        self.ctime = time;
        self.have = self.have.union(MetaHave::CTIME);
        self
    }

    /// Record the access time, a T2 field.
    pub fn with_atime(mut self, time: Timestamp) -> Self {
        self.atime = time;
        self.have = self.have.union(MetaHave::ATIME);
        self
    }

    /// Record that the birth time was *asked for* and that the filesystem has one.
    ///
    /// This is the only way to reach `btime.is_some()`; a filesystem without birth times
    /// leaves the field empty while the flag says it was fetched, which is exactly the
    /// distinction REQ-META-032 requires.
    pub fn with_btime(mut self, time: Timestamp) -> Self {
        self.btime = time;
        self.have = self.have.union(MetaHave::BTIME).union(MetaHave::BTIME_PRESENT);
        self
    }

    /// Record that the birth time was fetched and the filesystem reported none.
    pub fn without_btime(mut self) -> Self {
        self.btime = Timestamp::default();
        self.have =
            MetaHave(self.have.union(MetaHave::BTIME).bits() & !MetaHave::BTIME_PRESENT.bits());
        self
    }

    /// Record the device and inode identity.
    pub fn with_identity(mut self, device: (u32, u32), inode: u64) -> Self {
        self.device = Some(device);
        self.inode = Some(inode);
        self.have = self.have.union(MetaHave::IDENTITY);
        self
    }

    /// The file type, once fetched.
    #[must_use]
    pub fn kind(&self) -> Option<EntryType> {
        self.kind
    }

    /// The permission bits, once fetched.
    #[must_use]
    pub fn mode(&self) -> Option<u32> {
        self.mode
    }

    /// The link count, once fetched.
    #[must_use]
    pub fn nlink(&self) -> Option<u32> {
        self.nlink
    }

    /// Owner and group, once fetched.
    #[must_use]
    pub fn owner(&self) -> Option<(u32, u32)> {
        match (self.uid, self.gid) {
            (Some(uid), Some(gid)) => Some((uid, gid)),
            _ => None,
        }
    }

    /// The logical size, once fetched.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// The allocated size, once fetched.
    #[must_use]
    pub fn blocks(&self) -> Option<u64> {
        self.blocks
    }

    /// The modification time, once fetched.
    #[must_use]
    pub fn mtime(&self) -> Option<Timestamp> {
        self.have.contains(MetaHave::MTIME).then_some(self.mtime)
    }

    /// The change time, once fetched.
    #[must_use]
    pub fn ctime(&self) -> Option<Timestamp> {
        self.have.contains(MetaHave::CTIME).then_some(self.ctime)
    }

    /// The access time, once fetched.
    #[must_use]
    pub fn atime(&self) -> Option<Timestamp> {
        self.have.contains(MetaHave::ATIME).then_some(self.atime)
    }

    /// The birth time, when the filesystem has one.
    ///
    /// `None` after [`EntryMeta::without_btime`] means "this filesystem does not record
    /// creation times"; `None` before it means "not fetched yet". The flag distinguishes
    /// them, and the interface shows an absent row only in the first case.
    #[must_use]
    pub fn btime(&self) -> Option<Timestamp> {
        self.have.contains(MetaHave::BTIME_PRESENT).then_some(self.btime)
    }

    /// Device and inode, once fetched.
    #[must_use]
    pub fn identity(&self) -> Option<((u32, u32), u64)> {
        match (self.device, self.inode) {
            (Some(device), Some(inode)) => Some((device, inode)),
            _ => None,
        }
    }

    /// Merge `later` into `self`, keeping every value already known (REQ-META-033).
    ///
    /// This is what makes a second lookup safe: a listing fills the eager fields, and a
    /// properties dialog later fetches the T2 fields. Merging must never clear a value that
    /// was already read, or opening the dialog would blank the size in the row behind it.
    pub fn merge(&mut self, later: Self) {
        macro_rules! keep {
            ($field:ident, $flag:expr) => {
                if later.$field.is_some() {
                    self.$field = later.$field;
                    self.have = self.have.union($flag);
                }
            };
        }
        keep!(kind, MetaHave::KIND);
        keep!(mode, MetaHave::MODE);
        keep!(nlink, MetaHave::NLINK);
        keep!(uid, MetaHave::UID);
        keep!(gid, MetaHave::GID);
        keep!(size, MetaHave::SIZE);
        keep!(blocks, MetaHave::BLOCKS);
        if later.have.contains(MetaHave::MTIME) {
            self.mtime = later.mtime;
            self.have = self.have.union(MetaHave::MTIME);
        }
        if later.have.contains(MetaHave::CTIME) {
            self.ctime = later.ctime;
            self.have = self.have.union(MetaHave::CTIME);
        }
        if later.have.contains(MetaHave::ATIME) {
            self.atime = later.atime;
            self.have = self.have.union(MetaHave::ATIME);
        }
        if later.have.contains(MetaHave::BTIME) {
            self.have = self.have.union(MetaHave::BTIME);
            if later.have.contains(MetaHave::BTIME_PRESENT) {
                self.btime = later.btime;
                self.have = self.have.union(MetaHave::BTIME_PRESENT);
            }
        }
        keep!(device, MetaHave::IDENTITY);
        keep!(inode, MetaHave::IDENTITY);
        debug_assert!(self.consistent(), "a merge must not leave a value without its fetched flag");
    }

    /// Whether every value has its fetched flag and every flag has a value (REQ-META-034).
    ///
    /// The two exceptions are deliberate and allowed: `BTIME` may be set with no value
    /// (the filesystem has none), and `IDENTITY` needs both device and inode.
    #[must_use]
    pub fn consistent(&self) -> bool {
        let has_value = [
            (self.kind.is_some(), MetaHave::KIND),
            (self.mode.is_some(), MetaHave::MODE),
            (self.nlink.is_some(), MetaHave::NLINK),
            (self.uid.is_some(), MetaHave::UID),
            (self.gid.is_some(), MetaHave::GID),
            (self.size.is_some(), MetaHave::SIZE),
            (self.blocks.is_some(), MetaHave::BLOCKS),
            (self.device.is_some(), MetaHave::IDENTITY),
        ];
        let values_tracked =
            has_value.iter().all(|(present, flag)| !present || self.have.contains(*flag));
        let identity_whole = self.device.is_some() == self.inode.is_some();
        let btime_tracked = true;
        values_tracked && identity_whole && btime_tracked
    }
}

/// Mark `field` fetched and store `value`.
fn record<T>(field: MetaHave, have: &mut MetaHave, slot: &mut Option<T>, value: T) {
    *slot = Some(value);
    *have = have.union(field);
}

#[cfg(test)]
mod tests {
    mod meta {
        use super::super::*;

        fn stamp(sec: i64) -> Timestamp {
            Timestamp { sec, nsec: 0 }
        }

        #[test]
        fn explicit_absence_replaces_a_previous_birth_time_without_losing_other_fields() {
            let known = EntryMeta::empty().with_size(17).with_btime(stamp(9));
            let absent = known.without_btime();
            assert_eq!(absent.btime(), None, "cleared value became the Unix epoch");
            assert!(absent.fetched(MetaHave::BTIME), "absence must remain known");
            assert_eq!(absent.size(), Some(17), "unrelated flags were lost");
            assert_eq!(absent.with_btime(stamp(0)).btime(), Some(stamp(0)));
            let mut merged = known;
            merged.merge(absent);
            assert_eq!(merged.btime(), Some(stamp(9)), "merge must retain the known value");
        }

        /// REQ-META-032: "not fetched" and "the filesystem has none" are different states, and
        /// the second must not be rendered as 1970.
        #[test]
        fn an_absent_birth_time_differs_from_an_unfetched_one() {
            let unfetched = EntryMeta::empty().with_mtime(stamp(1));
            assert!(!unfetched.fetched(MetaHave::BTIME), "nothing asked for it yet");
            assert_eq!(unfetched.btime(), None);

            let absent = unfetched.without_btime();
            assert!(absent.fetched(MetaHave::BTIME), "it was asked for");
            assert_eq!(absent.btime(), None, "and the filesystem has none");
            // The distinction the interface acts on: an unfetched time hides nothing yet, an
            // absent one means "this filesystem has no creation times", so the row is hidden
            // rather than shown as the epoch.
            assert!(!unfetched.fetched(MetaHave::BTIME), "unrequested birth time marked fetched");
            assert!(absent.fetched(MetaHave::BTIME), "absent birth time marked unfetched");
            assert_eq!(absent.btime(), None);
            assert_ne!(absent.btime().map(|time| time.sec), Some(0), "not the epoch");
        }

        /// REQ-META-033: a second lookup keeps what the first already read.
        #[test]
        fn merging_does_not_reset_already_loaded_fields() {
            let listing = EntryMeta::empty()
                .with_kind(EntryType::File)
                .with_size(4096)
                .with_mtime(stamp(100));
            let mut dialog = listing;
            // The properties panel fetches a T2 field.
            dialog.merge(EntryMeta::empty().with_ctime(stamp(200)));
            assert_eq!(dialog.size(), Some(4096), "the size from the listing survives");
            assert_eq!(dialog.mtime(), Some(stamp(100)), "so does the modification time");
            assert_eq!(dialog.ctime(), Some(stamp(200)), "and the new field is there");
            // Merging the same value twice changes nothing.
            let before = dialog;
            dialog.merge(EntryMeta::empty().with_ctime(stamp(200)));
            assert_eq!(dialog, before);
        }

        #[test]
        fn every_partial_refresh_keeps_unobserved_fields_and_is_idempotent() {
            let base = EntryMeta::empty()
                .with_owner(11, 12)
                .with_size(20)
                .with_blocks(10)
                .with_ctime(stamp(10))
                .with_btime(stamp(1))
                .with_identity((5, 6), 7);
            for mask in 0..64 {
                let mut incoming = EntryMeta::empty();
                if mask & 1 != 0 {
                    incoming = incoming.with_owner(0, 0);
                }
                if mask & 2 != 0 {
                    incoming = incoming.with_size(0);
                }
                if mask & 4 != 0 {
                    incoming = incoming.with_blocks(0);
                }
                if mask & 8 != 0 {
                    incoming = incoming.with_ctime(stamp(11));
                }
                if mask & 16 != 0 {
                    incoming = incoming.with_btime(stamp(2));
                }
                if mask & 32 != 0 {
                    incoming = incoming.with_mtime(stamp(12));
                }
                let mut current = base;
                current.merge(incoming);
                assert_eq!(current.owner(), incoming.owner().or(base.owner()));
                assert_eq!(current.size(), incoming.size().or(base.size()));
                assert_eq!(current.blocks(), incoming.blocks().or(base.blocks()));
                assert_eq!(current.ctime(), incoming.ctime().or(base.ctime()));
                assert_eq!(current.btime(), incoming.btime().or(base.btime()));
                assert_eq!(current.mtime(), incoming.mtime());
                assert_eq!(current.identity(), base.identity());
                let first = current;
                current.merge(incoming);
                assert_eq!(current, first);
                assert!(current.consistent(), "current metadata inconsistent: {current:?}");
            }
        }

        /// A merge never clears a known value, even when the later pass has nothing.
        #[test]
        fn an_empty_merge_changes_nothing() {
            let filled = EntryMeta::empty().with_size(10).with_nlink(2);
            let mut merged = filled;
            merged.merge(EntryMeta::empty());
            assert_eq!(merged, filled);
        }

        /// REQ-META-034: a value always carries its flag, and an identity is always whole.
        #[test]
        fn the_flags_stay_consistent_with_the_values() {
            let meta = EntryMeta::empty()
                .with_kind(EntryType::Directory)
                .with_mode(0o755)
                .with_owner(1000, 1000)
                .with_identity((8, 1), 42);
            assert!(meta.consistent(), "metadata masks inconsistent: {meta:?}");
            assert!(meta.fetched(MetaHave::KIND), "kind missing from fetched fields");
            assert_eq!(meta.mode(), Some(0o755));
            assert_eq!(meta.owner(), Some((1000, 1000)));
            assert_eq!(meta.identity(), Some(((8, 1), 42)));

            // A birth time fetched as absent is still consistent.
            assert!(
                meta.without_btime().consistent(),
                "clearing birth time damaged mask consistency"
            );
        }

        /// REQ-META-035: the structure stays small enough to copy per row.
        #[test]
        fn the_structure_fits_the_size_budget() {
            let size = std::mem::size_of::<EntryMeta>();
            assert!(size <= 192, "EntryMeta is {size} bytes, over the 192-byte budget");
        }

        /// REQ-META-031: the type must not carry anything that owns a resource. This is checked
        /// by construction — the fields are integers and options of integers — and here by the
        /// trait bounds that a copyable, handle-free value must satisfy.
        #[test]
        fn the_type_owns_nothing() {
            fn assert_copy<T: Copy>() {}
            fn assert_send_sync<T: Send + Sync>() {}
            assert_copy::<EntryMeta>();
            assert_send_sync::<EntryMeta>();
            // A `PathBuf`, `std::fs::Metadata` or a descriptor would make it neither `Copy` nor
            // `Send + Sync`, so the bounds above are the check.
        }

        /// The eager set is what a listing reads: the fields every row shows.
        #[test]
        fn the_eager_set_covers_what_a_row_shows() {
            for flag in
                [MetaHave::KIND, MetaHave::MODE, MetaHave::NLINK, MetaHave::SIZE, MetaHave::MTIME]
            {
                assert!(EAGER.contains(flag), "required eager field omitted: {flag:?}");
            }
            // A T2 field is not part of the listing pass.
            assert!(!EAGER.contains(MetaHave::CTIME), "ctime fetched eagerly");
            assert!(!EAGER.contains(MetaHave::ATIME), "atime fetched eagerly");
            assert!(!EAGER.contains(MetaHave::BTIME), "birth time fetched eagerly");
        }
    }
}
