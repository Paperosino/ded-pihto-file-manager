pub(crate) mod acl_wire;
mod native;
pub(crate) mod removal;

pub(crate) use native::{
    batch_filesystem, decode_records, is_nfs, kind, mkdir_at, mount_flags, name_limit, open_at,
    read_directory, stat_at, stat_listing_at, statvfs_at,
};

pub(crate) mod access;
pub(crate) mod copy_io;
pub mod inotify;
pub mod linux;
pub mod sealed;
pub(crate) mod xattr_fd;
