use super::*;
use f2_questions::{Answer, RequestId};
use std::{fs, os::unix::fs::PermissionsExt, thread};

const CLAUDE_ASK: &str = r#"{"type":"control_request","request_id":"live-claude","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"metadata":{"source":"plastic-fake"},"questions":[{"header":"Edits","question":"What should stay?","multiSelect":true,"options":[{"label":"Pause","description":"Use the original timing"},{"label":"Cut","description":"Keep the first edit"}]},{"header":"Tone","question":"Add a note?","options":[{"label":"No"}]}]}}}"#;

const CODEX_FAKE: &str = r#"#!/bin/sh
set -eu
root=${0%/*}
export HOME="$root/home" PLASTIC_LIBRARY="$root/library"
case " $* " in
    *' app-server --listen stdio:// '*) ;;
    *) printf '%s\n' 'Expected Codex app-server over stdio' >&2; exit 2 ;;
esac
read_wire() {
    IFS= read -r wire
    printf '%s\n' "$wire" >> .plastic/f2-codex-wire
}
reply() {
    id=$(printf '%s\n' "$wire" | /usr/bin/sed -nE 's/.*"id":([0-9]+).*/\1/p')
    test -n "$id"
    printf '{"id":%s,"result":%s}\n' "$id" "$1"
}
read_wire; reply '{}'
read_wire
read_wire
if [ -f .plastic/f2-codex-signed-out ]; then
    reply '{"account":null,"requiresOpenaiAuth":true}'
    read_wire
    exit 3
fi
reply '{"account":null,"requiresOpenaiAuth":false}'
read_wire; reply '{"thread":{"id":"codex-thread"}}'
read_wire; reply '{"turn":{"id":"codex-turn"}}'
printf '%s\n' \
    '{"id":85,"method":"item/tool/requestUserInput","params":{"threadId":"other-thread","turnId":"codex-turn","questions":[{"id":"other","question":"Not this conversation"}]}}'
read_wire
printf '%s\n' \
    '{"id":86,"method":"item/tool/requestUserInput","params":{"threadId":"codex-thread","turnId":"codex-turn","questions":[{"id":"format","header":"Output","question":"What format?","options":[{"label":"Picture","description":"Keep the image"},{"label":"Audio","description":"Only the audio"}]},{"id":"note","header":"Notes","question":"What caption?","options":null}]}}'
read_wire
printf '%s\n' \
    '{"method":"item/agentMessage/delta","params":{"threadId":"codex-thread","turnId":"wrong-turn","itemId":"reply","delta":"Do not show this"}}' \
    '{"method":"item/agentMessage/delta","params":{"threadId":"codex-thread","turnId":"codex-turn","itemId":"reply","delta":"Answer "}}' \
    '{"method":"item/agentMessage/delta","params":{"threadId":"codex-thread","turnId":"codex-turn","itemId":"reply","delta":"received"}}' \
    '{"method":"turn/completed","params":{"threadId":"codex-thread","turn":{"id":"codex-turn","status":"completed"}}}'
# A completed turn closes provider input. It is not a Stop on the process lease.
if IFS= read -r unexpected; then exit 4; fi
"#;

struct Fixture {
    _scratch: tests::Scratch,
    project: PathBuf,
    agent: PathBuf,
    provider: Provider,
}

impl Fixture {
    fn new(provider: Provider, script: &str) -> Result<Self> {
        let scratch = tests::Scratch::new();
        let project = scratch.0.join("Fixture copy.plastic");
        for name in ["home", "library"] {
            fs::create_dir(scratch.0.join(name))?;
        }
        fs::create_dir_all(project.join(".plastic"))?;
        let mut baseline = crate::tests::project();
        baseline.tracks[0].items[0].content = plastic_core::model::Content::Text {
            text: "Fixture title".into(),
            style: Default::default(),
            look: Default::default(),
        };
        baseline.save(&project)?;
        let agent = scratch.0.join("fake-agent");
        fs::write(&agent, script)?;
        fs::set_permissions(&agent, fs::Permissions::from_mode(0o700))?;
        Ok(Self {
            _scratch: scratch,
            project,
            agent,
            provider,
        })
    }

    fn request(&self, prompt: &str) -> Request {
        Request {
            provider: self.provider,
            agent: self.agent.clone(),
            dir: self.project.clone(),
            playhead: 1.25,
            selection: vec!["clip".into()],
            session: None,
            choice: models::Choice {
                model: Some("fake-codex".into()),
                effort: Some("low".into()),
            },
            skills: vec![],
            user: prompt.into(),
            attachments: vec![],
        }
    }

    fn start(request: Request) -> Result<Job> {
        let supervisor =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/release/plastic-preview");
        anyhow::ensure!(
            supervisor.is_file(),
            "Build the release plastic-preview before the fake provider tests"
        );
        process::run_turn_for_test(request, PathBuf::from("/bin/false"), supervisor)
    }

    fn pump(&self, conversation: &mut Conversation, condition: impl Fn(&Conversation) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !condition(conversation) {
            assert!(
                Instant::now() < deadline && conversation.active.is_some(),
                "fake provider did not reach the expected state: {:?}",
                conversation
                    .model
                    .rows
                    .iter()
                    .filter_map(|row| if let Row::Error(error) = row {
                        Some(error)
                    } else {
                        None
                    })
                    .collect::<Vec<_>>()
            );
            conversation.drain(&self.project);
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn wire(&self, name: &str) -> Result<Vec<serde_json::Value>> {
        fs::read_to_string(self.project.join(".plastic").join(name))?
            .lines()
            .map(|line| Ok(serde_json::from_str(line)?))
            .collect()
    }
}

#[test]
fn f2_claude_replies_only_to_the_live_question_in_the_original_conversation() -> Result<()> {
    let setup = format!(
        r#"root=${{0%/*}}
export HOME="$root/home" PLASTIC_LIBRARY="$root/library"
case " $* " in
    *' --permission-prompt-tool stdio '*) ;;
    *) printf '%s\n' 'Expected Claude permission requests over stdio' >&2; exit 2 ;;
esac
IFS= read -r prompt
printf '%s\n' '{ask}'
i=0
while [ ! -f .plastic/f2-rotate ] && [ "$i" -lt 150 ]; do i=$((i+1)); /bin/sleep 0.05; done
test -f .plastic/f2-rotate
printf '%s\n' '{{"type":"control_cancel_request","request_id":"cancelled-claude"}}' '{CLAUDE_ASK}'
IFS= read -r reply
printf '%s\n' "$reply" > .plastic/f2-claude-wire
"#,
        ask = CLAUDE_ASK.replace("live-claude", "cancelled-claude")
    );
    let fake =
        include_str!("../../tests/chat/fake-agent.sh").replace("IFS= read -r prompt\n", &setup);
    let fixture = Fixture::new(Provider::Claude, &fake)?;
    for name in ["chat-proof-preset", "chat-proof-args-only"] {
        fs::write(fixture.project.join(".plastic").join(name), "")?;
    }
    let mut visible = Conversation::new(Some(Provider::Claude));
    let mut request = fixture.request("Move the title\nOne second later");
    request.choice = Default::default();
    assert!(visible.launch(request, Fixture::start));
    fixture.pump(&mut visible, |chat| !chat.questions.is_empty());
    let stale = visible.questions[0].request.clone();
    let mut original = visible
        .close(&fixture.project, &ComposerDraft::default(), ConversationExit::Close)
        .expect("checkpoint original chat")
        .expect("keep running chat");
    visible.model.begin("This is another conversation".into());
    fs::write(fixture.project.join(".plastic/f2-rotate"), "")?;
    fixture.pump(&mut original, |chat| {
        chat.questions
            .first()
            .is_some_and(|question| question.request.id == RequestId::Claude("live-claude".into()))
    });
    let live = original.questions[0].request.clone();
    assert_eq!(original.questions.len(), 1);
    assert_eq!(live.prompts[0].question, "What should stay?");
    let answers = [
        Answer {
            options: [0, 1].into(),
            text: None,
        },
        Answer {
            text: Some("Keep the edit natural".into()),
            ..Default::default()
        },
    ];
    assert!(visible.answer(&live, &answers).is_err());
    assert!(original.answer(&stale, &answers).is_err());
    assert!(original.answer(&live, &answers[..1]).is_err());
    assert!(!fixture.project.join(".plastic/f2-claude-wire").exists());
    original.answer(&live, &answers)?;
    assert!(original.answer(&live, &answers).is_err());
    fixture.pump(&mut original, |chat| chat.active.is_none());
    assert!(original.questions.is_empty());
    assert!(
        matches!(original.model.rows.last(), Some(Row::Assistant { text, .. }) if text == "I will move the title.")
    );
    let wire = fixture.wire("f2-claude-wire")?;
    assert_eq!(wire.len(), 1);
    let response = &wire[0]["response"];
    assert_eq!(response["request_id"], "live-claude");
    assert_eq!(response["response"]["behavior"], "allow");
    let updated = &response["response"]["updatedInput"];
    let ask: serde_json::Value = serde_json::from_str(CLAUDE_ASK)?;
    let mut expected_input = ask["request"]["input"].clone();
    expected_input["answers"] =
        serde_json::json!({"What should stay?":"Pause, Cut","Add a note?":"Keep the edit natural"});
    assert_eq!(updated, &expected_input);
    assert!(
        matches!(&visible.model.rows[..], [Row::User(text)] if text == "This is another conversation")
    );
    Ok(())
}

#[test]
fn f2_codex_reads_account_starts_resumes_and_answers_the_live_turn() -> Result<()> {
    let fixture = Fixture::new(Provider::Codex, CODEX_FAKE)?;
    let auth_gate = fixture.project.join(".plastic/f2-codex-signed-out");
    let wire_path = fixture.project.join(".plastic/f2-codex-wire");
    fs::write(&auth_gate, "")?;
    let draft = "Which file should I keep?";
    let mut conversation = Conversation::new(Some(Provider::Codex));
    assert!(conversation.launch(fixture.request(draft), Fixture::start));
    fixture.pump(&mut conversation, |chat| chat.active.is_none());
    assert!(
        matches!(&conversation.repair, Some((request, f2_provider_settings::Blocked::SignIn)) if request.user == draft)
    );
    let wire = fixture.wire("f2-codex-wire")?;
    assert_eq!(
        wire.iter()
            .map(|row| row["method"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["initialize", "initialized", "account/read"]
    );
    assert_eq!(wire[2]["params"]["refreshToken"], false);
    fs::remove_file(auth_gate)?;
    fs::remove_file(&wire_path)?;

    let mut stale = None;
    for (i, mode) in ["thread/start", "thread/resume"].into_iter().enumerate() {
        if i == 0 {
            let signed_out = conversation.repair.as_ref().unwrap().0.clone();
            assert!(conversation.retry(&signed_out, Some(fixture.agent.clone()), Fixture::start));
        } else {
            assert!(conversation.launch(fixture.request(draft), Fixture::start));
        }
        fixture.pump(&mut conversation, |chat| !chat.questions.is_empty());
        let live = conversation.questions[0].request.clone();
        assert_eq!(live.id, RequestId::CodexNumber(86));
        let custom = Answer {
            text: Some("The speaker’s line".into()),
            ..Default::default()
        };
        assert!(
            conversation
                .answer(
                    &live,
                    &[
                        Answer {
                            options: [4].into(),
                            text: None
                        },
                        Answer::default()
                    ]
                )
                .is_err()
        );
        let answers = [
            Answer {
                options: [1].into(),
                text: None,
            },
            custom,
        ];
        if let Some(stale) = &stale {
            assert!(
                conversation.answer(stale, &answers).is_err(),
                "reused wire ID accepted an old UI reply"
            );
        }
        conversation.answer(&live, &answers)?;
        assert!(conversation.answer(&live, &answers).is_err());
        stale = Some(live);
        fixture.pump(&mut conversation, |chat| chat.active.is_none());
        assert!(
            matches!(conversation.model.rows.last(), Some(Row::Assistant { text, .. }) if text == "Answer received")
        );
        assert!(conversation.questions.is_empty());
        let wire = fixture.wire("f2-codex-wire")?;
        assert_eq!(
            wire.len(),
            7,
            "expected one response for each server request"
        );
        assert_eq!(wire[0]["params"]["capabilities"]["experimentalApi"], true);
        assert_eq!(wire[3]["method"], mode);
        assert_eq!(wire[3]["params"]["approvalPolicy"], "never");
        assert_eq!(wire[3]["params"]["sandbox"], "workspace-write");
        assert_eq!(wire[3]["params"]["model"], "fake-codex");
        if i != 0 {
            assert_eq!(wire[3]["params"]["threadId"], "codex-thread");
        }
        assert_eq!(wire[4]["method"], "turn/start");
        assert_eq!(wire[4]["params"]["threadId"], "codex-thread");
        assert_eq!(wire[4]["params"]["effort"], "low");
        let text = wire[4]["params"]["input"][0]["text"].as_str().unwrap();
        if i == 0 {
            assert_eq!(text, draft);
        } else {
            assert!(text.starts_with("Current editor context: ") && text.ends_with(draft));
        }
        assert_eq!(wire[5]["id"], 85);
        assert!(wire[5]["error"].is_object());
        assert_eq!(
            wire[6],
            serde_json::json!({"id":86,"result":{"answers":{
                "format":{"answers":["Audio"]}, "note":{"answers":["The speaker’s line"]}
            }}})
        );
        fs::remove_file(&wire_path)?;
    }

    assert!(conversation.launch(fixture.request("Stop before answering"), Fixture::start));
    fixture.pump(&mut conversation, |chat| !chat.questions.is_empty());
    let stopped = conversation.questions[0].request.clone();
    conversation.stop_turn();
    assert!(
        conversation
            .answer(&stopped, &[Answer::default(), Answer::default()])
            .is_err()
    );
    fixture.pump(&mut conversation, |chat| chat.active.is_none());
    assert!(conversation.questions.is_empty());
    assert!(matches!(conversation.model.rows.last(), Some(Row::Note(note)) if note == "Stopped"));
    assert_eq!(
        fixture.wire("f2-codex-wire")?.len(),
        6,
        "Stop must not send an answer"
    );
    Ok(())
}

fn assistant_replies(chat: &Conversation) -> Vec<&str> {
    chat.model
        .rows
        .iter()
        .filter_map(|row| match row {
            Row::Assistant { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn error_rows(chat: &Conversation) -> Vec<&str> {
    chat.model
        .rows
        .iter()
        .filter_map(|row| match row {
            Row::Error(error) => Some(error.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn claude_output_after_a_background_agent_wakes_it_still_reaches_the_chat() -> Result<()> {
    let fake = r#"#!/bin/sh
set -eu
IFS= read -r prompt
printf '%s\n' \
  '{"type":"system","subtype":"init","session_id":"background"}' \
  '{"type":"stream_event","event":{"type":"message_start"}}' \
  '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Waiting on "}}}' \
  '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"the stock agent."}}}' \
  '{"type":"assistant","message":{"content":[{"type":"text","text":"Waiting on the stock agent."}]}}' \
  '{"type":"result","subtype":"success","session_id":"background","result":"Waiting on the stock agent."}'
/bin/sleep 0.3
printf '%s\n' \
  '{"type":"stream_event","event":{"type":"message_start"}}' \
  '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Exported after "}}}' \
  '{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"the stock agent reported."}}}' \
  '{"type":"assistant","message":{"content":[{"type":"text","text":"Exported after the stock agent reported."}]}}' \
  '{"type":"result","subtype":"success","session_id":"background","result":"Exported after the stock agent reported."}'
"#;
    let fixture = Fixture::new(Provider::Claude, fake)?;
    let mut chat = Conversation::new(Some(Provider::Claude));
    let mut request = fixture.request("Build the reel");
    request.choice = Default::default();
    assert!(chat.launch(request, Fixture::start));
    fixture.pump(&mut chat, |chat| chat.active.is_none());
    assert!(error_rows(&chat).is_empty(), "{:?}", error_rows(&chat));
    assert_eq!(
        assistant_replies(&chat),
        [
            "Waiting on the stock agent.",
            "Exported after the stock agent reported.",
        ]
    );
    Ok(())
}

#[test]
fn claude_turn_receives_stdin_eof_after_result_and_completes() -> Result<()> {
    let fake = r#"#!/bin/sh
set -eu
IFS= read -r prompt
printf '%s\n' \
  '{"type":"system","subtype":"init","session_id":"eof-turn"}' \
  '{"type":"assistant","message":{"content":[{"type":"text","text":"Done after EOF."}]}}' \
  '{"type":"result","subtype":"success","session_id":"eof-turn","result":"Done after EOF."}'
if IFS= read -r unexpected; then exit 4; fi
"#;
    let fixture = Fixture::new(Provider::Claude, fake)?;
    let mut chat = Conversation::new(Some(Provider::Claude));
    let mut request = fixture.request("Finish on EOF");
    request.choice = Default::default();
    assert!(chat.launch(request, Fixture::start));
    fixture.pump(&mut chat, |chat| chat.active.is_none());
    assert!(error_rows(&chat).is_empty(), "{:?}", error_rows(&chat));
    assert_eq!(assistant_replies(&chat), ["Done after EOF."]);
    Ok(())
}

#[test]
fn claude_turn_sleeping_after_result_stops_cleanly() -> Result<()> {
    let fake = r#"#!/bin/sh
set -eu
IFS= read -r prompt
printf '%s\n' \
  '{"type":"system","subtype":"init","session_id":"hang-turn"}' \
  '{"type":"assistant","message":{"content":[{"type":"text","text":"Still waiting."}]}}' \
  '{"type":"result","subtype":"success","session_id":"hang-turn","result":"Still waiting."}'
if IFS= read -r unexpected; then exit 4; fi
: > .plastic/post-result-eof
/bin/sleep 60
"#;
    let fixture = Fixture::new(Provider::Claude, fake)?;
    let mut chat = Conversation::new(Some(Provider::Claude));
    let mut request = fixture.request("Wait forever");
    request.choice = Default::default();
    assert!(chat.launch(request, Fixture::start));
    let marker = fixture.project.join(".plastic/post-result-eof");
    fixture.pump(&mut chat, |chat| {
        marker.is_file() && assistant_replies(chat) == ["Still waiting."]
    });
    chat.stop_turn();
    fixture.pump(&mut chat, |chat| chat.active.is_none());
    assert!(error_rows(&chat).is_empty(), "{:?}", error_rows(&chat));
    assert!(matches!(chat.model.rows.last(), Some(Row::Note(note)) if note == "Stopped"));
    Ok(())
}

#[test]
fn codex_turn_ignores_trailing_lines_after_turn_completed() -> Result<()> {
    let fake = r#"#!/bin/sh
set -eu
read_wire() { IFS= read -r wire; }
reply() {
    id=$(printf '%s\n' "$wire" | /usr/bin/sed -nE 's/.*"id":([0-9]+).*/\1/p')
    test -n "$id"
    printf '{"id":%s,"result":%s}\n' "$id" "$1"
}
read_wire; reply '{}'
read_wire
read_wire; reply '{"account":null,"requiresOpenaiAuth":false}'
read_wire; reply '{"thread":{"id":"codex-thread"}}'
read_wire; reply '{"turn":{"id":"codex-turn"}}'
printf '%s\n' \
    '{"method":"item/agentMessage/delta","params":{"threadId":"codex-thread","turnId":"codex-turn","itemId":"reply","delta":"Codex done."}}' \
    '{"method":"turn/completed","params":{"threadId":"codex-thread","turn":{"id":"codex-turn","status":"completed"}}}' \
    '{"method":"item/agentMessage/delta","params":{"threadId":"codex-thread","turnId":"codex-turn","itemId":"late","delta":"Ignore this trailing reply."}}' \
    '{"method":"turn/completed","params":{"threadId":"codex-thread","turn":{"id":"codex-turn","status":"failed","error":{"message":"Ignore this trailing error."}}}}'
if IFS= read -r unexpected; then exit 4; fi
"#;
    let fixture = Fixture::new(Provider::Codex, fake)?;
    let mut chat = Conversation::new(Some(Provider::Codex));
    assert!(chat.launch(fixture.request("Finish once"), Fixture::start));
    fixture.pump(&mut chat, |chat| chat.active.is_none());
    assert!(error_rows(&chat).is_empty(), "{:?}", error_rows(&chat));
    assert_eq!(assistant_replies(&chat), ["Codex done."]);
    Ok(())
}

#[test]
fn cli_text_answers_pick_labels_ignoring_case_and_send_other_text() -> Result<()> {
    let ask: serde_json::Value = serde_json::from_str(CLAUDE_ASK)?;
    let f2_questions::Incoming::Ask(question) =
        f2_questions::Question::decode(RequestId::Claude("live-claude".into()), &ask["request"]["input"])
    else {
        panic!("question did not decode");
    };
    let report = question.report();
    assert_eq!(report["id"], "claude:live-claude");
    assert_eq!(report["questions"][0], serde_json::json!({
        "header": "Edits", "question": "What should stay?", "multiSelect": true, "isOther": true,
        "options": [{"label": "Pause", "description": "Use the original timing"},
            {"label": "Cut", "description": "Keep the first edit"}],
    }));
    let answers = question.text_answers(&["cut".into(), "Keep it natural".into()])?;
    let reply = question.reply(&answers)?;
    assert_eq!(reply["response"]["response"]["updatedInput"]["answers"],
        serde_json::json!({"What should stay?": "Cut", "Add a note?": "Keep it natural"}));
    let error = question.text_answers(&["cut".into()]).err().context("one answer for two parts")?;
    assert!(error.to_string().contains("2 parts"), "{error}");

    let codex = serde_json::json!({"questions": [{"id": "format", "question": "What format?",
        "options": [{"label": "Picture"}, {"label": "Audio"}]}]});
    let f2_questions::Incoming::Ask(codex) = f2_questions::Question::decode(RequestId::CodexNumber(1), &codex) else {
        panic!("codex question did not decode");
    };
    assert_eq!(codex.report()["id"], "codex:num:1");
    let error = codex.text_answers(&["Picture".into(), "Extra".into()]).err().context("two answers for one part")?;
    assert_eq!(error.to_string(), "This question has 1 part. Give one answer per part, in order.");
    let error = codex.text_answers(&["Video".into()]).err().context("Codex without Other")?;
    assert_eq!(error.to_string(), "Choose one of: Picture, Audio.");

    let padded = serde_json::json!({"questions": [{"id": "format", "question": "What format?",
        "options": [{"label": " Picture "}, {"label": "Audio"}]}]});
    let f2_questions::Incoming::Ask(padded) =
        f2_questions::Question::decode(RequestId::CodexText("req-1".into()), &padded)
    else {
        panic!("padded codex question did not decode");
    };
    assert_eq!(padded.report()["id"], "codex:text:req-1");
    let answers = padded.text_answers(&["picture".into()])?;
    let reply = padded.reply(&answers)?;
    assert_eq!(reply["result"]["answers"]["format"]["answers"], serde_json::json!([" Picture "]));
    Ok(())
}
