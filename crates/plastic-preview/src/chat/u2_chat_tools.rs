use super::*;

#[test]
fn saved_transcript_keeps_local_tool_inputs_and_results_with_the_right_action() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut model = Model::new(Some(Provider::Claude));
    model.begin("Find the title".into());
    let messages = [
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"first","name":"Bash","input":{"command":"plastic verify ."}},{"type":"tool_use","id":"second","name":"mcp__plastic__get_project","input":{"path":"."}}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"second","content":[{"type":"text","text":"Found the title"}]},{"type":"tool_result","tool_use_id":"first","is_error":true,"content":"A clip is missing"}]}}"#,
    ];
    let mut stream = stream::Stream::default();
    for line in messages {
        for event in stream.line(Provider::Claude, line.as_bytes()) {
            model.update(Provider::Claude, Update::Stream(event));
        }
    }
    store.save(&mut model).unwrap();
    let opened = store.open(model.conversation.unwrap()).unwrap();
    let [Row::User(_), Row::Tool(first), Row::Tool(second)] = &opened.rows[..] else {
        panic!("Expected a single row for each tool");
    };
    assert_eq!(first.label, "plastic verify");
    assert_eq!(first.input.as_deref(), Some("plastic verify ."));
    assert_eq!(first.result.as_deref(), Some("Error: A clip is missing"));
    assert_eq!(second.input.as_deref(), Some(r#"{"path":"."}"#));
    assert_eq!(second.result.as_deref(), Some("Result: Found the title"));
}
