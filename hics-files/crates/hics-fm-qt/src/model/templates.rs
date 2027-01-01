//! REQ-OPS-146. A template is a frozen source, never a path supplied by QML.
use super::*;
use hics_fm_vfs::{CopyFileOptions, Follow, LocalIdentity};
use serde_json::json;

const LIMIT: usize = 4096;

#[derive(Default)]
pub(super) struct Catalog {
    serial: u64,
    cancel: CancellationToken,
    rows: BTreeMap<String, Source>,
}

#[derive(Clone)]
pub(super) struct Source {
    file: Uri,
    identity: LocalIdentity,
    parent: Uri,
    destination: LocalIdentity,
}

type Choices = (String, BTreeMap<String, Source>);

impl Catalog {
    fn begin(&mut self, token: CancellationToken) -> Option<u64> {
        self.cancel.cancel();
        self.rows.clear();
        self.serial = self.serial.checked_add(1)?;
        self.cancel = token;
        Some(self.serial)
    }

    fn accepts(&self, serial: u64) -> bool {
        self.serial == serial && !self.cancel.is_cancelled()
    }

    fn dismiss(&mut self, serial: u64) -> bool {
        if !self.accepts(serial) {
            return false;
        }
        self.cancel.cancel();
        self.rows.clear();
        true
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Source {
    pub(super) async fn create(
        self,
        target: Uri,
        context: OpContext,
    ) -> Result<hics_fm_ops::Receipt, hics_fm_ops::OperationError> {
        context.check()?;
        // Never propagate the template's executable bits, owner, ACL or capabilities.
        let mut options = CopyFileOptions::private_data();
        options.expected_source = Some(self.identity);
        options.expected_target_parent = Some(self.destination);
        crate::operations::engine()
            .await?
            .execute(
                hics_fm_ops::Mutation::CopyFile { source: self.file, target, options },
                context,
            )
            .await
    }
}

impl qobject::FolderModel {
    pub fn cancel_templates(mut self: Pin<&mut Self>, request: &QString) {
        let Ok(serial) = request.to_string().parse::<u64>() else { return };
        if self.as_mut().rust_mut().templates.dismiss(serial) {
            self.set_template_choices(QString::from(r#"{"state":"cancelled"}"#));
        }
    }

    pub fn load_templates(mut self: Pin<&mut Self>) -> QString {
        let mut context = OpContext::new(DirGeneration(self.rust().generation));
        context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        let Some(serial) = self.as_mut().rust_mut().templates.begin(context.cancellation.clone())
        else {
            self.set_template_choices(QString::from(r#"{"state":"error"}"#));
            return QString::default();
        };
        let (Some(runtime), Some(parent)) =
            (crate::runtime_handle(), self.rust().uri.clone().filter(Uri::is_local))
        else {
            self.set_template_choices(QString::from(r#"{"state":"error"}"#));
            return QString::default();
        };
        let qt = self.qt_thread();
        self.as_mut().set_template_choices(QString::default());
        runtime.spawn(async move {
            let result = crate::worker::recover_worker(
                "templates",
                collect_templates(parent, serial, context),
            )
            .await
            .unwrap_or_else(|()| Err(VfsError::Worker("templates".into())));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !model.rust().templates.accepts(serial) {
                    return;
                }
                let (json, rows) = match result {
                    Ok(value) => value,
                    Err(VfsError::NotFound { .. }) => {
                        (json!({"state":"missing"}).to_string(), BTreeMap::new())
                    },
                    Err(error) => {
                        tracing::warn!(target:"hics_files", component="templates", kind=?std::mem::discriminant(&error), "Template listing failed");
                        (json!({"state":"error"}).to_string(), BTreeMap::new())
                    }
                };
                model.as_mut().rust_mut().templates.rows = rows;
                model.set_template_choices(QString::from(json.as_str()));
            }));
        });
        // QML numbers cannot represent an arbitrary u64 request id.
        QString::from(serial.to_string().as_str())
    }

    pub fn create_from_template(mut self: Pin<&mut Self>, key: &QString, name: &QString) {
        if self.rust().busy || self.rust().creating_directory {
            return;
        }
        let Some(source) = self
            .rust()
            .templates
            .rows
            .get(&key.to_string())
            .filter(|s| Some(&s.parent) == self.rust().uri.as_ref())
            .cloned()
        else {
            self.set_creation_error(message(codes::SOURCE_CHANGED, &[]));
            return;
        };
        let Ok(name) = EntryName::new(name.to_string().into_bytes()) else {
            self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
            return;
        };
        self.as_mut().rust_mut().rename_target = None;
        self.start_namespace_change(
            name,
            None,
            true,
            Some(clipboard_document::Input::Template(source)),
        );
    }
}

fn template_directory(home: &[u8], body: &[u8]) -> Option<Uri> {
    let home_uri = crate::view_store::path_uri(home)?;
    let mut path = home.to_vec();
    if !path.ends_with(b"/") {
        path.push(b'/');
    }
    path.extend_from_slice(b"Templates");
    for line in body.split(|byte| *byte == b'\n') {
        let mut pair = line.splitn(2, |byte| *byte == b'=');
        let (Some(key), Some(value)) = (pair.next(), pair.next()) else { continue };
        if key.trim_ascii() == b"XDG_TEMPLATES_DIR" {
            path = crate::view_store::user_dir_value(value, Some(home))?;
        }
    }
    let folder = crate::view_store::path_uri(&path)?;
    // xdg-user-dirs maps a disabled special directory to HOME.
    (folder != home_uri).then(|| Uri::parse(&folder).ok()).flatten()
}

fn directory() -> Result<Option<Uri>, VfsError> {
    let profile = crate::qt_profile::current()
        .ok_or_else(|| VfsError::InvalidInput("missing XDG profile".into()))?;
    let home = crate::view_store::home_bytes()
        .ok_or_else(|| VfsError::InvalidInput("missing home".into()))?;
    let config = profile.search.config_root().join("user-dirs.dirs");
    let body = crate::view_store::read_bounded(&config, 64 * 1024)
        .map_err(|error| VfsError::Worker(error.to_string()))?
        .unwrap_or_default();
    Ok(template_directory(&home, &body))
}

async fn collect_templates(
    parent: Uri,
    serial: u64,
    context: OpContext,
) -> Result<Choices, VfsError> {
    context.check()?;
    let worker = context.child();
    let mut config = tokio::task::spawn_blocking(move || {
        worker.check()?;
        directory()
    });
    let folder = tokio::select! {
        biased;
        () = context.cancellation.cancelled() => {
            // An executing read cannot be preempted. Discard its reply without
            // starting a listing; an unstarted blocking task can still be aborted.
            config.abort();
            return Err(VfsError::Cancelled);
        },
        result = &mut config => result.map_err(|e| VfsError::worker_failure("qt.templates.config", e))??,
    };
    context.check()?;
    let Some(folder) = folder else {
        return Ok((json!({"state":"disabled"}).to_string(), BTreeMap::new()));
    };
    list_templates(&folder, &parent, serial, context).await
}

async fn list_templates(
    folder: &Uri,
    parent: &Uri,
    serial: u64,
    context: OpContext,
) -> Result<Choices, VfsError> {
    context.check()?;
    let destination = LocalBackend
        .stat(parent, Follow::Follow, StatSync::Refresh, context.child())
        .await?
        .local_identity
        .ok_or_else(|| VfsError::DestinationChanged { uri: parent.clone() })?;
    let mut options = ListOptions::default();
    options.include_hidden = false;
    options.stat_all = true;
    options.persistent_identity = true;
    options.stat_sync = StatSync::Refresh;
    let mounted = hics_fm_vfs::mounts::listing_kind(folder).await.is_some();
    context.check()?;
    let mut stream = crate::network_runtime::listing(mounted, || {
        LocalBackend.list(folder, options, context.child())
    })?;
    let result = async {
        let mut rows = Vec::new();
        let mut seen = 0;
        while let Some(batch) = stream.next().await {
            context.copy_step().await?;
            let batch = batch?;
            seen += batch.entries.len();
            if seen > LIMIT {
                return Ok((json!({"state":"limit"}).to_string(), BTreeMap::new()));
            }
            for entry in batch.entries {
                context.check()?;
                if entry.kind != EntryKind::File
                    || entry.name.is_hidden()
                    || entry.name.needs_escaped_edit()
                    || entry.name.contains_bidi_controls()
                {
                    continue;
                }
                let Some(identity) = entry.local_identity else { continue };
                let file =
                    entry.resolve_uri(folder).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                let source = Source { file, identity, parent: parent.clone(), destination };
                let Ok(name) = std::str::from_utf8(entry.name.as_bytes()) else { continue };
                rows.push((name.to_owned(), source));
            }
            if batch.complete {
                context.check()?;
                rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                let mut choices = Vec::new();
                let mut sources = BTreeMap::new();
                for (index, (name, source)) in rows.into_iter().enumerate() {
                    context.check()?;
                    let key = format!("{serial}-{index}");
                    choices.push(json!({"key":key,"name":name}));
                    sources.insert(key, source);
                }
                return Ok((json!({"state":"ready","rows":choices}).to_string(), sources));
            }
        }
        Err(VfsError::Worker("incomplete template listing".into()))
    }
    .await;
    let closed =
        stream.close().await.map_err(|e| VfsError::worker_failure("qt.templates.close", e));
    let choices = result?;
    closed?;
    context.check()?;
    Ok(choices)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancelled_template_picker_stops_stream_and_rejects_late_rows()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut catalog = Catalog::default();
        let context = OpContext::new(DirGeneration(1));
        let first = catalog.begin(context.cancellation.clone()).ok_or("missing first request")?;
        let child = context.child();
        let token = child.cancellation.clone();
        let (sender, receiver) = tokio::sync::mpsc::channel(1);
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let worker = tokio::spawn(async move {
            if entered.send(()).is_ok() {
                token.cancelled().await;
            }
            drop(sender);
        });
        let mut stream = hics_fm_vfs::DirStream::new(receiver, child, worker);
        waiting.await?;
        assert!(catalog.dismiss(first), "active picker did not own its request");
        assert!(context.cancellation.is_cancelled(), "dismiss left catalog running");
        assert!(!catalog.accepts(first), "queued rows survived dismissal");
        assert!(
            matches!(stream.next().await, Some(Err(VfsError::Cancelled))),
            "dismiss did not interrupt the pending directory read"
        );
        stream.close().await?;
        let retry = OpContext::new(DirGeneration(1));
        let second = catalog.begin(retry.cancellation.clone()).ok_or("missing retry")?;
        assert!(!catalog.dismiss(first), "stale picker dismissed another request");
        assert!(!catalog.accepts(first), "old completion replaced the retry");
        assert!(catalog.accepts(second), "late close cancelled the new picker");
        assert!(!retry.cancellation.is_cancelled(), "retry token was cancelled");
        Ok(())
    }

    #[tokio::test]
    async fn template_catalog_filters_and_freezes_both_identities()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("Note.md");
        std::fs::write(&file, b"content")?;
        std::fs::write(root.path().join(".hidden"), b"hidden")?;
        std::os::unix::fs::symlink(&file, root.path().join("alias"))?;
        let parent = root.path().join("destination");
        std::fs::create_dir(&parent)?;
        let folder = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let target = Uri::from_absolute_bytes(parent.as_os_str().as_bytes())?;
        let (choices, before) =
            list_templates(&folder, &target, 7, OpContext::new(DirGeneration(1))).await?;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&choices)?["rows"],
            json!([{"key":"7-0","name":"Note.md"}]),
            "only a regular visible file is usable"
        );
        let initial = before.get("7-0").ok_or("missing source")?;
        std::fs::write(root.path().join(".replacement"), b"new")?;
        std::fs::rename(root.path().join(".replacement"), &file)?;
        std::fs::rename(&parent, root.path().join("old"))?;
        std::fs::create_dir(&parent)?;
        let (_, after) =
            list_templates(&folder, &target, 8, OpContext::new(DirGeneration(2))).await?;
        let changed = after.get("8-0").ok_or("missing replacement")?;
        assert!(
            !changed.identity.matches_observation(initial.identity),
            "replacement source reused identity"
        );
        assert!(
            !changed.destination.matches_observation(initial.destination),
            "replacement directory reused identity"
        );
        let context = OpContext::new(DirGeneration(3));
        context.cancellation.cancel();
        assert!(
            list_templates(&folder, &target, 9, context).await.is_err(),
            "cancelled catalog returned rows"
        );
        Ok(())
    }

    #[test]
    fn template_root_obeys_xdg_without_shell_or_home_fallback() {
        let root = |body: &[u8]| template_directory(b"/home/me", body).map(|uri| uri.to_string());
        assert_eq!(root(b""), Some("file:///home/me/Templates".into()), "default directory");
        assert_eq!(
            root(br#"XDG_TEMPLATES_DIR="$HOME/My Files""#),
            Some("file:///home/me/My%20Files".into()),
            "configured directory"
        );
        assert_eq!(root(br#"XDG_TEMPLATES_DIR="$HOME/""#), None, "disabled directory");
        assert_eq!(root(br#"XDG_TEMPLATES_DIR="$(pwd)""#), None, "no command substitution");
    }
}
