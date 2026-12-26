//! sys module for src.
pub(crate) mod acl_wire;
pub(crate) mod mount_table;
mod native;
pub(crate) mod reactor;
pub(crate) mod removal;
pub(crate) mod stat_batch;
#[cfg(test)]
pub(crate) mod test_flags;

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
