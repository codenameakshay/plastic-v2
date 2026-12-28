use super::*;
use serde_json::json;

#[test]
fn chat_mailbox_is_proof_only_and_requires_a_target_pid() {
    let mut request = json!({"cmd":"proof_chat", "action":"draft", "text":"A\nB"});
    assert!(parse_command(&request, true).is_err());
    request["pid"] = json!(123);
    assert!(parse_command(&request, false).is_err());
    assert_eq!(
        parse_command(&request, true).unwrap(),
        Command::ProofChat(ChatAction::Draft { text: "A\nB".into() }),
    );
    request["action"] = json!("attach");
    assert!(parse_command(&request, true).is_err());
    request["path"] = json!("/tmp/with spaces.png");
    assert_eq!(
        parse_command(&request, true).unwrap(),
        Command::ProofChat(ChatAction::Attach { path: "/tmp/with spaces.png".into() }),
    );
}

#[test]
fn multi_selection_keeps_primary_first_and_rejects_bad_payloads() {
    let mut request = json!({"cmd":"proof_select_many", "pid":123, "items":["third", "first"]});
    assert!(parse_command(&request, false).is_err());
    assert_eq!(
        parse_command(&request, true).unwrap(),
        Command::ProofSelectMany(vec!["third".into(), "first".into()]),
    );
    request["items"] = json!(["first", ""]);
    assert!(parse_command(&request, true).is_err());
}

#[test]
fn save_mailbox_command_is_allowed_in_normal_builds() {
    let request = json!({"cmd":"save"});
    assert_eq!(parse_command(&request, false).unwrap(), Command::Save);
    assert_eq!(parse_command(&request, true).unwrap(), Command::Save);
}

#[test]
fn a_conflict_can_be_settled_and_a_window_closed_in_normal_builds() {
    for (name, command) in [("keep_yours", Command::KeepYours), ("take_theirs", Command::TakeTheirs),
        ("discard_close", Command::DiscardClose)]
    {
        assert_eq!(parse_command(&json!({"cmd": name}), false).unwrap(), command);
    }
}
