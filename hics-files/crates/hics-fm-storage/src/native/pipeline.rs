//! Transfer several offsets on one SFTP handle. Responses may arrive out of
//! order, but committed bytes and resume comparisons always advance in order.
use super::*;
use futures::{StreamExt, TryStreamExt, stream};
use russh_sftp::{
    client::{RawSftpSession, error::Error},
    protocol::{FileAttributes, OpenFlags, SftpHandle},
};

pub(super) struct Reader {
    flow: Arc<flow::Flow>,
    raw: RawSftpSession,
    chunk: usize,
    handle: SftpHandle,
    pub(super) size: u64,
    pub(super) mtime: Option<u32>,
}

pub(super) struct Writer {
    flow: Arc<flow::Flow>,
    raw: RawSftpSession,
    handle: SftpHandle,
    pub(super) chunk: usize,
}
impl Writer {
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn create(
        connection: &client::Handle<KnownHost>,
        path: &str,
        flow: Arc<flow::Flow>,
    ) -> Result<Option<Self>> {
        let Some((raw, limits)) = channel(flow.link(), connection).await? else { return Ok(None) };
        let (limit, packet) = limits.map_or((0, 0), |l| (l.max_write_len, l.max_packet_len));
        // SSH_FXP_WRITE has 21 bytes of framing plus a handle of at most
        // 256 bytes under SFTP v3. Validate before creating the remote stage.
        let chunk = flow.link().chunk(chunk_size(limit, packet, 277)?);
        let flags = OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE;
        let handle = raw
            .open(path, flags, FileAttributes::empty())
            .await
            .map_err(|e| crate::protocol::sftp(e, crate::StorageError::Transfer))?
            .handle;
        Ok(Some(Self { flow, raw, handle, chunk }))
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn write(&self, offset: u64, data: Vec<u8>) -> Result<u64> {
        let end = offset + data.len() as u64;
        self.flow
            .run(async {
                self.raw.write(&self.handle, offset, data).await.map_err(|e| match e {
                    Error::Timeout => crate::StorageError::Timeout,
                    Error::Status(s) => crate::protocol::status(
                        "SFTP",
                        s.status_code as u32,
                        crate::StorageError::Transfer,
                    ),
                    _ => crate::StorageError::Connection,
                })
            })
            .await?;
        Ok(end)
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn finish(self, size: u64) -> Result<()> {
        let actual = self.raw.fstat(&self.handle).await.map_err(failure)?.attrs.size;
        self.raw.close(self.handle).await.map_err(failure)?;
        if actual != Some(size) {
            return Err(crate::StorageError::Changed);
        }
        Ok(())
    }
}
impl Reader {
    /// A second channel shares the authenticated SSH transport. A server
    /// which only allows one session still has the ordinary serial reader.
    /// # Errors: returns an error when the operation fails.
    #[must_use = "handle the opened resource or propagate the failure"]
    pub(super) async fn open(
        connection: &client::Handle<KnownHost>,
        path: &str,
        flow: Arc<flow::Flow>,
    ) -> Result<Option<Self>> {
        let Some((raw, limits)) = channel(flow.link(), connection).await? else { return Ok(None) };
        let (limit, packet) = limits.map_or((0, 0), |l| (l.max_read_len, l.max_packet_len));
        let chunk = flow.link().chunk(chunk_size(limit, packet, 9)?);
        let handle =
            raw.open(path, OpenFlags::READ, FileAttributes::empty()).await.map_err(failure)?.handle;
        let before = raw.fstat(&handle).await.map_err(failure)?.attrs;
        let Some(size) = before.size else { return Ok(None) };
        Ok(Some(Self { flow, raw, chunk, handle, size, mtime: before.mtime }))
    }

    async fn range(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut pos = start;
        let mut data = Vec::with_capacity(self.chunk);
        while pos < end {
            let need = u32::try_from(end - pos).map_err(|_| crate::StorageError::Limit)?;
            let block = self
                .flow
                .run(async { self.raw.read(&self.handle, pos, need).await.map_err(failure) })
                .await?
                .data;
            if block.is_empty() || block.len() > need as usize {
                return Err(crate::StorageError::Changed);
            }
            pos += block.len() as u64;
            data.extend_from_slice(&block);
        }
        Ok(data)
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn first(&self) -> Result<Vec<u8>> {
        self.range(0, self.size.min(self.chunk as u64)).await
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) fn blocks(
        &self,
        start: u64,
        limit: u64,
        window: usize,
    ) -> impl futures::Stream<Item = Result<Vec<u8>>> + '_ {
        let size = self.size.min(limit);
        stream::iter((start..size).step_by(self.chunk))
            .map(move |offset| {
                self.range(offset, offset.saturating_add(self.chunk as u64).min(size))
            })
            .buffered(self.flow.link().window(window.max(self.flow.current())))
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn finish(self) -> Result<()> {
        let after = self.raw.fstat(&self.handle).await.map_err(failure)?.attrs;
        self.raw.close(self.handle).await.map_err(failure)?;
        if Some(self.size) != after.size || self.mtime != after.mtime {
            return Err(crate::StorageError::Changed);
        }
        Ok(())
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn preview(self, window: usize) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        {
            let mut stream = self.blocks(0, MAX_PREVIEW as u64 + 1, window);
            while let Some(block) = stream.try_next().await? {
                bytes.extend_from_slice(&block);
            }
        }
        self.finish().await?;
        Ok(bytes)
    }
}
fn failure(e: Error) -> crate::StorageError {
    crate::protocol::sftp(e, crate::StorageError::Connection)
}
async fn channel(
    link: link::Link,
    connection: &client::Handle<KnownHost>,
) -> Result<Option<(RawSftpSession, Option<russh_sftp::extensions::LimitsExtension>)>> {
    let channel = match connection.channel_open_session().await {
        Ok(c) => c,
        Err(_) if !connection.is_closed() => return Ok(None),
        Err(_) => return Err(crate::StorageError::Connection),
    };
    channel.request_subsystem(true, "sftp").await.map_err(|_| crate::StorageError::Connection)?;
    let raw = RawSftpSession::new(channel.into_stream());
    raw.set_timeout(link.seconds(8));
    let start = raw.init().await.map_err(failure)?;

    let limits = if start.extensions.get("limits@openssh.com").is_some_and(|v| v == "1") {
        Some(raw.limits().await.map_err(failure)?)
    } else {
        None
    };
    Ok(Some((raw, limits)))
}

/// # Errors: returns an error when the operation fails.
/// The high-level read_dir buffers the entire directory. Use a dedicated
/// subsystem for incremental listing when available. Dropping it on error
/// or cancellation also releases the directory handle on the server.
pub(super) async fn listing(
    connection: &client::Handle<KnownHost>,
    link: link::Link,
    path: &str,
) -> Result<Option<Vec<(String, bool, FileAttributes)>>> {
    let channel = match connection.channel_open_session().await {
        Ok(channel) => channel,
        Err(_) if !connection.is_closed() => return Ok(None),
        Err(_) => return Err(crate::StorageError::Connection),
    };
    channel.request_subsystem(true, "sftp").await.map_err(|_| crate::StorageError::Connection)?;
    let raw = RawSftpSession::new(channel.into_stream());
    raw.set_timeout(link.seconds(10));
    raw.init().await.map_err(failure)?;
    let handle = raw
        .opendir(path)
        .await
        .map_err(|err| crate::protocol::sftp(err, crate::StorageError::MissingFolder))?
        .handle;
    let mut rows = Vec::new();
    let mut received = 0;
    let mut published = false;
    loop {
        let page = match raw.readdir(&handle).await {
            Ok(page) => page.files,
            Err(Error::Status(s)) if s.status_code == russh_sftp::protocol::StatusCode::Eof => {
                break;
            },
            Err(err) => return Err(failure(err)),
        };
        if page.is_empty() {
            return Err(crate::StorageError::Connection);
        }
        received += page.len();
        if received > MAX_ROWS + 2 {
            return Err(crate::StorageError::Limit);
        }
        for item in page {
            let kind = item.attrs.file_type();
            let Ok(label) = item.filename.into_string() else { continue };
            if valid_name(&label) && (kind.is_dir() || kind.is_file()) {
                rows.push((label, kind.is_dir(), item.attrs));
            }
        }
        if rows.len() > MAX_ROWS {
            return Err(crate::StorageError::Limit);
        }
        if !published && !rows.is_empty() {
            let items: Vec<_> = rows
                .iter()
                .take(128)
                .map(|(label, folder, _)| json!({"label":label,"folder":folder}))
                .collect();
            EARLY_ROWS.with(|send| {
                send(json!({"items":items,"scheme":"sftp","pending":true,"caps":{}}).to_string())
            });
            published = true;
        }
    }
    raw.close(handle).await.map_err(failure)?;
    Ok(Some(rows))
}

fn chunk_size(read: u64, packet: u64, overhead: u64) -> Result<usize> {
    // SSH_FXP_DATA framing: type, request id and string length.
    let payload = if packet == 0 {
        u64::MAX
    } else {
        packet.checked_sub(overhead).ok_or(crate::StorageError::Unsupported)?
    };
    let cap = match read {
        0 => 32768,
        262144.. => 262144,
        _ if packet > 0 => read.min(96 * 1024),
        _ => read.min(32768),
    };
    let size = payload.min(cap);
    if size == 0 {
        return Err(crate::StorageError::Unsupported);
    }
    usize::try_from(size).map_err(|_| crate::StorageError::Limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_limits_respect_framing_and_server_ceiling() {
        assert_eq!(chunk_size(0, 0, 9), Ok(32768));
        assert_eq!(chunk_size(524288, 524288, 9), Ok(262144));
        assert_eq!(chunk_size(131072, 0, 9), Ok(32768));
        assert_eq!(chunk_size(261120, 262144, 277), Ok(98304));
        assert_eq!(chunk_size(16384, 0, 9), Ok(16384));
        assert_eq!(chunk_size(32768, 1024, 9), Ok(1015));
        assert!(
            chunk_size(4096, 9, 9).is_err(),
            "4096-byte chunk accepted a 9-byte packet limit with 9 bytes of overhead"
        );
        assert_eq!(chunk_size(262144, 32768, 277), Ok(32491));
    }

    #[test]
    fn requests_are_in_flight_and_reordered_before_delivery() -> std::io::Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
            let (stream, mut server) = tokio::io::duplex(8192);
            let protocol = async move {
                assert_eq!(server.read_u32().await?, 5);
                assert_eq!(server.read_u8().await?, 1);
                assert_eq!(server.read_u32().await?, 3);
                server.write_all(&[0, 0, 0, 5, 2, 0, 0, 0, 3]).await?;
                for group in 0..2 {
                    let mut replies = Vec::new();
                    // Withhold every reply until the configured window is full.
                    for i in 0..8 {
                        assert_eq!(server.read_u32().await?, 22);
                        assert_eq!(server.read_u8().await?, 5);
                        let id = server.read_u32().await?;
                        assert_eq!(server.read_u32().await?, 1);
                        assert_eq!(server.read_u8().await?, b'h');
                        let pos = server.read_u64().await?;
                        assert_eq!(pos, 8 * group + i);
                        assert_eq!(server.read_u32().await?, 1);
                        replies.push((id, u8::try_from(pos).map_err(std::io::Error::other)?));
                    }
                    // All immediately available requests have been polled.
                    assert!(
                        server.read_u8().now_or_never().is_none(),
                        "pipeline sent an extra request before receiving an outstanding reply"
                    );
                    for (id, value) in replies.into_iter().rev() {
                        server.write_u32(10).await?;
                        server.write_u8(103).await?;
                        server.write_u32(id).await?;
                        server.write_u32(1).await?;
                        server.write_u8(value).await?;
                    }
                }
                Ok::<_, std::io::Error>(())
            };
            let client = async {
                let raw = RawSftpSession::new(stream);
                raw.set_timeout(2);
                raw.init().await.map_err(std::io::Error::other)?;
                let reader = Reader {
                    flow: Arc::new(flow::Flow::new(8, 8)),
                    raw,
                    chunk: 1,
                    handle: "h".into(),
                    size: 16,
                    mtime: None,
                };
                let blocks: Vec<Vec<u8>> =
                    reader.blocks(0, 16, 8).try_collect().await.map_err(std::io::Error::other)?;
                assert_eq!(blocks.concat(), (0_u8..16).collect::<Vec<_>>());
                Ok::<_, std::io::Error>(())
            };
            use futures::FutureExt;
            tokio::try_join!(client, protocol)?;
            Ok(())
        })
    }
}
