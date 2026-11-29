use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, ensure};

const INT: i32 = 2;
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
}

extern "C" fn interrupt(_: i32) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

pub fn transcribe() -> Result<i32> {
    supervise("--transcribe-worker")
}

pub fn stabilize() -> Result<i32> {
    supervise("--stabilize-worker")
}

fn supervise(mode: &str) -> Result<i32> {
    // The handler only sets a lock-free flag. The parent owns cleanup even
    // when the child is blocked on its FFmpeg or Whisper subprocess.
    let previous = unsafe { signal(INT, interrupt as *const () as usize) };
    ensure!(previous != usize::MAX, "install SIGINT handler");
    let _restore = RestoreSignal(previous);
    let scratch = crate::TempDir::new()?;
    let mut child = Command::new(crate::executable()?)
        .arg(mode)
        .args(std::env::args_os().skip(1))
        .env("TMPDIR", &scratch.0)
        .stdin(Stdio::piped())
        .process_group(0)
        .spawn()
        .context("start interruptible worker")?;
    let _lease = child.stdin.take();
    loop {
        let interrupted = INTERRUPTED.load(Ordering::Relaxed);
        let status = if interrupted {
            Ok(None)
        } else {
            child.try_wait()
        };
        if interrupted || status.is_err() {
            if !crate::mcp_worker::kill_group(child.id() as i32) {
                let _ = child.kill();
            }
            child.wait().context("reap interruptible worker")?;
            status.context("read interruptible worker status")?;
            return Ok(130);
        }
        if let Some(status) = status? {
            return Ok(status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap_or(1)));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct RestoreSignal(usize);

impl Drop for RestoreSignal {
    fn drop(&mut self) {
        // Restore the disposition returned by the earlier signal call.
        unsafe {
            signal(INT, self.0);
        }
    }
}
