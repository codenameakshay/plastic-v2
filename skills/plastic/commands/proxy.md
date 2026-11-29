# Make a video proxy

```sh
plastic media proxy ./demo.plastic camera --res 720
plastic media proxy ./demo.plastic camera --res 1080 --force
plastic media proxy ./demo.plastic camera --remove
plastic media proxy ./demo.plastic --prune
plastic media ls ./demo.plastic --json
```

Plastic builds a ProRes Proxy MOV without audio. It checks that every
frame retains its original timestamp. If the timestamp check fails,
it does not publish the proxy. The original file is not changed.

Plastic stores proxies next to the project in a folder such as
`demo.plastic-proxies/`. Package and save-as do not copy this cache.
The editor uses a
current proxy for video decoding after it opens the project. Reopen an
already open project after you build or remove a proxy. Export and the
audio mix use the original media, except that an interlaced source also gets
a deinterlaced conform that export and the editor decode instead. `media ls` reports `proxy_status`;
it can be `ready`, `none`, `stale`, `missing_source`, or `not_video`.
If Plastic cannot inspect the cache, the list reports `unavailable`
for that entry.

MCP: `proxy_status` takes `project` and `media`. `make_proxy` takes
`project` and optional `media`, `res`, and `force`.

If you omit the media argument, Plastic builds proxies for every video.
Pass several IDs or names to build proxies only for those videos.
Use `--force` to rebuild a proxy at the same resolution. Supply a
media id or name with `--remove`. Use `--prune` to remove stale proxies
and proxies for removed media entries. If you no longer need the whole cache, close the editor
and delete the adjacent cache folder. Plastic does not change proxy frame
rate, because a different frame rate changes the seek clock.

## Build proxies for two selected videos

```sh
plastic media ls ./demo.plastic
plastic media proxy ./demo.plastic camera-b camera --res 720p
plastic media ls ./demo.plastic
plastic media proxy ./demo.plastic camera --remove
plastic media ls ./demo.plastic
```

The first list shows the current status. After the build, both selected videos are `ready`. The last list shows `none` for `camera` and `ready` for `camera-b`.
