//! The iPhone remote's Mac half: `plastic-preview --remote-service`.
//!
//! It runs without a window. `plastic-remote` decides who may connect; the modules here edit projects
//! with the window's own functions, so both sides follow the same rules. An open window sees each
//! change through the project file, the same way it sees an agent's edit.
use super::*;
use anyhow::Context as _;
use axum::{Extension, Router, extract::{State, WebSocketUpgrade}, response::Response, routing::get};
use plastic_remote::devices::Device;
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::sync::broadcast;

mod awake;
mod captions;
mod chat_service;
mod control;
mod export;
mod files;
mod inspector;
mod jobs;
mod library;
mod magnet;
mod media;
mod player;
mod session;
mod settings;
mod subject;
mod timeline_tools;
mod upload;
mod viewer;

pub(crate) const MODE: &str = "--remote-service";

/// Everything the service shares between phones.
pub(crate) struct Remote {
    state: PathBuf,
    port: u16,
    sessions: Mutex<HashMap<String, Arc<session::Session>>>,
    events: broadcast::Sender<Event>,
    jobs: jobs::Jobs,
    /// Open control channels.
    phones: std::sync::atomic::AtomicUsize,
    chat: chat_service::ChatHub,
}

/// Something every phone that has `project` open should hear. `None` reaches all phones.
#[derive(Clone)]
pub(crate) struct Event {
    project: Option<String>,
    name: &'static str,
    /// For `project.changed`, the phone edit that caused it. Kept here so a `resync` still names it.
    op: Option<String>,
    body: Arc<str>,
}

impl Remote {
    fn emit(&self, project: Option<&str>, name: &'static str, mut body: Value) {
        let op = body["op"].as_str().map(str::to_owned);
        body["event"] = json!(name);
        // Nobody listening is not an error.
        let _ = self.events.send(Event { project: project.map(Into::into), name, op, body: body.to_string().into() });
    }

    /// The open session for a project ID, loading the project on first use.
    fn session(self: &Arc<Self>, id: &str) -> Result<Arc<session::Session>> {
        if let Some(open) = lock(&self.sessions).get(id) {
            return Ok(open.clone());
        }
        let dir = library::resolve(id)?;
        let opened = Arc::new(session::Session::open(id, &dir)?);
        Ok(lock(&self.sessions).entry(id.to_owned()).or_insert(opened).clone())
    }
}

/// A poisoned lock means another request panicked. The data behind these locks is replaced whole, so it is still valid.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let port = args.iter().position(|arg| arg == "--port").and_then(|i| args.get(i + 1))
        .map_or(Ok(plastic_remote::PORT), |port| port.parse()).context("--port needs a number")?;
    preview_quality::load();
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?.block_on(serve(port))
}

async fn serve(port: u16) -> Result<()> {
    let state = plastic_remote::state_dir()?;
    if let Some(other) = plastic_remote::server::running(&state) {
        anyhow::ensure!(other.pid == std::process::id(), "The remote service already runs (process {}).", other.pid);
    }
    let listener = match tokio::net::TcpListener::bind((std::net::Ipv6Addr::UNSPECIFIED, port)).await {
        Ok(listener) => listener,
        Err(error) => return Err(error).with_context(|| format!("port {port} is not free; pass --port with another number")),
    };
    let port = listener.local_addr()?.port();
    plastic_remote::server::publish_running(&state, port)?;
    let remote = Arc::new(Remote {
        state: state.clone(), port, sessions: Default::default(), events: broadcast::channel(256).0, jobs: Default::default(), phones: Default::default(),
        chat: Default::default(),
    });
    tokio::spawn(watch(remote.clone()));
    tokio::spawn(chat_service::poll_loop(remote.clone()));
    let app = Router::new()
        .route("/v1/control", get(control::upgrade))
        .route("/v1/preview", get(player::upgrade))
        .route("/v1/projects/{id}", get(control::snapshot))
        .merge(captions::routes()).merge(chat_service::routes()).merge(export::routes()).merge(inspector::routes())
        .merge(media::routes()).merge(settings::routes()).merge(timeline_tools::routes()).merge(upload::routes()).merge(viewer::routes())
        .with_state(remote);
    println!("Plastic remote service on port {port}");
    tokio::select! {
        result = plastic_remote::server::serve(listener, &state, app) => result,
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

/// Sees edits made by the window, the CLI and agents, and tells the phones.
async fn watch(remote: Arc<Remote>) {
    let mut tick = tokio::time::interval(Duration::from_millis(400));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut awake = awake::Awake::default();
    let devices = plastic_remote::devices::Devices::new(&remote.state);
    let mut paired: std::collections::HashSet<String> = devices.list().unwrap_or_default().into_iter().map(|device| device.id).collect();
    let mut cleaned: Option<std::time::Instant> = None;
    loop {
        tick.tick().await;
        // A list that cannot be read closes the connections, but it is no reason to end work.
        let now = devices.list().map_or_else(|_| paired.clone(), |list| list.into_iter().map(|device| device.id).collect());
        if paired.iter().any(|id| !now.contains(id)) {
            // Nobody can tell which phone started what, and a removed phone may be a stolen one. So all of it stops.
            remote.jobs.cancel_all();
            chat_service::stop_all(&remote);
        }
        paired = now;
        if cleaned.is_none_or(|at| at.elapsed() > Duration::from_secs(3600)) {
            cleaned = Some(std::time::Instant::now());
            let state = remote.state.clone();
            tokio::task::spawn_blocking(move || upload::cleanup(&state));
        }
        let always = plastic_remote::settings::Settings::read(&remote.state).is_ok_and(|settings| settings.stay_awake);
        let connected = remote.phones.load(std::sync::atomic::Ordering::Relaxed) > 0;
        awake.keep(connected || remote.jobs.busy() || chat_service::any_busy(&remote) || upload::busy(), always);
        if connected {
            // A Plastic window can change it, and each process keeps its own copy.
            viewer::read_quality();
        }
        let open: Vec<_> = lock(&remote.sessions).values().cloned().collect();
        for session in open {
            let remote = remote.clone();
            let _ = tokio::task::spawn_blocking(move || session.poll(&remote)).await;
        }
    }
}
