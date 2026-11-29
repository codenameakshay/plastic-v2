#![allow(dead_code)] // Each integration target uses a different subset of the helpers.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{
    Mutex, MutexGuard, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// `parity/contracts/<name>.json` merged with every `<name>.d/*.json` fragment, and the ids
/// that came from fragments. Fragments let each feature add rows without editing the shared file.
pub fn contract_rows<T: serde::de::DeserializeOwned>(name: &str) -> (std::collections::BTreeMap<String, T>, std::collections::BTreeSet<String>) {
    let dir = repo().join("parity/contracts");
    let read = |path: &Path| -> std::collections::BTreeMap<String, T> {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let mut rows = read(&dir.join(format!("{name}.json")));
    let mut fragments = std::collections::BTreeSet::new();
    let mut paths: Vec<_> = fs::read_dir(dir.join(format!("{name}.d"))).into_iter().flatten()
        .map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_some_and(|ext| ext == "json")).collect();
    paths.sort();
    for path in paths {
        for (id, row) in read(&path) {
            assert!(rows.insert(id.clone(), row).is_none(), "{}: duplicate contract {id}", path.display());
            fragments.insert(id);
        }
    }
    (rows, fragments)
}

pub const TITLE: &str = "Parity title";
pub const EDITED: &str = "Edited parity title";

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let local = repo().join(".local");
        let parent = std::env::var_os("PLASTIC_PARITY_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if local.is_dir() {
                    local.join("tmp-verify")
                } else {
                    std::env::temp_dir()
                }
            });
        fs::create_dir_all(&parent).unwrap();
        let dir = parent.canonicalize().unwrap().join(format!(
            "plastic-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("delete parity scratch");
    }
}

pub struct Fixture {
    pub dir: Scratch,
    pub project: PathBuf,
    _serial: MutexGuard<'static, ()>,
}

impl Fixture {
    pub fn new() -> Self {
        // Several commands start Chromium or FFmpeg. Serialize fixture use even
        // when the test harness uses its default thread count.
        static SERIAL: Mutex<()> = Mutex::new(());
        let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = Scratch::new();
        let project = dir.0.join("library/demo.plastic");
        let f = Self {
            dir,
            project,
            _serial: serial,
        };
        fs::create_dir(f.path("home")).unwrap();
        fs::create_dir(f.path("library")).unwrap();
        fs::write(f.path("clip.mp4"), fixture_video()).unwrap();
        f.json(&["new", "$clip", "--out", "$project"]);
        let mut source = f.source();
        let captions = source["project"]["tracks"][0].clone();
        source["project"]["tracks"]
            .as_array_mut()
            .unwrap()
            .push(captions);
        source["project"]["tracks"][0]["id"] = json!("Titles");
        source["project"]["tracks"][0]["name"] = json!("Titles");
        source["project"]["tracks"][0]["kind"] = json!("video");
        source["project"]["tracks"][0]["items"] = json!([{
            "id": "title", "name": TITLE, "start": "0.25s", "end": "1.25s", "type": "text", "text": TITLE,
            "style": plastic_core::model::TextStyle::default(),
            "look": plastic_core::model::Look::default(),
        }]);
        f.write("candidate.json", &source.to_string());
        f.json(&["source", "apply", "$project", "candidate.json"]);
        f.write(
            "graphic.tsx",
            r#"export default function Graphic({ time }) {
          return <div style={{ position: "absolute", left: 10 + 15 * time, top: 12,
            width: 24, height: 22, backgroundColor: "white" }}>Parity</div>;
        }"#,
        );
        fs::write(f.path("still.png"), png_fixture()).unwrap();
        f
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.0.join(name)
    }

    pub fn expand(&self, s: &str) -> String {
        s.replace("$project", self.project.to_str().unwrap())
            .replace("$clip", self.path("clip.mp4").to_str().unwrap())
            .replace("$dir", self.dir.0.to_str().unwrap())
    }

    pub fn expand_value(&self, v: &Value) -> Value {
        expand_value(v, &|s| self.expand(s))
    }

    pub fn write(&self, name: &str, contents: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&self.dir.0)
            .env("HOME", self.path("home"))
            .env("TMPDIR", &self.dir.0)
            .env("PLASTIC_HOME", repo())
            .env("PLASTIC_LIBRARY", self.path("library"))
            .env("PLASTIC_CODE_CACHE", self.path("cache"))
            .env("XDG_CACHE_HOME", self.path("cache"))
            .env("NODE_COMPILE_CACHE", self.path("node-compile-cache"))
            .env("PLASTIC_MCP_TIMEOUT_SECS", "90")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("PLASTIC_WRITER");
        // An explicit browser path allows rendering under the isolated HOME.
        if std::env::var_os("PLASTIC_CHROME").is_none() {
            let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
            let headless = std::env::var_os("HOME").map(PathBuf::from).map(|home| {
                home.join("Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell")
            });
            if let Some(path) = headless.filter(|p| p.is_file()) {
                cmd.env("PLASTIC_CHROME", path);
            } else if Path::new(chrome).is_file() {
                cmd.env("PLASTIC_CHROME", chrome);
            }
        }
        cmd
    }

    pub fn output(&self, argv: &[&str], stdin: Option<&str>) -> Output {
        let mut cmd = self.command();
        cmd.args(argv.iter().map(|s| self.expand(s)));
        run(&mut cmd, stdin)
    }

    pub fn json(&self, argv: &[&str]) -> Value {
        let mut args = vec!["--json"];
        args.extend(argv);
        parse_json(&passed(self.output(&args, None)))
    }

    pub fn source(&self) -> Value {
        self.json(&["source", "print", "$project"])
    }

    pub fn tsx(&self) -> String {
        passed(self.output(&["source", "print", "$project", "--tsx"], None))
    }

    pub fn transcript(&self) {
        self.write(
            "library/demo.plastic/transcript.json",
            r#"[
          {"text":"Parity","start":0.5,"end":0.75,"media":"source","src":[0.5,0.75]},
          {"text":"proof","start":0.75,"end":1.0,"media":"source","src":[0.75,1.0]},
          {"text":"works","start":2.0,"end":2.25,"media":"source","src":[2.0,2.25]}
        ]"#,
        );
    }

    pub fn speech(&self) {
        let model = plastic_media::whisper::model_path();
        assert!(
            model.is_file(),
            "install the local Whisper model at {}",
            model.display()
        );
        let private_model = self
            .path("home/Library/Application Support/plastic/models")
            .join(model.file_name().unwrap());
        fs::create_dir_all(private_model.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(model, private_model).unwrap();
        passed(run(
            Command::new("/usr/bin/say")
                .args(["-v", "Samantha", "-r", "150", "-o"])
                .arg(self.path("speech.aiff"))
                .arg("The quick brown fox jumps over the lazy dog.")
                .env("HOME", self.path("home"))
                .env("TMPDIR", &self.dir.0),
            None,
        ));
        passed(run(
            Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"])
                .arg(self.path("speech.aiff"))
                .arg(self.path("speech.wav")),
            None,
        ));
        let mut source = self.source();
        source["project"]["tracks"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "Narration", "name": "Narration", "kind": "audio",
                "visible": true, "muted": false, "items": [],
            }));
        self.write("speech-track.json", &source.to_string());
        self.json(&["source", "apply", "$project", "speech-track.json"]);
        self.json(&[
            "media",
            "add",
            "$project",
            "speech.wav",
            "--id",
            "speech",
            "--track",
            "Narration",
            "--at",
            "2",
        ]);
    }

    pub fn set_title(&self, title: &str) {
        self.json(&[
            "set",
            "$project",
            "title",
            &json!({"text": title}).to_string(),
        ]);
    }
}

pub fn expand_value(v: &Value, expand: &impl Fn(&str) -> String) -> Value {
    match v {
        Value::String(s) => expand(s).into(),
        Value::Array(a) => a.iter().map(|v| expand_value(v, expand)).collect(),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| (expand(k), expand_value(v, expand)))
            .collect(),
        _ => v.clone(),
    }
}

fn fixture_video() -> &'static [u8] {
    static VIDEO: OnceLock<Vec<u8>> = OnceLock::new();
    VIDEO.get_or_init(|| {
        let scratch = Scratch::new();
        let clip = scratch.0.join("shared.mp4");
        passed(run(Command::new("ffmpeg").args([
            "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=24:duration=3",
            "-f", "lavfi", "-i",
            "aevalsrc=0.35*sin(2*PI*1000*t)*if(between(t\\,1\\,1.9)\\,0\\,if(lt(t\\,0.4)\\,0.01\\,1)):s=48000:d=3",
            "-vf", "format=yuv420p,negate=enable='gte(t,1.5)'",
            "-c:v", "libx264", "-threads", "1", "-c:a", "aac", "-movflags", "+faststart",
        ]).arg(&clip), None));
        fs::read(clip).unwrap()
    })
}

fn png_fixture() -> &'static [u8] {
    static STILL: OnceLock<Vec<u8>> = OnceLock::new();
    STILL.get_or_init(|| {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 16, 12);
            enc.set_color(png::ColorType::Rgb);
            enc.write_header()
                .unwrap()
                .write_image_data(&[210; 16 * 12 * 3])
                .unwrap();
        }
        bytes
    })
}

pub fn run(cmd: &mut Command, stdin: Option<&str>) -> Output {
    let mut child = cmd
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    if let Some(stdin) = stdin {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

pub fn passed(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

pub fn parse_json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("invalid JSON: {e}: {s}"))
}

pub fn ffprobe(path: &Path) -> Value {
    parse_json(&passed(run(
        Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(path),
        None,
    )))
}

pub fn png_pixels(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut png = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; png.output_buffer_size().unwrap()];
    let frame = png.next_frame(&mut buf).unwrap();
    buf.truncate(frame.buffer_size());
    (frame.width, frame.height, buf)
}

pub fn assert_fields(actual: &Value, expected: &Value) {
    for (ptr, want) in expected.as_object().unwrap() {
        let got = actual
            .pointer(ptr)
            .unwrap_or_else(|| panic!("missing {ptr}: {actual}"));
        // An object on the right describes a typed/ranged assertion, not a partial JSON value.
        if let Some(range) = want.get("range").and_then(Value::as_array) {
            let (lo, hi) = (range[0].as_f64().unwrap(), range[1].as_f64().unwrap());
            assert!(
                got.as_f64().is_some_and(|n| (lo..=hi).contains(&n)),
                "{ptr}: {got} not in {lo}..={hi}"
            );
        } else if let Some(needle) = want.get("contains").and_then(Value::as_str) {
            assert!(
                got.as_str().is_some_and(|s| s.contains(needle)),
                "{ptr}: {got} does not contain {needle:?}"
            );
        } else if let Some(len) = want.get("len").and_then(Value::as_u64) {
            assert_eq!(
                got.as_array().map(|a| a.len() as u64),
                Some(len),
                "{ptr}: {got}"
            );
        } else if let Some(seconds) = want.get("seconds").and_then(Value::as_f64) {
            assert_eq!(
                got.as_i64().map(|n| plastic_core::time::Time(n).secs()),
                Some(seconds),
                "{ptr}: {got}"
            );
        } else {
            assert!(same_value(got, want), "{ptr}: {got} != {want}");
        }
    }
}

fn same_value(got: &Value, want: &Value) -> bool {
    if let (Some(got), Some(want)) = (got.as_f64(), want.as_f64()) {
        got == want
    } else if let (Some(got), Some(want)) = (got.as_array(), want.as_array()) {
        got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same_value(g, w))
    } else {
        got == want
    }
}

pub fn edit_printed_title(source: &str) -> String {
    let target = format!("textContent=\"{TITLE}\"");
    assert!(source.contains(&target), "{source}");
    source.replace(&target, &format!("textContent=\"{EDITED}\""))
}

pub fn read_http_headers(stream: &TcpStream) -> Option<(String, bool)> {
    // Chromium may open a socket without sending a request yet.
    let mut lines = BufReader::new(stream.take(8192)).lines();
    let request = lines.next()?.ok()?;
    request.split_ascii_whitespace().nth(1)?;
    let mut has_cookie = false;
    loop {
        let line = lines.next()?.ok()?;
        if line.is_empty() {
            return Some((request, has_cookie));
        }
        has_cookie |= line
            .split_once(':')
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case("cookie"));
    }
}

pub struct HttpFixture {
    address: std::net::SocketAddr,
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HttpFixture {
    pub fn new() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let Some((request, _)) = read_http_headers(&stream) else {
                    continue;
                };
                let (mime, bytes): (&str, &[u8]) = if request.starts_with("GET /clip.mp4 ") {
                    ("video/mp4", fixture_video())
                } else {
                    ("text/html", page().as_bytes())
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(bytes);
            }
        });
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }

    pub fn expand(&self, s: &str) -> String {
        s.replace("$url", &format!("http://{}", self.address))
            .replace("$web_port", &self.address.port().to_string())
    }
}

impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn page() -> &'static str {
    r#"<!doctype html><meta charset="utf-8">
    <style>
    body{margin:0;height:480px;background:rgb(255,0,0)}
    #target,#decoy,#late{position:absolute;top:20px;width:40px;height:30px}
    #target{left:20px;background:rgb(0,128,0)}
    #decoy{left:70px;background:rgb(255,255,255)}
    #late{left:20px;top:120px;background:rgb(0,128,0)}
    @media (prefers-color-scheme:dark){body{background:rgb(0,0,255)}}
    </style><div id="target"></div><div id="decoy"></div><div id="late"></div>
    <script>setTimeout(() => { document.querySelector('#late').style.background = 'rgb(255,255,0)' }, 2500)</script>"#
}
