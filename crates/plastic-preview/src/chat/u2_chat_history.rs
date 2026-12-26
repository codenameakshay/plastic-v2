use super::*;
use std::{fs, os::unix::fs::symlink};

fn exchange(text: &str, reply: &str) -> Model {
    let mut model = Model::new(Some(Provider::Claude));
    model.begin(text.into());
    model.update(Provider::Claude, Update::Stream(stream::Event::Session("local-session".into())));
    model.update(Provider::Claude, Update::Stream(stream::Event::Text(reply.into())));
    model
}

#[test]
fn history_never_follows_symlinked_directories() {
    for component in [".plastic", ".plastic/chat"] {
        let scratch = tests::Scratch::new();
        let project = scratch.0.join("project");
        let outside = scratch.0.join("outside");
        let store = history::History::new(&project);
        let mut saved = exchange("Outside chat", "Do not read or change");
        fs::create_dir_all(&outside).unwrap();
        history::History::new(&outside).save(&mut saved).unwrap();
        let id = saved.conversation.unwrap();
        let external = outside.join(".plastic/chat");
        let before = fs::read(fs::read_dir(&external).unwrap().next().unwrap().unwrap().path()).unwrap();
        let link = project.join(component);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(if component == ".plastic" { outside.join(".plastic") } else { external.clone() }, link).unwrap();

        assert!(store.list().is_err());
        assert!(store.open(id).is_err());
        assert!(store.save(&mut exchange("Inside chat", "Do not write outside")).is_err());
        assert!(store.rename(id, "Never rename").is_err());
        assert!(store.delete(id).is_err());
        let files = fs::read_dir(&external).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(fs::read(files[0].path()).unwrap(), before);
    }
}

#[test]
fn history_never_reads_or_mutates_a_linked_transcript() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut saved = exchange("Outside chat", "Do not read or change");
    store.save(&mut saved).unwrap();
    let id = saved.conversation.unwrap();
    let folder = scratch.0.join(".plastic/chat");
    let file = fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
    let outside = scratch.0.join("outside.json");
    fs::rename(&file, &outside).unwrap();
    let before = fs::read(&outside).unwrap();
    symlink(&outside, &file).unwrap();

    assert!(store.list().unwrap().is_empty());
    assert!(store.open(id).is_err());
    assert!(store.rename(id, "Never rename").is_err());
    assert!(store.save(&mut saved).is_err());
    assert!(store.delete(id).is_err());
    assert_eq!(fs::read_link(&file).unwrap(), outside);
    assert_eq!(fs::read(outside).unwrap(), before);
}

#[test]
fn conversation_names_are_labels_only_and_empty_history_does_not_create_storage() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    assert!(store.list().unwrap().is_empty());
    assert!(!scratch.0.join(".plastic").exists());
    let mut saved = exchange("Opening", "First reply");
    store.save(&mut saved).unwrap();
    let id = saved.conversation.unwrap();
    store.rename(id, "../../display only").unwrap();
    store.save(&mut saved).unwrap();
    assert_eq!(store.list().unwrap()[0].title, "../../display only");
    assert_eq!(fs::read_dir(scratch.0.join(".plastic/chat")).unwrap().count(), 1);
    assert!(!scratch.0.join("display only").exists());
}

#[test]
fn requesting_delete_twice_preserves_the_open_conversation_until_confirmed() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut open = exchange("Opening", "First reply");
    store.save(&mut open).unwrap();
    let id = open.conversation.unwrap();
    let mut view = HistoryView::new(&store);
    assert_eq!(view.confirm_delete(&store), None);
    view.request_delete(id, "Opening");
    view.request_delete(id, "Opening");
    assert!(store.open(id).is_ok());
    view.confirm_delete = None;
    assert_eq!(view.confirm_delete(&store), None);
    assert!(store.open(id).is_ok());
    view.request_delete(id, "Opening");
    assert_eq!(view.confirm_delete(&store), Some(id));
    assert!(store.open(id).is_err());
    assert!(view.visible().next().is_none());
}

#[test]
fn reopens_an_independent_conversation_with_reply_and_resume_id() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut first = exchange("Set the opening pace", "Trim the long pause.");
    store.save(&mut first).unwrap();
    store.save(&mut exchange("Add end credits", "Credits draft ready.")).unwrap();

    let reopened = history::History::new(&scratch.0).open(first.conversation.unwrap()).unwrap();
    assert_eq!(reopened.sessions[Provider::Claude as usize].as_deref(), Some("local-session"));
    assert!(matches!(&reopened.rows[..], [
        Row::User(prompt), Row::Assistant { provider: Provider::Claude, text, .. }
    ] if prompt == "Set the opening pace" && text == "Trim the long pause."));
    assert_eq!(store.list().unwrap().len(), 2);
    assert!(history::History::new(&scratch.0.join("other.plastic")).list().unwrap().is_empty());
}

#[test]
fn rename_changes_search_without_changing_messages_and_delete_keeps_the_other_chat() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut first = exchange("Opening", "First reply");
    let mut second = exchange("Credits", "Second reply");
    store.save(&mut first).unwrap();
    store.save(&mut second).unwrap();
    let first_id = first.conversation.unwrap();
    let second_id = second.conversation.unwrap();
    store.rename(second_id, "  End Titles  ").unwrap();
    // A later turn must not restore the automatic title.
    store.save(&mut second).unwrap();
    let mut view = HistoryView::new(&store);
    view.query = editing::TextField::new("tItLeS", false);
    assert_eq!(view.visible().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["End Titles"]);
    view.query = editing::TextField::new("credits", false);
    assert!(view.visible().next().is_none());
    let before_delete = store.open(second_id).unwrap();
    assert!(matches!(&before_delete.rows[1], Row::Assistant { text, .. } if text == "Second reply"));
    store.delete(second_id).unwrap();
    assert!(store.open(second_id).is_err());
    assert_eq!(store.list().unwrap().iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Opening"]);
    assert!(store.open(first_id).is_ok());
}

#[test]
fn a_blank_conversation_continues_the_latest_saved_one() {
    let scratch = tests::Scratch::new();
    let project = scratch.0.join("project");
    fs::create_dir_all(&project).unwrap();
    let store = history::History::new(&project);
    let mut saved = exchange("Earlier question", "Earlier answer");
    store.save(&mut saved).unwrap();
    let id = saved.conversation.unwrap();

    // A reopened editor starts with a blank conversation.
    let mut reopened = Conversation::new(None);
    assert!(reopened.continue_latest(&project));
    assert_eq!(reopened.model.conversation, Some(id));
    assert_eq!(reopened.model.sessions[Provider::Claude as usize].as_deref(), Some("local-session"));
    assert!(reopened.model.session_choices[Provider::Claude as usize].is_some(), "the saved choice comes back with the session");
    // The next turn saves into the same file instead of a second one.
    reopened.model.begin("Follow-up".into());
    store.save(&mut reopened.model).unwrap();
    assert_eq!(store.list().unwrap().len(), 1);

    // A conversation that already has messages is left alone.
    let mut busy = Conversation::new(None);
    busy.model.begin("Fresh topic".into());
    assert!(!busy.continue_latest(&project));
    assert_eq!(busy.model.conversation, None);
    // Nothing saved yet: nothing to continue.
    assert!(!Conversation::new(None).continue_latest(&scratch.0.join("empty")));
}

#[test]
fn continue_latest_skips_corrupt_newest_conversation_and_opens_earlier_valid_one() {
    let scratch = tests::Scratch::new();
    let project = scratch.0.join("project");
    fs::create_dir_all(&project).unwrap();
    let store = history::History::new(&project);
    let mut saved = exchange("Earlier valid question", "Earlier valid answer");
    store.save(&mut saved).unwrap();
    let valid_id = saved.conversation.unwrap();

    let chat_dir = project.join(".plastic/chat");
    let valid_file = fs::read_dir(&chat_dir).unwrap().next().unwrap().unwrap().path();
    let valid_mtime = fs::metadata(&valid_file).unwrap().modified().unwrap();
    let corrupt_path = chat_dir.join("ffffffffffffffffffffffffffffffff.json");
    let mut corrupt = fs::File::create(&corrupt_path).unwrap();
    std::io::Write::write_all(
        &mut corrupt,
        br#"{"version":1,"title":"Corrupt","rows":[["future_row","x"]]}"#,
    )
    .unwrap();
    corrupt.set_modified(valid_mtime + Duration::from_secs(10)).unwrap();

    let summaries = store.list().unwrap();
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].title, "Corrupt");
    assert!(store.open(summaries[0].id).is_err());
    assert_eq!(summaries[1].id, valid_id);

    let mut reopened = Conversation::new(None);
    assert!(reopened.continue_latest(&project));
    assert_eq!(reopened.model.conversation, Some(valid_id));
    assert!(matches!(
        reopened.model.rows.as_slice(),
        [Row::User(q), Row::Assistant { text: a, .. }]
            if q == "Earlier valid question" && a == "Earlier valid answer"
    ));
}

#[test]
fn app_chat_model_override_drops_inherited_effort_on_model_change_but_resumes_same_model() {
    let scratch = tests::Scratch::new();
    let project = scratch.0.join("project.plastic");
    let mut p = crate::tests::project();
    p.tracks.iter_mut().for_each(|t| t.items.clear());
    p.save(&project).unwrap();
    let (mut files, _) = app::AppFiles::open(&project).unwrap();
    files.last_command = Some(1);

    let make_conversation = || {
        let mut conversation = Conversation::new(Some(Provider::Claude));
        conversation.model = exchange("Earlier turn", "Earlier reply");
        conversation.model.session_choices[Provider::Claude as usize] = Some(models::Choice {
            model: Some("opus".into()),
            effort: Some("high".into()),
        });
        conversation
    };
    let providers = [(Provider::Claude, PathBuf::from("/bin/true"))];
    let catalog = models::Catalog::fallback(Provider::Claude);
    let target = || app_chat_turn::Target {
        dir: &project,
        playhead: 0.,
        selection: vec![],
        providers: &providers,
        catalogs: [Some(&catalog), None],
        skills: vec![],
    };

    let mut switched = make_conversation();
    let mut launched = None;
    let _ = switched.submit_app_chat(
        app::ChatRequest {
            prompt: "Switch to haiku".into(),
            agent: Some("claude".into()),
            model: Some("haiku".into()),
            effort: None,
            receipt: None,
        },
        &files,
        target(),
        |request| {
            launched = Some(request);
            anyhow::bail!("captured")
        },
    );
    let request = launched.expect("model switch should reach launch");
    assert_eq!(
        request.choice,
        models::Choice { model: Some("haiku".into()), effort: None }
    );
    assert_eq!(request.session, None);

    let mut resumed = make_conversation();
    let mut launched = None;
    let _ = resumed.submit_app_chat(
        app::ChatRequest {
            prompt: "Keep opus".into(),
            agent: Some("claude".into()),
            model: Some("opus".into()),
            effort: None,
            receipt: None,
        },
        &files,
        target(),
        |request| {
            launched = Some(request);
            anyhow::bail!("captured")
        },
    );
    let request = launched.expect("matching model should reach launch");
    assert_eq!(
        request.choice,
        models::Choice { model: Some("opus".into()), effort: Some("high".into()) }
    );
    assert_eq!(request.session.as_deref(), Some("local-session"));
}

#[test]
fn invalid_app_chat_request_leaves_blank_conversation_blank() {
    let scratch = tests::Scratch::new();
    let project = scratch.0.join("project.plastic");
    let mut p = crate::tests::project();
    p.tracks.iter_mut().for_each(|t| t.items.clear());
    p.save(&project).unwrap();
    let store = history::History::new(&project);
    let mut saved = exchange("Saved question", "Saved answer");
    store.save(&mut saved).unwrap();
    let (mut files, _) = app::AppFiles::open(&project).unwrap();
    files.last_command = Some(1);

    let providers = [(Provider::Claude, PathBuf::from("/bin/true"))];
    let catalog = models::Catalog::fallback(Provider::Claude);
    let mut blank = Conversation::new(Some(Provider::Claude));
    let result = blank.submit_app_chat_continuing(
        true,
        app::ChatRequest {
            prompt: "Run with bad model".into(),
            agent: Some("claude".into()),
            model: Some("-bad".into()),
            effort: None,
            receipt: None,
        },
        &files,
        app_chat_turn::Target {
            dir: &project,
            playhead: 0.,
            selection: vec![],
            providers: &providers,
            catalogs: [Some(&catalog), None],
            skills: vec![],
        },
        |_| panic!("invalid model must not launch a turn"),
    );

    assert!(result.is_err());
    assert_eq!(blank.model.conversation, None);
    assert!(blank.model.rows.is_empty());
    assert_eq!(blank.model.selected, Some(Provider::Claude));
}

#[test]
fn two_editors_of_one_conversation_keep_each_others_messages() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut window = exchange("First", "One");
    window.rows.push(Row::Edits { count: 1, undo: EditUndo::Blocked(UndoBlock::OutsideChat) });
    store.save(&mut window).unwrap();
    let mut phone = store.open(window.conversation.unwrap()).unwrap();
    assert!(!store.refresh(&mut phone).unwrap(), "nothing new");

    // The phone's turn is saved while it runs, then grows.
    phone.begin("From the phone".into());
    phone.update(Provider::Claude, Update::Stream(stream::Event::Text("Tw".into())));
    store.save(&mut phone).unwrap();
    assert!(store.refresh(&mut window).unwrap());
    phone.update(Provider::Claude, Update::Stream(stream::Event::Text("o".into())));
    store.save(&mut phone).unwrap();

    // The window did not look again before it saves its own turn.
    window.begin("From the window".into());
    window.update(Provider::Claude, Update::Stream(stream::Event::Text("Three".into())));
    store.save(&mut window).unwrap();
    assert!(matches!(&window.rows[window.turn_start], Row::Assistant { text, .. } if text == "Three"));
    assert!(matches!(&window.rows[2], Row::Edits { undo: EditUndo::Blocked(_), .. }), "Undo belongs to the editor that ran the turn");

    assert!(store.refresh(&mut phone).unwrap());
    for model in [&window, &phone, &store.open(window.conversation.unwrap()).unwrap()] {
        let texts: Vec<_> = model.rows.iter().filter_map(|row| match row {
            Row::User(text) | Row::Assistant { text, .. } => Some(text.as_str()),
            _ => None,
        }).collect();
        assert_eq!(texts, ["First", "One", "From the phone", "Two", "From the window", "Three"]);
    }
}

#[test]
fn a_rename_keeps_undo_and_a_delete_does_not_lose_a_running_turn() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    let mut open = exchange("First", "One");
    open.rows.push(Row::Edits { count: 1, undo: EditUndo::Blocked(UndoBlock::OutsideChat) });
    store.save(&mut open).unwrap();
    let id = open.conversation.unwrap();
    store.rename(id, "New name").unwrap();
    assert!(store.refresh(&mut open).unwrap());
    assert!(matches!(open.rows[2], Row::Edits { undo: EditUndo::Blocked(_), .. }));

    assert!(!store.deleted(id));
    store.delete(id).unwrap();
    assert!(store.deleted(id));
    open.begin("Still here".into());
    store.save(&mut open).unwrap();
    assert_ne!(open.conversation, Some(id));
    assert_eq!(store.open(open.conversation.unwrap()).unwrap().rows.len(), 4);
}

#[test]
fn only_one_editor_runs_a_turn() {
    let scratch = tests::Scratch::new();
    let store = history::History::new(&scratch.0);
    assert!(!store.turn_elsewhere());
    let turn = store.claim_turn().unwrap();
    assert!(turn.is_some());
    assert!(store.turn_elsewhere());
    assert!(store.claim_turn().is_err());
    drop(turn);
    assert!(!store.turn_elsewhere());
    assert!(store.claim_turn().is_ok());
    assert!(store.list().unwrap().is_empty(), "the lock is not a conversation");
}
