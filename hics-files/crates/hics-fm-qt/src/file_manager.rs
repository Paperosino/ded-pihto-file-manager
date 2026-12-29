//! Only accept bounded, typed navigation requests. No disk or Qt calls in bus handlers.

use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::mpsc;
use zbus::{
    Connection,
    fdo::{Error, RequestNameFlags},
};

const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";
const OWN: &str = "org.hics.Files";
const OWN_PATH: &str = "/org/hics/Files";

static WINDOW_FOLDER: OnceLock<String> = OnceLock::new();
static REQUESTS: OnceLock<Mutex<Option<mpsc::Receiver<String>>>> = OnceLock::new();

struct Endpoint(mpsc::Sender<String>);
struct Manager(Endpoint);

include!(concat!(env!("OUT_DIR"), "/file_manager.rs"));

/// Keep the primary connection alive through the event loop, even if a different
/// file manager already owns the optional standard alias.
#[non_exhaustive]
pub enum DesktopOwner {
    /// This process owns the application name.
    Primary(Connection),
    /// A running owner received the activation.
    Forwarded,
    /// Existing instance rejected activation or timed out.
    Rejected,
    /// No usable bus. Continue with the normal standalone window.
    Standalone,
}

#[derive(Default)]
struct Startup {
    separate: bool,
    select: bool,
    uris: Vec<String>,
}

impl Manager {
    fn dispatch(&self, kind: &str, uris: Vec<String>, token: String) -> zbus::fdo::Result<()> {
        self.0.dispatch(kind, uris, token)
    }
}

impl Endpoint {
    fn dispatch(&self, kind: &str, uris: Vec<String>, startup_id: String) -> zbus::fdo::Result<()> {
        if startup_id.len() > 4096
            || startup_id.chars().any(char::is_control)
            || uris.len() > 4096
            || uris.iter().map(String::len).sum::<usize>() > 1024 * 1024
        {
            return Err(Error::LimitsExceeded("Request too large".into()));
        }
        let limit = if kind == "ShowFolders" { 5 } else { 50 };
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        let mut truncated = false;
        for text in uris {
            if text.len() > 16384 {
                return Err(Error::LimitsExceeded("URI too long".into()));
            }
            let normalized = if text.starts_with("archive://") {
                hics_fm_core::Uri::parse(&text)
                    .map_err(|_| Error::InvalidArgs("Invalid or unsupported URI".into()))?
                    .as_str()
                    .to_owned()
            } else if text.starts_with("file://") {
                crate::model::canonical_location_uri(&text)
                    .map_err(|_| Error::InvalidArgs("Invalid or unsupported URI".into()))?
                    .as_str()
                    .to_owned()
            } else if hics_fm_core::remote_navigation_address(&text)
                .is_some_and(|server| hics_fm_storage::valid_server_address(&server))
            {
                text
            } else {
                return Err(Error::InvalidArgs(
                    "Expected local, archive, or supported remote URI; configure the connection in Connect to Server".into(),
                ));
            };
            if !seen.insert(normalized.clone()) {
                continue;
            }
            if paths.len() == limit {
                truncated = true;
                break;
            }
            paths.push(normalized);
        }
        let mut body = serde_json::json!({"method":kind,"uris":paths,"limited":truncated});
        if let serde_json::Value::Object(fields) = &mut body {
            fields.insert("startup".into(), serde_json::Value::String(startup_id));
        }
        self.0
            .try_send(body.to_string())
            .map_err(|_| Error::LimitsExceeded("Desktop queue full".into()))
    }
}

impl Startup {
    fn parse(args: impl Iterator<Item = String>) -> Option<Self> {
        let mut start = Self::default();
        let mut needs_path = false;
        for arg in args {
            match arg.as_str() {
                "--new-window" => start.separate = true,
                "--select" => {
                    start.select = true;
                    needs_path = true;
                },
                "--uri" => needs_path = true,
                "--tab" => {},
                _ if arg.starts_with('-') => continue,
                _ => {
                    let uri = if arg.starts_with("archive://") {
                        hics_fm_core::Uri::parse(&arg).ok()?
                    } else {
                        crate::model::canonical_location_uri(&arg).ok()?
                    };
                    start.uris.push(uri.as_str().to_owned());
                    needs_path = false;
                },
            }
        }
        (!needs_path).then_some(start)
    }
    fn window_folder(&self) -> Option<&str> {
        match self.uris.as_slice() {
            [uri] if self.separate && !self.select && uri.starts_with("file:///") => Some(uri),
            _ => None,
        }
    }
    fn method(&self) -> &'static str {
        if self.select { "ShowItems" } else { "ShowFolders" }
    }
}

pub(crate) fn window_folder() -> Option<&'static str> {
    WINDOW_FOLDER.get().map(String::as_str)
}

pub(crate) fn receiver() -> Option<mpsc::Receiver<String>> {
    crate::worker::lock(REQUESTS.get()?).take()
}

async fn register(start: &Startup, tx: mpsc::Sender<String>) -> zbus::Result<DesktopOwner> {
    let bus = Connection::session().await?;
    bus.object_server().at(OWN_PATH, Endpoint(tx.clone())).await?;
    bus.object_server().at(OWN_PATH, Manager(Endpoint(tx.clone()))).await?;
    bus.object_server().at(PATH, Endpoint(tx)).await?;
    let flags = RequestNameFlags::DO_NOT_QUEUE;
    match bus.request_name_with_flags(OWN, flags).await {
        Err(zbus::Error::NameTaken) => {
            let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
            let forwarded = tokio::time::timeout(
                Duration::from_secs(2),
                bus.call_method(
                    Some(OWN),
                    OWN_PATH,
                    Some(NAME),
                    start.method(),
                    &(&start.uris, token),
                ),
            )
            .await;
            return Ok(if matches!(forwarded, Ok(Ok(_))) {
                DesktopOwner::Forwarded
            } else {
                DesktopOwner::Rejected
            });
        },
        Err(e) => return Err(e),
        Ok(_) => {},
    }

    // Never evict another desktop's registered provider.
    let _alias = bus.request_name_with_flags(NAME, flags).await;
    Ok(DesktopOwner::Primary(bus))
}

/// Startup is bounded even when the session bus accepts but never replies.
pub async fn desktop_owner() -> DesktopOwner {
    let Some(start) = Startup::parse(std::env::args().skip(1)) else {
        return DesktopOwner::Rejected;
    };
    let (tx, rx) = mpsc::channel(16);
    if !start.uris.is_empty()
        && Endpoint(tx.clone())
            .dispatch(
                start.method(),
                start.uris.clone(),
                std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default(),
            )
            .is_err()
    {
        return DesktopOwner::Rejected;
    }
    // Keep the validated request queued for activation and desktopReady.
    // A fresh ShellBridge profile can list its destination before the router drains.
    if std::env::var_os("HICS_FM_VIEW_STORE_FILE").is_some()
        && start.window_folder().is_some_and(|uri| WINDOW_FOLDER.set(uri.to_owned()).is_err())
    {
        return DesktopOwner::Rejected;
    }
    let owner = if start.separate {
        DesktopOwner::Standalone
    } else {
        match tokio::time::timeout(Duration::from_secs(3), register(&start, tx)).await {
            Ok(Ok(owner)) => owner,
            _ => DesktopOwner::Standalone,
        }
    };
    if REQUESTS.set(Mutex::new(Some(rx))).is_err() {
        return DesktopOwner::Rejected;
    }
    owner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_window_folder() -> Result<(), Box<dyn std::error::Error>> {
        for (args, expected) in [
            (vec!["--new-window", "/a b"], Some("file:///a%20b")),
            (vec!["--new-window"], None),
            (vec!["--new-window", "--select", "/a"], None),
            (vec!["--new-window", "/a", "/b"], None),
            (vec!["--new-window", "archive:///a.zip!/dir/"], None),
            (vec!["/a"], None),
        ] {
            let start = Startup::parse(args.into_iter().map(String::from)).ok_or("bad route")?;
            assert_eq!(start.window_folder(), expected);
        }
        Ok(())
    }
    #[test]
    fn startup_routes() -> Result<(), Box<dyn std::error::Error>> {
        let start =
            Startup::parse(["--new-window", "--select", "/a b"].into_iter().map(String::from))
                .ok_or("missing route")?;
        assert!(start.separate, "separate process required");
        assert_eq!(start.method(), "ShowItems");
        assert_eq!(start.uris, ["file:///a%20b"]);
        for args in [vec!["--uri"], vec!["--select", "sftp://example.invalid/path"]] {
            assert!(Startup::parse(args.into_iter().map(String::from)).is_none(), "invalid route");
        }
        Ok(())
    }
    #[test]
    fn startup_archive_routes() -> Result<(), Box<dyn std::error::Error>> {
        let archive = "archive:///tmp/a%41.zip!/dir/";
        let start = Startup::parse(["--uri", archive].into_iter().map(String::from))
            .ok_or("archive URI must be accepted at startup")?;
        assert_eq!(
            start.uris,
            [archive],
            "archive URI must be preserved exactly, including percent escapes"
        );
        assert_eq!(start.method(), "ShowFolders", "default startup method must stay ShowFolders");
        let local = Startup::parse(["/a b"].into_iter().map(String::from))
            .ok_or("file path must be accepted at startup")?;
        assert_eq!(
            local.uris,
            ["file:///a%20b"],
            "file paths must still canonicalize as local URIs"
        );
        for args in [
            vec!["sftp://example.invalid/path"],
            vec!["--uri", "sftp://example.invalid/path"],
            vec!["--select", "sftp://example.invalid/path"],
        ] {
            assert!(
                Startup::parse(args.iter().copied().map(String::from)).is_none(),
                "sftp URI must remain rejected at startup: {args:?}"
            );
        }
        Ok(())
    }
    #[test]
    fn bounded_dispatch() -> Result<(), Box<dyn std::error::Error>> {
        let (tx, mut rx) = mpsc::channel(1);
        let (tx_archive, _rx_archive) = mpsc::channel(1);
        let endpoint = Endpoint(tx);
        assert!(
            endpoint.dispatch("ShowItems", vec!["bad".into()], String::new()).is_err(),
            "malformed URI must not reach Qt",
        );
        assert!(
            endpoint.dispatch("ShowItems", vec![], "x".repeat(4097)).is_err(),
            "oversized activation token must be refused"
        );
        let paths = (0..51).map(|i| format!("file:///a{i}")).collect();
        assert!(
            endpoint.dispatch("ShowItems", paths, String::new()).is_ok(),
            "first request must fit the queue"
        );
        assert!(
            matches!(
                endpoint.dispatch("ShowFolders", vec![], String::new()),
                Err(Error::LimitsExceeded(_))
            ),
            "full queue must return LimitsExceeded without waiting"
        );
        let body: serde_json::Value = serde_json::from_str(&rx.try_recv()?)?;
        assert_eq!(
            body.get("uris").and_then(|v| v.as_array()).ok_or("missing URI list")?.len(),
            50
        );
        assert_eq!(body["limited"], true);
        let archive = Endpoint(tx_archive).dispatch(
            "ShowItems",
            vec!["archive:///tmp/a.zip!/dir/".into()],
            String::new(),
        );
        assert!(archive.is_ok(), "archive URI must reach the archive backend");
        let (tx_remote, mut rx_remote) = mpsc::channel(1);
        let schemes = [
            "SFTP",
            "ftp",
            "ftps",
            "smb",
            "davs",
            "dav",
            "nfs",
            "s3",
            "mtp",
            "gphoto2",
            "afc",
            "obex",
            "google-drive",
            "onedrive",
            "owncloud",
            "nextcloud",
        ];
        let remote: Vec<_> = schemes.iter().map(|s| format!("{s}://host/dir/a%20b.txt")).collect();
        Endpoint(tx_remote).dispatch("ShowItems", remote.clone(), String::new())?;
        let body: serde_json::Value = serde_json::from_str(&rx_remote.try_recv()?)?;
        assert_eq!(body["method"], "ShowItems");
        assert_eq!(body["uris"], serde_json::json!(remote));
        Ok(())
    }

    #[test]
    fn unknown_scheme_explains_connection_setup_and_enqueues_nothing()
    -> Result<(), Box<dyn std::error::Error>> {
        let (tx, mut rx) = mpsc::channel(1);
        let endpoint = Endpoint(tx);
        let result = endpoint.dispatch(
            "ShowItems",
            vec!["mtp://device/path".into(), "unknown-scheme://device/path".into()],
            String::new(),
        );
        let Err(Error::InvalidArgs(message)) = result else {
            return Err(format!("unknown scheme must return InvalidArgs, got {result:?}").into());
        };
        assert!(
            message.contains("Connect to Server"),
            "unknown scheme must direct the user to the connection dialog"
        );
        assert!(
            matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)),
            "a rejected request must not enqueue even the preceding valid URI"
        );
        Ok(())
    }
}
