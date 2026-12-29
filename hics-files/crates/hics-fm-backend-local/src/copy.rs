//! Atomic no-clobber regular-file copy. Unpublished O_TMPFILE is reclaimed by FD lifetime.
pub(crate) mod nfs_stage;
use crate::namespace::opened;
pub(crate) use admission::copy;
pub use directory::batch_directory;
pub(crate) use directory::check_directory;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, Follow, OpContext, StatSync, VfsError,
};
use source_check::{source_unchanged, unchanged_strictly};
use std::{
    ffi::CString,
    fs::{File, Metadata, Permissions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, PermissionsExt},
    },
};
mod directory;
pub(crate) use execute::copy_inner;

use crate::sys::copy_io::seek;

mod admission;
pub(crate) use buffered::write_chunk;
use buffered::{invalid_buffer, stream_sparse_tail};
mod privilege;
mod reopen;
mod source_check;
mod targets;
use transfer::TransferPaths;

mod execute;
const MAX_EXTENTS: usize = 1_000_000;
const CHUNK: usize = 1024 * 1024;
const BUFFER: usize = 256 * 1024;
mod buffered;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Checkpoint {
    BeforeDirect,
    SourcePinned,
    SourceOpened,
    StageOpened,
    CloneAttempted,
    Chunk(CopyMethod),
    Synced,
    SourceRevalidated,
    DataComplete,
    OwnerResolved,
    MetadataApplied,
    ModeApplied,
    PrivilegeBitsApplied,
    TimesApplied,
    BeforePublish,
    Published,
}

fn unsupported(op: &'static str) -> VfsError {
    VfsError::Unsupported { op, scheme: "file" }
}

mod transfer;
fn capability_error(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EXDEV | libc::EINVAL)
    )
}

#[cfg(test)]
mod tests {
    /// A decision that selects the safe path, so tests that predate the mode choice keep
    /// exercising staging and atomic publication.
    fn roomy() -> hics_fm_core::ModeDecision {
        hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
    }

    mod cancel_tests {
        //! Interrupt the real engine at a named boundary, without scheduler timing.
        use super::*;

        fn interrupt(stage: Checkpoint, direct: bool) -> TestResult {
            let dir = tempfile::tempdir()?;
            let src = dir.path().join("input");
            let dst = dir.path().join("output");
            let bytes = vec![37; BUFFER * 2 + 11];
            std::fs::write(&src, &bytes)?;
            let input = File::open(&src)?;
            crate::sys::access::set_attribute(
                &input,
                &CString::new("user.test-cancellation")?,
                b"value",
            )?;
            input.set_permissions(Permissions::from_mode(0o4600))?;
            drop(input);
            let mut policy = options();
            policy.preserve_mode = true;
            policy.preserve_sparse = false;
            policy.preserve_times = true;
            policy.preserve_xattrs = true;
            policy.strict_durability = true;
            policy.reflink = stage == Checkpoint::CloneAttempted;
            let mut cx = context();
            cx.direct_copy_confirmed = direct;
            let mode =
                if direct { hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30) } else { roomy() };
            let observer = crate::inotify::open()?;
            crate::inotify::add_mask(
                &observer,
                &CString::new(dir.path().as_os_str().as_bytes())?,
                libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_DELETE | libc::IN_MOVED_FROM,
            )?;
            let progress = std::sync::Arc::new(hics_fm_vfs::CopyProgress::default());
            cx.copy_progress = Some(progress.clone());
            let mut trace = Vec::new();
            let result = copy_inner(&uri(&src)?, &uri(&dst)?, policy, mode, &cx, |point| {
                trace.push(point);
                if point == stage {
                    cx.cancellation.cancel();
                }
            });
            assert!(trace.contains(&stage), "unreached {stage:?}: {trace:?}, result {result:?}");
            assert_eq!(trace.last(), Some(&stage), "work continued beyond cancellation: {trace:?}");
            let visible = stage == Checkpoint::Published
                || (direct
                    && !matches!(stage, Checkpoint::SourcePinned | Checkpoint::SourceOpened));
            let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
            let mut events = rustix::fs::inotify::Reader::new(observer, &mut buf);
            let mut notifications = Vec::new();
            loop {
                match events.next() {
                    Ok(event) => {
                        let name = event.file_name().ok_or("lost inotify events")?;
                        if name == c"output" {
                            notifications.push(event.events().bits());
                        }
                    },
                    Err(rustix::io::Errno::AGAIN) => break,
                    Err(error) => return Err(error.into()),
                }
            }
            assert_eq!(
                notifications,
                if visible { vec![libc::IN_CREATE] } else { vec![] },
                "false output notification at {stage:?}"
            );
            assert_eq!(
                progress.direct_path().is_some(),
                direct && visible,
                "incorrect visibility report at {stage:?}"
            );
            if stage == Checkpoint::Chunk(CopyMethod::Buffered) {
                assert_eq!(progress.snapshot().logical_bytes, u64::try_from(BUFFER)?);
            }
            if stage == Checkpoint::Published {
                assert_eq!(result?.logical_bytes, u64::try_from(bytes.len())?);
            } else if visible {
                assert!(
                    matches!(result, Err(VfsError::Published { .. })),
                    "visible file misreported at {stage:?}: {result:?}"
                );
            } else {
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "wrong cancellation at {stage:?}: {result:?}"
                );
            }
            assert_eq!(std::fs::read(&src)?, bytes, "changed source at {stage:?}");
            if visible {
                let written = match stage {
                    Checkpoint::StageOpened => 0,
                    Checkpoint::Chunk(_) => BUFFER,
                    Checkpoint::CloneAttempted if std::fs::metadata(&dst)?.len() == 0 => 0,
                    _ => bytes.len(),
                };
                assert_eq!(
                    std::fs::read(&dst)?,
                    bytes.get(..written).ok_or("invalid expected prefix")?,
                    "unexpected direct content at {stage:?}"
                );
            } else {
                hics_fm_test_fs::assert_absent!(dst, "unexpected publication at {stage:?}");
            }
            assert_eq!(
                std::fs::read_dir(dir.path())?.collect::<Result<Vec<_>, _>>()?.len(),
                1 + usize::from(visible),
                "staging leak at {stage:?}"
            );
            for entry in std::fs::read_dir("/proc/self/fd")? {
                if let Ok(path) = std::fs::read_link(entry?.path()) {
                    assert!(
                        !path.starts_with(dir.path()),
                        "descriptor leaked at {stage:?}: {path:?}"
                    );
                }
            }
            Ok(())
        }

        #[test]
        fn staged_cancellation_stops_at_each_boundary_without_leaks() -> TestResult {
            for point in boundaries() {
                interrupt(point, false)?;
            }
            Ok(())
        }

        #[test]
        fn direct_cancellation_reports_visible_prefix_at_each_boundary() -> TestResult {
            for point in boundaries() {
                interrupt(point, true)?;
            }
            Ok(())
        }

        fn boundaries() -> [Checkpoint; 15] {
            use Checkpoint::*;
            [
                SourcePinned,
                SourceOpened,
                StageOpened,
                CloneAttempted,
                Chunk(CopyMethod::Buffered),
                DataComplete,
                OwnerResolved,
                MetadataApplied,
                ModeApplied,
                PrivilegeBitsApplied,
                TimesApplied,
                Synced,
                BeforePublish,
                SourceRevalidated,
                Published,
            ]
        }
    }
    mod operation_contract {
        //! Exercise the real buffered path. The external runner controls only test processes.
        use super::*;
        use hics_fm_vfs::CopyProgress;
        use std::io::Write;
        use std::sync::Arc;

        const LENGTH: usize = 10 * BUFFER;

        #[test]
        fn cancel_at_10_50_90() -> TestResult {
            let dir = tempfile::tempdir()?;
            let src = dir.path().join("input");
            let dst = dir.path().join("output");
            let data = vec![0x4b; LENGTH];
            std::fs::write(&src, &data)?;
            for cutoff in [1, 5, 9] {
                let mut cx = context();
                let progress = Arc::new(CopyProgress::default());
                cx.copy_progress = Some(progress.clone());
                let mut policy = options();
                policy.preserve_sparse = false;
                let mut chunks = 0;
                let result = copy_inner(&uri(&src)?, &uri(&dst)?, policy, None, &cx, |point| {
                    if point == Checkpoint::Chunk(CopyMethod::Buffered) {
                        chunks += 1;
                        if chunks == cutoff {
                            cx.cancellation.cancel();
                        }
                    }
                });
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "unexpected result at chunk {cutoff}: {result:?}"
                );
                assert_eq!(chunks, cutoff);
                assert_eq!(progress.snapshot().logical_bytes, u64::try_from(cutoff * BUFFER)?);
                assert_eq!(std::fs::read(&src)?, data);
                for entry in std::fs::read_dir("/proc/self/fd")? {
                    match std::fs::read_link(entry?.path()) {
                        Ok(path) => {
                            assert!(
                                !path.starts_with(dir.path()),
                                "descriptor leak at {cutoff}: {path:?}"
                            )
                        },
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                        Err(error) => return Err(error.into()),
                    }
                }
                assert_eq!(
                    std::fs::read_dir(dir.path())?.count(),
                    1,
                    "staging or output leaked at {cutoff}"
                );
            }
            Ok(())
        }

        #[test]
        fn operation_checkpoint_worker() -> TestResult {
            let dir = tempfile::tempdir()?;
            let mode = std::env::var("HICS_FM_OPERATION_PROBE").unwrap_or_default();
            let root = if mode.is_empty() {
                dir.path().to_path_buf()
            } else {
                let path = std::path::PathBuf::from(
                    std::env::var_os("HICS_FM_OPERATION_ROOT").ok_or("missing private root")?,
                );
                if !path.is_absolute() || !path.starts_with(std::env::temp_dir()) {
                    return Err("worker needs a private disk fixture".into());
                }
                path
            };
            let src = root.join("input");
            let dst = root.join("output");
            if mode.is_empty() {
                File::create_new(&src)?.write_all(&vec![0x4b; LENGTH])?;
            }
            let mut cx = context();
            let progress = Arc::new(CopyProgress::default());
            cx.copy_progress = Some(progress.clone());
            let mut policy = options();
            policy.preserve_sparse = false;
            let mut chunks = 0;
            let result = copy_inner(&uri(&src)?, &uri(&dst)?, policy, roomy(), &cx, |point| {
                if point == Checkpoint::Chunk(CopyMethod::Buffered) {
                    chunks += 1;
                }
                if (mode == "interrupt" && chunks == 5 && matches!(point, Checkpoint::Chunk(_)))
                    || (mode == "race" && point == Checkpoint::BeforePublish)
                {
                    println!("READY {chunks}");
                    let mut line = String::new();
                    if std::io::stdin().read_line(&mut line).is_err() || line != "publish\n" {
                        cx.cancellation.cancel();
                    }
                }
            });
            match (mode.as_str(), result) {
                (
                    "full",
                    Err(VfsError::NoSpace { uri: failed, source, quota: false, needed: None }),
                ) => {
                    assert_eq!(failed, uri(&dst)?);
                    assert_eq!(source.raw_os_error(), Some(libc::ENOSPC));
                    assert_eq!(progress.snapshot().logical_bytes, 2 * BUFFER as u64);
                    assert_eq!(chunks, 2);
                    assert_eq!(
                        std::fs::read_dir(&root)?.count(),
                        1,
                        "partial output survived ENOSPC"
                    );
                    println!("REFUSED ENOSPC");
                },
                ("race", Err(VfsError::Io { source, .. })) => {
                    assert_eq!(source.raw_os_error(), Some(libc::EEXIST));
                    println!("REFUSED EEXIST");
                },
                ("" | "race" | "restart", Ok(receipt)) => {
                    assert_eq!(receipt.logical_bytes, LENGTH as u64);
                    assert_eq!(std::fs::read(src)?, std::fs::read(dst)?);
                    println!("PUBLISHED");
                },
                (case, other) => return Err(format!("unexpected {case} outcome {other:?}").into()),
            }
            Ok(())
        }

        #[test]
        fn fuzz_paths() -> TestResult {
            use hics_fm_core::EntryName;
            let root = tempfile::tempdir()?;
            let src = root.path().join("source");
            std::fs::write(&src, b"raw")?;
            for raw in [vec![0xff, b'\n'], vec![b'x'; 255]] {
                let name = EntryName::new(raw.clone())?;
                let dst = root.path().join(std::ffi::OsStr::from_bytes(name.as_bytes()));
                copy_inner(&uri(&src)?, &uri(&dst)?, options(), roomy(), &context(), |_| {})?;
                assert_eq!(std::fs::read(&dst)?, b"raw");
                assert_eq!(dst.file_name().ok_or("missing leaf")?.as_bytes(), raw);
            }
            for invalid in [b"..".as_slice(), b"/", b"a/b", b"\0"] {
                assert!(EntryName::new(invalid.to_vec()).is_err(), "accepted {invalid:?}");
            }
            Ok(())
        }

        #[test]
        fn measured_copy_syncs_only_in_strict_mode() -> TestResult {
            let dir = tempfile::tempdir()?;
            let src = dir.path().join("input");
            std::fs::write(&src, b"content")?;
            for strict in [false, true] {
                let dst = dir.path().join(strict.to_string());
                let mut policy = options();
                policy.strict_durability = strict;
                let mut syncs = 0;
                copy_inner(&uri(&src)?, &uri(&dst)?, policy, None, &context(), |point| {
                    if point == Checkpoint::Synced {
                        syncs += 1;
                    }
                })?;
                assert_eq!(syncs, usize::from(strict));
                assert_eq!(std::fs::read(dst)?, b"content");
            }
            Ok(())
        }
    }
    mod transfer_tests {
        //! Transfer fallbacks and cancellation within a multi-chunk extent.
        use super::*;
        pub(super) fn check_fallbacks() -> TestResult {
            let root = tempfile::tempdir()?;
            let source = tempfile::tempfile_in(root.path())?;
            let bytes: Vec<_> =
                (0..CHUNK * 3 + 17).map(|n| u8::try_from(n % 251)).collect::<Result<_, _>>()?;
            source.write_all_at(&bytes, 0)?;
            for (cfr, sendfile, expected) in
                [(false, true, CopyMethod::Sendfile), (false, false, CopyMethod::Buffered)]
            {
                let target = tempfile::tempfile_in(root.path())?;
                let mut paths = TransferPaths { cfr, sendfile, buffer: Vec::new() };
                let size = i64::try_from(bytes.len())?;
                let method = paths.transfer(&source, &target, 0, size, &context(), &mut |_| {})?;
                assert!(
                    method == expected || (!sendfile && method == CopyMethod::Buffered),
                    "expected {expected:?} (sendfile={sendfile}), got {method:?}"
                );
                let mut actual = vec![0; bytes.len()];
                target.read_exact_at(&mut actual, 0)?;
                assert_eq!(actual, bytes);
                assert!(
                    matches!(paths.transfer(&source, &target, size, size + 1, &context(), &mut |_| {}), Err(VfsError::Io { ref source, .. }) if source.kind() == io::ErrorKind::UnexpectedEof),
                    "copy beyond source size {size} did not return UnexpectedEof"
                );
            }
            Ok(())
        }

        #[test]
        fn cancellation_inside_range_sendfile_and_buffered_transfer_stops_before_next_chunk()
        -> TestResult {
            let dir = tempfile::tempdir()?;
            let payload = vec![0x42; CHUNK * 2 + 1];
            let input = tempfile::tempfile_in(dir.path())?;
            input.write_all_at(&payload, 0)?;
            for method in [CopyMethod::CopyFileRange, CopyMethod::Sendfile, CopyMethod::Buffered] {
                let output = tempfile::tempfile_in(dir.path())?;
                let mut paths = TransferPaths {
                    cfr: method == CopyMethod::CopyFileRange,
                    sendfile: method == CopyMethod::Sendfile,
                    buffer: Vec::new(),
                };
                let ctx = context();
                let mut trace = Vec::new();
                let result = paths.transfer(
                    &input,
                    &output,
                    0,
                    i64::try_from(payload.len())?,
                    &ctx,
                    &mut |event| {
                        trace.push(event);
                        ctx.cancellation.cancel();
                    },
                );
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "{method:?} ignored mid-transfer cancellation: {result:?}"
                );
                assert_eq!(
                    trace,
                    [Checkpoint::Chunk(method)],
                    "wrong transfer path or chunk count"
                );
                let n = usize::try_from(output.metadata()?.len())?;
                assert!(n > 0 && n <= CHUNK, "unexpected prefix of {n} bytes for {method:?}");
                let mut prefix = vec![0; n];
                output.read_exact_at(&mut prefix, 0)?;
                assert_eq!(prefix, &payload[..n]);
            }
            Ok(())
        }
    }
    #[test]
    fn fallback_transfers_exact_multichunk_data_and_reports_short_read() -> TestResult {
        transfer_tests::check_fallbacks()
    }
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        os::unix::{ffi::OsStrExt, fs::symlink},
        path::Path,
    };
    #[test]
    fn capacity_failure_stops_at_first_rejected_offset() -> TestResult {
        let target = hics_fm_core::Uri::parse("file:///dest")?;
        for errno in [libc::ENOSPC, libc::EDQUOT] {
            let mut offsets = Vec::new();
            let result = write_chunk(b"abcdef", 17, &context(), |_, at| {
                offsets.push(at);
                if offsets.len() == 1 {
                    Ok(2)
                } else if offsets.len() == 2 {
                    Err(io::Error::from_raw_os_error(errno))
                } else {
                    Ok(0)
                }
            })
            .map_err(|error| error.at_write_target(&target));
            assert_eq!(offsets, [17, 19]);
            assert!(
                matches!(result,Err(VfsError::NoSpace{uri,source,..}) if uri==target && source.raw_os_error()==Some(errno)),
                "report the failed write without retrying"
            );
        }
        Ok(())
    }
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    #[test]
    fn short_writes_retry_at_exact_offset_and_stop_on_zero() -> TestResult {
        let mut offsets = Vec::new();
        let mut bytes = Vec::new();
        write_chunk(b"abcdefg", 19, &context(), |data, at| {
            offsets.push(at);
            if offsets.len() == 2 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = 3.min(data.len());
            bytes.extend_from_slice(&data[..n]);
            Ok(n)
        })?;
        assert_eq!(offsets, [19, 22, 22, 25], "EINTR cannot advance the output position");
        assert_eq!(bytes, b"abcdefg", "short writes must neither skip nor duplicate data");
        let zero = write_chunk(b"x", 8, &context(), |_, _| Ok(0));
        assert!(
            matches!(&zero,Err(VfsError::Io{source,..}) if source.kind()==io::ErrorKind::WriteZero),
            "zero progress at offset 8 must stop with WriteZero, got {zero:?}"
        );
        Ok(())
    }

    #[test]
    fn capability_fallback_never_masks_storage_failures() {
        for code in [libc::EXDEV, libc::EOPNOTSUPP, libc::ENOSYS, libc::EINVAL] {
            assert!(
                capability_error(&io::Error::from_raw_os_error(code)),
                "expected fallback for errno {code}"
            );
        }
        for code in [libc::ENOSPC, libc::EIO, libc::EACCES, libc::EDQUOT] {
            assert!(
                !capability_error(&io::Error::from_raw_os_error(code)),
                "must propagate errno {code}"
            );
        }
    }

    #[test]
    fn sparse_tail_keeps_prefix_holes_and_unaligned_last_byte() -> TestResult {
        let input = tempfile::tempfile()?;
        let output = tempfile::tempfile()?;
        let from = uri(Path::new("/test/sparse"))?;
        let size = 4 * BUFFER as i64 + 31;
        input.write_all_at(b"end", u64::try_from(size)? - 3)?;
        output.write_all_at(b"prefix", 0)?;
        let result = stream_sparse_tail(&input, &output, 6, size, &context(), &from)?;
        // Starting at byte 6 splits the last page after six zero bytes.
        assert_eq!(result, 31 - 6, "only the final nonzero fragment is written");
        let mut expected = vec![0; usize::try_from(size)?];
        expected[..6].copy_from_slice(b"prefix");
        expected[usize::try_from(size)? - 3..].copy_from_slice(b"end");
        let mut actual = vec![0; expected.len()];
        output.read_exact_at(&mut actual, 0)?;
        assert_eq!(
            actual.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first mismatched offset after streaming tail"
        );
        assert!(output.metadata()?.blocks() * 512 < BUFFER as u64, "zero pages must remain sparse");
        let short = stream_sparse_tail(&input, &output, size, size + 1, &context(), &from);
        assert!(
            matches!(short, Err(VfsError::SourceChanged { .. })),
            "premature EOF must fail: {short:?}"
        );
        Ok(())
    }

    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    fn options() -> CopyFileOptions {
        let mut options = CopyFileOptions::private_data();
        options.reflink = false;
        options
    }
    #[test]
    fn shared_group_rechecks_the_current_destination_before_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("source");
        let dst = root.path().join("target");
        let old = root.path().join("old");
        std::fs::write(&src, b"source")?;
        std::fs::create_dir(&dst)?;
        let mut ctx = context();
        let fd = std::sync::Arc::new(File::open(&dst)?);
        let mut policy = options();
        policy.strict_durability = true;
        policy.expected_target_parent =
            crate::sys::stat_at(fd.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?
                .local_identity;
        assert!(policy.expected_target_parent.is_some(), "test requires parent identity");
        ctx.batch_directory = Some((uri(&dst)?, fd));
        for name in ["a", "b"] {
            copy_inner(&uri(&src)?, &uri(&dst.join(name))?, policy, roomy(), &ctx.child(), |_| {})?;
            assert_eq!(std::fs::read(dst.join(name))?, b"source", "shared directory copy {name}");
        }
        let mut replaced = Ok(());
        let result = copy_inner(
            &uri(&src)?,
            &uri(&dst.join("c"))?,
            policy,
            roomy(),
            &ctx.child(),
            |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    replaced = std::fs::rename(&dst, &old).and_then(|()| std::fs::create_dir(&dst));
                }
            },
        );
        replaced?;
        assert!(
            matches!(result, Err(VfsError::DestinationChanged { .. })),
            "replaced batch destination must stop: {result:?}"
        );
        hics_fm_test_fs::assert_absent!(dst.join("c"), "neither folder may receive c");
        hics_fm_test_fs::assert_absent!(old.join("c"), "neither folder may receive c");
        Ok(())
    }
    #[test]
    fn direct_sparse_copy_preserves_extents_identity_and_exclusive_name() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        let file = File::create(&src)?;
        file.write_all_at(b"tail", 4 * 1024 * 1024)?;
        file.set_permissions(Permissions::from_mode(0o640))?;
        let mut policy = options();
        policy.preserve_mode = true;
        let low = hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30);
        let refused = copy_inner(&uri(&src)?, &uri(&dst)?, policy, low, &context(), |_| {});
        assert!(
            refused.is_err(),
            "unexpected direct publication without confirmation: {refused:?}"
        );
        hics_fm_test_fs::assert_absent!(dst, "unconfirmed direct copy created a file");
        let mut confirmed = context();
        confirmed.direct_copy_confirmed = true;
        let copy = || -> TestResult {
            let receipt = copy_inner(
                &uri(&src)?,
                &uri(&dst)?,
                policy,
                hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30),
                &confirmed.child(),
                |_| {},
            )?;
            assert!(receipt.sparse_preserved, "sparse copy receipt lost hole preservation");
            assert!(
                receipt.published_identity.is_some(),
                "publication returned no destination identity"
            );
            assert_eq!(receipt.safety, hics_fm_vfs::CopySafety::Direct);
            Ok(())
        };
        copy()?;
        let meta = std::fs::metadata(&dst)?;
        assert!(
            meta.blocks() * 512 < meta.len() / 2,
            "sparse copy allocated {} blocks for {} bytes",
            meta.blocks(),
            meta.len()
        );
        assert_eq!(meta.mode() & 0o777, 0o640);
        assert_eq!(std::fs::read(&dst)?, std::fs::read(&src)?);
        std::fs::write(&dst, b"existing")?;
        assert!(copy().is_err(), "direct copy accepted an occupied destination {dst:?}");
        assert_eq!(std::fs::read(dst)?, b"existing");
        Ok(())
    }

    #[test]
    fn direct_name_replacement_reports_publication_and_keeps_replacement() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        let replacement = root.path().join("replacement");
        std::fs::write(&src, b"original")?;
        std::fs::write(&replacement, b"other")?;
        let mut swap = Ok(());
        let mut ctx = context();
        ctx.direct_copy_confirmed = true;
        let progress = std::sync::Arc::new(hics_fm_vfs::CopyProgress::default());
        ctx.copy_progress = Some(progress.clone());
        let result = copy_inner(
            &uri(&src)?,
            &uri(&dst)?,
            options(),
            hics_fm_core::choose_mode(8, Some(0), 1024),
            &ctx,
            |step| {
                if matches!(step, Checkpoint::BeforePublish) {
                    swap = std::fs::rename(&replacement, &dst);
                }
            },
        );
        swap?;
        assert_eq!(progress.direct_path(), Some(uri(&dst)?));
        assert_eq!(progress.snapshot().logical_bytes, 8);
        progress.begin(1);
        assert!(
            progress.direct_path().is_none(),
            "failed transfer retained direct publication state"
        );
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "post-publication failure misclassified"
        );
        assert_eq!(std::fs::read(dst)?, b"other");
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn native_pause_before_publication_resumes_cancels_and_revalidates() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{sync::Arc, time::Duration};
        for action in 0..3 {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            std::fs::write(&source, b"complete data")?;
            let pause = Arc::new(CopyPause::default());
            let mut states = pause.subscribe();
            let mut context = context();
            context.copy_pause = Some(pause.clone());
            let cancellation = context.cancellation.clone();
            let from = uri(&source)?;
            let to = uri(&target)?;
            let worker = tokio::task::spawn_blocking(move || {
                copy_inner(&from, &to, options(), roomy(), &context, |point| {
                    if matches!(point, Checkpoint::BeforePublish) {
                        if let Some(pause) = &context.copy_pause {
                            pause.request(true);
                        }
                    }
                })
            });
            {
                let _state = tokio::time::timeout(
                    Duration::from_secs(3),
                    states.wait_for(|state| state.status() == PauseStatus::Paused),
                )
                .await??;
            }
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            if action == 1 {
                cancellation.cancel();
            } else {
                if action == 2 {
                    std::fs::write(&source, b"changed source while paused")?;
                }
                pause.request(false);
            }
            let result = tokio::time::timeout(Duration::from_secs(3), worker).await??;
            match action {
                0 => {
                    result?;
                    assert_eq!(std::fs::read(&target)?, b"complete data");
                },
                1 => {
                    assert!(
                        matches!(result, Err(VfsError::Cancelled)),
                        "a cancelled copy must report Cancelled, got {result:?}"
                    );
                    hics_fm_test_fs::assert_absent!(
                        target,
                        "nothing may be published when the copy does not succeed"
                    );
                },
                _ => {
                    assert!(
                        matches!(result, Err(VfsError::SourceChanged { .. })),
                        "a replaced source must report SourceChanged, got {result:?}"
                    );
                    hics_fm_test_fs::assert_absent!(
                        target,
                        "nothing may be published when the copy does not succeed"
                    );
                },
            }
            assert_ne!(pause.status(), PauseStatus::Paused);
            assert_eq!(std::fs::read_dir(root.path())?.count(), if action == 0 { 2 } else { 1 });
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn dropping_paused_mutation_owner_wakes_worker_and_reclaims_temp() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{sync::Arc, time::Duration};
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"owned data")?;
        let mut context = context();
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        let mut states = pause.subscribe();
        let from = uri(&source)?;
        let to = uri(&target)?;
        let (finished, completion) = tokio::sync::oneshot::channel();
        let operation = crate::blocking::run_mutation(context, move |context| {
            let result = copy_inner(&from, &to, options(), roomy(), context, |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    if let Some(pause) = &context.copy_pause {
                        pause.request(true);
                    }
                }
            });
            let _ = finished.send(matches!(result, Err(VfsError::Cancelled)));
            result
        });
        let owner = tokio::spawn(operation);
        {
            let _state = tokio::time::timeout(
                Duration::from_secs(3),
                states.wait_for(|state| state.status() == PauseStatus::Paused),
            )
            .await??;
        }
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        owner.abort();
        assert!(
            owner.await.is_err_and(|error| error.is_cancelled()),
            "aborting the owning task must surface as cancellation, not a panic"
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(3), completion).await??,
            "the worker must finish (as cancelled) within 3 s of the owner abort"
        );
        assert_ne!(pause.status(), PauseStatus::Paused);
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        assert_eq!(std::fs::read(source)?, b"owned data");
        Ok(())
    }
    #[test]
    fn pause_after_publication_does_not_hide_success() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"committed")?;
        let mut context = context();
        let pause = std::sync::Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        let receipt =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                if matches!(point, Checkpoint::Published) {
                    pause.request(true);
                    context.cancellation.cancel();
                }
            })?;
        assert_eq!(receipt.logical_bytes, 9);
        assert_eq!(pause.status(), PauseStatus::Requested);
        assert_eq!(std::fs::read(target)?, b"committed");
        Ok(())
    }
    #[test]
    fn real_copy_progress_covers_data_before_publication_but_never_implies_success() -> TestResult {
        use hics_fm_vfs::{CopyProgress, CopyStage};
        use std::sync::Arc;
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        for sparse in [false, true] {
            let file = File::create(&source)?;
            file.set_len(4 * CHUNK as u64 + 37)?;
            if !sparse {
                file.write_all_at(&vec![0x5a; 4 * CHUNK + 37], 0)?;
            } else {
                file.write_all_at(b"last", 4 * CHUNK as u64)?;
            }
            let mut context = context();
            let progress = Arc::new(CopyProgress::default());
            context.copy_progress = Some(progress.clone());
            let mut staged = false;
            let result =
                copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                    if matches!(point, Checkpoint::DataComplete) {
                        let state = progress.snapshot();
                        assert_eq!(state.total_bytes, Some(4 * CHUNK as u64 + 37));
                        assert_eq!(state.logical_bytes, 4 * CHUNK as u64 + 37);
                        assert_eq!(state.stage, CopyStage::Finalizing);
                        hics_fm_test_fs::assert_absent!(
                            target,
                            "nothing may be published when the copy does not succeed"
                        );
                        staged = true;
                        context.cancellation.cancel();
                    }
                });
            assert!(staged, "the temporary file must exist before it is published");
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "cancellation at any checkpoint must report Cancelled"
            );
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
            assert_eq!(progress.snapshot().stage, CopyStage::Finalizing);
        }
        Ok(())
    }
    #[test]
    fn cancellation_before_publication_reclaims_unnamed_inode() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"complete data")?;
        for (stage, stage_name) in [
            (Checkpoint::DataComplete, "data-complete"),
            (Checkpoint::BeforePublish, "before-publish"),
        ] {
            let context = context();
            let result =
                copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                    if std::mem::discriminant(&point) == std::mem::discriminant(&stage) {
                        context.cancellation.cancel();
                    }
                });
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "cancellation at the {stage_name} checkpoint must report Cancelled"
            );
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
            assert_eq!(std::fs::read(&source)?, b"complete data");
        }
        Ok(())
    }
    #[test]
    fn cancellation_after_publication_returns_actual_success() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"complete data")?;
        let context = context();
        let receipt =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                if matches!(point, Checkpoint::Published) {
                    context.cancellation.cancel();
                }
            })?;
        assert_eq!(receipt.logical_bytes, 13);
        assert_eq!(std::fs::read(target)?, b"complete data");
        Ok(())
    }
    #[test]
    fn concurrent_target_symlink_is_not_followed_or_removed() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let sentinel = root.path().join("sentinel");
        std::fs::write(&source, b"copy")?;
        std::fs::write(&sentinel, b"keep")?;
        let mut injected = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    injected = symlink(&sentinel, &target);
                }
            });
        injected?;
        assert!(
            matches!(result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EEXIST)),
            "publication collision did not report EEXIST"
        );
        assert_eq!(std::fs::read(&sentinel)?, b"keep");
        assert_eq!(std::fs::read_link(&target)?, sentinel);
        assert_eq!(std::fs::read_dir(root.path())?.count(), 3);
        Ok(())
    }
    #[test]
    fn individual_copy_refreshes_source_before_staging() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"copy")?;
        let mut changed = None;
        let mut staged = false;
        let result = copy_inner(
            &uri(&source)?,
            &uri(&target)?,
            CopyFileOptions::private_data(),
            roomy(),
            &context(),
            |point| {
                if point == Checkpoint::SourceOpened {
                    changed = Some(std::fs::write(&source, b"changed after reopen"));
                }
                staged |= point == Checkpoint::StageOpened;
            },
        );
        changed.ok_or("source was not reopened")??;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "forced observation missed post-open growth: {result:?}"
        );
        assert!(!staged, "a changed source must be rejected before staging");
        hics_fm_test_fs::assert_absent!(target, "post-open growth must prevent publication");
        Ok(())
    }

    #[test]
    fn changed_source_is_not_published() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"copy")?;
        let mut changed = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::DataComplete) {
                    changed = std::fs::write(&source, b"now different size");
                }
            });
        changed?;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "a resized source must report SourceChanged, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
    #[test]
    fn path_replacement_does_not_switch_pinned_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let saved = root.path().join("saved");
        let target = root.path().join("target");
        let replacement = root.path().join("replacement");
        std::fs::write(&source, b"original")?;
        std::fs::write(&replacement, b"replacement")?;
        let mut changed = Ok(());
        // Namespace replacement changes the pinned inode's ctime. It must either
        // reject that observation or copy the pinned inode; never copy replacement.
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::SourcePinned) {
                    changed = std::fs::rename(&source, &saved)
                        .and_then(|()| std::fs::rename(&replacement, &source));
                }
            });
        changed?;
        match result {
            Ok(_) => assert_eq!(std::fs::read(&target)?, b"original"),
            Err(VfsError::SourceChanged { .. }) => {
                hics_fm_test_fs::assert_absent!(
                    target,
                    "a replaced source must not leave a target behind"
                )
            },
            Err(error) => return Err(error.into()),
        }
        assert_eq!(std::fs::read(source)?, b"replacement");
        Ok(())
    }
    #[test]
    fn destination_parent_replacement_cannot_redirect_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        let saved = root.path().join("saved");
        let outside = root.path().join("outside");
        std::fs::write(&source, b"complete")?;
        std::fs::create_dir(&destination)?;
        std::fs::create_dir(&outside)?;
        let target = destination.join("target");
        let mut changed = Ok(());
        copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
            if matches!(point, Checkpoint::BeforePublish) {
                hics_fm_test_fs::assert_absent!(
                    target,
                    "nothing may be published when the copy does not succeed"
                );
                changed = std::fs::rename(&destination, &saved)
                    .and_then(|()| symlink(&outside, &destination));
            }
        })?;
        changed?;
        assert_eq!(std::fs::read(saved.join("target"))?, b"complete");
        assert_eq!(std::fs::read_dir(outside)?.count(), 0);
        Ok(())
    }
    #[test]
    fn changed_xattr_after_snapshot_prevents_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"contents")?;
        let file = File::open(&source)?;
        // SAFETY: owned source FD and valid name/value buffers.
        let name = std::ffi::CString::new("user.state")?;
        crate::sys::access::set_attribute(&file, &name, b"old")?;
        let mut options = options();
        options.preserve_xattrs = true;
        let mut native_result = None;
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options, roomy(), &context(), |point| {
                if matches!(point, Checkpoint::DataComplete) {
                    // SAFETY: same owned fixture descriptor and valid name/value buffers.
                    native_result = Some(crate::sys::access::set_attribute(&file, &name, b"new"));
                }
            });
        native_result.ok_or("checkpoint not reached")??;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "a source replaced mid-transfer must report SourceChanged, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }

    fn supplementary_group(exclude: u32) -> Option<u32> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|line| line.starts_with("Groups:"))?;
        line.strip_prefix("Groups:")?
            .split_whitespace()
            .filter_map(|value| value.parse::<u32>().ok())
            .find(|gid| *gid != exclude)
    }

    fn fixture_group(file: &std::path::Path, group: u32) -> io::Result<()> {
        let prepared = std::process::Command::new("/usr/bin/chgrp")
            .arg(format!("+{group}"))
            .arg(file)
            .status()?;
        assert!(prepared.success(), "supplementary group fixture setup failed");
        assert_eq!(std::fs::metadata(file)?.gid(), group);
        Ok(())
    }

    #[test]
    fn direct_group_change_prevents_privilege_restore() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"original")?;
        let Some(group) = supplementary_group(std::fs::metadata(&source)?.gid()) else {
            hics_fm_core::test_support::skipped(
                "direct_group_change_prevents_privilege_restore",
                "requires an additional group",
            );
            return Ok(());
        };
        std::fs::set_permissions(&source, Permissions::from_mode(0o2750))?;
        let mut policy = options();
        policy.preserve_mode = true;
        let mut ctx = context();
        ctx.direct_copy_confirmed = true;
        let mut changed = None;
        let result = copy_inner(
            &uri(&source)?,
            &uri(&target)?,
            policy,
            hics_fm_core::choose_mode(8, Some(0), 1024),
            &ctx,
            |step| {
                if step == Checkpoint::ModeApplied {
                    changed = Some(fixture_group(&target, group));
                }
            },
        );
        changed.ok_or("mode checkpoint missing")??;
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "a group change after publication must report the published destination"
        );
        assert_eq!(std::fs::metadata(&target)?.mode() & 0o6000, 0);
        assert_eq!(std::fs::read(&target)?, b"original");
        Ok(())
    }

    #[test]
    fn owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("sgid-source");
        let dst = root.path().join("sgid-target");
        std::fs::write(&src, b"owner and mode payload")?;
        let primary_gid = std::fs::metadata(&src)?.gid();
        let Some(group) = supplementary_group(primary_gid) else {
            hics_fm_core::test_support::skipped(
                "owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order",
                "the process has no supplementary group for a successful fchown fixture",
            );
            return Ok(());
        };
        // chown clears SUID/SGID, so set the source group before applying the
        // privileged and sticky bits that the copy is expected to reproduce.
        fixture_group(&src, group)?;
        std::fs::set_permissions(&src, Permissions::from_mode(0o7750))?;
        let mut policy = options();
        policy.preserve_mode = true;
        policy.preserve_owner = true;
        policy.preserve_times = true;
        let mut stages = Vec::new();
        let receipt = copy_inner(&uri(&src)?, &uri(&dst)?, policy, roomy(), &context(), |step| {
            stages.push(step)
        })?;
        assert_eq!(
            stages,
            [
                Checkpoint::SourcePinned,
                Checkpoint::SourceOpened,
                Checkpoint::StageOpened,
                Checkpoint::Chunk(CopyMethod::Buffered),
                Checkpoint::DataComplete,
                Checkpoint::OwnerResolved,
                Checkpoint::MetadataApplied,
                Checkpoint::ModeApplied,
                Checkpoint::PrivilegeBitsApplied,
                Checkpoint::TimesApplied,
                Checkpoint::BeforePublish,
                Checkpoint::SourceRevalidated,
                Checkpoint::Published,
            ],
            "metadata stage order for owner+SGID+sticky copy"
        );
        let meta = std::fs::metadata(&dst)?;
        assert_eq!(meta.uid(), std::fs::metadata(&src)?.uid(), "source uid after copy");
        assert_eq!(meta.gid(), group, "source gid after copy");
        assert_eq!(meta.mode() & 0o7777, 0o7750, "SUID, SGID and sticky bits after copy");
        assert!(receipt.warnings.is_empty(), "a permitted owner change is not a warning");
        Ok(())
    }

    use std::time::{Duration, Instant};
    #[test]
    fn rename_of_pinned_source_continues_operation() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let moved = root.path().join("moved");
        let target = root.path().join("target");
        std::fs::write(&source, b"original")?;
        let mut changed = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::SourcePinned) {
                    changed = std::fs::rename(&source, &moved);
                }
            });
        changed?;
        result?;
        assert_eq!(std::fs::read(&target)?, b"original");
        assert_eq!(std::fs::read(&moved)?, b"original");
        hics_fm_test_fs::assert_absent!(
            source,
            "renamed source must not remain under its old name"
        );
        Ok(())
    }

    #[test]
    fn cancellation_is_acknowledged_within_one_second_at_every_copy_checkpoint() -> TestResult {
        let stages = [
            Checkpoint::SourcePinned,
            Checkpoint::SourceOpened,
            Checkpoint::StageOpened,
            Checkpoint::CloneAttempted,
            Checkpoint::Chunk(CopyMethod::Buffered),
            Checkpoint::DataComplete,
            Checkpoint::OwnerResolved,
            Checkpoint::MetadataApplied,
            Checkpoint::ModeApplied,
            Checkpoint::PrivilegeBitsApplied,
            Checkpoint::TimesApplied,
            Checkpoint::Synced,
            Checkpoint::BeforePublish,
            Checkpoint::SourceRevalidated,
            Checkpoint::Published,
        ];
        for stage in stages {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            std::fs::write(&source, b"timed cancellation data")?;
            if stage == Checkpoint::PrivilegeBitsApplied {
                std::fs::set_permissions(
                    &source,
                    std::os::unix::fs::PermissionsExt::from_mode(0o4755),
                )?;
            }
            let context = context();
            let cancellation = context.cancellation.clone();
            let mut test_options = options();
            test_options.preserve_mode = true;
            test_options.preserve_times = true;
            test_options.reflink = stage == Checkpoint::CloneAttempted;
            test_options.strict_durability = true;
            // Measure from the cancellation request, excluding transfer and
            // earlier syncs. A missing checkpoint must fail even after publication.
            let mut requested = None;
            let result = copy_inner(
                &uri(&source)?,
                &uri(&target)?,
                test_options,
                roomy(),
                &context,
                |point| {
                    if point == stage {
                        requested.get_or_insert_with(Instant::now);
                        cancellation.cancel();
                    }
                },
            );
            let elapsed =
                requested.ok_or_else(|| format!("checkpoint {stage:?} not reached"))?.elapsed();
            assert!(
                elapsed < Duration::from_secs(1),
                "cancellation at {stage:?} exceeded one second: {elapsed:?}, result={result:?}"
            );
            if stage == Checkpoint::Published {
                result?;
                assert_eq!(std::fs::read(&target)?, b"timed cancellation data");
            } else {
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "cancellation at {stage:?} must return Cancelled, got {result:?}"
                );
                hics_fm_test_fs::assert_absent!(
                    target,
                    "a cancelled copy must not publish its target"
                );
            }
            assert_eq!(std::fs::read(&source)?, b"timed cancellation data");
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn blocking_pause_cancellation_acknowledges_within_one_second() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{
            sync::Arc,
            time::{Duration, Instant},
        };
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"blocked cancellation data")?;
        let pause = Arc::new(CopyPause::default());
        let mut states = pause.subscribe();
        let mut context = context();
        context.copy_pause = Some(pause.clone());
        let cancellation = context.cancellation.clone();
        let from = uri(&source)?;
        let to = uri(&target)?;
        let worker = tokio::task::spawn_blocking(move || {
            copy_inner(&from, &to, options(), roomy(), &context, |point| {
                if point == Checkpoint::BeforePublish {
                    if let Some(pause) = &context.copy_pause {
                        pause.request(true);
                    }
                }
            })
        });
        {
            let _state = tokio::time::timeout(
                Duration::from_secs(3),
                states.wait_for(|state| state.status() == PauseStatus::Paused),
            )
            .await??;
        }
        let started = Instant::now();
        cancellation.cancel();
        let result = tokio::time::timeout(Duration::from_secs(1), worker).await??;
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "blocked pause cancellation exceeded one second: {elapsed:?}"
        );
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "blocked pause cancellation must return Cancelled, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(target, "a cancelled blocked copy must not publish");
        Ok(())
    }
    mod sync {
        use super::super::*;
        use std::os::unix::fs::MetadataExt;

        /// REQ-META-042: the check before publishing sees an in-place edit.
        ///
        /// The file keeps its inode and its device; only its size and mtime move. An identity
        /// comparison alone would pass and the copy would publish stale bytes, so this test
        /// changes the content without replacing the file.
        #[test]
        fn an_in_place_edit_is_visible_to_the_forced_check()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let path = root.path().join("source");
            std::fs::write(&path, vec![0x41u8; 64 * 1024])?;
            let from = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
            let file = std::fs::File::open(&path)?;
            let pinned = file.metadata()?;

            // Unchanged: the check passes.
            assert!(
                unchanged_strictly(file.as_raw_fd(), &file, &from, &pinned)?,
                "an untouched file must pass"
            );

            // Edited in place: same inode, different bytes and size. The check compares size
            // as well as mtime precisely so it does not depend on the clock advancing.
            std::fs::write(&path, vec![0x42u8; 1024])?;
            let after = std::fs::metadata(&path)?;
            assert_eq!(
                after.ino(),
                pinned.ino(),
                "the inode must not change for this test to mean anything"
            );
            assert!(
                !unchanged_strictly(file.as_raw_fd(), &file, &from, &pinned)?,
                "an in-place edit must be detected through the pinned descriptor"
            );
            Ok(())
        }
    }
}
