//! Stage uploads in the current collection. Never retry a partially sent write.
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

pub(super) async fn stage_file(
    client: &Client,
    user: &str,
    password: &str,
    base: &Url,
    tmp: &Url,
    src: &mut tokio::fs::File,
    size: u64,
) -> Result<Response> {
    let options = send(client.request(Method::OPTIONS, base.clone()), user, password).await?;
    let dav = options
        .headers()
        .get_all("dav")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect::<Vec<_>>()
        .join(",");
    if options.status().is_success() && size > PART {
        if let Some(root) = upload_root(base, &dav) {
            match send(client.request(Method::OPTIONS, root.clone()), user, password).await {
                Ok(check) if check.status().is_success() && check.headers().contains_key("dav") => {
                    return chunks(client, user, password, &root, tmp, src, size).await;
                },
                Ok(_) | Err("missingFolder") => {},
                Err(e) => return Err(e),
            }
        }
    }
    let stream = tokio_util::io::ReaderStream::with_capacity(
        src.try_clone().await.map_err(|_| "local")?.take(size),
        CHUNK,
    );
    let mut request = client.put(tmp.clone()).header("If-None-Match", "*");
    // HTTP/1.1 frames an unknown-length body as chunked. HTTP/2 uses DATA frames.
    if !options.status().is_success() || dav.is_empty() || size == 0 {
        request = request.header("Content-Length", size);
    }
    send(request.body(reqwest::Body::wrap_stream(stream)), user, password).await
}

async fn chunks(
    client: &Client,
    user: &str,
    password: &str,
    root: &Url,
    tmp: &Url,
    src: &mut tokio::fs::File,
    size: u64,
) -> Result<Response> {
    if size.div_ceil(PART) > 10000 {
        return Err("limit");
    }
    let session = target(root, &format!("hics-{:016x}", getrandom::u64().map_err(|_| "local")?))?;
    let request = |method: &'static [u8], url: Url| -> Result<reqwest::RequestBuilder> {
        Ok(client
            .request(Method::from_bytes(method).map_err(|_| "invalid")?, url)
            .header("Destination", tmp.as_str())
            .header("OC-Total-Length", size)
            .header("Overwrite", "F"))
    };
    created(
        send(request(b"MKCOL", session.clone())?.header("If-None-Match", "*"), user, password)
            .await?,
    )?;
    let mut left = size;
    for i in 1..=size.div_ceil(PART) {
        let len = left.min(PART);
        let mut buf = vec![0; usize::try_from(len).map_err(|_| "limit")?];
        src.read_exact(&mut buf).await.map_err(|_| "changed")?;
        let part = target(&session, &format!("{i:05}"))?;
        let put = request(b"PUT", part)?.header("If-None-Match", "*").body(buf);
        created(send(put, user, password).await?)?;
        left -= len;
    }
    send(request(b"MOVE", target(&session, ".file")?)?, user, password).await
}
