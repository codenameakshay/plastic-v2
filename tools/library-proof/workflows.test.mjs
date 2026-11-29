import assert from 'node:assert/strict';
import { lstatSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { cli, copiedBundle, privateDirectory, proof, read, requireSpace, takeLibraryLock, waitForIdle } from './commands.mjs';
import { checkAuthoredJoins, checkRange, checkSavedTimeline } from './checks.mjs';
import { projects } from './projects.mjs';

for (const [slug, name, , { empty = false, parityRangeSeconds } = {}] of projects) {
  // The import-only obligations are owned by empty-import.test.mjs.
  if (empty) continue;
  test(slug, { timeout: 285_000 }, async (t) => {
    const parent = privateDirectory(proof);
    const source = copiedBundle(slug, name);
    assert(lstatSync(source, { throwIfNoEntry: false })?.isDirectory() && realpathSync(source) === source,
      'Prepare the private same-name bundle copy first: ' + source);
    const dir = mkdtempSync(join(parent, 'parity-'));
    const project = join(dir, 'input.plastic');
    const started = Date.now();
    const remaining = () => ({ timeout: Math.max(1, 270_000 - (Date.now() - started)) });
    const check = (r, step) => assert(r.ok, step + ': ' + (r.reason || r.stderr || JSON.stringify(r.json)));
    let release;
    try {
      release = takeLibraryLock();
      await waitForIdle(dir, 'parity-project', 0, 60);
      requireSpace();
      const imported = await cli(dir, 'import', ['import', source, '--out', project], remaining());
      check(imported, 'Import');
      const shown = await cli(dir, 'show', ['show', project], remaining());
      check(shown, 'Show');
      const verified = await cli(dir, 'verify', ['verify', project], remaining());
      const sourceState = await cli(dir, 'source', ['source', 'print', project], remaining());
      check(sourceState, 'Source');
      check(verified, 'Verify');
      assert.equal(verified.json.ok, true);
      const saved = read(join(source, 'project.json')).project;
      const timeline = checkSavedTimeline(saved, sourceState.json.project, shown.json);
      const authored = checkAuthoredJoins(verified, timeline);
      await waitForIdle(dir, 'parity-export', 0, 60);
      requireSpace();
      const range = await checkRange(dir, project, timeline, authored, { options: remaining, seconds: parityRangeSeconds });
      t.diagnostic(JSON.stringify({ ...range, authoredAdvisories: authored.length }));
    } finally {
      try { rmSync(dir, { recursive: true, force: true }); }
      finally { release?.(); }
    }
  });
}
