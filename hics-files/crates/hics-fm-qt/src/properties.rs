//! Independent cancellable metadata controller for a properties dialog.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, display_name, cxx_name = "displayName")]
        #[qproperty(QString, requested_uri, cxx_name = "requestedUri")]
        #[qproperty(QString, name_bytes, cxx_name = "nameBytes")]
        #[qproperty(QString, error)]
        #[qproperty(bool, busy)]
        #[qproperty(QString, size)]
        #[qproperty(QString, permissions)]
        // REQ-META-118: the entries of an extended access ACL, one per line, empty when the
        // file has no ACL that grants anything beyond its mode.
        #[qproperty(QString, acl, cxx_name = "acl")]
        // REQ-META-013: the number of hard links, "1" for a file with a single name.
        #[qproperty(QString, links)]
        #[qproperty(QString, owner)]
        #[qproperty(QString, modified)]
        #[qproperty(u32, modified_nsec, cxx_name = "modifiedNsec")]
        #[qproperty(QString, created, cxx_name = "created")]
        #[qproperty(u32, created_nsec, cxx_name = "createdNsec")]
        #[qproperty(QString, changed, cxx_name = "changed")]
        #[qproperty(u32, changed_nsec, cxx_name = "changedNsec")]
        #[qproperty(QString, device, cxx_name = "device")]
        #[qproperty(QString, io_block_size, cxx_name = "ioBlockSize")]
        #[qproperty(QString, item_count, cxx_name = "itemCount")]
        #[qproperty(i32, kind)]
        type PropertiesModel = super::PropertiesModelRust;
        #[qinvokable]
        fn inspect(self: Pin<&mut PropertiesModel>, uri: &QString, name: &QString);
        #[qinvokable]
        fn cancel(self: Pin<&mut PropertiesModel>);
    }
    impl cxx_qt::Threading for PropertiesModel {}
}
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{EntryKind, Follow, OpContext, StatSync, VfsBackend};
use std::{
    pin::Pin,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct PropertiesModelRust {
    display_name: QString,
    requested_uri: QString,
    name_bytes: QString,
    error: QString,
    busy: bool,
    size: QString,
    permissions: QString,
    acl: QString,
    links: QString,
    owner: QString,
    modified: QString,
    modified_nsec: u32,
    created: QString,
    created_nsec: u32,
    changed: QString,
    changed_nsec: u32,
    device: QString,
    io_block_size: QString,
    item_count: QString,
    kind: i32,
    generation: u64,
    cancellation: CancellationToken,
}
impl Drop for PropertiesModelRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
impl qobject::PropertiesModel {
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
        self.as_mut().set_busy(false);
    }

    pub fn inspect(mut self: Pin<&mut Self>, uri: &QString, name: &QString) {
        self.as_mut().cancel();
        self.as_mut().set_display_name(name.clone());
        self.as_mut().set_requested_uri(uri.clone());
        self.as_mut().set_name_bytes(QString::default());
        self.as_mut().set_error(QString::default());
        self.as_mut().set_size(QString::default());
        self.as_mut().set_permissions(QString::default());
        self.as_mut().set_acl(QString::default());
        self.as_mut().set_links(QString::default());
        self.as_mut().set_owner(QString::default());
        self.as_mut().set_modified(QString::default());
        self.as_mut().set_modified_nsec(0);
        self.as_mut().set_created(QString::default());
        self.as_mut().set_created_nsec(0);
        self.as_mut().set_changed(QString::default());
        self.as_mut().set_changed_nsec(0);
        self.as_mut().set_device(QString::default());
        self.as_mut().set_io_block_size(QString::default());
        self.as_mut().set_item_count(QString::default());
        self.as_mut().set_kind(0);
        let parsed = match Uri::parse(&uri.to_string()) {
            Ok(uri) => uri,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return;
            },
        };
        let bytes = parsed.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
        let hex = bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ");
        self.as_mut().set_name_bytes(QString::from(&hex));
        if let Ok(name) = hics_fm_core::EntryName::new(bytes.to_vec()) {
            self.as_mut().set_display_name(QString::from(name.display_one_line().as_ref()));
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_error(QString::from("Runtime not initialized"));
            return;
        };
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(QString::from("Metadata generation exhausted"));
            return;
        };
        let mut context = OpContext::new(DirGeneration(generation));
        context.deadline = Some(Instant::now() + Duration::from_secs(10));
        self.as_mut().rust_mut().generation = generation;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let cancellation = context.cancellation.clone();
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result =
                LocalBackend.stat(&parsed, Follow::NoFollow, StatSync::Refresh, context).await;
            // REQ-META-028: the link count bounds only the number of *subdirectories*, so a
            // directory shown as "2+" was never reporting its items. The exact count is
            // read here, in the async part, and replaces the bound below.
            let exact_entries = match &result {
                Ok(meta) if meta.kind == hics_fm_vfs::EntryKind::Directory => {
                    let mut count_context = OpContext::new(DirGeneration(generation));
                    count_context.deadline = Some(Instant::now() + Duration::from_secs(10));
                    LocalBackend.count_entries(&parsed, count_context).await.ok()
                },
                _ => None,
            };
            // REQ-META-006/007: NSS may be served by a remote directory (sssd, LDAP,
            // winbind) and take seconds to answer. The two lookups therefore run here, on
            // the async worker, so a stalled name service delays one row of the dialog
            // instead of freezing the interface that is waiting for it.
            let owner = match &result {
                Ok(meta) => match (meta.uid, meta.gid) {
                    (Some(uid), Some(gid)) => {
                        let user = hics_fm_core::Owner::resolve(uid, lookup_user);
                        let group = hics_fm_core::Owner::resolve(gid, lookup_group);
                        hics_fm_core::Owner::pair(&user, &group)
                    },
                    _ => String::new(),
                },
                Err(_) => String::new(),
            };
            let acl = match &result {
                Ok(meta) if meta.kind == hics_fm_vfs::EntryKind::Symlink => {
                    // A link has no ACL of its own to read: the kernel refuses to open it
                    // without following, and following would answer for the target.
                    None
                },
                Ok(_) => {
                    let mut acl_context = OpContext::new(DirGeneration(generation));
                    acl_context.deadline = Some(Instant::now() + Duration::from_secs(5));
                    LocalBackend
                        .access_acl(&parsed, acl_context)
                        .await
                        .ok()
                        .filter(|acl| acl.extended)
                },
                Err(_) => None,
            };
            let _ = qt.queue(move |mut model| {
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                match result {
                    Ok(meta) => {
                        model.as_mut().set_size(QString::from(
                            &meta.size.map(|n| n.to_string()).unwrap_or_default(),
                        ));
                        // REQ-META-005: the symbolic form is what people read; the octal
                        // stays available in the same string so a tooltip needs no second
                        // lookup.
                        // REQ-META-118: the `+` a shell would show. A mode-only file gains
                        // no marker, and an ACL that only repeats the mode is not extended.
                        model.as_mut().set_permissions(QString::from(&meta.mode.map_or_else(
                            String::new,
                            |n| {
                                format!(
                                    "{} ({})",
                                    hics_fm_core::symbolic_mode_with_acl(
                                        n,
                                        acl.as_ref().is_some_and(|acl| acl.extended)
                                    ),
                                    hics_fm_core::octal_mode(n)
                                )
                            },
                        )));
                        model.as_mut().set_acl(QString::from(
                            &acl.map(|acl| acl_text(&acl, lookup_acl_id)).unwrap_or_default(),
                        ));
                        // REQ-META-013: the number of names the inode has. Shown for every
                        // kind because a directory's two is also a fact worth having.
                        model.as_mut().set_links(QString::from(
                            &meta.nlink.map_or_else(String::new, |n| n.to_string()),
                        ));
                        // REQ-META-006/007: a name when NSS knows it, the number otherwise.
                        model.as_mut().set_owner(QString::from(&owner));
                        model.as_mut().set_modified(QString::from(
                            &meta.mtime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_modified_nsec(meta.mtime.map_or(0, |time| time.nsec));
                        // An absent creation time stays absent so the row can be hidden:
                        // a dash would suggest we looked and found nothing, when the
                        // filesystem simply cannot answer (REQ-META-011).
                        model.as_mut().set_created(QString::from(
                            &hics_fm_core::optional_time(meta.btime.map(|time| time.sec))
                                .unwrap_or_default(),
                        ));
                        model.as_mut().set_created_nsec(meta.btime.map_or(0, |time| time.nsec));
                        model.as_mut().set_changed(QString::from(
                            &meta.ctime.map(|time| time.sec.to_string()).unwrap_or_default(),
                        ));
                        model.as_mut().set_changed_nsec(meta.ctime.map_or(0, |time| time.nsec));
                        // REQ-META-015: only a device node has a device number; for an
                        // ordinary file the row is empty and therefore hidden.
                        model.as_mut().set_device(QString::from(
                            &hics_fm_core::device_number(
                                match meta.kind {
                                    hics_fm_vfs::EntryKind::Special => {
                                        hics_fm_core::EntryType::Special
                                    },
                                    hics_fm_vfs::EntryKind::Directory => {
                                        hics_fm_core::EntryType::Directory
                                    },
                                    hics_fm_vfs::EntryKind::Symlink => {
                                        hics_fm_core::EntryType::Symlink
                                    },
                                    hics_fm_vfs::EntryKind::File => hics_fm_core::EntryType::File,
                                    _ => hics_fm_core::EntryType::Unknown,
                                },
                                meta.rdev,
                            )
                            .unwrap_or_default(),
                        ));
                        // REQ-META-028: a directory reports its link count as a lower
                        // bound immediately; the exact count arrives below, when it does.
                        model.as_mut().set_item_count(QString::from(&match exact_entries {
                            Some(count) => count.to_string(),
                            None => hics_fm_core::EntryCount::from_nlink(meta.nlink.unwrap_or(0))
                                .map(|count| count.display())
                                .unwrap_or_default(),
                        }));
                        // REQ-META-016: the filesystem's preferred I/O size.
                        model.as_mut().set_io_block_size(QString::from(
                            &hics_fm_core::block_size_text(meta.blksize).unwrap_or_default(),
                        ));
                        model.as_mut().set_kind(match meta.kind {
                            EntryKind::Directory => 1,
                            EntryKind::File => 2,
                            EntryKind::Symlink => 3,
                            EntryKind::Special => 4,
                            _ => 0,
                        });
                    },
                    Err(error) => model.as_mut().set_error(QString::from(&error.to_string())),
                }
                model.set_busy(false);
            });
        });
    }
}

/// The ACL entries as one line each, the way `getfacl` writes them.
///
/// The dialog shows this text verbatim: it is what a person compares against
/// `getfacl` output in a terminal, so it is not translated and keeps the `user:`/`group:`
/// keywords (REQ-META-118). The permissions are the entry's own, before the mask; the
/// kernel applies the mask, so a reader who needs the effective grant sees it in the
/// `mask::` line right below.
fn acl_text(
    acl: &hics_fm_vfs::AclSnapshot,
    lookup: impl Fn(bool, u32) -> Option<String>,
) -> String {
    let permission = |bits: u16| {
        [
            if bits & 0o4 != 0 { 'r' } else { '-' },
            if bits & 0o2 != 0 { 'w' } else { '-' },
            if bits & 0o1 != 0 { 'x' } else { '-' },
        ]
        .into_iter()
        .collect::<String>()
    };
    acl.entries
        .iter()
        .map(|entry| {
            let (kind, id) = match entry.tag {
                0x01 => ("user", String::new()),
                0x02 => ("user", acl_id(entry.id, false, &lookup)),
                0x04 => ("group", String::new()),
                0x08 => ("group", acl_id(entry.id, true, &lookup)),
                0x10 => ("mask", String::new()),
                _ => ("other", String::new()),
            };
            if id.is_empty() {
                format!("{kind}::{}", permission(entry.permissions))
            } else {
                format!("{kind}:{id}:{}", permission(entry.permissions))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One named ACL entry's identity: the name when NSS knows it, the number otherwise.
///
/// A named entry is the reason a file shows `+` at all, so it has to be readable: a person
/// comparing this with `getfacl` in a terminal sees the same `user:nobody:` spelling, and a
/// deleted user still shows as a number rather than as nothing (REQ-META-006/007/118).
fn acl_id(id: Option<u32>, group: bool, lookup: &impl Fn(bool, u32) -> Option<String>) -> String {
    match id {
        Some(id) => lookup(group, id).unwrap_or_else(|| id.to_string()),
        None => String::new(),
    }
}

/// Resolve an ACL entry's id through the same name service the owner row uses.
fn lookup_acl_id(group: bool, id: u32) -> Option<String> {
    if group { lookup_group(id) } else { lookup_user(id) }
}

/// Resolve a uid to a name, or `None` when the system does not know it.
///
/// The name comes from the same lookup the shell uses, so a machine with a
/// directory-backed user database shows the same names here as `ls -l` does. A miss is not
/// an error: [`hics_fm_core::Owner::resolve`] falls back to the number, which is still
/// actionable.
fn lookup_user(uid: u32) -> Option<String> {
    lookup_field("passwd", uid)
}

/// Resolve a gid to a name, or `None` when the system does not know it.
fn lookup_group(gid: u32) -> Option<String> {
    lookup_field("group", gid)
}

/// The first field of `getent <database> <id>`.
fn lookup_field(database: &str, id: u32) -> Option<String> {
    let output = std::process::Command::new("getent")
        .args([database, &id.to_string()])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    String::from_utf8(output.stdout)
        .ok()
        .and_then(|line| line.split(':').next().map(str::to_owned))
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod count_wiring_tests {

    /// A directory has subdirectories that raise its link count, and the row is shown for
    /// directories only — the model must produce a value that ends in `+` for one.
    #[test]
    fn a_directory_reports_a_count_from_its_link_count() -> Result<(), std::io::Error> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("sub-a"))?;
        std::fs::create_dir(root.path().join("sub-b"))?;
        std::fs::write(root.path().join("file.txt"), b"x")?;
        let nlink = u32::try_from(std::fs::metadata(root.path())?.nlink())
            .map_err(|_| std::io::Error::other("link count does not fit"))?;
        let count = hics_fm_core::EntryCount::from_nlink(nlink)
            .ok_or_else(|| std::io::Error::other("a directory reports a link count"))?;
        // Two subdirectories: nlink is 4, and the bound is shown with a plus because the
        // file does not contribute a link and the real total is three.
        assert_eq!(count.lower(), 2);
        assert_eq!(count.display(), "2+");
        Ok(())
    }
}
