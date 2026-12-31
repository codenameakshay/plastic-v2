//! `plastic mcp`: Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0).
//! Every tool calls the same functions as the matching CLI command.

use super::{AppCmd, Cmd};
use crate::timeline_scope::{EXCERPT_HEADER, SourceFilter};
use anyhow::{Context, Result, bail};
use plastic_core::model::Project;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "f3_mcp_mattes.rs"]
mod f3_mcp_mattes;

pub fn serve() -> Result<()> {
    let mattes = f3_mcp_mattes::Queue::new()?;
    let activity = ActivitySender::new();
    serve_using(std::io::stdin().lock(), std::io::stdout().lock(), |params, notify| {
        anyhow::ensure!(params["name"] != f3_mcp_mattes::WORKER, "unknown tool");
        let call = activity.as_ref().map(|sender| sender.start(&params["name"]));
        let token = params["_meta"]["progressToken"].as_str().is_some()
            || params["_meta"]["progressToken"].is_i64()
            || params["_meta"]["progressToken"].is_u64();
        let tracking = params["name"] == "stabilize_media";
        let mut progress = |value, message| {
            let mut progress = json!({"progress": value, "total": if tracking { 100 } else { 3 }, "message": message});
            if let Some(call) = &call { call.send("progress", &progress); }
            if token {
                progress["progressToken"] = params["_meta"]["progressToken"].clone();
                notify(json!({"jsonrpc":"2.0", "method":"notifications/progress", "params":progress}));
            }
        };
        let reply = if (is_verify(params) || tracking) && (token || call.is_some()) {
            crate::mcp_worker::call_with_progress(params, Some(&mut progress))
        } else {
            crate::mcp_worker::call(params)
        };
        drop(call);
        let reply = reply?;
        if params["name"] == "apply_timeline" && reply["isError"] == false
            && let Err(error) = mattes.after_apply(&params["arguments"], &reply)
        {
            eprintln!("queue behind-subject mattes: {error:#}");
        }
        Ok(reply)
    })
}

fn is_verify(params: &Value) -> bool {
    matches!(params["name"].as_str(), Some("verify" | "verify_timeline"))
}

// Providers don't all forward MCP progress to their editor-facing streams.
// The editor supplies a loopback destination and a fresh writer key per turn.
struct ActivitySender {
    socket: std::net::UdpSocket,
    writer: String,
    next: std::cell::Cell<u64>,
}

impl ActivitySender {
    fn new() -> Option<Self> {
        use std::net::{Ipv4Addr, UdpSocket};
        let port = std::env::var("PLASTIC_CHAT_ACTIVITY_PORT").ok()?.parse::<u16>().ok()?;
        let writer = std::env::var(plastic_core::history::WRITER_ENV).ok()?;
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
        socket.connect((Ipv4Addr::LOCALHOST, port)).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Self { socket, writer, next: Default::default() })
    }

    fn start<'a>(&'a self, name: &'a Value) -> ActivityCall<'a> {
        let sequence = self.next.get();
        self.next.set(sequence.wrapping_add(1));
        let call = ActivityCall {
            sender: self,
            id: format!("{}:{sequence}", std::process::id()),
            name: name.as_str().filter(|name| name.len() <= 128).unwrap_or("tool"),
        };
        call.send("start", &Value::Null);
        call
    }
}

struct ActivityCall<'a> {
    sender: &'a ActivitySender,
    id: String,
    name: &'a str,
}

impl ActivityCall<'_> {
    fn send(&self, event: &str, params: &Value) {
        let data = json!({"writer": self.sender.writer, "id": self.id, "name": self.name,
            "event": event, "params": params});
        let _ = self.sender.socket.send(data.to_string().as_bytes());
    }
}

impl Drop for ActivityCall<'_> {
    fn drop(&mut self) { self.send("end", &Value::Null); }
}

#[cfg(test)]
pub fn serve_io(reader: impl BufRead, writer: impl Write) -> Result<()> {
    serve_using(reader, writer, |params, _| Ok(call_tool(params)))
}

fn serve_using(
    mut reader: impl BufRead, mut writer: impl Write, call: impl Fn(&Value, &mut dyn FnMut(Value)) -> Result<Value>,
) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).context("read stdin")? == 0 {
            break;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let mut notify = |value| { let _ = writeln!(writer, "{value}").and_then(|()| writer.flush()); };
        let reply = match std::str::from_utf8(&line) {
            Ok(line) => handle_line(line, |params| call(params, &mut notify)),
            Err(e) => Some(error_reply(Value::Null, -32700, format!("parse error: invalid UTF-8: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(writer, "{reply}").context("write stdout")?;
            writer.flush().context("flush stdout")?;
        }
    }
    Ok(())
}

fn error_reply(id: Value, code: i64, message: String) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn handle_line(line: &str, call: impl FnOnce(&Value) -> Result<Value>) -> Option<Value> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error_reply(Value::Null, -32700, format!("parse error: {e}"))),
    };
    let Some(object) = req.as_object() else {
        return Some(error_reply(Value::Null, -32600, "invalid request: expected an object".into()));
    };
    let id = object.get("id").cloned();
    let response_id = id.as_ref().filter(|v| v.is_string() || v.is_number() || v.is_null()).cloned().unwrap_or(Value::Null);
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Some(error_reply(response_id, -32600, "invalid request: no string method".into()));
    };
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(error_reply(response_id, -32600, "invalid request: jsonrpc must be \"2.0\"".into()));
    }
    if id.as_ref().is_some_and(|v| !(v.is_string() || v.is_number() || v.is_null())) {
        return Some(error_reply(Value::Null, -32600, "invalid request: id must be a string, number or null".into()));
    }
    // No id: a valid notification, never answered.
    let id = id?;
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str()
                .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26" | "2025-06-18"))
                .unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "plastic", "version": env!("CARGO_PKG_VERSION") },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => Ok(call(&params).unwrap_or_else(tool_error)),
        other => Err(error_reply(id.clone(), -32601, format!("method not found: {other}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(e) => e,
    })
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    tool_spec(name, description, props, required, Some(true))
}

pub(crate) fn tool_spec(name: &str, description: &str, props: Value, required: &[&str], project: Option<bool>) -> Value {
    let mut properties = json!({});
    if project.is_some() {
        properties["project"] = json!({ "type": "string", "description": "Path to the .plastic folder or a project name in the local library" });
    }
    properties.as_object_mut().expect("object").extend(props.as_object().cloned().unwrap_or_default());
    let mut required = required.to_vec();
    if project == Some(true) { required.insert(0, "project"); }
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": properties, "required": required } })
}

fn tool_list() -> Vec<Value> {
    let source = json!({ "type": "string", "description": "The whole timeline.tsx text" });
    let edits = json!({ "type": "array", "description": "Text replacements on print_timeline at rev; each oldText occurs exactly once, edits do not overlap; none applies if one fails",
        "items": { "type": "object", "properties": { "oldText": { "type": "string" }, "newText": { "type": "string" } }, "required": ["oldText", "newText"] } });
    let rev = json!({ "type": "string", "description": "plastic:rev from the header the edits were copied from; default is the current timeline" });
    let prefer = json!({ "type": "string", "enum": ["file", "editor"], "description": "Who wins an item changed both by you and since rev (default file)" });
    let mut tools = vec![
        tool("print_timeline", "The saved timeline.tsx with its media table and plastic:rev header. Use time, track or grep filters for a read-only excerpt. Use from to continue from the next line with the same filters and rev.", json!({
            "from": { "type": "integer", "minimum": 1, "description": "First line, numbered from 1" },
            "lines": { "type": "integer", "minimum": 1, "description": "Maximum lines in this page; a response size limit also applies" },
            "from_time": { "type": "number", "minimum": 0, "description": "Include items overlapping this start in timeline seconds" },
            "to_time": { "type": "number", "minimum": 0, "description": "Exclude items starting at or after this end in timeline seconds" },
            "tracks": { "type": "array", "items": { "type": "string" }, "description": "Track IDs or exact names" },
            "grep": { "type": "string", "description": "Literal, case-insensitive search of item IDs, names, text and media" },
            "rev": { "type": "string", "description": "Pin continuation pages to the plastic:rev from the first page" }
        }), &[]),
        tool("check_timeline", "Dry run: what apply_timeline would do (ops, conflicts, diagnostics, pending). Changes nothing", json!({ "source": source, "edits": edits, "rev": rev, "prefer": prefer }), &[]),
        tool("apply_timeline", "Change the timeline with edits (or a whole source); returns ops, conflicts, diagnostics, pending and the new revision", json!({ "source": source, "edits": edits, "rev": rev, "prefer": prefer }), &[]),
        tool("look", "Show frames of the live timeline, including unsaved edits and effects, or the saved timeline. Defaults to the live playhead or 0. Each frame reports its source: live-fresh or saved.", json!({
            "at": { "oneOf": [{ "type": "number", "minimum": 0 }, { "type": "array", "items": { "type": "number", "minimum": 0 }, "maxItems": 200 }] },
            "range": { "type": "array", "items": { "type": "number", "minimum": 0 }, "minItems": 2, "maxItems": 2, "description": "[from, to] in timeline seconds" },
            "every": { "type": "number", "exclusiveMinimum": 0, "description": "Seconds between samples in range, defaults to 0.5" },
            "width": { "type": "integer", "minimum": 1, "maximum": 8192, "description": "Maximum width in pixels, defaults to 640" },
            "fresh": { "type": "boolean", "description": "Render the saved project now, without asking the live editor. Defaults to false." },
            "sheet": { "type": "string", "description": "Write the frames as contact sheets (.jpg or .png, 24 frames each; later sheets add -2, -3 to the name) instead of returning every frame. Allows up to 200 frames. Without sheet or out, look returns at most 24 frames." },
            "out": { "type": "string", "description": "Folder to save every frame as a PNG file. Allows up to 200 frames and returns paths instead of images." },
            "against": { "type": "string", "description": "Path to a reference video or image. Returns one sheet (reference row over project row, a column per time) and each time's SSIM and mean difference instead of single frames." },
            "againstOffset": { "type": "number", "description": "With against: seconds added to each timeline time to get the reference time. Default 0." }
        }), &[]),
        tool("verify", "Problems that would stop or spoil an export, including mid-speech audio joins. Full retake verification can be slow.", json!({
            "from_time": { "type": "number", "minimum": 0, "description": "Check from this timeline second, inclusive." },
            "to_time": { "type": "number", "minimum": 0, "description": "Check before this timeline second, exclusive." },
            "no_retakes": { "type": "boolean", "description": "Skip the Whisper retake scan. Still check acoustic joins." },
            "script_diff": { "type": "boolean", "description": "Compare the audible edit with captions in two Whisper passes. Propose cuts only." }
        }), &[]),
        tool("preview", "Render a 720p preview MP4 with sound from the saved timeline. Reuses unchanged segments. Attach the returned file when the user cannot see the editor.", json!({
            "from": { "type": "number", "minimum": 0 }, "to": { "type": "number", "minimum": 0 },
            "out": { "type": "string", "description": "Output .mp4; defaults to .plastic/preview.mp4 inside the project" }
        }), &[]),
        tool_spec("app_context", "Read the playhead target and displayed frame separately, plus selection, timeline zoom, playback, export progress and the latest export result. Omit project for the front Plastic window and a list of open windows.", json!({}), &[], Some(false)),
        tool_spec("app_command", "Drive an open editor. Omit project to use the front Plastic window. Switch requires a project and changes focus. Export and chat do not take focus. Chat sends a prompt and can return its reply, tool calls, timeline revisions, and final status. Use chat_status for the running tools and their progress. Use chat_stop to stop the active turn without reverting edits. When chat_status is awaiting_answer, reply with chat_answer.", json!({
            "cmd": { "type": "string", "enum": ["seek", "play", "pause", "select", "reload", "sleep", "wake", "switch", "close", "export", "chat", "chat_stop", "chat_status", "chat_answer"] },
            "at": { "type": "number", "description": "seek: timeline seconds" },
            "rate": crate::mcp_tools::rate_schema(),
            "item": { "type": "string", "description": "select: item id" },
            "out": { "type": "string", "description": "export: output file" },
            "noWait": { "type": "boolean", "description": "export: return once the editor starts; poll app_context" },
            "prompt": { "type": "string", "description": "chat: prompt to send (required for chat)" },
            "agent": { "type": "string", "enum": ["claude", "codex"], "description": "chat: provider; defaults to the selection in Chat" },
            "model": { "type": "string", "description": "chat: model override for the turn" },
            "effort": { "type": "string", "description": "chat: reasoning effort override for the turn" },
            "answers": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "chat_answer: one answer per question in pending_question; an option label selects that option, other text is a free-text answer" },
            "wait": { "type": "boolean", "default": true, "description": "chat / chat_answer: wait for the report or a pending question (status awaiting_answer); false returns the turn ID and current running tools once the provider accepts the prompt" },
            "timeout": { "type": "integer", "minimum": 1, "default": 300, "description": "chat / chat_answer: seconds to wait after delivery; a timeout does not cancel the turn" }
        }), &["cmd"], Some(false)),
    ];
    tools.extend(crate::mcp_tools::list());
    tools
}

fn call_tool(params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    // One bad request must not kill the server, even if a command panics.
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if name == "read_recipe" {
            return crate::recipes::mcp_read(&args);
        }
        if name == "look" {
            anyhow::ensure!(args.is_object(), "arguments must be an object");
            return look(&project_arg(&args)?.context("project is required")?, &args);
        }
        let content = run_tool(&name, &args)?;
        Ok(json!({ "content": content, "isError": false }))
    }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("tool {name} panicked")));
    out.unwrap_or_else(tool_error)
}

fn tool_error(e: anyhow::Error) -> Value {
    json!({ "content": [{ "type": "text", "text": format!("{e:#}") }], "isError": true })
}

pub fn worker(input: &Path) -> Result<()> {
    crate::mcp_worker::watch_parent_lease()?;
    let file = std::fs::File::open(input).context("open MCP tool request")?;
    let params: Value = serde_json::from_reader(std::io::BufReader::new(file)).context("read MCP tool request")?;
    if is_verify(&params) || params["name"] == "stabilize_media" { crate::mcp_worker::open_verify_progress(input); }
    let reply = if params["name"] == f3_mcp_mattes::WORKER {
        match f3_mcp_mattes::prepare(&params["arguments"]) {
            Ok(()) => json!({ "content": [], "isError": false }),
            Err(error) => tool_error(error),
        }
    } else {
        call_tool(&params)
    };
    serde_json::to_writer(std::io::stdout().lock(), &reply)?;
    Ok(())
}

pub(crate) fn text(v: &Value) -> Vec<Value> {
    vec![json!({ "type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default() })]
}

fn project_arg(args: &Value) -> Result<Option<PathBuf>> {
    crate::mcp_tools::Input(args).text("project")?
        .map(|p| super::library::resolve_arg(&super::shellexpand_home(&p))).transpose()
}

fn run_tool(name: &str, args: &Value) -> Result<Vec<Value>> {
    anyhow::ensure!(args.is_object(), "arguments must be an object");
    if let Some(result) = crate::mcp_tools::dispatch(name, args) { return result; }
    if name == "app_context" {
        let project = project_arg(args)?;
        return Ok(text(&super::run(Cmd::App { cmd: AppCmd::Context { project } })?));
    }
    if name == "app_command" {
        return app_tool(args).map(|report| text(&report));
    }
    let project = project_arg(args)?.context("project is required")?;
    let num = |k: &str| args.get(k).map(|v| v.as_f64().with_context(|| format!("{k} must be a number"))).transpose();
    match name {
        "print_timeline" => timeline_page(&project, args),
        "check_timeline" | "apply_timeline" => timeline_tool(&project, args, name == "apply_timeline"),
        "verify" => Ok(text(&super::run(Cmd::Verify {
            project, fix_joins: false, allow_heal: false,
            options: crate::mcp_tools::Input(args).verify_options()?,
        })?)),
        "preview" => Ok(text(&super::run(Cmd::Preview { project, from: num("from")?, to: num("to")?,
            out: crate::mcp_tools::Input(args).path("out")?, no_mattes: false })?)),
        other => bail!("unknown tool {other}"),
    }
}

fn app_tool(args: &Value) -> Result<Value> {
    let project = project_arg(args)?;
    let a = crate::mcp_tools::Input(args);
    let command = a.text("cmd")?.context("cmd is required")?;
    let rate = if args.get("rate").is_some() {
        anyhow::ensure!(command == "play", "rate is only supported for play");
        a.rate()?
    } else {
        None
    };
    let cmd = match command.as_str() {
        "seek" => return crate::agent_cli::seek(&crate::app_windows::target(project)?,
            a.num("at")?.context("seek needs at")?),
        "play" => AppCmd::Play { project, rate },
        "pause" => AppCmd::Pause { project },
        "select" => AppCmd::Select { project: crate::app_windows::target(project)?,
            item: a.text("item")?.context("select needs item")? },
        "reload" => AppCmd::Reload { project: crate::app_windows::target(project)? },
        "sleep" => AppCmd::Sleep { project },
        "wake" => AppCmd::Wake { project },
        "switch" => AppCmd::Switch { project: project.context("switch needs a project")? },
        "close" => AppCmd::Close { project },
        "export" => AppCmd::Export { project, out: a.path("out")?.context("export needs out")?,
            no_wait: a.flag("noWait")? },
        other => bail!("unknown app command: {other}"),
    };
    super::run(Cmd::App { cmd })
}

fn timeline_page(project: &Path, args: &Value) -> Result<Vec<Value>> {
    let input = crate::mcp_tools::Input(args);
    let from = input.positive("from")?.unwrap_or(1);
    let limit = input.positive("lines")?.unwrap_or(usize::MAX);
    let rev = args.get("rev").map(|v| v.as_str().context("rev must be a string")).transpose()?;
    let filter = SourceFilter {
        window: input.timeline_window()?,
        tracks: args.get("tracks").map(|value| {
            value.as_array().context("tracks must be an array")?.iter()
                .map(|track| track.as_str().map(str::to_owned).context("tracks must contain strings"))
                .collect::<Result<Vec<_>>>()
        }).transpose()?.unwrap_or_default(),
        grep: input.text("grep")?,
    };
    let (saved, snapshot) = project_snapshot(project, rev)?;
    let source = filter.print(project, saved, &snapshot)?;
    let total = source.lines().count();
    let mut page = String::new();
    if filter.active() {
        page.push_str(EXCERPT_HEADER);
        page.push('\n');
    }
    let mut count = 0;
    for line in source.split_inclusive('\n').skip(from - 1).take(limit) {
        if page.len() + line.len() > 60_000 {
            anyhow::ensure!(count > 0, "a single timeline line exceeds the MCP page limit; use plastic source print --tsx");
            break;
        }
        page.push_str(line);
        count += 1;
    }
    let mut result = vec![json!({ "type": "text", "text": page })];
    if from != 1 || count < total {
        let next = from.saturating_add(count);
        let message = if next <= total { format!("Lines {from}–{} of {total}. Continue with from: {next}. Use rev: {snapshot}.", next - 1) }
        else if count == 0 { format!("No lines at {from}. The timeline has {total} lines.") }
        else { format!("Lines {from}–{total} of {total}. End of timeline.") };
        result.push(json!({ "type": "text", "text": message }));
    }
    Ok(result)
}

/// timeline.tsx text of the project at `rev` (default: now), the same text `plastic source print --tsx` shows.
fn print_at(project: &Path, rev: Option<&str>) -> Result<(String, String)> {
    let (saved, rev) = project_snapshot(project, rev)?;
    Ok((plastic_core::history::print_source(project, &saved, &rev)?, rev))
}

fn project_snapshot(project: &Path, rev: Option<&str>) -> Result<(Project, String)> {
    match rev {
        Some(rev) => {
            let p = super::project_at_revision(project, rev)?.with_context(|| format!("revision {rev} is not in this project's history; print the timeline again"))?;
            Ok((p, rev.to_owned()))
        }
        None => Project::load_revision(project),
    }
}

pub(crate) fn source_revision(source: &str) -> Result<Option<&str>> {
    let mut found = None;
    for line in source.lines() {
        let line = line.trim();
        if line.strip_prefix(plastic_core::format_ids::REV_HEADER).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':'])) {
            bail!("unsupported foreign revision header; print the timeline with plastic source print");
        }
        let Some(rest) = line.strip_prefix("// plastic:rev") else { continue };
        if rest.is_empty() || rest.starts_with([' ', '\t']) {
            let rev = rest.trim();
            anyhow::ensure!(!rev.is_empty(), "timeline has an empty plastic:rev header");
            anyhow::ensure!(rev.len() == 12 && rev.bytes().all(|b| b.is_ascii_hexdigit()), "malformed plastic:rev header: expected a 12-digit hex revision");
            anyhow::ensure!(!rev.chars().any(char::is_whitespace), "malformed plastic:rev header: expected one revision token");
            anyhow::ensure!(found.is_none(), "timeline has multiple plastic:rev headers");
            found = Some(rev);
        } else if rest.starts_with(':') {
            bail!("malformed plastic:rev header");
        }
    }
    Ok(found)
}

/// Replaces each oldText (exactly one occurrence, no overlaps) in `base`; all or nothing.
fn apply_edits(base: &str, edits: &[Value]) -> Result<String> {
    let mut spans = Vec::new();
    for (n, e) in edits.iter().enumerate() {
        let old = e.get("oldText").and_then(Value::as_str).with_context(|| format!("edit {n}: oldText must be a string"))?;
        let new = e.get("newText").and_then(Value::as_str).with_context(|| format!("edit {n}: newText must be a string"))?;
        if old.is_empty() {
            bail!("edit {n}: oldText is empty");
        }
        // Count overlapping occurrences too: "aa" in "aaa" is not unique.
        let (mut at, mut found) = (0, Vec::new());
        while let Some(i) = base[at..].find(old) {
            found.push(at + i);
            at += i + base[at + i..].chars().next().map_or(1, char::len_utf8);
        }
        match found[..] {
            [] => bail!("edit {n}: oldText not found in the timeline: {old:?}"),
            [start] => spans.push((start, start + old.len(), new, n)),
            _ => bail!("edit {n}: oldText occurs {} times, it must be unique: {old:?}", found.len()),
        }
    }
    spans.sort_by_key(|s| s.0);
    for w in spans.windows(2) {
        if w[0].1 > w[1].0 {
            bail!("edits {} and {} overlap", w[0].3, w[1].3);
        }
    }
    let (mut out, mut pos) = (String::new(), 0);
    for (start, end, new, _) in spans {
        out.push_str(&base[pos..start]);
        out.push_str(new);
        pos = end;
    }
    out.push_str(&base[pos..]);
    Ok(out)
}

#[cfg(test)]
static NEXT: AtomicU64 = AtomicU64::new(0);

fn timeline_tool(project: &Path, args: &Value, apply: bool) -> Result<Vec<Value>> {
    let rev = args.get("rev").map(|v| v.as_str().context("rev must be a string" )).transpose()?;
    let prefer = match args.get("prefer") {
        None => "file",
        Some(value) => value.as_str().context("prefer must be a string")?,
    };
    anyhow::ensure!(matches!(prefer, "file" | "editor"), "prefer must be file or editor");
    let (source, edit_base_rev) = match (args.get("source"), args.get("edits")) {
        (Some(_), Some(_)) => bail!("give source or edits, not both"),
        (Some(s), None) => (s.as_str().context("source must be a string")?.to_string(), None),
        (None, Some(e)) => {
            let (base, base_rev) = print_at(project, rev)?;
            (apply_edits(&base, e.as_array().context("edits must be an array")?)?, Some(base_rev))
        }
        (None, None) => bail!("give source or edits"),
    };
    let header_rev = source_revision(&source)?;
    if let Some(expected) = edit_base_rev.as_deref().or(rev) {
        anyhow::ensure!(header_rev == Some(expected), "timeline plastic:rev header does not match requested revision {expected}; print the timeline again");
    }
    // A virtual source path preserves the saved timeline.tsx relative-media base without creating a scratch file.
    let file = project.join("timeline.tsx");
    let (current, read_rev) = Project::load_revision(project)?;
    Ok(text(&timeline_candidate(project, (&current, &read_rev), &file, &source, false, prefer, apply)?))
}

/// Shared TSX check/apply path for CLI and MCP, bound to a single loaded revision snapshot.
/// Items with attributes Plastic keeps but cannot render, such as a misspelt `textShadow`. Export refuses them.
fn unrendered(project: &Project) -> Vec<Value> {
    project.tracks.iter().flat_map(|track| &track.items).filter_map(|item| {
        let behind = item.behind_subject();
        let pending = item.unsupported.get("pending").and_then(Value::as_bool) == Some(true);
        let keys: Vec<_> = item.unsupported.keys()
            .filter(|key| {
                key.as_str() != crate::joins::provenance::KEY
                    && !item.inert_source_attribute(key)
                    && !(behind && key.as_str() == "captionComposition")
                    && !(pending && key.as_str() == "pending")
            })
            .collect();
        (!keys.is_empty()).then(|| json!({ "item": item.id, "attributes": keys,
            "note": "kept but not rendered, and export refuses the item; check the spelling against `plastic docs source`" }))
    }).collect()
}

pub(crate) fn timeline_candidate(
    project: &Path,
    snapshot: (&Project, &str),
    file: &Path,
    source: &str,
    eval: bool,
    prefer: &str,
    apply: bool,
) -> Result<Value> {
    anyhow::ensure!(!source.trim_start().starts_with(EXCERPT_HEADER),
        "read-only timeline excerpt; apply exact replacements to the full timeline instead");
    let (current, read_rev) = snapshot;
    let (mut a, lut_imports) = match super::tsx_candidate(project, snapshot, file, source, eval, prefer, apply) {
        Ok(candidate) => candidate,
        Err(error) if apply => {
            plastic_core::history::refresh_source_if_revision(project, read_rev, &[format!("error: {error:#}")])?;
            return Err(error);
        }
        Err(error) => return Err(error),
    };
    let mut ingested = Vec::new();
    let graphic_assets: std::collections::HashSet<_> = a.project.media.values().filter_map(|media| {
        match &media.kind {
            plastic_core::model::MediaKind::Code { assets, .. } => Some(assets.values().map(|asset| asset.media().to_owned())),
            _ => None,
        }
    }).flatten().collect();
    for path in &a.ingest {
        if !apply && !a.needs_framing_probe(path)
            && !a.project.media.iter().any(|(id, media)| media.path == *path && graphic_assets.contains(id))
        {
            continue;
        }
        let canon = std::fs::canonicalize(path).with_context(|| format!("media file {} does not exist", path.display()))?;
        let kind = super::probe_media_kind(&canon)?;
        for media in a.project.media.values_mut().filter(|media| media.path == *path) {
            media.path = canon.clone();
            media.kind = kind.clone();
        }
        ingested.push(canon);
    }
    a.finish_ingested_framing();
    for id in crate::inspect::orphaned_graphics(&a.project) {
        a.project.media.remove(&id);
        a.ops.push(format!("removeMedia {id}"));
    }
    let super::graphic_gate::TimelineProblems { graphics, shaders } = super::graphic_gate::timeline_problems(current, &a.project, project)?;
    if !apply {
        return Ok(json!({
            "ok": a.project.problems().is_empty() && graphics.is_empty() && shaders.is_empty(),
            "graphics": graphics,
            "shaders": shaders,
            "ops": a.ops,
            "conflicts": a.conflicts,
            "diagnostics": super::diag_json(&a),
            "pending": a.pending,
            "matched": a.matched,
            "would_ingest": a.ingest,
            "would_import_luts": lut_imports,
            "unrendered": unrendered(&a.project),
            "items": a.project.item_count(),
            "revision": read_rev,
        }));
    }
    let mut notes: Vec<_> = a.diagnostics.iter().map(|d| format!("{}: {} (line {})", d.severity, d.message, d.line)).collect();
    let problems: Vec<_> = graphics.into_iter().chain(shaders).chain(a.project.problems()).collect();
    if !problems.is_empty() {
        notes.extend(problems.iter().map(|p| format!("error: {p}")));
        notes.extend(lut_imports.iter().map(|lut| format!("imported LUT: {}", lut.path.display())));
        plastic_core::history::refresh_source_if_revision(project, read_rev, &notes)?;
        return Err(crate::lut_import::report_rejected(
            anyhow::anyhow!("not applied, the project is unchanged:\n{}", problems.join("\n")),
            &lut_imports,
        ));
    }
    let revision = if a.ops.is_empty() {
        read_rev.to_string()
    } else {
        super::source_captions::save(current, &mut a.project, project, &format!("source apply ({} ops)", a.ops.len()), read_rev)
            .context("the project changed while applying; print the source again")?
    };
    plastic_core::history::refresh_source_if_revision(project, &revision, &notes)?;
    let applied = revision != read_rev;
    Ok(json!({
        "applied": applied,
        "ops": a.ops,
        "conflicts": a.conflicts,
        "diagnostics": super::diag_json(&a),
        "pending": a.pending,
        "matched": a.matched,
        "ingested": ingested,
        "imported_luts": lut_imports,
        "unrendered": unrendered(&a.project),
        "revision": revision,
    }))
}

// Three MiB of compressed images expand to at most four MiB of base64.
pub(crate) const IMAGE_BUDGET: usize = 3 * 1024 * 1024;

const MAX_LOOK_INLINE: usize = 24;
const MAX_LOOK_FILES: usize = 200;
const SHEET_FRAMES: usize = 24;
const MAX_INLINE_SHEETS: usize = 3;

fn resolve_path(path: &Path) -> Result<PathBuf> {
    use std::path::Component;
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir().context("resolve current directory")?.join(path)
    };
    let mut prefix = absolute;
    let mut suffix: Vec<Option<std::ffi::OsString>> = Vec::new();
    let mut resolved = loop {
        match std::fs::canonicalize(&prefix) {
            Ok(found) => break found,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {
                let Some(comp) = prefix.components().next_back() else {
                    break PathBuf::new();
                };
                match comp {
                    Component::CurDir => {}
                    Component::ParentDir => suffix.push(None),
                    Component::Normal(name) => suffix.push(Some(name.to_owned())),
                    _ => break PathBuf::new(),
                }
                let Some(parent) = prefix.parent().map(Path::to_path_buf) else {
                    break PathBuf::new();
                };
                prefix = parent;
            }
            Err(error) => return Err(error.into()),
        }
    };
    for part in suffix.into_iter().rev() {
        match part {
            Some(name) => resolved.push(name),
            None => { resolved.pop(); }
        }
    }
    Ok(resolved)
}

fn is_in_project_state(project: &Path, path: &Path) -> Result<bool> {
    let state = resolve_path(&project.join(".plastic"))?;
    let target = resolve_path(path)?;
    let state_parts: Vec<_> = state.components().collect();
    let target_parts: Vec<_> = target.components().collect();
    Ok(target_parts.len() >= state_parts.len()
        && state_parts.iter().zip(&target_parts).all(|(a, b)| {
            a.as_os_str().as_encoded_bytes().eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
        }))
}

fn look(project: &Path, args: &Value) -> Result<Value> {
    let input = crate::mcp_tools::Input(args);
    let at = if let Some(t) = args.get("at").and_then(Value::as_f64) { vec![t] } else { input.numbers("at")? };
    let range = input.numbers("range")?;
    let every = input.num("every")?.unwrap_or(0.5);
    let explicit_width = input.u32("width")?;
    let width = explicit_width.unwrap_or(640);
    anyhow::ensure!((1..=8192).contains(&width), "width must be 1..8192");
    let fresh = input.flag("fresh")?;
    let samples = match range.as_slice() { [] => 0, [a, b] => crate::inspect::range_times(*a, *b, every)?.len(), _ => bail!("range needs two times") };
    let (sheet_out, frames_out) = (input.path("sheet")?, input.path("out")?);
    let to_files = sheet_out.is_some() || frames_out.is_some();
    let limit = if to_files { MAX_LOOK_FILES } else { MAX_LOOK_INLINE };
    anyhow::ensure!(at.len() + samples <= limit, "look returns at most {limit} frames{}; narrow the range or increase every",
        if to_files { "" } else { " inline; pass sheet (a .jpg path) or out (a folder) for up to 200" });
    let against = input.text("against")?;
    let against_offset = input.num("againstOffset")?;
    anyhow::ensure!(against.is_some() || against_offset.is_none(), "againstOffset requires against");
    if against.is_none()
        && let Some(first) = &sheet_out
    {
        let stem = first.file_stem().filter(|s| !s.is_empty())
            .with_context(|| format!("sheet must be a .jpg or .png file path: {}", first.display()))?
            .to_string_lossy();
        let ext = first.extension().and_then(|e| e.to_str())
            .filter(|e| e.eq_ignore_ascii_case("png") || e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
            .with_context(|| format!("sheet must be a .jpg or .png file path: {}", first.display()))?;
        let total_frames = (at.len() + samples).max(1);
        let sheet_count = total_frames.div_ceil(SHEET_FRAMES);
        for n in 0..sheet_count {
            let path = if n == 0 { first.clone() } else { first.with_file_name(format!("{stem}-{}.{ext}", n + 1)) };
            anyhow::ensure!(!path.is_dir(), "sheet path {} is a directory", path.display());
            anyhow::ensure!(!is_in_project_state(project, &path)?, "sheet path {} must not target project state (.plastic)", path.display());
            crate::mcp_tools::check_project_output(project, &path)?;
        }
    }
    if let Some(dir) = &frames_out {
        anyhow::ensure!(!dir.as_os_str().is_empty(), "out must be a non-empty folder path");
        anyhow::ensure!(!is_in_project_state(project, dir)?, "out path {} must not target project state (.plastic)", dir.display());
        anyhow::ensure!(!std::fs::metadata(dir).is_ok_and(|m| !m.is_dir()), "out path {} is not a directory", dir.display());
    }
    if against.is_none()
        && let Some(first) = &sheet_out
        && let Some(parent) = first.parent().filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let tmp = crate::TempDir::new()?;
    let sheet = against.as_ref().map(|_| tmp.0.join("against.jpg"));
    let result = super::run(Cmd::Look { project: project.to_path_buf(), at, fresh, out: Some(frames_out.clone().unwrap_or_else(|| tmp.0.clone())), range, every,
        width: if frames_out.is_some() && sheet.is_none() { explicit_width } else { None }, format: "png".into(), sheet: sheet.clone(), stats: false, compare: false, reference: None,
        against, against_offset: against_offset.unwrap_or(0.0), throwaway: frames_out.is_none() });
    let r = result?;
    if to_files && sheet.is_none() {
        let rows: Vec<_> = r["frames"].as_array().into_iter().flatten().collect();
        let mut content = Vec::new();
        let mut sheets = Vec::new();
        if let Some(first) = &sheet_out {
            let (stem, ext) = (first.file_stem().unwrap_or_default().to_string_lossy(), first.extension().unwrap_or_default().to_string_lossy());
            let inline_count = rows.chunks(SHEET_FRAMES).len().min(MAX_INLINE_SHEETS);
            for (n, chunk) in rows.chunks(SHEET_FRAMES).enumerate() {
                let path = if n == 0 { first.clone() } else { first.with_file_name(format!("{stem}-{}.{ext}", n + 1)) };
                let tiles: Vec<_> = chunk.iter().filter_map(|f| f["frame"].as_str().map(PathBuf::from)).collect();
                let labels: Vec<_> = chunk.iter().map(|f| format!("{:.2}s", f["frame_time"].as_f64().unwrap_or_default())).collect();
                crate::inspect::contact_sheet(&tiles, &labels, 4, 480, &path)?;
                if n < MAX_INLINE_SHEETS {
                    content.push(crate::mcp_tools::image_within(&path, IMAGE_BUDGET / inline_count.max(1))?);
                }
                sheets.push(path);
            }
        }
        let frames: Vec<_> = rows.iter().map(|f| json!({ "at": f["at"], "frame_time": f["frame_time"], "source": f["source"], "frame": frames_out.as_ref().map(|_| &f["frame"]) })).collect();
        let report = json!({ "rendered_state": r["rendered_state"], "frames": frames, "sheets": sheets, "out": frames_out, "matte_fallbacks": r["matte_fallbacks"] });
        content.insert(0, json!({ "type": "text", "text": serde_json::to_string_pretty(&report)? }));
        return Ok(json!({ "content": content, "structuredContent": report, "isError": false }));
    }
    if let Some(sheet) = sheet {
        // One sheet instead of every frame: reference row over project row, a column per time, 10 columns a band.
        let frames: Vec<_> = r["frames"].as_array().into_iter().flatten().map(|f| {
            let a = &f["against"];
            json!({ "at": f["at"], "frame_time": f["frame_time"], "source": f["source"], "reference_time": a["time"], "ssim": a["ssim"], "mad": a["mad"], "error": a["error"], "warnings": f["warnings"] })
        }).collect();
        let report = json!({ "rendered_state": r["rendered_state"], "frames": frames, "against": r["against"],
            "matte_fallbacks": r["matte_fallbacks"],
            "reading": "ssim near 1 = same picture; mad is the mean 0-255 difference. Lowest ssim = furthest off." });
        return Ok(json!({
            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&report)? }, crate::mcp_tools::image(&sheet)?],
            "structuredContent": report,
            "isError": false,
        }));
    }
    let frames: Vec<_> = r["frames"].as_array().into_iter().flatten()
        .map(|f| -> Result<_> {
            let path = f["frame"].as_str().context("look returned no frame path")?;
            Ok((&f["at"], downscaled_png(Path::new(path), width)?))
        })
        .collect::<Result<_>>()?;
    let mut sizes: Vec<_> = frames.iter().map(|(_, bytes)| bytes.len()).collect();
    sizes.sort_unstable();
    // Leave smaller PNGs alone and divide the remaining space among larger frames.
    let mut remaining = IMAGE_BUDGET - 2 * sizes.len();
    let mut share = remaining;
    for (i, size) in sizes.iter().enumerate() {
        share = remaining / (sizes.len() - i);
        if *size > share { break; }
        remaining -= size;
    }
    let mut items = Vec::new();
    for (at, png) in frames {
        let mut label = format!("frame at {at}s");
        let (mime, bytes) = if png.len() <= share {
            ("image/png", png)
        } else {
            let (jpeg, w, h) = look_jpeg(&tmp.0, &png, share)?;
            label.push_str(&format!(" ({w}x{h} JPEG)"));
            ("image/jpeg", jpeg)
        };
        items.push(json!({ "type": "text", "text": label }));
        items.push(json!({ "type": "image", "data": base64(&bytes), "mimeType": mime }));
    }
    let sources: Vec<_> = r["frames"].as_array().into_iter().flatten()
        .map(|f| json!({ "at": f["at"], "frame_time": f["frame_time"], "source": f["source"] })).collect();
    Ok(json!({
        "content": items,
        "structuredContent": { "rendered_state": r["rendered_state"], "frames": sources },
        "isError": false,
    }))
}

fn look_jpeg(dir: &Path, png: &[u8], limit: usize) -> Result<(Vec<u8>, u32, u32)> {
    use std::ffi::OsStr;
    let input = dir.join("budget.png");
    let output = dir.join("budget.jpg");
    std::fs::write(&input, png)?;
    // The caller supplies a PNG encoded by downscaled_png (IHDR dimensions).
    let w = u32::from_be_bytes(png[16..20].try_into()?);
    let h = u32::from_be_bytes(png[20..24].try_into()?);
    let mut width = w;
    loop {
        let height = (u64::from(h) * u64::from(width) / u64::from(w)).max(1) as u32;
        crate::media_tools::ffmpeg([
            OsStr::new("-v"), "error".as_ref(), "-y".as_ref(), "-i".as_ref(), input.as_os_str(),
            "-vf".as_ref(), format!("scale={width}:{height}:flags=area").as_ref(),
            "-frames:v".as_ref(), "1".as_ref(), "-threads".as_ref(), "1".as_ref(),
            "-q:v".as_ref(), "4".as_ref(), output.as_os_str(),
        ])?;
        let bytes = std::fs::read(&output)?;
        if bytes.len() <= limit {
            return Ok((bytes, width, height));
        }
        anyhow::ensure!(width > 1, "look image is too large for the response budget");
        width = (width * 3 / 4).max(1);
    }
}

/// The PNG at `path`, box-filtered down to `width` pixels wide (never enlarged).
fn downscaled_png(path: &Path, width: u32) -> Result<Vec<u8>> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?));
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = dec.read_info().context("read PNG header")?;
    let mut buf = vec![0; reader.output_buffer_size().context("PNG too large")?];
    let info = reader.next_frame(&mut buf).context("decode PNG")?;
    anyhow::ensure!(info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight, "frame is not 8-bit RGBA");
    let (w, h) = (info.width as usize, info.height as usize);
    let (dw, dh) = if (width as usize) < w { (width as usize, (h * width as usize / w).max(1)) } else { (w, h) };
    let mut px = Vec::with_capacity(dw * dh * 4);
    for y in 0..dh {
        let (y0, y1) = (y * h / dh, ((y + 1) * h / dh).max(y * h / dh + 1));
        for x in 0..dw {
            let (x0, x1) = (x * w / dw, ((x + 1) * w / dw).max(x * w / dw + 1));
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += buf[(sy * w + sx) * 4 + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            px.extend(sum.map(|s| (s / n) as u8));
        }
    }
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, dw as u32, dh as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut w| w.write_image_data(&px)).context("encode PNG")?;
    Ok(bytes)
}

pub(crate) fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::path::PathBuf;

    fn session(lines: &[String]) -> Vec<Value> {
        let mut out = Vec::new();
        serve_io(Cursor::new(lines.join("\n")), &mut out).unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn call(id: u64, name: &str, args: Value) -> String {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string()
    }

    fn one(line: String) -> Value {
        session(&[line]).remove(0)["result"].clone()
    }

    fn project() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plastic-mcp-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("mcptitle.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=30:duration=2", "-pix_fmt", "yuv420p", "-y"])
            .arg(&video)
            .status()
            .unwrap()
            .success();
        assert!(ok, "ffmpeg failed");
        let out = dir.join("p.plastic");
        super::super::run(Cmd::New { video, out: out.clone() }).unwrap();
        out
    }

    fn timeline(project: &Path) -> String {
        let r = one(call(1, "print_timeline", json!({ "project": project })));
        assert_eq!(r["isError"], false, "{r}");
        r["content"][0]["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn mcp_returns_external_writer_refusal_as_tool_error() {
        let project = project();
        let mut changed = plastic_core::model::Project::load(&project).unwrap();
        changed.name = "Changed".into();
        plastic_core::history::save_with_history(&changed, &project, "edit").unwrap();
        let before = std::fs::read(project.join("project.json")).unwrap();
        let history_before = plastic_core::history::list(&project).unwrap();
        let state = project.join(".plastic");
        let editor_lock = std::fs::OpenOptions::new().read(true).write(true)
            .open(state.join("editor.lock")).unwrap();
        editor_lock.lock().unwrap();
        std::fs::write(state.join("app.json"), json!({
            "pid": u32::MAX,
            "project": project.canonicalize().unwrap().to_string_lossy(),
            "writer_build_id": plastic_core::external_writer::BUILD_ID,
            "read_only": false,
        }).to_string()).unwrap();

        let response = one(call(1, "undo_timeline", json!({"project": project})));

        assert_eq!(response["isError"], true, "{response}");
        let text = response["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("older, different, or unverified") && text.contains("close the editor"), "{text}");
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before);
        assert_eq!(plastic_core::history::list(&project).unwrap(), history_before);
        drop(editor_lock);
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn source_check_names_attributes_plastic_cannot_render() {
        let project = project();
        let file = project.parent().unwrap().join("shadowed.tsx");
        std::fs::write(&file, r#"<timeline aspect="9:16"><track kind="video" name="Titles"><text id="cap" start={0} end={1} textContent="hi" textShadow="0 2px 8px #0008" shadowBlur={8} /></track></timeline>"#).unwrap();
        let report = super::super::run(Cmd::Source { cmd: super::super::SourceCmd::Check { project: project.clone(), file, eval: false, prefer: "file".into() } }).unwrap();
        assert_eq!(report["unrendered"][0]["item"], "cap", "{report}");
        assert_eq!(report["unrendered"][0]["attributes"], json!(["textShadow"]), "{report}");
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn unrendered_matches_verify_for_pending_provenance_and_caption_composition() {
        use plastic_core::model::{Canvas, Content, Item, Look, TextStyle, Track, TrackKind};
        use plastic_core::time::Time;
        use std::collections::BTreeMap;

        let text_item = |id: &str, unsupported: [(&str, Value); 1]| Item {
            id: id.into(),
            name: id.into(),
            start: Time::ZERO,
            end: Time::from_millis(2000),
            content: Content::Text {
                text: "hi".into(),
                style: TextStyle::default(),
                look: Look::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: unsupported
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect::<BTreeMap<_, _>>(),
        };
        let project = Project {
            id: "p".into(),
            name: "p".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks: vec![Track {
                id: "v1".into(),
                name: "Titles".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                unsupported: BTreeMap::new(),
                items: vec![
                    text_item("opening", [("pending", json!(true))]),
                    text_item("trimmed", [(crate::joins::provenance::KEY, json!([]))]),
                    text_item("valid-behind", [("captionComposition", json!({ "mode": "behind-subject" }))]),
                    text_item("bad-behind", [("captionComposition", json!({ "mode": "behind" }))]),
                ],
            }],
            markers: Vec::new(),
            provenance: None,
        };
        let reported = unrendered(&project);
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert_eq!(reported[0]["item"], "bad-behind");
        assert_eq!(reported[0]["attributes"], json!(["captionComposition"]));
    }

    #[test]
    fn every_edit_path_rejects_a_graphic_the_lint_rejects() {
        use plastic_core::model::MediaKind;
        let project = project();
        let good = "export default function Graphic({ time }) { return <div>{time}</div>; }";
        let gfx = project.parent().unwrap().join("gfx.tsx");
        std::fs::write(&gfx, good).unwrap();
        super::super::run(Cmd::Graphic { project: project.clone(), file: gfx.clone(), at: 0.0, duration: 1.0, track: None, check: false, assets: vec![] }).unwrap();
        let tsx = timeline(&project);
        let (good_text, bad_text) = ("<div>{time}</div>", "<div>{Math.random()}</div>");
        assert!(tsx.contains(good_text), "{tsx}");
        let edits = json!([{ "oldText": good_text, "newText": bad_text }]);
        let before = std::fs::read(project.join("project.json")).unwrap();

        let checked = one(call(1, "check_timeline", json!({ "project": project, "edits": edits })));
        let report: Value = serde_json::from_str(checked["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["ok"], false, "{report}");
        let finding = report["graphics"][0].as_str().unwrap();
        assert!(finding.contains("gfx.tsx") && finding.contains("[nondeterministic-random]") && finding.contains("Math.random"), "{finding}");
        let applied = one(call(2, "apply_timeline", json!({ "project": project, "edits": edits })));
        assert_eq!(applied["isError"], true, "{applied}");
        let file = project.parent().unwrap().join("bad-timeline.tsx");
        std::fs::write(&file, tsx.replace(good_text, bad_text)).unwrap();
        assert!(super::super::run(Cmd::Source { cmd: super::super::SourceCmd::Apply { project: project.clone(), file, expect_rev: None, eval: false, prefer: "file".into() } }).is_err());
        std::fs::write(&gfx, good.replace("{time}", "{Math.random()}")).unwrap();
        assert!(super::super::run(Cmd::Graphic { project: project.clone(), file: gfx, at: 0.0, duration: 1.0, track: None, check: false, assets: vec![] }).is_err());
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before, "a rejected graphic changed the project");

        let seeded = one(call(3, "apply_timeline", json!({ "project": project, "edits": [{ "oldText": good_text, "newText": "<div>{Math.floor(time * 7) % 3}</div>" }] })));
        assert_eq!(seeded["isError"], false, "{seeded}");
        let p = Project::load(&project).unwrap();
        assert!(p.media.values().any(|m| matches!(&m.kind, MediaKind::Code { source, .. } if source.contains("% 3"))));
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn scripted_session() {
        let project = project();
        let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } }).to_string();
        let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
        let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string();
        let r = session(&[init, notif, list, "{ not json".into(), json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }).to_string()]);
        // The notification gets no reply.
        assert_eq!(r.len(), 4);
        assert_eq!(r[0]["result"]["serverInfo"]["name"], "plastic");
        assert_eq!(r[0]["result"]["protocolVersion"], "2025-06-18");
        let names: Vec<_> = r[1]["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["print_timeline", "check_timeline", "apply_timeline", "look", "verify", "preview", "app_context", "app_command",
            "list_motion_templates", "create_motion_graphic",
            "list_projects", "create_project", "verify_timeline", "remove_words", "timeline_history", "undo_timeline", "list_media",
            "add_media", "proxy_job_status", "download_media", "capture_web_page", "probe_media", "stabilize_media", "detect_scenes", "detect_silence", "detect_beats", "grab_frame", "measure_frame",
            "filmstrip", "matte_media", "transcribe_media", "search_transcript", "caption_from_transcript", "sync_audio", "compress_audio", "measure_loudness",
            "waveform_image", "waveform_levels", "process_audio", "export_video", "job_status", "cancel_job", "open_in_app", "seek", "play", "pause",
            "screenshot", "generate_voice", "list_voices", "search_voices", "generate_music", "generate_sfx", "docs",
            "generate_image", "list_recipes", "read_recipe", "write_recipe", "proxy_status", "make_proxy", "import_premiere",
            "search_stock_images", "set_effects", "track_media", "retime_media", "scopes", "auto_color", "audio_effects",
            "search_fonts", "install_font"]);
        let tools = r[1]["result"]["tools"].as_array().unwrap();
        for name in ["play", "app_command"] {
            let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
            let schema = &tool["inputSchema"];
            assert_eq!(schema["properties"]["rate"]["type"], "number");
            assert_eq!(schema["properties"]["rate"]["enum"], json!([1.0, 1.25, 1.5, 2.0]));
            assert!(!schema["required"].as_array().unwrap().contains(&json!("rate")));
        }
        let app_command = tools.iter().find(|tool| tool["name"] == "app_command").unwrap();
        let app_props = &app_command["inputSchema"]["properties"];
        assert!(app_props["cmd"]["enum"].as_array().unwrap().contains(&json!("chat_answer")));
        assert_eq!(app_props["answers"]["minItems"], 1);
        assert!(app_props["wait"]["description"].as_str().unwrap().starts_with("chat / chat_answer:"));
        assert!(app_props["timeout"]["description"].as_str().unwrap().starts_with("chat / chat_answer:"));
        assert_eq!(r[2]["error"]["code"], -32700);
        assert_eq!(r[2]["id"], Value::Null);
        assert_eq!(r[3]["result"], json!({}), "a bad line must not stop the server");

        let tsx = timeline(&project);
        assert!(tsx.contains("mcptitle"), "{tsx}");
        let rev = tsx.lines().find_map(|l| l.trim().strip_prefix("// plastic:rev ")).unwrap().trim().to_string();

        let before_no_op = std::fs::read(project.join("project.json")).unwrap();
        let no_op = one(call(10, "apply_timeline", json!({
            "project": project,
            "rev": rev,
            "edits": [{ "oldText": "opacity={1.0}", "newText": "opacity={1.0}" }],
        })));
        assert_eq!(no_op["isError"], false, "{no_op}");
        let no_op: Value = serde_json::from_str(no_op["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(no_op["applied"], false);
        assert_eq!(no_op["revision"], rev, "no-op apply must preserve the exact snapshot revision");
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before_no_op, "no-op apply must not serialize a project");
        assert!(plastic_core::history::list(&project).unwrap().is_empty(), "no-op apply must not record history");

        // Non-unique oldText and a stale rev change nothing.
        let before = std::fs::read(project.join("project.json")).unwrap();
        let r = one(call(2, "apply_timeline", json!({ "project": project, "edits": [{ "oldText": "0.0", "newText": "x" }] })));
        assert_eq!(r["isError"], true, "{r}");
        let r = one(call(3, "apply_timeline", json!({ "project": project, "rev": "000000000000", "edits": [{ "oldText": "opacity={1.0}", "newText": "opacity={0.5}" }] })));
        assert_eq!(r["isError"], true, "{r}");
        assert!(r["content"][0]["text"].as_str().unwrap().contains("not in this project's history"));
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before);

        // Fade the clip (the unique `opacity={1.0}`).
        let edits = json!([{ "oldText": "opacity={1.0}", "newText": "opacity={0.5}" }]);
        let r = one(call(4, "check_timeline", json!({ "project": project, "rev": rev, "edits": edits })));
        assert_eq!(r["isError"], false, "{r}");
        let checked: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(checked["revision"], rev, "check must report the snapshot it evaluated");
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before, "check must not change the project");
        let r = one(call(5, "apply_timeline", json!({ "project": project, "rev": rev, "edits": edits })));
        assert_eq!(r["isError"], false, "{r}");
        let out: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["applied"], true);
        assert_ne!(out["revision"].as_str().unwrap(), rev);
        assert_eq!(out["revision"], super::super::revision_of(&project).unwrap(), "apply must report the exact serialized candidate revision");
        let p = Project::load(&project).unwrap();
        let item = p.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == "clip").unwrap();
        assert!(matches!(&item.content, plastic_core::model::Content::Video { look, .. } if look.opacity == 0.5));

        let r = one(call(6, "look", json!({ "project": project, "at": [0.5], "width": 80 })));
        assert_eq!(r["isError"], false, "{r}");
        let img = r["content"].as_array().unwrap().iter().find(|c| c["type"] == "image").unwrap();
        assert_eq!(img["mimeType"], "image/png");
        assert!(img["data"].as_str().unwrap().starts_with("iVBOR"));

        let r = one(call(7, "verify", json!({ "project": project })));
        assert_eq!(r["isError"], false, "{r}");
        let r = one(call(8, "nope", json!({ "project": project })));
        assert_eq!(r["isError"], true);
        let r = one(call(9, "print_timeline", json!({})));
        assert_eq!(r["isError"], true);
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn non_utf8_input_is_reported_and_a_later_ping_is_served() {
        let ping = json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }).to_string();
        let mut input = vec![0xff, b'\n'];
        input.extend_from_slice(ping.as_bytes());
        input.push(b'\n');
        let mut output = Vec::new();
        serve_io(Cursor::new(input), &mut output).unwrap();
        let replies: Vec<Value> = String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["error"]["code"], -32700);
        assert_eq!(replies[1]["result"], json!({}));
    }

    #[test]
    fn timeline_headers_paths_and_check_artifacts_are_guarded() {
        let project = project();
        let relative = project.join("relative.png");
        let file = std::fs::File::create(&relative).unwrap();
        let mut encoder = png::Encoder::new(file, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255]).unwrap();
        let source = r#"<timeline><track><image start={0} end={1} src="./relative.png"/></track></timeline>"#;

        let printed = timeline(&project);
        let rev = printed.lines().find_map(|l| l.trim().strip_prefix("// plastic:rev ")).unwrap().trim().to_string();
        let before = std::fs::read(project.join("project.json")).unwrap();
        let bad_rev_type = one(call(31, "check_timeline", json!({ "project": project, "rev": 4, "source": source })));
        assert_eq!(bad_rev_type["isError"], true);
        let mismatched_source = one(call(32, "check_timeline", json!({ "project": project, "rev": "000000000000", "source": printed })));
        assert_eq!(mismatched_source["isError"], true, "the whole source must not silently replace the requested pinned base");
        let blank_header = printed.replacen(&format!("// plastic:rev {rev}"), "// plastic:rev ", 1);
        let blank = one(call(36, "check_timeline", json!({ "project": project, "rev": rev, "source": blank_header })));
        assert_eq!(blank["isError"], true, "a blank revision header must not become an unpinned source");
        let bundle_header = printed.replacen(&format!("// plastic:rev {rev}"), &format!("{} 0123456789ab", plastic_core::format_ids::REV_HEADER), 1).replace("opacity={1.0}", "opacity={0.4}");
        let old_header = one(call(37, "apply_timeline", json!({ "project": project, "source": bundle_header })));
        assert_eq!(old_header["isError"], true, "an old foreign revision header must not be treated as unpinned");
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before, "old foreign revisions must not permit an unpinned write");
        let invalid_prefer = one(call(38, "apply_timeline", json!({ "project": project, "source": source, "prefer": 7 })));
        assert_eq!(invalid_prefer["isError"], true, "a wrong optional prefer type must not silently select file precedence");

        let header = format!("// plastic:rev {rev}");
        let injected = one(call(33, "apply_timeline", json!({ "project": project, "rev": rev, "edits": [{ "oldText": header, "newText": format!("{header}\n// plastic:rev injected") }] })));
        assert_eq!(injected["isError"], true, "edits must not prepend a replacement revision header");
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before);

        let checked = one(call(34, "check_timeline", json!({ "project": project, "source": source })));
        assert_eq!(checked["isError"], false, "relative source paths resolve from the project's timeline.tsx: {checked}");
        let details: Value = serde_json::from_str(checked["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(details["would_ingest"][0], std::fs::canonicalize(&relative).unwrap().to_string_lossy().as_ref());
        assert_eq!(std::fs::read(project.join("project.json")).unwrap(), before, "check must not modify the project");
        let scratch = project.join(".plastic");
        assert!(!scratch.exists() || std::fs::read_dir(scratch).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with("mcp-")), "check left a temporary timeline behind");

        let applied = one(call(35, "apply_timeline", json!({ "project": project, "source": source })));
        assert_eq!(applied["isError"], false, "relative source path should apply: {applied}");
        let saved = Project::load(&project).unwrap();
        assert!(saved.media.values().any(|m| m.path == std::fs::canonicalize(&relative).unwrap()), "apply did not ingest the timeline.tsx-relative image");
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn invalid_json_rpc_requests_receive_errors_and_do_not_stop_the_server() {
        let lines = [
            json!(["not", "an", "object"]).to_string(),
            json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }).to_string(),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }).to_string(),
        ];
        let replies = session(&lines);
        assert_eq!(replies.len(), 3, "each invalid request and the later valid request needs a reply: {replies:?}");
        assert_eq!(replies[0]["error"]["code"], -32600);
        assert_eq!(replies[0]["id"], Value::Null);
        assert_eq!(replies[1]["error"]["code"], -32600);
        assert_eq!(replies[1]["id"], 1);
        assert_eq!(replies[2]["result"], json!({}), "invalid input must not stop later requests");
    }

    #[test]
    fn edits_are_all_or_nothing() {
        let e = |o: &str, n: &str| json!({ "oldText": o, "newText": n });
        assert_eq!(apply_edits("a b c", &[e("c", "z"), e("a", "y")]).unwrap(), "y b z");
        assert_eq!(apply_edits("a b c", &[e(" b", "")]).unwrap(), "a c");
        assert!(apply_edits("a b c", &[e("a b", "x"), e("b c", "y")]).is_err());
        assert!(apply_edits("aaa", &[e("aa", "x")]).is_err());
        assert!(apply_edits("a b", &[e("a", "x"), e("q", "y")]).is_err());
        assert!(apply_edits("a", &[e("", "x")]).is_err());
    }

    #[test]
    fn source_revision_refuses_blank_malformed_and_repeated_headers() {
        assert_eq!(source_revision("<timeline/>").unwrap(), None);
        assert_eq!(source_revision("// plastic:rev 0123456789ab\n<timeline/>").unwrap(), Some("0123456789ab"));
        for source in [
            "// plastic:rev \n<timeline/>",
            "// plastic:rev\n<timeline/>",
            "// plastic:rev not-a-revision\n<timeline/>",
            "// plastic:rev: 0123456789ab\n<timeline/>",
            "// plastic:rev 0123456789ab extra\n<timeline/>",
            "// plastic:rev 0123456789ab\n// plastic:rev fedcba987654\n<timeline/>",
            format!("{} 0123456789ab\n<timeline/>", plastic_core::format_ids::REV_HEADER).as_str(),
        ] {
            assert!(source_revision(source).is_err(), "accepted malformed timeline header: {source:?}");
        }
    }

    #[test]
    fn cli_tsx_candidate_uses_the_shared_revision_header_parser() {
        let project = project();
        let printed = timeline(&project);
        let revision = printed.lines().find_map(|l| l.trim().strip_prefix("// plastic:rev ")).unwrap().trim();
        let source = printed.replacen(&format!("// plastic:rev {revision}"), "// plastic:rev ", 1);
        let (current, rev) = Project::load_revision(&project).unwrap();
        let error = super::super::tsx_candidate(&project, (&current, &rev), &project.join("timeline.tsx"), &source, false, "file", false).unwrap_err();
        assert!(format!("{error:#}").contains("empty plastic:rev"), "{error:#}");
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn look_jpeg_reduces_dimensions_to_fit() -> Result<()> {
        let tmp = crate::TempDir::new()?;
        let (w, h) = (128, 72);
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, w, h);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut seed = 17u32;
            let noise: Vec<_> = (0..w * h * 3).map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            }).collect();
            encoder.write_header()?.write_image_data(&noise)?;
        }
        let (jpeg, width, height) = look_jpeg(&tmp.0, &png, 1500)?;
        assert!(jpeg.len() <= 1500);
        assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]));
        assert!(width < w && height < h);
        assert_eq!(height, h * width / w);
        Ok(())
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn throwaway_look_frames_differ_only_in_compression() {
        let project = project();
        let tmp = crate::TempDir::new().unwrap();
        let frame = |throwaway: bool| {
            let out = tmp.0.join(throwaway.to_string());
            let r = crate::run(Cmd::Look { project: project.clone(), at: vec![0.5], fresh: true, out: Some(out), width: None, format: "png".into(), range: vec![], every: 0.5,
                sheet: None, stats: false, compare: false, reference: None, against: None, against_offset: 0.0, throwaway }).unwrap();
            let path = PathBuf::from(r["frames"][0]["frame"].as_str().unwrap());
            (std::fs::read(&path).unwrap(), downscaled_png(&path, 100).unwrap())
        };
        let ((kept, shown), (fast, fast_shown)) = (frame(false), frame(true));
        assert_ne!(kept, fast, "a throwaway frame is written fast");
        assert_eq!(shown, fast_shown);
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn look_rejects_against_offset_without_against() {
        let project = project();
        let reply = one(call(41, "look", json!({ "project": project, "at": [0.5], "againstOffset": 0.25 })));
        assert_eq!(reply["isError"], true, "againstOffset without against must fail: {reply}");
        std::fs::remove_dir_all(project.parent().unwrap()).unwrap();
    }

    #[test]
    fn image_within_rejects_zero_budget_without_looping() {
        let tmp = crate::TempDir::new().unwrap();
        let path = tmp.0.join("tiny.png");
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = png::Encoder::new(file, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[255; 16]).unwrap();
        let err = crate::mcp_tools::image_within(&path, 0).unwrap_err();
        assert!(err.to_string().contains("budget"), "{err:#}");
    }
}
