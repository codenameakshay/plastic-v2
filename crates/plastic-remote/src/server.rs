//! Accepts connections and tells the app router which phone each one is.
use crate::{devices::{Device, Devices}, identity::{self, MacIdentity}, pairing, store, tls};
use anyhow::Result;
use axum::{Extension, Json, Router, extract::{ConnectInfo, DefaultBodyLimit, Request, State, connect_info::Connected}, http::StatusCode, middleware::{self, Next}, response::{IntoResponse, Response}, routing::post, serve::{IncomingStream, Listener}};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, atomic::{AtomicU64, Ordering}};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

const HANDSHAKE: Duration = Duration::from_secs(10);
/// An unpaired phone needs one request. It does not get to hold a connection open.
const PAIRING: Duration = Duration::from_secs(20);
const REVOCATION_CHECK: Duration = Duration::from_secs(1);
/// Handshakes under way. Each holds little memory, and a phone on a slow network needs time to finish.
const HANDSHAKES: usize = 64;
/// Unpaired phones that may be connected while a pairing code is on screen.
const GUESTS: usize = 8;
/// Connections one phone may hold, so one phone cannot use up the places of the others.
const PER_PHONE: usize = 32;

/// Who is on the other end. `None` is an unpaired phone while a pairing code is on screen.
#[derive(Clone, Debug)]
pub struct Peer {
    pub address: SocketAddr,
    pub device: Option<Device>,
}

/// A limited set of places that strangers can take. A full set ends its oldest holder to admit the newest,
/// because refusing the newest would let whoever holds every place keep everyone else out.
struct Places {
    limit: usize,
    next: AtomicU64,
    held: Mutex<VecDeque<(u64, CancellationToken)>>,
}

/// One place. `ended` is cancelled when a newer holder needs it.
struct Place {
    id: u64,
    ended: CancellationToken,
    places: Arc<Places>,
}

impl Places {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self { limit, next: AtomicU64::new(0), held: Mutex::default() })
    }

    fn take(self: &Arc<Self>) -> Place {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let ended = CancellationToken::new();
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        while held.len() >= self.limit {
            if let Some((_, oldest)) = held.pop_front() { oldest.cancel(); }
        }
        held.push_back((id, ended.clone()));
        Place { id, ended, places: self.clone() }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.places.held.lock().unwrap_or_else(PoisonError::into_inner).retain(|(id, _)| *id != self.id);
    }
}

/// One paired phone's connections.
#[derive(Clone)]
struct Session {
    /// Cancelled when the phone is revoked, which ends its open connections.
    ended: CancellationToken,
    places: Arc<Semaphore>,
}

#[derive(Clone, Default)]
struct Sessions(Arc<Mutex<HashMap<String, Session>>>);

impl Sessions {
    fn of(&self, id: &str) -> Session {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).entry(id.to_owned())
            .or_insert_with(|| Session { ended: CancellationToken::new(), places: Arc::new(Semaphore::new(PER_PHONE)) }).clone()
    }

    fn drop_revoked(&self, devices: &Devices) {
        // An unreadable list ends every session: access needs a positive answer.
        let paired: Vec<_> = devices.list().unwrap_or_default().into_iter().map(|device| device.id).collect();
        self.0.lock().unwrap_or_else(PoisonError::into_inner).retain(|id, session| {
            let keep = paired.contains(id);
            if !keep { session.ended.cancel(); }
            keep
        });
    }
}

pub struct Guarded {
    io: TlsStream<TcpStream>,
    ended: Pin<Box<WaitForCancellationFutureOwned>>,
    /// Counts against the connection limit until the connection closes.
    _slot: tokio::sync::OwnedSemaphorePermit,
    /// Counts against the phone's own limit.
    _own: Option<tokio::sync::OwnedSemaphorePermit>,
    _guest: Option<Place>,
}

impl Guarded {
    fn check(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        match self.ended.as_mut().poll(cx) {
            Poll::Ready(()) => Err(io::ErrorKind::ConnectionAborted.into()),
            Poll::Pending => Ok(()),
        }
    }
}

impl AsyncRead for Guarded {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for Guarded {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.check(cx)?;
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

struct Accepted {
    address: SocketAddr,
    connections: mpsc::Receiver<(Guarded, Peer)>,
}

impl Listener for Accepted {
    type Io = Guarded;
    type Addr = Peer;

    async fn accept(&mut self) -> (Guarded, Peer) {
        match self.connections.recv().await {
            Some(connection) => connection,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Peer> {
        Ok(Peer { address: self.address, device: None })
    }
}

impl Connected<IncomingStream<'_, Accepted>> for Peer {
    fn connect_info(stream: IncomingStream<'_, Accepted>) -> Self {
        stream.remote_addr().clone()
    }
}

struct Edge {
    dir: PathBuf,
    identity: MacIdentity,
}

/// Serves `app` to paired phones until the task is dropped. Handlers read the phone from `Extension<Device>`.
pub async fn serve(listener: TcpListener, dir: &Path, app: Router) -> Result<()> {
    let edge = Arc::new(Edge { dir: dir.to_owned(), identity: MacIdentity::open(dir)? });
    let acceptor = TlsAcceptor::from(Arc::new(tls::config(edge.dir.clone(), &edge.identity)?));
    let devices = Devices::new(dir);
    let sessions = Sessions::default();
    let address = listener.local_addr()?;
    let (send, connections) = mpsc::channel(16);

    let reaper = tokio::spawn({
        let (sessions, devices) = (sessions.clone(), devices.clone());
        async move {
            loop {
                tokio::time::sleep(REVOCATION_CHECK).await;
                sessions.drop_revoked(&devices);
            }
        }
    });
    let accept = tokio::spawn(async move {
        let (knocking, guests) = (Places::new(HANDSHAKES), Places::new(GUESTS));
        let slots = Arc::new(Semaphore::new(128));
        loop {
            let Ok((tcp, address)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
            let knock = knocking.take();
            let (acceptor, devices, sessions, send, guests) = (acceptor.clone(), devices.clone(), sessions.clone(), send.clone(), guests.clone());
            tokio::spawn(async move {
                let _ = tcp.set_nodelay(true);
                let io = tokio::select! {
                    io = tokio::time::timeout(HANDSHAKE, acceptor.accept(tcp)) => io,
                    () = knock.ended.cancelled() => return,
                };
                let Ok(Ok(io)) = io else { return };
                drop(knock);
                let certificate = io.get_ref().1.peer_certificates().and_then(|chain| chain.first()).map(|der| identity::fingerprint(der));
                let device = certificate.and_then(|certificate| devices.find(&certificate));
                let (ended, own, guest) = match &device {
                    Some(device) => {
                        let session = sessions.of(&device.id);
                        let Ok(own) = session.places.try_acquire_owned() else { return };
                        (session.ended, Some(own), None)
                    }
                    None if certificate.is_some() => return,
                    None => {
                        let guest = guests.take();
                        let end = guest.ended.clone();
                        tokio::spawn(async move { tokio::time::sleep(PAIRING).await; end.cancel(); });
                        (guest.ended.clone(), None, Some(guest))
                    }
                };
                let io = Guarded { io, ended: Box::pin(ended.cancelled_owned()), _slot: slot, _own: own, _guest: guest };
                let _ = send.send((io, Peer { address, device })).await;
            });
        }
    });

    let app = app.layer(middleware::from_fn(paired_only));
    let app = Router::new()
        .route("/v1/pair", post(pair).layer(DefaultBodyLimit::max(4096)))
        .with_state(edge)
        .merge(app);
    let result = axum::serve(Accepted { address, connections }, app.into_make_service_with_connect_info::<Peer>()).await;
    accept.abort();
    reaper.abort();
    Ok(result?)
}

async fn paired_only(ConnectInfo(peer): ConnectInfo<Peer>, mut request: Request, next: Next) -> Response {
    let Some(device) = peer.device else {
        return (StatusCode::FORBIDDEN, "Pair this phone first.").into_response();
    };
    request.extensions_mut().insert(device);
    next.run(request).await
}

async fn pair(State(edge): State<Arc<Edge>>, Json(introduction): Json<pairing::Introduction>) -> Response {
    let result = tokio::task::spawn_blocking(move || pairing::accept(&edge.dir, &edge.identity, &introduction)).await;
    match result {
        Ok(Ok(welcome)) => Json(welcome).into_response(),
        Ok(Err(error)) => (StatusCode::FORBIDDEN, format!("{error:#}")).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The phone a handler is serving.
pub type Phone = Extension<Device>;

/// Tells the window and the CLI that the service runs, and on which port.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Running {
    pub pid: u32,
    pub port: u16,
}

/// The service holds this lock for as long as it lives. A process ID alone says little: after a restart
/// of the Mac, another program has that number.
fn service_lock(dir: &Path, create: bool) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).write(create).create(create).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(dir.join("service.lock"))
}

pub fn publish_running(dir: &Path, port: u16) -> Result<()> {
    store::private_dir(dir)?;
    let lock = service_lock(dir, true)?;
    // `running` holds the lock for a moment while it looks, so one refusal does not mean another service.
    let free = (0..20).any(|_| lock.try_lock().is_ok() || { std::thread::sleep(Duration::from_millis(10)); false });
    anyhow::ensure!(free, "The remote service already runs.");
    // The system frees the lock when this process ends, however it ends.
    std::mem::forget(lock);
    store::write(&dir.join("service.json"), &serde_json::to_vec(&Running { pid: std::process::id(), port })?)
}

pub fn running(dir: &Path) -> Option<Running> {
    // A lock that can be taken has no service behind it. Shared, so two that look do not see each other.
    if service_lock(dir, false).ok()?.try_lock_shared().is_ok() { return None; }
    serde_json::from_slice(&store::read(&dir.join("service.json")).ok()??).ok()
}
