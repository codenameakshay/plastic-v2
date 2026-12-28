//! The security promises, checked over real sockets: who gets in, who does not, and when they are cut off.
use axum::{Extension, Router, routing::get};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use plastic_remote::{devices::{Device, Devices}, identity, pairing, server};
use rcgen::KeyPair;
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicU32, Ordering}};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::rustls::{self, pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime}};

struct Mac { dir: PathBuf, port: u16 }

impl Drop for Mac {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

async fn mac() -> Mac {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("plastic-remote-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new().route("/v1/who", get(|Extension(device): Extension<Device>| async move { device.name }))
        .route("/v1/wait", get(|| async { tokio::time::sleep(Duration::from_secs(30)).await; "late" }));
    let serve_dir = dir.clone();
    tokio::spawn(async move { server::serve(listener, &serve_dir, app).await.unwrap() });
    tokio::time::sleep(Duration::from_millis(50)).await;
    Mac { dir, port }
}

/// Trusts one pinned certificate, as the phone does.
#[derive(Debug)]
struct Pin(identity::Fingerprint);

impl rustls::client::danger::ServerCertVerifier for Pin {
    fn verify_server_cert(&self, cert: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime)
        -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if identity::fingerprint(cert) == self.0 { Ok(rustls::client::danger::ServerCertVerified::assertion()) }
        else { Err(rustls::Error::General("wrong Mac".into())) }
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> { unreachable!() }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &rustls::crypto::ring::default_provider().signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

struct Phone { key: KeyPair, certificate: Option<Vec<u8>>, pin: identity::Fingerprint }

impl Phone {
    fn new(mac: &Mac) -> Self {
        let pin = identity::MacIdentity::open(&mac.dir).unwrap().fingerprint();
        Self { key: KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap(), certificate: None, pin }
    }

    async fn connect(&self, port: u16) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
        let builder = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13]).unwrap()
            .dangerous().with_custom_certificate_verifier(Arc::new(Pin(self.pin)));
        let config = match &self.certificate {
            Some(der) => builder.with_client_auth_cert(vec![der.clone().into()], PrivatePkcs8KeyDer::from(self.key.serialize_der()).into()).unwrap(),
            None => builder.with_no_client_auth(),
        };
        let tcp = TcpStream::connect(("127.0.0.1", port)).await?;
        tokio_rustls::TlsConnector::from(Arc::new(config)).connect("plastic.local".try_into().unwrap(), tcp).await
    }

    /// The status line and body, or the error that a refused phone sees.
    async fn send(&self, port: u16, request: String) -> std::io::Result<String> {
        let mut stream = self.connect(port).await?;
        stream.write_all(request.as_bytes()).await?;
        let mut out = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_string(&mut out)).await.map_err(|_| std::io::ErrorKind::TimedOut)??;
        Ok(out)
    }

    async fn get(&self, port: u16, path: &str) -> std::io::Result<String> {
        self.send(port, format!("GET {path} HTTP/1.1\r\nHost: mac\r\nConnection: close\r\n\r\n")).await
    }

    async fn pair(&mut self, port: u16, token: &str) -> std::io::Result<String> {
        let point = B64.encode(self.key.public_key_raw());
        let body = format!(r#"{{"token":"{token}","key":"{point}","name":"Test phone"}}"#);
        let reply = self.send(port, format!("POST /v1/pair HTTP/1.1\r\nHost: mac\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())).await?;
        if reply.starts_with("HTTP/1.1 200") {
            let json: serde_json::Value = serde_json::from_str(&reply[reply.find('{').unwrap()..]).unwrap();
            self.certificate = Some(B64.decode(json["certificate"].as_str().unwrap()).unwrap());
        }
        Ok(reply)
    }
}

fn token(invitation: &pairing::Invitation) -> String {
    invitation.link.split("t=").nth(1).unwrap().split('&').next().unwrap().to_owned()
}

fn open(mac: &Mac) -> String {
    token(&pairing::invite(&mac.dir, mac.port).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_cannot_finish_a_handshake_when_no_code_is_shown() {
    let mac = mac().await;
    let mut stranger = Phone::new(&mac);
    assert!(stranger.get(mac.port, "/v1/who").await.is_err());
    assert!(stranger.pair(mac.port, "guess").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_pairs_one_phone_and_then_the_door_is_shut() {
    let mac = mac().await;
    let code = open(&mac);
    let mut phone = Phone::new(&mac);
    assert!(phone.get(mac.port, "/v1/who").await.unwrap().starts_with("HTTP/1.1 403"), "an unpaired phone reaches only pairing");
    let reply = phone.pair(mac.port, &code).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert!(phone.get(mac.port, "/v1/who").await.unwrap().ends_with("Test phone"));
    let mut second = Phone::new(&mac);
    assert!(second.pair(mac.port, &code).await.is_err(), "a used code opens nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn five_wrong_codes_shut_the_door() {
    let mac = mac().await;
    let code = open(&mac);
    let mut phone = Phone::new(&mac);
    for _ in 0..5 {
        assert!(phone.pair(mac.port, "wrong").await.unwrap().starts_with("HTTP/1.1 403"));
    }
    assert!(phone.pair(mac.port, &code).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copied_certificate_is_useless_without_its_key() {
    let mac = mac().await;
    let code = open(&mac);
    let mut phone = Phone::new(&mac);
    phone.pair(mac.port, &code).await.unwrap();
    // rustls checks key and certificate before sending, so present the certificate through a mismatched resolver.
    #[derive(Debug)]
    struct Thief(Arc<rustls::sign::CertifiedKey>);
    impl rustls::client::ResolvesClientCert for Thief {
        fn resolve(&self, _: &[&[u8]], _: &[rustls::SignatureScheme]) -> Option<Arc<rustls::sign::CertifiedKey>> { Some(self.0.clone()) }
        fn has_certs(&self) -> bool { true }
    }
    let other = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let key = rustls::crypto::ring::sign::any_supported_type(&PrivatePkcs8KeyDer::from(other.serialize_der()).into()).unwrap();
    let stolen = rustls::sign::CertifiedKey::new(vec![phone.certificate.clone().unwrap().into()], key);
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13]).unwrap()
        .dangerous().with_custom_certificate_verifier(Arc::new(Pin(phone.pin)))
        .with_client_cert_resolver(Arc::new(Thief(Arc::new(stolen))));
    let tcp = TcpStream::connect(("127.0.0.1", mac.port)).await.unwrap();
    let outcome = async {
        let mut stream = tokio_rustls::TlsConnector::from(Arc::new(config)).connect("plastic.local".try_into().unwrap(), tcp).await?;
        stream.write_all(b"GET /v1/who HTTP/1.1\r\nHost: mac\r\nConnection: close\r\n\r\n").await?;
        let mut out = String::new();
        stream.read_to_string(&mut out).await.map(|_| out)
    }.await;
    assert!(outcome.is_err(), "{outcome:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_phone_ends_its_open_connection_and_refuses_the_next() {
    let mac = mac().await;
    let code = open(&mac);
    let mut phone = Phone::new(&mac);
    phone.pair(mac.port, &code).await.unwrap();
    let mut waiting = phone.connect(mac.port).await.unwrap();
    waiting.write_all(b"GET /v1/wait HTTP/1.1\r\nHost: mac\r\n\r\n").await.unwrap();
    let devices = Devices::new(&mac.dir);
    devices.revoke(&devices.list().unwrap()[0].id).unwrap();
    let mut buf = [0; 16];
    let end = tokio::time::timeout(Duration::from_secs(4), waiting.read(&mut buf)).await.expect("the connection ends within 4 s");
    assert!(matches!(end, Ok(0) | Err(_)));
    assert!(phone.get(mac.port, "/v1/who").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_refuses_another_mac() {
    let (mine, other) = (mac().await, mac().await);
    let _ = open(&other);
    assert!(Phone::new(&mine).get(other.port, "/v1/who").await.is_err());
}

/// Pairs a new phone with a new code.
async fn paired(mac: &Mac) -> Phone {
    let mut phone = Phone::new(mac);
    let reply = phone.pair(mac.port, &open(mac)).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    phone
}

fn served(reply: std::io::Result<String>) -> bool {
    reply.is_ok_and(|reply| reply.starts_with("HTTP/1.1 200"))
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_strangers_cannot_keep_a_paired_phone_out() {
    let mac = mac().await;
    let phone = paired(&mac).await;
    // They connect and say nothing, which costs them nothing.
    let mut idle = Vec::new();
    for _ in 0..80 { idle.push(TcpStream::connect(("127.0.0.1", mac.port)).await.unwrap()); }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(served(phone.get(mac.port, "/v1/who").await), "a paired phone still gets in");
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_at_an_open_door_cannot_keep_phones_out() {
    let mac = mac().await;
    let phone = paired(&mac).await;
    let code = open(&mac);
    let stranger = Phone::new(&mac);
    let mut held = Vec::new();
    for _ in 0..140 {
        if let Ok(stream) = stranger.connect(mac.port).await { held.push(stream); }
    }
    assert!(served(phone.get(mac.port, "/v1/who").await), "a paired phone still gets in");
    let mut new = Phone::new(&mac);
    assert!(served(new.pair(mac.port, &code).await), "the phone with the code still pairs");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_phone_cannot_take_every_connection() {
    let mac = mac().await;
    let (greedy, other) = (paired(&mac).await, paired(&mac).await);
    let mut held = Vec::new();
    for _ in 0..32 {
        let mut stream = greedy.connect(mac.port).await.unwrap();
        stream.write_all(b"GET /v1/wait HTTP/1.1\r\nHost: mac\r\n\r\n").await.unwrap();
        held.push(stream);
    }
    assert!(!served(greedy.get(mac.port, "/v1/who").await), "one phone has a limit");
    assert!(served(other.get(mac.port, "/v1/who").await), "another phone is not affected");
    held.pop();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(served(greedy.get(mac.port, "/v1/who").await), "a closed connection gives its place back");
}

#[test]
fn a_reused_process_id_is_not_a_running_service() {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = std::env::temp_dir().join(format!("plastic-remote-stale-{}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    // What a service leaves behind when the Mac restarts: its number, which now belongs to a living process.
    let left = format!(r#"{{"pid":{},"port":1}}"#, std::process::id());
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dir.join("service.json")).unwrap();
    std::io::Write::write_all(&mut file, left.as_bytes()).unwrap();
    assert!(server::running(&dir).is_none(), "nothing holds the service lock");
    server::publish_running(&dir, 4321).unwrap();
    assert_eq!(server::running(&dir).map(|running| running.port), Some(4321));
    assert!(server::publish_running(&dir, 4322).is_err(), "a second service is refused");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_private_folder_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("plastic-remote-mode-{}", std::process::id()));
    plastic_remote::settings::Settings::change(&dir, |settings| settings.addresses.push("home.example:9000".into())).unwrap();
    assert!(plastic_remote::settings::Settings::change(&dir, |settings| settings.addresses.push("a b/c".into())).is_err());
    pairing::invite(&dir, 1).unwrap();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let entry = entry.unwrap();
        assert_eq!(entry.metadata().unwrap().permissions().mode() & 0o077, 0, "{:?}", entry.path());
    }
    let door = std::fs::read_to_string(dir.join("pairing.json")).unwrap();
    let link = pairing::invite(&dir, 1).unwrap().link;
    assert!(link.ends_with("home.example:9000"));
    assert!(!door.contains(link.split("t=").nth(1).unwrap().split('&').next().unwrap()));
    std::fs::remove_dir_all(dir).unwrap();
}
