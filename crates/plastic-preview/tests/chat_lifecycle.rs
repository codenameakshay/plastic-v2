use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(4);

fn supervisor(script: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic-preview"));
    cmd.args(["--chat-supervisor", "/bin/sh", "-c", script])
        .stdout(Stdio::piped());
    cmd
}

fn send_prompt(mut pipe: impl Write, prompt: &[u8]) {
    pipe.write_all(&(prompt.len() as u32).to_be_bytes())
        .unwrap();
    pipe.write_all(prompt).unwrap();
}

#[test]
#[cfg(target_os = "macos")]
fn bundled_editor_keeps_finder_path_and_finds_homebrew_tools() {
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    let path = std::env::temp_dir().join(format!("plastic-bundle-path-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let scratch = Scratch(path);
    let bin = scratch.0.join("Plastic.app/Contents/MacOS");
    std::fs::create_dir_all(&bin).unwrap();
    let editor = bin.join("plastic-preview");
    std::fs::copy(env!("CARGO_BIN_EXE_plastic-preview"), &editor).unwrap();

    let finder_path = "/usr/bin:/bin:/usr/sbin:/sbin";
    let mut child = Command::new(editor)
        .args(["--chat-supervisor", "/bin/sh", "-c", "printf '%s' \"$PATH\""])
        .env("PATH", finder_path)
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut lease = child.stdin.take().unwrap();
    send_prompt(&mut lease, b"");
    let status = wait(&mut child).unwrap_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        panic!("bundled editor did not exit");
    });
    assert!(status.success());
    let output = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(output, format!("{finder_path}:/opt/homebrew/bin:/usr/local/bin"));
}

fn wait(child: &mut Child) -> Option<ExitStatus> {
    let end = Instant::now() + LIMIT;
    while Instant::now() < end {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    None
}

fn process_gone(pid: &str) -> bool {
    let end = Instant::now() + LIMIT;
    while Instant::now() < end {
        let output = Command::new("/bin/ps")
            .args(["-p", pid, "-o", "pid="])
            .output()
            .unwrap();
        if output.stdout.is_empty() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

fn running_agent(stop: impl FnOnce(&mut Child), input: Stdio, write_prompt: bool) {
    let mut child =
        supervisor("read prompt; /bin/sleep 10 & printf '%s %s\\n' \"$$\" \"$!\"; wait")
            .stdin(input)
            .spawn()
            .unwrap();
    if write_prompt {
        send_prompt(child.stdin.as_mut().unwrap(), b"test");
    }
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut line = String::new();
        if BufReader::new(stdout).read_line(&mut line).unwrap() != 0 {
            let _ = tx.send(line);
        }
    });
    let pids = rx.recv_timeout(LIMIT);
    stop(&mut child);
    let status = wait(&mut child);
    if status.is_none() {
        // The fake process has its own 10 s limit, even when cleanup fails.
        let _ = child.wait();
    }
    reader.join().unwrap();
    let pids = pids.unwrap();
    assert!(!status.expect("the supervisor did not exit").success());
    let pids: Vec<_> = pids.split_whitespace().collect();
    assert_eq!(pids.len(), 2);
    for pid in pids {
        assert!(process_gone(pid), "process {pid} survived");
    }
}

#[test]
fn stop_kills_only_the_agent_group_and_reaps_the_leader() {
    let mut neighbor = Command::new("/bin/sleep").arg("10").spawn().unwrap();
    let result = std::panic::catch_unwind(|| {
        running_agent(|child| drop(child.stdin.take()), Stdio::piped(), true);
    });
    let neighbor_alive = neighbor.try_wait().unwrap().is_none();
    let _ = neighbor.kill();
    neighbor.wait().unwrap();
    result.unwrap();
    assert!(
        neighbor_alive,
        "Stop killed a process outside the agent group"
    );
}

#[test]
fn agent_and_helper_exit_when_the_editors_lease_owner_is_killed() {
    let (reader, mut writer) = UnixStream::pair().unwrap();
    send_prompt(&mut writer, b"test");
    let mut editor = Command::new("/bin/sleep")
        .arg("10")
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .spawn()
        .unwrap();
    running_agent(
        |_| {
            editor.kill().unwrap();
            assert!(!editor.wait().unwrap().success());
        },
        Stdio::from(OwnedFd::from(reader)),
        false,
    );
}

#[test]
fn agent_exit_unblocks_the_prompt_writer_even_when_a_helper_holds_stdin() {
    let mut child = supervisor("exec /bin/sh -c '/bin/sleep 10 <&3 3<&- & exit 9' 3<&0")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    send_prompt(child.stdin.as_mut().unwrap(), &vec![b'p'; 1024 * 1024]);
    let status = wait(&mut child);
    if status.is_none() {
        drop(child.stdin.take());
        let _ = child.wait();
    }
    assert_eq!(status.and_then(|status| status.code()), Some(9));
}
