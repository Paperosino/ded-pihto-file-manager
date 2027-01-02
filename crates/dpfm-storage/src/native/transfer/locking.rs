//! Keep a DAV write lock only across the conditional PUT. The server timeout
//! also bounds abandoned locks if the process exits before cleanup.
use super::*;
use reqwest::{Method, RequestBuilder, header::HeaderValue};

pub(super) struct Lease {
    release: Option<RequestBuilder>,
    condition: HeaderValue,
    host: Arc<crate::admission::HostLease>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(request) = self.release.take() {
            let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                tracing::warn!(target:"dpfm", "DAV lock left to server timeout outside runtime");
                return;
            };
            let host = self.host.clone();
            runtime.spawn(async move {
                let _host = host;
                if !request.send().await.is_ok_and(|response| response.status().is_success()) {
                    // Neither the URL nor the lock token belongs in diagnostics.
                    tracing::warn!(target:"dpfm", "DAV lock release unconfirmed during cleanup");
                }
            });
        }
    }
}
impl Lease {
    pub(super) fn apply(&self, request: RequestBuilder) -> RequestBuilder {
        request.header("If", self.condition.clone())
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn release(mut self) -> Result<()> {
        let request = self.release.take().ok_or(crate::StorageError::Unconfirmed)?;
        if request.send().await.is_ok_and(|r| r.status().is_success()) {
            Ok(())
        } else {
            Err(crate::StorageError::Unconfirmed)
        }
    }
}
/// # Errors: returns an error when the operation fails.
pub(super) async fn acquire(
    client: &reqwest::Client,
    url: &Url,
    user: &str,
    password: &str,
    tag: &str,
    host: &Arc<crate::admission::HostLease>,
) -> Result<Option<Lease>> {
    let response = send(client.request(Method::OPTIONS, url.clone()), user, password).await?;
    if matches!(response.status().as_u16(), 405 | 501) {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(crate::StorageError::Connection);
    }
    let contains = |header, value: &str| {
        response.headers().get_all(header).iter().any(|v| {
            v.to_str().is_ok_and(|s| s.split(',').any(|s| s.trim().eq_ignore_ascii_case(value)))
        })
    };
    if !contains("DAV", "2") && !contains("Allow", "LOCK") {
        return Ok(None);
    }
    let request=client.request(Method::from_bytes(b"LOCK").map_err(|_|crate::StorageError::Invalid)?,url.clone())
        .header("Depth","0").header("Timeout","Second-600").header("If-Match",tag)
        .header("Content-Type","application/xml; charset=utf-8")
        .body(r#"<D:lockinfo xmlns:D="DAV:"><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockinfo>"#);
    let response = send(request, user, password).await?;
    match response.status().as_u16() {
        200 => (),
        412 => return Err(crate::StorageError::Changed),
        _ => return Err(crate::StorageError::Locked),
    }
    let token = response
        .headers()
        .get("Lock-Token")
        .and_then(|h| h.to_str().ok())
        .ok_or(crate::StorageError::Locked)?;
    let inner = token
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .ok_or(crate::StorageError::Locked)?;
    if inner.len() > 4096 || inner.contains(['<', '>', ' ']) || Url::parse(inner).is_err() {
        return Err(crate::StorageError::Locked);
    }
    let mut condition =
        HeaderValue::from_str(&format!("({token})")).map_err(|_| crate::StorageError::Locked)?;
    condition.set_sensitive(true);
    let mut token = HeaderValue::from_str(token).map_err(|_| crate::StorageError::Locked)?;
    token.set_sensitive(true);
    let request = client
        .request(
            Method::from_bytes(b"UNLOCK").map_err(|_| crate::StorageError::Invalid)?,
            url.clone(),
        )
        .header("Lock-Token", token);
    let release =
        Some(if user.is_empty() { request } else { request.basic_auth(user, Some(password)) });
    Ok(Some(Lease { release, condition, host: host.clone() }))
}
