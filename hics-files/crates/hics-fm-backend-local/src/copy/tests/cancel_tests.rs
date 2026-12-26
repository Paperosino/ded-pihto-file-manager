//! Interrupt the real engine at a named boundary, without scheduler timing.
use super::*;

fn interrupt(stage: Checkpoint, direct: bool) -> TestResult {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("input");
    let dst = dir.path().join("output");
    let bytes = vec![37; BUFFER * 2 + 11];
    std::fs::write(&src, &bytes)?;
    let input = File::open(&src)?;
    crate::sys::access::set_attribute(&input, &CString::new("user.test-cancellation")?, b"value")?;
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
    let mode = if direct { hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30) } else { roomy() };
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
        || (direct && !matches!(stage, Checkpoint::SourcePinned | Checkpoint::SourceOpened));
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
            assert!(!path.starts_with(dir.path()), "descriptor leaked at {stage:?}: {path:?}");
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
