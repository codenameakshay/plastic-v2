# Render a review clip

## Preview a range and the full edit

```sh
plastic preview ./demo.plastic --out review.mp4
plastic preview ./demo.plastic --from 1 --to 2.5 --out review.mp4
```

The second command replaces `review.mp4` with a 1.5-second clip. Plastic
publishes the finished file in one step. A player with the previous file
already open can finish reading that copy.

## Review, edit, and undo

```sh
plastic preview ./demo.plastic
plastic set ./demo.plastic title '{"text":"New title"}'
plastic preview ./demo.plastic
plastic undo ./demo.plastic
plastic preview ./demo.plastic
```

Preview renders the saved project to a 720-pixel-tall MP4 at 30 fps with sound.
It runs locally without the editor. The default is `.plastic/preview.mp4`
inside the project. The result reports the path and how many segments Plastic
rendered or reused.

The edit example assumes the project has a text item with ID `title`. Preview
renders the changed segment and reuses unchanged segments of up to two seconds. After
undo, it can reuse the segments from the first preview.

Picture cuts start new segments. If a ripple edit moves a cut by whole
30 fps frames, Plastic can reuse its unchanged segments at the new position.
Plastic renders again when the picture changes or an effect depends on the
absolute time. Segments using authored masks render fresh because those
mask files can change independently of the timeline. Read `rendered` and
`reused` in the result to see the counts.

## Play a local review file

Preview uses ready proxies for picture. A proxy is a smaller copy of the
source video. See [proxy](proxy.md) to build one. Missing or stale proxies
fall back to the original. Preview uses the same compositor as export and
reads original files for masks and sound. Delivery exports always read
original media.

Use a time range to show a local change. Attach or link the returned file to show the result to a user who cannot see the editor. Use [export](export.md) for the delivery file.

## Rejoin a preview over MCP

The `preview` tool waits up to 170 seconds by default. If the job is still
running, the reply contains its ID and `status: "running"`. In the same MCP
session, call `preview` again for the same saved project, range and output, or
pass the ID as `job_id` to `job_status`. You can collect the report even if
the render finished between calls. To stop a pending render without
replacing the output, pass its ID to `cancel_job`.

`PLASTIC_MCP_TIMEOUT_SECS` sets how long each preview call waits. Closing
the session stops outstanding jobs. Job IDs are local to the session, and
the session keeps at most eight jobs and drops finished results after
five minutes. Use separate output paths for different previews running
at the same time.

## Review an edit with a placeholder

Preview draws nothing for a pending item. It still shows ready items and keeps the timing of the edit. This example assumes the bundle has a video with media ID `source`.

```tsx pending-review.tsx
export default (
  <timeline>
    <track id="picture">
      <text id="future-title" start={0} end={1} textContent="Coming soon" pending />
      <clip id="ready" src="source" start={1} end={2} muted />
    </track>
  </timeline>
);
```

```sh
plastic source apply ./demo.plastic pending-review.tsx
plastic preview ./demo.plastic --out pending-review.mp4
```
