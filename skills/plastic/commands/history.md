# Restore a saved revision

## Undo a change

```sh
plastic history ./demo.plastic
plastic undo ./demo.plastic
plastic history ./demo.plastic
plastic undo ./demo.plastic
```

The first undo restores the latest snapshot. The next history result starts with
a `before undo` revision. The second undo restores the state before the first
undo.

To restore a specific snapshot, replace the example number with its `rev` from
the history result:

```sh
plastic undo ./demo.plastic 1700000000000
```

History lists up to 20 previous saved states, newest first. Each row includes its
save time, item count, and duration. The numeric revision is not the content
hash in the printed source header. Undo restores the saved tracks, items,
markers, and aspect. It keeps the current source media records and does not
recover files deleted outside Plastic.

Adding or relinking media without changing the timeline does not use a
timeline snapshot. Plastic keeps recent media-only revisions separately.
It also keeps the revision from before the first media-only save after a
retained timeline edit, so a long run of media changes does not lose that
source merge base.

## Save without changes

```sh
plastic history ./demo.plastic
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source apply ./demo.plastic timeline.tsx
plastic history ./demo.plastic
```

An unchanged save adds no revision. The two history results match.

`plastic history ./demo.plastic --json` and the `timeline_history` MCP tool show the `writer` field for edits that have one, including edits from Chat.
The field holds up to 64 characters. Chat Undo requires a complete history for the turn and blocks if a write outside the turn changed the project or transcript.
