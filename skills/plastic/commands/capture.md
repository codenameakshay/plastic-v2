# Capture a webpage

## Capture a page or element

```sh
plastic capture "https://example.com" --project ./demo.plastic
plastic capture "https://example.com" --selector h1 --scale 1 --out heading.png
plastic capture "https://example.com" --full-page --width 390 --height 300 --scale 1 --theme dark --wait 2 --out page.png
```

Capture takes one or more HTTP(S) URLs. It starts headless Chromium with a clean browser context. The default viewport is 1440×900 CSS pixels at 2× scale. For multiple URLs, `--out` takes a directory. With `--project`, each file becomes a still asset and the result includes its media ID.

Use `--selector` for the first matching DOM element. Use `--full-page` for
the full scrollable document and `--wait` for late content. Run `plastic doctor` to check the browser
prerequisites. Set `PLASTIC_CHROME` to the path of a Chromium binary to choose
a specific browser. Each capture starts with no cookies from earlier captures.

`--theme light` is the default. Use `dark` to request the site's dark theme.
The `force-dark` option asks Chromium to darken pages that have no dark theme.
Check the result because Chromium can leave the page unchanged.
Use `system` to follow this Mac's appearance.

## Capture more than one link

```sh
plastic capture "https://example.com" "https://example.org" --full-motion --out captures/
```

By default, Plastic requests reduced motion. Use `--full-motion` (MCP `fullMotion: true`) to keep the page's normal motion preference.

## Inspect an error page

```sh
plastic capture "https://example.com/unavailable" --json
plastic capture "https://example.com/unavailable" --json
```

If a page returns an HTTP error, Plastic still writes the image and reports
the HTTP code in `status`. When you omit `--out`, a second capture with the
same name adds a numeric suffix. It leaves the first image unchanged.

With `--project` (MCP `capture_web_page` with `project`), an HTTP error fails
the capture and adds nothing to the project. The error names the URL and the
code. Both modes check the final page, after any redirects.

## Choose the browser

Capture uses `PLASTIC_CHROME` if you set it. Otherwise, it tries an installed Chrome, Chromium, Edge, Brave, or Dia. If none is installed, it uses the managed headless shell. On first use, Plastic downloads revision 1255 and reuses it on later runs.

If the download fails, capture uses the Chromium shell bundled with the runtime, when present. To prepare an offline runtime, run `PLAYWRIGHT_BROWSERS_PATH=0 node node_modules/playwright-core/cli.js install chromium-headless-shell` from `tools/code-render` before packaging it. A source checkout does not include the shell. If no browser is available, install Chromium or set `PLASTIC_CHROME`.

`plastic doctor` reports the browser it finds locally without downloading anything. Code-graphic renders keep their separate preference for the pinned shell.

Full-page capture scrolls through the document and keeps fixed headers and footers once. Plastic lowers the image scale when needed. If the page is taller than 16384 CSS pixels, Plastic truncates it and reports a warning on stderr and in the JSON result.
