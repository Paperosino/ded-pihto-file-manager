//! D01. The editor passes the confirmed bytes, never a provider or a pathname.
use super::*;
use hics_fm_ops::{OperationError, Receipt};
use hics_fm_vfs::{CopyFileOptions, Follow, StatSync};
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

const LIMIT: usize = 32 * 1024 * 1024;

pub(super) enum Input {
    Template(templates::Source),
    Clipboard(Vec<u8>),
    Image(image_action::Job),
}

impl qobject::FolderModel {
    pub fn create_clipboard_document(
        mut self: Pin<&mut Self>,
        name: &QString,
        data: &cxx_qt_lib::QByteArray,
    ) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        let Ok(name) = EntryName::new(name.to_string().into_bytes()) else {
            self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
            return;
        };
        let bytes = data.as_slice();
        if bytes.is_empty()
            || bytes.len() > LIMIT
            || !self.rust().uri.as_ref().is_some_and(Uri::is_local)
        {
            self.set_creation_error(message(codes::SOURCE_CHANGED, &[]));
            return;
        }
        self.as_mut().rust_mut().rename_target = None;
        self.start_namespace_change(name, None, true, Some(Input::Clipboard(bytes.to_vec())));
    }
}

fn stage(bytes: Vec<u8>) -> std::io::Result<(tempfile::NamedTempFile, Uri, u64, u64)> {
    use std::io::{Error, Write};
    let root = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Error::other("missing runtime directory"))?;
    let dir = root.symlink_metadata()?;
    if !dir.is_dir() || dir.mode() & 0o077 != 0 || dir.uid() != nix::unistd::geteuid().as_raw() {
        return Err(Error::other("private runtime directory required"));
    }
    let mut file = tempfile::Builder::new().prefix("dpfm-document-").tempfile_in(root)?;
    file.write_all(&bytes)?;
    let meta = file.as_file().metadata()?;
    let path = crate::view_store::path_uri(file.path().as_os_str().as_bytes())
        .ok_or_else(|| Error::other("bad runtime path"))?;
    let uri = Uri::parse(&path).map_err(|_| Error::other("bad runtime URI"))?;
    Ok((file, uri, meta.dev(), meta.ino()))
}

impl Input {
    pub(super) async fn create(
        self,
        target: Uri,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        enum Document {
            Image(image_action::Job),
            Bytes(Vec<u8>),
        }
        let document = match self {
            Self::Template(t) => return t.create(target, context).await,
            Self::Image(job) => Document::Image(job),
            Self::Clipboard(bytes) => Document::Bytes(bytes),
        };
        context.check()?;
        let parent = crate::operations::destination_parent(&target)?;
        let backend = hics_fm_backend_local::LocalBackend;
        let destination = backend
            .stat(&parent, Follow::Follow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .ok_or_else(|| VfsError::DestinationChanged { uri: parent })?;
        let bytes = match document {
            Document::Image(job) => job.render(&context).await?,
            Document::Bytes(bytes) => bytes,
        };
        context.check()?;
        let (file, source, dev, ino) = tokio::task::spawn_blocking(move || stage(bytes))
            .await
            .map_err(|_| OperationError::Worker("document staging".into()))?
            .map_err(|source| VfsError::Io { source, uri: Some(target.clone()) })?;
        let identity = backend
            .stat(&source, Follow::Follow, StatSync::Refresh, context.child())
            .await?
            .local_identity
            .filter(|id| {
                id.inode == ino
                    && id.device_major == libc::major(dev)
                    && id.device_minor == libc::minor(dev)
            })
            .ok_or_else(|| VfsError::SourceChanged { uri: source.clone() })?;
        let mut options = CopyFileOptions::private_data();
        options.expected_source = Some(identity);
        options.expected_target_parent = Some(destination);
        options.strict_durability = true;
        let result = crate::operations::engine()
            .await?
            .execute(hics_fm_ops::Mutation::CopyFile { source, target, options }, context)
            .await;
        drop(file);
        result
    }
}
