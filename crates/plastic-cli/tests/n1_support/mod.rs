use crate::support::{Fixture, parse_json};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};

pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn mcp_json(f: &Fixture, name: &str, arguments: Value) -> Value {
    let response = mcp_call(f, name, arguments);
    assert_eq!(response["isError"], false, "{response}");
    parse_json(response["content"][0]["text"].as_str().unwrap())
}

pub fn mcp_call(f: &Fixture, name: &str, arguments: Value) -> Value {
    mcp_call_with(f.command(), name, arguments)
}

pub fn mcp_call_with(mut command: Command, name: &str, arguments: Value) -> Value {
    let mut child = Running(
        command
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut input = child.0.stdin.take().unwrap();
    let mut output = BufReader::new(child.0.stdout.take().unwrap());
    let mut request = |id, method, params: Value| {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        assert_ne!(output.read_line(&mut line).unwrap(), 0, "{method}");
        let response = parse_json(&line);
        assert_eq!(response["id"], id, "{response}");
        assert!(response["result"].is_object(), "{response}");
        response["result"].clone()
    };
    assert_eq!(
        request(
            1,
            "initialize",
            json!({
                "protocolVersion":"2025-06-18", "capabilities":{},
                "clientInfo":{"name":"n1-contract","version":"1"}
            })
        )["serverInfo"]["name"],
        "plastic"
    );
    let response = request(2, "tools/call", json!({"name":name, "arguments":arguments}));
    drop(input);
    assert!(child.0.wait().unwrap().success());
    response
}
