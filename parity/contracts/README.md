# CLI, MCP, and documentation contracts

The verifier IDs in the [CLI](../obligations/cli.json),
[MCP](../obligations/mcp.json), and [docs](../obligations/docs.json) ledgers
record the status of each obligation. A contract can also cover a working
subset of a row without advancing its status.

- `cli.json` names the command, fixture, and expected result for each exact
  Cargo test. Fields use JSON pointers. Artifact checks decode the output or
  examine its streams with ffprobe.
- `mcp.json` names the tools, arguments, expected content blocks, and effects.
  Tests perform an MCP initialize handshake and send real `tools/call`
  requests over stdio. They decode image payloads and read back saved effects.
- `docs.json` maps obligations to passages in `plastic docs TOPIC`.
  The existing CLI parser test verifies syntax for the embedded examples.
  The topic tests run the safe inspection commands from the published text.
  They never run the examples as a shell script.
  A verified docs row needs an example that exercises the mapped behavior.
  A matching passage, a parser pass, or an unrelated example is only partial evidence.

The tests generate one three-second source clip with a test pattern, a hard
cut, and a 1 kHz tone with quiet intervals. Each case gets a separate copy and
project, plus a title. Network-shaped tests serve their fixtures on loopback.
The CLI subprocess gets a temporary home, library, and cache. Set
`PLASTIC_PARITY_TMP` to put all fixture directories under one batch directory.
The tests delete each fixture directory on exit.

After you install the dependencies in `tools/code-render`, run the three parity
areas from the checkout. Capture and TSX tests need a local Chromium or
`PLASTIC_CHROME`. Audio-only download tests need `yt-dlp` and FFmpeg on PATH.
Recognition tests need macOS's Samantha voice, `whisper-cli`, and the local
model from the Plastic setup instructions. They generate speech to a file.
A link in the scratch home points to the existing model for read-only use.
Use a new report after changing a contract: an existing full-report cache
does not fingerprint files under `parity/contracts/`.

## Evidence limits

- Live editor launch, tab behavior, focus, transport, and screenshots need an
  isolated editor session. These tests do not drive an editor window.
- A local direct download does not prove a third-party site or browser-cookie
  flow. No hosted generation, sign-in, or stock-library calls run in this suite.
- The tone fixture does not prove separation. Generated speech verifies local
  recognition. Cached word timings test caption and search behavior separately.
- The portable save command produces a folder, not a single `.cbproj` file.
  Project listing does not expose the reference editor's media count or project ID.
- MCP `waveform_levels` reports RMS in dBFS, not the documented pair of
  normalized peak and RMS values. The add-media contract verifies import and
  placement, not thumbnail, waveform, or proxy generation. The loudness
  contract measures LUFS, true peak, and range, not mean and maximum volume.
- Missing aliases and flags, asynchronous job and recipe tools, and
  reference-editor-specific behavior stay at their previous status without evidence
  for the full contract. Documentation rows stay unchanged when Plastic does
  not document the equivalent behavior.
