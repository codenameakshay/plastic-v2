#!/bin/sh
# Renders each pro effect on a real clip and tiles before/after frames into one sheet.
# Usage: tools/profx-proof/run.sh <video> <out-dir> [start-seconds]   (needs a release build of plastic-cli and ffmpeg)
# Tiles, in reading order: original, sharpen, denoise, directional blur, ellipse mask, corner pin,
# lens correction, windowed secondary grade, shadow and stroke, green original, chroma key, key with glow.
set -eu
SRC=$1; OUT=$2; START=${3:-0}
P="$(cd "$(dirname "$0")/../.." && pwd)/target/release/plastic"
W=$(mktemp -d); mkdir -p "$OUT"
ffmpeg -nostdin -v error -y -ss "$START" -t 4 -i "$SRC" -vf scale=1280:-2 -c:v libx264 -crf 14 -pix_fmt yuv420p -c:a aac "$W/clip.mp4"
ffmpeg -nostdin -v error -y -f lavfi -i "color=c=0x00b140:s=1280x720:r=30:d=2" -vf "drawbox=x=440:y=160:w=400:h=400:color=0xd9a066:t=fill,drawbox=x=540:y=260:w=200:h=200:color=white:t=fill" -c:v libx264 -crf 14 -pix_fmt yuv420p "$W/green.mp4"
"$P" new "$W/clip.mp4" -o "$W/base.plastic" >/dev/null
"$P" new "$W/green.mp4" -o "$W/green.plastic" >/dev/null
shot() { # name project json
  cp -R "$2" "$W/$1.plastic"
  [ -z "$3" ] || "$P" fx set "$W/$1.plastic" clip "$3" >/dev/null
  "$P" look "$W/$1.plastic" --at 1 --fresh --width 640 -o "$W/f-$1" >/dev/null
  f=$(ls "$W/f-$1"/*.png | head -1)
  cp "$f" "$W/t-$1.png"
  echo "$W/t-$1.png"
}
set -- \
 "$(shot original "$W/base.plastic" '')" \
 "$(shot sharpen "$W/base.plastic" '{"sharpen":{"amount":1,"radius":2}}')" \
 "$(shot denoise "$W/base.plastic" '{"denoise":{"amount":1}}')" \
 "$(shot directional-blur "$W/base.plastic" '{"directionalBlur":{"amount":40,"angle":0}}')" \
 "$(shot ellipse-mask "$W/base.plastic" '{"mask":{"shape":{"type":"ellipse","x":0.5,"y":0.5,"w":0.6,"h":0.7},"feather":40}}')" \
 "$(shot corner-pin "$W/base.plastic" '{"cornerPin":{"corners":[[-700,-400],[800,-300],[700,420],[-800,300]]}}')" \
 "$(shot lens "$W/base.plastic" '{"lensCorrection":{"k1":-0.25,"k2":0.02}}')" \
 "$(shot secondary "$W/base.plastic" '{"secondary":{"window":{"shape":{"type":"rect","x":0.25,"y":0.5,"w":0.5,"h":1,"roundness":0},"feather":0},"colorGrade":{"saturation":0}}}')" \
 "$(shot shadow-stroke "$W/base.plastic" '{"mask":{"shape":{"type":"rect","x":0.5,"y":0.5,"w":0.6,"h":0.6,"roundness":0.1},"feather":0},"dropShadow":{"color":"#000","opacity":0.8,"distance":30,"angle":135,"blur":30},"stroke":{"color":"#ffcc00","width":8}}')" \
 "$(shot green-original "$W/green.plastic" '')" \
 "$(shot chroma-key "$W/green.plastic" '{"keyer":{"type":"chroma","color":"#00b140","tolerance":0.25,"softness":0.08,"spill":0.6}}')" \
 "$(shot key-glow "$W/green.plastic" '{"keyer":{"type":"chroma","color":"#00b140","tolerance":0.25,"softness":0.08,"spill":0.6},"glow":{"color":"#66ccff","radius":40,"intensity":1}}')"
in=""; for f in "$@"; do in="$in -i $f"; done
ffmpeg -nostdin -v error -y $in -filter_complex "$(i=0; for f in "$@"; do printf '[%d:v]scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2:color=0x202020[v%d];' $i $i; i=$((i+1)); done; i=0; for f in "$@"; do printf '[v%d]' $i; i=$((i+1)); done)xstack=grid=4x3[o]" -map "[o]" -q:v 3 "$OUT/profx-effects.jpg"
echo "$OUT/profx-effects.jpg"
echo "work dir: $W"
