//! Resume a new SFTP upload only after comparing the server's prefix on the same handle.
use super::*;
use russh_sftp::client::fs::File as Remote;
use tokio::io::AsyncSeekExt;

struct Pending {
    link: link::Link,
    session: Arc<SftpSession>,
    path: String,
    source: tokio::fs::File,
    stamp: Stamp,
    confirmed: u64,
    sent: u64,
}

struct Guard(Option<Pending>);

impl Pending {
    async fn verified(&mut self, flags: OpenFlags) -> Result<Remote> {
        if identity(&self.source.metadata().await.map_err(|_| crate::StorageError::Local)?)
            != self.stamp
        {
            return Err(crate::StorageError::Changed);
        }
        let attr = self
            .session
            .symlink_metadata(&self.path)
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Connection))?;
        let len = attr.size.ok_or(crate::StorageError::Changed)?;
        if !attr.is_regular() || !(self.confirmed..=self.sent).contains(&len) {
            return Err(crate::StorageError::Changed);
        }
        let mut file = self
            .session
            .open_with_flags(&self.path, flags)
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Connection))?;
        let stat = file.metadata().await.map_err(|_| crate::StorageError::Connection)?;
        if !stat.is_regular() || stat.size != Some(len) {
            return Err(crate::StorageError::Changed);
        }
        self.source.rewind().await.map_err(|_| crate::StorageError::Local)?;
        let mut remote = vec![0; CHUNK];
        let mut local = vec![0; CHUNK];
        let mut left = len;
        while left > 0 {
            let n = usize::try_from(left.min(self.link.chunk(CHUNK) as u64))
                .map_err(|_| crate::StorageError::Limit)?;
            let received = remote.get_mut(..n).ok_or(crate::StorageError::Limit)?;
            let expected = local.get_mut(..n).ok_or(crate::StorageError::Limit)?;
            file.read_exact(received).await.map_err(|_| crate::StorageError::Connection)?;
            self.source.read_exact(expected).await.map_err(|_| crate::StorageError::Local)?;
            if expected != received {
                return Err(crate::StorageError::Changed);
            }
            left -= n as u64;
        }
        if file.metadata().await.map_err(|_| crate::StorageError::Connection)?.size != Some(len) {
            return Err(crate::StorageError::Changed);
        }
        self.confirmed = len;
        Ok(file)
    }

    async fn batch(&mut self, writer: pipeline::Writer, window: usize) -> Result<()> {
        use futures::{TryStreamExt, stream::FuturesOrdered};
        let size = self.stamp.2;
        {
            // Only advance the contiguous prefix after ordered acknowledgements.
            let mut writes = FuturesOrdered::new();
            while self.sent < size || !writes.is_empty() {
                while self.sent < size && writes.len() < window {
                    let n = usize::try_from((size - self.sent).min(writer.chunk as u64))
                        .map_err(|_| crate::StorageError::Limit)?;
                    let mut bytes = vec![0; n];
                    self.source
                        .read_exact(&mut bytes)
                        .await
                        .map_err(|_| crate::StorageError::Changed)?;
                    writes.push_back(writer.write(self.sent, bytes));
                    self.sent += n as u64;
                }
                self.confirmed = writes.try_next().await?.ok_or(crate::StorageError::Transfer)?;
                crate::progress::record(self.confirmed, Some(size));
            }
        }
        if self.confirmed != size
            || identity(&self.source.metadata().await.map_err(|_| crate::StorageError::Local)?)
                != self.stamp
        {
            return Err(crate::StorageError::Changed);
        }
        writer.finish(size).await
    }
    async fn write(&mut self, opened: Option<Remote>) -> Result<()> {
        let mut file = match opened {
            Some(file) => file,
            None => self.verified(OpenFlags::READ | OpenFlags::WRITE).await?,
        };
        let mut buf = vec![0; CHUNK];
        while self.confirmed < self.stamp.2 {
            let n =
                usize::try_from((self.stamp.2 - self.confirmed).min(self.link.chunk(CHUNK) as u64))
                    .map_err(|_| crate::StorageError::Limit)?;
            let block = buf.get_mut(..n).ok_or(crate::StorageError::Limit)?;
            self.source.read_exact(block).await.map_err(|_| crate::StorageError::Changed)?;
            self.sent = self.confirmed + n as u64;
            // v4 write_all queues requests. Only a drained queue confirms this prefix.
            tokio::time::timeout(Duration::from_secs(self.link.seconds(8)), async {
                file.write_all(block).await?;
                file.flush().await
            })
            .await
            .map_err(|_| crate::StorageError::Timeout)?
            .map_err(|_| crate::StorageError::Transfer)?;
            self.confirmed = self.sent;
            crate::progress::record(self.confirmed, Some(self.stamp.2));
        }
        if file.metadata().await.map_err(|_| crate::StorageError::Connection)?.size
            != Some(self.stamp.2)
            || identity(&self.source.metadata().await.map_err(|_| crate::StorageError::Local)?)
                != self.stamp
        {
            return Err(crate::StorageError::Changed);
        }
        file.shutdown().await.map_err(|_| crate::StorageError::Transfer)
    }
    async fn remove(mut self) -> Result<()> {
        let file =
            self.verified(OpenFlags::READ).await.map_err(|_| crate::StorageError::Cleanup)?;
        let attr = self
            .session
            .symlink_metadata(&self.path)
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Cleanup))?;
        if !attr.is_regular() || attr.size != Some(self.confirmed) {
            return Err(crate::StorageError::Cleanup);
        }
        self.session
            .remove_file(&self.path)
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Cleanup))?;
        drop(file);
        Ok(())
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let (Some(pending), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current())
        {
            runtime.spawn(async move {
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(10), pending.remove()).await,
                    Ok(Ok(()))
                ) {
                    tracing::warn!(target: "hics_files", component = "send_sftp", "SFTP upload cleanup not confirmed");
                }
            });
        }
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn publish(
    transport: &mut Transport,
    tmp: &Url,
    dest: &Url,
    source: tokio::fs::File,
    stamp: Stamp,
    retries: &mut upload::Attempts<'_>,
) -> Result<()> {
    let Transport::Sftp { connection, session, login } = transport else {
        return Err(crate::StorageError::Invalid);
    };
    let path = decode(tmp.path())?;
    let destination = decode(dest.path())?;
    let mut writer = pipeline::Writer::create(connection, &path, login.write_flow.clone()).await?;
    let mut first = if writer.is_none() {
        Some(
            session
                .open_with_flags(&path, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE)
                .await
                .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Transfer))?,
        )
    } else {
        None
    };
    let mut guard = Guard(Some(Pending {
        link: login.write_flow.link(),
        session: session.clone(),
        path,
        source,
        stamp,
        confirmed: 0,
        sent: 0,
    }));
    let pending = guard.0.as_mut().ok_or(crate::StorageError::Transfer)?;
    let result = async {
        loop {
            let result = tokio::select! {
                biased;
                _=&mut *connection=>Err(crate::StorageError::Connection),
                result=async{
                    if let Some(writer)=writer.take(){pending.batch(writer,login.write_flow.current()).await}
                    else{pending.write(first.take()).await}
                }=>result,
            };
            if result == Ok(()) {
                break;
            }
            if result != Err(crate::StorageError::Timeout) && !connection.is_closed() {
                return result;
            }
            loop {
                retries.wait().await?;
                match tokio::time::timeout(Duration::from_secs(15), login.open(tmp)).await {
                    Ok(Ok(pair)) => {
                        (*connection, *session) = pair;
                        pending.session = session.clone();
                        pending.link=login.write_flow.link();
                        break;
                    },
                    Ok(Err(crate::StorageError::Connection)) | Err(_) => continue,
                    Ok(Err(error)) => return Err(error),
                }
            }
        }
        session.rename(&pending.path, destination).await.map_err(|_| crate::StorageError::Unconfirmed)
    }
    .await;
    let pending = guard.0.take().ok_or(crate::StorageError::Transfer)?;
    match result {
        Ok(()) => Ok(()),
        Err(
            crate::StorageError::Changed
            | crate::StorageError::HostKey
            | crate::StorageError::SignIn
            | crate::StorageError::Agent,
        ) => result,
        Err(code) => {
            pending.remove().await?;
            Err(code)
        },
    }
}
