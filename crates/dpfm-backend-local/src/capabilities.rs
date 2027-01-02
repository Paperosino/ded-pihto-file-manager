//! Parsed `security.capability` payload for display and copy diagnostics (REQ-META-021).
//!
//! Linux stores file capabilities in `vfs_cap_data`/`vfs_ns_cap_data` xattr layouts.
//! We decode only revisions the running kernel supports here and fail closed on an
//! unknown revision, a truncated value or bits above the last known capability. A
//! partial map would understate privileges and is therefore not an acceptable answer.
use std::fs::File;
use std::io;

/// Capability names indexed by the kernel's stable `CAP_*` numbers.
pub(crate) const NAMES: [&str; 41] = [
    "cap_chown",
    "cap_dac_override",
    "cap_dac_read_search",
    "cap_fowner",
    "cap_fsetid",
    "cap_kill",
    "cap_setgid",
    "cap_setuid",
    "cap_setpcap",
    "cap_linux_immutable",
    "cap_net_bind_service",
    "cap_net_broadcast",
    "cap_net_admin",
    "cap_net_raw",
    "cap_ipc_lock",
    "cap_ipc_owner",
    "cap_sys_module",
    "cap_sys_rawio",
    "cap_sys_chroot",
    "cap_sys_ptrace",
    "cap_sys_pacct",
    "cap_sys_admin",
    "cap_sys_boot",
    "cap_sys_nice",
    "cap_sys_resource",
    "cap_sys_time",
    "cap_sys_tty_config",
    "cap_mknod",
    "cap_lease",
    "cap_audit_write",
    "cap_audit_control",
    "cap_setfcap",
    "cap_mac_override",
    "cap_mac_admin",
    "cap_syslog",
    "cap_wake_alarm",
    "cap_block_suspend",
    "cap_audit_read",
    "cap_perfmon",
    "cap_bpf",
    "cap_checkpoint_restore",
];
const VFS_CAP_REVISION_MASK: u32 = 0xff00_0000;
const VFS_CAP_FLAGS_EFFECTIVE: u32 = 0x0000_0001;
const VFS_CAP_FLAGS_MASK: u32 = !VFS_CAP_REVISION_MASK;
const VFS_CAP_REVISION_1: u32 = 0x0100_0000;
const VFS_CAP_REVISION_2: u32 = 0x0200_0000;
const VFS_CAP_REVISION_3: u32 = 0x0300_0000;

/// Parsed file capability set. Names are stable Linux identifiers, not display text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilitySet {
    /// Permitted capability names.
    pub permitted: Vec<&'static str>,
    /// Inheritable capability names.
    pub inheritable: Vec<&'static str>,
    /// All permitted capabilities are effective (the xattr's effective flag).
    pub effective: bool,
    /// User-namespace root id for revision 3, absent for revisions 1 and 2.
    pub root_id: Option<u32>,
}
/// Result of reading one object's `security.capability` attribute.
///
/// The causes are intentionally distinct: absence is a normal fact, while a denied
/// read, an unsupported filesystem and malformed data are different properties that
/// must not be presented as "there are no capabilities".
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CapabilityInspection {
    /// The attribute is absent (`ENODATA`).
    Absent,
    /// A valid attribute and its parsed capability sets.
    Present(CapabilitySet),
    /// The filesystem or kernel does not implement the attribute.
    Unsupported,
    /// Reading the attribute was refused by permissions.
    PermissionDenied,
    /// A read error other than absence, unsupported or permission.
    Unreadable,
    /// The attribute exists but its bytes are not a supported capability value.
    Invalid,
}

fn names(mut bits: u64, long: bool) -> io::Result<Vec<&'static str>> {
    let (allowed, count) =
        if long { (u64::MAX, NAMES.len()) } else { (u64::from(u32::MAX), NAMES.len().min(32)) };
    if bits & !allowed != 0 || (bits >> count) != 0 {
        return Err(io::Error::other("capability bits exceed the known Linux set"));
    }
    let mut result = Vec::new();
    for (index, name) in NAMES.iter().enumerate().take(count) {
        if bits & (1_u64 << index) != 0 {
            result.push(*name);
        }
        bits &= !(1_u64 << index);
    }
    Ok(result)
}
fn classify_read(error: &io::Error) -> CapabilityInspection {
    match error.raw_os_error() {
        Some(libc::EOPNOTSUPP | libc::ENOSYS) => CapabilityInspection::Unsupported,
        Some(libc::EACCES | libc::EPERM) => CapabilityInspection::PermissionDenied,
        Some(libc::ERANGE) => CapabilityInspection::Invalid,
        _ => CapabilityInspection::Unreadable,
    }
}
/// Read and parse the capability attribute through a held descriptor.
pub(crate) fn inspect(file: &File) -> CapabilityInspection {
    match crate::sys::acl_wire::read_attribute(file, b"security.capability") {
        Ok(Some(bytes)) => match decode(&bytes) {
            Ok(set) => CapabilityInspection::Present(set),
            Err(_) => CapabilityInspection::Invalid,
        },
        Ok(None) => CapabilityInspection::Absent,
        Err(error) => classify_read(&error),
    }
}
/// Decode one bounded xattr value. `Ok` never represents a partially parsed set.
pub(crate) fn decode(bytes: &[u8]) -> io::Result<CapabilitySet> {
    if bytes.len() < 4 {
        return Err(io::Error::other("capability value is shorter than its header"));
    }
    let magic = u32::from_le_bytes(
        *bytes.first_chunk().ok_or_else(|| io::Error::other("missing capability header"))?,
    );
    if magic & VFS_CAP_FLAGS_MASK & !VFS_CAP_FLAGS_EFFECTIVE != 0 {
        return Err(io::Error::other("capability value has unknown flags"));
    }
    let revision = magic & VFS_CAP_REVISION_MASK;
    let effective = magic & VFS_CAP_FLAGS_EFFECTIVE != 0;
    let (long, root) = match revision {
        VFS_CAP_REVISION_1 if bytes.len() == 12 => (false, None),
        VFS_CAP_REVISION_2 if bytes.len() == 20 => (true, None),
        VFS_CAP_REVISION_3 if bytes.len() == 24 => {
            let id = u32::from_le_bytes(
                *bytes.last_chunk().ok_or_else(|| io::Error::other("missing root id"))?,
            );
            (true, Some(id))
        },
        _ => {
            return Err(io::Error::other("capability value has an unsupported revision or length"));
        },
    };
    let mut fields = bytes.as_chunks::<4>().0.iter().skip(1);
    let mut word = || -> io::Result<u64> {
        fields
            .next()
            .copied()
            .map(u32::from_le_bytes)
            .map(u64::from)
            .ok_or_else(|| io::Error::other("missing capability word"))
    };
    let mut permitted = word()?;
    let mut inheritable = word()?;
    if long {
        permitted |= word()? << 32;
        inheritable |= word()? << 32;
    }
    Ok(CapabilitySet {
        permitted: names(permitted, long)?,
        inheritable: names(inheritable, long)?,
        effective,
        root_id: root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> io::Result<Vec<u8>> {
        let compact: String = text.split_whitespace().collect();
        if !compact.len().is_multiple_of(2) {
            return Err(io::Error::other("test hex fixture has an odd digit count"));
        }
        let mut bytes = Vec::new();
        for pair in compact.as_bytes().as_chunks::<2>().0 {
            let part = std::str::from_utf8(pair).map_err(io::Error::other)?;
            let byte = u8::from_str_radix(part, 16).map_err(io::Error::other)?;
            bytes.push(byte);
        }
        Ok(bytes)
    }

    #[test]
    fn decoder_reads_v2_effective_set() -> io::Result<()> {
        let value = decode(&hex("0100000280000000000000000000000000000000")?)?;
        assert_eq!(value.permitted, ["cap_setuid"], "V2 permitted set");
        assert!(value.inheritable.is_empty(), "V2 inheritable set must be empty");
        assert!(value.effective, "the V2 effective flag must be preserved");
        assert_eq!(value.root_id, None, "V2 has no namespace root id");
        Ok(())
    }
    #[test]
    fn decoder_preserves_inheritable_and_v3_root() -> io::Result<()> {
        // V3, permitted cap_setgid (bit 6), inheritable cap_net_bind_service (bit 10).
        let value = decode(&hex("01000003 40000000 00040000 0000000000000000 e8030000")?)?;
        assert_eq!(value.permitted, ["cap_setgid"], "V3 permitted set");
        assert_eq!(value.inheritable, ["cap_net_bind_service"], "V3 inheritable set");
        assert!(value.effective, "the V3 effective flag must be preserved");
        assert_eq!(value.root_id, Some(1000), "the V3 root id must be retained");
        Ok(())
    }
    #[test]
    fn effective_flag_off_and_empty_sets_are_preserved() -> io::Result<()> {
        let value = decode(&hex("00000002 00000000 00000000 00000000 00000000")?)?;
        assert!(!value.effective, "cleared effective flag must stay false");
        assert!(value.permitted.is_empty(), "empty permitted set must stay empty");
        assert!(value.inheritable.is_empty(), "empty inheritable set must stay empty");
        Ok(())
    }
    #[test]
    fn same_name_in_both_sets_and_the_highest_known_bit_are_kept() -> io::Result<()> {
        let value = decode(&hex("01000003 00040000 00040000 00010000 00000000 e8030000")?)?;
        assert!(value.permitted.contains(&"cap_net_bind_service"), "permitted bit 10 lost");
        assert!(value.inheritable.contains(&"cap_net_bind_service"), "inheritable bit 10 lost");
        assert!(value.permitted.contains(&"cap_checkpoint_restore"), "capability 40 lost");
        assert_eq!(value.root_id, Some(1000), "version 3 root id lost");
        Ok(())
    }
    #[test]
    fn missing_high_bit_is_not_accepted_as_the_expected_set() -> io::Result<()> {
        let expected = decode(&hex("01000002 00000000 00000000 00010000 00000000")?)?;
        let missing = decode(&hex("01000002 00000000 00000000 00000000 00000000")?)?;
        assert!(
            expected.permitted.contains(&"cap_checkpoint_restore"),
            "independent expected set must name the high capability"
        );
        assert_ne!(missing.permitted, expected.permitted, "high bit omission was invisible");
        Ok(())
    }
    #[test]
    fn read_error_categories_are_not_collapsed_to_absence() {
        for (errno, expected) in [
            (libc::EOPNOTSUPP, CapabilityInspection::Unsupported),
            (libc::ENOSYS, CapabilityInspection::Unsupported),
            (libc::EACCES, CapabilityInspection::PermissionDenied),
            (libc::EPERM, CapabilityInspection::PermissionDenied),
            (libc::ERANGE, CapabilityInspection::Invalid),
            (libc::EIO, CapabilityInspection::Unreadable),
        ] {
            let error = io::Error::from_raw_os_error(errno);
            let actual = classify_read(&error);
            assert_eq!(actual, expected, "category for errno {errno}");
        }
    }
    #[test]
    fn malformed_or_unknown_payloads_do_not_become_partial_capabilities() -> io::Result<()> {
        assert!(decode(&hex("01000002")?).is_err(), "a header-only V2 value must fail");
        assert!(decode(&hex("01000002 80000000")?).is_err(), "a truncated V2 value must fail");
        assert!(
            decode(&hex("01000004 80000000 00000000 00000000 00000000")?).is_err(),
            "an unknown revision must fail"
        );
        assert!(
            decode(&hex("03000002 80000000 00000000 00000000 00000000 00000000 00000000")?)
                .is_err(),
            "a V3 length on a V2 revision must fail"
        );
        // Unknown bit outside CAP_LAST_CAP must fail closed.
        let mut unknown = hex("01000002 00000000 00000000 00000000 00000000")?;
        unknown[13] = 0x02; // high permitted word bit 9 => capability 41
        assert!(decode(&unknown).is_err(), "bits above the last known capability must fail");
        Ok(())
    }
}
