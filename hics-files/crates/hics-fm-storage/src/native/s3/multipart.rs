//! A retry never starts a second upload or changes the bytes of the lost part.
use super::*;
use object_store::{PutMode, PutOptions, PutPayload, multipart::MultipartStore};
use tokio::io::AsyncReadExt;

const PART: u64 = 8 * 1024 * 1024;

struct Pending {
    store: AmazonS3,
    key: Path,
    id: Option<String>,
    host: Arc<crate::admission::HostLease>,
}
impl Pending {
    async fn abort(&mut self) -> Result<()> {
        let Some(id) = &self.id else { return Ok(()) };
        self.store.abort_multipart(&self.key, id).await.map_err(|_| "cleanup")?;
        self.id = None;
        Ok(())
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let (Some(id), Ok(runtime)) = (self.id.take(), tokio::runtime::Handle::try_current()) {
            let (store, key, host) = (self.store.clone(), self.key.clone(), self.host.clone());
            runtime.spawn(async move {
                let _host = host;
                let _aborted = store.abort_multipart(&key, &id).await;
            });
        }
    }
}

pub(in crate::native) async fn upload(
    store: &AmazonS3,
    dest: &Url,
    mut file: tokio::fs::File,
    stamp: transfer::Stamp,
    retries: &mut transfer::Attempts<'_>,
    host: &Arc<crate::admission::HostLease>,
) -> Result<()> {
    let key = Path::parse(decode(parts(dest)?.1)?).map_err(|_| "invalid")?;
    let size = stamp.2;
    if size.div_ceil(PART) > 10000 {
        return Err("limit");
    }
    if size == 0 {
        if transfer::identity(&file.metadata().await.map_err(|_| "local")?) != stamp {
            return Err("changed");
        }
        store
            .put_opts(
                &key,
                PutPayload::default(),
                PutOptions { mode: PutMode::Create, ..Default::default() },
            )
            .await
            .map_err(publish_error)?;
        return Ok(());
    }
    // Only the explicit retry loop may retry an UploadPart. Otherwise the
    // SDK's retries compound with the UI budget and obscure lost replies.
    let link = retries.link;
    let endpoint = dest.clone();
    let credentials = store.credentials().clone();
    let store = tokio::task::spawn_blocking(move || {
        builder(&endpoint, link)?
            .with_credentials(credentials)
            .with_retry(object_store::RetryConfig { max_retries: 0, ..Default::default() })
            .build()
            .map_err(|_| "connection")
    })
    .await
    .map_err(|_| "connection")??;
    let id = store.create_multipart(&key).await.map_err(failure)?;
    let mut upload = Pending {
        store: store.clone(),
        key: key.clone(),
        id: Some(id.clone()),
        host: host.clone(),
    };
    let result = async {
        let mut parts = Vec::new();
        let mut done = 0;
        while done < size {
            let len = (size - done).min(PART);
            let mut bytes = vec![0; usize::try_from(len).map_err(|_| "limit")?];
            file.read_exact(&mut bytes).await.map_err(|_| "changed")?;
            // Keep the protocol part size. Only subdivide its transport buffers.
            let payload = if link.slow() {
                let mut payload = object_store::PutPayloadMut::new();
                for chunk in bytes.chunks(link.chunk(bytes.len())) {
                    payload.push(chunk.to_vec().into());
                }
                payload.freeze()
            } else {
                PutPayload::from(bytes)
            };
            loop {
                if transfer::identity(&file.metadata().await.map_err(|_| "local")?) != stamp {
                    return Err("changed");
                }
                match store.put_part(&key, &id, parts.len(), payload.clone()).await {
                    Ok(receipt) => {
                        parts.push(receipt);
                        break;
                    },
                    Err(e) => {
                        let code = failure(e);
                        if code != "connection" {
                            return Err(code);
                        }
                        retries.wait().await?;
                    },
                }
            }
            done += len;
            crate::progress::record(done, Some(size));
        }
        if transfer::identity(&file.metadata().await.map_err(|_| "local")?) != stamp {
            return Err("changed");
        }
        // The S3 connector enforces If-None-Match on completion, including
        // keys that appeared after the initial directory listing.
        store.complete_multipart(&key, &id, parts).await.map_err(publish_error)?;
        Ok(())
    }
    .await;
    match result {
        Ok(()) => {
            upload.id = None;
            let meta = store.head(&key).await.map_err(|_| "unconfirmed")?;
            if meta.size == size { Ok(()) } else { Err("unconfirmed") }
        },
        Err(code) => {
            let cleanup = upload.abort().await;
            if code != "unconfirmed" {
                cleanup?;
            }
            Err(code)
        },
    }
}
fn publish_error(e: object_store::Error) -> &'static str {
    match e {
        object_store::Error::AlreadyExists { .. } | object_store::Error::Precondition { .. } => {
            "exists"
        },
        _ => "unconfirmed",
    }
}
