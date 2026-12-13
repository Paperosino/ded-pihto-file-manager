//! Local protocol fixture. No system sshd, real accounts, or home configuration.
use hics_fm_storage::native::Browser;
use russh::keys;
use russh::{
    Channel, ChannelId,
    server::{self, Auth, Msg, Session},
};
use russh_sftp::protocol::{
    Data, File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
};
use std::{sync::Arc, time::Duration};
use zeroize::Zeroizing;

#[derive(Default)]
struct TestPeer(Option<Channel<Msg>>);

impl server::Handler for TestPeer {
    type Error = russh::Error;
    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> std::result::Result<Auth, Self::Error> {
        Ok(if user == "fixture" && password == "local-fixture" {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        _: &mut Session,
    ) -> std::result::Result<bool, Self::Error> {
        self.0 = Some(channel);
        Ok(true)
    }
    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if name == "sftp" {
            if let Some(ch) = self.0.take() {
                session.channel_success(id)?;
                russh_sftp::server::run(ch.into_stream(), Listing(false)).await;
                return Ok(());
            }
        }
        session.channel_failure(id)?;
        Ok(())
    }
}

struct Listing(bool);
impl russh_sftp::server::Handler for Listing {
    type Error = StatusCode;
    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }
    async fn opendir(&mut self, id: u32, path: String) -> std::result::Result<Handle, StatusCode> {
        if path != "/docs/" {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Handle { id, handle: path })
    }
    async fn readdir(&mut self, id: u32, _: String) -> std::result::Result<Name, StatusCode> {
        if self.0 {
            return Err(StatusCode::Eof);
        }
        self.0 = true;
        let mut entry = File::dummy("read me.txt");
        entry.attrs.set_dir(false);
        entry.attrs.set_regular(true);
        Ok(Name { id, files: vec![entry] })
    }
    async fn open(
        &mut self,
        id: u32,
        filename: String,
        _: OpenFlags,
        _: FileAttributes,
    ) -> std::result::Result<Handle, StatusCode> {
        if filename != "/docs/read me.txt" {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(Handle { id, handle: filename })
    }
    async fn read(
        &mut self,
        id: u32,
        _: String,
        offset: u64,
        _: u32,
    ) -> std::result::Result<Data, StatusCode> {
        if offset != 0 {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data: b"local preview".to_vec() })
    }
    async fn close(&mut self, id: u32, _: String) -> std::result::Result<Status, StatusCode> {
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}

type TestResult = std::result::Result<(), Box<dyn std::error::Error + Send + Sync>>;

async fn exercise() -> TestResult {
    use keys::ssh_key::rand_core::OsRng;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let url = format!("sftp://127.0.0.1:{port}/docs/");
    let key = keys::PrivateKey::random(&mut OsRng, keys::Algorithm::Ed25519)?;
    let other = keys::PrivateKey::random(&mut OsRng, keys::Algorithm::Ed25519)?;
    let write_key = |k: &keys::PrivateKey| -> TestResult {
        let path = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("test home")?)
            .join(".ssh/known_hosts");
        std::fs::write(path, format!("[127.0.0.1]:{port} {}\n", k.public_key().to_openssh()?))?;
        Ok(())
    };
    let config = Arc::new(server::Config {
        keys: vec![key.clone()],
        auth_rejection_time: Duration::from_millis(10),
        ..Default::default()
    });
    let server = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let config = config.clone();
            tokio::spawn(async move {
                if let Ok(session) = server::run_stream(config, stream, TestPeer::default()).await {
                    let _ = session.await;
                }
            });
        }
    });
    let login =
        |pass: &str| Browser::connect(&url, "fixture".into(), Zeroizing::new(pass.to_string()));
    assert_eq!(login("local-fixture").await.err(), Some("hostKey"));
    write_key(&other)?;
    assert_eq!(login("local-fixture").await.err(), Some("hostKey"));
    write_key(&key)?;
    assert_eq!(login("wrong").await.err(), Some("signIn"));
    let (mut browser, view) = login("local-fixture").await?;
    assert_eq!(view["items"][0]["label"], "read me.txt");
    assert_eq!(browser.select(0).await?["preview"], "local preview");
    drop(browser);
    server.abort();
    Ok(())
}

fn main() -> TestResult {
    if std::env::var_os("HICS_ISOLATED_SFTP").is_some() {
        let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("test home")?);
        if !home.starts_with("/var/tmp/dpfm") || !home.join(".sftp-test").is_file() {
            return Err("isolated fixture only".into());
        }
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async { tokio::time::timeout(Duration::from_secs(12), exercise()).await? });
    }
    let root = tempfile::tempdir_in("/var/tmp/dpfm")?;
    std::fs::create_dir(root.path().join(".ssh"))?;
    std::fs::File::create_new(root.path().join(".sftp-test"))?;
    let status = std::process::Command::new(std::env::current_exe()?)
        .env("HOME", root.path())
        .env("HICS_ISOLATED_SFTP", "1")
        .status()?;
    assert!(status.success());
    println!("PASS: isolated SSH host verification, SFTP authentication, listing and preview");
    Ok(())
}
