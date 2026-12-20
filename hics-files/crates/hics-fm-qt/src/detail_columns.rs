//! Only visible optional cells own a request. Never run NSS on the GUI thread.
use super::*;

#[derive(Default)]
pub struct DetailColumnsRust {
    pub(super) owner: QString,
    pub(super) link_target: QString,
    cancellation: CancellationToken,
}

impl Drop for DetailColumnsRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

impl qobject::DetailColumns {
    pub fn load_details(mut self: Pin<&mut Self>, uri: &QString, owner: bool, link: bool) {
        self.rust().cancellation.cancel();
        self.as_mut().set_owner(QString::default());
        self.as_mut().set_link_target(QString::default());
        if !owner && !link {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let token = CancellationToken::new();
        self.as_mut().rust_mut().cancellation = token.clone();
        let qt = self.qt_thread();
        let uri = uri.to_string();
        runtime.spawn(async move {
            static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
            let permit = tokio::select! {
                biased;
                _=token.cancelled()=>return,
                Ok(slot)=SLOTS.acquire()=>slot,
            };
            let check = token.clone();
            let pair = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                if check.is_cancelled() {
                    return None;
                }
                fetch(&uri, owner, link)
            })
            .await
            .ok()
            .flatten();
            let _ = qt.queue(move |mut cell| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                let (name, target) = pair.unwrap_or_else(|| ("—".into(), "—".into()));
                cell.as_mut().set_owner(QString::from(&name));
                cell.as_mut().set_link_target(QString::from(&target));
            });
        });
    }
}

fn fetch(text: &str, owner: bool, link: bool) -> Option<(String, String)> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let uri = Uri::parse(text).ok()?;
    let bytes = crate::model::local_uri_bytes(&uri).ok()?;
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(bytes));
    let before = std::fs::symlink_metadata(path).ok()?;
    let target = if link && before.is_symlink() {
        let raw = std::fs::read_link(path).ok()?;
        raw.to_string_lossy().chars().map(|c| if c.is_control() { '�' } else { c }).collect()
    } else {
        "—".to_owned()
    };
    let name =
        if owner { acl_id(Some(before.uid()), false, &lookup_acl_id) } else { String::new() };
    let after = std::fs::symlink_metadata(path).ok()?;
    (before.dev() == after.dev() && before.ino() == after.ino() && before.uid() == after.uid())
        .then_some((name, target))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_is_literal_even_for_dangling_links() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("link");
        std::os::unix::fs::symlink("../missing", &path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let (owner, target) = fetch(uri.as_str(), true, true).ok_or("details missing")?;
        assert!(!owner.is_empty(), "owner must resolve to a name or numeric uid");
        assert_eq!(target, "../missing", "relative link target must not be resolved");
        assert_eq!(fetch(uri.as_str(), false, true), Some((String::new(), target)));
        Ok(())
    }
}
