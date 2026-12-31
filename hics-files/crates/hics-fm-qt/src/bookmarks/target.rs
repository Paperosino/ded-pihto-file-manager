//! A remembered path is never a fallback for an absent bound volume.
use super::invalid;
use hics_fm_vfs::{mounts, resolution};
use rustix::fs::{AtFlags, OFlags, StatxFlags, statx};
use std::{io, os::unix::ffi::OsStrExt, path::Path};

#[derive(Clone, Debug)]
pub(crate) struct Binding {
    pub uuid: String,
    pub root: String,
    pub point: String,
}

fn path(uri: &str) -> io::Result<std::path::PathBuf> {
    crate::places::local_path(uri).ok_or_else(|| invalid("local directory required"))
}
fn address(p: &Path) -> io::Result<String> {
    crate::view_store::path_uri(p.as_os_str().as_bytes())
        .ok_or_else(|| invalid("invalid directory"))
}

fn verify(p: &Path, mount: u64) -> io::Result<()> {
    let dir = resolution::endpoint(p, OFlags::PATH | OFlags::DIRECTORY)?;
    let fields = StatxFlags::MNT_ID;
    let stat = statx(&dir, "", AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC, fields)?;
    if stat.stx_mask & fields.bits() == 0 || stat.stx_mnt_id != mount {
        return Err(invalid("mount changed"));
    }
    Ok(())
}

pub(super) fn confirm(uri: &str, bind: bool) -> io::Result<Option<Binding>> {
    let p = path(uri)?;
    let plan = mounts::cached_plan()?;
    let v = plan.at(&p).ok_or_else(|| invalid("ambiguous directory"))?;
    verify(&p, v.key.mount)?;
    if !bind {
        return Ok(None);
    }
    let uuid = v.filesystem_uuid.clone().ok_or_else(|| invalid("missing filesystem UUID"))?;
    let binding = Binding {
        uuid,
        root: address(Path::new(std::ffi::OsStr::from_bytes(&v.key.root)))?,
        point: address(&v.point)?,
    };
    if binding.resolve(uri).as_deref() != Some(uri) {
        return Err(invalid("unconfirmed binding"));
    }
    Ok(Some(binding))
}
impl Binding {
    pub(crate) fn resolve(&self, uri: &str) -> Option<String> {
        let plan = mounts::cached_plan().ok()?;
        let root = path(&self.root).ok()?;
        let volume = plan.bookmark_volume(&self.uuid, root.as_os_str().as_bytes())?;
        let original = path(uri).ok()?;
        let relative = original.strip_prefix(path(&self.point).ok()?).ok()?;
        let target = if relative.as_os_str().is_empty() {
            volume.point.clone()
        } else {
            volume.point.join(relative)
        };
        if plan.at(&target)?.key != volume.key {
            return None;
        }
        verify(&target, volume.key.mount).ok()?;
        address(&target).ok()
    }
    pub(super) fn write(&self, table: &mut toml_edit::Table) {
        table.insert("volume_uuid", toml_edit::value(self.uuid.as_str()));
        table.insert("volume_root", toml_edit::value(self.root.as_str()));
        table.insert("volume_point", toml_edit::value(self.point.as_str()));
    }
    pub(super) fn read(table: &toml_edit::Table, uri: &str) -> io::Result<Option<Self>> {
        if !["volume_uuid", "volume_point", "volume_root"].iter().any(|key| table.contains_key(key))
        {
            return Ok(None);
        }
        let uuid = super::field(table, "volume_uuid")?;
        let root = super::field(table, "volume_root")?;
        let point = super::field(table, "volume_point")?;
        if uuid.is_empty()
            || uuid.len() > 256
            || uuid.chars().any(char::is_control)
            || !path(uri)?.starts_with(path(&point)?)
            || !path(&root)?.is_absolute()
        {
            return Err(invalid("invalid volume binding"));
        }
        Ok(Some(Self { uuid, root, point }))
    }
}
