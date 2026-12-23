//! Leaves a trace of every editor exit in `<project>/.plastic/editor.log`, next to app.json.
//! The start line records the process group and session, so a launcher that kills its group is
//! visible. Panics, SIGTERM, SIGHUP, SIGINT and clean quits each add a line with the last frame and
//! revision, and a launch that ends by returning from `main` adds an exit line. Viewer errors add a
//! line while the editor runs. A start line with only those after it means SIGKILL or a native crash,
//! which can't be caught here.
// ponytail: the log only grows by a few lines per launch and per new viewer error; rotate it if it ever matters.

use std::fs::{File, OpenOptions};
use std::os::fd::IntoRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};

static FD: AtomicI32 = AtomicI32::new(-1);
static ENDED: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
static REVISION: AtomicU64 = AtomicU64::new(0);

const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;
const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;

unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn raise(sig: i32) -> i32;
    fn write(fd: i32, buf: *const std::ffi::c_void, len: usize) -> isize;
    fn time(out: *mut i64) -> i64;
    fn getppid() -> i32;
    fn getpgrp() -> i32;
    fn getsid(pid: i32) -> i32;
}

/// Held by `main`. Dropping it logs an exit that no other line explains, such as an error returned
/// before the window opened; without it that launch would read as a SIGKILL.
pub(crate) struct Session;

impl Drop for Session {
    fn drop(&mut self) { end("exit main returned"); }
}

fn open(project: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    // A project from elsewhere must not send these lines through a symlink into another file.
    #[cfg(target_os = "macos")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x0100); // O_NOFOLLOW
    #[cfg(target_os = "linux")]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, 0x20000); // O_NOFOLLOW
    options.open(project.join(".plastic/editor.log")).ok()
}

pub(crate) fn install(project: &Path) -> Session {
    let Some(file) = open(project) else { return Session };
    let fd = file.into_raw_fd();
    FD.store(fd, Ordering::SeqCst);
    // SAFETY: plain libc queries with no pointers.
    let (ppid, pgid, sid) = unsafe { (getppid(), getpgrp(), getsid(0)) };
    let args: Vec<String> = std::env::args().skip(1).collect();
    line(&format!("start pid {} ppid {ppid} pgid {pgid} sid {sid} build {} args {args:?}",
        std::process::id(), env!("PLASTIC_EDITOR_BUILD_FINGERPRINT")));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        line(&format!("panic on {:?} {}{}: {info}\n{}", std::thread::current().name().unwrap_or("unnamed"),
            last_frame(), last_revision(), std::backtrace::Backtrace::force_capture()));
        default(info);
    }));
    for sig in [SIGHUP, SIGINT, SIGTERM] {
        hook(sig);
    }
    Session
}

/// Logs `sig` before it ends the process. A signal the launcher ignored (nohup) stays ignored.
fn hook(sig: i32) {
    // SAFETY: on_signal only uses async-signal-safe calls (write, signal, raise).
    unsafe {
        if signal(sig, on_signal as extern "C" fn(i32) as usize) == SIG_IGN { signal(sig, SIG_IGN); }
    }
}

/// Called whenever app.json is published, so an exit line can name the last playhead and revision.
pub(crate) fn record(frame: u64, revision: &str) {
    FRAME.store(frame, Ordering::Relaxed);
    let prefix = revision.get(..16).unwrap_or(revision);
    REVISION.store(u64::from_str_radix(prefix, 16).unwrap_or(0), Ordering::Relaxed);
}

pub(crate) fn quit() {
    end(&format!("quit {}{}", last_frame(), last_revision()));
}

/// Longest viewer error the log keeps. A code graphic's error can carry 64 KB of Chrome output that
/// differs on every retry.
const MAX_ERROR: usize = 4096;

/// Logs a viewer error once, not on every tick or every frame that repeats it.
pub(crate) fn preview_error(frame: Option<u64>, message: &str) {
    static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let Ok(mut last) = LAST.lock() else { return };
    if *last == message { return; }
    message.clone_into(&mut last);
    let frame = frame.map_or_else(String::new, |frame| format!(" frame {frame}"));
    if message.len() <= MAX_ERROR {
        return line(&format!("preview error{frame}: {message}"));
    }
    // The start names the step that failed and the end holds the cause.
    let start = &message[..message.floor_char_boundary(MAX_ERROR / 2)];
    let end = &message[message.ceil_char_boundary(message.len() - MAX_ERROR / 2)..];
    line(&format!("preview error{frame}: {start} [...] {end}"));
}

/// Writes the one line that says how the process ended without a signal.
fn end(text: &str) {
    if !ENDED.swap(true, Ordering::SeqCst) { line(text); }
}

fn last_frame() -> String {
    match FRAME.load(Ordering::Relaxed) { u64::MAX => String::new(), frame => format!("frame {frame} ") }
}

fn last_revision() -> String {
    match REVISION.load(Ordering::Relaxed) { 0 => String::new(), revision => format!("revision {revision:x}") }
}

fn line(text: &str) {
    let fd = FD.load(Ordering::SeqCst);
    if fd < 0 { return; }
    // SAFETY: time(NULL) only returns the clock.
    let now = unsafe { time(std::ptr::null_mut()) };
    let text = format!("{now} {text}\n");
    // SAFETY: fd stays open for the life of the process; the buffer outlives the call.
    unsafe { write(fd, text.as_ptr().cast(), text.len()) };
}

/// Formats into a stack buffer: no allocation or locks, so it is safe in a signal handler.
extern "C" fn on_signal(sig: i32) {
    let mut buf = [0u8; 160];
    let mut len = 0;
    let mut push = |bytes: &[u8]| {
        let n = bytes.len().min(buf.len() - len);
        buf[len..len + n].copy_from_slice(&bytes[..n]);
        len += n;
    };
    // SAFETY: time(NULL) is async-signal-safe.
    push_number(&mut push, unsafe { time(std::ptr::null_mut()) } as u64, 10);
    push(b" signal ");
    push_number(&mut push, sig as u64, 10);
    let frame = FRAME.load(Ordering::Relaxed);
    if frame != u64::MAX {
        push(b" frame ");
        push_number(&mut push, frame, 10);
    }
    let revision = REVISION.load(Ordering::Relaxed);
    if revision != 0 {
        push(b" revision ");
        push_number(&mut push, revision, 16);
    }
    push(b"\n");
    let fd = FD.load(Ordering::SeqCst);
    // SAFETY: write, signal and raise are async-signal-safe; re-raising keeps the default exit.
    unsafe {
        if fd >= 0 { write(fd, buf.as_ptr().cast(), len); }
        signal(sig, SIG_DFL);
        raise(sig);
    }
}

fn push_number(push: &mut impl FnMut(&[u8]), mut value: u64, base: u64) {
    let mut digits = [0u8; 20];
    let mut at = digits.len();
    loop {
        at -= 1;
        digits[at] = b"0123456789abcdef"[(value % base) as usize];
        value /= base;
        if value == 0 { break; }
    }
    push(&digits[at..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_refuses_a_symlink_and_records_one_exit_line() {
        let project = std::env::temp_dir().join(format!("plastic-exit-log-{}", std::process::id()));
        let log = project.join(".plastic/editor.log");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(project.join("elsewhere"), &log).unwrap();
        assert!(open(&project).is_none(), "the log must not follow a symlink");
        assert!(!project.join("elsewhere").exists());
        std::fs::remove_file(&log).unwrap();
        FD.store(open(&project).unwrap().into_raw_fd(), Ordering::SeqCst);
        // main returned without a quit, a signal or a panic: the launch must not read as a SIGKILL.
        drop(Session);
        quit();
        drop(Session);
        for frame in [767, 768] { preview_error(Some(frame), "rendering graphic: no such file"); }
        preview_error(Some(769), &format!("rendering graphic: {}: renderer exited", "\u{e9}".repeat(32 * 1024)));
        FD.store(-1, Ordering::SeqCst);
        let text = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].ends_with(" exit main returned"), "{text}");
        assert!(lines[1].ends_with(" preview error frame 767: rendering graphic: no such file"), "{text}");
        assert!(lines[2].len() < MAX_ERROR + 100, "one error wrote {} bytes", lines[2].len());
        assert!(lines[2].contains(" preview error frame 769: rendering graphic: "), "{text}");
        assert!(lines[2].ends_with(": renderer exited"), "{text}");
        std::fs::remove_dir_all(project).unwrap();
    }

    #[test]
    fn an_ignored_signal_stays_ignored() {
        // SAFETY: only changes this test process's SIGHUP disposition, and restores the default.
        unsafe {
            signal(SIGHUP, SIG_IGN);
            hook(SIGHUP);
            assert_eq!(signal(SIGHUP, SIG_DFL), SIG_IGN, "nohup must keep protecting the editor");
            hook(SIGHUP);
            assert_eq!(signal(SIGHUP, SIG_DFL), on_signal as extern "C" fn(i32) as usize);
        }
    }

    #[test]
    fn numbers_format_without_allocating() {
        let mut out = Vec::new();
        for (value, base) in [(0, 10), (7038, 10), (0xb854b932e7b0, 16), (u64::MAX, 10)] {
            push_number(&mut |bytes: &[u8]| out.extend_from_slice(bytes), value, base);
            out.push(b' ');
        }
        assert_eq!(String::from_utf8(out).unwrap(), "0 7038 b854b932e7b0 18446744073709551615 ");
    }
}
