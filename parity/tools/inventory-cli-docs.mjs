import { existsSync } from "node:fs";
import { basename, dirname, extname, join } from "node:path";
import { add, entries, evidence, location, obligation, read, save, slug } from "./inventory-lib.mjs";
import { commandId, crawl, reconcile } from "./crawl-app.mjs";
import { commandSnapshotLines, publicLocation as publishLocation, publicQuote, publicSkillRef, publicSkillTopic, readSnapshot } from "./inventory-cli-evidence.mjs";
import { APP_CLI, APP_CLI_BUNDLE, APP_NAME, BUNDLE_EXT } from "../../tools/format-ids.mjs";

const [resources, snapshot, output] = process.argv.slice(2);
if (!resources || !snapshot || !output)
  throw new Error("Usage: node inventory-cli-docs.mjs RESOURCES CRAWL_DIR OUTPUT_DIR");

const cliOwner = "crates/plastic-cli/src/main.rs";
const quote = (text) => publicQuote(text, APP_NAME, basename(APP_CLI), BUNDLE_EXT);
const docsOwner = "skills/plastic";
const agent = (name) => ({ kind: "contract", id: "cargo:plastic-cli::agent_surface::" + name });
const graphics = (name) => ({ kind: "contract", id: "cargo:plastic-cli::graphic_gate::" + name });
const core = (name) => ({ kind: "unit", id: "cargo:plastic-core::lib::tsx::tests::" + name });
const gui = (step) => ({ kind: "workflow", id: "gui-proof:" + step });
const docsParse = { kind: "contract", id: "cargo:plastic-cli::bin/plastic::docs::tests::examples_parse_as_cli_commands" };
const docsExamples = { kind: "workflow", id: "node:tools/code-render/docs.test.mjs::every Plastic motion document example runs through the CLI" };
const excluded = (reason) => ({ status: "excluded", notes: "Owner excluded " + reason + "." });
const covered = (verifier, notes) => ({ status: "verified", notes, verifiers: [verifier] });
const part = (verifier, notes) => ({ status: "partial", notes, verifiers: [verifier] });
const project = agent("project_aliases_manage_real_files_without_deleting_sources");
const stdio = agent("stdio_images_edit_history_and_undo");
const mediaBatch = agent("media_defaults_leave_real_images_and_batch_reports_partial_results");
const lint = graphics("source_draw_gate_refuses_throws_and_render_history_without_saving");
const code = agent("code_check_can_compile_stdin_without_drawing_frames");
const round10 = (name) => ({ kind: "unit", id: "cargo:plastic-cli::bin/plastic::tests_round10::" + name });
const waveform = round10("audio_waveform_has_the_requested_size_and_draws_silence_flat");
const silence = round10("audio_silence_reports_the_ranges_jumpcut_cuts");
const codeDraw = round10("code_check_writes_a_sheet_and_fails_on_lint");
const guiProof = (step) => part(gui(step), "Existing GUI step; the runner cannot run it in isolation yet.");

const mapping = {
  "cli.project.create": covered(project, "Creates an empty bundle; open and focus are separate obligations."),
  "cli.project.list": part(project, "Checks the renamed entry, not the documented media count and update time."),
  "cli.project.show": covered(project, "Resolves the bundle and checks its canonical path and current name."),
  "cli.project.rename": covered(project, "Changes the display name without moving the bundle."),
  "cli.project.rm": part(project, "Checks the confirmation gate, not the successful move to Trash."),
  "cli.project.save-as": part(project, "Creates a bundle copy, not the reference editor single-file format."),
  "cli.project.open": guiProof("reopen"),
  "cli.history": covered(stdio, "Checks the saved revision and writer against MCP output."),
  "cli.undo": part(stdio, "Exercises the MCP restore alias, not the CLI command."),
  "cli.code.check": { status: "verified", verifiers: [code, codeDraw], notes: "Checks compile-only, sampled frame drawing and lint refusal." },
  "cli.code.check.frames": part(codeDraw, "Asserts six drawn frames, which is the default; it does not exercise a different requested count."),
  "cli.code.check.sheet": covered(codeDraw, "Writes a sheet for a good graphic and refuses one for invalid source."),
  "cli.code.check.no-render": covered(code, "Compiles valid source without writing frames."),
  "cli.code.check.width": part(code, "Accepts width but does not measure the rendered pixels."),
  "cli.code.check.height": part(code, "Accepts height but does not measure the rendered pixels."),
  "cli.media.grab": part({ kind: "unit", id: "cargo:plastic-cli::bin/plastic::media_tools::tests::grab_writes_the_frame_at_the_time" },
    "Checks frame time, output format and dimensions at the media layer."),
  "cli.media.add": part(mediaBatch, "Checks partial import and reference-in-place; proxy and ingest modes remain separate."),
  "cli.media.add.no-copy": covered(mediaBatch, "Checks that the imported item still references the original."),
  "cli.media.probe": part(mediaBatch, "Checks the probe width and resolved path, not every stream fact."),
  "cli.media.rm": part(mediaBatch, "Checks removing a media reference without deleting its original."),
  "cli.media.filmstrip": part(mediaBatch, "Checks caller-supplied times and count; not every sampling mode."),
  "cli.media.filmstrip.at": covered(mediaBatch, "Asserts explicit source times and matching tile geometry."),
  "cli.media.filmstrip.tile-width": covered(mediaBatch, "Reads the resulting PNG dimensions and checks the requested two tiles."),
  "cli.look": part(mediaBatch, "Checks local frame output; does not exercise every effect or live preview."),
  "cli.look.format": part(mediaBatch, "Checks JPEG bytes through --format; the verifier does not select PNG."),
  "cli.audio.silence": covered(silence, "Checks one measured gap plus matching results from the media ID and file path."),
  "cli.audio.waveform": covered(waveform, "Checks the output dimensions and the shape of sound and silence."),
  "cli.audio.waveform.width": covered(waveform, "Checks the output PNG width."),
  "cli.audio.waveform.height": covered(waveform, "Checks the output PNG height."),
  "cli.audio.waveform.out": covered(waveform, "Opens and measures the PNG at the requested output path."),
  "cli.screenshot": part(round10("app_screenshot_needs_an_open_editor"), "Checks refusal for a closed editor, not real window capture."),
  "cli.app.context": guiProof("app-context-and-seek"),
  "cli.app.seek": guiProof("app-context-and-seek"),
  "cli.app.play": guiProof("app-play-and-pause"),
  "cli.app.pause": guiProof("app-play-and-pause"),
  "cli.source.apply": part(lint, "Checks refusal of broken graphics, not the entire apply contract."),
  "cli.doctor": part(agent("doctor_uses_the_relocated_binarys_sidecars_even_through_a_link"), "Checks relocated tooling discovery."),
  "cli.docs": part(docsParse, "Checks Plastic example parsing, not all reference editor topics."),
  "cli.mcp": covered({ kind: "contract", id: "cargo:plastic-cli::bin/plastic::mcp::tests::scripted_session" }, "Checks the stdio protocol and the Plastic tool catalogue; individual reference editor tools are separate."),
  "mcp.print_timeline": covered(stdio, "Canonical source, revision, bounds and edited opacity are asserted."),
  "mcp.apply_timeline": covered(stdio, "Applies a pinned exact-text edit and checks the resulting source."),
  "mcp.grab_frame": part(stdio, "Requests a source time and checks the PNG dimensions, not the returned frame's time."),
  "mcp.timeline_history": covered(stdio, "Checks the saved revision and writer."),
  "mcp.undo_timeline": part(stdio, "Checks restoration to an explicit revision, not the omitted-revision default."),
  "mcp.capture_web_page": part(agent("mcp_capture_loads_its_node_modules_with_spaces_in_the_checkout_path"), "Exercises a real browser capture with a synthetic page, not every capture mode."),
  "mcp.matte_media": part(agent("mcp_matte_cutout_embeds_the_png"), "Checks local still cutout delivery."),
  "mcp.search_transcript": part(agent("mcp_rejects_wrong_input_without_adding_media_and_handles_empty_search"), "Checks the no-match path only."),
  "mcp.caption_from_transcript": part(agent("caption_presets_build_and_reuse_a_bound_matte_that_occludes_text_in_look"), "Checks caption composition in the CLI, not the full MCP contract."),
  "mcp.app_context": guiProof("app-context-and-seek"),
  "mcp.seek": guiProof("app-context-and-seek"),
  "mcp.play": guiProof("app-play-and-pause"),
  "mcp.pause": guiProof("app-play-and-pause"),
  "doc.command.source.item-merge": covered(core("tsx_three_way_preserves_editor_and_resolves_conflicts"), "Conflicting and independent changes are asserted."),
  "doc.command.source.eval-stdin": covered(core("tsx_eval_map_adds_five_titles_from_stdin_and_file"), "Evaluates both file and stdin forms."),
  "doc.command.source.literal-forms": covered(core("tsx_escapes_comments_entities_and_literal_forms"), "Checks literal values, escaping, and comments."),
  "doc.command.source.refuse-invalid": covered(core("tsx_errors_are_atomic_and_line_numbered"), "Refuses invalid source with diagnostics and no project mutation."),
  "doc.command.source.fill-placeholders": covered(core("tsx_pending_fill_keeps_id_and_clears_hidden"), "Fills a placeholder in place."),
  "doc.command.source.asset-lookups": covered(core("tsx_media_names_stems_ambiguity_and_paths_without_copying"), "Covers id, name, ambiguity, and path lookup."),
  "doc.command.preview.segment-cache": covered({ kind: "unit", id: "cargo:plastic-cli::bin/plastic::preview::tests::preview_reuses_unchanged_segments_and_matches_the_range" }, "Checks that unchanged segments are reused and that the changed range renders."),
  "doc.command.media.partial-batch-import": covered(mediaBatch, "One missing source does not prevent import of the next source."),
  "doc.command.media.explicit-filmstrip-times": covered(mediaBatch, "Checks exact input times and tile geometry."),
  "doc.command.audio.silence-detection": part(silence, "Checks detection of the expected gap; no empty-result example in this verifier."),
  "doc.command.audio.waveform-image": covered(waveform, "Reads pixels and validates the image's dimensions and content."),
  "doc.command.code.project-media-inside-a-graphic": part(graphics("handoff_gate_accepts_project_images_video_and_deterministic_canvas_graphics"), "Checks image and video bindings but not all documented asset options."),
  "doc.command.code.what-the-lint-rejects": part(lint, "Exercises throw and render-history refusals, not every documented lint rule."),
  "doc.technique.behind-subject-compositing.synced-captions": part(agent("caption_presets_build_and_reuse_a_bound_matte_that_occludes_text_in_look"), "Checks prepared matte reuse and measured caption occlusion."),
  "doc.technique.motion-graphics": part(docsExamples, "Runs Plastic motion examples, not the full reference editor guide."),
  "doc.technique.3d-scenes": part(docsExamples, "Runs Plastic motion examples, not the full 3D workflow."),
};

function scope(id) {
  if (/^(cli\.auth(\.|$)|mcp\.(sign_in|auth_status)$)/.test(id)) return excluded("auth and sign-in");
  if (/^(cli\.voice(\.|$)|mcp\.(list_voices|search_voices|clone_voice)$)/.test(id)) return excluded("ElevenLabs voices and cloning");
  if (/^(cli\.(footage|music|sfx)(\.|$)|mcp\.search_(footage|music|sfx)$)/.test(id)) return excluded("footage, music and SFX library search");
  if (/^(cli\.generate\.(video|character|voice|music|sfx)(\.|$)|mcp\.generate_(video|character|voice|music|sfx)$)/.test(id))
    return excluded("hosted video, character, ElevenLabs voice, music and SFX generation");
  if (id === "cli.export.cloud") return excluded("cloud export");
  return mapping[id];
}

const commandRef = "crawls/app-commands.txt";
const commandSource = readSnapshot(snapshot, "app-commands.txt").toString("utf8");
const commandLines = commandSnapshotLines(commandSource);
const cliBundleRef = "app:cli.mjs";
const cliBundle = read(join(resources, APP_CLI_BUNDLE));
const previewRef = "cli/commands/preview.md";
const previewDoc = read(join(resources, previewRef));
const previewEvidence = (quote) => {
  const sourceQuote = quote.replaceAll("app ", "cb ");
  return publishLocation("doc", previewRef, previewRef, previewDoc, previewDoc.indexOf(sourceQuote), sourceQuote,
    APP_NAME, basename(APP_CLI), BUNDLE_EXT);
};
const commands = crawl(join(resources, APP_CLI), [
  // Commander displays only the first alias and omits hidden commands.
  ["media", "frames"], ["preview"], ["serve"],
]);
reconcile(commands, commandSource);
const cli = new Map();
for (const [command, result] of commands) {
  const id = commandId(command);
  const mapped = commandLines.get(command);
  const refs = [evidence("code", command + " --help", quote(result.usage))];
  if (mapped) {
    refs.push(publishLocation("code", commandRef, commandRef, commandSource,
      mapped.offset + mapped.line.indexOf(mapped.rawCommand), mapped.rawCommand, APP_NAME, basename(APP_CLI), BUNDLE_EXT));
  }
  const owners = { "app preview": "crates/plastic-cli/src/preview.rs", "app serve": "crates/plastic-cli/src/mcp.rs" };
  const notes = command === "app preview" ? "Hidden in the installed root help; documented for standalone builds."
    : command === "app serve" ? "Hidden HTTP MCP entry point for the remote sandbox; only help was invoked." : "";
  if (command === "app preview") refs.push(previewEvidence("app preview <project>"));
  add(cli, obligation(id, "cli", command, owners[command] ?? cliOwner, refs, scope(id) ?? { notes }));
  for (const [flag, option] of result.flags) {
    if (flag === "--help") continue;
    const flagId = id + "." + flag.replace(/^-+/, "");
    const refs = [evidence("flag", command + " --help", quote(option))];
    const match = mapped && [...mapped.line.matchAll(/--[\w-]+/g)].find(([name]) => name === flag);
    if (match) refs.push(location("flag", commandRef, commandSource, mapped.offset + match.index, flag));
    add(cli, obligation(flagId, "cli", command + " " + flag, owners[command] ?? cliOwner, refs, scope(flagId)));
  }
}
const hiddenOption = /"--background"\)\.hideHelp\(\)/.exec(cliBundle);
if (!hiddenOption) throw new Error("Missing hidden app update option in " + cliBundleRef);
add(cli, obligation("cli.update.background", "cli", "app update --background", cliOwner,
  [location("flag", cliBundleRef, cliBundle, hiddenOption.index + 1, "--background")],
  { notes: "Hidden from app update --help; observed in the packaged registration." }));

const mcp = new Map();
const mcpRef = "crawls/app-mcp.txt";
const mcpSource = readSnapshot(snapshot, "app-mcp.txt").toString("utf8");
for (const [line, offset] of [...mcpSource.matchAll(/^[^\r\n]+/gm)].map((match) => [match[0], match.index])) {
  const [name, ...description] = line.split("::").map((part) => part.trim());
  if (!/^\w+$/.test(name) || !description.length) throw new Error("Invalid MCP crawl line: " + name);
  const id = "mcp." + name;
  add(mcp, obligation(id, "mcp", name, "crates/plastic-cli/src/mcp_tools.rs",
    [location("mcp-tool", mcpRef, mcpSource, offset, line)], scope(id)));
}
for (const [name, description] of [
  ["read_recipe", "Read a file of the recipe a project was started from"],
  ["write_recipe", "Write the file a project's recipe/RECIPE.md tells you to write"],
]) {
  const index = cliBundle.indexOf('"' + name + '"');
  if (index < 0) throw new Error("Missing packaged MCP registration: " + name);
  add(mcp, obligation("mcp." + name, "mcp", name, "crates/plastic-cli/src/mcp_tools.rs",
    [location("mcp-tool", cliBundleRef, cliBundle, index + 1, name),
      location("doc", cliBundleRef, cliBundle, cliBundle.indexOf(description, index), description)],
    { notes: "Packaged recipe tool registration; absent from the MCP crawl." }));
}
add(mcp, obligation("mcp.preview", "mcp", "preview", "crates/plastic-cli/src/preview.rs",
  [previewEvidence("`app mcp` serves the same render as the `preview` tool")],
  { notes: "Documented standalone tool, absent from the installed app crawl." }));

const behaviours = {
  audio: {
    "voice-cleanup": "removes environmental noise from speech",
    "remove-music": "removes background music behind dialogue",
    "split-vocals": "separates singing vocals and instrumental accompaniment",
    "paired-output-import": "Both returned WAV tracks are imported as new project audio assets",
    "extract-audio-from-video": "extract the selected soundtrack",
    "reject-no-audio": "Video without an audio stream is rejected",
    "excerpt-time-zero": "excerpt resets its source time to zero",
    "transcript-word-times": "per-word timings in seconds",
    "bundle-transcript-cache": "cached in the bundle",
    "transcript-language-detection": "without it the language is detected",
    "timeline-word-projection": "words outside any clip are dropped",
    "search-existing-transcript": "ignoring case and punctuation",
    "audible-caption-track": "transcripts of every audible clip",
    "caption-timing-retained": "editor can restyle or retime them afterwards",
    "waveform-image": "draws the audio as an image",
    "waveform-peak-rms": "prints peak and RMS",
    "silence-detection": "empty list means no such stretch",
    "loudness-and-peak": "measures integrated loudness",
    "standalone-audio-measurements": "accept a path to a file that is not in the project",
  },
  app: {
    "separate-tabs": "each with its own editor and renderer",
    "background-tab-silent": "Only the tab in front is heard",
    "asleep-tabs-wake": "any command targeting it wakes it",
    "closed-context-json": "{ running: false }",
  },
  capture: {
    "sticky-scroll-stitching": "sticky scroll sections and blocks that appear on scroll",
    "height-scale-fallback": "tall for one image at 2x is captured at a lower scale",
    "reduced-motion-and-entrance-wait": "Pages are asked for reduced motion",
    "clean-profile": "with a throwaway profile",
    "http-errors-still-captured": "an HTTP error is still captured",
    "collision-safe-image-name": "rather than being overwritten",
    "headless-browser-discovery": "Headless Chrome, downloaded from Google once",
  },
  export: {
    "default-format-resolution-fps": "Defaults: the aspect's default",
    "progress-and-job-record": "Progress goes to stderr",
    "export-diary": "keeps a diary",
    "background-tab-export": "save dialog or changing what the user sees",
    "one-export-per-project": "One export runs per project at a time",
    "standalone-headless": "renders headlessly from the bundle with ffmpeg",
    "cloud-originals": "every clip it uses must already be uploaded",
    "hosted-entitlements": "The account's plan decides the size and the count",
  },
  history: {
    "snapshot-retention": "keeps the last 20 timeline snapshots",
    "no-op-does-not-create-revision": "a save that leaves the timeline as it was adds none",
    "undo-produces-revision": "Restoring is itself a save",
    "timeline-only-restore": "media stays as it is",
  },
  look: {
    "live-parity": "exactly as the preview",
    "code-frame-fallback": "those frames show the timeline",
    "mcp-image-budget": "inspection images share a response budget",
    "headless-fallback": "renders headlessly from the bundle",
    "graded-before-after": "with all grades, color sliders and LUTs off",
    "reference-distance": "distance from the frames to it",
  },
  media: {
    "import-derivatives": "generates thumbnails, waveforms",
    "download-then-import": "A link argument is downloaded first",
    "partial-batch-import": "other files and links still import",
    "apfs-clone": "copy is a clone and takes no extra space",
    "copy-temp-files": "or inside the library are always",
    "media-list-transcript-status": "shows on-disk status",
    "filename-relink": "matches every missing item by file name",
    "remove-owned-media": "deletes bundle-owned bytes and caches",
    "grab-past-end-last-frame": "gives its last frame",
    "explicit-filmstrip-times": "one tile each, in that order",
    "sheet-grid-fractions": "rules each picture every 0.1",
    "luma-deciles": "luma at each tenth of its pixels",
    "cache-scenes": "Results are cached per media and threshold",
    "raw-pixels": "gives raw rows",
    "binary-stdout": "writes the bytes to stdout",
    "raw-frame-run": "its frames back to back",
    "matte-video-and-image": "an image matte is a PNG",
    "soft-edge-matte": "soft matte with edge detail",
    "hard-occlusion-matte": "gives a hard mask of the person",
    "cache-mattes-by-stretch": "cached per media, stretch and mode",
    "transparent-still-cutout": "transparent background",
    "refuse-video-cutout": "refuses a video before any matte is made",
  },
  preview: {
    "local-proxy-player-file": "with sound and prints its path",
    "segment-cache": "re-renders only the segments an edit changed",
    "whole-frame-ripple-reuse": "as long as it moves the rest by whole frames",
    "reuses-undo-segments": "undoing an",
    "atomic-latest-file": "a player already holding the last preview never reads half a file",
    "simple-overlay-fast-path": "letting ffmpeg draw plain cuts and simple overlays",
    "pending-blank": "Pending items render as nothing",
    "mcp-rejoin": "again waits for the rest",
  },
  project: {
    "resolve-bundle-and-id": "a name (case-insensitive, must be unique), an id, or a path",
    "rename-stable-folder": "a rename changes only the name",
    "open-outside-library-as-copy": "outside the library is opened as an imported copy",
    "package-single-file-with-media": "Media the project referenced in place is copied in",
    "package-omits-regenerable-files": "regenerable bytes",
    "package-missing-media-warning": "Footage that was already missing",
    "premiere-relative-paths": "then paths relative",
    "premiere-cut-link-effect-conversion": "sound cut differently from its picture keeps",
    "premiere-partial-report": "clips left out (nested sequences",
    "trash-not-unlink": "moves the bundle to the Trash",
  },
  source: {
    "literal-forms": "Attribute values must be string, number, boolean, array or object literals",
    "brace-escapes": "a quoted attribute holding one warns",
    "eval-stdin": "Stdin works too",
    "asset-lookups": "a media file name from the header",
    "item-merge": "GUI edits to other items survive",
    "preferred-conflict-side": "keeps the GUI's values",
    "stacking-z-index": "overrides track order",
    "refuse-invalid": "Errors keep the timeline untouched",
    "hold-video-overrun": "warns and holds its last frame",
    "fill-placeholders": "Filling one keeps its",
    "pending-block-export": "blocks export",
    "center-crop-and-aspect-refill": "clips on the first video track and on layout tracks",
    "unknown-attribute-roundtrip": "unknown attributes round-trip untouched",
    "exact-text-patch": "occurs there exactly once",
    "no-partial-text-patches": "matches nothing or more than once applies nothing",
    "ingest-cube-lut": "checked, copied into",
    "match-reference-media": "move the element toward a reference",
    "check-without-writes": "measures without writing",
  },
  verify: {
    "zero-overlap-and-gaps": "zero-length and",
    "missing-track": "items on tracks that no longer exist",
    "text-collision-and-legibility": "text blocks that overlap or are too small to read",
    "off-frame-captions": "captions out of frame",
    "occluded-broll": "hidden behind the main video",
    "music-coverage": "music that does not cover the picture",
    "adjustment-track-grading": "colour grades off an adjustment track",
    "orphaned-graphics": "motion-graphic and text media rows no item renders",
    "exit-on-error": "code 1 when there is at least one error",
  },
};

const docs = new Map();
function* documentationFiles(folder) {
  for (const item of entries(join(resources, folder))) {
    const ref = folder + "/" + item.name;
    if (item.isDirectory()) yield* documentationFiles(ref);
    else if (item.isFile()) yield ref;
  }
}
for (const [category, kind] of [["commands", "command"], ["techniques", "technique"], ["skills", "skill"]]) {
  for (const ref of documentationFiles("cli/" + category)) {
    if (extname(ref) !== ".md") {
      const rel = ref.slice(("cli/" + category + "/").length);
      const assetId = "doc." + kind + "." + rel.split("/").map(slug).join(".");
      add(docs, obligation(assetId, "docs", "Documentation asset: " + rel, docsOwner,
        [evidence("asset", ref, basename(ref))], { notes: "Packaged documentation asset. No matching Plastic visual verifier." }));
      continue;
    }
    const sourceTopic = kind === "skill" ? basename(dirname(ref)) : basename(ref, ".md");
    const topic = kind === "skill" ? publicSkillTopic(sourceTopic, APP_NAME) : sourceTopic;
    const id = "doc." + kind + "." + topic;
    const markdown = read(join(resources, ref));
    const heading = /^# (.+)$/m.exec(markdown);
    const rawTitle = heading?.[1] ?? sourceTopic;
    const title = quote(rawTitle);
    const outputRef = kind === "skill" ? publicSkillRef(ref, sourceTopic, APP_NAME) : ref;
    const reason = topic === "auth" ? "auth and sign-in" : topic === "voice" ? "ElevenLabs voices and cloning" : null;
    const owner = kind === "skill" ? docsOwner : "plastic docs " + topic;
    const counterpart = existsSync(join(docsOwner, category, topic + ".md"));
    add(docs, obligation(id, "docs", title, owner,
      [publishLocation("doc", ref, outputRef, markdown, heading.index + 2, rawTitle, APP_NAME, basename(APP_CLI), BUNDLE_EXT)],
      reason ? excluded(reason) : mapping[id] ?? (counterpart ? part(docsParse, "Plastic examples parse; behaviors have separate obligations.") : {})));
    for (const m of markdown.matchAll(/^#{2,4} (.+)$/gm)) {
      if (/^(output|rules|elements|the loop|before you finish|when it fails)$/i.test(m[1])) continue;
      const subId = id + "." + slug(quote(m[1]));
      const hosted = topic === "generate" && /^(tiers and models|references|prompting|cast members|music and sound effects|stories in one take)$/i.test(m[1]);
      add(docs, obligation(subId, "docs", title + ": " + quote(m[1]), owner,
        [publishLocation("doc", ref, outputRef, markdown, m.index + m[0].indexOf(m[1]), m[1], APP_NAME, basename(APP_CLI), BUNDLE_EXT)],
        reason || hosted ? excluded(reason ?? "hosted generation in this section") : mapping[subId]));
    }
    if (kind !== "command") continue;
    for (const [name, quote] of Object.entries(behaviours[topic] ?? {})) {
      const index = markdown.indexOf(quote);
      if (index < 0) throw new Error("Doc evidence not found: " + ref + ": " + quote);
      const subId = id + "." + name;
      const scope = name === "cloud-originals" ? excluded("cloud export") : name === "hosted-entitlements"
        ? excluded("account plan and sign-in checks") : mapping[subId];
      add(docs, obligation(subId, "docs", title + ": " + name.replaceAll("-", " "), owner,
        [publishLocation("doc", ref, outputRef, markdown, index, quote, APP_NAME, basename(APP_CLI), BUNDLE_EXT)], scope));
    }
  }
}

const skills = new Map();
for (const folder of entries(join(resources, "chat-skills")).filter((entry) => entry.isDirectory())) {
  const ref = "chat-skills/" + folder.name + "/SKILL.md";
  const markdown = read(join(resources, ref));
  const heading = /^# (.+)$/m.exec(markdown);
  add(skills, obligation("chat-skill." + folder.name, "chat-skill", heading[1], docsOwner,
    [location("doc", ref, markdown, heading.index + 2, heading[1])],
    { notes: "No matching Plastic chat skill or end-to-end workflow verifier identified." }));
}
if (skills.size !== 3) throw new Error("Expected three reference editor chat skills");
for (const [name, rows] of Object.entries({ cli, mcp, docs, "chat-skills": skills }))
  save(output, name + ".json", rows);
console.log("Live command re-crawl:", commands.size, "commands including root;",
  [...cli.values()].filter((entry) => entry.reference_evidence[0].kind === "flag").length, "option obligations including hidden options");
