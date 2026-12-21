//! Run the archive decoders outside the GUI. Only a pinned container and a pipe are
//! passed. No filesystem paths from the container are opened.
use super::{Result, invalid};
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};

const FLAG: &str = "--internal-hics-archive-snapshot";
const MAX: u64 = 64 << 20;

/// Handle the private worker before Qt or the async runtime starts.
#[must_use]
pub fn archive_process() -> Option<bool> {
    (std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(FLAG)))
        .then(|| decode().is_ok())
}

fn decode() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use rustix::process::{Resource, Rlimit, setrlimit};
    for (resource, n) in [(Resource::Core, 0), (Resource::Cpu, 8), (Resource::As, 512 << 20)] {
        setrlimit(resource, Rlimit { current: Some(n), maximum: Some(n) })?;
    }
    let mut source = Vec::new();
    let len = io::stdin().lock().take(MAX + 1).read_to_end(&mut source)?;
    let len = u64::try_from(len)?;
    if len > MAX {
        return Err("input limit".into());
    }
    #[cfg(feature = "archive-rar")]
    if source.starts_with(b"Rar!") {
        return decode_rar(source, len);
    }
    if !source.starts_with(b"7z") {
        let data = super::compressed::expand(&source)?;
        io::stdout().lock().write_all(&data)?;
        return Ok(());
    }
    let mut reader = sevenz_rust::SevenZReader::new(
        io::Cursor::new(source),
        len,
        sevenz_rust::Password::empty(),
    )?;
    // The control reply is shorter than any possible TAR (at least two blocks).
    if reader
        .archive()
        .folders
        .iter()
        .any(|f| f.num_unpack_sub_streams > 1 && f.get_unpack_size() > 1 << 30)
    {
        io::stdout().lock().write_all(b"solid-over-limit")?;
        return Ok(());
    }
    if reader.archive().files.len() > super::MAX_TAR_ENTRIES {
        return Err("entry limit".into());
    }
    let mut remaining = MAX.min(len.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO));
    let mut tar = tar::Builder::new(Vec::new());
    reader.for_each_entries(|entry, input| {
        use sevenz_rust::Error;
        let name = entry.name.as_bytes();
        super::address::sanitize(name).map_err(|_| Error::other("unsafe name"))?;
        let kind = (entry.windows_attributes >> 16) & 0o170000;
        if entry.is_anti_item
            || (entry.has_windows_attributes
                && (entry.windows_attributes & 0x400 != 0
                    || !matches!(kind, 0 | 0o100000 | 0o040000)))
            || (entry.is_directory && entry.size != 0)
            || entry.size > remaining
        {
            return Err(Error::other("unsupported entry"));
        }
        remaining -= entry.size;
        let mut header = tar::Header::new_ustar();
        header.set_path(&entry.name)?;
        if entry.is_directory {
            header.set_entry_type(tar::EntryType::Directory);
        }
        header.set_size(entry.size);
        header.set_mode(0o600);
        header.set_cksum();
        let mut bytes = Vec::new();
        if u64::try_from(input.take(entry.size + 1).read_to_end(&mut bytes)?).ok()
            != Some(entry.size)
            || (entry.has_crc && u64::from(crc32fast::hash(&bytes)) != entry.crc)
        {
            return Err(Error::other("invalid member data"));
        }
        tar.append(&header, bytes.as_slice())?;
        if tar.get_ref().len() > 64 << 20 {
            return Err(Error::other("snapshot limit"));
        }
        Ok(true)
    })?;
    let data = tar.into_inner()?;
    if data.len() > 64 << 20 {
        return Err("snapshot limit".into());
    }
    io::stdout().lock().write_all(&data)?;
    Ok(())
}

pub(super) fn snapshot(file: &std::fs::File) -> Result<Vec<u8>> {
    let output = Command::new("/proc/self/exe")
        .arg(FLAG)
        .env_clear()
        .stdin(file.try_clone()?)
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() || output.stdout.len() > 64 << 20 {
        return invalid("invalid, unsupported or oversized compressed archive");
    }
    if output.stdout == b"solid-over-limit" {
        return Err(hics_fm_vfs::VfsError::Unsupported {
            op: "solid_over_limit",
            scheme: "archive",
        }
        .into());
    }
    Ok(output.stdout)
}

#[cfg(feature = "archive-rar")]
fn decode_rar(source: Vec<u8>, len: u64) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut archive = rar_reader::Archive::new(io::Cursor::new(source))?;
    let count = archive.entries().len();
    if count > super::MAX_TAR_ENTRIES {
        return Err("entry limit".into());
    }
    let mut remaining = MAX.min(len.saturating_mul(super::MAX_STREAM_COMPRESSION_RATIO));
    let mut tar = tar::Builder::new(Vec::new());
    for i in 0..count {
        let entry = &archive.entries()[i];
        let size = entry.size;
        if size > remaining || !(entry.is_file() || entry.is_dir() && size == 0) {
            return Err("unsupported RAR entry".into());
        }
        remaining -= size;
        super::address::sanitize(entry.name.as_bytes())?;
        let mut header = tar::Header::new_ustar();
        header.set_path(&entry.name)?;
        let bytes = if entry.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            Vec::new()
        } else {
            archive.extract_to_vec(i)?
        };
        if u64::try_from(bytes.len())? != size {
            return Err("invalid RAR length".into());
        }
        header.set_size(size);
        header.set_mode(0o600);
        header.set_cksum();
        tar.append(&header, bytes.as_slice())?;
        if tar.get_ref().len() > 64 << 20 {
            return Err("snapshot limit".into());
        }
    }
    let data = tar.into_inner()?;
    if data.len() > 64 << 20 {
        return Err("snapshot limit".into());
    }
    io::stdout().lock().write_all(&data)?;
    Ok(())
}
