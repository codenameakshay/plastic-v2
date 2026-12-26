use crate::{devices::Devices, identity::{self, MacIdentity}, pairing};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_rustls::rustls::{
    self, DigitallySignedStruct, DistinguishedName, SignatureScheme,
    client::danger::HandshakeSignatureValid,
    crypto::{CryptoProvider, verify_tls13_signature},
    pki_types::{CertificateDer, UnixTime},
    server::{NoServerSessionStorage, danger::{ClientCertVerified, ClientCertVerifier}},
};

/// Accepts exactly the certificates in `devices.json`. The TLS handshake proves the phone holds the key.
#[derive(Debug)]
struct PairedOnly {
    dir: PathBuf,
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for PairedOnly {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    /// Without a certificate the handshake fails, unless a pairing code is on screen right now.
    fn client_auth_mandatory(&self) -> bool {
        !pairing::is_open(&self.dir)
    }

    fn verify_client_cert(&self, end_entity: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        Devices::new(&self.dir).find(&identity::fingerprint(end_entity))
            .map(|_| ClientCertVerified::assertion())
            .ok_or(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 is required".into()))
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub fn config(dir: PathBuf, identity: &MacIdentity) -> Result<rustls::ServerConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let (chain, key) = identity.chain();
    let mut config = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(Arc::new(PairedOnly { dir, provider }))
        .with_single_cert(chain, key)?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    // A resumed session skips the certificate check, so a revoked phone could come back. Never resume.
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    Ok(config)
}
