# Download existing media

## Download and import a direct link

```sh
plastic download "https://example.com/clip.mp4?take=1&version=2" --out downloads
plastic download "https://example.com/clip.mp4?take=1&version=2" --out saved.mp4
plastic media add ./demo.plastic "https://example.com/clip.mp4?take=1&version=2"
```

The folder output keeps the source file name without the query string. The last command copies the media into the bundle without placing it on a track.

## Select or extract a stream

```sh
plastic download "https://example.com/clip.mp4" --max-height 1080
plastic download "https://example.com/clip.mp4" --audio-only --out downloads
plastic download --update
```

These URLs are examples. Use a link you are allowed to download. Quote URLs so shell metacharacters stay part of the link. Direct media URLs without filters or cookies and local file URLs use curl. Video sites and audio extraction use yt-dlp.

Plastic tries its managed yt-dlp first, then a working yt-dlp on PATH. If neither runs, Plastic fetches the official macOS build and verifies it against checksums from the same release. Plastic installs it in `~/Library/Application Support/plastic/bin`. An install requires an absolute `HOME`. The CLI and the MCP tools `download_media` and `add_media` use the same order for links.

Without `--out`, files land in the working directory. If a name in the output directory is taken, Plastic adds `-2`, `-3`, and so on to new downloads. If you pass an explicit file to `--out`, Plastic refuses to replace it. For multiple links, `--out` must name a directory. For video downloads, match the output extension to the downloaded file. For audio extraction, Plastic replaces the output extension with `.m4a` unless you specify `.mp3`.

The `downloads` report includes each path, site, title, and duration in seconds when known. With several links, Plastic tries every one. A failed link, such as a 404, does not stop the rest. The report lists each link in `results` with `ok` and either `path` or `error`, and lists the failed ones in `failed`. Plastic prints each failure to stderr. The command exits with status 1 and `ok: false` only when every link failed. The MCP `download_media` tool takes one link per call. A link to a specific video in a playlist downloads that video. A playlist link downloads its first entry.

`--max-height` selects a video at or below the requested height. If the site offers none at that size, Plastic downloads the best available video.

For an authorized authenticated download, `--browser` reads cookies from the named browser and `--cookies` uses a Netscape cookie file. Do not access browser cookies without the user's authorization.

If a site stops working, run `plastic download --update` to refresh the managed copy. Add URLs after `--update` to download them after the update. Do not combine `--update` with download options such as `--out` or `--audio-only`. A failed update leaves the existing copy in place and skips the download.

After a stale-extractor error, Plastic checks for a newer release of its managed yt-dlp, installs it, and retries once. Sign-in and cookie errors do not trigger a refresh.

Set `PLASTIC_YT_DLP` to use a specific yt-dlp executable instead of the managed copy. Plastic never refreshes that override automatically.
