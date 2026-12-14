//! Native SFTP and HTTPS WebDAV browsing. Secrets never enter the result model.
use super::{Result, Value, json};
use reqwest::{Client, Url};
#[cfg(feature = "native-sftp")]
use russh::{client, keys};
#[cfg(feature = "native-sftp")]
use russh_sftp::client::SftpSession;
use std::{sync::Arc, time::Duration};
use tokio::io::AsyncReadExt;
use zeroize::Zeroizing;

tokio::task_local! {
    static EARLY_ROWS: Box<dyn Fn(String) + Send>;
}

/// Publish names and types before slow optional attributes become available.
pub async fn observe_listing<T>(
    future: impl Future<Output = T>,
    emit: impl Fn(String) + Send + 'static,
) -> T {
    EARLY_ROWS.scope(Box::new(emit), future).await
}

const MAX_ROWS: usize = 10000;
const MAX_PREVIEW: usize = 65536;

#[cfg(feature = "native-sftp")]
struct KnownHost {
    _parent: Option<client::Handle<KnownHost>>,
    _transport: crate::admission::SshLease,
    known: Vec<keys::PublicKey>,
    choice: Option<CertificateChoice>,
    seen: Arc<std::sync::OnceLock<keys::PublicKey>>,
}
#[cfg(feature = "native-sftp")]
impl client::Handler for KnownHost {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        key: &keys::PublicKey,
    ) -> std::result::Result<bool, Self::Error> {
        let accepted = if self.known.is_empty() {
            self.choice
                .as_ref()
                .is_some_and(|c| c.confirm_ssh(key.fingerprint(keys::HashAlg::Sha256).to_string()))
        } else {
            self.known.contains(key)
        };
        Ok(accepted && self.seen.get_or_init(|| key.clone()) == key)
    }
}

struct SessionSecret(Zeroizing<String>);
impl std::fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}
impl std::ops::Deref for SessionSecret {
    type Target = str;
    fn deref(&self) -> &str {
        self.0.as_str()
    }
}
mod camera;
mod s3;
enum Transport {
    Camera(camera::Session),
    S3(object_store::aws::AmazonS3),
    Ftp(ftp::Login),
    Smb {
        user: String,
        password: SessionSecret,
    },
    Dav {
        client: Client,
        user: String,
        password: SessionSecret,
    },
    #[cfg(feature = "native-sftp")]
    Sftp {
        connection: client::Handle<KnownHost>,
        session: Arc<SftpSession>,
        login: Box<SftpLogin>,
    },
}
struct Entry {
    listed_size: Option<u64>,
    label: String,
    url: Url,
    directory: bool,
    etag: Option<String>,
    confirmed_file: bool,
}

impl Entry {
    fn change_tag(&self) -> Option<&str> {
        self.etag
            .as_deref()
            .filter(|_| self.confirmed_file && !self.directory && !self.url.path().ends_with('/'))
    }
}
/// One dialog owns one connection. Only indices from its current listing can be selected.
pub struct Browser {
    ranges: flow::Flow,
    bridge: Option<bridge::Bridge>,
    profile: (String, String),
    transport: Transport,
    stack: Vec<Url>,
    entries: Vec<Entry>,
    smb_pending: Option<(Url, String, Value)>,
    host_lease: Arc<crate::admission::HostLease>,
    _connection: crate::connection::ConnectionId,
}
pub(crate) fn endpoint(text: &str) -> Result<Url> {
    super::address(text)?;
    let text = if let Some(rest) = text.strip_prefix("davs://") {
        format!("https://{rest}")
    } else {
        text.to_string()
    };
    let mut url = Url::parse(&text).map_err(|_| "invalid")?;
    if !matches!(url.scheme(), "https" | "sftp" | "ftp" | "ftps" | "smb" | "s3")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("invalid");
    }
    if !url.path().ends_with('/') {
        url.path_segments_mut().map_err(|_| "invalid")?.push("");
    }
    Ok(url)
}

fn decode(s: &str) -> Result<String> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| "invalid")
}
pub(super) fn component(scheme: &str, name: &str) -> bool {
    if scheme == "smb" { smb::valid_component(name) } else { valid_name(name) }
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && !matches!(s, "." | "..")
        && !s.contains(['/', '\\'])
        && !s.chars().any(char::is_control)
}

impl Browser {
    pub(crate) fn metric_id(&self) -> String {
        self._connection.id()
    }
    /// Current remote directory for admission accounting.
    pub fn location(&self) -> Result<&str> {
        self.stack.last().map(Url::as_str).ok_or("changed")
    }
    /// Establish a verified connection and return its initial directory.
    pub async fn connect(
        text: &str,
        user: String,
        password: Zeroizing<String>,
    ) -> Result<(Self, Value)> {
        Self::login(text, user, password, false, false).await
    }
    /// SSH agent use and Secret Service storage are independent explicit choices.
    pub async fn login(
        text: &str,
        user: String,
        password: Zeroizing<String>,
        agent: bool,
        remember: bool,
    ) -> Result<(Self, Value)> {
        Self::login_with_certificate(
            text,
            user,
            password,
            agent,
            remember,
            CertificateChoice::default(),
        )
        .await
    }
    /// Start a session with an explicit FTPS session or SSH host key decision.
    pub async fn login_with_certificate(
        text: &str,
        user: String,
        mut password: Zeroizing<String>,
        agent: bool,
        remember: bool,
        choice: CertificateChoice,
    ) -> Result<(Self, Value)> {
        let url = endpoint(text)?;
        let lease = crate::admission::HostLease::reserve(&url)?;
        let connection_id = crate::connection::ConnectionId::start(url.scheme());
        if agent && (url.scheme() != "sftp" || remember || !password.is_empty()) {
            return Err("invalid");
        }
        let store = remember && !password.is_empty();
        if remember && password.is_empty() {
            password = auth::vault(&url, &user, auth::Operation::Load).await?.ok_or("notSaved")?;
        }
        let save = store.then(|| (url.clone(), user.clone(), password.clone()));
        if user.contains(':')
            || user.chars().any(char::is_control)
            || user.len() > 512
            || password.len() > 4096
            || password.contains(char::from(0))
        {
            return Err("invalid");
        }
        let profile = (
            text.to_owned(),
            if matches!(url.scheme(), "ftp" | "ftps") && user == "anonymous" && password.is_empty()
            {
                String::new()
            } else {
                user.clone()
            },
        );
        let transport = if url.scheme() == "s3" {
            // object_store builds the HTTP client synchronously, including
            // filesystem access to native CA roots. Keep it off the I/O loop.
            let origin = url.clone();
            let store = tokio::task::spawn_blocking(move || s3::client(&origin, user, password))
                .await
                .map_err(|_| "connection")??;
            Transport::S3(store)
        } else if matches!(url.scheme(), "ftp" | "ftps") {
            if password.chars().any(char::is_control) || user.is_empty() {
                return Err("invalid");
            }
            Transport::Ftp(ftp::Login {
                choice,
                user,
                password: SessionSecret(password),
                pasv: false.into(),
                lease: lease.clone(),
            })
        } else if url.scheme() == "smb" {
            if user.is_empty() || password.is_empty() {
                return Err("signIn");
            }
            Transport::Smb { user, password: SessionSecret(password) }
        } else if url.scheme() == "sftp" {
            #[cfg(not(feature = "native-sftp"))]
            return Err("unsupported");
            #[cfg(feature = "native-sftp")]
            {
                if user.is_empty() || (!agent && password.is_empty()) {
                    return Err("signIn");
                }
                let windows = tokio::task::spawn_blocking(crate::routes::windows)
                    .await
                    .map_err(|_| "connection")?;
                let target = url.clone();
                let account = user.clone();
                let hops = tokio::task::spawn_blocking(move || {
                    jump::load(&target, &account).map_err(|_| "jumpProfile")
                })
                .await
                .map_err(|_| "profile")??;
                let login = Box::new(SftpLogin {
                    hops,
                    read_flow: Arc::new(flow::Flow::new(windows.transfer(), 64)),
                    preview_flow: Arc::new(flow::Flow::new(windows.preview(), 64)),
                    windows,
                    lease: lease.clone(),
                    user,
                    password: SessionSecret(password),
                    agent,
                    pinned: Default::default(),
                });
                let (connection, session) = login.open_with_choice(&url, Some(choice)).await?;
                Transport::Sftp { connection, session, login }
            }
        } else {
            if user.is_empty() && !password.is_empty() {
                return Err("invalid");
            }
            let origin = url.clone();
            let config = tokio::task::spawn_blocking(move || tls::webdav(&origin))
                .await
                .map_err(|_| "connection")??;
            let client = Client::builder()
                .https_only(true)
                .pool_max_idle_per_host(0)
                .use_preconfigured_tls(config)
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| "connection")?;
            Transport::Dav { client, user, password: SessionSecret(password) }
        };
        let mut browser = Browser {
            ranges: flow::Flow::new(4, if url.scheme() == "s3" { 16 } else { 8 }).with_host(&lease),
            bridge: None,
            host_lease: lease,
            _connection: connection_id,
            profile,
            transport,
            stack: vec![],
            entries: vec![],
            smb_pending: None,
        };
        let mut view = browser.list(url).await?;
        if let Some((url, user, password)) = save {
            if auth::vault(&url, &user, auth::Operation::Save(password)).await.is_err() {
                view["warning"] = json!("vault");
            }
        }
        Ok((browser, view))
    }
    /// Reopen an expired idle connection on demand. Never replay a mutation.
    async fn ensure_live(&mut self) -> Result<()> {
        #[cfg(feature = "native-sftp")]
        if let Transport::Sftp { connection, session, login } = &mut self.transport {
            if connection.is_closed() {
                let url = self.stack.last().ok_or("changed")?;
                (*connection, *session) = login.open(url).await?;
            }
        }
        Ok(())
    }
    /// Navigate from an immutable row selection, without accepting user-supplied destination URLs.
    pub async fn select(&mut self, index: i32) -> Result<Value> {
        self.ensure_live().await?;
        if let Transport::Camera(session) = &mut self.transport {
            return session.select(index, self.stack.last().ok_or("changed")?, &mut self.entries);
        }
        if index == -1 {
            let n = self.stack.len();
            if n < 2 {
                return Err("changed");
            }
            let parent = self.stack[n - 2].clone();
            let mut view = self.list(parent).await?;
            self.stack.truncate(n - 1);
            view["back"] = json!(self.stack.len() > 1);
            return Ok(view);
        }
        let row =
            self.entries.get(usize::try_from(index).map_err(|_| "changed")?).ok_or("changed")?;
        if row.directory {
            return self.list(row.url.clone()).await;
        }
        let bytes = match &self.transport {
            Transport::Camera(_) => return Err("unsupported"),
            Transport::S3(store) => {
                let mut data = Vec::new();
                s3::read(store, row, &mut data, true, &self.ranges).await?;
                data
            },
            Transport::Ftp(login) => login.read(row, Vec::new(), true).await?,
            Transport::Smb { user, password } => {
                let mut data = Vec::new();
                smb::run(&row.url, user, password, "preview", &mut data).await?;
                data
            },
            #[cfg(feature = "native-sftp")]
            Transport::Sftp { session, connection, login } => {
                let path = decode(row.url.path())?;
                if let Some(reader) =
                    pipeline::Reader::open(connection, &path, login.preview_flow.clone()).await?
                {
                    reader.preview(login.windows.preview()).await?
                } else {
                    let file = session
                        .open(path)
                        .await
                        .map_err(|e| crate::protocol::sftp(e, "connection"))?;
                    let mut data = Vec::new();
                    pump(file.take(MAX_PREVIEW as u64 + 1), &mut data).await?;
                    data
                }
            },
            Transport::Dav { client, user, password } => {
                let request = conditional(client.get(row.url.clone()), row.etag.as_deref())
                    .header("Accept-Encoding", "identity")
                    .header("Range", "bytes=0-65535");
                let mut response = send(request, user, password).await?;
                if matches!(response.status().as_u16(), 400 | 416 | 501) {
                    response = send(
                        conditional(client.get(row.url.clone()), row.etag.as_deref()),
                        user,
                        password,
                    )
                    .await?;
                }
                let expected = match response.status().as_u16() {
                    200 => None,
                    206 => Some(
                        transfer::suffix::prefix(
                            response.headers().get("content-range").and_then(|v| v.to_str().ok()),
                            MAX_PREVIEW as u64,
                        )?
                        .min(MAX_PREVIEW as u64),
                    ),
                    412 => return Err("changed"),
                    _ => return Err("connection"),
                };
                let mut data = Vec::new();
                while let Some(chunk) = response.chunk().await.map_err(|_| "connection")? {
                    if expected.is_some_and(|n| (data.len() + chunk.len()) as u64 > n) {
                        return Err("changed");
                    }
                    data.extend_from_slice(&chunk[..chunk.len().min(MAX_PREVIEW - data.len())]);
                    if expected.is_none() && data.len() == MAX_PREVIEW {
                        break;
                    }
                }
                if expected.is_some_and(|n| data.len() as u64 != n) {
                    return Err("changed");
                }
                data
            },
        };
        let bytes = &bytes[..bytes.len().min(MAX_PREVIEW)];
        if bytes.contains(&0) {
            return Err("binary");
        }
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(e) if e.error_len().is_none() && bytes.len() == MAX_PREVIEW => {
                std::str::from_utf8(&bytes[..e.valid_up_to()]).map_err(|_| "binary")?
            },
            _ => return Err("binary"),
        };
        Ok(json!({"preview":text,"title":row.label}))
    }
    async fn list(&mut self, url: Url) -> Result<Value> {
        let mut recovery = String::new();
        let mut skipped = 0;
        let (mut rows, quota) = match &self.transport {
            Transport::Camera(_) => return Err("unsupported"),
            Transport::S3(store) => {
                // object_store decodes each XML page synchronously during poll.
                // Let cancellation drop its in-flight future even on the worker.
                let (store, base, lease) = (store.clone(), url.clone(), self.host_lease.clone());
                let runtime = tokio::runtime::Handle::current();
                let stop = tokio_util::sync::CancellationToken::new();
                let _guard = stop.clone().drop_guard();
                let entries = tokio::task::spawn_blocking(crate::protocol::worker(move || {
                    let _lease = lease;
                    runtime.block_on(async {
                        tokio::select! {
                            biased;
                            _=stop.cancelled()=>Err("cancelled"),
                            rows=s3::list(&store,&base)=>rows,
                        }
                    })
                }))
                .await
                .map_err(|_| "connection")??;
                (entries, dav::Quota::default())
            },
            Transport::Ftp(login) => {
                let (names, count) = login.list(&url).await?;
                skipped = count;
                (children(&url, names)?, dav::Quota::default())
            },
            Transport::Smb { user, password } => {
                let mut data = Vec::new();
                smb::run(&url, user, password, "list", &mut data).await?;
                let (names, status) = serde_json::from_slice(&data).map_err(|_| "connection")?;
                recovery = status;
                (children(&url, names)?, dav::Quota::default())
            },
            #[cfg(feature = "native-sftp")]
            Transport::Sftp { session, .. } => {
                let dir = session
                    .read_dir(decode(url.path())?)
                    .await
                    .map_err(|e| crate::protocol::sftp(e, "missingFolder"))?;
                let base = url.clone();
                let observing = EARLY_ROWS.try_with(|_| ()).is_ok();
                let (entries, preview) = tokio::task::spawn_blocking(move || {
                    let mut entries = Vec::new();
                    for file in dir {
                        let label = file.file_name();
                        if !valid_name(&label)
                            || (!file.file_type().is_dir() && !file.file_type().is_file())
                        {
                            continue;
                        }
                        if entries.len() >= MAX_ROWS {
                            return Err("limit");
                        }
                        let directory = file.file_type().is_dir();
                        let mut child = base.clone();
                        child
                            .path_segments_mut()
                            .map_err(|_| "invalid")?
                            .pop_if_empty()
                            .push(&label);
                        if directory {
                            child.path_segments_mut().map_err(|_| "invalid")?.push("");
                        }
                        entries.push(Entry {
                            label,
                            url: child,
                            directory,
                            etag: None,
                            listed_size: None,
                            confirmed_file: false,
                        });
                    }

                    entries.sort_by(|a: &Entry, b| {
                        b.directory.cmp(&a.directory).then_with(|| a.label.cmp(&b.label))
                    });
                    let preview = (observing && !entries.is_empty()).then(|| {
                        let items: Vec<_> = entries
                            .iter()
                            .take(128)
                            .map(|e| json!({"label":e.label,"folder":e.directory}))
                            .collect();
                        json!({"items":items,"scheme":"sftp","pending":true,"caps":{}}).to_string()
                    });
                    Ok((entries, preview))
                })
                .await
                .map_err(|_| "connection")??;
                if let Some(rows) = preview {
                    EARLY_ROWS.with(|send| send(rows));
                }
                let quota = match tokio::time::timeout(
                    Duration::from_secs(3),
                    session.fs_info(decode(url.path())?),
                )
                .await
                {
                    Ok(Ok(Some(info))) => sftp_space(
                        info.fragment_size,
                        info.blocks,
                        info.blocks_free,
                        info.blocks_avail,
                    ),
                    _ => dav::Quota::default(),
                };
                (entries, quota)
            },
            Transport::Dav { client, user, password } => {
                let method = reqwest::Method::from_bytes(b"PROPFIND").map_err(|_| "invalid")?;
                let request=client.request(method,url.clone()).header("Depth","1").header("Content-Type","application/xml")
                    .body(r#"<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getetag/><d:quota-available-bytes/><d:quota-used-bytes/></d:prop></d:propfind>"#);
                let mut response = send(request, user, password).await?;
                if response.status().as_u16() != 207 {
                    return Err("connection");
                }
                let (tx, rx) = tokio::sync::mpsc::channel(4);
                let base = url.clone();
                let parser = tokio::task::spawn_blocking(move || {
                    dav::parse_stream(&base, dav::Body::new(rx))
                });
                let mut remaining = 256 * 1024 * 1024_usize;
                'read: while let Some(chunk) = response.chunk().await.map_err(|_| "connection")? {
                    remaining = remaining.checked_sub(chunk.len()).ok_or("limit")?;
                    for block in chunk.chunks(32768) {
                        if tx.send(block.to_vec()).await.is_err() {
                            break 'read;
                        }
                    }
                }
                drop(tx);
                parser.await.map_err(|_| "connection")??
            },
        };
        // A big listing can take tens of milliseconds to sort, encode and
        // snapshot. Commit the new generation only once the worker has finished.
        let profile = self.profile.clone();
        let relative = url
            .path()
            .strip_prefix(self.stack.first().unwrap_or(&url).path())
            .map(|p| decode(p.trim_end_matches('/')))
            .transpose()?;
        let back = !self.stack.is_empty();
        let (rows,url,view)=tokio::task::spawn_blocking(move ||{
            if url.scheme() != "sftp" {
                rows.sort_by(|a,b|b.directory.cmp(&a.directory).then_with(||a.label.cmp(&b.label)));
            }
            let smb=url.scheme()=="smb";
            let items:Vec<_>=rows.iter().map(|r|{
                let guarded=r.change_tag().is_some() || (smb && !r.directory && smb::valid_component(&r.label));
                json!({"label":r.label,"folder":r.directory,"guarded":guarded})
            }).collect();
            let space=if quota.available.is_some() || quota.used.is_some() {"available"}else{"unsupported"};
            let caps=if url.scheme()=="s3" {s3::caps(!profile.1.is_empty())}
                else {json!({"caseSensitive":if smb {Some(false)} else {None}})};
            let mut view=json!({"space":space,"scheme":url.scheme(),"recovery":recovery,"caps":caps,
                "skipped":skipped,"back":back,"available":quota.available.map(|v|v.to_string()),
                "used":quota.used.map(|v|v.to_string())});
            view["items"]=Value::Array(items);
            if let Some(path)=relative {
                if super::places::record(&profile.0,&profile.1,&path,&view).is_err(){
                    view["warning"]=json!("profile");
                }
            }
            (rows,url,view)
        }).await.map_err(|_|"connection")?;
        self.smb_pending = None;
        self.entries = rows;
        self.stack.push(url);
        Ok(view)
    }
}

#[cfg(feature = "native-sftp")]
mod space;
#[cfg(feature = "native-sftp")]
use space::sftp_space;

fn children(url: &Url, names: Vec<(String, bool)>) -> Result<Vec<Entry>> {
    if names.len() > MAX_ROWS {
        return Err("limit");
    }
    let mut entries = Vec::with_capacity(names.len());
    for (label, directory) in names {
        if !valid_name(&label) {
            continue;
        }
        let mut child = url.clone();
        child.path_segments_mut().map_err(|_| "invalid")?.pop_if_empty().push(&label);
        if directory {
            child.path_segments_mut().map_err(|_| "invalid")?.push("");
        }
        entries.push(Entry {
            label,
            url: child,
            directory,
            etag: None,
            listed_size: None,
            confirmed_file: false,
        });
    }
    Ok(entries)
}
fn conditional(request: reqwest::RequestBuilder, etag: Option<&str>) -> reqwest::RequestBuilder {
    if let Some(tag) = etag { request.header("If-Match", tag) } else { request }
}
fn strong_tag(tag: &str) -> Option<String> {
    let tag = tag.trim();
    let body = tag.strip_prefix('"')?.strip_suffix('"')?;
    (!body.contains('"') && !body.chars().any(char::is_control)).then(|| tag.to_owned())
}
async fn send(
    request: reqwest::RequestBuilder,
    user: &str,
    password: &str,
) -> Result<reqwest::Response> {
    crate::protocol::clear();
    let request = if user.is_empty() { request } else { request.basic_auth(user, Some(password)) };
    let response =
        request.send().await.map_err(|e| if e.is_timeout() { "timeout" } else { "connection" })?;
    let failure =
        |code| Err(crate::protocol::status("HTTP", u32::from(response.status().as_u16()), code));
    match response.status().as_u16() {
        401 | 403 => failure("signIn"),
        404 => failure("missingFolder"),
        423 => failure("locked"),
        507 => failure("noSpace"),
        _ => Ok(response),
    }
}

mod auth;
pub mod bridge;
mod dav;
mod flow;
mod ftp;
#[cfg(feature = "native-sftp")]
mod jump;
mod link;
#[cfg(feature = "native-sftp")]
mod pipeline;
mod tls;
pub use ftp::CertificateChoice;
mod smb;
mod transfer;
pub use auth::forget;
pub use transfer::pump;

#[cfg(feature = "native-sftp")]
struct SftpLogin {
    hops: Vec<jump::Hop>,
    read_flow: Arc<flow::Flow>,
    preview_flow: Arc<flow::Flow>,
    windows: crate::routes::Windows,
    lease: Arc<crate::admission::HostLease>,
    user: String,
    password: SessionSecret,
    agent: bool,
    pinned: Arc<std::sync::OnceLock<keys::PublicKey>>,
}
#[cfg(feature = "native-sftp")]
impl SftpLogin {
    async fn open(&self, url: &Url) -> Result<(client::Handle<KnownHost>, Arc<SftpSession>)> {
        self.open_with_choice(url, None).await
    }

    async fn open_with_choice(
        &self,
        url: &Url,
        choice: Option<CertificateChoice>,
    ) -> Result<(client::Handle<KnownHost>, Arc<SftpSession>)> {
        let user = self.user.as_str();
        let password = &*self.password;
        let agent = self.agent;
        let host = url.host_str().ok_or("invalid")?.trim_matches(['[', ']']).to_owned();
        let port = url.port().unwrap_or(22);
        let check = host.clone();
        let known = tokio::task::spawn_blocking(move || auth::known_keys(&check, port))
            .await
            .map_err(|_| "hostKey")??;
        let first = known.is_empty();
        if first && choice.is_none() {
            return Err("hostKey");
        }
        let config = client::Config {
            // Small READ requests and window updates must not wait for a delayed TCP ACK.
            nodelay: true,
            preferred: auth::ssh_preferences(),
            keepalive_interval: Some(Duration::from_secs(15)),
            keepalive_max: 3,
            ..Default::default()
        };
        let reservation = self.lease.ssh()?;
        let config = Arc::new(config);
        let (socket, link, parent) = jump::route(&self.hops, &host, port, config.clone()).await?;
        self.read_flow.set_link(link);
        self.preview_flow.set_link(link);
        let mut handle = client::connect_stream(
            config,
            socket,
            KnownHost {
                _parent: parent,
                _transport: reservation,
                known,
                choice,
                seen: self.pinned.clone(),
            },
        )
        .await
        .map_err(|e| {
            if matches!(e, russh::Error::UnknownKey) { "hostKey" } else { "connection" }
        })?;
        if first {
            let key = self.pinned.get().ok_or("hostKey")?.clone();
            tokio::task::spawn_blocking(move || auth::remember_key(&host, port, &key))
                .await
                .map_err(|_| "hostKey")??;
        }
        if agent {
            auth::agent(&mut handle, user).await?;
        } else if !handle
            .authenticate_password(user.to_owned(), password)
            .await
            .map_err(|_| "connection")?
            .success()
        {
            return Err("signIn");
        }
        let channel = handle.channel_open_session().await.map_err(|_| "connection")?;
        channel.request_subsystem(true, "sftp").await.map_err(|_| "connection")?;
        let session = SftpSession::new(channel.into_stream()).await.map_err(|_| "connection")?;

        session.set_timeout(link.seconds(10)).await;
        Ok((handle, Arc::new(session)))
    }
}
