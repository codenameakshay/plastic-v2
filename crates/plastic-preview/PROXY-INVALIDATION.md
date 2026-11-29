# Refresh open preview decoders after proxy changes

This is the follow-up hook for PR #20 (`feat/gen-recipes-proxies`, inspected at
`d55a841`). Main at `70492b1` cannot import `plastic_media::proxy`. PR #20
already calls `Frames::use_editing_proxies` in `spawn_renderer` and resolves the
preview path for both `Frames::preview_video_jobs` and `VideoJob::fetch`.
`VideoJob::fetch` only resolves the path when opening a decoder, so a cached
decoder still misses proxy changes.

`proxy::preview_path(project, dir, media_id)` returns only a ready proxy. Use it
as the selection contract. A proxy lives in the sibling
`<bundle>-proxies/<blake3(media_id)>/` directory. The file name includes the
source fingerprint and resolution. The builder publishes via rename, including
on a forced rebuild at the same path. Removal deletes the published file.
These operations do not update `project.json`.

## Hook after PR #20 merges

1. Poll from the `spawn_renderer` worker loop on a short timer, including when
   paused and before serving cached pixels. In `Frames`, use the existing
   `video_path` resolver in `crates/plastic-render/src/export.rs` for active,
   cached, and prewarming video IDs. Compare the resolved path and file identity
   (device, inode, change time including nanoseconds, and size). The same path
   can otherwise hide a forced rebuild.
2. On a change, remove that ID from `Frames.videos` and call
   `self.gpu.invalidate_sources()`, as `set_project` already does for changed
   media. Call `PreviewVideoProbe::update(jobs, true)` before draining
   `probe.ready` in `fetch_videos`. The revision check then rejects any
   prewarm results from before the proxy change.
3. Notify `Preview::tick` and drop pending and cached pictures from the old
   generation. Share the picture-only part of `Preview::send_project`:
   advance the generation and `Lookahead` version, clear and refocus the
   cache, reset `shown` and `in_flight`, and request the current frame.
   Have the worker adopt the new version before composing again, using a
   proxy-only message rather than resending the project. Keep export, audio,
   and source timing on the originals.

Regression proof: leave the editor open on a paused frame. Build a proxy,
force-replace it at the same path, and remove it. Check the actual decoder
identity at every transition, including after a prewarm completion. Check that
the current frame redraws and that export still reads the original.
