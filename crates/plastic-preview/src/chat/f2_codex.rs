use super::{models::Choice, stream::valid_session};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const INITIALIZE: i64 = 1;
const ACCOUNT: i64 = 2;
const THREAD: i64 = 3;
const TURN: i64 = 4;

pub(super) struct Protocol {
    expected: Option<i64>,
    session: Option<String>,
    thread: Option<String>,
    turn: Option<String>,
    choice: Choice,
    user: String,
}

pub(super) enum Step {
    Ignore,
    Write(Value),
    Initialized(Value),
    StartTurn { thread: String, message: Value },
    SignInRequired,
}

impl Protocol {
    pub fn new(session: Option<String>, choice: Choice, user: String) -> Self {
        Self {
            expected: Some(INITIALIZE),
            session,
            thread: None,
            turn: None,
            choice,
            user,
        }
    }

    pub fn initialize() -> Value {
        // Opt out of automatic browser authorization. Repair is an explicit user action.
        request(
            INITIALIZE,
            "initialize",
            json!({
                "clientInfo":{"name":"plastic", "title":"Plastic", "version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":true, "explicitGatewayOauth":true}
            }),
        )
    }

    pub fn response(&mut self, value: &Value) -> Result<Step> {
        if value.get("method").is_some()
            || self.expected.is_none()
            || value["id"].as_i64() != self.expected
        {
            return Ok(Step::Ignore);
        }
        let id = self.expected.take().expect("matched request ID");
        if let Some(error) = value["error"]["message"].as_str() {
            anyhow::bail!("{}", error.chars().take(900).collect::<String>());
        }
        let result = value
            .get("result")
            .filter(|result| result.is_object())
            .context("Codex returned an invalid response")?;
        match id {
            INITIALIZE => {
                self.expected = Some(ACCOUNT);
                Ok(Step::Initialized(request(
                    ACCOUNT,
                    "account/read",
                    json!({"refreshToken":false}),
                )))
            }
            ACCOUNT => {
                if result["requiresOpenaiAuth"] == true && result["account"].is_null() {
                    return Ok(Step::SignInRequired);
                }
                let mut params = json!({"approvalPolicy":"never", "sandbox":"workspace-write"});
                if let Some(model) = &self.choice.model {
                    params["model"] = json!(model);
                }
                let method = if let Some(session) = &self.session {
                    params["threadId"] = json!(session);
                    params["excludeTurns"] = json!(true);
                    "thread/resume"
                } else {
                    "thread/start"
                };
                self.expected = Some(THREAD);
                Ok(Step::Write(request(THREAD, method, params)))
            }
            THREAD => {
                let thread = valid_session(&result["thread"]["id"])
                    .context("Codex returned an invalid thread ID")?;
                ensure!(
                    self.session
                        .as_deref()
                        .is_none_or(|session| session == thread),
                    "Codex resumed a different thread"
                );
                self.thread = Some(thread.into());
                self.expected = Some(TURN);
                let user = std::mem::take(&mut self.user);
                let mut params = json!({"threadId":thread, "input":[{"type":"text","text":user,"text_elements":[]}]});
                if let Some(effort) = &self.choice.effort {
                    params["effort"] = json!(effort);
                }
                Ok(Step::StartTurn {
                    thread: thread.into(),
                    message: request(TURN, "turn/start", params),
                })
            }
            TURN => {
                let turn = valid_session(&result["turn"]["id"])
                    .context("Codex returned an invalid turn ID")?;
                ensure!(
                    self.turn.as_deref().is_none_or(|early| early == turn),
                    "Codex acknowledged a different turn"
                );
                self.turn = Some(turn.into());
                Ok(Step::Ignore)
            }
            _ => unreachable!("only the four startup requests use a response"),
        }
    }

    pub fn belongs(&mut self, value: &Value) -> bool {
        let params = &value["params"];
        let Some(thread) = self.thread.as_deref() else {
            return false;
        };
        if params["threadId"].as_str() != Some(thread) {
            return false;
        }
        let method = value["method"].as_str();
        let turn = if matches!(method, Some("turn/started" | "turn/completed")) {
            &params["turn"]["id"]
        } else {
            &params["turnId"]
        };
        if method == Some("turn/started") && self.expected == Some(TURN) && self.turn.is_none() {
            self.turn = valid_session(turn).map(str::to_owned);
        }
        // A resolution is tied to a thread and request, but carries no turn ID.
        method == Some("serverRequest/resolved")
            || self
                .turn
                .as_deref()
                .is_some_and(|id| turn.as_str() == Some(id))
    }
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({"id":id, "method":method, "params":params})
}
