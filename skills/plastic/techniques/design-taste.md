# Design a video graphic

Write down the one thing the viewer needs to notice. Remove anything that does not help them see it.

For new work, choose a `-v2` motion template or use `Scene.editorial` for custom graphics. Generate captions with the default `classic-v2` preset, or choose a different `-v2` preset. Do not switch existing items to the new design unless the user asks to change their look.

- Take one accent color from the footage or brand. Use it on the bar or series the narration calls out. If the narration treats several bars as one group, give them the same accent. Keep the other marks neutral and muted. Avoid default blue, glow, and decorative gradients.
- Inside v2 code panels, use the [syntax palette](motion-kit.md#reveal-and-edit-code) to distinguish language roles. Keep the surrounding graphic on one accent and mark changes with row fills and `+` or `−`, not different syntax ink.
- Set a type scale with at most two weights. Give values more size or weight than labels. Use tabular digits (equal-width digits) and thousands separators.
- Put values next to the bars. Remove gridlines and extra axis labels if those values already give the viewer the scale. Reveal the final values for a static dataset. If the data changes, update rank, values, and snapshot label together.
- Write short, specific text in sentence case. Keep approved punchlines word for word. Give the takeaway more weight and use the accent on its key phrase. Skip the eyebrow if the headline already sets the subject.
- Start with `Scene.editorial.frame(width, height)`. On portrait, place the title in the top safe lane and reserve 20–24 px at phone width on both sides. Reserve a clear camera lane. Keep each spoken phrase in one foreground caption. Read the smallest text at 390 px wide with footage behind it.
- Ease out over 420 ms on entry and ease in over 300 ms on exit. Stagger by 90 ms only when the viewer needs a staged reveal. Hold each readable state for a second. Keep still what the narration does not ask the viewer to follow.

Read the relevant copies under the installed Plastic skill. These links do not need separate skills in the agent's home directory:

| For | Read |
| --- | --- |
| Color and contrast | [better-colors](../design/better-colors/SKILL.md) |
| Type and numbers | [better-typography](../design/better-typography/SKILL.md) |
| Motion | [animate](../design/animate/SKILL.md), [review-animations](../design/review-animations/SKILL.md), [emil-design-eng](../design/emil-design-eng/SKILL.md) |
| Polish | [make-interfaces-feel-better](../design/make-interfaces-feel-better/SKILL.md), [better-ui](../design/better-ui/SKILL.md) |
| Copy | [better-writing](../design/better-writing/SKILL.md) |
| Layout and critique | [better-layout](../design/better-layout/SKILL.md), [impeccable](../design/impeccable/SKILL.md), [frontend-design](../design/frontend-design/SKILL.md) |
| Chart form and labels | [dataviz](../design/dataviz/SKILL.md) |

## Check the chart palette

If a built-in `dataviz` skill is available (Claude Code), use it; otherwise use the bundled copy.

Run the bundled validator for every chart, even if you use built-in guidance. Set `PLASTIC_SKILL_DIR` to the installed directory that contains Plastic's `SKILL.md`. Pass the actual data-mark colors, including muted bars and any highlight. Use `--mode dark` for a dark chart surface and `--mode light` for a light one. For example:

```sh
node "$PLASTIC_SKILL_DIR/design/dataviz/scripts/validate_palette.js" '#efb268,#929ba5' --mode dark
```

If the script prints `FAIL`, change the colors and run it again. If it prints `WARN`, make the focus clear without color, for example with a direct label. The script uses reference surfaces, so read the labels and marks against the actual surface in the rendered frame.

Include a frame during the exit. Read chart peaks and comparisons in grayscale as well as color.

## Review before placing

1. For charts, run the palette validator above. Render a contact sheet with the `--sheet` option of [code check](../commands/code.md). Include the entrance, the point of emphasis, and the final hold.
2. Look at the sheet. Is the main idea first? Is there one accent? Is all text readable? Is anything crowded? Does each movement serve the narration?
3. Revise once based on what you saw. If the chart palette changed, run the validator again. Render the revised sheet, then place the graphic. Use [look](../commands/look.md) to make sure that it fits the footage and clears the camera bubble.
