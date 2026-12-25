//! App settings, Mac window controls, recipes, project history, verify and Mac-hosted tools.
use super::*;
use axum::extract::Path as AxumPath;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use plastic_core::model::MediaKind;
use plastic_media::proxy::ProxyStatus;
use plastic_remote::{address, devices::Devices, settings::Settings as RemoteSettings};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

const PROTOCOL_VERSION: u32 = 1;
const MAX_FONT_QUERY: usize = 80;
const MAX_FONT_FAMILY: usize = 80;
const MAX_ADDRESSES: usize = 16;
const MAX_PACKAGES: usize = 32;
const FONT_CATEGORIES: &[&str] = &["sans-serif", "serif", "display", "handwriting", "monospace"];
const PROXY_RESOLUTIONS: &[u32] = &[720, 1080];
const ALLOWED_FPS: &[u32] = &[24, 25, 30, 48, 50, 60];

const LICENSES: &[(&str, &str, &str)] = &[
    ("Plastic", "MIT", "Video editor and iPhone remote."),
    ("gpui", "Apache-2.0", "GPU-accelerated desktop UI framework."),
    ("axum & tokio", "MIT", "Async HTTP and WebSocket transport."),
    ("rustls", "Apache-2.0 / ISC / MIT", "TLS 1.3 connection encryption."),
    ("serde & serde_json", "MIT / Apache-2.0", "Project and message serialization."),
    ("FFmpeg / whisper.cpp / Node.js", "External tools", "Used on your Mac when installed; not bundled in the iPhone app."),
];

static RECIPE_PREVIEWS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Default::default);
static PACKAGES: LazyLock<Mutex<HashMap<String, (String, PathBuf, String, u64)>>> = LazyLock::new(Default::default);

fn register_package(token: String, project_id: String, path: PathBuf, name: String, now: u64) {
    let mut all = lock(&PACKAGES);
    while all.len() >= MAX_PACKAGES {
        let Some(oldest) = all.iter().min_by_key(|(_, (.., made))| *made).map(|(k, _)| k.clone()) else { break };
        if let Some((_, existing, ..)) = all.remove(&oldest) {
            let _ = fs::remove_file(existing);
        }
    }
    all.insert(token, (project_id, path, name, now));
}

pub(super) fn routes() -> Router<Arc<Remote>> {
    Router::new()
        .route("/v1/recipes/preview/{id}", get(serve_recipe_preview))
        .route("/v1/packages/{token}", get(serve_package))
}

async fn serve_recipe_preview(AxumPath(id): AxumPath<String>, headers: HeaderMap) -> Response {
    if find_recipe(&id).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let path = lock(&RECIPE_PREVIEWS).get(&id).cloned();
    let Some(path) = path else { return StatusCode::NOT_FOUND.into_response() };
    files::send(&path, "video/mp4", &headers).await
}

async fn serve_package(AxumPath(token): AxumPath<String>, headers: HeaderMap) -> Response {
    if !is_hex_32(&token) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let entry = lock(&PACKAGES).get(&token).cloned();
    let Some((_, path, name, _)) = entry else { return StatusCode::NOT_FOUND.into_response() };
    let mut response = files::send(&path, "application/octet-stream", &headers).await;
    if response.status().is_success() || response.status() == StatusCode::PARTIAL_CONTENT {
        let safe_name = sanitize_download_name(&name);
        if let Ok(value) = header::HeaderValue::from_str(&format!("attachment; filename=\"{safe_name}\"")) {
            response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
        }
    }
    response
}

fn is_hex_32(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn random_token() -> Result<String> {
    let mut bytes = [0_u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(hex::encode(bytes))
}

fn sanitize_download_name(name: &str) -> String {
    let cleaned: String = name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '-' })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() { "project.plasticproj".into() } else { trimmed.to_owned() }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
}

fn plastic_command(args: &[OsString]) -> Result<Command> {
    let cli = chat::plastic_cli().context("The plastic command is not next to the app.")?;
    let mut command = Command::new(cli);
    command.arg("--json").args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    Ok(command)
}

fn run_plastic_json(args: &[OsString]) -> Result<Value> {
    plastic_reply(plastic_command(args)?.output().context("start plastic")?, false)
}

fn run_plastic_json_any_exit(args: &[OsString]) -> Result<Value> {
    plastic_reply(plastic_command(args)?.output().context("start plastic")?, true)
}

fn plastic_reply(output: std::process::Output, allow_nonzero_with_json: bool) -> Result<Value> {
    let text = String::from_utf8_lossy(&output.stdout);
    let parsed = serde_json::from_str(&text).ok()
        .or_else(|| text.lines().rev().find_map(|line| serde_json::from_str(line).ok()));
    if allow_nonzero_with_json && let Some(value) = parsed {
        return Ok(value);
    }
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let msg = err.lines().rev().find(|l| !l.trim().is_empty())
            .map(|l| l.trim().trim_start_matches("Error: ").to_owned())
            .unwrap_or_else(|| "The command failed.".into());
        anyhow::bail!("{msg}");
    }
    parsed.context("Could not read Plastic's reply.")
}

fn find_recipe(id: &str) -> Option<&'static Value> {
    u4_recipes::catalog().iter().find(|recipe| u4_recipes::field(recipe, "id") == id)
}

fn settings_get(remote: &Arc<Remote>) -> Result<Value> {
    let saved = RemoteSettings::read(&remote.state)?;
    let caller = control::caller_device();
    let devices: Vec<_> = Devices::new(&remote.state).list().unwrap_or_default().into_iter()
        .map(|device| json!({
            "id": device.id,
            "name": device.name,
            "model": device.model,
            "paired_at": device.paired_at,
            "last_seen": device.last_seen,
            "is_this_device": caller.as_deref() == Some(device.id.as_str()),
        }))
        .collect();
    let mut onboarding = u5_dashboard::u5_settings::Onboarding::at(home_dir().as_deref());
    let onboarding_error = onboarding.load().err().map(|error| format!("{error:#}"));
    let library_location = u5_projects::library_root().ok().map(|p| p.display().to_string()).unwrap_or_default();
    let library_overridden = std::env::var_os("PLASTIC_LIBRARY").is_some_and(|v| !v.is_empty());
    viewer::read_quality();
    let quality_options: Vec<_> = preview_quality::ALL.iter()
        .map(|(percent, label)| json!({ "percent": percent, "label": label }))
        .collect();
    let licenses: Vec<_> = LICENSES.iter()
        .map(|(name, license, note)| json!({ "name": name, "license": license, "note": note }))
        .collect();
    Ok(json!({
        "mac_name": address::mac_name(),
        "mac_version": env!("CARGO_PKG_VERSION"),
        "protocol": PROTOCOL_VERSION,
        "port": remote.port,
        "addresses": address::reachable(&saved.addresses),
        "extra_addresses": saved.addresses,
        "stay_awake": saved.stay_awake,
        "this_device_id": caller,
        "devices": devices,
        "preview_quality": {
            "percent": preview_quality::percent(),
            "options": quality_options,
        },
        "library": {
            "location": library_location,
            "overridden": library_overridden,
        },
        "privacy_note": u5_dashboard::u5_settings::PRIVACY_NOTE,
        "onboarding_completed": onboarding.completed,
        "onboarding_error": onboarding_error,
        "links": {
            "website": "https://github.com/codenameakshay/plastic-v2",
            "issues": "https://github.com/codenameakshay/plastic-v2/issues/new",
            "releases": "https://github.com/codenameakshay/plastic-v2/releases",
        },
        "licenses": licenses,
    }))
}

fn validate_extra_address(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    anyhow::ensure!(!trimmed.is_empty(), "Enter an address.");
    anyhow::ensure!(trimmed.len() <= 253, "Shorten that address.");
    plastic_remote::agent::check_address(trimmed)?;
    Ok(trimmed.to_owned())
}

fn settings_set_addresses(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let list = params["addresses"].as_array().context("addresses must be a list.")?;
    anyhow::ensure!(list.len() <= MAX_ADDRESSES, "Keep at most {MAX_ADDRESSES} extra addresses.");
    let mut cleaned = Vec::with_capacity(list.len());
    for entry in list {
        let raw = entry.as_str().context("Each address must be text.")?;
        let checked = validate_extra_address(raw)?;
        if !cleaned.contains(&checked) {
            cleaned.push(checked);
        }
    }
    let saved = RemoteSettings::change(&remote.state, |settings| settings.addresses = cleaned.clone())?;
    Ok(json!({
        "extra_addresses": saved.addresses,
        "addresses": address::reachable(&saved.addresses),
    }))
}

fn settings_set_awake(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let on = params["stay_awake"].as_bool().context("stay_awake must be true or false.")?;
    let saved = RemoteSettings::change(&remote.state, |settings| settings.stay_awake = on)?;
    Ok(json!({ "stay_awake": saved.stay_awake }))
}

fn settings_unpair_self(remote: &Arc<Remote>) -> Result<Value> {
    let id = control::caller_device().context("Could not identify this phone.")?;
    Devices::new(&remote.state).revoke(&id)?;
    Ok(json!({ "removed": id }))
}

/// Removes another phone, such as a lost one. `revoke` refuses an ID that is not paired.
fn settings_unpair(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let id = control::text(params, "device")?;
    Devices::new(&remote.state).revoke(id)?;
    Ok(json!({ "removed": id }))
}

fn settings_reset_onboarding(params: &Value) -> Result<Value> {
    let completed = params["completed"].as_bool().context("completed must be true or false.")?;
    let mut onboarding = u5_dashboard::u5_settings::Onboarding::at(home_dir().as_deref());
    onboarding.set_completed(completed)?;
    Ok(json!({ "onboarding_completed": onboarding.completed }))
}

fn doctor_report() -> Result<Value> {
    let raw = run_plastic_json_any_exit(&[OsString::from("doctor")])?;
    let mut checks = Vec::new();
    if let Some(tools) = raw["tools"].as_object() {
        for name in ["ffmpeg", "ffprobe", "whisper-cli", "node", "yt-dlp"] {
            let path = tools.get(name).and_then(Value::as_str);
            let version = raw["tool_versions"][name].as_str();
            let required = name != "yt-dlp";
            let fix = if path.is_some() {
                None
            } else if name == "yt-dlp" {
                raw["yt_dlp"]["fix"].as_str().map(str::to_owned)
            } else {
                Some(format!("Install {name} on your Mac (for example with Homebrew)."))
            };
            checks.push(json!({
                "id": name,
                "name": name,
                "ok": path.is_some(),
                "required": required,
                "summary": version.or_else(|| if path.is_some() { Some("Installed") } else { Some("Missing") }),
                "fix": fix,
                "detail": path,
            }));
        }
    }
    let whisper_ok = raw["whisper_model"]["present"] == true;
    checks.push(json!({
        "id": "whisper_model",
        "name": "Whisper model",
        "ok": whisper_ok,
        "required": true,
        "summary": if whisper_ok { "Installed" } else { "Missing" },
        "fix": (!whisper_ok).then_some("Download the Whisper model on your Mac (see the Plastic README)."),
        "detail": raw["whisper_model"]["path"],
    }));
    let chrome_ok = raw["chromium"]["present"] == true;
    checks.push(json!({
        "id": "chromium",
        "name": "Headless browser",
        "ok": chrome_ok,
        "required": true,
        "summary": if chrome_ok { "Ready" } else { "Missing" },
        "fix": (!chrome_ok).then(|| raw["chromium"]["fix"].as_str().or(raw["chromium"]["error"].as_str())
            .unwrap_or("Run a code graphic preview on your Mac or set PLASTIC_CHROME.").to_owned()),
        "detail": raw["chromium"]["path"],
    }));
    let renderer_ok = raw["code_renderer"]["present"] == true && raw["code_renderer"]["dependencies_present"] == true;
    checks.push(json!({
        "id": "code_renderer",
        "name": "Code graphics renderer",
        "ok": renderer_ok,
        "required": true,
        "summary": if renderer_ok { "Ready" } else { "Incomplete" },
        "fix": raw["code_renderer"]["fix"].as_str().map(str::to_owned),
        "detail": raw["code_renderer"]["path"],
    }));
    Ok(json!({
        "ok": raw["ok"] == true,
        "project_count": raw["project_count"],
        "setup": raw["setup"],
        "checks": checks,
    }))
}

fn agent_tools_preview() -> Result<Value> {
    let cli = chat::plastic_cli().context("Install the Plastic CLI to set up agent tools.")?;
    let installer = cli.display().to_string();
    let plan = u5_dashboard::u5_settings::InstallPlan::preview(cli)?;
    let groups: Vec<_> = ["Skills and CLI link", "MCP configurations"].into_iter()
        .zip(&plan.targets)
        .map(|(label, paths)| {
            let items: Vec<_> = paths.iter().map(|path| {
                let parent = path.parent().and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy();
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                json!({ "short": format!("{parent}/{name}"), "full": path.display().to_string() })
            }).collect();
            json!({ "label": label, "targets": items })
        })
        .collect();
    Ok(json!({ "groups": groups, "plan": plan_id(&plan.targets), "installer": installer }))
}

/// Stands for the destinations that a person looked at, so the install can tell when they changed.
fn plan_id(targets: &[Vec<PathBuf>; 2]) -> String {
    plastic_core::merge::revision(json!(targets).to_string().as_bytes())
}

fn agent_tools_install(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let reviewed = control::text(params, "plan")?.to_owned();
    jobs::start(remote, "agent_tools", "Install agent tools", None, move |handle| {
        handle.progress(None, "Checking install destinations…");
        let cli = chat::plastic_cli().context("Install the Plastic CLI to set up agent tools.")?;
        let plan = u5_dashboard::u5_settings::InstallPlan::preview(cli)?;
        anyhow::ensure!(plan_id(&plan.targets) == reviewed, "Install destinations changed. Preview them again before installing.");
        handle.progress(None, "Installing skills and MCP tools…");
        plan.confirm()?;
        Ok(json!({ "message": "Agent skills and MCP tools installed. Restart your agent to load them." }))
    })
}

fn check_update() -> Result<Value> {
    let report = run_plastic_json(&["update".into(), "--check".into()])?;
    Ok(json!({ "available": report["update_available"] == true, "commits": report["commits_available"] }))
}

fn update_downloader(remote: &Arc<Remote>) -> Result<Value> {
    jobs::start(remote, "tools", "Update the video downloader", None, |handle| {
        handle.progress(None, "Downloading the newest yt-dlp…");
        Ok(json!({ "version": handle.plastic(&["download".into(), "--update".into()])?["version"] }))
    })
}

/// Exports that agents and the command line run in the background. Those are not jobs of this service.
fn mac_exports() -> Result<Value> {
    let report = run_plastic_json(&["jobs".into(), "list".into()])?;
    let name = |path: &Value| path.as_str().and_then(|path| Path::new(path).file_name()).map(|name| name.to_string_lossy().into_owned());
    let exports: Vec<_> = report["jobs"].as_array().into_iter().flatten().take(40).map(|job| json!({
        "id": job["jobId"], "name": name(&job["out"]), "project": name(&job["project"]),
        "state": job["state"], "status": job["status"], "percent": job["progress"],
    })).collect();
    Ok(json!({ "exports": exports }))
}

fn cancel_mac_export(params: &Value) -> Result<Value> {
    let wanted = control::text(params, "id")?;
    let listed = mac_exports()?;
    anyhow::ensure!(listed["exports"].as_array().into_iter().flatten().any(|export| export["id"] == wanted), "That export is gone.");
    run_plastic_json(&["jobs".into(), "cancel".into(), wanted.into()])?;
    Ok(json!({}))
}

fn shortcuts_list() -> Result<Value> {
    let file = x2_bindings::settings_file()?;
    let bindings = x2_bindings::Bindings::load(&file).unwrap_or_default();
    let rows: Vec<_> = project_menus::palette_rows(&bindings)
        .map(|row| json!({ "group": row.group, "label": row.label, "key": row.key }))
        .collect();
    Ok(json!({ "shortcuts": rows }))
}

fn send_mailbox_command(dir: &Path, mut cmd: Value) -> Result<Value> {
    let state_dir = dir.join(".plastic");
    anyhow::ensure!(plastic_core::external_writer::has_live_window_lease(&state_dir),
        "No Plastic window has this project open on your Mac.");
    let lock_file = OpenOptions::new().create(true).truncate(false).write(true)
        .open(state_dir.join("command.lock")).context("Open window command lock")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match lock_file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                anyhow::bail!("The Mac window is busy with another command. Try again.");
            }
            Err(error) => return Err(error).context("Lock window command mailbox"),
        }
    }
    let state_path = state_dir.join("app.json");
    let before: Value = serde_json::from_slice(&fs::read(&state_path).context("Read Mac window state")?)
        .context("Parse Mac window state")?;
    let next_id = before["last_command"].as_u64().unwrap_or(0) + 1;
    cmd["id"] = json!(next_id);
    app::atomic_json(&state_dir.join("command.json"), &cmd).context("Send command to Mac window")?;
    let sent = Instant::now();
    let mut patience = Duration::from_secs(5);
    while sent.elapsed() < patience {
        if !plastic_core::external_writer::has_live_window_lease(&state_dir) {
            return Ok(session::mac_window_json(dir));
        }
        if let Ok(bytes) = fs::read(&state_path)
            && let Ok(now) = serde_json::from_slice::<Value>(&bytes)
            && now["last_command"].as_u64().is_some_and(|seen| seen >= next_id)
        {
            if now["saving"] == true {
                // Drawing changed graphics to check them takes a while.
                patience = Duration::from_secs(120);
            } else if let Some(error) = now["command_error"].as_str().filter(|s| !s.is_empty()) {
                anyhow::ensure!(!error.starts_with("unknown app command"), "Restart Plastic on your Mac. This window is from an older version.");
                anyhow::bail!("{error}");
            } else {
                return Ok(now);
            }
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    anyhow::bail!("The Mac window did not answer in time. Check the window on your Mac.")
}

/// What the phone shows about the window, with names in place of keys and paths.
fn mac_window(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    session.poll(remote);
    let (project, _) = session.project();
    let mut window = session::mac_window_json(&session.dir);
    let names: Vec<_> = window["conflicts"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .map(|key| conflict_name(&project, key)).collect();
    window["conflict_names"] = json!(names);
    if let Some(state) = session::window_state(&session.dir) {
        for key in ["startup", "saving"] { window[key] = state[key].clone(); }
        window["selected"] = json!(state["selection"].as_str().map(|id| conflict_name(&project, id)));
        window["export_percent"] = state["exporting"]["percent"].clone();
    }
    Ok(window)
}

/// Words for a key from `merge`. What is not a key is a sentence about a problem.
fn conflict_name(project: &plastic_core::model::Project, key: &str) -> String {
    let track = |id: &str| project.tracks.iter().find(|track| track.id == id).map_or("a removed track", |track| track.name.as_str()).to_owned();
    match key.split_once(':') {
        Some(("track", id)) => format!("Track: {}", track(id)),
        Some(("item-order", id)) => format!("Order of the clips on {}", track(id)),
        Some(("media", id)) => format!("Media: {}", project.media.get(id).map_or("a removed file", |media| media.name.as_str())),
        Some(("marker", id)) => format!("Marker: {}", project.markers.iter().find(|marker| marker.id == id).map_or("removed", |marker| marker.name.as_str())),
        Some(("canvas", _)) => "Frame size or rate".into(),
        _ => match (key, ops::find(project, key)) {
            (_, Some((row, col))) => project.tracks[row].items[col].name.clone(),
            ("name", _) => "Project name".into(),
            ("track-order", _) => "Order of the tracks".into(),
            _ if key.contains(' ') => key.to_owned(),
            _ => "A clip that one side removed".into(),
        },
    }
}

fn mac_window_open(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let dir = library::resolve(project_id)?;
    let is_open = || plastic_core::external_writer::has_live_window_lease(&dir.join(".plastic"));
    if is_open() {
        run_plastic_json(&["app".into(), "switch".into(), dir.as_os_str().to_owned()])
            .context("The window is open, but it could not come to the front")?;
        return mac_window(remote, project_id);
    }
    // Its own group, because launchd ends the service's group when the service stops.
    let mut editor = Command::new(std::env::current_exe()?).arg(&dir).stdin(Stdio::null()).process_group(0)
        .spawn().context("Open the project editor")?;
    let started = Instant::now();
    while !is_open() {
        anyhow::ensure!(editor.try_wait()?.is_none(), "Plastic could not open this project on your Mac.");
        if started.elapsed() > Duration::from_secs(20) { break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    let opened = is_open();
    std::thread::spawn(move || editor.wait());
    anyhow::ensure!(opened, "The window did not open yet. Check your Mac.");
    mac_window(remote, project_id)
}

fn mac_save(remote: &Arc<Remote>, project_id: &str, keep_yours: bool) -> Result<Value> {
    let dir = library::resolve(project_id)?;
    let state = send_mailbox_command(&dir, json!({ "cmd": if keep_yours { "keep_yours" } else { "save" } })).map_err(|error| {
        // The window's own words name its keyboard shortcuts.
        match session::window_state(&dir).and_then(|state| state["conflict_count"].as_u64()) {
            None | Some(0) => error,
            Some(_) => anyhow::anyhow!("Not saved: the window and the saved project changed the same items. Choose a version in Mac Window."),
        }
    })?;
    // A window from before `saving` does not say why a save failed, only that it is still unsaved.
    anyhow::ensure!(!(state["saving"].is_null() && state["dirty"] == true), "Not saved: {}", state["status"].as_str().unwrap_or("check the window on your Mac."));
    mac_window(remote, project_id)
}

fn mac_take_theirs(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    send_mailbox_command(&library::resolve(project_id)?, json!({ "cmd": "take_theirs" }))?;
    mac_window(remote, project_id)
}

/// Drops everything that the window did not save.
fn mac_discard(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let state = send_mailbox_command(&library::resolve(project_id)?, json!({ "cmd": "reload" }))?;
    anyhow::ensure!(state["dirty"] != true, "The window kept its edits. Wait until its chat is done, then try again.");
    mac_window(remote, project_id)
}

fn close_window(dir: &Path, command: &str) -> Result<()> {
    send_mailbox_command(dir, json!({ "cmd": command }))?;
    let asked = Instant::now();
    while let Some(state) = session::window_state(dir) {
        if state["closing"] == false && let Some(error) = state["command_error"].as_str() { anyhow::bail!("{error}"); }
        anyhow::ensure!(asked.elapsed() < Duration::from_secs(10), "The window is still open. Check your Mac.");
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn mac_close(remote: &Arc<Remote>, project_id: &str, params: &Value) -> Result<Value> {
    let dir = library::resolve(project_id)?;
    match params["unsaved"].as_str() {
        Some("save") => { mac_save(remote, project_id, false)?; close_window(&dir, "close")?; }
        Some("discard") => close_window(&dir, "discard_close")?,
        _ => close_window(&dir, "close")?,
    }
    mac_window(remote, project_id)
}

/// Moves the window to what the phone shows, to carry on there.
fn mac_show(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let frame = params["frame"].as_u64().filter(|frame| *frame <= project.duration().frame_ceil(project.canvas.fps))
        .context("That time is not in the project.")?;
    let item = params["item"].as_str().filter(|id| ops::find(&project, id).is_some());
    send_mailbox_command(&session.dir, json!({ "cmd": "seek", "at": frame as f64 / f64::from(project.canvas.fps) }))?;
    send_mailbox_command(&session.dir, json!({ "cmd": "select", "item": item }))?;
    Ok(json!({}))
}

/// The draft of a window that ended without saving. While a window works, its draft file is only its own backup.
fn crash_draft(dir: &Path) -> Result<Option<w2_project_recovery::DraftRecovery>> {
    if session::window_state(dir).is_some_and(|state| state["startup"] != "recovery") { return Ok(None); }
    if !dir.join(".plastic").exists() { return Ok(None); }
    w2_project_recovery::DraftFile::new(dir).read()
}

fn chosen_draft(dir: &Path, id: &str) -> Result<w2_project_recovery::DraftRecovery> {
    crash_draft(dir)?.filter(|draft| draft.fingerprint == id).context("That draft is no longer there.")
}

fn recovery_get(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let Some(draft) = crash_draft(&session.dir)? else { return Ok(json!({ "draft": Value::Null })) };
    let written = fs::metadata(session.dir.join(".plastic/editor-recovery.json")).and_then(|meta| meta.modified()).ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map(|at| at.as_secs());
    let mut answer = json!({ "id": draft.fingerprint, "written": written });
    match draft.onto(&session.dir, &project) {
        Ok((recovered, conflicts)) => {
            answer["usable"] = json!(true);
            answer["changes"] = json!(changed_names(&project, &recovered));
            answer["conflicts"] = json!(conflicts.iter().map(|key| conflict_name(&project, key)).collect::<Vec<_>>());
        }
        Err(error) => { answer["usable"] = json!(false); answer["reason"] = json!(format!("{error:#}")); }
    }
    Ok(json!({ "draft": answer }))
}

/// The clips that differ, for a person who decides about a draft.
fn changed_names(before: &plastic_core::model::Project, after: &plastic_core::model::Project) -> Vec<String> {
    let items = |project: &plastic_core::model::Project| -> std::collections::BTreeMap<String, plastic_core::model::Item> {
        project.tracks.iter().flat_map(|track| &track.items).map(|item| (item.id.clone(), item.clone())).collect()
    };
    let (old, new) = (items(before), items(after));
    let mut names: Vec<_> = new.iter().filter(|(id, item)| old.get(*id) != Some(item))
        .map(|(id, item)| format!("{}: {}", if old.contains_key(id) { "Changed" } else { "Added" }, item.name)).collect();
    names.extend(old.iter().filter(|(id, _)| !new.contains_key(*id)).map(|(_, item)| format!("Removed: {}", item.name)));
    if names.is_empty() { names.push("Project settings, tracks or media".into()); }
    names
}

fn recovery_apply(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let (op, id) = (control::text(params, "op")?, control::text(params, "draft")?);
    let session = remote.session(control::text(params, "project")?)?;
    // Verify the requested draft exists before closing the Mac window.
    let _ = chosen_draft(&session.dir, id)?;
    // The window at its recovery question holds nothing else, and it could not use the draft after this.
    if session::window_state(&session.dir).is_some_and(|state| state["startup"] == "recovery") { close_window(&session.dir, "close")?; }
    let answer = session.change(remote, op, "Recover unsaved Mac edits (iPhone)",
        |current| Ok((chosen_draft(&session.dir, id)?.onto(&session.dir, current)?.0, None)))?;
    if session::window_state(&session.dir).is_none() {
        // Now saved. A draft that arrived since then is another one and stays.
        let _ = w2_project_recovery::DraftFile::new(&session.dir).clear_matching(id);
    }
    Ok(answer)
}

fn recovery_discard(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let draft = chosen_draft(&session.dir, control::text(params, "draft")?)?;
    if session::window_state(&session.dir).is_some() { close_window(&session.dir, "close")?; }
    w2_project_recovery::DraftFile::new(&session.dir).clear_matching(&draft.fingerprint)?;
    Ok(json!({}))
}

fn recipes_list(params: &Value) -> Result<Value> {
    let query = params["query"].as_str().unwrap_or("").trim().to_lowercase();
    let kind_filter = match params["kind"].as_str().unwrap_or("all") {
        "edit" => u4_recipes::Kind::Edit,
        "grade" => u4_recipes::Kind::Grade,
        "scene" => u4_recipes::Kind::Scene,
        _ => u4_recipes::Kind::All,
    };
    let length_filter = match params["length"].as_str().unwrap_or("any") {
        "fixed" => u4_recipes::FormatFilter::Fixed,
        "flexible" => u4_recipes::FormatFilter::Flexible,
        _ => u4_recipes::FormatFilter::Any,
    };
    let aspect_filter = match params["aspect"].as_str().unwrap_or("any") {
        "fixed" => u4_recipes::FormatFilter::Fixed,
        "flexible" => u4_recipes::FormatFilter::Flexible,
        _ => u4_recipes::FormatFilter::Any,
    };
    let recipes: Vec<_> = u4_recipes::catalog().iter()
        .filter(|recipe| {
            let id = u4_recipes::field(recipe, "id");
            let name = u4_recipes::field(recipe, "name");
            let kind = u4_recipes::Kind::of(id);
            (kind_filter == u4_recipes::Kind::All || kind_filter == kind)
                && length_filter.accepts(recipe)
                && aspect_filter.accepts(recipe)
                && (query.is_empty() || id.contains(&query) || name.to_lowercase().contains(&query))
        })
        .map(|recipe| {
            let id = u4_recipes::field(recipe, "id");
            let kind = u4_recipes::Kind::of(id);
            let details = u4_recipes::details(recipe);
            let kind_key = match kind {
                u4_recipes::Kind::Grade => "grade",
                u4_recipes::Kind::Scene => "scene",
                _ => "edit",
            };
            let fixed = id == "match-cut-sfx-edit";
            let has_preview = lock(&RECIPE_PREVIEWS).contains_key(id);
            json!({
                "id": id,
                "name": u4_recipes::field(recipe, "name"),
                "kind": kind_key,
                "kind_label": kind.label(),
                "group": kind.group(),
                "input_count": details.inputs.len(),
                "inputs": details.inputs,
                "fixed": fixed,
                "format_label": if fixed { "18.4 s · 4:3" } else { kind.label() },
                "palette": u4_recipes::palette(id),
                "has_preview": has_preview,
            })
        })
        .collect();
    Ok(json!({ "recipes": recipes }))
}

fn recipe_show(id: &str) -> Result<Value> {
    let recipe = find_recipe(id).context("Unknown recipe.")?;
    let kind = u4_recipes::Kind::of(id);
    let details = u4_recipes::details(recipe);
    let fixed = id == "match-cut-sfx-edit";
    let kind_key = match kind {
        u4_recipes::Kind::Grade => "grade",
        u4_recipes::Kind::Scene => "scene",
        _ => "edit",
    };
    let preview_source = match kind {
        u4_recipes::Kind::Scene => "Rendered from the included scene.",
        u4_recipes::Kind::Grade => "Applied to Plastic's generated still-life footage.",
        _ => "Rendered with generated sample media.",
    };
    Ok(json!({
        "id": id,
        "name": u4_recipes::field(recipe, "name"),
        "kind": kind_key,
        "kind_label": kind.label(),
        "instructions": details.instructions,
        "inputs": details.inputs,
        "files": details.files,
        "fixed": fixed,
        "aspect": if fixed { 4.0 / 3.0 } else { 16.0 / 9.0 },
        "palette": u4_recipes::palette(id),
        "preview_source": preview_source,
        "preview_url": lock(&RECIPE_PREVIEWS).contains_key(id).then(|| format!("/v1/recipes/preview/{id}")),
    }))
}

fn recipe_preview(remote: &Arc<Remote>, id: &str) -> Result<Value> {
    let recipe = find_recipe(id).context("Unknown recipe.")?;
    let id = u4_recipes::field(recipe, "id").to_owned();
    let title = format!("Preview {}", u4_recipes::field(recipe, "name"));
    jobs::start(remote, "recipe_preview", &title, None, move |handle| {
        handle.progress(None, "Rendering preview on your Mac…");
        let args = vec![OsString::from("recipes"), OsString::from("preview"), OsString::from(&id)];
        let result = handle.plastic(&args)?;
        let raw_path = result["path"].as_str().context("The preview result has no video file.")?;
        let path = PathBuf::from(raw_path).canonicalize().context("Preview video file is missing.")?;
        anyhow::ensure!(path.is_file(), "Preview video file is missing.");
        lock(&RECIPE_PREVIEWS).insert(id.clone(), path);
        Ok(json!({ "id": id, "url": format!("/v1/recipes/preview/{id}") }))
    })
}

fn recipe_start(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let id = control::text(params, "id")?;
    let recipe = find_recipe(id).context("Unknown recipe.")?;
    let details = u4_recipes::details(recipe);
    let fields = collect_recipe_inputs(&details.inputs, &params["inputs"])?;
    // Validate inputs with the Mac's exact check before creating any project folder.
    let cli = chat::plastic_cli().context("The Plastic CLI was not found.")?;
    let _ = u4_recipes::recipe_install(&cli, Path::new("unselected"), recipe, &fields)?;
    let new_project = params["new_project"].as_bool().unwrap_or(true);
    let (project_id, dir, name) = if new_project {
        let name = params["name"].as_str().map(str::trim).filter(|s| !s.is_empty())
            .unwrap_or_else(|| u4_recipes::field(recipe, "name")).to_owned();
        let width = params["width"].as_u64().unwrap_or(1920) as u32;
        let height = params["height"].as_u64().unwrap_or(1080) as u32;
        let fps = params["fps"].as_u64().unwrap_or(30) as u32;
        let (project_id, dir) = library::create_project(&name, width, height, fps)?;
        (project_id, dir, name)
    } else {
        let project_id = control::text(params, "project")?.to_owned();
        let dir = library::resolve(&project_id)?;
        let name = std::fs::read(dir.join("project.json")).ok()
            .and_then(|bytes| plastic_core::model::Project::from_bytes(&bytes).ok())
            .map(|p| p.name).unwrap_or_default();
        (project_id, dir, name)
    };
    let recipe_id = id.to_owned();
    let title = format!("Start {}", u4_recipes::field(recipe, "name"));
    let session = remote.session(&project_id).ok();
    let remote_emit = remote.clone();
    jobs::start(remote, "recipe", &title, session.as_deref(), move |handle| {
        handle.progress(None, "Setting up recipe in project…");
        let cli = chat::plastic_cli().context("The Plastic CLI was not found.")?;
        let command = u4_recipes::recipe_install(&cli, &dir, recipe, &fields)?;
        let result = u4_recipes::run_cli(command)?;
        let prompt = result["prompt"].as_str().context("The installed recipe has no prompt.")?;
        if new_project {
            remote_emit.emit(None, "library.changed", json!({}));
        }
        Ok(json!({
            "project": project_id,
            "name": name,
            "recipe": recipe_id,
            "prompt": prompt,
        }))
    })
}

fn collect_recipe_inputs(required: &[&str], value: &Value) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(required.len());
    for key in required {
        let raw = value[*key].as_str().with_context(|| format!("Enter a value for {key}."))?;
        let trimmed = raw.trim();
        anyhow::ensure!(!trimmed.is_empty(), "Enter a value for {key}.");
        anyhow::ensure!(trimmed.len() <= 2048, "Shorten the {key} value to 2 KB.");
        out.push(trimmed.to_owned());
    }
    Ok(out)
}

fn format_writer(raw: Option<&str>) -> String {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else { return "Plastic".into() };
    if raw.starts_with("remote:") { return "iPhone".into(); }
    if raw.starts_with("remote-job:") { return "iPhone job".into(); }
    raw.to_owned()
}

fn history_list(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let revisions: Vec<_> = plastic_core::history::list(&session.dir)?.into_iter()
        .map(|rev| json!({
            "rev": rev.rev,
            "label": rev.label,
            "at_unix_ms": rev.at_unix_ms,
            "items": rev.items,
            "duration_secs": rev.duration_secs,
            "writer": format_writer(rev.writer.as_deref()),
            "raw_writer": rev.writer,
        }))
        .collect();
    Ok(json!({ "revisions": revisions }))
}

fn history_restore(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let project_id = control::text(params, "project")?;
    let op = control::text(params, "op")?;
    let rev = params["rev"].as_u64().context("Choose a revision to restore.")?;
    let session = remote.session(project_id)?;
    let list = plastic_core::history::list(&session.dir)?;
    anyhow::ensure!(list.iter().any(|entry| entry.rev == rev), "That revision is no longer available.");
    let snapshot = fs::read(session.dir.join(".revs").join(format!("{rev}.json")))
        .with_context(|| format!("Could not read revision {rev}."))?;
    session.change(remote, op, &format!("Restore revision {rev}"), |current| Ok((restored(&remote.state, current, &snapshot)?, None)))
}

/// `current` with the timeline of `snapshot`, by the rule of `plastic undo`. Core offers that rule only for a
/// project folder, and this edit has to go through the session, so the rule runs on a small copy.
fn restored(state: &Path, current: &plastic_core::model::Project, snapshot: &[u8]) -> Result<plastic_core::model::Project> {
    let copy = state.join("tmp").join(format!("restore-{}", random_token()?));
    fs::create_dir_all(copy.join(".revs"))?;
    let result = (|| {
        current.save_new(&copy)?;
        fs::write(copy.join(".revs/1.json"), snapshot)?;
        plastic_core::history::undo_timeline(&copy, Some(1), |_, _| Ok(()))
    })();
    let _ = fs::remove_dir_all(&copy);
    result
}

fn checked_verify_args(dir: &Path, params: &Value, fix_joins: bool) -> Result<Vec<OsString>> {
    let mut args = vec![OsString::from("verify"), dir.as_os_str().to_owned()];
    if fix_joins {
        args.push("--fix-joins".into());
        if params["allow_heal"].as_bool().unwrap_or(false) {
            args.push("--allow-heal".into());
        }
    } else if params["script_diff"].as_bool().unwrap_or(false) {
        args.push("--script-diff".into());
    }
    if params["no_retakes"].as_bool().unwrap_or(false) {
        args.push("--no-retakes".into());
    }
    let from = params["from_time"].as_f64();
    let to = params["to_time"].as_f64();
    if let Some(from) = from {
        anyhow::ensure!(from.is_finite() && from >= 0.0, "Start time must be zero or positive.");
        args.push("--from-time".into());
        args.push(format!("{from}").into());
    }
    if let Some(to) = to {
        anyhow::ensure!(to.is_finite() && to > from.unwrap_or(0.0), "End time must be after the start time.");
        args.push("--to-time".into());
        args.push(format!("{to}").into());
    }
    if let Some(fps) = params["fps"].as_u64() {
        let fps = u32::try_from(fps).ok().filter(|v| ALLOWED_FPS.contains(v))
            .context("Choose a supported frame rate (24, 25, 30, 48, 50 or 60 fps).")?;
        args.push("--fps".into());
        args.push(fps.to_string().into());
    }
    Ok(args)
}

fn normalize_verify_items(project: &plastic_core::model::Project, report: &Value) -> Vec<Value> {
    let mut items = Vec::new();
    let item_start = |id: &str| -> Option<f64> {
        project.tracks.iter().flat_map(|t| &t.items).find(|item| item.id == id).map(|item| item.start.secs())
    };
    let to_frame = |secs: Option<f64>| -> Option<u64> {
        secs.filter(|s| s.is_finite() && *s >= 0.0).map(|s| (s * f64::from(project.canvas.fps)).round() as u64)
    };
    for problem in report["problems"].as_array().into_iter().flatten() {
        if let Some(text) = problem.as_str() {
            items.push(json!({
                "kind": "problem",
                "severity": "error",
                "message": text,
                "fix": "Check the saved project before exporting.",
                "item": Value::Null,
                "time_secs": Value::Null,
                "frame": Value::Null,
            }));
        }
    }
    for finding in report["findings"].as_array().into_iter().flatten() {
        let id = finding["item"].as_str();
        let secs = finding["time"].as_f64()
            .or_else(|| finding["at"].as_f64())
            .or_else(|| id.and_then(item_start));
        items.push(json!({
            "kind": "finding",
            "severity": finding["severity"].as_str().unwrap_or("warning"),
            "message": finding["message"].as_str().unwrap_or(""),
            "fix": finding["fix"].as_str().unwrap_or(""),
            "item": id,
            "time_secs": secs,
            "frame": to_frame(secs),
        }));
    }
    for flash in report["picture_flashes"].as_array().into_iter().flatten() {
        let secs = flash["at"].as_f64().or_else(|| flash["time"].as_f64()).or_else(|| flash["start"].as_f64());
        items.push(json!({
            "kind": "flash",
            "severity": "warning",
            "message": flash["message"].as_str().unwrap_or("Picture flash at cut"),
            "fix": "Use Fix joins to repair picture flashes.",
            "item": flash["item"].as_str(),
            "time_secs": secs,
            "frame": to_frame(secs),
        }));
    }
    items
}

fn verify_job(remote: &Arc<Remote>, params: &Value, fix_joins: bool) -> Result<Value> {
    let project_id = control::text(params, "project")?.to_owned();
    let session = remote.session(&project_id)?;
    let dir = session.dir.clone();
    let args = checked_verify_args(&dir, params, fix_joins)?;
    let title = if fix_joins { "Fix joins" } else { "Verify project" };
    let remote_for_poll = remote.clone();
    let session_for_job = session.clone();
    jobs::start(remote, "verify", title, Some(&session), move |handle| {
        handle.progress(None, if fix_joins { "Repairing audio joins and flashes…" } else { "Checking project…" });
        let report = handle.plastic_report(&args)?;
        if fix_joins && let Some(open) = lock(&remote_for_poll.sessions).get(&project_id).cloned() {
            open.poll(&remote_for_poll);
        }
        let (project, _) = session_for_job.project();
        let items = normalize_verify_items(&project, &report);
        Ok(json!({
            "ok": report["ok"] == true,
            "errors": report["errors"].as_u64().unwrap_or(0),
            "warnings": report["warnings"].as_u64().unwrap_or(0),
            "items": items,
            "fixed_joins": report["fixed_joins"],
            "healed_joins": report["healed_joins"],
            "faded_joins": report["faded_joins"],
            "fixed_picture_flashes": report["fixed_picture_flashes"],
            "skipped_joins": report["skipped_joins"],
            "ripple_seconds": report["ripple_seconds"],
            "duration": report["duration"],
        }))
    })
}

fn package_project(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let project_id = project_id.to_owned();
    let session = remote.session(&project_id)?;
    let (project, _) = session.project();
    anyhow::ensure!(!session::window_state(&session.dir).is_some_and(|state| state["dirty"] == true),
        "The Mac window has unsaved edits. Save them there or in Mac Window first, so the copy has them.");
    let file_name = format!("{}.plasticproj", library::clean_folder_stem(&project.name));
    let state = remote.state.clone();
    let dir = session.dir.clone();
    let token = random_token()?;
    jobs::start(remote, "package", "Package project", Some(&session), move |handle| {
        handle.progress(None, "Packaging portable copy…");
        let packages_dir = state.join("packages");
        fs::create_dir_all(&packages_dir)?;
        upload::ensure_space(&packages_dir, 0)?;
        let out = packages_dir.join(format!("{token}.plasticproj"));
        let args = vec![OsString::from("package"), dir.as_os_str().to_owned(), "-o".into(), out.as_os_str().to_owned()];
        let report = handle.plastic(&args)?;
        let missing: Vec<_> = report["missing"].as_array().into_iter().flatten().filter_map(Value::as_str)
            .map(|id| project.media.get(id).map_or(id, |media| media.name.as_str())).collect();
        let size = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        register_package(token.clone(), project_id.clone(), out, file_name.clone(), now);
        Ok(json!({
            "token": token,
            "name": file_name,
            "size": size,
            "missing": missing,
            "url": format!("/v1/packages/{token}"),
        }))
    })
}

fn validate_template_id(raw: &str) -> Result<&str> {
    anyhow::ensure!(
        !raw.is_empty() && raw.len() <= 80
            && !raw.starts_with('-')
            && !raw.starts_with('.')
            && !raw.contains("..")
            && raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')),
        "Invalid motion template ID."
    );
    Ok(raw)
}

fn motion_new(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let project_id = control::text(params, "project")?.to_owned();
    let template = validate_template_id(control::text(params, "template")?)?.to_owned();
    let at = params["at"].as_f64().unwrap_or(0.0);
    anyhow::ensure!(at.is_finite() && at >= 0.0, "Start time must be zero or positive.");
    let duration = params["duration"].as_f64();
    if let Some(d) = duration {
        anyhow::ensure!(d.is_finite() && d > 0.0, "Duration must be positive.");
    }
    let track = params["track"].as_str().filter(|s| !s.is_empty() && !s.starts_with('-')).map(str::to_owned);
    let template_params = match params.get("params") {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(Value::Null) | None => json!({}),
        _ => anyhow::bail!("Template parameters must be an object."),
    };
    let session = remote.session(&project_id)?;
    let dir = session.dir.clone();
    let state = remote.state.clone();
    let remote_for_poll = remote.clone();
    let title = format!("Add {template}");
    jobs::start(remote, "motion", &title, Some(&session), move |handle| {
        handle.progress(None, "Creating motion graphic…");
        let tmp_dir = state.join("tmp");
        fs::create_dir_all(&tmp_dir)?;
        let params_file = tmp_dir.join(format!("motion-{}.json", random_token()?));
        fs::write(&params_file, serde_json::to_vec(&template_params)?)?;
        let mut args = vec![
            OsString::from("motion"), OsString::from("new"), OsString::from(&template),
            dir.as_os_str().to_owned(), "--at".into(), format!("{at}").into(),
            "--params-json".into(), params_file.as_os_str().to_owned(),
        ];
        if let Some(d) = duration {
            args.push("--duration".into());
            args.push(format!("{d}").into());
        }
        if let Some(track) = track {
            args.push("--track".into());
            args.push(track.into());
        }
        let result = handle.plastic(&args);
        let _ = fs::remove_file(&params_file);
        let result = result?;
        if let Some(open) = lock(&remote_for_poll.sessions).get(&project_id).cloned() {
            open.poll(&remote_for_poll);
        }
        Ok(result)
    })
}

fn validate_font_query(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    anyhow::ensure!(trimmed.chars().count() <= MAX_FONT_QUERY, "Shorten the font search.");
    anyhow::ensure!(!trimmed.chars().any(|c| c.is_control()), "Invalid search text.");
    Ok(trimmed)
}

fn validate_font_family(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    anyhow::ensure!(!trimmed.is_empty() && trimmed.chars().count() <= MAX_FONT_FAMILY, "Enter a font family name.");
    anyhow::ensure!(!trimmed.starts_with('-'), "Invalid font family name.");
    anyhow::ensure!(
        trimmed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_')),
        "Invalid font family name."
    );
    Ok(trimmed)
}

fn validate_font_style(raw: &str) -> Result<String> {
    let s = raw.trim().to_ascii_lowercase();
    let (digits, italic) = match s.strip_suffix("italic").or_else(|| s.strip_suffix('i')) {
        Some(rest) => (rest, true),
        None => (s.as_str(), false),
    };
    let weight = match digits {
        "" | "regular" => 400u16,
        d => d.parse::<u16>().ok().filter(|w| (1..=1000).contains(w))
            .with_context(|| format!("Invalid font style \"{raw}\"."))?,
    };
    Ok(format!("{weight}{}", if italic { "italic" } else { "" }))
}

fn fonts_search(params: &Value) -> Result<Value> {
    let mut args = vec![OsString::from("fonts"), OsString::from("search")];
    if let Some(category) = params["category"].as_str().filter(|s| !s.is_empty() && *s != "all") {
        anyhow::ensure!(FONT_CATEGORIES.contains(&category), "Unknown font category.");
        args.push("--category".into());
        args.push(category.into());
    }
    let limit = params["limit"].as_u64().unwrap_or(20).clamp(1, 60);
    args.push("--limit".into());
    args.push(limit.to_string().into());
    if let Some(query) = params["query"].as_str().map(validate_font_query).transpose()?
        && !query.is_empty()
    {
        args.push("--".into());
        args.push(query.into());
    }
    run_plastic_json(&args)
}

fn fonts_install(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let family = validate_font_family(control::text(params, "family")?)?.to_owned();
    let mut styles = Vec::new();
    if let Some(arr) = params["styles"].as_array() {
        for value in arr {
            let raw = value.as_str().context("Each font style must be text.")?;
            styles.push(validate_font_style(raw)?);
        }
    }
    let title = format!("Install font {family}");
    jobs::start(remote, "font", &title, None, move |handle| {
        handle.progress(None, &format!("Downloading {family} from Google Fonts…"));
        let mut args = vec![OsString::from("fonts"), OsString::from("install")];
        if !styles.is_empty() {
            args.push("--styles".into());
            args.push(styles.join(",").into());
        }
        args.push("--".into());
        args.push(family.into());
        handle.plastic(&args)
    })
}

fn proxies_status(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    let mut rows = Vec::new();
    for (id, media) in &project.media {
        if !matches!(media.kind, MediaKind::Video { .. }) { continue; }
        let (state, resolution) = match plastic_media::proxy::proxy_status(&project, &session.dir, id)? {
            ProxyStatus::Ready { resolution, .. } => ("ready", Some(resolution)),
            ProxyStatus::Stale => ("stale", None),
            ProxyStatus::MissingSource => ("missing", None),
            ProxyStatus::None => ("none", None),
            ProxyStatus::NotVideo => continue,
        };
        rows.push(json!({
            "id": id,
            "name": media.name,
            "status": state,
            "resolution": resolution,
        }));
    }
    rows.sort_by(|a, b| a["name"].as_str().unwrap_or("").cmp(b["name"].as_str().unwrap_or("")));
    Ok(json!({ "proxies": rows, "resolutions": PROXY_RESOLUTIONS }))
}

fn proxies_build(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let project_id = control::text(params, "project")?.to_owned();
    let session = remote.session(&project_id)?;
    let (project, _) = session.project();
    let res = params["res"].as_u64().and_then(|v| u32::try_from(v).ok()).unwrap_or(1080);
    anyhow::ensure!(PROXY_RESOLUTIONS.contains(&res), "Choose 720p or 1080p proxies.");
    let force = params["force"].as_bool().unwrap_or(false);
    let mut selected = BTreeSet::new();
    if let Some(arr) = params["media"].as_array() {
        for value in arr {
            let id = value.as_str().context("Each media ID must be text.")?;
            anyhow::ensure!(!id.starts_with('-'), "Invalid media ID.");
            let media = project.media.get(id).context("That media item is not in this project.")?;
            anyhow::ensure!(matches!(media.kind, MediaKind::Video { .. }), "Only video files use proxies.");
            selected.insert(id.to_owned());
        }
    }
    let dir = session.dir.clone();
    jobs::start(remote, "proxy", "Build editing proxies", Some(&session), move |handle| {
        handle.progress(None, "Building editing proxies…");
        let mut args = vec![OsString::from("media"), OsString::from("proxy"), dir.as_os_str().to_owned(), "--res".into(), res.to_string().into()];
        if force { args.push("--force".into()); }
        if !selected.is_empty() {
            args.push("--".into());
            args.extend(selected.into_iter().map(OsString::from));
        }
        handle.plastic(&args)
    })
}

fn proxies_remove(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let project_id = control::text(params, "project")?;
    let media_id = control::text(params, "media")?;
    anyhow::ensure!(!media_id.starts_with('-'), "Invalid media ID.");
    let session = remote.session(project_id)?;
    let (project, _) = session.project();
    anyhow::ensure!(project.media.contains_key(media_id), "That media item is not in this project.");
    run_plastic_json(&[
        "media".into(), "proxy".into(), session.dir.as_os_str().to_owned(),
        "--remove".into(), "--".into(), media_id.into(),
    ])
}

fn proxies_prune(remote: &Arc<Remote>, project_id: &str) -> Result<Value> {
    let session = remote.session(project_id)?;
    run_plastic_json(&["media".into(), "proxy".into(), session.dir.as_os_str().to_owned(), "--prune".into()])
}

fn docs_get(params: &Value) -> Result<Value> {
    let mut args = vec![OsString::from("docs")];
    if let Some(topic) = params["topic"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(
            topic.len() <= 64 && topic.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
            "Unknown help topic."
        );
        args.push(topic.into());
    }
    run_plastic_json(&args)
}

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        // Settings
        "settings.get" => settings_get(remote),
        "settings.set_addresses" => settings_set_addresses(remote, params),
        "settings.set_awake" => settings_set_awake(remote, params),
        "settings.unpair_self" => settings_unpair_self(remote),
        "settings.unpair" => settings_unpair(remote, params),
        "settings.reset_onboarding" => settings_reset_onboarding(params),
        "settings.check_firewall" => Ok(json!({
            "blocked": address::blocked(remote.port),
            "message": address::BLOCKED,
        })),
        "settings.doctor" => doctor_report(),
        "settings.agent_tools_preview" => agent_tools_preview(),
        "settings.agent_tools_install" => agent_tools_install(remote, params),
        "settings.check_update" => check_update(),
        "settings.update_downloader" => update_downloader(remote),
        "settings.mac_exports" => mac_exports(),
        "settings.cancel_mac_export" => cancel_mac_export(params),
        "settings.shortcuts" => shortcuts_list(),

        // Mac window
        "mac.window" => (|| mac_window(remote, control::text(params, "project")?))(),
        "mac.open" => (|| mac_window_open(remote, control::text(params, "project")?))(),
        "mac.save" => (|| mac_save(remote, control::text(params, "project")?, false))(),
        "mac.keep_yours" => (|| mac_save(remote, control::text(params, "project")?, true))(),
        "mac.take_theirs" => (|| mac_take_theirs(remote, control::text(params, "project")?))(),
        "mac.discard" => (|| mac_discard(remote, control::text(params, "project")?))(),
        "mac.close" => (|| mac_close(remote, control::text(params, "project")?, params))(),
        "mac.show" => mac_show(remote, params),

        // A draft left by a window that crashed
        "recovery.get" => (|| recovery_get(remote, control::text(params, "project")?))(),
        "recovery.discard" => recovery_discard(remote, params),
        "edit.recovery.apply" => recovery_apply(remote, params),

        // Recipes
        "recipes.list" => recipes_list(params),
        "recipes.show" => (|| recipe_show(control::text(params, "id")?))(),
        "recipes.preview" => (|| recipe_preview(remote, control::text(params, "id")?))(),
        "recipes.start" => recipe_start(remote, params),

        // Project history
        "history.list" => (|| history_list(remote, control::text(params, "project")?))(),
        "edit.history.restore" => history_restore(remote, params),

        // Verify
        "verify.options" => Ok(json!({ "fps": ALLOWED_FPS })),
        "verify.run" => verify_job(remote, params, false),
        "verify.fix_joins" => verify_job(remote, params, true),

        // Package, motion, fonts, proxies, docs
        "package.create" => (|| package_project(remote, control::text(params, "project")?))(),
        "motion.list" => run_plastic_json(&["motion".into(), "list".into()]),
        "motion.new" => motion_new(remote, params),
        "fonts.search" => fonts_search(params),
        "fonts.install" => fonts_install(remote, params),
        "proxies.status" => (|| proxies_status(remote, control::text(params, "project")?))(),
        "proxies.build" => proxies_build(remote, params),
        "proxies.remove" => proxies_remove(remote, params),
        "proxies.prune" => (|| proxies_prune(remote, control::text(params, "project")?))(),
        "docs.get" => docs_get(params),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_inputs_validate_required_nonempty_and_size() {
        assert!(collect_recipe_inputs(&["song", "lyrics"], &json!({"song": "A", "lyrics": "B"})).is_ok());
        assert!(collect_recipe_inputs(&["song"], &json!({"song": "   "})).is_err());
        assert!(collect_recipe_inputs(&["song"], &json!({})).is_err());
        assert!(collect_recipe_inputs(&["song"], &json!({"song": "x".repeat(2049)})).is_err());
    }

    #[test]
    fn font_and_template_validation_blocks_option_injection() {
        assert!(validate_font_family("Playfair Display").is_ok());
        assert!(validate_font_family("--evil").is_err());
        assert!(validate_font_family("A/B").is_err());
        assert_eq!(validate_font_style("700i").unwrap(), "700italic");
        assert_eq!(validate_font_style("regular").unwrap(), "400");
        assert!(validate_font_style("0").is_err());
        assert!(validate_font_style("abc").is_err());
        assert!(validate_template_id("lower-third.v2").is_ok());
        assert!(validate_template_id("-flag").is_err());
        assert!(validate_template_id("../bad").is_err());
        assert!(validate_template_id("..").is_err());
        assert!(validate_template_id("...").is_err());
        assert!(validate_template_id(".hidden").is_err());
        assert!(validate_template_id("a..b").is_err());
    }

    #[test]
    fn packages_map_evicts_oldest_and_proxies_reject_dash_ids() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let first = scratch.path.join("old.plasticproj");
        fs::write(&first, b"old").unwrap();
        register_package("0".repeat(32), "p".into(), first.clone(), "old.plasticproj".into(), 1);
        for i in 1..=MAX_PACKAGES {
            let file = scratch.path.join(format!("pkg-{i}.plasticproj"));
            fs::write(&file, b"x").unwrap();
            register_package(format!("{i:032x}"), "p".into(), file, format!("pkg-{i}.plasticproj"), 10 + i as u64);
        }
        assert!(lock(&PACKAGES).len() <= MAX_PACKAGES);
        assert!(!first.exists());

        let dir = scratch.path.join("demo.plastic");
        let mut project = with_media("-evil");
        for track in &mut project.tracks {
            track.items.clear();
        }
        project.save_new(&dir).unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        lock(&remote.sessions).insert("p".into(), Arc::new(session::Session::open("p", &dir).unwrap()));
        assert!(proxies_build(&remote, &json!({"project": "p", "media": ["-evil"]})).is_err());
        assert!(proxies_remove(&remote, &json!({"project": "p", "media": "-evil"})).is_err());
    }

    #[test]
    fn verify_args_validate_ranges_and_fps() {
        let dir = Path::new("/tmp/demo.plastic");
        assert!(checked_verify_args(dir, &json!({"from_time": -1.0}), false).is_err());
        assert!(checked_verify_args(dir, &json!({"from_time": 5.0, "to_time": 2.0}), false).is_err());
        assert!(checked_verify_args(dir, &json!({"fps": 29}), false).is_err());
        let args = checked_verify_args(dir, &json!({"from_time": 1.0, "to_time": 4.0, "fps": 30, "allow_heal": true}), true).unwrap();
        // The names in `plastic verify --help`.
        assert!(args.iter().any(|a| a == "--from-time") && args.iter().any(|a| a == "--to-time"));
        assert!(args.iter().any(|a| a == "--fix-joins"));
        assert!(args.iter().any(|a| a == "--allow-heal"));
    }

    #[test]
    fn download_name_and_writer_labels_are_clean() {
        assert_eq!(sanitize_download_name("My \"Edit\"/2026.plasticproj"), "My -Edit--2026.plasticproj");
        assert_eq!(sanitize_download_name("..."), "project.plasticproj");
        assert_eq!(format_writer(Some("remote:abc-123")), "iPhone");
        assert_eq!(format_writer(Some("remote-job:1-0")), "iPhone job");
        assert_eq!(format_writer(None), "Plastic");
    }

    #[test]
    fn recipes_list_filters_by_kind_format_and_query() {
        let fixed = recipes_list(&json!({"length": "fixed"})).unwrap();
        let list = fixed["recipes"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["id"], "match-cut-sfx-edit");

        let grades = recipes_list(&json!({"kind": "grade", "query": "teal"})).unwrap();
        assert_eq!(grades["recipes"][0]["id"], "grade.teal-and-orange");
    }

    #[test]
    fn a_failed_check_still_gives_its_report() {
        let run = |script: &str| Command::new("/bin/sh").args(["-c", script]).output().unwrap();
        let report = run(r#"echo '{"ok":false,"errors":2}'; exit 1"#);
        assert_eq!(plastic_reply(report.clone(), true).unwrap()["errors"], 2);
        assert!(plastic_reply(report, false).is_err());
        assert_eq!(plastic_reply(run("echo 'Error: No project' >&2; exit 1"), true).unwrap_err().to_string(), "No project");
    }

    #[test]
    fn conflicts_have_names() {
        let mut project = crate::tests::project();
        project.tracks[0].name = "Main".into();
        project.tracks[0].items[0].name = "Interview".into();
        let (track, item) = (project.tracks[0].id.clone(), project.tracks[0].items[0].id.clone());
        assert_eq!(conflict_name(&project, &item), "Interview");
        assert_eq!(conflict_name(&project, &format!("track:{track}")), "Track: Main");
        assert_eq!(conflict_name(&project, &format!("item-order:{track}")), "Order of the clips on Main");
        assert_eq!(conflict_name(&project, "canvas:fps"), "Frame size or rate");
        assert_eq!(conflict_name(&project, "gone"), "A clip that one side removed");
        assert_eq!(conflict_name(&project, "clip one overlaps clip two"), "clip one overlaps clip two");
    }

    #[test]
    fn restoring_brings_back_the_frame_and_keeps_new_media() {
        use plastic_core::model::Media;
        let state = std::env::temp_dir().join(format!("plastic-restore-{}", random_token().unwrap()));
        let old = with_media("media");
        let snapshot = serde_json::to_vec(&plastic_core::model::ProjectFile::new(old.clone())).unwrap();
        let mut now = old.clone();
        now.name = "New name".into();
        (now.canvas.width, now.canvas.height) = (old.canvas.height * 2, old.canvas.width * 2);
        now.tracks[0].items.clear();
        now.media.insert("later".into(), Media { name: "Later".into(), ..old.media["media"].clone() });
        let back = restored(&state, &now, &snapshot).unwrap();
        assert_eq!((back.canvas.width, back.canvas.height), (old.canvas.width, old.canvas.height));
        assert_eq!(back.tracks, old.tracks);
        assert!(back.name == "New name" && back.media.contains_key("later"));
        assert_eq!(fs::read_dir(state.join("tmp")).unwrap().count(), 0, "the copy is removed");
        fs::remove_dir_all(state).unwrap();
    }

    fn with_media(id: &str) -> plastic_core::model::Project {
        let mut project = crate::tests::project();
        project.media.insert(id.into(), plastic_core::model::Media {
            name: "Clip".into(), path: "clip.mp4".into(),
            kind: MediaKind::Video { width: 32, height: 16, duration: plastic_core::time::Time::from_millis(2500), has_audio: false },
        });
        project
    }
}
