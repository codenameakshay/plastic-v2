import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { APP_CLI, APP_CLI_NAME, APP_NAME, BUNDLE_EXT } from "../../tools/format-ids.mjs";
import { short, slug } from "./inventory-lib.mjs";
import { commandSnapshotLines, publicEvidenceRef, publicLocation, publicQuote, publicSkillRef, publicSkillTopic, readSnapshot } from "./inventory-cli-evidence.mjs";

test("CLI inventory publishes neutral names without losing source offsets", () => {
  const executable = APP_CLI.slice(APP_CLI.lastIndexOf("/") + 1);
  assert.equal(publicQuote(`Usage: ${executable} audio [command]`, APP_NAME, executable, BUNDLE_EXT),
    "Usage: bundle audio [command]");
  assert.equal(publicQuote(`Cut${BUNDLE_EXT}`, APP_NAME, executable, BUNDLE_EXT), "Cut.bundle");
  assert.equal(publicQuote(`Sign in to ${APP_NAME}`, APP_NAME, executable, BUNDLE_EXT),
    "Sign in to the reference editor");
  assert.equal(publicQuote(APP_NAME, APP_NAME, executable, BUNDLE_EXT), "The reference editor");
  const authHeading = `${APP_CLI_NAME} auth — sign in to ${APP_NAME}\n\nProjects live in local bundles`;
  assert.equal(publicQuote(authHeading, APP_NAME, executable, BUNDLE_EXT),
    "app auth — sign in to the reference editor\n\nProjects live in local bundles");
  assert.equal(slug(publicQuote(`${APP_NAME} workflow`, APP_NAME, executable, BUNDLE_EXT)),
    "the-reference-editor-workflow");
  assert.equal(publicQuote("Usage: binary[1] Card.board project", "Card.board", "binary[1]", ".proj"),
    "Usage: bundle bundle");

  const longRawQuote = `${APP_NAME}  ${"x".repeat(170)}`;
  const emitted = publicLocation("doc", "raw.md", "public.md", longRawQuote, 0, longRawQuote,
    APP_NAME, executable, BUNDLE_EXT);
  assert.equal(emitted.ref, "public.md:0");
  assert.equal(emitted.quote, short(publicQuote(longRawQuote, APP_NAME, executable, BUNDLE_EXT)));
  assert.ok(emitted.quote.length <= 160);
  assert.ok(!emitted.quote.includes("  "));

  const sourceRef = `cli/skills/${APP_NAME.toLowerCase()}/SKILL.md`;
  const publishedRef = publicEvidenceRef(sourceRef, publicSkillRef(sourceRef, APP_NAME.toLowerCase(), APP_NAME), sourceRef + ":14");
  assert.equal(publicSkillTopic(APP_NAME.toLowerCase(), APP_NAME), "reference");
  assert.equal(publishedRef, "cli/skills/bundle/SKILL.md:14");
});

test("snapshot resolver falls back to raw crawls and prefers canonical files when present", () => {
  const directory = mkdtempSync(join(tmpdir(), "plastic-crawl-snapshot-"));
  try {
    const legacyCommands = Buffer.from("cb audio:: --json\n");
    const legacyMcp = Buffer.from("read_recipe:: Reads a recipe\n");
    writeFileSync(join(directory, "cb-commands.txt"), legacyCommands);
    writeFileSync(join(directory, "cb-mcp.txt"), legacyMcp);
    assert.deepEqual(readSnapshot(directory, "app-commands.txt"), legacyCommands);
    assert.deepEqual(readSnapshot(directory, "app-mcp.txt"), legacyMcp);

    const currentCommands = Buffer.from("app audio:: --json\n");
    writeFileSync(join(directory, "app-commands.txt"), currentCommands);
    assert.deepEqual(readSnapshot(directory, "app-commands.txt"), currentCommands);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test("legacy command snapshot keys are canonicalized while retaining raw offset text", () => {
  const source = "cb audio:: --json\ncb look:: --out <file>\n";
  const lines = commandSnapshotLines(source);
  const audio = lines.get("app audio");
  assert.equal(audio.rawCommand, "cb audio");
  assert.equal(audio.offset, 0);
  assert.equal(source.slice(audio.offset + audio.line.indexOf(audio.rawCommand),
    audio.offset + audio.line.indexOf(audio.rawCommand) + audio.rawCommand.length), "cb audio");
  assert.equal(lines.get("app look").rawCommand, "cb look");
});
