import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import { fileURLToPath } from "node:url";
import { BUNDLE_FORMAT } from "../format-ids.mjs";
import { examples, topics } from "./motion-corpus.mjs";

const exec = promisify(execFile);
const repo = fileURLToPath(new URL("../..", import.meta.url));
const bin = process.env.PLASTIC_BIN
  ? path.resolve(process.env.PLASTIC_BIN)
  : ["release", "debug"].map((profile) => path.join(repo, "target", profile, "plastic")).find(existsSync);

test("every Plastic motion document example runs through the CLI", {
  skip: !bin && "Build plastic-cli or set PLASTIC_BIN to run the examples",
}, async (t) => {
  const dir = await mkdtemp(path.join(tmpdir(), "plastic-motion-docs-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const env = { ...process.env, PLASTIC_HOME: repo, PLASTIC_CODE_CACHE: path.join(dir, "cache"), PLASTIC_LIBRARY: dir };
  async function plastic(...args) {
    try {
      const { stdout } = await exec(bin, ["--json", ...args], { env, timeout: 90_000 });
      return JSON.parse(stdout);
    } catch (err) {
      assert.fail(`${args.slice(0, 2).join(" ")}: ${err.stderr || err.stdout || err.message}`);
    }
  }
  const bundle = path.join(dir, "empty.bundle");
  const project = path.join(dir, "empty.plastic");
  await mkdir(bundle);
  await writeFile(path.join(bundle, "project.json"), JSON.stringify({
    format: BUNDLE_FORMAT, version: 1, media: [],
    project: { id: "docs", name: "Docs", aspectRatio: "16:9", media: [], tracks: [], timelineItems: [] },
  }));
  assert.equal((await plastic("import", bundle, "--out", project)).items, 0);

  for (const topic of topics) {
    const document = await readFile(path.join(repo, "skills/plastic", topic + ".md"), "utf8");
    for (const [, command] of document.matchAll(/`plastic ([^`]+)`/g)) {
      // The documents name file arguments with an extension and dash-prefixed flags.
      const words = command.split(/\s+/);
      const subcommands = words[0] === "source" || words[0] === "code" ? words.slice(0, 2) : words.slice(0, 1);
      const { stdout: help } = await exec(bin, [...subcommands, "--help"], { env });
      for (const flag of words.filter((word) => word.startsWith("--"))) {
        assert.match(help, new RegExp(`(?:^|\\s)${flag}(?:\\s|$)`, "m"), command);
      }
    }
    const snippets = examples(document);
    assert.equal(snippets.length, [...document.matchAll(/^```(?:tsx|glsl)\b/gm)].length, topic);
    assert.ok(snippets.length, topic);
    for (const [i, example] of snippets.entries()) {
      await t.test(`${topic}: ${example.name ?? example.heading ?? i}`, async () => {
        assert.ok(example.source, "the snippet must include its program");
        const file = path.join(dir, `${topic.replace("/", "-")}-${i}.tsx`);
        if (example.kind === "shader") {
          const comp = JSON.stringify({ ...example.composition, source: example.source });
          await writeFile(file, `<timeline><track name="FX"><shader start={${example.start}} end={${example.end}} shaderComposition={${comp}} /></track></timeline>`);
          const result = await plastic("source", "check", project, file);
          assert.deepEqual({ ok: result.ok, shaders: result.shaders, diagnostics: result.diagnostics }, { ok: true, shaders: [], diagnostics: [] });
          if (topic === "commands/shader") {
            assert.match(document, /relative to the timeline TSX file/);
            const authoring = path.join(dir, `authoring-${i}`);
            await mkdir(authoring);
            await writeFile(path.join(authoring, "effect.glsl"), example.source);
            await writeFile(path.join(authoring, "shaders.json"), JSON.stringify({
              effect: { params: example.composition.params, controls: example.composition.controls },
            }));
            const timeline = path.join(authoring, "timeline.tsx");
            await writeFile(timeline, '<timeline><track name="FX"><shader start={0} end={1} shaderComposition={{template: "effect.glsl"}} /></track></timeline>');
            const template = await plastic("source", "check", project, timeline);
            assert.deepEqual({ ok: template.ok, shaders: template.shaders, diagnostics: template.diagnostics }, { ok: true, shaders: [], diagnostics: [] });
          }
        } else if (example.kind === "code") {
          await writeFile(file, example.source);
          const out = file + ".frames";
          const durations = { "tag.tsx": 4, "anchor.tsx": 3, "orbit.tsx": 4 };
          const result = await plastic("code", "check", file, "--width", "640", "--height", "360",
            "--duration", String(durations[example.info] ?? 5), "--out", out);
          assert.deepEqual(result.findings, []);
          assert.equal(result.frames.length, 6);
          assert.equal(result.frames.at(-1).painted, true);
          assert.notDeepEqual(await readFile(result.frames[0].frame), await readFile(result.frames.at(-1).frame),
            "the opening and closing frames must show motion");
        } else {
          assert.fail("Show a complete runnable composition");
        }
      });
    }
  }
});
