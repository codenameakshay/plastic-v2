use super::*;

#[test]
fn short_messages_stay_inline_but_long_lines_or_many_lines_get_disclosure() {
    assert!(!message_can_expand(&"🙂".repeat(300)));
    assert!(message_can_expand(&"🙂".repeat(301)));
    assert!(!message_can_expand(&["short"; 8].join("\n")));
    assert!(message_can_expand(&["short"; 9].join("\n")));
}

#[test]
fn copy_uses_the_complete_message_or_reply_and_never_tool_output() {
    let mut model = Model::new(Some(Provider::Claude));
    let original = "A long line. ".repeat(100) + "\nFinal line.";
    model.begin(original.clone());
    model.update(Provider::Claude, Update::Stream(stream::Event::Tool("Read".into())));
    model.update(Provider::Claude, Update::Stream(stream::Event::Text("Reply\nSecond line.".into())));
    let mut copied = Vec::new();
    assert!(model.copy_message(0, |text| copied.push(text)));
    assert!(!model.copy_message(1, |text| copied.push(text)));
    assert!(model.copy_message(2, |text| copied.push(text)));
    assert_eq!(copied, [original, "Reply\nSecond line.".into()]);
}
