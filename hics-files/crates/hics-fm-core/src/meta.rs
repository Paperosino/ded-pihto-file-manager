//! How a file's mode and ownership are shown (docs/spec/08-metadata.md REQ-META-005/006/007).
//!
//! Two rules matter beyond the obvious:
//!
//! * a symbolic mode is nine characters, and the ones people get wrong are the *special*
//!   bits — a set-uid root binary and a set-gid directory look different, and a sticky
//!   directory (every `/tmp`) must not render as a plain one (REQ-META-005);
//! * an owner name may be unavailable. `NSS` can fail, a uid may belong to a deleted user,
//!   and a listing on a foreign filesystem may carry a uid this machine never heard of.
//!   Showing the number instead of "unknown" is what lets a person still act on the file
//!   (REQ-META-006/007).

/// A symbolic permission string such as `rwxr-xr-x`.
///
/// The special bits follow `ls`: set-uid shows as `s` (or `S` when the execute bit is
/// clear), set-gid as `s`/`S` in the group triplet, and sticky as `t`/`T` on other-execute.
#[must_use]
pub fn symbolic_mode(mode: u32) -> String {
    let mut out = String::with_capacity(9);
    for (shift, special, special_char) in
        [(6u32, 0o4000u32, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')]
    {
        let triple = (mode >> shift) & 0o7;
        let read = triple & 0o4 != 0;
        let write = triple & 0o2 != 0;
        let execute = triple & 0o1 != 0;
        out.push(if read { 'r' } else { '-' });
        out.push(if write { 'w' } else { '-' });
        let has_special = mode & special != 0;
        out.push(match (has_special, execute) {
            (true, true) => special_char,
            // The bit is set but the execute bit is not: upper case says "set, but no
            // permission to use it", which is exactly what `ls -l` shows.
            (true, false) => special_char.to_ascii_uppercase(),
            (false, true) => 'x',
            (false, false) => '-',
        });
    }
    out
}

/// The octal form shown in a tooltip (REQ-META-005).
///
/// Four digits, because `0755` and `4755` differ in a way people compare at a glance.
#[must_use]
pub fn octal_mode(mode: u32) -> String {
    format!("{:04o}", mode & 0o7777)
}

/// One side of the ownership pair, resolved against whatever the system can tell us.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Owner {
    /// A name was found.
    Named(String),
    /// The id is known but no name: the number is shown so the file is still actionable.
    Numeric(u32),
}

impl Owner {
    /// Resolve `id` with `lookup`, falling back to the number.
    #[must_use]
    pub fn resolve(id: u32, lookup: impl FnOnce(u32) -> Option<String>) -> Self {
        match lookup(id) {
            Some(name) if !name.is_empty() => Self::Named(name),
            _ => Self::Numeric(id),
        }
    }

    /// The text to display.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Self::Named(name) => name.clone(),
            Self::Numeric(id) => id.to_string(),
        }
    }

    /// The same `owner:group` pair a shell shows.
    #[must_use]
    pub fn pair(owner: &Self, group: &Self) -> String {
        format!("{}:{}", owner.display(), group.display())
    }
}

/// Whether a time has a value the file can show.
///
/// `btime` is absent on filesystems that do not record creation time. REQ-META-011 says the
/// row is *hidden* in that case, not shown as a dash: a dash suggests "we looked and found
/// nothing", while an absent creation time means the filesystem cannot answer at all.
#[must_use]
pub fn optional_time(value: Option<i64>) -> Option<String> {
    value.map(|seconds| seconds.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-META-005: the ordinary triples.
    #[test]
    fn plain_permissions_render_as_three_triples() {
        assert_eq!(symbolic_mode(0o755), "rwxr-xr-x");
        assert_eq!(symbolic_mode(0o644), "rw-r--r--");
        assert_eq!(symbolic_mode(0o600), "rw-------");
        assert_eq!(symbolic_mode(0), "---------");
        assert_eq!(symbolic_mode(0o777), "rwxrwxrwx");
    }

    /// The special bits: a set-uid binary and a sticky directory must not look ordinary.
    #[test]
    fn special_bits_are_visible() {
        // set-uid root executable, as `sudo` itself is.
        assert_eq!(symbolic_mode(0o4755), "rwsr-xr-x");
        // set-gid directory, as shared project folders are.
        assert_eq!(symbolic_mode(0o2775), "rwxrwsr-x");
        // Sticky /tmp.
        assert_eq!(symbolic_mode(0o1777), "rwxrwxrwt");
    }

    /// A special bit without the matching execute bit is upper case, exactly as `ls` shows.
    #[test]
    fn a_special_bit_without_execute_is_upper_case() {
        assert_eq!(symbolic_mode(0o4644), "rwSr--r--");
        assert_eq!(symbolic_mode(0o2644), "rw-r-Sr--");
        assert_eq!(symbolic_mode(0o1644), "rw-r--r-T");
    }

    #[test]
    fn the_octal_form_keeps_four_digits() {
        assert_eq!(octal_mode(0o755), "0755");
        assert_eq!(octal_mode(0o4755), "4755");
        assert_eq!(octal_mode(0o1777), "1777");
        // File-type bits are not part of the permission triple and must not leak in.
        assert_eq!(octal_mode(0o100755), "0755");
    }

    /// REQ-META-006/007: a failing lookup falls back to the number, never to "unknown".
    #[test]
    fn an_unresolvable_owner_falls_back_to_the_number() {
        let named = Owner::resolve(1000, |_| Some("anna".to_owned()));
        assert_eq!(named, Owner::Named("anna".to_owned()));
        assert_eq!(named.display(), "anna");

        let numeric = Owner::resolve(4242, |_| None);
        assert_eq!(numeric, Owner::Numeric(4242));
        assert_eq!(numeric.display(), "4242", "a numeric id is still actionable");

        // A directory entry for an empty name is not a name.
        assert_eq!(Owner::resolve(7, |_| Some(String::new())), Owner::Numeric(7));
    }

    #[test]
    fn owner_and_group_join_with_a_colon() {
        let owner = Owner::Named("anna".to_owned());
        let group = Owner::Numeric(1000);
        assert_eq!(Owner::pair(&owner, &group), "anna:1000");
    }

    /// REQ-META-011: an absent creation time hides the row rather than showing a dash.
    #[test]
    fn an_absent_time_is_absent_not_a_dash() {
        assert_eq!(optional_time(None), None);
        assert_eq!(optional_time(Some(1700)), Some("1700".to_owned()));
    }
}
#[cfg(test)]
mod real_file_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The rendering is checked against modes the kernel actually reports for files on
    /// disk, not only against numbers written in a test: a mode string that disagrees with
    /// `ls -l` is wrong however good the reasoning behind it.
    #[test]
    fn modes_of_real_files_match_their_permission_bits() -> Result<(), std::io::Error> {
        let root = tempfile::tempdir()?;
        let cases: [(&str, u32, &str, &str); 5] = [
            ("plain", 0o644, "rw-r--r--", "0644"),
            ("suid", 0o4755, "rwsr-xr-x", "4755"),
            ("setgid_nox", 0o2644, "rw-r-Sr--", "2644"),
            ("exec", 0o755, "rwxr-xr-x", "0755"),
            ("private", 0o600, "rw-------", "0600"),
        ];
        for (name, mode, expected, expected_octal) in cases {
            let path = root.path().join(name);
            std::fs::write(&path, b"x")?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))?;
            let actual_mode = std::fs::metadata(&path)?.permissions().mode() & 0o7777;
            assert_eq!(actual_mode, mode, "{name} did not keep its mode");
            assert_eq!(symbolic_mode(actual_mode), expected, "{name}");
            assert_eq!(octal_mode(actual_mode), expected_octal, "{name}");
        }
        // A directory with the sticky bit set, as `/tmp` has.
        let sticky = root.path().join("sticky");
        std::fs::create_dir(&sticky)?;
        std::fs::set_permissions(&sticky, std::fs::Permissions::from_mode(0o1777))?;
        let mode = std::fs::metadata(&sticky)?.permissions().mode() & 0o7777;
        assert_eq!(symbolic_mode(mode), "rwxrwxrwt");
        Ok(())
    }
}
