//! The control channel: JSON requests from the phone, answers, and events.
//!
//! `{"id":7,"method":"edit.apply","params":{…}}` → `{"id":7,"result":{…}}` or `{"id":7,"error":"…"}`.
//! Requests that change a project run one at a time and in order. Others run side by side.
use super::*;
use axum::{Json, extract::{Path, ws::{Message, WebSocket}}, http::{StatusCode, header}, response::IntoResponse};
use std::io::Write;
use tokio::sync::{Semaphore, mpsc};

const MAX_REQUEST: usize = 4 * 1024 * 1024;
/// A phone that lost its network says nothing. Two missed pings end the connection.
const PING: Duration = Duration::from_secs(10);
/// A longer change would block the channel for seconds on a slow network. The phone fetches the project instead,
/// compressed and beside this channel.
const MOST_CHANGE: usize = 128 * 1024;

fn too_long(event: &Event) -> bool {
    event.name == "project.changed" && event.body.len() > MOST_CHANGE
}

fn resync_body(op: Option<&str>) -> String {
    match op {
        Some(op) => json!({"event": "resync", "op": op}).to_string(),
        None => r#"{"event":"resync"}"#.to_owned(),
    }
}

thread_local! {
    static CALLER_DEVICE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The paired device ID for the request currently being answered on this thread.
pub(super) fn caller_device() -> Option<String> {
    CALLER_DEVICE.with(|slot| slot.borrow().clone())
}

struct CallerGuard;
impl Drop for CallerGuard {
    fn drop(&mut self) {
        CALLER_DEVICE.with(|slot| *slot.borrow_mut() = None);
    }
}

pub(super) async fn upgrade(State(remote): State<Arc<Remote>>, Extension(device): Extension<Device>, socket: WebSocketUpgrade) -> Response {
    socket.max_message_size(MAX_REQUEST).on_upgrade(move |socket| serve(remote, device, socket))
}

#[derive(serde::Deserialize)]
struct Request {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

/// Sends, or gives up on a phone that stopped reading. Without the limit the pings would stop too.
pub(super) async fn send(socket: &mut WebSocket, message: Message) -> Result<()> {
    tokio::time::timeout(PING * 2, socket.send(message)).await.context("the phone stopped reading")??;
    Ok(())
}

/// Counts an open phone for as long as it lives, also when the connection's task is dropped.
struct Present(Arc<Remote>);

impl Drop for Present {
    fn drop(&mut self) { self.0.phones.fetch_sub(1, std::sync::atomic::Ordering::Relaxed); }
}

async fn serve(remote: Arc<Remote>, device: Device, mut socket: WebSocket) {
    remote.phones.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _present = Present(remote.clone());
    let mut events = remote.events.subscribe();
    let (reply, mut replies) = mpsc::channel::<String>(64);
    let (ordered, mut edits) = mpsc::channel::<Request>(256);
    let opened: Arc<Mutex<Option<String>>> = Default::default();
    let (seen, id) = (plastic_remote::devices::Devices::new(&remote.state), device.id.clone());
    tokio::task::spawn_blocking(move || seen.seen(&id));

    let worker = tokio::spawn({
        let (remote, reply, opened, device_id) = (remote.clone(), reply.clone(), opened.clone(), device.id.clone());
        async move {
            while let Some(request) = edits.recv().await {
                answer(&remote, &opened, &device_id, request, &reply).await;
            }
        }
    });
    let (busy, waiting) = (Arc::new(Semaphore::new(6)), Arc::new(Semaphore::new(512)));
    let mut ping = tokio::time::interval(PING);
    let mut silent = 0;
    loop {
        let sent = tokio::select! {
            // A change goes out before the answer to the edit that made it, so the phone never drops its own
            // picture of the edit before it has the real one.
            biased;
            event = events.recv() => match event {
                Ok(event) if event.project == *lock(&opened) && too_long(&event) => {
                    send(&mut socket, Message::Text(resync_body(event.op.as_deref()).into())).await
                }
                Ok(event) if event.project.is_none() || event.project == *lock(&opened) => {
                    send(&mut socket, Message::Text((&*event.body).into())).await
                }
                Ok(_) => Ok(()),
                // Too far behind to patch: the phone loads the project again.
                Err(broadcast::error::RecvError::Lagged(_)) => send(&mut socket, Message::Text(r#"{"event":"resync"}"#.into())).await,
                Err(broadcast::error::RecvError::Closed) => break,
            },
            Some(text) = replies.recv() => send(&mut socket, Message::Text(text.into())).await,
            message = socket.recv() => {
                silent = 0;
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(request) = serde_json::from_str::<Request>(&text) else { break };
                if request.method == "ping" {
                    // Six slow questions must not look like a dead connection.
                    let _ = reply.try_send(json!({"id": request.id, "result": {}}).to_string());
                } else if request.method.starts_with("edit.") {
                    // A full queue means the phone is far ahead of the disk. Waiting here slows it down.
                    let _ = ordered.send(request).await;
                } else {
                    // The app never has this many open questions. Something else is asking.
                    let Ok(waiting) = waiting.clone().try_acquire_owned() else { break };
                    let (remote, reply, opened, busy, device_id) = (remote.clone(), reply.clone(), opened.clone(), busy.clone(), device.id.clone());
                    tokio::spawn(async move {
                        let _waiting = waiting;
                        let _turn = busy.acquire_owned().await;
                        answer(&remote, &opened, &device_id, request, &reply).await;
                    });
                }
                Ok(())
            }
            _ = ping.tick() => {
                silent += 1;
                if silent > 2 { break; }
                send(&mut socket, Message::Ping(Default::default())).await
            }
        };
        if sent.is_err() { break; }
    }
    // Edits already received still finish: the phone will ask again and get the same answer.
    drop(ordered);
    let _ = worker.await;
}

async fn answer(remote: &Arc<Remote>, opened: &Arc<Mutex<Option<String>>>, device_id: &str, request: Request, reply: &mpsc::Sender<String>) {
    let (remote, opened, device_id) = (remote.clone(), opened.clone(), device_id.to_owned());
    let id = request.id;
    let result = tokio::task::spawn_blocking(move || {
        CALLER_DEVICE.with(|slot| *slot.borrow_mut() = Some(device_id));
        let _guard = CallerGuard;
        call(&remote, &opened, &request.method, &request.params)
    }).await;
    let body = match result {
        Ok(Ok(result)) => json!({"id": id, "result": result}),
        Ok(Err(error)) => json!({"id": id, "error": format!("{error:#}")}),
        Err(_) => json!({"id": id, "error": "Plastic hit a problem with this request."}),
    };
    let _ = reply.send(body.to_string()).await;
}

pub(super) fn text<'a>(params: &'a Value, key: &str) -> Result<&'a str> {
    params[key].as_str().filter(|text| !text.is_empty()).with_context(|| format!("{key} is missing"))
}

fn call(remote: &Arc<Remote>, opened: &Mutex<Option<String>>, method: &str, params: &Value) -> Result<Value> {
    match method {
        "ping" => return Ok(json!({})),
        "hello" => return Ok(json!({
            "mac": plastic_remote::address::mac_name(), "version": env!("CARGO_PKG_VERSION"), "protocol": 1,
            // The phone keeps these, so it still finds the Mac after a network change on either side.
            "addresses": plastic_remote::address::reachable(&plastic_remote::settings::Settings::read(&remote.state)?.addresses), "port": remote.port,
        })),
        "project.open" => {
            let id = text(params, "project")?;
            // Before the project loads. A slow one that the phone has left again must not replace the one opened after it.
            *lock(opened) = Some(id.to_owned());
            let session = remote.session(id).inspect_err(|_| {
                let mut current = lock(opened);
                if current.as_deref() == Some(id) { *current = None; }
            })?;
            session.poll(remote);
            let mut body = session.summary();
            body["id"] = json!(session.id);
            body["version"] = json!(session.version());
            return Ok(body);
        }
        "project.close" => {
            let mut current = lock(opened);
            // A late close from an earlier project must not clear the one opened after it.
            if params["project"].as_str().is_none_or(|id| current.as_deref() == Some(id)) {
                *current = None;
            }
            return Ok(json!({}));
        }
        _ => {}
    }
    let modules = [
        library::call, jobs::call, captions::call, chat_service::call, export::call, inspector::call, media::call,
        settings::call, subject::call, timeline_tools::call, viewer::call,
    ];
    if let Some(result) = modules.iter().find_map(|call| call(remote, method, params)) { return result; }
    let session = || remote.session(text(params, "project")?);
    match method {
        "edit.apply" => {
            let ops: Vec<Op> = serde_json::from_value(params["ops"].clone()).context("read the edit")?;
            anyhow::ensure!(!ops.is_empty(), "The edit is empty.");
            let op = if ops.len() == 1 { ops.into_iter().next().expect("one op") } else { Op::Batch { ops } };
            session()?.change(remote, text(params, "op")?, params["label"].as_str().unwrap_or("edit from iPhone"),
                |project| prepare_project_edit(project, &op).map(|state| (state.project, state.selected)))
        }
        "edit.undo" => session()?.step(remote, text(params, "op")?, true, params["seen"].as_str()),
        "edit.redo" => session()?.step(remote, text(params, "op")?, false, params["seen"].as_str()),
        _ => anyhow::bail!("This Mac does not know \"{method}\". Update Plastic on your Mac."),
    }
}

/// The whole project, compressed. The control channel sends only changes after this.
pub(super) async fn snapshot(State(remote): State<Arc<Remote>>, Path(id): Path<String>) -> Response {
    let body = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&serde_json::to_vec(&remote.session(&id)?.snapshot())?)?;
        Ok(gz.finish()?)
    }).await;
    match body {
        Ok(Ok(body)) => ([(header::CONTENT_TYPE, "application/json"), (header::CONTENT_ENCODING, "gzip")], body).into_response(),
        Ok(Err(error)) => (StatusCode::NOT_FOUND, Json(json!({"error": format!("{error:#}")}))).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_long_only_matches_project_changed_and_resync_keeps_op() {
        let big = "x".repeat(MOST_CHANGE + 64);
        let chat = Event {
            project: Some("p".into()),
            name: "chat.changed",
            op: None,
            body: json!({"event": "chat.changed", "text": format!(r#"{{"event":"project.changed"}} {big}"#)}).to_string().into(),
        };
        assert!(!too_long(&chat));

        let change = Event {
            project: Some("p".into()),
            name: "project.changed",
            op: Some("op-big-0001".into()),
            body: json!({"event": "project.changed", "op": "op-big-0001", "pad": big}).to_string().into(),
        };
        assert!(too_long(&change));
        let resync: Value = serde_json::from_str(&resync_body(change.op.as_deref())).unwrap();
        assert_eq!(resync, json!({"event": "resync", "op": "op-big-0001"}));
        let plain: Value = serde_json::from_str(&resync_body(None)).unwrap();
        assert_eq!(plain, json!({"event": "resync"}));
    }

    #[test]
    fn a_slow_open_does_not_replace_the_project_opened_after_it() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(8).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let dir = scratch.path.join("a.plastic");
        let mut project = crate::tests::project();
        for track in &mut project.tracks { track.items.clear(); }
        project.save_new(&dir).unwrap();
        lock(&remote.sessions).insert("proj-a".into(), Arc::new(session::Session::open("proj-a", &dir).unwrap()));
        let opened = Mutex::new(None);
        std::thread::scope(|scope| {
            // The first project hangs here, as a large one does on a slow disk.
            let held = lock(&remote.sessions);
            let slow = scope.spawn(|| call(&remote, &opened, "project.open", &json!({"project": "proj-a"})));
            let mut tries = 0;
            while lock(&opened).as_deref() != Some("proj-a") {
                tries += 1;
                assert!(tries < 500, "the phone's project is known only after it has loaded");
                std::thread::sleep(Duration::from_millis(10));
            }
            *lock(&opened) = Some("proj-b".into());
            drop(held);
            slow.join().unwrap().unwrap();
        });
        assert_eq!(*lock(&opened), Some("proj-b".to_owned()));
    }

    #[test]
    fn project_close_ignores_stale_project_id() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(8).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        let opened = Mutex::new(Some("proj-b".to_owned()));
        call(&remote, &opened, "project.close", &json!({"project": "proj-a"})).unwrap();
        assert_eq!(*lock(&opened), Some("proj-b".to_owned()));
        call(&remote, &opened, "project.close", &json!({"project": "proj-b"})).unwrap();
        assert_eq!(*lock(&opened), None);
    }
}
