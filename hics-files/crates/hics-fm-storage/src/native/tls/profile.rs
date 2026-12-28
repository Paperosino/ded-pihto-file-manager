//! HTTPS identities are scoped to a validated origin. Never log paths or PEM contents.
use super::*;
use rustls::{
    DigitallySignedStruct, Error, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
    server::ParsedCertificate,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

type Result<T> = super::super::Result<T>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    webdav: Vec<Profile>,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Profile {
    origin: String,
    spki_sha256: Option<String>,
    client_certificate: Option<PathBuf>,
    client_key: Option<PathBuf>,
}
#[derive(Debug)]
struct Pinned {
    standard: Arc<WebPkiServerVerifier>,
    digest: String,
}
impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, Error> {
        let verified = self.standard.verify_server_cert(leaf, chain, name, ocsp, now)?;
        let spki = ParsedCertificate::try_from(leaf)?.subject_public_key_info();
        if format!("{:x}", Sha256::digest(spki.as_ref())) != self.digest {
            return Err(Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ));
        }
        Ok(verified)
    }
    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        self.standard.verify_tls12_signature(msg, cert, sig)
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, Error> {
        self.standard.verify_tls13_signature(msg, cert, sig)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.standard.supported_verify_schemes()
    }
}

fn private(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    use rustix::fs::{Mode, OFlags, open};
    if !path.is_absolute() {
        return Err(crate::StorageError::TlsProfile);
    }
    let file = File::from(
        open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(|_| crate::StorageError::TlsProfile)?,
    );
    let meta = file.metadata().map_err(|_| crate::StorageError::TlsProfile)?;
    if !meta.is_file()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o7177 != 0
        || meta.len() > 1024 * 1024
    {
        return Err(crate::StorageError::TlsProfile);
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(
        usize::try_from(meta.len()).map_err(|_| crate::StorageError::TlsProfile)?,
    ));
    file.take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| crate::StorageError::TlsProfile)?;
    if bytes.len() > 1024 * 1024 {
        return Err(crate::StorageError::TlsProfile);
    }
    Ok(bytes)
}
fn select(url: &super::super::Url) -> Result<Profile> {
    let base =
        crate::profile::paths().map_or_else(|_| gio::glib::user_config_dir(), |p| p.config.clone());
    if !base.is_absolute() {
        return Ok(Profile::default());
    }
    let path = base.join("hics-files/tls.toml");
    let Some(bytes) =
        crate::places::bytes(&path, 65536).map_err(|_| crate::StorageError::TlsProfile)?
    else {
        return Ok(Profile::default());
    };
    let config: Config =
        toml::from_str(std::str::from_utf8(&bytes).map_err(|_| crate::StorageError::TlsProfile)?)
            .map_err(|_| crate::StorageError::TlsProfile)?;
    let mut chosen = None;
    for profile in config.webdav {
        if !profile.origin.starts_with("davs://") {
            return Err(crate::StorageError::TlsProfile);
        }
        let key =
            super::super::endpoint(&profile.origin).map_err(|_| crate::StorageError::TlsProfile)?;
        if key.path() != "/" {
            return Err(crate::StorageError::TlsProfile);
        }
        if key.origin() == url.origin() && chosen.replace(profile).is_some() {
            return Err(crate::StorageError::TlsProfile);
        }
    }
    Ok(chosen.unwrap_or_default())
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn webdav(url: &super::super::Url) -> Result<ClientConfig> {
    let profile = select(url)?;
    let crypto = provider();
    let builder = builder(crypto.clone()).map_err(|_| crate::StorageError::Connection)?;
    let roots = roots()?;
    let builder = if let Some(digest) = profile.spki_sha256 {
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(crate::StorageError::TlsProfile);
        }
        let standard = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), crypto)
            .build()
            .map_err(|_| crate::StorageError::Connection)?;
        builder.dangerous().with_custom_certificate_verifier(Arc::new(Pinned {
            standard,
            digest: digest.to_ascii_lowercase(),
        }))
    } else {
        builder.with_root_certificates(roots)
    };
    let mut config = match (profile.client_certificate, profile.client_key) {
        (Some(cert), Some(key)) => {
            let chain = CertificateDer::pem_slice_iter(&private(&cert)?)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| crate::StorageError::TlsProfile)?;
            let key = PrivateKeyDer::from_pem_slice(&private(&key)?)
                .map_err(|_| crate::StorageError::TlsProfile)?;
            builder
                .with_client_auth_cert(chain, key)
                .map_err(|_| crate::StorageError::TlsProfile)?
        },
        (None, None) => builder.with_no_client_auth(),
        _ => return Err(crate::StorageError::TlsProfile),
    };
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_permissions() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().map_err(|_| crate::StorageError::Invalid)?;
        let path = dir.path().join("identity");
        std::fs::write(&path, b"fixture").map_err(|_| crate::StorageError::Invalid)?;
        for mode in [0o400, 0o600, 0o640, 0o601, 0o700, 0o644] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                .map_err(|_| crate::StorageError::Invalid)?;
            assert_eq!(private(&path).is_ok(), matches!(mode, 0o400 | 0o600));
        }
        let link = dir.path().join("link");
        symlink(&path, &link).map_err(|_| crate::StorageError::Invalid)?;
        assert!(private(&link).is_err(), "private profile accepted symlink {link:?}");
        Ok(())
    }
}
