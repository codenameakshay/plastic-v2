//! A local stream for the real Chat panel. No agent, tool, or network call runs.

use super::*;
use serde_json::json;
use std::io::{BufRead, Write};

pub(crate) fn chat_fixture(args: &[String]) -> Result<bool> {
    if !enabled() || args.first().map(String::as_str) != Some("-p")
        || std::env::var("PLASTIC_PROOF_CHAT_FIXTURE").as_deref() != Ok("1")
    {
        return Ok(false);
    }
    let project = std::env::current_dir()?.canonicalize()?;
    library(&project)?;
    let sidecars = project.join(".plastic");
    anyhow::ensure!(sidecars.symlink_metadata()?.is_dir(), "invalid design capture sidecar directory");
    let mut prompt = String::new();
    std::io::stdin().lock().read_line(&mut prompt)?;
    let mut stdout = std::io::stdout().lock();
    let mut emit = |value: serde_json::Value| -> Result<()> {
        writeln!(stdout, "{value}")?;
        stdout.flush()?;
        Ok(())
    };
    emit(json!({"type":"system", "subtype":"init", "session_id":"design-capture"}))?;
    if prompt.contains("Check the missing voiceover") {
        emit(json!({"type":"result", "subtype":"error_during_execution", "is_error":true,
            "errors":["The voiceover file is missing. Relink it in Media, then try again."]}))?;
        return Ok(true);
    }
    emit(json!({"type":"stream_event", "event":{"type":"message_start"}}))?;
    emit(json!({"type":"stream_event", "event":{"type":"content_block_delta", "delta":{
        "type":"text_delta", "text":"I’ll check the opening cut and the title timing."}}}))?;
    emit(json!({"type":"assistant", "message":{"content":[{
        "type":"tool_use", "id":"opening", "name":"Bash",
        "input":{"command":"plastic source print . --tsx --from 0 --to 8"}
    }]}}))?;
    let release = sidecars.join("design-capture-release");
    let deadline = Instant::now() + Duration::from_secs(30);
    while !release.is_file() {
        anyhow::ensure!(Instant::now() < deadline, "design capture did not release the chat fixture");
        std::thread::sleep(Duration::from_millis(30));
    }
    emit(json!({"type":"user", "message":{"content":[{
        "type":"tool_result", "tool_use_id":"opening",
        "content":"Three shots, two captions, and one title in the opening."
    }]}}))?;
    emit(json!({"type":"stream_event", "event":{"type":"message_start"}}))?;
    emit(json!({"type":"stream_event", "event":{"type":"content_block_delta", "delta":{
        "type":"text_delta", "text":"The first title lands one second into the wide shot. Keep the title there, and let the caption clear before the cut to the harbor."}}}))?;
    emit(json!({"type":"result", "subtype":"success", "is_error":false}))?;
    Ok(true)
}
