#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use support::{Fixture, ffprobe, parse_json, passed, run};

fn incompatible(f: &Fixture) {
    passed(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=320x180:r=12:d=2",
        "-c:v", "ffv1", "-threads", "1",
    ]).arg(f.path("incompatible.mkv")).output().unwrap());
}

fn mcp(f: &Fixture, name: &str, arguments: Value) -> Value {
    mcp_with(f.command(), name, arguments)
}

fn mcp_with(mut cmd: Command, name: &str, arguments: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}});
    let out = run(cmd.arg("mcp"), Some(&format!("{request}\n")));
    let result = &parse_json(&passed(out))["result"];
    assert_eq!(result["isError"], false, "{result}");
    parse_json(result["content"][0]["text"].as_str().unwrap())
}

#[test]
fn bf1_no_proxy_skips_encoding_on_cli_and_mcp() {
    let f = Fixture::new();
    incompatible(&f);
    let source = fs::read(f.path("incompatible.mkv")).unwrap();
    let cli = f.json(&["media", "add", "$project", "incompatible.mkv", "--id", "skip-cli", "--no-proxy"]);
    assert_eq!(cli["media"], "skip-cli");
    let mcp = mcp(&f, "add_media", json!({
        "project":f.project, "file":f.path("incompatible.mkv"), "id":"skip-mcp", "noProxy":true
    }));
    assert_eq!(mcp["added"][0]["media"], "skip-mcp");
    assert!(!f.path("library/demo.plastic-proxies").exists());
    let conflict = f.output(&["media", "add", "$project", "incompatible.mkv", "--no-proxy", "--proxy-later"], None);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("cannot be used with"));
    assert_eq!(fs::read(f.path("incompatible.mkv")).unwrap(), source);
}

#[test]
fn bf1_proxy_job_exits_import_reports_progress_and_publishes() {
    let f = Fixture::new();
    incompatible(&f);
    let real = passed(Command::new("/usr/bin/which").arg("ffmpeg").output().unwrap());
    f.write("bin/ffmpeg", r#"#!/bin/bash
set -euo pipefail
if [[ "${1:-}" == -progress ]]; then
  printf '%s' "$TMPDIR" > "$BF1_PROXY_TMPDIR"
  printf 'out_time_us=800000\nspeed=0.5x\nprogress=continue\n' > "$2"
  shift 3
  for ((i=0;i<200;i++)); do
    if [[ -f "$BF1_PROXY_RELEASE" ]]; then exec "$BF1_PROXY_FFMPEG" "$@"; fi
    sleep 0.1
  done
  exit 78
fi
exec "$BF1_PROXY_FFMPEG" "$@"
"#);
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(std::iter::once(f.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()))).unwrap();
    let command = || {
        let mut cmd = f.command();
        cmd.env("PATH", &path)
            .env("BF1_PROXY_RELEASE", f.path("release"))
            .env("BF1_PROXY_FFMPEG", real.trim())
            .env("BF1_PROXY_TMPDIR", f.path("proxy-tmpdir"));
        cmd
    };
    let output: Output = run(command()
        .args(["--json", "media", "add"])
        .arg(&f.project)
        .args(["incompatible.mkv", "--proxy-later"]), None);
    assert!(String::from_utf8_lossy(&output.stderr).contains("queued"),
        "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let imported = parse_json(&passed(output));
    let job = &imported["proxy_status"];
    let id = job["jobId"].as_str().unwrap();
    assert_eq!(job["state"], "queued");
    let log = Path::new(job["logPath"].as_str().unwrap());
    let deadline = Instant::now() + Duration::from_secs(12);
    let status = || f.json(&["media", "proxy-job", id]);
    let in_progress = loop {
        let job = status();
        if job["percent"] == 40 && fs::read_to_string(log).unwrap().contains("40%, ETA 3s") {
            break job;
        }
        assert_eq!(job["state"], "running", "{job}; {}", fs::read_to_string(log).unwrap());
        assert!(Instant::now() < deadline, "{job}; {}", fs::read_to_string(log).unwrap());
        std::thread::sleep(Duration::from_millis(100));
    };
    let concurrent = f.json(&["media", "add", "$project", "incompatible.mkv", "--id", "during-proxy", "--no-proxy"]);
    assert_eq!(concurrent["media"], "during-proxy");
    assert_eq!(status()["state"], "running", "another import waited for the encoder");
    f.write("release", "");
    assert_eq!(in_progress["eta_seconds"], 3);
    let deadline = Instant::now() + Duration::from_secs(12);
    let complete = loop {
        let job = status();
        if job["state"] != "running" { break job; }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(complete["state"], "done", "{complete}");
    assert_eq!(complete["percent"], 100);
    assert_eq!(complete["eta_seconds"], 0);
    let proxy = &complete["result"]["proxy_status"];
    assert_eq!(proxy["state"], "ready");
    let stream = &ffprobe(Path::new(proxy["path"].as_str().unwrap()))["streams"][0];
    assert_eq!(stream["nb_frames"], "24");
    let from_mcp = mcp(&f, "proxy_job_status", json!({"job_id":id}));
    assert_eq!(from_mcp, complete);
    fs::remove_file(f.path("proxy-tmpdir")).unwrap();
    // New footage: the first file's finished proxy would be reused without an encode.
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(f.path("incompatible.mkv"))
        .args(["-t", "1", "-c", "copy"]).arg(f.path("second.mkv")).output().unwrap());
    let via_mcp = mcp_with(command(), "add_media", json!({
        "project": f.project, "file": f.path("second.mkv"), "id": "deferred-mcp", "proxyLater": true
    }));
    let id = via_mcp["added"][0]["proxy_status"]["jobId"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let job = f.json(&["media", "proxy-job", id]);
        if job["state"] != "running" {
            assert_eq!(job["result"]["proxy_status"]["state"], "ready", "{job}");
            break;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(100));
    }
    // The job outlives the tool call, whose own temp folder is deleted.
    assert_eq!(Path::new(&fs::read_to_string(f.path("proxy-tmpdir")).unwrap()), f.dir.0);
}
