use anyhow::{Context, Result};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

pub const MODE: &str = "--chat-supervisor";
const PROMPT_LIMIT: usize = 8 * 1024 * 1024;
const INPUT_FD: &str = "--provider-input-fd=";
const F_SETFD: i32 = 2;
const FD_CLOEXEC: i32 = 1;

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

pub(super) fn provider_input(command: &mut Command) -> io::Result<io::PipeWriter> {
    let (reader, writer) = io::pipe()?;
    command.arg(format!("{INPUT_FD}{}", reader.as_raw_fd()));
    // SAFETY: The pre-exec hook only changes descriptor flags on its own
    // pipe. The captured reader remains owned until Command is dropped.
    unsafe {
        command.pre_exec(move || {
            if fcntl(reader.as_raw_fd(), F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(writer)
}

pub fn write_prompt(mut out: impl Write, prompt: &str) -> io::Result<()> {
    if prompt.len() > PROMPT_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "chat prompt is too large",
        ));
    }
    out.write_all(&(prompt.len() as u32).to_be_bytes())?;
    out.write_all(prompt.as_bytes())
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<i32> {
    let first = args.next().context("missing chat CLI")?;
    let (agent, stdin, prompt) = if let Some(fd) = first.to_str().and_then(|s| s.strip_prefix(INPUT_FD)) {
        let fd: i32 = fd.parse().context("invalid provider input descriptor")?;
        anyhow::ensure!(fd > 2, "invalid provider input descriptor");
        // SAFETY: This descriptor was opened for this supervisor before exec.
        // Set CLOEXEC so only its duplicate on the provider's stdin survives.
        if unsafe { fcntl(fd, F_SETFD, FD_CLOEXEC) } == -1 {
            return Err(io::Error::last_os_error()).context("open provider input");
        }
        (args.next().context("missing chat CLI")?, Stdio::from(unsafe { OwnedFd::from_raw_fd(fd) }), None)
    } else {
        let mut input = io::stdin().lock();
        let mut size = [0; 4];
        input.read_exact(&mut size)?;
        let size = u32::from_be_bytes(size) as usize;
        anyhow::ensure!(size <= PROMPT_LIMIT, "chat prompt is too large");
        let mut prompt = vec![0; size];
        input.read_exact(&mut prompt)?;
        (first, Stdio::piped(), Some(prompt))
    };

    // EOF means the editor stopped the turn or died. The supervisor owns
    // the agent, so it can kill the group before reaping the group leader.
    let control = Arc::new(Mutex::new(AgentGroup::Starting));
    let watch = control.clone();
    thread::Builder::new()
        .name("plastic-chat-lease".into())
        .spawn(move || {
            let _ = io::stdin().read(&mut [0]);
            close_group(&watch);
        })?;
    let child = Command::new(agent)
        .args(args)
        .process_group(0)
        .stdin(stdin)
        .spawn()
        .context("could not start the CLI")?;
    let mut child = OwnedChild::new(child, &control);
    let status = if let Some(prompt) = prompt {
        let mut stdin = child.child.stdin.take().context("missing CLI input pipe")?;
        thread::scope(|scope| -> Result<_> {
            // The agent can exit without reading. Wait for it independently of
            // the writer, then kill helpers that still hold either end of a pipe.
            thread::Builder::new().spawn_scoped(scope, move || {
                let _ = stdin
                    .write_all(&prompt)
                    .and_then(|()| stdin.write_all(b"\n"));
            })?;
            Ok(child.wait()?)
        })?
    } else {
        child.wait()?
    };
    Ok(status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default()))
}

pub(super) fn bounded_output(mut command: Command, timeout: Duration) -> Option<Vec<u8>> {
    command.stdout(Stdio::piped());
    let (status, bytes) = bounded_read(command, timeout, |child| child.stdout.take())?;
    status.success().then_some(bytes)
}

pub(super) fn bounded_diagnostics(mut command: Command, timeout: Duration, include_stderr: bool) -> Option<Vec<u8>> {
    if !include_stderr {
        command.stdout(Stdio::piped()).stderr(Stdio::null());
        return bounded_read(command, timeout, |child| child.stdout.take()).map(|(_, bytes)| bytes);
    }
    let (reader, writer) = io::pipe().ok()?;
    command.stdout(Stdio::from(writer.try_clone().ok()?)).stderr(Stdio::from(writer));
    bounded_read(command, timeout, move |_| Some(reader)).map(|(_, bytes)| bytes)
}

fn bounded_read<R: Read + Send + 'static>(
    mut command: Command, timeout: Duration, reader: impl FnOnce(&mut Child) -> Option<R>,
) -> Option<(ExitStatus, Vec<u8>)> {
    let group = Mutex::new(AgentGroup::Starting);
    let child = command.process_group(0).spawn().ok()?;
    drop(command);
    let mut child = OwnedChild::new(child, &group);
    let stdout = reader(&mut child.child)?;
    let deadline = Instant::now() + timeout;
    let (output, result) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = stdout.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes);
            let _ = output.send(
                read.ok()
                    .filter(|size| *size <= 4 * 1024 * 1024)
                    .map(|_| bytes),
            );
        })
        .ok()?;
    let status = thread::scope(|scope| {
        let (finished, watchdog) = mpsc::channel::<()>();
        let group = &group;
        thread::Builder::new()
            .spawn_scoped(scope, move || {
                if matches!(
                    watchdog.recv_timeout(deadline.saturating_duration_since(Instant::now())),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    close_group(group);
                }
            })
            .ok()?;
        let status = child.wait().ok();
        drop(finished);
        status
    })?;
    let bytes = result
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .ok()??;
    Some((status, bytes))
}

enum AgentGroup {
    Starting,
    Running(i32),
    Closed,
}

fn close_group(group: &Mutex<AgentGroup>) {
    let mut state = group.lock().unwrap_or_else(PoisonError::into_inner);
    if let AgentGroup::Running(pid) = std::mem::replace(&mut *state, AgentGroup::Closed) {
        kill_group(pid);
    }
}

struct OwnedChild<'a> {
    child: Child,
    group: &'a Mutex<AgentGroup>,
}

impl<'a> OwnedChild<'a> {
    fn new(child: Child, group: &'a Mutex<AgentGroup>) -> Self {
        let pid = child.id() as i32;
        let mut state = group.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, AgentGroup::Closed) {
            kill_group(pid);
        }
        *state = AgentGroup::Running(pid);
        Self { child, group }
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        let observed = wait_for_exit(self.child.id());
        self.kill_and_reap()
            .and_then(|status| observed.map(|()| status))
    }

    fn kill_and_reap(&mut self) -> io::Result<ExitStatus> {
        close_group(self.group);
        self.child.wait()
    }
}

impl Drop for OwnedChild<'_> {
    fn drop(&mut self) {
        let _ = self.kill_and_reap();
    }
}

unsafe extern "C" {
    fn killpg(group: i32, signal: i32) -> i32;
    fn waitid(kind: u32, pid: u32, info: *mut std::ffi::c_void, options: i32) -> i32;
}

fn kill_group(group: i32) {
    // SAFETY: The group belongs to our unreaped child, created with process_group(0).
    unsafe { killpg(group, 9) };
}

fn wait_for_exit(pid: u32) -> io::Result<()> {
    const P_PID: u32 = 1;
    const WEXITED: i32 = 4;
    #[cfg(target_os = "macos")]
    const WNOWAIT: i32 = 0x20;
    #[cfg(target_os = "linux")]
    const WNOWAIT: i32 = 0x01000000;
    // Observe exit without reaping, so the kernel cannot reuse the group ID
    // between killing helpers and reaping the group leader.
    let mut info = [0u64; 16];
    loop {
        // SAFETY: The aligned buffer is at least sizeof(siginfo_t).
        if unsafe { waitid(P_PID, pid, info.as_mut_ptr().cast(), WEXITED | WNOWAIT) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
