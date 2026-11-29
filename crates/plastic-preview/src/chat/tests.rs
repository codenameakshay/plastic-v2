use super::*;
use plastic_core::model::{Content, Look, TextStyle};
use plastic_core::time::Time;
use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::Ordering;

#[test]
fn a_retired_project_model_uses_the_cli_default_without_rewriting_preferences() {
    let provider = Provider::Claude;
    let model = Model::new(Some(provider));
    let catalog = models::Catalog::fallback(provider);
    let known = json!({"claude":{"model":"opus"}});
    let retired = json!({"claude":{"model":"claude-retired","effort":"high"}});
    assert_eq!(
        model.turn_choice(provider, &known, Some(&catalog)).unwrap().model.as_deref(),
        Some("opus"),
    );
    assert_eq!(
        model.turn_choice(provider, &retired, Some(&catalog)),
        Some(models::Choice::default()),
    );
    assert_eq!(retired["claude"]["model"], "claude-retired");
}

#[test]
fn a_loading_catalog_only_holds_new_turns_that_need_it() {
    let provider = Provider::Claude;
    let mut model = Model::new(Some(provider));
    let preferences = json!({"claude":{"model":"opus"}});
    assert_eq!(
        model.turn_choice(provider, &json!({}), None),
        Some(models::Choice::default()),
    );
    assert_eq!(model.turn_choice(provider, &preferences, None), None);
    model.sessions[provider as usize] = Some("session".into());
    model.session_choices[provider as usize] =
        Some(models::Choice::read(&json!({"model":"sonnet","effort":"high"})));
    let resumed = model.turn_choice(provider, &preferences, None).unwrap();
    assert_eq!(resumed.model.as_deref(), Some("sonnet"));
    assert_eq!(resumed.effort.as_deref(), Some("high"));
}

#[test]
fn activity_groups_keep_each_run_on_its_side_of_the_assistant_message() {
    let rows = [
        Row::User("Edit this".into()),
        Row::Tool("read".into()),
        Row::Tool("apply".into()),
        Row::Assistant { provider: Provider::Codex, codex_id: None, text: "Done".into() },
        Row::Tool("verify".into()),
    ];
    let groups: Vec<_> = activity_runs(&rows).map(|(index, rows)| (index, rows.len())).collect();
    assert_eq!(groups, vec![(0, 1), (1, 2), (3, 1), (4, 1)]);
}

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "plastic-chat-test-{}-{nonce}-{unique}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn huge_streamed_reply_keeps_a_readable_prefix_and_a_truncation_notice() {
    let mut model = Model::new(Some(Provider::Claude));
    model.begin("Ask for a reply".into());
    for delta in [
        "Reply: \n[Response truncated]".into(),
        "🐱".repeat(40_000),
        "never displayed".into(),
    ] {
        model.update(Provider::Claude, Update::Stream(stream::Event::Text(delta)));
    }
    let Some(Row::Assistant { text, .. }) = model.rows.last() else {
        panic!("missing reply");
    };
    assert!(text.starts_with("Reply: \n[Response truncated]🐱🐱"));
    assert!(text.ends_with("[Response truncated]"));
    assert!(text.len() < 17 * 1024);
}

#[test]
#[ignore = "needs release binaries for plastic and plastic-preview"]
fn fake_agent_streams_then_edits_and_chat_undo_keeps_the_local_draft() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("Project with spaces.plastic");
    let state = dir.join(".plastic");
    fs::create_dir_all(&state).unwrap();
    let agent = scratch.0.join("claude");
    fs::write(&agent, include_bytes!("../../tests/chat/fake-agent.sh")).unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).unwrap();
    let cli = crate::repo_root().join("target/release/plastic");
    assert!(
        cli.is_file(),
        "build the actual plastic CLI before running this integration test"
    );

    let mut baseline = crate::tests::project();
    let title = &mut baseline.tracks[0].items[0];
    title.content = Content::Text {
        text: "Title".into(),
        style: TextStyle::default(),
        look: Look::default(),
    };
    baseline.save(&dir).unwrap();
    fs::write(
        state.join("chat-proof-ops.json"),
        json!([{"op":"move","item":"clip","start":705600000}]).to_string(),
    )
    .unwrap();
    let gate = state.join("chat-proof-wait");
    fs::write(&gate, "").unwrap();
    let (mut files, loaded) = app::AppFiles::open(&dir).unwrap();
    let mut editor = loaded.clone();
    editor.name = "Unsaved project name".into();

    let user = "Move the title\nOne second later".to_string();
    let mut model = Model::new(Some(Provider::Claude));
    model.begin(user.clone());
    let request = Request {
        provider: Provider::Claude,
        agent: agent.clone(),
        dir: dir.clone(),
        playhead: 1.2,
        selection: vec!["clip".into()],
        session: None,
        choice: Default::default(),
        skills: vec![],
        user: user.clone(),
        attachments: vec![],
    };
    let supervisor = cli.with_file_name("plastic-preview");
    let job = process::run_turn_for_test(request, cli.clone(), supervisor.clone()).unwrap();
    let timeout = Duration::from_secs(5);
    while !matches!(model.rows.last(), Some(Row::Assistant { .. })) {
        let update = job.updates().recv_timeout(timeout).unwrap();
        assert!(
            matches!(update, Update::Stream(_)),
            "agent quit before streaming"
        );
        model.update(Provider::Claude, update);
    }
    assert!(
        matches!(&model.rows[0], Row::User(text) if text == "Move the title\nOne second later")
    );
    assert!(
        matches!(&model.rows[1], Row::Assistant { text, .. } if text == "I will move the title.")
    );
    assert_eq!(Project::load(&dir).unwrap(), baseline);
    fs::remove_file(gate).unwrap();
    loop {
        let update = job.updates().recv_timeout(timeout).unwrap();
        let done = matches!(update, Update::Done { .. });
        model.update(Provider::Claude, update);
        if done {
            break;
        }
    }
    assert_eq!(
        model.sessions[Provider::Claude as usize].as_deref(),
        Some("fake-session")
    );
    assert!(matches!(&model.rows[2], Row::Tool(tool) if tool.label == "plastic edit"));
    assert!(
        matches!(&model.rows[3], Row::Assistant { text, .. } if text == "Moved the title one second later.")
    );
    let [
        ..,
        Row::Edits {
            count: 1,
            undo: EditUndo::Available(change),
        },
    ] = model.rows.as_slice()
    else {
        panic!("one undoable edit was not recorded");
    };
    let writer = fs::read_to_string(state.join("chat-proof-writer")).unwrap();
    let writer = writer.trim_end();
    assert!(writer.starts_with("chat:") && (6..=64).contains(&writer.len()));
    let history = plastic_core::history::list(&dir).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].writer.as_deref(), Some(writer));

    let disk = files.disk(true).unwrap().unwrap();
    let observed = plastic_core::merge::merge(&loaded, &editor, &disk);
    assert_eq!(
        observed.project.tracks[0].items[0].start,
        Time::from_millis(1000)
    );
    assert_eq!(observed.project.name, "Unsaved project name");
    let undo = Job::undo(dir.clone(), change.clone()).unwrap();
    let Update::Undone(result) = undo.updates().recv_timeout(timeout).unwrap() else {
        panic!("no Undo result")
    };
    result.unwrap();

    let restored = files.disk(true).unwrap().unwrap();
    assert_eq!(restored, baseline);
    let observed = plastic_core::merge::merge(&disk, &observed.project, &restored);
    assert_eq!(observed.project.tracks[0].items[0].start, Time::ZERO);
    assert_eq!(observed.project.name, "Unsaved project name");
    let history = plastic_core::history::list(&dir).unwrap();
    assert_eq!(history[0].label, "before undo");
    assert_eq!(history[0].writer, None);

    let mut newer = restored;
    newer.name = "Later disk revision".into();
    plastic_core::history::save_with_history(&newer, &dir, "independent save").unwrap();
    let stale_undo = Job::undo(dir.clone(), change.clone()).unwrap();
    let Update::Undone(result) = stale_undo.updates().recv_timeout(timeout).unwrap() else {
        panic!("no stale Undo result")
    };
    assert_eq!(
        result.unwrap_err().to_string(),
        "Edited outside this chat since — use History"
    );
    assert_eq!(Project::load(&dir).unwrap(), newer);

    fs::write(state.join("chat-proof-expect-resume"), "").unwrap();
    let resumed = Request {
        provider: Provider::Claude,
        agent,
        dir: dir.clone(),
        playhead: 0.,
        selection: vec![],
        session: model.sessions[Provider::Claude as usize].clone(),
        choice: Default::default(),
        skills: vec![],
        user,
        attachments: vec![],
    };
    let job = process::run_turn_for_test(resumed, cli, supervisor).unwrap();
    loop {
        if let Update::Done { error, change, .. } = job.updates().recv_timeout(timeout).unwrap() {
            assert_eq!(error, None);
            assert_eq!(change.unwrap().count, 1);
            break;
        }
    }
    let resumed_writer = fs::read_to_string(state.join("chat-proof-writer")).unwrap();
    let resumed_writer = resumed_writer.trim_end();
    assert!(resumed_writer.starts_with("chat:"));
    assert_ne!(resumed_writer, writer);
    let history = plastic_core::history::list(&dir).unwrap();
    assert_eq!(history[0].writer.as_deref(), Some(resumed_writer));
}

#[test]
fn picks_a_project_override_without_changing_the_other_provider_or_resumed_session() {
    let mut chat = Model::new(Some(Provider::Claude));
    let default = json!({});
    assert_eq!(chat.choice(Provider::Claude, &default), models::Choice::default());
    let choices = json!({"claude":{"model":"opus","effort":"high"}, "codex":{"model":"gpt-5.4"}});
    let picked = chat.choice(Provider::Claude, &choices);
    assert_eq!(picked.json(), json!({"model":"opus", "effort":"high"}));
    chat.session_choices[Provider::Claude as usize] = Some(picked);
    chat.update(Provider::Claude, Update::Stream(stream::Event::Session("abc".into())));
    let choices = json!({"claude":{"model":"sonnet"}, "codex":{"model":"gpt-5.4"}});
    assert_eq!(chat.choice(Provider::Claude, &choices).json(), json!({"model":"opus","effort":"high"}));
    assert_eq!(chat.choice(Provider::Codex, &choices).model.as_deref(), Some("gpt-5.4"));
    assert_eq!(Model::new(Some(Provider::Claude)).choice(Provider::Claude, &choices).model.as_deref(), Some("sonnet"));
}
