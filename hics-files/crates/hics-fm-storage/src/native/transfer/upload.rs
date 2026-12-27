//! Repeat only an entire create-only PUT or the unacknowledged numbered part.
use super::*;
use reqwest::{Method, Response};

const PART: u64 = 8 * 1024 * 1024;

fn upload_root(base: &Url, capabilities: &str) -> Option<Url> {
    let (prefix, rest) = base.path().split_once("/remote.php/dav/files/")?;
    let account = rest.split('/').next()?;
    if !valid_name(&decode(account).ok()?)
        || !capabilities
            .split(',')
            .any(|s| s.trim().eq_ignore_ascii_case("nextcloud-checksum-update"))
    {
        return None;
    }
    let mut root = base.clone();
    root.set_path(&format!("{prefix}/remote.php/dav/uploads/{account}/"));
    Some(root)
}

pub(in crate::native) struct Attempts<'a> {
    pub(in crate::native) link: link::Link,
    number: usize,
    report: &'a mut (dyn FnMut(usize) + Send),
}
impl<'a> Attempts<'a> {
    pub(super) fn new(report: &'a mut (dyn FnMut(usize) + Send)) -> Self {
        Self { number: 0, report, link: link::Link::default() }
    }
    /// # Errors: returns an error when the operation fails.
    pub(in crate::native) async fn wait(&mut self) -> Result<()> {
        if self.number >= backoff::INTERACTIVE {
            return Err(crate::StorageError::Transfer);
        }
        let delay =
            backoff::delay(self.number, getrandom::u64().map_err(|_| crate::StorageError::Local)?);
        self.number += 1;
        (self.report)(self.number);
        tokio::time::sleep(delay).await;
        Ok(())
    }
}

// Arm only after the server acknowledged creation. No prefix-based sweeping.
pub(super) struct Cleanup(Option<reqwest::RequestBuilder>);
impl Cleanup {
    pub(super) fn new(request: reqwest::RequestBuilder, user: &str, password: &str) -> Self {
        Self(Some(if user.is_empty() { request } else { request.basic_auth(user, Some(password)) }))
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn finish<T>(mut self, result: Result<T>) -> Result<T> {
        if let Some(req) = self.0.take() {
            if result.is_err() {
                remove(req).await?;
            }
        }
        result
    }
}
async fn remove(req: reqwest::RequestBuilder) -> Result<()> {
    let reply = req
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| crate::StorageError::Cleanup)?;
    match reply.status().as_u16() {
        200 | 204 | 404 => Ok(()),
        _ => Err(crate::StorageError::Cleanup),
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        if let (Some(req), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current()) {
            runtime.spawn(async move {
                if remove(req).await.is_err() {
                    tracing::warn!(target: "hics_files", component = "upload", "DAV upload cleanup not confirmed");
                }
            });
        }
    }
}
fn transient(result: &Result<Response>) -> bool {
    match result {
        Err(crate::StorageError::Timeout | crate::StorageError::Connection) => true,
        Ok(r) => matches!(r.status().as_u16(), 408 | 502 | 503 | 504),
        _ => false,
    }
}

fn validator(response: &Response) -> Option<String> {
    response.headers().get("etag").and_then(|v| v.to_str().ok()).and_then(strong_tag)
}

// A 412 on replay is ambiguous. Publish only a fully matching body, guarded by
// the strong version of that exact response. Never adopt a partial object.
async fn recover_put(
    client: &Client,
    user: &str,
    password: &str,
    tmp: &Url,
    src: &mut tokio::fs::File,
    size: u64,
) -> Result<Option<String>> {
    use tokio::io::AsyncSeekExt;
    let mut reply =
        send(client.get(tmp.clone()).header("Accept-Encoding", "identity"), user, password).await?;
    let tag = validator(&reply).ok_or(crate::StorageError::Unconfirmed)?;
    if reply.status().as_u16() != 200 {
        return Err(crate::StorageError::Unconfirmed);
    }
    src.rewind().await.map_err(|_| crate::StorageError::Local)?;
    let mut left = size;
    let mut local = vec![0; CHUNK];
    while let Some(data) = reply.chunk().await.map_err(|_| crate::StorageError::Connection)? {
        left = left.checked_sub(data.len() as u64).ok_or(crate::StorageError::Changed)?;
        for part in data.chunks(CHUNK) {
            let block = local.get_mut(..part.len()).ok_or(crate::StorageError::Limit)?;
            src.read_exact(block).await.map_err(|_| crate::StorageError::Local)?;
            if block != part {
                return Err(crate::StorageError::Changed);
            }
        }
    }
    if left != 0 {
        return Err(crate::StorageError::Changed);
    }
    Ok(Some(tag))
}

pub(super) fn body(
    reader: impl AsyncRead + Send + 'static,
    size: u64,
    link: link::Link,
) -> reqwest::Body {
    use futures::TryStreamExt;
    let meter = crate::progress::Meter::current();
    let mut done = 0;
    let stream = tokio_util::io::ReaderStream::with_capacity(reader, link.chunk(256 * 1024))
        .inspect_ok(move |bytes| {
            done += bytes.len() as u64;
            if let Some(meter) = &meter {
                meter.record(done, Some(size));
            }
        });
    reqwest::Body::wrap_stream(stream)
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn stage_file(
    client: &Client,
    user: &str,
    password: &str,
    tmp: &Url,
    src: &mut tokio::fs::File,
    stamp: Stamp,
    retries: &mut Attempts<'_>,
) -> Result<Option<String>> {
    let size = stamp.2;
    let base = tmp.join(".").map_err(|_| crate::StorageError::Invalid)?;
    let options = send(client.request(Method::OPTIONS, base.clone()), user, password).await?;
    let dav = options
        .headers()
        .get_all("dav")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(",");
    if options.status().is_success() && size > PART {
        if let Some(root) = upload_root(&base, &dav) {
            match send(client.request(Method::OPTIONS, root.clone()), user, password).await {
                Ok(check) if check.status().is_success() && check.headers().contains_key("dav") => {
                    return chunks(client, user, password, (&root, tmp), src, stamp, retries)
                        .await
                        .map(|reply| validator(&reply));
                },
                Ok(_) | Err(crate::StorageError::MissingFolder) => {},
                Err(e) => return Err(e),
            }
        }
    }
    loop {
        // Separate file cursor: an interrupted HTTP body can still have a read in flight.
        let source =
            src.try_clone().await.map_err(|_| crate::StorageError::Local)?.into_std().await;
        let reader =
            tokio::task::spawn_blocking(move || hics_fm_vfs::resolution::read_pin(&source))
                .await
                .map_err(|_| crate::StorageError::Local)?
                .map_err(|_| crate::StorageError::Local)?;
        let reader = tokio::fs::File::from_std(reader);
        if identity(&reader.metadata().await.map_err(|_| crate::StorageError::Local)?) != stamp {
            return Err(crate::StorageError::Changed);
        }
        let stream = body(reader.take(size), size, retries.link);
        let mut request = client.put(tmp.clone()).header("If-None-Match", "*");
        if !options.status().is_success() || dav.is_empty() || size == 0 {
            request = request.header("Content-Length", size);
        }
        let result = send(request.body(stream), user, password).await;
        if !transient(&result) {
            let reply = result?;
            if retries.number > 0 && reply.status().as_u16() == 412 {
                return recover_put(client, user, password, tmp, src, size).await;
            }
            let tag = validator(&reply);
            created(reply)?;
            return Ok(tag);
        }
        retries.wait().await?;
    }
}

async fn chunks(
    client: &Client,
    user: &str,
    password: &str,
    paths: (&Url, &Url),
    src: &mut tokio::fs::File,
    stamp: Stamp,
    retries: &mut Attempts<'_>,
) -> Result<Response> {
    let (root, tmp) = paths;
    let size = stamp.2;
    if size.div_ceil(PART) > 10000 {
        return Err(crate::StorageError::Limit);
    }
    let mut id = [0u8; 16];
    getrandom::fill(&mut id).map_err(|_| crate::StorageError::Local)?;
    let session = target(root, &format!("hics-{:032x}", u128::from_le_bytes(id)))?;
    let request = |method: &'static [u8], url: Url| -> Result<reqwest::RequestBuilder> {
        Ok(client
            .request(Method::from_bytes(method).map_err(|_| crate::StorageError::Invalid)?, url)
            .header("Destination", tmp.as_str())
            .header("OC-Total-Length", size)
            .header("Overwrite", "F"))
    };
    created(
        send(request(b"MKCOL", session.clone())?.header("If-None-Match", "*"), user, password)
            .await?,
    )?;
    let guard = Cleanup::new(client.delete(session.clone()), user, password);
    let result = async {
        let mut left = size;
        for i in 1..=size.div_ceil(PART) {
            let len = left.min(PART);
            let mut buf = vec![0; usize::try_from(len).map_err(|_| crate::StorageError::Limit)?];
            src.read_exact(&mut buf).await.map_err(|_| crate::StorageError::Changed)?;
            let part = target(&session, &format!("{i:05}"))?;
            let payload = request(b"PUT", part)?.body(buf);
            let mut replay = false;
            loop {
                if identity(&src.metadata().await.map_err(|_| crate::StorageError::Local)?) != stamp
                {
                    return Err(crate::StorageError::Changed);
                }
                let mut put = payload.try_clone().ok_or(crate::StorageError::Local)?;
                if !replay {
                    put = put.header("If-None-Match", "*");
                }
                let response = send(put, user, password).await;
                if transient(&response) {
                    retries.wait().await?;
                    replay = true;
                    continue;
                }
                let reply = response?;
                if !replay || reply.status().as_u16() != 204 {
                    created(reply)?;
                }
                break;
            }
            left -= len;
            crate::progress::record(size - left, Some(size));
        }
        let reply = send(request(b"MOVE", target(&session, ".file")?)?, user, password).await?;
        if reply.status().as_u16() != 201 {
            return Err(crate::StorageError::Unconfirmed);
        }
        Ok(reply)
    }
    .await;
    guard.finish(result).await
}
