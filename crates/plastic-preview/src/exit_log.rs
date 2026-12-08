//! Leaves a trace of every editor exit in `<project>/.plastic/editor.log`, next to app.json.
//! The start line records the process group and session, so a launcher that kills its group is
//! visible. Panics, SIGTERM, SIGHUP, SIGINT and clean quits each add a line with the last frame and
//! revision. A start line with no exit line after it means SIGKILL, which can't be caught.
// ponytail: the log only grows by a few lines per launch; rotate it if it ever matters.

use std::fs::OpenOptions;
use std::os::fd::IntoRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

static FD: AtomicI32 = AtomicI32::new(-1);
static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
static REVISION: AtomicU64 = AtomicU64::new(0);

const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;
const SIG_DFL: usize = 0;

unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn raise(sig: i32) -> i32;
    fn write(fd: i32, buf: *const std::ffi::c_void, len: usize) -> isize;
    fn time(out: *mut i64) -> i64;
    fn getppid() -> i32;
    fn getpgrp() -> i32;
    fn getsid(pid: i32) -> i32;
}

pub(crate) fn install(project: &Path) {
    let Ok(file) = OpenOptions::new().create(true).append(true).open(project.join(".plastic/editor.log")) else { return };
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
        // SAFETY: on_signal only uses async-signal-safe calls (write, signal, raise).
        unsafe { signal(sig, on_signal as extern "C" fn(i32) as usize) };
    }
}

/// Called whenever app.json is published, so an exit line can name the last playhead and revision.
pub(crate) fn record(frame: u64, revision: &str) {
    FRAME.store(frame, Ordering::Relaxed);
    let prefix = revision.get(..16).unwrap_or(revision);
    REVISION.store(u64::from_str_radix(prefix, 16).unwrap_or(0), Ordering::Relaxed);
}

pub(crate) fn quit() {
    line(&format!("quit {}{}", last_frame(), last_revision()));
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
    #[test]
    fn numbers_format_without_allocating() {
        let mut out = Vec::new();
        for (value, base) in [(0, 10), (7038, 10), (0xb854b932e7b0, 16), (u64::MAX, 10)] {
            super::push_number(&mut |bytes: &[u8]| out.extend_from_slice(bytes), value, base);
            out.push(b' ');
        }
        assert_eq!(String::from_utf8(out).unwrap(), "0 7038 b854b932e7b0 18446744073709551615 ");
    }
}
