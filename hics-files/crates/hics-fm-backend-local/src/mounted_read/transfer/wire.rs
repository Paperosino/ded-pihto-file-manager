//! Fixed-size native copy contract. Keep names and portal authority off argv.
use super::super::{links, mkdir, mutation_wire};
use super::{Wire, invalid};
use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, CopyMethod, CopyReceipt, CopySafety, VfsError};
use std::io;
const METHODS: [CopyMethod; 5] = [
    CopyMethod::NoData,
    CopyMethod::Reflink,
    CopyMethod::CopyFileRange,
    CopyMethod::Sendfile,
    CopyMethod::Buffered,
];

pub(super) fn policy(o: CopyFileOptions, direct: bool, portal: bool) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    o.expected_source.put(&mut bytes)?;
    o.expected_target_parent.put(&mut bytes)?;
    bytes.extend(
        [
            o.reflink,
            o.preserve_sparse,
            o.preserve_mode,
            o.preserve_owner,
            o.preserve_times,
            o.preserve_xattrs,
            o.preserve_acl,
            o.allow_metadata_warnings,
            o.strict_durability,
            direct,
            portal,
        ]
        .map(u8::from),
    );
    Ok(bytes)
}
pub(super) fn options(mut data: &[u8]) -> io::Result<(CopyFileOptions, bool, bool)> {
    let mut o = CopyFileOptions::private_data();
    o.expected_source = Option::get(&mut data)?;
    o.expected_target_parent = Option::get(&mut data)?;
    if data.iter().any(|b| *b > 1) {
        return Err(invalid());
    }
    let [clone, sparse, mode, owner, times, xattrs, acl, warn, sync, direct, portal] = data else {
        return Err(invalid());
    };
    o.reflink = *clone != 0;
    o.preserve_sparse = *sparse != 0;
    o.preserve_mode = *mode != 0;
    o.preserve_owner = *owner != 0;
    o.preserve_times = *times != 0;
    o.preserve_xattrs = *xattrs != 0;
    o.preserve_acl = *acl != 0;
    o.allow_metadata_warnings = *warn != 0;
    o.strict_durability = *sync != 0;
    Ok((o, *direct != 0, *portal != 0))
}
fn receipt(r: CopyReceipt) -> io::Result<Vec<u8>> {
    let mut out = vec![0; 5];
    let method = METHODS.iter().position(|m| *m == r.method).ok_or_else(invalid)?;
    out.push(u8::try_from(method).map_err(|_| invalid())?);
    out.extend([r.sparse_preserved, r.safety.requires_warning()].map(u8::from));
    r.logical_bytes.put(&mut out)?;
    r.hole_bytes.put(&mut out)?;
    r.published_identity.put(&mut out)?;
    let w = r.warnings;
    out.extend(
        [
            w.xattrs_unsupported,
            w.selinux_denied,
            w.capabilities_denied,
            w.owner_denied,
            w.nfs_server_denied,
            w.special_bits_cleared,
        ]
        .map(u8::from),
    );
    Ok(out)
}
fn parse(mut data: &[u8], options: CopyFileOptions, direct: bool) -> io::Result<CopyReceipt> {
    let method = *METHODS.get(usize::from(u8::get(&mut data)?)).ok_or_else(invalid)?;
    let sparse = u8::get(&mut data)?;
    if sparse > 1 || u8::get(&mut data)? != u8::from(direct) {
        return Err(invalid());
    }
    let mut r = CopyReceipt::new(u64::get(&mut data)?, method, sparse != 0);
    if direct {
        r.safety = CopySafety::Direct;
    }
    r.hole_bytes = Option::get(&mut data)?;
    if r.hole_bytes.is_some_and(|v| v > r.logical_bytes)
        || (method == CopyMethod::Reflink) != r.hole_bytes.is_none()
    {
        return Err(invalid());
    }
    r.published_identity = Option::get(&mut data)?;
    r.warnings = links::warnings(data, options.allow_metadata_warnings)?;
    Ok(r)
}
pub(super) fn encode(from: &Uri, result: Result<CopyReceipt, VfsError>) -> io::Result<Vec<u8>> {
    let mut out = vec![0; 4];
    match result {
        Ok(r) => return receipt(r),
        Err(VfsError::Published { source, .. }) => {
            out.push(10);
            out.extend(source.raw_os_error().unwrap_or(libc::EIO).to_le_bytes());
        },
        Err(VfsError::NoSpace { needed: Some(n), .. }) => {
            out.push(11);
            out.extend(n.to_le_bytes());
        },
        Err(VfsError::NfsMetadataDenied { source, .. }) => {
            out.push(12);
            out.extend(source.raw_os_error().unwrap_or(libc::EACCES).to_le_bytes());
        },
        Err(VfsError::Unsupported { op, .. }) => {
            out.push(6);
            out.extend(op.as_bytes());
        },
        Err(e) => {
            out.clear();
            mutation_wire::encode(&mut out, from, Err(e))?;
        },
    }
    Ok(out)
}
pub(super) fn decode(
    data: &[u8],
    from: Uri,
    to: Uri,
    options: CopyFileOptions,
    permission: Option<bool>,
) -> Result<CopyReceipt, VfsError> {
    let unknown = || mkdir::uncertain(&to);
    match data {
        [0, bytes @ ..] => {
            parse(bytes, options, permission.ok_or_else(unknown)?).map_err(|_| unknown())
        },
        [2] => Err(VfsError::DestinationChanged { uri: to }),
        [6, ..] => Err(VfsError::Unsupported { op: "mounted regular file copy", scheme: "file" }),
        [10, bytes @ ..] if permission.is_some() => {
            let code = i32::from_le_bytes(bytes.try_into().map_err(|_| unknown())?);
            if code <= 0 {
                return Err(unknown());
            }
            Err(VfsError::Published { uri: to, source: io::Error::from_raw_os_error(code) })
        },
        [11, bytes @ ..] => Err(VfsError::insufficient_space(
            &to,
            u128::from_le_bytes(bytes.try_into().map_err(|_| unknown())?),
        )),
        [12, bytes @ ..] => {
            let code = i32::from_le_bytes(bytes.try_into().map_err(|_| unknown())?);
            if !matches!(code, libc::EPERM | libc::EACCES) {
                return Err(unknown());
            }
            Err(VfsError::NfsMetadataDenied { uri: to, source: io::Error::from_raw_os_error(code) })
        },
        _ => {
            mutation_wire::decode(data, false, from, to.clone())?;
            Err(unknown())
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_authority_is_explicit_and_receipts_are_bound_to_the_mode() -> io::Result<()> {
        let mut o = CopyFileOptions::private_data();
        o.preserve_owner = true;
        o.preserve_acl = true;
        o.preserve_mode = true;
        o.strict_durability = true;
        let mut bytes = policy(o, false, true)?;
        for end in 0..bytes.len() {
            assert!(options(&bytes[..end]).is_err(), "accepted truncated request {end}");
        }
        let (actual, direct, portal) = options(&bytes)?;
        assert!(
            portal
                && !direct
                && actual.preserve_owner
                && actual.preserve_acl
                && actual.preserve_mode
                && actual.strict_durability,
            "copy policy changed"
        );
        *bytes.last_mut().ok_or_else(invalid)? = 2;
        assert!(options(&bytes).is_err(), "invalid portal flag accepted");
        let from = Uri::from_absolute_bytes(b"/from").map_err(|_| invalid())?;
        let to = Uri::from_absolute_bytes(b"/to").map_err(|_| invalid())?;
        for direct in [true, false] {
            let mut r = CopyReceipt::new(1024, CopyMethod::Buffered, true);
            if direct {
                r.safety = CopySafety::Direct;
            }
            r.hole_bytes = Some(512);
            let record = receipt(r)?;
            let reply = record.get(4..).ok_or_else(invalid)?;
            let read = |b: &[u8], sent| decode(b, from.clone(), to.clone(), o, sent);
            assert_eq!(read(reply, Some(direct)).ok(), Some(r));
            assert!(
                read(reply, None).is_err() && read(reply, Some(!direct)).is_err(),
                "wrong approval"
            );
            for end in 0..reply.len() {
                assert!(
                    read(&reply[..end], Some(direct)).is_err(),
                    "accepted truncated receipt {end}"
                );
            }
            r.hole_bytes = Some(1025);
            assert!(read(&receipt(r)?[4..], Some(direct)).is_err(), "holes exceed file length");
        }
        Ok(())
    }
}
