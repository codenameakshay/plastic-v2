# Stock photos, video and audio

```sh
plastic stock "man styling hair in mirror" --aspect tall --limit 12 --sheet picks.png
plastic stock "city traffic at night" --aspect tall --video
plastic stock "upbeat hip hop instrumental" --audio --category music
plastic stock "whoosh" --audio --limit 6
plastic media add ./demo.plastic "https://images.pexels.com/photos/1/pexels-photo-1.jpeg"
```

`stock` searches Pexels when a key is set (`PEXELS_API_KEY` or the Keychain item `pexels-api-key`). Pexels gives modern photos and, with `--video`, vertical stock clips. Without a key, it searches Openverse for CC-licensed and public-domain photos. Openverse leaves out licenses that forbid commercial use or edits unless you pass `--any-license`.

`--audio` searches Openverse for CC-licensed music (mostly Jamendo) and sound effects (mostly Freesound) with no key. `--category music` keeps only music; search effects such as "whoosh" or "hit" without a category. Audio results give `seconds`, `format`, `license` and `credit`. Use a music bed under narration and duck it under the voice with [audio duck](audio.md) instead of lowering the whole bed; put short whooshes or hits on cuts.

Each photo or video result has a direct `url`, its size, `license`, `page` and a ready `credit` line; audio results give `seconds` instead of a size or sheet. `--sheet` writes a contact sheet with 4 thumbnails per row in result order, so result 6 is row 2, column 2. Over MCP, `search_stock_images` returns the sheet as an image for photos and video. Look at it before you choose.

Add a pick to the project with the media add command shown above or MCP `download_media`, then place it like any other still or clip. A still fills a 9:16 frame when placed full-frame; give it slow movement with transform keyframes so it does not sit dead. Keep the credits in the post description or an end card.

Search with concrete, visual words: the subject, the action and the setting ("hands holding cash", "young man laughing at phone"). Avoid abstract words such as "success". Try two or three phrasings and pick the frames that match the shot you are replacing in framing, light and energy.
