//! Each operation owns both sockets. STOR is deliberately outside the retry machinery.
use super::*;
use std::{
    io::Read,
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use suppaftp::{FtpError, Mode, RustlsFtpStream as FtpStream, types::FileType};
mod listing;
pub(super) mod trust;
pub use trust::CertificateChoice;
const TIMEOUT: Duration = Duration::from_secs(10);

pub(super) struct Login {
    pub lease: Arc<crate::admission::HostLease>,
    pub choice: CertificateChoice,
    pub user: String,
    pub password: SessionSecret,
    pub pasv: AtomicBool,
}

// LOCK: Cancellation takes the active sockets exactly once while the worker replaces them.
type Sockets = Arc<Mutex<Option<Vec<TcpStream>>>>;
struct Close(Sockets);
impl Drop for Close {
    fn drop(&mut self) {
        let sockets = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        for socket in sockets.unwrap_or_default() {
            drop(socket.shutdown(Shutdown::Both));
        }
    }
}

impl Login {
    async fn run<T: Send + 'static>(
        &self,
        url: &Url,
        op: impl FnOnce(&mut FtpStream, link::Link) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let host =
            url.host_str().ok_or(crate::StorageError::Invalid)?.trim_matches(['[', ']']).to_owned();
        let choice = self.choice.clone();
        let tls = url.scheme() == "ftps";
        let implicit = tls && (choice.implicit || url.port() == Some(990));
        let port = url.port().unwrap_or(if implicit { 990 } else { 21 });
        let dir = decode(url.path())?;
        let user = self.user.clone();
        let password = self.password.0.clone();
        let pasv = self.pasv.load(Ordering::Relaxed);
        // LOCK: Cancellation takes the active sockets exactly once while the worker replaces them.
        let sockets = Arc::new(Mutex::new(Some(Vec::new())));
        let _close = Close(sockets.clone());
        let lease = self.lease.clone();
        let addr = tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| crate::StorageError::Timeout)?
            .map_err(|_| crate::StorageError::Offline)?
            .next()
            .ok_or(crate::StorageError::Offline)?;
        let (stream, link) =
            socket(addr, &sockets).await.map_err(|_| crate::StorageError::Connection)?;
        // A passive connect can still be pending when the control channel closes.
        let stop = tokio_util::sync::CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(crate::protocol::worker(move || {
            let _lease = lease;
            let ftp = if tls {
                secure(stream, &host, implicit, choice)?
            } else {
                FtpStream::connect_with_stream(stream).map_err(|_| crate::StorageError::Connection)?
            };
            let mut ftp = ftp.passive_stream_builder(move |endpoint| {
                runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = stop.cancelled() => Err(std::io::ErrorKind::ConnectionAborted.into()),
                        result = socket(SocketAddr::new(addr.ip(), endpoint.port()), &sockets) => result.map(|(stream,_)|stream),
                    }
                }).map_err(FtpError::ConnectionError)
            });
            ftp.set_mode(if pasv { Mode::Passive } else { Mode::ExtendedPassive });
            ftp.login(user.as_str(), password.as_str()).map_err(|e| reply(e, crate::StorageError::SignIn))?;
            ftp.cwd(&dir).map_err(|e| reply(e, crate::StorageError::MissingFolder))?;
            op(&mut ftp,link)
        }))
        .await
        .map_err(|_| crate::StorageError::Connection)?
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) async fn list(&self, url: &Url) -> Result<(Vec<(String, bool)>, usize)> {
        let (rows, skipped, pasv) = self
            .run(url, |ftp, _| {
                let mlsd = ftp.feat().is_ok_and(|features| {
                    features
                        .keys()
                        .any(|s| s.eq_ignore_ascii_case("MLST") || s.eq_ignore_ascii_case("MLSD"))
                });
                let list = |f: &mut FtpStream| if mlsd { f.mlsd(None) } else { f.list(None) };
                let (lines, pasv) = match list(ftp) {
                    Ok(lines) => (lines, false),
                    Err(FtpError::UnexpectedResponse(_)) => {
                        ftp.set_mode(Mode::Passive);
                        (list(ftp).map_err(|_| crate::StorageError::Connection)?, true)
                    },
                    Err(_) => return Err(crate::StorageError::Connection),
                };
                if lines.len() > MAX_ROWS {
                    return Err(crate::StorageError::Limit);
                }
                let mut rows = Vec::new();
                let mut skipped = 0;
                for line in lines {
                    if matches!(line.as_str(), "." | "..") || line.starts_with("total ") {
                        continue;
                    }
                    match listing::parse(&line, mlsd) {
                        Some((name, dir)) if valid_name(&name) => rows.push((name, dir)),
                        Some(_) => {},
                        None => skipped += 1,
                    }
                }
                Ok((rows, skipped, pasv))
            })
            .await?;
        if pasv {
            self.pasv.store(true, Ordering::Relaxed);
        }
        Ok((rows, skipped))
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) async fn read<W: std::io::Write + Send + 'static>(
        &self,
        row: &Entry,
        mut out: W,
        preview: bool,
    ) -> Result<W> {
        let meter = crate::progress::Meter::current();
        let name = row.label.clone();
        self.run(&row.url.join(".").map_err(|_| crate::StorageError::Invalid)?, move |ftp, link| {
            binary(ftp)?;
            let size = ftp.size(&name).ok();
            binary(ftp)?;
            let mut data =
                ftp.retr_as_stream(&name).map_err(|e| reply(e, crate::StorageError::Connection))?;
            let mut reader = (&mut data).take(if preview { MAX_PREVIEW as u64 } else { u64::MAX });
            let n = copy_progress(link, &mut reader, &mut out, meter, size.map(|n| n as u64))
                .map_err(|_| {
                    drop(ftp.get_ref().shutdown(Shutdown::Both));
                    crate::StorageError::Transfer
                })?;
            if preview {
                // A preview can stop mid-transfer. Drop now waits for a final
                // reply, so close this one-operation control socket first.
                drop(ftp.get_ref().shutdown(Shutdown::Both));
            } else {
                data.finish().map_err(|e| reply(e, crate::StorageError::Transfer))?;
                if size.is_some_and(|v| v as u64 != n) {
                    return Err(crate::StorageError::Changed);
                }
            }
            Ok(out)
        })
        .await
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) async fn store(
        &self,
        base: &Url,
        name: &str,
        src: std::fs::File,
        size: u64,
    ) -> Result<()> {
        let name = name.to_owned();
        let meter = crate::progress::Meter::current();
        let encrypted = base.scheme() == "ftps";
        self.run(base, move |ftp, link| {
            binary(ftp)?;
            let mut data = ftp
                .put_with_stream(&name)
                .map_err(|e| reply(e, crate::StorageError::FtpInterrupted))?;
            let n = copy_progress(link, &mut src.take(size), &mut data, meter, Some(size))
                .map_err(|_| {
                    drop(ftp.get_ref().shutdown(Shutdown::Both));
                    crate::StorageError::FtpInterrupted
                })?;
            // TLS must emit close_notify before the underlying TCP half-close.
            if !encrypted {
                data.get_ref()
                    .get_ref()
                    .shutdown(Shutdown::Write)
                    .map_err(|_| crate::StorageError::FtpInterrupted)?;
            }
            data.finish().map_err(|e| reply(e, crate::StorageError::FtpInterrupted))?;
            if n != size {
                return Err(crate::StorageError::FtpInterrupted);
            }
            Ok(())
        })
        .await
    }
}
async fn socket(addr: SocketAddr, sockets: &Sockets) -> std::io::Result<(TcpStream, link::Link)> {
    let (stream, link) = tokio::time::timeout(TIMEOUT, link::dial(addr)).await??;
    let stream = stream.into_std()?;
    let timeout = Duration::from_secs(link.seconds(TIMEOUT.as_secs()));
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    sockets
        .lock()
        .map_err(|_| std::io::Error::other("closed"))?
        .as_mut()
        .ok_or_else(|| std::io::Error::other("closed"))?
        .push(stream.try_clone()?);
    Ok((stream, link))
}

fn secure(
    stream: TcpStream,
    host: &str,
    implicit: bool,
    choice: CertificateChoice,
) -> Result<FtpStream> {
    let roots = tls::roots().map_err(|_| crate::StorageError::FtpTls)?;
    let provider = tls::provider();
    let standard = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .map_err(|_| crate::StorageError::FtpTls)?;
    let config = tls::builder(provider.clone())
        .map_err(|_| crate::StorageError::FtpTls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(trust::Check { standard, provider, choice }))
        .with_no_client_auth();
    let connector = suppaftp::RustlsConnector::from(Arc::new(config));
    if implicit {
        let mut secured = FtpStream::connect_secure_implicit_with_stream(stream, connector, host)
            .map_err(|_| crate::StorageError::FtpTls)?;
        for command in ["PBSZ 0", "PROT P"] {
            secured
                .custom_command(command, &[suppaftp::Status::CommandOk])
                .map_err(|_| crate::StorageError::FtpTls)?;
        }
        Ok(secured)
    } else {
        FtpStream::connect_with_stream(stream)
            .map_err(|_| crate::StorageError::Connection)?
            .into_secure(connector, host)
            .map_err(|_| crate::StorageError::FtpTls)
    }
}
fn binary(ftp: &mut FtpStream) -> Result<()> {
    ftp.transfer_type(FileType::Binary).map_err(|e| reply(e, crate::StorageError::Connection))
}

fn reply(err: FtpError, fallback: crate::StorageError) -> crate::StorageError {
    if let FtpError::UnexpectedResponse(r) = err {
        crate::protocol::status("FTP", r.status.code(), fallback)
    } else {
        fallback
    }
}

fn copy_progress(
    link: link::Link,
    reader: &mut impl Read,
    writer: &mut impl std::io::Write,
    meter: Option<crate::progress::Meter>,
    total: Option<u64>,
) -> std::io::Result<u64> {
    let mut bytes = vec![0; link.chunk(65536)];
    let mut done = 0;
    loop {
        let n = match reader.read(&mut bytes) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if n == 0 {
            return Ok(done);
        }
        writer.write_all(bytes.get(..n).ok_or(std::io::ErrorKind::InvalidData)?)?;
        done += n as u64;
        if let Some(meter) = &meter {
            meter.record(done, total);
        }
    }
}

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../../tests/network/ftp_cancel.rs"]
mod cancel;
