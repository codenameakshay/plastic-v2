#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, parse_json, passed};

#[test]
fn bf1_whisper_skips_silence_and_retries_a_repeated_decode() {
    let f = Fixture::new();
    passed(Command::new("/usr/bin/say")
        .args(["-v", "Samantha", "-o"])
        .arg(f.path("speech.aiff"))
        .arg("Check the light.")
        .output().unwrap());
    passed(Command::new("ffmpeg")
        .current_dir(&f.dir.0)
        .args([
            "-nostdin", "-v", "error", "-i", "speech.aiff",
            "-f", "lavfi", "-i", "anullsrc=r=16000:cl=mono:d=12",
            "-filter_complex",
            "[0:a]aresample=16000,aformat=channel_layouts=mono,asplit[a][b];[a][1:a][b]concat=n=3:v=0:a=1",
            "-ac", "1", "-ar", "16000", "speech-and-silence.wav",
        ])
        .output().unwrap());
    f.write(
        "bin/whisper-cli",
        r#"#!/bin/bash
set -euo pipefail
context=default temperature=default
while [[ $# -gt 0 ]]; do
  case "$1" in
    -f) input=$2; shift ;;
    -of) output=$2; shift ;;
    --max-context) context=$2; shift ;;
    --temperature) temperature=$2; shift ;;
    --entropy-thold) entropy=$2; shift ;;
    --logprob-thold) logprob=$2; shift ;;
    --no-speech-thold) no_speech=$2; shift ;;
    --temperature-inc) increment=$2; shift ;;
  esac
  shift
done
duration=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$input")
if [[ "$context" == 0 ]]; then
  [[ "$entropy" == 2.4 && "$logprob" == -1.0 && "$no_speech" == 0.6 && "$increment" == 0.2 ]]
  awk -v d="$duration" 'BEGIN { exit !(d > 1.2 && d < 8) }'
fi
if [[ "$temperature" == 0.2 ]]; then
  end=$(awk -v d="$duration" 'BEGIN { print int(d*1000) }')
  words=$(jq -cn --argjson end "$end" '[{text:"Check",offsets:{from:100,to:180}},{text:"light.",offsets:{from:($end-200),to:($end-100)}}]')
else
  words=$(jq -cn '[range(6) as $i | {text:"and it keeps looping", offsets:{from:(100+100*$i),to:(200+100*$i)}}]')
fi
printf '{"result":{"language":"en"},"transcription":%s}\n' "$words" > "$output.json"
"#,
    );
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin")).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .unwrap();
    let result = parse_json(&passed(f.command().env("PATH", path)
        .args(["--json", "audio", "transcribe"])
        .arg(&f.project)
        .arg(f.path("speech-and-silence.wav"))
        .output().unwrap()));
    let words = result["words"].as_array().unwrap();
    assert_eq!(words.len(), 2, "{words:?}");
    assert_eq!(words[0]["text"], "Check");
    assert_eq!(words[1]["text"], "light.");
    assert!(words[0]["start"].as_f64().unwrap() < 0.5);
    assert!(words[1]["start"].as_f64().unwrap() > 12.0, "{words:?}");
}
