//! Advisory review of the portal's save names. The client owns the eventual write.
use super::*;

async fn collisions(parent: Uri, names: Vec<String>, ctx: OpContext) -> Option<String> {
    let mut existing = Vec::new();
    for name in names {
        let target = parent.join(name.as_bytes()).ok()?;
        match LocalBackend
            .stat(&target, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, ctx.child())
            .await
        {
            Err(VfsError::NotFound { .. }) => {},
            Ok(stat) if stat.kind == EntryKind::File => {
                let changed = stat.ctime?;
                // Decimal strings avoid JS precision loss when checking consent again.
                existing.push(serde_json::json!({
                    "name": name, "device": stat.dev, "inode": stat.ino?.to_string(),
                    "mount": stat.mnt_id.map(|n| n.to_string()),
                    "changed": [changed.sec.to_string(), changed.nsec]
                }));
            },
            _ => return None,
        }
    }
    serde_json::to_string(&existing).ok()
}

impl qobject::FolderModel {
    pub fn review_portal_targets(self: Pin<&mut Self>, serial: i32, names: &QString) -> bool {
        let Some(runtime) = crate::runtime_handle() else { return false };
        let Some(parent) = self.rust().uri.clone().filter(Uri::is_local) else { return false };
        let Ok(names) = serde_json::from_str::<Vec<String>>(&names.to_string()) else {
            return false;
        };
        if !(1..=128).contains(&names.len())
            || names.iter().any(|name| EntryName::new(name.as_bytes().to_vec()).is_err())
        {
            return false;
        }
        let generation = self.rust().generation;
        let mut ctx = OpContext::new(DirGeneration(generation));
        ctx.cancellation = self.rust().cancellation.child_token();
        ctx.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = crate::worker::recover_worker(
                "portal.targets",
                collisions(parent.clone(), names, ctx),
            )
            .await
            .ok()
            .flatten();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                let valid = model.rust().generation == generation
                    && model.rust().uri.as_ref() == Some(&parent);
                let report = result.filter(|_| valid).unwrap_or_default();
                model.as_mut().portal_targets_reviewed(serial, &QString::from(&report));
            }));
        });
        true
    }
}
