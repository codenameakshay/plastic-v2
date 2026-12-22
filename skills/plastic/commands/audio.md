# Transcripts and audio

```sh
plastic audio transcribe ./demo.plastic interview --format words
plastic audio transcribe ./demo.plastic interview --format vtt --timeline
plastic audio transcribe ./demo.plastic interview --from 4 --to 10
```

`audio transcribe` recognizes the first audio stream of one media file using Whisper on this Mac. For added media, it saves source timings and reuses a cache if the media file, requested language, and Whisper model still match the last result. `--force` invalidates the old result before it runs recognition again. `--language` defaults to `auto`, which detects the spoken language. The JSON report includes the detected language and each word's start and end in seconds.

Formats are text, words, JSON, SRT, and VTT. With `--timeline`, trims, playback speed, and repeated uses affect the reported times. Words completely outside the audible clips do not appear. Without it, output uses the original file's clock.

If adjacent cuts split one source word into fragments, Plastic reports it once on the clip that keeps the most audio. A separate replay still reports the word again.

Transcription skips sustained silence and keeps times on the source clock. Whisper decodes without previous-text prompts and retries sections that repeat or compress unusually well. If retries still loop, Plastic omits that section.

`--from` and `--to` filter word start times in the selected clock. They do not shorten the saved transcript. MCP `transcribe_media` takes the same `from` and `to` fields. Ctrl-C stops CLI transcription and removes temporary audio.

## Transcribe the audible edit

```sh
plastic transcribe ./demo.plastic --language auto
plastic transcript export ./demo.plastic --format srt --out subtitles.srt
```

## Search and caption saved words

```sh
plastic audio search ./demo.plastic "release DATE!"
plastic audio captions ./demo.plastic --words 4 --preset word-pop
plastic audio captions ./demo.plastic --words 4 --preset word-pop --apply
```

`audio search` reports source and timeline matches. It uses saved timings and does not run recognition.
Search ignores case and punctuation. Imported captions can supply timeline matches but no source times.
`audio captions` prints the proposed TSX track without saving. `--apply` rebuilds the first caption track
and keeps the word timings for later edits. If there is no transcript or imported timing data, the command
transcribes the project.

Correcting a timed caption word also corrects its matching transcript word when the match is unambiguous. When you rebuild the captions, Plastic uses the corrected word. Undo restores the previous transcript bytes.

## Fill in an audible source

If the saved words identify their source files, `audio captions` recognizes only the audible sources that have no saved words. The preview leaves the transcript unchanged. Apply saves the new words and keeps the previous source timings.

```sh
plastic audio captions ./demo.plastic --words 2 --language en
plastic audio captions ./demo.plastic --words 2 --language en --apply
plastic audio search ./demo.plastic "brown fox"
```

## Sync two recordings

```sh
plastic audio sync ./demo.plastic screen camera --json
plastic audio sync ./demo.plastic screen camera --apply
```

Plastic matches the audio envelope, then checks the waveform. Two widely spaced matches measure linear drift. A weak match needs a third match on the same clock. Each recording needs at least five seconds of audio and can contain up to two hours.

The matches must span at least 35% of the shorter recording, with a minimum span of two seconds. The maximum supported drift is 5,000 ppm in either direction.

`offset_seconds` is media B's source time at media A's zero. For example, −42 means B started about 42 seconds after A. Positive `drift_ppm` means B's source clock runs faster than A's. `confidence` is the weaker of the two normalized waveform correlations, from 0 to 1. It is not a probability. The report includes both matched source times. If the matches are ambiguous, Plastic stops without changing the project.

Without `--apply`, the command only reports. To apply, place both sources on the timeline first. Media A's forward items must share one clock. Plastic keeps B's source trims and aligns its starts, ends, rates, and video keyframes to A. It trims any part of B that would play before timeline zero. A clip's replacement sound shares the clip's source clock and uses its new rate. Other items stay where they are, including items on the same track. Sync before you cut the recordings into a discontinuous edit.

MCP: `sync_audio` takes `mediaA`, `mediaB`, and optional `apply`.

You can name an attached `audioSrc` as a recording. Sync retimes the whole clip; it does not install a new audio override.

## Compress and limit speech

```sh
plastic audio compress ./demo.plastic interview --ceiling -1 --replace
plastic audio loudness ./demo.plastic
plastic audio normalize ./demo.plastic --target -14 --ceiling -1
```

`audio compress` makes a 48 kHz WAV from the first audio stream. It reduces the difference between loud and quiet speech without denoising. Plastic limits at four times the output sample rate and measures the final WAV to check the true-peak ceiling.

Without `--replace`, the WAV is a new media asset only. With it, audio items use the WAV, and video clips use it as an audio source override. The clip keeps its picture source, trim, gain, and speed. Moves, splits, trims, ripple edits, and undo carry the replacement sound with the picture.

Use the media ID that currently supplies the sound. To return a clip to its original sound, remove `audioSrc` from its [TSX](source.md) and apply the edit. The original file stays unchanged. The ceiling applies to the WAV before item gain and mixing. Set a ceiling from −20 to 0 dBTP. Measure the full mix again before delivery.

MCP: `compress_audio` takes `media`, optional `ceiling`, and optional `replace`.

## Audio effects on a clip

```sh
plastic audio fx ./demo.plastic interview --pan -0.3 --eq '[{"kind":"highPass","freq":80},{"kind":"peak","freq":3000,"gainDb":3}]'
plastic audio fx ./demo.plastic interview --de-ess '{"amount":0.5,"freq":6500}' --volume-keys '[{"time":0,"value":100},{"time":1.5,"value":40}]'
plastic audio fx ./demo.plastic hit --reverb '{"mix":0.35,"decay":1.8,"preDelay":0.02}' --delay '{"time":0.25,"feedback":0.4,"mix":0.3}'
plastic audio fx ./demo.plastic music --low-pass-keys '[{"time":0,"value":300},{"time":2,"value":18000}]'
plastic audio fx ./demo.plastic interview --eq null
plastic audio fx ./demo.plastic interview
plastic audio duck ./demo.plastic --music Music --amount -12 --threshold -35 --attack 0.15 --release 0.4
plastic audio duck ./demo.plastic --music Music --off
```

`audio fx` changes the audio effects of one item and prints the result. Without flags, it only prints. Each flag takes the value that the item's TSX attribute takes, as JSON. `null` removes the effect. The effects play in the editor and in every export.

- `--pan` (`pan`): balance from −1 (left) to 1 (right). A negative value lowers the right channel. For example, −0.5 plays the right channel at half level. 0 removes it.
- `--eq` (`eq`): up to four bands, applied in order. `kind` is `highPass`, `lowPass`, `peak`, `lowShelf`, or `highShelf`. `freq` is in Hz. `gainDb` sets the gain of a peak or shelf band. `q` sets the width and defaults to 0.707.
- `--de-ess` (`deEsser`): lowers the band around `freq` (default 6500 Hz) by up to `amount` × 12 dB. The cut applies only while that band carries most of the sound, as it does in an "s" sound. Vowels and lower tones pass unchanged.
- `--duck` (`duck`): lowers this clip by `amountDb` while the other audible clips are louder than `thresholdDb` (RMS in dBFS). `attack` is the time in seconds to go down, at most 2. `release` is the time to come back up after the speech stops, at most 5. All four fields are required.
- `--volume-keys` (`volumeKeyframes`): volume in percent (0–200) at times in seconds from the item start. The level changes linearly between keys and holds before the first key and after the last. The keys replace the item's `volume`. Mute and fades still apply. Keys take fractional percents, so one key such as `[{"time":0,"value":1.5}]` sets a quiet bed between whole-percent `volume` steps (1% and 2% are 6 dB apart).
- `--reverb` (`reverb`): stereo room reverb with `mix` (0–1), `decay` (0.1–8 s), and optional `preDelay` (0–0.5 s). The tail rings past the item's out-point into the rest of the timeline (capped at 10 s), and a hard cut gets a 5 ms ramp so it does not click. The tail stops at the end of the timeline, so leave a following clip or trailing space when you want the final hit to ring out.
- `--delay` (`delay`): stereo feedback echo with `time` (> 0 to 2 s), `feedback` (0–0.95), and `mix` (0–1). Like reverb, its tail rings past the out-point (capped at 10 s) with anti-click ramps.
- `--low-pass-keys` (`lowPassKeyframes`): cutoff frequency in Hz (20–20000) at times in seconds from the item start. The cutoff moves on a log scale between keys and holds outside them. Splits and trims rebase the keys on the same log curve so cuts do not jump.

`audio duck` sets ducking on every clip with sound on the music track, in one undo step. Give a track ID, a track name, or the ID of an item on that track. The defaults are the values in the example. `--off` removes ducking from those clips. A ducked clip follows every audible clip that is not ducked, such as voice, sound effects, and other music.

The TSX attributes look like this:

```tsx
<clip pan={-0.3} eq={[{kind:"highPass",freq:80},{kind:"peak",freq:3000,gainDb:3,q:1}]}
 deEsser={{amount:0.5,freq:6500}} duck={{amountDb:-12,thresholdDb:-35,attack:0.15,release:0.4}}
 reverb={{mix:0.35,decay:1.8,preDelay:0.02}} delay={{time:0.25,feedback:0.4,mix:0.3}}
 volumeKeyframes={[{time:0,value:100},{time:1,value:40}]}
 lowPassKeyframes={[{time:0,value:300},{time:2,value:18000}]} />
```

Playback that starts in the middle of the timeline first processes earlier audio: 0.5 s for EQ, the de-esser, and low-pass sweeps, enough time for reverb and delay tails to settle (up to 16 s), and three times the longer of attack and release for ducking. That way they sound the same as in a full export. A duck attack is at most 2 s and its release at most 5 s.

A clip with a [speed ramp](retime.md) plays its sound at the changing speed, and the pitch follows the speed. A freeze and a reversed clip play silence. A clip at one constant speed keeps its pitch, as before.

MCP: `audio_effects` takes `item` or `track`, plus any of `pan`, `eq`, `deEsser`, `duck`, `volumeKeyframes`, `reverb`, `delay`, and `lowPassKeyframes`. `null` removes one. With `track`, the change applies to every clip with sound on that track in one undo step.

### In the editor

Select a clip with sound and find Audio effects in the Inspector's Clip tab. Pan
has a slider. The EQ, De-esser, Duck under speech, Reverb, and Delay buttons turn
those effects on and off. EQ starts with a high-pass band at 80 Hz. Add band adds
a peak band, up to four bands. The button beside each band changes its filter type.
Volume keyframes and low-pass keys show as lines you cannot edit. Each change is
one undo step.

## Find the beat

```sh
plastic audio beats ./demo.plastic music
plastic audio beats ./demo.plastic music --every 4 --markers
```

The reply has `bpm`, `confidence` and `beats`, each with a source second and a `strength` from 0 to 1. `--every 4` keeps one beat per bar in 4/4. `--from` and `--to` limit the source range. Below about 0.3 confidence the sound has no steady beat, so cut to the picture instead.

`--markers` puts a timeline marker on every beat that the placed clips of this music play, and replaces earlier beat markers. Place the music first. Then start cuts, punch-ins and flashes on those times. Over MCP, call `detect_beats`.

To make a clip, title or logo kick with the music, name it with `--pulse`:

```sh
plastic audio beats ./demo.plastic music --every 2 --pulse clip --amount 0.08
```

It grows by 8 % on each beat and settles back, as `scale` keyframes that you can edit. Keep video near 0.05 to 0.1, and give titles up to 0.25. An item that already has scale keyframes is refused.

## Inspect one source

```sh
plastic audio silence ./demo.plastic interview --threshold -38 --min 0.35
plastic audio waveform ./demo.plastic interview --width 900 --out waveform.png
plastic audio levels ./demo.plastic interview --points 9
plastic audio loudness ./demo.plastic interview
```

Silence detection returns source ranges that meet the threshold and minimum
duration. If no range qualifies, `silences` is empty. A waveform shows the
minimum and maximum sample values in each column.

Levels reports normalized `peak` and `rms` amplitudes from 0 to 1, plus RMS
in `dbfs`. The command uses 200 windows unless you pass `--points` (up to 5,000).
Loudness reports integrated LUFS, loudness range, true peak, and mean and
maximum volume in dB.

You can also measure an audio or video file without adding it to the project.
These measurements reject a source with no audio stream.

```sh
plastic audio silence ./demo.plastic recording.mp4 --threshold -38 --min 0.35
plastic audio loudness ./demo.plastic recording.mp4
```

## Measure and adjust the project mix

```sh
plastic audio loudness ./demo.plastic --from 10 --to 25
plastic audio normalize ./demo.plastic --target -14 --ceiling -1
```

With a media argument, time ranges use source seconds. Without one, levels
and loudness measure the audible project mix in timeline seconds. Normalize
changes the mix gain; the true-peak ceiling limits the gain adjustment rather
than applying a limiter. A silent mix returns `changed: false` with
`reason: "silent_mix"`. A mix already at its target returns
`reason: "already_at_target"`. If a true-peak ceiling prevents a gain increase,
the result uses `reason: "at_true_peak_ceiling"` and includes an actionable
message with the measured loudness and export-mastering options. These no-op
results do not save a project revision. If every affected clip is already at
maximum volume, the result uses `reason: "all_items_at_max_volume"` and also
does not save. If tracks are soloed, normalization changes gain only on those
tracks. Measure again before delivery.

## Clean or separate a source

Plastic extracts the first audio stream from video on this Mac. You do not need to extract it first. A video without audio fails without adding an asset.

### Clean a soundtrack

```sh
plastic audio process ./demo.plastic interview --workflow voice-cleanup
plastic audio process ./demo.plastic interview --workflow voice-cleanup --from 1 --to 2.5
```

Voice cleanup reduces steady background noise and saves a WAV. The second command writes a new WAV whose source clock starts at zero. It does not shift or replace any timeline items.

Without `--place` or `--replace`, `process` imports two WAVs and leaves existing clips unchanged. Pick the file by its `stems` label:

- `voice-cleanup`: `voice` keeps speech. `no_voice` contains the removed sound.
- `remove-music`: `no_music` keeps speech. `music` contains the music bed.
- `split-vocals`: `vocals` keeps singing. `no_vocals` contains the accompaniment.

MCP `process_audio` uses the same labels. The first setup downloads model files. Plastic processes the audio on your Mac and does not upload it.

### Replace or separate sound

```sh
plastic audio clean ./demo.plastic interview --replace
plastic audio separate --setup
plastic audio process ./demo.plastic interview --workflow remove-music --place
```

Cleanup makes a new asset. Separation uses a local engine installed by `--setup`. Use `--deecho` to reduce echo or reverb on the voice. Use `--from` and `--to` for an excerpt. `--place` and `--replace` require the full source. Listen for artifacts and make sure that the original sound does not play alongside the new sound. See [audio reuse](../techniques/audio-reuse.md).

### Reduce echo in an excerpt

```sh
plastic audio process ./demo.plastic interview --workflow voice-cleanup --deecho --from 1 --to 2.5
```

Without `--place` or `--replace`, this command imports the `voice` and `no_voice` WAVs and leaves the timeline unchanged. The second WAV contains the removed sound. An excerpt starts at zero in both files. The selected source range must be at most ten minutes. If the full source is longer, pass `--from` and `--to` to select a shorter range.

For a clip with `audioSrc`, use the override media ID for cleanup, separation, or source transcription. Cleanup and compression with `--replace` keep existing source-anchored words aligned with the new audio.

## Remove fillers and retakes

```sh
plastic transcribe ./demo.plastic
plastic jumpcut ./demo.plastic --fillers --retakes --dry-run
plastic jumpcut ./demo.plastic --fillers --retakes
plastic jumpcut ./demo.plastic --fillers --words "actually,okay,you know,I would say,like,right"
plastic verify ./demo.plastic --fix-joins
plastic verify ./demo.plastic
```

Use `jumpcut --fillers` for fillers and `--retakes` for repeated takes. Do not cut from transcript timestamps with a script. Review the reported cuts and kept words before you apply the edit.

`--retakes` checks for repeated takes. With a local Whisper model, Plastic reads each side of a jump cut separately. At a forward cut in one recording, it also checks skipped audio for a later take of the same line. Plastic can use the latest skipped take if the wording matches and no internal pause lasts more than one second.

Read `retake_choices` for the words, both source ranges, and the proposed change. The `finding` field says `duplicate at join` when both copies play, or `later take available` when the candidate is in skipped source. `cut` removes an audible duplicate. `replace` uses the later take from the skipped source. `kept` leaves the take alone and gives a reason, such as a pause with source times or the words that differ. `retake_check_errors` lists sources that Plastic could not check. Plastic caches these reads without changing `transcript.json`.

Without `--words`, Plastic uses its default filler list and keeps ambiguous matches such as "it's okay". The comma-separated words or phrases in `--words` replace the default list. Plastic ignores case and punctuation. An explicit list selects every match except standalone "like" and "right", which still need a filler cue. For example, Plastic keeps "skills like superpowers", "right now", and "how I like my PR".

Plastic searches up to 250 ms from a transcript boundary for a quiet gap of at least 30 ms. It uses the same silence threshold as `audio silence` (default −38 dBFS). If a filler has no quiet gap, Plastic looks for an energy dip and a zero crossing within 40 ms. If either boundary has no safe cut point, Plastic reports the reason and keeps the word or retake. One undo restores the run.

Plastic uses a centered 15 ms audio crossfade at a filler cut. It shortens the crossfade when it reaches the source limit or the edge of the quiet or energy-dip window. If a handle is too short or an authored fade meets the cut, Plastic uses edge fades instead. The crossfade does not move the cut or change audio sync.

Retake detection matches the first three words of sentences repeated within 15 seconds. It keeps intervening sentences. Review the dry-run output for intentional repetition.

Without `--fillers`, `jumpcut` also removes long stretches of dead air. When you use `--fillers`, it only removes words and requested retakes. In MCP, use `remove_words` with `dryRun`, `words`, or `retakes`.

Run [verify](verify.md) after word removal. Use `verify --fix-joins` or `jumpcut --snap-joins` to repair flagged edges. Extensions stop at recorded filler and retake spans. Review every kept or faded join before export.

An MCP `export_video` or `matte_media` timeout leaves an existing destination unchanged. Plastic stops the workers, removes their staging files, and accepts the next request. Use a shorter range or increase `PLASTIC_MCP_TIMEOUT_SECS` before retrying.
