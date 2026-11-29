use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().canonicalize().unwrap();
        // A per-process counter too: parallel tests can read the same nanosecond on macOS.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let s = Self(base.join(format!("n4-cli-{}-{n}-{nonce}", std::process::id())));
        fs::create_dir(&s.0).unwrap();
        for dir in ["home", "library", "tmp"] {
            fs::create_dir(s.path(dir)).unwrap();
        }
        s
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    pub fn cli(&self) -> Command {
        self.command(env!("CARGO_BIN_EXE_plastic"))
    }

    pub fn command(&self, executable: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut cmd = Command::new(executable);
        cmd.current_dir(&self.0)
            .env("HOME", self.path("home"))
            .env("TMPDIR", self.path("tmp"))
            .env("PLASTIC_LIBRARY", self.path("library"))
            .arg("--json");
        cmd
    }
}

pub fn json_output(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
