//! Logical connection lifetime. Only protocol names and opaque IDs are logged.
//! No URI, credential, path or server response is accepted as a label.
use std::{io::Write, time::Instant};
use ulid::Ulid;

pub(crate) struct ConnectionId {
    id: Ulid,
    scheme: &'static str,
    start: Instant,
    trace: bool,
}

impl ConnectionId {
    pub(crate) fn start(scheme: &str) -> Self {
        let scheme = match scheme {
            "https" | "davs" => "davs",
            "sftp" => "sftp",
            "ftp" => "ftp",
            "ftps" => "ftps",
            "smb" => "smb",
            "s3" => "s3",
            "mtp" => "mtp",
            "nfs" => "nfs",
            "fuse" => "fuse",
            "mounted" => "mounted",
            _ => "gvfs",
        };
        let this = Self {
            id: Ulid::generate(),
            scheme,
            start: Instant::now(),
            trace: std::env::var_os("HICS_FM_NET_TRACE").as_deref()
                == Some(std::ffi::OsStr::new("1")),
        };
        if this.trace {
            this.record(std::io::stderr().lock(), true);
        }
        this
    }

    pub(crate) fn id(&self) -> String {
        self.id.to_string()
    }
    fn record(&self, mut out: impl Write, active: bool) {
        let event = if active { "open" } else { "close" };
        // Emit one complete JSON line, even with concurrent workers.
        let row = serde_json::json!({
            "connection":self.id.to_string(), "scheme":self.scheme,
            "event":event, "net_connection_active":u8::from(active),
            "lifetime_ms":self.start.elapsed().as_millis()
        });
        if let Err(error) = writeln!(out, "{row}") {
            tracing::debug!(target:"hics_files", reason=?error.kind(), "Connection trace unavailable");
        }
    }
}
impl Drop for ConnectionId {
    fn drop(&mut self) {
        if self.trace {
            self.record(std::io::stderr().lock(), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_pairs_only_opaque_ids() -> Result<(), Box<dyn std::error::Error>> {
        let a = ConnectionId::start("untrusted input");
        let b = ConnectionId::start("sftp");
        let mut log = Vec::new();
        a.record(&mut log, true);
        b.record(&mut log, true);
        a.record(&mut log, false);
        let text = String::from_utf8(log)?;
        assert!(
            !text.contains("untrusted"),
            "connection audit exposed the untrusted field in {} bytes of output",
            text.len()
        );
        let rows = text
            .lines()
            .map(serde_json::from_str::<serde_json::Value>)
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["connection"].as_str().ok_or("missing id")?.parse::<Ulid>()?, a.id);
        assert_ne!(rows[0]["connection"], rows[1]["connection"]);
        assert_eq!(rows[0]["connection"], rows[2]["connection"]);
        assert_eq!(rows[0]["net_connection_active"], 1);
        assert_eq!(rows[2]["net_connection_active"], 0);
        Ok(())
    }
}
