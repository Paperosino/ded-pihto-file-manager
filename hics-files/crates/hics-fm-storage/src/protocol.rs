//! Preserve numeric failures across the presentation boundary. Never retain server
//! messages (they can contain paths, usernames or credentials). Each operation
//! has a distinct scope even if multiple futures run on the same worker thread.
use hics_fm_vfs::VfsError;
use std::sync::{Arc, Mutex};

type Last = Arc<Mutex<Option<(&'static str, VfsError)>>>;
tokio::task_local! {static LAST: Last;}

/// Returns a typed cause only when the final operation failed with the same
/// presentation code. A successful retry or fallback discards earlier failures.
pub async fn diagnosed<T>(
    future: impl Future<Output = crate::Result<T>>,
) -> (crate::Result<T>, Option<VfsError>) {
    let last = Last::default();
    let result = LAST.scope(last.clone(), future).await;
    let cause = last
        .lock()
        .ok()
        .and_then(|mut v| v.take())
        .filter(|(code, _)| result.as_ref().err() == Some(code))
        .map(|(_, e)| e);
    (result, cause)
}

/// Propagate this operation's scope into a blocking FTP or GVfs adapter.
pub(crate) fn worker<T>(job: impl FnOnce() -> T + Send) -> impl FnOnce() -> T + Send {
    let last = LAST.try_with(Clone::clone).ok();
    move || match last {
        Some(slot) => LAST.sync_scope(slot, job),
        None => job(),
    }
}

pub(crate) fn clear() {
    let _scope = LAST.try_with(|last| {
        if let Ok(mut slot) = last.lock() {
            *slot = None;
        }
    });
}

pub(crate) fn status(scheme: &'static str, reason: u32, code: &'static str) -> &'static str {
    let _scope = LAST.try_with(|last| {
        if let Ok(mut slot) = last.lock() {
            *slot = Some((code, VfsError::Protocol { scheme, reason }));
        }
    });
    code
}

#[cfg(feature = "native-sftp")]
pub(crate) fn sftp(e: russh_sftp::client::error::Error, fallback: &'static str) -> &'static str {
    use russh_sftp::client::error::Error;
    match e {
        Error::Status(s) => sftp_status(s.status_code as u32, fallback),
        Error::Timeout if fallback != "unconfirmed" => "timeout",
        _ => fallback,
    }
}
#[cfg(any(feature = "native-sftp", test))]
fn sftp_status(reason: u32, fallback: &'static str) -> &'static str {
    let code = if matches!(fallback, "unconfirmed" | "cleanup") {
        fallback
    } else {
        match reason {
            2 | 10 => "missingFolder",
            3 => "signIn",
            6 | 7 => "connection",
            8 => "unsupported",
            _ => fallback,
        }
    };
    status("SFTP", reason, code)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol_causes_are_request_local() -> std::io::Result<()> {
        tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
            // v3 exposes 1..8. Exercise the numeric adapter with additional
            // statuses and unknown extensions without claiming v4 negotiation.
            for (reason, expected) in [
                (1, "transfer"),
                (2, "missingFolder"),
                (3, "signIn"),
                (4, "transfer"),
                (5, "transfer"),
                (6, "connection"),
                (7, "connection"),
                (8, "unsupported"),
                (9, "transfer"),
                (10, "missingFolder"),
                (999, "transfer"),
            ] {
                let (result, cause) =
                    diagnosed(async { Err::<(), _>(sftp_status(reason, "transfer")) }).await;
                assert_eq!(result, Err(expected));
                assert!(
                    matches!(cause,Some(VfsError::Protocol{scheme:"SFTP",reason:r}) if r==reason),
                    "protocol mapping lost SFTP reason {reason}"
                );
            }
            let (a, b) = tokio::join!(
                diagnosed(async {
                    let error = sftp_status(3, "unconfirmed");
                    tokio::task::yield_now().await;
                    Err::<(), _>(error)
                }),
                diagnosed(async {
                    status("HTTP", 403, "signIn");
                    Ok(())
                })
            );
            assert_eq!(a.0, Err("unconfirmed"));
            assert!(
                matches!(a.1, Some(VfsError::Protocol { reason: 3, .. })),
                "first transfer lost the SFTP permission failure (reason 3)"
            );
            assert!(
                b.1.is_none(),
                "second transfer inherited an unrelated protocol error: {:?}",
                b.1
            );
        });
        Ok(())
    }
}
