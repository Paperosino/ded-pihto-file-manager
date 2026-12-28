//! Buffered transfers validate read and write counts before advancing offsets.
use super::{BUFFER, File, FileExt, OpContext, Uri, VfsError, io};
pub(super) fn invalid_buffer() -> VfsError {
    VfsError::InvalidInput("invalid copy buffer range".into())
}
// The output is newly created and the suffix has never been written. Skip
// aligned all-zero pages even when the filesystem cannot enumerate holes.
pub(super) fn stream_sparse_tail(
    source: &File,
    output: &File,
    position: i64,
    size: i64,
    context: &OpContext,
    from: &Uri,
) -> Result<u64, VfsError> {
    let mut written = 0u64;
    let checked = |n: i64| u64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()));
    let mut at = checked(position)?;
    let end = checked(size)?;
    let capacity = usize::try_from(end.saturating_sub(at)).unwrap_or(BUFFER).min(BUFFER);
    let mut buf = vec![0; capacity];
    while at < end {
        context.blocking_copy_step()?;
        let limit = usize::try_from((end - at).min(BUFFER as u64))
            .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
        let n = match source.read_at(buf.get_mut(..limit).ok_or_else(invalid_buffer)?, at) {
            Ok(0) => return Err(VfsError::SourceChanged { uri: from.clone() }),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(VfsError::from_io(e, from)),
        };
        let previous = written;
        let mut pending = 0;
        let mut pos = 0;
        while pos < n {
            let next = n.min(pos + 4096 - (((at % 4096) as usize + pos) % 4096));
            if buf.get(pos..next).ok_or_else(invalid_buffer)?.iter().all(|b| *b == 0) {
                if pending < pos {
                    written += (pos - pending) as u64;
                    write_chunk(
                        buf.get(pending..pos).ok_or_else(invalid_buffer)?,
                        at + pending as u64,
                        context,
                        |data, offset| output.write_at(data, offset),
                    )?;
                }
                pending = next;
            }
            pos = next;
        }
        written += (n - pending) as u64;
        write_chunk(
            buf.get(pending..n).ok_or_else(invalid_buffer)?,
            at + pending as u64,
            context,
            |data, offset| output.write_at(data, offset),
        )?;
        at += n as u64;
        if let Some(progress) = &context.copy_progress {
            progress.advance_extent(at, written - previous);
        }
    }
    Ok(written)
}

pub(crate) fn write_chunk(
    mut data: &[u8],
    mut offset: u64,
    context: &OpContext,
    mut write: impl FnMut(&[u8], u64) -> io::Result<usize>,
) -> Result<(), VfsError> {
    let fail = |source| VfsError::Io { source, uri: None };
    while !data.is_empty() {
        context.blocking_copy_step()?;
        match write(data, offset) {
            Ok(0) => return Err(fail(io::ErrorKind::WriteZero.into())),
            Ok(n) => {
                data = data.get(n..).ok_or_else(invalid_buffer)?;
                offset = offset.checked_add(n as u64).ok_or_else(invalid_buffer)?;
            },
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {},
            Err(e) => return Err(fail(e)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_impossible_write_counts_and_offsets() {
        let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
        for (offset, n) in [(0, 2), (u64::MAX, 1)] {
            assert!(
                matches!(
                    write_chunk(b"x", offset, &ctx, |_, _| Ok(n)),
                    Err(VfsError::InvalidInput(_))
                ),
                "accepted count {n} at {offset}"
            );
        }
    }
    #[test]
    fn short_writes_advance_only_confirmed_bytes() -> Result<(), VfsError> {
        let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
        let mut seen = Vec::new();
        write_chunk(b"abc", 17, &ctx, |bytes, offset| {
            seen.push((offset, bytes.len()));
            Ok(1)
        })?;
        assert_eq!(seen, [(17, 3), (18, 2), (19, 1)], "short write cursor");
        Ok(())
    }
}
