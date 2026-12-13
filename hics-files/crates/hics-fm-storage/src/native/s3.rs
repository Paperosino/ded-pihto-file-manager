//! Path-style S3 endpoints. Never infer credentials from the environment.
use super::*;
use futures::TryStreamExt;
use object_store::{
    GetOptions, ObjectStore,
    aws::{AmazonS3, AmazonS3Builder},
    list::{PaginatedListOptions, PaginatedListStore},
    path::Path,
};
use tokio::io::{AsyncWrite, AsyncWriteExt};

pub(super) fn caps() -> Value {
    json!({"caseSensitive":true,"rename":false,"xattr":false,"watch":false,"readOnly":true})
}

fn parts(url: &Url) -> Result<(&str, &str)> {
    url.path().strip_prefix('/').and_then(|v| v.split_once('/')).ok_or("invalid")
}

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
        return Err("invalid");
    }
    if user.is_empty() != secret.is_empty() {
        return Err("signIn");
    }
    let endpoint = url.as_str().replacen("s3://", "https://", 1);
    let endpoint = endpoint.strip_suffix(url.path()).ok_or("invalid")?;
    let mut builder = AmazonS3Builder::new()
        .with_endpoint(endpoint)
        .with_bucket_name(bucket)
        .with_region("us-east-1")
        .with_allow_http(false);
    builder = if user.is_empty() {
        builder.with_skip_signature(true)
    } else {
        builder.with_access_key_id(user).with_secret_access_key(secret.as_str())
    };
    builder.build().map_err(|_| "invalid")
}

fn failure(e: object_store::Error) -> &'static str {
    match e {
        object_store::Error::PermissionDenied { .. }
        | object_store::Error::Unauthenticated { .. } => "signIn",
        object_store::Error::NotFound { .. } => "missingFolder",
        object_store::Error::Precondition { .. } => "changed",
        _ => "connection",
    }
}

pub(super) async fn list(store: &AmazonS3, url: &Url) -> Result<Vec<Entry>> {
    let prefix = decode(parts(url)?.1)?;
    let mut rows = Vec::new();
    let mut tokens = std::collections::HashSet::new();
    let mut next = None;
    loop {
        let opts = PaginatedListOptions {
            delimiter: Some("/".into()),
            max_keys: Some(1000),
            page_token: next,
            ..Default::default()
        };
        let page = store.list_paginated(Some(&prefix), opts).await.map_err(failure)?;
        let dirs = page.result.common_prefixes.into_iter().map(|key| (key, true, None));
        let objects = page.result.objects.into_iter().map(|o| (o.location, false, o.e_tag));
        for (key, directory, etag) in dirs.chain(objects) {
            // object_store strips the trailing slash from a directory marker.
            if !directory && prefix.strip_suffix('/') == Some(key.as_ref()) {
                continue;
            }
            let label = key.as_ref().strip_prefix(&prefix).ok_or("changed")?;
            if rows.len() >= MAX_ROWS {
                return Err("limit");
            }
            if !valid_name(label) {
                return Err("invalidName");
            }
            let mut child = url.clone();
            {
                let mut path = child.path_segments_mut().map_err(|_| "invalid")?;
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
                confirmed_file: false,
            });
        }
        let Some(token) = page.page_token else {
            break;
        };
        if token.len() > 8192 || tokens.len() >= 128 || !tokens.insert(token.clone()) {
            return Err("limit");
        }
        next = Some(token);
    }
    Ok(rows)
}

pub(super) async fn read(
    store: &AmazonS3,
    row: &Entry,
    out: &mut (impl AsyncWrite + Unpin),
    preview: bool,
) -> Result<()> {
    let key = Path::parse(decode(parts(&row.url)?.1)?).map_err(|_| "invalid")?;
    let options =
        GetOptions { if_match: Some(row.etag.clone().ok_or("changed")?), ..Default::default() };
    let response = store.get_opts(&key, options).await.map_err(failure)?;
    let mut left = response.meta.size;
    if preview {
        left = left.min(MAX_PREVIEW as u64);
    }
    let mut stream = response.into_stream();
    while let Some(chunk) = stream.try_next().await.map_err(failure)? {
        if !preview && chunk.len() as u64 > left {
            return Err("changed");
        }
        let take = usize::try_from(left.min(chunk.len() as u64)).map_err(|_| "limit")?;
        out.write_all(&chunk[..take]).await.map_err(|_| "local")?;
        left -= take as u64;
        if preview && left == 0 {
            break;
        }
    }
    if left == 0 { Ok(()) } else { Err("changed") }
}
