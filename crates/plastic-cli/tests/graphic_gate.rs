use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const BAD: &str = "export default function Graphic(_input) { return <div>{Math.random()}</div>; }";
const GOOD: &str = "export default function Graphic(_input) { return <div>Good</div>; }";
const THROWS: &str = "export default function G({ time }) { if (time > 0.5) throw new Error('boom-at-draw'); return <div>Before</div>; }";
const STATEFUL: &str = "import { MathUtils } from 'three'; export default function G(_input) { return <div>{MathUtils.seededRandom(undefined)}</div>; }";
const BLANK: &str = "export default function G(_input) { return null; }";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("plastic-graphic-gate-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("edit.plastic")).unwrap();
        Self(dir)
    }

    fn project_path(&self) -> PathBuf { self.0.join("edit.plastic") }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().into()
    }

    fn save(&self, model: &Value) {
        self.write("edit.plastic/project.json", serde_json::to_vec(model).unwrap());
    }

    fn bytes(&self) -> Vec<u8> { std::fs::read(self.project_path().join("project.json")).unwrap() }

    fn source(&self, candidate: &Value) -> String {
        self.write("candidate.json", serde_json::to_vec(candidate).unwrap())
    }

    fn png(&self, name: &str, size: u32) -> String {
        let path = self.0.join(name);
        let mut writer = png::Encoder::new(std::fs::File::create(&path).unwrap(), size, size);
        writer.set_color(png::ColorType::Rgba);
        writer.write_header().unwrap().write_image_data(&vec![255; (size * size * 4) as usize]).unwrap();
        path.to_str().unwrap().into()
    }

    fn cli(&self, args: &[&str]) -> Output { self.command().args(args).output().unwrap() }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_plastic"));
        command.current_dir(&self.0).env("PLASTIC_CODE_CACHE", self.0.join("cache"));
        command
    }

    fn apply(&self, candidate: &Value) -> Output {
        self.command().args(["source", "apply"]).arg(self.project_path()).arg(self.source(candidate)).output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn media(source: &str) -> Value {
    json!({"name":"title", "path":"", "type":"code", "width":32, "height":32, "source":source})
}

fn model() -> Value {
    json!({"format":"plastic-project", "version":1, "project":{
        "id":"fixture", "name":"Fixture", "canvas":{"width":32,"height":32,"fps":30,"sample_rate":48000},
        "media":{}, "tracks":[{"id":"v","name":"Graphics","kind":"video","visible":true,"muted":false,"items":[]}]
    }})
}

const SHADER: &str = "void main() { fragColor = vec4(tint, 1.0); }";
const BROKEN_SHADER: &str = "void broken() {}";

fn shader_model(source: &str) -> Value {
    let mut p = model();
    p["project"]["tracks"][0]["items"] = json!([{
        "id":"tint", "name":"Tint", "type":"shader", "start":0, "end":705600000,
        "source":source, "params":{"tint":[0.0, 1.0, 0.0]}
    }]);
    p
}

fn shader_refusal(r: Output) {
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(!r.status.success() && err.contains("shader tint") && err.contains("wrapped GLSL:"), "{r:?}");
}

#[test]
fn shader_edits_are_atomic_across_json_tsx_mcp_patch_and_undo() {
    use std::io::Write as _;
    use std::process::Stdio;

    let f = Fixture::new();
    f.save(&shader_model(SHADER));
    let p = f.project_path();
    let p = p.to_str().unwrap();
    let before = f.bytes();
    let history = || f.cli(&["history", p, "--json"]).stdout;
    let old_history = history();
    let candidate = f.source(&shader_model(BROKEN_SHADER));
    let checked = f.cli(&["source", "check", p, &candidate, "--json"]);
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert!(report["problems"][0].as_str().unwrap().contains("Unknown function 'plastic_effect_main'"));
    shader_refusal(f.cli(&["source", "apply", p, &candidate]));

    let tsx = String::from_utf8(f.cli(&["source", "print", p, "--tsx"]).stdout).unwrap();
    let bad = tsx.replace(SHADER, BROKEN_SHADER);
    assert_ne!(bad, tsx);
    let file = f.write("timeline.tsx", &bad);
    let checked = f.cli(&["source", "check", p, &file, "--json"]);
    let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert!(report["shaders"][0].as_str().unwrap().contains("shader tint"));
    shader_refusal(f.cli(&["source", "apply", p, &file]));

    let mut mcp = f.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    {
        let mut stdin = mcp.stdin.take().unwrap();
        for (i, name) in ["check_timeline", "apply_timeline"].into_iter().enumerate() {
            writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":i,"method":"tools/call",
                "params":{"name":name,"arguments":{"project":p,"source":bad}}})).unwrap();
        }
    }
    let replies = mcp.wait_with_output().unwrap();
    let text = String::from_utf8(replies.stdout).unwrap();
    let results: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let check: Value = serde_json::from_str(results[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(check["ok"], false);
    assert!(check["shaders"][0].as_str().unwrap().contains("shader tint"));
    assert_eq!(results[1]["result"]["isError"], true);
    assert!(results[1]["result"]["content"][0]["text"].as_str().unwrap().contains("shader tint"));

    let patch = json!({"source": BROKEN_SHADER});
    let ops = f.write("patch.json", json!([{"op":"patch", "item":"tint", "set":patch}]).to_string());
    shader_refusal(f.cli(&["edit", p, "--ops", &ops, "--dry-run"]));
    shader_refusal(f.cli(&["edit", p, "--ops", &ops]));
    shader_refusal(f.cli(&["set", p, "tint", &patch.to_string()]));
    shader_refusal(f.cli(&["set", p, "tint", r#"{"params":{"tint":[0.0]}}"#]));
    assert_eq!(f.bytes(), before);
    assert_eq!(history(), old_history);
    let printed = String::from_utf8(f.cli(&["source", "print", p, "--tsx"]).stdout).unwrap();
    let (header, rest) = printed.split_once("// diagnostics:\n").unwrap();
    let (diagnostics, timeline) = rest.split_once("\n\nexport default (").unwrap();
    assert!(diagnostics.lines().any(|line| line.starts_with("// ! error: shader tint:")), "{diagnostics}");
    assert_eq!(format!("{header}// diagnostics: none\n\nexport default ({timeline}"), tsx);

    f.save(&shader_model(BROKEN_SHADER));
    shader_refusal(f.cli(&["set", p, "tint", r#"{"params":{"tint":[1.0,0.0,0.0]}}"#]));
    let title = f.write("rename.json", r#"[{"op":"patch","item":"tint","set":{"name":"Still invalid"}}]"#);
    assert!(f.cli(&["edit", p, "--ops", &title]).status.success(), "unrelated legacy edits should not lint");
    assert!(f.apply(&shader_model(SHADER)).status.success());
    let (fixed, repaired_history) = (f.bytes(), history());
    shader_refusal(f.cli(&["undo", p]));
    assert_eq!(f.bytes(), fixed);
    assert_eq!(history(), repaired_history);
}

#[test]
fn active_legacy_shader_blocks_delivery_including_cached_preview_and_look() {
    use std::io::Write as _;
    use std::process::Stdio;

    let f = Fixture::new();
    f.save(&shader_model(SHADER));
    let p = f.project_path();
    let p = p.to_str().unwrap();
    let out = f.write("existing.mp4", "original output");
    let looked = f.cli(&["look", p, "--at", "0.5", "--out", f.0.to_str().unwrap()]);
    assert!(looked.status.success(), "{looked:?}");
    let png = std::fs::File::open(f.0.join("frame-0.500.png")).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(png)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    assert_eq!(&pixels[0..4], &[0, 255, 0, 255]);
    let preview = f.cli(&["preview", p, "--to", "1", "--out", &out]);
    assert!(preview.status.success(), "{preview:?}");
    let existing = std::fs::read(&out).unwrap();

    f.save(&shader_model(BROKEN_SHADER));
    let verify = f.cli(&["verify", p, "--json"]);
    assert!(!verify.status.success(), "{verify:?}");
    let report: Value = serde_json::from_slice(&verify.stdout).unwrap();
    let finding = &report["findings"][0];
    assert_eq!(finding["item"], "tint");
    assert_eq!(finding["severity"], "error");
    assert!(finding["message"].as_str().unwrap().contains("wrapped GLSL:"));
    shader_refusal(f.cli(&["render", p, "--out", &out]));
    shader_refusal(f.cli(&["preview", p, "--out", &out]));
    let mut mcp = f.command().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    writeln!(mcp.stdin.take().unwrap(), "{}", json!({
        "jsonrpc":"2.0", "id":0, "method":"tools/call","params":{"name":"preview","arguments":{"project":p}}
    })).unwrap();
    let reply = mcp.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&reply.stdout).unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(reply["result"]["content"][0]["text"].as_str().unwrap().contains("shader tint"));
    assert!(!f.project_path().join(".plastic/preview.mp4").exists());
    let frames = f.0.join("bad-look");
    shader_refusal(f.cli(&["look", p, "--at", "0.5", "--out", frames.to_str().unwrap()]));
    assert!(!frames.join("frame-0.500.png").exists());
    assert_eq!(std::fs::read(&out).unwrap(), existing);

    let mut later = shader_model(SHADER);
    later["project"]["tracks"][0]["items"].as_array_mut().unwrap().push(json!({
        "id":"tint-later", "name":"Tint Later", "type":"shader", "start":1411200000, "end":2116800000,
        "source":BROKEN_SHADER
    }));
    f.save(&later);
    assert_eq!(std::fs::read(&out).unwrap(), existing);
    let failed = f.0.join("mixed-look");
    shader_refusal(f.cli(&["look", p, "--at", "0.5,2.5", "--out", failed.to_str().unwrap()]));
    assert!(!failed.join("frame-0.500.png").exists(), "a rejected look wrote part of its output");
}

#[test]
fn delivery_ignores_invalid_shaders_that_do_not_draw() {
    let f = Fixture::new();
    let project = f.project_path();
    let p = project.to_str().unwrap();
    let out = f.0.join("range.mp4");
    let out = out.to_str().unwrap();
    let looks = f.0.join("look");
    let looks = looks.to_str().unwrap();
    let mut candidate = shader_model(SHADER);
    candidate["project"]["tracks"].as_array_mut().unwrap().push(json!({
        "id":"legacy", "name":"Legacy effects", "kind":"video", "visible":true, "muted":true,
        "items":[{"id":"tint-later", "name":"Tint Later", "type":"shader", "start":"2s", "end":"3s", "source":BROKEN_SHADER}]
    }));
    f.save(&candidate);
    let deliver = || {
        for command in ["render", "preview"] {
            let result = f.cli(&[command, p, "--to", "1", "--out", out]);
            assert!(result.status.success(), "{command}: {}", String::from_utf8_lossy(&result.stderr));
        }
        let result = f.cli(&["look", p, "--at", "0.5", "--out", looks]);
        assert!(result.status.success(), "{result:?}");
    };
    deliver();
    shader_refusal(f.cli(&["look", p, "--at", "3", "--out", looks]));

    candidate["project"]["tracks"][1]["items"][0]["start"] = json!("0s");
    f.save(&candidate);
    for command in ["render", "preview"] {
        shader_refusal(f.cli(&[command, p, "--to", "1", "--out", out]));
    }
    candidate["project"]["tracks"][1]["items"][0]["hidden"] = json!(true);
    f.save(&candidate);
    deliver();
    candidate["project"]["tracks"][1]["items"][0]["hidden"] = json!(false);
    candidate["project"]["tracks"][1]["visible"] = json!(false);
    f.save(&candidate);
    deliver();
    assert!(!f.cli(&["verify", p, "--json"]).status.success(), "verify must still find the legacy shader");
}

#[test]
fn oversized_shader_uniforms_return_an_error_instead_of_panicking() {
    let f = Fixture::new();
    let project = f.project_path();
    let p = project.to_str().unwrap();
    let mut candidate = shader_model("void main() { fragColor = p4094; }");
    candidate["project"]["tracks"][0]["items"][0]["params"] = (0..4095)
        .map(|n| (format!("p{n:04}"), json!([0.0, 1.0, 0.0, 1.0])))
        .collect::<serde_json::Map<_, _>>().into();
    f.save(&candidate);
    let out = f.0.join("look");
    let out = out.to_str().unwrap();
    let verify = f.cli(&["verify", p, "--json"]);
    let report: Value = serde_json::from_slice(&verify.stdout).unwrap();
    assert_eq!(report["ok"], false);
    let message = "shader uniform block requires 65552 bytes; limit is 65536";
    assert!(report["findings"][0]["message"].as_str().unwrap().contains(message));
    let look = f.cli(&["look", p, "--at", "0", "--out", out]);
    assert_eq!(look.status.code(), Some(1), "{look:?}");
    assert!(String::from_utf8_lossy(&look.stderr).contains(message), "{look:?}");
    assert!(!std::path::Path::new(out).exists());
}

#[test]
fn bundle_import_only_writes_when_the_shader_compiles() {
    let f = Fixture::new();
    std::fs::create_dir(f.0.join("from.bundle")).unwrap();
    let mut original = json!({
        "format":plastic_core::format_ids::BUNDLE_FORMAT, "version":1, "media":[],
        "project":{"id":"p", "name":"P", "aspectRatio":"16:9", "media":[],
            "tracks":[{"id":"v", "name":"Video", "type":"video", "order":0}],
            "timelineItems":[{"id":"tint", "type":"shader", "trackId":"v", "startTime":0, "endTime":1,
                "shaderComposition":{"source":BROKEN_SHADER, "params":{"tint":[0.0,1.0,0.0]}}}]}
    });
    let source = f.write("from.bundle/project.json", original.to_string());
    let bundle = f.0.join("from.bundle");
    let out = f.0.join("imported.plastic");
    let import = || f.cli(&["import", bundle.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    shader_refusal(import());
    assert!(!out.exists());
    assert_eq!(std::fs::read_to_string(source).unwrap(), original.to_string());

    original["project"]["timelineItems"][0]["shaderComposition"]["source"] = json!(SHADER);
    f.write("from.bundle/project.json", original.to_string());
    let result = import();
    assert!(result.status.success(), "{result:?}");
    let saved: Value = serde_json::from_slice(&std::fs::read(out.join("project.json")).unwrap()).unwrap();
    assert_eq!(saved["project"]["tracks"][0]["items"][0]["source"], SHADER);
}

fn item(pending: bool) -> Value {
    json!({"id":"item", "name":"Title", "type":"code", "media":"title", "start":0, "end":705600000,
        "src_in":0, "look":plastic_core::model::Look::default(), "hidden":pending,
        "unsupported":if pending { json!({"pending":true}) } else { json!({}) }})
}

fn check_error(output: Output, id: &str) {
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success() && err.contains(&format!("graphic {id}")) && err.contains(": [nondeterministic-random]") && err.contains("Math.random"), "{output:?}");
}

#[test]
fn source_draw_gate_refuses_throws_and_render_history_without_saving() {
    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media(GOOD);
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    f.save(&candidate);
    let path = f.project_path();
    let p = path.to_str().unwrap();
    let tsx = String::from_utf8(f.cli(&["source", "print", p, "--tsx"]).stdout).unwrap();
    let history = f.cli(&["history", p, "--json"]).stdout;
    let before = f.bytes();
    for (source, reason) in [
        ("export default function G({ time }) { if (time > 0.5) throw new Error('boom-at-draw'); return <div/>; }", "boom-at-draw"),
        (STATEFUL, "nondeterministic-render"),
    ] {
        candidate["project"]["media"]["title"]["source"] = json!(source);
        let files = [
            (f.source(&candidate), "problems"),
            (f.write("candidate.tsx", tsx.replace(GOOD, source)), "graphics"),
        ];
        for (file, key) in files {
            let output = f.cli(&["source", "check", p, &file, "--json"]);
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["ok"], false, "{report}");
            let message = report[key][0].as_str().unwrap();
            assert!(message.contains("item item") && message.contains(" at ") && message.contains(reason), "{message}");
            let output = f.cli(&["source", "apply", p, &file]);
            assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains(reason), "{output:?}");
        }
    }
    assert_eq!(f.bytes(), before);
    assert_eq!(f.cli(&["history", p, "--json"]).stdout, history);
}

#[test]
fn a_graphic_transparent_at_every_sample_still_saves() {
    // A brief flash can fall between the save samples; transparent output is not an error.
    let f = Fixture::new();
    f.save(&model());
    for source in [BLANK, "export default function G({time}) { return Math.abs(time - 0.25) < 0.02 ? <div>Flash</div> : null; }"] {
        let mut candidate = model();
        candidate["project"]["media"]["title"] = media(source);
        candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
        let result = f.apply(&candidate);
        assert!(result.status.success(), "{result:?}");
        assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["media"]["title"]["source"], source);
    }
}

#[test]
fn time_driven_graphic_can_be_transparent_between_painted_frames() {
    let f = Fixture::new();
    f.save(&model());
    let mut candidate = model();
    let source = "export default function G({time}) { return time > 0.4 && time < 0.6 ? null : <div style={{opacity: Math.min(1,time*6)}}>Title</div>; }";
    candidate["project"]["media"]["title"] = media(source);
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    let result = f.apply(&candidate);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["media"]["title"]["source"], source);
}

#[test]
fn handoff_gate_accepts_project_images_video_and_deterministic_canvas_graphics() {
    let f = Fixture::new();
    f.save(&model());
    let mut candidate = model();
    let video = f.0.join("plate.mp4");
    assert!(Command::new("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i","testsrc2=s=32x32:r=30:d=1","-c:v","libx264"]).arg(&video).status().unwrap().success());
    candidate["project"]["media"]["image"] = json!({"name":"Image","path":f.png("plate.png", 32),"type":"image","width":32,"height":32});
    candidate["project"]["media"]["video"] = json!({"name":"Video","path":video,"type":"video","width":32,"height":32,"duration":"1s","has_audio":false});
    for (n, (id, source)) in [
        ("assets", r#"export default function G({ time, assets }) {
          return <div><img src={assets.plate.url} width={32} height={32}/><img src={assets.mark.url} width={8}
            height={8} style={{ position: "absolute", left: time * 8 }}/>
            <span style={{ position: "absolute", top: 0, fontFamily: "Inter, sans-serif", fontWeight: 700 }}>G</span></div>;
        }"#),
        ("scene", r##"import { Canvas } from "@react-three/fiber";
          export default function G({ time }) {
            return <Canvas camera={{position:[Math.sin(time),0,5],lookAt:[0,0,0]}}>
              <mesh rotation={[0,time,0]}><boxGeometry args={[2,2,2]}/><meshBasicMaterial color="#ff0000"/></mesh>
            </Canvas>;
          }"##),
        ("sketch", r#"import { Sketch } from "@plastic/p5";
          export default function G({ time }) {
            return <Sketch draw={(p) => { p.background(15); p.fill(220); p.circle(12 + time * 8, 16, 8); }}/>;
          }"#),
        ("lottie", r##"import { Lottie } from "@plastic/lottie";
          export default function G({ time }) {
            const position = {a:0,k:[16,16,0]};
            const layer = { ty:1, ind:1, nm:"red", sw:12, sh:12, sc:"#ff0000", ip:0, op:30, st:0, sr:1,
              ks:{o:{a:0,k:100},r:{a:0,k:0},p:position,a:{a:0,k:[6,6,0]},s:{a:0,k:[100,100,100]}} };
            return <Lottie time={time} animationData={{v:"5.7.0",fr:30,ip:0,op:30,w:32,h:32,assets:[],layers:[layer]}}/>;
          }"##),
    ].into_iter().enumerate() {
        candidate["project"]["media"][id] = media(source);
        let mut placed = item(false);
        placed["id"] = json!(id);
        placed["media"] = json!(id);
        placed["start"] = json!(format!("{n}s"));
        placed["end"] = json!(format!("{}s", n + 1));
        candidate["project"]["tracks"][0]["items"].as_array_mut().unwrap().push(placed);
    }
    candidate["project"]["media"]["assets"]["assets"] = json!({"plate":{"media":"video","in":0.3,"loop":true},"mark":"image"});
    let result = f.apply(&candidate);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(serde_json::from_slice::<Value>(&result.stdout).unwrap()["items"], 4);
}

#[test]
fn subframe_graphic_samples_the_visible_end_with_source_offset() {
    let f = Fixture::new();
    f.save(&model());
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media("export default function G({time}) { if (time <= 1) throw new Error('not a displayed frame'); return <div>Title</div>; }");
    let mut placed = item(false);
    placed["start"] = json!(1);
    placed["end"] = json!(23520000);
    placed["src_in"] = json!("1s");
    candidate["project"]["tracks"][0]["items"] = json!([placed]);
    // Keep the export range open past the code item's end.
    let mut next = item(false);
    next["id"] = json!("later");
    next["start"] = json!("1s");
    next["end"] = json!("2s");
    next["src_in"] = json!("2s");
    candidate["project"]["tracks"][0]["items"].as_array_mut().unwrap().push(next);
    let result = f.apply(&candidate);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["tracks"][0]["items"][0]["end"], 23520000);
}

#[test]
fn verify_draws_each_placed_range_but_unrelated_edits_do_not() {
    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media(THROWS);
    let mut early = item(false);
    early["end"] = json!("0.4s");
    let mut late = early.clone();
    late["id"] = json!("later");
    late["start"] = json!("1s");
    late["end"] = json!("1.4s");
    late["src_in"] = json!("1s");
    candidate["project"]["tracks"][0]["items"] = json!([early, late]);
    f.save(&candidate);
    let path = f.project_path();
    let p = path.to_str().unwrap();
    let output = f.cli(&["verify", p, "--json"]);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["ok"], false, "{report}");
    let errors: Vec<_> = report["findings"].as_array().unwrap().iter()
        .filter(|finding| finding["severity"] == "error").collect();
    assert_eq!(errors.len(), 1, "{report}");
    assert_eq!(errors[0]["item"], "later");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("1.") && message.contains("boom-at-draw"), "{message}");

    let output = f.cli(&["set", p, "later", r#"{"name":"Renamed only"}"#]);
    assert!(output.status.success(), "{output:?}");
    let saved: Value = serde_json::from_slice(&f.bytes()).unwrap();
    assert_eq!(saved["project"]["tracks"][0]["items"][1]["name"], "Renamed only");
    let output = f.cli(&["set", p, "item", r#"{"end":"0.9s"}"#]);
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("boom-at-draw"), "{output:?}");
}

/// Counts the Node processes behind each command. It runs a copy of the renderer and the browser, so tests can edit them.
struct Memory { f: Fixture, chrome: String }

impl Memory {
    fn new() -> Self {
        let f = Fixture::new();
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let resolver = repo.join("tools/code-render/browser.mjs");
        let browser = Command::new("node").arg(resolver).arg("--resolve").output().unwrap();
        let browser = PathBuf::from(String::from_utf8(browser.stdout).unwrap().trim());
        for dir in ["root/tools", "root/assets", "home/Library/Fonts", "bin"] {
            std::fs::create_dir_all(f.0.join(dir)).unwrap();
        }
        for (from, to) in [
            (repo.join("tools/code-render"), "root/tools/code-render"),
            (repo.join("tools/format-ids.mjs"), "root/tools/format-ids.mjs"),
            (repo.join("assets/fonts"), "root/assets/fonts"),
            (browser.parent().unwrap().into(), "browser"),
        ] {
            assert!(Command::new("/bin/cp").arg("-Rc").arg(from).arg(f.0.join(to)).status().unwrap().success());
        }
        let chrome = f.0.join("browser").join(browser.file_name().unwrap()).to_str().unwrap().into();
        let node = f.write("bin/node", "#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$NODE_LOG\"\nPATH=\"$REAL_PATH\" exec node \"$@\"\n");
        std::fs::set_permissions(node, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self { f, chrome }
    }

    /// Whether the command succeeded, how many graphics it linted, how many renderers it started, and what it said.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> (bool, usize, usize, String) {
        self.run_bin(env!("CARGO_BIN_EXE_plastic"), args, env)
    }

    fn run_bin(&self, bin: &str, args: &[&str], env: &[(&str, &str)]) -> (bool, usize, usize, String) {
        let log = self.f.0.join("node-log");
        std::fs::write(&log, "").unwrap();
        let real_path = std::env::var_os("PATH").unwrap();
        let path = std::env::join_paths(std::iter::once(self.f.0.join("bin")).chain(std::env::split_paths(&real_path))).unwrap();
        let output = Command::new(bin).current_dir(&self.f.0).env("PLASTIC_CODE_CACHE", self.f.0.join("cache")).args(args)
            .env("PATH", path).env("REAL_PATH", &real_path).env("NODE_LOG", &log).env("PLASTIC_CODE_WORKERS", "1")
            .env("PLASTIC_HOME", self.f.0.join("root")).env("HOME", self.f.0.join("home")).env("PLASTIC_CHROME", &self.chrome)
            .envs(env.iter().copied()).output().unwrap();
        let log = std::fs::read_to_string(&log).unwrap();
        let runs = |script: &str| log.lines().filter(|line| line.ends_with(script)).count();
        let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        (output.status.success(), runs("/lint.mjs"), runs("/render.mjs"), text)
    }

    fn verify(&self) -> (bool, usize, usize, String) {
        self.run(&["verify", "edit.plastic", "--json"], &[])
    }

    #[track_caller]
    fn expect(&self, why: &str, lints: usize, renderers: usize) {
        let result = self.verify();
        assert_eq!((result.0, result.1, result.2), (true, lints, renderers), "{why}: {}", result.3);
    }

    /// Appends a harmless byte, but keeps the modified time.
    fn touch(&self, file: &str) {
        let path = self.f.0.join(file);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut file = std::fs::File::options().append(true).open(path).unwrap();
        std::io::Write::write_all(&mut file, b"\n").unwrap();
        file.set_modified(modified).unwrap();
    }
}

fn placed(source: &str) -> Value {
    let mut project = model();
    project["project"]["media"]["title"] = media(source);
    project["project"]["tracks"][0]["items"] = json!([item(false)]);
    project
}

#[test]
fn verify_checks_an_unchanged_graphic_again_only_when_something_it_uses_changed() {
    let m = Memory::new();
    let mut project = placed("export default function G({ assets }) { return <img src={assets.photo.url}/>; }");
    let photo = m.f.png("photo.png", 16);
    project["project"]["media"]["title"]["assets"] = json!({"photo":"photo"});
    project["project"]["media"]["photo"] = json!({"name":"photo","path":photo,"type":"image","width":16,"height":16});
    m.f.save(&project);
    m.expect("first run", 1, 1);
    m.expect("nothing changed", 0, 0);

    project["project"]["media"]["title"]["source"] = json!("export default function G({ assets }) { return <img alt=\"\" src={assets.photo.url}/>; }");
    m.f.save(&project);
    m.expect("source", 1, 1);
    m.f.png("photo.png", 16);
    m.expect("asset", 0, 1);
    m.touch("root/tools/code-render/node_modules/react/index.js");
    m.expect("npm package", 1, 1);
    m.touch("browser/LICENSE.headless_shell");
    m.expect("browser file", 1, 1);
    m.f.write("home/Library/Fonts/Some.ttf", "font");
    m.expect("font", 1, 1);
    m.expect("nothing changed again", 0, 0);
    let strict = m.run(&["verify", "edit.plastic", "--json"], &[("PLASTIC_DRAW_CHECK_MAX_SECS", "abc")]);
    assert!(!strict.0 && strict.3.contains("must be a number"), "{}", strict.3);

    std::fs::remove_file(&photo).unwrap();
    let missing = m.verify();
    assert!(!missing.0 && missing.3.contains("photo"), "{}", missing.3);
}

#[test]
fn verify_never_remembers_a_broken_graphic_or_one_that_can_change_by_itself() {
    let m = Memory::new();
    // Two items show it at the same times: one draw, one error for each.
    let mut project = placed(THROWS);
    let mut second = item(false);
    second["id"] = json!("second");
    second["start"] = json!(2 * 705_600_000_u64);
    second["end"] = json!(3 * 705_600_000_u64);
    project["project"]["tracks"][0]["items"] = json!([item(false), second]);
    m.f.save(&project);
    for lints in [1, 0] {
        let broken = m.verify();
        assert_eq!((broken.0, broken.1, broken.2), (false, lints, 1), "{}", broken.3);
        let (first, second) = (broken.3.find("graphic title (item item): draw failed"), broken.3.find("graphic title (item second): draw failed"));
        assert!(first.is_some() && first < second, "{}", broken.3);
    }
    m.f.save(&placed(BAD));
    for _ in 0..2 {
        let bad = m.verify();
        assert_eq!((bad.0, bad.1, bad.2), (false, 1, 0), "{}", bad.3);
    }

    // `three` makes random ids that the lint cannot see, so a pass may be luck.
    m.f.save(&placed("import { Object3D } from 'three'; export default function G(_input) { return <div>{new Object3D().uuid}</div>; }"));
    m.expect("other import", 1, 1);
    m.expect("other import, again", 0, 1);

    let video = m.f.0.join("clip.mp4");
    assert!(Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=red:s=32x32:r=30:d=1", "-pix_fmt", "yuv420p"])
        .arg(&video).status().unwrap().success());
    let mut project = placed("export default function G({ assets }) { return <img src={assets.clip.url}/>; }");
    project["project"]["media"]["title"]["assets"] = json!({"clip":"clip"});
    project["project"]["media"]["clip"] = json!({"name":"clip","path":video,"type":"video","width":32,"height":32,"duration":705600000,"has_audio":false});
    m.f.save(&project);
    m.expect("video", 1, 1);
    m.expect("video, again", 0, 1);
}

#[test]
fn saving_always_checks_a_changed_graphic_in_full() {
    let m = Memory::new();
    m.f.save(&placed(GOOD));
    m.expect("remembered by verify", 1, 1);
    let candidate = m.f.source(&placed(GOOD));
    for _ in 0..2 {
        m.f.save(&placed(BLANK));
        let saved = m.run(&["source", "apply", "edit.plastic", &candidate], &[]);
        assert_eq!((saved.0, saved.1, saved.2), (true, 1, 1), "{}", saved.3);
    }
    m.expect("still remembered by verify", 0, 0);
}

#[test]
fn verify_skips_cache_for_external_esbuild_node_path_and_other_binaries() {
    let m = Memory::new();
    m.f.save(&placed(GOOD));

    // A replaced ESBUILD_BINARY_PATH at the same path must never get a stale pass.
    let esbuild_src = std::fs::read_dir(m.f.0.join("root/tools/code-render/node_modules/@esbuild"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path().join("bin/esbuild"))
        .find(|path| path.is_file())
        .expect("bundled esbuild binary");
    let esbuild_copy = m.f.0.join("my-esbuild");
    std::fs::copy(&esbuild_src, &esbuild_copy).unwrap();
    let esbuild_str = esbuild_copy.to_str().unwrap();
    let first = m.run(&["verify", "edit.plastic", "--json"], &[("ESBUILD_BINARY_PATH", esbuild_str)]);
    assert_eq!((first.0, first.1, first.2), (true, 1, 1), "{}", first.3);
    std::fs::write(&esbuild_copy, "#!/bin/sh\necho broken-esbuild >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&esbuild_copy, std::fs::Permissions::from_mode(0o755)).unwrap();
    let broken = m.run(&["verify", "edit.plastic", "--json"], &[("ESBUILD_BINARY_PATH", esbuild_str)]);
    assert!(!broken.0, "expected replaced ESBUILD_BINARY_PATH to fail: {}", broken.3);

    // Non-empty NODE_PATH disables caching rather than trusting unstamped directories.
    let node_path = m.f.0.join("extra-modules");
    std::fs::create_dir(&node_path).unwrap();
    let node_path_str = node_path.to_str().unwrap();
    for _ in 0..2 {
        let res = m.run(&["verify", "edit.plastic", "--json"], &[("NODE_PATH", node_path_str)]);
        assert_eq!((res.0, res.1, res.2), (true, 1, 1), "{}", res.3);
    }

    // A different plastic executable (e.g. a plastic-cli-only rebuild with the same BUILD_ID)
    // must not reuse passes stored by another binary.
    m.expect("original binary cold", 1, 1);
    m.expect("original binary warm", 0, 0);
    let copy_bin = m.f.0.join("bin/plastic-copy");
    std::fs::copy(env!("CARGO_BIN_EXE_plastic"), &copy_bin).unwrap();
    let other = m.run_bin(copy_bin.to_str().unwrap(), &["verify", "edit.plastic", "--json"], &[]);
    assert_eq!((other.0, other.1, other.2), (true, 1, 1), "{}", other.3);
}

#[test]
fn graphic_edit_undo_and_import_refuse_a_late_draw_failure() {
    let f = Fixture::new();
    let mut legacy = model();
    legacy["project"]["media"]["title"] = media(THROWS);
    legacy["project"]["tracks"][0]["items"] = json!([item(false)]);
    f.save(&legacy);
    let path = f.project_path();
    let p = path.to_str().unwrap();
    let reject = |output: Output| {
        assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("boom-at-draw"), "{output:?}");
    };
    let before = f.bytes();
    let source = f.write("late.tsx", THROWS);
    reject(f.cli(&["graphic", p, &source, "--at", "1", "--duration", "1"]));
    let ops = f.write("ops.json", r#"[{"op":"patch","item":"item","set":{"src_in":"1s"}}]"#);
    reject(f.cli(&["edit", p, "--ops", &ops]));
    assert_eq!(f.bytes(), before);

    let mut repaired = legacy;
    repaired["project"]["media"]["title"] = media(GOOD);
    let result = f.apply(&repaired);
    assert!(result.status.success(), "{result:?}");
    let before = f.bytes();
    let history = f.cli(&["history", p, "--json"]).stdout;
    reject(f.cli(&["undo", p]));
    assert_eq!(f.bytes(), before);
    assert_eq!(f.cli(&["history", p, "--json"]).stdout, history);

    let bundle = f.0.join("draw.bundle");
    std::fs::create_dir(&bundle).unwrap();
    f.write("draw.bundle/project.json", json!({"format":plastic_core::format_ids::BUNDLE_FORMAT,"version":1,"media":[],"project":{
        "id":"p","name":"P","aspectRatio":"16:9","media":[{"id":"gfx","data":{
            "fileName":"late.tsx","type":"code","code":{"source":THROWS,"width":32,"height":32}}}],
        "tracks":[{"id":"v","name":"Video","type":"video","order":0}],
        "timelineItems":[{"id":"title","type":"code","trackId":"v","mediaItemId":"gfx",
            "startTime":0,"endTime":1,"trimStart":0}]
    }}).to_string());
    let out = f.0.join("import.plastic");
    reject(f.cli(&["import", bundle.to_str().unwrap(), "--out", out.to_str().unwrap()]));
    assert!(!out.exists());
}

#[test]
fn pending_exemption_ends_when_source_becomes_real_even_without_a_source_edit() {
    let f = Fixture::new();
    f.save(&model());
    let mut pending = model();
    pending["project"]["media"]["title"] = media(BAD);
    pending["project"]["media"]["title"]["name"] = json!("Opening title");
    pending["project"]["tracks"][0]["items"] = json!([item(true)]);
    let granted = f.apply(&pending);
    assert!(granted.status.success(), "{granted:?}");
    let before = f.bytes();

    let mut filled = pending.clone();
    filled["project"]["tracks"][0]["items"][0] = item(false);
    check_error(f.apply(&filled), "title (Opening title)");
    let mut visible_pending = pending.clone();
    visible_pending["project"]["tracks"][0]["items"][0]["hidden"] = json!(false);
    check_error(f.apply(&visible_pending), "title");

    let mut real = item(false);
    real["id"] = json!("shared");
    pending["project"]["tracks"][0]["items"].as_array_mut().unwrap().push(real);
    check_error(f.apply(&pending), "title");
    assert!(f.bytes() == before, "rejection changed the project");

    filled["project"]["media"]["title"] = media(GOOD);
    let accepted = f.apply(&filled);
    assert!(accepted.status.success(), "{accepted:?}");
    let applied: Value = serde_json::from_slice(&f.bytes()).unwrap();
    assert_eq!(applied["project"]["media"]["title"]["source"], GOOD);
}

#[test]
fn edit_and_set_cannot_activate_unlinted_code() {
    let f = Fixture::new();
    let mut pending = model();
    pending["project"]["media"]["title"] = media(BAD);
    pending["project"]["tracks"][0]["items"] = json!([item(true)]);
    f.save(&pending);
    let before = f.bytes();
    let project = f.project_path();
    let project = project.to_str().unwrap();
    let patch = json!({"hidden":false,"unsupported":{"pending":false}});
    let ops = f.write("ops.json", json!([{"op":"patch", "item":"item", "set":patch}]).to_string());
    check_error(f.cli(&["edit", project, "--ops", &ops, "--dry-run"]), "title");
    check_error(f.cli(&["edit", project, "--ops", &ops]), "title");
    check_error(f.cli(&["set", project, "item", &patch.to_string()]), "title");
    let mut placed = item(false);
    placed["id"] = json!("new-instance");
    let insert = f.write("insert.json", json!([{"op":"insert", "track":"v", "item":placed}]).to_string());
    check_error(f.cli(&["edit", project, "--ops", &insert]), "title");
    assert_eq!(f.bytes(), before);
}

#[test]
fn lint_failure_does_not_save_new_graphic_assets() {
    let f = Fixture::new();
    f.save(&model());
    let before = f.bytes();
    let graphic = f.write("bad.tsx", BAD);
    let asset = f.0.join("asset.png");
    assert!(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=16x16", "-frames:v", "1"]).arg(&asset).status().unwrap().success());
    check_error(f.cli(&["graphic", f.project_path().to_str().unwrap(), &graphic, "--at", "0", "--duration", "1", "--asset", &format!("photo={}", asset.display())]), "gfx-bad");
    assert!(f.bytes() == before, "rejected graphic saved its asset");
    let clean = f.write("good.tsx", GOOD);
    let accepted = f.cli(&["graphic", f.project_path().to_str().unwrap(), &clean, "--at", "0", "--duration", "1", "--asset", &format!("photo={}", asset.display())]);
    assert!(accepted.status.success(), "{accepted:?}");
    let saved: Value = serde_json::from_slice(&f.bytes()).unwrap();
    assert_eq!(saved["project"]["media"]["gfx-good"]["assets"]["photo"], "asset");
}

#[test]
fn unavailable_or_silent_node_refuses_to_apply() {
    let f = Fixture::new();
    f.save(&model());
    let before = f.bytes();
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media(GOOD);
    let source = f.source(&candidate);
    for stub in [None, Some("exit 1"), Some("exit 0")] {
        if let Some(stub) = stub {
            let node = f.write("node", format!("#!/bin/sh\n{stub}\n"));
            std::fs::set_permissions(node, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let output = f.command().args(["source", "apply"]).arg(f.project_path()).arg(&source).env("PATH", &f.0).output().unwrap();
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{stub:?}: {output:?}");
        assert!(err.contains("graphic title") && err.contains("lint"), "{stub:?}: {err}");
        assert_eq!(f.bytes(), before);
    }
    let mut rename = model();
    rename["project"]["name"] = json!("Rename without Node");
    let edited = f.command().args(["source", "apply"]).arg(f.project_path()).arg(f.source(&rename)).env("PATH", &f.0).output().unwrap();
    assert!(edited.status.success(), "{edited:?}");
    assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["name"], "Rename without Node");
}

#[test]
fn unavailable_chrome_refuses_changed_graphics_but_allows_unrelated_edits() {
    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    candidate["project"]["media"]["title"] = media(GOOD);
    f.save(&candidate);
    let missing = f.0.join("no-chrome");
    let apply = |m: &Value| f.command().args(["source", "apply"]).arg(f.project_path()).arg(f.source(m))
        .env("PLASTIC_CHROME", &missing).output().unwrap();
    let before = f.bytes();
    candidate["project"]["media"]["title"]["width"] = json!(48);
    let output = apply(&candidate);
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("no-chrome"), "{output:?}");
    assert_eq!(f.bytes(), before);
    candidate["project"]["media"]["title"]["width"] = json!(32);
    candidate["project"]["name"] = json!("Renamed project");
    let output = apply(&candidate);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["name"], "Renamed project");
}

#[test]
fn hung_graphic_times_out_in_mcp_and_the_next_request_succeeds() {
    use std::io::Write as _;
    use std::process::Stdio;

    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    candidate["project"]["media"]["title"] = media(GOOD);
    f.save(&candidate);
    let project = f.project_path();
    let p = project.to_str().unwrap();
    let scratch = f.0.join("scratch");
    std::fs::create_dir(&scratch).unwrap();
    let tsx = String::from_utf8(f.cli(&["source", "print", p, "--tsx"]).stdout).unwrap();
    let hung = tsx.replace(GOOD, "export default function G(_input) { while (true) {} }");
    let repaired = tsx.replace(GOOD, "export default function G(_input) { return <div>Recovered</div>; }");
    assert_ne!(hung, tsx);
    let started = std::time::Instant::now();
    let mut mcp = f.command().arg("mcp").env("TMPDIR", &scratch)
        .env("PLASTIC_DRAW_CHECK_MAX_SECS", "6")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    {
        let mut stdin = mcp.stdin.take().unwrap();
        for (id, source) in [hung, repaired].into_iter().enumerate() {
            writeln!(stdin, "{}", json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
                "params":{"name":"apply_timeline","arguments":{"project":p,"source":source}}})).unwrap();
        }
    }
    let output = mcp.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let replies: Vec<Value> = stdout.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(started.elapsed() < std::time::Duration::from_secs(60), "{stdout}");
    assert_eq!(replies[0]["result"]["isError"], true, "{stdout}");
    assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().contains("code draw check timed out (6s) after 3 attempts"), "{stdout}");
    assert_eq!(replies[1]["result"]["isError"], false, "{stdout}");
    assert!(String::from_utf8_lossy(&f.bytes()).contains("Recovered"));
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0);
    let processes = Command::new("/bin/ps").args(["-axo", "command="]).output().unwrap();
    let processes = String::from_utf8_lossy(&processes.stdout);
    assert!(!processes.lines().any(|line| line.contains("chrome-headless-shell") && line.contains(scratch.to_str().unwrap())), "{scratch:?}");
}

#[test]
fn code_check_lints_the_bytes_it_read_even_if_the_file_changes() {
    let f = Fixture::new();
    let original = f.write("graphic.tsx", BAD);
    let replacement = f.write("replacement.tsx", GOOD);
    let node = f.write("node", "#!/bin/sh\n/bin/mv \"$REPLACEMENT\" \"$ORIGINAL\"\nPATH=\"$REAL_PATH\" exec node \"$@\"\n");
    std::fs::set_permissions(node, std::fs::Permissions::from_mode(0o755)).unwrap();
    let real_path = std::env::var_os("PATH").unwrap();
    let output = f.command()
        .args(["--json", "code", "check", &original, "--duration", "1", "--asset", "not-a-binding"])
        .env("PATH", &f.0).env("REAL_PATH", real_path)
        .env("ORIGINAL", &original).env("REPLACEMENT", &replacement)
        .output().unwrap();
    assert_eq!(std::fs::read_to_string(&original).unwrap(), GOOD);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{output:?}"));
    assert_eq!(report["ok"], false);
    assert!(report["findings"][0].as_str().unwrap().starts_with("[nondeterministic-random]"), "{report}");
}

#[test]
fn code_check_draws_sparse_source_times_with_one_renderer() {
    let f = Fixture::new();
    let file = f.write("samples.tsx", r#"
export default function Graphic({ time }) {
  const frame = Math.round(time * 30);
  return <div style={{ position: "absolute", inset: 0, background: `rgb(${frame}, 0, 255)` }} />;
}
"#);
    let node = f.write("node", r#"#!/bin/bash
set -euo pipefail
trap 'printf "node shim failed at line %s\n" "$LINENO" >&2' ERR
if [[ "${1:-}" == */tools/code-render/render.mjs ]]; then
    printf '%s\n' "$1" >> "$PLASTIC_TEST_NODE_LAUNCHES"
fi
PATH="$PLASTIC_TEST_NODE_PATH" exec node "$@"
"#);
    std::fs::set_permissions(node, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let shim_path = std::env::join_paths(std::iter::once(f.0.clone()).chain(std::env::split_paths(&path))).unwrap();
    let launches = f.0.join("renderer-launches");
    let output = f.command()
        .args(["--json", "code", "check", &file, "--duration", "5", "--width", "32",
               "--height", "32", "--out", "samples"])
        .env("PATH", shim_path)
        .env("PLASTIC_TEST_NODE_PATH", path)
        .env("PLASTIC_TEST_NODE_LAUNCHES", &launches)
        .env("PLASTIC_CODE_CACHE", f.0.join("cache"))
        .output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["ok"], true, "{result}");
    let frames = result["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 6);
    for (frame, source) in frames.iter().zip([0u8, 29, 59, 89, 119, 149]) {
        let at = f64::from(source) / 30.0;
        assert!((frame["at"].as_f64().unwrap() - at).abs() < 1e-10, "{frame}");
        assert_eq!(frame["painted"], true);
        let path = f.0.join(frame["frame"].as_str().unwrap());
        let mut png = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()))
            .read_info().unwrap();
        let mut pixels = vec![0; png.output_buffer_size().unwrap()];
        let size = png.next_frame(&mut pixels).unwrap();
        assert_eq!((size.width, size.height), (32, 32));
        assert_eq!(&pixels[..3], &[source, 0, 255], "{frame}");
    }
    assert_eq!(std::fs::read_to_string(launches).unwrap().lines().count(), 1);
}

#[test]
fn source_comparison_is_per_media_id_and_exact_bytes() {
    let f = Fixture::new();
    let mut before = model();
    before["project"]["media"]["title"] = media(BAD);
    before["project"]["media"]["other"] = media(GOOD);
    let image = f.write("photo.png", []);
    before["project"]["media"]["photo"] = json!({"name":"Photo", "path":image, "type":"image", "width":32, "height":32});
    f.save(&before);
    let unchanged = f.bytes();

    let mut renamed = before.clone();
    renamed["project"]["media"].as_object_mut().unwrap().remove("title");
    renamed["project"]["media"]["renamed"] = media(BAD);
    check_error(f.apply(&renamed), "renamed");
    let mut moved = before.clone();
    moved["project"]["media"]["title"] = media(GOOD);
    moved["project"]["media"]["other"] = media(BAD);
    check_error(f.apply(&moved), "other");
    for suffix in [" ", "\r\n"] {
        let mut changed = before.clone();
        changed["project"]["media"]["title"]["source"] = json!(format!("{BAD}{suffix}"));
        check_error(f.apply(&changed), "title");
    }
    assert_eq!(f.bytes(), unchanged);
}

#[test]
fn unplaced_graphic_binding_changes_are_draw_checked() {
    let f = Fixture::new();
    let mut candidate = model();
    let source = "export default function G({assets}) { if (assets.photo?.width === 16) throw new Error('wrong asset width'); return <div>Title</div>; }";
    candidate["project"]["media"]["title"] = media(source);
    let path = f.png("photo.png", 16);
    candidate["project"]["media"]["photo"] = json!({"name":"Photo","path":path,"type":"image","width":16,"height":16});
    f.save(&candidate);
    let before = f.bytes();
    candidate["project"]["media"]["title"]["assets"] = json!({"photo":"photo"});
    let result = f.apply(&candidate);
    assert!(!result.status.success() && String::from_utf8_lossy(&result.stderr).contains("wrong asset width"), "{result:?}");
    assert_eq!(f.bytes(), before);
}

#[test]
fn relinking_a_graphic_asset_checks_the_replacement_before_saving() {
    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media("export default function G({assets}) { if (assets.photo.width < 32) throw new Error('replacement too narrow'); return <img src={assets.photo.url}/>; }");
    candidate["project"]["media"]["title"]["assets"] = json!({"photo":"photo"});
    let path = f.png("photo.png", 32);
    candidate["project"]["media"]["photo"] = json!({"name":"Photo","path":path,"type":"image","width":32,"height":32});
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    f.save(&candidate);
    let before = f.bytes();
    let project = f.project_path();
    let p = project.to_str().unwrap();
    let bad = f.png("small.png", 16);
    let result = f.cli(&["media", "relink", p, "photo", &bad]);
    assert!(!result.status.success() && String::from_utf8_lossy(&result.stderr).contains("replacement too narrow"), "{result:?}");
    assert_eq!(f.bytes(), before);
    let good = f.png("wide.png", 64);
    let result = f.cli(&["media", "relink", p, "photo", &good]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(serde_json::from_slice::<Value>(&f.bytes()).unwrap()["project"]["media"]["photo"]["width"], 64);
}

#[test]
fn jumpcut_checks_new_graphic_ranges_before_saving() {
    let f = Fixture::new();
    let mut candidate = model();
    candidate["project"]["media"]["title"] = media("export default function G({time}) { if (time > 0.85) throw new Error('bad graphic tail'); return <div>Title</div>; }");
    candidate["project"]["tracks"][0]["items"] = json!([item(false)]);
    let sound = f.0.join("silence.wav");
    assert!(Command::new("ffmpeg").args(["-nostdin","-v","error","-f","lavfi","-i","anullsrc=r=48000:cl=mono:d=1"]).arg(&sound).status().unwrap().success());
    candidate["project"]["media"]["sound"] = json!({"name":"Silence","path":sound,"type":"audio","duration":"1s"});
    candidate["project"]["tracks"].as_array_mut().unwrap().push(json!({
        "id":"audio","name":"Audio","kind":"audio","visible":true,"muted":false,"items":[
            {"id":"sound","name":"Silence","type":"audio","media":"sound","start":0,"end":"1s","src_in":0,"gain":{"volume":100}}
        ]
    }));
    f.save(&candidate);
    let before = f.bytes();
    let project = f.project_path();
    let p = project.to_str().unwrap();
    let result = f.cli(&["jumpcut", p, "--pad", "0.1"]);
    assert!(!result.status.success() && String::from_utf8_lossy(&result.stderr).contains("bad graphic tail"), "{result:?}");
    assert_eq!(f.bytes(), before);
}

#[test]
fn timeline_asset_only_fork_draws_with_its_new_bindings() {
    let f = Fixture::new();
    let mut before = model();
    let source = "export default function G({ assets }) { if (assets.photo && assets.photo.width < 32) throw new Error('photo too small'); return <div>Title</div>; }";
    before["project"]["media"]["title"] = media(source);
    before["project"]["tracks"][0]["items"] = json!([item(false)]);
    let image = f.0.join("photo.png");
    let mut writer = png::Encoder::new(std::fs::File::create(&image).unwrap(), 32, 32);
    writer.set_color(png::ColorType::Rgba);
    writer.write_header().unwrap().write_image_data(&[255; 32 * 32 * 4]).unwrap();
    before["project"]["media"]["small"] = json!({"name":"Small", "path":image, "type":"image", "width":16, "height":16});
    before["project"]["media"]["photo"] = json!({"name":"Photo", "path":image, "type":"image", "width":32, "height":32});
    f.save(&before);
    let project = f.project_path();
    let project = project.to_str().unwrap();
    let printed = f.cli(&["source", "print", project, "--tsx"]);
    let tsx = String::from_utf8(printed.stdout).unwrap();
    let old = "\"assets\":{}";
    assert_eq!(tsx.matches(old).count(), 1, "{tsx}");
    let rejected = f.write("candidate.tsx", tsx.replace(old, "\"assets\":{\"photo\":\"small\"}"));
    let output = f.cli(&["source", "apply", project, &rejected]);
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("photo too small"), "{output:?}");
    assert_eq!(f.bytes(), serde_json::to_vec(&before).unwrap());
    let candidate = f.write("candidate.tsx", tsx.replace(old, "\"assets\":{\"photo\":\"photo\"}"));
    let saved = f.cli(&["source", "apply", project, &candidate]);
    assert!(saved.status.success(), "{saved:?}");
    let after: Value = serde_json::from_slice(&f.bytes()).unwrap();
    let id = after["project"]["tracks"][0]["items"][0]["media"].as_str().unwrap();
    assert_ne!(id, "title");
    assert_eq!(after["project"]["media"][id]["assets"]["photo"], "photo");
    assert_eq!(after["project"]["media"][id]["source"], source);
}

#[test]
fn bundle_import_does_not_publish_a_rejected_graphic() {
    let f = Fixture::new();
    let bundle = f.0.join("input.bundle");
    std::fs::create_dir(&bundle).unwrap();
    let bundle_json = |source| json!({"format":plastic_core::format_ids::BUNDLE_FORMAT,"version":1,"media":[],"project":{
        "id":"fixture","name":"Fixture","aspectRatio":"16:9","timelineItems":[],"tracks":[],"media":[
            {"id":"title","data":{"fileName":"title.tsx","type":"code","code":{"source":source,"width":32,"height":32}}}]
    }}).to_string();
    let out = f.0.join("import.plastic");
    let import = || f.cli(&["import", bundle.to_str().unwrap(), "--out", out.to_str().unwrap()]);
    std::fs::write(bundle.join("project.json"), bundle_json(BAD)).unwrap();
    check_error(import(), "title");
    assert!(!out.exists());
    std::fs::write(bundle.join("project.json"), bundle_json(GOOD)).unwrap();
    let imported = import();
    assert!(imported.status.success() && out.join("project.json").is_file(), "{imported:?}");
}

#[test]
fn undo_does_not_restore_rejected_legacy_code() {
    let f = Fixture::new();
    let mut old = model();
    old["project"]["media"]["title"] = media(BAD);
    old["project"]["tracks"][0]["items"] = json!([item(false)]);
    f.save(&old);
    let mut repaired = old;
    repaired["project"]["media"]["title"] = media(GOOD);
    let applied = f.apply(&repaired);
    assert!(applied.status.success(), "{applied:?}");
    let before = f.bytes();
    let project = f.project_path();
    let project = project.to_str().unwrap();
    let history = f.cli(&["history", project, "--json"]).stdout;
    check_error(f.cli(&["undo", project]), "title");
    assert_eq!(f.bytes(), before);
    assert_eq!(f.cli(&["history", project, "--json"]).stdout, history);
}
