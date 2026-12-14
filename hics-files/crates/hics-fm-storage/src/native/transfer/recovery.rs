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
        let end = pos.checked_add(n as u64).ok_or("changed")?;
        if end > size {
            return Err("changed");
        }
        let overlap = usize::try_from((self.written - pos).min(n as u64)).map_err(|_| "changed")?;
        if overlap > 0 {
            out.read_exact(&mut saved[..overlap]).await.map_err(|_| "local")?;
            if saved[..overlap] != buf[..overlap] {
                return Err("changed");
            }
        }
        if end > self.written {
            out.write_all(&buf[overlap..n]).await.map_err(|_| "local")?;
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
            return Err("changed");
        }
        out.rewind().await.map_err(|_| "local")?;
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
            return Err("changed");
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
        let mut src =
            session.open(path).await.map_err(|e| crate::protocol::sftp(e, "connection"))?;
        let before = src.metadata().await.map_err(|_| "connection")?;
        let size = before.size.ok_or("changed")?;
        let stamp = (size, before.mtime);
        if *self.size.get_or_insert(stamp) != stamp {
            return Err("changed");
        }
        out.rewind().await.map_err(|_| "local")?;
        let mut buf = vec![0; link.chunk(CHUNK)];
        let mut saved = vec![0; CHUNK];
        let mut pos = 0;
        loop {
            // Bound a stalled READ independently of SSH keepalives and local writes.
            let n = tokio::time::timeout(Duration::from_secs(link.seconds(8)), src.read(&mut buf))
                .await
                .map_err(|_| "timeout")?
                .map_err(|_| "connection")?;
            if n == 0 {
                break;
            }
            pos = self.accept(out, &mut saved, pos, &buf[..n], size).await?;
        }
        let after = src.metadata().await.map_err(|_| "connection")?;
        if pos != size || before.size != after.size || before.mtime != after.mtime {
            return Err("changed");
        }
        Ok(())
    }
}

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
            tokio::time::sleep(delay(attempt - 1, getrandom::u64().map_err(|_| "local")?)).await;
            match tokio::time::timeout(Duration::from_secs(15), login.open(&row.url)).await {
                Ok(Ok(pair)) => {
                    (*connection, *session) = pair;
                    connected = true;
                },
                Ok(Err("connection")) | Err(_) => continue,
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
            Err(_) | Ok(Err("timeout" | "connection")) => {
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
                if result != Err("timeout") && (result!=Err("connection") || !connection.is_closed()) {return result;}
                connected=false;
            }
        }
    }
    Err("connection")
}
