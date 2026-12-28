//! This Mac's TLS identity, and the certificates it issues to phones.
use crate::store;
use anyhow::{Context, Result, ensure};
use rcgen::{CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SubjectPublicKeyInfo};
use sha2::{Digest, Sha256};
use std::path::Path;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

const KEY: &str = "mac-key.pem";
const CERT: &str = "mac-cert.der";

pub type Fingerprint = [u8; 32];

pub fn fingerprint(certificate: &[u8]) -> Fingerprint {
    Sha256::digest(certificate).into()
}

pub struct MacIdentity {
    key: KeyPair,
    certificate: Vec<u8>,
}

impl MacIdentity {
    /// Loads the identity, or makes one on first use. The key file is readable only by its owner.
    pub fn open(dir: &Path) -> Result<Self> {
        store::locked(dir, || {
            if let (Some(pem), Some(certificate)) = (store::read(&dir.join(KEY))?, store::read(&dir.join(CERT))?) {
                let key = KeyPair::from_pem(std::str::from_utf8(&pem)?).context("read this Mac's remote key")?;
                return Ok(Self { key, certificate });
            }
            let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
            let mut params = params("Plastic on this Mac")?;
            params.is_ca = IsCa::Ca(rcgen::BasicConstraints::Constrained(0));
            params.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyCertSign];
            params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
            let certificate = params.self_signed(&key)?.der().to_vec();
            store::write(&dir.join(KEY), key.serialize_pem().as_bytes())?;
            store::write(&dir.join(CERT), &certificate)?;
            Ok(Self { key, certificate })
        })
    }

    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(&self.certificate)
    }

    /// A client certificate for a P-256 public key whose private half stays in the phone's Secure Enclave.
    /// `point` is the uncompressed X9.63 form that iOS exports.
    pub fn issue(&self, point: &[u8]) -> Result<Vec<u8>> {
        ensure!(point.len() == 65 && point[0] == 4, "the phone's key must be an uncompressed P-256 point");
        // SubjectPublicKeyInfo header for id-ecPublicKey with prime256v1.
        let mut spki = hex::decode("3059301306072a8648ce3d020106082a8648ce3d030107034200")?;
        spki.extend_from_slice(point);
        let key = SubjectPublicKeyInfo::from_der(&spki).context("read the phone's key")?;
        let mut params = params("Plastic phone")?;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        let issuer = Issuer::from_ca_cert_der(&self.certificate.as_slice().into(), &self.key)?;
        Ok(params.signed_by(&key, &issuer)?.der().to_vec())
    }

    pub(crate) fn chain(&self) -> (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>) {
        (vec![self.certificate.clone().into()], PrivatePkcs8KeyDer::from(self.key.serialize_der()).into())
    }
}

fn params(name: &str) -> Result<CertificateParams> {
    let mut params = CertificateParams::new(vec!["plastic.local".into()])?;
    let mut subject = DistinguishedName::new();
    subject.push(DnType::CommonName, name);
    params.distinguished_name = subject;
    // Trust comes from the pinned fingerprint and the device list, so expiry would only break pairings.
    params.not_before = rcgen::date_time_ymd(2026, 1, 1);
    params.not_after = rcgen::date_time_ymd(2076, 1, 1);
    let mut serial = store::random::<16>()?;
    serial[0] &= 0x7f;
    params.serial_number = Some(serial.to_vec().into());
    Ok(params)
}

#[cfg(test)]
#[test]
fn a_phone_key_gets_a_certificate_that_names_it() {
    let dir = std::env::temp_dir().join(format!("plastic-remote-identity-{}", std::process::id()));
    let mac = MacIdentity::open(&dir).unwrap();
    let phone = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let certificate = mac.issue(phone.public_key_raw()).unwrap();
    assert!(certificate.windows(65).any(|bytes| bytes == phone.public_key_raw()));
    assert_eq!(MacIdentity::open(&dir).unwrap().fingerprint(), mac.fingerprint(), "the identity survives a restart");
    assert!(mac.issue(&[4; 64]).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
