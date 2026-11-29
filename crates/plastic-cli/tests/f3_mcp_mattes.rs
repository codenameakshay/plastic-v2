#[path = "../../../parity/contracts/support.rs"]
mod support;

use anyhow::{Context, Result};
use plastic_core::{history, matte::unprepared_behind_subject, model::Project, tsx};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use support::{Fixture, passed, run};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn call(input: &mut impl Write, output: &mut impl BufRead, name: &str, args: Value) -> Result<Value> {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":name,"arguments":args}});
    writeln!(input, "{request}")?;
    input.flush()?;
    let mut line = String::new();
    output.read_line(&mut line)?;
    Ok(serde_json::from_str::<Value>(&line)?["result"].clone())
}

fn fixture_vision(f: &Fixture) -> Result<std::ffi::OsString> {
    let mask: Vec<_> = (0..320 * 180).map(|i| if i % 320 < 160 { 255 } else { 0 }).collect();
    fs::write(f.path("home/mask.gray"), mask)?;
    for (file, script) in [
        ("bin/swiftc", "#!/bin/bash\nset -euo pipefail\nfor output do :; done\n/bin/cp \"$HOME/fixture-vision\" \"$output\"\n"),
        ("home/fixture-vision", r#"#!/bin/bash
set -euo pipefail
test "$4" = 320
test "$5" = 180
frames=$(/usr/bin/awk -v from="$2" -v to="$3" 'BEGIN { print int((to-from)*12+0.5) }')
printf 'inference\n' >> "$HOME/inferences"
printf 'first %s frames %s\n' "$2" "$frames" >&2
for ((i=0; i<frames; i++)); do
    /bin/cat "$HOME/mask.gray"
done
"#),
    ] {
        f.write(file, script);
        fs::set_permissions(f.path(file), fs::Permissions::from_mode(0o755))?;
    }
    Ok(std::env::join_paths(std::iter::once(f.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").context("PATH")?)))?)
}

#[test]
fn f3_mcp_apply_queues_caption_and_code_mattes() -> Result<()> {
    let f = Fixture::new();
    let interview = f.path("interview.mp4");
    let cli = f.command();
    passed(run(Command::new("ffmpeg")
        .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=0x234567:s=320x180:r=12:d=2",
            "-threads", "1", "-pix_fmt", "yuv420p"])
        .arg(&interview), None));
    let base: Project = serde_json::from_value(json!({
        "id": "f3", "name": "Interview",
        "canvas": {"width": 320, "height": 180, "fps": 24, "sample_rate": 48000},
        "media": {"interview": {"name": "Interview", "path": interview, "type": "video",
            "width": 320, "height": 180, "duration": "2s", "has_audio": false}},
        "tracks": []
    }))?;
    let base = tsx::apply(None, &base, r#"<timeline><track id="footage">
        <clip id="clip" src="interview" start={0} end={2} />
        </track></timeline>"#, &f.project, false)?.project;
    base.save(&f.project)?;
    let (_, revision) = Project::load_revision(&f.project)?;
    let no_op_project = f.path("a-no-op.plastic");
    let awaiting = tsx::apply(None, &base, r#"<timeline>
        <track id="words" kind="caption">
          <caption id="caption" start={0} end={0.5} captionText="Existing words"
            captionComposition={{mode:"behind-subject",fallback:"front"}} />
        </track>
        <track id="footage"><clip id="clip" src="interview" start={0} end={2} /></track>
        </timeline>"#, &no_op_project, false)?.project;
    awaiting.save(&no_op_project)?;
    let initial = history::read_timeline_source(&no_op_project)?;

    let mut server = Server(f.command().env("PATH", fixture_vision(&f)?).arg("mcp")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
    let mut input = server.0.stdin.take().context("MCP stdin")?;
    let mut output = BufReader::new(server.0.stdout.take().context("MCP stdout")?);
    let unchanged = call(&mut input, &mut output, "apply_timeline",
        json!({"project":no_op_project,"source":initial}))?;
    assert_eq!(unchanged["isError"], false, "{unchanged}");
    let no_op: Value = serde_json::from_str(unchanged["content"][0]["text"].as_str().context("MCP no-op report")?)?;
    assert_eq!(no_op["applied"], false, "{no_op}");
    let source = format!(r#"// plastic:rev {revision}
        <timeline>
          <track id="words" kind="caption">
            <caption id="caption" start={{0}} end={{0.5}} captionText="Opening"
              captionComposition={{{{mode:"behind-subject",fallback:"front"}}}} />
          </track>
          <track id="graphics">
            <code id="graphic" start={{1}} end={{1.5}}
              captionComposition={{{{mode:"behind-subject",fallback:"front"}}}}
              codeComposition={{{{width:320,height:180,source:"export default function Graphic({{width}}) {{ return <div style={{{{width}}}}>Opening</div>; }}"}}}} />
          </track>
          <track id="footage"><clip id="clip" src="interview" start={{0}} end={{2}} /></track>
        </timeline>"#);
    let reply = call(&mut input, &mut output, "apply_timeline",
        json!({"project":f.project,"source":source,"rev":revision}))?;
    assert_eq!(reply["isError"], false, "{reply}");
    let applied: Value = serde_json::from_str(reply["content"][0]["text"].as_str().context("MCP apply report")?)?;
    assert_eq!(applied["applied"], true, "{applied}");

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let project = Project::load(&f.project)?;
        if unprepared_behind_subject(&project).is_empty() {
            let bindings: Vec<_> = project.tracks.iter().flat_map(|track| &track.items)
                .filter_map(|item| item.bound_matte()).collect();
            assert_eq!(bindings.len(), 2);
            for (binding, matte) in bindings {
                assert_eq!(binding.clip, "clip");
                let file = project.media_path(&f.project, &matte.media).context("missing mask asset")?;
                assert!(plastic_media::probe::probe(&file)?.video.is_some());
            }
            let revisions = history::list(&f.project)?;
            assert_eq!(revisions[0].label, "prepare behind-subject mattes");
            break;
        }
        anyhow::ensure!(Instant::now() < deadline, "MCP did not prepare caption and code mattes");
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(input);
    assert!(server.0.wait()?.success());
    assert_eq!(Project::load(&no_op_project)?, awaiting, "no-op must not start matte preparation");
    assert!(!no_op_project.join("mattes").exists());
    assert_eq!(fs::read_to_string(f.path("home/inferences"))?, "inference\ninference\n");
    Ok(())
}
