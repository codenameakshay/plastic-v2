#!/bin/zsh -f
# Detached 42-minute mah4 export and source-audio proof.
set -euo pipefail
trap 'print -u2 "A3 FAILED: line $LINENO, exit $?"' ZERR
umask 077

die() { print -u2 "A3 FAILED: $*"; exit 1; }
here=${0:A:h}
root=${PLASTIC_A3_CHECKOUT:-${here:h:h}}
root=${root:A}
bin=${PLASTIC_BIN:-$root/target/release/plastic}
bin=${bin:A}

within() {
  [[ "$1" = "$2" || "$1" = "$2/"* ]] || die "$1 is outside $2"
}

init_paths() {
  local common
  common=$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)
  local_root=$root/.local
  local_root=${local_root:A}
  if [[ "$local_root" != "$root/.local" ]]; then
    [[ "${common:t}" = .git && "$local_root" = "${common:h}/.local" ]] ||
      die "unexpected .local location: $local_root"
  fi
  proof=${PLASTIC_A3_PROOF:-$local_root/proofs/a3}
  scratch=${PLASTIC_A3_SCRATCH:-$local_root/tmp-verify}
  proof=${proof:A}
  scratch=${scratch:A}
  within "$proof" "$local_root/proofs"
  within "$scratch" "$local_root/tmp-verify"
}

regular_destination() {
  [[ ! -L "$1" && ( ! -e "$1" || -f "$1" ) ]] || die "unsafe destination: $1"
}

run_plastic() {
  local chrome=${PLASTIC_CHROME:-$HOME/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell}
  env HOME="$work/home" TMPDIR="$work/tmp" PLASTIC_HOME="$root" \
    XDG_CACHE_HOME="$work/home/.cache" XDG_CONFIG_HOME="$work/home/.config" \
    PLASTIC_LIBRARY="$work/library" PLASTIC_CODE_CACHE="$work/code-cache" \
    PLASTIC_CHROME="$chrome" "$bin" "$@"
}

export_a3() {
  run_plastic export "$work/p.plastic" "$@" --size 1920x1080 --fps 60 --json
}

video_profile() {
  local meta
  meta=$(ffprobe -v error -select_streams v:0 -show_entries stream=width,height,r_frame_rate,nb_frames -of json "$1")
  jq -e '.streams | length == 1 and all(.width == 1920 and .height == 1080 and .r_frame_rate == "60/1")' <<< "$meta" >/dev/null ||
    die "expected 1920x1080 at 60 fps: $meta"
  print -r -- "$meta"
}

prepare_work() {
  mkdir -p "$scratch"
  work=$(mktemp -d "$scratch/a3.XXXXXX")
  mkdir "$work/p.plastic" "$work/home" "$work/tmp"
  cp "$local_root/work/mah4.plastic/project.json" "$work/p.plastic/project.json"
}

sync_audio() {
  local -a voice
  local bundle_ext
  bundle_ext=$(BUNDLE_FORMAT_IDS="$here/../format-ids.mjs" node --input-type=module -e '
    import { pathToFileURL } from "node:url";
    const { BUNDLE_EXT } = await import(pathToFileURL(process.env.BUNDLE_FORMAT_IDS));
    process.stdout.write(BUNDLE_EXT);
  ')
  voice=("$root/.local/fixtures/My Agents Have Agents${bundle_ext}/media/"*.wav(N))
  [ "${#voice}" -eq 1 ] || die "expected exactly one source voice WAV"
  python3 -I "$here/a3_sync.py" "$1" "${voice[1]}" "$2"
}

case "${1:-}" in
  start)
    [ "$#" -eq 1 ] || die "start takes no arguments"
    init_paths
    regular_destination "$proof/job.json"
    mkdir -p "$proof"
    prepare_work
    rev=$(git -C "$root" rev-parse HEAD)
    job=$(export_a3 "$work/full.mp4" --no-wait |
      jq -er '.jobId | strings | select(length > 0)')
    jq -n --arg job "$job" --arg work "$work" --arg rev "$rev" --arg plastic "$bin" \
      --argjson started "$(date +%s)" '{$job, $work, $rev, $plastic, $started}' \
      > "$work/job.json"
    mv -fh "$work/job.json" "$proof/job.json"
    cat "$proof/job.json"
    ;;
  watch)
    [ "$#" -eq 1 ] || die "watch takes no arguments"
    init_paths
    regular_destination "$proof/job.json"
    regular_destination "$proof/report.json"
    regular_destination "$proof/full.mp4"
    receipt=$(<"$proof/job.json")
    job=$(jq -er '.job | strings | select(length > 0)' <<< "$receipt")
    work=$(jq -er '.work | strings | select(length > 0)' <<< "$receipt")
    bin=$(jq -er '.plastic | strings | select(length > 0)' <<< "$receipt")
    [[ "$work" = "$scratch/a3."* && "$work" = "${work:A}" && "${work:h}" = "$scratch" ]] ||
      die "invalid work directory in job receipt"
    for dir in "$work/home" "$work/tmp" "$work/p.plastic"; do
      [[ -d "$dir" && ! -L "$dir" ]] || die "missing isolated run directory: $dir"
    done
    peak=0
    while :; do
      snapshot=$(run_plastic jobs status "$job" --json)
      state=$(jq -er '.state' <<< "$snapshot")
      rss=$(ps -axo rss=,command= | A3_JOB="$job" A3_WORK="$work" \
        awk 'index($0,ENVIRON["A3_JOB"])||index($0,ENVIRON["A3_WORK"]) {s+=$1} END {print s+0}')
      if [ "$rss" -gt "$peak" ]; then peak=$rss; fi
      [ "$state" = running ] || break
      sleep 30
    done
    [ "$state" = "done" ] || die "job ended in state $state"
    out=$work/full.mp4
    [[ -f "$out" && ! -L "$out" && -s "$out" ]] || die "no output file"
    video_profile "$out" > "$work/video-profile.json"
    frames=$(ffprobe -v error -count_frames -select_streams v:0 -show_entries stream=nb_read_frames -of csv=p=0 "$out")
    dur=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$out")
    vdur=$(ffprobe -v error -select_streams v:0 -show_entries stream=duration -of csv=p=0 "$out")
    adur=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration -of csv=p=0 "$out")
    project=$(run_plastic show "$work/p.plastic" --json)
    expected=$(jq -er '.duration' <<< "$project")
    expected_frames=$(jq -er '.frames' <<< "$project")
    fps=$(jq -er '.canvas.fps' <<< "$project")
    [[ "$frames" = <1-> && "$frames" = "$expected_frames" ]] ||
      die "decoded $frames frames, expected $expected_frames"
    jq -en --argjson frames "$frames" --argjson fps "$fps" \
      --argjson duration "$dur" --argjson video "$vdur" --argjson audio "$adur" '
        ($frames / $fps) as $seconds |
        (($video - $seconds | fabs) <= 0.001) and
        (([$audio, $duration] | map(. - $seconds | fabs) | max) <= (1024 / 48000 + 0.001))
      ' >/dev/null || die "invalid durations (container=$dur, video=$vdur, audio=$adur; $frames frames at $fps fps)"
    wall=$(jq -er '(.finishedAt - .startedAt) / 1000' <<< "$snapshot")
    if sync=$(sync_audio "$work/p.plastic" "$out"); then
      :
    else
      if [ -n "$sync" ]; then print -u2 -r -- "$sync"; fi
      die "source-audio verification failed"
    fi
    report=$(mktemp "$work/report.XXXXXX")
    jq -en \
      --arg job "$job" --argjson frames "$frames" --argjson duration "$dur" \
      --argjson expected "$expected" --argjson video_duration "$vdur" --argjson audio_duration "$adur" \
      --argjson sync "$sync" --argjson peak_rss_mb "$((peak / 1024))" --argjson wall_s "$wall" \
      'if ($sync | length) != 6 then error("expected six sync checkpoints")
       else {$job, $frames, $duration, $expected, $video_duration, $audio_duration,
             sync_lag_samples: $sync, $peak_rss_mb, $wall_s} end' > "$report"
    mv -fh "$out" "$proof/full.mp4"
    mv -fh "$report" "$proof/report.json"
    cat "$proof/report.json"
    ;;
  sample)
    [ "$#" -eq 1 ] || die "sample takes no arguments"
    init_paths
    prepare_work
    out=$work/sample.mp4
    export_a3 "$out" --to 0.25 > "$work/sample.json" 2> "$work/sample.log"
    video_profile "$out" | jq -e --arg out "$out" '{out:$out, video:.streams[0]} | select(.video.nb_frames == "15")'
    ;;
  sync)
    [ "$#" -eq 3 ] || die "usage: a3-job.sh sync PROJECT EXPORT"
    sync_audio "$2" "$3"
    ;;
  *) die "usage: a3-job.sh start|watch|sample|sync PROJECT EXPORT" ;;
esac
