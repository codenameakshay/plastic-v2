# Reuse recorded audio

Start with the intended range and a loudness reading. Add sources that the user has permission to reuse. If the source mixes dialogue and music, detach or mute does not separate them.

## Choose the output

This example assumes that the project already has a source named `recording` with dialogue and music. Install the local separator with `plastic audio separate --setup` before you use `remove-music` or `split-vocals`.

```sh
plastic audio waveform ./demo.plastic recording --from 2 --to 6 --out source.png
plastic audio loudness ./demo.plastic recording
plastic audio process ./demo.plastic recording --workflow remove-music --from 2 --to 6 --json
```

The last command creates dialogue and music assets without changing existing items. Read the `stems` array and use the `id` with the label you want. Do not select by array position.

| Use | Workflow | Label |
| --- | --- | --- |
| Music without the speaker | `remove-music` | `music` |
| Speech without the music | `remove-music` | `no_music` |
| Instrumental without singing | `split-vocals` | `no_vocals` |
| Singing without accompaniment | `split-vocals` | `vocals` |
| Cleaned speech | `voice-cleanup` | `voice` |

The excerpt starts at source second zero. An excerpt of seconds 2 through 6 creates a four-second asset. Use source seconds 0 through 4 to place the whole excerpt.

For a full source without `--from` and `--to`, `--place` aligns separation stems with the original clips and silences those clips. For a source that only needs denoising, use `plastic audio clean ./demo.plastic recording`.

## Place full-source stems

This is the full-source alternative to the ranged, media-only examples below. Use it when you want both stems at every existing use of `recording`. Each stem keeps the source clip's trim and timeline position. The original video stays in place; its original audio does not play over the stems.

```sh
plastic audio process ./demo.plastic recording --workflow split-vocals --place --json
```

Use the returned `vocals` and `no_vocals` IDs to identify the new clips. Mute the stem you do not need. If you only need an excerpt, use the ranged commands below and place the chosen stem yourself.

## Split vocals or clean voice

Use `no_vocals` for an instrumental bed and `vocals` for the isolated voice. For the noisy source named `room-tone`, use the `voice` output from `voice-cleanup`. The `no_voice` output contains the difference from cleanup, not a clean music stem. These ranged examples create media and leave the timeline unchanged.

```sh
plastic audio process ./demo.plastic recording --workflow split-vocals --from 2 --to 6 --json
plastic audio process ./demo.plastic room-tone --workflow voice-cleanup --from 2 --to 6 --json
```

## Compress quiet speech

If quiet speech needs more gain but peaks already reach the ceiling, compress the source before normalizing the mix:

```sh
plastic audio compress ./demo.plastic recording --ceiling -1 --replace
plastic audio normalize ./demo.plastic --target -14 --ceiling -1
```

Compression creates a WAV and keeps the original file. `--replace` uses the WAV for that source's timeline sound. For recordings of the same performance, run `audio sync` before you trim the clips. See [audio](../commands/audio.md) for the offset sign and apply rules.

## Place and fit

Print the timeline again after processing.

```sh
plastic source print ./demo.plastic --tsx > timeline.tsx
```

Insert the following track in `timeline.tsx` and replace `music-id` with the returned music asset ID. Set `in` and `out` on placed audio in source seconds. Set the mixed clip's `volume` to zero. Keep wanted narration and captions unchanged. Volume is a percentage of the original level.

```jsx music-bed.tsx
<track id="music" name="Music" kind="audio">
    <audio id="bed" src="music-id" start={1} end={5} in={0} out={4}
        volume={35} audioFadeIn={{ duration: 0.25 }} audioFadeOut={{ duration: 0.25 }} />
</track>
```

For a longer edit, repeat a section at a beat boundary. Use short fade overlaps on separate tracks. Keep every source range within the asset. Align bed changes with visual cuts and lower the bed under speech.

## Replace narration and update captions

For a music or sound-effect edit, keep the existing captions and timings. When replacing narration, update captions if the timeline already has them or the recipe or user asks for them. Otherwise leave the timeline without captions.

Keep the existing caption track until you run this check. Caption generation replaces only the first caption track. Additional tracks stay unchanged. Check them separately for captions that still describe the old narration.

Place the replacement narration first. If other tracks contain speech, solo the replacement track during caption generation, then restore the mix. Pass the replacement media ID, not the reference speaker or music ID.

Save this script as `replacement-captions.sh`. Run `bash replacement-captions.sh ./demo.plastic narration-id yes` if the recipe or user asks for captions. Pass `no` otherwise. Existing captions trigger an update in either case.

```bash replacement-captions.sh
set -euo pipefail
project=$1
narration=$2
requested=$3
case "$requested" in
	yes|no) ;;
	*) exit 2 ;;
esac
timeline=$(plastic source print "$project" --tsx)
if [[ "$requested" == yes ]] || grep -Eq '^[[:blank:]]*<caption([[:blank:]/>]|$)' <<< "$timeline"; then
	plastic audio transcribe "$project" "$narration" --format words >/dev/null
	plastic audio captions "$project" --apply
fi
```

## Loop a bed and place a transition

For this example the four-second bed has a beat every half second. Repeat it after seven beats so the two copies stay in time during the half-second overlap. Cut the last copy at second 8. Use the separate effect named `transition` and take only its isolated sound at source seconds 0.5 to 0.75. If that source range also contains speech or music, trimming keeps those sounds too.

```tsx loop-and-sfx.tsx
<track id="music-a" name="Music A" kind="audio">
    <audio id="bed-first" src="music-id" start={1} end={5} in={0} out={4}
        volume={35} audioFadeOut={{ duration: 0.5 }} />
</track>
<track id="music-b" name="Music B" kind="audio">
    <audio id="bed-loop" src="music-id" start={4.5} end={8} in={0} out={3.5}
        volume={35} audioFadeIn={{ duration: 0.5 }} />
</track>
<track id="sfx" name="SFX" kind="audio">
    <audio id="transition-hit" src="transition" start={4.75} end={5} in={0.5} out={0.75} />
</track>
```

Replace `music-id` with the returned asset ID. Insert these tracks instead of the single Music track. Apply, verify, and preview the whole loop.

```sh
plastic source apply ./demo.plastic timeline.tsx
plastic verify ./demo.plastic
plastic preview ./demo.plastic --from 1 --to 8 --out loop-review.mp4
```

## Review the mix

Apply the edited timeline. Measure and preview the new mix.

```sh
plastic source apply ./demo.plastic timeline.tsx
plastic verify ./demo.plastic
plastic audio loudness ./demo.plastic --from 1 --to 5
plastic preview ./demo.plastic --from 1 --to 5 --out reuse-review.mp4
```

Listen to the transition if you can. A transcript can reveal speech in a music stem, but it cannot prove that the stem is clean.
