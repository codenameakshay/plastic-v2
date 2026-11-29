# Motion templates

A motion template builds a code graphic from named parameters. Run `plastic motion list` to see the templates, their JSON schemas, and their default durations. Use the `-v2` IDs listed first for new graphics; they have `recommended: true`. Unsuffixed IDs generate the original graphics; saved templates remain on their original revision when you edit their parameters.

For runnable explainer graphics and guidance on timing, see the [motion kit guide](../techniques/motion-kit.md).

```sh
plastic motion list
plastic motion new explainer-title-v2 ./demo.plastic --param 'title=The first pass' --at 1 --duration 3
```

The command saves a normal code item without rendering it. It starts at zero by default and uses the template duration. With no `--track`, it uses the top Graphics track. Pass an existing video track name or ID to place the item elsewhere.

Pass a JSON object with `--params-json FILE` for structured values, such as focus steps or a series. Each `--param` overrides the same key in the file. String parameters use literal text. Other parameters use JSON.

```sh
plastic motion new function-plot-v2 ./demo.plastic --param 'expression=sin(x) + x/4' --param 'domain=[-3,3]' --param 'tangentPoint=1' --at 4
```

## Templates

| Template | Parameters |
| --- | --- |
| `code-walkthrough-v2` | `title`, `code`, `language`, `steps` (objects with 1-based `lines` and a `caption`). |
| `code-diff-v2` | `title`, `before`, `after`, `language`. |
| `function-plot-v2` | `expression`, `preset`, `domain`, `range`, `xLabel`, `yLabel`, `tangentPoint`. A nonempty expression takes precedence over the preset. |
| `bar-race-v2` | `title`, `series` (a `label` and one nonnegative value per snapshot, in order), `emphasis` (a zero-based index or an exact label), optional `snapshots` (one label per snapshot) and `unit`. |
| `equation-derivation-v2` | `title`, `steps` (one to twelve objects with `latex` and an optional `caption`), `highlight` (`#RRGGBB`). Defaults to 6 seconds. |
| `explainer-title-v2` | `title`, `subtitle`, `accent` (`#RRGGBB`). |

`function-plot` accepts `x`, `pi`, `e`, arithmetic, parentheses, and the functions `sin`, `cos`, `tan`, `sqrt`, `abs`, `log`, and `exp`. Use `^` for a power and `*` for multiplication. Expressions are math, not JavaScript.

The templates lay out landscape and portrait separately. The code templates keep the type size and show a wrapped excerpt instead of shrinking an entire file. Code Diff holds unchanged lines in place and marks removed and added rows with `−` and `+`. Bar Race updates the integers in place, then commits the new order.

`equation-derivation` shows one formula at a time. Pass the math without `$` delimiters, and double each LaTeX backslash in JSON. `{{...}}` still works for grouping; use `TransformMatchingTex` in custom TSX if you want to animate matching terms explicitly.

```sh
plastic motion new equation-derivation-v2 ./demo.plastic \
  --param 'steps=[{"latex":"x + 2 = 5","caption":"Subtract 2"},{"latex":"x = 3"}]'
```

Placement checks the parameter shape and limits without rendering. To catch unsupported LaTeX before export, render a frame of the placed graphic with `plastic look ./demo.plastic --at 1`.

When adding more steps or trimming the clip, allow a second to read each full state, plus its transition. Render the portrait hold at phone width before placing it over footage.

## Edit a template

Select the graphic and find its template fields in the Clip inspector. Open a field to edit its value. Lists accept JSON. Apply the edit to update the graphic, and use Undo to restore the previous value and picture.

The graphic carries its parameter values in its generated TSX. Printing and applying the timeline preserves them. If you replace the generated source by hand, the graphic no longer uses the template inspector.

## Use MCP

Call `list_motion_templates` without arguments. Call `create_motion_graphic` with `template`, `project`, and an optional `params` object. The optional `at`, `duration`, and `track` arguments work like the CLI flags. The reply identifies the saved item and media.
