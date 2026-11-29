#!/bin/bash
set -euo pipefail
IFS= read -r prompt
printf '%s\n' \
    '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__plastic__verify","id":"verify","input":{}}]}}' \
    '{"type":"tool_progress","tool_use_id":"verify","message":"Checking audio joins","progress":2,"total":7}'
while [ -f .plastic/finish-tool ]; do /bin/sleep 0.05; done
printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"verify"}]}}'
/bin/sleep 25
