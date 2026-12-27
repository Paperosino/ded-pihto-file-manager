//! An interrupted PUT may still have a blocking read in flight when its
//! successor starts. Never advance the shared open-file description.
use std::{fs::File, io, os::unix::fs::FileExt};
use tokio_util::bytes::Bytes;

pub(super) fn chunks(
    file: File,
    size: u64,
    capacity: usize,
) -> impl futures::Stream<Item = io::Result<Bytes>> {
    futures::stream::try_unfold((file, 0u64), move |(file, offset)| async move {
        if offset == size {
            return Ok(None);
        }
        let len = capacity.min(usize::try_from(size - offset).unwrap_or(usize::MAX));
        if len == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (file, bytes) = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0; len];
            file.read_exact_at(&mut buf, offset)?;
            Ok::<_, io::Error>((file, Bytes::from(buf)))
        })
        .await
        .map_err(io::Error::other)??;
        Ok(Some((bytes, (file, offset + len as u64))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::TryStreamExt;
    use std::io::{Seek, SeekFrom};

    #[tokio::test]
    async fn concurrent_puts_ignore_shared_cursor_and_replacement() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("source");
        std::fs::write(&path, b"abcdef")?;
        let mut original = File::open(&path)?;
        original.seek(SeekFrom::Start(4))?;
        let first = chunks(original.try_clone()?, 6, 2);
        futures::pin_mut!(first);
        assert_eq!(first.try_next().await?.as_deref(), Some(&b"ab"[..]));
        std::fs::remove_file(&path)?;
        std::fs::write(&path, b"other!")?;
        let retry = chunks(original.try_clone()?, 6, 4);
        let (a, b) = tokio::join!(first.try_collect::<Vec<_>>(), retry.try_collect::<Vec<_>>());
        assert_eq!(a?.concat(), b"cdef");
        assert_eq!(b?.concat(), b"abcdef");
        assert_eq!(original.stream_position()?, 4);
        assert_eq!(std::fs::read(path)?, b"other!");
        Ok(())
    }

    #[tokio::test]
    async fn bounded_put_rejects_short_source() -> io::Result<()> {
        let temp = tempfile::tempfile()?;
        temp.set_len(3)?;
        let result = chunks(temp.try_clone()?, 4, 2).try_collect::<Vec<_>>().await;
        assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::UnexpectedEof));
        assert_eq!(chunks(temp.try_clone()?, 2, 4).try_collect::<Vec<_>>().await?.concat(), [0; 2]);
        assert_eq!(chunks(temp, 0, 4).try_collect::<Vec<_>>().await?.len(), 0);
        Ok(())
    }
}
