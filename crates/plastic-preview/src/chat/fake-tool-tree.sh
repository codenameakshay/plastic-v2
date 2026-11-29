# Appended by the headless test after the shared fake agent applies its edit.
while [ "$#" -gt 0 ]; do
    case "$1" in
        --mcp-config)
            shift
            PLASTIC_CHAT_ACTIVITY_PORT="$(printf '%s\n' "$1" | /usr/bin/sed -n 's/.*"PLASTIC_CHAT_ACTIVITY_PORT":"\([0-9]*\)".*/\1/p')"
            export PLASTIC_CHAT_ACTIVITY_PORT
            break
            ;;
    esac
    shift
done
PATH="$PWD/.plastic/bin:$PATH" plastic mcp > .plastic/mcp-output <<'JSON' &
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"transcribe_media","arguments":{"project":".","media":"sample.wav"}}}
JSON
printf '%s\n' "$!" > .plastic/mcp-pid
wait
