# Generate a still with Codex

```sh
plastic generate image ./demo.plastic "A square blue paper collage" --start 2 --duration 3 --aspect 1:1
plastic generate image ./demo.plastic "Make the background blue" --start 8 --end 10 --image cover --track Visuals --name "Blue cover"
```

Use the local `codex` CLI with its existing ChatGPT login. The command
does not need a separate API key. Use Codex CLI 0.169.0 or newer.
Plastic does not load your Codex tools or rules for this command.
The model cannot run a shell.
Codex reads its own login and writes its generated image cache. Plastic
reads only the PNG from this generation and does not return Codex logs.
If you omit `--end` and `--duration`,
the image lasts five seconds. If you omit `--aspect`, Plastic chooses
the nearest supported shape from the project canvas.

Plastic reserves a timeline clip before it runs Codex. It checks the
PNG, copies it into project media, and fills the same clip. If Codex
fails, times out, or returns an invalid PNG, Plastic removes the
pending clip. Codex can take up to five minutes.

Use a media id, media name, or file path with `--image`. Plastic stages
a PNG, JPEG, or WebP reference in the temporary generation directory.
The supported output aspects are `16:9`, `9:16`, and `1:1`.

MCP: `generate_image` takes `project`, `prompt`, and `start`, plus the
optional fields `end`, `duration`, `aspect`, `image`, `track`, and
`name`. The request waits for the result.
