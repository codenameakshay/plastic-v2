# Why memoization works

A silent 40-second explainer built from four editable Plastic graphics.

| Time | Source | What changes |
| --- | --- | --- |
| 0–4 s | `title.tsx` | Two branches share a Fibonacci input. |
| 4–17 s | `cache.tsx` | `MorphCode` adds a cache. `Focus` and `Callout` point to the lookup and store. |
| 17–29 s | `calls.tsx` | `Axes`, `Plot`, `CurveDot`, and `Counter` show how many calls each version makes. |
| 29–40 s | `work.tsx` | `Write` and `TransformMatchingTex` connect the recurrence to linear growth. |

The counts include the first invocation and cache hits. The cached count
starts with an empty cache for each input. At `n = 30`, the two versions make
2,692,537 and 59 calls. The chart uses a log scale so both curves stay visible.

## Rebuild

You need the Rust toolchain, Node.js with npm, `jq`, and FFmpeg. From the
repository root, build the CLI and install the renderer dependencies. If you
already built the CLI from this checkout, you can skip the `cargo build` step.

```sh
cargo build --locked --release -p plastic-cli
(cd tools/code-render && npm ci --no-audit --no-fund)
mkdir -p .local
export PLAYWRIGHT_BROWSERS_PATH="$PWD/.local/memoization-browsers"
node tools/code-render/node_modules/playwright-core/cli.js install chromium-headless-shell
```

Use the Chrome headless shell from the lockfile for consistent frames. If it
is already installed elsewhere, set `PLAYWRIGHT_BROWSERS_PATH` to that cache
instead of downloading it again. If the CLI is not in `target/release`, set
`PLASTIC_BIN` to its absolute path.

Build the project and export it from the same shell:

```sh
project=$(bash tools/code-render/motion/examples/memoization-demo/rebuild.sh .local) &&
build=$(dirname "$(dirname "$project")") &&
HOME="$build/home" TMPDIR="$build/tmp" PLASTIC_LIBRARY="$build/library" \
  PLASTIC_HOME="$PWD" PLASTIC_CODE_CACHE="$build/code-cache" \
  "${PLASTIC_BIN:-./target/release/plastic}" export \
  "$project" "$build/motion-kit-demo.mp4" --size 1920x1080 --fps 60
```

The script checks all four graphics and saves preview stills in the directory
it prints as `Build files:`. The export is a silent 1920×1080 MP4 at 60 fps.
The `n > 1` condition sits below the recurrence in the rebuilt equation beat.
