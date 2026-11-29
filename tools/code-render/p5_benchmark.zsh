#!/bin/zsh -f
set -euo pipefail
trap 'print -u2 "P5 FAILED: line $LINENO, exit $?"' ZERR
# zsh otherwise adds five to the nice value of a background job.
unsetopt BG_NICE

[[ $# -ge 5 && $# -le 6 ]]
scratch=${1:A}
project=${2:A}
root=${3:A}
bin=${4:A}
name=$5
[[ "$name" =~ '^[a-z0-9-]+$' ]]
[[ -d "$scratch" && -d "$project" && -d "$root/tools/code-render" && -x "$bin" ]]
priority=$(/bin/ps -p $$ -o ni= | tr -d ' ')
[[ "$priority" == 0 ]]
while [[ -e "$scratch/../quiet.flag" ]] ||
      (( $(df -g / | awk 'NR == 2 { print $4 }') < 60 )); do
  sleep 30
done

run="$scratch/$name"
mkdir "$run" "$run/cache" "$run/tmp" "$run/home" "$run/library"
workers=()
if [[ $# == 6 ]]; then workers=(--code-workers "$6"); fi
: "${PLASTIC_CHROME:?Set PLASTIC_CHROME to the pinned executable}"
[[ -x "$PLASTIC_CHROME" ]]
idle_seconds() {
  /usr/sbin/ioreg -r -c IOHIDSystem -d 1 |
    awk '/"HIDIdleTime"/ { v=$NF } END { if (v == "") exit 1; print v / 1000000000 }'
}
idle_seconds > "$run/hid-before.txt"
uptime > "$run/load-before.txt"
/usr/bin/time -p env HOME="$run/home" TMPDIR="$run/tmp" PLASTIC_LIBRARY="$run/library" \
  PLASTIC_HOME="$root" PLASTIC_CODE_CACHE="$run/cache" "$bin" export "$project" "$run/export.mp4" \
  --from 0 --to 60 --size 1920x1080 --fps 60 "${workers[@]}" --json \
  > "$run/result.json" 2> "$run/export.log" &
timed=$!
while kill -0 "$timed" 2>/dev/null; do
  # Scope samples to this export's descendants. RSS double-counts shared pages.
  /bin/ps -axo pid=,ppid=,rss=,%cpu=,ni=,comm= |
    awk -v root="$timed" -v stamp="$(date +%s)" '
      { pid[NR]=$1; parent[$1]=$2; rss[$1]=$3; cpu[$1]=$4; nice[$1]=$5; exe[$1]=$6 }
      END {
        for (i=1; i<=NR; i++) {
          p=pid[i]
          while (p>1 && p!=root) p=parent[p]
          if (p==root) print stamp, pid[i], parent[pid[i]], rss[pid[i]], cpu[pid[i]], exe[pid[i]], nice[pid[i]]
        }
      }' >> "$run/processes.txt"
  if ! kill -0 "$timed" 2>/dev/null; then break; fi
  sleep 5
done
wait "$timed"
if ! awk -v root="$timed" -v expected="$priority" '
  $3 == root { found=1; if ($7 != expected) mismatch=1 }
  END { exit (!found || mismatch) }
' "$run/processes.txt"; then
  print -u2 'Export process priority was not confirmed at 0'
  exit 1
fi
idle_seconds > "$run/hid-after.txt"
uptime > "$run/load-after.txt"
ffprobe -v error -select_streams v:0 -show_entries stream=width,height,nb_frames,duration -of json \
  "$run/export.mp4" > "$run/probe.json"
jq -e '.streams | length == 1 and all(.width == 1920 and .height == 1080 and (.nb_frames | tonumber) == 3600 and (.duration | tonumber) == 60)' "$run/probe.json" >/dev/null
frames=$(jq -er '.stats.code_frames_rendered | select(. > 0)' "$run/result.json")
[[ $(find "$run/cache" -type f | wc -l | tr -d ' ') -eq $frames ]]
overlap_ms=$(jq -Rr 'fromjson? | select(.event == "export.code_prerender.overlap") | .code_ms' "$run/export.log")
code_ms=${overlap_ms:-$(jq -Rr 'fromjson? | select(.event == "export.phase" and .phase == "code") | .elapsed_ms' "$run/export.log")}
wall_seconds=$(awk '$1 == "real" {print $2}' "$run/export.log")
cpu_seconds=$(awk '$1 == "user" || $1 == "sys" {n+=$2} END {print n+0}' "$run/export.log")
chosen=$(jq -Rr 'fromjson? | select(.event == "export.code_prerender.workers") | .workers' "$run/export.log")
[[ "$code_ms" -gt 0 && -n "$wall_seconds" ]]
if [[ -z "$chosen" ]]; then chosen=${6:?Missing worker-count record}; fi
IFS= read -r hid_before < "$run/hid-before.txt"
IFS= read -r hid_after < "$run/hid-after.txt"
IFS= read -r load_before < "$run/load-before.txt"
IFS= read -r load_after < "$run/load-after.txt"
jq -n --argjson frames "$frames" --argjson code_ms "$code_ms" --argjson wall_seconds "$wall_seconds" \
  --argjson priority "$priority" --argjson cpu_seconds "$cpu_seconds" --argjson workers "$chosen" \
  --argjson hid_before "$hid_before" --argjson hid_after "$hid_after" \
  --arg before "$load_before" --arg after "$load_after" \
  '{ $frames, code_seconds: ($code_ms / 1000), $wall_seconds, code_fps: ($frames * 1000 / $code_ms),
     $workers, $priority, $cpu_seconds, $hid_before, $hid_after, $before, $after }' > "$run/metrics.json"
ffmpeg -nostdin -v error -threads 1 -i "$run/export.mp4" -map 0:v:0 -an -pix_fmt yuv420p \
  -f framemd5 - > "$run/export-video.framemd5"
ffmpeg -nostdin -v error -i "$run/export.mp4" -map 0:v:0 -map '0:a:0?' -c copy -bsf:v filter_units=remove_types=6 \
  -f streamhash - > "$run/export-payload.streamhash"
node "${0:A:h}/p5_receipt.mjs" "$run"
sed -n '1,$p' "$run/metrics.json"
