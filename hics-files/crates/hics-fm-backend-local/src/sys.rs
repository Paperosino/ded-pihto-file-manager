//! sys module for src.
pub(crate) mod acl_wire;
pub(crate) mod mount_table;
mod native;
pub(crate) mod reactor;
pub(crate) mod removal;
pub(crate) mod stat_batch;

pub(crate) use native::{
    LAZY_MASK, LISTING_MASK, batch_filesystem, decode_records, kind, mkdir_at, mount_flags,
    name_limit, open_at, read_directory, stat_at, stat_listing_at, statvfs_at,
};

pub(crate) mod access;
pub(crate) mod copy_io;
pub(crate) mod fatal;
pub(crate) mod fiemap;
pub mod inotify;
pub(crate) mod launch;
pub mod linux;
pub mod sealed;
pub(crate) mod xattr_fd;

#[cfg(test)]
pub(crate) use tests::test_flags;

#[cfg(test)]
mod tests {
    pub(crate) mod test_flags {
        //! Test-only statx attribute injection for one fixture inode.
        use std::cell::Cell;
        thread_local! {
            static FLAGS: Cell<Option<(u32, u32, u64, u64)>> = const { Cell::new(None) };
        }
        pub(crate) fn set(value: Option<(u32, u32, u64, u64)>) {
            FLAGS.set(value);
        }
        pub(crate) fn with_flags(mut value: libc::statx) -> libc::statx {
            if let Some((major, minor, ino, flag)) = FLAGS.get() {
                if (major, minor, ino) == (value.stx_dev_major, value.stx_dev_minor, value.stx_ino)
                {
                    value.stx_attributes_mask |= flag;
                    value.stx_attributes |= flag;
                }
            }
            value
        }
    }
}
