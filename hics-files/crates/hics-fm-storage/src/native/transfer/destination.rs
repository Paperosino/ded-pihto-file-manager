//! destination module for transfer.
use super::*;

/// # Errors: returns an error when the operation fails.
pub(super) fn target(base: &Url, name: &str) -> Result<Url> {
    if !component(base.scheme(), name) || name.len() > 255 {
        return Err(crate::StorageError::InvalidName);
    }
    let mut url = base.clone();
    url.path_segments_mut().map_err(|_| crate::StorageError::Invalid)?.pop_if_empty().push(name);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_names_are_checked_before_normalization_or_io() -> Result<()> {
        for scheme in ["sftp", "smb", "ftp", "ftps", "davs"] {
            let uri = format!("{scheme}://host/share/");
            let base = endpoint(&uri)?;
            for bad in ["%00", "%0D", "%0a", "%2F", "%5C", "..", "%2e%2E", ".", "%FF"] {
                assert!(endpoint(&format!("{uri}a/{bad}/b")).is_err(), "{scheme}: {bad}");
            }
            for bad in ["", ".", "..", "a/b", "a\\b", "a\nb", "a\0b"] {
                assert_eq!(target(&base, bad), Err(crate::StorageError::InvalidName));
            }
            for special in ["a:b", "a<b", "a>b", "a|b", "a?b", "a*b", "a\"b", "a.", "a "] {
                assert_eq!(target(&base, special).is_err(), scheme == "smb");
            }
            for good in ["Пример 1", "%2F", "A&B"] {
                let url = target(&base, good)?;
                assert_eq!(
                    decode(url.path().rsplit('/').next().ok_or(crate::StorageError::Invalid)?)?,
                    good
                );
            }
        }
        assert!(
            endpoint("smb://host/share/bad%3Aname").is_err(),
            "SMB destination accepted a percent-encoded colon in the final component"
        );
        Ok(())
    }

    #[test]
    fn object_storage_has_no_posix_mutations() {
        let caps = s3::caps(false);
        assert_eq!(caps["copyDelete"], false);
        assert_eq!(s3::caps(true)["copyDelete"], true);
        assert_eq!(s3::caps(true)["rename"], false);
        for action in ["rename", "xattr", "watch"] {
            assert_eq!(caps[action], false);
        }
        assert_eq!(caps["readOnly"], true);
        assert!(
            endpoint("s3://user:secret@example.invalid/bucket/").is_err(),
            "S3 destination accepted embedded credentials"
        );
        assert!(
            endpoint("s3://example.invalid/bucket/?key=secret").is_err(),
            "S3 destination accepted a credential-bearing query"
        );
    }
}

#[cfg(test)]
mod local_tests {
    use super::*;
    use std::{
        io::{Read, Write},
        os::unix::fs::symlink,
    };

    #[test]
    fn download_confines_publication_and_keeps_existing_names()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("download");
        std::fs::create_dir(&path)?;
        let parent = pin(&path, true)?;
        let mut stage = tempfile::tempfile_in(&path)?;
        stage.write_all(b"payload")?;
        assert!(publish(&parent, &path, &stage, "../escape").is_err(), "escaped destination");
        hics_fm_test_fs::assert_absent!(temp.path().join("escape"));
        std::fs::write(path.join("taken"), b"original")?;
        assert!(
            matches!(publish(&parent, &path, &stage, "taken"), Err(crate::StorageError::Exists)),
            "occupied destination was not reported"
        );
        assert_eq!(std::fs::read(path.join("taken"))?, b"original");
        publish(&parent, &path, &stage, "result")?;
        assert_eq!(std::fs::read(path.join("result"))?, b"payload");
        let moved = temp.path().join("old");
        std::fs::rename(&path, &moved)?;
        std::fs::create_dir(&path)?;
        assert!(
            matches!(publish(&parent, &path, &stage, "other"), Err(crate::StorageError::Changed)),
            "directory replacement was not reported"
        );
        hics_fm_test_fs::assert_absent!(path.join("other"));
        hics_fm_test_fs::assert_absent!(moved.join("other"));
        Ok(())
    }

    #[test]
    fn upload_cursors_remain_independent_after_replacement()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("source");
        std::fs::write(&path, b"first")?;
        let mut original = pin(&path, false)?;
        std::fs::remove_file(&path)?;
        std::fs::write(&path, b"other")?;
        symlink(temp.path(), temp.path().join("alias"))?;
        assert!(pin(&temp.path().join("alias/source"), false).is_err(), "redirected source");
        assert!(pin(&temp.path().join("missing/../source"), false).is_err(), "parent traversal");
        assert!(pin(Path::new("source"), false).is_err(), "implicit working directory");
        for reader in [&mut hics_fm_vfs::resolution::read_pin(&original)?, &mut original] {
            let mut data = Vec::new();
            reader.read_to_end(&mut data)?;
            assert_eq!(data, b"first");
        }
        Ok(())
    }
}
