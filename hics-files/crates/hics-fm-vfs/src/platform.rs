//! Startup policy, independent of individual filesystem feature probes.

/// # Errors: returns an error when the operation fails.
/// Enforce the minimum Linux release before any job or GUI startup.
/// On failure return the observed release as a parameter for the entry point.
pub fn check_linux_release() -> Result<(), crate::VfsError> {
    let uts = rustix::system::uname();
    let release = uts.release().to_string_lossy();
    if supported(&release) {
        Ok(())
    } else {
        Err(crate::VfsError::UnsupportedRelease(release.escape_default().to_string()))
    }
}

fn supported(release: &str) -> bool {
    let Some((major, rest)) = release.split_once('.') else { return false };
    let minor = rest.split(['.', '-', '+']).next().unwrap_or_default();
    if !major.bytes().chain(minor.bytes()).all(|b| b.is_ascii_digit()) {
        return false;
    }
    matches!((major.parse::<u32>(),minor.parse::<u32>()),(Ok(a),Ok(b)) if (a,b)>=(6,18))
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_floor_is_numeric() {
        for (input, expected) in [
            ("6.9.9", false),
            ("6.17.99", false),
            ("6.18", true),
            ("6.18.0-arch1", true),
            ("7.0.0+", true),
            ("6.100", true),
            ("6.18fake", false),
            ("7", false),
            ("6.", false),
            ("", false),
        ] {
            assert_eq!(super::supported(input), expected, "Linux release gate for {input:?}");
        }
    }
}
