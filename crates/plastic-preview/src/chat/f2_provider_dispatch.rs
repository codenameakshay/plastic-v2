use super::super::{
    ComposerDraft, Conversation, ConversationExit, Row,
    f2_provider_settings::{Blocked, Settings},
    tests::Scratch,
};
use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
fn f2_queued_disabled_and_signed_out_drafts_retry_once() -> Result<()> {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    for name in ["home", "library", ".plastic"] {
        fs::create_dir(dir.join(name))?;
    }
    let settings = Settings::at(Some(&dir.join("home")))?;
    let agent = dir.join("fake-claude");
    let fake = include_str!("../../tests/chat/fake-agent.sh")
        .replace(
            "set -eu\n",
            r#"set -eu
root=${0%/*}
export HOME="$root/home" PLASTIC_LIBRARY="$root/library"
if [ "${1:-}" = auth ]; then
    if [ -f "$root/signed-in" ]; then
        printf '%s\n' '{"loggedIn":true}'
        exit 0
    fi
    printf '%s\n' '{"loggedIn":false}'
    exit 1
fi
"#,
        )
        .replace(
            "IFS= read -r prompt",
            "IFS= read -r prompt\nprintf '%s\\n' \"$prompt\" >> .plastic/f2-prompts",
        );
    fs::write(&agent, fake)?;
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o700))?;
    for name in ["chat-proof-preset", "chat-proof-args-only"] {
        fs::write(dir.join(".plastic").join(name), "")?;
    }
    let start = |request| Job::launch_checked(request, &settings, run_fake_turn);
    let mut conversation = Conversation::new(Some(Provider::Claude));
    let user = "Keep this original line.\nRecheck the cut.";
    assert!(conversation.queued.add(Request {
        provider: Provider::Claude,
        agent: agent.clone(),
        dir: dir.clone(),
        playhead: 1.25,
        selection: vec!["clip".into()],
        session: None,
        choice: Default::default(),
        skills: vec![],
        user: user.into(),
        attachments: vec![],
    }));
    settings.set(Provider::Claude, false)?;
    assert!(conversation.launch_next(start));
    assert!(
        matches!(&conversation.repair, Some((request, Blocked::Disabled)) if request.user == user)
    );
    assert!(!dir.join(".plastic/f2-prompts").exists());
    assert!(conversation.model.rows.is_empty());
    let disabled = conversation.repair.as_ref().unwrap().0.clone();

    settings.set(Provider::Claude, true)?;
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o600))?;
    assert!(conversation.retry(&disabled, Some(agent.clone()), start));
    assert!(
        matches!(&conversation.repair, Some((request, Blocked::Missing)) if request.user == user)
    );
    assert!(!dir.join(".plastic/f2-prompts").exists());
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o700))?;
    let missing = conversation.repair.as_ref().unwrap().0.clone();
    assert!(!conversation.retry(&disabled, Some(agent.clone()), start), "an obsolete Retry click cannot send the current draft");
    assert!(conversation.retry(&missing, Some(agent.clone()), start));
    conversation = conversation
        .close(dir, &ComposerDraft::default(), ConversationExit::Close)
        .expect("close running chat")
        .expect("keep the running chat");
    assert!(
        super::super::history::History::new(dir).list()?.is_empty(),
        "a blocked draft became a saved turn"
    );
    let drain = |conversation: &mut Conversation| {
        let deadline = Instant::now() + Duration::from_secs(6);
        while conversation.active.is_some() {
            assert!(Instant::now() < deadline, "fake turn did not finish");
            conversation.drain(dir);
            thread::sleep(Duration::from_millis(5));
        }
    };
    drain(&mut conversation);
    assert!(
        matches!(&conversation.repair, Some((request, Blocked::SignIn)) if request.user == user)
    );
    assert!(
        !dir.join(".plastic/f2-prompts").exists(),
        "prompt reached signed-out provider"
    );
    assert!(
        conversation.model.rows.is_empty(),
        "blocked launch left a phantom turn"
    );

    fs::write(dir.join("signed-in"), "")?;
    let signed_out = conversation.repair.as_ref().unwrap().0.clone();
    assert!(conversation.retry(&signed_out, Some(agent.clone()), start));
    assert!(!conversation.retry(&signed_out, Some(agent.clone()), start));
    drain(&mut conversation);
    assert!(!conversation.retry(&signed_out, Some(agent), start));
    let prompts = fs::read_to_string(dir.join(".plastic/f2-prompts"))?;
    let [line] = prompts
        .lines()
        .collect::<Vec<_>>()
        .try_into()
        .expect("send the draft exactly once");
    let wire: serde_json::Value = serde_json::from_str(line)?;
    assert_eq!(wire["message"]["content"][0]["text"], user);
    assert!(
        matches!(conversation.model.rows.as_slice(), [Row::User(text), Row::Assistant { .. }] if text == user)
    );
    Ok(())
}
