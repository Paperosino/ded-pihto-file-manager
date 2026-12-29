//! Local protocol fixture. No system sshd, real accounts, or home configuration.
use hics_fm_storage::native::Browser;
use russh::keys;
use russh::{
    Channel, ChannelId,
    server::{self, Auth, Msg, Session},
};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status,
    StatusCode,
};
use std::{sync::Arc, time::Duration};
use zeroize::Zeroizing;

use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
static WRITE_PENDING: tokio::sync::Notify = tokio::sync::Notify::const_new();
static WRITE_RELEASE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static DID_CLEAN: tokio::sync::Notify = tokio::sync::Notify::const_new();
static SAVED: std::sync::Mutex<Option<(String, Vec<u8>)>> = std::sync::Mutex::new(None);
static REMOVED: AtomicUsize = AtomicUsize::new(0);
static SPACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
const HALF: u64 = 512 * 1024;
static RESUMED_AT: AtomicUsize = AtomicUsize::new(0);
static PASSWORDS: AtomicUsize = AtomicUsize::new(0);
static LIST_STARTED: tokio::sync::Notify = tokio::sync::Notify::const_new();
static LIST_ENDED: tokio::sync::Notify = tokio::sync::Notify::const_new();
static LIST_INFLIGHT: AtomicUsize = AtomicUsize::new(0);
static MODE: AtomicUsize = AtomicUsize::new(0);
static REFUSED: AtomicUsize = AtomicUsize::new(0);
static DOWN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

static FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLOSED: tokio::sync::Notify = tokio::sync::Notify::const_new();
static PROBES: AtomicUsize = AtomicUsize::new(0);
// SSH channels in one connection share the same remote namespace.
type Files = Arc<tokio::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>>;
struct TestPeer(Option<Channel<Msg>>, keys::PublicKey, Option<Files>);

struct Listing {
    read_case: usize,
    peer: server::Handle,
    files: Files,
    folder: bool,
    done: bool,
}
type Reply<T> = std::result::Result<T, StatusCode>;

type TestResult = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>;

impl server::Handler for TestPeer {
    type Error = russh::Error;
    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> std::result::Result<Auth, Self::Error> {
        PASSWORDS.fetch_add(1, SeqCst);
        Ok(if user == "fixture" && password == "local-fixture" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> std::result::Result<Auth, Self::Error> {
        Ok(if user == "agent-fixture" && key.public_key == &self.1 {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        self.0 = Some(channel);
        reply.accept().await;
        Ok(())
    }
    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if name == "sftp"
            && let Some(ch) = self.0.take()
        {
            session.channel_success(id)?;
            russh_sftp::server::run(ch.into_stream(), Listing::new(session.handle(), &mut self.2))
                .await;
            return Ok(());
        }
        session.channel_failure(id)?;
        Ok(())
    }
}
impl Listing {
    fn new(peer: server::Handle, namespace: &mut Option<Files>) -> Self {
        let read_case = MODE.load(SeqCst);
        if let Some(files) = namespace {
            return Self { read_case, peer, files: files.clone(), folder: false, done: false };
        }
        let data = match MODE.load(SeqCst) {
            0 | 80..=83 => b"local preview".to_vec(),
            4 => {
                let mut data = payload();
                data[0] ^= 1;
                data
            },
            _ => payload(),
        };
        let mut files = std::collections::BTreeMap::from([("/docs/read me.txt".into(), data)]);
        if (80..=83).contains(&read_case) {
            files.insert("/docs/target.txt".into(), b"previous".to_vec());
        }
        if let Ok(mut saved) = SAVED.lock()
            && let Some((path, bytes)) = saved.take()
        {
            files.insert(path, bytes);
        }
        let files = Arc::new(tokio::sync::Mutex::new(files));
        *namespace = Some(files.clone());
        Self { read_case, peer, files, folder: false, done: false }
    }
    fn attrs(data: &[u8]) -> FileAttributes {
        let mut a = FileAttributes::default();
        a.set_dir(false);
        a.set_regular(true);
        a.size = Some(data.len() as u64);
        a
    }
}
impl russh_sftp::server::Handler for Listing {
    type Error = StatusCode;
    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }
    async fn init(
        &mut self,
        _: u32,
        _: std::collections::HashMap<String, String>,
    ) -> Reply<russh_sftp::protocol::Version> {
        let mut version = russh_sftp::protocol::Version::new();
        if SPACE.load(SeqCst) {
            version.extensions.insert("statvfs@openssh.com".into(), "2".into());
        }
        match self.read_case {
            80 => {
                version.extensions.insert("posix-rename@openssh.com".into(), "1".into());
            },
            81 | 83 => {
                version.extensions.insert("hardlink@openssh.com".into(), "1".into());
            },
            _ => {},
        }
        Ok(version)
    }
    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Reply<russh_sftp::protocol::Packet> {
        if request == "posix-rename@openssh.com" || request == "hardlink@openssh.com" {
            let mut bytes = data.as_slice();
            let mut path = || {
                let mut len = [0; 4];
                std::io::Read::read_exact(&mut bytes, &mut len).map_err(|_| StatusCode::Failure)?;
                let n = u32::from_be_bytes(len) as usize;
                let (part, rest) = bytes.split_at_checked(n).ok_or(StatusCode::Failure)?;
                bytes = rest;
                String::from_utf8(part.to_vec()).map_err(|_| StatusCode::Failure)
            };
            let old = path()?;
            let new = path()?;
            assert!(bytes.is_empty());
            let mut files = self.files.lock().await;
            let value = if request == "posix-rename@openssh.com" {
                assert_eq!(self.read_case, 80);
                files.remove(&old).ok_or(StatusCode::Failure)?
            } else {
                assert!(new.starts_with("/docs/HICS-backup-"));
                files.get(&old).ok_or(StatusCode::Failure)?.clone()
            };
            files.insert(new, value);
            return Ok(russh_sftp::protocol::Packet::Status(success(id)));
        }
        if request != "statvfs@openssh.com" || data != b"\0\0\0\x06/docs/" {
            return Err(StatusCode::OpUnsupported);
        }
        if std::env::var_os("HICS_SFTP_GUI_CASE").is_some() {
            tokio::time::sleep(Duration::from_millis(900)).await;
        }
        let data = [8192u64, 4096, 100, 30, 20, 200, 100, 80, 1, 0, 255]
            .into_iter()
            .flat_map(u64::to_be_bytes)
            .collect();
        Ok(russh_sftp::protocol::Packet::ExtendedReply(russh_sftp::protocol::ExtendedReply {
            id,
            data,
        }))
    }
    async fn opendir(&mut self, id: u32, path: SftpString) -> Reply<Handle> {
        if path != "/docs/"
            && !(std::env::var_os("HICS_GVFS_GUI_CASE").is_some()
                && matches!(path.to_str().map_err(|_| StatusCode::Failure)?, "/" | "/docs"))
        {
            return Err(StatusCode::NoSuchFile);
        }
        self.done = false;
        Ok(Handle { id, handle: path.into() })
    }
    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Reply<Name> {
        if MODE.load(SeqCst) == 93 {
            LIST_INFLIGHT.fetch_add(1, SeqCst);
            LIST_STARTED.notify_one();
            LIST_ENDED.notified().await;
            LIST_INFLIGHT.fetch_sub(1, SeqCst);
            return Err(StatusCode::Eof);
        }
        if self.done {
            return Err(StatusCode::Eof);
        }
        self.done = true;
        if handle.as_bytes() == b"/" && std::env::var_os("HICS_GVFS_GUI_CASE").is_some() {
            let mut attrs = FileAttributes::default();
            attrs.set_dir(true);
            return Ok(Name { id, files: vec![File::new("docs", attrs)] });
        }
        let mut files: Vec<_> = self
            .files
            .lock()
            .await
            .iter()
            .map(|(path, data)| File::new(&path[6..], Self::attrs(data)))
            .collect();
        if self.folder {
            files.push(File::dummy("new folder"));
        }
        Ok(Name { id, files })
    }
    async fn open(
        &mut self,
        id: u32,
        filename: SftpString,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Reply<Handle> {
        let filename = filename.into_string().map_err(|_| StatusCode::Failure)?;
        let mut files = self.files.lock().await;
        if flags.bits() == (OpenFlags::READ | OpenFlags::WRITE).bits()
            && files.contains_key(&filename)
        {
            return Ok(Handle { id, handle: filename.into() });
        }
        if flags.contains(OpenFlags::WRITE) {
            if !flags.contains(OpenFlags::EXCLUDE | OpenFlags::CREATE)
                || !filename.starts_with("/docs/.hics-")
                || files.contains_key(&filename)
            {
                return Err(StatusCode::Failure);
            }
            files.insert(filename.clone(), vec![]);
        }
        if !files.contains_key(&filename) {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Handle { id, handle: filename.into() })
    }
    async fn stat(&mut self, id: u32, path: SftpString) -> Reply<Attrs> {
        if std::env::var_os("HICS_GVFS_GUI_CASE").is_none() {
            return Err(StatusCode::OpUnsupported);
        }
        self.lstat(id, path).await
    }
    async fn lstat(&mut self, id: u32, path: SftpString) -> Reply<Attrs> {
        if std::env::var_os("HICS_GVFS_GUI_CASE").is_some()
            && matches!(path.to_str().map_err(|_| StatusCode::Failure)?, "/" | "/docs" | "/docs/")
        {
            let mut attrs = FileAttributes::default();
            attrs.set_dir(true);
            return Ok(Attrs { id, attrs });
        }
        self.fstat(id, path.into()).await
    }
    async fn remove(&mut self, id: u32, path: SftpString) -> Reply<Status> {
        let path = path.into_string().map_err(|_| StatusCode::Failure)?;
        if matches!(self.read_case, 81 | 83) && path == "/docs/target.txt" {
            let mut files = self.files.lock().await;
            assert!(files.keys().any(|k| k.starts_with("/docs/HICS-backup-")));
            files.remove(&path).ok_or(StatusCode::NoSuchFile)?;
            return Ok(success(id));
        }
        if !path.starts_with("/docs/.hics-") {
            return Err(StatusCode::Failure);
        }
        self.files.lock().await.remove(&path).ok_or(StatusCode::NoSuchFile)?;
        REMOVED.fetch_add(1, SeqCst);
        if MODE.load(SeqCst) == 17 {
            DID_CLEAN.notify_one();
        }
        Ok(success(id))
    }
    async fn fstat(&mut self, id: u32, h: SftpHandle) -> Reply<Attrs> {
        let h = String::from_utf8(h.into_bytes()).map_err(|_| StatusCode::Failure)?;
        if MODE.load(SeqCst) == 91 {
            std::future::pending::<()>().await;
        }
        Ok(Attrs {
            id,
            attrs: Self::attrs(self.files.lock().await.get(&h).ok_or(StatusCode::NoSuchFile)?),
        })
    }
    async fn read(&mut self, id: u32, h: SftpHandle, offset: u64, len: u32) -> Reply<Data> {
        let h = String::from_utf8(h.into_bytes()).map_err(|_| StatusCode::Failure)?;
        if MODE.load(SeqCst) == 92 {
            std::future::pending::<()>().await;
        }
        if len > 32768 {
            return Err(StatusCode::Failure);
        }
        // A timed-out channel can still drain queued READs. Never let it
        // consume a disconnect intended for the next independent test case.
        let mode = self.read_case;
        if mode != MODE.load(SeqCst) && matches!(mode, 1 | 3 | 5 | 7 | 9) {
            return Err(StatusCode::ConnectionLost);
        }
        if mode == 5 && offset >= 65536 {
            MODE.store(6, SeqCst);
            tokio::time::sleep(Duration::from_secs(12)).await;
        }
        if mode == 2 && offset == HALF {
            RESUMED_AT.store(usize::try_from(offset).map_err(|_| StatusCode::Failure)?, SeqCst);
        }
        if matches!(mode, 1 | 3 | 7 | 9) && offset >= if mode == 1 { HALF } else { 65536 } {
            if mode == 1 && offset != HALF {
                return Err(StatusCode::Failure);
            }
            MODE.store(mode + 1, SeqCst);
            if mode == 1 {
                DOWN.set(std::time::Instant::now() + Duration::from_secs(5))
                    .map_err(|_| StatusCode::Failure)?;
            }
            self.peer
                .disconnect(russh::Disconnect::ByApplication, "fixture".into(), String::new())
                .await
                .map_err(|_| StatusCode::Failure)?;
            return Err(StatusCode::ConnectionLost);
        }
        let files = self.files.lock().await;
        let bytes = files.get(&h).ok_or(StatusCode::NoSuchFile)?;
        let start = usize::try_from(offset).map_err(|_| StatusCode::Failure)?;
        if start >= bytes.len() {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data: bytes[start..bytes.len().min(start + len as usize)].to_vec() })
    }
    async fn write(&mut self, id: u32, h: SftpHandle, offset: u64, data: Vec<u8>) -> Reply<Status> {
        let h = String::from_utf8(h.into_bytes()).map_err(|_| StatusCode::Failure)?;
        let mut files = self.files.lock().await;
        let file = files.get_mut(&h).ok_or(StatusCode::NoSuchFile)?;
        if file.len() as u64 != offset || data.len() > 32768 {
            return Err(StatusCode::Failure);
        }
        let mode = MODE.load(SeqCst);
        if mode == 15 && offset >= 65536 {
            return Err(StatusCode::PermissionDenied);
        }
        file.extend(data);
        // Hold exactly one response. Additional pipelined writes can already be queued.
        if mode == 17 && offset == 65536 {
            WRITE_PENDING.notify_one();
            WRITE_RELEASE.notified().await;
        }
        if matches!(mode, 11 | 13) && offset >= 65536 {
            MODE.store(mode + 1, SeqCst);
            let mut snapshot = file.clone();
            if mode == 13 {
                snapshot[0] ^= 1;
            }
            *SAVED.lock().map_err(|_| StatusCode::Failure)? = Some((h, snapshot));
            self.peer
                .disconnect(russh::Disconnect::ByApplication, "fixture".into(), String::new())
                .await
                .map_err(|_| StatusCode::Failure)?;
            return Err(StatusCode::ConnectionLost);
        }
        Ok(success(id))
    }
    async fn rename(&mut self, id: u32, old: SftpString, new: SftpString) -> Reply<Status> {
        let old = old.into_string().map_err(|_| StatusCode::Failure)?;
        let new = new.into_string().map_err(|_| StatusCode::Failure)?;
        let mut files = self.files.lock().await;
        if self.read_case == 83 {
            return Err(StatusCode::Failure);
        }
        if files.contains_key(&new) {
            return Err(StatusCode::Failure);
        }
        let bytes = files.remove(&old).ok_or(StatusCode::NoSuchFile)?;
        files.insert(new, bytes);
        Ok(success(id))
    }
    async fn mkdir(&mut self, id: u32, path: SftpString, _: FileAttributes) -> Reply<Status> {
        if self.folder || path != "/docs/new folder" {
            return Err(StatusCode::Failure);
        }
        self.folder = true;
        Ok(success(id))
    }
    async fn close(&mut self, id: u32, _: SftpHandle) -> Reply<Status> {
        Ok(success(id))
    }
}
fn payload() -> Vec<u8> {
    (0..=255_u8).collect::<Vec<_>>().repeat(4096)
}
fn success(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: String::new(),
        language_tag: String::new(),
    }
}

// Only the selected transport is frozen. Leave TCP open and count bursts of
// inbound traffic during idle periods, without inspecting encrypted data.
async fn relay(
    mut socket: tokio::net::TcpStream,
    mut peer: tokio::io::DuplexStream,
) -> std::io::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut input = [0; 8192];
    let mut output = [0; 8192];
    let mut last = std::time::Instant::now();
    loop {
        tokio::select! {
            read=socket.read(&mut input)=>{
                let n=read?;
                if n==0 { CLOSED.notify_one(); return Ok(()); }
                if FROZEN.load(SeqCst){
                    if last.elapsed()>Duration::from_secs(5) {
                        assert!((13..=17).contains(&last.elapsed().as_secs()));
                        PROBES.fetch_add(1,SeqCst);
                    }
                }else {peer.write_all(&input[..n]).await?;}
                last=std::time::Instant::now();
            }
            read=peer.read(&mut output)=>{
                let n=read?;
                if n==0{return Ok(());}
                if !FROZEN.load(SeqCst){socket.write_all(&output[..n]).await?;}
            }
        }
    }
}
async fn exercise() -> TestResult {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let url = format!("sftp://127.0.0.1:{port}/docs/");
    let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)?;
    let other = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)?;
    let write_key = |k: &keys::PrivateKey| -> TestResult {
        let path = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("test home")?)
            .join(".ssh/known_hosts");
        std::fs::write(path, format!("[127.0.0.1]:{port} {}\n", k.public_key().to_openssh()?))?;
        Ok(())
    };
    let mut config = server::Config::default();
    config.keys.push(key.clone());
    config.auth_rejection_time = Duration::from_millis(10);
    let config = Arc::new(config);
    let identity = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)?;
    let approved = identity.public_key().clone();
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("HOME")?);
    let mut rotated = server::Config::default();
    rotated.keys.push(other.clone());
    let rotated = Arc::new(rotated);
    let rotate = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let switch = rotate.clone();
    let server = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            if DOWN.get().is_some_and(|until| std::time::Instant::now() < *until) {
                REFUSED.fetch_add(1, SeqCst);
                continue;
            }
            let config = if switch.load(SeqCst) { rotated.clone() } else { config.clone() };
            let approved = approved.clone();
            if MODE.load(SeqCst) == 15 {
                let (peer, remote) = tokio::io::duplex(65536);
                tokio::spawn(relay(stream, peer));
                tokio::spawn(async move {
                    if let Ok(session) =
                        server::run_stream(config, remote, TestPeer(None, approved, None)).await
                    {
                        let _ = session.await;
                    }
                });
                continue;
            }
            let cancellation_probe = MODE.load(SeqCst) == 93;
            tokio::spawn(async move {
                if let Ok(session) =
                    server::run_stream(config, stream, TestPeer(None, approved, None)).await
                {
                    let _ = session.await;
                    if cancellation_probe {
                        LIST_ENDED.notify_one();
                    }
                }
            });
        }
    });
    if std::env::var_os("HICS_BRIDGE_CASE").is_some() {
        write_key(&key)?;
        return bridge_case(&url).await;
    }
    let socket = agent_address(&home);
    assert_eq!(std::env::var_os("SSH_AUTH_SOCK").as_deref(), Some(socket.as_os_str()));
    let mut agent = keys::agent::client::AgentClient::connect_uds(socket).await?;
    let digest = key.public_key().fingerprint(keys::HashAlg::Sha256).to_string();
    if let Some(output) = std::env::var_os("HICS_SFTP_GUI_CASE") {
        let public = key.public_key().to_openssh()?;
        let target = std::env::var_os("CARGO_TARGET_DIR").ok_or("missing target")?;
        let status = tokio::task::spawn_blocking(move || {
            std::process::Command::new("python3")
                .args(["-B", "scripts/batch-rename-smoke.py", "--flow", "sftp", "--binary"])
                .arg(std::path::PathBuf::from(target).join("debug/hics-fm-app"))
                .arg("--output")
                .arg(output)
                .arg("--locale")
                .arg(std::env::var("HICS_SFTP_LANG").unwrap_or_else(|_| "ru".into()))
                .env("HICS_SFTP_PORT", port.to_string())
                .env("HICS_SFTP_DIGEST", digest)
                .env("HICS_SFTP_PASSWORD", "local-fixture")
                .env("HICS_SFTP_PUBLIC", public)
                .status()
        })
        .await??;
        assert!(status.success());
        assert_eq!(PASSWORDS.load(SeqCst), 1);
        server.abort();
        return Ok(());
    }
    let login = |pass: &str| Browser::connect(&url, "fixture", Zeroizing::new(pass.to_string()));
    assert_eq!(
        login("local-fixture").await.err().map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    use hics_fm_storage::native::CertificateChoice;
    let challenge = CertificateChoice::default();
    let confirm = |choice| {
        Browser::login_with_certificate(
            &url,
            "fixture",
            Zeroizing::new("local-fixture".into()),
            false,
            false,
            choice,
        )
    };
    assert_eq!(
        confirm(challenge.clone()).await.err().map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    assert_eq!(challenge.fingerprint(), Some(digest.as_str()));
    assert_eq!(
        confirm(CertificateChoice::new("SHA256:wrong", false))
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    assert_eq!(PASSWORDS.load(SeqCst), 0);
    let (_, quota) = confirm(CertificateChoice::new(&digest, false)).await?;
    assert_eq!(quota["available"], "81920");
    assert_eq!(quota["used"], "286720");
    SPACE.store(false, SeqCst);
    let (_, missing) = login("local-fixture").await?;
    assert_eq!(missing["space"], "unsupported");
    assert!(missing["available"].is_null());
    SPACE.store(true, SeqCst);
    let local = home.join("data/hics-files/known_hosts");
    assert!(local.is_file());
    std::fs::remove_file(local)?;
    println!("PASS: first key, mismatch refusal, saved key, statvfs and unsupported fallback");
    write_key(&other)?;
    assert_eq!(
        login("local-fixture").await.err().map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    write_key(&key)?;
    assert_eq!(login("wrong").await.err().map(hics_fm_storage::StorageError::code), Some("signIn"));
    if std::env::var_os("HICS_SFTP_FREEZE").is_some() {
        MODE.store(15, SeqCst);
        let (mut browser, _) = login("local-fixture").await?;
        MODE.store(0, SeqCst);
        let before = PASSWORDS.load(SeqCst);
        let start = std::time::Instant::now();
        FROZEN.store(true, SeqCst);
        tokio::time::timeout(Duration::from_secs(66), CLOSED.notified()).await?;
        assert!((58..=65).contains(&start.elapsed().as_secs()));
        assert_eq!(PROBES.load(SeqCst), 3);
        assert_eq!(browser.select(0).await?["preview"], "local preview");
        assert_eq!(PASSWORDS.load(SeqCst), before + 1);
        println!(
            "PASS: frozen SFTP, three probes at 15s intervals, expired after {:?}, one reconnect on next preview",
            start.elapsed()
        );
        return Ok(());
    }
    for mode in 80..=83 {
        MODE.store(mode, SeqCst);
        let (mut browser, view) = login("local-fixture").await?;
        assert_eq!(view["items"][0]["label"], "read me.txt");
        assert_eq!(
            browser
                .create("rename", 0, "", "target.txt", None)
                .await
                .err()
                .map(hics_fm_storage::StorageError::code),
            Some("exists")
        );
        let result = browser.create("renameReplace", 0, "", "target.txt", None).await;
        if mode == 83 {
            assert_eq!(result.err().map(hics_fm_storage::StorageError::code), Some("sftpRecovery"));
            continue;
        }
        let listing = result?;
        let rows = listing["items"].as_array().ok_or("rows")?;
        assert_eq!(rows.len(), if mode == 80 { 1 } else { 2 });
        let i =
            rows.iter().position(|v| v["label"] == "target.txt").ok_or("missing replacement")?;
        assert_eq!(browser.select(i32::try_from(i)?).await?["preview"], "local preview");
        if mode != 80 {
            let backup = rows
                .iter()
                .position(|v| v["label"] == listing["backup"])
                .ok_or("missing backup")?;
            assert_eq!(browser.select(i32::try_from(backup)?).await?["preview"], "previous");
        }
    }
    MODE.store(0, SeqCst);
    println!("PASS: SFTP POSIX rename, hardlink backup, plain v3 and failed final rename");
    let absent = format!("{url}missing/");
    let (result, cause) = hics_fm_storage::protocol::diagnosed(Browser::connect(
        &absent,
        "fixture",
        Zeroizing::new("local-fixture".to_owned()),
    ))
    .await;
    assert_eq!(result.err().map(hics_fm_storage::StorageError::code), Some("missingFolder"));
    assert!(matches!(cause, Some(hics_fm_vfs::VfsError::Protocol { scheme: "SFTP", reason: 2 })));
    println!("PASS: SSH_FX_NO_SUCH_FILE retained as SFTP 2");
    MODE.store(93, SeqCst);
    // Match StorageModel::leave: cancel the operation through its token.
    let leave = tokio_util::sync::CancellationToken::new();
    let pending = tokio::spawn({
        let url = url.clone();
        let token = leave.clone();
        async move {
            let login =
                Browser::connect(&url, "fixture", Zeroizing::new("local-fixture".to_owned()));
            tokio::select! {
                _ = token.cancelled() => (),
                _ = login => panic!("READDIR finished before cancellation"),
            }
        }
    });
    tokio::time::timeout(Duration::from_secs(3), LIST_STARTED.notified()).await?;
    assert_eq!(LIST_INFLIGHT.load(SeqCst), 1);
    let cancelled = std::time::Instant::now();
    tokio::time::timeout(Duration::from_millis(100), async {
        leave.cancel();
        pending.await?;
        while LIST_INFLIGHT.load(SeqCst) > 0 {
            tokio::task::yield_now().await;
        }
        Ok::<_, tokio::task::JoinError>(())
    })
    .await??;
    assert!(cancelled.elapsed() <= Duration::from_millis(100));
    println!(
        "PASS: cancelled READDIR, peer observed transport close, zero in flight in {:?}",
        cancelled.elapsed()
    );
    MODE.store(0, SeqCst);
    let (mut browser, view) = login("local-fixture").await?;
    assert_eq!(view["items"][0]["label"], "read me.txt");
    assert_eq!(browser.select(0).await?["preview"], "local preview");
    let dest = home.join("downloads");
    std::fs::create_dir(&dest)?;
    let folder = format!("file://{}", dest.display());
    let local = home.join("source");
    let bytes = vec![0xbd; 102400];
    std::fs::write(&local, &bytes)?;
    let source = format!("file://{}", local.display());
    let replaced = hics_fm_vfs::LocalIdentity {
        device_major: 0,
        device_minor: 0,
        inode: 0,
        mount_id: None,
        birth: None,
    };
    assert_eq!(
        browser
            .create("upload", -1, &source, "unexpected", Some(replaced))
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("changed")
    );
    assert_eq!(
        browser
            .create("upload", -1, &source, "../outside", None)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("invalidName")
    );
    browser.create("upload", -1, &source, "upload.bin", None).await?;
    browser.create("copy", 1, "", "z-copy", None).await?;
    assert_eq!(
        browser
            .create("upload", -1, &source, "upload.bin", None)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("exists")
    );
    browser.download(2, &folder).await?;
    assert_eq!(
        browser.download(2, &folder).await.err().map(hics_fm_storage::StorageError::code),
        Some("exists")
    );
    assert!(std::fs::read(dest.join("z-copy"))? == bytes);
    assert_eq!(
        browser.create("folder", -1, "", "new folder", None).await?["items"][0]["folder"],
        true
    );
    drop(browser);
    let use_agent =
        || Browser::login(&url, "agent-fixture", Zeroizing::new(String::new()), true, false);
    assert_eq!(use_agent().await.err().map(hics_fm_storage::StorageError::code), Some("agent"));
    agent.add_identity(&identity, &[]).await?;
    let (_, listing) = use_agent().await?;
    assert_eq!(listing["items"][0]["label"], "read me.txt");
    MODE.store(1, SeqCst);
    let (mut recovered, _) = use_agent().await?;
    let path = dest.join("read me.txt");
    let mut attempts = 0;
    tokio::time::timeout(
        Duration::from_secs(45),
        recovered.download_reporting(0, &folder, || {
            attempts += 1;
        }),
    )
    .await??;
    assert!((1..=5).contains(&attempts));
    assert_eq!(MODE.load(SeqCst), 2);
    assert!(REFUSED.load(SeqCst) > 0);
    assert_eq!(RESUMED_AT.load(SeqCst), payload().len() / 2);
    assert_eq!(Sha256::digest(std::fs::read(&path)?), Sha256::digest(payload()));
    assert_eq!(
        recovered.download(0, &folder).await.err().map(hics_fm_storage::StorageError::code),
        Some("exists")
    );
    std::fs::remove_file(&path)?;
    MODE.store(3, SeqCst);
    drop(recovered);
    let (mut changed, _) = login("local-fixture").await?;
    assert_eq!(
        changed.download(0, &folder).await.err().map(hics_fm_storage::StorageError::code),
        Some("changed")
    );
    hics_fm_test_fs::assert_absent!(path);
    println!(
        "PASS: 50% offset, five-second SFTP outage, {} refused connections, SHA-256, changed prefix refused",
        REFUSED.load(SeqCst)
    );
    MODE.store(5, SeqCst);
    drop(changed);
    let (mut stalled, _) = login("local-fixture").await?;
    attempts = 0;
    stalled.download_reporting(0, &folder, || attempts += 1).await?;
    assert_eq!(attempts, 1);
    assert_eq!(Sha256::digest(std::fs::read(&path)?), Sha256::digest(payload()));
    std::fs::remove_file(&path)?;
    MODE.store(7, SeqCst);
    drop(stalled);
    let (mut cancelled, _) = use_agent().await?;
    let interrupt = tokio::sync::Notify::new();
    tokio::select! {
        _=interrupt.notified()=>{},
        result=cancelled.download_reporting(0,&folder,||interrupt.notify_one())=>return Err(format!("expected cancellation, got {result:?}").into()),
    }
    hics_fm_test_fs::assert_absent!(path);
    MODE.store(11, SeqCst);
    drop(cancelled);
    let (mut uploader, _) = use_agent().await?;
    attempts = 0;
    let view = uploader
        .create_reporting("upload", -1, &source, "restored.bin", None, |_| attempts += 1)
        .await?;
    assert_eq!(attempts, 1);
    assert_eq!(view["items"][1]["label"], "restored.bin");
    uploader.download(1, &folder).await?;
    assert_eq!(Sha256::digest(std::fs::read(dest.join("restored.bin"))?), Sha256::digest(&bytes));
    MODE.store(13, SeqCst);
    assert_eq!(
        uploader
            .create("upload", -1, &source, "changed.bin", None)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("changed")
    );
    assert_eq!(REMOVED.load(SeqCst), 0);
    MODE.store(15, SeqCst);
    assert_eq!(
        uploader
            .create("upload", -1, &source, "denied.bin", None)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("transfer")
    );
    assert_eq!(REMOVED.load(SeqCst), 1);
    MODE.store(17, SeqCst);
    tokio::select! {
        _=WRITE_PENDING.notified()=>{},
        result=uploader.create("upload",-1,&source,"cancel.bin",None)=>return Err(format!("expected interrupted write: {result:?}").into()),
    }
    WRITE_RELEASE.notify_one();
    tokio::time::timeout(Duration::from_secs(5), DID_CLEAN.notified()).await?;
    assert_eq!(REMOVED.load(SeqCst), 2);
    println!(
        "PASS: SFTP upload lost acknowledgement, digest, changed prefix, cleanup after refusal and cancellation"
    );
    MODE.store(9, SeqCst);
    drop(uploader);
    let (mut recheck, _) = use_agent().await?;
    rotate.store(true, SeqCst);
    let before = PASSWORDS.load(SeqCst);
    assert_eq!(
        login("local-fixture").await.err().map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    assert_eq!(PASSWORDS.load(SeqCst), before);
    attempts = 0;
    assert_eq!(
        recheck
            .download_reporting(0, &folder, || attempts += 1)
            .await
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("hostKey")
    );
    assert_eq!(attempts, 1);
    hics_fm_test_fs::assert_absent!(path);
    println!("PASS: stalled READ, cancellation and host key revalidation");
    server.abort();
    Ok(())
}

// Preserve a UTF-8 bind address for ssh-agent's textual startup message.
// Use a byte-valued alias for the actual client, including reconnects.
fn agent_address(home: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    home.join(std::ffi::OsStr::from_bytes(b"agent-\xff.sock"))
}

fn main() -> TestResult {
    hics_fm_storage::StoragePaths::from_environment()?.install()?;
    if std::env::var_os("HICS_ISOLATED_SFTP").is_some() {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("test home")?);
        if !home.starts_with("/var/tmp/dpfm") || !home.join(".sftp-test").is_file() {
            return Err("isolated fixture only".into());
        }
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async { tokio::time::timeout(Duration::from_secs(75), exercise()).await? });
    }
    let root = tempfile::tempdir_in("/var/tmp/dpfm")?;
    std::fs::create_dir(root.path().join(".ssh"))?;
    std::fs::File::create_new(root.path().join(".sftp-test"))?;
    let socket = root.path().join("agent.sock");
    let address = agent_address(root.path());
    std::os::unix::fs::symlink(&socket, &address)?;
    let mut agent = std::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&socket)
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    let ready = std::io::BufRead::read_line(
        &mut std::io::BufReader::new(agent.stdout.take().ok_or("missing pipe")?),
        &mut String::new(),
    )?;
    if ready == 0 {
        return Err("agent startup failed".into());
    }
    let output = std::process::Command::new(std::env::current_exe()?)
        .env("SSH_AUTH_SOCK", address)
        .env("HOME", root.path())
        .env("XDG_DATA_HOME", root.path().join("data"))
        .env("HICS_ISOLATED_SFTP", "1")
        .output();
    agent.kill()?;
    agent.wait()?;
    let output = output?;
    for stream in [&output.stdout, &output.stderr] {
        assert!(
            !String::from_utf8_lossy(stream).contains("local-fixture"),
            "credential in SFTP output"
        );
    }
    std::io::Write::write_all(&mut std::io::stdout(), &output.stdout)?;
    std::io::Write::write_all(&mut std::io::stderr(), &output.stderr)?;
    assert!(output.status.success());
    println!(
        "PASS: isolated SSH host verification, SFTP authentication, agent, preview, upload, copy, download and no-clobber"
    );
    Ok(())
}

async fn bridge_case(url: &str) -> TestResult {
    use std::os::unix::fs::MetadataExt;
    let login = || Browser::connect(url, "fixture", Zeroizing::new("local-fixture".to_owned()));
    use hics_fm_storage::native::bridge::cleanup;
    cleanup();
    let mode = std::env::var("HICS_BRIDGE_CASE")?;
    if mode == "reap" {
        assert!(std::fs::read_dir("/run/user/0/hics-fm")?.next().is_none());
        return Ok(());
    }
    let (mut one, _) = login().await?;
    if mode == "uri" || mode == "local" {
        let exported = one.open_external(0).await?;
        let expected = if mode == "uri" {
            assert!(exported.is_none());
            format!("{url}read%20me.txt")
        } else {
            let path = exported.ok_or("expected local bridge")?;
            assert_eq!(tokio::fs::read(&path).await?, b"local preview");
            path.to_str().ok_or("non-UTF8 path")?.to_owned()
        };
        let received = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Ok(value) = tokio::fs::read_to_string("/run/handler-result").await {
                    break value;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert_eq!(received, expected);
        println!("PASS: desktop {mode} argument matched");
        return Ok(());
    }
    if mode == "missing" {
        assert_eq!(
            one.export_read_only(0).await.map_err(hics_fm_storage::StorageError::code),
            Err("bridgeUnavailable")
        );
        assert_eq!(one.select(0).await?["preview"], "local preview");
        return Ok(());
    }
    let (mut two, _) = login().await?;
    let path = one.export_read_only(0).await?;
    let other = two.export_read_only(0).await?;
    let dir = path.parent().ok_or("no parent")?.to_owned();
    let other_dir = other.parent().ok_or("no parent")?.to_owned();
    assert_ne!(dir, other_dir);
    assert_eq!(dir.parent(), Some(std::path::Path::new("/run/user/0/hics-fm")));
    assert_eq!(dir.file_name().ok_or("name")?.len(), 36);
    assert_eq!(tokio::fs::metadata(&dir).await?.mode() & 0o777, 0o700);
    let read = |file: std::path::PathBuf| async move {
        let result = tokio::process::Command::new("/usr/bin/cat").arg(file).output().await?;
        assert!(result.status.success(), "{result:?}");
        assert_eq!(result.stdout, b"local preview");
        Ok::<(), std::io::Error>(())
    };
    if mode == "lookup" {
        MODE.store(91, SeqCst);
        let now = std::time::Instant::now();
        assert_eq!(
            tokio::fs::metadata(&path).await.err().ok_or("lookup succeeded")?.kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(now.elapsed() < Duration::from_secs(5));
        println!("PASS: unavailable lookup {:?}", now.elapsed());
        return Ok(());
    }
    if mode == "read" {
        MODE.store(92, SeqCst);
        let now = std::time::Instant::now();
        assert!(tokio::fs::read(&path).await.is_err());
        assert!(now.elapsed() < Duration::from_secs(20));
        println!("PASS: frozen read {:?}", now.elapsed());
        return Ok(());
    }
    read(path.clone()).await?;
    if mode == "crash" {
        std::fs::write("/run/ready", b"ready")?;
        std::future::pending::<()>().await;
    }
    if mode == "idle" {
        tokio::time::timeout(Duration::from_secs(3), async {
            while tokio::fs::try_exists(&dir).await.unwrap_or(true) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await?;
        println!("PASS: accelerated idle expiry");
        return Ok(());
    }
    assert!(tokio::fs::write(&path, b"forbidden").await.is_err());
    read(other.clone()).await?;
    drop(one);
    let wait = |path: std::path::PathBuf| async move {
        tokio::time::timeout(Duration::from_secs(4), async {
            while tokio::fs::try_exists(&path).await.unwrap_or(true) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
    };
    wait(dir).await?;
    read(other).await?;
    drop(two);
    wait(other_dir).await?;
    println!("PASS: two private SFTP mounts, external cat, write refusal and independent release");
    Ok(())
}
