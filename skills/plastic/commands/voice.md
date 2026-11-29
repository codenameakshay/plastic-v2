# Local narration and sound

```sh
plastic voices --language en --search Samantha
plastic voice ./demo.plastic "Welcome to the edit." --at 2 --captions
plastic music ./demo.plastic calm --from 0 --to 14 --volume 18
plastic sfx ./demo.plastic whoosh --at 3.5 --volume 60
```

`voices` lists macOS system voices. Pass an installed name with `--voice` or omit it for the system default. Narration becomes audio media and a timeline item. `--captions` adds word-timed captions.

Over MCP, call `search_voices` with a `query` or `language`. Use a returned `name` in `generate_voice`. The search uses installed macOS voices. It does not query ElevenLabs.

Music presets are `calm`, `upbeat`, and `tense`. The bed ends at the project end unless `--to` sets another time. `--bpm` changes tempo. Sound effect presets are `whoosh`, `riser`, `hit`, `click`, `pop`, and `ding`. Time options are timeline seconds. Both commands synthesize audio locally and place it on the timeline. Neither looks up a hosted library or accepts an open-ended generation prompt.
