//! Shared transport policy. Only the FTPS caller can offer session-scoped trust.
use rustls::{
    ClientConfig, ConfigBuilder, RootCertStore, WantsVerifier, crypto::CryptoProvider, version,
};
use std::sync::Arc;

/// # Errors: returns an error when the operation fails.
pub(super) fn roots() -> super::Result<RootCertStore> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        return Err(crate::StorageError::Connection);
    }
    Ok(roots)
}

pub(super) fn provider() -> Arc<CryptoProvider> {
    #[expect(deprecated, reason = "Pinned suppaftp and reqwest use ring without PQ support")]
    let mut crypto = rustls::crypto::ring::default_provider();
    use rustls::crypto::ring::cipher_suite as suite;
    crypto.cipher_suites = vec![
        suite::TLS13_AES_256_GCM_SHA384,
        suite::TLS13_AES_128_GCM_SHA256,
        suite::TLS13_CHACHA20_POLY1305_SHA256,
        suite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
        suite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
        suite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
        suite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
        suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        suite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
    ];
    Arc::new(crypto)
}

const VERSIONS: &[&rustls::SupportedProtocolVersion] = &[&version::TLS13, &version::TLS12];
/// # Errors: returns an error when the operation fails.
pub(super) fn builder(
    crypto: Arc<CryptoProvider>,
) -> Result<ConfigBuilder<ClientConfig, WantsVerifier>, rustls::Error> {
    ClientConfig::builder_with_provider(crypto).with_protocol_versions(VERSIONS)
}

mod profile;
pub(super) use profile::webdav;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tls12_and_tls13_with_aead() {
        assert_eq!(VERSIONS, &[&version::TLS13, &version::TLS12]);
        let crypto = provider();
        for version in VERSIONS {
            assert!(
                crypto.cipher_suites.iter().any(|s| s.version() == *version),
                "no configured cipher suite supports required TLS version {version:?}"
            );
        }
        for suite in &crypto.cipher_suites {
            let name = format!("{:?}", suite.suite());
            assert!(name.contains("_GCM_") || name.contains("_CHACHA20_POLY1305_"), "{name}");
        }
        assert!(
            builder(crypto).is_ok(),
            "could not build a TLS client with the configured provider and TLS 1.2/1.3"
        );
    }
}
