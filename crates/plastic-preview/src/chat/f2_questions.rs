use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum RequestId {
    Claude(String),
    CodexText(String),
    CodexNumber(i64),
}

impl RequestId {
    pub fn claude(value: &Value) -> Option<Self> {
        Some(Self::Claude(text(value, 256)?.into()))
    }

    pub fn codex(value: &Value) -> Option<Self> {
        if let Some(id) = value.as_i64() {
            return Some(Self::CodexNumber(id));
        }
        Some(Self::CodexText(text(value, 256)?.into()))
    }

    pub fn token(&self) -> String {
        match self {
            Self::Claude(id) => format!("claude:{id}"),
            Self::CodexText(id) => format!("codex:text:{id}"),
            Self::CodexNumber(id) => format!("codex:num:{id}"),
        }
    }

    pub fn reject(&self, message: &str) -> Value {
        match self {
            Self::Claude(id) => claude(id, json!({"behavior":"deny", "message":message})),
            Self::CodexText(_) | Self::CodexNumber(_) => {
                json!({"id":self.rpc_id(), "error":{"code":-32602, "message":message}})
            }
        }
    }

    fn rpc_id(&self) -> Value {
        match self {
            Self::CodexText(id) | Self::Claude(id) => json!(id),
            Self::CodexNumber(id) => json!(id),
        }
    }
}

fn claude(id: &str, response: Value) -> Value {
    json!({"type":"control_response", "response":{
        "subtype":"success", "request_id":id, "response":response
    }})
}

pub(crate) enum Incoming {
    Ask(Question),
    Dismiss(RequestId),
    Reject(RequestId, &'static str),
}

#[derive(Debug, PartialEq)]
pub(crate) struct Question {
    pub id: RequestId,
    pub prompts: Vec<Prompt>,
    claude_input: Option<Value>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Prompt {
    key: String,
    pub header: String,
    pub question: String,
    pub options: Vec<OptionLabel>,
    pub multiple: bool,
    pub other: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct OptionLabel {
    pub label: String,
    pub description: String,
}

#[derive(Default)]
pub(crate) struct Answer {
    pub options: BTreeSet<usize>,
    pub text: Option<String>,
}

fn text(value: &Value, limit: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= limit)
}

impl Question {
    pub fn decode(id: RequestId, input: &Value) -> Incoming {
        let claude = matches!(id, RequestId::Claude(_));
        let rejected = "Plastic cannot display this question.";
        let Some(fields) = input["questions"]
            .as_array()
            .filter(|fields| (1..=8).contains(&fields.len()))
        else {
            return Incoming::Reject(id, rejected);
        };
        let mut keys = BTreeSet::new();
        let mut prompts = Vec::with_capacity(fields.len());
        for field in fields {
            if !claude && field["isSecret"] == true {
                return Incoming::Reject(id, "Plastic does not collect secrets in chat.");
            }
            let Some(mut prompt) = Prompt::decode(claude, field) else {
                return Incoming::Reject(id, rejected);
            };
            if !keys.insert(prompt.key.clone()) {
                return Incoming::Reject(id, rejected);
            }
            if prompt.header == prompt.question {
                prompt.header.clear();
            }
            prompts.push(prompt);
        }
        let claude_input = claude.then(|| input.clone());
        Incoming::Ask(Self {
            id,
            prompts,
            claude_input,
        })
    }

    /// The question as app chat status reports it to CLI and MCP clients.
    pub fn report(&self) -> Value {
        json!({
            "id": self.id.token(),
            "questions": self.prompts.iter().map(|prompt| json!({
                "header": prompt.header, "question": prompt.question, "multiSelect": prompt.multiple,
                "isOther": prompt.other,
                "options": prompt.options.iter().map(|option| json!({
                    "label": option.label, "description": option.description,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }

    /// Answers typed outside the panel, one text per prompt. A text that
    /// matches an option label (ignoring case) selects that option; any other
    /// text is the free-text "Other" answer.
    pub fn text_answers(&self, texts: &[String]) -> anyhow::Result<Vec<Answer>> {
        let unit = if self.prompts.len() == 1 { "part" } else { "parts" };
        anyhow::ensure!(
            texts.len() == self.prompts.len(),
            "This question has {} {unit}. Give one answer per part, in order.",
            self.prompts.len(),
        );
        self.prompts.iter().zip(texts).map(|(prompt, text)| {
            let wanted = text.trim().to_lowercase();
            if let Some(index) = prompt.options.iter().position(|option| option.label.trim().to_lowercase() == wanted) {
                return Ok(Answer { options: BTreeSet::from([index]), text: None });
            }
            anyhow::ensure!(prompt.other, "Choose one of: {}.",
                prompt.options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>().join(", "));
            Ok(Answer { options: BTreeSet::new(), text: Some(text.clone()) })
        }).collect()
    }

    pub fn reply(&self, answers: &[Answer]) -> anyhow::Result<Value> {
        anyhow::ensure!(
            answers.len() == self.prompts.len(),
            "Answer every question before sending."
        );
        let values: BTreeMap<_, _> = self
            .prompts
            .iter()
            .zip(answers)
            .map(|(prompt, answer)| Ok((prompt.key.as_str(), prompt.validate(answer)?)))
            .collect::<anyhow::Result<_>>()?;
        match &self.id {
            RequestId::Claude(id) => {
                let answers: BTreeMap<_, _> = values
                    .into_iter()
                    .map(|(key, values)| (key, values.join(", ")))
                    .collect();
                let mut updated = self
                    .claude_input
                    .clone()
                    .expect("Claude question has tool input");
                updated["answers"] = json!(answers);
                Ok(claude(
                    id,
                    json!({"behavior":"allow", "updatedInput":updated}),
                ))
            }
            RequestId::CodexText(_) | RequestId::CodexNumber(_) => {
                let answers: BTreeMap<_, _> = values
                    .into_iter()
                    .map(|(key, values)| (key, json!({"answers":values})))
                    .collect();
                Ok(json!({"id":self.id.rpc_id(), "result":{"answers":answers}}))
            }
        }
    }
}

impl Prompt {
    fn decode(claude: bool, field: &Value) -> Option<Self> {
        let question = text(&field["question"], 4096)?;
        let key = if claude {
            question
        } else {
            text(&field["id"], 256)?
        };
        let mut options = Vec::new();
        let mut labels = BTreeSet::new();
        if !field["options"].is_null() {
            let choices = field["options"].as_array()?;
            if choices.len() > 12 {
                return None;
            }
            for option in choices {
                let label = text(&option["label"], 512)?;
                if !labels.insert(label) {
                    return None;
                }
                options.push(OptionLabel {
                    label: label.into(),
                    description: text(&option["description"], 4096)
                        .unwrap_or_default()
                        .into(),
                });
            }
        }
        let other = claude || field["isOther"] == true || options.is_empty();
        Some(Self {
            key: key.into(),
            question: question.into(),
            header: text(&field["header"], 512).unwrap_or_default().into(),
            options,
            multiple: claude && field["multiSelect"] == true,
            other,
        })
    }

    fn validate<'a>(&'a self, answer: &'a Answer) -> anyhow::Result<Vec<&'a str>> {
        if let Some(text) = &answer.text {
            anyhow::ensure!(
                self.other && answer.options.is_empty(),
                "Choose an option or enter a custom answer."
            );
            let text = text.trim();
            anyhow::ensure!(
                !text.is_empty() && text.len() <= 4096,
                "Enter an answer of 1 to 4,096 bytes."
            );
            return Ok(vec![text]);
        }
        anyhow::ensure!(
            !answer.options.is_empty(),
            "Answer every question before sending."
        );
        anyhow::ensure!(
            self.multiple || answer.options.len() == 1,
            "Choose one option for this question."
        );
        answer
            .options
            .iter()
            .map(|&index| {
                self.options
                    .get(index)
                    .map(|option| option.label.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Choose a listed option."))
            })
            .collect()
    }
}
