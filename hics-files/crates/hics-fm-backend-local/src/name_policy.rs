//! Additional filesystem-specific restrictions for user-chosen leaf names.
//! Generic component checks (slash, NUL, dot entries) belong to EntryName.
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::{fs::File, io, os::fd::AsRawFd};

/// Rules determined from a pinned directory, not its mount path or extension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NamePolicy {
    fat: bool,
    restricted: bool,
}

impl NamePolicy {
    fn from_magic(magic: i64) -> Self {
        // Linux MSDOS_SUPER_MAGIC, EXFAT_SUPER_MAGIC and native NTFS_SB_MAGIC.
        let fat = matches!(magic, 0x4d44 | 0x2011_bab0);
        Self { fat, restricted: fat || magic == 0x5346_544e }
    }

    /// Probe in a blocking worker once per batch directory. The mutation checks again.
    pub fn for_directory(dir: &File) -> std::io::Result<Self> {
        Ok(Self::from_magic(rustix::fs::fstatfs(dir)?.f_type))
    }

    /// A stable translation key, or None when no additional restriction applies.
    pub fn issue(self, name: &[u8]) -> Option<&'static str> {
        if self.fat && reserved(name) {
            Some("rename.reserved_device")
        } else if self.restricted && forbidden(name) {
            Some("rename.forbidden_character")
        } else {
            None
        }
    }
}

fn reserved(name: &[u8]) -> bool {
    let stem = name.split(|&b| b == b'.').next().unwrap_or_default().trim_ascii_end();
    match stem {
        [_, _, _] => {
            [b"CON", b"PRN", b"AUX", b"NUL"].iter().any(|key| stem.eq_ignore_ascii_case(*key))
        },
        [prefix @ .., b'1'..=b'9'] => {
            prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT")
        },
        _ => false,
    }
}

fn forbidden(name: &[u8]) -> bool {
    name.iter().any(|b| matches!(b, b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|' | b'\\'))
}

pub(crate) fn check(dir: &File, name: &[u8], uri: &Uri) -> Result<(), VfsError> {
    if reserved(name) || forbidden(name) {
        let policy = NamePolicy::for_directory(dir).map_err(|e| VfsError::from_io(e, uri))?;
        if let Some(key) = policy.issue(name) {
            return Err(VfsError::InvalidInput(key.into()));
        }
    }
    Ok(())
}

/// Only name length relative to this held directory can establish the component limit.
/// A valid leaf whose full path is too long must not get a fabricated NAME_MAX.
pub(crate) fn exceeded_limit(dir: &File, name: &[u8]) -> Option<u64> {
    let length = u64::try_from(name.len()).ok()?;
    crate::sys::name_limit(dir.as_raw_fd()).filter(|limit| length > *limit)
}

/// Classify a refusal of publishing a leaf in a held directory before publication.
pub(crate) fn leaf_error(error: io::Error, dir: &File, name: &[u8], uri: &Uri) -> VfsError {
    if error.raw_os_error() == Some(libc::ENAMETOOLONG) {
        return VfsError::NameTooLong {
            uri: uri.clone(),
            max: exceeded_limit(dir, name),
            source: error,
        };
    }
    VfsError::from_write(error, uri)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_stems_and_extensions_are_volume_specific() {
        let unix = NamePolicy::from_magic(0xef53);
        let ntfs = NamePolicy::from_magic(0x5346_544e);
        for magic in [0x4d44, 0x2011_bab0] {
            let policy = NamePolicy::from_magic(magic);
            let mut names = vec!["con".to_owned(), "PrN".into(), "aUX".into(), "NuL".into()];
            for port in 1..=9 {
                names.extend([format!("cOm{port}"), format!("LpT{port}")]);
            }
            for stem in names {
                for extension in ["", ".txt", ".tar.gz", " .data"] {
                    let name = format!("{stem}{extension}");
                    assert_eq!(
                        policy.issue(name.as_bytes()),
                        Some("rename.reserved_device"),
                        "{magic:x} {name:?}"
                    );
                    assert_eq!(unix.issue(name.as_bytes()), None, "POSIX {name:?}");
                    assert_eq!(ntfs.issue(name.as_bytes()), None, "NTFS {name:?}");
                }
            }
            for name in [b"COM0".as_slice(), b"lpt10", b".NUL", b"CONSOLE", b"report.con", b"x\xff"]
            {
                assert_eq!(policy.issue(name), None, "{magic:x} {name:?}");
            }
            for invalid in b":*?\"<>|\\" {
                let name = [b'a', *invalid, b'b'];
                for rules in [policy, ntfs] {
                    assert_eq!(
                        rules.issue(&name),
                        Some("rename.forbidden_character"),
                        "{rules:?} {name:?}"
                    );
                }
                assert_eq!(unix.issue(&name), None, "POSIX {name:?}");
            }
        }
    }
}
