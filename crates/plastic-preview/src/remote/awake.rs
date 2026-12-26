//! Stops the Mac from falling asleep while a phone needs it.
use std::process::{Child, Command, Stdio};

/// Holds the current `caffeinate`, which ends with this process whatever happens.
#[derive(Default)]
pub(super) struct Awake {
    mode: &'static str,
    child: Option<Child>,
}

impl Awake {
    /// `busy`: a phone is connected, or something that it started still runs. `always`: the user asked for it, and only on mains power.
    pub fn keep(&mut self, busy: bool, always: bool) {
        let mode = match (busy, always) { (true, true) => "-is", (true, false) => "-i", (false, true) => "-s", _ => "" };
        if mode == self.mode && (mode.is_empty() || self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))) { return; }
        self.stop();
        self.mode = mode;
        if !mode.is_empty() {
            self.child = Command::new("/usr/bin/caffeinate").args([mode, "-w", &std::process::id().to_string()])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) { self.stop(); }
}
