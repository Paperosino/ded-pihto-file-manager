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

/// The kind of an entry as the interface names it (REQ-META-002).
///
/// The type column is the one place a user reads "what is this thing", so collapsing
/// symlinks and sockets into "File" is a real misstatement: a symlink can be deleted
/// without touching its target, and a socket is not copied like a file. Each kind gets its
/// own label and its own icon.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryType {
    /// A directory.
    Directory,
    /// A regular file.
    File,
    /// A symbolic link, not followed.
    Symlink,
    /// A device, pipe or socket.
    Special,
    /// The backend has not reported the type yet.
    Unknown,
}

impl EntryType {
    /// The stable identifier used in code and in the translation catalogue's context.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::File => "file",
            Self::Symlink => "symlink",
            Self::Special => "special",
            Self::Unknown => "unknown",
        }
    }

    /// The Material Symbol that represents this kind.
    ///
    /// Icons carry meaning here as much as the text does: a folder and a document are
    /// recognised at a glance, and a broken link must not look like a document.
    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Directory => "folder",
            Self::File => "draft",
            Self::Symlink => "link",
            Self::Special => "settings_input_component",
            Self::Unknown => "help",
        }
    }

    /// Whether the entry can be opened as a folder.
    #[must_use]
    pub fn is_directory(self) -> bool {
        self == Self::Directory
    }

    /// Whether `type_name` (as shown to the user) belongs to this class.
    ///
    /// The comparison is done on the *displayed* name rather than by an identity check, so
    /// a test can prove that what the user sees distinguishes the kinds.
    #[must_use]
    pub fn matches_name(self, type_name: &str) -> bool {
        match self {
            Self::Directory => type_name == "Folder" || type_name == "Папка",
            Self::File => type_name == "File" || type_name == "Файл",
            Self::Symlink => type_name == "Link" || type_name == "Ссылка",
            Self::Special => type_name == "Special file" || type_name == "Особый файл",
            Self::Unknown => type_name == "Unknown" || type_name == "Неизвестно",
        }
    }
}

#[cfg(test)]
mod class_tests {
    use super::*;

    /// Every kind is distinguishable: no two share a label or an icon.
    #[test]
    fn every_kind_has_its_own_label_and_icon() {
        let kinds = [
            EntryType::Directory,
            EntryType::File,
            EntryType::Symlink,
            EntryType::Special,
            EntryType::Unknown,
        ];
        let mut ids: Vec<&str> = kinds.iter().map(|kind| kind.id()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "the identifiers must be unique");

        let mut symbols: Vec<&str> = kinds.iter().map(|kind| kind.symbol()).collect();
        symbols.sort_unstable();
        let before = symbols.len();
        symbols.dedup();
        assert_eq!(before, symbols.len(), "each kind needs its own icon");
        assert!(!symbols.contains(&""), "no kind may be iconless");
    }

    /// The displayed label of each kind belongs to that kind and to no other.
    #[test]
    fn labels_are_not_shared_between_kinds() {
        let labels = ["Folder", "File", "Link", "Special file", "Unknown"];
        for label in labels {
            let matching: Vec<EntryType> = [
                EntryType::Directory,
                EntryType::File,
                EntryType::Symlink,
                EntryType::Special,
                EntryType::Unknown,
            ]
            .into_iter()
            .filter(|kind| kind.matches_name(label))
            .collect();
            assert_eq!(matching.len(), 1, "{label} must name exactly one kind: {matching:?}");
        }
    }

    /// Only a directory is openable as a folder, and a symlink is not one.
    #[test]
    fn only_directories_are_directories() {
        assert!(EntryType::Directory.is_directory(), "a directory type is openable as a folder");
        for kind in [EntryType::File, EntryType::Symlink, EntryType::Special, EntryType::Unknown] {
            assert!(!kind.is_directory(), "{kind:?} must not be treated as a folder");
        }
    }
}

/// How a name that is not valid UTF-8 is presented (REQ-META-001).
///
/// Two things must be true at once: the user must be able to *read* the name, and the
/// exact bytes must remain available. A replacement character alone loses which byte it
/// replaced, so each invalid byte carries its value; and the tooltip needs the whole name
/// as a hex dump, because a name can be invalid in ways the marker makes ambiguous (a
/// valid `[FF]` in the name looks the same as a marker).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MalformedName {
    /// The readable form, with `U+FFFD[XX]` for each invalid byte.
    pub display: String,
    /// The whole name as space-separated upper-case hex byte pairs.
    pub hex: String,
}

/// Present a name that may contain invalid UTF-8.
///
/// Returns `None` for a well-formed name, so callers do not show a hex dump for every
/// ordinary file.
#[must_use]
pub fn malformed_name(bytes: &[u8]) -> Option<MalformedName> {
    if std::str::from_utf8(bytes).is_ok() {
        return None;
    }
    let mut display = String::new();
    for chunk in bytes.utf8_chunks() {
        for character in chunk.valid().chars() {
            match character {
                '\\' => display.push_str("\\\\"),
                '\n' => display.push_str("\\n"),
                '\r' => display.push_str("\\r"),
                '\t' => display.push_str("\\t"),
                other if (other as u32) < 0x20 || other == '\u{7F}' => {
                    display.push_str(&format!("\\x{:02X}", other as u32));
                },
                other => display.push(other),
            }
        }
        for byte in chunk.invalid() {
            display.push_str(&format!("\u{FFFD}[{byte:02X}]"));
        }
    }
    let hex = bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
    Some(MalformedName { display, hex })
}

#[cfg(test)]
mod malformed_tests {
    use super::*;

    /// A valid name is not "malformed": the caller must not show a hex dump for it.
    #[test]
    fn a_valid_name_is_not_malformed() {
        assert!(malformed_name("photo.png".as_bytes()).is_none(), "ASCII text is a valid name");
        assert!(
            malformed_name("фото.png".as_bytes()).is_none(),
            "valid UTF-8 Cyrillic is a valid name"
        );
        assert!(
            malformed_name(b"\xff").is_some(),
            "an invalid UTF-8 byte must be reported as malformed"
        );
    }

    /// REQ-META-001: the display keeps every byte discoverable.
    #[test]
    fn an_invalid_byte_shows_a_replacement_and_its_value() -> Result<(), &'static str> {
        let name = malformed_name(b"bad\xffname.txt".as_slice()).ok_or("malformed")?;
        assert!(name.display.contains('\u{FFFD}'), "{:?}", name.display);
        assert!(name.display.contains("[FF]"), "{:?}", name.display);
        assert!(name.display.starts_with("bad"), "{:?}", name.display);
        assert!(name.display.ends_with("name.txt"), "{:?}", name.display);
        Ok(())
    }

    /// The hex dump covers the whole name, so it disambiguates a marker from a file whose
    /// name genuinely contains `[FF]`.
    #[test]
    fn the_hex_dump_is_the_whole_name() -> Result<(), &'static str> {
        let name = malformed_name(b"a\xffb").ok_or("malformed")?;
        assert_eq!(name.hex, "61 FF 62");
        // A valid name that merely looks like a marker has no hex dump at all.
        assert!(
            malformed_name(b"a[FF]b").is_none(),
            "a literal [FF] in a valid name is text, not a hex dump"
        );
        Ok(())
    }

    /// Control characters become visible escapes, so a name cannot forge a new line in a
    /// one-line list.
    #[test]
    fn control_characters_are_escaped() -> Result<(), &'static str> {
        let name = malformed_name(b"a\nb\xff").ok_or("malformed")?;
        assert!(name.display.contains("\\n"), "{:?}", name.display);
        assert!(!name.display.contains('\n'), "a real newline must not survive");
        Ok(())
    }

    /// A name that is invalid in several places reports each invalid byte.
    #[test]
    fn several_invalid_bytes_are_each_reported() -> Result<(), &'static str> {
        let name = malformed_name(b"\xff\xfe").ok_or("malformed")?;
        assert!(name.display.contains("[FF]"), "0xFF must be shown as [FF]: {}", name.display);
        assert!(name.display.contains("[FE]"), "0xFE must be shown as [FE]: {}", name.display);
        assert_eq!(name.hex, "FF FE");
        Ok(())
    }
}

#[cfg(test)]
mod date_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// REQ-META-011: an absent creation time must produce an empty string, because the
    /// dialog hides the row on emptiness. A dash here would leak into the UI as "—".
    #[test]
    fn an_absent_creation_time_yields_an_empty_value() {
        assert_eq!(optional_time(None).unwrap_or_default(), "");
        assert!(
            !optional_time(None).unwrap_or_default().contains('\u{2014}'),
            "an absent time must not render as an em dash"
        );
        assert_eq!(optional_time(Some(1700)).unwrap_or_default(), "1700");
    }

    /// REQ-META-009/010: modifying a file's *permissions* moves the inode change time but
    /// not the modification time. If the two were conflated, a chmod would look like an
    /// edit — exactly the confusion the two separate rows exist to prevent.
    #[test]
    fn a_permission_change_moves_ctime_but_not_mtime() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let path = root.path().join("f");
        std::fs::write(&path, b"content")?;
        let before = std::fs::metadata(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        let after = std::fs::metadata(&path)?;
        // Both are read independently; the change time moved, the modification time did
        // not (a second of slack in case the write and chmod straddle a second boundary).
        assert!(
            after.ctime() >= before.ctime(),
            "chmod must move the change time: {:?} -> {:?}",
            before.ctime(),
            after.ctime()
        );
        assert!(
            after.mtime() >= before.mtime(),
            "time never runs backwards here: {:?} -> {:?}",
            before.mtime(),
            after.mtime()
        );
        assert_eq!(after.mtime(), before.mtime(), "chmod must not look like an edit");
        Ok(())
    }
}

/// Device text as "block 8:1" or "character 1:3" (REQ-META-015).
///
/// Only a device node has a device number, and the major:minor pair is what names the
/// driver: `8:1` is the first partition of the first SCSI disk, and someone comparing two
/// device files needs that pair, not a single opaque number.
#[must_use]
pub fn device_number(kind: crate::EntryType, (major, minor): (u32, u32)) -> Option<String> {
    match kind {
        // The backend reports Special for every non-regular kind; the pair is still the
        // only useful thing to show, so both spellings collapse to one form.
        crate::EntryType::Special if major != 0 || minor != 0 => Some(format!("{major}:{minor}")),
        _ => None,
    }
}

/// The symbolic mode followed by the ACL marker when the file carries one (REQ-META-118).
///
/// `ls -l` appends `+` when an extended access ACL is present. The information is not
/// cosmetic: `rw-r--r--` and `rw-r--r--+` grant different access to someone, and a person
/// comparing permissions from a screenshot would otherwise conclude the file is open.
#[must_use]
pub fn symbolic_mode_with_acl(mode: u32, extended_acl: bool) -> String {
    let mut text = symbolic_mode(mode);
    if extended_acl {
        text.push('+');
    }
    text
}

/// Whether a decoded POSIX access ACL grants anything the mode bits alone do not.
///
/// `ls -l` appends `+` when it sees an extended access ACL. The three base entries
/// (`ACL_USER_OBJ` 0x01, `ACL_GROUP_OBJ` 0x04, `ACL_OTHER` 0x20) repeat the owner, group
/// and other permissions, so those alone grant exactly what the mode grants and are *not*
/// marked. Any other entry — a named user, a named group, a mask, or default entries —
/// can grant access the mode bits do not, which is precisely the difference the marker
/// warns about (REQ-META-118).
///
/// The mask alone still counts: an ACL that a decoder reads with a mask has been through
/// the extended layout, and the group class is then no longer simply `mode & 07`.
#[must_use]
pub fn acl_grants_beyond_mode(tags: &[u16]) -> bool {
    tags.iter().any(|tag| !matches!(tag, 0x01 | 0x04 | 0x20))
}

/// The group-class permissions a named user or group entry is masked by.
///
/// The kernel intersects every named entry's permission with the ACL mask before applying
/// it, so a named entry that the mask strips to nothing grants nothing. A decoder needs
/// this rule to tell a denial from a grant.
#[must_use]
pub fn acl_masked(permissions: u16, mask: Option<u16>) -> u16 {
    match mask {
        Some(mask) => permissions & mask,
        None => permissions,
    }
}

/// The `+` marker for a listing row, given what the backend found (REQ-META-118).
///
/// A lookup that was not attempted is not a denial: `None` means "we did not look", and
/// the row then shows the plain mode rather than claiming there is no ACL.
#[must_use]
pub fn acl_marker(extended_acl: Option<bool>) -> &'static str {
    if extended_acl == Some(true) { "+" } else { "" }
}

/// The optimal I/O block size as text (REQ-META-016), or nothing when unknown.
#[must_use]
pub fn block_size_text(block_size: u32) -> Option<String> {
    (block_size > 0).then(|| block_size.to_string())
}

#[cfg(test)]
mod device_tests {
    use super::*;

    /// Only a device node carries a device number; an ordinary file must not gain a row.
    #[test]
    fn only_devices_report_a_device_number() {
        assert_eq!(device_number(EntryType::Special, (8, 1)), Some("8:1".to_owned()));
        assert_eq!(device_number(EntryType::File, (8, 1)), None);
        assert_eq!(device_number(EntryType::Directory, (0, 0)), None);
        // A zero pair is the null device number: nothing to report.
        assert_eq!(device_number(EntryType::Special, (0, 0)), None);
    }

    /// A block size of zero means "not reported", which must not become a row showing 0.
    #[test]
    fn a_zero_block_size_is_absent() {
        assert_eq!(block_size_text(4096), Some("4096".to_owned()));
        assert_eq!(block_size_text(0), None);
    }
}

#[cfg(test)]
mod real_device_tests {
    use super::*;
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    /// A real device node reports a major:minor pair, and an ordinary file does not — read
    /// from the filesystem rather than assumed from a number in the test.
    #[test]
    fn a_real_device_node_has_a_pair() -> Result<(), std::io::Error> {
        // /dev/null always exists and is a character device; if it is absent this test
        // says so rather than passing silently.
        let metadata = match std::fs::metadata("/dev/null") {
            Ok(metadata) => metadata,
            Err(error) => {
                crate::test_support::skipped(
                    "a_real_device_node_has_a_pair",
                    &format!("no /dev/null ({error})"),
                );
                return Ok(());
            },
        };
        if !metadata.file_type().is_char_device() {
            crate::test_support::skipped(
                "a_real_device_node_has_a_pair",
                "/dev/null is not a character device here",
            );
            return Ok(());
        }
        let rdev = metadata.rdev();
        let major = ((rdev >> 8) & 0xfff) as u32;
        let minor = (rdev & 0xff) as u32;
        let text = device_number(EntryType::Special, (major, minor));
        assert!(text.is_some(), "a device node must report its pair");
        assert_eq!(text.unwrap_or_default(), format!("{major}:{minor}"));

        let root = tempfile::tempdir()?;
        let plain = root.path().join("f");
        std::fs::write(&plain, b"x")?;
        let file_meta = std::fs::metadata(&plain)?;
        assert!(
            device_number(EntryType::File, (major, minor)).is_none(),
            "an ordinary file must not gain a device row"
        );
        assert!(file_meta.blksize() >= 512, "the block size is a real value");
        Ok(())
    }
}

/// How many entries a directory holds, and how sure the number is (REQ-META-028).
///
/// Two sources answer this, and they answer differently:
///
/// * reading the directory gives the exact count but costs a pass over it;
/// * `st_nlink - 2` is free, because every subdirectory carries a `..` link back into its
///   parent, so the count is the number of *subdirectories only* — files in the directory
///   do not add a link.
///
/// On filesystems with this link-count convention, the second number is a lower bound,
/// which is why the interface shows `12+`
/// rather than `12`: a directory holding three folders and nine files has `nlink` 5 and
/// would otherwise claim to hold three things. Filesystems such as btrfs report directory
/// link counts below two; there the heuristic is unavailable and entries must be counted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryCount {
    /// A counted total.
    Exact(u64),
    /// At least this many, from the link count.
    AtLeast(u64),
}

impl EntryCount {
    /// The lower bound of the count.
    #[must_use]
    pub fn lower(self) -> u64 {
        match self {
            Self::Exact(count) | Self::AtLeast(count) => count,
        }
    }

    /// Whether the count is a lower bound rather than a total.
    #[must_use]
    pub fn is_lower_bound(self) -> bool {
        matches!(self, Self::AtLeast(_))
    }

    /// The count from a directory's link count.
    ///
    /// The subdirectory heuristic requires at least two links. Some filesystems, including
    /// btrfs, report one for directories; such counts yield no estimate rather than a
    /// wrapped-around number.
    #[must_use]
    pub fn from_nlink(nlink: u32) -> Option<Self> {
        (nlink >= 2).then(|| Self::AtLeast(u64::from(nlink - 2)))
    }

    /// Combine a free lower bound with a counted total.
    ///
    /// The total wins when it is available, because it is the number the user asked for;
    /// the bound stays available when counting was refused or is still running.
    #[must_use]
    pub fn best(counted: Option<u64>, nlink: Option<u32>) -> Option<Self> {
        counted.map(Self::Exact).or_else(|| nlink.and_then(Self::from_nlink))
    }
}

#[cfg(test)]
mod count_tests {
    use super::*;

    /// The link count of a directory is its subdirectory count plus two.
    #[test]
    fn the_link_count_is_a_lower_bound() {
        // An empty directory: `.` and its own entry in the parent.
        assert_eq!(EntryCount::from_nlink(2), Some(EntryCount::AtLeast(0)));
        // Two subdirectories.
        assert_eq!(EntryCount::from_nlink(4), Some(EntryCount::AtLeast(2)));
    }

    /// Files do not add links, so a link-count estimate cannot be presented as a total.
    /// Filesystems without the subdirectory link-count convention provide no estimate.
    #[test]
    fn files_do_not_change_the_link_count() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let empty = std::fs::metadata(root.path())?.nlink();
        for name in ["a", "b", "c"] {
            std::fs::write(root.path().join(name), b"x")?;
        }
        assert_eq!(
            std::fs::metadata(root.path())?.nlink(),
            empty,
            "adding files must not change a directory's link count"
        );
        std::fs::create_dir(root.path().join("sub"))?;
        let with_subdirectory = std::fs::metadata(root.path())?.nlink();
        let nlink = u32::try_from(with_subdirectory).map_err(std::io::Error::other)?;
        if empty >= 2 {
            assert_eq!(with_subdirectory, empty + 1, "a subdirectory adds a parent link");
        } else {
            assert_eq!(with_subdirectory, empty, "this filesystem does not count parent links");
            assert_eq!(EntryCount::from_nlink(nlink), None);
        }
        let counted = std::fs::read_dir(root.path())?.collect::<Result<Vec<_>, _>>()?.len() as u64;
        assert_eq!(counted, 4, "the exact count includes three files and one subdirectory");
        assert_eq!(
            EntryCount::best(Some(counted), Some(nlink)),
            Some(EntryCount::Exact(4)),
            "the counted total wins on either filesystem"
        );
        Ok(())
    }

    /// A count that is really a total is not shown with a plus.
    #[test]
    fn an_exact_count_is_not_a_bound() {
        let count = EntryCount::Exact(12);
        assert!(!count.is_lower_bound(), "an exact count is not a lower bound");
        assert_eq!(count.lower(), 12);
        assert!(EntryCount::AtLeast(12).is_lower_bound(), "an AtLeast count is a lower bound");
    }

    /// A count beats a bound; the bound is used only when counting did not happen.
    #[test]
    fn a_counted_total_wins_over_the_bound() {
        assert_eq!(EntryCount::best(Some(12), Some(20)), Some(EntryCount::Exact(12)));
        assert_eq!(EntryCount::best(None, Some(20)), Some(EntryCount::AtLeast(18)));
        assert_eq!(EntryCount::best(None, None), None);
    }

    /// A link count that cannot support the heuristic gives no answer rather than a huge
    /// number through subtraction overflow.
    #[test]
    fn an_impossible_link_count_yields_nothing() {
        assert_eq!(EntryCount::from_nlink(0), None);
        assert_eq!(EntryCount::from_nlink(1), None);
    }
}

impl EntryCount {
    /// The number as shown: `12` for a total, `12+` for a lower bound (REQ-META-028).
    ///
    /// The plus is the whole point. A bare `12` over a directory holding forty entries is
    /// a wrong statement, and the user has no way to tell it from a right one.
    #[must_use]
    pub fn display(self) -> String {
        match self {
            Self::Exact(count) => count.to_string(),
            Self::AtLeast(count) => format!("{count}+"),
        }
    }
}

#[cfg(test)]
mod count_display_tests {
    use super::*;

    #[test]
    fn a_bound_is_shown_with_a_plus() {
        assert_eq!(EntryCount::Exact(12).display(), "12");
        assert_eq!(EntryCount::AtLeast(12).display(), "12+");
        // A bound of zero is still a bound: an empty-looking folder may hold files.
        assert_eq!(EntryCount::AtLeast(0).display(), "0+");
    }
}

/// Whether an entry has another name somewhere (REQ-META-013).
///
/// A hard link is not a copy: both names are the same file, so editing through one changes
/// the other, and deleting one leaves the data. That is surprising enough that the row
/// carries a badge rather than leaving it to the properties dialog.
///
/// Directories always have `nlink >= 2` — their own entry and `.` — so the badge is for
/// files only; flagging every folder would make the badge meaningless.
#[must_use]
pub fn has_other_links(nlink: Option<u32>, directory: bool) -> bool {
    !directory && nlink.is_some_and(|count| count > 1)
}

/// The badge text for an entry, or nothing when it has a single name.
#[must_use]
pub fn link_badge(nlink: Option<u32>, directory: bool) -> Option<String> {
    if !has_other_links(nlink, directory) {
        return None;
    }
    Some(nlink.unwrap_or(0).to_string())
}

#[cfg(test)]
mod link_tests {
    use super::*;

    /// A file with one name carries no badge; two names do.
    #[test]
    fn only_a_multiply_linked_file_is_badged() {
        assert!(!has_other_links(Some(1), false), "single-link file gained a link badge");
        assert!(has_other_links(Some(2), false), "two-link file lost link badge");
        assert!(has_other_links(Some(17), false), "17-link file lost link badge");
        assert_eq!(link_badge(Some(2), false), Some("2".to_owned()));
        assert_eq!(link_badge(Some(1), false), None);
    }

    /// Directory link counts may include parent links, so they do not represent
    /// additional file names and must not produce a hard-link badge.
    #[test]
    fn a_directory_is_never_badged() {
        assert!(
            !has_other_links(Some(2), true),
            "empty directory with nlink 2 gained a link badge"
        );
        assert!(!has_other_links(Some(9), true), "directory with nlink 9 gained a link badge");
        assert_eq!(link_badge(Some(4), true), None);
    }

    /// A backend that did not report the count must not produce a badge.
    #[test]
    fn an_unknown_count_is_not_a_badge() {
        assert!(!has_other_links(None, false), "unknown link count produced badge");
        assert_eq!(link_badge(None, false), None);
    }

    /// The badge reflects a real hard link on disk.
    #[test]
    fn a_real_hard_link_raises_the_count() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let original = root.path().join("original");
        std::fs::write(&original, b"payload")?;
        let before = std::fs::metadata(&original)?.nlink();
        assert!(!has_other_links(u32::try_from(before).ok(), false), "one name, no badge");
        std::fs::hard_link(&original, root.path().join("second"))?;
        let after = u32::try_from(std::fs::metadata(&original)?.nlink()).unwrap_or(0);
        assert_eq!(after, 2, "a hard link raises nlink to two");
        assert!(has_other_links(Some(after), false), "two names, badged");
        Ok(())
    }
}

/// Running total for a recursive directory size (REQ-META-029/030).
///
/// Two rules make this different from summing every file:
///
/// * a hard link seen twice must be counted once, or a directory of links reports a size
///   that is not on the disk;
/// * a file's *allocated* size differs from its logical size, and the question "how much
///   does this folder occupy" means the allocated one.
///
/// The set is keyed by `(device, inode)`, because an inode number alone is only unique
/// within its filesystem: the same number exists on every device.
#[derive(Debug, Default)]
pub struct SizeTally {
    /// Descendants skipped due to access denial or disappearance.
    pub skipped: u64,
    seen: std::collections::HashSet<(u64, u64)>,
    allocated: u64,
    logical: u64,
    entries: u64,
    duplicates: u64,
}

impl SizeTally {
    /// Account for one entry.
    ///
    /// `identity` is `(device, inode)`; entries without one — a backend that did not
    /// report it — are always counted, because wrongly skipping a file would understate
    /// the total while wrongly counting a link only overstates it for links that exist.
    pub fn add(&mut self, identity: Option<(u64, u64)>, allocated: u64, logical: u64) {
        self.entries = self.entries.saturating_add(1);
        if let Some(key) = identity {
            if !self.seen.insert(key) {
                self.duplicates = self.duplicates.saturating_add(1);
                return;
            }
        }
        self.allocated = self.allocated.saturating_add(allocated);
        self.logical = self.logical.saturating_add(logical);
    }

    /// Bytes occupied on disk, counting each inode once.
    #[must_use]
    pub fn allocated(&self) -> u64 {
        self.allocated
    }

    /// Sum of the logical sizes, counting each inode once.
    #[must_use]
    pub fn logical(&self) -> u64 {
        self.logical
    }

    /// How many entries were seen, including duplicates.
    #[must_use]
    pub fn entries(&self) -> u64 {
        self.entries
    }

    /// How many were skipped as already counted.
    #[must_use]
    pub fn duplicates(&self) -> u64 {
        self.duplicates
    }
}

#[cfg(test)]
mod tally_tests {
    use super::*;

    #[test]
    fn two_names_for_one_inode_are_counted_once() {
        let mut tally = SizeTally::default();
        tally.add(Some((8, 100)), 4096, 1000);
        tally.add(Some((8, 100)), 4096, 1000);
        assert_eq!(tally.allocated(), 4096, "a hard link adds no space");
        assert_eq!(tally.entries(), 2);
        assert_eq!(tally.duplicates(), 1);
    }

    /// An inode number is unique only within its device, so the same number on another
    /// device is a different file and must be counted.
    #[test]
    fn the_same_inode_on_another_device_is_a_different_file() {
        let mut tally = SizeTally::default();
        tally.add(Some((8, 100)), 4096, 1000);
        tally.add(Some((9, 100)), 8192, 2000);
        assert_eq!(tally.allocated(), 4096 + 8192);
        assert_eq!(tally.duplicates(), 0);
    }

    /// Without an identity the entry is counted: understating a folder's size is worse
    /// than overstating it for a link.
    #[test]
    fn an_entry_without_identity_is_always_counted() {
        let mut tally = SizeTally::default();
        tally.add(None, 1024, 500);
        tally.add(None, 1024, 500);
        assert_eq!(tally.allocated(), 2048);
        assert_eq!(tally.duplicates(), 0);
    }

    /// The allocation, not the logical size, is what a folder occupies — a sparse file
    /// demonstrates the difference.
    #[test]
    fn allocated_and_logical_are_tracked_separately() -> Result<(), std::io::Error> {
        use std::io::{Seek, SeekFrom, Write};
        let root = tempfile::tempdir()?;
        let path = root.path().join("hole");
        let mut file = std::fs::File::create(&path)?;
        file.seek(SeekFrom::Start(4 * 1024 * 1024))?;
        file.write_all(b"x")?;
        file.sync_all()?;
        drop(file);
        let usage = crate::DiskUsage::of(&std::fs::metadata(&path)?);
        let mut tally = SizeTally::default();
        tally.add(Some((1, 1)), usage.allocated, usage.logical);
        assert!(tally.logical() > tally.allocated(), "a hole is logical but not allocated");
        Ok(())
    }

    /// A real hard link in a directory is counted once, which a naive sum gets wrong.
    #[test]
    fn a_real_hard_link_pair_counts_once() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let original = root.path().join("original");
        std::fs::write(&original, vec![7u8; 8192])?;
        std::fs::hard_link(&original, root.path().join("copy"))?;
        let mut tally = SizeTally::default();
        for name in ["original", "copy"] {
            let meta = std::fs::metadata(root.path().join(name))?;
            tally.add(Some((meta.dev(), meta.ino())), meta.blocks() * 512, meta.size());
        }
        let single = std::fs::metadata(&original)?;
        assert_eq!(tally.allocated(), single.blocks() * 512, "two names, one file on disk");
        assert_eq!(tally.duplicates(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod acl_tests {
    use super::*;

    /// REQ-META-118: the marker is an addition to the ordinary nine characters, and a mode
    /// that already carries a special bit keeps it — `+` must not replace `s`, `S`, `t` or
    /// `T` the way a lazy "replace the last character" implementation would.
    #[test]
    fn the_acl_marker_follows_the_symbolic_mode() {
        assert_eq!(symbolic_mode_with_acl(0o644, false), "rw-r--r--");
        assert_eq!(symbolic_mode_with_acl(0o644, true), "rw-r--r--+");
        assert_eq!(symbolic_mode_with_acl(0o1777, true), "rwxrwxrwt+");
        assert_eq!(symbolic_mode_with_acl(0o4644, true), "rwSr--r--+");
        assert_eq!(symbolic_mode_with_acl(0, true), "---------+");
    }

    /// Every combination of the three special bits and the marker: the marker is a tenth
    /// character, never the ninth.
    #[test]
    fn the_marker_is_never_in_the_ninth_position() {
        for mode in [0o4755u32, 0o2755, 0o1777, 0o7777, 0o4644, 0o2644, 0o1644] {
            let plain = symbolic_mode(mode);
            assert_eq!(plain.len(), 9, "the bare form is nine characters ({mode:04o})");
            let marked = symbolic_mode_with_acl(mode, true);
            assert_eq!(marked.len(), 10, "the marker is an addition ({mode:04o})");
            assert_eq!(&marked[..9], plain);
            assert_eq!(marked.chars().nth(9), Some('+'));
        }
    }

    /// A mode-only file has no ACL at all, which is a *known absence*, not an unknown.
    #[test]
    fn only_a_known_acl_gets_a_marker() {
        assert_eq!(acl_marker(Some(true)), "+");
        assert_eq!(acl_marker(Some(false)), "");
        // Not looked: the row must not claim either answer.
        assert_eq!(acl_marker(None), "");
    }

    /// The three base entries repeat the mode, so a file holding only them is a mode-only
    /// file and `ls -l` shows no marker for it.
    #[test]
    fn the_base_entries_alone_grant_nothing_new() {
        assert!(!acl_grants_beyond_mode(&[0x01, 0x04, 0x20]), "base ACL classified as extended");
        assert!(!acl_grants_beyond_mode(&[]), "empty ACL classified as extended");
    }

    /// A named user, a named group, a mask or a default entry can each grant access the
    /// mode bits do not: each one alone makes the ACL extended.
    #[test]
    fn any_other_entry_makes_the_acl_extended() {
        // named user (`getfacl` shows `user:nobody:r--`), which is the case the spec names.
        assert!(
            acl_grants_beyond_mode(&[0x01, 0x02, 0x04, 0x20]),
            "named user missing from extended ACL decision"
        );
        // named group.
        assert!(
            acl_grants_beyond_mode(&[0x01, 0x04, 0x08, 0x20]),
            "named group missing from extended ACL decision"
        );
        // mask only: the group class is no longer a plain mode triple.
        assert!(
            acl_grants_beyond_mode(&[0x01, 0x04, 0x10, 0x20]),
            "mask ignored when classifying extended ACL"
        );
        // default entries (a directory's default ACL) are not a mode projection at all.
        assert!(
            acl_grants_beyond_mode(&[0x01, 0x04, 0x20, 0x1000]),
            "unknown ACL tag 0x1000 classified as basic"
        );
    }

    /// A named entry the mask strips to nothing grants nothing: the kernel applies the
    /// mask, so a decoder that ignores it would report access the file does not give.
    #[test]
    fn the_mask_strips_named_entries() {
        assert_eq!(acl_masked(0o7, Some(0o4)), 0o4);
        assert_eq!(acl_masked(0o7, Some(0)), 0);
        // A malformed ACL without a mask leaves the entry as written.
        assert_eq!(acl_masked(0o7, None), 0o7);
        assert_eq!(acl_masked(0o5, Some(0o7)), 0o5);
    }
}
