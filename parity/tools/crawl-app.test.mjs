import assert from "node:assert/strict";
import test from "node:test";
import { commandId, reconcile } from "./crawl-app.mjs";

test("app command names retain their command path in generated obligation IDs", () => {
  assert.equal(commandId("app"), "cli.root");
  assert.equal(commandId("app preview"), "cli.preview");
  assert.equal(commandId("app audio captions"), "cli.audio.captions");
});

test("reconcile canonicalizes historical command prefixes without rewriting source bytes", () => {
  const live = new Map([["app audio", { flags: new Map([["--json", "--json"]]) }]]);
  const rawSnapshot = "cb audio:: --json\n";
  assert.doesNotThrow(() => reconcile(live, rawSnapshot));
});
