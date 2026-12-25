//! Authentication scoped to one validated endpoint and one login.
use super::*;
use gio::prelude::CancellableExt;
use libsecret::{Schema, SchemaAttributeType, SchemaFlags};
use std::collections::HashMap;

// Use the same policy for initial connections and every reconnect.
#[cfg(feature = "native-sftp")]
pub(super) fn ssh_preferences() -> russh::Preferred {
    use keys::{Algorithm, EcdsaCurve, HashAlg};
    use russh::{cipher, kex, mac};
    use std::borrow::Cow::Borrowed;
    russh::Preferred {
        kex: Borrowed(&[
            kex::CURVE25519,
            kex::CURVE25519_PRE_RFC_8731,
            kex::ECDH_SHA2_NISTP256,
            kex::DH_G16_SHA512,
            kex::EXTENSION_SUPPORT_AS_CLIENT,
            kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
        ]),
        key: Borrowed(&[
            Algorithm::Ed25519,
            Algorithm::Ecdsa { curve: EcdsaCurve::NistP256 },
            Algorithm::Rsa { hash: Some(HashAlg::Sha512) },
            Algorithm::Rsa { hash: Some(HashAlg::Sha256) },
        ]),
        cipher: Borrowed(&[
            cipher::CHACHA20_POLY1305,
            cipher::AES_256_GCM,
            cipher::AES_128_GCM,
            cipher::AES_256_CTR,
            cipher::AES_192_CTR,
            cipher::AES_128_CTR,
        ]),
        mac: Borrowed(&[
            mac::HMAC_SHA512_ETM,
            mac::HMAC_SHA256_ETM,
            mac::HMAC_SHA512,
            mac::HMAC_SHA256,
        ]),
        ..russh::Preferred::DEFAULT
    }
}

/// # Errors: returns an error when the operation fails.
#[cfg(feature = "native-sftp")]
pub(super) async fn agent(handle: &mut client::Handle<KnownHost>, user: &str) -> Result<()> {
    use keys::agent::{AgentIdentity, client::AgentClient};
    let socket = std::env::var_os("SSH_AUTH_SOCK").ok_or(crate::StorageError::Agent)?;
    if !std::path::Path::new(&socket).is_absolute() {
        return Err(crate::StorageError::Agent);
    }
    let mut agent = AgentClient::connect_env().await.map_err(|_| crate::StorageError::Agent)?;
    let identities = agent.request_identities().await.map_err(|_| crate::StorageError::Agent)?;
    for identity in identities {
        let AgentIdentity::PublicKey { key, .. } = identity else { continue };
        let hash = match key.algorithm() {
            keys::Algorithm::Rsa { .. } => Some(keys::HashAlg::Sha512),
            algorithm if ssh_preferences().key.contains(&algorithm) => None,
            _ => continue,
        };
        if handle
            .authenticate_publickey_with(user, key, hash, &mut agent)
            .await
            .map_err(|_| crate::StorageError::Agent)?
            .success()
        {
            return Ok(());
        }
    }
    Err(crate::StorageError::Agent)
}

#[cfg(feature = "native-sftp")]
fn app_hosts() -> Result<std::path::PathBuf> {
    Ok(crate::profile::paths()?.data.join("hics-files/known_hosts"))
}

/// # Errors: returns an error when the operation fails.
#[cfg(feature = "native-sftp")]
pub(super) fn known_keys(host: &str, port: u16) -> Result<Vec<keys::PublicKey>> {
    if host.is_empty()
        || host.contains([',', '|', '*', '?', '%', '#'])
        || host.chars().any(char::is_whitespace)
    {
        return Err(crate::StorageError::Invalid);
    }
    let local = app_hosts()?;
    if !local.is_absolute() {
        return Err(crate::StorageError::HostKey);
    }
    let home =
        std::path::PathBuf::from(std::env::var_os("HOME").ok_or(crate::StorageError::HostKey)?);
    if !home.is_absolute() {
        return Err(crate::StorageError::HostKey);
    }
    let mut known = Vec::new();
    for path in [local, home.join(".ssh/known_hosts")] {
        if !path.try_exists().map_err(|_| crate::StorageError::HostKey)? {
            continue;
        }
        let metadata = std::fs::File::open(&path)
            .and_then(|f| f.metadata())
            .map_err(|_| crate::StorageError::HostKey)?;
        if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 {
            return Err(crate::StorageError::HostKey);
        }
        let matches = keys::known_hosts::known_host_keys_path(host, port, path)
            .map_err(|_| crate::StorageError::HostKey)?;
        if !matches.is_empty() {
            known.extend(matches.into_iter().map(|(_, k)| k));
            break;
        }
    }
    Ok(known)
}

/// # Errors: returns an error when the operation fails.
#[cfg(feature = "native-sftp")]
pub(super) fn remember_key(host: &str, port: u16, key: &keys::PublicKey) -> Result<()> {
    use std::io::Write;
    let path = app_hosts()?;
    if !path.is_absolute() {
        return Err(crate::StorageError::HostKey);
    }
    let directory = path.parent().ok_or(crate::StorageError::HostKey)?;
    std::fs::create_dir_all(directory).map_err(|_| crate::StorageError::HostKey)?;
    let dir = std::fs::File::open(directory).map_err(|_| crate::StorageError::HostKey)?;
    rustix::fs::flock(&dir, rustix::fs::FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| crate::StorageError::HostKey)?;
    let trusted = known_keys(host, port)?;
    if !trusted.is_empty() {
        return if trusted.contains(key) { Ok(()) } else { Err(crate::StorageError::HostKey) };
    }
    let endpoint = if port == 22 { host.to_owned() } else { format!("[{host}]:{port}") };
    let line =
        format!("{endpoint} {}\n", key.to_openssh().map_err(|_| crate::StorageError::HostKey)?);
    // Publish without replacing an existing file: try an exclusive creation
    // first and otherwise append to the already trusted file. A concurrent
    // creator either wins the O_EXCL race or its key is refused by known_keys.
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(
            (rustix::fs::OFlags::NOFOLLOW.bits() | rustix::fs::OFlags::CLOEXEC.bits()) as i32,
        )
        .mode(0o600)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            std::fs::OpenOptions::new()
                .append(true)
                .custom_flags(
                    (rustix::fs::OFlags::NOFOLLOW.bits() | rustix::fs::OFlags::CLOEXEC.bits())
                        as i32,
                )
                .open(&path)
                .map_err(|_| crate::StorageError::HostKey)?
        },
        Err(_) => return Err(crate::StorageError::HostKey),
    };
    file.write_all(line.as_bytes()).map_err(|_| crate::StorageError::HostKey)?;
    file.sync_all().map_err(|_| crate::StorageError::HostKey)?;
    dir.sync_all().map_err(|_| crate::StorageError::HostKey)
}

struct Cancel(gio::Cancellable);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) enum Operation {
    Load,
    Save(Zeroizing<String>),
    Forget,
}

/// # Errors: returns an error when the operation fails.
pub(super) async fn vault(
    url: &Url,
    user: &str,
    op: Operation,
) -> Result<Option<Zeroizing<String>>> {
    if user.is_empty()
        || user.len() > 512
        || user.contains(':')
        || user.chars().any(char::is_control)
    {
        return Err(crate::StorageError::SignIn);
    }
    let endpoint = url.as_str().to_string();
    let user = user.to_owned();
    let guard = Cancel(gio::Cancellable::new());
    let cancel = guard.0.clone();
    tokio::task::spawn_blocking(move || {
        let schema = Schema::new(
            "org.hics.Files.Remote",
            SchemaFlags::NONE,
            HashMap::from([
                ("endpoint", SchemaAttributeType::String),
                ("login", SchemaAttributeType::String),
            ]),
        );
        let attrs = HashMap::from([("endpoint", endpoint.as_str()), ("login", user.as_str())]);
        let stored = match op {
            Operation::Load => libsecret::password_lookup_sync(Some(&schema), attrs, Some(&cancel))
                .map_err(|_| crate::StorageError::Vault)?
                .map(|s| Zeroizing::new(s.to_string())),
            Operation::Save(secret) => {
                libsecret::password_store_sync(
                    Some(&schema),
                    attrs,
                    None,
                    "HICS Files",
                    secret.as_str(),
                    Some(&cancel),
                )
                .map_err(|_| crate::StorageError::Vault)?;
                None
            },
            Operation::Forget => {
                libsecret::password_clear_sync(Some(&schema), attrs, Some(&cancel))
                    .map_err(|_| crate::StorageError::Vault)?;
                None
            },
        };
        Ok(stored)
    })
    .await
    .map_err(|_| crate::StorageError::Vault)?
}

/// # Errors: returns an error when the operation fails.
/// Remove only the explicitly selected account's password for this endpoint.
pub async fn forget(address: &str, user: &str) -> Result<()> {
    vault(&endpoint(address)?, user, Operation::Forget).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "native-sftp")]
    #[tokio::test]
    async fn ssh_changed_key_cannot_be_approved_over_existing_trust()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        use keys::ssh_key::public::{Ed25519PublicKey, KeyData};
        use russh::client::Handler;
        let key = |n| keys::PublicKey::new(KeyData::Ed25519(Ed25519PublicKey([n; 32])), "");
        let original = key(1);
        let replacement = key(2);
        let fingerprint = replacement.fingerprint(keys::HashAlg::Sha256).to_string();
        let lease = crate::admission::HostLease::reserve(&Url::parse("sftp://identity.test/")?)?;
        let mut handler = KnownHost {
            _parent: None,
            _transport: lease.ssh()?,
            known: vec![original.clone()],
            choice: Some(CertificateChoice::new(&fingerprint, false)),
            seen: Arc::default(),
        };
        assert!(
            !handler.check_server_key(&replacement).await?,
            "explicit first-use approval overrode a known different SSH key"
        );
        assert!(handler.seen.get().is_none(), "rejected key was pinned");
        assert!(handler.check_server_key(&original).await?, "known SSH key rejected");
        handler.known.push(replacement.clone());
        assert!(
            !handler.check_server_key(&replacement).await?,
            "reconnect silently changed a key within an established session"
        );
        handler.known.clear();
        handler.seen = Arc::default();
        let prompt = CertificateChoice::default();
        handler.choice = Some(prompt.clone());
        assert!(
            !handler.check_server_key(&replacement).await?,
            "first contact accepted an SSH key without confirmation"
        );
        assert_eq!(prompt.fingerprint(), Some(fingerprint.as_str()), "first contact fingerprint");
        handler.choice = Some(CertificateChoice::new(&fingerprint, false));
        assert!(
            handler.check_server_key(&replacement).await?,
            "the explicitly confirmed first-use fingerprint was rejected"
        );
        Ok(())
    }
    #[test]
    #[cfg(feature = "native-sftp")]
    fn ssh_negotiation_excludes_legacy_algorithms() {
        let p = ssh_preferences();
        let keys: Vec<_> = p.key.iter().map(keys::Algorithm::as_str).collect();
        assert!(
            keys.contains(&"rsa-sha2-512") && keys.contains(&"rsa-sha2-256"),
            "RSA SHA-2 host-key algorithms missing: {keys:?}"
        );
        assert_eq!(keys, ["ssh-ed25519", "ecdsa-sha2-nistp256", "rsa-sha2-512", "rsa-sha2-256"]);
        let kex: Vec<&str> = p.kex.iter().map(AsRef::as_ref).collect();
        assert_eq!(
            &kex[..4],
            &[
                "curve25519-sha256",
                "curve25519-sha256@libssh.org",
                "ecdh-sha2-nistp256",
                "diffie-hellman-group16-sha512"
            ]
        );
        assert!(
            !kex.iter().any(|v| v.ends_with("sha1")),
            "legacy SHA-1 key exchange still offered: {kex:?}"
        );
        assert!(
            p.mac.iter().all(|v| v.as_ref().starts_with("hmac-sha2-")),
            "SSH MAC outside the SHA-2 policy"
        );
        assert!(
            p.cipher.iter().all(|v| matches!(
                v.as_ref(),
                "chacha20-poly1305@openssh.com"
                    | "aes128-gcm@openssh.com"
                    | "aes256-gcm@openssh.com"
                    | "aes128-ctr"
                    | "aes192-ctr"
                    | "aes256-ctr"
            )),
            "SSH cipher outside the authenticated encryption policy"
        );
    }
    #[test]
    fn session_debug_is_redacted() {
        fn wipes_on_drop<T: zeroize::ZeroizeOnDrop>(_: &T) {}
        let secret = SessionSecret(Zeroizing::new("test-only".into()));
        wipes_on_drop(&secret.0);
        assert_eq!(format!("{secret:?}"), "[REDACTED]");
    }
}
