#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use support::{Fixture, parse_json, passed, run};

struct ProtectedClip(SocketAddr, Arc<AtomicBool>, Option<JoinHandle<()>>);

impl ProtectedClip {
    fn new(bytes: Vec<u8>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_listener = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            while !stop_listener.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => Self::serve(stream, &bytes),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(err) => panic!("accept clip request: {err}"),
                }
            }
        });
        Self(address, stop, Some(thread))
    }

    fn url(&self) -> String {
        format!("http://{}/protected.mp4", self.0)
    }

    fn serve(mut stream: TcpStream, bytes: &[u8]) {
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut input = BufReader::new(&stream);
        let mut request = String::new();
        if !input.read_line(&mut request).is_ok_and(|n| n > 0) {
            return;
        }
        let mut authorized = false;
        for header in input.lines().take(64) {
            let Ok(header) = header else { return };
            if header.is_empty() {
                break;
            }
            authorized |= header.split_once(':').is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case("cookie")
                    && value
                        .split(';')
                        .any(|cookie| cookie.trim() == "clip=fixture-only")
            });
        }
        let (status, body) =
            if authorized && request.split_whitespace().nth(1) == Some("/protected.mp4") {
                ("200 OK", bytes)
            } else {
                ("403 Forbidden", &b"cookie required"[..])
            };
        let header = format!(
            "HTTP/1.1 {status}\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        if stream.write_all(header.as_bytes()).is_ok() && !request.starts_with("HEAD ") {
            let _ = stream.write_all(body);
        }
    }
}

impl Drop for ProtectedClip {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
        self.2.take().unwrap().join().unwrap();
    }
}

fn check_download_and_import(cookie_source: impl FnOnce(&Fixture) -> (&'static str, String)) {
    let f = Fixture::new();
    let original = fs::read(f.path("clip.mp4")).unwrap();
    let server = ProtectedClip::new(original.clone());
    let url = server.url();
    let (flag, value) = cookie_source(&f);
    let yt_dlp = std::env::var_os("PLASTIC_YT_DLP").map_or_else(
        || PathBuf::from(passed(run(Command::new("/usr/bin/which").arg("yt-dlp"), None)).trim()),
        PathBuf::from,
    );
    let invoke = |args: &[&str]| -> Output {
        run(
            f.command()
                .env("PLASTIC_YT_DLP", &yt_dlp)
                .env("NO_PROXY", "127.0.0.1")
                .env("no_proxy", "127.0.0.1")
                .arg("--json")
                .args(args.iter().map(|arg| f.expand(arg))),
            None,
        )
    };
    let download = ["download", &url, "--out", "result.mp4"];
    let import = ["media", "add", "$project", &url, "--id", "authorized"];
    for base in [&download[..], &import[..]] {
        let refused = invoke(base);
        assert!(!refused.status.success());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("403"),
            "{refused:?}"
        );
    }
    assert!(!f.path("result.mp4").exists());
    assert!(f.source()["project"]["media"].get("authorized").is_none());

    let result = parse_json(&passed(invoke(&[&download[..], &[flag, &value]].concat())));
    assert_eq!(result["files"][0], "result.mp4");
    assert_eq!(fs::read(f.path("result.mp4")).unwrap(), original);

    let result = parse_json(&passed(invoke(&[&import[..], &[flag, &value]].concat())));
    assert_eq!(result["media"], "authorized");
    let media = f.json(&["media", "ls", "$project"])["media"][0].clone();
    assert_eq!(media["id"], "authorized");
    assert_eq!(media["items"], 0);
    let owned = Path::new(media["path"].as_str().unwrap());
    assert!(owned.starts_with(&f.project));
    assert_eq!(fs::read(owned).unwrap(), original);
}

#[test]
fn netscape_cookie_file_unlocks_standalone_download_and_project_import() {
    check_download_and_import(|f| {
        f.write("session cookies.txt", "# Netscape HTTP Cookie File\n127.0.0.1\tFALSE\t/\tFALSE\t4102444800\tclip\tfixture-only\n");
        (
            "--cookies",
            f.path("session cookies.txt").display().to_string(),
        )
    });
}

#[test]
fn isolated_firefox_profile_unlocks_standalone_download_and_project_import() {
    check_download_and_import(|f| {
        let profile = f.path("home/Library/Application Support/Firefox/Profiles/plastic.test");
        fs::create_dir_all(&profile).unwrap();
        passed(run(
            Command::new("/usr/bin/sqlite3").arg(profile.join("cookies.sqlite")).arg(
                "PRAGMA user_version=13;
                 CREATE TABLE moz_cookies(host, name, value, path, expiry, isSecure, originAttributes);
                 INSERT INTO moz_cookies VALUES('127.0.0.1','clip','fixture-only','/',4102444800,0,'');",
            ),
            None,
        ));
        ("--browser", "firefox".to_owned())
    });
}
