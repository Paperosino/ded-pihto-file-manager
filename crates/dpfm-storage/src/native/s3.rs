//! Path-style S3 endpoints. Never infer credentials from the environment.
use super::*;
mod multipart;
mod status;
use futures::TryStreamExt;
pub(super) use multipart::upload;
use object_store::{
    GetOptions, ObjectStore, ObjectStoreExt,
    aws::{AmazonS3, AmazonS3Builder},
    list::{PaginatedListOptions, PaginatedListStore},
    path::Path,
};
use tokio::io::{AsyncWrite, AsyncWriteExt};

pub(super) fn caps(signed: bool) -> Value {
    json!({"caseSensitive":true,"rename":false,"xattr":false,"watch":false,"readOnly":!signed,"copyDelete":signed,"upload":signed})
}

fn parts(url: &Url) -> Result<(&str, &str)> {
    url.path().strip_prefix('/').and_then(|v| v.split_once('/')).ok_or(crate::StorageError::Invalid)
}

/// # Errors: returns an error when the operation fails.
pub(super) fn client(url: &Url, user: String, secret: Zeroizing<String>) -> Result<AmazonS3> {
    let (bucket, _) = parts(url)?;
    if !(3..=63).contains(&bucket.len())
        || bucket.starts_with(['.', '-'])
        || bucket.ends_with(['.', '-'])
        || bucket.parse::<std::net::Ipv4Addr>().is_ok()
        || bucket.contains("..")
        || !bucket
            .bytes()
            .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || matches!(v, b'-' | b'.'))
        || !url.host_str().is_some_and(|v| v.is_ascii() && !v.contains('%'))
    {
        return Err(crate::StorageError::Invalid);
    }
    if user.is_empty() != secret.is_empty() {
        return Err(crate::StorageError::SignIn);
    }
    let builder = builder(url, link::Link::default())?;
    let builder = if user.is_empty() {
        builder.with_skip_signature(true)
    } else {
        builder.with_access_key_id(user).with_secret_access_key(secret.as_str())
    };
    builder.build().map_err(|_| crate::StorageError::Invalid)
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn retime(
    store: &AmazonS3,
    url: Url,
    anonymous: bool,
    link: link::Link,
) -> Result<AmazonS3> {
    let credentials = store.credentials().clone();
    tokio::task::spawn_blocking(move || {
        builder(&url, link)?
            .with_credentials(credentials)
            .with_skip_signature(anonymous)
            .build()
            .map_err(|_| crate::StorageError::Connection)
    })
    .await
    .map_err(|_| crate::StorageError::Connection)?
}

fn builder(url: &Url, link: link::Link) -> Result<AmazonS3Builder> {
    super::ensure_tls_provider();
    let (bucket, _) = parts(url)?;
    let endpoint = url.as_str().replacen("s3://", "https://", 1);
    let endpoint = endpoint.strip_suffix(url.path()).ok_or(crate::StorageError::Invalid)?;
    Ok(AmazonS3Builder::new()
        .with_client_options(
            object_store::ClientOptions::new()
                .with_pool_max_idle_per_host(0)
                .with_timeout(Duration::from_secs(link.seconds(30)))
                .with_connect_timeout(Duration::from_secs(link.seconds(5))),
        )
        .with_http_connector(status::Connector)
        .with_endpoint(endpoint)
        .with_bucket_name(bucket)
        .with_region("us-east-1")
        .with_allow_http(false))
}

fn failure(e: object_store::Error) -> crate::StorageError {
    match e {
        object_store::Error::PermissionDenied { .. }
        | object_store::Error::Unauthenticated { .. } => crate::StorageError::SignIn,
        object_store::Error::NotFound { .. } => crate::StorageError::MissingFolder,
        object_store::Error::Precondition { .. } => crate::StorageError::Changed,
        _ => crate::StorageError::Connection,
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn list(store: &AmazonS3, url: &Url) -> Result<(Vec<Entry>, Duration)> {
    let prefix = decode(parts(url)?.1)?;
    let mut rows = Vec::new();
    let mut tokens = std::collections::HashSet::new();
    let mut first = None;
    let mut next = None;
    loop {
        let opts = PaginatedListOptions {
            delimiter: Some("/".into()),
            max_keys: Some(1000),
            page_token: next,
            ..Default::default()
        };
        let start = std::time::Instant::now();
        let page = store.list_paginated(Some(&prefix), opts).await.map_err(failure)?;
        first.get_or_insert_with(|| start.elapsed());
        let dirs = page.result.common_prefixes.into_iter().map(|key| (key, true, None, None));
        let objects =
            page.result.objects.into_iter().map(|o| (o.location, false, o.e_tag, Some(o.size)));
        for (key, directory, etag, listed_size) in dirs.chain(objects) {
            // object_store strips the trailing slash from a directory marker.
            if !directory && prefix.strip_suffix('/') == Some(key.as_ref()) {
                continue;
            }
            let label = key.as_ref().strip_prefix(&prefix).ok_or(crate::StorageError::Changed)?;
            if rows.len() >= MAX_ROWS {
                return Err(crate::StorageError::Limit);
            }
            if !valid_name(label) {
                return Err(crate::StorageError::InvalidName);
            }
            let mut child = url.clone();
            {
                let mut path =
                    child.path_segments_mut().map_err(|_| crate::StorageError::Invalid)?;
                path.pop_if_empty().push(label);
                if directory {
                    path.push("");
                }
            }
            rows.push(Entry {
                label: label.into(),
                url: child,
                directory,
                etag,
                listed_size,
                sftp_mtime: None,
                confirmed_file: false,
            });
        }
        let Some(token) = page.page_token else {
            break;
        };
        if token.len() > 8192 || tokens.len() >= 128 || !tokens.insert(token.clone()) {
            return Err(crate::StorageError::Limit);
        }
        next = Some(token);
    }
    Ok((rows, first.ok_or(crate::StorageError::Connection)?))
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn read(
    store: &AmazonS3,
    row: &Entry,
    out: &mut (impl AsyncWrite + Unpin),
    preview: bool,
    flow: &flow::Flow,
) -> Result<()> {
    let key = Path::parse(decode(parts(&row.url)?.1)?).map_err(|_| crate::StorageError::Invalid)?;
    const PART: u64 = 8 * 1024 * 1024;
    if let Some(size) =
        row.listed_size.filter(|size| !preview && !flow.link().slow() && *size > PART)
    {
        let tag = row.etag.as_ref().ok_or(crate::StorageError::Changed)?;
        let path = &key;
        let mut offset = 0;
        return flow
            .ranges(&mut offset, size, PART, out, |range| async move {
                let opts = GetOptions {
                    if_match: Some(tag.clone()),
                    range: Some(range.clone().into()),
                    ..Default::default()
                };
                let result = store.get_opts(path, opts).await.map_err(failure)?;
                if result.range != range
                    || result.meta.size != size
                    || result.meta.e_tag.as_ref() != Some(tag)
                {
                    return Err(crate::StorageError::Changed);
                }
                let mut body = result.into_stream();
                let mut data = Vec::new();
                while let Some(bytes) = body.try_next().await.map_err(failure)? {
                    if (data.len() + bytes.len()) as u64 > range.end - range.start {
                        return Err(crate::StorageError::Changed);
                    }
                    data.extend_from_slice(&bytes);
                }
                Ok(data)
            })
            .await;
    }
    let options = GetOptions {
        if_match: Some(row.etag.clone().ok_or(crate::StorageError::Changed)?),
        ..Default::default()
    };
    let response = store.get_opts(&key, options).await.map_err(failure)?;
    let total = response.meta.size;
    let mut left = total;
    if preview {
        left = left.min(MAX_PREVIEW as u64);
    }
    let mut stream = response.into_stream();
    while let Some(chunk) = stream.try_next().await.map_err(failure)? {
        if !preview && chunk.len() as u64 > left {
            return Err(crate::StorageError::Changed);
        }
        let take = usize::try_from(left.min(chunk.len() as u64))
            .map_err(|_| crate::StorageError::Limit)?;
        for block in chunk
            .get(..take)
            .ok_or(crate::StorageError::Changed)?
            .chunks(flow.link().chunk(256 * 1024))
        {
            out.write_all(block).await.map_err(|_| crate::StorageError::Local)?;
        }
        left -= take as u64;
        if !preview {
            crate::progress::record(total - left, Some(total));
        }
        if preview && left == 0 {
            break;
        }
    }
    if left == 0 { Ok(()) } else { Err(crate::StorageError::Changed) }
}

/// # Errors: returns an error when the operation fails.
/// Copy a bounded, versioned object without relying on CopyObject's destination
/// preconditions. Never delete by key alone: some servers ignore DELETE If-Match.
pub(super) async fn rename(store: &AmazonS3, row: &Entry, dest: &Url) -> Result<()> {
    use object_store::{
        PutMode, PutOptions,
        aws::AwsAuthorizer,
        client::{HttpRequest, HttpRequestBody},
    };
    let key =
        |url: &Url| Path::parse(decode(parts(url)?.1)?).map_err(|_| crate::StorageError::Invalid);
    let source = key(&row.url)?;
    let target = key(dest)?;
    if source == target {
        return Err(crate::StorageError::Exists);
    }
    let tag = row.etag.clone().ok_or(crate::StorageError::Changed)?;
    let response = store
        .get_opts(&source, GetOptions { if_match: Some(tag.clone()), ..Default::default() })
        .await
        .map_err(failure)?;
    if response.meta.e_tag.as_ref() != Some(&tag) {
        return Err(crate::StorageError::Changed);
    }
    let version = response
        .meta
        .version
        .clone()
        .filter(|v| !v.is_empty() && v != "null")
        .ok_or(crate::StorageError::S3Version)?;
    let size = response.meta.size;
    if size > 8 * 1024 * 1024 {
        return Err(crate::StorageError::S3Large);
    }
    let attrs = response.attributes.clone();
    let mut bytes = Vec::new();
    let mut stream = response.into_stream();
    while let Some(chunk) = stream.try_next().await.map_err(failure)? {
        if bytes.len() as u64 + chunk.len() as u64 > size {
            return Err(crate::StorageError::Changed);
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.len() as u64 != size {
        return Err(crate::StorageError::Changed);
    }
    let client = tokio::task::spawn_blocking(|| {
        Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
    })
    .await
    .map_err(|_| crate::StorageError::Connection)?
    .map_err(|_| crate::StorageError::Connection)?;
    let mut url = Url::parse(&row.url.as_str().replacen("s3://", "https://", 1))
        .map_err(|_| crate::StorageError::Invalid)?;
    url.query_pairs_mut().append_pair("versionId", &version);
    let mut request = HttpRequest::new(HttpRequestBody::empty());
    *request.uri_mut() = url.as_str().parse().map_err(|_| crate::StorageError::Invalid)?;
    *request.method_mut() = reqwest::Method::DELETE;
    let credentials = store.credentials().get_credential().await.map_err(failure)?;
    let receipt = store
        .put_opts(
            &target,
            bytes.clone().into(),
            PutOptions { mode: PutMode::Create, attributes: attrs, ..Default::default() },
        )
        .await
        .map_err(|e| match e {
            object_store::Error::AlreadyExists { .. }
            | object_store::Error::Precondition { .. } => crate::StorageError::Exists,
            _ => crate::StorageError::Unconfirmed,
        })?;
    let saved = receipt
        .version
        .filter(|v| !v.is_empty() && v != "null")
        .ok_or(crate::StorageError::S3Kept)?;
    let copy = store.get(&target).await.map_err(|_| crate::StorageError::S3Kept)?;
    if copy.meta.version.as_ref() != Some(&saved) || copy.meta.size != size {
        return Err(crate::StorageError::S3Kept);
    }
    let mut stream = copy.into_stream();
    let mut rest = bytes.as_slice();
    while let Some(chunk) = stream.try_next().await.map_err(|_| crate::StorageError::S3Kept)? {
        rest = rest.strip_prefix(chunk.as_ref()).ok_or(crate::StorageError::S3Kept)?;
    }
    if !rest.is_empty()
        || store.head(&source).await.map_err(|_| crate::StorageError::S3Kept)?.version.as_ref()
            != Some(&version)
    {
        return Err(crate::StorageError::S3Kept);
    }
    AwsAuthorizer::new(&credentials, "s3", "us-east-1")
        .try_authorize(&mut request, None)
        .map_err(|_| crate::StorageError::S3Kept)?;
    let reply = client
        .delete(url)
        .headers(request.headers().clone())
        .send()
        .await
        .map_err(|_| crate::StorageError::Unconfirmed)?;
    if reply.status() != 204 {
        return Err(crate::protocol::status(
            "S3",
            u32::from(reply.status().as_u16()),
            crate::StorageError::Unconfirmed,
        ));
    }
    match store.head(&source).await {
        Err(object_store::Error::NotFound { .. }) => Ok(()),
        Ok(_) => Err(crate::StorageError::S3Older),
        _ => Err(crate::StorageError::Unconfirmed),
    }
}
