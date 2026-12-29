//! Signed ELF action providers. Load only their data, never map executable pages.
use super::{Action, LIMIT, Manifest, Plugin};
use ring::signature::{ED25519, UnparsedPublicKey};
use rustix::fs::{Mode, OFlags, openat};
use serde::Deserialize;
use std::{fs::File, io::Read, os::unix::fs::MetadataExt, path::PathBuf};
use zeroize::Zeroizing;

const MAX_LIBRARY: usize = 8 << 20;
type Checked<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    library: String,
    plugin: Plugin,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    action: Vec<Action>,
}

#[derive(Default)]
pub(super) struct Budget {
    bytes: usize,
}

impl Budget {
    pub(super) fn load(&mut self, folder: &File, system: bool, text: &str) -> Checked<Manifest> {
        let header: Header = toml::from_str(text).map_err(|_| "invalid signed manifest")?;
        if header.library != "plugin.so" {
            return Err("unsupported plugin library");
        }
        let key = trusted_key(system)?;
        let owner = system.then_some(0);
        let sig = read(folder, "plugin.sig", 64, owner)?;
        let cap = MAX_LIBRARY.min((32 << 20_usize) - self.bytes);
        let library = read(folder, "plugin.so", cap, owner)?;
        self.bytes += library.len();
        let mut message = Zeroizing::new(b"HICS-FM-ACTIONS-v1\0".to_vec());
        message.extend_from_slice(&(text.len() as u64).to_le_bytes());
        message.extend_from_slice(text.as_bytes());
        message.extend_from_slice(&library);
        UnparsedPublicKey::new(&ED25519, key.as_slice())
            .verify(&message, &sig)
            .map_err(|_| "invalid plugin signature")?;
        let source =
            std::str::from_utf8(actions(&library)?).map_err(|_| "invalid action encoding")?;
        let payload: Payload = toml::from_str(source).map_err(|_| "invalid action section")?;
        Manifest::validate(Manifest { plugin: header.plugin, action: payload.action })
    }
}

fn trusted_key(system: bool) -> Checked<Zeroizing<Vec<u8>>> {
    let (parent, owner) = if system {
        (PathBuf::from("/etc/hics-fm"), 0)
    } else {
        let absolute = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
        let config = absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")))
            .ok_or("no plugin trust directory")?;
        (config.join("hics-fm"), rustix::process::geteuid().as_raw())
    };
    let folder = File::from(
        openat(
            rustix::fs::CWD,
            parent,
            OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| "no plugin trust directory")?,
    );
    check_owner(&folder, owner)?;
    read(&folder, "plugin.ed25519", 32, Some(owner))
}

fn check_owner(file: &File, owner: u32) -> Checked<()> {
    let meta = file.metadata().map_err(|_| "missing plugin metadata")?;
    if meta.uid() != owner || meta.mode() & 0o022 != 0 {
        return Err("unsafe plugin permissions");
    }
    Ok(())
}

fn read(
    folder: &File,
    name: &str,
    limit: usize,
    owner: Option<u32>,
) -> Checked<Zeroizing<Vec<u8>>> {
    let file = File::from(
        openat(
            folder,
            name,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| "missing plugin component")?,
    );
    if let Some(uid) = owner {
        check_owner(&file, uid)?;
    }
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= limit as u64) {
        return Err("invalid plugin file");
    }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(|_| "plugin read failed")?;
    if bytes.len() > limit {
        return Err("plugin too large");
    }
    Ok(bytes)
}

pub(super) fn has_artifacts(folder: &File) -> bool {
    use rustix::fs::{AtFlags, statat};
    ["plugin.so", "plugin.sig"].iter().any(|name| {
        !matches!(statat(folder, *name, AtFlags::SYMLINK_NOFOLLOW), Err(rustix::io::Errno::NOENT))
    })
}

// ELF64 little-endian ET_DYN. Require an uncompressed, allocated, read-only
// SHT_PROGBITS section. Checked file offsets, no native pointers or dlopen.
fn actions(data: &[u8]) -> Checked<&[u8]> {
    const BAD: &str = "invalid plugin ELF";
    fn number<const N: usize>(data: &[u8], offset: usize) -> Checked<usize> {
        let mut raw = [0; 8];
        raw.get_mut(..N)
            .ok_or(BAD)?
            .copy_from_slice(data.get(offset..offset.checked_add(N).ok_or(BAD)?).ok_or(BAD)?);
        usize::try_from(u64::from_le_bytes(raw)).map_err(|_| BAD)
    }
    fn section<'a>(data: &'a [u8], row: &[u8]) -> Checked<&'a [u8]> {
        let start = number::<8>(row, 24)?;
        data.get(start..start.checked_add(number::<8>(row, 32)?).ok_or(BAD)?).ok_or(BAD)
    }
    if !data.starts_with(b"\x7fELF\x02\x01\x01")
        || number::<2>(data, 16)? != 3
        || number::<2>(data, 58)? != 64
    {
        return Err(BAD);
    }
    let count = number::<2>(data, 60)?;
    let table = data.get(number::<8>(data, 40)?..).and_then(|t| t.get(..count * 64)).ok_or(BAD)?;
    let strings = table.as_chunks::<64>().0.get(number::<2>(data, 62)?).ok_or(BAD)?;
    if number::<4>(strings, 4)? != 3 {
        return Err(BAD);
    }
    let names = section(data, strings)?;
    let mut found = None;
    for row in table.as_chunks::<64>().0 {
        if names.get(number::<4>(row, 0)?..).ok_or(BAD)?.starts_with(b".hics.actions\0") {
            if found.is_some() || number::<4>(row, 4)? != 1 || number::<8>(row, 8)? != 2 {
                return Err(BAD);
            }
            found = Some(section(data, row)?);
        }
    }
    found.filter(|bytes| !bytes.is_empty() && bytes.len() <= LIMIT).ok_or(BAD)
}
