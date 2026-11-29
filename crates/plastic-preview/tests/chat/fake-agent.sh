#!/bin/sh
set -eu
if [ "${1:-}" = --help ]; then
    printf '%s\n' '  --effort <level>  Effort level (low, medium, high)'
    exit 0
fi
if [ "${1:-}" = debug ] && [ "${2:-}" = models ]; then
    printf '%s\n' '{"models":[{"slug":"fake-codex","visibility":"list","supported_reasoning_levels":[{"effort":"low"}]}]}'
    exit 0
fi
IFS= read -r prompt
# The backslash-n is JSON encoding for the newline entered with Shift+Return.
if [ -f .plastic/chat-proof-preset ]; then
    printf '%s\n' "$prompt" > .plastic/chat-proof-prompt
else
    case "$prompt" in
        *'Move the title\nOne second later'*) ;;
        *) printf 'Unexpected prompt sent to fake agent\n' >&2; exit 2 ;;
    esac
fi
if [ -f .plastic/chat-proof-expect-resume ]; then
    case " $* " in
        *' --resume fake-session '*) ;;
        *) printf 'Fake agent did not resume the previous session\n' >&2; exit 3 ;;
    esac
fi
printf '%s\0' "$@" > .plastic/chat-proof-args
printf '%s\n' "$$" > .plastic/chat-proof-agent
printf '%s\n' \
    '{"type":"system","subtype":"init","session_id":"fake-session"}' \
    '{"type":"stream_event","event":{"type":"message_start"}}' \
    '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"I will move the title."}}}'
if [ -f .plastic/chat-proof-args-only ]; then
    printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"Arguments recorded."}'
    exit 0
fi
# The test releases this gate after it sees the first chunk, before any edit.
while [ -f .plastic/chat-proof-wait ]; do sleep 0.05; done
printf '%s\n' "${PLASTIC_WRITER:?Chat did not set a turn writer}" > .plastic/chat-proof-writer
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"move","name":"Bash","input":{"command":"plastic edit . --ops .plastic/chat-proof-ops.json"}}]}}'
plastic edit "$PWD" --ops .plastic/chat-proof-ops.json >/dev/null
printf '%s\n' \
    '{"type":"stream_event","event":{"type":"message_start"}}' \
    '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Moved the title one second later."}}}' \
    '{"type":"result","subtype":"success","is_error":false,"result":"Moved the title one second later."}'
