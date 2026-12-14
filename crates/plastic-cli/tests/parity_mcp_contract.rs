#[path = "../../../parity/contracts/support.rs"]
mod support;

#[path = "parity_media/expected.rs"]
mod expected;

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::OnceLock;
use support::{
    EDITED, Fixture, HttpFixture, assert_fields, ffprobe, parse_json, passed, png_pixels, run,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    fixture: FixtureKind,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FixtureKind {
    Tiny,
    Signal,
    Speech,
    Transcript,
    Edited,
    MissingMedia,
    LintTimeline,
    Web,
    Library,
    SourceFrames,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    tool: String,
    arguments: Value,
    content: Vec<Content>,
    #[serde(default)]
    effect: Vec<Effect>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Content {
    Json(Value),
    Text(String),
    Png {
        width: u32,
        height: u32,
        #[serde(default)]
        matches_file: Option<String>,
        #[serde(default)]
        differs_from: Option<usize>,
        #[serde(default)]
        silence_then_tone: bool,
        #[serde(default)]
        tiles: Option<expected::Tiles>,
        #[serde(default)]
        samples: Vec<Pixel>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pixel {
    at: [usize; 2],
    rgb: [u8; 3],
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Effect {
    Source(Value),
    Show { project: String, fields: Value },
    Media(Value),
    Probe { path: String, fields: Value },
    AudioLevels { path: String, fields: Value },
    Copy { from: String, to: String },
    Unchanged,
}

struct Session {
    server: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

#[test]
fn mcp_verify_script_diff_is_opt_in_and_reports_missing_caption_words() {
    let f = Fixture::new();
    let before = f.source();
    let mut session = Session::new(&f);
    let listed = session.request("tools/list", json!({}));
    for name in ["verify", "verify_timeline"] {
        let spec = listed["tools"].as_array().unwrap().iter()
            .find(|tool| tool["name"] == name).unwrap();
        assert_eq!(spec["inputSchema"]["properties"]["script_diff"]["type"], "boolean");
        let mut call = |enabled| {
            let result = session.request("tools/call", json!({
                "name": name,
                "arguments": {"project": f.project, "no_retakes": true, "script_diff": enabled}
            }));
            assert_eq!(result["isError"], false, "{result}");
            parse_json(result["content"][0]["text"].as_str().unwrap())
        };
        assert!(call(false).get("script_diff").is_none());
        let report = call(true);
        assert_eq!(report["script_diff"]["script_words"], 0, "{report}");
        assert_eq!(report["script_diff"]["findings"], json!([]), "{report}");
        assert!(report["script_diff"]["skipped"].as_str().is_some_and(|reason| reason.contains("caption")), "{report}");
    }
    session.finish();
    assert_eq!(f.source(), before);
}

#[test]
fn doc_source_mcp_pages_and_applies_only_a_complete_exact_patch() {
    let f = Fixture::new();
    f.set_title("Opening");
    let doc = passed(f.output(&["docs", "source"], None));
    let example = doc.split_once("\n```json mcp\n").unwrap().1.split_once("\n```").unwrap().0;
    let [first, mut second, mut check, mut apply]: [Value; 4] =
        serde_json::from_str(example).unwrap();
    let mut session = Session::new(&f);
    let mut call = |mut tool: Value| {
        assert_eq!(tool["arguments"]["project"], "./demo.plastic");
        tool["arguments"]["project"] = json!(f.project);
        session.request("tools/call", tool)
    };
    let baseline = f.tsx();
    let lines: Vec<_> = baseline.split_inclusive('\n').collect();
    assert!(lines.len() > 10);
    let page = call(first);
    assert_eq!(page["isError"], false, "{page}");
    assert_eq!(page["content"][0]["text"], lines[..5].concat());
    let rev = page["content"][0]["text"].as_str().unwrap().lines()
        .find_map(|line| line.strip_prefix("// plastic:rev ")).unwrap();
    assert!(page["content"][1]["text"].as_str().unwrap().contains(&format!("Continue with from: 6. Use rev: {rev}.")));
    for step in [&mut second, &mut check, &mut apply] {
        assert_eq!(step["arguments"]["rev"], "0123456789ab");
        step["arguments"]["rev"] = json!(rev);
    }

    // A save between pages must not change the pinned edit base.
    f.json(&["media", "add", "$project", "still.png", "--id", "added-later"]);
    let current = f.tsx();
    let latest_page = current.split_inclusive('\n').skip(5).take(5).collect::<String>();
    assert_ne!(latest_page, lines[5..10].concat());
    let page = call(second);
    assert_eq!(page["isError"], false, "{page}");
    assert_eq!(page["content"][0]["text"], lines[5..10].concat());

    let before = f.source();
    let planned = call(check);
    assert_eq!(planned["isError"], false, "{planned}");
    let planned = parse_json(planned["content"][0]["text"].as_str().unwrap());
    assert_eq!(planned["ok"], true, "{planned}");
    assert_eq!(planned["ops"].as_array().unwrap().len(), 1, "{planned}");
    assert_eq!(f.source(), before);
    for (anchor, error) in [
        ("Not in the timeline", "oldText not found"),
        ("=", "it must be unique"),
        ("Opening\"", "overlap"),
    ] {
        let mut invalid = apply.clone();
        invalid["arguments"]["edits"].as_array_mut().unwrap().push(json!({
            "oldText":anchor, "newText":"Rejected"
        }));
        let result = call(invalid);
        assert_eq!(result["isError"], true, "{result}");
        assert!(result["content"][0]["text"].as_str().unwrap().contains(error), "{result}");
        assert_eq!(f.source(), before);
    }
    let saved = call(apply);
    assert_eq!(saved["isError"], false, "{saved}");
    let saved = parse_json(saved["content"][0]["text"].as_str().unwrap());
    assert_eq!(saved["applied"], true, "{saved}");
    assert_eq!(saved["ops"], planned["ops"]);
    assert_eq!(f.tsx().lines().filter(|line| !line.starts_with("// plastic:rev ")).collect::<Vec<_>>(),
        current.replace("textContent=\"Opening\"", "textContent=\"Second cut\"")
            .lines().filter(|line| !line.starts_with("// plastic:rev ")).collect::<Vec<_>>());
    session.finish();
}

#[test]
fn mcp_captions_recognize_a_source_without_a_saved_transcript() {
    let f = Fixture::new();
    f.speech();
    // Keep the synthetic speech isolated from the test pattern's tone.
    let mut source = f.source();
    source["project"]["tracks"][1]["muted"] = json!(true);
    f.write("muted.json", &source.to_string());
    f.json(&["source", "apply", "$project", "muted.json"]);
    let before = f.source();
    let transcript = f.project.join("transcript.json");
    assert!(!transcript.exists());
    let mut session = Session::new(&f);
    let mut make = |apply| {
        let reply = session.request("tools/call", json!({
            "name":"caption_from_transcript",
            "arguments":{"project":f.project, "language":"en","wordsPerCaption":2,
                "trackName":"Recorded speech","apply":apply}
        }));
        assert_eq!(reply["isError"], false, "{reply}");
        reply["content"][0]["text"].as_str().unwrap().to_owned()
    };
    let preview = make(false);
    assert!(preview.contains("captionText=\"brown fox\""), "{preview}");
    assert!(preview.contains("captionWordTimings"), "{preview}");
    assert_eq!(f.source(), before);
    assert!(!transcript.exists());
    let applied = parse_json(&make(true));
    assert_eq!(applied["applied"], true);
    let after = f.source();
    let captions = after["project"]["tracks"].as_array().unwrap().iter()
        .find(|t| t["name"] == "Recorded speech").expect("saved caption track");
    let item = captions["items"].as_array().unwrap().iter()
        .find(|i| i["text"] == "brown fox").expect("recognized brown fox");
    assert_eq!(item["words"][0]["text"], "brown");
    assert_eq!(item["words"][1]["text"], "fox");
    let start = plastic_core::time::Time(item["start"].as_i64().unwrap()).secs();
    assert!((2.35..=2.85).contains(&start), "{item}");
    let words = parse_json(&fs::read_to_string(transcript).unwrap());
    assert!(words.as_array().unwrap().iter().any(|w| w["media"] == "speech"
        && w["text"].as_str().unwrap().trim() == "brown"), "{words}");
    session.finish();
}

#[test]
fn mcp_captions_keep_saved_words_and_recognize_only_missing_sources() {
    let f = Fixture::new();
    f.speech();
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"Parity","start":0.5,"end":0.75,"media":"source","src":[0.5,0.75]},
        {"text":"proof","start":0.75,"end":1.0,"media":"source","src":[0.75,1.0]}
    ]"#);
    // A missing original must not prevent using its saved words.
    fs::rename(f.path("clip.mp4"), f.path("offline-cached.mp4")).unwrap();
    let path = f.project.join("transcript.json");
    let initial = fs::read(&path).unwrap();
    let source = f.source();
    let mut session = Session::new(&f);
    let mut make = |apply| {
        let out = session.request("tools/call", json!({
            "name":"caption_from_transcript",
            "arguments":{"project":f.project, "wordsPerCaption":2,"language":"en","apply":apply}
        }));
        assert_eq!(out["isError"], false, "{out}");
        out["content"][0]["text"].as_str().unwrap().to_owned()
    };
    let preview = make(false);
    for text in ["Parity proof", "brown fox"] {
        assert!(preview.contains(&format!("captionText=\"{text}\"")), "{preview}");
    }
    assert_eq!(f.source(), source);
    assert_eq!(fs::read(&path).unwrap(), initial);
    let applied = parse_json(&make(true));
    assert_eq!(applied["applied"], true, "{applied}");
    let words = parse_json(&fs::read_to_string(path).unwrap());
    let saved = words.as_array().unwrap();
    let old: Vec<_> = saved.iter().filter(|w| w["media"] == "source").collect();
    let original = serde_json::from_slice::<Value>(&initial).unwrap();
    assert_eq!(old, original.as_array().unwrap().iter().collect::<Vec<_>>());
    assert!(saved.iter().any(|w| w["media"] == "speech" && w["text"] == "brown"
        && w["start"].as_f64().is_some_and(|t| (2.35..=2.85).contains(&t))), "{words}");
    let printed = f.tsx();
    for text in ["Parity proof", "brown fox"] {
        assert!(printed.contains(&format!("captionText=\"{text}\"")), "{printed}");
    }
    session.finish();
}

#[test]
fn doc_look_keeps_small_pngs_and_caps_the_combined_mcp_images() {
    let f = Fixture::new();
    let guide = passed(f.output(&["docs", "look"], None));
    let block = guide.split_once("\n```json mcp\n").unwrap().1.split_once("\n```").unwrap().0;
    let mut call = parse_json(block);
    assert_eq!(call["arguments"]["project"], "./demo.plastic");
    call["arguments"]["project"] = json!(f.project);

    // Three high-entropy frames overflow the image budget; the first black frame fits.
    let mut encoder = png::Encoder::new(fs::File::create(f.path("noise.png")).unwrap(), 960, 540);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut seed = 971u32;
    let pixels: Vec<u8> = (0..960 * 540 * 3).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as u8
    }).collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    let mut canvas = f.source();
    canvas["project"]["canvas"]["width"] = json!(960);
    canvas["project"]["canvas"]["height"] = json!(540);
    f.write("canvas.json", &canvas.to_string());
    f.json(&["source", "apply", "$project", "canvas.json"]);
    f.write("look-budget.tsx", r#"<timeline><track kind="video"><image id="detail" src="./noise.png" start={1} end={4} /></track></timeline>"#);
    f.json(&["source", "apply", "$project", "look-budget.tsx"]);
    let before = f.source();
    let cli = f.json(&["look", "$project", "--at", "0.5,1.5,2.5,3.5", "--out", "original"]);
    let originals: Vec<_> = cli["frames"].as_array().unwrap().iter()
        .map(|frame| f.path(frame["frame"].as_str().unwrap()))
        .map(|path| (path.clone(), fs::read(path).unwrap()))
        .collect();
    let raw_total: usize = originals.iter().map(|(_, bytes)| bytes.len()).sum();
    assert!(raw_total > 3 * 1024 * 1024, "fixture only encoded {raw_total} bytes");
    let mut session = Session::new(&f);
    let reply = session.request("tools/call", call);
    assert_eq!(reply["isError"], false, "look MCP call failed");
    let content = reply["content"].as_array().unwrap();
    assert_eq!(content.len(), 8);
    assert_eq!(content[0]["text"], "frame at 0.5s");
    assert_eq!(content[1]["mimeType"], "image/png");
    let black = decode_base64(content[1]["data"].as_str().unwrap());
    let (w, h, pixels) = png_pixels(&black);
    assert_eq!((w, h), (960, 540));
    assert!(pixels.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    let mut encoded = content[1]["data"].as_str().unwrap().len();
    for (i, pair) in content[2..].as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(pair[1]["mimeType"], "image/jpeg", "frame {i}");
        let data = pair[1]["data"].as_str().unwrap();
        encoded += data.len();
        let jpg = f.path(&format!("response-{i}.jpg"));
        fs::write(&jpg, decode_base64(data)).unwrap();
        let info = ffprobe(&jpg);
        let stream = &info["streams"][0];
        assert_eq!(stream["codec_name"], "mjpeg");
        let (w, h) = (stream["width"].as_u64().unwrap(), stream["height"].as_u64().unwrap());
        assert!(w <= 960 && h <= 540);
        assert_eq!(pair[0]["text"], format!("frame at {}.5s ({w}x{h} JPEG)", i + 1));
    }
    assert!(encoded <= 4 * 1024 * 1024, "image payload used {encoded} bytes");
    for (path, bytes) in originals {
        assert!(fs::read(path).unwrap() == bytes, "CLI file changed after MCP look");
    }
    assert_eq!(f.source(), before);
    session.finish();
}

impl Session {
    fn new(f: &Fixture) -> Self {
        Self::start(f.command())
    }

    fn start(mut command: Command) -> Self {
        let mut server = command
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut session = Self {
            stdin: server.stdin.take(),
            stdout: BufReader::new(server.stdout.take().unwrap()),
            server,
            next: 1,
        };
        let initialized = session.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": { "name": "parity-contract", "version": "1" }
            }),
        );
        assert_eq!(initialized["serverInfo"]["name"], "plastic");
        assert_eq!(initialized["protocolVersion"], "2025-06-18");
        session.send(&json!({"jsonrpc":"2.0", "method":"notifications/initialized"}));
        session
    }

    fn send(&mut self, value: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{value}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}));
        let mut line = String::new();
        assert_ne!(
            self.stdout.read_line(&mut line).unwrap(),
            0,
            "MCP closed before {method}"
        );
        let message = parse_json(&line);
        assert_eq!(message["jsonrpc"], "2.0", "{message}");
        assert_eq!(message["id"], id, "{message}");
        message
            .get("result")
            .unwrap_or_else(|| panic!("{method}: {message}"))
            .clone()
    }

    fn finish(mut self) {
        self.stdin.take();
        assert!(self.server.wait().unwrap().success());
        let mut extra = String::new();
        assert_eq!(self.stdout.read_line(&mut extra).unwrap(), 0, "{extra}");
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stdin.take();
        if self.server.try_wait().ok().flatten().is_none() {
            let _ = self.server.kill();
            let _ = self.server.wait();
        }
    }
}

fn decode_base64(s: &str) -> Vec<u8> {
    let (chunks, remainder) = s.as_bytes().as_chunks::<4>();
    assert!(remainder.is_empty());
    let b64 = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let total = chunks.len();
    let mut bytes = Vec::new();
    for (i, block) in chunks.iter().enumerate() {
        let padding = block.iter().rev().take_while(|&&b| b == b'=').count();
        assert!(padding <= 2 && (padding == 0 || i + 1 == total));
        let bits = block[..4 - padding].iter().fold(0u32, |bits, b| {
            (bits << 6) | b64.iter().position(|x| x == b).unwrap() as u32
        }) << (padding * 6);
        bytes.extend_from_slice(&bits.to_be_bytes()[1..4 - padding]);
    }
    bytes
}

fn rows() -> &'static (BTreeMap<String, Contract>, std::collections::BTreeSet<String>) {
    static CONTRACTS: OnceLock<(BTreeMap<String, Contract>, std::collections::BTreeSet<String>)> = OnceLock::new();
    CONTRACTS.get_or_init(|| support::contract_rows("mcp"))
}

fn contracts() -> &'static BTreeMap<String, Contract> {
    &rows().0
}

#[test]
fn every_mcp_fragment_row_passes() {
    for id in &rows().1 {
        contract(id);
    }
}

fn contract(id: &str) {
    let c = &contracts()[id];
    assert!(!c.calls.is_empty(), "{id}");
    let f = Fixture::new();
    let http = match c.fixture {
        FixtureKind::Tiny => None,
        FixtureKind::Signal => {
            expected::write_signal(&f);
            None
        }
        FixtureKind::Speech => {
            f.speech();
            None
        }
        FixtureKind::Transcript => {
            f.transcript();
            None
        }
        FixtureKind::Edited => {
            f.set_title(EDITED);
            None
        }
        FixtureKind::MissingMedia => {
            fs::rename(f.path("clip.mp4"), f.path("missing.mp4")).unwrap();
            None
        }
        FixtureKind::LintTimeline => {
            passed(f.output(&["--json", "source", "apply", "$project", "-"], Some(r#"
<timeline>
  <track id="picture">
    <clip id="first" src="source" start={0} end={0.75} muted />
    <clip id="overlap" src="source" start={0.5} end={1} muted />
    <clip id="later" src="source" start={2} end={6} muted />
  </track>
  <track id="captions" kind="caption">
    <caption id="outside" start={2} end={3} captionText="Out" captionPosition="center" transform={{x:5000}} />
  </track>
</timeline>
"#)));
            fs::rename(f.path("clip.mp4"), f.path("offline.mp4")).unwrap();
            None
        }
        FixtureKind::Web => Some(HttpFixture::new()),
        FixtureKind::Library => {
            f.json(&["project", "create", "Second parity project"]);
            let file = fs::File::open(f.project.join("project.json")).unwrap();
            let times = fs::FileTimes::new()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1));
            file.set_times(times).unwrap();
            None
        }
        FixtureKind::SourceFrames => {
            passed(run(
                std::process::Command::new("ffmpeg")
                    .args(["-nostdin", "-v", "error", "-ss", "2", "-i"])
                    .arg(f.path("clip.mp4"))
                    .args(["-frames:v", "1", "-update", "1"])
                    .arg(f.path("second.png")),
                None,
            ));
            f.json(&["media", "add", "$project", "still.png", "--id", "still"]);
            // File contents, not the suffix, determine the probed kind.
            fs::copy(f.path("still.png"), f.path("picture.data")).unwrap();
            passed(run(
                std::process::Command::new("ffmpeg")
                    .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=d=1"])
                    .arg("-i").arg(f.path("still.png"))
                    .args(["-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame",
                           "-c:v", "copy", "-disposition:v", "attached_pic"])
                    .arg(f.path("covered.mp3")),
                None,
            ));
            None
        }
    };
    let expand_path = |s: &str| {
        let s = f.expand(s);
        http.as_ref()
            .map_or_else(|| s.clone(), |http| http.expand(&s))
    };
    let expand = |v: &Value| {
        let mut args = f.expand_value(v);
        for v in args.as_object_mut().unwrap().values_mut() {
            if let Some(s) = v.as_str() {
                if s == "$edited_tsx" {
                    let before = f.tsx();
                    let edit = support::edit_printed_title(&before);
                    assert_ne!(edit, before);
                    *v = edit.into();
                } else if let Some(http) = &http {
                    *v = http.expand(s).into();
                }
            }
        }
        args
    };
    let mut session = Session::new(&f);
    let tools = session.request("tools/list", json!({}));
    for call in &c.calls {
        assert!(
            tools["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == call.tool),
            "{} is not advertised",
            call.tool
        );
        let before = fs::read(f.project.join("project.json")).unwrap();
        let result = session.request(
            "tools/call",
            json!({
                "name": call.tool, "arguments": expand(&call.arguments)
            }),
        );
        assert_eq!(result["isError"], false, "{}: {result}", call.tool);
        let blocks = result["content"].as_array().unwrap();
        assert_eq!(
            blocks.len(),
            call.content.len(),
            "{} returned unexpected content",
            call.tool
        );
        let mut images = BTreeMap::new();
        for (i, (item, want)) in blocks.iter().zip(&call.content).enumerate() {
            match want {
                Content::Json(fields) => {
                    assert_eq!(item["type"], "text");
                    assert_fields(
                        &parse_json(item["text"].as_str().unwrap()),
                        &support::expand_value(fields, &expand_path),
                    );
                }
                Content::Text(want) => {
                    assert_eq!(item["type"], "text");
                    let text = item["text"].as_str().unwrap();
                    assert!(text.contains(want), "expected {want:?}: {text}");
                }
                Content::Png {
                    width,
                    height,
                    matches_file,
                    differs_from,
                    silence_then_tone,
                    tiles,
                    samples,
                } => {
                    assert_eq!(item["type"], "image");
                    assert_eq!(item["mimeType"], "image/png");
                    let bytes = decode_base64(item["data"].as_str().unwrap());
                    let (w, h, pixels) = png_pixels(&bytes);
                    assert_eq!((w, h), (*width, *height));
                    if let Some(path) = matches_file {
                        let actual = fs::read(f.path(&expand_path(path))).unwrap();
                        assert_eq!(pixels, png_pixels(&actual).2, "image differs from {path}");
                    }
                    if let Some(other) = differs_from {
                        assert_ne!(
                            &pixels, &images[other],
                            "two requested frames have identical pixels"
                        );
                    }
                    if *silence_then_tone {
                        let w = w as usize;
                        let ink = |x| {
                            pixels
                                .chunks_exact(w * 4)
                                .filter(|row| row[x * 4..][..4] == [120, 200, 255, 255])
                                .count()
                        };
                        assert_eq!(ink(w / 2), 1, "center sample is silence");
                        assert!(ink(7 * w / 8) >= 4, "later sample contains the tone");
                    }
                    if let Some(tiles) = tiles {
                        expected::assert_tiles(&f, &bytes, tiles);
                    }
                    for Pixel { at: [x, y], rgb } in samples {
                        assert!(*x < w as usize && *y < h as usize);
                        let stride = pixels.len() / (w * h) as usize;
                        let offset = (*y * w as usize + *x) * stride;
                        assert_eq!(&pixels[offset..offset + 3], rgb, "PNG pixel at {x},{y}");
                    }
                    images.insert(i, pixels);
                }
            }
        }
        for effect in &call.effect {
            let assert = |actual: Value, want: &Value| {
                assert_fields(&actual, &support::expand_value(want, &expand_path));
            };
            match effect {
                Effect::Source(want) => assert(f.source(), want),
                Effect::Show { project, fields } => assert(f.json(&["show", project]), fields),
                Effect::Media(want) => assert(f.json(&["media", "ls", "$project"]), want),
                Effect::Probe { path, fields } => assert(ffprobe(&f.path(&f.expand(path))), fields),
                Effect::AudioLevels { path, fields } => assert(f.json(&[
                    "audio", "levels", "$project", f.path(path).to_str().unwrap(), "--points", "5"
                ]), fields),
                Effect::Copy { from, to } => assert_eq!(
                    fs::read(f.path(from)).unwrap(),
                    fs::read(f.path(&f.expand(to))).unwrap()
                ),
                Effect::Unchanged => {
                    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before)
                }
            }
        }
    }
    session.finish();
}

macro_rules! contracts {
    ($($name:ident => $id:literal),+ $(,)?) => {
        $(#[test] fn $name() { contract($id); })+
        #[test]
        fn every_mcp_row_has_an_exact_test() {
            assert_eq!(
                contracts().keys().filter(|id| !rows().1.contains(*id)).map(String::as_str).collect::<Vec<_>>(),
                { let mut ids = vec![$($id),+]; ids.sort_unstable(); ids },
            );
        }
    }
}

contracts! {
    contract_mcp_add_media => "mcp.add_media",
    contract_mcp_apply_timeline => "mcp.apply_timeline",
    contract_mcp_caption_from_transcript => "mcp.caption_from_transcript",
    contract_mcp_capture_web_page => "mcp.capture_web_page",
    contract_mcp_check_timeline => "mcp.check_timeline",
    contract_mcp_create_project => "mcp.create_project",
    contract_mcp_detect_scenes => "mcp.detect_scenes",
    contract_mcp_detect_silence => "mcp.detect_silence",
    contract_mcp_docs => "mcp.docs",
    contract_mcp_download_media => "mcp.download_media",
    contract_mcp_export_video => "mcp.export_video",
    contract_mcp_filmstrip => "mcp.filmstrip",
    contract_mcp_grab_frame => "mcp.grab_frame",
    contract_mcp_list_media => "mcp.list_media",
    contract_mcp_list_projects => "mcp.list_projects",
    contract_mcp_look => "mcp.look",
    contract_mcp_measure_loudness => "mcp.measure_loudness",
    contract_mcp_preview => "mcp.preview",
    contract_mcp_print_timeline => "mcp.print_timeline",
    contract_mcp_probe_media => "mcp.probe_media",
    contract_mcp_process_audio => "mcp.process_audio",
    contract_mcp_search_transcript => "mcp.search_transcript",
    contract_mcp_timeline_history => "mcp.timeline_history",
    contract_mcp_transcribe_media => "mcp.transcribe_media",
    contract_mcp_undo_timeline => "mcp.undo_timeline",
    contract_mcp_verify_timeline => "mcp.verify_timeline",
    contract_mcp_waveform_image => "mcp.waveform_image",
    contract_mcp_waveform_levels => "mcp.waveform_levels",
}

#[test]
fn mcp_screenshot_uses_the_requested_project_window_and_refuses_a_closed_project() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let before = f.source();
    let pid = std::process::id();
    let state = f.project.join(".plastic/app.json");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    fs::write(&state, json!({"pid": pid}).to_string()).unwrap();
    f.write("bin/swift", r#"#!/bin/bash
set -euo pipefail
[[ "$#" == 3 && "$1" == "$PLASTIC_HOME/tools/gui-proof/drive.swift" && "$2" == bounds && "$3" == "$PLASTIC_EXPECTED_PID" ]]
printf '10 20 16 12 734\n'
"#);
    f.write("bin/screencapture", r#"#!/bin/bash
set -euo pipefail
[[ "$#" == 4 && "$1" == -x && "$2" == -o && "$3" == -l734 ]]
/bin/cp -f -- "$PLASTIC_EXPECTED_PNG" "$4"
"#);
    for program in ["bin/swift", "bin/screencapture"] {
        fs::set_permissions(f.path(program), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let mut command = f.command();
    command.env("PATH", path)
        .env("PLASTIC_EXPECTED_PID", pid.to_string())
        .env("PLASTIC_EXPECTED_PNG", f.path("still.png"));
    let mut session = Session::start(command);
    let capture = |session: &mut Session| session.request("tools/call", json!({
        "name":"screenshot", "arguments":{"project": f.project}
    }));
    let reply = capture(&mut session);
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(parse_json(reply["content"][0]["text"].as_str().unwrap()),
        json!({"pid":pid,"window":734}));
    let image = &reply["content"][1];
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(decode_base64(image["data"].as_str().unwrap()), fs::read(f.path("still.png")).unwrap());

    fs::remove_file(state).unwrap();
    let rejected = capture(&mut session);
    assert_eq!(rejected["isError"], true, "{rejected}");
    let content = rejected["content"].as_array().unwrap();
    assert_eq!(content.len(), 1);
    assert!(content[0]["text"].as_str().unwrap().contains(
        &format!("Project {} is not open in a window; run `plastic app open` first", f.project.display())
    ));
    assert_eq!(f.source(), before);
    session.finish();
}

#[test]
fn mcp_grab_frame_caps_transparent_pngs_without_changing_the_cli_export() {
    const BASE64_BUDGET: usize = 4 * 1024 * 1024;
    let f = Fixture::new();
    let (width, height) = (2_400, 1_200);
    let mut seed = 0x9e37_79b9u32;
    let pixels: Vec<_> = (0..height)
        .flat_map(|_| 0..width)
        .flat_map(|x| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            [seed as u8, (seed >> 8) as u8, (seed >> 16) as u8, if x < width / 2 { 35 } else { 255 }]
        })
        .collect();
    {
        let mut encoder = png::Encoder::new(fs::File::create(f.path("alpha.png")).unwrap(), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    }
    let original = fs::read(f.path("alpha.png")).unwrap();
    f.json(&["media", "add", "$project", "alpha.png", "--id", "alpha"]);
    f.json(&["media", "grab", "$project", "alpha", "--out", "cli.png"]);
    let cli = fs::read(f.path("cli.png")).unwrap();
    assert!(cli.len().div_ceil(3) * 4 > BASE64_BUDGET);
    let (w, h, rgba) = png_pixels(&cli);
    assert_eq!((w, h, rgba[3]), (width, height, 35));

    let mut server = Session::new(&f);
    let grab = |server: &mut Session, size: Option<u32>| {
        let mut args = json!({"project":f.project,"media":"alpha"});
        if let Some(size) = size {
            args["width"] = json!(size);
        }
        server.request("tools/call", json!({"name":"grab_frame","arguments":args}))
    };
    let reply = grab(&mut server, None);
    assert_eq!(reply["isError"], false);
    let report = parse_json(reply["content"][0]["text"].as_str().unwrap());
    assert_eq!(report["width"], width);
    assert_eq!(report["height"], height);
    let image = &reply["content"][1];
    assert_eq!(image["mimeType"], "image/png");
    let data = image["data"].as_str().unwrap();
    assert!(data.len() <= BASE64_BUDGET, "MCP frame used {} base64 bytes", data.len());
    let (w, h, rgba) = png_pixels(&decode_base64(data));
    assert!(w < width && h < height, "frame was not downscaled: {w}x{h}");
    assert!(w.abs_diff(h * 2) <= 1, "aspect ratio changed to {w}x{h}");
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    assert_eq!(rgba[3], 35);
    assert_eq!(rgba[((w - 1) * 4 + 3) as usize], 255);

    let resized = grab(&mut server, Some(40));
    assert_eq!(resized["isError"], false);
    f.json(&["media", "grab", "$project", "alpha", "--width", "40", "--out", "small.png"]);
    assert_eq!(
        decode_base64(resized["content"][1]["data"].as_str().unwrap()),
        fs::read(f.path("small.png")).unwrap()
    );
    let one = grab(&mut server, Some(1));
    assert_eq!(one["isError"], false);
    let (w, h, pixels) = png_pixels(&decode_base64(one["content"][1]["data"].as_str().unwrap()));
    assert_eq!((w, h, pixels.len()), (1, 1, 4));
    let invalid = grab(&mut server, Some(0));
    assert_eq!(invalid["isError"], true);
    assert!(invalid["content"][0]["text"].as_str().unwrap().contains("width must be a positive integer"));
    let too_wide = grab(&mut server, Some(8193));
    assert_eq!(too_wide["isError"], true);
    assert!(too_wide["content"][0]["text"].as_str().unwrap().contains("exceeds 8192 pixels per side"));
    server.finish();

    assert_eq!(fs::read(f.path("alpha.png")).unwrap(), original);
    f.json(&["media", "grab", "$project", "alpha", "--out", "cli-after.png"]);
    assert_eq!(fs::read(f.path("cli-after.png")).unwrap(), cli);
}

#[test]
fn mcp_look_past_24_frames_needs_a_sheet_and_tiles_them() {
    let f = Fixture::new();
    let mut session = Session::new(&f);
    let call = |extra: Value| {
        let mut arguments = json!({ "project": f.project, "range": [0.0, 2.9], "every": 0.05, "width": 160 });
        arguments.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({ "name": "look", "arguments": arguments })
    };
    let refused = session.request("tools/call", call(json!({})));
    assert_eq!(refused["isError"], true);
    let text = refused["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("at most 24") && text.contains("sheet"), "{text}");

    let sheet = f.path("sweep.jpg");
    let reply = session.request("tools/call", call(json!({ "sheet": sheet })));
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(reply["structuredContent"]["frames"].as_array().unwrap().len(), 59);
    // 59 frames tile into three sheets of at most 24.
    for name in ["sweep.jpg", "sweep-2.jpg", "sweep-3.jpg"] {
        assert!(f.path(name).is_file(), "{name}");
    }
    assert!(!f.path("sweep-4.jpg").exists());
    session.finish();
}

#[test]
fn mcp_look_honors_out_width_validates_paths_and_reports_frame_time() {
    let f = Fixture::new();
    f.json(&["project", "canvas", "$project", "--width", "640", "--height", "360"]);
    f.json(&["media", "add", "$project", "still.png", "--id", "still", "--no-copy"]);
    let registered = plastic_core::model::Project::load(&f.project)
        .unwrap()
        .media_path(&f.project, "still")
        .unwrap();
    let still_before = fs::read(&registered).unwrap();
    let mut session = Session::new(&f);
    let mut look = |args: Value| {
        let mut arguments = json!({ "project": f.project });
        arguments.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        session.request("tools/call", json!({ "name": "look", "arguments": arguments }))
    };

    let scaled = look(json!({ "at": [0.5], "out": f.path("frames-160"), "width": 160 }));
    assert_eq!(scaled["isError"], false, "{scaled}");
    let frame_path = scaled["structuredContent"]["frames"][0]["frame"].as_str().unwrap();
    let (w, h, _) = png_pixels(&fs::read(frame_path).unwrap());
    assert_eq!((w, h), (160, 90), "out with explicit width must scale written PNGs");

    let bad_ext = look(json!({ "at": [0.5], "sheet": f.path("bad.webp"), "out": f.path("frames") }));
    assert_eq!(bad_ext["isError"], true, "{bad_ext}");
    assert!(!f.path("frames").exists(), "invalid sheet path must fail before creating out directory");

    let state_out = look(json!({ "at": [0.5], "out": f.project.join(".plastic/frames") }));
    assert_eq!(state_out["isError"], true, "{state_out}");
    assert!(!f.project.join(".plastic/frames").exists());
    let file_out = look(json!({ "at": [0.5], "out": f.project.join("project.json") }));
    assert_eq!(file_out["isError"], true, "{file_out}");
    let state_sheet = look(json!({ "at": [0.5], "sheet": f.project.join(".PLASTIC/sheet.jpg") }));
    assert_eq!(state_sheet["isError"], true, "{state_sheet}");

    assert!(!f.path("newsub").exists());
    let nested = look(json!({ "at": [0.5], "sheet": f.path("newsub/sweep.jpg") }));
    assert_eq!(nested["isError"], false, "{nested}");
    assert!(f.path("newsub/sweep.jpg").is_file());

    let overwrite = look(json!({ "at": [0.5], "sheet": &registered }));
    assert_eq!(overwrite["isError"], true, "{overwrite}");
    assert_eq!(fs::read(&registered).unwrap(), still_before, "registered project media must not be overwritten");

    let inline = look(json!({ "at": [0.54], "width": 80 }));
    assert_eq!(inline["isError"], false, "{inline}");
    assert_eq!(inline["structuredContent"]["frames"][0]["at"], 0.54);
    assert_eq!(inline["structuredContent"]["frames"][0]["frame_time"], 0.5);

    let against = look(json!({ "at": [0.54], "against": f.path("still.png") }));
    assert_eq!(against["isError"], false, "{against}");
    assert_eq!(against["structuredContent"]["frames"][0]["at"], 0.54);
    assert_eq!(against["structuredContent"]["frames"][0]["frame_time"], 0.5);

    session.finish();
}

#[test]
fn mcp_look_caps_combined_inline_sheets_within_image_budget() {
    const IMAGE_BUDGET: usize = 3 * 1024 * 1024;
    let f = Fixture::new();
    let (w, h) = (480u32, 270u32);
    let mut seed = 0x9e37_79b9u32;
    let pixels: Vec<u8> = (0..w * h * 3).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as u8
    }).collect();
    {
        let mut encoder = png::Encoder::new(fs::File::create(f.path("noise.png")).unwrap(), w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    }
    let mut canvas = f.source();
    canvas["project"]["canvas"]["width"] = json!(w);
    canvas["project"]["canvas"]["height"] = json!(h);
    f.write("canvas.json", &canvas.to_string());
    f.json(&["source", "apply", "$project", "canvas.json"]);
    f.write("noisy.tsx", r#"<timeline><track kind="video"><image id="noise" src="./noise.png" start={0} end={4} /></track></timeline>"#);
    f.json(&["source", "apply", "$project", "noisy.tsx"]);

    let at: Vec<f64> = (0..72).map(|i| i as f64 / 24.0).collect();
    let mut session = Session::new(&f);
    let reply = session.request("tools/call", json!({
        "name": "look",
        "arguments": { "project": f.project, "at": at, "sheet": f.path("noisy.png") }
    }));
    assert_eq!(reply["isError"], false, "{reply}");
    assert_eq!(reply["structuredContent"]["frames"].as_array().unwrap().len(), 72);
    let disk_total: usize = ["noisy.png", "noisy-2.png", "noisy-3.png"].iter()
        .map(|name| fs::metadata(f.path(name)).unwrap().len() as usize)
        .sum();
    assert!(disk_total > IMAGE_BUDGET, "fixture sheets only used {disk_total} bytes on disk");
    assert!(!f.path("noisy-4.png").exists());
    let images: Vec<_> = reply["content"].as_array().unwrap().iter()
        .filter(|entry| entry["type"] == "image")
        .collect();
    assert_eq!(images.len(), 3, "expected 3 inline sheets");
    let mut raw_total = 0usize;
    for img in images {
        assert_eq!(img["mimeType"], "image/png");
        let raw = decode_base64(img["data"].as_str().unwrap());
        let (iw, ih, _) = png_pixels(&raw);
        assert!(iw > 0 && ih > 0);
        raw_total += raw.len();
    }
    assert!(raw_total <= IMAGE_BUDGET, "inline sheets used {raw_total} raw bytes, exceeding {IMAGE_BUDGET}");
    session.finish();
}
