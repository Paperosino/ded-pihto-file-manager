//! Claim for retirement.
use super::*;

pub(super) fn claim(
    prepared: PreparedRetirement,
    name: Vec<u8>,
    context: &OpContext,
    mut barrier: impl FnMut(ClaimStage) -> io::Result<()>,
) -> Result<RetirementClaim, VfsError> {
    let private_name = component(&name)?;
    if !name.starts_with(b".hics-retained-") {
        return Err(invalid("private retirement name required"));
    }
    context.check()?;
    check_destination(&prepared)?;
    let expected = prepared.nodes.first().ok_or_else(|| invalid("empty coverage"))?.source;
    let current = crate::sys::stat_at(
        prepared.parent.as_raw_fd(),
        prepared.name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|error| failure(error, &prepared.source_uri))?;
    if !current.local_identity.is_some_and(|id| expected.matches_observation(id)) {
        return Err(VfsError::SourceChanged { uri: prepared.source_uri });
    }
    crate::sys::mkdir_at(prepared.parent.as_raw_fd(), &private_name, 0o700)
        .map_err(|error| failure(error, &prepared.source_uri))?;
    let private = opened(&prepared.parent, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
    let meta = private.metadata().map_err(|error| failure(error, &prepared.source_uri))?;
    if meta.mode() & 0o777 != 0o700 || meta.uid() != native::uid() {
        return Err(invalid(
            "retirement directory must be owner-only with the source parent's owner",
        ));
    }
    let (parent_bytes, _) = crate::namespace::split(&prepared.source_uri)?;
    let mut raw = parent_bytes.to_vec();
    raw.push(b'/');
    raw.extend_from_slice(&name);
    let quarantine = Uri::from_absolute_bytes(&raw).map_err(|error| invalid(error.to_string()))?;
    raw.extend_from_slice(b"/payload");
    let payload = Uri::from_absolute_bytes(&raw).map_err(|error| invalid(error.to_string()))?;
    let payload_name = component(b"payload")?;
    let mut manifest = crate::namespace::opened(
        &private,
        c"recovery.txt",
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
        0o600,
    )
    .map_err(|error| failure(error, &quarantine))?;
    let record = format!(
        "source_uri={}\ndestination_uri={}\nintended_retained_uri={}\nsource_parent_identity={:?}\nquarantine_identity={:?}\n",
        prepared.source_uri,
        prepared.target_uri,
        payload,
        stat(&prepared.parent)?.local_identity,
        stat(&private)?.local_identity
    );
    manifest
        .write_all(record.as_bytes())
        .and_then(|()| manifest.sync_all())
        .and_then(|()| private.sync_all())
        .and_then(|()| prepared.parent.sync_all())
        .map_err(|error| failure(error, &quarantine))?;
    context.check()?;
    barrier(ClaimStage::BeforeRename)
        .map_err(|error| invalid(format!("before-rename barrier failed: {error}")))?;
    native::rename(&prepared.parent, &prepared.name, &private, &payload_name)
        .map_err(|error| failure(error, &prepared.source_uri))?;
    barrier(ClaimStage::AfterRename).map_err(|error| {
        invalid(format!(
            "after-rename barrier failed; intended retained payload {payload}: {error}"
        ))
    })?;
    // After this syscall all errors must carry a retained/recovery location.
    let observed =
        crate::sys::stat_at(private.as_raw_fd(), b"payload", Follow::NoFollow, StatSync::Refresh)
            .ok()
            .and_then(|meta| meta.local_identity);
    let pinned_parent = stat(&prepared.parent).ok().and_then(|meta| meta.local_identity);
    let visible_parent = crate::namespace::open(parent_bytes, &prepared.source_uri)
        .ok()
        .and_then(|file| stat(&file).ok())
        .and_then(|meta| meta.local_identity);
    let parent_matches = pinned_parent
        .zip(visible_parent)
        .is_some_and(|(expected, actual)| expected.matches_observation(actual));
    let checked = if check_destination(&prepared).is_err() {
        Err("destination root namespace changed; retained source requires review".to_owned())
    } else if !parent_matches {
        Err("source parent namespace changed; recovery URI requires manual inspection".to_owned())
    } else if observed.is_some_and(|id| expected.matches_observation(id)) {
        verify(&prepared.source, &prepared.target, &prepared.nodes, context)
            .and_then(|()| check_destination(&prepared))
            .map_err(|error| error.to_string())
    } else {
        Err("the object claimed after copying is not the selected source".to_owned())
    };
    let verification_passed = checked.is_ok();
    let mut restored = false;
    let detail = match checked {
        Ok(()) => format!(
            "Verified pinned destination {}. Source retained for explicit review. No data was purged.",
            prepared.target_uri
        ),
        Err(reason) => {
            // Restore an unexpected/changed object without replacing a concurrent name.
            let still = crate::sys::stat_at(
                private.as_raw_fd(),
                b"payload",
                Follow::NoFollow,
                StatSync::Refresh,
            )
            .ok()
            .and_then(|meta| meta.local_identity);
            if observed
                .zip(still)
                .is_some_and(|(expected, actual)| expected.matches_observation(actual))
            {
                restored =
                    native::rename(&private, &payload_name, &prepared.parent, &prepared.name)
                        .is_ok();
            }
            format!(
                "{reason}; {}",
                if restored {
                    "claimed source restored to its original name".to_owned()
                } else {
                    "source retained; original name was not overwritten".to_owned()
                }
            )
        },
    };
    let durability = private.sync_all().and_then(|()| prepared.parent.sync_all());
    let confirmed = if restored { None } else { confirmed_payload(&private, observed) };
    // Readback and both syncs can take arbitrarily long. A pinned descriptor alone
    // cannot tell us whether the recovery path still works or the old name is free.
    let mut detail = detail;
    let disposition = if restored {
        RetirementDisposition::RestoredChanged
    } else if verification_passed && durability.is_ok() {
        let original = crate::sys::stat_at(
            prepared.parent.as_raw_fd(),
            prepared.name.as_bytes(),
            Follow::NoFollow,
            StatSync::Refresh,
        );
        let conflict = if confirmed.as_ref() != Some(&payload) {
            Some("recovery path changed or became inaccessible")
        } else if !matches!(original, Err(ref e) if e.raw_os_error() == Some(libc::ENOENT)) {
            Some("original name occupied or inaccessible")
        } else if check_destination(&prepared).is_err() {
            Some("destination changed during final directory sync")
        } else {
            None
        };
        if let Some(reason) = conflict {
            detail = format!("{reason}; manual review required; no data purged");
            RetirementDisposition::RetainedChanged
        } else {
            RetirementDisposition::RetainedVerified
        }
    } else {
        RetirementDisposition::RetainedChanged
    };
    let detail = format!(
        "{detail}; intended payload={payload}; confirmed current payload={}",
        confirmed.as_ref().map_or_else(|| "unknown or restored".to_owned(), ToString::to_string)
    );
    let anchor = stat(&prepared.parent)
        .ok()
        .and_then(|m| m.local_identity)
        .zip(stat(&private).ok().and_then(|m| m.local_identity))
        .zip(observed)
        .map(|((source_parent, quarantine), payload)| RetainedSourceAnchor {
            source_parent,
            quarantine,
            payload,
        });
    Ok(RetirementClaim {
        anchor,
        quarantine,
        payload: confirmed,
        intended_payload: payload,
        observed,
        disposition,
        detail: match durability {
            Ok(()) => detail,
            Err(error) => format!("{detail}; directory sync failed: {error}"),
        },
    })
}
