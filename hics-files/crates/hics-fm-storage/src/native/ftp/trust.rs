//! Only offer a session exception for a leaf verified against itself by WebPKI.
//! Name, validity, key usage and handshake signatures remain mandatory.
use rustls::{
    CertificateError, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Default)]
/// One SSH or FTPS login attempt. The offer is shared only with its caller.
pub struct CertificateChoice {
    pub(super) implicit: bool,
    accepted: String,
    offered: Arc<OnceLock<String>>,
}

#[derive(Debug)]
pub(super) struct Check {
    pub standard: Arc<WebPkiServerVerifier>,
    pub provider: Arc<rustls::crypto::CryptoProvider>,
    pub choice: CertificateChoice,
}
impl CertificateChoice {
    /// Accept only this SHA-256 leaf fingerprint, or use system trust when empty.
    pub fn new(accepted: &str, implicit: bool) -> Self {
        Self { implicit, accepted: accepted.to_owned(), ..Self::default() }
    }
    #[cfg(feature = "native-sftp")]
    pub(crate) fn confirm_ssh(&self, fingerprint: String) -> bool {
        if !self.accepted.is_empty() {
            return self.accepted == fingerprint;
        }
        self.offered.get_or_init(|| fingerprint);
        false
    }
    /// Fingerprint offered for explicit confirmation after an unknown handshake.
    pub fn fingerprint(&self) -> Option<&str> {
        self.offered.get().map(String::as_str)
    }
}
impl ServerCertVerifier for Check {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let digest = hex::encode_upper(Sha256::digest(leaf.as_ref()));
        if !self.choice.accepted.is_empty() && self.choice.accepted != digest {
            return Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        let result = self.standard.verify_server_cert(leaf, chain, name, ocsp, now);
        if !chain.is_empty()
            || !matches!(result, Err(Error::InvalidCertificate(CertificateError::UnknownIssuer)))
        {
            return result;
        }
        let mut single = RootCertStore::empty();
        single.add(leaf.clone().into_owned())?;
        let verified =
            WebPkiServerVerifier::builder_with_provider(Arc::new(single), self.provider.clone())
                .build()
                .map_err(|_| Error::InvalidCertificate(CertificateError::UnknownIssuer))?
                .verify_server_cert(leaf, chain, name, ocsp, now)?;
        if self.choice.accepted == digest {
            return Ok(verified);
        }
        self.choice.offered.get_or_init(|| digest);
        result
    }
    fn verify_tls12_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.standard.verify_tls12_signature(msg, cert, sig)
    }
    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.standard.verify_tls13_signature(msg, cert, sig)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.standard.supported_verify_schemes()
    }
}
