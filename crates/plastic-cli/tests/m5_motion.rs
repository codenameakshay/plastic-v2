use plastic_core::model::{Content, MediaKind, Project, TrackKind};
use plastic_media::cancel::Cancel;
use plastic_media::code::{CodeClip, CodeRenderer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const TEMPLATES: [(&str, f64); 6] = [
    ("code-walkthrough", 6.),
    ("code-diff", 4.),
    ("function-plot", 5.),
    ("bar-race", 6.),
    ("equation-derivation", 6.),
    ("explainer-title", 3.),
];

/// Kinetic templates have no first version.
const KINETIC: [(&str, f64); 9] = [
    ("bounce-ball-v2", 2.5),
    ("type-slam-v2", 2.5),
    ("shape-morph-v2", 3.),
    ("split-cube-v2", 3.),
    ("halftone-pulse-v2", 3.),
    ("ribbons-v2", 3.),
    ("toggle-dashboard-v2", 3.),
    ("rhythm-shapes-v2", 2.),
    ("title-lockup-v2", 3.),
];

/// Every template in the order that `motion list` prints them.
fn cases() -> Vec<(String, f64)> {
    let editorial = TEMPLATES.map(|(id, d)| (format!("{id}-v2"), d));
    let named = |rows: &[(&str, f64)]| rows.iter().map(|(id, d)| ((*id).to_owned(), *d)).collect::<Vec<_>>();
    [editorial.to_vec(), named(&KINETIC), named(&TEMPLATES)].concat()
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "plastic-m5-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("home")).unwrap();
        fs::create_dir(path.join("library")).unwrap();
        Self(path)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library"))
            .env("PLASTIC_CODE_CACHE", self.0.join("cache"))
            .env("TMPDIR", &self.0);
        let browser_cache = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join("Library/Caches/ms-playwright"))
            });
        let shell = std::env::var_os("PLASTIC_CHROME").map(PathBuf::from).or_else(|| browser_cache
            .map(|cache| cache.join("chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell"))
            .filter(|shell| shell.is_file()));
        if let Some(shell) = shell {
            cmd.env("PLASTIC_CHROME", shell);
        }
        cmd
    }

    fn output(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }

    fn run(&self, args: &[&str]) -> Value {
        let result = self.command().arg("--json").args(args).output().unwrap();
        serde_json::from_slice(&passed(result)).unwrap()
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.0.join(format!("{name}.plastic"));
        self.run(&["project", "create", name, "--out", path.to_str().unwrap()]);
        path
    }

    fn check(&self, id: &str, source: &str, duration: f64) -> [(f64, String); 2] {
        let file = self.0.join(format!("{id}.tsx"));
        let out = self.0.join(id);
        fs::write(&file, source).unwrap();
        assert!(
            self.command()
                .get_envs()
                .any(|(name, value)| name == "PLASTIC_CHROME" && value.is_some()),
            "Install pinned Chromium with node node_modules/playwright-core/cli.js install chromium-headless-shell from tools/code-render"
        );
        let result = self.run(&[
            "code",
            "check",
            file.to_str().unwrap(),
            "--duration",
            &duration.to_string(),
            "--width",
            "480",
            "--height",
            "270",
            "--frames",
            "6",
            "--out",
            out.to_str().unwrap(),
        ]);
        assert_eq!(result["ok"], true, "{id}: {result}");
        assert_eq!(result["painted"], 6, "{id}: {result}");
        let frames = result["frames"].as_array().unwrap();
        let first = usize::from(matches!(id, "equation-derivation" | "equation-derivation-v2"));
        let samples = [first, 5].map(|frame| {
            let path = frames[frame]["frame"].as_str().unwrap();
            let file = BufReader::new(fs::File::open(path).unwrap());
            let decoder = png::Decoder::new(file);
            let mut png = decoder.read_info().unwrap();
            let mut bytes = vec![0; png.output_buffer_size().unwrap()];
            let info = png.next_frame(&mut bytes).unwrap();
            assert_eq!((info.width, info.height), (480, 270));
            (
                frames[frame]["at"].as_f64().unwrap(),
                hex::encode(Sha256::digest(&bytes[..info.buffer_size()])),
            )
        });
        assert_ne!(
            samples[0].1, samples[1].1,
            "{id}: the two poses must look different"
        );
        samples
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn passed(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn saved_source(path: &Path, placement: &Value, at: f64, duration: f64) -> String {
    let project = Project::load(path).unwrap();
    let track = project
        .tracks
        .iter()
        .find(|t| t.id == placement["track"])
        .unwrap();
    let item = track
        .items
        .iter()
        .find(|item| item.id == placement["item"])
        .unwrap();
    let Content::Code { media, src_in, .. } = &item.content else {
        panic!("not a code item")
    };
    assert_eq!(media, placement["media"].as_str().unwrap());
    assert_eq!(src_in.secs(), 0.);
    assert_eq!(item.start.secs(), at);
    assert_eq!(item.end.secs(), at + duration);
    let MediaKind::Code {
        source,
        width,
        height,
        assets,
    } = &project.media[media].kind
    else {
        panic!("not code media")
    };
    assert_eq!(
        (*width, *height),
        (project.canvas.width, project.canvas.height)
    );
    assert!(assets.is_empty());
    source.clone()
}

#[test]
fn m5_cli_creates_and_renders_every_template_with_golden_frames() {
    let scratch = Scratch::new();
    let project = scratch.project("CLI");
    let path = project.to_str().unwrap();
    let catalog = scratch.run(&["motion", "list"]);
    let entries = catalog["templates"].as_array().unwrap();
    let cases = cases();
    assert_eq!(entries.len(), cases.len());
    let mut actual = BTreeMap::new();
    for ((template, duration), entry) in cases.iter().zip(entries) {
        assert_eq!(entry["id"].as_str(), Some(template.as_str()));
        assert_eq!(entry["defaultDuration"], *duration);
        assert_eq!(entry["recommended"] == true, template.ends_with("-v2"));
        assert_eq!(entry["schema"]["type"], "object");
        for spec in entry["schema"]["properties"].as_object().unwrap().values() {
            assert!(
                spec.get("default").is_some()
                    && spec["description"].is_string()
                    && !spec["type"].is_null()
            );
        }
        let mut args = vec!["motion", "new", template, path, "--at", "1.25"];
        if matches!(template.as_str(), "function-plot" | "function-plot-v2") {
            args.extend([
                "--param",
                "expression=sin(x) + x/4",
                "--param",
                "tangentPoint=1.25",
            ]);
        }
        let placement = scratch.run(&args);
        assert_eq!(placement["rendered"], false);
        assert_eq!(placement["track"], "graphics");
        let source = saved_source(&project, &placement, 1.25, *duration);
        let version = if template.ends_with("-v2") { 2 } else { 1 };
        assert!(source.starts_with(&format!("// plastic-motion-template v{version}\n")));
        actual.insert(template.clone(), scratch.check(template, &source, *duration));
    }
    assert_eq!(Project::load(&project).unwrap().tracks[0].id, "graphics");
    let mut expected: BTreeMap<String, [(f64, String); 2]> = serde_json::from_str(include_str!(
        "../../../tools/code-render/motion/templates/m5_frames.json"
    ))
    .unwrap();
    expected.extend(serde_json::from_str::<BTreeMap<String, [(f64, String); 2]>>(include_str!(
        "../../../tools/code-render/motion/templates/v2/m5_frames.json"
    )).unwrap());
    assert_eq!(
        actual,
        expected,
        "{}",
        serde_json::to_string_pretty(&actual).unwrap()
    );
}

#[test]
fn m5_templates_render_the_same_pixels_when_seeking_out_of_order() {
    let scratch = Scratch::new();
    let project = scratch.project("Seek");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cancel = Cancel::new();
    let mut render = CodeRenderer::spawn_for_check(&repo, &cancel, &scratch.0).unwrap();
    let out = scratch.0.join("seek.png");
    for (template, duration) in cases() {
        let placement = scratch.run(&["motion", "new", &template, project.to_str().unwrap()]);
        let source = saved_source(&project, &placement, 0., duration);
        let clip = CodeClip {
            fps: 30,
            source: &source,
            width: 480,
            height: 270,
            assets: BTreeMap::new(),
        };
        let times = [0.25, 0.42, 0.91].map(|fraction| fraction * duration);
        render.open_for_check(&clip).unwrap();
        let mut sample = |index: usize| {
            render
                .frame_for_check(times[index], &out, &BTreeMap::new())
                .unwrap();
            Sha256::digest(fs::read(&out).unwrap())
        };
        let forward = [0, 1, 2].map(&mut sample);
        assert_ne!(forward[0], forward[2], "{template} did not animate");
        for i in [0, 2, 1, 0, 1] {
            assert_eq!(sample(i), forward[i], "{template} at {}s", times[i]);
        }
    }
}

struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}

impl Mcp {
    fn start(scratch: &Scratch) -> Self {
        let mut child = scratch
            .command()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            id: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(
            self.output.read_line(&mut line).unwrap() > 0,
            "MCP server exited"
        );
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.id);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": arguments}))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mcp_value(result: Value) -> Value {
    assert_eq!(result["isError"], false, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn m5_cli_and_mcp_create_identical_projects_with_parameter_overrides() {
    let scratch = Scratch::new();
    let project = scratch.project("MCP");
    let mut fixture = Project::load(&project).unwrap();
    let track = fixture
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Video)
        .unwrap();
    let track_name = "Motion inserts";
    track.name = track_name.into();
    let track_id = track.id.clone();
    fixture.save(&project).unwrap();
    let cli_project = scratch.0.join("home/CLI twin.plastic");
    fixture.save(&cli_project).unwrap();
    let params_file = scratch.0.join("params.json");
    let mut mcp = Mcp::start(&scratch);
    let tools = mcp.request("tools/list", json!({}));
    let specs = tools["tools"].as_array().unwrap();
    let create = specs
        .iter()
        .find(|tool| tool["name"] == "create_motion_graphic")
        .unwrap();
    assert_eq!(
        create["inputSchema"]["properties"]["params"]["type"],
        "object"
    );
    let catalog = mcp_value(mcp.call("list_motion_templates", json!({})));
    assert_eq!(catalog, scratch.run(&["motion", "list"]));
    for ((template, _), params) in TEMPLATES.into_iter().zip([
        json!({"code": "let x = 1;\nx += 2;", "language": "js", "steps": [{"lines": [2], "caption": "Change x"}]}),
        json!({"before": "x = True", "after": "x = False", "language": "python"}),
        json!({"preset": "square", "domain": [-2, 2], "range": [-1, 5], "yLabel": "square"}),
        json!({"series": [{"label": "Monday", "values": [2, 1]}, {"label": "Tuesday", "values": [1, 3]}]}),
        json!({"steps": [{"latex": r"{{x}}+1=\frac{8}{2}", "caption": "Divide"}, {"latex": "{{x}}=3"}], "highlight": "#ff6188"}),
        json!({"title": "Next: \"quotes\" and </svg>", "subtitle": "MCP example", "accent": "#FF6188"}),
    ]) {
        let placement = mcp_value(mcp.call("create_motion_graphic", json!({
            "template": template, "project": project, "params": params, "at": 2.5,
            "duration": 2., "track": track_name,
        })));
        assert_eq!(placement["track"], track_id);
        fs::write(&params_file, params.to_string()).unwrap();
        let cli = scratch.run(&[
            "motion", "new", template, "~/CLI twin.plastic", "--at", "2.5", "--duration", "2",
            "--track", track_name, "--params-json", params_file.to_str().unwrap(),
        ]);
        assert_eq!(cli, placement);
        assert_eq!(fs::read(cli_project.join("project.json")).unwrap(), fs::read(project.join("project.json")).unwrap());
        for (key, value) in params.as_object().unwrap() {
            assert_eq!(&placement["params"][key], value);
        }
        let source = saved_source(&project, &placement, 2.5, 2.);
        scratch.check(template, &source, 2.);
    }
}

#[test]
fn m5_invalid_shapes_and_limits_leave_the_bundle_untouched() {
    let scratch = Scratch::new();
    let project = scratch.project("Validation");
    let path = project.to_str().unwrap();
    let params_file = scratch.0.join("invalid.json");
    let timeline = scratch.run(&["source", "print", path, "--tsx"]);
    let before = bundle_snapshot(&project);
    let mut mcp = Mcp::start(&scratch);
    for (template, params, error) in [
        ("explainer-title", json!([]), "parameter object"),
        ("explainer-title", json!({"title": 7}), "params.title"),
        (
            "code-diff",
            json!({"before": "x".repeat(12001)}),
            "params.before",
        ),
        (
            "function-plot",
            json!({"range": [-1000001, 3]}),
            "params.range[0]",
        ),
        (
            "bar-race",
            json!({"series": [{"label": "A", "values": [0,-1]}]}),
            "params.series[0].values[1]",
        ),
        (
            "equation-derivation",
            json!({"steps": [{"latex": "x=1", "color": "blue"}]}),
            "params.steps[0].color",
        ),
        (
            "equation-derivation",
            json!({"steps": [{"caption": "Solve"}]}),
            "params.steps[0].latex",
        ),
        (
            "equation-derivation",
            json!({"steps": [{"latex": "x", "caption": null}]}),
            "params.steps[0].caption",
        ),
        (
            "equation-derivation",
            json!({"steps": [{"latex": " \t\n"}]}),
            "params.steps[0].latex",
        ),
        (
            "equation-derivation",
            json!({"steps": [{"latex": "x".repeat(513)}]}),
            "params.steps[0].latex",
        ),
        ("equation-derivation", json!({"steps": []}), "params.steps"),
        (
            "equation-derivation",
            json!({"steps": vec![json!({"latex": "x"}); 13]}),
            "params.steps",
        ),
    ] {
        fs::write(&params_file, params.to_string()).unwrap();
        let output = scratch.output(&[
            "motion",
            "new",
            template,
            path,
            "--params-json",
            params_file.to_str().unwrap(),
        ]);
        assert!(
            !output.status.success() && String::from_utf8_lossy(&output.stderr).contains(error),
            "{output:?}"
        );
        assert_eq!(bundle_snapshot(&project), before);
        let rpc = mcp.call(
            "create_motion_graphic",
            json!({"template": template, "project": project, "params": params}),
        );
        assert_eq!(rpc["isError"], true, "{rpc}");
        let expected = if params.is_array() {
            "params must be an object"
        } else {
            error
        };
        assert!(
            rpc["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{rpc}"
        );
        assert_eq!(bundle_snapshot(&project), before);
    }
    assert_eq!(
        scratch.run(&["source", "print", path, "--tsx"])["revision"],
        timeline["revision"]
    );
}

#[test]
fn m5_motion_graphic_and_source_apply_agree_on_overlap_and_undo() {
    let scratch = Scratch::new();
    let motion_path = scratch.project("Motion placement");
    let motion = motion_path.to_str().unwrap();
    let mut seed = Project::load(&motion_path).unwrap();
    seed.canvas.width = 480;
    seed.canvas.height = 270;
    let track = seed
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Video)
        .unwrap();
    track.name = "Motion overlay".into();
    let track_id = track.id.clone();
    seed.save(&motion_path).unwrap();
    let first = scratch.run(&[
        "motion",
        "new",
        "explainer-title",
        motion,
        "--track",
        &track_id,
    ]);
    let (before, before_rev) = Project::load_revision(&motion_path).unwrap();
    let graphic_path = scratch.0.join("Graphic.plastic");
    let apply_path = scratch.0.join("Apply.plastic");
    before.save(&graphic_path).unwrap();
    before.save(&apply_path).unwrap();

    let placement = scratch.run(&[
        "motion",
        "new",
        "explainer-title",
        motion,
        "--track",
        "Motion overlay",
        "--at",
        "1.2504",
        "--duration",
        "2.0004",
    ]);
    let source = saved_source(&motion_path, &placement, 1.2504, 2.0004);
    let (after, after_rev) = Project::load_revision(&motion_path).unwrap();
    assert_ne!(before_rev, after_rev);
    assert_eq!(placement["track"], track_id);
    let track = after.tracks.iter().find(|t| t.id == track_id).unwrap();
    assert_eq!(track.items.len(), 2);
    assert_eq!(track.items[0].id, first["item"]);
    assert!(track.items[0].end > track.items[1].start);
    assert_ne!(first["media"], placement["media"]);

    let tsx = scratch.0.join("explainer-title.tsx");
    fs::write(&tsx, source).unwrap();
    let graphic = scratch.run(&[
        "graphic",
        graphic_path.to_str().unwrap(),
        tsx.to_str().unwrap(),
        "--track",
        "Motion overlay",
        "--at",
        "1.2504",
        "--duration",
        "2.0004",
    ]);
    assert_eq!(graphic["item"], placement["item"]);
    assert_eq!(graphic["media"], placement["media"]);
    assert_eq!(
        Project::load_revision(&graphic_path).unwrap(),
        (after.clone(), after_rev.clone())
    );

    let printed = scratch.run(&["source", "print", motion, "--tsx"]);
    let edit = scratch.0.join("edit.tsx");
    let old_header = format!("// plastic:rev {after_rev}");
    let new_header = format!("// plastic:rev {before_rev}");
    let candidate = printed["source"].as_str().unwrap();
    assert!(candidate.contains(&old_header));
    let new_media_ref = format!(" src={}", placement["media"]);
    assert!(candidate.contains(&new_media_ref));
    // This project has not seen the new media ID. Supply the inline composition
    // without a src reference so source apply can allocate its own code media.
    fs::write(
        &edit,
        candidate
            .replacen(&old_header, &new_header, 1)
            .replacen(&new_media_ref, "", 1),
    )
    .unwrap();
    let unchanged = bundle_snapshot(&motion_path);
    let stale = scratch.output(&[
        "source",
        "apply",
        motion,
        edit.to_str().unwrap(),
        "--expect-rev",
        &before_rev,
    ]);
    assert!(!stale.status.success() && String::from_utf8_lossy(&stale.stderr).contains("revision"));
    assert_eq!(bundle_snapshot(&motion_path), unchanged);
    let applied = scratch.run(&[
        "source",
        "apply",
        apply_path.to_str().unwrap(),
        edit.to_str().unwrap(),
        "--expect-rev",
        &before_rev,
    ]);
    assert_eq!(applied["applied"], true, "{applied}");
    let (mut from_source, source_rev) = Project::load_revision(&apply_path).unwrap();
    assert_ne!(source_rev, before_rev);
    assert_eq!(applied["revision"], source_rev);
    let item = from_source
        .tracks
        .iter_mut()
        .find(|t| t.id == track_id)
        .unwrap()
        .items
        .iter_mut()
        .find(|i| i.id == placement["item"])
        .unwrap();
    let Content::Code { media, .. } = &mut item.content else {
        panic!("source apply did not insert a code item")
    };
    let source_placement = json!({"track": track_id, "item": item.id, "media": media});
    *media = placement["media"].as_str().unwrap().into();
    assert_eq!(from_source.tracks, after.tracks);
    assert_eq!(
        saved_source(&apply_path, &source_placement, 1.2504, 2.0004),
        fs::read_to_string(tsx).unwrap()
    );

    for (path, added_media) in [
        (&motion_path, &placement["media"]),
        (&graphic_path, &placement["media"]),
        (&apply_path, &source_placement["media"]),
    ] {
        let added_media = added_media.as_str().unwrap();
        let (placed, placed_rev) = Project::load_revision(path).unwrap();
        scratch.run(&["undo", path.to_str().unwrap()]);
        let (mut undone, undo_rev) = Project::load_revision(path).unwrap();
        // Timeline undo removes the placed item but keeps unused library media.
        assert_ne!(undo_rev, placed_rev);
        assert_eq!(
            undone.media.remove(added_media).as_ref(),
            placed.media.get(added_media)
        );
        assert_eq!(undone, before);
    }
}

#[test]
fn m5_motion_rejects_locked_incompatible_and_ambiguous_tracks_without_writing() {
    let scratch = Scratch::new();
    let project = scratch.project("Forbidden tracks");
    let mut fixture = Project::load(&project).unwrap();
    let video = fixture
        .tracks
        .iter_mut()
        .find(|t| t.kind == TrackKind::Video)
        .unwrap();
    video.name = "Locked".into();
    video.locked = true;
    let mut ambiguous = video.clone();
    ambiguous.id = "ambiguous-one".into();
    ambiguous.name = "Ambiguous".into();
    ambiguous.locked = false;
    fixture.tracks.push(ambiguous.clone());
    ambiguous.id = "ambiguous-two".into();
    fixture.tracks.push(ambiguous.clone());
    let audio = "sound";
    ambiguous.id = audio.into();
    ambiguous.name = "Sound".into();
    ambiguous.kind = TrackKind::Audio;
    fixture.tracks.push(ambiguous);
    fixture.save(&project).unwrap();
    let before = bundle_snapshot(&project);
    let mut mcp = Mcp::start(&scratch);
    for (track, error) in [
        ("Locked", "locked"),
        (audio, "cannot hold"),
        ("Ambiguous", "use the track ID"),
    ] {
        let cli = scratch.output(&[
            "motion",
            "new",
            "explainer-title",
            project.to_str().unwrap(),
            "--track",
            track,
        ]);
        assert!(
            !cli.status.success() && String::from_utf8_lossy(&cli.stderr).contains(error),
            "{cli:?}"
        );
        assert_eq!(bundle_snapshot(&project), before);
        let rpc = mcp.call(
            "create_motion_graphic",
            json!({"template": "explainer-title", "project": project, "track": track}),
        );
        assert_eq!(rpc["isError"], true, "{rpc}");
        assert!(
            rpc["content"][0]["text"].as_str().unwrap().contains(error),
            "{rpc}"
        );
        assert_eq!(bundle_snapshot(&project), before);
    }
}

fn bundle_snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut result = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            result.insert(path.clone(), None);
            result.extend(bundle_snapshot(&path));
        } else {
            result.insert(path.clone(), Some(fs::read(&path).unwrap()));
        }
    }
    result
}

#[test]
fn m5_cli_and_mcp_refuse_bad_params_without_writing_and_source_round_trips() {
    let scratch = Scratch::new();
    let project = scratch.project("Motion");
    let path = project.to_str().unwrap();
    let project_json = project.join("project.json");
    let before = fs::read(&project_json).unwrap();
    let mut mcp = Mcp::start(&scratch);
    for (template, key, value, raw, error) in [
        (
            "code-walkthrough",
            "steps",
            json!([{"lines":[100], "caption":"Focus"}]),
            r#"[{"lines":[100], "caption":"Focus"}]"#,
            "params.steps[0].lines[0]",
        ),
        (
            "code-diff",
            "language",
            json!("invalid"),
            "invalid",
            "params.language",
        ),
        (
            "function-plot",
            "domain",
            json!([2, -2]),
            "[2, -2]",
            "params.domain must be increasing",
        ),
        (
            "function-plot",
            "range",
            json!([0]),
            "[0]",
            "params.range needs at least 2 items",
        ),
        (
            "function-plot",
            "tangentPoint",
            json!(12),
            "12",
            "params.tangentPoint must be inside",
        ),
        (
            "function-plot",
            "expression",
            json!("x; Date.now()"),
            "x; Date.now()",
            "params.expression",
        ),
        (
            "bar-race",
            "series",
            json!([{"label":"a","values":[1,2]},{"label":"b","values":[1,2,3]}]),
            r#"[{"label":"a","values":[1,2]},{"label":"b","values":[1,2,3]}]"#,
            "params.series[1].values must have 2 steps",
        ),
        (
            "explainer-title",
            "accent",
            json!("blue"),
            "blue",
            "params.accent must be a #RRGGBB color",
        ),
        (
            "explainer-title",
            "unknown",
            json!("hi"),
            "hi",
            "unknown parameter",
        ),
    ] {
        let arg = format!("{key}={raw}");
        let result = scratch.output(&["motion", "new", template, path, "--param", &arg]);
        assert!(
            !result.status.success() && String::from_utf8_lossy(&result.stderr).contains(error),
            "{result:?}"
        );
        let rpc = mcp.call(
            "create_motion_graphic",
            json!({"project": project, "template": template, "params": { (key): value }}),
        );
        assert_eq!(rpc["isError"], true, "{rpc}");
        assert!(
            rpc["content"][0]["text"].as_str().unwrap().contains(error),
            "{rpc}"
        );
        assert_eq!(fs::read(&project_json).unwrap(), before);
    }
    for flags in [
        &["--at", "-1"][..],
        &["--duration", "0"],
        &["--track", "no-such-track"],
    ] {
        let mut args = vec!["motion", "new", "explainer-title", path];
        args.extend(flags);
        let out = scratch.output(&args);
        assert!(!out.status.success(), "{args:?}");
        if flags == ["--duration", "0"] {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.contains("duration must be positive") && !stderr.contains("millisecond"), "{stderr}");
        }
        assert_eq!(fs::read(&project_json).unwrap(), before);
    }
    let file = scratch.0.join("params.json");
    fs::write(
        &file,
        r##"{"title":"From the file","subtitle":"Two sources","accent":"#123456"}"##,
    )
    .unwrap();
    let placement = scratch.run(&[
        "motion",
        "new",
        "explainer-title",
        path,
        "--param",
        "title=Override=literal",
        "--params-json",
        file.to_str().unwrap(),
    ]);
    assert_eq!(
        placement["params"],
        json!({"title":"Override=literal","subtitle":"Two sources","accent":"#123456"})
    );
    let source = saved_source(&project, &placement, 0., 3.);
    let printed = passed(scratch.output(&["source", "print", path, "--tsx"]));
    let rpc = mcp_value(mcp.call(
        "apply_timeline",
        json!({
            "project": project, "source": String::from_utf8(printed).unwrap()
        }),
    ));
    assert_eq!(rpc["applied"], false, "{rpc}");
    assert_eq!(rpc["ops"], json!([]), "{rpc}");
    assert_eq!(rpc["diagnostics"], json!([]), "{rpc}");
    assert_eq!(rpc["conflicts"], json!([]), "{rpc}");
    assert_eq!(saved_source(&project, &placement, 0., 3.), source);
}
