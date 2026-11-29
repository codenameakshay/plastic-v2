#!/bin/zsh
set -euo pipefail
[[ "$#" == 4 && "$2" == focus ]]
# Inspect the adapter source without running it.
/usr/bin/grep -Eq 'app\.activate\(options: \[\]\)' "$1"
printf '%s\n' "$2" "$3" "$4" > "${PLASTIC_GUI_FOCUS_REQUEST:?}"
