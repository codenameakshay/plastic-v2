use super::*;
use std::{fs, os::unix::fs::PermissionsExt, thread};

#[test]
fn x1_close_refuses_to_replace_a_conversation_with_an_unsent_composer_draft() -> Result<()> {
    let scratch = tests::Scratch::new();
    for draft in [
        ComposerDraft { text: "finish the cut".into(), attachments: vec![] },
        ComposerDraft { text: String::new(), attachments: vec![scratch.0.join("reference.mov")] },
    ] {
        let mut conversation = Conversation::new(Some(Provider::Claude));
        conversation.model.begin("Existing transcript".into());

        assert!(conversation.close(&scratch.0, &draft, ConversationExit::Close).is_err());
        assert!(conversation.close(&scratch.0, &draft, ConversationExit::New).is_err());
        assert!(matches!(conversation.model.rows.as_slice(), [Row::User(text)] if text == "Existing transcript"));
        assert!(!draft.is_empty());
    }
    Ok(())
}

#[test]
fn x1_close_keeps_inflight_and_queued_replies_in_the_original_transcript() -> Result<()> {
    let scratch = tests::Scratch::new();
    let dir = &scratch.0;
    let state = dir.join(".plastic");
    fs::create_dir(&state)?;
    let agent = dir.join("fake-claude");
    let fake = include_str!("../../tests/chat/fake-agent.sh").replace(
        "IFS= read -r prompt",
        "IFS= read -r prompt\n: > .plastic/x1-waiting\nwhile [ -f .plastic/x1-release ]; do /bin/sleep 0.05; done",
    );
    fs::write(&agent, fake)?;
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o700))?;
    fs::write(state.join("chat-proof-preset"), "")?;
    fs::write(state.join("chat-proof-args-only"), "")?;
    let gate = state.join("x1-release");
    fs::write(&gate, "")?;
    let request = |user: &str| Request {
        provider: Provider::Claude,
        agent: agent.clone(),
        dir: dir.clone(),
        playhead: 0.,
        selection: vec![],
        session: None,
        choice: Default::default(),
        skills: vec![],
        user: user.into(),
        attachments: vec![],
    };
    let mut visible = Conversation::new(Some(Provider::Claude));
    assert!(visible.launch(request("First turn"), process::x1_fake_turn));
    assert!(visible.queued.add(request("Queued turn")));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !state.join("x1-waiting").is_file() {
        assert!(Instant::now() < deadline, "fake provider did not start the first turn");
        thread::sleep(Duration::from_millis(5));
    }

    let Ok(Some(mut background)) = visible.close(dir, &ComposerDraft::default(), ConversationExit::Close) else {
        panic!("Close must return immediately and leave the conversation running");
    };
    assert!(visible.model.rows.is_empty());
    let store = history::History::new(dir);
    let original_id = store.list()?[0].id;
    visible.model.begin("A new conversation".into());
    fs::remove_file(gate)?;

    let deadline = Instant::now() + Duration::from_secs(10);
    while background.active.is_some() || !background.queued.is_empty() {
        assert!(Instant::now() < deadline, "background conversation did not finish");
        if background.active.is_none() {
            fs::write(state.join("chat-proof-expect-resume"), "")?;
            background.launch_next(process::x1_fake_turn);
        }
        background.drain(dir);
        thread::sleep(Duration::from_millis(5));
    }

    assert!(matches!(visible.model.rows.as_slice(), [Row::User(new)] if new == "A new conversation"));
    assert_eq!(store.list()?.len(), 1);
    let original = store.open(original_id)?;
    assert!(matches!(original.rows.as_slice(), [
        Row::User(first), Row::Assistant { text: a, .. },
        Row::User(second), Row::Assistant { text: b, .. },
    ] if first == "First turn" && second == "Queued turn"
        && a == "I will move the title." && b == "I will move the title."));
    Ok(())
}

#[test]
fn new_chat_keeps_the_transcript_but_discards_the_previous_queue() -> Result<()> {
    let scratch = tests::Scratch::new();
    let dir = &scratch.0;
    let mut visible = Conversation::new(Some(Provider::Claude));
    visible.model.begin("Existing transcript".into());
    visible.history_dirty = true;
    assert!(visible.queued.add(Request {
        provider: Provider::Claude,
        agent: dir.join("must-not-launch"),
        dir: dir.clone(),
        playhead: 0.,
        selection: vec![],
        session: Some("old-session".into()),
        choice: Default::default(),
        skills: vec![],
        user: "Queued edit".into(),
        attachments: vec![],
    }));
    assert!(matches!(visible.close(dir, &ComposerDraft::default(), ConversationExit::New), Ok(None)));
    assert!(visible.model.rows.is_empty() && visible.queued.is_empty());
    let store = history::History::new(dir);
    let entries = store.list()?;
    assert_eq!(entries.len(), 1);
    assert!(matches!(store.open(entries[0].id)?.rows.as_slice(),
        [Row::User(text)] if text == "Existing transcript"));
    Ok(())
}

#[test]
fn x1_detached_chat_retries_a_failed_history_checkpoint_when_idle() -> Result<()> {
    let scratch = tests::Scratch::new();
    let dir = &scratch.0;
    fs::write(dir.join(".plastic"), b"block history directory creation")?;

    let mut conversation = Conversation::new(Some(Provider::Claude));
    conversation.model.begin("Keep this completed turn".into());
    conversation.history_dirty = true;
    conversation.drain(dir);
    assert!(conversation.history_dirty, "failed checkpoint must remain retryable");
    assert_eq!(conversation.model.rows.iter().filter(|row| matches!(row, Row::Error(_))).count(), 1);
    conversation.drain(dir);
    assert_eq!(
        conversation.model.rows.iter().filter(|row| matches!(row, Row::Error(_))).count(),
        1,
        "a transient storage failure must not trigger a write attempt on every editor tick"
    );

    fs::remove_file(dir.join(".plastic"))?;
    fs::create_dir(dir.join(".plastic"))?;
    thread::sleep(Duration::from_millis(110));
    conversation.drain(dir);

    assert!(!conversation.history_dirty, "idle detached chat should checkpoint after storage recovers");
    assert_eq!(history::History::new(dir).list()?.len(), 1);
    assert_eq!(conversation.model.rows.iter().filter(|row| matches!(row, Row::Error(_))).count(), 1);
    Ok(())
}
