mod directory;

use super::{EditUndo, Model, Provider, Row, models, stream};
use anyhow::{Context, Result, ensure};
use directory::Directory;
use serde_json::{Value, json};
use std::ffi::CString;
use std::io::{BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Id(u128);

pub(super) struct Summary {
    pub id: Id,
    pub title: String,
    updated: u128,
}

pub(super) struct History(PathBuf);

impl History {
    pub fn new(project: &Path) -> Self {
        Self(project.into())
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        let dir = match Directory::open(&self.0, false) {
            Ok(dir) => dir,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error.into()),
        };
        let mut summaries = Vec::new();
        for name in dir.names()? {
            let Some(stem) = name.strip_suffix(".json") else { continue };
            let Ok(id) = u128::from_str_radix(stem, 16) else { continue };
            let id = Id(id);
            let filename = filename(id);
            if name.as_bytes() != filename.as_bytes() {
                continue;
            }
            let Ok(file) = dir.read(&filename) else { continue };
            let updated = file.metadata()?.modified()?;
            let Ok(data) = decode_file(file) else { continue };
            let Some(title) = data["title"].as_str() else { continue };
            summaries.push(Summary { id, title: title.into(), updated: timestamp(updated) });
        }
        summaries.sort_by_key(|summary| std::cmp::Reverse((summary.updated, summary.id.0)));
        Ok(summaries)
    }

    pub fn open(&self, id: Id) -> Result<Model> {
        let dir = Directory::open(&self.0, false)?;
        let data = read(&dir, id)?;
        let mut model = Model::new(Provider::from_key(data["provider"].as_str()));
        model.conversation = Some(id);
        for provider in super::PROVIDERS {
            let saved = &data["sessions"][provider.key()];
            let index = provider as usize;
            model.sessions[index] = stream::valid_session(&saved["id"]).map(str::to_owned);
            if model.sessions[index].is_some() {
                model.session_choices[index] = Some(models::Choice::read(&saved["choice"]));
            }
        }
        let rows = data["rows"].as_array().context("Missing conversation messages")?;
        model.rows = rows.iter().map(decode).collect::<Result<_>>()?;
        model.turn_start = model.rows.len();
        Ok(model)
    }

    pub fn save(&self, model: &mut Model) -> Result<()> {
        let Some(first) = model.rows.iter().find_map(|row| match row {
            Row::User(text) => Some(text),
            _ => None,
        }) else { return Ok(()) };
        let dir = Directory::open(&self.0, model.conversation.is_none())?;
        let id = model.conversation.unwrap_or_else(new_id);
        let title = match model.conversation {
            Some(_) => read(&dir, id)?["title"].as_str().context("Missing conversation title")?.to_owned(),
            None if first.is_empty() => "Attachments".into(),
            None => first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect(),
        };
        let sessions: serde_json::Map<_, _> = super::PROVIDERS.into_iter().map(|provider| {
            let index = provider as usize;
            (provider.key().into(), json!({
                "id": model.sessions[index],
                "choice": model.session_choices[index].as_ref().map(models::Choice::json)
            }))
        }).collect();
        write(&dir, id, &json!({
            "version": 1, "title": title, "provider": model.selected.map(Provider::key),
            "sessions": sessions, "rows": model.rows.iter().map(encode).collect::<Vec<_>>(),
        }))?;
        model.conversation = Some(id);
        Ok(())
    }

    pub fn rename(&self, id: Id, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(!title.is_empty() && title.chars().count() <= 120, "Enter a name of 1–120 characters");
        let dir = Directory::open(&self.0, false)?;
        let mut data = read(&dir, id)?;
        data["title"] = json!(title);
        write(&dir, id, &data)
    }

    pub fn delete(&self, id: Id) -> Result<()> {
        let dir = Directory::open(&self.0, false)?;
        let name = filename(id);
        dir.read(&name)?;
        dir.remove(&name).context("Delete conversation")
    }
}

fn filename(id: Id) -> CString {
    CString::new(format!("{:032x}.json", id.0)).expect("hex conversation filename")
}

fn decode_file(file: std::fs::File) -> Result<Value> {
    let data: Value = serde_json::from_reader(BufReader::new(file))?;
    ensure!(data["version"] == 1, "Unsupported conversation format");
    Ok(data)
}

fn read(dir: &Directory, id: Id) -> Result<Value> {
    decode_file(dir.read(&filename(id))?)
}

fn write(dir: &Directory, id: Id, data: &Value) -> Result<()> {
    let temp = CString::new(format!(".{:032x}.tmp", new_id().0)).expect("hex staging filename");
    let mut file = dir.stage(&temp)?;
    let result = (|| {
        serde_json::to_writer(&mut file, data)?;
        file.flush()?;
        dir.publish(&temp, &filename(id))
    })();
    if result.is_err() {
        let _ = dir.remove(&temp);
    }
    result
}

fn timestamp(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

fn new_id() -> Id {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    Id(timestamp(SystemTime::now()) << 40
        | (u128::from(std::process::id()) << 16)
        | u128::from(NEXT.fetch_add(1, Ordering::Relaxed) & 0xffff))
}

fn encode(row: &Row) -> Value {
    match row {
        Row::User(text) => json!(["user", text]),
        Row::Attachments(paths) => json!(["attachments", paths]),
        Row::Assistant { provider, text, .. } => json!(["assistant", text, provider.key()]),
        Row::Tool(tool) => json!(["tool", tool.label, tool.input, tool.result]),
        Row::Error(text) => json!(["error", text]),
        Row::Note(text) => json!(["note", text]),
        Row::Edits { count, undo } => json!(["edits", count, matches!(undo, EditUndo::Undone)]),
    }
}

fn decode(value: &Value) -> Result<Row> {
    let text = || value[1].as_str().map(str::to_owned).context("Missing message text");
    Ok(match value[0].as_str() {
        Some("user") => Row::User(text()?),
        Some("attachments") => Row::Attachments(serde_json::from_value(value[1].clone())?),
        Some("assistant") => Row::Assistant {
            provider: Provider::from_key(value[2].as_str()).context("Unknown chat provider")?,
            codex_id: None,
            text: text()?,
        },
        Some("tool") => Row::Tool(stream::Tool {
            id: None, label: text()?, input: value[2].as_str().map(str::to_owned),
            result: value[3].as_str().map(str::to_owned),
        }),
        Some("error") => Row::Error(text()?),
        Some("note") => Row::Note(text()?),
        Some("edits") => Row::Edits {
            count: value[1].as_u64().context("Missing edit count")?,
            undo: if value[2] == true { EditUndo::Undone } else { EditUndo::Archived },
        },
        _ => anyhow::bail!("Unknown conversation message"),
    })
}
