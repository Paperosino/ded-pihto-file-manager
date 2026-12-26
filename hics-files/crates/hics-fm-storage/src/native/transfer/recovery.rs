//! SFTP v3 has no strong validator. Compare every retained byte on a new handle.
use super::*;
use tokio::io::AsyncSeekExt;

use super::backoff::delay;

struct Partial {
    size: Option<(u64, Option<u32>)>,
    written: u64,
}

impl Partial {
    async fn accept(
        &mut self,
        out: &mut tokio::fs::File,
        saved: &mut [u8],
        pos: u64,
        buf: &[u8],
        size: u64,
    ) -> Result<u64> {
        let n = buf.len();
        let end = pos.checked_add(n as u64).ok_or(crate::StorageError::Changed)?;
        if end > size {
            return Err(crate::StorageError::Changed);
        }
        let retained = self.written.checked_sub(pos).ok_or(crate::StorageError::Changed)?;
        let overlap =
            usize::try_from(retained.min(n as u64)).map_err(|_| crate::StorageError::Changed)?;
        let (prefix, suffix) = buf.split_at_checked(overlap).ok_or(crate::StorageError::Changed)?;
        if !prefix.is_empty() {
            let prior = saved.get_mut(..overlap).ok_or(crate::StorageError::Limit)?;
            out.read_exact(prior).await.map_err(|_| crate::StorageError::Local)?;
            if prior != prefix {
                return Err(crate::StorageError::Changed);
            }
        }
        if end > self.written {
            out.write_all(suffix).await.map_err(|_| crate::StorageError::Local)?;
            self.written = end;
            crate::progress::record(end, Some(size));
        }

        Ok(end)
    }
    async fn parallel(
        &mut self,
        reader: pipeline::Reader,
        window: usize,
        out: &mut tokio::fs::File,
    ) -> Result<()> {
        use futures::TryStreamExt;
        let stamp = (reader.size, reader.mtime);
        if *self.size.get_or_insert(stamp) != stamp {
            return Err(crate::StorageError::Changed);
        }
        out.rewind().await.map_err(|_| crate::StorageError::Local)?;
        // A disconnect during the first burst must not discard the only
        // retained evidence of the original file before prefix validation.
        let first = reader.first().await?;
        let mut saved = vec![0; first.len()];
        let mut pos = self.accept(out, &mut saved, 0, &first, reader.size).await?;
        {
            let mut blocks = reader.blocks(pos, reader.size, window);
            while let Some(buf) = blocks.try_next().await? {
                pos = self.accept(out, &mut saved, pos, &buf, reader.size).await?;
            }
        }
        if pos != reader.size {
            return Err(crate::StorageError::Changed);
        }
        reader.finish().await
    }

    async fn read(
        &mut self,
        link: link::Link,
        session: &SftpSession,
        path: &str,
        out: &mut tokio::fs::File,
    ) -> Result<()> {
        let mut src = session
            .open(path)
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Connection))?;
        let before = src.metadata().await.map_err(|_| crate::StorageError::Connection)?;
        let size = before.size.ok_or(crate::StorageError::Changed)?;
        let stamp = (size, before.mtime);
        if *self.size.get_or_insert(stamp) != stamp {
            return Err(crate::StorageError::Changed);
        }
        out.rewind().await.map_err(|_| crate::StorageError::Local)?;
        let mut buf = vec![0; link.chunk(CHUNK)];
        let mut saved = vec![0; CHUNK];
        let mut pos = 0;
        loop {
            // Bound a stalled READ independently of SSH keepalives and local writes.
            let n = tokio::time::timeout(Duration::from_secs(link.seconds(8)), src.read(&mut buf))
                .await
                .map_err(|_| crate::StorageError::Timeout)?
                .map_err(|_| crate::StorageError::Connection)?;
            if n == 0 {
                break;
            }
            pos = self
                .accept(
                    out,
                    &mut saved,
                    pos,
                    buf.get(..n).ok_or(crate::StorageError::Transfer)?,
                    size,
                )
                .await?;
        }
        let after = src.metadata().await.map_err(|_| crate::StorageError::Connection)?;
        if pos != size || before.size != after.size || before.mtime != after.mtime {
            return Err(crate::StorageError::Changed);
        }
        Ok(())
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn download(
    connection: &mut client::Handle<KnownHost>,
    session: &mut Arc<SftpSession>,
    login: &SftpLogin,
    row: &Entry,
    retry: &mut (dyn FnMut() + Send),
    out: &mut tokio::fs::File,
) -> Result<()> {
    let path = decode(row.url.path())?;
    let mut partial = Partial { size: None, written: 0 };
    let mut connected = !connection.is_closed();
    for attempt in 0..=super::backoff::INTERACTIVE {
        if attempt > 0 {
            retry();
            tokio::time::sleep(delay(
                attempt - 1,
                getrandom::u64().map_err(|_| crate::StorageError::Local)?,
            ))
            .await;
            match tokio::time::timeout(Duration::from_secs(15), login.open(&row.url)).await {
                Ok(Ok(pair)) => {
                    (*connection, *session) = pair;
                    connected = true;
                },
                Ok(Err(crate::StorageError::Connection)) | Err(_) => continue,
                Ok(Err(error)) => return Err(error),
            }
        }
        if !connected {
            continue;
        }
        let reader = match tokio::time::timeout(
            Duration::from_secs(login.read_flow.link().seconds(8)),
            pipeline::Reader::open(connection, &path, login.read_flow.clone()),
        )
        .await
        {
            Ok(Ok(v)) => v,
            Err(_) | Ok(Err(crate::StorageError::Timeout | crate::StorageError::Connection)) => {
                connected = false;
                continue;
            },
            Ok(Err(e)) => return Err(e),
        };
        let work = async {
            if let Some(reader) = reader {
                partial.parallel(reader, login.windows.transfer(), out).await
            } else {
                partial.read(login.read_flow.link(), session, &path, out).await
            }
        };
        tokio::select! {
            biased;
            _=&mut *connection=>connected=false,
            result=work=>{
                if result != Err(crate::StorageError::Timeout) && (result!=Err(crate::StorageError::Connection) || !connection.is_closed()) {return result;}
                connected=false;
            }
        }
    }
    Err(crate::StorageError::Connection)
}

#[cfg(test)]
mod tests {
    use super::Partial;
    use crate::StorageError;
    use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

    #[tokio::test]
    async fn resume_checks_prefix_before_extending() -> Result<(), Box<dyn std::error::Error>> {
        let mut file = tokio::fs::File::from_std(tempfile::tempfile()?);
        file.write_all(b"abcd").await?;
        let mut state = Partial { size: None, written: 4 };
        let mut saved = [0; 4];
        file.rewind().await?;
        assert_eq!(
            state.accept(&mut file, &mut saved, 5, b"x", 6).await,
            Err(StorageError::Changed),
            "gap beyond the retained prefix"
        );
        assert_eq!(
            state.accept(&mut file, &mut [], 0, b"ab", 6).await,
            Err(StorageError::Limit),
            "scratch buffer shorter than overlap"
        );
        assert_eq!(
            state.accept(&mut file, &mut saved, 0, b"abcXef", 6).await,
            Err(StorageError::Changed),
            "changed prefix before the appended suffix"
        );
        assert_eq!(state.written, 4);
        assert_eq!(file.metadata().await?.len(), 4);
        file.rewind().await?;
        assert_eq!(state.accept(&mut file, &mut saved, 0, b"ab", 6).await?, 2);
        assert_eq!(state.accept(&mut file, &mut saved, 2, b"cdef", 6).await?, 6);
        assert_eq!(state.written, 6);
        file.rewind().await?;
        let mut contents = Vec::new();
        file.read_to_end(&mut contents).await?;
        assert_eq!(contents, b"abcdef");
        Ok(())
    }
}
