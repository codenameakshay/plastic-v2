//! A phone without a screen, for proofs and measurements against a running service.
//!
//!   phone pair <link> <state-dir>
//!   phone call <state-dir> <method> [params-json]
//!   phone get <state-dir> <path> [out-file]
//!   phone bench <state-dir> <project-id>
//!   phone upload <state-dir> <project-id> <file> [parts]   stops after that many parts; run again to resume
//!   phone record <state-dir> <project-id> <from> <to> <out.h264> [kbps]
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use futures_util::{SinkExt, StreamExt};
use rcgen::KeyPair;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::{client::TlsStream, rustls::{self, pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime}}};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

#[derive(Debug)]
struct Pin([u8; 32]);

impl rustls::client::danger::ServerCertVerifier for Pin {
    fn verify_server_cert(&self, cert: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime)
        -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if plastic_remote::identity::fingerprint(cert) == self.0 { Ok(rustls::client::danger::ServerCertVerified::assertion()) }
        else { Err(rustls::Error::General("wrong Mac".into())) }
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 only".into()))
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &rustls::crypto::ring::default_provider().signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

struct Phone { host: String, port: u16, pin: [u8; 32], key: KeyPair, certificate: Option<Vec<u8>> }

fn pin(text: &str) -> Result<[u8; 32]> {
    B64.decode(text)?.try_into().map_err(|_| anyhow::anyhow!("the fingerprint has the wrong length"))
}

impl Phone {
    fn load(dir: &Path) -> Result<Self> {
        let state: Value = serde_json::from_slice(&std::fs::read(dir.join("phone.json"))?)?;
        let text = |key: &str| state[key].as_str().with_context(|| format!("phone.json has no {key}"));
        Ok(Self {
            host: text("host")?.into(), port: state["port"].as_u64().context("port")? as u16, pin: pin(text("pin")?)?,
            key: KeyPair::from_pem(text("key")?)?, certificate: Some(B64.decode(text("certificate")?)?),
        })
    }

    async fn connect(&self) -> Result<TlsStream<TcpStream>> {
        let builder = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .dangerous().with_custom_certificate_verifier(Arc::new(Pin(self.pin)));
        let config = match &self.certificate {
            Some(der) => builder.with_client_auth_cert(vec![der.clone().into()], PrivatePkcs8KeyDer::from(self.key.serialize_der()).into())?,
            None => builder.with_no_client_auth(),
        };
        let tcp = TcpStream::connect((self.host.as_str(), self.port)).await?;
        tcp.set_nodelay(true)?;
        Ok(tokio_rustls::TlsConnector::from(Arc::new(config)).connect("plastic.local".try_into()?, tcp).await?)
    }

    async fn http(&self, method: &str, path: &str, body: &[u8]) -> Result<(String, Vec<u8>)> {
        let mut stream = self.connect().await?;
        let head = format!("{method} {path} HTTP/1.1\r\nHost: mac\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(body).await?;
        stream.flush().await?;
        let mut out = Vec::new();
        stream.read_to_end(&mut out).await?;
        let split = out.windows(4).position(|w| w == b"\r\n\r\n").context("no reply")?;
        let body = out.split_off(split + 4);
        Ok((String::from_utf8_lossy(&out).lines().next().unwrap_or_default().into(), body))
    }

    async fn socket(&self, path: &str) -> Result<Socket> {
        Ok(tokio_tungstenite::client_async(format!("ws://plastic.local{path}"), self.connect().await?).await?.0)
    }
}

type Socket = WebSocketStream<TlsStream<TcpStream>>;

async fn call(socket: &mut Socket, id: u64, method: &str, params: Value) -> Result<Value> {
    socket.send(Message::text(json!({"id": id, "method": method, "params": params}).to_string())).await?;
    while let Some(message) = socket.next().await {
        if let Message::Text(text) = message? {
            let reply: Value = serde_json::from_str(&text)?;
            if reply["id"] == id && reply.get("event").is_none() {
                if let Some(error) = reply["error"].as_str() { bail!("{error}"); }
                return Ok(reply["result"].clone());
            }
        }
    }
    bail!("the Mac closed the connection")
}

async fn next(socket: &mut Socket) -> Result<Message> {
    Ok(tokio::time::timeout(Duration::from_secs(30), socket.next()).await?.context("the Mac closed the preview")??)
}

async fn still(preview: &mut Socket, generation: u32, frame: u64) -> Result<usize> {
    preview.send(Message::text(json!({"t": "seek", "gen": generation, "frame": frame}).to_string())).await?;
    loop {
        match next(preview).await? {
            Message::Binary(b) if b[0] == 1 && b[4..8] == generation.to_le_bytes() => return Ok(b.len()),
            Message::Text(text) => bail!("{text}"),
            _ => {}
        }
    }
}

fn show(name: &str, values: &mut [f64], unit: &str) {
    values.sort_by(f64::total_cmp);
    let at = |p: f64| values[((values.len() - 1) as f64 * p) as usize];
    println!("{name}: n={} p50 {:.1} p95 {:.1} max {:.1} {unit}", values.len(), at(0.5), at(0.95), at(1.0));
}

fn millis(since: Instant) -> f64 { since.elapsed().as_secs_f64() * 1e3 }

async fn bench(phone: &Phone, project: &str) -> Result<()> {
    let mut connects = vec![];
    for _ in 0..20 {
        let start = Instant::now();
        let mut socket = phone.socket("/v1/control").await?;
        call(&mut socket, 1, "hello", json!({})).await?;
        connects.push(millis(start));
    }
    show("connect to first answer", &mut connects, "ms");

    let mut control = phone.socket("/v1/control").await?;
    let mut trips = vec![];
    for id in 0..100 {
        let start = Instant::now();
        call(&mut control, id, "ping", json!({})).await?;
        trips.push(millis(start));
    }
    show("round trip", &mut trips, "ms");

    let start = Instant::now();
    call(&mut control, 500, "project.open", json!({"project": project})).await?;
    let (_, body) = phone.http("GET", &format!("/v1/projects/{project}"), &[]).await?;
    println!("open project: {:.1} ms, {:.1} KB compressed", millis(start), body.len() as f64 / 1024.);
    let snapshot: Value = serde_json::from_reader(flate2::read::GzDecoder::new(&body[..]))?;
    let frames = snapshot["frames"].as_u64().context("frames")?;
    ensure!(frames > 200, "the benchmark needs a project of more than 200 frames");

    let start = Instant::now();
    let mut preview = phone.socket(&format!("/v1/preview?project={project}")).await?;
    let mut generation = 1u32;
    still(&mut preview, generation, 0).await?;
    println!("first picture after opening the preview: {:.0} ms", millis(start));
    let (mut random, mut steps, mut bytes) = (vec![], vec![], 0);
    for n in 1..=40u64 {
        generation += 1;
        let start = Instant::now();
        bytes += still(&mut preview, generation, n * 7919 % frames).await?;
        random.push(millis(start));
    }
    for n in 1..=60u64 {
        generation += 1;
        let start = Instant::now();
        still(&mut preview, generation, 100 + n).await?;
        steps.push(millis(start));
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
    show("scrub, random frame", &mut random, "ms");
    show("scrub, next frame", &mut steps, "ms");
    println!("still size: {} KB average", bytes / 40 / 1024);

    for from in [0, frames / 3, frames * 3 / 5] {
        generation += 1;
        let to = (from + 150).min(frames);
        let start = Instant::now();
        preview.send(Message::text(json!({"t": "play", "gen": generation, "from": from, "to": to}).to_string())).await?;
        let (mut first, mut video, mut sound, mut size, mut gaps, mut last) = (None, 0u64, 0, 0, vec![], Instant::now());
        loop {
            match next(&mut preview).await? {
                Message::Binary(b) if b[4..8] == generation.to_le_bytes() => {
                    size += b.len();
                    if b[0] == 2 {
                        ensure!(i64::from_le_bytes(b[8..16].try_into()?) == (from + video) as i64, "a frame is missing");
                        first.get_or_insert_with(|| millis(start));
                        gaps.push(millis(last));
                        last = Instant::now();
                        video += 1;
                        preview.send(Message::text(json!({"t": "at", "frame": from + video}).to_string())).await?;
                    } else if b[0] == 3 {
                        sound += 1;
                    }
                }
                Message::Text(text) if text.contains("\"ended\"") => break,
                Message::Text(text) if text.contains("error") => bail!("{text}"),
                _ => {}
            }
        }
        ensure!(video == to - from, "{video} of {} frames arrived", to - from);
        println!("play from {from}: first frame {:.0} ms, {video} frames and {sound} sound packets in {:.0} ms, {} KB",
            first.context("no video")?, millis(start), size / 1024);
        show("  between frames", &mut gaps[1..], "ms");
    }

    let item = snapshot["project"]["tracks"].as_array().context("tracks")?.iter()
        .flat_map(|track| track["items"].as_array().cloned().unwrap_or_default())
        .find(|item| item.get("look").is_some()).context("the project needs a clip with a picture")?;
    let id = item["id"].as_str().context("item id")?;
    let run = std::process::id();
    let (mut saves, mut pictures) = (vec![], vec![]);
    for n in 0..20u64 {
        generation += 1;
        still(&mut preview, generation, 30).await?;
        let start = Instant::now();
        call(&mut control, 1000 + n, "edit.apply", json!({"project": project, "op": format!("bench-{run}-{n}"),
            "ops": [{"op": "patch", "item": id, "set": {"look": {"opacity": 0.5 + 0.02 * n as f64}}}]})).await?;
        saves.push(millis(start));
        while !matches!(next(&mut preview).await?, Message::Binary(b) if b[0] == 1) {}
        pictures.push(millis(start));
    }
    show("edit saved and answered", &mut saves, "ms");
    show("edit to new picture", &mut pictures, "ms");
    for n in 0..20u64 {
        call(&mut control, 2000 + n, "edit.undo", json!({"project": project, "op": format!("unbench-{run}-{n}")})).await?;
    }
    Ok(())
}

/// Sends a file as the app does: 8 MB parts, 4 at a time. The Mac says which parts it still needs.
async fn upload(phone: &Phone, project: &str, file: &Path, limit: usize) -> Result<()> {
    use sha2::{Digest, Sha256};
    let data = std::fs::read(file)?;
    let sha = Sha256::digest(&data).iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let ok = |(status, body): (String, Vec<u8>)| -> Result<Vec<u8>> {
        ensure!(status.contains(" 200") || status.contains(" 201") || status.contains(" 204"), "{status} {}", String::from_utf8_lossy(&body));
        Ok(body)
    };
    let name = file.file_name().context("file name")?.to_string_lossy();
    let body = json!({"client_id": format!("bench-{}-{project}", &sha[..12]), "name": name, "size": data.len(),
        // A project file becomes its own project, whatever <project-id> says.
        "project": project, "archive": name.ends_with(".plasticproj")}).to_string();
    let status: Value = serde_json::from_slice(&ok(phone.http("POST", "/v1/uploads", body.as_bytes()).await?)?)?;
    let id = status["id"].as_str().context("upload id")?;
    let size = status["part_size"].as_u64().context("part size")? as usize;
    let have: Vec<usize> = status["received"].as_array().context("received")?.iter().filter_map(|n| Some(n.as_u64()? as usize)).collect();
    let parts: Vec<(usize, &[u8])> = data.chunks(size).enumerate().filter(|(n, _)| !have.contains(n)).collect();
    println!("the Mac has {} of {} parts", have.len(), data.len().div_ceil(size));
    let start = Instant::now();
    let sent = futures_util::stream::iter(parts.iter().take(limit))
        .map(|(n, part)| async move { ok(phone.http("PUT", &format!("/v1/uploads/{id}/{n}"), part).await?).map(|_| part.len()) })
        .buffer_unordered(4).collect::<Vec<_>>().await.into_iter().sum::<Result<usize>>()?;
    println!("sent {:.1} MB in {:.0} ms, {:.0} MB/s", sent as f64 / 1e6, millis(start), sent as f64 / 1e3 / millis(start));
    if parts.len() > limit { return Ok(()); }
    let start = Instant::now();
    ok(phone.http("POST", &format!("/v1/uploads/{id}/finish"), json!({"sha256": sha}).to_string().as_bytes()).await?)?;
    println!("checked and added in {:.0} ms", millis(start));
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["pair", link, dir] => {
            let part = |key: &str| link.split(['?', '&']).find_map(|part| part.strip_prefix(&format!("{key}=")))
                .with_context(|| format!("the link has no {key}"));
            let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
            let phone = Phone { host: "127.0.0.1".into(), port: part("p")?.parse()?, pin: pin(part("f")?)?, key, certificate: None };
            let body = json!({"token": part("t")?, "key": B64.encode(phone.key.public_key_raw()), "name": "Test phone", "model": "none"}).to_string();
            let (status, reply) = phone.http("POST", "/v1/pair", body.as_bytes()).await?;
            ensure!(status.contains("200"), "{status} {}", String::from_utf8_lossy(&reply));
            let reply: Value = serde_json::from_slice(&reply)?;
            let dir = PathBuf::from(dir);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("phone.json"), json!({"host": phone.host, "port": phone.port, "pin": B64.encode(phone.pin),
                "key": phone.key.serialize_pem(), "certificate": reply["certificate"]}).to_string())?;
            println!("paired as {}", reply["device"]);
        }
        ["call", dir, method, rest @ ..] => {
            let params = rest.first().map_or(Ok(json!({})), |text| serde_json::from_str(text))?;
            let mut socket = Phone::load(Path::new(dir))?.socket("/v1/control").await?;
            println!("{:#}", call(&mut socket, 1, method, params).await?);
        }
        ["get", dir, path, rest @ ..] => {
            let (status, body) = Phone::load(Path::new(dir))?.http("GET", path, &[]).await?;
            eprintln!("{status}, {} bytes", body.len());
            if let Some(out) = rest.first() { std::fs::write(out, body)?; }
        }
        ["record", dir, project, from, to, out, rest @ ..] => {
            let mut preview = Phone::load(Path::new(dir))?.socket(&format!("/v1/preview?project={project}")).await?;
            let (from, to): (u64, u64) = (from.parse()?, to.parse()?);
            let kbps: u32 = rest.first().map_or(Ok(2500), |text| text.parse())?;
            preview.send(Message::text(json!({"t": "play", "gen": 1, "from": from, "to": to, "kbps": kbps}).to_string())).await?;
            let mut stream = Vec::new();
            loop {
                match next(&mut preview).await? {
                    Message::Binary(b) if b[0] == 2 => {
                        stream.extend_from_slice(&b[16..]);
                        preview.send(Message::text(json!({"t": "at", "frame": i64::from_le_bytes(b[8..16].try_into()?)}).to_string())).await?;
                    }
                    Message::Text(text) if text.contains("\"ended\"") => break,
                    Message::Text(text) if text.contains("error") => bail!("{text}"),
                    _ => {}
                }
            }
            std::fs::write(out, stream)?;
        }
        ["upload", dir, project, file, rest @ ..] => {
            let limit = rest.first().map_or(Ok(usize::MAX), |text| text.parse())?;
            upload(&Phone::load(Path::new(dir))?, project, Path::new(file), limit).await?;
        }
        ["bench", dir, project] => bench(&Phone::load(Path::new(dir))?, project).await?,
        _ => bail!("see the top of examples/phone.rs"),
    }
    Ok(())
}
