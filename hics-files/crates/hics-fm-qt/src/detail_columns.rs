//! Only visible optional cells own a request. Never run NSS on the GUI thread.
use super::*;
use hics_fm_meta::columns::{PropertyId, Provider, Value};

struct Unix;
impl Provider for Unix {
    fn numeric(&self, id: &str) -> Option<bool> {
        match id {
            "uid" | "gid" | "inode" | "links" => Some(true),
            "mode" => Some(false),
            _ => None,
        }
    }
    fn read(&self, id: &str, file: &std::fs::File) -> Option<Value> {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata().ok()?;
        Some(match id {
            "uid" => Value::Number(meta.uid().into()),
            "gid" => Value::Number(meta.gid().into()),
            "inode" => Value::Number(meta.ino()),
            "links" => Value::Number(meta.nlink()),
            "mode" => Value::Text(format!("{:04o}", meta.mode() & 0o7777)),
            _ => return None,
        })
    }
}

pub(crate) fn column_class(id: &str) -> Option<bool> {
    PropertyId::resolve(id, &Unix).map(|property| property.numeric())
}

#[derive(Default)]
pub struct DetailColumnsRust {
    pub(super) property_value: QString,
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
    pub fn load_details(
        mut self: Pin<&mut Self>,
        uri: &QString,
        owner: bool,
        link: bool,
        property: &QString,
    ) {
        self.rust().cancellation.cancel();
        self.as_mut().set_owner(QString::default());
        self.as_mut().set_link_target(QString::default());
        self.as_mut().set_property_value(QString::default());
        let property = property.to_string();
        if !owner && !link && property.is_empty() {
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
                fetch(&uri, owner, link, &property)
            })
            .await
            .ok()
            .flatten();
            let _ = qt.queue(move |mut cell| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                let (name, target, value) =
                    pair.unwrap_or_else(|| ("—".into(), "—".into(), "—".into()));
                cell.as_mut().set_property_value(QString::from(&value));
                cell.as_mut().set_owner(QString::from(&name));
                cell.as_mut().set_link_target(QString::from(&target));
            });
        });
    }
}

fn fetch(text: &str, owner: bool, link: bool, id: &str) -> Option<(String, String, String)> {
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
    let value = PropertyId::resolve(id, &Unix)
        .and_then(|property| property.read(path))
        .map(|v| v.format())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "—".into());
    let after = std::fs::symlink_metadata(path).ok()?;
    (before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.uid() == after.uid()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec())
    .then_some((name, target, value))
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
        let (owner, target, _) = fetch(uri.as_str(), true, true, "").ok_or("details missing")?;
        assert!(!owner.is_empty(), "owner must resolve to a name or numeric uid");
        assert_eq!(target, "../missing", "relative link target must not be resolved");
        assert_eq!(fetch(uri.as_str(), false, true, ""), Some((String::new(), target, "—".into())));
        Ok(())
    }
}
