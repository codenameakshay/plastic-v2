# Narration and sound

```sh
plastic voices --language en --search Samantha
plastic voice ./demo.plastic "Welcome to the edit." --at 2 --captions
plastic voices --engine elevenlabs --search "young indian male energetic"
plastic voice ./demo.plastic "Last month we went viral." --engine elevenlabs --voice dAuRQBHDxe62y6tH8IBb --speed 1.1 --stability 0.35
plastic voice ./demo.plastic "[excited] We did it!" --engine elevenlabs --model eleven_v3
plastic music ./demo.plastic calm --from 0 --to 14 --volume 18
plastic sfx ./demo.plastic whoosh --at 3.5 --volume 60
```

`voice` narrates text and places it on the timeline as audio media. `--captions` adds word-timed captions, and every narration joins the project transcript so `search` and caption tools find its words.

The default engine, `say`, uses macOS system voices. `voices` lists them; pass an installed name with `--voice` or omit it for the system default.

`--engine elevenlabs` uses ElevenLabs. The key comes from `ELEVENLABS_API_KEY` or the Keychain item `elevenlabs-api-key`. `voices --engine elevenlabs` searches your voices first, then the shared library; `--search` matches names, descriptions and labels such as accent, age and tone. Each result has a `voice_id`, labels and a `preview_url`. Pass the `voice_id`, or part of a voice name (matching your voices first, then the shared library), to `--voice`. Without `--voice`, it uses George.

An ElevenLabs take gets its word timings from ElevenLabs' own alignment, so captions and `search` land on the exact syllables (the report says `"word_timing": "elevenlabs"`). Each take is set to about -20 LUFS on the timeline (`volume` in the report) without pushing a peak past -1 dBTP, so takes from different models sit at one level.

ElevenLabs options: `--model` (`eleven_multilingual_v2` by default; `eleven_v3` is the most expressive and reads tags such as `[excited]`, `[laughs]` or `[whispers]`; `eleven_flash_v2_5` is fastest), `--speed` from 0.7 to 1.2, `--stability` from 0 to 1 (lower is more expressive) and `--style` from 0 to 1. For a fast social reel, try speed 1.1 to 1.2 and stability 0.3 to 0.45. Generate one line or a whole script per call: one call keeps the delivery consistent, while separate calls let you place lines on cuts. Write numbers and names the way they should be said ("ten lakh rupees", not "₹10,00,000"), and put the written form in captions.

Put a music bed under narration with [audio duck](audio.md) (`plastic audio duck ./demo.plastic --music Music --amount -12`): the bed dips while the voice speaks and comes back up in the pauses, so pauses never go dead. To tighten narration without changing its pitch, give the clip one constant playback speed such as 1.1 (a [speed ramp](retime.md) changes the pitch). Close the gaps between sentences with `jumpcut` or split the text into separate `voice` calls placed back to back.

Over MCP, `generate_voice` takes `engine`, `model`, `speed`, `stability` and `style`. `search_voices` and `list_voices` take `engine`.

Music presets are `calm`, `upbeat`, and `tense`. The bed ends at the project end unless `--to` sets another time. `--bpm` changes tempo. Sound effect presets are `whoosh`, `riser`, `hit`, `click`, `pop`, and `ding`. Time options are timeline seconds. Both commands synthesize audio locally and place it on the timeline. Neither looks up a hosted library or accepts an open-ended generation prompt. For real music beds and sound effects, search CC-licensed audio with [stock](stock.md) `--audio`.
