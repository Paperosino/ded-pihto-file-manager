//! One spelling for both the typed failure and its stable presentation code.
macro_rules! storage_errors {
    ($($name:ident => $code:literal,)*) => {
        /// Failure returned by a storage request. Server messages stay private.
        #[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
        #[non_exhaustive]
        pub enum StorageError {
            $(#[doc = concat!("Storage failure code `", $code, "`.")] #[error($code)] $name,)*
        }
        impl StorageError {
            pub(crate) fn from_code(code: &str) -> Option<Self> {
                match code { $($code => Some(Self::$name),)* _ => None }
            }
            /// Stable key used for localization and operation telemetry.
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self { $(Self::$name => $code,)* }
            }
        }
    };
}

storage_errors! {
    Agent => "agent",
    BackendUnavailable => "backendUnavailable",
    Binary => "binary",
    BridgeUnavailable => "bridgeUnavailable",
    Busy => "busy",
    Cancelled => "cancelled",
    Changed => "changed",
    Cleanup => "cleanup",
    Clock => "clock",
    Connection => "connection",
    Denied => "denied",
    Device => "device",
    DisconnectedMount => "disconnectedMount",
    Exists => "exists",
    FtpInterrupted => "ftpInterrupted",
    FtpTls => "ftpTls",
    HostKey => "hostKey",
    Invalid => "invalid",
    InvalidName => "invalidName",
    JumpProfile => "jumpProfile",
    Limit => "limit",
    Local => "local",
    Locked => "locked",
    Missing => "missing",
    MissingFolder => "missingFolder",
    MtpNative => "mtpNative",
    MtpPartial => "mtpPartial",
    MtpProvider => "mtpProvider",
    MtpUnavailable => "mtpUnavailable",
    NoBridge => "noBridge",
    NoHandler => "noHandler",
    NoSnapshot => "noSnapshot",
    NoSpace => "noSpace",
    NotSaved => "notSaved",
    Offline => "offline",
    Profile => "profile",
    Refused => "refused",
    Retry => "retry",
    S3Kept => "s3Kept",
    S3Large => "s3Large",
    S3Older => "s3Older",
    S3Version => "s3Version",
    SftpRecovery => "sftpRecovery",
    SignIn => "signIn",
    SmbRecovery => "smbRecovery",
    SmbReferral => "smbReferral",
    SmbRestored => "smbRestored",
    SmbUnavailable => "smbUnavailable",
    SmbWriterUnavailable => "smbWriterUnavailable",
    StaleMount => "staleMount",
    Timeout => "timeout",
    TlsProfile => "tlsProfile",
    Transfer => "transfer",
    Unavailable => "unavailable",
    Unconfirmed => "unconfirmed",
    Unsupported => "unsupported",
    Vault => "vault",
}

#[cfg(test)]
mod tests {
    use crate::{Cancellable, StorageError, execute};

    #[test]
    fn rejects_unknown_action_with_stable_code() {
        let result = execute("unknown-action", "", &Cancellable::new());
        assert_eq!(result, Err(StorageError::Invalid));
        assert_eq!(StorageError::Invalid.code(), "invalid");
        assert_eq!(StorageError::Unconfirmed.code(), "unconfirmed");
        assert_eq!(StorageError::SmbRestored.code(), "smbRestored");
        assert_eq!(StorageError::SftpRecovery.code(), "sftpRecovery");
    }
}
