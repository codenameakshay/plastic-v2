use std::{collections::BTreeMap, time::Instant};

use serde_json::{Value, json};

use super::stream::Event;

#[derive(Default)]
pub(super) struct Activity {
    provider: BTreeMap<String, Running>,
    mcp: BTreeMap<String, Running>,
}

struct Running {
    name: String,
    since: Instant,
    progress: Value,
}

impl Running {
    fn new(name: String) -> Self {
        Self { name, since: Instant::now(), progress: Value::Null }
    }

    fn report(&self, progress: &Value) -> Value {
        json!({"name": self.name, "elapsed_seconds": self.since.elapsed().as_secs(), "progress": progress})
    }
}

impl Activity {
    pub(super) fn observe(&mut self, event: &Event) {
        match event {
            Event::Tool(super::stream::Tool { id: Some(id), label, .. }) => {
                self.provider.insert(id.clone(), Running::new(label.clone()));
            }
            Event::ToolResult { id, .. } | Event::ToolFinished { id } => {
                let Some(done) = self.provider.remove(id) else { return };
                // An MCP call ends before the agent gets its result. Its "end" datagram can be
                // dropped, so keep at most one MCP entry per provider call of that name still running.
                // ponytail: drops the oldest; a "start" polled after the result can still linger.
                let running = self.provider.values().filter(|tool| tool.name == done.name).count();
                let mut stale: Vec<_> = self.mcp.iter().filter(|(_, tool)| tool.name == done.name)
                    .map(|(id, tool)| (tool.since, id.clone())).collect();
                stale.sort();
                for (_, id) in stale.iter().take(stale.len().saturating_sub(running)) {
                    self.mcp.remove(id);
                }
            }
            Event::ToolProgress { id, progress } if !progress.is_null() => {
                if let Some(tool) = self.provider.get_mut(id) {
                    tool.progress = progress.clone();
                }
            }
            _ => {}
        }
    }

    pub(super) fn mcp(&mut self, value: &Value) {
        let Some(id) = value["id"].as_str().filter(|id| id.len() <= 64) else { return };
        match value["event"].as_str() {
            Some("start") if self.mcp.len() < 64 => {
                if let Some(name) = value["name"].as_str().filter(|name| name.len() <= 128) {
                    self.mcp.insert(id.into(), Running::new(format!("plastic · {name}")));
                }
            }
            Some("progress") => {
                if let Some(tool) = self.mcp.get_mut(id) {
                    tool.progress = progress(&value["params"]);
                }
            }
            Some("end") => { self.mcp.remove(id); }
            _ => {}
        }
    }

    pub(super) fn report(&self) -> Vec<Value> {
        let paired = |name: &str| {
            let mut mcp = self.mcp.values().filter(|tool| tool.name == name);
            let one = mcp.next()?;
            (mcp.next().is_none() && self.provider.values().filter(|tool| tool.name == name).count() == 1)
                .then_some(one)
        };
        self.provider.values().map(|tool| {
            let progress = paired(&tool.name).map_or(&tool.progress, |mcp| {
                if mcp.progress.is_null() { &tool.progress } else { &mcp.progress }
            });
            tool.report(progress)
        }).chain(self.mcp.values().filter(|tool| paired(&tool.name).is_none())
            .map(|tool| tool.report(&tool.progress))).collect()
    }
}

pub(super) fn progress(params: &Value) -> Value {
    let message = params["message"].as_str().filter(|text| !text.trim().is_empty())
        .map(|text| &text[..text.floor_char_boundary(text.len().min(512))]);
    let current = params["progress"].as_f64().filter(|n| *n >= 0.);
    let total = params["total"].as_f64().filter(|n| *n > 0.);
    if message.is_none() && current.is_none() { return Value::Null; }
    json!({"message": message, "progress": current, "total": total})
}

pub(super) fn label(tool: &Value) -> String {
    let seconds = tool["elapsed_seconds"].as_u64().unwrap_or_default();
    let name = tool["name"].as_str().unwrap_or("Tool");
    let progress = &tool["progress"];
    let suffix = if let Some(message) = progress["message"].as_str() {
        format!(" · {message}")
    } else if let (Some(at), Some(total)) = (progress["progress"].as_f64(), progress["total"].as_f64()) {
        format!(" · {at}/{total}")
    } else {
        String::new()
    };
    format!("{name} · {}:{:02}{suffix}", seconds / 60, seconds % 60)
}

#[cfg(test)]
#[test]
fn a_finished_call_clears_mcp_entries_whose_end_was_lost() {
    use super::stream::Tool;
    let tool = |id: &str| Event::Tool(Tool { id: Some(id.into()), label: "plastic · filmstrip".into(), input: None, result: None });
    let mut activity = Activity::default();
    activity.observe(&tool("a"));
    activity.observe(&tool("b"));
    for id in ["9:0", "9:1"] {
        activity.mcp(&json!({"id": id, "event": "start", "name": "filmstrip"}));
    }
    activity.observe(&Event::ToolResult { id: "a".into(), result: "Result: ok".into() });
    assert_eq!(activity.report().len(), 1, "b and one MCP call are still running");
    activity.observe(&Event::ToolFinished { id: "b".into() });
    assert_eq!(activity.report(), Vec::<Value>::new());
}
