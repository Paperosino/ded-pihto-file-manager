//! Exact target routes, separate pretrusted host keys and agent authentication.
//! No command strings, proxy processes, password propagation or agent forwarding.
use super::*;
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncWrite};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Routes {
    route: Vec<Route>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    target: String,
    user: String,
    via: Vec<Hop>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Hop {
    server: String,
    user: String,
    #[serde(skip)]
    pinned: Arc<std::sync::OnceLock<keys::PublicKey>>,
}

pub(super) trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
fn origin(text: &str) -> Result<Url> {
    let url = endpoint(text).map_err(|_| crate::StorageError::Profile)?;
    if url.scheme() != "sftp" || url.path() != "/" {
        return Err(crate::StorageError::Profile);
    }
    Ok(url)
}
fn endpoint_id(url: &Url) -> Result<(String, u16)> {
    Ok((
        url.host_str()
            .ok_or(crate::StorageError::Profile)?
            .trim_end_matches('.')
            .to_ascii_lowercase(),
        url.port().unwrap_or(22),
    ))
}
fn parse(text: &str, target: &Url, user: &str) -> Result<Vec<Hop>> {
    let routes: Routes = toml::from_str(text).map_err(|_| crate::StorageError::Profile)?;
    let mut chosen = None;
    for route in routes.route {
        let id = endpoint_id(&origin(&route.target)?)?;
        if route.user.is_empty() || !(1..=2).contains(&route.via.len()) {
            return Err(crate::StorageError::Profile);
        }
        let mut seen = std::collections::HashSet::from([id.clone()]);
        for hop in &route.via {
            if hop.user.is_empty()
                || hop.user.len() > 512
                || hop.user.chars().any(char::is_control)
                || !seen.insert(endpoint_id(&origin(&hop.server)?)?)
            {
                return Err(crate::StorageError::Profile);
            }
        }
        if id == endpoint_id(target)? && route.user == user {
            if chosen.is_some() {
                return Err(crate::StorageError::Profile);
            }
            chosen = Some(route.via);
        }
    }
    Ok(chosen.unwrap_or_default())
}
/// # Errors: returns an error when the operation fails.
pub(super) fn load(url: &Url, user: &str) -> Result<Vec<Hop>> {
    let base =
        crate::profile::paths().map_or_else(|_| gio::glib::user_config_dir(), |p| p.config.clone());
    if !base.is_absolute() {
        return Ok(Vec::new());
    }
    let path = base.join("dpfm-storage/sftp-jumps.toml");
    let Some(bytes) = crate::places::bytes(&path, 16384)? else { return Ok(Vec::new()) };
    parse(std::str::from_utf8(&bytes).map_err(|_| crate::StorageError::Profile)?, url, user)
}
/// # Errors: returns an error when the operation fails.
pub(super) async fn route(
    hops: &[Hop],
    host: &str,
    port: u16,
    config: Arc<client::Config>,
) -> Result<(Box<dyn Stream>, link::Link, Option<client::Handle<KnownHost>>)> {
    let mut parent: Option<client::Handle<KnownHost>> = None;
    let mut link = link::Link::default();
    for step in 0..=hops.len() {
        let next = hops.get(step);
        let url = next.map(|hop| origin(&hop.server)).transpose()?;
        let dest = url.as_ref().and_then(Url::host_str).unwrap_or(host).trim_matches(['[', ']']);
        let port = url.as_ref().map_or(port, |u| u.port().unwrap_or(22));
        let transport = if let Some(u) = url.as_ref() {
            Some(crate::admission::HostLease::reserve(u)?.ssh()?)
        } else {
            None
        };
        let stream: Box<dyn Stream> = if let Some(previous) = &parent {
            let channel = previous
                .channel_open_direct_tcpip(dest, u32::from(port), "127.0.0.1", 0)
                .await
                .map_err(|_| crate::StorageError::Connection)?;
            Box::new(channel.into_stream())
        } else {
            let mut connected = None;
            for addr in tokio::net::lookup_host((dest, port))
                .await
                .map_err(|_| crate::StorageError::Connection)?
            {
                if let Ok(pair) = link::dial(addr).await {
                    connected = Some(pair);
                    break;
                }
            }
            let (socket, delay) = connected.ok_or(crate::StorageError::Connection)?;
            link = delay;
            // A cold, high-latency connection can be receive-window limited
            // before the kernel autotuner sees its first full SFTP burst.
            if delay.wide() {
                let _tuning =
                    rustix::net::sockopt::set_socket_recv_buffer_size(&socket, 4 * 1024 * 1024);
            }
            if config.nodelay {
                socket.set_nodelay(true).map_err(|_| crate::StorageError::Connection)?;
            }
            Box::new(socket)
        };
        let Some(hop) = next else { return Ok((stream, link, parent)) };
        let check = dest.to_owned();
        let known = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            tokio::task::spawn_blocking(move || auth::known_keys(&check, port)),
        )
        .await
        .map_err(|_| crate::StorageError::HostKey)?
        .map_err(|_| crate::StorageError::HostKey)??;
        if known.is_empty() {
            return Err(crate::StorageError::HostKey);
        }
        let mut session = client::connect_stream(
            config.clone(),
            stream,
            KnownHost {
                _transport: transport.ok_or(crate::StorageError::Profile)?,
                _parent: parent,
                known,
                choice: None,
                seen: hop.pinned.clone(),
            },
        )
        .await
        .map_err(|e| {
            if matches!(e, russh::Error::UnknownKey) {
                crate::StorageError::HostKey
            } else {
                crate::StorageError::Connection
            }
        })?;
        auth::agent(&mut session, &hop.user).await?;
        parent = Some(session);
    }
    Err(crate::StorageError::Profile)
}
