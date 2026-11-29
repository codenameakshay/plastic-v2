import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { chmodSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { APP_CLI, APP_CLI_NAME, APP_NAME, BUNDLE_EXT } from "../../tools/format-ids.mjs";

test("audit resolves hashed library evidence with a byte offset", () => {
  const root = mkdtempSync(join(tmpdir(), "plastic-audit-evidence-"));
  try {
    const resources = join(root, "resources");
    const asar = join(root, "asar");
    const accounts = join(root, "accounts");
    const crawls = join(root, "crawls");
    const ledger = join(root, "ledger");
    const bundle = join(accounts, "account", `fixture${BUNDLE_EXT}`);
    for (const directory of [resources, asar, crawls, ledger, bundle]) mkdirSync(directory, { recursive: true });

    const source = Buffer.from("export interface Timeline { duration: number }\n");
    writeFileSync(join(bundle, "timeline.d.ts"), source);
    const appSource = Buffer.from(`Usage: ${APP_NAME.toLowerCase()} docs [topic]\n${APP_NAME.toUpperCase()}_HOME decides where this library is\n${APP_NAME} runs the editor\n${APP_CLI_NAME} auth — sign in to ${APP_NAME}\nCut${BUNDLE_EXT}\n`);
    writeFileSync(join(resources, "worker.js"), appSource);
    const skillSource = Buffer.from(`\`${APP_CLI_NAME} docs <topic>\` prints command documentation and techniques\n`);
    const skillPath = join(resources, "cli", "skills", APP_NAME.toLowerCase(), "SKILL.md");
    mkdirSync(join(resources, "cli", "skills", APP_NAME.toLowerCase()), { recursive: true });
    writeFileSync(skillPath, skillSource);
    const commandSnapshot = Buffer.from(`${APP_CLI_NAME} audio:: --json\n`);
    const mcpSnapshot = Buffer.from("read_recipe:: Reads a recipe\n");
    writeFileSync(join(crawls, `${APP_CLI_NAME}-commands.txt`), commandSnapshot);
    writeFileSync(join(crawls, `${APP_CLI_NAME}-mcp.txt`), mcpSnapshot);
    const cli = join(resources, APP_CLI);
    mkdirSync(join(resources, APP_CLI.slice(0, APP_CLI.lastIndexOf("/"))), { recursive: true });
    writeFileSync(cli, "#!/bin/sh\n[ \"$#\" -eq 3 ] && [ \"$1\" = audio ] && [ \"$2\" = captions ] && [ \"$3\" = --help ] || exit 31\nprintf 'app audio captions\\n'\n");
    chmodSync(cli, 0o755);
    const hash = createHash("sha256").update(source).digest("hex");
    writeFileSync(join(ledger, "fixture.json"), JSON.stringify([{
      id: "tsx.duration",
      reference_evidence: [
        { kind: "tsx-attr", ref: `library:timeline.d.ts@sha256=${hash}:${source.indexOf("duration: number")}`, quote: "duration: number" },
        { kind: "code", ref: `app:worker.js:${appSource.indexOf("Usage:")}`, quote: "Usage: bundle docs [topic]" },
        { kind: "code", ref: `app:worker.js:${appSource.indexOf(APP_NAME.toUpperCase() + "_HOME")}`, quote: "BUNDLE_HOME decides where this library is" },
        { kind: "code", ref: `app:worker.js:${appSource.indexOf(APP_NAME + " runs")}`, quote: "The reference editor runs the editor" },
        { kind: "code", ref: `app:worker.js:${appSource.indexOf(`${APP_CLI_NAME} auth`)}`, quote: "app auth — sign in to the reference editor" },
        { kind: "code", ref: `app:worker.js:${appSource.indexOf("Cut")}`, quote: "Cut.bundle" },
        { kind: "code", ref: "audio captions --help", quote: "audio captions" },
        { kind: "code", ref: "app audio captions --help", quote: "app audio captions" },
        { kind: "doc", ref: `Contents/Resources/cli/skills/bundle/SKILL.md:${skillSource.indexOf(`\`${APP_CLI_NAME} docs`)}`, quote: "`docs <topic>` prints command documentation and techniques" },
        { kind: "code", ref: "crawls/app-commands.txt:0", quote: "app audio" },
        { kind: "mcp-tool", ref: "crawls/app-mcp.txt:0", quote: "read_recipe:: Reads a recipe" },
      ],
    }]));

    const result = spawnSync(process.execPath, [
      new URL("./audit-evidence.mjs", import.meta.url).pathname,
      resources, asar, accounts, crawls, ledger, "fixture-seed",
    ], { encoding: "utf8" });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /11 evidence references, 0 mismatches\./);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("audit does not treat a case-only identifier change as matching evidence", () => {
  const root = mkdtempSync(join(tmpdir(), "plastic-audit-case-"));
  try {
    const resources = join(root, "resources");
    const asar = join(root, "asar");
    const accounts = join(root, "accounts");
    const crawls = join(root, "crawls");
    const ledger = join(root, "ledger");
    for (const directory of [resources, asar, accounts, crawls, ledger]) mkdirSync(directory, { recursive: true });

    const source = "const SomeIdentifier = 1;\n";
    writeFileSync(join(resources, "identifier.js"), source);
    writeFileSync(join(ledger, "fixture.json"), JSON.stringify([{
      id: "app.identifier",
      reference_evidence: [{ kind: "code", ref: `identifier.js:${source.indexOf("SomeIdentifier")}`, quote: "someIdentifier" }],
    }]));

    const result = spawnSync(process.execPath, [
      new URL("./audit-evidence.mjs", import.meta.url).pathname,
      resources, asar, accounts, crawls, ledger, "fixture-seed",
    ], { encoding: "utf8" });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /Evidence mismatch: app\.identifier identifier\.js:/);
    assert.match(result.stdout, /1 evidence references, 1 mismatches\./);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
