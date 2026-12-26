mod directory;

use super::{EditUndo, Model, Provider, Row, models, stream};
use anyhow::{Context, Result, ensure};
use directory::Directory;
use serde_json::{Value, json};
use std::ffi::CString;
use std::fs::{File, TryLockError};
use std::io::{BufReader, ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Id(u128);

impl Id {
    pub(crate) fn hex(self) -> String {
        format!("{:032x}", self.0)
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        (raw.len() == 32 && raw.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
            .then(|| u128::from_str_radix(raw, 16).ok().map(Self))?
    }
}

type Stamp = (SystemTime, u64, u64);

/// Which save of its file a conversation holds, and how many of its rows that save has.
/// The window and the phone service both save conversations, so each must see what the other did.
#[derive(Clone, Copy, Default)]
pub(crate) struct Seen {
    stamp: Option<Stamp>,
    rows: usize,
}

pub(crate) struct Summary {
    pub id: Id,
    pub title: String,
    pub updated: u128,
}

pub(crate) struct History(PathBuf);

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
        let file = dir.read(&filename(id))?;
        let stamp = stamp(&file)?;
        let data = decode_file(file)?;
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
        model.rows = rows(&data)?;
        model.turn_start = model.rows.len();
        model.seen = Seen { stamp: Some(stamp), rows: model.rows.len() };
        Ok(model)
    }

    /// Takes in what the other editor saved in this conversation. Answers whether it saved anything.
    pub fn refresh(&self, model: &mut Model) -> Result<bool> {
        let Some(id) = model.conversation else { return Ok(false) };
        let file = Directory::open(&self.0, false)?.read(&filename(id))?;
        if model.seen.stamp == Some(stamp(&file)?) {
            return Ok(false);
        }
        let saved = self.open(id)?;
        if saved.rows.len() > model.seen.rows {
            model.selected = saved.selected.or(model.selected);
        }
        model.sessions = saved.sessions;
        model.session_choices = saved.session_choices;
        merge(model, saved.rows);
        model.turn_start = model.rows.len();
        model.seen = saved.seen;
        Ok(true)
    }

    /// Whether someone deleted this saved conversation.
    pub fn deleted(&self, id: Id) -> bool {
        Directory::open(&self.0, false).map_err(anyhow::Error::from).and_then(|dir| dir.read(&filename(id)))
            .is_err_and(|error| not_found(&error))
    }

    /// The right to run a chat turn in this project. The window and the phone service share the conversations,
    /// so only one of them runs a turn. The right ends with the file, also after a crash. `None` means that
    /// this disk has no locks.
    pub fn claim_turn(&self) -> Result<Option<File>> {
        let Ok(file) = Directory::open(&self.0, true).and_then(|dir| dir.turn_lock(true)) else { return Ok(None) };
        // `turn_elsewhere` holds the lock for a moment, so one refusal proves nothing.
        for _ in 0..2 {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::Error(_)) => return Ok(None),
                Err(TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
        anyhow::bail!("Another chat turn is running in this project, on your Mac or your iPhone. Stop it or wait for it to finish.")
    }

    /// Whether the other editor runs a turn. Ask only while this one runs none.
    pub fn turn_elsewhere(&self) -> bool {
        Directory::open(&self.0, false).and_then(|dir| dir.turn_lock(false))
            .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
    }

    pub fn save(&self, model: &mut Model) -> Result<()> {
        let Some(first) = model.rows.iter().find_map(|row| match row {
            Row::User(text) => Some(text),
            _ => None,
        }) else { return Ok(()) };
        let dir = Directory::open(&self.0, model.conversation.is_none())?;
        dir.lock();
        let saved = match model.conversation.map(|id| (id, dir.read(&filename(id)))) {
            None => None,
            // Deleted by the other editor. The messages here still need a file.
            Some((_, Err(error))) if not_found(&error) => None,
            Some((id, file)) => {
                let file = file?;
                Some((id, stamp(&file)?, decode_file(file)?))
            }
        };
        let title: String = match &saved {
            Some((.., data)) => data["title"].as_str().context("Missing conversation title")?.to_owned(),
            None if first.is_empty() => "Attachments".into(),
            None => first.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect(),
        };
        if let Some((_, stamp, data)) = &saved && model.seen.stamp != Some(*stamp) {
            merge(model, rows(data)?);
        }
        let id = saved.map_or_else(new_id, |(id, ..)| id);
        let sessions: serde_json::Map<_, _> = super::PROVIDERS.into_iter().map(|provider| {
            let index = provider as usize;
            (provider.key().into(), json!({
                "id": model.sessions[index],
                "choice": model.session_choices[index].as_ref().map(models::Choice::json)
            }))
        }).collect();
        let stamp = write(&dir, id, &json!({
            "version": 1, "title": title, "provider": model.selected.map(Provider::key),
            "sessions": sessions, "rows": model.rows.iter().map(encode).collect::<Vec<_>>(),
        }))?;
        model.conversation = Some(id);
        model.seen = Seen { stamp: Some(stamp), rows: model.rows.len() };
        Ok(())
    }

    pub fn rename(&self, id: Id, title: &str) -> Result<()> {
        let title = title.trim();
        ensure!(!title.is_empty() && title.chars().count() <= 120, "Enter a name of 1–120 characters");
        let dir = Directory::open(&self.0, false)?;
        dir.lock();
        let mut data = decode_file(dir.read(&filename(id))?)?;
        data["title"] = json!(title);
        write(&dir, id, &data).map(drop)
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

fn not_found(error: &anyhow::Error) -> bool {
    error.downcast_ref::<std::io::Error>().is_some_and(|error| error.kind() == ErrorKind::NotFound)
}

fn stamp(file: &File) -> Result<Stamp> {
    let meta = file.metadata()?;
    Ok((meta.modified()?, meta.len(), meta.ino()))
}

fn rows(data: &Value) -> Result<Vec<Row>> {
    data["rows"].as_array().context("Missing conversation messages")?.iter().map(decode).collect()
}

/// Gives `model` the rows of a file that the other editor changed. Rows that were never saved here stay, at the end.
fn merge(model: &mut Model, mut saved: Vec<Row>) {
    let seen = model.seen.rows.min(model.rows.len());
    if saved.len() < seen {
        return;
    }
    let own = model.rows.split_off(seen);
    for (index, row) in std::mem::take(&mut model.rows).into_iter().enumerate() {
        let undone = matches!(saved[index], Row::Edits { undo: EditUndo::Undone, .. });
        // Only the editor that ran a turn can still undo it, and only it can have newer rows of that turn.
        if index >= model.turn_start || (matches!(row, Row::Edits { .. }) && !undone) {
            saved[index] = row;
        }
    }
    if model.turn_start >= seen {
        model.turn_start += saved.len() - seen;
    }
    saved.extend(own);
    model.rows = saved;
}

fn decode_file(file: File) -> Result<Value> {
    let data: Value = serde_json::from_reader(BufReader::new(file))?;
    ensure!(data["version"] == 1, "Unsupported conversation format");
    Ok(data)
}

fn write(dir: &Directory, id: Id, data: &Value) -> Result<Stamp> {
    let temp = CString::new(format!(".{:032x}.tmp", new_id().0)).expect("hex staging filename");
    let mut file = dir.stage(&temp)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec(data)?)?;
        let stamp = stamp(&file)?;
        dir.publish(&temp, &filename(id))?;
        Ok(stamp)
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
