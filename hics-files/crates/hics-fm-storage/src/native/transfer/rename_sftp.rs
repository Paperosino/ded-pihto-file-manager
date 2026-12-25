//! SFTP v3 rename-to-new must not replace a concurrent creation. The POSIX
//! extension is reserved for the explicitly confirmed replace operation.
use super::*;
use russh_sftp::{
    client::RawSftpSession,
    protocol::{Packet, StatusCode},
};

async fn checked(session: &SftpSession, entry: &Entry) -> Result<String> {
    let path = decode(entry.url.path())?;
    let attrs = session.symlink_metadata(&path).await.map_err(|_| crate::StorageError::Changed)?;
    if !attrs.file_type().is_file()
        || entry.directory
        || entry.listed_size.is_none()
        || attrs.size != entry.listed_size
        || attrs.mtime != entry.sftp_mtime
    {
        return Err(crate::StorageError::Changed);
    }
    Ok(path)
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn rename(
    browser: &Browser,
    index: i32,
    dest: &Url,
    name: &str,
    replace: bool,
) -> Result<Option<String>> {
    let Transport::Sftp { connection, login, session } = &browser.transport else {
        return Err(crate::StorageError::Unsupported);
    };
    let source = browser.file_entry(index)?;
    if source.label == name {
        return Err(crate::StorageError::Exists);
    }
    let old = checked(session, source).await?;
    let new = decode(dest.path())?;
    let existing = browser.entries.iter().find(|item| item.label == name);
    if !replace {
        if existing.is_some() {
            return Err(crate::StorageError::Exists);
        }
        session.rename(old, new).await.map_err(|_| crate::StorageError::Unconfirmed)?;
        return Ok(None);
    }
    let target = existing.ok_or(crate::StorageError::Changed)?;
    let channel =
        connection.channel_open_session().await.map_err(|_| crate::StorageError::Connection)?;
    channel.request_subsystem(true, "sftp").await.map_err(|_| crate::StorageError::Connection)?;
    let raw = RawSftpSession::new(channel.into_stream());
    raw.set_timeout(login.read_flow.link().seconds(10)).await;
    let extensions = raw.init().await.map_err(|_| crate::StorageError::Connection)?.extensions;
    let advertised = |key: &str| extensions.get(key).is_some_and(|v| v == "1");
    if checked(session, target).await? != new {
        return Err(crate::StorageError::Changed);
    }
    checked(session, source).await?;
    if advertised("posix-rename@openssh.com") {
        let mut payload = Vec::new();
        for path in [&old, &new] {
            payload.extend_from_slice(
                &u32::try_from(path.len()).map_err(|_| crate::StorageError::Limit)?.to_be_bytes(),
            );
            payload.extend_from_slice(path.as_bytes());
        }
        let reply = raw
            .extended("posix-rename@openssh.com", payload)
            .await
            .map_err(|_| crate::StorageError::Unconfirmed)?;
        if !matches!(reply,Packet::Status(s) if s.status_code==StatusCode::Ok) {
            return Err(crate::StorageError::Unconfirmed);
        }
        return Ok(None);
    }
    // Keep an independent name for the old target across any interruption.
    // Do not retry, roll back or unlink a name after an ambiguous response.
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| crate::StorageError::Local)?;
    let backup = format!("HICS-backup-{:032x}", u128::from_le_bytes(nonce));
    let path = decode(
        self::target(browser.stack.last().ok_or(crate::StorageError::Changed)?, &backup)?.path(),
    )?;
    if advertised("hardlink@openssh.com") {
        raw.hardlink(&new, &path).await.map_err(|_| crate::StorageError::SftpRecovery)?;
        checked(session, target).await.map_err(|_| crate::StorageError::SftpRecovery)?;
        raw.remove(&new).await.map_err(|_| crate::StorageError::SftpRecovery)?;
    } else {
        // A v3-only server cannot hard-link. Move the target aside without
        // overwriting any existing file, keeping the same recovery contract.
        raw.rename(&new, &path).await.map_err(|_| crate::StorageError::SftpRecovery)?;
    }
    raw.rename(old, new).await.map_err(|_| crate::StorageError::SftpRecovery)?;
    Ok(Some(backup))
}
