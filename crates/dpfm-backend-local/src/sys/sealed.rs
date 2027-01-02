//! Linux sealed-memory transport. No source/cache pathname is opened by this wrapper.
use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

/// Return an immutable anonymous descriptor positioned at the start.
pub fn sealed_input(bytes: &[u8]) -> io::Result<File> {
    // SAFETY: a static NUL-terminated name; no borrowed memory is retained by the kernel.
    let descriptor = unsafe {
        libc::memfd_create(c"hics-thumbnail".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING)
    };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful memfd_create returns a new owned fd, adopted exactly once.
    let owned = unsafe { OwnedFd::from_raw_fd(descriptor) };
    let mut file = File::from(owned);
    file.write_all(bytes)?;
    file.seek(SeekFrom::Start(0))?;
    // SAFETY: F_ADD_SEALS consumes an integer flags value, not a pointer. File owns the fd.
    if unsafe {
        libc::fcntl(
            file.as_raw_fd(),
            libc::F_ADD_SEALS,
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_is_fully_sealed_and_rewound() -> io::Result<()> {
        use std::io::Read;
        let mut input = sealed_input(b"opaque bytes")?;
        // SAFETY: F_GET_SEALS consumes no third argument; the fd is owned and still live.
        let seals = unsafe { libc::fcntl(input.as_raw_fd(), libc::F_GET_SEALS) };
        let required =
            libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        assert_eq!(seals & required, required);
        assert!(input.set_len(0).is_err(), "sealed input allowed truncation to zero bytes");
        assert!(input.write_all(b"mutate").is_err(), "sealed input accepted a six-byte mutation");
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"opaque bytes");
        Ok(())
    }
}
