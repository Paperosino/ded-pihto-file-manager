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
        if (major, minor, ino) == (value.stx_dev_major, value.stx_dev_minor, value.stx_ino) {
            value.stx_attributes_mask |= flag;
            value.stx_attributes |= flag;
        }
    }
    value
}
