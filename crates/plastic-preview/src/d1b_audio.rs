use super::gate_device_output;
use crate::{PreviewCache, project_sleep::WindowSession};
use anyhow::{Context as _, Result};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MIX: [f32; 2] = [0.5, -0.75];
const WAIT: Duration = Duration::from_secs(10);

struct Peer {
    process: Child,
    socket: Option<TcpStream>,
}

impl Peer {
    fn start(listener: &TcpListener, root: &Path, name: &str) -> Result<Self> {
        let project = root.join(name);
        std::fs::create_dir(&project)?;
        let mut peer = Self {
            process: Command::new(std::env::current_exe()?)
                .args(["--exact", "audio_out::d1b_audio::d1b_audio_peer", "--ignored"])
                .env("HOME", root.join("home"))
                .env("PLASTIC_LIBRARY", root.join("library"))
                .env("PLASTIC_D1B_AUDIO_PROJECT", project)
                .env("PLASTIC_D1B_AUDIO_SOCKET", listener.local_addr()?.to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()?,
            socket: None,
        };
        let deadline = Instant::now() + WAIT;
        loop {
            match listener.accept() {
                Ok((socket, _)) => {
                    socket.set_nonblocking(false)?;
                    socket.set_read_timeout(Some(WAIT))?;
                    socket.set_write_timeout(Some(WAIT))?;
                    peer.socket = Some(socket);
                    return Ok(peer);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    anyhow::ensure!(peer.process.try_wait()?.is_none(), "audio peer exited before connecting");
                    anyhow::ensure!(Instant::now() < deadline, "audio peer did not connect");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn samples(&mut self, active: bool) -> Result<[f32; 2]> {
        let socket = self.socket.as_mut().context("audio peer has no socket")?;
        socket.write_all(&[u8::from(active)])?;
        let mut left = [0; 4];
        let mut right = [0; 4];
        socket.read_exact(&mut left)?;
        socket.read_exact(&mut right)?;
        Ok([f32::from_le_bytes(left), f32::from_le_bytes(right)])
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.socket.take();
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

#[test]
fn d1b_window_leases_mute_background_samples_across_processes() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let root = &scratch.path;
    std::fs::create_dir(root.join("home"))?;
    std::fs::create_dir(root.join("library"))?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let mut old = Peer::start(&listener, root, "old.plastic")?;
    let mut next = Peer::start(&listener, root, "next.plastic")?;
    assert_eq!(old.samples(true)?, MIX);
    assert_eq!(next.samples(false)?, [0.0; 2]);
    // The new editor sees activation before the old one sees deactivation.
    assert_eq!(next.samples(true)?, [0.0; 2]);
    assert_eq!(old.samples(true)?, MIX);
    assert_eq!(old.samples(false)?, [0.0; 2]);
    assert_eq!(next.samples(true)?, MIX);
    assert_eq!(old.samples(true)?, [0.0; 2]);
    assert_eq!(next.samples(false)?, [0.0; 2]);
    assert_eq!(old.samples(true)?, MIX);
    Ok(())
}

#[test]
#[ignore = "headless child process for the audio handoff test"]
fn d1b_audio_peer() -> Result<()> {
    let project = std::env::var("PLASTIC_D1B_AUDIO_PROJECT")?;
    let mut window = WindowSession::register(Path::new(&project))?;
    let mut socket = TcpStream::connect(std::env::var("PLASTIC_D1B_AUDIO_SOCKET")?)?;
    socket.set_read_timeout(Some(WAIT))?;
    let mut request = [0];
    while socket.read(&mut request)? != 0 {
        window.activate(request[0] != 0);
        let mut out = MIX;
        gate_device_output(&mut out);
        for sample in out {
            socket.write_all(&sample.to_le_bytes())?;
        }
    }
    Ok(())
}
