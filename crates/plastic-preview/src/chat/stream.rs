use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{Provider, f2_questions::{Incoming, Question, RequestId}};

#[derive(Debug, PartialEq)]
pub(super) enum Event {
    Session(String),
    Text(String),
    NewText(String),
    CodexText { id: String, text: String },
    CodexDelta { id: String, text: String },
    Question(Arc<Question>),
    QuestionClosed(Arc<Question>),
    Tool(Tool),
    ToolResult { id: String, result: String },
    ToolFinished { id: String },
    ToolProgress { id: String, progress: Value },
}

#[derive(Debug, PartialEq)]
pub struct Tool {
    pub id: Option<String>,
    pub label: String,
    pub input: Option<String>,
    pub result: Option<String>,
}

impl From<&str> for Tool {
    fn from(label: &str) -> Self {
        Self { id: None, label: label.into(), input: None, result: None }
    }
}

fn bound(text: &str, bytes: usize) -> String {
    if text.len() <= bytes {
        text.into()
    } else {
        format!("{}…", &text[..text.floor_char_boundary(bytes)])
    }
}

fn detail(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(bound(text, 4096)),
        _ => Some(bound(&value.to_string(), 4096)),
    }
}

#[derive(Default)]
pub struct Stream {
    partial_text: BTreeMap<u64, String>,
    partial_tools: BTreeMap<u64, (Value, String)>,
    any_text: bool,
    new_reply: bool,
    last_result: Option<String>,
    tools: BTreeSet<String>,
    session: Option<String>,
    pub success: bool,
    pub finished: bool,
    pub error: Option<String>,
}

pub(super) fn valid_session(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| {
        !id.is_empty()
            && id.len() <= 128
            && !id.starts_with('-')
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

impl Stream {
    #[cfg(test)]
    pub(super) fn line(&mut self, provider: Provider, line: &[u8]) -> Vec<Event> {
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            return vec![];
        };
        self.value(provider, &value)
    }

    pub(super) fn value(&mut self, provider: Provider, value: &Value) -> Vec<Event> {
        match provider {
            Provider::Claude => self.claude(value),
            Provider::Codex => self.codex_rpc(value),
        }
    }

    pub(super) fn input(provider: Provider, value: &Value) -> Option<Incoming> {
        match provider {
            Provider::Claude => match value["type"].as_str()? {
                "control_cancel_request" => Some(Incoming::Dismiss(RequestId::claude(&value["request_id"])?)),
                "control_request" => {
                    let id = RequestId::claude(&value["request_id"])?;
                    let request = &value["request"];
                    Some(if request["subtype"] == "can_use_tool" && request["tool_name"] == "AskUserQuestion" {
                        Question::decode(id, &request["input"])
                    } else if request["subtype"] == "can_use_tool" && request["tool_name"] == "Bash" {
                        Incoming::Reject(id, "Plastic does not approve additional Bash permissions in chat. Use Plastic MCP or run one direct `plastic` command with the absolute project path. Do not use `cd`, redirects, pipes, or shell chains.")
                    } else if request["subtype"] == "can_use_tool" && request["tool_name"] == "Read" {
                        Incoming::Reject(id, "Chat cannot read files directly. To look at an image file, such as a frame from `look --against`, call the plastic MCP `grab_frame` tool with `media` set to its path. Use plastic commands for other files.")
                    } else {
                        Incoming::Reject(id, "Plastic does not approve additional tool permissions in chat.")
                    })
                }
                _ => None,
            },
            Provider::Codex => match value["method"].as_str()? {
                "serverRequest/resolved" => Some(Incoming::Dismiss(RequestId::codex(&value["params"]["requestId"])?)),
                "item/tool/requestUserInput" => Some(Question::decode(RequestId::codex(&value["id"])?, &value["params"])),
                _ => Some(Incoming::Reject(RequestId::codex(&value["id"])?, "Plastic does not support this server request.")),
            },
        }
    }

    fn emit_text(&mut self, text: &str) -> Option<Event> {
        if text.is_empty() {
            return None;
        }
        self.any_text = true;
        Some(if std::mem::take(&mut self.new_reply) {
            Event::NewText(text.into())
        } else {
            Event::Text(text.into())
        })
    }

    fn text(&mut self, value: &Value) -> Option<Event> {
        self.emit_text(value.as_str()?)
    }

    fn session(&mut self, value: &Value) -> Option<Event> {
        let id = valid_session(value)?;
        if self.session.as_deref() == Some(id) {
            return None;
        }
        self.session = Some(id.into());
        Some(Event::Session(id.into()))
    }

    fn claude_tool(&mut self, block: &Value, input: &Value) -> Option<Event> {
        let name = block["name"].as_str()?;
        if name == "AskUserQuestion" { return None; }
        let id = block["id"].as_str();
        if id.is_some_and(|id| !self.tools.insert(id.into()))
        {
            return None;
        }
        let label = if name == "Bash" {
            command_label(input["command"].as_str().unwrap_or_default())
        } else {
            name.replace("mcp__", "").replace("__", " · ")
        };
        let input = if name == "Bash" { detail(&input["command"]) } else { detail(input) };
        Some(Event::Tool(Tool { id: id.map(str::to_owned), label: bound(&label, 256), input, result: None }))
    }

    fn claude_partial(&mut self, event: &Value) -> Option<Event> {
        let index = event["index"].as_u64().unwrap_or(0);
        let partial = match event["type"].as_str()? {
            "message_start" => {
                self.partial_text.clear();
                self.partial_tools.clear();
                return None;
            }
            "content_block_start" => {
                let block = &event["content_block"];
                if block["type"] == "tool_use" {
                    self.partial_tools
                        .insert(index, (block.clone(), String::new()));
                }
                &block["text"]
            }
            "content_block_delta" => {
                let delta = &event["delta"];
                if delta["type"] == "input_json_delta"
                    && let Some((_, args)) = self.partial_tools.get_mut(&index)
                    && let Some(chunk) = delta["partial_json"].as_str()
                    && args.len() + chunk.len() <= 16 * 1024
                {
                    args.push_str(chunk);
                }
                &delta["text"]
            }
            "content_block_stop" => {
                let (block, args) = self.partial_tools.remove(&index)?;
                let decoded = serde_json::from_str(&args).ok();
                return self.claude_tool(&block, decoded.as_ref().unwrap_or(&block["input"]));
            }
            _ => return None,
        };
        let text = partial.as_str().filter(|text| !text.is_empty())?;
        let seen = self.partial_text.entry(index).or_default();
        // A single block can span many JSONL lines. Do not accumulate its
        // contents indefinitely just to recognize the final envelope.
        const PREFIX_LIMIT: usize = 64 * 1024;
        if seen.len() < PREFIX_LIMIT {
            let remaining = PREFIX_LIMIT - seen.len();
            seen.push_str(&text[..text.floor_char_boundary(remaining.min(text.len()))]);
        }
        self.text(partial)
    }

    fn claude_final_text(&mut self, value: &Value) -> Option<Event> {
        let text = value.as_str()?;
        // Claude can emit one assistant envelope per block or one for the
        // entire message. Match the earliest pending prefix in stream order.
        let matching = self
            .partial_text
            .iter()
            .find(|(_, partial)| !partial.is_empty() && text.starts_with(partial.as_str()));
        let suffix = if let Some((&index, partial)) = matching {
            let suffix = &text[partial.len()..];
            self.partial_text.remove(&index);
            suffix
        } else {
            text
        };
        self.emit_text(suffix)
    }

    fn claude(&mut self, value: &Value) -> Vec<Event> {
        match value["type"].as_str() {
            Some("system") if value["subtype"] == "init" => {
                self.session(&value["session_id"]).into_iter().collect()
            }
            Some("stream_event") => {
                self.last_result = None;
                self.claude_partial(&value["event"]).into_iter().collect()
            }
            Some("assistant") => {
                self.last_result = None;
                let blocks = value["message"]["content"].as_array();
                if let Some(error) = value["error"].as_str() {
                    self.error = Some(
                        blocks
                            .into_iter()
                            .flatten()
                            .find_map(|block| block["text"].as_str().filter(|s| !s.is_empty()))
                            .unwrap_or(error)
                            .into(),
                    );
                    self.success = false;
                    return vec![];
                }
                let Some(blocks) = blocks else {
                    return vec![];
                };
                blocks
                    .iter()
                    .filter_map(|block| match block["type"].as_str() {
                        Some("text") => self.claude_final_text(&block["text"]),
                        Some("tool_use") => self.claude_tool(block, &block["input"]),
                        _ => None,
                    })
                    .collect()
            }
            Some("user") => value["message"]["content"].as_array().into_iter().flatten()
                .filter_map(|block| {
                    if block["type"] != "tool_result" { return None; }
                    let id = block["tool_use_id"].as_str()?;
                    let content = &block["content"];
                    let result = if let Some(parts) = content.as_array() {
                        let text = parts.iter().filter_map(|part| part["text"].as_str())
                            .collect::<Vec<_>>().join("\n");
                        bound(&text, 4096)
                    } else if let Some(detail) = detail(content) { detail }
                    else { return Some(Event::ToolFinished { id: id.into() }); };
                    let status = if block["is_error"] == true { "Error" } else { "Result" };
                    Some(Event::ToolResult { id: id.into(), result: format!("{status}: {result}") })
                }).collect(),
            Some("tool_progress") => value["tool_use_id"].as_str().into_iter()
                .map(|id| Event::ToolProgress { id: id.into(), progress: super::activity::progress(value) })
                .collect(),
            Some("result") => {
                self.finished = true;
                self.partial_text.clear();
                self.partial_tools.clear();
                let mut events: Vec<_> = self.session(&value["session_id"]).into_iter().collect();
                if value["is_error"] == true
                    || value["subtype"].as_str().is_some_and(|s| s != "success")
                {
                    let detail = value["errors"]
                        .as_array()
                        .and_then(|errors| errors.iter().find_map(Value::as_str));
                    self.error = detail
                        .or_else(|| value["result"].as_str())
                        .map(str::to_owned)
                        .or_else(|| self.error.take())
                        .or_else(|| value["subtype"].as_str().map(str::to_owned));
                    self.success = false;
                    self.any_text = false;
                    self.new_reply = true;
                    self.last_result = None;
                    return events;
                }
                self.success = true;
                self.error = None;
                let result_text = value["result"].as_str().filter(|s| !s.is_empty());
                if !self.any_text
                    && result_text.is_some_and(|text| self.last_result.as_deref() != Some(text))
                {
                    events.extend(self.text(&value["result"]));
                }
                self.last_result = result_text.map(str::to_owned);
                self.any_text = false;
                self.new_reply = true;
                events
            }
            _ => vec![],
        }
    }

    fn codex_rpc(&mut self, value: &Value) -> Vec<Event> {
        let params = &value["params"];
        match value["method"].as_str() {
            Some("item/agentMessage/delta") => {
                match (params["itemId"].as_str(), params["delta"].as_str()) {
                    (Some(id), Some(text)) if !text.is_empty() => vec![Event::CodexDelta { id: id.into(), text: text.into() }],
                    _ => vec![],
                }
            }
            Some("item/started" | "item/completed") => {
                self.codex_item(&params["item"], value["method"] == "item/completed")
            }
            Some("item/mcpToolCall/progress") => params["itemId"].as_str().into_iter()
                .map(|id| Event::ToolProgress { id: id.into(), progress: super::activity::progress(params) })
                .collect(),
            Some("turn/completed") => {
                self.finished = true;
                let turn = &params["turn"];
                self.success = turn["status"] == "completed";
                if !self.success {
                    self.error = Some(turn["error"]["message"].as_str().map_or_else(
                        || format!("Codex turn {}", turn["status"].as_str().unwrap_or("failed")), str::to_owned,
                    ));
                }
                vec![]
            }
            _ => vec![],
        }
    }

    fn codex_item(&mut self, item: &Value, completed: bool) -> Vec<Event> {
        let Some(id) = item["id"].as_str() else { return vec![] };
        let (label, input, result) = match item["type"].as_str() {
            Some("agentMessage") => {
                return item["text"].as_str().filter(|text| !text.is_empty())
                    .map(|text| Event::CodexText { id: id.into(), text: text.into() }).into_iter().collect();
            }
            Some("commandExecution") => (
                command_label(item["command"].as_str().unwrap_or_default()), detail(&item["command"]),
                completed.then(|| {
                    let code = item["exitCode"].as_i64()?;
                    let output = detail(&item["aggregatedOutput"]).unwrap_or_default();
                    Some(format!("Exit {code}: {output}"))
                }).flatten(),
            ),
            Some("mcpToolCall") => (
                format!("{} · {}", item["server"].as_str().unwrap_or("MCP"), item["tool"].as_str().unwrap_or("tool")),
                detail(&item["arguments"]),
                completed.then(|| detail(&item["result"]).or_else(|| detail(&item["error"]))).flatten(),
            ),
            Some("fileChange") => ("File change".into(), None, None),
            Some("webSearch") => ("Web search".into(), None, None),
            Some("plan") => ("Plan updated".into(), None, None),
            _ => return vec![],
        };
        let mut events = Vec::new();
        if self.tools.insert(id.into()) {
            events.push(Event::Tool(Tool { id: Some(id.into()), label: bound(&label, 256), input, result: None }));
        }
        if let Some(result) = result { events.push(Event::ToolResult { id: id.into(), result }); }
        else if completed { events.push(Event::ToolFinished { id: id.into() }); }
        events
    }
}

fn command_label(command: &str) -> String {
    let mut words = command
        .split_whitespace()
        .map(|word| word.trim_matches(['\'', '"', ';']));
    while let Some(word) = words.next() {
        if word == "plastic" || word.ends_with("/plastic") {
            let is_command = |s: &&str| {
                !s.is_empty()
                    && s.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                    && !s.starts_with('-')
            };
            let Some(subcommand) = words.next().filter(is_command) else {
                return "plastic".into();
            };
            if matches!(subcommand, "source" | "app" | "audio" | "media" | "code")
                && let Some(action) = words.next().filter(is_command)
            {
                return format!("plastic {subcommand} {action}");
            }
            return format!("plastic {subcommand}");
        }
    }
    "Shell command".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bf9_bash_approval_requests_stay_denied_and_explain_the_direct_form() {
        // These are protocol fixtures. The provider owns the direct-command
        // allowlist; a request that reaches Plastic never gets extra Bash permission.
        for command in [
            "plastic docs",
            "plastic source print '/scratch/edit project.plastic' --tsx",
            "cd '/scratch/edit project.plastic' && plastic source print . --tsx",
            "plastic source print '/scratch/edit project.plastic' --tsx > /scratch/source.tsx",
            "plastic docs && plastic docs source",
            "plastic docs ; plastic docs source",
            "plastic docs | plastic --help",
            "plastic docs | /usr/bin/true",
            "plastic docs ; /usr/bin/true",
            "plastic docs || /usr/bin/true",
            "plastic docs\n/usr/bin/true",
            "plastic docs & /usr/bin/true",
            "plastic docs 2>&1",
            "plastic docs \"$(/usr/bin/true)\"",
            "plastic docs `/usr/bin/true`",
            "/usr/bin/env plastic docs",
        ] {
            let request = serde_json::json!({
                "type": "control_request", "request_id": "bf9-permission",
                "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": command } }
            });
            let Some(Incoming::Reject(id, message)) = Stream::input(Provider::Claude, &request) else {
                panic!("extra permission from {command:?}");
            };
            let reply = id.reject(message);
            assert_eq!(reply["response"]["request_id"], "bf9-permission");
            assert_eq!(reply["response"]["response"]["behavior"], "deny");
            assert!(message.contains("one direct `plastic` command with the absolute project path"), "{message}");
            assert!(message.contains("Do not use `cd`, redirects, pipes, or shell chains."), "{message}");
        }
    }

    #[test]
    fn a_refused_read_points_to_grab_frame() {
        let request = serde_json::json!({
            "type": "control_request", "request_id": "read-1",
            "request": { "subtype": "can_use_tool", "tool_name": "Read", "input": { "file_path": "/tmp/frame.png" } }
        });
        let Some(Incoming::Reject(_, message)) = Stream::input(Provider::Claude, &request) else { panic!("Read was not refused") };
        assert!(message.contains("`grab_frame`"), "{message}");
    }

    fn record(provider: Provider, lines: &str) -> (Stream, Vec<Event>) {
        let mut stream = Stream::default();
        let events = lines
            .lines()
            .flat_map(|line| stream.line(provider, line.as_bytes()))
            .collect();
        (stream, events)
    }

    #[test]
    fn claude_recording_shows_a_tool_and_streams_text_without_repeating_the_final_message() {
        let (stream, events) = record(
            Provider::Claude,
            include_str!("../../tests/chat/claude.jsonl"),
        );
        assert_eq!(
            events,
            [
                Event::Session("10000000-0000-4000-8000-000000000001".into()),
                Event::Tool(Tool {
                    id: Some("toolu_fixture".into()),
                    label: "Shell command".into(),
                    input: Some("/usr/bin/printf sample".into()),
                    result: None,
                }),
                Event::Text("sample".into())
            ]
        );
        assert!(stream.success);
    }

    #[test]
    fn f2_codex_app_server_keeps_tool_details_and_finishes() {
        let (stream, events) = record(
            Provider::Codex,
            r#"
{"method":"item/started","params":{"item":{"id":"item_4","type":"commandExecution","command":"/bin/zsh -lc '/usr/bin/printf sample'","aggregatedOutput":null,"exitCode":null,"status":"inProgress"}}}
{"method":"item/completed","params":{"item":{"id":"item_4","type":"commandExecution","command":"/bin/zsh -lc '/usr/bin/printf sample'","aggregatedOutput":"sample","exitCode":0,"status":"completed"}}}
{"method":"item/completed","params":{"item":{"id":"item_5","type":"agentMessage","text":"sample"}}}
{"method":"turn/completed","params":{"turn":{"id":"turn","status":"completed"}}}
"#,
        );
        assert_eq!(
            events,
            [
                Event::Tool(Tool {
                    id: Some("item_4".into()),
                    label: "Shell command".into(),
                    input: Some("/bin/zsh -lc '/usr/bin/printf sample'".into()),
                    result: None,
                }),
                Event::ToolResult { id: "item_4".into(), result: "Exit 0: sample".into() },
                Event::CodexText {
                    id: "item_5".into(),
                    text: "sample".into()
                }
            ]
        );
        assert!(stream.success);
    }

    #[test]
    fn failure_events_keep_actionable_errors_and_ignore_unknown_events() {
        let (stream, events) = record(
            Provider::Codex,
            "not json\n{\"method\":\"future/event\"}\n{\"method\":\"turn/completed\",\"params\":{\"turn\":{\"status\":\"failed\",\"error\":{\"message\":\"Log in first\"}}}}",
        );
        assert!(!stream.success);
        assert_eq!(stream.error.as_deref(), Some("Log in first"));
        assert!(events.is_empty());

        let (stream, _) = record(
            Provider::Claude,
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Not logged in"]}"#,
        );
        assert!(!stream.success);
        assert_eq!(stream.error.as_deref(), Some("Not logged in"));
    }

    #[test]
    fn claude_keeps_block_order_and_fills_in_text_missing_from_deltas() {
        let (_, events) = record(
            Provider::Claude,
            r#"
{"type":"stream_event","event":{"type":"message_start"}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Before"}}}
{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"edit","name":"Bash","input":{}}}}
{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"plastic edit .\"}"}}}
{"type":"stream_event","event":{"type":"content_block_stop","index":1}}
{"type":"stream_event","event":{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Af"}}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Before"},{"type":"tool_use","id":"edit","name":"Bash","input":{"command":"plastic edit ."}},{"type":"text","text":"After"},{"type":"text","text":" (no deltas)"}]}}
{"type":"result","session_id":"result-only","subtype":"success"}
"#,
        );
        assert_eq!(
            events,
            [
                Event::Text("Before".into()),
                Event::Tool(Tool {
                    id: Some("edit".into()),
                    label: "plastic edit".into(),
                    input: Some("plastic edit .".into()),
                    result: None,
                }),
                Event::Text("Af".into()),
                Event::Text("ter".into()),
                Event::Text(" (no deltas)".into()),
                Event::Session("result-only".into()),
            ]
        );
    }

    #[test]
    fn codex_shows_search_and_plan_but_not_reasoning() {
        // Codex chat runs on the app-server protocol (#151); the session id comes from the
        // thread/start response in process.rs, not from the event stream.
        let (_, events) = record(
            Provider::Codex,
            r#"
{"method":"item/completed","params":{"item":{"id":"plan","type":"plan","text":"1. Cut"}}}
{"method":"item/completed","params":{"item":{"id":"hidden","type":"reasoning","text":"private reasoning"}}}
{"method":"item/completed","params":{"item":{"id":"search","type":"webSearch","query":"example"}}}
"#,
        );
        assert_eq!(
            events,
            [
                // Completed items also end their progress timer.
                Event::Tool(Tool { id: Some("plan".into()), .."Plan updated".into() }),
                Event::ToolFinished { id: "plan".into() },
                Event::Tool(Tool { id: Some("search".into()), .."Web search".into() }),
                Event::ToolFinished { id: "search".into() },
            ]
        );
    }

    #[test]
    fn claude_multi_phase_turn_starts_new_reply_without_duplicating_text() {
        let (stream, events) = record(
            Provider::Claude,
            r#"
{"type":"system","subtype":"init","session_id":"bg-session"}
{"type":"stream_event","event":{"type":"message_start"}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Waiting "}}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"on agent."}}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Waiting on agent."}]}}
{"type":"result","subtype":"success","session_id":"bg-session","result":"Waiting on agent."}
{"type":"stream_event","event":{"type":"message_start"}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Exported "}}}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"reel."}}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Exported reel."}]}}
{"type":"result","subtype":"success","session_id":"bg-session","result":"Exported reel."}
{"type":"result","subtype":"success","session_id":"bg-session","result":"Exported reel."}
"#,
        );
        assert_eq!(
            events,
            [
                Event::Session("bg-session".into()),
                Event::Text("Waiting ".into()),
                Event::Text("on agent.".into()),
                Event::NewText("Exported ".into()),
                Event::Text("reel.".into()),
            ]
        );
        assert!(stream.success);
        assert_eq!(stream.error, None);
    }

    #[test]
    fn claude_post_wakeup_result_only_reply_emits_new_text() {
        let (stream, events) = record(
            Provider::Claude,
            r#"
{"type":"assistant","message":{"content":[{"type":"text","text":"Waiting on agent."}]}}
{"type":"result","subtype":"success","result":"Waiting on agent."}
{"type":"result","subtype":"success","result":"Background finished."}
"#,
        );
        assert_eq!(
            events,
            [
                Event::Text("Waiting on agent.".into()),
                Event::NewText("Background finished.".into()),
            ]
        );
        assert!(stream.success);
        assert_eq!(stream.error, None);
    }

    #[test]
    fn claude_post_wakeup_assistant_error_clears_success_and_records_error() {
        let (stream, events) = record(
            Provider::Claude,
            r#"
{"type":"assistant","message":{"content":[{"type":"text","text":"Waiting on agent."}]}}
{"type":"result","subtype":"success","result":"Waiting on agent."}
{"type":"assistant","error":"rate_limit","message":{"content":[{"type":"text","text":"Rate limit reached"}]}}
"#,
        );
        assert_eq!(events, [Event::Text("Waiting on agent.".into())]);
        assert!(!stream.success);
        assert_eq!(stream.error.as_deref(), Some("Rate limit reached"));
    }

    #[test]
    fn claude_recovery_result_clears_stale_error_and_partials() {
        let (stream, events) = record(
            Provider::Claude,
            r#"
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Draft"}}}
{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["Temporary failure"]}
{"type":"assistant","message":{"content":[{"type":"text","text":"Draft recovered."}]}}
{"type":"result","subtype":"success","result":"Draft recovered."}
"#,
        );
        assert_eq!(
            events,
            [
                Event::Text("Draft".into()),
                Event::NewText("Draft recovered.".into()),
            ]
        );
        assert!(stream.success);
        assert_eq!(stream.error, None);
    }
}
