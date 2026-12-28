//! Admission for operations with more than one filesystem input.
//! Check mount records before lookup. A missing leaf can be created on its
//! existing ancestor, but an intermediate symlink cannot establish locality.
use crate::{listing_volume, namespace, trash};
use hics_fm_core::Uri;
use hics_fm_vfs::mounts::{MountPlan, cached_plan};
use std::{
    ffi::OsStr,
    io,
    os::unix::ffi::OsStrExt,
    path::{Component, Path},
};

fn local(fs: &[u8]) -> bool {
    !listing_volume::network(fs)
}
fn path(uri: &Uri) -> &Path {
    Path::new(OsStr::from_bytes(uri.local_bytes()))
}

fn check(plan: &MountPlan, p: &Path, tree: bool) -> bool {
    if !p.is_absolute()
        || p.components().any(|v| v == Component::ParentDir)
        || !plan.permits_path(p, tree, local)
    {
        return false;
    }
    match namespace::local_entry(p.as_os_str().as_bytes(), libc::O_PATH) {
        Ok(Some(pin)) => !super::remote(&pin),
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        _ => false,
    }
}
pub(super) fn entry(uri: &Uri, profile: Option<(&Path, &Path)>) -> bool {
    let Ok(plan) = cached_plan() else { return false };
    check(&plan, path(uri), false)
        && profile.is_none_or(|(cache, config)| {
            check(&plan, &cache.join("hics-fm"), true)
                && check(&plan, &config.join("hics-fm/tags.toml"), false)
        })
}
fn root(plan: &MountPlan, p: &Path) -> bool {
    check(plan, p, true)
        && ["files", "info", "directorysizes"].iter().all(|name| check(plan, &p.join(name), false))
}
pub(super) fn deposit(uri: &Uri) -> bool {
    let (Ok(plan), Some(home)) = (cached_plan(), trash::home_trash()) else { return false };
    let p = path(uri);
    let Some(parent) = p.parent() else { return false };
    // rename/unlink concern the directory entry, not a symlink target.
    if !plan.permits_path(p, false, local) || !check(&plan, parent, false) || !root(&plan, &home) {
        return false;
    }
    let (Some(source), Some(dest)) = (plan.at(parent), plan.at(&home)) else { return false };
    if source.key == dest.key {
        return true;
    }
    let uid = trash::current_uid();
    root(&plan, &source.point.join(".Trash").join(uid.to_string()))
        && root(&plan, &source.point.join(format!(".Trash-{uid}")))
}
pub(super) fn panel(home_only: bool) -> bool {
    let Ok(plan) = cached_plan() else { return false };
    if !home_only && !plan.permits_path(Path::new("/"), true, local) {
        return false;
    }
    trash::home_trash().is_some_and(|p| root(&plan, &p))
}
pub(super) fn original(p: &Path) -> bool {
    cached_plan().is_ok_and(|plan| check(&plan, p, false))
}

pub(super) fn annotation(uri: &Uri, cache: &Path) -> bool {
    uri.try_local_bytes().is_some()
        && cached_plan()
            .is_ok_and(|plan| check(&plan, path(uri), false) && check(&plan, cache, true))
}
