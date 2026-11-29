# Chat proof

The JSONL fixtures contain events from Claude Code 2.1.322 and Codex 0.169.0.
Both ran in an empty temporary directory and printed `sample`. The fixtures
omit unrelated events and replace the session and tool IDs.

The integration test uses the real plastic CLI with a fake Claude process.
It checks the streamed reply, the revision on disk, and Undo with an unsaved
draft. Build the CLI before you run the test:

```sh
cargo build --release -j 6 -p plastic-cli -p plastic-preview
cargo test --release -j 6 -p plastic-preview --bin plastic-preview \
  chat::tests::fake_agent_streams_then_edits_and_chat_undo_keeps_the_local_draft \
  -- --ignored --exact
```

The native GUI proof uses the same fake agent. It tests the two-line prompt
with macOS key events and selects the moved title on the timeline.
