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
