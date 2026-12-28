//! Read a trash panel outside the interactive pool. Each record is length
//! checked separately. Only the terminal marker and EOF commit a snapshot.
use super::{CHILDREN, launch_with, open, receipt};
use crate::{trash, trash_sizes};
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, TrashEntry, VfsError};
use std::io::{self, Read, Write};
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
use std::path::Path;
pub(super) const LIST: &str = "--hics-mounted-trash-list";
pub(super) const SIZE: &str = "--hics-mounted-trash-size";

/// A single observation for the confirmation dialog.
pub struct PanelRow {
    /// Record from the pinned description.
    pub entry: TrashEntry,
    /// Device, inode and ctime of the object without following links.
    pub payload: Option<(u64, u64, i64, i64)>,
    /// Top directory trash rather than the data home.
    pub mounted: bool,
    /// The original name already exists, including dangling links.
    pub conflict: bool,
}

/// Complete discovery result. Unreadable records have explicit diagnostics.
#[derive(Default)]
pub struct PanelEntries {
    /// Records in listing order.
    pub rows: Vec<PanelRow>,
    /// Per-root or per-entry diagnostics.
    pub problems: Vec<String>,
}

fn locations(home_only: bool) -> Vec<trash::TrashLocation> {
    if home_only {
        trash::home_trash()
            .filter(|root| trash::usable_existing_trash(root, trash::current_uid()))
            .map(|root| trash::TrashLocation { root, mount_scoped: false })
            .into_iter()
            .collect()
    } else {
        trash::discover_all()
    }
}

fn scan(home_only: bool, local: bool) -> Option<PanelEntries> {
    let mut result = PanelEntries::default();
    for location in locations(home_only) {
        match trash::list(&location) {
            Ok((entries, issues)) => {
                result.problems.extend(issues);
                for entry in entries {
                    let payload = entry
                        .object_path
                        .symlink_metadata()
                        .ok()
                        .map(|m| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()));
                    if local && !super::locality::original(&entry.original) {
                        return None;
                    }
                    let conflict = entry.original.symlink_metadata().is_ok();
                    result.rows.push(PanelRow {
                        entry,
                        payload,
                        mounted: location.mount_scoped,
                        conflict,
                    });
                }
            },
            Err(error) => result.problems.push(format!("{}: {error}", location.root.display())),
        }
    }
    Some(result)
}

fn size(home_only: bool) -> Result<u64, VfsError> {
    trash_sizes::refresh_all(&locations(home_only))
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn put(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    let len = u32::try_from(bytes.len()).map_err(|_| invalid())?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(bytes)
}
fn take<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn field(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let len = u32::from_le_bytes(take(input)?) as usize;
    if len > super::MAX {
        return Err(invalid());
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn eof(input: &mut impl Read) -> io::Result<()> {
    if input.read(&mut [0])? != 0 {
        return Err(invalid());
    }
    Ok(())
}
fn encode(entries: PanelEntries, out: &mut impl Write) -> io::Result<()> {
    for row in entries.rows {
        let e = row.entry;
        out.write_all(&[
            1,
            u8::from(row.mounted),
            u8::from(row.conflict),
            u8::from(row.payload.is_some()),
        ])?;
        if let Some((dev, ino, sec, ns)) = row.payload {
            for word in [dev.to_le_bytes(), ino.to_le_bytes(), sec.to_le_bytes(), ns.to_le_bytes()]
            {
                out.write_all(&word)?;
            }
        }
        put(out, e.object_path.as_os_str().as_bytes())?;
        put(out, e.original.as_os_str().as_bytes())?;
        let mut header = Vec::new();
        receipt::encode(&mut header, &e)?;
        put(out, &header)?;
    }
    for problem in entries.problems {
        out.write_all(&[2])?;
        put(out, problem.as_bytes())?;
    }
    out.write_all(&[0])
}
fn decode(mut input: impl Read) -> io::Result<PanelEntries> {
    let mut view = PanelEntries::default();
    loop {
        match take(&mut input)? {
            [0] => {
                eof(&mut input)?;
                return Ok(view);
            },
            [1] => {
                let [mounted @ 0..=1, conflict @ 0..=1, observed @ 0..=1] = take(&mut input)?
                else {
                    return Err(invalid());
                };
                let payload = if observed == 1 {
                    Some((
                        u64::from_le_bytes(take(&mut input)?),
                        u64::from_le_bytes(take(&mut input)?),
                        i64::from_le_bytes(take(&mut input)?),
                        i64::from_le_bytes(take(&mut input)?),
                    ))
                } else {
                    None
                };
                let mut path =
                    || Uri::from_absolute_bytes(&field(&mut input)?).map_err(|_| invalid());
                let object = path()?;
                let original = path()?;
                let entry = receipt::decode(&field(&mut input)?, &object, &original)
                    .map_err(|_| invalid())?;
                if entry.object_path.parent().and_then(Path::file_name)
                    != Some(std::ffi::OsStr::new("files"))
                {
                    return Err(invalid());
                }
                view.rows.push(PanelRow {
                    entry,
                    payload,
                    mounted: mounted == 1,
                    conflict: conflict == 1,
                });
            },
            [2] => {
                view.problems.push(String::from_utf8(field(&mut input)?).map_err(|_| invalid())?)
            },
            _ => return Err(invalid()),
        }
    }
}
pub(super) fn serve(
    operation: &str,
    home_only: bool,
    input: &io::Stdin,
    out: &mut impl Write,
) -> io::Result<()> {
    receipt::receive_home(input)?;
    if operation == SIZE {
        super::reclaim::install(input)?;
        return out.write_all(&size(home_only).map_err(io::Error::other)?.to_le_bytes());
    }
    let mut buffer = io::BufWriter::new(out);
    encode(scan(home_only, false).ok_or_else(invalid)?, &mut buffer)?;
    buffer.flush()
}

async fn run<T: Send + 'static>(
    flag: &'static str,
    home_only: bool,
    cx: OpContext,
    decode: impl FnOnce(std::process::ChildStdout) -> io::Result<T> + Send + 'static,
) -> Result<T, VfsError> {
    let cx = crate::handle::bounded(cx);
    cx.check()?;
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing trash deadline".into()))?;
    let request = async move {
        let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
        let home = trash::data_home();
        let path = home.as_deref().map_or(&[0][..], |p| p.as_os_str().as_bytes());
        let (parent, child) = open::channel(path)?;
        let recovery = (flag == SIZE).then(|| super::reclaim::channel(&parent)).transpose()?;
        launch_with(permit, flag, u64::from(home_only), 0, move || Ok(child), decode, recovery)
            .await
    };
    tokio::select! {
    biased;
    ()=cx.cancellation.cancelled()=>Err(VfsError::Cancelled),
    ()=tokio::time::sleep_until(deadline.into())=>Err(VfsError::Timeout),
    result=request=>result.map_err(|source|VfsError::Io{source,uri:None}),
    }
}

/// Enumerate visible trash roots, isolating all mount probes in registered hosts.
pub async fn panel_entries(home_only: bool, cx: OpContext) -> Result<PanelEntries, VfsError> {
    if let Some(result) = crate::blocking::run_read(cx.child(), move |_| {
        let registered = super::registered();
        if registered && !super::locality::panel(home_only) {
            return Ok(None);
        }
        Ok(scan(home_only, registered))
    })
    .await?
    {
        return Ok(result);
    }
    run(LIST, home_only, cx, |pipe| decode(io::BufReader::new(pipe))).await
}

/// Return only a complete total, never a partial sum after a failed cache read.
pub async fn panel_size(home_only: bool, cx: OpContext) -> Result<u64, VfsError> {
    if let Some(total) = crate::blocking::run_read(cx.child(), move |_| {
        if super::registered() && !super::locality::panel(home_only) {
            return Ok(None);
        }
        size(home_only).map(Some)
    })
    .await?
    {
        return Ok(total);
    }
    run(SIZE, home_only, cx, |mut pipe| {
        let n = u64::from_le_bytes(take(&mut pipe)?);
        eof(&mut pipe)?;
        Ok(n)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_and_trailing_panel_records() -> io::Result<()> {
        use std::ffi::OsStr;
        let entry = TrashEntry {
            name: OsStr::from_bytes(b"raw\xff").to_owned(),
            object_path: Path::new(OsStr::from_bytes(b"/Trash/files/raw\xff")).to_owned(),
            original: Path::new(OsStr::from_bytes(b"/old/\xfe")).to_owned(),
            deletion_date: "2026-03-01T04:05:06".into(),
            info_path: Path::new(OsStr::from_bytes(b"/Trash/info/raw\xff.trashinfo")).to_owned(),
            info_identity: (1, 2),
        };
        let row = PanelRow {
            entry: entry.clone(),
            conflict: true,
            mounted: false,
            payload: Some((9, 8, -2, 7)),
        };
        let mut bytes = Vec::new();
        encode(PanelEntries { rows: vec![row], problems: vec!["orphan".into()] }, &mut bytes)?;
        let view = decode(bytes.as_slice())?;
        assert_eq!(view.problems, ["orphan"]);
        let [row] = view.rows.as_slice() else { return Err(invalid()) };
        assert_eq!(row.entry, entry);
        assert_eq!(row.payload, Some((9, 8, -2, 7)));
        assert!(row.conflict && !row.mounted, "lost row flags");
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err(), "accepted truncated panel at {end}");
        }
        bytes.push(0);
        assert!(decode(bytes.as_slice()).is_err(), "accepted bytes after terminal marker");
        assert!(decode(&[2, 255, 255, 255, 255][..]).is_err(), "accepted oversized field");
        Ok(())
    }
}
