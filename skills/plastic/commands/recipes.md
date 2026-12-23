# Use a project recipe

```sh
plastic recipes list
plastic recipes show grade.warmer
plastic recipes run grade.warmer --project ./demo.plastic --input clip=interview
```

Each recipe lists its required inputs. Supply each input once as
`--input KEY=VALUE`. Run prints the composed prompt and inputs as JSON.
It does not run the chat agent or change the timeline.

On the first run, Plastic writes the recipe kit, brief, and inputs
under `recipe/` in the project. Another run with the same inputs
preserves existing outputs. If you need a different recipe or inputs,
use a different project.

`reel.creator-tutorial` turns talking-head footage into a tutorial reel in one
edit style (a rounded old-TV window, kinetic type, app screens). Its inputs
are `footage`, `topic`, `app` and `cta`. It installs `STYLE.md`,
`structure.json`, `templates/tv-frame.glsl` and four code-graphic templates:

```sh
plastic recipes run reel.creator-tutorial --project ./demo.plastic \
  --input footage=host1,host2 --input topic=transcribe \
  --input app="Your App" --input cta=STEP
```

## Launch videos and reels

Each of these rebuilds a whole video style from your own words and media. Run
one in a new project, then give the printed prompt to your agent, or ask for
the recipe by name in Chat. Stock comes from Pexels. Cuts, motion and sound
follow [editing principles](../techniques/editing-principles.md).

| Recipe | What you get | Inputs |
|---|---|---|
| `reel.app-journey` | A Mac app screen that opens into a trip: calendar, places, clip wall, map route, social post. 37 s, no voice. | `places`, `footage`, `date`, `handle` |
| `reel.motion-design` | A 15 s motion reel of nine scenes that turn into each other. | `words`, `year`, `colours` |
| `reel.visual-essay` | A short voiced explainer built from stock, big type and one drawn idea per line. | `topic`, `script`, `words` |
| `launch.story-film` | A voiced launch film in four acts, 60 to 75 s, with fast cuts on the words. | `product`, `script`, `screens` |
| `launch.centered-mark` | A 7 s launch where the logo never leaves the center and the world changes around it. | `mark`, `name`, `words`, `colour`, `tagline` |
| `launch.dark-orbit` | A dark 13 s launch with see-through 3D screens that turn around the product. | `product`, `tokens`, `chat`, `screen`, `tagline` |
| `launch.shape-cuts` | A 26 s launch where one shape stays in place while its subject changes: moon, flower, window, bubble. | `product`, `lines`, `shape`, `subjects` |
| `reel.story-trailer` | A 15 s trailer for a book or story, told with eight printed objects. | `title`, `story`, `phrases` |
| `reel.field-notes` | A 37 s science notebook: your data, a fine-line engraving and one argument. | `topic`, `data`, `illustration` |
| `launch.product-orbit` | A 31 s 3D product film in white space: orbit, exploded view, colors. | `product`, `facts`, `colours`, `body` |
| `launch.archive-film` | A voiced 60 to 70 s launch film that looks like a found documentary. | `product`, `script`, `topic` |
| `reel.big-type` | A voiced 36 to 44 s black-and-white manifesto with giant words behind people. | `script`, `subjects`, `accent`, `mark` |
| `reel.lyric-stage` | A 35 to 42 s lyric reel where each part of the song has its own stage set. | `song`, `lyrics`, `performers`, `mood` |
| `launch.name-parade` | A 30 s launch that shows one name as more than 100 logos. | `name`, `smallprint`, `colours`, `final_mark` |
| `launch.chat-story` | A 15 s launch told in a phone chat on pure white. | `product`, `messages`, `icon`, `ending` |
| `launch.living-catalogue` | A voiced 38 to 40 s brand film where color panels open onto products. | `brand`, `products`, `script`, `palette` |

```sh
plastic project create "Launch" --out ./launch.plastic --width 1920 --height 1080 --fps 60
plastic recipes run launch.centered-mark --project ./launch.plastic \
  --input mark=./logo.svg --input name=Acme --input words="Plan, Write, Ship" \
  --input colour="#0F52C7" --input tagline="Work that moves."
```

The nine moving scenes of `reel.motion-design` are also
[motion templates](motion.md), so you can add one to any video.

MCP tools:

- `list_recipes`: return the local catalog and required inputs.
- `read_recipe`: read `path` under `recipe/` in `project`. A directory
  returns a list with structured entries. A picture returns JPEG content.
- `write_recipe`: replace the whole recipe output at `path` with
  `content`. Use `.json`, `.txt`, or `.md`. The kit and inputs are
  read-only. The JSON must parse before Plastic writes it.

For read and write, supply `project`. The future Chat menu can list the recipes, run
the selected recipe, and pass the returned `prompt` to its normal
message path. For later turns, add the installed `## Recipe` block
with the same behavior as `recipes::chat_context`.
