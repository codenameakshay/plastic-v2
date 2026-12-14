use std::{collections::{BTreeMap, VecDeque}, time::Instant};

use serde_json::{Value, json};

use super::stream::Event;

const ENDED_LIMIT: usize = 128;

#[derive(Default)]
pub(super) struct Activity {
    provider: BTreeMap<String, Running>,
    mcp: BTreeMap<String, Running>,
    ended: VecDeque<String>,
    next_order: u64,
}

struct Running {
    name: String,
    since: Instant,
    order: u64,
    progress: Value,
}

impl Running {
    fn new(name: String, order: u64) -> Self {
        Self { name, since: Instant::now(), order, progress: Value::Null }
    }

    fn report(&self, progress: &Value) -> Value {
        json!({"name": self.name, "elapsed_seconds": self.since.elapsed().as_secs(), "progress": progress})
    }
}

fn mcp_pid_seq(id: &str) -> Option<(&str, u64)> {
    let (pid, seq) = id.rsplit_once(':')?;
    if pid.is_empty() {
        return None;
    }
    Some((pid, seq.parse().ok()?))
}

impl Activity {
    fn next_order(&mut self) -> u64 {
        let order = self.next_order;
        self.next_order += 1;
        order
    }

    fn record_ended(&mut self, id: &str) {
        if self.ended.iter().any(|ended| ended == id) {
            return;
        }
        if self.ended.len() >= ENDED_LIMIT {
            self.ended.pop_front();
        }
        self.ended.push_back(id.into());
    }

    pub(super) fn observe(&mut self, event: &Event) {
        match event {
            Event::Tool(super::stream::Tool { id: Some(id), label, .. }) => {
                let order = self.next_order();
                self.provider.insert(id.clone(), Running::new(label.clone(), order));
            }
            Event::ToolResult { id, .. } | Event::ToolFinished { id } => {
                let Some(done) = self.provider.remove(id) else { return };
                // An MCP call ends before the agent gets its result. Its "end" datagram can be
                // dropped, so keep at most one MCP entry per provider call of that name still running.
                let running = self.provider.values().filter(|tool| tool.name == done.name).count();
                let mut stale: Vec<_> = self.mcp.iter().filter(|(_, tool)| tool.name == done.name)
                    .map(|(id, tool)| (tool.order, id.clone())).collect();
                stale.sort_by_key(|(order, _)| *order);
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
            Some("start") => {
                if self.ended.iter().any(|ended| ended == id) {
                    return;
                }
                let Some(name) = value["name"].as_str().filter(|name| name.len() <= 128) else {
                    return;
                };
                if let Some((pid, seq)) = mcp_pid_seq(id) {
                    self.mcp.retain(|existing, _| {
                        !mcp_pid_seq(existing)
                            .is_some_and(|(other_pid, other_seq)| other_pid == pid && other_seq < seq)
                    });
                }
                if self.mcp.len() < 64 || self.mcp.contains_key(id) {
                    let order = self.next_order();
                    self.mcp.insert(id.into(), Running::new(format!("plastic · {name}"), order));
                }
            }
            Some("progress") => {
                if let Some(tool) = self.mcp.get_mut(id) {
                    tool.progress = progress(&value["params"]);
                }
            }
            Some("end") => {
                self.mcp.remove(id);
                self.record_ended(id);
            }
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
mod tests {
    use super::super::stream::Tool;
    use super::*;

    fn tool(id: &str) -> Event {
        Event::Tool(Tool {
            id: Some(id.into()),
            label: "plastic · filmstrip".into(),
            input: None,
            result: None,
        })
    }

    #[test]
    fn a_finished_call_clears_mcp_entries_whose_end_was_lost() {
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

    #[test]
    fn stale_trimming_uses_insertion_order_not_lexicographic_id() {
        let mut activity = Activity::default();
        activity.observe(&tool("a"));
        activity.observe(&tool("b"));
        activity.mcp(&json!({"id": "9:2", "event": "start", "name": "filmstrip"}));
        activity.mcp(&json!({"id": "9:2", "event": "progress", "params": {"message": "old"}}));
        activity.mcp(&json!({"id": "9:10", "event": "start", "name": "filmstrip"}));
        activity.mcp(&json!({"id": "9:10", "event": "progress", "params": {"message": "new"}}));
        activity.observe(&Event::ToolResult { id: "a".into(), result: "Result: ok".into() });
        let report = activity.report();
        assert_eq!(report.len(), 1);
        assert_eq!(report[0]["progress"]["message"], "new");

        let mut tied = Activity::default();
        tied.observe(&tool("a"));
        tied.observe(&tool("b"));
        tied.mcp(&json!({"id": "9:2", "event": "start", "name": "filmstrip"}));
        tied.mcp(&json!({"id": "9:2", "event": "progress", "params": {"message": "first"}}));
        tied.mcp(&json!({"id": "10:0", "event": "start", "name": "filmstrip"}));
        tied.mcp(&json!({"id": "10:0", "event": "progress", "params": {"message": "second"}}));
        let same_time = Instant::now();
        for entry in tied.mcp.values_mut() {
            entry.since = same_time;
        }
        tied.observe(&Event::ToolResult { id: "a".into(), result: "Result: ok".into() });
        let report = tied.report();
        assert_eq!(report.len(), 1);
        assert!(tied.mcp.contains_key("10:0"));
        assert!(!tied.mcp.contains_key("9:2"));
        assert_eq!(report[0]["progress"]["message"], "second");
    }

    #[test]
    fn out_of_order_end_before_start_does_not_leak() {
        let mut activity = Activity::default();
        activity.mcp(&json!({"id": "9:4", "event": "end"}));
        activity.mcp(&json!({"id": "9:4", "event": "start", "name": "filmstrip"}));
        assert_eq!(activity.report(), Vec::<Value>::new());

        for seq in 0..=ENDED_LIMIT {
            activity.mcp(&json!({"id": format!("9:{seq}"), "event": "end"}));
            activity.mcp(&json!({"id": format!("9:{seq}"), "event": "end"}));
        }
        assert_eq!(activity.ended.len(), ENDED_LIMIT);
    }

    #[test]
    fn newer_same_pid_mcp_start_evicts_older_call_whose_end_was_dropped() {
        let mut activity = Activity::default();
        activity.observe(&tool("a"));
        activity.observe(&tool("b"));
        activity.mcp(&json!({"id": "9:0", "event": "start", "name": "filmstrip"}));
        activity.mcp(&json!({"id": "9:0", "event": "progress", "params": {"message": "first"}}));
        activity.observe(&Event::ToolResult { id: "a".into(), result: "Result: ok".into() });
        activity.mcp(&json!({"id": "9:1", "event": "start", "name": "filmstrip"}));
        activity.mcp(&json!({"id": "9:1", "event": "progress", "params": {"message": "second"}}));

        let report = activity.report();
        assert_eq!(report.len(), 1);
        assert_eq!(report[0]["name"], "plastic · filmstrip");
        assert_eq!(report[0]["progress"]["message"], "second");
        assert!(!activity.mcp.contains_key("9:0"));
        assert!(activity.mcp.contains_key("9:1"));
    }
}
