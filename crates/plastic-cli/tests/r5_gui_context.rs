#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::json;
use std::io::Write;
use std::process::{Command, Stdio};
use support::{Scratch, parse_json, passed};

#[test]
fn r5_cli_and_mcp_return_displayed_frame_and_export_state_without_opening_a_window() {
    let scratch = Scratch::new();
    let project = scratch.0.join("context.plastic");
    let exe = env!("CARGO_BIN_EXE_plastic");
    let cli = || {
        let mut process = Command::new(exe);
        process.env("HOME", &scratch.0).env("PLASTIC_LIBRARY", scratch.0.join("library"));
        process
    };
    passed(cli().args(["project", "create", "Context", "--out"]).arg(&project).output().unwrap());
    let state = project.join(".plastic/app.json");
    std::fs::create_dir_all(state.parent().unwrap()).unwrap();
    let expected = json!({"pid": std::process::id(), "frame":120, "shown_frame":96,
        "playhead":5.0, "displayed_playhead":4.0, "selection":"clip2", "zoom":60.0,
        "exporting":{"out":"out.mp4","stage":"video","progress":0.4},
        "export_result":null});
    std::fs::write(&state, expected.to_string()).unwrap();
    let cli_context = || parse_json(&passed(cli().args(["app", "context"]).arg(&project).output().unwrap()));
    let mcp_context = || {
        let mut mcp = cli().arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"app_context","arguments":{"project":project}}});
        writeln!(mcp.stdin.take().unwrap(), "{request}").unwrap();
        let reply = parse_json(&passed(mcp.wait_with_output().unwrap()));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        parse_json(reply["result"]["content"][0]["text"].as_str().unwrap())
    };
    let mut expected = expected;
    expected["running"] = json!(true);
    expected["project"] = json!(project);
    assert_eq!(cli_context(), expected);
    assert_eq!(mcp_context(), expected);

    expected["exporting"] = json!(null);
    expected["export_result"] = json!({"state":"finished","out":"out.mp4",
        "warnings":["Audio exceeded full scale"],"log_path":"export.log","error":null});
    std::fs::write(&state, expected.to_string()).unwrap();
    assert_eq!(cli_context(), expected);
    assert_eq!(mcp_context(), expected);
}
