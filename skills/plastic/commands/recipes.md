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
