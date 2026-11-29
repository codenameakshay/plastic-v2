use crate::app::AppFiles;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

struct Receipt(PathBuf);

impl Receipt {
    fn open(dir: &Path) -> Result<Self> {
        let meta = dir.symlink_metadata().context("chat client is no longer waiting")?;
        ensure!(meta.is_dir() && meta.mode() & 0o777 == 0o700, "chat receipt directory must be private");
        Ok(Self(dir.into()))
    }

    fn write(&self, name: &str, report: &Value) -> Result<()> {
        Self::open(&self.0)?;
        let path = self.0.join(name);
        let meta = path.symlink_metadata()?;
        ensure!(meta.is_file() && meta.mode() & 0o777 == 0o600 && meta.nlink() == 1,
            "chat receipt file must be private");
        // The client owns and removes these files. A late reply must not recreate them.
        let mut file: File = OpenOptions::new().write(true).open(path)?;
        let opened = file.metadata()?;
        ensure!(opened.dev() == meta.dev() && opened.ino() == meta.ino() && opened.nlink() == 1,
            "chat receipt file changed");
        file.set_len(0)?;
        file.write_all(&serde_json::to_vec(report)?)?;
        Ok(())
    }
}

pub(crate) struct Turn {
    id: String,
    receipt: Option<Receipt>,
    revision_before: String,
    started: bool,
}

impl Turn {
    pub(super) fn new(files: &AppFiles, project: &Path, receipt: Option<&str>) -> Result<Self> {
        let id = files.last_command.context("chat needs a command id")?.to_string();
        let receipt = receipt.map(|name| Receipt::open(&project.join(".plastic").join(name))).transpose()?;
        Ok(Self { id, receipt, revision_before: files.revision.clone(), started: false })
    }

    pub(super) fn id(&self) -> &str { &self.id }

    pub(crate) fn start(&mut self, running_tools: Vec<Value>) {
        if !std::mem::replace(&mut self.started, true) {
            self.write("started.json", &json!({"turn_id": self.id, "status": "started", "running_tools": running_tools}));
        }
    }

    fn write(&self, name: &str, report: &Value) {
        if let Some(receipt) = &self.receipt
            && let Err(error) = receipt.write(name, report)
            && receipt.0.is_dir()
        {
            eprintln!("could not publish chat receipt: {error:#}");
        }
    }

    pub(super) fn models_loading(self) {
        let outcome = self.finish(json!({
            "status": "retryable", "code": "models_loading",
            "error": "Chat models are loading. Retry shortly.",
        }), None);
        outcome.turn.write("result.json", &outcome.report);
    }

    pub(crate) fn finish(
        self, mut report: Value, revision_after: Option<&str>,
    ) -> Finished {
        report["turn_id"] = json!(self.id);
        report["revision_before"] = json!(self.revision_before);
        report["revision_after"] = json!(revision_after.unwrap_or(&self.revision_before));
        Finished { turn: self, report }
    }
}

pub(crate) struct Finished {
    turn: Turn,
    report: Value,
}

impl Finished {
    pub(crate) fn publish(self, files: &mut AppFiles) {
        self.turn.write("result.json", &self.report);
        files.chat_result = Some(self.report);
    }
}
